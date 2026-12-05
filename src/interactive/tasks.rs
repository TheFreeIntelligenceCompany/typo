//! Kimi-inspired 3-pane `TASK BROWSER` overlay (`/tasks`, alias `/subagents`)
//! and `/peers` same-folder workspace session manager.
//!
//! Layout modeled on `TheFreeIntelligenceCompany/cli-ux-library`
//! (`docs/kimi/05-subagents-manage/02-tasks.txt`):
//! - Header bar: `TASK BROWSER  filter=ALL  <N> total · <R> running · <M> msgs`
//! - Left pane (`Tasks [<filter>]`): tree-indented subagent hierarchy with
//!   depth, live spinner / status glyph, elapsed time, and token count
//! - Right top pane (`Detail`): agent metadata, recursion depth, model, tool
//!   scope, transport, and bus message count
//! - Right bottom pane (`Preview Output`): nested tool calls, inter-agent bus
//!   messages, and live-streaming assistant transcript
//! - Footer bar: keyboard hints (`↑↓ select  Enter/O output  Tab filter  M message  X abort  R refresh  Q/Esc close`)
//! - Responsive narrow fallback (`width < 80`): cleanly stacks panes vertically
//!   with zero clipped box borders.

use crate::Error;
use crate::agent::Agent;
use crate::bus::{MessageKind, PeerInfo, Recipient, TrustTier};
use crate::subagent::{BusMessageRecord, SubagentRecord, SubagentSnapshot, SubagentStatus};
use crate::terminal::{Key, Mode, Terminal};
use std::io::Write;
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
    pub(crate) fn next(self) -> Self {
        match self {
            Self::All => Self::Running,
            Self::Running => Self::Done,
            Self::Done => Self::Peers,
            Self::Peers => Self::All,
        }
    }

    pub(crate) fn header_label(self) -> &'static str {
        match self {
            Self::All => "ALL",
            Self::Running => "RUNNING",
            Self::Done => "DONE",
            Self::Peers => "PEERS",
        }
    }

    pub(crate) fn pane_label(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Running => "running",
            Self::Done => "done",
            Self::Peers => "peers",
        }
    }

    pub(crate) fn from_arg(arg: &str) -> Option<Self> {
        match arg.trim().to_ascii_lowercase().as_str() {
            "" | "all" => Some(Self::All),
            "running" | "active" => Some(Self::Running),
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
    fn handle(&self) -> &str {
        match self {
            Self::Subagent(r) => &r.handle,
            Self::Peer(p) => &p.address.handle,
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

#[derive(Clone, Debug)]
pub(crate) struct BrowserState {
    pub(crate) filter: TaskFilter,
    pub(crate) selected: usize,
    pub(crate) full_output: bool,
    pub(crate) scroll: usize,
    pub(crate) status_banner: Option<String>,
    pub(crate) confirm_abort_id: Option<String>,
}

impl BrowserState {
    pub(crate) fn new(filter: TaskFilter) -> Self {
        Self {
            filter,
            selected: 0,
            full_output: false,
            scroll: 0,
            status_banner: None,
            confirm_abort_id: None,
        }
    }
}

pub(crate) fn visible_entries(snap: &SubagentSnapshot, filter: TaskFilter) -> Vec<BrowserEntry> {
    match filter {
        TaskFilter::All => {
            let mut entries: Vec<BrowserEntry> = snap
                .records
                .iter()
                .cloned()
                .map(BrowserEntry::Subagent)
                .collect();
            for p in &snap.peers {
                if p.address.trust_tier == TrustTier::WorkspacePeer {
                    entries.push(BrowserEntry::Peer(p.clone()));
                }
            }
            entries
        }
        TaskFilter::Running => snap
            .records
            .iter()
            .filter(|r| matches!(r.status, SubagentStatus::Running | SubagentStatus::Queued))
            .cloned()
            .map(BrowserEntry::Subagent)
            .collect(),
        TaskFilter::Done => snap
            .records
            .iter()
            .filter(|r| r.status.is_terminal())
            .cloned()
            .map(BrowserEntry::Subagent)
            .collect(),
        TaskFilter::Peers => snap
            .peers
            .iter()
            .filter(|p| p.address.trust_tier == TrustTier::WorkspacePeer)
            .cloned()
            .map(BrowserEntry::Peer)
            .collect(),
    }
}

/// Open the interactive Kimi-style 3-pane `TASK BROWSER` overlay.
pub(crate) fn run(agent: &Agent, initial_filter: TaskFilter) -> Result<(), Error> {
    run_with_manager(&agent.subagents, initial_filter)
}

/// Open the interactive Kimi-style 3-pane `TASK BROWSER` overlay directly from
/// a shared [`SubagentManager`], allowing inspection both when idle and live
/// while foreground subagents are running.
pub(crate) fn run_with_manager(
    subagents: &std::sync::Arc<crate::subagent::SubagentManager>,
    initial_filter: TaskFilter,
) -> Result<(), Error> {
    let mut term = Terminal::open(Mode::TreeSelector)?;
    let mut state = BrowserState::new(initial_filter);
    // Default selection: first running task, or newest entry when none are running.
    {
        let snap = subagents.snapshot();
        let initial_entries = visible_entries(&snap, state.filter);
        if let Some(pos) = initial_entries.iter().position(|e| {
            matches!(
                e,
                BrowserEntry::Subagent(r)
                    if matches!(r.status, SubagentStatus::Running | SubagentStatus::Queued)
            )
        }) {
            state.selected = pos;
        } else if !initial_entries.is_empty() {
            state.selected = initial_entries.len() - 1;
        }
    }
    #[derive(PartialEq, Eq)]
    struct BrowserSig {
        records: usize,
        running: usize,
        total_tokens: u64,
        total_tools: usize,
        total_chars: usize,
        messages: usize,
        peers: usize,
        filter: TaskFilter,
        selected: usize,
        full_output: bool,
        scroll: usize,
        status_banner: Option<String>,
        confirm_abort_id: Option<String>,
        width: usize,
        height: usize,
    }
    let mut tick = 0usize;
    let mut last_tick = std::time::Instant::now();
    let mut last_sig: Option<BrowserSig> = None;
    let mut force_draw = true;

    loop {
        term.refresh_dimensions();
        let snap = subagents.snapshot();
        let entries = visible_entries(&snap, state.filter);
        if entries.is_empty() {
            state.selected = 0;
        } else if state.selected >= entries.len() {
            state.selected = entries.len() - 1;
        }

        let running = snap
            .records
            .iter()
            .filter(|r| matches!(r.status, SubagentStatus::Running | SubagentStatus::Queued))
            .count();
        let total_tokens: u64 = snap.records.iter().map(|r| r.usage.total_tokens).sum();
        let total_tools: usize = snap.records.iter().map(|r| r.tool_calls.len()).sum();
        let total_chars: usize = snap
            .records
            .iter()
            .map(|r| {
                r.transcript.len()
                    + r.final_output.as_ref().map_or(0, String::len)
                    + r.active_tool.as_ref().map_or(0, String::len)
            })
            .sum();
        let sig = BrowserSig {
            records: snap.records.len(),
            running,
            total_tokens,
            total_tools,
            total_chars,
            messages: snap.messages.len(),
            peers: snap.peers.len(),
            filter: state.filter,
            selected: state.selected,
            full_output: state.full_output,
            scroll: state.scroll,
            status_banner: state.status_banner.clone(),
            confirm_abort_id: state.confirm_abort_id.clone(),
            width: term.width,
            height: term.height,
        };

        let mut full_max_scroll = 0usize;
        let needs_full_clear = last_sig.as_ref().is_none_or(|prev| {
            prev.full_output != sig.full_output
                || prev.width != sig.width
                || prev.height != sig.height
        });
        if force_draw
            || last_sig.as_ref() != Some(&sig)
            || (running > 0 && last_tick.elapsed() >= std::time::Duration::from_millis(200))
        {
            if running > 0 && last_tick.elapsed() >= std::time::Duration::from_millis(200) {
                tick = tick.wrapping_add(1);
                last_tick = std::time::Instant::now();
            }
            let screen = if state.full_output {
                let (s, max_scroll) = render_full_output_screen_ex(
                    &snap,
                    &entries,
                    &state,
                    term.width,
                    term.height,
                    needs_full_clear,
                );
                full_max_scroll = max_scroll;
                state.scroll = state.scroll.min(max_scroll);
                s
            } else {
                render_browser_screen_ex(
                    &snap,
                    &state,
                    term.width,
                    term.height,
                    tick,
                    needs_full_clear,
                )
            };
            term.output.write_all(screen.as_bytes())?;
            term.output.flush()?;
            last_sig = Some(sig);
            force_draw = false;
        } else if state.full_output {
            let (_, max_scroll) =
                render_full_output_screen(&snap, &entries, &state, term.width, term.height);
            full_max_scroll = max_scroll;
            state.scroll = state.scroll.min(max_scroll);
        }

        let Some(key) = term.poll_key()? else {
            std::thread::sleep(std::time::Duration::from_millis(45));
            continue;
        };
        if matches!(key, Key::Resize) {
            force_draw = true;
            continue;
        }
        tick = tick.wrapping_add(1);
        force_draw = true;

        if state.full_output {
            state.status_banner = None;
            state.confirm_abort_id = None;
            match key {
                Key::Cancel | Key::Interrupt | Key::Eof | Key::Text('q') | Key::Text('Q') => {
                    state.full_output = false;
                    state.scroll = 0;
                }
                Key::Up | Key::Text('k') => state.scroll = state.scroll.saturating_sub(1),
                Key::Down | Key::Text('j') => {
                    state.scroll = state.scroll.saturating_add(1).min(full_max_scroll);
                }
                Key::PageUp => state.scroll = state.scroll.saturating_sub(10),
                Key::PageDown => {
                    state.scroll = state.scroll.saturating_add(10).min(full_max_scroll);
                }
                Key::Home => state.scroll = 0,
                Key::End => state.scroll = full_max_scroll,
                _ => {}
            }
            continue;
        }

        let is_abort_key = matches!(key, Key::Text('x') | Key::Text('X'));
        if !is_abort_key {
            state.confirm_abort_id = None;
        }
        state.status_banner = None;

        match key {
            Key::Cancel | Key::Interrupt | Key::Eof | Key::Text('q') | Key::Text('Q') => {
                return Ok(());
            }
            Key::Up | Key::Text('k') => {
                if !entries.is_empty() {
                    state.selected = if state.selected == 0 {
                        entries.len() - 1
                    } else {
                        state.selected - 1
                    };
                }
            }
            Key::Down | Key::Text('j') => {
                if !entries.is_empty() {
                    state.selected = (state.selected + 1) % entries.len();
                }
            }
            Key::Scope | Key::TreeCycle(_) | Key::Text('\t') | Key::Text('f') | Key::Text('F') => {
                state.filter = state.filter.next();
                state.selected = 0;
            }
            Key::Enter | Key::Text('o') | Key::Text('O') => {
                if !entries.is_empty() {
                    state.full_output = true;
                    state.scroll = 0;
                }
            }
            Key::Text('r') | Key::Text('R') => {}
            Key::Text('x') | Key::Text('X') => match entries.get(state.selected) {
                Some(BrowserEntry::Subagent(rec)) => {
                    if rec.status.is_terminal() {
                        state.confirm_abort_id = None;
                        state.status_banner = Some(format!(
                            "Subagent {} is not running ({})",
                            rec.handle,
                            rec.status.as_str()
                        ));
                    } else if state.confirm_abort_id.as_deref() == Some(rec.id.as_str()) {
                        state.confirm_abort_id = None;
                        if subagents.abort_one(&rec.id) {
                            state.status_banner = Some(format!("Aborted subagent {}", rec.handle));
                        } else {
                            state.status_banner =
                                Some(format!("Subagent {} is not running", rec.handle));
                        }
                    } else {
                        state.confirm_abort_id = Some(rec.id.clone());
                        state.status_banner = Some(format!(
                            "Press X again to abort {} (any other key cancels)",
                            rec.handle
                        ));
                    }
                }
                Some(BrowserEntry::Peer(peer)) => {
                    state.confirm_abort_id = None;
                    state.status_banner = Some(format!(
                        "Cannot abort external peer {} (only tree subagents)",
                        peer.address.handle
                    ));
                }
                None => {}
            },
            Key::Text('m') | Key::Text('M') => {
                if let Some(entry) = entries.get(state.selected) {
                    if let BrowserEntry::Subagent(rec) = entry
                        && rec.status.is_terminal()
                    {
                        state.status_banner = Some(format!(
                            "Cannot message finished subagent {} ({})",
                            rec.handle,
                            rec.status.as_str()
                        ));
                        continue;
                    }
                    let title = format!("Send authenticated message to {}:", entry.handle());
                    if let Some(body) = crate::editor::Editor::read_dialog(
                        &json::object! {method: "input", title: title.as_str(), prefill: ""},
                        Terminal::key,
                    )? {
                        let body = body.trim();
                        if !body.is_empty() {
                            match subagents.send_message_direct(
                                entry.recipient(),
                                MessageKind::Direct,
                                Some("user".to_owned()),
                                body,
                            ) {
                                Ok(id) => {
                                    state.status_banner =
                                        Some(format!("Sent message {id} to {}", entry.handle()));
                                }
                                Err(e) => {
                                    state.status_banner = Some(format!("Send failed: {e}"));
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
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
                "Workspace peer bus enabled (ws-{hash}, 0700/0600 UDS + HMAC-SHA256). Run /peers or /tasks to inspect."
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
    if trimmed.eq_ignore_ascii_case("ui") || trimmed.eq_ignore_ascii_case("open") {
        run(agent, TaskFilter::Peers)?;
        return Ok(true);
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
        crate::canvas::muted(&format!(
            "depth {}/{}",
            snap.self_address.depth, snap.max_depth
        ))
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
        "  Subagents in tree: {} total ({} running) · {} bus messages — run `/tasks` to inspect",
        snap.records.len(),
        running,
        snap.messages.len()
    ));
    super::emit_notice(fullscreen, lines.join("\n"));
    Ok(false)
}

// ---------------------------------------------------------------------------
// Pure screen renderer (used both live and by layout geometry tests)
// ---------------------------------------------------------------------------

#[cfg(test)]
pub(crate) fn render_browser_screen(
    snap: &SubagentSnapshot,
    state: &BrowserState,
    width: usize,
    height: usize,
    tick: usize,
) -> String {
    render_browser_screen_ex(snap, state, width, height, tick, true)
}

fn render_browser_screen_ex(
    snap: &SubagentSnapshot,
    state: &BrowserState,
    width: usize,
    height: usize,
    tick: usize,
    full_clear: bool,
) -> String {
    let width = width.max(24);
    let height = height.max(10);
    let entries = visible_entries(snap, state.filter);
    let running = snap
        .records
        .iter()
        .filter(|r| matches!(r.status, SubagentStatus::Running | SubagentStatus::Queued))
        .count();

    let msg_noun = if snap.messages.len() == 1 {
        "msg"
    } else {
        "msgs"
    };
    let all_total = visible_entries(snap, TaskFilter::All).len();
    let count_label = if state.filter == TaskFilter::All {
        format!("{all_total} total")
    } else {
        format!("{} shown ({all_total} total)", entries.len())
    };
    let header_plain = format!(
        " TASK BROWSER  filter={}  {count_label} · {} running · {} {msg_noun}{}",
        state.filter.header_label(),
        running,
        snap.messages.len(),
        if snap.peer_bus_enabled {
            " · peer-bus:ON"
        } else {
            ""
        }
    );
    let header = crate::canvas::bold_accent(&pad_or_clip(&header_plain, width));

    let footer_plain = if let Some(banner) = &state.status_banner {
        format!(
            " {}",
            crate::interactive::strip_ansi_and_controls(banner, false)
        )
    } else if width >= 88 {
        " ↑↓ select  Enter/O output  Tab filter  M message  X abort  R refresh  Q/Esc close"
            .to_owned()
    } else if width >= 54 {
        " ↑↓ sel  O out  Tab flt  M msg  X abort  Esc close".to_owned()
    } else {
        " ↑↓ O Tab M X Esc close".to_owned()
    };
    let footer = crate::canvas::dim(&pad_or_clip(&footer_plain, width));

    let body_h = height.saturating_sub(2);
    let selected_entry = entries.get(state.selected);
    let detail_lines = build_detail_lines(selected_entry, snap);
    let preview_lines = build_preview_lines(selected_entry, &snap.messages);

    let mut rows: Vec<String> = Vec::with_capacity(height);
    rows.push(header);

    if width >= 80 && body_h >= 8 {
        // Kimi 3-pane split layout:
        // Left: Tasks [filter] (full body_h)
        // Right top: Detail (detail_h)
        // Right bottom: Preview Output (preview_h)
        let left_w = (width / 3).clamp(28, 38);
        let right_w = width.saturating_sub(left_w);
        let detail_h = (body_h / 3).clamp(6, 9);
        let preview_h = body_h.saturating_sub(detail_h);

        let left_box = render_tasks_box(
            &entries,
            all_total,
            state.selected,
            state.filter.pane_label(),
            left_w,
            body_h,
            tick,
        );
        let (detail_box, _) = render_text_box("Detail", &detail_lines, right_w, detail_h, 0);
        // Auto-tail-follow Preview Output so live streaming output & recent tool calls stay visible.
        let (preview_box, _) = render_text_box(
            "Preview Output",
            &preview_lines,
            right_w,
            preview_h,
            usize::MAX,
        );

        let mut right_box = detail_box;
        right_box.extend(preview_box);

        for row_idx in 0..body_h {
            let l = left_box.get(row_idx).map(String::as_str).unwrap_or("");
            let r = right_box.get(row_idx).map(String::as_str).unwrap_or("");
            rows.push(format!("{l}{r}"));
        }
    } else {
        // Narrow stacked layout (< 80 cols): guarantee tasks_h + detail_h + preview_h <= body_h
        // so Preview Output keeps its bottom border even at 40x12!
        let min_box = if body_h >= 12 { 4 } else { 3 };
        let tasks_h = (body_h / 3)
            .max(min_box)
            .min(body_h.saturating_sub(6).max(3));
        let detail_h = (body_h / 3)
            .max(min_box)
            .min(body_h.saturating_sub(tasks_h + 3).max(3));
        let preview_h = body_h.saturating_sub(tasks_h + detail_h).max(3);
        rows.extend(render_tasks_box(
            &entries,
            all_total,
            state.selected,
            state.filter.pane_label(),
            width,
            tasks_h,
            tick,
        ));
        let (detail_box, _) = render_text_box("Detail", &detail_lines, width, detail_h, 0);
        rows.extend(detail_box);
        let (preview_box, _) = render_text_box(
            "Preview Output",
            &preview_lines,
            width,
            preview_h,
            usize::MAX,
        );
        rows.extend(preview_box);
    }

    rows.truncate(height.saturating_sub(1));
    while rows.len() < height.saturating_sub(1) {
        rows.push(" ".repeat(width));
    }
    rows.push(footer);

    // Wrap every frame in DEC Synchronized Output (?2026h/?2026l) and avoid full-screen
    // ESC[2J clears on live ticks so updating spinners & previews never flicker.
    let mut out = String::from("\x1b[?2026h\x1b[?25l");
    if full_clear {
        out.push_str(&crate::canvas::clear_screen_seq());
    }
    for (i, row) in rows.iter().enumerate() {
        out.push_str(&format!("\x1b[{};1H", i + 1));
        out.push_str(&crate::canvas::paint_line(row));
    }
    out.push_str("\x1b[?25l\x1b[?2026l");
    out
}

fn render_full_output_screen(
    snap: &SubagentSnapshot,
    entries: &[BrowserEntry],
    state: &BrowserState,
    width: usize,
    height: usize,
) -> (String, usize) {
    render_full_output_screen_ex(snap, entries, state, width, height, true)
}

fn render_full_output_screen_ex(
    snap: &SubagentSnapshot,
    entries: &[BrowserEntry],
    state: &BrowserState,
    width: usize,
    height: usize,
    full_clear: bool,
) -> (String, usize) {
    let width = width.max(24);
    let height = height.max(8);
    let entry = entries.get(state.selected);
    let title = match entry {
        Some(BrowserEntry::Subagent(r)) => format!(
            " OUTPUT · {} ({}) · depth {}/{} · {}",
            crate::interactive::strip_ansi_and_controls(&r.handle, false),
            crate::interactive::strip_ansi_and_controls(&r.role, false),
            r.depth,
            r.max_depth,
            r.status.as_str()
        ),
        Some(BrowserEntry::Peer(p)) => format!(
            " PEER · session:{} ({})",
            p.address.session_id,
            crate::interactive::strip_ansi_and_controls(&p.address.handle, false)
        ),
        None => " OUTPUT · (none selected)".to_owned(),
    };
    let mut lines = build_detail_lines(entry, snap);
    lines.push("─".repeat(width.saturating_sub(4).max(8)));
    lines.extend(build_preview_lines(entry, &snap.messages));

    let body_h = height.saturating_sub(2);
    let (boxed, max_scroll) = render_text_box(
        "Full Transcript & Messages",
        &lines,
        width,
        body_h,
        state.scroll,
    );
    let clamped_scroll = state.scroll.min(max_scroll);
    let header = crate::canvas::bold_accent(&pad_or_clip(&title, width));
    let footer_text = if max_scroll > 0 {
        format!(
            " ↑↓/PgUp/PgDn/Home/End scroll ({}/{})  Q/Esc back",
            clamped_scroll, max_scroll
        )
    } else {
        " ↑↓/PgUp/PgDn scroll   Q/Esc back to Task Browser".to_owned()
    };
    let footer = crate::canvas::dim(&pad_or_clip(&footer_text, width));

    let mut out = String::from("\x1b[?2026h\x1b[?25l");
    if full_clear {
        out.push_str(&crate::canvas::clear_screen_seq());
    }
    out.push_str("\x1b[1;1H");
    out.push_str(&crate::canvas::paint_line(&header));
    for (i, row) in boxed.iter().enumerate() {
        out.push_str(&format!("\x1b[{};1H", i + 2));
        out.push_str(&crate::canvas::paint_line(row));
    }
    out.push_str(&format!("\x1b[{height};1H"));
    out.push_str(&crate::canvas::paint_line(&footer));
    out.push_str("\x1b[?25l\x1b[?2026l");
    (out, max_scroll)
}

fn render_tasks_box(
    entries: &[BrowserEntry],
    total_records: usize,
    selected: usize,
    filter_label: &str,
    box_w: usize,
    box_h: usize,
    tick: usize,
) -> Vec<String> {
    let inner_w = box_w.saturating_sub(2);
    let inner_h = box_h.saturating_sub(2);
    let title = format!("Tasks [{filter_label}]");
    let mut out = Vec::with_capacity(box_h);
    out.push(box_top(&title, box_w));

    if entries.is_empty() {
        let empty_msg = match filter_label {
            "peers" if total_records > 0 => {
                format!("No peers (Tab · {total_records} total)")
            }
            "peers" => "No peer sessions in folder.".to_owned(),
            "running" if total_records > 0 => {
                format!("No running (Tab · {total_records} total)")
            }
            "done" if total_records > 0 => {
                format!("No done (Tab · {total_records} total)")
            }
            _ => "No tasks in this session.".to_owned(),
        };
        for r in 0..inner_h {
            let text = if r == 0 { empty_msg.as_str() } else { "" };
            let padded = pad_or_clip(text, inner_w);
            let styled = if r == 0 {
                crate::canvas::muted(&padded)
            } else {
                padded
            };
            out.push(box_row(&styled));
        }
    } else {
        let start = selected
            .saturating_sub(inner_h / 2)
            .min(entries.len().saturating_sub(inner_h));
        for r in 0..inner_h {
            if let Some(entry) = entries.get(start + r) {
                let is_sel = start + r == selected;
                let line = format_task_row(entry, is_sel, inner_w, tick);
                let styled = if is_sel {
                    crate::canvas::selected_row(&line)
                } else {
                    match entry {
                        BrowserEntry::Subagent(rec) => match rec.status {
                            SubagentStatus::Running | SubagentStatus::Queued => {
                                crate::canvas::accent(&line)
                            }
                            SubagentStatus::Completed => crate::canvas::success(&line),
                            SubagentStatus::Failed => crate::canvas::error(&line),
                            SubagentStatus::Aborted => crate::canvas::warning(&line),
                        },
                        BrowserEntry::Peer(_) => crate::canvas::accent(&line),
                    }
                };
                out.push(box_row(&styled));
            } else {
                out.push(box_row(&" ".repeat(inner_w)));
            }
        }
    }
    out.push(box_bottom(box_w));
    out
}

fn format_task_row(entry: &BrowserEntry, is_sel: bool, inner_w: usize, tick: usize) -> String {
    let cursor = if is_sel { "› " } else { "  " };
    match entry {
        BrowserEntry::Subagent(rec) => {
            let indent = if rec.depth > 1 {
                format!(
                    "{}├ ",
                    "  ".repeat((rec.depth as usize).saturating_sub(2).min(4))
                )
            } else {
                String::new()
            };
            let glyph = match rec.status {
                SubagentStatus::Running | SubagentStatus::Queued => SPINNER[tick % SPINNER.len()],
                SubagentStatus::Completed => "✓",
                SubagentStatus::Failed => "✗",
                SubagentStatus::Aborted => "⊘",
            };
            let secs = rec.elapsed_ms() as f64 / 1000.0;
            let h_tag = if rec.harness != "typo" && !rec.harness.is_empty() {
                format!(" [{}]", rec.harness)
            } else {
                String::new()
            };
            let meta = if rec.usage.total_tokens > 0 {
                format!(
                    "{h_tag} d{} {:.1}s {}t",
                    rec.depth,
                    secs,
                    format_tokens(rec.usage.total_tokens)
                )
            } else {
                format!("{h_tag} d{} {:.1}s", rec.depth, secs)
            };
            let left_prefix = format!("{cursor}{indent}{glyph} ");
            let meta_w = UnicodeWidthStr::width(meta.as_str());
            let prefix_w = UnicodeWidthStr::width(left_prefix.as_str());
            let name_budget = inner_w.saturating_sub(prefix_w + meta_w);
            let name = crate::session_picker::clipped(&rec.handle, name_budget);
            let name_w = UnicodeWidthStr::width(name.as_str());
            let gap = inner_w.saturating_sub(prefix_w + name_w + meta_w);
            pad_or_clip(
                &format!("{left_prefix}{name}{}{meta}", " ".repeat(gap)),
                inner_w,
            )
        }
        BrowserEntry::Peer(peer) => {
            let meta = peer
                .pid
                .map_or_else(|| " peer".into(), |p| format!(" pid:{p}"));
            let left_prefix = format!("{cursor}● ");
            let meta_w = UnicodeWidthStr::width(meta.as_str());
            let prefix_w = UnicodeWidthStr::width(left_prefix.as_str());
            let name_budget = inner_w.saturating_sub(prefix_w + meta_w);
            let name = crate::session_picker::clipped(&peer.address.handle, name_budget);
            let name_w = UnicodeWidthStr::width(name.as_str());
            let gap = inner_w.saturating_sub(prefix_w + name_w + meta_w);
            pad_or_clip(
                &format!("{left_prefix}{name}{}{meta}", " ".repeat(gap)),
                inner_w,
            )
        }
    }
}

fn render_text_box(
    title: &str,
    lines: &[String],
    box_w: usize,
    box_h: usize,
    scroll: usize,
) -> (Vec<String>, usize) {
    let inner_w = box_w.saturating_sub(2);
    let inner_h = box_h.saturating_sub(2);
    let mut wrapped: Vec<String> = Vec::new();
    for line in lines {
        if line.is_empty() {
            wrapped.push(String::new());
            continue;
        }
        let clean = crate::interactive::strip_ansi_and_controls(line, false);
        let mut cur = String::new();
        let mut cur_w = 0usize;
        for ch in clean.chars() {
            let w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
            if cur_w + w > inner_w.max(1) && !cur.is_empty() {
                wrapped.push(std::mem::take(&mut cur));
                cur_w = 0;
            }
            cur.push(ch);
            cur_w += w;
        }
        if !cur.is_empty() {
            wrapped.push(cur);
        }
    }

    let max_scroll = wrapped.len().saturating_sub(inner_h);
    let offset = scroll.min(max_scroll);

    let mut out = Vec::with_capacity(box_h);
    out.push(box_top(title, box_w));
    for r in 0..inner_h {
        let content = wrapped
            .get(offset + r)
            .map(|s| pad_or_clip(s, inner_w))
            .unwrap_or_else(|| " ".repeat(inner_w));
        out.push(box_row(&content));
    }
    out.push(box_bottom(box_w));
    (out, max_scroll)
}

fn build_detail_lines(entry: Option<&BrowserEntry>, snap: &SubagentSnapshot) -> Vec<String> {
    match entry {
        None => vec!["Select a task from the list.".to_owned()],
        Some(BrowserEntry::Subagent(r)) => {
            let tools = if r.allowed_tools.is_empty() {
                "none".to_owned()
            } else {
                r.allowed_tools.join(",")
            };
            let tool_noun = if r.tool_calls.len() == 1 {
                "tool"
            } else {
                "tools"
            };
            let msg_noun = if r.messages_count == 1 { "msg" } else { "msgs" };
            let mut lines = vec![
                format!(
                    "Handle: {} ({})   Status: {}",
                    crate::interactive::strip_ansi_and_controls(&r.handle, false),
                    r.id,
                    r.status.as_str()
                ),
                format!(
                    "Parent: {}   Depth: {}/{}   Harness: {} ({})",
                    r.parent_id, r.depth, r.max_depth, r.harness, r.transport
                ),
                format!("Model:  {}/{}", r.provider, r.model),
                format!("Scope:  {} ({tools})", r.mode),
                format!(
                    "Usage:  {:.1}s · {} tokens · {} {tool_noun} · {} {msg_noun}",
                    r.elapsed_ms() as f64 / 1000.0,
                    r.usage.total_tokens,
                    r.tool_calls.len(),
                    r.messages_count
                ),
                format!(
                    "Task:   {}",
                    crate::interactive::strip_ansi_and_controls(&r.task, false)
                ),
            ];
            if let Some(err) = &r.error {
                lines.push(format!(
                    "Error:  {}",
                    crate::interactive::strip_ansi_and_controls(err, false)
                ));
            }
            lines
        }
        Some(BrowserEntry::Peer(p)) => vec![
            format!(
                "Session: session:{} ({})   Status: {}",
                p.address.session_id,
                crate::interactive::strip_ansi_and_controls(&p.address.handle, false),
                p.status
            ),
            format!(
                "Trust:   {} (untrusted-peer prompt framing)",
                p.address.trust_tier.as_str()
            ),
            format!(
                "Model:   {}   PID: {}   Transport: {}",
                p.model.as_deref().unwrap_or("unknown"),
                p.pid.map_or_else(|| "?".into(), |n| n.to_string()),
                p.transport
            ),
            format!(
                "Bus:     ws-{} (0700 dir · 0600 socket · HMAC-SHA256)",
                snap.workspace_hash.as_deref().unwrap_or("local")
            ),
        ],
    }
}

fn build_preview_lines(
    entry: Option<&BrowserEntry>,
    all_messages: &[BusMessageRecord],
) -> Vec<String> {
    let Some(entry) = entry else {
        return vec!["No task selected.".to_owned()];
    };
    let mut lines = Vec::new();
    match entry {
        BrowserEntry::Subagent(r) => {
            if !r.tool_calls.is_empty() {
                for tc in &r.tool_calls {
                    let glyph = match tc.status.as_str() {
                        "ok" => "✓",
                        "error" => "✗",
                        _ => "…",
                    };
                    let dur = tc
                        .duration_ms
                        .map(|ms| format!(" · {ms}ms"))
                        .unwrap_or_default();
                    let summary = crate::interactive::strip_ansi_and_controls(&tc.summary, false);
                    let arg = if summary.is_empty() {
                        String::new()
                    } else {
                        format!(" {summary}")
                    };
                    lines.push(format!("↳ {glyph} {}{arg}{dur}", tc.name));
                }
            }
            let related_msgs: Vec<_> = all_messages
                .iter()
                .filter(|m| {
                    m.from_id == r.id
                        || m.from_handle.eq_ignore_ascii_case(&r.handle)
                        || m.to_label == r.id
                        || m.to_label.eq_ignore_ascii_case(&r.handle)
                })
                .collect();
            for m in related_msgs {
                let topic = m
                    .topic
                    .as_deref()
                    .map(|t| {
                        format!(
                            " [{}]",
                            crate::interactive::strip_ansi_and_controls(t, false)
                        )
                    })
                    .unwrap_or_default();
                lines.push(format!(
                    "⇄ {} → {}{topic}: {}",
                    crate::interactive::strip_ansi_and_controls(&m.from_handle, false),
                    crate::interactive::strip_ansi_and_controls(&m.to_label, false),
                    crate::interactive::strip_ansi_and_controls(&m.text, false)
                ));
            }
            // Prefer the full multi-turn transcript so intermediate sentences emitted
            // before tool calls are preserved after completion; append final_output if
            // it adds anything beyond transcript (e.g. descendant summary records).
            let transcript = crate::interactive::strip_ansi_and_controls(&r.transcript, true);
            let final_out = r
                .final_output
                .as_deref()
                .map(|s| crate::interactive::strip_ansi_and_controls(s, true))
                .unwrap_or_default();
            let body = if !transcript.trim().is_empty() {
                if !final_out.trim().is_empty() && !transcript.contains(final_out.trim()) {
                    format!("{}\n{}", transcript.trim_end(), final_out.trim())
                } else {
                    transcript
                }
            } else {
                final_out
            };
            if !body.trim().is_empty() {
                if !lines.is_empty() {
                    lines.push(String::new());
                }
                for l in body.lines() {
                    lines.push(l.to_owned());
                }
            }
            if lines.is_empty() {
                lines.push("Waiting for output...".to_owned());
            }
        }
        BrowserEntry::Peer(p) => {
            let related: Vec<_> = all_messages
                .iter()
                .filter(|m| {
                    m.from_id == p.address.agent_id
                        || m.to_label == p.address.agent_id
                        || m.to_label == "workspace"
                })
                .collect();
            if related.is_empty() {
                lines.push("No messages exchanged with this peer yet. Press M to send one.".into());
            } else {
                for m in related {
                    lines.push(format!(
                        "⇄ {} → {}: {}",
                        crate::interactive::strip_ansi_and_controls(&m.from_handle, false),
                        crate::interactive::strip_ansi_and_controls(&m.to_label, false),
                        crate::interactive::strip_ansi_and_controls(&m.text, false)
                    ));
                }
            }
        }
    }
    lines
}

fn box_top(title: &str, box_w: usize) -> String {
    let prefix = format!("╭─ {title} ");
    let prefix_w = UnicodeWidthStr::width(prefix.as_str());
    let fill = box_w.saturating_sub(prefix_w + 1);
    crate::canvas::border_accent(&format!("{prefix}{}╮", "─".repeat(fill)))
}

fn box_bottom(box_w: usize) -> String {
    crate::canvas::border_accent(&format!("╰{}╯", "─".repeat(box_w.saturating_sub(2))))
}

fn box_row(inner: &str) -> String {
    let bar = crate::canvas::border_accent("│");
    format!("{bar}{inner}{bar}")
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

/// Kimi-style graphical rounded Subagent Updates Panel Box drawn above the prompt
/// during active turns AND while idle at the prompt when background subagents are running
/// or have just finished.
pub(crate) fn render_live_panel(
    records: &[SubagentRecord],
    messages: &[BusMessageRecord],
    width: usize,
    idle_background: bool,
) -> Vec<String> {
    if records.is_empty() || width < 28 {
        return Vec::new();
    }
    let box_w = width.saturating_sub(2);
    let inner_w = box_w.saturating_sub(2);
    let tick = (crate::bus::now_ms() / 100) as usize;
    let running_count = records
        .iter()
        .filter(|r| matches!(r.status, SubagentStatus::Running | SubagentStatus::Queued))
        .count();
    let done_count = records.len().saturating_sub(running_count);

    // Top rounded border with Kimi-style tabbed pills:
    // ╭─ Subagents (1 running) ─ [⠋ todo-builder d1 · 8.2s] ─╮
    let mut header_tabs = String::new();
    let base_title = if running_count > 0 && done_count > 0 {
        format!("Subagents ({running_count} running · {done_count} done)")
    } else if running_count > 0 {
        format!("Subagents ({running_count} running)")
    } else {
        format!("Subagents ({done_count} finished)")
    };
    let mut prefix = format!("╭─ {base_title} ");
    let prefix_base_w = UnicodeWidthStr::width(prefix.as_str());
    let mut tab_budget = box_w.saturating_sub(prefix_base_w + 3);
    for (idx, rec) in records.iter().take(4).enumerate() {
        let glyph = match rec.status {
            SubagentStatus::Running | SubagentStatus::Queued => SPINNER[tick % SPINNER.len()],
            SubagentStatus::Completed => "✓",
            SubagentStatus::Failed => "✗",
            SubagentStatus::Aborted => "⊘",
        };
        let tab = format!(
            "{}[{glyph} {} d{}]",
            if idx == 0 { "─ " } else { " " },
            rec.handle,
            rec.depth
        );
        let tw = UnicodeWidthStr::width(tab.as_str());
        if tw + 1 <= tab_budget {
            header_tabs.push_str(&tab);
            tab_budget = tab_budget.saturating_sub(tw);
        } else {
            break;
        }
    }
    if !header_tabs.is_empty() {
        prefix.push_str(&header_tabs);
        prefix.push(' ');
    }
    let clipped_prefix = crate::session_picker::clipped(&prefix, box_w.saturating_sub(2));
    let used_w = UnicodeWidthStr::width(clipped_prefix.as_str());
    let fill = box_w.saturating_sub(used_w + 1);
    let top = format!(
        " {} ",
        crate::canvas::border_accent(&format!("{clipped_prefix}{}╮", "─".repeat(fill)))
    );

    let bar = crate::canvas::border_accent("│");
    let wrap_row = |styled_inner: String| format!(" {bar}{styled_inner}{bar} ");

    let mut rows = Vec::new();
    rows.push(top);

    let max_agents = if box_w >= 64 { 4 } else { 3 };
    for rec in records.iter().take(max_agents) {
        let is_running = matches!(rec.status, SubagentStatus::Running | SubagentStatus::Queued);
        let glyph = match rec.status {
            SubagentStatus::Running | SubagentStatus::Queued => SPINNER[tick % SPINNER.len()],
            SubagentStatus::Completed => "✓",
            SubagentStatus::Failed => "✗",
            SubagentStatus::Aborted => "⊘",
        };
        let secs = rec.elapsed_ms() as f64 / 1000.0;
        let mut right_meta = format!("{secs:.1}s");
        if rec.usage.total_tokens > 0 {
            right_meta.push_str(&format!(" · {}t", format_tokens(rec.usage.total_tokens)));
        }
        if rec.messages_count > 0 {
            let noun = if rec.messages_count == 1 {
                "msg"
            } else {
                "msgs"
            };
            right_meta.push_str(&format!(" · {} {noun}", rec.messages_count));
        }
        let right_padded = format!(" {right_meta} ");
        let right_w = UnicodeWidthStr::width(right_padded.as_str());

        let activity = if is_running {
            rec.active_tool
                .as_deref()
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    let snip = rec.latest_snippet();
                    if snip.is_empty() {
                        "working".to_owned()
                    } else {
                        snip
                    }
                })
        } else {
            match rec.status {
                SubagentStatus::Completed => rec
                    .final_output
                    .as_deref()
                    .and_then(|s| s.lines().find(|l| !l.trim().is_empty()))
                    .map(|l| l.trim().to_owned())
                    .unwrap_or_else(|| "completed".to_owned()),
                SubagentStatus::Failed => rec.error.clone().unwrap_or_else(|| "failed".to_owned()),
                SubagentStatus::Aborted => "aborted".to_owned(),
                _ => "done".to_owned(),
            }
        };
        let role_tag =
            if !rec.role.is_empty() && !rec.role.eq_ignore_ascii_case(&rec.handle) && inner_w >= 66
            {
                format!(" ({})", rec.role)
            } else {
                String::new()
            };
        let left_plain = format!(
            " {glyph} {}{} · d{} · {}",
            crate::interactive::strip_ansi_and_controls(&rec.handle, false),
            crate::interactive::strip_ansi_and_controls(&role_tag, false),
            rec.depth,
            crate::interactive::strip_ansi_and_controls(&activity, false)
        );
        let left_budget = inner_w.saturating_sub(right_w);
        let left_clipped = pad_or_clip(&left_plain, left_budget);
        let styled_left = if is_running {
            crate::canvas::accent(&left_clipped)
        } else {
            match rec.status {
                SubagentStatus::Completed => crate::canvas::success(&left_clipped),
                SubagentStatus::Failed => crate::canvas::error(&left_clipped),
                SubagentStatus::Aborted => crate::canvas::warning(&left_clipped),
                _ => crate::canvas::muted(&left_clipped),
            }
        };
        let styled_right = crate::canvas::dim(&right_padded);
        rows.push(wrap_row(format!("{styled_left}{styled_right}")));

        // Nested Kimi tool-call breadcrumb trail for running agents (when room permits)
        if is_running && !rec.tool_calls.is_empty() && inner_w >= 54 {
            let trail: Vec<String> = rec
                .tool_calls
                .iter()
                .rev()
                .take(3)
                .rev()
                .map(|tc| {
                    let tg = match tc.status.as_str() {
                        "ok" => "✓",
                        "error" => "✗",
                        _ => "…",
                    };
                    if tc.summary.is_empty() {
                        format!("↳ {tg} {}", tc.name)
                    } else {
                        format!(
                            "↳ {tg} {} {}",
                            tc.name,
                            crate::session_picker::clipped(&tc.summary, 22)
                        )
                    }
                })
                .collect();
            let trail_line = format!("   {}", trail.join("  "));
            rows.push(wrap_row(crate::canvas::muted(&pad_or_clip(
                &trail_line,
                inner_w,
            ))));
        }
    }
    if records.len() > max_agents {
        let more = format!("   … +{} more subagent(s)", records.len() - max_agents);
        rows.push(wrap_row(crate::canvas::dim(&pad_or_clip(&more, inner_w))));
    }
    // Latest bus message preview inside the panel if present
    if let Some(m) = messages.last()
        && inner_w >= 50
    {
        let topic = m
            .topic
            .as_deref()
            .map(|t| format!(" [{t}]"))
            .unwrap_or_default();
        let msg_line = format!(
            "   ⇄ {} → {}{topic}: {}",
            crate::interactive::strip_ansi_and_controls(&m.from_handle, false),
            crate::interactive::strip_ansi_and_controls(&m.to_label, false),
            crate::interactive::strip_ansi_and_controls(&m.text, false)
        );
        rows.push(wrap_row(crate::canvas::warning(&pad_or_clip(
            &msg_line, inner_w,
        ))));
    }

    // Bottom rounded border with contextual keyboard hints
    let any_background = records.iter().any(|r| r.background);
    let footer_hint = if idle_background {
        if running_count > 0 {
            if box_w >= 72 {
                "╰─ /tasks inspect · running in background · send message or wait_subagent "
            } else {
                "╰─ /tasks inspect · bg running "
            }
        } else if box_w >= 64 {
            match (any_background, done_count == 1) {
                (true, true) => "╰─ Background subagent finished · /tasks inspect ",
                (true, false) => "╰─ Background subagents finished · /tasks inspect ",
                (false, true) => "╰─ Subagent finished · /tasks inspect ",
                (false, false) => "╰─ Subagents finished · /tasks inspect ",
            }
        } else {
            "╰─ /tasks inspect "
        }
    } else if box_w >= 60 {
        "╰─ /tasks browser · Ctrl+O expand · Esc abort "
    } else {
        "╰─ /tasks · Esc abort "
    };
    let clipped_footer = crate::session_picker::clipped(footer_hint, box_w.saturating_sub(2));
    let f_w = UnicodeWidthStr::width(clipped_footer.as_str());
    let f_fill = box_w.saturating_sub(f_w + 1);
    rows.push(format!(
        " {} ",
        crate::canvas::border_accent(&format!("{clipped_footer}{}╯", "─".repeat(f_fill)))
    ));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::AgentAddress;
    use crate::subagent::SubagentUsage;
    use std::time::Instant;

    fn sample_snapshot() -> SubagentSnapshot {
        SubagentSnapshot {
            records: vec![
                SubagentRecord {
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
                    },
                    final_output: None,
                    error: None,
                    pid: Some(12345),
                    result_file: None,
                },
                SubagentRecord {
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
                    result_file: None,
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
            }],
            peers: vec![],
            peer_bus_enabled: true,
            workspace_hash: Some("abcdef123456".into()),
            self_address: AgentAddress::local_coordinator("sess-1"),
            max_depth: 3,
        }
    }

    #[test]
    fn kimi_task_browser_renders_exact_geometry_wide_and_narrow() {
        let snap = sample_snapshot();
        let state = BrowserState::new(TaskFilter::All);
        for (w, h) in [(120, 40), (120, 36), (80, 24), (72, 24), (50, 22)] {
            let screen = render_browser_screen(&snap, &state, w, h, 0);
            assert!(screen.contains("TASK BROWSER"), "missing header at {w}x{h}");
            assert!(
                screen.contains("Tasks [all]"),
                "missing tasks pane at {w}x{h}"
            );
            assert!(screen.contains("Detail"), "missing detail pane at {w}x{h}");
            assert!(
                screen.contains("Preview Output"),
                "missing preview pane at {w}x{h}"
            );
            assert!(
                screen.contains("researcher-1"),
                "missing subagent at {w}x{h}"
            );
            assert!(
                screen.contains("leaf-grep"),
                "missing depth-2 child at {w}x{h}"
            );
        }
    }

    #[test]
    fn kimi_live_subagent_panel_fits_wide_and_narrow_widths() {
        let snap = sample_snapshot();
        for idle in [false, true] {
            for w in [120usize, 80, 72, 50] {
                let rows = render_live_panel(&snap.records, &snap.messages, w, idle);
                assert!(rows.len() >= 3, "expected bordered panel at w={w}");
                assert!(rows[0].contains("Subagents"), "missing title at w={w}");
                assert!(
                    rows[0].contains('╭') && rows[0].contains('╮'),
                    "missing top border at w={w}"
                );
                let last = rows.last().unwrap();
                assert!(
                    last.contains('╰') && last.contains('╯'),
                    "missing bottom border at w={w}"
                );
                for (i, row) in rows.iter().enumerate() {
                    let vis = crate::width::visible_width(row);
                    assert_eq!(vis, w, "row {i} width mismatch at w={w}: got {vis}");
                }
            }
        }
    }

    #[test]
    fn tasks_browser_strips_ansi_preserves_transcript_and_fits_40_cols() {
        let mut snap = sample_snapshot();
        snap.records[0].status = SubagentStatus::Completed;
        snap.records[0].transcript =
            "Earlier turn sentence.\n\x1b[31mRED_ALERT\x1b[0m\n\u{009B}31mC1_RED\u{009B}0m\u{202E}\n\x1b]0;日本語🚀\u{009C}OSC_UNI_OK\n\u{009D}タイトル🎉\u{009C}C1_OSC_OK\n\x1bP漢字\x1b\\DCS_OK\nFinal answer.".into();
        snap.records[0].final_output = Some("Final answer.".into());
        snap.records[0].task = "\x1b[32mGreen\x1b[0m task \x1b]0;日本語\x07".into();

        // Empty Running filter shows helpful Tab hint when done tasks exist.
        let running_state = BrowserState::new(TaskFilter::Running);
        let screen_40 = render_browser_screen(&snap, &running_state, 40, 12, 0);
        assert!(
            screen_40.contains("No running (Tab · 2 total)"),
            "missing empty-filter hint"
        );
        assert!(
            screen_40.contains("Esc close"),
            "40-col footer must keep Esc close"
        );
        assert!(
            screen_40.matches('╰').count() >= 3,
            "40x12 must keep bottom borders on all 3 stacked boxes"
        );

        // Tick frame wraps in synchronized output without full-screen ESC[2J clear.
        let tick_frame = render_browser_screen_ex(&snap, &running_state, 80, 24, 1, false);
        assert!(tick_frame.starts_with("\x1b[?2026h"));
        assert!(tick_frame.ends_with("\x1b[?2026l"));
        assert!(
            !tick_frame.contains("\x1b[2J"),
            "live tick must not emit ESC[2J flicker"
        );

        // Preview preserves earlier transcript AND strips 7-bit CSI, 8-bit C1 CSI, OSC, and BiDi RLO.
        let all_state = BrowserState::new(TaskFilter::All);
        let entries = visible_entries(&snap, TaskFilter::All);
        let (full_screen, max_scroll) =
            render_full_output_screen(&snap, &entries, &all_state, 80, 24);
        assert!(
            full_screen.contains("Earlier turn sentence."),
            "dropped earlier turn"
        );
        assert!(full_screen.contains("RED_ALERT"), "dropped text inside CSI");
        assert!(full_screen.contains("C1_RED"), "dropped text inside C1 CSI");
        assert!(full_screen.contains("OSC_UNI_OK"), "dropped text after OSC");
        assert!(
            full_screen.contains("C1_OSC_OK"),
            "dropped text after C1 OSC"
        );
        assert!(full_screen.contains("DCS_OK"), "dropped text after DCS");
        assert!(!full_screen.contains("[31m"), "left CSI debris");
        assert!(!full_screen.contains("31m"), "left C1 CSI debris");
        assert!(!full_screen.contains('\u{202E}'), "left BiDi RLO");
        assert!(!full_screen.contains("[32m"), "left task CSI debris");
        assert!(max_scroll <= 30);

        // BEL-terminated 7-bit and 8-bit DCS/APC must not swallow trailing visible text.
        assert_eq!(
            crate::interactive::strip_ansi_and_controls("QALEFT\x1bP日本語\x07QARIGHT", false),
            "QALEFTQARIGHT"
        );
        assert_eq!(
            crate::interactive::strip_ansi_and_controls("QALEFT\u{0090}junk\x07QARIGHT", false),
            "QALEFTQARIGHT"
        );

        // Foreground finished panel says "Subagents finished" (plural for 2), background says "Background subagents finished".
        let fg_rows = render_live_panel(&snap.records, &snap.messages, 80, true);
        assert!(fg_rows.last().unwrap().contains("Subagents finished"));
        assert!(
            !fg_rows
                .last()
                .unwrap()
                .contains("Background subagents finished")
        );
        snap.records[0].background = true;
        let bg_rows = render_live_panel(&snap.records, &snap.messages, 80, true);
        assert!(
            bg_rows
                .last()
                .unwrap()
                .contains("Background subagents finished")
        );
    }
}
