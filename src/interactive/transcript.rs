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
    let mut result = String::new();
    let mut start = 0;
    for span in styles().find_iter(text) {
        result.push_str(&printable(&text[start..span.start()]));
        result.push_str(span.as_str());
        start = span.end();
    }
    result.push_str(&printable(&text[start..]));
    result
}
pub(crate) fn styles() -> &'static regex_lite::Regex {
    static SGR: std::sync::LazyLock<regex_lite::Regex> =
        std::sync::LazyLock::new(|| regex_lite::Regex::new(r"\x1b\[[0-9;:]*m").unwrap());
    &SGR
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

fn tool_text(result: &Value) -> String {
    if let Some(text) = result["content"].as_str() {
        return printable(text);
    }
    result["content"]
        .members()
        .filter_map(|part| match part["type"].as_str() {
            Some("text") => part["text"].as_str().map(printable),
            Some("image") => Some("[image]".to_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn tool_result(result: &Value, error: bool, expanded: bool) -> String {
    let mut output = tool_text(result);
    if !expanded {
        let mut lines = output.split('\n');
        let preview = lines.by_ref().take(10).collect::<Vec<_>>();
        let remaining = lines.count();
        if remaining > 0 {
            output = format!("{}\n... ({remaining} more lines)", preview.join("\n"));
        }
    }
    if error {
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
    }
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
                        .unwrap_or_else(|| tool_header(&block["name"], &block["arguments"]));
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
                        tool_result(message, message["isError"] == true, display.expanded)
                    })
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
        let next = markdown.render(
            self.source.trim(),
            super::terminal_width(),
            if self.thinking {
                "assistant-thinking"
            } else {
                "assistant"
            },
            streaming,
        );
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
    stream: StreamText,
    seen: HashSet<usize>,
    last: Option<(usize, bool)>,
    partial: Option<(String, usize)>,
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
                self.markdown.add_margin(&format!(
                    "Error: Retry failed after {attempt} attempts: {detail}"
                ))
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
                writeln!(out, "{text}")?;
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
            "agent_start" => self.shown_error = None,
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
                        write!(out, "{}", self.markdown.add_margin(display.hidden_label()))?;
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
                    writeln!(out, "{text}")?;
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
                        self.markdown
                            .render(text, super::terminal_width(), "assistant", false)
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
                        writeln!(out, "{text}")?;
                    }
                }
                if let Some(status) = message_status(message) {
                    writeln!(out, "{}", self.markdown.add_margin(&status))?;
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
                        .unwrap_or_else(|| tool_result(result, event["isError"] == true, expanded));
                    [header, body]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n")
                }
                .replace('\t', "    ");
                if !text.is_empty() {
                    if is_end {
                        writeln!(out, "{text}")?;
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
                                write!(out, "{}", row.text(&text))?;
                            }
                            self.partial = Some((id.to_owned(), visible.len()));
                        }
                        #[cfg(not(any(unix, windows)))]
                        writeln!(out, "{text}")?;
                    }
                }
            }
            "tool_execution_start" if generic_tool => {
                writeln!(out, "{}", tool_header(&event["toolName"], &event["args"]))?
            }
            "tool_execution_update" if generic_tool => {
                let snapshot = tool_text(&event["partialResult"]);
                if let Some(line) = snapshot.lines().rev().find(|s| !s.is_empty()) {
                    let width = super::terminal_width().saturating_sub(1);
                    #[cfg(any(unix, windows))]
                    let line = crate::session_picker::clipped(&line.replace('\t', "    "), width);
                    #[cfg(not(any(unix, windows)))]
                    let line = crate::codemode::preview(line, width);
                    write!(out, "{line}")?;
                    self.partial = Some((id.to_owned(), 1));
                }
            }
            "tool_execution_end" if generic_tool => {
                let output = tool_result(&event["result"], event["isError"] == true, expanded);
                if !output.is_empty() {
                    writeln!(out, "{output}")?;
                }
            }
            _ => return super::render(event, out),
        }
        out.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::{Display, Live, saved};
    use json::{JsonValue, object};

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
                let replay = saved(&message, hidden, &display, &JsonValue::Null, &markdown)
                    .unwrap().1;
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
