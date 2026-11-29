//! Session-scoped Todo list, `/goal` verified completion loop, and in-session
//! `/loop` + `cron_*` scheduler.
//!
//! Pure safe Rust (`#![forbid(unsafe_code)]`, zero async runtime, zero extra
//! dependencies). Todo state persists cleanly in Pi v3 sessions as hidden
//! custom entries (`customType: "typo.todos"`), `/goal` enforces a bounded
//! verification gate before settling, and `/loop` / `cron_*` wake the idle TUI
//! loop on interval or 5-field cron schedules.

use crate::Error;
use json::{JsonValue as Value, array, object};
use std::collections::BTreeMap;

pub(crate) const TODO_CUSTOM_TYPE: &str = "typo.todos";
pub(crate) const DEFAULT_GOAL_MAX_CONTINUATIONS: usize = 8;

// ---------------------------------------------------------------------------
// Todo List
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TodoStatus {
    Pending,
    InProgress,
    Done,
    Blocked,
}

impl TodoStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::InProgress => "in_progress",
            Self::Done => "done",
            Self::Blocked => "blocked",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, Error> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "pending" | "todo" | "open" => Ok(Self::Pending),
            "in_progress" | "in-progress" | "active" | "working" => Ok(Self::InProgress),
            "done" | "completed" | "complete" => Ok(Self::Done),
            "blocked" => Ok(Self::Blocked),
            other => Err(format!(
                "Invalid todo status `{other}` (expected pending, in_progress, done, or blocked)"
            )
            .into()),
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Pending => "○",
            Self::InProgress => "●",
            Self::Done => "✓",
            Self::Blocked => "✕",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TodoItem {
    pub id: String,
    pub title: String,
    pub status: TodoStatus,
    pub note: Option<String>,
    pub verified: bool,
}

impl TodoItem {
    pub fn to_json(&self) -> Value {
        let mut obj = object! {
            id: self.id.as_str(),
            title: self.title.as_str(),
            status: self.status.as_str(),
            verified: self.verified,
        };
        if let Some(note) = &self.note {
            obj["note"] = note.as_str().into();
        }
        obj
    }

