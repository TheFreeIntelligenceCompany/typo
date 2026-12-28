//! One row per tool while its details are closed: `● Read 8 times · src/lib.rs`. The row
//! counts up in place as the model calls the tool again. Ctrl+O shows every call instead.
use super::transcript::{Display, denial, generic_header, raw_tool_text, render_bus_tool_call};
use crate::canvas::{accent, dim, error, muted};
use crate::freepi::tool_view::Mode;
use crate::session_picker::clipped_ellipsis;
use crate::width::visible_width;
use json::JsonValue as Value;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Something other than the event renderer printed below the rows, so they can no longer
/// be rewritten.
// ponytail: a notice printed between this check and the rewrite can lose one row until the
// next redraw; one writer for the whole transcript would remove that.
static INTERRUPTIONS: AtomicUsize = AtomicUsize::new(0);
pub(crate) fn interruptions() -> usize {
    INTERRUPTIONS.load(Ordering::Relaxed)
}
pub(crate) fn interrupt() {
    INTERRUPTIONS.fetch_add(1, Ordering::Relaxed);
}

/// Whether calls to this tool share a row. Changes, agents and results with something to
/// act on keep their own cards.
pub(crate) fn groups(name: &str, display: &Display, mode: Mode) -> bool {
    !display.expanded
        && (!display.freepi || mode == Mode::Compact)
        && !matches!(
            name,
            "edit" | "write" | "codemode" | "subagent" | "wait_subagent" | "send_message" | "list_peers"
        )
        && !(display.freepi
            && matches!(name, "web_search" | "docs_lookup" | "create_website" | "free_pi_buy_credits"))
}

struct Row {
    name: String,
    label: String,
    /// Call id and what it worked on, in call order.
    calls: Vec<(String, String)>,
    running: usize,
    failed: usize,
    /// How the latest unsuccessful call ended: failed, denied or stopped.
    ended: &'static str,
    /// How much the latest finished call returned.
    size: String,
    /// Why the latest finished call failed.
    problem: String,
    /// The latest line a running call printed.
    progress: String,
}

/// The rows of one run of tool calls, with nothing else printed between them.
#[derive(Default)]
pub(crate) struct ToolRows {
    rows: Vec<Row>,
    painted: usize,
    seen: usize,
}

fn describe(name: &str, args: &Value) -> (String, String) {
    let plain = |text: String| {
        let text = super::strip_ansi_and_controls(text.lines().next().unwrap_or(""), false);
        text.trim().trim_start_matches('●').trim().to_owned()
    };
    let header = plain(
        render_bus_tool_call(name, args, 4096).unwrap_or_else(|| generic_header(&name.into(), args)),
    );
    let label = match name {
        "read" => "Read".to_owned(),
        "bash" => "Bash".to_owned(),
        "powershell" => "PowerShell".to_owned(),
        "grep" => "Grep".to_owned(),
        "find" => "Find".to_owned(),
        "ls" => "List".to_owned(),
        _ => plain(generic_header(&name.into(), &Value::Null)),
    };
    let detail = header.strip_prefix(label.as_str()).unwrap_or(&header).trim().to_owned();
    (crate::freepi::tools::label(name).map_or(label, str::to_owned), detail)
}

impl ToolRows {
    pub(crate) fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub(crate) fn has(&self, id: &str) -> bool {
        self.rows.iter().any(|row| row.calls.iter().any(|call| call.0 == id))
    }

    pub(crate) fn start(&mut self, id: &str, name: &str, args: &Value) {
        let (label, detail) = describe(name, args);
        let call = (id.to_owned(), detail);
        if let Some(row) = self.rows.iter_mut().find(|row| row.name == name) {
            row.calls.push(call);
            row.running += 1;
        } else {
            self.rows.push(Row {
                name: name.to_owned(),
                label,
                calls: vec![call],
                running: 1,
                failed: 0,
                ended: "failed",
                size: String::new(),
                problem: String::new(),
                progress: String::new(),
            });
        }
    }

    /// Show the latest line of a running call. False when it did not change.
    pub(crate) fn progress(&mut self, id: &str, result: &Value) -> bool {
        let Some(row) = self.rows.iter_mut().find(|row| row.calls.iter().any(|call| call.0 == id)) else {
            return false;
        };
        let text = super::strip_ansi_and_controls(&raw_tool_text(result), true);
        let line = text.lines().rev().map(str::trim).find(|line| !line.is_empty()).unwrap_or("");
        let changed = row.progress != line;
        row.progress = line.to_owned();
        changed
    }

