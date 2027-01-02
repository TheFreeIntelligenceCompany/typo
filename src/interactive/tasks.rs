//! The `/tasks` view (alias `/subagents`): watch and control agents, and the live
//! agent panel in the chat. Also the `/peers` summary.
//!
//! - One row per agent in start order: state glyph, number, short task name, state
//!   word, what it is doing (or its answer) and elapsed time.
//! - The selected agent: task, messages you sent, recent steps, answer or error.
//!   Internals only behind `i`. Side by side from 100 columns, stacked below that.
//! - `Enter` shows everything, `M` messages, `X` stops one, `Shift+X` stops all;
//!   messaging and stopping use the shared modal box, and `Esc` goes back one step.
//!
//! Counts and state words come from [`Counts`] and [`state_word`] only, so the view,
//! the live panel and the footer cannot disagree.

use crate::Error;
use crate::agent::Agent;
use crate::bus::{MessageKind, PeerInfo, Recipient, TrustTier};
use crate::modal::{self, Modal};
use crate::subagent::{BusMessageRecord, SubagentRecord, SubagentSnapshot, SubagentStatus};
use crate::interactive::panel::view::{Body, Hit, Target};
use crate::terminal::{Key, Terminal};
use unicode_width::UnicodeWidthStr;

const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TaskFilter {
    All,
    Running,
    Done,
    Peers,
}

impl TaskFilter {
    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Running => "Working",
            Self::Done => "Finished",
            Self::Peers => "Peers",
        }
    }

    pub(crate) fn from_arg(arg: &str) -> Option<Self> {
        match arg.trim().to_ascii_lowercase().as_str() {
            "" | "all" => Some(Self::All),
            "running" | "working" | "active" => Some(Self::Running),
            "done" | "completed" | "finished" => Some(Self::Done),
            "peers" | "peer" => Some(Self::Peers),
            _ => None,
        }
    }
}

#[derive(Clone)]
pub(crate) enum BrowserEntry {
    Subagent(SubagentRecord),
    Peer(PeerInfo),
}

impl BrowserEntry {
    fn key(&self) -> &str {
        match self {
            Self::Subagent(r) => &r.id,
            Self::Peer(p) => &p.address.session_id,
        }
    }

    /// What the person calls it: `1 · red haiku`.
    fn title(&self) -> String {
        match self {
            Self::Subagent(r) => format!("{} · {}", number(&r.id), name(r)),
            Self::Peer(p) => format!("session {}", clean(&p.address.handle)),
        }
    }