    pub fn from_json(v: &Value, fallback_id: String) -> Result<Self, Error> {
        let title = v["title"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("Todo item requires a non-empty `title`")?
            .to_owned();
        let id = v["id"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or(fallback_id);
        let status = match v["status"].as_str() {
            Some(s) => TodoStatus::parse(s)?,
            None => TodoStatus::Pending,
        };
        let note = v["note"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let verified = v["verified"].as_bool().unwrap_or(false);
        Ok(Self {
            id,
            title,
            status,
            note,
            verified,
        })
    }
}

#[derive(Clone, Debug, Default)]
pub struct TodoList {
    pub items: Vec<TodoItem>,
    next_seq: usize,
}

impl TodoList {
    fn next_id(&mut self) -> String {
        loop {
            self.next_seq += 1;
            let candidate = format!("t{}", self.next_seq);
            if !self.items.iter().any(|i| i.id == candidate) {
                return candidate;
            }
        }
    }

    pub fn to_json(&self) -> Value {
        let mut arr = array![];
        for item in &self.items {
            let _ = arr.push(item.to_json());
        }
        object! { items: arr }
    }

    pub fn restore_from_entries<'a>(&mut self, entries: impl Iterator<Item = &'a Value>) {
        let mut latest: Option<&Value> = None;
        for entry in entries {
            if entry["type"] == "custom" && entry["customType"] == TODO_CUSTOM_TYPE {
                latest = Some(&entry["data"]);
            }
        }
        self.items.clear();
        self.next_seq = 0;
        let Some(data) = latest else {
            return;
        };
        for raw in data["items"].members() {
            let fallback = format!("t{}", self.items.len() + 1);
            if let Ok(item) = TodoItem::from_json(raw, fallback) {
                if let Some(num) = item.id.strip_prefix('t').and_then(|n| n.parse::<usize>().ok()) {
                    self.next_seq = self.next_seq.max(num);
                }
                self.items.push(item);
            }
        }
    }

    pub fn execute(&mut self, args: &Value) -> Result<(String, bool), Error> {
        let action = args["action"]
            .as_str()
            .unwrap_or("list")
            .trim()
            .to_ascii_lowercase();
        let mutated = match action.as_str() {
            "list" => false,
            "clear" => {
                self.items.clear();
                true
            }
            "set" => {
                if !args["items"].is_array() {
                    return Err("todo(action=\"set\") requires an `items` array".into());
                }
                let mut next = Vec::new();
                for (idx, raw) in args["items"].members().enumerate() {
                    let fallback = format!("t{}", idx + 1);
                    let item = TodoItem::from_json(raw, fallback)?;
                    next.push(item);
                }
                self.items = next;
                self.next_seq = self.items.len();
                true
            }
            "add" => {
                let fallback = self.next_id();
                let item = TodoItem::from_json(args, fallback)?;
                self.items.push(item);
                true
            }
            "update" => {
                let id = args["id"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or("todo(action=\"update\") requires `id`")?;
                let Some(item) = self.items.iter_mut().find(|i| i.id == id) else {
                    return Err(format!("Todo item `{id}` not found").into());
                };
                if let Some(title) = args["title"].as_str().map(str::trim).filter(|s| !s.is_empty())
                {
                    item.title = title.to_owned();
                }
                if let Some(status) = args["status"].as_str() {
                    item.status = TodoStatus::parse(status)?;
                }
                if let Some(note) = args["note"].as_str() {
                    let trimmed = note.trim();
                    item.note = (!trimmed.is_empty()).then(|| trimmed.to_owned());
                }
                if let Some(verified) = args["verified"].as_bool() {
                    item.verified = verified;
                }
                true
            }
            "remove" => {
                let id = args["id"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or("todo(action=\"remove\") requires `id`")?;
                let before = self.items.len();
                self.items.retain(|i| i.id != id);
                if self.items.len() == before {
                    return Err(format!("Todo item `{id}` not found").into());
                }
                true
            }
            other => {
                return Err(format!(
                    "Unknown todo action `{other}` (expected list, set, add, update, remove, or clear)"
                )
                .into());
            }
        };
        Ok((self.format_summary(), mutated))
    }

    pub fn format_summary(&self) -> String {
        if self.items.is_empty() {
            return "Todo list is empty.".to_owned();
        }
        let done = self
            .items
            .iter()
            .filter(|i| i.status == TodoStatus::Done)
            .count();
        let mut lines = vec![format!("Todos ({done}/{} done):", self.items.len())];
        for item in &self.items {
            let v_tag = if item.status == TodoStatus::Done && item.verified {
                " [verified]"
            } else {
                ""
            };
            let note = item
                .note
                .as_deref()
                .map(|n| format!(" — {n}"))
                .unwrap_or_default();
            lines.push(format!(
                "  {} [{}] {}{v_tag}{note}",
                item.status.icon(),
                item.id,
                item.title
            ));
        }
        lines.join("\n")
    }

    /// Compact inline status rows rendered above the editor when there are
    /// active (unfinished) todos or an active `/goal`.
    pub fn panel_lines(&self, goal: Option<&GoalState>) -> Vec<String> {
        let active = self
            .items
            .iter()
            .any(|i| matches!(i.status, TodoStatus::Pending | TodoStatus::InProgress));
        if !active && goal.is_none() {
            return Vec::new();
        }
        let mut rows = Vec::new();
        let done = self
            .items
            .iter()
            .filter(|i| i.status == TodoStatus::Done)
            .count();
        let total = self.items.len();
        if let Some(g) = goal {
            let header = if total > 0 {
                format!(
                    " ◆ Goal ({done}/{total} done · step {}/{}): {}",
                    g.continuations_used + 1,
                    g.max_continuations + 1,
                    g.objective
                )
            } else {
                format!(
                    " ◆ Goal (step {}/{}): {}",
                    g.continuations_used + 1,
                    g.max_continuations + 1,
                    g.objective
                )
            };
            rows.push(header);
        } else {
            let current = self
                .items
                .iter()
                .find(|i| i.status == TodoStatus::InProgress)
                .or_else(|| self.items.iter().find(|i| i.status == TodoStatus::Pending));
            if let Some(item) = current {
                rows.push(format!(
                    " ☑ Todos ({done}/{total}): {} {}",
                    item.status.icon(),
                    item.title
                ));
            }
        }
        if total > 0 && total <= 5 {
            for item in &self.items {
                let v = if item.status == TodoStatus::Done && item.verified {
                    " ✓"
                } else {
                    ""
                };
                rows.push(format!("   {} [{}] {}{v}", item.status.icon(), item.id, item.title));
            }
        }
        rows
    }
}

// ---------------------------------------------------------------------------
// /goal Verified Completion Loop
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct GoalState {
    pub objective: String,
    pub max_continuations: usize,
    pub continuations_used: usize,
    pub verification_requested: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GoalDecision {
    Continue(String),
    Complete,
}

impl GoalState {
    pub fn new(objective: String, max_continuations: usize) -> Self {
        Self {
            objective,
            max_continuations: max_continuations.clamp(1, 50),
            continuations_used: 0,
            verification_requested: false,
        }
    }

    pub fn initial_prompt(&self) -> String {
        format!(
            "[Goal Mode Active]\nObjective: {}\n\nWork autonomously until this goal is genuinely achieved and verified:\n1. Break the objective into concrete tasks using the `todo` tool (`action: \"set\"`).\n2. Execute each task thoroughly and update statuses as you go.\n3. Before finishing, run real verification (tests, commands, or checks) for every completed task and mark each `status: \"done\", verified: true` with a brief verification `note`.\n4. Only conclude once every task is verified complete (or clearly marked `blocked` with an explanation).",
            self.objective
        )
    }

    /// Decide whether the harness should inject another continuation turn before
    /// letting the `/goal` run settle.
    pub fn evaluate_before_settle(&mut self, todos: &TodoList) -> GoalDecision {
        if self.continuations_used >= self.max_continuations {
            return GoalDecision::Complete;
        }
        let unfinished: Vec<&TodoItem> = todos
            .items
            .iter()
            .filter(|i| matches!(i.status, TodoStatus::Pending | TodoStatus::InProgress))
            .collect();
        if !unfinished.is_empty() {
            self.continuations_used += 1;
            let list = unfinished
                .iter()
                .map(|i| format!("- [{}] ({}) {}", i.id, i.status.as_str(), i.title))
                .collect::<Vec<_>>()
                .join("\n");
            return GoalDecision::Continue(format!(
                "Goal mode check ({}/{}): the following tasks are still incomplete:\n{list}\n\nContinue working through them, verify each result, and update the `todo` tool (`status: \"done\", verified: true, note: \"...\"`) before concluding.",
                self.continuations_used, self.max_continuations
            ));
        }

        let unverified: Vec<&TodoItem> = todos
            .items
            .iter()
            .filter(|i| i.status == TodoStatus::Done && !i.verified)
            .collect();
        if !self.verification_requested && (!unverified.is_empty() || todos.items.is_empty()) {
            self.verification_requested = true;
            self.continuations_used += 1;
            if todos.items.is_empty() {
                return GoalDecision::Continue(format!(
                    "Goal mode verification ({}/{}): no tasks were tracked in `todo` yet for \"{}\". Confirm all requirements are satisfied with concrete checks, record them via `todo`, or summarize your verified result.",
                    self.continuations_used, self.max_continuations, self.objective
                ));
            }
            let list = unverified
                .iter()
                .map(|i| format!("- [{}] {}", i.id, i.title))
                .collect::<Vec<_>>()
                .join("\n");
            return GoalDecision::Continue(format!(
                "Goal mode final verification ({}/{}): please double-check and verify these completed tasks before stopping:\n{list}\n\nRun any remaining checks/tests, then mark each verified via `todo(action: \"update\", id: \"...\", verified: true, note: \"...\")` and give your final summary.",
                self.continuations_used, self.max_continuations
            ));
        }

        GoalDecision::Complete
    }
}

// ---------------------------------------------------------------------------
// /loop & cron_* In-Session Scheduler
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScheduleSpec {
    IntervalMs(u64),
    Cron(CronExpr),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CronExpr {
    pub raw: String,
    minutes: Vec<u8>,   // 0..=59
    hours: Vec<u8>,     // 0..=23
    doms: Vec<u8>,      // 1..=31
    months: Vec<u8>,    // 1..=12
    dows: Vec<u8>,      // 0..=6 (0 = Sunday)
}

impl ScheduleSpec {
    pub fn parse(raw: &str) -> Result<Self, Error> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("Schedule cannot be empty (use e.g. `5m`, `30s`, `2h`, or `*/5 * * * *`)".into());
        }
        if let Some(ms) = parse_interval_ms(trimmed) {
            if ms < 5_000 {
                return Err("Minimum loop interval is 5s".into());
            }
            return Ok(Self::IntervalMs(ms));
        }
        let expr = CronExpr::parse(trimmed)?;
        Ok(Self::Cron(expr))
    }

    pub fn next_fire_ms(&self, after_ms: u64) -> u64 {
        match self {
            Self::IntervalMs(step) => after_ms.saturating_add(*step),
            Self::Cron(expr) => expr.next_fire_ms(after_ms),
        }
    }
}

pub fn parse_interval_ms(raw: &str) -> Option<u64> {
    let s = raw.trim().to_ascii_lowercase();
    if s.len() < 2 {
        return None;
    }
    let (num_part, mult_ms) = if let Some(n) = s.strip_suffix("ms") {
        (n, 1u64)
    } else if let Some(n) = s.strip_suffix('s') {
        (n, 1_000u64)
    } else if let Some(n) = s.strip_suffix('m') {
        (n, 60_000u64)
    } else if let Some(n) = s.strip_suffix('h') {
        (n, 3_600_000u64)
    } else if let Some(n) = s.strip_suffix('d') {
        (n, 86_400_000u64)
    } else {
        return None;
    };
    let n: u64 = num_part.parse().ok()?;
    if n == 0 {
        return None;
    }
    n.checked_mul(mult_ms)
}

fn parse_cron_field(field: &str, min: u8, max: u8, allow_sunday_7: bool) -> Result<Vec<u8>, Error> {
    let mut vals = Vec::new();
    for part in field.split(',') {
        let part = part.trim();
        if part.is_empty() {
            return Err(format!("Empty segment in cron field `{field}`").into());
        }
        let (range_part, step) = match part.split_once('/') {
            Some((r, s)) => {
                let step: u8 = s
                    .parse()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| format!("Invalid cron step `{s}` in `{field}`"))?;
                (r, step)
            }
            None => (part, 1u8),
        };
        let (start, end) = if range_part == "*" {
            (min, max)
        } else if let Some((a, b)) = range_part.split_once('-') {
            let a = parse_cron_num(a, min, max, allow_sunday_7)?;
            let b = parse_cron_num(b, min, max, allow_sunday_7)?;
            if a > b {
                return Err(format!("Invalid cron range `{range_part}`").into());
            }
            (a, b)
        } else {
            let v = parse_cron_num(range_part, min, max, allow_sunday_7)?;
            if part.contains('/') {
                (v, max)
            } else {
                (v, v)
            }
        };
        let mut cur = start;
        while cur <= end {
            let normalized = if allow_sunday_7 && cur == 7 { 0 } else { cur };
            if !vals.contains(&normalized) {
                vals.push(normalized);
            }
            match cur.checked_add(step) {
                Some(next) => cur = next,
                None => break,
            }
        }
    }
    vals.sort_unstable();
    if vals.is_empty() {
        return Err(format!("Cron field `{field}` matched no values").into());
    }
    Ok(vals)
}

fn parse_cron_num(s: &str, min: u8, max: u8, allow_sunday_7: bool) -> Result<u8, Error> {
    let upper = if allow_sunday_7 { 7 } else { max };
    let v: u8 = s
        .parse()
        .map_err(|_| format!("Invalid cron number `{s}`"))?;
    if v < min || v > upper {
        return Err(format!("Cron value `{v}` out of range {min}..={upper}").into());
    }
    Ok(v)
}

/// Convert Unix epoch seconds (UTC) into `(year, month 1..=12, day 1..=31, hour 0..=23, min 0..=59, dow 0=Sun..=6)`.
fn utc_components(secs: u64) -> (u64, u8, u8, u8, u8, u8) {
    let days_since_epoch = secs / 86_400;
    let dow = ((days_since_epoch + 4) % 7) as u8; // 1970-01-01 was Thursday (4)
    let days = days_since_epoch + 719_468;
    let era = days / 146_097;
    let doe = days % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u8;
    let year = yoe + era * 400 + u64::from(month <= 2);
    let hour = ((secs / 3600) % 24) as u8;
    let min = ((secs / 60) % 60) as u8;
    (year, month, day, hour, min, dow)
}

impl CronExpr {
    pub fn parse(raw: &str) -> Result<Self, Error> {
        let fields: Vec<&str> = raw.split_whitespace().collect();
        if fields.len() != 5 {
            return Err(format!(
                "Invalid schedule `{raw}`: use an interval like `5m`/`30s`/`2h` or a 5-field cron expression like `*/5 * * * *`"
            )
            .into());
        }
        Ok(Self {
            raw: raw.trim().to_owned(),
            minutes: parse_cron_field(fields[0], 0, 59, false)?,
            hours: parse_cron_field(fields[1], 0, 23, false)?,
            doms: parse_cron_field(fields[2], 1, 31, false)?,
            months: parse_cron_field(fields[3], 1, 12, false)?,
            dows: parse_cron_field(fields[4], 0, 6, true)?,
        })
    }

    pub fn matches_secs(&self, secs: u64) -> bool {
        let (_, month, day, hour, min, dow) = utc_components(secs);
        self.minutes.binary_search(&min).is_ok()
            && self.hours.binary_search(&hour).is_ok()
            && self.doms.binary_search(&day).is_ok()
            && self.months.binary_search(&month).is_ok()
            && self.dows.binary_search(&dow).is_ok()
    }

    /// Find the next matching minute strictly after `after_ms` (capped at 366 days).
    pub fn next_fire_ms(&self, after_ms: u64) -> u64 {
        let start_min = (after_ms / 60_000) + 1;
        let max_steps = 366 * 24 * 60u64;
        for step in 0..max_steps {
            let candidate_secs = (start_min + step) * 60;
            if self.matches_secs(candidate_secs) {
                return candidate_secs * 1_000;
            }
        }
        after_ms.saturating_add(60_000)
    }
}

#[derive(Clone, Debug)]
pub struct CronJob {
    pub id: String,
    pub name: Option<String>,
    pub schedule_raw: String,
    pub spec: ScheduleSpec,
    pub prompt: String,
    pub enabled: bool,
    pub runs: usize,
    pub max_runs: Option<usize>,
    pub next_fire_ms: u64,
    pub created_ms: u64,
}

impl CronJob {
    pub fn to_json(&self, now_ms: u64) -> Value {
        let in_secs = self.next_fire_ms.saturating_sub(now_ms) / 1000;
        let mut obj = object! {
            id: self.id.as_str(),
            schedule: self.schedule_raw.as_str(),
            prompt: self.prompt.as_str(),
            enabled: self.enabled,
            runs: self.runs,
            nextFireMs: self.next_fire_ms,
            nextFireInSeconds: in_secs,
        };
        if let Some(name) = &self.name {
            obj["name"] = name.as_str().into();
        }
        if let Some(max) = self.max_runs {
            obj["maxRuns"] = max.into();
        }
        obj
    }
}

#[derive(Default, Debug)]
pub struct CronScheduler {
    jobs: BTreeMap<String, CronJob>,
    next_seq: usize,
}

impl CronScheduler {
    pub fn create(
        &mut self,
        schedule_raw: &str,
        prompt: &str,
        name: Option<String>,
        max_runs: Option<usize>,
        now_ms: u64,
    ) -> Result<CronJob, Error> {
        let prompt = prompt.trim();
        if prompt.is_empty() {
            return Err("Scheduled prompt cannot be empty".into());
        }
        let spec = ScheduleSpec::parse(schedule_raw)?;
        self.next_seq += 1;
        let id = format!("cron-{}", self.next_seq);
        let job = CronJob {
            id: id.clone(),
            name: name.filter(|s| !s.trim().is_empty()),
            schedule_raw: schedule_raw.trim().to_owned(),
            next_fire_ms: spec.next_fire_ms(now_ms),
            spec,
            prompt: prompt.to_owned(),
            enabled: true,
            runs: 0,
            max_runs: max_runs.filter(|n| *n > 0),
            created_ms: now_ms,
        };
        self.jobs.insert(id, job.clone());
        Ok(job)
    }

    pub fn update(
        &mut self,
        id: &str,
        schedule_raw: Option<&str>,
        prompt: Option<&str>,
        enabled: Option<bool>,
        max_runs: Option<usize>,
        now_ms: u64,
    ) -> Result<CronJob, Error> {
        let Some(job) = self.jobs.get_mut(id) else {
            return Err(format!("Cron job `{id}` not found").into());
        };
        if let Some(raw) = schedule_raw {
            let spec = ScheduleSpec::parse(raw)?;
            job.schedule_raw = raw.trim().to_owned();
            job.next_fire_ms = spec.next_fire_ms(now_ms);
            job.spec = spec;
        }
        if let Some(p) = prompt {
            let p = p.trim();
            if p.is_empty() {
                return Err("Scheduled prompt cannot be empty".into());
            }
            job.prompt = p.to_owned();
        }
        if let Some(en) = enabled {
            job.enabled = en;
            if en && job.next_fire_ms <= now_ms {
                job.next_fire_ms = job.spec.next_fire_ms(now_ms);
            }
        }
        if let Some(max) = max_runs {
            job.max_runs = (max > 0).then_some(max);
        }
        Ok(job.clone())
    }

    pub fn delete(&mut self, id: &str) -> Result<usize, Error> {
        if id.eq_ignore_ascii_case("all") {
            let n = self.jobs.len();
            self.jobs.clear();
            return Ok(n);
        }
        if self.jobs.remove(id).is_some() {
            Ok(1)
        } else {
            Err(format!("Cron job `{id}` not found").into())
        }
    }

    pub fn list(&self) -> Vec<CronJob> {
        self.jobs.values().cloned().collect()
    }

    pub fn is_empty(&self) -> bool {
        self.jobs.is_empty()
    }

    pub fn has_due(&self, now_ms: u64) -> bool {
        self.jobs
            .values()
            .any(|j| j.enabled && j.next_fire_ms <= now_ms)
    }

    /// Pop the next due enabled job at `now_ms`, advancing its `next_fire_ms`
    /// (and removing it if `max_runs` is reached).
    pub fn pop_due(&mut self, now_ms: u64) -> Option<(String, String)> {
        let due_id = self
            .jobs
            .values()
            .filter(|j| j.enabled && j.next_fire_ms <= now_ms)
            .min_by_key(|j| j.next_fire_ms)
            .map(|j| j.id.clone())?;
        let (prompt, expired) = {
            let job = self.jobs.get_mut(&due_id)?;
            job.runs += 1;
            let expired = job.max_runs.is_some_and(|max| job.runs >= max);
            if !expired {
                job.next_fire_ms = job.spec.next_fire_ms(now_ms);
            }
            (job.prompt.clone(), expired)
        };
        if expired {
            self.jobs.remove(&due_id);
        }
        Some((due_id, prompt))
    }

    pub fn format_list(&self, now_ms: u64) -> String {
        if self.jobs.is_empty() {
            return "No active in-session loops / cron jobs.".to_owned();
        }
        let mut lines = vec![format!("Active loops ({}):", self.jobs.len())];
        for job in self.jobs.values() {
            let state = if job.enabled { "active" } else { "paused" };
            let in_s = job.next_fire_ms.saturating_sub(now_ms) / 1000;
            let max_str = job
                .max_runs
                .map(|m| format!("/{m}"))
                .unwrap_or_default();
            let label = job
                .name
                .as_deref()
                .map(|n| format!(" ({n})"))
                .unwrap_or_default();
            lines.push(format!(
                "  • {}{label} [{} · {state} · runs {}{max_str} · next in {}s]: {}",
                job.id, job.schedule_raw, job.runs, in_s, job.prompt
            ));
        }
        lines.join("\n")
    }
}

// ---------------------------------------------------------------------------
// Tool Definitions & Helpers
// ---------------------------------------------------------------------------

pub(crate) fn is_tasks_loop_tool(name: &str) -> bool {
    matches!(
        name,
        "todo" | "cron_create" | "cron_list" | "cron_update" | "cron_delete"
    )
}

pub(crate) fn tool_definitions() -> Vec<Value> {
    vec![
        object! {
            "type": "function",
            function: {
                name: "todo",
                description: "Manage the session task checklist (persisted across /resume, /fork, and /reload-app). Use `set` to replace the plan, `add` to append a task, `update` to change status (`pending`, `in_progress`, `done`, `blocked`) or mark `verified: true` with a verification `note`, `remove` to drop a task, `clear` to empty, or `list` to inspect.",
                parameters: {
                    "type": "object",
                    properties: {
                        action: {
                            "type": "string",
                            "enum": ["list", "set", "add", "update", "remove", "clear"],
                            description: "Checklist operation (default: list)."
                        },
                        items: {
                            "type": "array",
                            description: "Full task list for `action: \"set\"`.",
                            items: {
                                "type": "object",
                                properties: {
                                    id: { "type": "string" },
                                    title: { "type": "string" },
                                    status: { "type": "string", "enum": ["pending", "in_progress", "done", "blocked"] },
                                    note: { "type": "string" },
                                    verified: { "type": "boolean" }
                                },
                                required: ["title"]
                            }
                        },
                        id: { "type": "string", description: "Task ID for `update` or `remove` (e.g. `t1`)." },
                        title: { "type": "string", description: "Task title for `add` or `update`." },
                        status: { "type": "string", "enum": ["pending", "in_progress", "done", "blocked"] },
                        note: { "type": "string", description: "Optional verification evidence or blocker note." },
                        verified: { "type": "boolean", description: "Whether completion has been verified with checks/tests." }
                    },
                    required: ["action"]
                }
            }
        },
        object! {
            "type": "function",
            function: {
                name: "cron_create",
                description: "Schedule a recurring in-session prompt using an interval (`30s`, `5m`, `2h`) or 5-field UTC cron expression (`*/5 * * * *`). Fires automatically while the Typo session is idle.",
                parameters: {
                    "type": "object",
                    properties: {
                        schedule: { "type": "string", description: "Interval (`30s`, `5m`, `2h`) or 5-field cron (`*/5 * * * *`). Minimum interval is 5s." },
                        prompt: { "type": "string", description: "Prompt instruction to execute on each tick." },
                        name: { "type": "string", description: "Optional human-readable label for the schedule." },
                        max_runs: { "type": "integer", description: "Optional maximum number of executions before auto-deleting." }
                    },
                    required: ["schedule", "prompt"]
                }
            }
        },
        object! {
            "type": "function",
            function: {
                name: "cron_list",
                description: "List all active and paused in-session `/loop` / cron schedules with next fire countdowns.",
                parameters: {
                    "type": "object",
                    properties: {}
                }
            }
        },
        object! {
            "type": "function",
            function: {
                name: "cron_update",
                description: "Update an existing in-session cron schedule's expression, prompt, enabled state, or max_runs.",
                parameters: {
                    "type": "object",
                    properties: {
                        id: { "type": "string", description: "Cron job ID (e.g. `cron-1`)." },
                        schedule: { "type": "string", description: "New interval or 5-field cron expression." },
                        prompt: { "type": "string", description: "New prompt instruction." },
                        enabled: { "type": "boolean", description: "Pause (`false`) or resume (`true`) the job." },
                        max_runs: { "type": "integer", description: "New max_runs limit (`0` removes the cap)." }
                    },
                    required: ["id"]
                }
            }
        },
        object! {
            "type": "function",
            function: {
                name: "cron_delete",
                description: "Delete an in-session cron job by ID, or pass `id: \"all\"` to remove all scheduled jobs.",
                parameters: {
                    "type": "object",
                    properties: {
                        id: { "type": "string", description: "Cron job ID (e.g. `cron-1`) or `all`." }
                    },
                    required: ["id"]
                }
            }
        },
    ]
}

/// Parse `/loop <schedule> <prompt>` where `<schedule>` is either an interval
/// token (`5m`, `30s`, `2h`) or a 5-field cron expression (`*/5 * * * *`).
pub(crate) fn parse_loop_command(arg: &str) -> Result<(String, String), Error> {
    let trimmed = arg.trim();
    if trimmed.is_empty() {
        return Err("Usage: /loop <5m | */5 * * * *> <prompt> | /loop list | /loop delete <id|all>".into());
    }
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    // Single-token interval form: `<interval> <prompt...>`
    if parse_interval_ms(tokens[0]).is_some() {
        let rest = trimmed[tokens[0].len()..].trim();
        if rest.is_empty() {
            return Err("Missing prompt after loop interval (e.g. `/loop 5m check git status`)".into());
        }
        return Ok((tokens[0].to_owned(), rest.to_owned()));
    }
    // 5-field cron form: `<m> <h> <dom> <mon> <dow> <prompt...>`
    if tokens.len() >= 6 {
        let expr = tokens[..5].join(" ");
        if CronExpr::parse(&expr).is_ok() {
            let prompt = tokens[5..].join(" ");
            return Ok((expr, prompt));
        }
    }
    Err(format!(
        "Could not parse loop schedule from `{trimmed}`. Use `/loop 5m <prompt>` or `/loop */5 * * * * <prompt>`."
    )
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn todo_crud_and_session_restore_roundtrip() {
        let mut list = TodoList::default();
        let (summary, mutated) = list
            .execute(&object! {
                action: "set",
                items: [
                    { title: "Inspect bug", status: "in_progress" },
                    { title: "Write fix", status: "pending" }
                ]
            })
            .unwrap();
        assert!(mutated);
        assert!(summary.contains("0/2 done"), "{summary}");

        let (_, mutated) = list
            .execute(&object! {
                action: "update",
                id: "t1",
                status: "done",
                verified: true,
                note: "reproduced with unit test"
            })
            .unwrap();
        assert!(mutated);

        let entry = object! {
            "type": "custom",
            customType: TODO_CUSTOM_TYPE,
            data: list.to_json()
        };
        let mut restored = TodoList::default();
        restored.restore_from_entries(std::iter::once(&entry));
        assert_eq!(restored.items.len(), 2);
        assert_eq!(restored.items[0].status, TodoStatus::Done);
        assert!(restored.items[0].verified);
        assert_eq!(
            restored.items[0].note.as_deref(),
            Some("reproduced with unit test")
        );
    }

    #[test]
    fn goal_gate_continues_until_all_tasks_verified_or_capped() {
        let mut list = TodoList::default();
        list.execute(&object! {
            action: "set",
            items: [{ title: "Ship feature", status: "in_progress" }]
        })
        .unwrap();

        let mut goal = GoalState::new("Ship feature safely".into(), 3);
        // 1) Incomplete task triggers continuation
        match goal.evaluate_before_settle(&list) {
            GoalDecision::Continue(msg) => assert!(msg.contains("Ship feature"), "{msg}"),
            GoalDecision::Complete => panic!("should continue while task is in_progress"),
        }

        // 2) Done but unverified triggers verification pass
        list.execute(&object! { action: "update", id: "t1", status: "done" })
            .unwrap();
        match goal.evaluate_before_settle(&list) {
            GoalDecision::Continue(msg) => assert!(msg.contains("verify"), "{msg}"),
            GoalDecision::Complete => panic!("should require verification pass"),
        }

        // 3) Verified task allows clean settlement
        list.execute(&object! {
            action: "update",
            id: "t1",
            status: "done",
            verified: true,
            note: "cargo test passed"
        })
        .unwrap();
        assert_eq!(goal.evaluate_before_settle(&list), GoalDecision::Complete);
    }

    #[test]
    fn cron_scheduler_parses_intervals_and_five_field_cron_and_fires_on_time() {
        let mut sched = CronScheduler::default();
        let now = 1_700_000_000_000u64;
        let job = sched
            .create("30s", "check ci", Some("ci-watch".into()), Some(2), now)
            .unwrap();
        assert_eq!(job.id, "cron-1");
        assert_eq!(job.next_fire_ms, now + 30_000);

        // Not due yet
        assert!(sched.pop_due(now + 29_999).is_none());
        // First fire
        let (id, prompt) = sched.pop_due(now + 30_000).unwrap();
        assert_eq!(id, "cron-1");
        assert_eq!(prompt, "check ci");
        // Second fire reaches max_runs=2 and auto-removes
        let (id2, _) = sched.pop_due(now + 60_000).unwrap();
        assert_eq!(id2, "cron-1");
        assert!(sched.is_empty());

        // 5-field cron expression
        let expr = CronExpr::parse("*/15 * * * *").unwrap();
        let t0 = 1_700_000_000_000u64; // 2023-11-14 22:13:20 UTC
        let next = expr.next_fire_ms(t0);
        assert_eq!((next / 60_000) % 15, 0);
        assert!(next > t0);

        // /loop command parsing
        let (s1, p1) = parse_loop_command("5m check PRs").unwrap();
        assert_eq!(s1, "5m");
        assert_eq!(p1, "check PRs");
        let (s2, p2) = parse_loop_command("*/10 * * * * run health check").unwrap();
        assert_eq!(s2, "*/10 * * * *");
        assert_eq!(p2, "run health check");
    }
}