    pub(crate) fn end(&mut self, id: &str, result: &Value, is_error: bool) {
        let Some(row) = self.rows.iter_mut().find(|row| row.calls.iter().any(|call| call.0 == id)) else {
            return;
        };
        row.running = row.running.saturating_sub(1);
        row.progress.clear();
        let raw = raw_tool_text(result);
        let text = super::strip_ansi_and_controls(&raw, true);
        let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
        row.problem.clear();
        row.size.clear();
        if is_error {
            row.failed += 1;
            row.ended = if denial(&raw).is_some() {
                "denied"
            } else if text == super::transcript::NOT_RUN {
                "no result"
            } else if matches!(text.trim_end().lines().last(), Some("Command aborted" | "Operation aborted")) {
                "stopped"
            } else {
                "failed"
            };
            // A command says how it ended on its last line.
            let line = match denial(&raw) {
                Some(line) => Some(line),
                None if matches!(row.name.as_str(), "bash" | "powershell") => lines.last(),
                None => lines.next(),
            };
            row.problem = line.unwrap_or("Failed").to_owned();
        } else {
            row.size = match lines.count() {
                0 => "no output".to_owned(),
                _ if text.trim() == "(no output)" => "no output".to_owned(),
                1 => "1 line".to_owned(),
                n => format!("{n} lines"),
            };
        }
    }

    /// Take a call out again: its result gets a card of its own.
    pub(crate) fn remove(&mut self, id: &str) {
        for row in &mut self.rows {
            if let Some(at) = row.calls.iter().position(|call| call.0 == id) {
                row.calls.remove(at);
                row.running = row.running.saturating_sub(1);
            }
        }
        self.rows.retain(|row| !row.calls.is_empty());
    }

    /// Later calls start new rows below whatever was printed since.
    pub(crate) fn close(&mut self) {
        self.rows.clear();
        self.painted = 0;
    }

    pub(crate) fn interrupted(&self) -> bool {
        !self.rows.is_empty() && self.seen != INTERRUPTIONS.load(Ordering::Relaxed)
    }

    pub(crate) fn lines(&self, width: usize) -> Vec<String> {
        let width = width.saturating_sub(1).max(20);
        let mut lines = Vec::new();
        for row in &self.rows {
            let times = match row.calls.len() {
                1 => String::new(),
                n => format!(" {n} times"),
            };
            let head = format!("● {}{times}", row.label);
            let failed = match row.failed {
                0 => String::new(),
                _ if row.calls.len() == 1 => format!(" · {}", row.ended),
                n => format!(" · {n} {}", row.ended),
            };
            let size = if row.calls.len() == 1 && !row.size.is_empty() {
                format!(" · {}", row.size)
            } else {
                String::new()
            };
            let head = clipped_ellipsis(&head, width.saturating_sub(visible_width(&failed) + 1));
            let used = 1 + visible_width(&head) + visible_width(&failed);
            let size = if used + visible_width(&size) + 12 > width { String::new() } else { size };
            let join = if times.is_empty() { " " } else { " · " };
            let room = width.saturating_sub(used + visible_width(&size) + join.chars().count());
            let detail = row.calls.last().map_or("", |call| call.1.as_str());
            let detail = if detail.is_empty() || room < 4 {
                String::new()
            } else {
                format!("{join}{}", clipped_ellipsis(detail, room))
            };
            lines.push(format!(
                " {}{}{}",
                accent(&head),
                muted(&format!("{detail}{size}")),
                if failed.is_empty() { failed } else { error(&failed) }
            ));
            if row.running > 0 && !row.progress.is_empty() {
                lines.push(format!("   {}", dim(&clipped_ellipsis(&row.progress, width.saturating_sub(4)))));
            }
            if !row.problem.is_empty() {
                let problem = clipped_ellipsis(&row.problem, width.saturating_sub(5));
                lines.push(format!("   {} {}", error("✗"), muted(&problem)));
            }
        }
        // Once per run, on its last row, and only when it fits.
        let hint = " · Ctrl+O to open";
        if self.rows.iter().all(|row| row.running == 0)
            && let Some(last) = lines.last_mut()
            && visible_width(last) + visible_width(hint) <= width
        {
            last.push_str(&dim(hint));
        }
        lines
    }

    /// Replace the rows on screen with their current state.
    pub(crate) fn paint(&mut self, out: &mut impl std::io::Write) -> std::io::Result<()> {
        if self.painted > 0 {
            write!(out, "\r\x1b[{}A\x1b[J", self.painted)?;
        }
        let lines = self.lines(super::terminal_width());
        for line in &lines {
            writeln!(out, "{}", crate::width::normalize_terminal_text(line))?;
        }
        self.painted = lines.len();
        self.seen = INTERRUPTIONS.load(Ordering::Relaxed);
        Ok(())
    }
}