    fn recipient(&self) -> Recipient {
        match self {
            Self::Subagent(r) => Recipient::Agent(r.id.clone()),
            Self::Peer(p) => {
                if p.address.trust_tier == TrustTier::WorkspacePeer {
                    Recipient::WorkspaceSession(p.address.session_id.clone())
                } else {
                    Recipient::Agent(p.address.agent_id.clone())
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Words, numbers and counts shared by the view, the live panel and the footer
// ---------------------------------------------------------------------------

fn clean(text: &str) -> String {
    crate::interactive::strip_ansi_and_controls(text, false)
}

fn first_line(text: &str) -> String {
    clean(text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or(""))
}

/// A finished Typo agent continues its conversation when it gets a message.
fn takes_messages(r: &SubagentRecord, snap: &SubagentSnapshot) -> bool {
    is_working(r.status)
        || (r.status == SubagentStatus::Completed && r.harness == "typo" && snap.resumable.contains(&r.id))
}

fn is_working(status: SubagentStatus) -> bool {
    !status.is_terminal()
}

/// `sa-3` is agent `3`; `sa-1.2` is `1.2`, the second agent started under agent 1.
fn number(id: &str) -> &str {
    id.strip_prefix("sa-").unwrap_or(id)
}

fn start_order(id: &str) -> Vec<u64> {
    number(id).split('.').map(|n| n.parse().unwrap_or(u64::MAX)).collect()
}

fn id_like(id: &str, s: &str) -> bool {
    s.is_empty() || s.eq_ignore_ascii_case(id) || s.starts_with("sa-")
}

/// The name the agent was given, if it was given one.
fn given_name(r: &SubagentRecord) -> Option<String> {
    given(&r.id, &r.handle)
}

fn given(id: &str, handle: &str) -> Option<String> {
    // As it was given: the same word in the call, the question, the panel and the result.
    let text = clean(handle);
    (!id_like(id, handle) && !text.trim().is_empty()).then(|| text.trim().to_owned())
}

/// A title written for this agent, not one of the roles many agents share.
fn own_title(r: &SubagentRecord) -> Option<String> {
    title(&r.id, &r.role)
}

fn title(id: &str, role: &str) -> Option<String> {
    let role = clean(role);
    let role = role.trim();
    let shared = ["subagent", "scout", "planner", "worker", "reviewer", "agent", "tester"];
    (!role.is_empty() && !id_like(id, role) && !shared.iter().any(|s| role.eq_ignore_ascii_case(s))).then(|| role.to_owned())
}

/// What the panel calls an agent, for the chat's finished rows to say the same.
pub(crate) fn agent_name(id: &str, handle: &str, role: &str) -> Option<String> {
    given(id, handle).or_else(|| title(id, role))
}

/// The role goes first, so agents with similar tasks can still be told apart.
fn after_role(r: &SubagentRecord, task: &str) -> String {
    let role = clean(&r.role);
    let role = role.trim();
    if id_like(&r.id, role) || role.eq_ignore_ascii_case("subagent") {
        task.to_owned()
    } else {
        format!("{role} · {task}")
    }
}

/// A short name: the given name or title, else the role and the task's first words.
fn name(r: &SubagentRecord) -> String {
    given_name(r).or_else(|| own_title(r)).unwrap_or_else(|| {
        let task = first_line(&r.task);
        let task = task.trim();
        after_role(r, if task.is_empty() { "unnamed task" } else { task })
    })
}

/// Row names. Tasks sent out together often open with the same words, so each of those
/// starts where it differs from the others.
fn names(records: &[SubagentRecord]) -> std::collections::HashMap<String, String> {
    let tasks: Vec<(&SubagentRecord, Vec<&str>)> = records
        .iter()
        .filter(|r| {
            // A title two agents share does not tell them apart; their tasks do.
            let twin = |title: String| records.iter().any(|o| o.id != r.id && own_title(o).as_deref() == Some(title.as_str()));
            given_name(r).is_none() && own_title(r).is_none_or(twin)
        })
        .map(|r| (r, r.task.split_whitespace().collect()))
        .collect();
    let mut names: std::collections::HashMap<_, _> = records.iter().map(|r| (r.id.clone(), name(r))).collect();
    for (r, _) in tasks.iter().filter(|(r, _)| own_title(r).is_some()) {
        names.insert(r.id.clone(), after_role(r, &first_line(&r.task)));
    }
    let Some((_, first)) = tasks.first() else { return names };
    let same = (0..first.len())
        .take_while(|&i| tasks.iter().all(|(_, words)| words.get(i) == first.get(i)))
        .count();
    // A role every row shares tells nothing apart and takes the room of the task.
    let one_role = tasks.len() > 1 && tasks.iter().all(|(r, _)| r.role == tasks[0].0.role);
    let label = |r: &SubagentRecord, task: &str| if one_role { task.to_owned() } else { after_role(r, task) };
    for (r, _) in tasks.iter().filter(|(r, _)| one_role && !r.task.trim().is_empty()) {
        names.insert(r.id.clone(), first_line(&r.task));
    }
    // A short shared opening still reads well; identical tasks have nothing to tell apart.
    if tasks.len() > 1 && same >= 3 && tasks.iter().all(|(_, words)| words.len() > same) {
        for (r, words) in &tasks {
            names.insert(r.id.clone(), label(r, &clean(&format!("…{}", words[same..].join(" ")))));
        }
    }
    names
}

pub(crate) fn state_word(status: SubagentStatus) -> &'static str {
    match status {
        SubagentStatus::Running => "working",
        SubagentStatus::Queued => "queued",
        SubagentStatus::Completed => "finished",
        SubagentStatus::Failed => "failed",
        SubagentStatus::Aborted => "stopped",
    }
}

fn glyph(status: SubagentStatus, tick: usize) -> &'static str {
    match status {
        SubagentStatus::Running | SubagentStatus::Queued => SPINNER[tick % SPINNER.len()],
        SubagentStatus::Completed => "✓",
        SubagentStatus::Failed => "✗",
        SubagentStatus::Aborted => "⊘",
    }
}

fn paint(status: SubagentStatus) -> fn(&str) -> String {
    match status {
        SubagentStatus::Running | SubagentStatus::Queued => crate::canvas::warning,
        SubagentStatus::Completed => crate::canvas::success,
        SubagentStatus::Failed => crate::canvas::error,
        SubagentStatus::Aborted => crate::canvas::muted,
    }
}

/// Why an agent failed: a provider's answer in the words the chat uses, never raw JSON.
fn failure(r: &SubagentRecord) -> String {
    let raw = r.error.as_deref().filter(|e| !e.is_empty()).unwrap_or("No reason given.");
    crate::interactive::transcript::agent_failure(raw, &r.model, &r.provider)
}

/// What it is doing now, or how it ended.
fn activity(r: &SubagentRecord) -> String {
    match r.status {
        SubagentStatus::Running | SubagentStatus::Queued if r.in_line => "waiting for a free request slot".to_owned(),
        SubagentStatus::Running | SubagentStatus::Queued => {
            let now = r
                .active_tool
                .as_deref()
                .map(first_line)
                .map(|s| friendly_active_tool(&s))
                .unwrap_or_default();
            let now = if now.is_empty() { clean(&r.latest_snippet()) } else { now };
            if now.is_empty() { "starting".to_owned() } else { now }
        }
        SubagentStatus::Completed => first_line(r.final_output.as_deref().unwrap_or(&r.transcript)),
        SubagentStatus::Failed => {
            let why = first_line(&failure(r));
            // The full sentence does not fit a row, and the advice is its end.
            if why.starts_with("This model is not available") {
                "Model not available. Use another.".to_owned()
            } else {
                why
            }
        }
        SubagentStatus::Aborted if r.error.as_deref().is_some_and(|e| e.ends_with(crate::subagent::STOPPED_AT_LIMIT)) => "stopped at the spending limit".to_owned(),
        SubagentStatus::Aborted => match first_line(&r.transcript) {
            said if said.is_empty() => "no answer".to_owned(),
            said => said,
        },
    }
}

pub(crate) fn clock(ms: u64) -> String {
    let s = ms / 1000;
    format!("{}:{:02}", s / 60, s % 60)
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) struct Counts {
    pub(crate) working: usize,
    /// Of the working ones: those whose request waits for a free slot.
    pub(crate) waiting: usize,
    pub(crate) done: usize,
    pub(crate) stopped: usize,
    pub(crate) failed: usize,
}

impl Counts {
    pub(crate) fn of(records: &[SubagentRecord]) -> Self {
        let mut c = Self::default();
        for r in records {
            match r.status {
                SubagentStatus::Running | SubagentStatus::Queued => {
                    c.working += 1;
                    c.waiting += usize::from(r.in_line);
                }
                SubagentStatus::Completed => c.done += 1,
                SubagentStatus::Aborted => c.stopped += 1,
                SubagentStatus::Failed => c.failed += 1,
            }
        }
        c
    }

    /// `2 working · 1 finished · 1 stopped`.
    /// Returns the plain text and the styled text.
    fn summary(&self) -> (String, String) {
        type Style = fn(&str) -> String;
        let mut parts: Vec<(String, Style)> = Vec::new();
        for (n, word, style) in [
            (self.working - self.waiting, "working", crate::canvas::warning as Style),
            (self.waiting, "waiting", crate::canvas::muted),
            (self.done, "finished", crate::canvas::success),
            (self.stopped, "stopped", crate::canvas::muted),
            (self.failed, "failed", crate::canvas::error),
        ] {
            if n > 0 {
                parts.push((format!("{n} {word}"), style));
            }
        }
        let plain: Vec<&str> = parts.iter().map(|(t, _)| t.as_str()).collect();
        let styled: Vec<String> = parts.iter().map(|(t, style)| style(t)).collect();
        (plain.join(" · "), styled.join(" · "))
    }
}

/// `Agents   2 working · 1 finished   0:54`.
fn heading(records: &[SubagentRecord]) -> (String, String) {
    if records.is_empty() {
        return ("Agents".to_owned(), crate::canvas::bold_accent("Agents"));
    }
    let (plain, styled) = Counts::of(records).summary();
    let time = clock(batch_elapsed_ms(&latest_batch(records)));
    (
        format!("Agents   {plain}   {time}"),
        format!("{}   {styled}   {}", crate::canvas::bold_accent("Agents"), crate::canvas::muted(&time)),
    )
}

/// Agents that ran together: a new batch starts with an agent launched after every
/// earlier one had already been finished for a while.
const BATCH_GAP: std::time::Duration = std::time::Duration::from_secs(12);

pub(crate) fn latest_batch(records: &[SubagentRecord]) -> Vec<SubagentRecord> {
    let mut by_start: Vec<&SubagentRecord> = records.iter().collect();
    by_start.sort_by_key(|r| r.started_at);
    let mut first = 0;
    // `None` while something in the batch is still working.
    let mut end = by_start.first().and_then(|r| r.finished_at);
    for (i, r) in by_start.iter().enumerate().skip(1) {
        if end.is_some_and(|end| r.started_at.saturating_duration_since(end) > BATCH_GAP) {
            first = i;
            end = r.finished_at;
        } else {
            end = end.zip(r.finished_at).map(|(a, b)| a.max(b));
        }
    }
    let mut batch: Vec<SubagentRecord> = by_start[first..].iter().map(|r| (*r).clone()).collect();
    batch.sort_by_key(|r| start_order(&r.id));
    batch
}

/// Whether the panel still shows this batch: something works, or it only just ended.
pub(crate) fn batch_is_current(batch: &[SubagentRecord]) -> bool {
    batch.iter().any(|r| r.finished_at.is_none_or(|end| end.elapsed() < BATCH_GAP))
}

fn batch_elapsed_ms(batch: &[SubagentRecord]) -> u64 {
    let Some(start) = batch.iter().map(|r| r.started_at).min() else { return 0 };
    let now = std::time::Instant::now();
    let end = batch.iter().map(|r| r.finished_at.unwrap_or(now)).max().unwrap_or(now);
    end.saturating_duration_since(start).as_millis() as u64
}

fn crew_number(r: &SubagentRecord) -> u64 {
    start_order(&r.id).iter().sum()
}

fn mood(status: SubagentStatus) -> crate::crew::Mood {
    match status {
        SubagentStatus::Running => crate::crew::Mood::Working,
        SubagentStatus::Completed => crate::crew::Mood::Done,
        _ => crate::crew::Mood::Asleep,
    }
}

/// Render-only friendly phrasing for an agent's active tool, preserving its
/// target path, search pattern, or command while leaving RPC `activeTool` intact.
fn friendly_active_tool(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix("read ") {
        format!("Reading {rest}")
    } else if let Some(rest) = raw.strip_prefix("edit ") {
        format!("Editing {rest}")
    } else if let Some(rest) = raw.strip_prefix("write ") {
        format!("Writing {rest}")
    } else if let Some(rest) = raw.strip_prefix("grep ") {
        format!("Searching {rest}")
    } else if let Some(rest) = raw.strip_prefix("find ") {
        format!("Finding {rest}")
    } else if let Some(rest) = raw.strip_prefix("ls ") {
        format!("Listing {rest}")
    } else if let Some(rest) = raw.strip_prefix("bash ") {
        format!("Running {rest}")
    } else if let Some(rest) = raw.strip_prefix("powershell ") {
        format!("Running {rest}")
    } else {
        raw.to_owned()
    }
}

/// Live estimated output tokens for a running subagent (`reported + current-turn delta`).
fn live_tokens_badge(r: &SubagentRecord) -> Option<String> {
    if !is_working(r.status) {
        return None;
    }
    let tok = r.usage.output_tokens.saturating_add((r.stream_chars / 4) as u64);
    (tok >= 16).then(|| format!("↓{}", format_tokens(tok)))
}

/// One agent on one line. `marker` is the two-column selection cursor.
fn agent_row(r: &SubagentRecord, name: &str, marker: &str, name_w: usize, width: usize, tick: usize, plain: bool) -> String {
    let style = |s: &str, f: fn(&str) -> String| if plain { s.to_owned() } else { f(s) };
    let time = clock(r.elapsed_ms());
    let tok_badge = live_tokens_badge(r).unwrap_or_default();
    let tok_slot = if tok_badge.is_empty() {
        String::new()
    } else {
        format!("{tok_badge} ")
    };
    let theme = crate::canvas::current();
    let glyph = if theme.crew {
        // A selected row is one colour, so the bot hands that colour back.
        let restore = if plain {
            format!("{}{}\x1b[1m{}", theme.reset_to_base(), theme.selected_bg, theme.accent)
        } else {
            theme.reset_to_base()
        };
        crate::crew::mini(crew_number(r), mood(r.status), crate::crew::step(tick), &restore)
    } else {
        style(glyph(r.status, tick), paint(r.status))
    };
    // "12", and "1.1" for an agent that agent 1 started.
    let number = pad_or_clip(number(&r.id), 3);
    // Reserve space for tok_slot only when width permits, so long activity never clips it.
    let tok_w = UnicodeWidthStr::width(tok_slot.as_str());
    let base_fixed = 2 + crate::width::visible_width(&glyph) + 1 + 4 + 9 + time.len() + 1;
    let show_tok = !tok_slot.is_empty() && width >= base_fixed + name_w.min(12) + tok_w + 10;
    let fixed = base_fixed + if show_tok { tok_w } else { 0 };
    let name_w = name_w.min(width.saturating_sub(fixed)).max(4);
    let room = width.saturating_sub(fixed + name_w);
    let doing = if room >= 12 {
        format!("{} ", pad_or_clip(&activity(r), room - 1))
    } else {
        " ".repeat(room)
    };
    let tok_rendered = if show_tok {
        style(&tok_slot, crate::canvas::dim)
    } else {
        String::new()
    };
    let paint = paint(r.status);
    pad_or_clip_styled(
        format!(
            "{marker}{glyph} {number} {} {} {}{tok_rendered}{time} ",
            pad_or_clip(name, name_w),
            style(&pad_or_clip(state_word(r.status), 8), paint),
            style(&doing, crate::canvas::muted),
        ),
        width,
    )
}

fn pad_or_clip_styled(text: String, width: usize) -> String {
    if crate::width::visible_width(&text) > width {
        crate::footer::truncate(&text, width, "")
    } else {
        let pad = width - crate::width::visible_width(&text);
        format!("{text}{}", " ".repeat(pad))
    }
}

fn name_column(names: &std::collections::HashMap<String, String>, width: usize) -> usize {
    names
        .values()
        .map(|name| UnicodeWidthStr::width(name.as_str()))
        .max()
        .unwrap_or(0)
        // In a narrow list the name says more than a few letters of the latest message,
        // and a wide one has room for more of it.
        .min(match width {
            0..60 => width.saturating_sub(22).clamp(12, 30),
            60..90 => (width / 3).clamp(12, 30),
            _ => (width * 2 / 5).min(48),
        })
}

/// What a click in the view lands on.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Click {
    Entry(usize),
    Filter(TaskFilter),
}

#[derive(Clone, Debug)]
pub(crate) enum Dialog {
    Stop { id: String, title: String },
    StopAll { count: usize },
    Message { to: Recipient, key: String, title: String, text: String },
}

#[derive(Clone, Debug)]
pub(crate) struct BrowserState {
    pub(crate) filter: TaskFilter,
    pub(crate) selected: usize,
    /// Follows the same agent when the list changes under the cursor.
    selected_key: String,
    pub(crate) full_output: bool,
    /// `usize::MAX` follows the end.
    pub(crate) scroll: usize,
    /// The agent was working when last drawn.
    live: bool,
    notice: Option<String>,
    internals: bool,
    dialog: Option<Dialog>,
    /// False under `--no-subagents`.
    enabled: bool,
}

impl BrowserState {
    /// Whether the view shows [`EXAMPLE`], which Enter then puts in the prompt.
    pub(crate) fn offers_example(&self, snap: &SubagentSnapshot) -> bool {
        self.enabled && nothing_yet(snap, self)
    }

    pub(crate) fn new(filter: TaskFilter) -> Self {
        Self {
            filter,
            selected: 0,
            selected_key: String::new(),
            full_output: false,
            scroll: 0,
            live: false,
            notice: None,
            internals: false,
            dialog: None,
            enabled: true,
        }
    }

    fn select(&mut self, entries: &[BrowserEntry], index: usize) {
        self.selected = index.min(entries.len().saturating_sub(1));
        self.selected_key = entries.get(self.selected).map(|e| e.key().to_owned()).unwrap_or_default();
        self.notice = None;
        self.scroll = 0;
    }

    /// Keep the cursor on the same agent, or on the same line when it left the list.
    /// An open agent that left closes, so another never takes its place unasked.
    fn follow(&mut self, entries: &[BrowserEntry]) {
        match entries.iter().position(|e| e.key() == self.selected_key) {
            Some(i) => {
                self.selected = i;
                let live = matches!(&entries[i], BrowserEntry::Subagent(r) if is_working(r.status));
                // The answer moves above the task when an agent finishes, so show it from its start.
                if self.full_output && self.live && !live {
                    self.scroll = 0;
                }
                self.live = live;
            }
            None => {
                self.selected = self.selected.min(entries.len().saturating_sub(1));
                if !self.selected_key.is_empty() {
                    self.full_output = false;
                    self.scroll = 0;
                }
                self.selected_key = entries.get(self.selected).map(|e| e.key().to_owned()).unwrap_or_default();
            }
        }
    }
}

fn peers(snap: &SubagentSnapshot) -> impl Iterator<Item = BrowserEntry> + '_ {
    snap.peers
        .iter()
        .filter(|p| p.address.trust_tier == TrustTier::WorkspacePeer)
        .cloned()
        .map(BrowserEntry::Peer)
}

pub(crate) fn visible_entries(snap: &SubagentSnapshot, filter: TaskFilter) -> Vec<BrowserEntry> {
    let mut records: Vec<&SubagentRecord> = snap
        .records
        .iter()
        .filter(|r| match filter {
            TaskFilter::All => true,
            TaskFilter::Running => is_working(r.status),
            // Stopped and failed ones too, so the tabs add up to All.
            TaskFilter::Done => !is_working(r.status),
            TaskFilter::Peers => false,
        })
        .collect();
    records.sort_by_key(|r| start_order(&r.id));
    let mut entries: Vec<BrowserEntry> = records.into_iter().cloned().map(BrowserEntry::Subagent).collect();
    if matches!(filter, TaskFilter::All | TaskFilter::Peers) {
        entries.extend(peers(snap));
    }
    entries
}

/// The filter tabs worth offering; empty when there is nothing to filter.
fn tabs(snap: &SubagentSnapshot, current: TaskFilter) -> Vec<TaskFilter> {
    let counts = Counts::of(&snap.records);
    let split = counts.working > 0 && counts.working < snap.records.len();
    let has_peers = snap.peer_bus_enabled || peers(snap).next().is_some();
    let mut tabs = vec![TaskFilter::All];
    if split || matches!(current, TaskFilter::Running | TaskFilter::Done) {
        tabs.extend([TaskFilter::Running, TaskFilter::Done]);
    }
    if has_peers || current == TaskFilter::Peers {
        tabs.push(TaskFilter::Peers);
    }
    if tabs.len() == 1 {
        tabs.clear();
    }
    tabs
}

/// The panel's Agents section.
impl BrowserState {
    /// Start on the first working agent, else the newest one.
    pub(crate) fn start(&mut self, subagents: &crate::subagent::SubagentManager) {
        self.enabled = subagents.config().enabled;
        if self.selected_key.is_empty() {
            let entries = visible_entries(&subagents.snapshot(), self.filter);
            let working = entries.iter().position(|e| matches!(e, BrowserEntry::Subagent(r) if is_working(r.status)));
            self.select(&entries, working.unwrap_or(entries.len().saturating_sub(1)));
        }
    }

