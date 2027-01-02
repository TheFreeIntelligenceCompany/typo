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
        // `text` is the Freepi todo tool's name for the task title.
        let title = v["title"]
            .as_str()
            .or_else(|| v["text"].as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("Todo item requires a non-empty `title`")?
            .to_owned();
        let id = v["id"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| v["id"].as_u64().map(|n| n.to_string()))
            .unwrap_or(fallback_id);
        let status = match v["status"].as_str() {
            Some(s) => TodoStatus::parse(s)?,
            None => match v["done"].as_bool().or_else(|| v["completed"].as_bool()) {
                Some(true) => TodoStatus::Done,
                Some(false) | None => TodoStatus::Pending,
            },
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
    /// Titles listed before the goal began; the rest is the goal's own.
    before_goal: Vec<String>,
    /// A goal the user cancelled, until the model has been told.
    cancelled_goal: Option<String>,
}

pub(crate) const NO_GOAL: &str = "No goal yet. Start one with /goal <objective>.";

/// The user cancels the goal: its task list goes with it, and the model hears of it once.
pub(crate) fn cancel_goal(
    todos: &std::sync::Mutex<TodoList>,
    goal: &std::sync::Mutex<Option<GoalState>>,
) -> bool {
    // Lock order everywhere: todos, then goal (the editor draws both).
    let mut todos = todos.lock().unwrap();
    let Some(goal) = goal.lock().unwrap().take() else { return false };
    let before = std::mem::take(&mut todos.before_goal);
    todos.items.retain(|item| before.contains(&item.title));
    todos.cancelled_goal = Some(goal.objective);
    true
}

/// The `id` argument for `update`/`toggle`/`remove`: a string id or a
/// non-negative integer (`1` resolves like `"t1"`/`"1"`, Freepi-style).
fn todo_id_arg(args: &Value, action: &str) -> Result<String, Error> {
    if let Some(id) = args["id"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Ok(id.to_owned());
    }
    if let Some(n) = args["id"].as_u64() {
        return Ok(n.to_string());
    }
    Err(format!("todo(action=\"{action}\") requires `id`").into())
}

impl TodoList {
    /// Map a caller-supplied id onto an existing item's stable id: a bare
    /// integer `N` also addresses a generated `tN`. Exact IDs always win.
    fn resolve_id(&self, id: &str) -> Option<String> {
        if self.items.iter().any(|i| i.id == id) {
            return Some(id.to_owned());
        }
        let generated = format!("t{}", id.parse::<u64>().ok()?);
        self.items.iter().any(|i| i.id == generated).then_some(generated)
    }

    fn next_id(&mut self) -> String {
        loop {
            self.next_seq += 1;
            let candidate = format!("t{}", self.next_seq);
            if !self.items.iter().any(|i| i.id == candidate) {
                return candidate;
            }
        }
    }

    pub(crate) fn remember_before_goal(&mut self) {
        self.before_goal = self.items.iter().map(|item| item.title.clone()).collect();
        // A new goal replaces the notice about an old one, which would read as cancelling it.
        self.cancelled_goal = None;
    }

    /// What to tell the model about a cancelled goal, once.
    pub(crate) fn take_cancel_notice(&mut self) -> Option<String> {
        self.cancelled_goal.take().map(|objective| {
            format!("The user cancelled the goal \"{objective}\". Do not resume it or its tasks, even when a later message is scheduled or automatic.")
        })
    }

    pub fn to_json(&self) -> Value {
        let mut arr = array![];
        for item in &self.items {
            let _ = arr.push(item.to_json());
        }
        let mut json = object! { items: arr };
        if let Some(goal) = &self.cancelled_goal {
            json["cancelledGoal"] = goal.as_str().into();
        }
        json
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
        self.before_goal.clear();
        self.cancelled_goal = None;
        let Some(data) = latest else {
            return;
        };
        self.cancelled_goal = data["cancelledGoal"].as_str().map(str::to_owned);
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
                let mut next: Vec<TodoItem> = Vec::new();
                let mut seen = std::collections::HashSet::new();
                let mut max_seq = 0usize;
                for (idx, raw) in args["items"].members().enumerate() {
                    let fallback = format!("t{}", idx + 1);
                    let mut item = TodoItem::from_json(raw, fallback)?;
                    if !seen.insert(item.id.clone()) {
                        let mut n = next.len() + 1;
                        while !seen.insert(format!("t{n}")) {
                            n += 1;
                        }
                        item.id = format!("t{n}");
                    }
                    if let Some(num) = item.id.strip_prefix('t').and_then(|s| s.parse::<usize>().ok()) {
                        max_seq = max_seq.max(num);
                    }
                    next.push(item);
                }
                self.items = next;
                self.next_seq = max_seq.max(self.items.len());
                true
            }
            "add" => {
                let fallback = self.next_id();
                let mut item = TodoItem::from_json(args, fallback)?;
                if self.items.iter().any(|existing| existing.id == item.id) {
                    item.id = self.next_id();
                } else if let Some(num) = item.id.strip_prefix('t').and_then(|s| s.parse::<usize>().ok()) {
                    self.next_seq = self.next_seq.max(num);
                }
                self.items.push(item);
                true
            }
            "update" => {
                if args["items"].is_array() {
                    if args["items"].is_empty() {
                        return Err("todo(action=\"update\") `items` array cannot be empty".into());
                    }
                    for raw_item in args["items"].members() {
                        self.apply_update(raw_item, "update")?;
                    }
                } else {
                    self.apply_update(args, "update")?;
                }
                true
            }
            "complete" | "done" | "finish" | "check" => {
                let ids: Vec<String> = if args["ids"].is_array() {
                    args["ids"]
                        .members()
                        .filter_map(|v| {
                            v.as_str()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_owned)
                                .or_else(|| v.as_u64().map(|n| n.to_string()))
                        })
                        .collect()
                } else {
                    vec![todo_id_arg(args, &action)?]
                };
                if ids.is_empty() {
                    return Err(format!("todo(action=\"{action}\") requires `id` or `ids`").into());
                }
                for raw in ids {
                    let Some(id) = self.resolve_id(&raw) else {
                        return Err(format!("Todo item `{raw}` not found").into());
                    };
                    if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
                        item.status = TodoStatus::Done;
                        if let Some(note) = args["note"].as_str() {
                            let trimmed = note.trim();
                            item.note = (!trimmed.is_empty()).then(|| trimmed.to_owned());
                        }
                        if let Some(verified) = args["verified"].as_bool() {
                            item.verified = verified;
                        }
                    }
                }
                true
            }
            "toggle" => {
                let raw = todo_id_arg(args, "toggle")?;
                let Some(id) = self.resolve_id(&raw) else {
                    return Err(format!("Todo item `{raw}` not found").into());
                };
                let Some(item) = self.items.iter_mut().find(|i| i.id == id) else {
                    return Err(format!("Todo item `{raw}` not found").into());
                };
                if item.status == TodoStatus::Done {
                    // Reopen: back to pending with its verification reset.
                    item.status = TodoStatus::Pending;
                    item.verified = false;
                } else {
                    item.status = TodoStatus::Done;
                }
                true
            }
            "remove" => {
                let raw = todo_id_arg(args, "remove")?;
                let Some(id) = self.resolve_id(&raw) else {
                    return Err(format!("Todo item `{raw}` not found").into());
                };
                self.items.retain(|i| i.id != id);
                true
            }
            other => {
                return Err(format!(
                    "Unknown todo action `{other}` (expected list, set, add, update, toggle, remove, or clear)"
                )
                .into());
            }
        };
        Ok((self.format_summary(), mutated))
    }

    fn apply_update(&mut self, args: &Value, action: &str) -> Result<(), Error> {
        let raw = todo_id_arg(args, action)?;
        let Some(id) = self.resolve_id(&raw) else {
            return Err(format!("Todo item `{raw}` not found").into());
        };
        let Some(item) = self.items.iter_mut().find(|i| i.id == id) else {
            return Err(format!("Todo item `{raw}` not found").into());
        };
        let was_done = item.status == TodoStatus::Done;
        if let Some(title) = args["title"]
            .as_str()
            .or_else(|| args["text"].as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            item.title = title.to_owned();
        }
        if let Some(status) = args["status"].as_str() {
            item.status = TodoStatus::parse(status)?;
        } else if let Some(done) = args["done"].as_bool().or_else(|| args["completed"].as_bool()) {
            item.status = if done {
                TodoStatus::Done
            } else {
                TodoStatus::Pending
            };
        }
        if let Some(note) = args["note"].as_str() {
            let trimmed = note.trim();
            item.note = (!trimmed.is_empty()).then(|| trimmed.to_owned());
        }
        if let Some(verified) = args["verified"].as_bool() {
            item.verified = verified;
        }
        // Reopening a finished task voids its verification evidence
        // unless the caller resupplied it in this call.
        if was_done && item.status != TodoStatus::Done && args["verified"].is_null() {
            item.verified = false;
        }
        Ok(())
    }

    /// Compact reminder injected into tool results / post-compaction context when
    /// unfinished todos exist, so the model always sees the exact IDs and keeps
    /// the checklist current.
    pub fn reminder_note(&self) -> Option<String> {
        let unfinished: Vec<&TodoItem> = self
            .items
            .iter()
            .filter(|i| matches!(i.status, TodoStatus::Pending | TodoStatus::InProgress))
            .collect();
        if unfinished.is_empty() {
            return None;
        }
        let done = self
            .items
            .iter()
            .filter(|i| i.status == TodoStatus::Done)
            .count();
        let mut lines = vec![format!(
            "[Active Todos ({done}/{} done) — call `todo` to mark finished items `done` or update statuses:]",
            self.items.len()
        )];
        for item in unfinished {
            lines.push(format!("- [{}] ({}) {}", item.id, item.status.as_str(), item.title));
        }
        Some(lines.join("\n"))
    }

    pub fn format_summary(&self) -> String {
        if self.items.is_empty() {
            return "No todos yet.".to_owned();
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
            let tasks = (total > 0).then(|| format!("{done}/{total} done"));
            let at = tasks.into_iter().chain(g.follow_up()).collect::<Vec<_>>().join(" · ");
            let at = if at.is_empty() { at } else { format!(" ({at})") };
            rows.push(format!(" ◆ Goal{at}: {}", g.objective));
        } else {
            let current = self
                .items
                .iter()
                .find(|i| i.status == TodoStatus::InProgress)
                .or_else(|| self.items.iter().find(|i| i.status == TodoStatus::Pending));
            if total <= 5 {
                // The rows below list every item; naming the current one here too
                // showed a one-item list twice.
                if total > 0 {
                    rows.push(format!(" ☑ Todos ({done}/{total})"));
                }
            } else if let Some(item) = current {
                let in_progress = self
                    .items
                    .iter()
                    .filter(|i| i.status == TodoStatus::InProgress)
                    .count();
                let progress_badge = if in_progress > 1 {
                    format!("{done}/{total} · {in_progress} active")
                } else {
                    format!("{done}/{total}")
                };
                rows.push(format!(
                    " ☑ Todos ({progress_badge}): {} {}",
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
    /// The user denied a tool approval in this prompt: no more automatic follow-ups
    /// until the user sends another message. The goal stays active.
    pub user_stopped: bool,
}

impl GoalState {
    /// `follow-up 2/8`: how often Typo has gone on by itself, once it has.
    pub(crate) fn follow_up(&self) -> Option<String> {
        (self.continuations_used > 0).then(|| format!("follow-up {}/{}", self.continuations_used, self.max_continuations))
    }
}

/// The notice when a goal finishes: tasks reported verified, nothing tracked, or out of
/// follow-up turns. Typo runs no check of its own, so it claims none.
pub fn goal_end_notice(goal: &GoalState, capped: bool, tracked: bool) -> String {
    let objective = crate::session_picker::clipped_ellipsis(goal.objective.trim(), 80);
    if capped {
        format!(
            "Goal mode stopped after {} follow-up turns, its limit: {objective}. To go on, send the same /goal again (↑ brings it back).",
            goal.max_continuations
        )
    } else if tracked {
        format!("Goal complete: {objective}")
    } else {
        format!("Goal mode ended without a task list, so nothing was checked: {objective}")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GoalDecision {
    Continue(String),
    Complete,
    /// Work remains, but the follow-up turn limit is used up.
    Capped,
    /// The user denied a tool approval: wait for the user, keep the goal.
    Paused,
}

/// The objective of a `/goal` initial prompt, so the transcript can show it as one line.
pub(crate) fn goal_objective(prompt: &str) -> Option<&str> {
    // Only the exact generated text: the fixed text before and after the objective
    // must both match, so a pasted look-alike or an objective containing the
    // boundary line is not cut short or hidden.
    let template = GoalState::new(String::new(), 1).initial_prompt();
    let (head, tail) = template.split_once("Objective: ")?;
    let objective = prompt.strip_prefix(head)?.strip_prefix("Objective: ")?.strip_suffix(tail)?;
    (!objective.trim().is_empty()).then_some(objective.trim())
}

/// What Typo sends so that a new agent mode greets the user.
pub(crate) const MODE_KICKOFF: &str = "You have just been activated via /mode. Briefly greet the user according to your instructions and ask how to get started.";
pub(crate) const MODE_KICKOFF_CARRIED: &str = "You have just been activated via /mode with carried-over context. Briefly confirm you are ready and ask how to proceed.";

/// The user typed none of that, so it is never shown as their words. `text` may be flattened;
/// sessions saved before 0.1.38 said `/agent`.
pub(crate) fn mode_label(text: &str) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ").replacen("via /agent", "via /mode", 1);
    (text == MODE_KICKOFF || text == MODE_KICKOFF_CARRIED).then(|| "◆ Agent mode started".to_owned())
}

/// How lists (/resume, /fork, /tree) name a `/goal` initial prompt: `◆ Goal: <objective>`.
pub(crate) fn goal_label(prompt: &str) -> Option<String> {
    if let Some(label) = crate::skills::skill_label(prompt).or_else(|| mode_label(prompt)) {
        return Some(label);
    }
    goal_objective(prompt)
        .map(|objective| format!("◆ Goal: {objective}"))
        .or_else(|| crate::builtin_files::typed_plan(prompt))
}

/// `goal_label` for text already flattened to one line (session lists).
pub(crate) fn goal_label_flat(flat: &str) -> Option<String> {
    if let Some(label) = crate::skills::skill_label(flat).or_else(|| mode_label(flat)) {
        return Some(label);
    }
    if let Some(plan) = crate::builtin_files::typed_plan(flat) {
        return Some(plan);
    }
    let template = GoalState::new(String::new(), 1).initial_prompt();
    let flatten = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let (head, tail) = template.split_once("Objective: ")?;
    let (head, tail) = (flatten(head), flatten(tail));
    let objective = flatten(flat)
        .strip_prefix(&format!("{head} Objective: "))?
        .strip_suffix(&format!(" {tail}"))?
        .to_owned();
    (!objective.is_empty()).then(|| format!("◆ Goal: {objective}"))
}

/// The prompt a due `/loop` job submits. It is not the user replying.
pub(crate) fn loop_tick_prompt(id: &str, prompt: &str) -> String {
    format!("[loop {id}] {prompt}")
}

/// Whether a prompt is the user's own reply, which lifts a Deny's pause on goal
/// follow-ups. A `/loop` tick is not.
// ponytail: matches the `[loop ` prefix, so a typed message starting that way keeps the pause.
pub(crate) fn lifts_goal_pause(text: &str) -> bool {
    !text.starts_with("[loop ")
}

/// `/goal clear` and its aliases, any case, surrounding spaces ignored.
pub fn is_goal_clear(arg: &str) -> bool {
    matches!(arg.trim().to_ascii_lowercase().as_str(), "clear" | "stop" | "off" | "cancel")
}

impl GoalState {
    pub fn new(objective: String, max_continuations: usize) -> Self {
        Self {
            objective,
            max_continuations: max_continuations.clamp(1, 50),
            continuations_used: 0,
            verification_requested: false,
            user_stopped: false,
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
        let asked = self.verification_requested;
        match self.next_step(todos) {
            // A Deny holds back follow-ups, but finished work still completes.
            GoalDecision::Continue(_) if self.user_stopped => {
                self.verification_requested = asked;
                GoalDecision::Paused
            }
            GoalDecision::Continue(_) if self.continuations_used >= self.max_continuations => {
                // Only a nudge that was sent counts as asked.
                self.verification_requested = asked;
                GoalDecision::Capped
            }
            GoalDecision::Continue(nudge) => {
                self.continuations_used += 1;
                GoalDecision::Continue(nudge)
            }
            done => done,
        }
    }

    /// What the goal needs next, before the turn limit is applied. Nudges number
    /// themselves as the next continuation.
    fn next_step(&mut self, todos: &TodoList) -> GoalDecision {
        let unfinished: Vec<&TodoItem> = todos
            .items
            .iter()
            .filter(|i| matches!(i.status, TodoStatus::Pending | TodoStatus::InProgress))
            .collect();
        if !unfinished.is_empty() {
            let list = unfinished
                .iter()
                .map(|i| format!("- [{}] ({}) {}", i.id, i.status.as_str(), i.title))
                .collect::<Vec<_>>()
                .join("\n");
            return GoalDecision::Continue(format!(
                "Goal mode check ({}/{}): the following tasks are still incomplete:\n{list}\n\nContinue working through them, verify each result, and update the `todo` tool (`status: \"done\", verified: true, note: \"...\"`) before concluding.",
                self.continuations_used + 1, self.max_continuations
            ));
        }

        let unverified: Vec<&TodoItem> = todos
            .items
            .iter()
            .filter(|i| i.status == TodoStatus::Done && !i.verified)
            .collect();
        // Unverified work is asked for again until the turn limit; an empty list is asked about once.
        if !unverified.is_empty() || (todos.items.is_empty() && !self.verification_requested) {
            self.verification_requested = true;
            if todos.items.is_empty() {
                return GoalDecision::Continue(format!(
                    "Goal mode verification ({}/{}): no tasks were tracked in `todo` yet for \"{}\". Confirm all requirements are satisfied with concrete checks, record them via `todo`, or summarize your verified result.",
                    self.continuations_used + 1, self.max_continuations, self.objective
                ));
            }
            let list = unverified
                .iter()
                .map(|i| format!("- [{}] {}", i.id, i.title))
                .collect::<Vec<_>>()
                .join("\n");
            return GoalDecision::Continue(format!(
                "Goal mode final verification ({}/{}): please double-check and verify these completed tasks before stopping:\n{list}\n\nRun any remaining checks/tests, then mark each verified via `todo(action: \"update\", id: \"...\", verified: true, note: \"...\")` and give your final summary.",
                self.continuations_used + 1, self.max_continuations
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
    dows: Vec<u8>,
    /// Neither day field starts with `*`, so a day matching either one fires (as cron does).
    either_day: bool,      // 0..=6 (0 = Sunday)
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

    /// The next time in the user's own clock, like `typo cron`: `0 9 * * *` is 9:00 here.
    fn next_local_ms(&self, raw: &str, after_ms: u64) -> u64 {
        crate::automation::next_fire(raw, after_ms).unwrap_or_else(|_| self.next_fire_ms(after_ms))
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

fn is_leap_year(year: u64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

fn days_in_month(year: u64, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => if is_leap_year(year) { 29 } else { 28 },
        _ => 30,
    }
}

fn utc_to_secs(year: u64, month: u8, day: u8, hour: u8, min: u8) -> Option<u64> {
    let y = year.checked_sub(u64::from(month <= 2))?;
    let era = y / 400;
    let yoe = y - era * 400;
    let mp = if month > 2 { u64::from(month - 3) } else { u64::from(month + 9) };
    let doy = (153 * mp + 2) / 5 + u64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era.checked_mul(146_097)?.checked_add(doe)?.checked_sub(719_468)?;
    days.checked_mul(86_400)?
        .checked_add(u64::from(hour) * 3_600)?
        .checked_add(u64::from(min) * 60)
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
        let minutes = parse_cron_field(fields[0], 0, 59, false)?;
        let hours = parse_cron_field(fields[1], 0, 23, false)?;
        let doms = parse_cron_field(fields[2], 1, 31, false)?;
        let months = parse_cron_field(fields[3], 1, 12, false)?;
        let dows = parse_cron_field(fields[4], 0, 6, true)?;
        // Reject impossible calendar dates (e.g. Feb 30/31 or Apr 31) that can never occur.
        let either_day = !fields[2].starts_with('*') && !fields[4].starts_with('*');
        let any_valid_date = either_day || months.iter().any(|&m| {
            let max_day = days_in_month(2024, m); // 2024 is a leap year (allows Feb 29)
            doms.iter().any(|&d| d <= max_day)
        });
        if !any_valid_date {
            return Err(format!(
                "Cron expression `{raw}` matches no valid calendar date"
            )
            .into());
        }
        Ok(Self {
            raw: raw.trim().to_owned(),
            minutes,
            hours,
            doms,
            months,
            dows,
            either_day,
        })
    }

    pub fn matches_secs(&self, secs: u64) -> bool {
        let (_, month, day, hour, min, dow) = utc_components(secs);
        self.minutes.binary_search(&min).is_ok()
            && self.hours.binary_search(&hour).is_ok()
            && self.months.binary_search(&month).is_ok()
            && self.matches_day(day, dow)
    }

    fn matches_day(&self, day: u8, dow: u8) -> bool {
        let date = self.doms.binary_search(&day).is_ok();
        let weekday = self.dows.binary_search(&dow).is_ok();
        if self.either_day { date || weekday } else { date && weekday }
    }

    /// Find the next matching minute strictly after `after_ms` using direct
    /// calendar jumping (handles multi-year leap cycles in microseconds and
    /// never overflows near `u64::MAX`).
    pub fn next_fire_ms(&self, after_ms: u64) -> u64 {
        let Some(start_secs) = (after_ms / 60_000)
            .checked_add(1)
            .and_then(|m| m.checked_mul(60))
        else {
            return after_ms.saturating_add(60_000);
        };
        let (mut year, mut month, mut day, mut hour, mut min, _) = utc_components(start_secs);
        let max_year = year.saturating_add(28);
        while year <= max_year {
            // Advance month
            let Some(&next_m) = self.months.iter().find(|&&m| m >= month) else {
                year = year.saturating_add(1);
                month = 1;
                day = 1;
                hour = 0;
                min = 0;
                continue;
            };
            if next_m != month {
                month = next_m;
                day = 1;
                hour = 0;
                min = 0;
            }
            // Advance day within month
            let Some(first_secs) = utc_to_secs(year, month, 1, 0, 0) else {
                return after_ms.saturating_add(60_000);
            };
            let first_dow = first_secs / 86_400 + 4;
            let dim = days_in_month(year, month);
            let next_d = (day..=dim).find(|&d| {
                self.matches_day(d, ((first_dow + u64::from(d) - 1) % 7) as u8)
            });
            let Some(next_d) = next_d else {
                month += 1;
                if month > 12 {
                    year = year.saturating_add(1);
                    month = 1;
                }
                day = 1;
                hour = 0;
                min = 0;
                continue;
            };
            if next_d != day {
                day = next_d;
                hour = 0;
                min = 0;
            }
            // Advance hour
            let Some(&next_h) = self.hours.iter().find(|&&h| h >= hour) else {
                day += 1;
                if day > dim {
                    day = 1;
                    month += 1;
                    if month > 12 {
                        year = year.saturating_add(1);
                        month = 1;
                    }
                }
                hour = 0;
                min = 0;
                continue;
            };
            if next_h != hour {
                hour = next_h;
                min = 0;
            }
            // Advance minute
            let Some(&next_min) = self.minutes.iter().find(|&&m| m >= min) else {
                hour += 1;
                if hour > 23 {
                    hour = 0;
                    day += 1;
                    if day > dim {
                        day = 1;
                        month += 1;
                        if month > 12 {
                            year = year.saturating_add(1);
                            month = 1;
                        }
                    }
                }
                min = 0;
                continue;
            };
            min = next_min;
            return utc_to_secs(year, month, day, hour, min)
                .and_then(|s| s.checked_mul(1_000))
                .unwrap_or_else(|| after_ms.saturating_add(60_000));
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
            next_fire_ms: spec.next_local_ms(schedule_raw, now_ms),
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
        if prompt.is_some_and(|p| p.trim().is_empty()) {
            return Err("Scheduled prompt cannot be empty".into());
        }
        if let Some(raw) = schedule_raw {
            let spec = ScheduleSpec::parse(raw)?;
            job.schedule_raw = raw.trim().to_owned();
            job.next_fire_ms = spec.next_local_ms(raw, now_ms);
            job.spec = spec;
        }
        if let Some(p) = prompt {
            job.prompt = p.trim().to_owned();
        }
        if let Some(en) = enabled {
            job.enabled = en;
            if en && job.next_fire_ms <= now_ms {
                job.next_fire_ms = job.spec.next_local_ms(&job.schedule_raw, now_ms);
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

    /// The jobs, for the process that takes over at a hot restart.
    pub(crate) fn to_handoff(&self) -> Value {
        let mut jobs = array![];
        for job in self.jobs.values() {
            let mut entry = job.to_json(0);
            entry["createdMs"] = job.created_ms.into();
            let _ = jobs.push(entry);
        }
        object! { nextSeq: self.next_seq, jobs: jobs }
    }

    pub(crate) fn from_handoff(saved: &Value) -> Self {
        let mut jobs = BTreeMap::new();
        for entry in saved["jobs"].members() {
            let (Some(id), Some(schedule), Some(prompt), Some(next_fire_ms)) = (
                entry["id"].as_str(),
                entry["schedule"].as_str(),
                entry["prompt"].as_str(),
                entry["nextFireMs"].as_u64(),
            ) else {
                continue;
            };
            let Ok(spec) = ScheduleSpec::parse(schedule) else {
                continue;
            };
            jobs.insert(id.to_owned(), CronJob {
                id: id.to_owned(),
                name: entry["name"].as_str().map(str::to_owned),
                schedule_raw: schedule.to_owned(),
                spec,
                prompt: prompt.to_owned(),
                enabled: entry["enabled"] == true,
                runs: entry["runs"].as_usize().unwrap_or(0),
                max_runs: entry["maxRuns"].as_usize(),
                next_fire_ms,
                created_ms: entry["createdMs"].as_u64().unwrap_or(0),
            });
        }
        Self { jobs, next_seq: saved["nextSeq"].as_usize().unwrap_or(0) }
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
                job.next_fire_ms = job.spec.next_local_ms(&job.schedule_raw, now_ms);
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
            return "Nothing is scheduled. Add one with /loop 30m <prompt>.".to_owned();
        }
        let mut lines = vec![format!("Active loops ({}):", self.jobs.len())];
        for job in self.jobs.values() {
            let state = if job.enabled { "active" } else { "paused" };
            let next = if job.enabled {
                format!(" · next in {}s", job.next_fire_ms.saturating_sub(now_ms) / 1000)
            } else {
                String::new()
            };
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
                "  • {}{label} [{} · {state} · runs {}{max_str}{next}]: {}",
                job.id, job.schedule_raw, job.runs, job.prompt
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
        "todo" | "cron_create" | "cron_list" | "cron_update" | "cron_delete" | "scheduled_job"
    )
}

pub(crate) fn tool_definitions() -> Vec<Value> {
    vec![
        object! {
            "type": "function",
            function: {
                name: "todo",
                description: "Manage the session task checklist (persisted across /resume, /fork, and /reload-app). Keep it live as you work: mark each task `in_progress` when starting it and `done` immediately when finished (for parallel subagents, prefer `background: true` + `wait_subagent` so you mark each todo `done` as each agent completes). Actions: `set` (replace plan), `add`, `update` (single `id` or batch `items`, accepts `status` or `done: true`), `complete` (mark `id` or `ids` done), `toggle`, `remove`, `clear`, or `list`.",
                parameters: {
                    "type": "object",
                    properties: {
                        action: {
                            "type": "string",
                            "enum": ["list", "set", "add", "update", "toggle", "remove", "clear"],
                            description: "Checklist operation (default: list)."
                        },
                        items: {
                            "type": "array",
                            description: "Full task list for `action: \"set\"`.",
                            items: {
                                "type": "object",
                                properties: {
                                    id: { "type": ["string", "integer"] },
                                    title: { "type": "string" },
                                    status: { "type": "string", "enum": ["pending", "in_progress", "done", "blocked"] },
                                    note: { "type": "string" },
                                    verified: { "type": "boolean" }
                                },
                                required: ["title"]
                            }
                        },
                        id: { "type": ["string", "integer"], description: "Task ID for `update`, `toggle`, or `remove` (e.g. `t1` or `1`)." },
                        title: { "type": "string", description: "Task title for `add` or `update`." },
                        text: { "type": "string", description: "Alias for `title`." },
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
                description: "Schedule a recurring in-session prompt using an interval (`30s`, `5m`, `2h`) or 5-field cron expression in local time (`*/5 * * * *`). Fires automatically while the Typo session is idle.",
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
        crate::automation::tool_definition(),
    ]
}

/// The id a person means: `1` is `cron-1`.
pub(crate) fn loop_id(typed: &str) -> String {
    let typed = typed.trim();
    if !typed.is_empty() && typed.bytes().all(|b| b.is_ascii_digit()) {
        format!("cron-{typed}")
    } else {
        typed.to_owned()
    }
}

/// What to type after a `/loop` verb that came without a loop.
pub(crate) const LOOP_WHICH: &str = "Say which loop: /loop pause <id>, /loop resume <id> or /loop delete <id|all>. /loop list shows the ids.";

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
    fn a_paused_loop_has_no_next_run_and_a_number_names_it() {
        let mut crons = CronScheduler::default();
        let job = crons.create("10m", "say pong", None, None, 0).unwrap();
        assert!(crons.format_list(0).contains("next in"));
        crons.update(&loop_id("1"), None, None, Some(false), None, 0).unwrap();
        assert!(!crons.format_list(0).contains("next in"));
        assert_eq!((job.id.as_str(), loop_id("all")), ("cron-1", "all".to_owned()));
    }

    #[test]
    fn interval_units_have_exact_values() {
        for (raw, expected) in [
            ("1500ms", Some(1_500)),
            ("30s", Some(30_000)),
            ("5m", Some(300_000)),
            ("2h", Some(7_200_000)),
            ("1d", Some(86_400_000)),
            ("0s", None),
            ("5", None),
            ("m", None),
            ("-1s", None),
            ("18446744073709551615d", None),
        ] {
            assert_eq!(parse_interval_ms(raw), expected, "{raw}");
        }
    }

    #[test]
    fn the_goal_line_counts_follow_ups_only_once_there_are_some() {
        let mut goal = GoalState::new("Ship it".into(), 8);
        let mut list = TodoList::default();
        assert_eq!(list.panel_lines(Some(&goal))[0], " ◆ Goal: Ship it");
        list.execute(&object! { action: "set", items: [{ title: "Test", status: "pending" }] }).unwrap();
        assert_eq!(list.panel_lines(Some(&goal))[0], " ◆ Goal (0/1 done): Ship it");
        goal.continuations_used = 2;
        assert_eq!(list.panel_lines(Some(&goal))[0], " ◆ Goal (0/1 done · follow-up 2/8): Ship it");
    }

    #[test]
    fn panel_names_each_todo_once() {
        let mut list = TodoList::default();
        list.execute(&object! { action: "set", items: [{ title: "Reproduce the bug", status: "pending" }] })
            .unwrap();
        let rows = list.panel_lines(None);
        let text = rows.join("\n");
        assert_eq!(text.matches("Reproduce the bug").count(), 1, "{text}");
        assert_eq!(rows[0], " ☑ Todos (0/1)");
    }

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
    fn a_cleared_goal_takes_its_tasks_and_is_announced_once() {
        let todos = std::sync::Mutex::new(TodoList::default());
        todos.lock().unwrap().execute(&object! {action: "add", title: "mine"}).unwrap();
        todos.lock().unwrap().remember_before_goal();
        let goal = std::sync::Mutex::new(Some(GoalState::new("make files".into(), 8)));
        todos.lock().unwrap().execute(&object! {action: "add", title: "n1.txt"}).unwrap();
        assert!(cancel_goal(&todos, &goal) && goal.lock().unwrap().is_none());
        let mut todos_now = todos.lock().unwrap();
        assert_eq!(todos_now.items.len(), 1);
        assert_eq!(todos_now.items[0].title, "mine");
        assert!(todos_now.take_cancel_notice().unwrap().contains("make files"));
        assert!(todos_now.take_cancel_notice().is_none());
        drop(todos_now);
        assert!(!cancel_goal(&todos, &goal));
    }

    #[test]
    fn denied_approval_pauses_goal_follow_ups_until_the_user_speaks() {
        let mut list = TodoList::default();
        list.execute(&object! { action: "set", items: [{ title: "Write hello.txt", status: "pending" }] })
            .unwrap();
        let mut goal = GoalState::new("Hello".into(), 8);
        goal.user_stopped = true;
        // A Deny stops follow-ups without spending one or ending the goal.
        assert_eq!(goal.evaluate_before_settle(&list), GoalDecision::Paused);
        assert_eq!(goal.evaluate_before_settle(&list), GoalDecision::Paused);
        assert_eq!(goal.continuations_used, 0);
        // The user's next message lifts the pause.
        goal.user_stopped = false;
        assert!(matches!(goal.evaluate_before_settle(&list), GoalDecision::Continue(_)));
    }

    #[test]
    fn denied_approval_does_not_block_a_verified_goal_from_completing() {
        let mut list = TodoList::default();
        list.execute(&object! { action: "set", items: [{ title: "Write hello.txt", status: "done", verified: true, note: "cat ok" }] })
            .unwrap();
        let mut goal = GoalState::new("Hello".into(), 8);
        goal.user_stopped = true;
        assert_eq!(goal.evaluate_before_settle(&list), GoalDecision::Complete);
    }

    #[test]
    fn only_the_users_own_prompt_lifts_a_goal_pause() {
        assert!(lifts_goal_pause("ok go ahead"));
        assert!(!lifts_goal_pause(&loop_tick_prompt("3", "check the build")));
    }

    #[test]
    fn goal_finished_on_its_last_turn_is_complete_not_capped() {
        let mut list = TodoList::default();
        list.execute(&object! { action: "set", items: [{ title: "Write hello.txt", status: "in_progress" }] })
            .unwrap();
        let mut goal = GoalState::new("Hello".into(), 1);
        // The one follow-up turn is spent on unfinished work...
        assert!(matches!(goal.evaluate_before_settle(&list), GoalDecision::Continue(_)));
        // ...and the model finishes and verifies everything in it.
        list.execute(&object! { action: "update", id: "t1", status: "done", verified: true, note: "cat ok" })
            .unwrap();
        assert_eq!(goal.evaluate_before_settle(&list), GoalDecision::Complete);
        // Work still open when the limit is used up is Capped.
        let mut open = TodoList::default();
        open.execute(&object! { action: "set", items: [{ title: "Never done", status: "pending" }] })
            .unwrap();
        let mut capped = GoalState::new("Hello".into(), 1);
        assert!(matches!(capped.evaluate_before_settle(&open), GoalDecision::Continue(_)));
        assert_eq!(capped.evaluate_before_settle(&open), GoalDecision::Capped);
        // Done but never verified when the limit runs out is Capped, not Complete.
        let mut unverified = TodoList::default();
        unverified
            .execute(&object! { action: "set", items: [{ title: "Half done", status: "in_progress" }] })
            .unwrap();
        let mut late = GoalState::new("Hello".into(), 1);
        assert!(matches!(late.evaluate_before_settle(&unverified), GoalDecision::Continue(_)));
        unverified.execute(&object! { action: "update", id: "t1", status: "done" }).unwrap();
        assert_eq!(late.evaluate_before_settle(&unverified), GoalDecision::Capped);
        assert!(is_goal_clear(" CLEAR ") && is_goal_clear("stop") && !is_goal_clear("clear the cache"));
    }

    #[test]
    fn a_goal_is_not_complete_while_a_finished_task_is_still_unverified() {
        let mut list = TodoList::default();
        list.execute(&object! { action: "set", items: [{ title: "Ship", status: "done" }] }).unwrap();
        let mut goal = GoalState::new("Ship".into(), 3);
        for _ in 0..3 {
            assert!(matches!(goal.evaluate_before_settle(&list), GoalDecision::Continue(_)));
        }
        assert_eq!(goal.evaluate_before_settle(&list), GoalDecision::Capped);
    }

    #[test]
    fn a_refused_cron_update_changes_nothing() {
        let mut sched = CronScheduler::default();
        let job = sched.create("30s", "check", None, None, 1_000).unwrap();
        assert!(sched.update(&job.id, Some("1h"), Some("  "), None, None, 2_000).is_err());
        let after = sched.update(&job.id, None, None, None, None, 2_000).unwrap();
        assert_eq!((after.schedule_raw.as_str(), after.next_fire_ms), ("30s", job.next_fire_ms));
    }

    #[test]
    fn restricted_day_of_month_and_weekday_each_fire() {
        // 2027-01-01T00:00Z is a Friday.
        let expr = CronExpr::parse("0 9 13 * 1").unwrap();
        let mut at = 1_798_761_600_000u64;
        let mut fired = Vec::new();
        for _ in 0..3 {
            at = expr.next_fire_ms(at);
            assert!(expr.matches_secs(at / 1_000));
            fired.push(utc_components(at / 1_000).2);
        }
        assert_eq!(fired, [4, 11, 13], "Mondays the 4th and 11th, then Wednesday the 13th");
        // A starred field still narrows the other, and a date that never occurs is fine when a
        // weekday can fire instead.
        let mondays = CronExpr::parse("0 9 * * 1").unwrap();
        assert_eq!(utc_components(mondays.next_fire_ms(1_798_761_600_000) / 1_000).2, 4);
        assert!(CronExpr::parse("0 9 30 2 1").is_ok());
        assert!(CronExpr::parse("0 9 30 2 *").is_err());
    }

    #[test]
    fn goal_end_notice_says_done_or_out_of_turns() {
        let goal = GoalState { objective: "Ship feature".into(), max_continuations: 8, continuations_used: 8, verification_requested: false, user_stopped: false };
        assert_eq!(goal_end_notice(&goal, false, true), "Goal complete: Ship feature");
        assert!(goal_end_notice(&goal, false, false).contains("nothing was checked"));
        let capped = goal_end_notice(&goal, true, false);
        assert!(capped.starts_with("Goal mode stopped after 8 follow-up turns") && capped.contains("/goal again"), "{capped}");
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
            other => panic!("should continue while task is in_progress: {other:?}"),
        }

        // 2) Done but unverified triggers verification pass
        list.execute(&object! { action: "update", id: "t1", status: "done" })
            .unwrap();
        match goal.evaluate_before_settle(&list) {
            GoalDecision::Continue(msg) => assert!(msg.contains("verify"), "{msg}"),
            other => panic!("should require verification pass: {other:?}"),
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

        // A time of day is local time, as in `typo cron`.
        let nine = sched.create("0 9 * * *", "stand-up", None, None, now).unwrap();
        assert_eq!(nine.next_fire_ms, crate::automation::next_fire("0 9 * * *", now).unwrap());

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

    #[test]
    fn todo_freepi_compat_text_alias_toggle_and_numeric_ids() {
        let mut list = TodoList::default();
        // Freepi `add` sends `text` instead of `title`.
        let (_, mutated) = list
            .execute(&object! { action: "add", text: "Reproduce the bug" })
            .unwrap();
        assert!(mutated);
        assert_eq!(list.items[0].id, "t1");
        assert_eq!(list.items[0].title, "Reproduce the bug");
        let (_, _) = list
            .execute(&object! { action: "add", title: "Fix it" })
            .unwrap();
        assert_eq!(list.items[1].id, "t2");
        // `add` still rejects a missing title/text.
        assert!(list.execute(&object! { action: "add" }).is_err());

        // `toggle` completes a pending task; a bare integer id maps to `tN`.
        let (summary, mutated) = list
            .execute(&object! { action: "toggle", id: 1 })
            .unwrap();
        assert!(mutated);
        assert_eq!(list.items[0].status, TodoStatus::Done);
        assert!(summary.contains("[t1] Reproduce the bug"), "{summary}");

        // Verified + noted, then reopened: verification is reset.
        list.execute(&object! { action: "update", id: "t1", verified: true, note: "reproduced" })
            .unwrap();
        assert!(list.items[0].verified);
        let (_, mutated) = list
            .execute(&object! { action: "toggle", id: 1 })
            .unwrap();
        assert!(mutated);
        assert_eq!(list.items[0].status, TodoStatus::Pending);
        assert!(!list.items[0].verified);
        assert_eq!(list.items[0].note.as_deref(), Some("reproduced"));

        // String "N" resolves the same way; re-completing stays unverified.
        let (_, _) = list
            .execute(&object! { action: "toggle", id: "1" })
            .unwrap();
        assert_eq!(list.items[0].status, TodoStatus::Done);
        assert!(!list.items[0].verified);

        // Unknown and missing ids error without mutating the list.
        let err = list
            .execute(&object! { action: "toggle", id: 99 })
            .unwrap_err()
            .to_string();
        assert!(err.contains("`99` not found"), "{err}");
        let err = list
            .execute(&object! { action: "toggle" })
            .unwrap_err()
            .to_string();
        assert!(err.contains("requires `id`"), "{err}");
        assert_eq!(list.items.len(), 2);
    }

    #[test]
    fn todo_numeric_id_resolves_exact_then_tn_for_update_and_remove() {
        let mut list = TodoList::default();
        list.execute(&object! { action: "set", items: [{ title: "a" }, { title: "b" }] })
            .unwrap();
        list.execute(&object! { action: "update", id: 2, status: "done" })
            .unwrap();
        assert_eq!(list.items[1].status, TodoStatus::Done);
        list.execute(&object! { action: "remove", id: 2 })
            .unwrap();
        assert_eq!(list.items.len(), 1);

        // An item whose stable id is literally `1` resolves via exact-N.
        let mut exact = TodoList::default();
        exact
            .execute(&object! { action: "set", items: [{ id: "1", title: "kept" }] })
            .unwrap();
        exact
            .execute(&object! { action: "toggle", id: 1 })
            .unwrap();
        assert_eq!(exact.items[0].status, TodoStatus::Done);

        // Preserve pre-existing string IDs even when a generated alias exists.
        let mut both = TodoList::default();
        both.execute(&object! {
            action: "set",
            items: [{ id: "t1", title: "gen" }, { id: "1", title: "exact" }]
        })
        .unwrap();
        both.execute(&object! { action: "toggle", id: 1 })
            .unwrap();
        assert_eq!(both.items[0].status, TodoStatus::Pending);
        assert_eq!(both.items[1].status, TodoStatus::Done);
    }

    #[test]
    fn reopening_a_done_task_via_update_resets_verification() {
        let mut list = TodoList::default();
        list.execute(&object! {
            action: "set",
            items: [{ title: "a", status: "done", verified: true, note: "tested" }]
        })
        .unwrap();
        list.execute(&object! { action: "update", id: "t1", status: "pending" })
            .unwrap();
        assert!(!list.items[0].verified);
        assert_eq!(list.items[0].note.as_deref(), Some("tested"));
        // A reopened task marked done again is unverified for the goal gate.
        list.execute(&object! { action: "update", id: 1, status: "done" })
            .unwrap();
        assert_eq!(list.items[0].status, TodoStatus::Done);
        assert!(!list.items[0].verified);
    }

    #[test]
    fn todo_schema_advertises_toggle_text_alias_and_integer_ids() {
        let defs = tool_definitions();
        let todo = defs
            .iter()
            .find(|d| d["function"]["name"] == "todo")
            .expect("todo tool definition");
        let actions: Vec<&str> = todo["function"]["parameters"]["properties"]["action"]["enum"]
            .members()
            .filter_map(Value::as_str)
            .collect();
        for expected in ["list", "set", "add", "update", "toggle", "remove", "clear"] {
            assert!(actions.contains(&expected), "missing action {expected}");
        }
        let props = &todo["function"]["parameters"]["properties"];
        let id_types: Vec<&str> = props["id"]["type"]
            .members()
            .filter_map(Value::as_str)
            .collect();
        assert!(
            id_types.contains(&"string") && id_types.contains(&"integer"),
            "{id_types:?}"
        );
        assert_eq!(props["text"]["type"], "string");
    }
}

#[cfg(test)]
mod cancelled_goal_tests {
    use super::*;

    fn cancelled() -> TodoList {
        let todos = std::sync::Mutex::new(TodoList::default());
        let goal = std::sync::Mutex::new(Some(GoalState::new("ship it".to_owned(), 3)));
        assert!(cancel_goal(&todos, &goal));
        todos.into_inner().unwrap()
    }

    #[test]
    fn a_new_goal_is_not_followed_by_the_old_goals_cancellation() {
        let mut list = cancelled();
        list.remember_before_goal();
        assert_eq!(list.take_cancel_notice(), None);
    }

    #[test]
    fn a_saved_cancellation_is_still_told_after_a_reload() {
        let entry = object! { type: "custom", customType: TODO_CUSTOM_TYPE, data: cancelled().to_json() };
        let mut list = TodoList::default();
        list.restore_from_entries([&entry].into_iter());
        assert!(list.take_cancel_notice().is_some_and(|notice| notice.contains("ship it")));
    }

    #[test]
    fn todo_supports_done_bool_complete_action_and_batch_update() {
        let mut list = TodoList::default();
        list.execute(&object! {
            action: "set",
            items: [
                { title: "Step 1" },
                { title: "Step 2" },
                { title: "Step 3", done: true },
                { title: "Step 4" },
                { title: "Step 5" },
                { title: "Step 6" }
            ]
        })
        .unwrap();
        assert_eq!(list.items[2].status, TodoStatus::Done);

        // Boolean `completed: true` on `update` marks the item done.
        list.execute(&object! { action: "update", id: "t1", completed: true })
            .unwrap();
        assert_eq!(list.items[0].status, TodoStatus::Done);

        // Batch `update` with `items` array marks multiple items in one call.
        list.execute(&object! {
            action: "update",
            items: [
                { id: "t2", status: "in_progress" },
                { id: "t4", status: "in_progress" }
            ]
        })
        .unwrap();
        let rows = list.panel_lines(None);
        assert!(rows[0].contains("2/6 · 2 active"), "{rows:?}");

        // `complete` shorthand with `ids` marks multiple items done.
        list.execute(&object! { action: "complete", ids: ["t2", "t4"] })
            .unwrap();
        assert_eq!(list.items[1].status, TodoStatus::Done);
        assert_eq!(list.items[3].status, TodoStatus::Done);

        // `reminder_note` lists only unfinished items with their exact IDs.
        let note = list.reminder_note().expect("unfinished items remain");
        assert!(note.contains("4/6 done"), "{note}");
        assert!(note.contains("[t5] (pending) Step 5"), "{note}");
        assert!(note.contains("[t6] (pending) Step 6"), "{note}");
        assert!(!note.contains("[t1]"), "{note}");

        // Once all items are done, `reminder_note` returns None.
        list.execute(&object! { action: "complete", ids: ["t5", "t6"] })
            .unwrap();
        assert_eq!(list.reminder_note(), None);
    }
}

#[cfg(test)]
mod mode_kickoff_tests {
    use super::*;

    #[test]
    fn the_greeting_request_is_never_shown_as_the_users_words() {
        for text in [MODE_KICKOFF, MODE_KICKOFF_CARRIED] {
            let older = text.replace("via /mode", "via /agent");
            for prompt in [text, older.as_str()] {
                assert_eq!(goal_label(prompt).as_deref(), Some("◆ Agent mode started"));
                assert_eq!(goal_label_flat(prompt).as_deref(), Some("◆ Agent mode started"));
            }
        }
        assert_eq!(goal_label("You have just been activated via /mode."), None);
    }
}
