//! Render assistant Markdown for a terminal without changing the stored message.
mod table;

use super::{Agent, printable};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use std::{collections::HashMap, env};
use unicode_width::UnicodeWidthStr;

#[derive(Clone)]
pub(crate) struct Markdown {
    output_pad: usize,
    transformer: Option<crate::extensions::MarkdownTransformer>,
    colors: HashMap<String, String>,
    styled: bool,
    hyperlinks: bool,
}

fn hyperlinks() -> bool {
    let present = |name| env::var_os(name).is_some_and(|s| !s.is_empty());
    let term = env::var("TERM").unwrap_or_default();
    if present("TMUX") || term.starts_with("tmux") || term.starts_with("screen") {
        return false;
    }
    matches!(
        env::var("TERM_PROGRAM")
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str(),
        "kitty"
            | "ghostty"
            | "wezterm"
            | "warpterminal"
            | "iterm.app"
            | "alacritty"
            | "vscode"
            | "zed"
    ) || term.contains("ghostty")
        || [
            "KITTY_WINDOW_ID",
            "GHOSTTY_RESOURCES_DIR",
            "WEZTERM_PANE",
            "WARP_SESSION_ID",
            "WARP_TERMINAL_SESSION_UUID",
            "ITERM_SESSION_ID",
            "WT_SESSION",
        ]
        .iter()
        .any(|n| present(n))
}