    pub(crate) fn body(&mut self, snap: &SubagentSnapshot, width: usize, height: usize, tick: usize) -> Body {
        self.follow(&visible_entries(snap, self.filter));
        let body = render(snap, self, width, height, tick);
        if self.scroll != usize::MAX {
            self.scroll = self.scroll.min(body.max_scroll);
        }
        body
    }

    /// True closes the panel.
    pub(crate) fn key(&mut self, snap: &SubagentSnapshot, key: Key, size: (usize, usize)) -> bool {
        handle_key(self, snap, &visible_entries(snap, self.filter), key, size)
    }

    pub(crate) fn click(&mut self, snap: &SubagentSnapshot, target: Click) {
        let entries = visible_entries(snap, self.filter);
        match target {
            Click::Entry(i) if i == self.selected => {
                handle_key(self, snap, &entries, Key::Enter, (80, 24));
            }
            Click::Entry(i) => self.select(&entries, i),
            Click::Filter(filter) => self.set_filter(snap, filter),
        }
    }

    fn set_filter(&mut self, snap: &SubagentSnapshot, filter: TaskFilter) {
        self.filter = filter;
        self.follow(&visible_entries(snap, filter));
        self.notice = None;
    }

    /// A dialog of this view is open.
    pub(crate) fn asking(&self) -> bool {
        self.dialog.is_some()
    }

    pub(crate) fn dialog_box(&self, snap: &SubagentSnapshot, width: usize) -> Option<Modal> {
        dialog_box(self, snap, width)
    }

    pub(crate) fn dialog_key(
        &mut self,
        term: &mut Terminal,
        subagents: &std::sync::Arc<crate::subagent::SubagentManager>,
        snap: &SubagentSnapshot,
        key: Key,
    ) -> Result<(), Error> {
        let Some(dialog) = self.dialog.take() else { return Ok(()) };
        match dialog_key(term, dialog, key)? {
            Answer::Keep(dialog) => self.dialog = Some(dialog),
            Answer::Close => {}
            Answer::Stop(id) => {
                let title = snap.records.iter().find(|r| r.id == id).map(|r| format!("{} · {}", number(&r.id), name(r)));
                let title = title.unwrap_or(id.clone());
                self.notice = Some(if subagents.user_stop(&id) {
                    format!("Stopped {title}.")
                } else {
                    format!("{title} had already finished.")
                });
            }
            Answer::StopAll => {
                let working = Counts::of(&subagents.snapshot().records).working;
                subagents.user_stop_all();
                self.notice = Some(format!("Stopped {working} {}.", plural(working)));
            }
            Answer::Send(to, body) => {
                // An agent's message shows under Messages with its delivery state.
                let listed = matches!(to, Recipient::Agent(_));
                let agent = match &to {
                    Recipient::Agent(id) => Some(id.clone()),
                    _ => None,
                };
                self.notice = match subagents.send_message_direct(to, MessageKind::Direct, Some("user".to_owned()), &body) {
                    Ok(_) => {
                        if let Some(id) = agent {
                            subagents.note_user(&id, format!("The user sent it: \"{body}\""));
                        }
                        (!listed).then(|| "Message sent.".to_owned())
                    }
                    Err(e) => Some(format!("Not sent: {e}")),
                };
            }
        }
        Ok(())
    }
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "agent" } else { "agents" }
}

/// A key on the list or the full view, whose body is `width` by `height`. True closes the view.
fn handle_key(
    state: &mut BrowserState,
    snap: &SubagentSnapshot,
    entries: &[BrowserEntry],
    key: Key,
    (width, height): (usize, usize),
) -> bool {
    let page = height.saturating_sub(4).max(1);
    let max_scroll = render(snap, state, width, height, 0).max_scroll;
    let scroll_to = |state: &mut BrowserState, to: usize| {
        state.scroll = if to >= max_scroll { usize::MAX } else { to };
    };
    let at = state.scroll.min(max_scroll);
    let back = matches!(key, Key::Cancel | Key::Interrupt | Key::Eof | Key::Text('q' | 'Q'));
    if back {
        if state.full_output {
            state.full_output = false;
            state.scroll = 0;
            state.notice = None;
            return false;
        }
        return true;
    }
    let selected = entries.get(state.selected);
    match key {
        Key::Up | Key::Text('k') if state.full_output => scroll_to(state, at.saturating_sub(1)),
        Key::Down | Key::Text('j') if state.full_output => scroll_to(state, at + 1),
        // The arrows move through the agents, so these scroll the one shown beside the list.
        Key::PageUp => scroll_to(state, at.saturating_sub(page)),
        Key::PageDown => scroll_to(state, at + page),
        Key::Mouse(mouse) => match mouse.wheel() {
            Some(-1) => scroll_to(state, at.saturating_sub(3)),
            Some(_) => scroll_to(state, at + 3),
            None => {}
        },
        Key::Home => state.scroll = 0,
        Key::End => state.scroll = usize::MAX,
        Key::Up | Key::Text('k') => {
            let n = entries.len().max(1);
            state.select(entries, (state.selected + n - 1) % n);
        }
        Key::Down | Key::Text('j') => state.select(entries, (state.selected + 1) % entries.len().max(1)),
        Key::Text('f' | 'F') if !state.full_output => {
            let tabs = tabs(snap, state.filter);
            if let Some(i) = tabs.iter().position(|t| *t == state.filter) {
                state.set_filter(snap, tabs[(i + 1) % tabs.len()]);
            }
        }
        Key::Enter | Key::Text('o' | 'O') if !state.full_output && selected.is_some() => {
            state.full_output = true;
            let working = matches!(selected, Some(BrowserEntry::Subagent(r)) if is_working(r.status));
            state.scroll = if working { usize::MAX } else { 0 };
        }
        Key::Text('i' | 'I') => state.internals = !state.internals,
        Key::Text('x') => match selected {
            Some(BrowserEntry::Subagent(r)) if is_working(r.status) => {
                state.notice = None;
                state.dialog = Some(Dialog::Stop { id: r.id.clone(), title: selected.map(BrowserEntry::title).unwrap_or_default() });
            }
            Some(BrowserEntry::Subagent(r)) => {
                state.notice = Some(format!("Nothing to stop: this agent is already {}.", state_word(r.status)));
            }
            Some(BrowserEntry::Peer(_)) => state.notice = Some("Another session can't be stopped from here.".to_owned()),
            None => {}
        },
        Key::Text('X' | 's' | 'S') => {
            let count = Counts::of(&snap.records).working;
            if count > 0 {
                state.notice = None;
                state.dialog = Some(Dialog::StopAll { count });
            } else {
                state.notice = Some("Nothing to stop: no agent is working.".to_owned());
            }
        }
        Key::Text('m' | 'M') => match selected {
            Some(BrowserEntry::Subagent(r)) if !takes_messages(r, snap) => {
                state.notice = Some(format!("This agent is {}, so it can't receive messages.", state_word(r.status)));
            }
            Some(entry) => {
                state.notice = None;
                state.dialog = Some(Dialog::Message {
                    to: entry.recipient(),
                    key: entry.key().to_owned(),
                    title: entry.title(),
                    text: String::new(),
                });
            }
            None => {}
        },
        _ => {}
    }
    false
}

