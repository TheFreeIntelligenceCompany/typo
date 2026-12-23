//! Bottom-anchored live background shell inspector drawer (`/shells`).
//!
//! Draws cleanly at the bottom of the terminal without wiping the transcript
//! above:
//! - Detail view: title, `shell`, live `Status`, live ticking `Runtime`,
//!   wrapped `Command`, framed `Output` tail box (`Showing N lines`), and
//!   `← to go back · x to stop · Enter/Space to close · Esc to close`.
//! - List view (when >1 shells exist or after `←`): all background shells with
//!   status glyph, ID, label, runtime, and line count.

use crate::{
    Error,
    agent::Agent,
    background_shells::{self, ShellSnapshot, ShellStatus},
    terminal::{Key, Mode, Terminal},
};
use std::{
    io::Write,
    time::{Duration, Instant},
};

/// Shell text as drawn. The command, its label and its output can hold
/// terminal sequences; what is executed and stored is not changed.
fn clean(text: &str) -> String {
    super::strip_ansi_and_controls(text, false)
}

fn clip_cells(text: &str, max_width: usize) -> String {
    if max_width == 0 {
        return String::new();
    }
    if crate::width::visible_width(text) <= max_width {
        return text.to_owned();
    }
    if max_width == 1 {
        return "…".to_owned();
    }
    let target = max_width - 1;
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let w = crate::width::visible_width(&ch.to_string());
        if used + w > target {
            break;
        }
        out.push(ch);
        used += w;
    }
    out.push('…');
    out
}

fn pad_cells(text: &str, width: usize) -> String {
    let c = clip_cells(text, width);
    let w = crate::width::visible_width(&c);
    format!("{c}{}", " ".repeat(width.saturating_sub(w)))
}

fn wrap_two_lines(text: &str, first_w: usize, second_w: usize) -> (String, Option<String>) {
    let single = clean(text);
    if crate::width::visible_width(&single) <= first_w {
        return (single, None);
    }
    let mut first = String::new();
    let mut used = 0usize;
    let mut split_idx = 0usize;
    for (idx, ch) in single.char_indices() {
        let w = crate::width::visible_width(&ch.to_string());
        if used + w > first_w {
            break;
        }
        first.push(ch);
        used += w;
        split_idx = idx + ch.len_utf8();
    }
    let rest = single[split_idx..].trim_start();
    if rest.is_empty() {
        (first, None)
    } else {
        (first, Some(clip_cells(rest, second_w)))
    }
}