impl Markdown {
    fn palette(css: &str) -> Self {
        let mut colors = HashMap::new();
        for line in css.lines() {
            let Some((key, hex)) = line.strip_prefix("--").and_then(|l| l.split_once(": #")) else {
                continue;
            };
            let hex = hex.trim_end_matches(';');
            if hex.len() == 6
                && let Ok(rgb) = u32::from_str_radix(hex, 16)
            {
                let sequence = format!(
                    "\x1b[38;2;{};{};{}m",
                    rgb >> 16,
                    (rgb >> 8) & 255,
                    rgb & 255
                );
                if let Some(key) = key.strip_prefix("md") {
                    colors.insert(key.to_owned(), sequence.clone());
                }
                colors.insert(key.to_owned(), sequence);
            }
        }
        Self {
            output_pad: 1,
            transformer: None,
            colors,
            styled: env::var_os("NO_COLOR").is_none_or(|s| s.is_empty())
                && env::var("TERM").as_deref() != Ok("dumb"),
            hyperlinks: hyperlinks(),
        }
    }
    pub(crate) fn for_agent(agent: &Agent) -> Self {
        let selected = agent.extension_commands().active_theme();
        let palette = crate::export::theme_vars(
            selected.as_deref().or(agent.settings.theme.as_deref()),
            env::var("COLORFGBG").ok().as_deref(),
            &agent.settings.theme_files,
        );
        let mut theme = palette.map(|css| Self::palette(&css)).unwrap_or_default();
        theme.output_pad = agent.settings.output_pad;
        theme.transformer = agent.extension_commands().markdown_transformer();
        theme
    }
    pub(crate) fn scrollbar_styles(&self) -> crate::editor_viewport::ScrollbarStyles {
        if !self.styled {
            return crate::editor_viewport::ScrollbarStyles::default();
        }
        let foreground = |key: &str| self.colors.get(key).cloned().unwrap_or_default();
        let background = |key: &str| {
            self.colors
                .get(key)
                .map(|style| style.replacen("38;2;", "48;2;", 1))
                .unwrap_or_default()
        };
        crate::editor_viewport::ScrollbarStyles {
            track: foreground("scrollbarTrack"),
            thumb: foreground("scrollbarThumb"),
            indicator: format!("{}{}", foreground("text"), background("selectedBg")),
        }
    }
    fn style(&self, color: &str, attribute: &str) -> String {
        if !self.styled {
            return String::new();
        }
        format!(
            "{}{attribute}",
            self.colors.get(color).map_or("", String::as_str)
        )
    }
    pub(crate) fn render(&self, src: &str, width: usize, kind: &str, streaming: bool) -> String {
        let width = width.saturating_sub(2 * self.output_pad).max(1);
        let transformed = self
            .transformer
            .as_ref()
            .map(|h| h.transform(src, width, kind, streaming));
        let src = transformed.as_deref().unwrap_or(src);
        self.add_margin(&self.render_untransformed(src, width))
    }
    pub(crate) fn add_margin(&self, text: &str) -> String {
        if self.output_pad == 0 || text.is_empty() {
            return text.to_owned();
        }
        text.split('\n')
            .map(|line| {
                if line.is_empty() {
                    String::new()
                } else {
                    format!(" {line}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
    pub(crate) fn render_untransformed(&self, src: &str, width: usize) -> String {
        let safe = printable(src).replace('\t', "   ");
        let mut doc = Document::new(self, width);
        let options =
            Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_TABLES;
        for (event, range) in Parser::new_ext(&safe, options).into_offset_iter() {
            if matches!(event, Event::Start(Tag::Table(_))) {
                doc.flush();
                doc.begin();
                doc.table = Some(table::Table::new(&safe[range]));
                continue;
            }
            doc.event(event);
        }
        doc.flush();
        doc.lines.join("\n")
    }
}
impl Default for Markdown {
    fn default() -> Self {
        Self::palette(include_str!("../../assets/export/system-dark.css"))
    }
}

struct Document<'a> {
    theme: &'a Markdown,
    width: usize,
    lines: Vec<String>,
    line: String,
    styles: Vec<String>,
    lists: Vec<Option<u64>>,
    items: Vec<(String, usize, bool)>,
    quotes: usize,
    code: Option<String>,
    link: Option<(String, String, bool)>,
    space: bool,
    table: Option<table::Table>,
}
impl<'a> Document<'a> {
    fn new(theme: &'a Markdown, width: usize) -> Self {
        Self {
            theme,
            width: width.max(1),
            lines: vec![],
            line: String::new(),
            styles: vec![],
            lists: vec![],
            items: vec![],
            quotes: 0,
            code: None,
            link: None,
            space: false,
            table: None,
        }
    }
    fn push_style(&mut self, color: &str, attr: &str) {
        let start = self.theme.style(color, attr);
        self.line.push_str(&start);
        self.styles.push(start);
    }
    fn pop_style(&mut self) {
        if self.styles.pop().is_some_and(|s| !s.is_empty()) {
            self.line.push_str("\x1b[0m");
            for style in &self.styles {
                self.line.push_str(style);
            }
        }
    }
    fn span(&mut self, color: &str, attr: &str, text: &str) {
        self.push_style(color, attr);
        self.line.push_str(text);
        self.pop_style();
    }
    fn painted(&self, key: &str, text: &str) -> String {
        let style = self.theme.style(key, "");
        if style.is_empty() || text.is_empty() {
            text.to_owned()
        } else {
            format!("{style}{text}\x1b[0m")
        }
    }
    fn begin(&mut self) {
        if self.space && !self.lines.is_empty() && self.lines.last().is_some_and(|l| !l.is_empty())
        {
            self.lines.push(String::new());
        }
        self.space = false;
    }
    fn flush(&mut self) {
        if self.line.is_empty() {
            return;
        }
        self.begin();
        let quote = self.painted("QuoteBorder", "│ ").repeat(self.quotes);
        let indent = " ".repeat(self.items.len().saturating_sub(1) * 2);
        let (first, width) = self
            .items
            .last()
            .map(|(marker, width, used)| {
                (
                    if *used {
                        " ".repeat(*width)
                    } else {
                        marker.clone()
                    },
                    *width,
                )
            })
            .unwrap_or_default();
        let first = self.painted("ListBullet", &first);
        let continuation = " ".repeat(width);
        let available = self
            .width
            .saturating_sub(2 * self.quotes + indent.len() + width)
            .max(1);
        let mut line = std::mem::take(&mut self.line);
        if self.quotes > 0 && self.theme.styled {
            let quote_style = self.theme.style("Quote", "\x1b[3m");
            line = format!(
                "{quote_style}{}\x1b[0m",
                line.replace("\x1b[0m", &format!("\x1b[0m{quote_style}"))
            );
        }
        for (i, row) in crate::display_rows::display_rows(&line, available)
            .iter()
            .enumerate()
        {
            self.lines.push(format!(
                "{quote}{indent}{}{}",
                if i == 0 { &first } else { &continuation },
                row.text(&line)
            ));
        }
        if let Some(item) = self.items.last_mut() {
            item.2 = true;
        }
    }
    fn event(&mut self, event: Event<'_>) {
        if let Some(table) = self.table.as_mut() {
            match event {
                Event::Start(Tag::TableHead | Tag::TableRow) => {
                    table.rows.push(Vec::new());
                    return;
                }
                Event::End(TagEnd::TableCell) => {
                    table
                        .rows
                        .last_mut()
                        .unwrap()
                        .push(std::mem::take(&mut self.line));
                    return;
                }
                Event::End(TagEnd::Table) => {
                    let table = self.table.take().unwrap();
                    let indent = self.items.len().saturating_sub(1) * 2
                        + self.items.last().map_or(0, |item| item.1)
                        + self.quotes * 2;
                    self.line = table.render(self.width.saturating_sub(indent), self.theme.styled);
                    self.flush();
                    self.space = self.items.is_empty();
                    return;
                }
                _ => {}
            }
        }
        match event {
            Event::Start(tag) => match tag {
                Tag::Heading { level, .. } => {
                    self.flush();
                    self.begin();
                    self.push_style(
                        "Heading",
                        if level as u8 == 1 {
                            "\x1b[1m\x1b[4m"
                        } else {
                            "\x1b[1m"
                        },
                    );
                    if level as u8 >= 3 {
                        self.line.push_str(&"#".repeat(level as usize));
                        self.line.push(' ');
                    }
                }
                Tag::Paragraph => {
                    self.flush();
                    self.begin();
                }
                Tag::Emphasis => self.push_style("", "\x1b[3m"),
                Tag::Strong => self.push_style("", "\x1b[1m"),
                Tag::Strikethrough => self.push_style("", "\x1b[9m"),
                Tag::BlockQuote(_) => {
                    self.flush();
                    self.begin();
                    self.quotes += 1;
                }
                Tag::List(start) => {
                    self.flush();
                    self.begin();
                    self.lists.push(start);
                }
                Tag::Item => {
                    self.flush();
                    let marker = match self.lists.last_mut() {
                        Some(Some(n)) => {
                            let s = format!("{n}. ");
                            *n = n.saturating_add(1);
                            s
                        }
                        _ => "- ".into(),
                    };
                    self.items.push((marker.clone(), marker.len(), false));
                }
                Tag::CodeBlock(kind) => {
                    self.flush();
                    self.begin();
                    let lang = match kind {
                        CodeBlockKind::Fenced(lang) => printable(&lang),
                        _ => String::new(),
                    };
                    self.span("CodeBlockBorder", "", &format!("```{lang}"));
                    self.flush();
                    self.code = Some(String::new());
                }
                Tag::Link { dest_url, .. } => {
                    let url: String = dest_url.chars().filter(|c| !c.is_control()).collect();
                    let clickable = self.theme.hyperlinks && !url.is_empty();
                    if clickable {
                        self.line.push_str(&format!("\x1b]8;;{url}\x1b\\"));
                    }
                    self.link = Some((url, String::new(), clickable));
                    self.push_style("Link", "\x1b[4m");
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Heading(_) => {
                    self.pop_style();
                    self.flush();
                    self.space = true;
                }
                TagEnd::Paragraph => {
                    self.flush();
                    self.space = self.items.is_empty();
                }
                TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough => self.pop_style(),
                TagEnd::BlockQuote(_) => {
                    self.flush();
                    self.quotes = self.quotes.saturating_sub(1);
                    self.space = true;
                }
                TagEnd::Item => {
                    if self.items.last().is_some_and(|i| !i.2) && self.line.is_empty() {
                        self.line.push(' ');
                    }
                    self.flush();
                    self.items.pop();
                }
                TagEnd::List(_) => {
                    self.flush();
                    self.lists.pop();
                    self.space = self.items.is_empty();
                }
                TagEnd::CodeBlock => {
                    if let Some(code) = self.code.take() {
                        for l in code.strip_suffix('\n').unwrap_or(&code).split('\n') {
                            self.line.push_str("  ");
                            self.span("CodeBlock", "", l);
                            self.flush();
                        }
                    }
                    self.span("CodeBlockBorder", "", "```");
                    self.flush();
                    self.space = self.items.is_empty();
                }
                TagEnd::Link => {
                    self.pop_style();
                    if let Some((url, label, clickable)) = self.link.take() {
                        if clickable {
                            self.line.push_str("\x1b]8;;\x1b\\");
                        } else if label != url
                            && Some(label.as_str()) != url.strip_prefix("mailto:")
                        {
                            self.span("LinkUrl", "", &format!(" ({url})"));
                        }
                    }
                }
                _ => {}
            },
            Event::Text(text) | Event::InlineHtml(text) | Event::Html(text) => {
                if let Some(code) = &mut self.code {
                    code.push_str(&text);
                } else {
                    if let Some((_, label, _)) = &mut self.link {
                        label.push_str(&text);
                    }
                    self.line.push_str(&printable(&text));
                }
            }
            Event::Code(text) => {
                if let Some((_, label, _)) = &mut self.link {
                    label.push_str(&text);
                }
                self.span("Code", "", &printable(&text));
            }
            Event::SoftBreak | Event::HardBreak => self.line.push('\n'),
            Event::Rule => {
                self.flush();
                self.begin();
                self.span("Hr", "", &"─".repeat(self.width.min(80)));
                self.flush();
                self.space = true;
            }
            Event::TaskListMarker(checked) => {
                if let Some((marker, width, _)) = self.items.last_mut() {
                    marker.push_str(if checked { "[x] " } else { "[ ] " });
                    *width = UnicodeWidthStr::width(marker.as_str());
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_columns_fit_terminal_cells_and_fall_back_at_tiny_widths() {
        let markdown = Markdown {
            styled: false,
            hyperlinks: false,
            ..Default::default()
        };
        let source = "| Word | N |\n| --- | --- |\n| a long row | 界 |";
        let table = markdown.render_untransformed(source, 18);
        assert!(table.starts_with('┌'));
        assert!(table.ends_with('┘'));
        assert!(table.contains("long"));
        assert!(table.contains('界'));
        assert!(table.lines().all(|line| line.width() == 18), "{table}");
        let narrow = markdown.render_untransformed(source, 7);
        assert!(!narrow.contains('┌'));
        assert_eq!(
            narrow.lines().collect::<Vec<_>>(),
            ["| Word", "| N |", "| --- |", "--- |", "| a", "long", "row |", "界 |"]
        );
    }
}