enum Answer {
    Keep(Dialog),
    Close,
    Stop(String),
    StopAll,
    Send(Recipient, String),
}

fn dialog_key(term: &mut Terminal, mut dialog: Dialog, key: Key) -> Result<Answer, Error> {
    if matches!(key, Key::Cancel | Key::Interrupt | Key::Eof) {
        return Ok(Answer::Close);
    }
    Ok(match &mut dialog {
        Dialog::Stop { id, .. } => match key {
            Key::Enter | Key::Text('y' | 'Y' | 'x') => Answer::Stop(id.clone()),
            Key::Text('n' | 'N' | 'q') => Answer::Close,
            _ => Answer::Keep(dialog),
        },
        Dialog::StopAll { .. } => match key {
            Key::Enter | Key::Text('y' | 'Y' | 'X' | 's' | 'S') => Answer::StopAll,
            Key::Text('n' | 'N' | 'q') => Answer::Close,
            _ => Answer::Keep(dialog),
        },
        Dialog::Message { to, text, .. } => {
            match key {
                Key::Enter if !text.trim().is_empty() => return Ok(Answer::Send(to.clone(), text.trim().to_owned())),
                key => crate::interactive::panel::type_into(text, term, key)?,
            }
            Answer::Keep(dialog)
        }
    })
}

fn dialog_box(state: &BrowserState, snap: &SubagentSnapshot, width: usize) -> Option<Modal> {
    let caution = |title: String, body: &str, confirm: &str| Modal {
        rows: modal::text(body, width, str::to_owned),
        hint: format!("Enter {confirm}   Esc cancel"),
        tone: modal::Tone::Caution,
        ..Modal::new(title)
    };
    Some(match state.dialog.as_ref()? {
        Dialog::Stop { title, .. } => caution(
            format!("Stop {title}?"),
            "Its work so far stays here. It can't be restarted.",
            "stop",
        ),
        Dialog::StopAll { count } => caution(
            format!("Stop all {count} working {}?", plural(*count)),
            "Their work so far stays here. They can't be restarted.",
            "stop all",
        ),
        Dialog::Message { title, text, key, .. } => {
            let typed = format!("> {text}\u{2588}");
            let mut rows = modal::text(&typed, width, str::to_owned);
            rows.drain(..rows.len().saturating_sub(4));
            if let Some(r) = snap.records.iter().find(|r| &r.id == key && !takes_messages(r, snap)) {
                rows.push(crate::canvas::warning(&format!("It is now {}; a message can't reach it.", state_word(r.status))));
            }
            Modal {
                rows,
                min_rows: 2,
                hint: "Enter send   Esc cancel".to_owned(),
                ..Modal::new(format!("Message to {title}"))
            }
        }
    })
}

/// Format `/peers` summary text or handle `/peers on` / `/peers off`.
pub(crate) fn peers_command(agent: &Agent, arg: &str, fullscreen: bool) -> Result<bool, Error> {
    let trimmed = arg.trim();
    let model = agent
        .connection
        .as_ref()
        .map(|c| format!("{}/{}", c.provider, c.model));
    if trimmed.eq_ignore_ascii_case("on") || trimmed.eq_ignore_ascii_case("enable") {
        agent.subagents.set_peer_bus_enabled(true, model)?;
        let hash = agent
            .subagents
            .workspace_hash()
            .unwrap_or_else(|| "unknown".into());
        super::emit_notice(
            fullscreen,
            crate::canvas::success(&format!(
                "Workspace peer bus enabled (ws-{hash}, 0700/0600 UDS + HMAC-SHA256). Run /peers or /panel agents to inspect."
            )),
        );
        return Ok(false);
    }
    if trimmed.eq_ignore_ascii_case("off") || trimmed.eq_ignore_ascii_case("disable") {
        agent.subagents.set_peer_bus_enabled(false, None)?;
        super::emit_notice(
            fullscreen,
            crate::canvas::muted("Workspace peer bus disabled."),
        );
        return Ok(false);
    }
    if !trimmed.is_empty() {
        super::emit_notice(
            fullscreen,
            crate::canvas::warning("Usage: /peers [on|off|ui]"),
        );
        return Ok(false);
    }
    // Print concise status summary of tree + workspace peers.
    let snap = agent.subagents.snapshot();
    let mut lines = Vec::new();
    let ws_status = if snap.peer_bus_enabled {
        format!(
            "enabled (ws-{})",
            snap.workspace_hash.as_deref().unwrap_or("local")
        )
    } else {
        "disabled (run `/peers on` or pass `--peer-bus` to discover same-folder sessions)".into()
    };
    lines.push(format!(
        "{}  {}",
        crate::canvas::bold_accent("Peers & Messaging Bus"),
        crate::canvas::muted(&format!("depth {}/{}", snap.self_address.depth, snap.max_depth))
    ));
    lines.push(format!("  Workspace peer bus: {ws_status}"));
    let ws_peers: Vec<_> = snap
        .peers
        .iter()
        .filter(|p| p.address.trust_tier == TrustTier::WorkspacePeer)
        .collect();
    if ws_peers.is_empty() {
        lines.push("  Same-folder sessions: none discovered".into());
    } else {
        lines.push(format!("  Same-folder sessions ({}):", ws_peers.len()));
        for p in ws_peers {
            lines.push(format!(
                "    ● session:{} ({}) · pid={} · {}",
                p.address.session_id,
                p.address.handle,
                p.pid.map_or_else(|| "?".into(), |n| n.to_string()),
                p.model.as_deref().unwrap_or("unknown")
            ));
        }
    }
    let running = snap
        .records
        .iter()
        .filter(|r| !r.status.is_terminal())
        .count();
    lines.push(format!(
        "  Agents: {} total ({} working) · run /tasks to see them",
        snap.records.len(),
        running
    ));
    super::emit_notice(fullscreen, lines.join("\n"));
    Ok(false)
}

// ---------------------------------------------------------------------------
// Pure screen renderer
// ---------------------------------------------------------------------------

/// Key hints that fit: whole entries are dropped, never shortened. `rank` 0 stays longest.
pub(crate) fn hints(entries: &[(&str, u8)], width: usize) -> String {
    let mut kept: Vec<(&str, u8)> = entries.to_vec();
    loop {
        let line = kept.iter().map(|(t, _)| *t).collect::<Vec<_>>().join("   ");
        if UnicodeWidthStr::width(line.as_str()) <= width || kept.len() <= 1 {
            return line;
        }
        let worst = (0..kept.len()).max_by_key(|&i| kept[i].1).unwrap_or(0);
        kept.remove(worst);
    }
}

fn wrap(text: &str, indent: &str, width: usize) -> Vec<String> {
    crate::interactive::strip_ansi_and_controls(text, true)
        .lines()
        .flat_map(|line| match line.trim() {
            "" => vec![String::new()],
            _ => crate::session_picker::wrap_with_hang(line, indent, indent, width.max(8)),
        })
        .collect()
}

fn delivery(r: &SubagentRecord, m: &BusMessageRecord) -> &'static str {
    // Only a direct typo child reports when it takes a message in.
    if m.read {
        "read"
    } else if r.depth > 1 || r.harness != "typo" {
        "sent"
    } else if is_working(r.status) {
        "waiting, read after this step"
    } else {
        match r.status {
            SubagentStatus::Aborted => "not read: stopped first",
            SubagentStatus::Failed => "not read: it failed first",
            _ => "not read: it finished first",
        }
    }
}

fn message_lines(r: &SubagentRecord, messages: &[BusMessageRecord], width: usize) -> Vec<String> {
    let to_it = |m: &&BusMessageRecord| m.to_label == r.id || m.to_label.eq_ignore_ascii_case(&r.handle);
    let from_it = |m: &&BusMessageRecord| m.from_id == r.id;
    let mut lines = Vec::new();
    for m in messages.iter().filter(|m| m.topic.as_deref() != Some("abort")) {
        if to_it(&m) {
            let line = if m.topic.as_deref() == Some("user") {
                format!("You: {} ({})", m.text, delivery(r, m))
            } else {
                format!("Main agent: {}", m.text)
            };
            lines.extend(wrap(&line, "  ", width));
        } else if from_it(&m) {
            lines.extend(wrap(&format!("It wrote: {}", m.text), "  ", width));
        }
    }
    lines
}

