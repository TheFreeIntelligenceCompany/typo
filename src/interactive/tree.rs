//! Interactive navigation in the current Pi session tree.
use super::{Agent, Error, Events, Session, Value};
use crate::{
    resources::Resources,
    session_message,
    terminal::{Key, Mode, Terminal},
};
use std::collections::{HashMap, HashSet};

struct Row {
    entry: usize,
    parent: Option<usize>,
    depth: usize,
    label_time: String,
    text: String,
    label: String,
    settings: bool,
    /// Pi's colour role for the row text: user, assistant, tool, bash, custom,
    /// compaction, summary or meta (getEntryDisplayText).
    tone: &'static str,
}

/// Colour a tree row like Pi's tree selector (tree-selector.js:551-708): the cursor,
/// fold and active-path markers in accent, the label in warning before the text, the
/// role prefix in its role colour. Segments end by restoring the base foreground (not
/// a full reset), so the selection background and bold carry across the whole row.
fn paint_tree_row(
    cursor: &str,
    indent: &str,
    markers: &str,
    label: &str,
    tone: &str,
    text: &str,
    selected: bool,
) -> String {
    let theme = crate::canvas::current();
    if !theme.styled {
        return format!("{cursor}{indent}{markers}{label}{text}");
    }
    let base = format!(
        "{}\x1b[22m{}",
        if theme.fg.is_empty() { "\x1b[39m" } else { theme.fg.as_str() },
        if selected { "\x1b[1m" } else { "" }
    );
    let seg = |color: &str, t: &str| -> String {
        if t.is_empty() || color.is_empty() { t.to_owned() } else { format!("{color}{t}{base}") }
    };
    let (prefix, body) = match tone {
        "user" | "assistant" | "summary" | "custom" => text
            .split_once(": ")
            .map_or(("", text), |(p, b)| (&text[..p.len() + 2], b)),
        _ => ("", text),
    };
    let prefix_color = match tone {
        "user" | "custom" => theme.accent.as_str(),
        "assistant" => theme.success.as_str(),
        "summary" => theme.warning.as_str(),
        _ => "",
    };
    let body = match tone {
        "tool" => seg(&theme.muted, body),
        "bash" | "meta" => seg(&theme.dim, body),
        "compaction" => seg(
            if theme.border_accent.is_empty() { &theme.accent } else { &theme.border_accent },
            body,
        ),
        "assistant" if body == "(aborted)" => seg(&theme.muted, body),
        _ => body.to_owned(),
    };
    format!(
        "{}{base}{}{}{}{}{}{body}{}",
        if selected { theme.selected_bg.as_str() } else { "" },
        seg(&theme.accent, cursor),
        seg(&theme.dim, indent),
        seg(&theme.accent, markers),
        seg(&theme.warning, label),
        seg(prefix_color, prefix),
        theme.reset_to_base()
    )
}

/// Pi's `formatToolCall`: a short `[tool: target]` summary of a tool call.
fn tool_call_label(call: &Value) -> String {
    let args = &call["arguments"];
    let home = std::env::var("HOME").unwrap_or_default();
    let path = |key: &str, default: &str| {
        let p = args[key]
            .as_str()
            .or_else(|| args["file_path"].as_str().filter(|_| key == "path"))
            .unwrap_or(default);
        // Only at a path boundary: HOME=/home/al must not shorten /home/alice.
        let home = home.trim_end_matches(['/', '\\']);
        match p.strip_prefix(home) {
            Some(rest) if !home.is_empty() && (rest.is_empty() || rest.starts_with(['/', '\\'])) => {
                format!("~{rest}")
            }
            _ => p.to_owned(),
        }
    };
    let name = call["name"].as_str().unwrap_or("tool");
    match name {
        "read" => {
            let mut display = path("path", "");
            let (offset, limit) = (args["offset"].as_u64(), args["limit"].as_u64());
            if offset.is_some() || limit.is_some() {
                let start = offset.unwrap_or(1);
                display.push_str(&format!(":{start}"));
                if let Some(limit) = limit {
                    display.push_str(&format!("-{}", start.saturating_add(limit.max(1) - 1)));
                }
            }
            format!("[read: {display}]")
        }
        "write" | "edit" => format!("[{name}: {}]", path("path", "")),
        "bash" => {
            let raw = args["command"].as_str().unwrap_or("");
            let cmd = raw.split_whitespace().collect::<Vec<_>>().join(" ");
            let short: String = cmd.chars().take(50).collect();
            let more = if raw.chars().count() > 50 { "..." } else { "" };
            format!("[bash: {short}{more}]")
        }
        "grep" => format!(
            "[grep: /{}/ in {}]",
            args["pattern"].as_str().unwrap_or(""),
            path("path", ".")
        ),
        "find" => format!(
            "[find: {} in {}]",
            args["pattern"].as_str().unwrap_or(""),
            path("path", ".")
        ),
        _ => format!("[{name}]"),
    }
}

