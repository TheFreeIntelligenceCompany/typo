//! Conversation content shared between saved sessions and the live terminal.
use super::{Value, printable};
use std::{
    collections::HashSet,
    io::{self, Write},
};

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Display {
    pub expanded: bool,
    pub hidden_label: Option<std::sync::Arc<str>>,
}

impl Display {
    fn hidden_label(&self) -> &str {
        self.hidden_label.as_deref().unwrap_or("Thinking...")
    }
}

pub(crate) type SharedDisplay = std::sync::Arc<std::sync::Mutex<Display>>;

pub(super) fn custom_entry(
    entry: &Value,
    commands: &crate::extensions::Commands,
    expanded: bool,
    output_pad: usize,
    markdown: &super::markdown::Markdown,
) -> Option<String> {
    let width = super::terminal_width();
    let message = match entry["type"].as_str()? {
        "custom" => {
            return commands
                .render_custom(entry, expanded, width, output_pad)
                .map(|s| renderer_text(&s));
        }
        "custom_message" if entry["display"] == true => {
            crate::session_message::project_with_sources(vec![entry])
                .pop()?
                .1
        }
        "message"
            if entry["message"]["role"] == "custom" && entry["message"]["display"] == true =>
        {
            entry["message"].clone()
        }
        _ => return None,
    };
    if let Some(text) = commands.render_custom(&message, expanded, width, output_pad) {
        return Some(renderer_text(&text));
    }
    let text = message["content"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| {
            message["content"]
                .members()
                .filter(|block| block["type"] == "text")
                .filter_map(|block| block["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        });
    Some(format!(
        "[{}]\n\n{}",
        printable(message["customType"].as_str().unwrap_or("")),
        markdown.render_untransformed(&text, width.saturating_sub(2).max(1))
    ))
}

fn message_status(message: &Value) -> Option<String> {
    let detail = message["errorMessage"].as_str().filter(|s| !s.is_empty());
    match message["stopReason"].as_str()? {
        "length" => Some("Response was truncated before completion.".into()),
        "aborted" => Some(printable(
            detail
                .filter(|s| !matches!(*s, "Request was aborted" | "Request aborted"))
                .unwrap_or("Operation aborted"),
        )),
        "error" => Some(format!(
            "Error: {}",
            printable(detail.unwrap_or("Unknown error"))
        )),
        _ => None,
    }
}

pub(super) fn bash_status(result: &Value) -> impl Iterator<Item = String> {
    let outcome = if result["cancelled"] == true {
        Some("(cancelled)".into())
    } else {
        result["exitCode"]
            .as_i64()
            .filter(|&code| code != 0)
            .map(|code| format!("(exit {code})"))
    };
    let truncation = result["fullOutputPath"]
        .as_str()
        .filter(|_| result["truncated"] == true)
        .map(|path| format!("Output truncated. Full output: {}", printable(path)));
    [outcome, truncation].into_iter().flatten()
}

pub(crate) fn renderer_text(text: &str) -> String {
    if !text.contains('\x1b') {
        return printable(text);
    }
    let mut result = String::with_capacity(text.len());
    let mut pos = 0;
    while pos < text.len() {
        if text.as_bytes()[pos] == 0x1b {
            let length = crate::wrap::ansi_code_length(text, pos);
            if length > 0 {
                result.push_str(&text[pos..pos + length]);
                pos += length;
                continue;
            }
        }
        let character = text[pos..].chars().next().unwrap();
        if character == '\n' || character == '\t' || !character.is_control() {
            result.push(character);
        }
        pos += character.len_utf8();
    }
    result
}
pub(crate) fn styles() -> &'static regex_lite::Regex {
    static SGR: std::sync::LazyLock<regex_lite::Regex> =
        std::sync::LazyLock::new(|| regex_lite::Regex::new(r"\x1b\[[0-9;:]*m").unwrap());
    &SGR
}

fn format_compact_tokens(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

/// Self-contained single-line launch header for a `subagent` tool call.
/// Used both during live streaming (`tool_execution_start`) and during saved
/// transcript replay (`Ctrl+O`, resize, overlay dismissal, `/resume`) so
/// parallel subagents never interleave unclosed box borders.
pub(crate) fn render_subagent_launch(args: &Value, width: usize) -> String {
    let handle = super::strip_ansi_and_controls(
        args["handle"]
            .as_str()
            .or_else(|| args["role"].as_str())
            .unwrap_or("subagent"),
        false,
    );
    let role = super::strip_ansi_and_controls(args["role"].as_str().unwrap_or(""), false);
    let mode = args["mode"]
        .as_str()
        .or_else(|| (args["read_only"] == true).then_some("read_only"))
        .unwrap_or("coding");
    let bg = args["background"] == true;
    let task = super::strip_ansi_and_controls(
        args["task"].as_str().unwrap_or("").lines().next().unwrap_or(""),
        false,
    );
    let label = if !role.is_empty() && !role.eq_ignore_ascii_case(&handle) {
        format!("{handle} · {role}")
    } else {
        handle
    };
    let tag = if bg {
        format!("{mode} · bg")
    } else {
        mode.to_owned()
    };
    let prefix = format!("● Subagent · {label} [{tag}]");
    let prefix_w = crate::width::visible_width(&prefix);
    let max_w = width.max(36);
    if task.trim().is_empty() || prefix_w + 4 >= max_w {
        return crate::canvas::accent(&crate::session_picker::clipped(&prefix, max_w));
    }
    let task_budget = max_w.saturating_sub(prefix_w + 2);
    let task_clip = crate::session_picker::clipped(task.trim(), task_budget);
    format!(
        "{}  {}",
        crate::canvas::bold_accent(&prefix),
        crate::canvas::muted(&task_clip)
    )
}

/// Complete, self-contained 4-sided Kimi rounded card for a `subagent` tool
/// result. Used identically across live fullscreen streaming, regular
/// scrollback mode, `Ctrl+O` expand/collapse, terminal resize, overlay
/// dismissal, and `/resume` replay.
pub(crate) fn render_subagent_card(
    details: &Value,
    is_error: bool,
    result_text: &str,
    expanded: bool,
    width: usize,
) -> String {
    let box_w = width.clamp(36, 108);
    let inner_w = box_w.saturating_sub(2);
    let handle = super::strip_ansi_and_controls(
        details["handle"].as_str().unwrap_or("subagent"),
        false,
    );
    let role = super::strip_ansi_and_controls(details["role"].as_str().unwrap_or(""), false);
    let depth = details["depth"].as_u32().unwrap_or(1);
    let elapsed = details["elapsedMs"].as_u64().unwrap_or(0) as f64 / 1000.0;
    let tokens = details["usage"]["totalTokens"].as_u64().unwrap_or(0);
    let messages_count = details["messagesCount"].as_usize().unwrap_or(0);
    let task = super::strip_ansi_and_controls(
        details["task"].as_str().unwrap_or("").lines().next().unwrap_or(""),
        false,
    );
    let status = details["status"].as_str().unwrap_or(if is_error {
        "failed"
    } else {
        "completed"
    });

    let (badge_plain, badge_styled) = match status {
        "completed" => ("✓", crate::canvas::success("✓")),
        "running" | "queued" => ("▶", crate::canvas::accent("▶")),
        "launched" => ("◆", crate::canvas::muted("◆")),
        "aborted" => ("⊘", crate::canvas::warning("⊘")),
        _ => ("✗", crate::canvas::error("✗")),
    };
    let label = if !role.is_empty() && !role.eq_ignore_ascii_case(&handle) {
        format!("{handle} · {role}")
    } else {
        handle.clone()
    };
    let meta = if matches!(status, "running" | "queued") {
        format!("d{depth} · bg")
    } else if status == "launched" {
        format!("d{depth} · bg (prior session)")
    } else if tokens > 0 {
        format!("d{depth} · {elapsed:.1}s · {}t", format_compact_tokens(tokens))
    } else {
        format!("d{depth} · {elapsed:.1}s")
    };

    // Preserve `meta` (depth/time/tokens) on the top border even when handle/role is long.
    let meta_suffix = format!(" · {meta} ");
    let meta_w = crate::width::visible_width(&meta_suffix);
    let top_rest_budget = box_w.saturating_sub(6); // "╭─ " + badge + " " + rest + "╮"
    let top_rest_clip = if meta_w + 6 <= top_rest_budget {
        let label_budget = top_rest_budget.saturating_sub(meta_w);
        let label_clip = crate::footer::truncate(&label, label_budget, "…");
        format!("{label_clip}{meta_suffix}")
    } else {
        crate::footer::truncate(&format!("{label}{meta_suffix}"), top_rest_budget, "…")
    };
    let top_used = 3 + crate::width::visible_width(badge_plain) + 1 + crate::width::visible_width(&top_rest_clip);
    let top_fill = box_w.saturating_sub(top_used + 1);
    let top_row = format!(
        "{} {badge_styled} {}{}",
        crate::canvas::border_accent("╭─"),
        crate::canvas::bold_accent(&top_rest_clip),
        crate::canvas::border_accent(&format!("{}╮", "─".repeat(top_fill)))
    );

    let bar = crate::canvas::border_accent("│");
    let wrap_row = |content: &str| -> String {
        let truncated = crate::footer::truncate(content, inner_w, "…");
        let pad = inner_w.saturating_sub(crate::width::visible_width(&truncated));
        format!("{bar}{truncated}{}{bar}", " ".repeat(pad))
    };

    let mut rows = vec![top_row];

    if !task.trim().is_empty() {
        let task_budget = inner_w.saturating_sub(9);
        let task_clip = crate::session_picker::clipped(task.trim(), task_budget);
        rows.push(wrap_row(&format!(
            "  {} {}",
            crate::canvas::dim("Task:"),
            crate::canvas::muted(&task_clip)
        )));
    }

    let clean_result = super::strip_ansi_and_controls(result_text, true);
    let tool_count = details["toolCalls"].len();

    if expanded {
        for tc in details["toolCalls"].members() {
            let tname = super::strip_ansi_and_controls(tc["name"].as_str().unwrap_or("tool"), false);
            let targ = super::strip_ansi_and_controls(tc["summary"].as_str().unwrap_or(""), false);
            let tstatus = tc["status"].as_str().unwrap_or("ok");
            let tg = match tstatus {
                "ok" => "✓",
                "error" => "✗",
                _ => "…",
            };
            let line = if targ.is_empty() {
                format!("  ↳ {tg} {tname}")
            } else {
                format!("  ↳ {tg} {tname} {targ}")
            };
            rows.push(wrap_row(&crate::canvas::muted(&line)));
        }
        let body_w = inner_w.saturating_sub(4).max(16);
        let mut body_lines = Vec::new();
        for raw_line in clean_result.lines() {
            let mut cur = String::new();
            let mut cur_w = 0usize;
            for ch in raw_line.chars() {
                let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
                if cur_w + cw > body_w && !cur.is_empty() {
                    body_lines.push(std::mem::take(&mut cur));
                    cur_w = 0;
                }
                cur.push(ch);
                cur_w += cw;
            }
            if !cur.is_empty() || raw_line.is_empty() {
                body_lines.push(cur);
            }
        }
        let limit = 60usize;
        for line in body_lines.iter().take(limit) {
            rows.push(wrap_row(&format!("  {line}")));
        }
        if body_lines.len() > limit {
            rows.push(wrap_row(&crate::canvas::dim(&format!(
                "  … (+{} more lines — inspect full transcript in /tasks)",
                body_lines.len() - limit
            ))));
        }
    } else if matches!(status, "running" | "queued") {
        rows.push(wrap_row(&crate::canvas::muted(
            "  Running in background · live updates in panel below",
        )));
    } else if status == "launched" {
        rows.push(wrap_row(&crate::canvas::muted(
            "  Background subagent launched in a prior session",
        )));
    } else {
        let mut parts = Vec::new();
        if tool_count > 0 {
            let noun = if tool_count == 1 { "tool" } else { "tools" };
            parts.push(format!("{tool_count} {noun}"));
        }
        if messages_count > 0 {
            let noun = if messages_count == 1 { "msg" } else { "msgs" };
            parts.push(format!("{messages_count} {noun}"));
        }
        let snippet = clean_result
            .lines()
            .map(str::trim)
            .find(|l| {
                !l.is_empty()
                    && !l.starts_with("[Subagent ")
                    && !l.starts_with("Subagent ")
                    && !l.starts_with("Started background subagent ")
            })
            .or_else(|| clean_result.lines().map(str::trim).find(|l| !l.is_empty()))
            .unwrap_or("");
        if !snippet.is_empty() {
            parts.push(snippet.to_owned());
        }
        if !parts.is_empty() {
            let summary_line = format!("  {}", parts.join(" · "));
            rows.push(wrap_row(&crate::canvas::muted(&summary_line)));
        }
    }

    let foot_raw = if matches!(status, "running" | "queued") {
        " live panel below · /tasks "
    } else if expanded {
        " Ctrl+O collapse · /tasks "
    } else {
        " Ctrl+O expand · /tasks "
    };
    let foot_clip = crate::session_picker::clipped(foot_raw, box_w.saturating_sub(4));
    let foot_fill = box_w.saturating_sub(2 + crate::width::visible_width(&foot_clip) + 1);
    let bottom_row = format!(
        "{}{}{}",
        crate::canvas::border_accent("╰─"),
        crate::canvas::dim(&foot_clip),
        crate::canvas::border_accent(&format!("{}╯", "─".repeat(foot_fill)))
    );
    rows.push(bottom_row);
    rows.join("\n")
}

fn tool_header(name: &Value, arguments: &Value) -> String {
    let name = printable(name.as_str().unwrap_or("tool"));
    if arguments.is_null() || arguments.is_empty() {
        return format!("[{name}]");
    }
    format!(
        "[{name}] {}",
        printable(&crate::codemode::preview(&arguments.dump(), 160))
    )
}

fn raw_tool_text(result: &Value) -> String {
    if let Some(text) = result["content"].as_str() {
        return text.to_owned();
    }
    result["content"]
        .members()
        .filter_map(|part| {
            (part["type"] == "text")
                .then(|| part["text"].as_str())
                .flatten()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn tool_text(result: &Value) -> String {
    if let Some(text) = result["content"].as_str() {
        return printable(text);
    }
    result["content"]
        .members()
        .filter_map(|part| {
            (part["type"] == "text")
                .then(|| part["text"].as_str())
                .flatten()
                .map(printable)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The image settings and negotiated protocol a transcript render should use.
/// `protocol` is the un-filtered stored/environment answer; fullscreen iTerm2
/// suppression is applied per render so a live `/settings` mode switch cannot
/// leave a stale protocol behind.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Images {
    pub(crate) show: bool,
    pub(crate) width_cells: usize,
    pub(crate) protocol: Option<crate::terminal_image::ImageProtocol>,
}

impl Default for Images {
    fn default() -> Self {
        Self {
            show: false,
            width_cells: 60,
            protocol: None,
        }
    }
}

impl Images {
    pub(crate) fn for_agent(agent: &crate::agent::Agent) -> Self {
        Self {
            show: agent.settings.show_images,
            width_cells: agent.settings.image_width_cells,
            protocol: agent.settings.image_protocol,
        }
    }

    fn protocol_for(&self, fullscreen: bool) -> Option<crate::terminal_image::ImageProtocol> {
        self.protocol
            .filter(|protocol| self.show && protocol.available_in(fullscreen))
    }

    fn fallbacks(&self, result: &Value) -> Vec<String> {
        result["content"]
            .members()
            .filter(|part| part["type"] == "image")
            .map(|part| {
                let mime = part["mimeType"].as_str().unwrap_or("image/unknown");
                let dimensions = part["data"]
                    .as_str()
                    .zip(part["mimeType"].as_str())
                    .and_then(|(data, mime)| {
                        crate::terminal_image::get_image_dimensions(data, mime)
                    });
                crate::terminal_image::image_fallback(mime, dimensions, None)
            })
            .collect()
    }

    /// Append Pi's image components below a tool result's text. Official Pi
    /// creates the `Spacer` + `Image` children outside every tool renderer, so
    /// this applies to generic renderers as well as the native fallback.
    fn decorate(
        &self,
        result: &Value,
        identity: Option<&str>,
        fullscreen: bool,
        width: usize,
        output: String,
    ) -> String {
        let mut output = output;
        if self.protocol_for(fullscreen).is_some() {
            for line in self.rendered(result, identity, fullscreen, width) {
                output.push('\n');
                output.push_str(&line);
            }
            return output;
        }
        for fallback in self.fallbacks(result) {
            if !output.contains(&fallback) {
                if !output.is_empty() {
                    output.push('\n');
                }
                output.push_str(&fallback);
            }
        }
        output
    }

    /// Render the result's image blocks the way Pi's `Image` component does.
    /// Kitty's `C=1` reserves rows after the sequence; iTerm2 moves the
    /// cursor up on the last reserved row and needs one extra row after it so
    /// following output cannot overwrite the image.
    fn rendered(
        &self,
        result: &Value,
        identity: Option<&str>,
        fullscreen: bool,
        width: usize,
    ) -> Vec<String> {
        let Some(protocol) = self.protocol_for(fullscreen) else {
            return Vec::new();
        };
        let base_identity = identity
            .or_else(|| result["toolCallId"].as_str())
            .or_else(|| result["id"].as_str())
            .unwrap_or_default();
        let mut lines = Vec::new();
        for (index, part) in result["content"]
            .members()
            .enumerate()
            .filter(|(_, part)| part["type"] == "image")
        {
            let (Some(data), Some(mime)) = (part["data"].as_str(), part["mimeType"].as_str())
            else {
                continue;
            };
            let image_identity = format!("{base_identity}:{index}");
            let rendered = crate::terminal_image::render_tool_image(
                &image_identity,
                data,
                mime,
                width,
                Some(self.width_cells as f64),
                protocol,
            );
            let rows = rendered.len();
            lines.push(String::new()); // Pi inserts a Spacer before every image.
            lines.extend(rendered);
            if protocol == crate::terminal_image::ImageProtocol::Iterm2 && rows > 1 {
                // The iTerm2 sequence is drawn on the last reserved row after
                // moving the cursor up. The writer's newline returns to that
                // row, so keep one more row before the next component to avoid
                // painting over the image's last row.
                lines.push(String::new());
            }
        }
        lines
    }
}

fn tool_result(
    result: &Value,
    error: bool,
    expanded: bool,
    images: &Images,
    fullscreen: bool,
    width: usize,
) -> String {
    let mut output = tool_text(result);
    if !expanded {
        let mut lines = output.split('\n');
        let preview = lines.by_ref().take(10).collect::<Vec<_>>();
        let remaining = lines.count();
        if remaining > 0 {
            output = format!("{}\n... ({remaining} more lines)", preview.join("\n"));
        }
    }
    let output = if error {
        format!(
            "Tool error: {}",
            if output.is_empty() {
                "Tool execution failed"
            } else {
                &output
            }
        )
    } else {
        output
    };
    images.decorate(result, None, fullscreen, width, output)
}

/// Pi renders consecutive reasoning blocks as a single collapsible item.
fn block_text(
    block: &Value,
    hide_thinking: bool,
    display: &Display,
    in_thinking_run: &mut bool,
    markdown: &super::markdown::Markdown,
) -> Option<String> {
    if block["type"] != "thinking" {
        let after_thinking = std::mem::take(in_thinking_run);
        if block["type"] != "text" {
            return None;
        }
        let text = markdown.render(
            block["text"].as_str()?.trim(),
            super::terminal_width(),
            "assistant",
            false,
        );
        return (!text.is_empty()).then(|| {
            if after_thinking {
                format!("\n{text}")
            } else {
                text
            }
        });
    }
    let text = block["thinking"].as_str()?.trim();
    if text.is_empty() {
        return None;
    }
    let continuation = std::mem::replace(in_thinking_run, true);
    if hide_thinking {
        (!continuation).then(|| markdown.add_margin(display.hidden_label()))
    } else if continuation {
        Some(format!(
            "\n{}",
            markdown.render(text, super::terminal_width(), "assistant-thinking", false)
        ))
    } else {
        Some(markdown.render(text, super::terminal_width(), "assistant-thinking", false))
    }
}

pub(super) fn saved(
    message: &Value,
    hide_thinking: bool,
    display: &Display,
    rendered: &Value,
    markdown: &super::markdown::Markdown,
    images: &Images,
    fullscreen: bool,
    subagent_records: Option<&[crate::subagent::SubagentRecord]>,
) -> Option<(bool, String)> {
    match message["role"].as_str()? {
        "bashExecution" => {
            let command = printable(message["command"].as_str().unwrap_or_default());
            let mut rendered = format!("$ {command}");
            let output = message["output"]
                .as_str()
                .unwrap_or_default()
                .replace("\r\n", "\n")
                .replace('\r', "\n");
            let output: Vec<_> = output.lines().collect();
            let hidden = if display.expanded {
                0
            } else {
                output.len().saturating_sub(20)
            };
            for line in &output[hidden..] {
                rendered.push('\n');
                rendered.push_str(&printable(line));
            }
            if hidden > 0 {
                rendered.push_str(&format!("\n... ({hidden} more lines)"));
            }
            for status in bash_status(message) {
                rendered.push('\n');
                rendered.push_str(&status);
            }
            Some((false, rendered))
        }
        "user" => Some((
            true,
            markdown.render(
                &crate::session_message::user_text(message),
                super::terminal_width(),
                "user",
                false,
            ),
        )),
        "assistant" => {
            let mut lines = Vec::new();
            if let Some(text) = message["content"].as_str() {
                lines.push(markdown.render(text, super::terminal_width(), "assistant", false));
            }
            let mut in_thinking_run = false;
            for block in message["content"].members() {
                if block["type"] == "toolCall" {
                    in_thinking_run = false;
                    let call = &rendered[block["id"].as_str().unwrap_or("")];
                    let header = call["renderShell"]
                        .as_str()
                        .or_else(|| call["renderCall"].as_str())
                        .map(renderer_text)
                        .unwrap_or_else(|| {
                            if block["name"] == "subagent" {
                                render_subagent_launch(&block["arguments"], super::terminal_width())
                            } else {
                                tool_header(&block["name"], &block["arguments"])
                            }
                        });
                    if !header.is_empty() {
                        lines.push(header);
                    }
                } else if let Some(text) = block_text(
                    block,
                    hide_thinking,
                    display,
                    &mut in_thinking_run,
                    markdown,
                ) && !text.is_empty()
                {
                    lines.push(text);
                }
            }
            lines.extend(message_status(message).map(|status| markdown.add_margin(&status)));
            (!lines.is_empty()).then(|| (false, lines.join("\n")))
        }
        "toolResult" => {
            let rendered = &rendered[message["toolCallId"].as_str().unwrap_or("")];
            // A default-shell tool renders its call and result as one component,
            // so the result is already present at the call site above.
            let output = if rendered["renderShell"].is_string() && rendered["hasResult"] == true {
                String::new()
            } else {
                rendered["renderResult"]
                    .as_str()
                    .map(renderer_text)
                    .unwrap_or_else(|| {
                        if message["toolName"] == "subagent" && message["details"].is_object() {
                            let mut live_details = message["details"].clone();
                            let mut body_text = raw_tool_text(message);
                            let mut is_err = message["isError"] == true;
                            if matches!(
                                live_details["status"].as_str(),
                                Some("running" | "queued")
                            ) && let Some(records) = subagent_records
                            {
                                let sid = live_details["subagentId"].as_str().unwrap_or("");
                                if let Some(rec) = records.iter().find(|r| r.id == sid) {
                                    live_details = rec.progress_details(None);
                                    if let Some(out) = &rec.final_output {
                                        body_text = out.clone();
                                    } else if !rec.transcript.is_empty() {
                                        body_text = rec.transcript.clone();
                                    }
                                    is_err = matches!(
                                        rec.status,
                                        crate::subagent::SubagentStatus::Failed
                                    );
                                } else {
                                    // Prior-session background launch (e.g. `-c` resume): no longer running.
                                    live_details["status"] = "launched".into();
                                }
                            }
                            render_subagent_card(
                                &live_details,
                                is_err,
                                &body_text,
                                display.expanded,
                                super::terminal_width(),
                            )
                        } else {
                            tool_result(
                                message,
                                message["isError"] == true,
                                display.expanded,
                                images,
                                fullscreen,
                                super::terminal_width(),
                            )
                        }
                    })
            };
            let output =
                if rendered["renderResult"].is_string() || rendered["renderShell"].is_string() {
                    images.decorate(message, None, fullscreen, super::terminal_width(), output)
                } else {
                    output
                };
            (!output.is_empty()).then_some((false, output))
        }
        _ => None,
    }
}

// A later delimiter can change text the terminal has already displayed.
#[derive(Default)]
struct StreamText {
    source: String,
    displayed: String,
    painted_len: usize,
    painted_at: Option<std::time::Instant>,
    thinking: bool,
}

impl StreamText {
    fn paint(
        &mut self,
        markdown: &super::markdown::Markdown,
        out: &mut impl Write,
        streaming: bool,
    ) -> io::Result<()> {
        if self.source.is_empty() || (streaming && self.source.len() == self.painted_len) {
            return Ok(());
        }
        let next = crate::width::normalize_terminal_text(&markdown.render(
            self.source.trim(),
            super::terminal_width(),
            if self.thinking {
                "assistant-thinking"
            } else {
                "assistant"
            },
            streaming,
        ))
        .into_owned();
        self.painted_len = self.source.len();
        self.painted_at = Some(std::time::Instant::now());
        if let Some(added) = next.strip_prefix(&self.displayed) {
            out.write_all(added.as_bytes())?;
        } else {
            let common_rows = self
                .displayed
                .split_inclusive('\n')
                .zip(next.split_inclusive('\n'))
                .take_while(|(old, new)| old == new && old.ends_with('\n'))
                .map(|(old, _)| old.len())
                .sum::<usize>();
            let rows_up = self.displayed[common_rows..]
                .bytes()
                .filter(|&c| c == b'\n')
                .count();
            let replacement = &next[common_rows..];
            // Old rows may have scrolled off-screen while a long block streamed.
            let (rows_up, replacement) = {
                let height = super::terminal_dimensions().1;
                let reachable = rows_up.min(height - 1);
                let skip = rows_up - reachable;
                let start = if skip == 0 {
                    0
                } else {
                    replacement
                        .match_indices('\n')
                        .nth(skip - 1)
                        .map_or(replacement.len(), |(pos, _)| pos + 1)
                };
                (reachable, &replacement[start..])
            };
            write!(out, "\r")?;
            if rows_up > 0 {
                write!(out, "\x1b[{rows_up}A")?;
            }
            write!(out, "\x1b[J{replacement}")?;
        }
        self.displayed = next;
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct Live {
    pub(crate) commands: crate::extensions::Commands,
    pub(crate) output_pad: usize,
    pub(crate) markdown: super::markdown::Markdown,
    pub(crate) images: Images,
    pub(crate) show_cache_miss_notices: bool,
    stream: StreamText,
    seen: HashSet<usize>,
    last: Option<(usize, bool)>,
    partial: Option<(String, usize)>,
    subagent_last_tool: std::collections::HashMap<String, String>,
    seen_user_prompt: bool,
    pub(crate) shown_error: Option<String>,
}

impl Live {
    pub(crate) fn render(
        &mut self,
        event: &Value,
        fullscreen: bool,
        hide_thinking: bool,
        display: &Display,
        mut out: impl Write,
    ) -> io::Result<()> {
        let expanded = display.expanded;
        let kind = event["type"].as_str().unwrap_or("");
        let id = event["toolCallId"].as_str().unwrap_or("");
        if kind == "entry_appended"
            && crate::cache_warmer::entry_text(&event["entry"]).is_some()
            && !self.show_cache_miss_notices
        {
            return Ok(());
        }
        if (matches!(
            kind,
            "tool_execution_start" | "tool_execution_end" | "entry_appended"
        ) || (kind == "extension_ui_request" && event["method"] == "notify"))
            && !self.stream.source.is_empty()
        {
            self.stream.paint(&self.markdown, &mut out, false)?;
            writeln!(out)?;
            self.stream = StreamText::default();
            self.last = None;
        }
        if kind == "auto_retry_end" && event["success"] != true {
            let attempt = event["attempt"].as_u64().unwrap_or(0);
            let detail = event["finalError"]
                .as_str()
                .filter(|error| !error.is_empty())
                .unwrap_or("Unknown error");
            writeln!(
                out,
                "{}",
                crate::width::normalize_terminal_text(&self.markdown.add_margin(&format!(
                    "Error: Retry failed after {attempt} attempts: {detail}"
                )))
            )?;
            if self.shown_error.is_none() {
                self.shown_error = Some(detail.to_owned());
            }
            return out.flush();
        }
        if kind == "entry_appended"
            && let Some(text) = custom_entry(
                &event["entry"],
                &self.commands,
                expanded,
                self.output_pad,
                &self.markdown,
            )
        {
            if !text.is_empty() {
                writeln!(out, "{}", crate::width::normalize_terminal_text(&text))?;
            }
            return out.flush();
        }
        if !fullscreen && !matches!(kind, "message_start" | "message_update" | "message_end") {
            return super::render(event, out);
        }
        let generic_tool = event["toolName"] != "codemode";
        if self.partial.is_some()
            && matches!(
                kind,
                "tool_execution_start"
                    | "tool_execution_update"
                    | "tool_execution_end"
                    | "extension_ui_request"
                    | "message_start"
            )
        {
            if self
                .partial
                .as_ref()
                .is_some_and(|(current, _)| current == id)
                && matches!(kind, "tool_execution_update" | "tool_execution_end")
            {
                let rows = self.partial.as_ref().unwrap().1;
                if rows > 1 {
                    write!(out, "\r\x1b[{}A\x1b[J", rows - 1)?;
                } else {
                    write!(out, "\r\x1b[2K")?;
                }
            } else {
                writeln!(out)?;
            }
            self.partial = None;
        }
        match kind {
            "agent_start" => {
                self.shown_error = None;
                self.seen_user_prompt = false;
            }
            "message_start" if event["message"]["role"] == "user" => {
                if !self.seen_user_prompt {
                    self.seen_user_prompt = true;
                } else if fullscreen {
                    let text = crate::session_message::user_text(&event["message"]);
                    if !text.trim().is_empty() {
                        let rendered = self.markdown.render(
                            &text,
                            super::terminal_width(),
                            "user",
                            false,
                        );
                        writeln!(out, "\n{}", crate::width::normalize_terminal_text(&rendered))?;
                    }
                }
            }
            "message_start" if event["message"]["role"] == "assistant" => {
                self.stream = StreamText::default();
                self.seen.clear();
                self.last = None;
                self.shown_error = None;
            }
            "message_update" => {
                let update = &event["assistantMessageEvent"];
                let thinking = update["type"] == "thinking_delta";
                if ((thinking && fullscreen) || update["type"] == "text_delta")
                    && let Some(delta) = update["delta"].as_str().filter(|s| !s.is_empty())
                {
                    let index = update["contentIndex"].as_usize().unwrap_or(0);
                    let first = self.seen.insert(index);
                    let previous = self.last.replace((index, thinking));
                    if previous.is_some_and(|(i, _)| i != index) {
                        self.stream.paint(&self.markdown, &mut out, false)?;
                        self.stream = StreamText::default();
                    }
                    let continuation = thinking
                        && previous.is_some_and(|(i, was_thinking)| {
                            was_thinking && i.checked_add(1) == Some(index)
                        });
                    if previous.is_some_and(|(i, _)| i != index) && !(continuation && hide_thinking)
                    {
                        writeln!(out)?;
                        if continuation
                            || previous.is_some_and(|(_, was_thinking)| was_thinking && !thinking)
                        {
                            writeln!(out)?;
                        }
                    }
                    if !thinking || !hide_thinking {
                        self.stream.thinking = thinking;
                        self.stream.source.push_str(delta);
                        if self
                            .stream
                            .painted_at
                            .is_none_or(|at| at.elapsed() >= std::time::Duration::from_millis(32))
                        {
                            self.stream.paint(&self.markdown, &mut out, true)?;
                        }
                    } else if first && !continuation {
                        write!(
                            out,
                            "{}",
                            crate::width::normalize_terminal_text(
                                &self.markdown.add_margin(display.hidden_label())
                            )
                        )?;
                    }
                }
            }
            "message_end" if event["message"]["role"] == "custom" => {
                if let Some(text) = custom_entry(
                    &json::object! {"type":"message",message:event["message"].clone()},
                    &self.commands,
                    expanded,
                    self.output_pad,
                    &self.markdown,
                ) && !text.is_empty()
                {
                    writeln!(out, "{}", crate::width::normalize_terminal_text(&text))?;
                }
            }
            "message_end" if event["message"]["role"] == "assistant" => {
                let message = &event["message"];
                self.stream.paint(&self.markdown, &mut out, false)?;
                self.stream = StreamText::default();
                if self.last.take().is_some() {
                    writeln!(out)?;
                }
                if let Some(text) = message["content"].as_str()
                    && self.seen.is_empty()
                {
                    writeln!(
                        out,
                        "{}",
                        crate::width::normalize_terminal_text(&self.markdown.render(
                            text,
                            super::terminal_width(),
                            "assistant",
                            false
                        ))
                    )?;
                }
                let mut in_thinking_run = false;
                for (i, block) in message["content"].members().enumerate() {
                    if !fullscreen && block["type"] != "text" {
                        continue;
                    }
                    if self.seen.contains(&i) {
                        in_thinking_run = block["type"] == "thinking";
                        continue;
                    }
                    if let Some(text) = block_text(
                        block,
                        hide_thinking,
                        display,
                        &mut in_thinking_run,
                        &self.markdown,
                    ) && !text.is_empty()
                    {
                        writeln!(out, "{}", crate::width::normalize_terminal_text(&text))?;
                    }
                }
                if let Some(status) = message_status(message) {
                    writeln!(
                        out,
                        "{}",
                        crate::width::normalize_terminal_text(&self.markdown.add_margin(&status))
                    )?;
                    self.shown_error = message["errorMessage"].as_str().map(str::to_owned);
                }
            }
            "tool_execution_start" | "tool_execution_update" | "tool_execution_end"
                if event["rendered"].is_object() =>
            {
                let rendered = &event["rendered"];
                let is_end = kind == "tool_execution_end";
                let result = if is_end {
                    &event["result"]
                } else {
                    &event["partialResult"]
                };
                let text = if let Some(shell) = rendered["renderShell"].as_str() {
                    renderer_text(shell)
                } else {
                    let header = rendered["renderCall"]
                        .as_str()
                        .map(renderer_text)
                        .unwrap_or_else(|| tool_header(&event["toolName"], &rendered["args"]));
                    let body = rendered["renderResult"]
                        .as_str()
                        .map(renderer_text)
                        .unwrap_or_else(|| {
                            tool_result(
                                result,
                                event["isError"] == true,
                                expanded,
                                &self.images,
                                fullscreen,
                                super::terminal_width(),
                            )
                        });
                    [header, body]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                let text = if rendered["renderShell"].is_string()
                    || rendered["renderResult"].is_string()
                {
                    self.images.decorate(
                        result,
                        event["toolCallId"].as_str(),
                        fullscreen,
                        super::terminal_width(),
                        text,
                    )
                } else {
                    text
                };
                if !text.is_empty() {
                    if is_end {
                        writeln!(out, "{}", crate::width::normalize_terminal_text(&text))?;
                    } else {
                        #[cfg(any(unix, windows))]
                        {
                            let (width, height) = super::terminal_dimensions();
                            let rows = crate::display_rows::display_rows(&text, width.max(1));
                            let visible = &rows[rows.len().saturating_sub(height)..];
                            for (i, row) in visible.iter().enumerate() {
                                if i > 0 {
                                    writeln!(out)?;
                                }
                                write!(
                                    out,
                                    "{}",
                                    crate::width::normalize_terminal_text(row.text(&text))
                                )?;
                            }
                            self.partial = Some((id.to_owned(), visible.len()));
                        }
                        #[cfg(not(any(unix, windows)))]
                        writeln!(out, "{}", crate::width::normalize_terminal_text(&text))?;
                    }
                }
            }
            "agent_message" => {
                let m = &event["message"];
                let from = super::strip_ansi_and_controls(
                    m["fromHandle"]
                        .as_str()
                        .or_else(|| m["fromId"].as_str())
                        .unwrap_or("peer"),
                    false,
                );
                let to = super::strip_ansi_and_controls(
                    m["to"].as_str().unwrap_or("coordinator"),
                    false,
                );
                let text = super::strip_ansi_and_controls(m["text"].as_str().unwrap_or(""), false);
                let preview: String = text.chars().take(100).collect();
                let line = format!(
                    "  {} {} → {}: {}",
                    crate::canvas::accent("⇄"),
                    crate::canvas::bold_accent(&from),
                    crate::canvas::accent(&to),
                    crate::canvas::muted(&preview)
                );
                writeln!(out, "{}", crate::width::normalize_terminal_text(&line))?;
            }
            "tool_execution_start" if generic_tool && event["toolName"] == "subagent" => {
                let header = render_subagent_launch(&event["args"], super::terminal_width());
                writeln!(out, "{}", crate::width::normalize_terminal_text(&header))?;
            }
            "tool_execution_update" if generic_tool && event["toolName"] == "subagent" => {
                // The docked Kimi panel above the editor animates timers/tokens;
                // in the transcript log distinct nested tool transitions cleanly
                // without open box borders that could interleave with parallel siblings.
                let d = &event["partialResult"]["details"];
                let active_tool = super::strip_ansi_and_controls(
                    d["activeTool"].as_str().unwrap_or("").trim(),
                    false,
                );
                if !active_tool.is_empty() && active_tool != "thinking" {
                    let prev = self
                        .subagent_last_tool
                        .get(id)
                        .map(String::as_str)
                        .unwrap_or("");
                    if prev != active_tool {
                        self.subagent_last_tool
                            .insert(id.to_owned(), active_tool.clone());
                        let handle = super::strip_ansi_and_controls(
                            d["handle"].as_str().unwrap_or("subagent"),
                            false,
                        );
                        let depth = d["depth"].as_u32().unwrap_or(1);
                        let raw = format!("  ↳ {handle} (d{depth}) · {active_tool}");
                        let line = crate::canvas::muted(&raw);
                        writeln!(out, "{}", crate::width::normalize_terminal_text(&line))?;
                    }
                }
            }
            "tool_execution_end" if generic_tool && event["toolName"] == "subagent" => {
                let card = render_subagent_card(
                    &event["result"]["details"],
                    event["isError"] == true,
                    &raw_tool_text(&event["result"]),
                    expanded,
                    super::terminal_width(),
                );
                writeln!(out, "{}", crate::width::normalize_terminal_text(&card))?;
            }
            "tool_execution_start" if generic_tool => writeln!(
                out,
                "{}",
                crate::width::normalize_terminal_text(&tool_header(
                    &event["toolName"],
                    &event["args"]
                ))
            )?,
            "tool_execution_update" if generic_tool => {
                let snapshot = tool_text(&event["partialResult"]);
                if let Some(line) = snapshot.lines().rev().find(|s| !s.is_empty()) {
                    let width = super::terminal_width().saturating_sub(1);
                    #[cfg(any(unix, windows))]
                    let line = crate::session_picker::clipped(
                        &crate::width::normalize_terminal_text(line),
                        width,
                    );
                    #[cfg(not(any(unix, windows)))]
                    let line = crate::codemode::preview(line, width);
                    write!(out, "{line}")?;
                    self.partial = Some((id.to_owned(), 1));
                }
            }
            "tool_execution_end" if generic_tool => {
                let output = tool_result(
                    &event["result"],
                    event["isError"] == true,
                    expanded,
                    &self.images,
                    fullscreen,
                    super::terminal_width(),
                );
                if !output.is_empty() {
                    writeln!(out, "{}", crate::width::normalize_terminal_text(&output))?;
                }
            }
            _ => return super::render(event, out),
        }
        out.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::{Display, Images, Live, saved, tool_result};
    use crate::terminal_image::ImageProtocol;
    use json::{JsonValue, object};

    const IMAGE_20X20: &str = "iVBORw0KGgoAAAANSUhEUgAAABQAAAAUCAYAAACNiR0NAAAAHklEQVR4nGP4z8Dwn5qYYdTAUQNHDRw1cNTAkWogAPbLHQ6m4Q56AAAAAElFTkSuQmCC";

    fn image_result() -> JsonValue {
        object! {content:[
            {"type":"text",text:"PROBE RESULT"},
            {"type":"image",data:IMAGE_20X20,mimeType:"image/png"},
        ]}
    }

    #[test]
    fn tool_results_show_a_fallback_only_when_images_are_hidden() {
        let result = image_result();
        for (images, label) in [
            (
                Images {
                    show: false,
                    width_cells: 4,
                    protocol: Some(ImageProtocol::Kitty),
                },
                "show_images=false",
            ),
            (
                Images {
                    show: true,
                    width_cells: 4,
                    protocol: None,
                },
                "no protocol",
            ),
        ] {
            let output = tool_result(&result, false, false, &images, false, 80);
            assert!(
                output.ends_with("PROBE RESULT\n[Image: [image/png] 20x20]"),
                "{label}: {output:?}"
            );
            assert!(!output.contains("\x1b_G"), "{label}: {output:?}");
            assert!(!output.contains("\x1b]1337;File="), "{label}: {output:?}");
        }
    }

    #[test]
    fn kitty_reserves_one_empty_row_per_image_row() {
        let images = Images {
            show: true,
            width_cells: 4,
            protocol: Some(ImageProtocol::Kitty),
        };
        let output = tool_result(&image_result(), false, false, &images, false, 80);
        let lines = output.split('\n').collect::<Vec<_>>();
        assert_eq!(lines.len(), 4, "{output:?}");
        assert_eq!(lines[0], "PROBE RESULT");
        assert_eq!(lines[1], "");
        assert!(
            lines[2].starts_with("\x1b_Ga=T,f=100,q=2,C=1,c=4,r=2,i="),
            "{output:?}"
        );
        assert!(lines[2].ends_with(";iVBORw0KGgoAAAANSUhEUgAAABQAAAAUCAYAAACNiR0NAAAAHklEQVR4nGP4z8Dwn5qYYdTAUQNHDRw1cNTAkWogAPbLHQ6m4Q56AAAAAElFTkSuQmCC\x1b\\"), "{output:?}");
        assert_eq!(lines[3], "");
        assert!(!output.contains("[Image:"), "{output:?}");
    }

    #[test]
    fn iterm2_uses_the_last_reserved_row_and_is_hidden_in_fullscreen() {
        let images = Images {
            show: true,
            width_cells: 4,
            protocol: Some(ImageProtocol::Iterm2),
        };
        let regular = tool_result(&image_result(), false, false, &images, false, 80);
        let lines = regular.split('\n').collect::<Vec<_>>();
        assert_eq!(lines.len(), 5, "{regular:?}");
        assert_eq!(&lines[..3], ["PROBE RESULT", "", ""]);
        assert!(
            lines[3].starts_with("\x1b[1A\x1b]1337;File=inline=1;size=87;width=4;height=auto:"),
            "{regular:?}"
        );
        assert!(lines[3].ends_with("\x07"), "{regular:?}");
        assert_eq!(lines[4], "");
        assert!(!regular.contains("\x1b[1B"), "{regular:?}");

        let fullscreen = tool_result(&image_result(), false, false, &images, true, 80);
        assert_eq!(fullscreen, "PROBE RESULT\n[Image: [image/png] 20x20]");
        assert!(!fullscreen.contains("\x1b]1337;File="), "{fullscreen:?}");
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn fullscreen_replaces_tool_renderer_rows_as_progress_arrives() {
        let mut live = Live::default();
        let mut output = Vec::new();
        for (kind, body) in [
            ("tool_execution_start", ""),
            ("tool_execution_update", "first\nsecond"),
            ("tool_execution_update", "next"),
            ("tool_execution_end", "done"),
        ] {
            live.render(
                &object! {"type":kind,toolName:"example",toolCallId:"call",
                rendered:{renderCall:"Example",renderResult:body}},
                true,
                false,
                &Display::default(),
                &mut output,
            )
            .unwrap();
        }
        assert_eq!(
            String::from_utf8(output).unwrap(),
            "Example\r\x1b[2KExample\nfirst\nsecond\r\x1b[2A\x1b[JExample\nnext\r\x1b[1A\x1b[JExample\ndone\n"
        );
    }

    #[test]
    fn a_closing_delimiter_repaints_only_the_changed_streamed_row() {
        for fullscreen in [true, false] {
            let mut live = Live::default();
            let display = Display::default();
            let mut output = Vec::new();
            let text = "first row\n\n**bold**";
            for delta in ["first row\n\n**bo", "ld**"] {
                live.render(
                    &object! {"type":"message_update",assistantMessageEvent:{
                    "type":"text_delta",contentIndex:0,delta:delta}},
                    fullscreen,
                    false,
                    &display,
                    &mut output,
                )
                .unwrap();
            }
            let message = object! {role:"assistant",content:[{"type":"text",text:text}]};
            live.render(
                &object! {"type":"message_end",message:message},
                fullscreen,
                false,
                &display,
                &mut output,
            )
            .unwrap();
            let output = String::from_utf8(output).unwrap();
            let final_row = live.markdown.render(
                "**bold**",
                super::super::terminal_width(),
                "assistant",
                false,
            );
            assert_eq!(output, format!(" first row\n\n **bo\r\x1b[J{final_row}\n"));
        }
    }

    #[test]
    fn thinking_runs_match_in_replay_streams_and_buffered_responses() {
        let content = [
            ("thinking", "first thought"),
            ("thinking", "second thought"),
            ("text", "answer"),
            ("thinking", "third thought"),
        ];
        let mut message = object! {role:"assistant",content:[]};
        for (kind, value) in content {
            let mut block = object! {"type":kind};
            block[kind] = value.into();
            message["content"].push(block).unwrap();
        }
        let display = Display {
            hidden_label: Some("Working notes".into()),
            ..Default::default()
        };
        let sgr = regex_lite::Regex::new(r"\x1b\[[0-9;]*m").unwrap();
        for styled in [false, true] {
            let markdown = super::super::markdown::Markdown::with_styles(styled);
            for (hidden, expected) in [
                (true, " Working notes\n\n answer\n Working notes"),
                (
                    false,
                    " first thought\n\n second thought\n\n answer\n third thought",
                ),
            ] {
                let replay = saved(
                    &message,
                    hidden,
                    &display,
                    &JsonValue::Null,
                    &markdown,
                    &Images::default(),
                    false,
                    None,
                )
                .unwrap()
                .1;
                assert_eq!(sgr.replace_all(&replay, ""), expected);
                assert_eq!(sgr.is_match(&replay), styled && !hidden);
                for streamed in [0, 1, content.len()] {
                    let mut live = Live { markdown: markdown.clone(), ..Default::default() };
                    let mut output = Vec::new();
                    for (index, (kind, delta)) in content.iter().enumerate().take(streamed) {
                        let event = object! {"type":"message_update",assistantMessageEvent:{
                        "type":format!("{kind}_delta"),contentIndex:index,delta:*delta}};
                        live.render(&event, true, hidden, &display, &mut output)
                            .unwrap();
                    }
                    let end = object! {"type":"message_end",message:message.clone()};
                    live.render(&end, true, hidden, &display, &mut output)
                        .unwrap();
                    assert_eq!(String::from_utf8(output).unwrap(), format!("{replay}\n"));
                }
            }
        }
    }
}

#[cfg(test)]
mod renderer_text_tests {
    use super::{StreamText, renderer_text};
    use crate::interactive::markdown::Markdown;

    #[test]
    fn streamed_markdown_normalizes_tabs_and_thai_lao_am() {
        let mut stream = StreamText {
            source: "OUT\tA ຳ".to_owned(),
            ..StreamText::default()
        };
        let mut output = Vec::new();
        stream
            .paint(&Markdown::default(), &mut output, false)
            .unwrap();
        let output = String::from_utf8(output).unwrap();
        assert!(output.contains("OUT   A ໍາ"), "{output:?}");
    }

    #[test]
    fn preserves_complete_terminal_sequences_and_strips_other_controls() {
        assert_eq!(
            renderer_text("\x1b[31mred\x1b[0m\x07"),
            "\x1b[31mred\x1b[0m"
        );
        let osc = "\x1b]8;;https://example.test/a\tb\x07LINK\x1b]8;;\x07";
        assert_eq!(renderer_text(osc), osc);
        let apc = "\x1b_payload\tdata\x1b\\APC";
        assert_eq!(renderer_text(apc), apc);
        // An incomplete ESC introducer is dropped like any other control.
        assert_eq!(renderer_text("a\x1b_rest"), "a_rest");
    }

    #[test]
    fn subagent_card_has_exact_box_geometry_and_persists_in_saved_replay() {
        let details = json::object! {
            kind: "subagent",
            handle: "alpha",
            role: "Code Auditor",
            depth: 1,
            elapsedMs: 2400,
            status: "completed",
            task: "Audit \x1b[31mred\x1b[0m output",
            messagesCount: 1,
            usage: { totalTokens: 1500 },
            toolCalls: [{ name: "read", summary: "src/main.rs", status: "ok" }],
        };
        let result_text = "[Subagent alpha (Code Auditor, depth 1/3, completed · 2.4s · 1500 tokens)]\n\x1b[31mMALICIOUS\x1b[0m \u{009B}31mC1\u{009B}0m clean line";
        for expanded in [false, true] {
            for w in [40usize, 56, 80, 120] {
                let card = super::render_subagent_card(&details, false, result_text, expanded, w);
                let expected_w = w.clamp(36, 108);
                assert!(!card.contains("[31m"), "CSI debris leaked at w={w}");
                assert!(!card.contains("31m"), "C1 CSI debris leaked at w={w}");
                if !expanded {
                    assert!(card.contains("MALICIOUS C1"), "collapsed card should show answer snippet, not [Subagent ...] header: {card:?}");
                    assert!(!card.contains("[Subagent "), "collapsed card must not repeat [Subagent ...] header: {card:?}");
                }
                for (i, line) in card.lines().enumerate() {
                    let vis = crate::width::visible_width(line);
                    assert_eq!(vis, expected_w, "line {i} width mismatch at w={w} exp={expanded}: {line:?}");
                }
            }
        }

        // Saved transcript replay renders the rounded Kimi card, not raw JSON.
        let tool_result_msg = json::object! {
            role: "toolResult",
            toolName: "subagent",
            toolCallId: "tc-1",
            isError: false,
            content: [{ "type": "text", text: result_text }],
            details: details,
        };
        let (_, replayed) = super::saved(
            &tool_result_msg,
            false,
            &super::Display::default(),
            &json::JsonValue::Null,
            &Markdown::default(),
            &super::Images::default(),
            true,
            None,
        )
        .expect("saved replay for subagent toolResult");
        assert!(replayed.contains('╭') && replayed.contains('╰'), "{replayed:?}");
        assert!(replayed.contains("alpha"), "{replayed:?}");
        assert!(!replayed.contains("[31m"), "{replayed:?}");
    }
}