/// Everything about one entry. `full` shows every step and all output.
fn detail_lines(
    entry: &BrowserEntry,
    snap: &SubagentSnapshot,
    internals: bool,
    full: bool,
    width: usize,
) -> Vec<String> {
    let label = crate::canvas::bold_accent;
    let mut out = Vec::new();
    let r = match entry {
        BrowserEntry::Subagent(r) => r,
        BrowserEntry::Peer(p) => {
            out.push(label("Another typo session in this folder"));
            out.extend(wrap(
                &format!(
                    "Status {} · model {} · pid {}",
                    p.status,
                    p.model.as_deref().unwrap_or("unknown"),
                    p.pid.map_or_else(|| "?".into(), |n| n.to_string()),
                ),
                "  ",
                width,
            ));
            for m in snap.messages.iter().filter(|m| m.from_id == p.address.agent_id || m.to_label == p.address.session_id) {
                out.extend(wrap(&format!("{}: {}", m.from_handle, m.text), "  ", width));
            }
            return out;
        }
    };
    if internals {
        let tools = if r.allowed_tools.is_empty() { "none".to_owned() } else { r.allowed_tools.join(", ") };
        for line in [
            format!("Id {} · handle {}", r.id, r.handle),
            format!("Depth {}/{} · parent {}", r.depth, r.max_depth, if r.parent_id == "coordinator" { "main agent" } else { &r.parent_id }),
            format!("Harness {} ({}) · model {}/{}", r.harness, r.transport, r.provider, r.model),
            format!("Mode {} · tools {tools}", r.mode),
            format!("{} tokens · {} tool call{}", format_tokens(r.usage.total_tokens), r.tool_calls.len(), if r.tool_calls.len() == 1 { "" } else { "s" }),
        ] {
            out.extend(wrap(&line, "", width).iter().map(|l| crate::canvas::muted(l)));
        }
    }
    let mut section = |title: &str, body: Vec<String>| {
        if !body.is_empty() {
            if !out.is_empty() {
                out.push(String::new());
            }
            out.push(label(title));
            out.extend(body);
        }
    };
    if let Some((summary_text, loading)) = crate::aside::subagent_summary_for(r) {
        let summary_lines = match summary_text {
            Some(text) => wrap(&text, "  ", width),
            None if loading => vec![crate::canvas::dim("  Summarizing…")],
            None => Vec::new(),
        };
        section("Summary", summary_lines);
    }
    let skip = if full { 0 } else { r.tool_calls.len().saturating_sub(3) };
    let steps = r.tool_calls[skip..]
        .iter()
        .map(|t| {
            let mark = match t.status.as_str() {
                "ok" => "✓",
                "error" => "✗",
                _ if is_working(r.status) => "…",
                // Cut off when the agent stopped.
                _ => "✗",
            };
            // The name is whatever the child's model or harness sent.
            let line = format!("  {mark} {} {}", first_line(&t.name), first_line(&t.summary));
            crate::footer::truncate(line.trim_end(), width, "…")
        })
        .collect();
    let steps: Vec<String> = steps;
    let steps_title = if full { "Steps" } else { "Recent steps" };
    let mut task = wrap(&r.task, "  ", width);
    if !full && task.len() > 2 {
        let more = task.len() - 2;
        task.truncate(2);
        task.push(crate::canvas::dim(&format!(
            "  … (+{more} more lines · Enter to open)"
        )));
    }
    let messages = message_lines(r, &snap.messages, width);
    // People open an agent to see what it is doing or found, not what it was told. The open
    // view of a working agent follows its newest output, so there the output comes last.
    let following = full && is_working(r.status);
    let answered: Vec<String> = crate::subagent::answer::detail_lines(&r.answered)
        .iter()
        .map(|line| crate::footer::truncate(line, width, "…"))
        .collect();
    if following {
        section("Task", task.clone());
        section("Messages", messages.clone());
        section(steps_title, steps.clone());
        section(crate::subagent::answer::HEADING, answered.clone());
    }

    if r.status == SubagentStatus::Failed {
        section("Error", wrap(&failure(r), "  ", width));
    }
    // The transcript keeps what was said between tool calls; the final output may add to it.
    let transcript = r.transcript.trim_end();
    let last = r.final_output.as_deref().unwrap_or("").trim();
    let body = if transcript.trim().is_empty() {
        last.to_owned()
    } else if !full && r.status == SubagentStatus::Completed && !last.is_empty() {
        last.to_owned()
    } else if !last.is_empty() && !transcript.contains(last) {
        format!("{transcript}\n{last}")
    } else {
        transcript.to_owned()
    };
    let mut body = wrap(&body, "  ", width);
    let title = match r.status {
        SubagentStatus::Completed => "Answer",
        SubagentStatus::Running | SubagentStatus::Queued => {
            if !full {
                body.drain(..body.len().saturating_sub(5));
            }
            "Output so far"
        }
        _ => "Output before it ended",
    };
    section(title, body);
    if !following {
        section(steps_title, steps);
        section(crate::subagent::answer::HEADING, answered);
        section("Messages", messages);
        section("Task", task);
    }
    out
}

fn entry_line(entry: &BrowserEntry, names: &std::collections::HashMap<String, String>, is_sel: bool, name_w: usize, width: usize, tick: usize) -> String {
    let marker = if is_sel { "→ " } else { "  " };
    let line = match entry {
        BrowserEntry::Subagent(r) => agent_row(r, &names[&r.id], marker, name_w, width, tick, is_sel),
        BrowserEntry::Peer(p) => pad_or_clip(
            &format!("{marker}● {}  {}", entry.title(), p.model.as_deref().unwrap_or("")),
            width,
        ),
    };
    if is_sel { crate::canvas::selected_row(&line) } else { line }
}

fn list_lines(
    snap: &SubagentSnapshot,
    entries: &[BrowserEntry],
    state: &BrowserState,
    width: usize,
    rows: usize,
    tick: usize,
) -> Vec<(String, Option<usize>)> {
    if entries.is_empty() {
        let none = match state.filter {
            TaskFilter::Running => "No agent is working.",
            TaskFilter::Done => "No agent has finished yet.",
            TaskFilter::Peers => "No other typo session in this folder. /peers on finds them.",
            TaskFilter::All => "No agents yet.",
        };
        return wrap(none, "  ", width).into_iter().map(|l| (l, None)).collect();
    }
    let names = names(&snap.records);
    let name_w = name_column(&names, width);
    let mut start = state.selected.saturating_sub(rows / 2).min(entries.len().saturating_sub(rows));
    let mut shown = rows.min(entries.len() - start);
    // Say what is off screen rather than letting the list look complete.
    let overflow = entries.len() > rows && rows > 1;
    if overflow {
        shown = rows - 1;
        start = state.selected.saturating_sub(shown / 2).min(entries.len() - shown);
    }
    let mut lines: Vec<(String, Option<usize>)> = (start..start + shown)
        .map(|i| (entry_line(&entries[i], &names, i == state.selected, name_w, width, tick), Some(i)))
        .collect();
    if overflow {
        lines.push((crate::canvas::muted(&format!("    {} more (↑↓)", entries.len() - shown)), None));
    }
    lines
}

/// What Enter puts in the prompt when there are no agents.
pub(crate) const EXAMPLE: &str = "Use 3 agents in parallel: each writes a haiku about a different color.";

/// No agents at all, rather than none under the open filter.
fn nothing_yet(snap: &SubagentSnapshot, state: &BrowserState) -> bool {
    snap.records.is_empty() && state.filter == TaskFilter::All && visible_entries(snap, state.filter).is_empty()
}

/// Shown instead of the list while there are no agents, in the middle of the view.
fn empty_lines(enabled: bool, earlier: bool, width: usize, room: usize) -> Vec<String> {
    let (title, about) = if !enabled {
        (
            "Agents are turned off.",
            "--tools, --no-tools, --no-builtin-tools, --no-subagents and the subagents or defaultTools settings do that.\n\nTo use them, restart typo with --subagents, and without --no-tools or --no-subagents.",
        )
    } else if earlier {
        (
            "No agents since this session was opened again.",
            "What the earlier ones answered is in the conversation. New agents appear here while they work.",
        )
    } else {
        ("No agents yet.", "Ask for work to be split up. Agents appear here while they work, so you can watch, message or stop them.")
    };
    // Wide enough for the example on one line.
    let column = width.min(72);
    let mut lines: Vec<String> = wrap(title, "", column).iter().map(|l| crate::canvas::bold_accent(l)).collect();
    lines.push(String::new());
    lines.extend(wrap(about, "", column).iter().map(|l| crate::canvas::muted(l)));
    if enabled {
        let example = wrap(EXAMPLE, "", column);
        // A short window keeps the example, which its key refers to, over the explanation.
        if lines.len() + 1 + example.len() > room {
            lines.truncate(1);
        }
        if lines.len() + 1 + example.len() < room {
            lines.push(String::new());
        }
        lines.extend(example);
        // The keys are also at the bottom, so this goes when it does not fit whole.
        let keys = wrap("Press Enter to put this in your prompt, or N to ask for something else.", "", column);
        if lines.len() + 1 + keys.len() <= room {
            lines.push(String::new());
            lines.extend(keys.iter().map(|l| crate::canvas::muted(l)));
        }
        let (w, h) = crate::crew::PORTRAIT;
        if crate::crew::enabled() && width >= w * 3 + 4 && room > lines.len() + h {
            let bots = [1, 2, 3].map(|n| crate::crew::portrait(n, crate::crew::Mood::Done, 0));
            let mut art: Vec<String> = (0..h).map(|y| bots.each_ref().map(|b| b[y].as_str()).join("  ")).collect();
            art.push(String::new());
            lines.splice(0..0, art);
        }
    }
    // A little above the middle, where the eye lands first.
    let top = room.saturating_sub(lines.len()) / 3;
    let centered = lines.into_iter().map(|l| match width.saturating_sub(crate::width::visible_width(&l)) / 2 {
        _ if l.is_empty() => l,
        left => format!("{}{l}", " ".repeat(left)),
    });
    std::iter::repeat_n(String::new(), top).chain(centered).collect()
}