fn rows(session: &Session) -> Vec<Row> {
    let entries = &session.transcript;
    let labels = crate::session::resolved_labels(entries);
    let active: HashSet<_> = session
        .branch_entries()
        .filter_map(|e| e["id"].as_str())
        .collect();
    let tool_calls: HashMap<&str, &Value> = entries
        .iter()
        .filter(|e| e["type"] == "message" && e["message"]["role"] == "assistant")
        .flat_map(|e| e["message"]["content"].members())
        .filter(|part| part["type"] == "toolCall")
        .filter_map(|part| Some((part["id"].as_str()?, part)))
        .collect();
    let by_id: HashMap<&str, &Value> = entries
        .iter()
        .filter_map(|e| Some((e["id"].as_str()?, e)))
        .collect();
    // Providers may reuse call IDs across turns or branches, so find the call
    // in the assistant message this result descends from; the global map is
    // only a fallback for results whose parent chain is broken.
    let call_for = |entry: &Value, id: &str| -> Option<&Value> {
        let mut cursor = entry["parentId"].as_str().and_then(|p| by_id.get(p).copied());
        let mut steps = 0;
        while let Some(e) = cursor {
            steps += 1;
            if steps > entries.len() {
                break;
            }
            if e["type"] == "message" && e["message"]["role"] == "assistant" {
                return e["message"]["content"]
                    .members()
                    .find(|part| part["type"] == "toolCall" && part["id"] == id);
            }
            cursor = e["parentId"].as_str().and_then(|p| by_id.get(p).copied());
        }
        None
    };
    let mut forest = crate::session_tree::forest(entries);
    let on_path = |i: &usize| {
        !entries[*i]["id"]
            .as_str()
            .is_some_and(|id| active.contains(id))
    };
    forest.roots.sort_by_key(on_path);
    let mut pending: Vec<_> = forest
        .roots
        .into_iter()
        .rev()
        .map(|i| (i, 0, None))
        .collect();
    let mut rows = Vec::new();
    while let Some((i, depth, parent)) = pending.pop() {
        let children = &mut forest.children[i];
        children.sort_by_key(on_path);
        let child_depth = depth + usize::from(children.len() > 1);

        let e = &entries[i];
        let kind = e["type"].as_str().unwrap_or("entry");
        let label = e["id"]
            .as_str()
            .and_then(|id| labels[id]["label"].as_str())
            .unwrap_or("");
        let flat = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        let field = |name: &str| e[name].as_str().unwrap_or("").to_owned();
        // A cost record is bookkeeping: hoist its children.
        if kind == "usage" {
            pending.extend(children.iter().rev().map(|&child| (child, child_depth, parent)));
            continue;
        }
        // Labels follow Pi's tree selector (getEntryDisplayText).
        let text = match kind {
            "message" => {
                let msg = &e["message"];
                let role = msg["role"].as_str().unwrap_or("message");
                let text = flat(&session_message::user_text(msg));
                match role {
                    "user" => format!(
                        "user: {}",
                        crate::tasks_loop::goal_label(&session_message::user_text(msg)).unwrap_or(text)
                    ),
                    "assistant" if !text.is_empty() => format!(
                        "assistant: {}",
                        super::markdown::without_bold(text.trim_start_matches(['#', ' ']))
                    ),
                    "assistant" if msg["stopReason"] == "aborted" => {
                        "assistant: (aborted)".into()
                    }
                    "assistant" if msg["stopReason"] == "error" => format!(
                        "assistant: {}",
                        flat(&super::transcript::error_summary(
                            msg["errorMessage"].as_str().unwrap_or("(error)"),
                            msg["provider"].as_str().unwrap_or(""),
                        ))
                            .chars()
                            .take(80)
                            .collect::<String>()
                    ),
                    // Tool-call-only turns are structure, not content: hoist their children.
                    "assistant" => {
                        pending.extend(
                            children
                                .iter()
                                .rev()
                                .map(|&child| (child, child_depth, parent)),
                        );
                        continue;
                    }
                    "toolResult" => msg["toolCallId"]
                        .as_str()
                        .and_then(|id| call_for(e, id).or_else(|| tool_calls.get(id).copied()))
                        .map(tool_call_label)
                        .unwrap_or_else(|| {
                            format!("[{}]", msg["toolName"].as_str().unwrap_or("tool"))
                        }),
                    "bashExecution" => {
                        format!("[bash]: {}", flat(msg["command"].as_str().unwrap_or("")))
                    }
                    other => format!("[{other}]"),
                }
            }
            "custom_message" => format!(
                "[{}]: {}",
                field("customType"),
                flat(&session_message::user_text(e))
            ),
            "compaction" => format!(
                "[compaction: {}k tokens]",
                (e["tokensBefore"].as_f64().unwrap_or(0.0) / 1000.0).round()
            ),
            "branch_summary" => format!("[branch summary]: {}", flat(&field("summary"))),
            "model_change" => format!("[model: {}]", field("modelId")),
            "thinking_level_change" => format!("[thinking: {}]", field("thinkingLevel")),
            "custom" => format!("[custom: {}]", field("customType")),
            "context_edit" => format!(
                "[context {}: {}]",
                if e["replacement"].is_null() { "omit" } else { "replace" },
                field("targetId")
            ),
            "label" => format!(
                "[label: {}]",
                e["label"].as_str().unwrap_or("(cleared)")
            ),
            "session_info" => match e["name"].as_str() {
                Some(name) if !name.is_empty() => format!("[title: {name}]"),
                _ => "[title: empty]".into(),
            },
            other => format!("[{other}]"),
        };
        let tone = match kind {
            "message" => match e["message"]["role"].as_str() {
                Some("user") => "user",
                Some("assistant") => "assistant",
                Some("toolResult") => "tool",
                Some("bashExecution") => "bash",
                _ => "meta",
            },
            "custom_message" => "custom",
            "compaction" => "compaction",
            "branch_summary" => "summary",
            _ => "meta",
        };
        let child_parent = Some(rows.len());
        pending.extend(
            children
                .iter()
                .rev()
                .map(|&child| (child, child_depth, child_parent)),
        );
        rows.push(Row {
            parent,
            label_time: e["id"]
                .as_str()
                .and_then(|id| labels[id]["timestamp"].as_str())
                .unwrap_or("")
                .into(),
            entry: i,
            depth,
            text,
            tone,
            label: label.into(),
            // The system prompt is bookkeeping, not a message anyone wrote.
            settings: (kind == "message" && e["message"]["role"] == "system")
                || (kind == "custom_message" && matches!(e["customType"].as_str(), Some("cut-off-reply" | "agents-stopped-note")))
                || matches!(
                    kind,
                    "label" | "context_edit" | "custom" | "model_change" | "thinking_level_change" | "session_info"
                ),
        });
    }
    rows
}