/// Handle `/shells [start <cmd> | stop <id> | list]` or open the live bottom drawer.
pub(super) fn run(agent: &Agent, arg: &str, fullscreen: bool) -> Result<(), Error> {
    let trimmed = arg.trim();
    let mgr = background_shells::manager();

    if let Some(cmd) = trimmed
        .strip_prefix("start ")
        .or_else(|| trimmed.strip_prefix("run "))
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let snap = mgr.spawn(false, &agent.settings.shell, cmd, None)?;
        super::emit_notice(fullscreen, started_notice(&snap));
        return Ok(());
    }

    if let Some(id) = trimmed
        .strip_prefix("stop ")
        .or_else(|| trimmed.strip_prefix("kill "))
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if id.eq_ignore_ascii_case("all") {
            mgr.stop_all();
            super::emit_notice(fullscreen, "Stopped all running background shells.");
        } else if mgr.stop(id)? {
            super::emit_notice(fullscreen, format!("Stopped background shell {id}."));
        } else {
            super::emit_notice(
                fullscreen,
                format!("No running background shell with id \"{id}\"."),
            );
        }
        return Ok(());
    }

    let initial = mgr.list();
    if initial.is_empty() {
        super::emit_notice(
            fullscreen,
            "No background shells yet. Start one with `/shells start <command>` or let the agent run `bash` with `background: true`.",
        );
        return Ok(());
    }

    if !std::io::IsTerminal::is_terminal(&std::io::stdin())
        || !std::io::IsTerminal::is_terminal(&std::io::stdout())
    {
        let summary = initial
            .iter()
            .map(|s| {
                format!(
                    "{}  [{}]  {}  {}  ({} lines)",
                    s.id,
                    s.status.label(),
                    background_shells::format_runtime(s.elapsed()),
                    clean(&s.label),
                    s.total_lines
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        super::emit_notice(fullscreen, summary);
        return Ok(());
    }

    open_drawer()
}

fn started_notice(snap: &ShellSnapshot) -> String {
    format!(
        "Started background shell {} ({}) — run /shells to inspect or stop.",
        snap.id,
        clean(&snap.label)
    )
}

fn open_drawer() -> Result<(), Error> {
    let mgr = background_shells::manager();
    let mut term = Terminal::open(Mode::Selector)?;

    let mut list_cursor: usize = 0;
    let mut active_id: Option<String> = {
        let items = mgr.list();
        if items.len() == 1 {
            Some(items[0].id.clone())
        } else {
            None
        }
    };
    let mut scroll_offset_from_bottom: usize = 0;
    let mut last_draw = Instant::now() - Duration::from_secs(1);

    loop {
        if last_draw.elapsed() >= Duration::from_millis(200) {
            let items = mgr.list();
            if items.is_empty() {
                return Ok(());
            }
            list_cursor = list_cursor.min(items.len().saturating_sub(1));
            let active_snap = active_id
                .as_deref()
                .and_then(|id| items.iter().find(|s| s.id == id))
                .cloned();

            let lines = if let Some(ref snap) = active_snap {
                render_detail_drawer(snap, term.width, term.height, scroll_offset_from_bottom)
            } else {
                active_id = None;
                render_list_drawer(&items, list_cursor, term.width, term.height)
            };

            let drawer_h = lines.len().min(term.height);
            let start_row = term.height.saturating_sub(drawer_h) + 1;
            let mut frame = String::from("\x1b[?25l");
            for (i, line) in lines.iter().take(drawer_h).enumerate() {
                frame.push_str(&format!("\x1b[{};1H\x1b[2K\x1b[0m{line}\x1b[0m", start_row + i));
            }
            term.output.write_all(frame.as_bytes())?;
            term.output.flush()?;
            last_draw = Instant::now();
        }

        if let Some(key) = term.poll_key()? {
            let items = mgr.list();
            match key {
                Key::Cancel | Key::Interrupt | Key::Eof | Key::Delete => return Ok(()),
                Key::Text(' ') => return Ok(()),
                Key::Enter => {
                    if active_id.is_some() {
                        return Ok(());
                    } else if let Some(item) = items.get(list_cursor) {
                        active_id = Some(item.id.clone());
                        scroll_offset_from_bottom = 0;
                    }
                }
                Key::Left => {
                    if active_id.is_some() && items.len() > 1 {
                        active_id = None;
                        scroll_offset_from_bottom = 0;
                    } else if active_id.is_some() {
                        return Ok(());
                    }
                }
                Key::Text('x' | 'X') => {
                    let target_id = active_id
                        .clone()
                        .or_else(|| items.get(list_cursor).map(|s| s.id.clone()));
                    if let Some(id) = target_id {
                        let _ = mgr.stop(&id);
                    }
                }
                Key::Up | Key::Text('k') => {
                    if active_id.is_some() {
                        scroll_offset_from_bottom = scroll_offset_from_bottom.saturating_add(1);
                    } else if !items.is_empty() {
                        list_cursor = (list_cursor + items.len() - 1) % items.len();
                    }
                }
                Key::Down | Key::Text('j') => {
                    if active_id.is_some() {
                        scroll_offset_from_bottom = scroll_offset_from_bottom.saturating_sub(1);
                    } else if !items.is_empty() {
                        list_cursor = (list_cursor + 1) % items.len();
                    }
                }
                // The terminal reflows the old drawer rows on resize; clear them so the
                // redraw does not sit under a copy of the previous frame.
                Key::Resize => term.output.write_all(b"\x1b[H\x1b[J")?,
                _ => {}
            }
            last_draw = Instant::now() - Duration::from_secs(1);
        } else {
            std::thread::sleep(Duration::from_millis(40));
        }
    }
}

fn render_detail_drawer(
    snap: &ShellSnapshot,
    width: usize,
    height: usize,
    scroll_from_bottom: usize,
) -> Vec<String> {
    let w = width.max(24);
    let inner = w.saturating_sub(2);
    let no_color = std::env::var_os("NO_COLOR").is_some();
    let lav = if no_color { "" } else { "\x1b[38;2;167;152;226m" };
    let bold = if no_color { "" } else { "\x1b[1m" };
    let italic = if no_color { "" } else { "\x1b[3m" };
    let reset = if no_color { "" } else { "\x1b[0m" };

    let mut lines = Vec::new();
    // Top full-width lavender divider rule
    lines.push(format!("{lav}{}{reset}", "─".repeat(w)));

    // Title & kind ("shell")
    lines.push(format!(
        " {lav}{bold}{}{reset}",
        clip_cells(&clean(&snap.label), inner)
    ));
    lines.push(format!(" {}", crate::canvas::dim("shell")));
    lines.push(String::new());

    // Metadata rows
    let status_val = match &snap.status {
        ShellStatus::Running => crate::canvas::success("running"),
        ShellStatus::Exited(0) => crate::canvas::success("done (exit 0)"),
        ShellStatus::Exited(c) => crate::canvas::warning(&format!("exited ({c})")),
        ShellStatus::Stopped => crate::canvas::muted("stopped"),
        ShellStatus::Failed(e) => crate::canvas::error(&format!("failed ({})", clean(e))),
    };
    lines.push(format!(" {}  {status_val}", crate::canvas::bold_accent("Status: ")));
    lines.push(format!(
        " {}  {}",
        crate::canvas::bold_accent("Runtime:"),
        background_shells::format_runtime(snap.elapsed())
    ));
    let (cmd1, cmd2) = wrap_two_lines(
        &snap.command,
        inner.saturating_sub(11),
        inner.saturating_sub(11),
    );
    lines.push(format!(
        " {}  {cmd1}",
        crate::canvas::bold_accent("Command:")
    ));
    if let Some(c2) = cmd2 {
        lines.push(format!("            {c2}"));
    }

    lines.push(String::new());
    lines.push(format!(" {}", crate::canvas::bold_accent("Output")));

    // Bordered Output box, sized to the terminal and to the output there is:
    // on a short terminal it is dropped so the hint (how to stop or close) stays.
    let box_w = inner.max(20);
    let box_inner = box_w.saturating_sub(4);
    let max_drawer_h = height.saturating_sub(4).min(24);
    let fixed_rows = lines.len() + 5; // top border, bottom border, "Showing N lines", blank, footer
    let total = snap.output_lines.len();
    if max_drawer_h >= fixed_rows + 1 {
        let output_rows = max_drawer_h
            .saturating_sub(fixed_rows)
            .clamp(1, 10)
            .min(total.max(1));
        lines.push(format!(
            " {}",
            crate::canvas::dim(&format!("┌{}┐", "─".repeat(box_w.saturating_sub(2))))
        ));

        let max_scroll = total.saturating_sub(output_rows);
        let clamped_scroll = scroll_from_bottom.min(max_scroll);
        let end = total.saturating_sub(clamped_scroll);
        let start = end.saturating_sub(output_rows);
        let visible_slice = &snap.output_lines[start..end];

        for row_idx in 0..output_rows {
            let text = visible_slice.get(row_idx).map_or_else(String::new, |line| clean(line));
            let cell = pad_cells(&text, box_inner);
            lines.push(format!(
                " {} {cell} {}",
                crate::canvas::dim("│"),
                crate::canvas::dim("│"),
            ));
        }

        lines.push(format!(
            " {}",
            crate::canvas::dim(&format!("└{}┘", "─".repeat(box_w.saturating_sub(2))))
        ));

        let showing = match snap.total_lines {
            0 => "No output yet".to_owned(),
            1 => "Showing 1 line".to_owned(),
            n => format!("Showing {} of {n} lines", visible_slice.len()),
        };
        lines.push(format!(
            " {italic}{}{reset}",
            crate::canvas::dim(&showing)
        ));
        lines.push(String::new());
    } else {
        // No room for the box: drop its "Output" heading and the blank above it too.
        lines.truncate(lines.len().saturating_sub(2));
    }
    let stop_hint = if snap.status.is_running() {
        "x to stop · "
    } else {
        ""
    };
    lines.push(format!(
        " {}",
        crate::canvas::dim(&clip_cells(
            &format!("← to go back · {stop_hint}Enter/Space to close · Esc to close"),
            inner,
        ))
    ));
    lines
}

fn render_list_drawer(
    items: &[ShellSnapshot],
    cursor: usize,
    width: usize,
    height: usize,
) -> Vec<String> {
    let w = width.max(24);
    let inner = w.saturating_sub(2);
    let no_color = std::env::var_os("NO_COLOR").is_some();
    let lav = if no_color { "" } else { "\x1b[38;2;167;152;226m" };
    let bold = if no_color { "" } else { "\x1b[1m" };
    let reset = if no_color { "" } else { "\x1b[0m" };

    let running = items.iter().filter(|s| s.status.is_running()).count();
    let mut lines = Vec::new();
    lines.push(format!("{lav}{}{reset}", "─".repeat(w)));
    lines.push(format!(
        " {lav}{bold}Background Shells{reset}  {}",
        crate::canvas::dim(&format!("{} total · {} running", items.len(), running))
    ));
    lines.push(String::new());

    let max_rows = height.saturating_sub(8).clamp(4, 12);
    let start = cursor
        .saturating_sub(max_rows / 2)
        .min(items.len().saturating_sub(max_rows));

    for (idx, snap) in items.iter().enumerate().skip(start).take(max_rows) {
        let is_sel = idx == cursor;
        let prefix = if is_sel { "▸ " } else { "  " };
        let glyph = match snap.status {
            ShellStatus::Running => "●",
            ShellStatus::Exited(0) => "✓",
            ShellStatus::Stopped => "■",
            _ => "✗",
        };
        let row = format!(
            "{prefix}{glyph} {}  {}  {}  ({} lines)",
            snap.id,
            background_shells::format_runtime(snap.elapsed()),
            clean(&snap.label),
            snap.total_lines
        );
        let cell = pad_cells(&row, inner);
        if is_sel {
            lines.push(format!(" {}", crate::canvas::selected_row(&cell)));
        } else {
            lines.push(format!(" {cell}"));
        }
    }

    lines.push(String::new());
    lines.push(format!(
        " {}",
        crate::canvas::dim(&clip_cells(
            "↑↓ select · Enter inspect · x stop · Esc close",
            inner,
        ))
    ));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_text_is_drawn_without_terminal_controls() {
        // 7-bit and C1 forms of OSC and CSI, as a command or its output can hold them.
        let hostile = |name: &str| format!("{name}\x1b]0;pwned\x07\u{9d}0;c1\u{9c}\u{9b}2J\u{85}\r");
        let snap = ShellSnapshot {
            id: "sh-1".into(),
            label: hostile("label"),
            command: format!("{}\nsecond", hostile("command")),
            cwd: ".".into(),
            status: ShellStatus::Failed(hostile("reason")),
            started_at: Instant::now(),
            finished_at: None,
            output_lines: vec![hostile("output")],
            total_lines: 1,
        };
        let mut rows = render_detail_drawer(&snap, 200, 40, 0);
        rows.extend(render_list_drawer(std::slice::from_ref(&snap), 0, 200, 40));
        rows.push(started_notice(&snap));
        let shown = rows.join("\n");
        for name in ["label", "command", "second", "reason", "output", "Started background shell sh-1"] {
            assert!(shown.contains(name), "{name}: {shown:?}");
        }
        for bad in ["pwned", "c1", "2J", "\x07", "\r", "\u{85}", "\u{9b}", "\u{9c}", "\u{9d}"] {
            assert!(!shown.contains(bad), "{bad:?}: {shown:?}");
        }
    }
}