/// The whole view as rows, with what can be clicked and the keys that work now.
fn render(
    snap: &SubagentSnapshot,
    state: &BrowserState,
    width: usize,
    height: usize,
    tick: usize,
) -> Body {
    let inner = width.max(22);
    let body_h = height.max(5);
    let mut hits: Vec<Hit> = Vec::new();
    let entries = visible_entries(snap, state.filter);
    let selected = entries.get(state.selected);
    let working = matches!(selected, Some(BrowserEntry::Subagent(r)) if is_working(r.status));
    let many = Counts::of(&snap.records).working > 1;
    let notice = state.notice.as_deref().map(|n| crate::canvas::warning(&clean(n)));
    let rule = |w: usize| crate::canvas::muted(&"─".repeat(w));
    let detail_title = |w: usize| match selected {
        Some(entry @ BrowserEntry::Subagent(r)) => format!(
            "{}   {} {}",
            crate::canvas::bold_accent(&crate::footer::truncate(&entry.title(), w.saturating_sub(18), "…")),
            paint(r.status)(state_word(r.status)),
            crate::canvas::muted(&clock(r.elapsed_ms())),
        ),
        Some(entry) => crate::canvas::bold_accent(&entry.title()),
        None => String::new(),
    };

    let mut rows: Vec<String> = Vec::with_capacity(height);
    let mut max_scroll = 0;
    let mut keys: Vec<(&str, u8)> = Vec::new();

    if state.full_output && selected.is_some() {
        let entry = selected.expect("checked");
        rows.push(detail_title(inner));
        rows.push(notice.unwrap_or_default());
        let lines = detail_lines(entry, snap, state.internals, true, inner);
        let room = body_h.saturating_sub(rows.len());
        max_scroll = lines.len().saturating_sub(room);
        rows.extend(lines.into_iter().skip(state.scroll.min(max_scroll)).take(room));
        if max_scroll > 0 {
            keys.push(("↑↓ scroll", 2));
        }
    } else {
        rows.push(heading(&snap.records).1);
        let tabs = tabs(snap, state.filter);
        if !tabs.is_empty() {
            let mut x = 0;
            let line: Vec<String> = tabs
                .iter()
                .map(|t| {
                    let text = format!("{} {}", t.label(), visible_entries(snap, *t).len());
                    let w = text.len() + 2;
                    hits.push(Hit { y: 1, x: x..x + w, target: Target::Agent(Click::Filter(*t)) });
                    x += w + 1;
                    if *t == state.filter {
                        crate::canvas::selected_row(&format!("[{text}]"))
                    } else {
                        crate::canvas::muted(&format!(" {text} "))
                    }
                })
                .collect();
            rows.push(line.join(" "));
        }
        rows.push(String::new());
        let room = body_h.saturating_sub(rows.len());
        let detail = |w: usize| {
            selected.map_or_else(Vec::new, |e| detail_lines(e, snap, state.internals, false, w))
        };
        // Cut the detail to its box, and say where the rest is.
        let boxed = |lines: Vec<String>, h: usize, max_scroll: &mut usize| {
            if lines.len() <= h || h < 2 {
                return lines.into_iter().take(h).collect();
            }
            let room = h - 1;
            *max_scroll = lines.len() - room;
            let top = state.scroll.min(*max_scroll);
            let below = lines.len() - top - room;
            let mut lines: Vec<String> = lines.into_iter().skip(top).take(room).collect();
            lines.push(crate::canvas::muted(&if below > 0 {
                format!("↓ {below} more · PgDn")
            } else {
                "End · PgUp".to_owned()
            }));
            lines
        };
        if nothing_yet(snap, state) {
            rows.extend(empty_lines(state.enabled, snap.earlier, inner, room).into_iter().take(room));
            if state.offers_example(snap) {
                keys.push(("Enter try the example", 1));
            }
        } else if selected.is_none() {
            rows.extend(list_lines(snap, &entries, state, inner, room, tick).into_iter().map(|(l, _)| l));
        } else if inner >= 98 {
            let left = (inner * 45 / 100).min(70);
            let right = inner - left - 3;
            let list = list_lines(snap, &entries, state, left, room, tick);
            hits.extend(entry_hits(&list, rows.len(), left));
            let mut side = vec![detail_title(right)];
            if crate::crew::enabled()
                && room >= 18
                && right >= 44
                && let Some(BrowserEntry::Subagent(r)) = selected
            {
                // The title stands beside the bot.
                let title = side.remove(0);
                side = crate::crew::portrait(crew_number(r), mood(r.status), crate::crew::step(tick));
                let w = right - crate::crew::PORTRAIT.0 - 3;
                side[3].push_str(&format!("   {}", crate::footer::truncate(&title, w, "…")));
                side.push(String::new());
            }
            side.extend(notice.clone());
            side.extend(boxed(detail(right), room.saturating_sub(side.len()), &mut max_scroll));
            let bar = crate::canvas::muted("│");
            for i in 0..room {
                let l = pad_or_clip_styled(list.get(i).map(|(l, _)| l.clone()).unwrap_or_default(), left);
                rows.push(format!("{l} {bar} {}", side.get(i).map_or("", String::as_str)));
            }
        } else {
            let list_h = entries.len().min((room * 2 / 5).max(3));
            let list = list_lines(snap, &entries, state, inner, list_h, tick);
            hits.extend(entry_hits(&list, rows.len(), inner));
            rows.extend(list.into_iter().map(|(l, _)| l));
            rows.push(rule(inner));
            rows.push(detail_title(inner));
            rows.extend(notice.clone());
            let lines = detail(inner);
            rows.extend(boxed(lines, body_h.saturating_sub(rows.len()), &mut max_scroll));
        }
        if selected.is_some() {
            keys.push(("↑↓ move", 3));
            keys.push(("Enter open", 1));
            if max_scroll > 0 {
                keys.push(("PgUp/PgDn scroll", 2));
            }
        }
        if !tabs.is_empty() {
            keys.push(("F filter", 5));
        }
    }
    if matches!(selected, Some(BrowserEntry::Peer(_)))
        || matches!(selected, Some(BrowserEntry::Subagent(r)) if takes_messages(r, snap))
    {
        keys.push(("M message", 2));
    }
    if working {
        // Outlasts the other keys: a narrow terminal must still say how to stop.
        keys.push(("X stop", 1));
    }
    if many {
        keys.push(("Shift+X stop all", 4));
    }
    if matches!(selected, Some(BrowserEntry::Subagent(_))) {
        keys.push(("I details", 6));
    }
    if !state.full_output {
        keys.push(("1-8 section", 7));
    }
    keys.push((if state.full_output { "Esc back" } else { "Esc close" }, 0));

    rows.truncate(body_h);
    Body { rows, hits, keys: keys.into_iter().map(|(k, rank)| (k.to_owned(), rank)).collect(), max_scroll, page: 1 }
}

fn entry_hits(list: &[(String, Option<usize>)], top: usize, width: usize) -> Vec<Hit> {
    list.iter()
        .enumerate()
        .filter_map(|(y, (_, i))| i.map(|i| Hit { y: top + y, x: 0..width, target: Target::Agent(Click::Entry(i)) }))
        .collect()
}

fn pad_or_clip(text: &str, width: usize) -> String {
    let clipped = crate::session_picker::clipped_ellipsis(text, width);
    let vis = UnicodeWidthStr::width(clipped.as_str());
    if vis < width {
        format!("{clipped}{}", " ".repeat(width - vis))
    } else {
        clipped
    }
}

pub(crate) fn format_tokens(n: u64) -> String {
    crate::usage::format_tokens(n)
}

/// Rows the live panel shows before `+N more`.
const PANEL_ROWS: usize = 5;