struct VisibleTree<'a> {
    rows: Vec<&'a Row>,
    parents: Vec<Option<usize>>,
    children: Vec<Vec<usize>>,
}

fn visible_tree<'a>(
    rows: &'a [Row],
    entries: &[Value],
    query: &str,
    mode: usize,
    folded: &HashSet<usize>,
) -> VisibleTree<'a> {
    let words = query.to_lowercase();
    let mut visible: Vec<&Row> = Vec::new();
    let mut visible_parents: Vec<Option<usize>> = Vec::new();
    let mut children: Vec<Vec<usize>> = Vec::new();
    let mut nearest: Vec<Option<usize>> = Vec::with_capacity(rows.len());
    for row in rows {
        let parent = row.parent.and_then(|i| nearest[i]);
        if parent.is_some_and(|i| folded.contains(&visible[i].entry)) {
            nearest.push(parent);
            continue;
        }
        let e = &entries[row.entry];
        let show = match mode {
            1 => !row.settings && e["message"]["role"] != "toolResult",
            2 => e["message"]["role"] == "user",
            3 => !row.label.is_empty(),
            4 => true,
            _ => !row.settings,
        };
        let matches = show
            && (words.is_empty() || {
                let text = format!("{} {}", row.text, row.label).to_lowercase();
                words.split_whitespace().all(|w| text.contains(w))
            });
        if matches {
            let next = visible.len();
            if let Some(p) = parent {
                children[p].push(next);
            }
            visible_parents.push(parent);
            children.push(Vec::new());
            visible.push(row);
            nearest.push(Some(next));
        } else {
            nearest.push(parent);
        }
    }
    VisibleTree {
        rows: visible,
        parents: visible_parents,
        children,
    }
}