/// The live agent panel above the prompt: one row per agent of the current batch,
/// so its height only changes when another agent starts.
pub(crate) fn render_live_panel(batch: &[SubagentRecord], width: usize, idle: bool) -> Vec<String> {
    if batch.is_empty() || width < 28 {
        return Vec::new();
    }
    let box_w = width - 2;
    let inner_w = box_w - 2;
    let tick = (crate::bus::now_ms() / 120) as usize;
    let border = crate::canvas::border_accent;
    let edge = |left: &str, plain: &str, styled: &str, right: &str| {
        let text_w = UnicodeWidthStr::width(plain);
        let room = box_w.saturating_sub(5);
        let (text, used) = if text_w > room {
            (pad_or_clip(plain, room), room)
        } else {
            (styled.to_owned(), text_w)
        };
        format!(
            " {} {text} {} ",
            border(&format!("{left}─")),
            border(&format!("{}{right}", "─".repeat(box_w.saturating_sub(used + 5)))),
        )
    };
    let (plain, styled) = heading(batch);
    let mut rows = vec![edge("╭", &plain, &styled, "╮")];
    let bar = border("│");
    let names = names(batch);
    let name_w = name_column(&names, inner_w);
    // Too many for the panel: the working ones matter most. Order stays start order.
    let mut shown: Vec<usize> = (0..batch.len()).collect();
    shown.sort_by_key(|&i| !is_working(batch[i].status));
    shown.truncate(PANEL_ROWS);
    shown.sort_unstable();
    for r in shown.iter().map(|&i| &batch[i]) {
        rows.push(format!(" {bar}{}{bar} ", agent_row(r, &names[&r.id], " ", name_w, inner_w, tick, false)));
    }
    if batch.len() > PANEL_ROWS {
        let more = format!(" +{} more · /panel", batch.len() - PANEL_ROWS);
        rows.push(format!(" {bar}{}{bar} ", crate::canvas::muted(&pad_or_clip(&more, inner_w))));
    }
    let hint = if Counts::of(batch).working == 0 {
        "/panel for details"
    } else if idle {
        "/panel to watch or stop"
    } else {
        "/panel to watch or stop · Esc twice stops all"
    };
    let hint = if UnicodeWidthStr::width(hint) > box_w.saturating_sub(5) { "/panel" } else { hint };
    rows.push(edge("╰", hint, &crate::canvas::muted(hint), "╯"));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::AgentAddress;
    use crate::subagent::SubagentUsage;

    use std::time::Instant;

    #[test]
    fn agents_turned_off_names_every_cause_and_the_way_out() {
        let text = empty_lines(false, false, 200, 24).join("\n");
        assert!(text.contains("--tools,") && text.contains("with --subagents"), "{text}");
    }

    #[test]
    fn a_childs_tool_name_cannot_control_the_terminal() {
        let snap = sample_snapshot();
        let mut record = snap.records[0].clone();
        record.tool_calls = vec![crate::subagent::SubagentToolTrace {
            name: "bash\x1b]0;PWNED\x07\x1b[2J\r\nX".into(),
            summary: String::new(),
            status: "ok".into(),
            duration_ms: None,
        }];
        let text = detail_lines(&BrowserEntry::Subagent(record), &snap, false, true, 80).join("\n");
        assert!(!text.contains("PWNED") && !text.contains("\x1b[2J") && !text.contains('\r'), "{text:?}");
        assert!(text.contains("bash"));
    }

    #[test]
    fn a_wide_panel_gives_names_more_room() {
        let names = std::collections::HashMap::from([("sa-1".to_owned(), "n".repeat(60))]);
        assert_eq!([50, 76, 96, 160].map(|width| name_column(&names, width)), [28, 25, 38, 48]);
    }

    #[test]
    fn running_subagent_row_reserves_live_streaming_tokens_and_preserves_detail() {
        let mut r = sample_snapshot().records.remove(0);
        r.status = SubagentStatus::Running;
        r.active_tool = Some("grep TODO_LONG_PATTERN_IN_THE_CODEBASE".into());
        r.usage.output_tokens = 200;
        r.stream_chars = 4000; // +1.0k -> 1.2k
        let text = activity(&r);
        assert!(text.starts_with("Searching TODO_LONG_PATTERN"), "{text}");
        let row = agent_row(&r, "Researcher", "  ", 12, 80, 0, true);
        assert!(row.contains("↓1.2k"), "{row}");
    }

    #[test]
    fn a_failed_agent_says_why_without_raw_json() {
        let mut record = sample_snapshot().records.remove(0);
        record.error = Some("429: {\"message\":\"slow down\"}".into());
        assert_eq!(failure(&record), "OpenRouter is limiting your requests. Wait a minute, or choose another model with /model.");
        record.error = Some("404: {\"message\":\"No endpoints found that support tool use.\"}".into());
        assert!(failure(&record).starts_with("deepseek/deepseek-chat cannot use tools"));
        record.error = Some("Aborted".into());
        assert_eq!(failure(&record), "Aborted");
    }

    #[test]
    fn a_finished_agent_takes_messages_only_while_its_conversation_is_held() {
        let mut snap = sample_snapshot();
        let mut done = snap.records[0].clone();
        done.status = SubagentStatus::Completed;
        done.harness = "typo".into();
        assert!(!takes_messages(&done, &snap));
        snap.resumable.insert(done.id.clone());
        assert!(takes_messages(&done, &snap));
    }

    fn sample_snapshot() -> SubagentSnapshot {
        SubagentSnapshot {
            earlier: false,
            resumable: Default::default(),
            records: vec![
                SubagentRecord {
                    sent: None,
                    in_line: false,
                    stream_chars: 0,
                    answered: Vec::new(),
                    id: "sa-1".into(),
                    handle: "researcher-1".into(),
                    role: "Codebase Researcher".into(),
                    parent_id: "coordinator".into(),
                    depth: 1,
                    max_depth: 3,
                    background: false,
                    task: "Inspect src/agent.rs parallel batching".into(),
                    provider: "openrouter".into(),
                    model: "deepseek/deepseek-chat".into(),
                    mode: "read_only".into(),
                    allowed_tools: vec!["read".into(), "grep".into()],
                    harness: "typo".into(),
                    transport: "local-rpc".into(),
                    status: SubagentStatus::Running,
                    started_at: Instant::now(),
                    started_ms: 0,
                    finished_at: None,
                    active_tool: Some("read src/agent.rs".into()),
                    tool_calls: vec![],
                    transcript: "Checking parallel_tool_batch...".into(),
                    messages_count: 1,
                    usage: SubagentUsage {
                        input_tokens: 300,
                        output_tokens: 120,
                        total_tokens: 420,
                        cost: 0.0,
                        ..Default::default()
                    },
                    final_output: None,
                    error: None,
                    pid: Some(12345),
                    persistent_session_id: None,
                    result_file: None,
                    run: 0,
                },
                SubagentRecord {
                    sent: None,
                    in_line: false,
                    stream_chars: 0,
                    answered: Vec::new(),
                    id: "sa-1.1".into(),
                    handle: "leaf-grep".into(),
                    role: "Grep Leaf".into(),
                    parent_id: "sa-1".into(),
                    depth: 2,
                    max_depth: 3,
                    background: false,
                    task: "Find all callers".into(),
                    provider: "openrouter".into(),
                    model: "deepseek/deepseek-chat".into(),
                    mode: "read_only".into(),
                    allowed_tools: vec!["grep".into()],
                    harness: "typo".into(),
                    transport: "local-rpc".into(),
                    status: SubagentStatus::Completed,
                    started_at: Instant::now(),
                    started_ms: 0,
                    finished_at: Some(Instant::now()),
                    active_tool: None,
                    tool_calls: vec![],
                    transcript: "Found 4 callers.".into(),
                    messages_count: 0,
                    usage: SubagentUsage::default(),
                    final_output: Some("Found 4 callers.".into()),
                    error: None,
                    pid: None,
                    persistent_session_id: None,
                    result_file: None,
                    run: 0,
                },
            ],
            messages: vec![BusMessageRecord {
                id: "msg-1".into(),
                timestamp_ms: 0,
                from_id: "sa-1".into(),
                from_handle: "researcher-1".into(),
                from_depth: 1,
                trust_tier: "subagent".into(),
                to_label: "coordinator".into(),
                topic: Some("findings".into()),
                text: "Found parallel_tool_batch at line 3130".into(),
                read: false,
            }],
            peers: vec![],
            peer_bus_enabled: true,
            workspace_hash: Some("abcdef123456".into()),
            self_address: AgentAddress::local_coordinator("sess-1"),
            max_depth: 3,
        }
    }

    fn plain(screen: &str) -> String {
        // Cursor moves mark the rows; everything else is styling.
        let rows = screen.replace("\x1b[2K", "\n");
        crate::interactive::strip_ansi_and_controls(&rows, true)
    }

    fn screen(snap: &SubagentSnapshot, state: &BrowserState, w: usize, h: usize) -> String {
        use crate::interactive::panel::{Section, view};
        let body = render(snap, state, w - 2, h - view::CHROME, 0);
        plain(&view::frame(&view::screen(Section::Agents, 0, body, None, &view::Search { text: "", typing: false, found: 0 }, w, h).0, w))
    }

    #[test]
    fn counts_and_wording_have_one_source() {
        let snap = sample_snapshot();
        assert_eq!(Counts::of(&snap.records), Counts { working: 1, waiting: 0, done: 1, stopped: 0, failed: 0 });
        assert_eq!(Counts::of(&snap.records).summary().0, "1 working · 1 finished");
        let all = Counts { working: 0, waiting: 0, done: 3, stopped: 1, failed: 0 };
        assert_eq!(all.summary().0, "3 finished · 1 stopped");
        assert_eq!(Counts { failed: 1, ..all }.summary().0, "3 finished · 1 stopped · 1 failed");
        assert_eq!(Counts { done: 0, ..all }.summary().0, "1 stopped");
        assert_eq!(Counts { working: 3, waiting: 2, ..Counts::default() }.summary().0, "1 working · 2 waiting");
    }

    #[test]
    fn working_and_finished_add_up_to_all() {
        let mut snap = sample_snapshot();
        for status in [SubagentStatus::Aborted, SubagentStatus::Failed] {
            let mut record = snap.records[0].clone();
            (record.id, record.status) = (format!("{status:?}"), status);
            snap.records.push(record);
        }
        let [running, done] = [TaskFilter::Running, TaskFilter::Done].map(|tab| visible_entries(&snap, tab).len());
        assert_eq!(running + done, snap.records.len());
    }

    #[test]
    fn agents_keep_start_order_and_are_named_by_their_task() {
        let mut snap = sample_snapshot();
        let mut tenth = snap.records[0].clone();
        tenth.id = "sa-10".into();
        tenth.handle = "sa-10".into();
        tenth.role = "sa-10".into();
        tenth.task = "Write a haiku about red\nand return it".into();
        let mut second = snap.records[0].clone();
        second.id = "sa-2".into();
        second.handle = "blue-haiku".into();
        snap.records.insert(0, tenth);
        snap.records.push(second);
        let entries = visible_entries(&snap, TaskFilter::All);
        let titles: Vec<String> = entries.iter().map(BrowserEntry::title).collect();
        assert_eq!(titles, ["1 · researcher-1", "1.1 · leaf-grep", "2 · blue-haiku", "10 · Write a haiku about red"]);
    }

    #[test]
    fn a_title_names_the_agent_unless_two_share_it() {
        let mut records = sample_snapshot().records;
        records.truncate(1);
        for (i, role) in ["Web page", "API server", "worker"].iter().enumerate() {
            let mut r = records[0].clone();
            r.id = format!("sa-{}", i + 7);
            r.handle = r.id.clone();
            r.role = (*role).into();
            r.task = format!("Implement part {i} of the app");
            records.push(r);
        }
        let shown = |records: &[SubagentRecord]| records[1..].iter().map(|r| names(records)[&r.id].clone()).collect::<Vec<_>>();
        assert_eq!(shown(&records)[..2], ["Web page", "API server"]);
        assert!(shown(&records)[2].contains("part 2"), "a shared role still shows the task");
        records[2].role = "Web page".into();
        let twins = shown(&records);
        assert_ne!(twins[0], twins[1], "{twins:?}");
    }

    #[test]
    fn opening_an_agent_shows_its_output_before_its_instructions() {
        let mut snap = sample_snapshot();
        snap.records[0].task = "instruction ".repeat(600);
        snap.records[1].task = "instruction ".repeat(600);
        let mut state = BrowserState::new(TaskFilter::All);
        let open = |state: &mut BrowserState| {
            handle_key(state, &snap, &visible_entries(&snap, TaskFilter::All), Key::Enter, (100, 30));
            screen(&snap, state, 100, 30)
        };
        // Working: follows the newest output.
        assert!(open(&mut state).contains("Checking parallel_tool_batch"));
        // Finished: starts at the answer.
        let mut state = BrowserState::new(TaskFilter::All);
        state.select(&visible_entries(&snap, TaskFilter::All), 1);
        let text = open(&mut state);
        assert!(text.find("Found 4 callers.").unwrap() < text.find("instruction").unwrap(), "{text}");
    }

    #[test]
    fn agents_with_the_same_opening_are_named_by_what_differs() {
        let mut records = sample_snapshot().records;
        records.truncate(1);
        for (i, colour) in ["red", "blue"].iter().enumerate() {
            let mut r = records[0].clone();
            r.id = format!("sa-{}", i + 7);
            (r.handle, r.role) = (r.id.clone(), r.id.clone());
            r.task = format!("Write a one-line haiku about {colour} and return it");
            records.push(r);
        }
        let names = names(&records);
        assert_eq!((names["sa-7"].as_str(), names["sa-8"].as_str()), ("…red and return it", "…blue and return it"));
        assert_eq!(names[&records[0].id], name(&records[0]));
    }

    #[test]
    fn batches_split_only_after_a_quiet_gap() {
        let mut snap = sample_snapshot();
        let now = Instant::now();
        let ago = |s| now.checked_sub(std::time::Duration::from_secs(s)).unwrap_or(now);
        snap.records[0].started_at = ago(100);
        snap.records[0].finished_at = Some(ago(90));
        snap.records[0].status = SubagentStatus::Completed;
        snap.records[1].started_at = ago(50);
        snap.records[1].finished_at = Some(ago(40));
        assert_eq!(latest_batch(&snap.records).len(), 1, "a quiet gap starts a new batch");
        assert!(!batch_is_current(&latest_batch(&snap.records)));
        snap.records[1].started_at = ago(95);
        assert_eq!(latest_batch(&snap.records).len(), 2, "overlapping agents count together");
    }

    #[test]
    fn view_shows_task_and_hides_internals_at_every_size() {
        let snap = sample_snapshot();
        let mut state = BrowserState::new(TaskFilter::All);
        for (w, h) in [(120, 36), (80, 24), (60, 21)] {
            let text = screen(&snap, &state, w, h);
            for wanted in ["1 working · 1 finished", "researcher-1", "leaf-grep", "working", "Task", "Inspect src/agent.rs", "Esc close", "X stop"] {
                assert!(text.contains(wanted), "{wanted} at {w}x{h}:\n{text}");
            }
            assert!(!text.contains("depth") && !text.contains("deepseek"), "internals at {w}x{h}");
            for row in text.lines() {
                assert!(crate::width::visible_width(row) <= w, "{w}x{h}: {row:?}");
            }
        }
        let mut long = sample_snapshot();
        long.records[0].task = format!("{}lastword", "word ".repeat(30));
        for w in [100, 101, 120] {
            // Beside the list the task is two lines; opened, all of it wraps.
            let beside = screen(&long, &state, w, 36);
            assert!(beside.contains("Enter to open") && !beside.contains("lastword"), "at {w}:\n{beside}");
            let mut opened = BrowserState::new(TaskFilter::All);
            let entries = visible_entries(&long, TaskFilter::All);
            opened.select(&entries, entries.iter().position(|e| e.key() == long.records[0].id).unwrap());
            handle_key(&mut opened, &long, &entries, Key::Enter, (w, 36));
            let full = screen(&long, &opened, w, 36);
            assert!(full.contains("lastword"), "task must wrap, not be cut, at {w}:\n{full}");
        }
        state.internals = true;
        assert!(screen(&snap, &state, 120, 36).contains("Depth 1/3"));
    }

    #[test]
    fn hints_drop_whole_keys_and_keep_escape() {
        let keys = [("↑↓ move", 3), ("Enter open", 1), ("M message", 2), ("Esc back", 0)];
        assert_eq!(hints(&keys, 80), "↑↓ move   Enter open   M message   Esc back");
        assert_eq!(hints(&keys, 36), "Enter open   M message   Esc back");
        assert_eq!(hints(&keys, 10), "Esc back");
    }

    #[test]
    fn empty_view_suggests_a_prompt() {
        let mut snap = sample_snapshot();
        snap.records.clear();
        snap.messages.clear();
        snap.peer_bus_enabled = false;
        let text = screen(&snap, &BrowserState::new(TaskFilter::All), 80, 24);
        assert!(text.contains("No agents yet.") && text.contains("Use 3 agents in parallel"), "{text}");
        assert!(text.contains("Enter try the example"), "{text}");
        // The smallest panel still says what to ask for.
        for (w, h) in [(60, 14), (80, 11), crate::interactive::panel::view::MIN] {
            let small = screen(&snap, &BrowserState::new(TaskFilter::All), w, h);
            assert!(small.contains("Use 3 agents in"), "{small}");
        }
        // Turned off, there is nothing to try.
        let mut off = BrowserState::new(TaskFilter::All);
        off.enabled = false;
        let text = screen(&snap, &off, 80, 24);
        assert!(text.contains("Agents are turned off.") && !text.contains("Enter try the example"), "{text}");
    }

    #[test]
    fn the_agent_beside_the_list_scrolls_and_the_next_one_starts_at_the_top() {
        let mut snap = sample_snapshot();
        // A finished agent's answer is shown whole beside the list; its task is not.
        snap.records[0].status = SubagentStatus::Completed;
        snap.records[0].transcript.clear();
        snap.records[0].final_output = Some((1..=80).map(|n| format!("line {n}")).collect::<Vec<_>>().join("\n"));
        for size in [(120, 30), (80, 24)] {
            let mut state = BrowserState::new(TaskFilter::All);
            let entries = visible_entries(&snap, TaskFilter::All);
            let at = entries.iter().position(|e| e.key() == snap.records[0].id).unwrap();
            state.select(&entries, at);
            let first = screen(&snap, &state, size.0, size.1);
            // The list row previews the first line too: look in the pane.
            let top = |text: &str| text.lines().any(|row| row.trim_end().ends_with("   line 1"));
            assert!(top(&first) && !first.contains("line 60") && first.contains("PgDn"), "{first}");
            for _ in 0..12 {
                handle_key(&mut state, &snap, &entries, Key::PageDown, size);
            }
            let last = screen(&snap, &state, size.0, size.1);
            assert!(last.contains("End · PgUp") && !top(&last), "{last}");
            handle_key(&mut state, &snap, &entries, Key::Down, size);
            assert_eq!(state.scroll, 0);
        }
    }

    #[test]
    fn an_open_agent_that_finishes_shows_its_answer() {
        let mut snap = sample_snapshot();
        let id = visible_entries(&snap, TaskFilter::Running)[0].key().to_owned();
        let i = snap.records.iter().position(|r| r.id == id).unwrap();
        snap.records[i].task = (1..=80).map(|n| format!("line {n}")).collect::<Vec<_>>().join("\n");
        let mut state = BrowserState::new(TaskFilter::All);
        let entries = visible_entries(&snap, TaskFilter::All);
        state.select(&entries, entries.iter().position(|e| e.key() == id).unwrap());
        state.follow(&entries);
        handle_key(&mut state, &snap, &entries, Key::Enter, (80, 24));
        assert_eq!(state.scroll, usize::MAX);
        snap.records[i].status = SubagentStatus::Completed;
        snap.records[i].final_output = Some("The finished answer.".into());
        state.follow(&visible_entries(&snap, TaskFilter::All));
        let text = screen(&snap, &state, 80, 24);
        assert!(text.contains("The finished answer.") && !text.contains("line 80"), "{text}");
        // End still reaches the bottom of a finished agent.
        handle_key(&mut state, &snap, &entries, Key::End, (80, 24));
        state.follow(&visible_entries(&snap, TaskFilter::All));
        assert_eq!(state.scroll, usize::MAX);
    }

    #[test]
    fn an_open_agent_that_leaves_the_filtered_list_closes_instead_of_showing_another() {
        let mut snap = sample_snapshot();
        let id = visible_entries(&snap, TaskFilter::Running)[0].key().to_owned();
        let i = snap.records.iter().position(|r| r.id == id).unwrap();
        let mut other = snap.records[i].clone();
        other.id = "agent-9".into();
        snap.records.push(other);
        let mut state = BrowserState::new(TaskFilter::Running);
        let entries = visible_entries(&snap, TaskFilter::Running);
        state.select(&entries, 0);
        state.follow(&entries);
        handle_key(&mut state, &snap, &entries, Key::Enter, (80, 24));
        assert!(state.full_output);
        snap.records[i].status = SubagentStatus::Completed;
        state.follow(&visible_entries(&snap, TaskFilter::Running));
        assert!(!state.full_output);
        assert_eq!(state.scroll, 0);
    }

    #[test]
    fn stopping_and_messaging_ask_first_and_escape_backs_out() {
        let snap = sample_snapshot();
        let entries = visible_entries(&snap, TaskFilter::All);
        let mut state = BrowserState::new(TaskFilter::All);
        state.select(&entries, 0);
        for (key, title) in [
            (Key::Text('x'), "Stop 1 · researcher-1?"),
            (Key::Text('X'), "Stop all 1 working agent?"),
            (Key::Text('m'), "Message to 1 · researcher-1"),
        ] {
            assert!(!handle_key(&mut state, &snap, &entries, key, (80, 24)));
            assert_eq!(dialog_box(&state, &snap, 60).expect("dialog").title, title);
            state.dialog = None;
        }
        state.select(&entries, 1);
        handle_key(&mut state, &snap, &entries, Key::Text('x'), (80, 24));
        assert!(state.dialog.is_none(), "a finished agent has nothing to stop");
        handle_key(&mut state, &snap, &entries, Key::Enter, (80, 24));
        assert!(state.full_output);
        assert!(!handle_key(&mut state, &snap, &entries, Key::Cancel, (80, 24)) && !state.full_output);
        assert!(handle_key(&mut state, &snap, &entries, Key::Cancel, (80, 24)));
    }

    #[test]
    fn messages_say_whether_they_were_read() {
        let mut snap = sample_snapshot();
        snap.messages = vec![BusMessageRecord {
            id: "m1".into(),
            timestamp_ms: 0,
            from_id: "coordinator".into(),
            from_handle: "coordinator".into(),
            from_depth: 0,
            trust_tier: "coordinator".into(),
            to_label: "sa-1".into(),
            topic: Some("user".into()),
            text: "hurry".into(),
            read: false,
        }];
        let shown = |snap: &SubagentSnapshot| screen(snap, &BrowserState::new(TaskFilter::All), 120, 36);
        assert!(shown(&snap).contains("You: hurry (waiting, read after this step)"));
        snap.records[0].status = SubagentStatus::Aborted;
        assert!(shown(&snap).contains("You: hurry (not read: stopped first)"));
        snap.messages[0].read = true;
        assert!(shown(&snap).contains("You: hurry (read)"));
        assert!(!shown(&snap).contains("coordinator"));
    }

    #[test]
    fn live_panel_has_one_row_per_agent_and_fits() {
        let mut snap = sample_snapshot();
        for w in [120usize, 80, 60, 40, 28] {
            let rows = render_live_panel(&snap.records, w, false);
            assert_eq!(rows.len(), 4, "w={w}");
            assert!(rows.iter().all(|r| crate::width::visible_width(r) == w), "w={w}: {rows:?}");
        }
        let many: Vec<SubagentRecord> = (1..=8)
            .map(|i| SubagentRecord { id: format!("sa-{i}"), ..snap.records[0].clone() })
            .collect();
        let rows = render_live_panel(&many, 80, true);
        assert_eq!(rows.len(), 8);
        assert!(rows[6].contains("+3 more · /panel"));
        let mut late = many.clone();
        for r in &mut late[..7] {
            r.status = SubagentStatus::Completed;
        }
        assert!(render_live_panel(&late, 80, true)[5].contains(" 8 "), "a working agent is never hidden behind finished ones");
        snap.records[0].status = SubagentStatus::Completed;
        assert!(render_live_panel(&snap.records, 80, true)[0].contains("2 finished"));
    }

    #[test]
    fn hostile_output_is_stripped_and_earlier_turns_kept() {
        let mut snap = sample_snapshot();
        snap.records[0].status = SubagentStatus::Completed;
        snap.records[0].transcript =
            "Earlier turn sentence.\n\x1b[31mRED_ALERT\x1b[0m\n\u{009B}31mC1_RED\u{009B}0m\u{202E}\n\x1b]0;日本語🚀\u{009C}OSC_UNI_OK\n\u{009D}タイトル🎉\u{009C}C1_OSC_OK\n\x1bP漢字\x1b\\DCS_OK\nFinal answer.".into();
        snap.records[0].final_output = Some("Final answer.".into());
        snap.records[0].task = "\x1b[32mGreen\x1b[0m task \x1b]0;日本語\x07".into();
        let entries = visible_entries(&snap, TaskFilter::All);
        let text = detail_lines(&entries[0], &snap, false, true, 76).join("\n");
        for wanted in ["Green task", "Earlier turn sentence.", "RED_ALERT", "C1_RED", "OSC_UNI_OK", "C1_OSC_OK", "DCS_OK"] {
            assert!(text.contains(wanted), "dropped {wanted}");
        }
        assert!(!text.contains("31m") && !text.contains("[32m") && !text.contains('\u{202E}'));

        // BEL-terminated 7-bit and 8-bit DCS/APC must not swallow trailing visible text.
        assert_eq!(
            crate::interactive::strip_ansi_and_controls("QALEFT\x1bP日本語\x07QARIGHT", false),
            "QALEFTQARIGHT"
        );
        assert_eq!(
            crate::interactive::strip_ansi_and_controls("QALEFT\u{0090}junk\x07QARIGHT", false),
            "QALEFTQARIGHT"
        );
    }
}