fn select(
    session: &mut Session,
    selected_id: Option<&str>,
    initial_mode: &str,
) -> Result<Option<usize>, Error> {
    let mut term = Terminal::open(Mode::TreeSelector)?;
    let mut query = String::new();
    let modes = ["default", "no-tools", "user-only", "labeled-only", "all"];
    let mut mode = modes.iter().position(|m| *m == initial_mode).unwrap_or(0);
    let mut initial_id = selected_id
        .or(session.leaf_id().as_str())
        .map(str::to_owned);
    let mut folded = HashSet::new();
    let mut show_times = false;
    'refresh: loop {
        let rows = rows(session);
        let entries = &session.transcript;
        let parents: HashMap<_, _> = entries
            .iter()
            .filter_map(|e| Some((e["id"].as_str()?, e["parentId"].as_str())))
            .collect();
        // Like Pi: mark every entry on the path to the leaf, so the marker shows
        // even when the leaf itself (a label, a model change) is filtered out.
        let mut active_path = HashSet::new();
        let mut walk = session.leaf_id().as_str();
        while let Some(id) = walk {
            if !active_path.insert(id) {
                break;
            }
            walk = parents.get(id).copied().flatten();
        }
        let mut selected_id = initial_id.as_deref();
        loop {
            let VisibleTree {
                rows: visible,
                parents: visible_parents,
                children,
            } = visible_tree(&rows, entries, &query, mode, &folded);
            let visible_indices: HashMap<_, _> = visible
                .iter()
                .enumerate()
                .filter_map(|(i, row)| Some((entries[row.entry]["id"].as_str()?, i)))
                .collect();
            let mut index = 0;
            let mut cursor = selected_id;
            for _ in 0..entries.len() {
                let Some(id) = cursor else { break };
                if let Some(&found) = visible_indices.get(id) {
                    index = found;
                    break;
                }
                cursor = parents.get(id).copied().flatten();
            }
            let layout = crate::modal::Layout::of(&term);
            let w = layout.width;
            let hint = term.selection_hint("open", true);
            let (hint, keys) = hint.split_once("\r\n").unwrap_or((hint.as_str(), ""));
            let keys: Vec<_> = keys
                .split("   ")
                .filter_map(|part| part.split_once(' '))
                .map(|(key, verb)| (key.to_owned(), verb))
                .collect();
            let keys = if layout.rows >= 12 {
                crate::session_picker::key_lines(&keys, w, 2)
            } else {
                Vec::new()
            };
            let count = layout.rows.saturating_sub(1 + layout.gap * 2 + keys.len()).max(1);
            let start = index
                .saturating_sub(count / 2)
                .min(visible.len().saturating_sub(count));
            let mut modal = crate::modal::Modal {
                counter: crate::session_picker::position(index, visible.len(), count),
                rows: vec![crate::modal::search(&query, w)],
                min_rows: layout.rows,
                hint: hint.to_owned(),
                ..crate::modal::Modal::new(format!("Session tree · {}", modes[mode]))
            };
            modal.rows.extend(vec![String::new(); layout.gap]);
            let mut rows_at = Vec::new();
            for (j, row) in visible.iter().enumerate().skip(start).take(count) {
                rows_at.push((layout.body_top() + modal.rows.len(), j));
                let active = entries[row.entry]["id"]
                    .as_str()
                    .is_some_and(|id| active_path.contains(id));
                // Pi's order: cursor, indent, fold, active-path marker, [label], text.
                let label = if row.label.is_empty() {
                    String::new()
                } else {
                    format!(
                        "[{}{}] ",
                        row.label,
                        if show_times && !row.label_time.is_empty() {
                            format!(" · {}", row.label_time)
                        } else {
                            String::new()
                        }
                    )
                };
                let cursor = if j == index { "→ " } else { "  " };
                let indent = "  ".repeat(row.depth.min(12));
                let markers = format!(
                    "{}{}",
                    if folded.contains(&row.entry) { "⊞ " } else { "" },
                    if active { "• " } else { "" }
                );
                let lead_w = unicode_width::UnicodeWidthStr::width(
                    format!("{cursor}{indent}{markers}{label}").as_str(),
                );
                // The text is clipped first; the markers and label stay unless very narrow,
                // where the whole row is clipped as one (deep indents can exceed the width).
                // clipped_ellipsis also replaces control characters, so a label from an
                // imported session cannot drive the terminal.
                let styled = if lead_w + 4 <= w {
                    let label = crate::session_picker::clipped_ellipsis(&label, w);
                    let mut body = crate::session_picker::clipped_ellipsis(&row.text, w - lead_w);
                    if j == index {
                        // The bar spans the box, as in every other list.
                        let used = unicode_width::UnicodeWidthStr::width(body.as_str());
                        body.push_str(&" ".repeat((w - lead_w).saturating_sub(used)));
                    }
                    paint_tree_row(cursor, &indent, &markers, &label, row.tone, &body, j == index)
                } else {
                    let all = crate::session_picker::clipped_ellipsis(
                        &format!("{cursor}{indent}{markers}{label}{}", row.text),
                        w,
                    );
                    paint_tree_row("", "", "", "", "plain", &all, j == index)
                };
                modal.rows.push(styled);
            }
            if visible.is_empty() {
                modal.rows.push(crate::canvas::muted("No entries match. Esc clears the search."));
            }
            let above_keys = layout.rows.saturating_sub(keys.len());
            modal.rows.resize(above_keys.max(modal.rows.len()), String::new());
            modal.rows.extend(keys.iter().map(|line| crate::canvas::muted(line)));
            modal.draw(&mut term)?;
            // Remember the shown row only when it is the selected entry itself.
            // When a filter hides that entry the cursor falls back to an ancestor
            // or the first row; keeping the original lets the next Ctrl+O find it.
            if selected_id.is_none_or(|id| visible_indices.contains_key(id)) {
                selected_id = visible
                    .get(index)
                    .and_then(|r| entries[r.entry]["id"].as_str());
            }
            let key = match term.key()? {
                Key::Mouse(mouse) => {
                    match crate::session_picker::row_mouse(mouse, &rows_at, Some(index), false) {
                        crate::session_picker::RowClick::Activate(j) => {
                            index = j;
                            Key::Enter
                        }
                        crate::session_picker::RowClick::Select(j) => {
                            selected_id = visible
                                .get(j)
                                .and_then(|r| entries[r.entry]["id"].as_str());
                            continue;
                        }
                        crate::session_picker::RowClick::Wheel(step) if !visible.is_empty() => {
                            let next = index
                                .saturating_add_signed(step)
                                .min(visible.len().saturating_sub(1));
                            selected_id = visible
                                .get(next)
                                .and_then(|r| entries[r.entry]["id"].as_str());
                            continue;
                        }
                        _ => continue,
                    }
                }
                key => key,
            };
            match key {
                Key::Enter => {
                    if let Some(r) = visible.get(index) {
                        return Ok(Some(r.entry));
                    }
                }
                Key::Cancel | Key::Interrupt if !query.is_empty() => {
                    folded.clear();
                    query.clear();
                    continue;
                }
                Key::Cancel | Key::Interrupt | Key::Eof => return Ok(None),
                Key::Text('L') => {
                    // Pi's label input (tree-selector.js:1222-1235): the tree header stays,
                    // the list is replaced by the target entry and a `> ` input.
                    let key = |k: Key, d: &str| crate::canvas::muted(&term.key_label(k, d));
                    let label_hint = format!(
                        "{} {}   {} {}",
                        key(Key::Enter, "Enter"),
                        crate::canvas::muted("save"),
                        key(Key::Cancel, "Esc"),
                        crate::canvas::muted("cancel")
                    );
                    let _back = crate::modal::esc_says("back");
                    if let Some(row) = visible.get(index)
                        && let Some(label) = crate::session_picker::line_input(
                            // Input-mode keys: in the tree, Ctrl+U is the filter key.
                            &mut Terminal::open(crate::terminal::Mode::DialogInput)?,
                            &[
                                (crate::canvas::bold_accent, format!("Session tree · {}", modes[mode])),
                                (crate::session_picker::plain, String::new()),
                                (crate::session_picker::plain, format!("→ {}", row.text)),
                                (crate::canvas::muted, "Label (empty to remove):".to_owned()),
                            ],
                            "› ",
                            &label_hint,
                            &row.label,
                            true,
                        )?
                    {
                        let target = entries[row.entry]["id"].clone();
                        let mut entry = json::object! {"type":"label",targetId:target.clone()};
                        if !label.trim().is_empty() {
                            entry["label"] = label.trim().into();
                        }
                        initial_id = target.as_str().map(str::to_owned);
                        session.append_entry(entry)?;
                        continue 'refresh;
                    }
                    continue;
                }
                Key::Text('T') => {
                    show_times = !show_times;
                    continue;
                }
                Key::TreeFold(true) if !visible.is_empty() => {
                    let row = visible[index];
                    if !children[index].is_empty()
                        && visible_parents[index].is_none_or(|p| children[p].len() > 1)
                        && folded.insert(row.entry)
                    {
                        continue;
                    }
                    let old = index;
                    while let Some(p) = visible_parents[index] {
                        if children[p].len() > 1 && index < old {
                            break;
                        }
                        index = p;
                    }
                }
                Key::TreeFold(false) if !visible.is_empty() => {
                    if folded.remove(&visible[index].entry) {
                        continue;
                    }
                    while let Some(&first) = children[index].first() {
                        let fork = children[index].len() > 1;
                        index = first;
                        if fork {
                            break;
                        }
                    }
                }
                Key::TreeCopy => {
                    if let Some(row) = visible.get(index) {
                        let e = &entries[row.entry];
                        let text = match e["type"].as_str() {
                            Some("message") => session_message::user_text(&e["message"]),
                            Some("custom_message") => session_message::user_text(e),
                            _ => e["summary"].as_str().unwrap_or("").to_owned(),
                        };
                        if !text.is_empty() {
                            crate::clipboard::copy(&text)?;
                        }
                    }
                    continue;
                }
                Key::Up if !visible.is_empty() => {
                    index = (index + visible.len() - 1) % visible.len()
                }
                Key::Down if !visible.is_empty() => index = (index + 1) % visible.len(),
                Key::PageUp | Key::Left => index = index.saturating_sub(count),
                Key::PageDown | Key::Right => {
                    index = (index + count).min(visible.len().saturating_sub(1))
                }
                Key::TreeFilter(n) => {
                    folded.clear();
                    mode = if n == 0 || mode != n { n } else { 0 };
                    continue;
                }
                Key::TreeCycle(forward) => {
                    folded.clear();
                    mode = (mode + if forward { 1 } else { modes.len() - 1 }) % modes.len();
                    continue;
                }
                Key::Text(c) if !c.is_control() => {
                    folded.clear();
                    query.push(c);
                    continue;
                }
                Key::Erase => {
                    folded.clear();
                    query.pop();
                    continue;
                }
                Key::Paste => {
                    folded.clear();
                    query.push_str(&term.paste_line()?);
                    continue;
                }
                _ => continue,
            }
            selected_id = visible
                .get(index)
                .and_then(|r| entries[r.entry]["id"].as_str());
        }
    }
}

fn summary_choice() -> Result<Option<Option<String>>, Error> {
    loop {
        let mut picker = crate::session_picker::ExtensionSelector::open(
            json::object! {method:"select",title:"Summarize branch?",message:"The conversation continues from there. Your files do not change.",options:["No summary","Summarize","Summarize with custom prompt"]},
        )?;
        let choice = loop {
            if let Some(value) = picker.poll()? {
                break value;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        drop(picker);
        match choice["value"].as_str() {
            Some("No summary") => return Ok(Some(None)),
            Some("Summarize") => return Ok(Some(Some(String::new()))),
            Some(_) => {
                if let Some(text) = crate::editor::Editor::read_dialog(
                    &json::object! {method:"editor",title:"Custom summarization instructions"},
                    Terminal::key,
                )? {
                    return Ok(Some(Some(text)));
                }
            }
            None => return Ok(None),
        }
    }
}

pub(super) fn run(agent: &mut Agent, sink: &Events, has_draft: bool) -> Result<(), Error> {
    let cfg = Resources::load(
        &agent.settings.shell.cwd,
        Some(agent.prompt_resources.trusted),
    )?;
    let settings = cfg.setting("branchSummary");
    let filter_mode = agent.settings.tree_filter_mode.clone();
    let mut selected: Option<String> = None;
    loop {
        let session = agent.session.as_mut().ok_or("Missing session")?;
        if session.transcript.is_empty()
            || (filter_mode != "all" && rows(session).iter().all(|r| r.settings))
        {
            super::emit_notice(agent.settings.fullscreen, "No messages yet. Send one, then /tree shows its branches.");
            return Ok(());
        }
        let Some(index) = select(
            session,
            selected.as_deref(),
            &filter_mode,
        )?
        else {
            return Ok(());
        };
        let entry = &session.transcript[index];
        if &entry["id"] == session.leaf_id() {
            super::emit_notice(agent.settings.fullscreen, "Already at this point");
            return Ok(());
        }
        selected = entry["id"].as_str().map(str::to_owned);
        let instructions = if settings["skipPrompt"] == true {
            None
        } else {
            // Esc returns to the tree.
            let _back = crate::modal::esc_says("back");
            let Some(choice) = summary_choice()? else { continue };
            choice
        };
        if navigate(
            agent,
            sink,
            has_draft,
            index,
            instructions,
            settings["reserveTokens"].as_u64().unwrap_or(16384),
        )? {
            return Ok(());
        }
    }
}

fn navigate(
    agent: &mut Agent,
    sink: &Events,
    has_draft: bool,
    index: usize,
    instructions: Option<String>,
    reserve: u64,
) -> Result<bool, Error> {
    let session = agent.session.as_ref().unwrap();
    let target = &session.transcript[index];
    let old = session.leaf_id().clone();
    let id = target["id"]
        .as_str()
        .ok_or("Missing tree entry ID")?
        .to_owned();
    let ancestors: HashSet<_> = crate::session::branch_entries(&session.transcript, Some(&id))
        .filter_map(|e| e["id"].as_str())
        .collect();
    let mut abandoned = Vec::new();
    let mut common = Value::Null;
    for e in session.branch_entries() {
        if e["id"].as_str().is_some_and(|id| ancestors.contains(id)) {
            common = e["id"].clone();
            break;
        }
        abandoned.push(e);
    }
    abandoned.reverse();
    let mut preparation = json::object! {targetId:id.as_str(),oldLeafId:old.clone(),commonAncestorId:common,userWantsSummary:instructions.is_some()};
    if let Some(text) = instructions.as_deref().filter(|s| !s.is_empty()) {
        preparation["customInstructions"] = text.into();
    }
    let cancel = crate::provider::Cancellation::default();
    let hook = if agent.listens("session_before_tree") {
        preparation["entriesToSummarize"] = abandoned
            .iter()
            .map(|e| (*e).clone())
            .collect::<Vec<_>>()
            .into();
        let outcome = agent.extension_commands().lifecycle(
            &json::object! {"type":"session_before_tree",preparation:preparation},
            agent.extension_context(sink)?,
            &cancel,
            |event| sink.emit(event),
        );
        if cancel.aborted() {
            println!("Branch summarization cancelled");
            return Ok(false);
        }
        outcome?
    } else {
        Value::Null
    };
    if hook["cancel"] == true {
        println!("Navigation cancelled");
        return Ok(true);
    }
    let (leaf, draft) = if target["type"] == "custom_message" || target["message"]["role"] == "user"
    {
        (
            target["parentId"].as_str().map(str::to_owned),
            session_message::user_text(if target["type"] == "custom_message" {
                target
            } else {
                &target["message"]
            }),
        )
    } else {
        (Some(id.clone()), String::new())
    };
    let mut summary = None;
    let mut from_hook = false;
    if let Some(text) = instructions {
        let value = if hook["summary"]["summary"].is_string() {
            from_hook = true;
            hook["summary"].clone()
        } else if !abandoned.is_empty() {
            let mut terminal = Terminal::branch_summary()?;
            let connection = agent.selected()?;
            let instructions = hook["customInstructions"].as_str().unwrap_or(&text);
            let replace = hook["replaceInstructions"] == true;
            let router = agent.branch_summary_router(sink, cancel.clone())?;
            let policy = agent.settings.retry.clone();
            let (retries, retry_events) = std::sync::mpsc::channel();
            let result = std::thread::scope(|scope| -> Result<_, Error> {
                let worker_cancel = cancel.clone();
                let worker = scope.spawn(move || {
                    crate::compaction::branch_summary(
                        &abandoned,
                        connection,
                        instructions,
                        replace,
                        reserve,
                        &worker_cancel,
                        router,
                        crate::compaction::SummaryRetry {
                            policy: &policy,
                            source: json::object! {source:"branchSummary"},
                            notify: &mut |event| {
                                // The receiver outlives the worker's scope.
                                let _ = retries.send(event);
                            },
                        },
                    )
                    .map_err(|e| e.to_string())
                });
                // A scheduled retry replaces the status with Pi's countdown.
                let mut retry: Option<(u64, u64, std::time::Instant)> = None;
                let mut shown = None;
                while !worker.is_finished() {
                    for event in retry_events.try_iter() {
                        if event["type"] == "summarization_retry_scheduled" {
                            let delay = event["delayMs"].as_u64().unwrap_or(0);
                            retry = Some((
                                event["attempt"].as_u64().unwrap_or(0),
                                event["maxAttempts"].as_u64().unwrap_or(0),
                                std::time::Instant::now() + std::time::Duration::from_millis(delay),
                            ));
                            shown = None;
                        } else if retry.take().is_some() {
                            terminal.summary_status(Terminal::SUMMARIZING)?;
                        }
                        sink.emit(event)?;
                    }
                    if let Some((attempt, max, due)) = retry {
                        let left = due.saturating_duration_since(std::time::Instant::now());
                        let seconds = left.as_millis().div_ceil(1000);
                        if shown != Some(seconds) {
                            shown = Some(seconds);
                            terminal.summary_status(&format!(
                                "Retrying ({attempt}/{max}) in {seconds}s... (escape to cancel)"
                            ))?;
                        }
                    }
                    match terminal.summary_cancelled() {
                        Ok(false) if !sink.cancel.aborted() => {}
                        Ok(_) => {
                            cancel.abort();
                            break;
                        }
                        Err(error) => {
                            cancel.abort();
                            return Err(error);
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                let outcome = worker
                    .join()
                    .map_err(|_| Error::from("Branch summary worker stopped"))?;
                for event in retry_events.try_iter() {
                    sink.emit(event)?;
                }
                Ok(outcome)
            })?;
            drop(terminal);
            if cancel.aborted() {
                super::emit_notice(agent.settings.fullscreen, "Branch summarization cancelled");
                return Ok(false);
            }
            result?
        } else {
            Value::Null
        };
        summary = crate::compaction::branch_summary_entry(&value, &old, from_hook);
    }
    let session = agent.session.as_mut().unwrap();
    let summarized = summary.is_some();
    session.navigate(leaf.as_deref(), summary)?;
    let mut event = json::object! {"type":"session_tree",oldLeafId:old};
    if summarized {
        event["summaryEntry"] = session.transcript.last().unwrap().clone();
        event["fromExtension"] = from_hook.into();
    }
    if let Some(label) = hook["label"].as_str().filter(|s| !s.is_empty()) {
        let target = if summarized {
            session.leaf_id().clone()
        } else {
            id.into()
        };
        session.append_entry(json::object! {"type":"label",targetId:target,label:label})?;
    }
    event["newLeafId"] = session.leaf_id().clone();
    agent.restore_tree_loadout()?;
    agent.rebuild_session_history()?;
    agent.session_event(event, sink)?;
    if !has_draft && !draft.trim().is_empty() {
        sink.edit_draft(crate::events::EditorChange::Set(super::printable(&draft)));
    }
    if !agent.settings.fullscreen {
        super::show_history(agent, false);
    }
    crate::editor::unpin_notices();
    super::emit_notice(agent.settings.fullscreen, "Navigated to selected point");
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_labels_follow_pi_tree_selector() {
        let mut session = Session::memory(None).unwrap();
        for entry in [
            json::object! {"type":"message",message:{role:"user",content:"fix\nthe  bug"}},
            json::object! {"type":"message",message:{role:"assistant",content:[
                {"type":"toolCall",id:"c1",name:"read",arguments:{path:"a.txt",offset:1,limit:10}}
            ]}},
            json::object! {"type":"message",message:{role:"toolResult",toolCallId:"c1",toolName:"read",content:[]}},
            json::object! {"type":"message",message:{role:"toolResult",toolCallId:"gone",toolName:"grep",content:[]}},
            json::object! {"type":"message",message:{role:"bashExecution",command:"echo hi",output:"hi"}},
            json::object! {"type":"message",message:{role:"assistant",content:[],stopReason:"aborted"}},
            json::object! {"type":"model_change",provider:"openrouter",modelId:"m1"},
        ] {
            session.append_entry(entry).unwrap();
        }
        let texts: Vec<_> = rows(&session).into_iter().map(|row| row.text).collect();
        assert_eq!(
            texts,
            [
                "user: fix the bug",
                "[read: a.txt:1-10]",
                "[grep]",
                "[bash]: echo hi",
                "assistant: (aborted)",
                "[model: m1]",
            ]
        );
    }

    #[test]
    fn reused_tool_call_ids_label_each_result_with_its_own_call() {
        let mut session = Session::memory(None).unwrap();
        for path in ["first.txt", "second.txt"] {
            for entry in [
                json::object! {"type":"message",message:{role:"assistant",content:[
                    {"type":"toolCall",id:"call_0",name:"read",arguments:{path:path}}
                ]}},
                json::object! {"type":"message",message:{role:"toolResult",toolCallId:"call_0",toolName:"read",content:[]}},
            ] {
                session.append_entry(entry).unwrap();
            }
        }
        let texts: Vec<_> = rows(&session).into_iter().map(|row| row.text).collect();
        assert_eq!(texts, ["[read: first.txt]", "[read: second.txt]"]);
    }
}
