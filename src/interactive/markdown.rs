//! Render assistant Markdown for a terminal without changing the stored message.
mod latex;
mod table;

use super::{Agent, printable};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use std::{collections::HashMap, env, ops::Range, sync::Arc};
use unicode_width::UnicodeWidthStr;

#[derive(Clone)]
pub(crate) struct Markdown {
    output_pad: usize,
    transformer: Option<crate::extensions::MarkdownTransformer>,
    colors: Arc<HashMap<String, String>>,
    styled: bool,
    hyperlinks: bool,
    /// Keep the source marker of ordered and unordered list items instead of
    /// renumbering them. Pi exposes this as `preserveOrderedListMarkers`.
    preserve_ordered_list_markers: bool,
    /// Keep the backslash that escapes a punctuation character instead of
    /// rendering only the escaped character. Pi exposes this as
    /// `preserveBackslashEscapes`.
    preserve_backslash_escapes: bool,
    /// Show `**`, `__`, `~~` and `![...](...)` as typed: what a person sent is
    /// not rewritten, so `__init__` and `a**2` stay whole.
    literal_delimiters: bool,
    /// Render `$...$`, `$$...$$`, `\\(...\\)` and `\\[...\\]` as math.
    render_latex: bool,
    /// Base text style used for content that Pi renders with a default style,
    /// such as collapsed reasoning traces.
    default_style: Option<DefaultStyle>,
    /// Pi's generated system theme paints its `dim` token with the terminal's
    /// default foreground plus SGR faint, unlike file themes which use the
    /// token's own color.
    faint_dim: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct DefaultStyle {
    pub(crate) color: Option<String>,
    pub(crate) italic: bool,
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

/// Move everything that is green (success, added lines, code, numbers) to the palette's blue, and the
/// green panel behind a successful tool to the neutral panel. Red keeps meaning errors, and blue
/// against red stays distinct for red-green color blindness, which green against red does not.
fn color_blind_palette(css: &str) -> String {
    let value_of = |name: &str| css.lines().find_map(|l| l.strip_prefix(&format!("--{name}:")).map(|v| v.trim().trim_end_matches(';').trim().to_owned()));
    let (Some(blue), Some(neutral)) = (value_of("mdLink"), value_of("toolPendingBg")) else {
        return css.to_owned();
    };
    css.lines()
        .map(|line| {
            let key = line.strip_prefix("--").and_then(|l| l.split_once(':')).map(|(k, _)| k);
            match key {
                Some("success" | "toolDiffAdded" | "mdCodeBlock" | "bashMode" | "syntaxNumber") => format!("--{}: {blue};", key.unwrap()),
                Some("toolSuccessBg") => format!("--toolSuccessBg: {neutral};"),
                _ => line.to_owned(),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl Markdown {
    #[cfg(test)]
    pub(crate) fn with_styles(styled: bool) -> Self {
        Self { styled, ..Self::default() }
    }

    fn palette(css: &str) -> Self {
        let mut colors = HashMap::new();
        // Which side of its surfaces a theme writes on, told by the selected row's.
        let dark = css
            .lines()
            .find_map(|line| line.strip_prefix("--selectedBg:")?.trim().get(1..7))
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .is_none_or(|rgb| {
                let [_, r, g, b] = rgb.to_be_bytes();
                crate::canvas::is_dark([r, g, b])
            });
        for line in css.lines() {
            let Some((key, value)) = line
                .strip_prefix("--")
                .and_then(|line| line.split_once(':'))
            else {
                continue;
            };
            let value = value.trim().trim_end_matches(';').trim();
            let sequence = if value.is_empty() {
                if crate::system_theme::is_background_token(key) {
                    "\x1b[49m".to_owned()
                } else {
                    "\x1b[39m".to_owned()
                }
            } else if let Ok(index @ 0..=15) = value.parse::<u8>() {
                // An ANSI palette index, rendered in the terminal's own colours.
                if crate::system_theme::is_background_token(key) {
                    if index < 8 { format!("\x1b[4{index}m") } else { format!("\x1b[10{}m", index - 8) }
                } else if index < 8 {
                    format!("\x1b[3{index}m")
                } else {
                    format!("\x1b[9{}m", index - 8)
                }
            } else if let Some(hex) = value.strip_prefix('#')
                && hex.len() == 6
                && let Ok(rgb) = u32::from_str_radix(hex, 16)
            {
                let [_, r, g, b] = rgb.to_be_bytes();
                crate::canvas::theme_color([r, g, b], dark != crate::system_theme::is_background_token(key))
            } else {
                continue;
            };
            if let Some(key) = key.strip_prefix("md") {
                colors.insert(key.to_owned(), sequence.clone());
            }
            colors.insert(key.to_owned(), sequence);
        }
        Self {
            output_pad: 1,
            transformer: None,
            colors: Arc::new(colors),
            styled: env::var_os("NO_COLOR").is_none_or(|s| s.is_empty())
                && env::var("TERM").as_deref() != Ok("dumb"),
            hyperlinks: hyperlinks(),
            preserve_ordered_list_markers: false,
            preserve_backslash_escapes: false,
            literal_delimiters: false,
            render_latex: true,
            default_style: None,
            faint_dim: false,
        }
    }
    pub(crate) fn is_styled(&self) -> bool {
        self.styled
    }

    pub(crate) fn token_fg(&self, key: &str) -> String {
        if !self.styled {
            return String::new();
        }
        self.colors.get(key).cloned().unwrap_or_default()
    }

    pub(crate) fn token_bg(&self, key: &str) -> String {
        if !self.styled {
            return String::new();
        }
        self.colors
            .get(key)
            .map(|style| style.replacen("38;", "48;", 1))
            .unwrap_or_default()
    }

    /// The configured (default: obsidian) theme, for screens shown before an agent exists, such as the
    /// trust prompt. It also makes the canvas colors available to the shared painting helpers.
    pub(crate) fn startup(theme: Option<&str>) -> Self {
        let colorfgbg = env::var("COLORFGBG").ok();
        let setting = crate::canvas::effective_theme_name(theme, true);
        let palette = crate::export::terminal_theme_vars(setting, colorfgbg.as_deref(), &Default::default());
        let mut markdown = palette.map(|css| Self::palette(&css)).unwrap_or_default();
        if std::io::IsTerminal::is_terminal(&std::io::stdout()) {
            markdown.styled = env::var("TERM").as_deref() != Ok("dumb");
        }
        let (resolved_name, _) = crate::export::resolve_theme(setting, colorfgbg.as_deref());
        crate::canvas::sync_from_markdown(resolved_name, true, &markdown);
        markdown
    }

    pub(crate) fn for_agent(agent: &Agent) -> Self {
        let selected = agent.settings.theme_preview.clone().or_else(|| agent.extension_commands().active_theme());
        let explicit = selected.as_deref().or(agent.settings.theme.as_deref());
        let setting = crate::canvas::effective_theme_name(
            explicit,
            agent.settings.fullscreen && agent.settings.default_obsidian,
        );
        let colorfgbg = env::var("COLORFGBG").ok();
        let palette = crate::export::terminal_theme_vars(
            setting,
            colorfgbg.as_deref(),
            &agent.settings.theme_files,
        );
        let palette = palette.map(|css| if agent.settings.color_blind { std::borrow::Cow::Owned(color_blind_palette(&css)) } else { css });
        let mut theme = palette.map(|css| Self::palette(&css)).unwrap_or_default();
        // Pi's interactive theme selects a terminal palette independently of
        // the NO_COLOR setting inherited by a child shell.
        if std::io::IsTerminal::is_terminal(&std::io::stdout()) {
            theme.styled = env::var("TERM").as_deref() != Ok("dumb");
        }
        theme.output_pad = agent.settings.output_pad;
        theme.transformer = agent.extension_commands().markdown_transformer();
        let (resolved_name, _) = crate::export::resolve_theme(setting, colorfgbg.as_deref());
        theme.faint_dim = matches!(resolved_name, None | Some("system"))
            && !crate::terminal_palette::has_background();
        crate::canvas::sync_from_markdown(resolved_name, agent.settings.fullscreen, &theme);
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
                .map(|style| style.replacen("38;", "48;", 1))
                .unwrap_or_default()
        };
        crate::editor_viewport::ScrollbarStyles {
            track: foreground("scrollbarTrack"),
            thumb: foreground("scrollbarThumb"),
            indicator: format!("{}{}", foreground("text"), background("selectedBg")),
        }
    }
    pub(crate) fn search_styles(&self) -> crate::editor_viewport::SearchStyles {
        if !self.styled {
            return crate::editor_viewport::SearchStyles::default();
        }
        let foreground = |key: &str| {
            self.colors
                .get(key)
                .or_else(|| self.colors.get("text"))
                .cloned()
                .unwrap_or_default()
        };
        let background = |key: &str| {
            self.colors
                .get(key)
                .or_else(|| self.colors.get("selectedBg"))
                .map(|style| style.replacen("38;", "48;", 1))
                .unwrap_or_default()
        };
        let fg = foreground("searchMatchText");
        let bg = background("searchMatchBg");
        crate::editor_viewport::SearchStyles {
            match_prefix: format!("\x1b[4m{bg}{fg}"),
            match_suffix: "\x1b[39m\x1b[49m\x1b[24m".to_owned(),
            current_prefix: format!("\x1b[1m\x1b[7m{bg}{fg}"),
            current_suffix: "\x1b[39m\x1b[49m\x1b[27m\x1b[22m".to_owned(),
            button_prefix: String::new(),
            button_suffix: String::new(),
            button_hover_prefix: "\x1b[4m".to_owned(),
            button_hover_suffix: "\x1b[24m".to_owned(),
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
    /// Paint plain text with one theme foreground color. Unlike Markdown
    /// spans this resets only the foreground (`SGR 39`), matching Pi's
    /// `theme.fg`, so it can wrap nested status/ANSI content safely.
    pub(crate) fn paint(&self, color: &str, text: &str) -> String {
        if !self.styled || text.is_empty() {
            return text.to_owned();
        }
        if self.faint_dim {
            match color {
                "dim" => return format!("\x1b[39m\x1b[2m{text}\x1b[22;39m"),
                // The generated system theme keeps the terminal palette for
                // signal colors (red/yellow) instead of RGB approximations.
                "error" => return format!("\x1b[38;5;1m{text}\x1b[39m"),
                "warning" => return format!("\x1b[38;5;3m{text}\x1b[39m"),
                _ => {}
            }
        }
        format!("{}{text}\x1b[39m", self.style(color, ""))
    }
    /// `/goal`'s injected instructions are for the model; the transcript shows one
    /// `◆ Goal: <objective>` line, wrapped under the objective for up to 3 rows.
    fn goal_line(&self, objective: &str, width: usize) -> String {
        let pad = " ".repeat(self.output_pad);
        let lead = "◆ Goal: ";
        let room = width.saturating_sub(2 * self.output_pad + lead.chars().count()).max(8);
        let mut rows: Vec<String> = Vec::new();
        for word in objective.split_whitespace() {
            match rows.last_mut() {
                Some(row) if crate::width::visible_width(row) + 1 + crate::width::visible_width(word) <= room => {
                    row.push(' ');
                    row.push_str(word);
                }
                _ => rows.push(word.to_owned()),
            }
        }
        if rows.len() > 3 {
            let rest = rows[2..].join(" ");
            rows.truncate(2);
            rows.push(crate::session_picker::clipped_ellipsis(&rest, room));
        }
        let hang = " ".repeat(lead.chars().count());
        rows.iter()
            .enumerate()
            .map(|(i, row)| {
                let row = crate::session_picker::clipped_ellipsis(row, room);
                if i == 0 {
                    format!("{pad}{}{}{row}", self.paint("accent", "◆"), self.paint("muted", " Goal: "))
                } else {
                    format!("{pad}{hang}{row}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n"
    }

    pub(crate) fn bold(&self, text: &str) -> String {
        if self.styled && !text.is_empty() {
            format!("\x1b[1m{text}\x1b[22m")
        } else {
            text.to_owned()
        }
    }
    pub(crate) fn render(&self, src: &str, width: usize, kind: &str, streaming: bool) -> String {
        let full_width = width;
        let width = width.saturating_sub(2 * self.output_pad).max(1);
        let src = &*crate::unicode::displayable(src, streaming);
        let transformed = self
            .transformer
            .as_ref()
            .map(|h| h.transform(src, width, kind, streaming));
        let src = transformed.as_deref().unwrap_or(src);
        if kind == "user"
            && let Some(objective) = crate::tasks_loop::goal_objective(src)
        {
            return self.goal_line(objective, full_width);
        }
        if kind == "user"
            && let Some(label) = crate::tasks_loop::mode_label(src)
        {
            return format!("{}{}\n", " ".repeat(self.output_pad), self.bold(&label));
        }
        let plan = (kind == "user").then(|| crate::builtin_files::typed_plan(src)).flatten();
        let src = plan.as_deref().unwrap_or(src);
        let mut role_theme;
        let theme = match kind {
            "user" | "assistant-thinking" => {
                role_theme = self.clone();
                let user = kind == "user";
                role_theme.preserve_ordered_list_markers = user;
                role_theme.preserve_backslash_escapes = user;
                role_theme.literal_delimiters = user;
                // `$(cmd) … $x` in a command the person typed is not a formula.
                role_theme.render_latex = self.render_latex && !user;
                let color = if user { "userMessageText" } else { "thinkingText" };
                role_theme.default_style = Some(DefaultStyle {
                    color: self.colors.get(color).cloned(),
                    italic: !user,
                });
                &role_theme
            }
            _ => self,
        };
        if kind == "user" {
            let bg = self.token_bg("userMessageBg");
            let use_band = self.styled && !bg.is_empty() && bg != "\x1b[49m";
            let inner_w = if use_band {
                let margin_w = self.output_pad.max(1);
                let band_w = full_width.saturating_sub(margin_w * 2).max(1);
                band_w.saturating_sub(4).max(1)
            } else {
                width.saturating_sub(2).max(1)
            };
            let rendered = theme.render_untransformed(src, inner_w);
            return self.format_user_block(&rendered, full_width);
        }
        self.add_margin(&theme.render_untransformed(src, width))
    }

    /// Render user turns with a distinct `❯ ` prompt chevron and full-width
    /// theme `userMessageBg` tint so user prompts stand out clearly from
    /// assistant output both in the terminal and when copy-pasted.
    fn format_user_block(&self, rendered: &str, full_width: usize) -> String {
        if rendered.is_empty() {
            return String::new();
        }
        let margin = " ".repeat(self.output_pad);
        let bg = self.token_bg("userMessageBg");
        let accent = self.token_fg("accent");
        let user_fg = self.token_fg("userMessageText");
        let use_band = self.styled && !bg.is_empty() && bg != "\x1b[49m";
        // Leave 1 column of margin on both the left and right edges so the user
        // pill never touches the terminal bezel or triggers scrollbar wrapping.
        let margin_w = self.output_pad.max(1);
        let side_margin = " ".repeat(margin_w);
        let band_w = full_width.saturating_sub(margin_w * 2).max(1);

        // A blank row separates each prompt from what came before, like Pi's
        // vertically padded user message.
        let block = rendered
            .split('\n')
            .enumerate()
            .map(|(idx, line)| {
                let inner_prefix = if idx == 0 {
                    if self.styled && !accent.is_empty() {
                        format!(" {accent}\x1b[1m❯\x1b[22m\x1b[39m {user_fg}")
                    } else {
                        " ❯ ".to_owned()
                    }
                } else if self.styled && !user_fg.is_empty() {
                    format!("   {user_fg}")
                } else {
                    "   ".to_owned()
                };
                if use_band {
                    let preserved = line
                        .replace("\x1b[0m", &format!("\x1b[0m{bg}{user_fg}"))
                        .replace("\x1b[m", &format!("\x1b[0m{bg}{user_fg}"))
                        .replace("\x1b[49m", &bg);
                    let body = format!("{inner_prefix}{preserved}");
                    let vis = crate::width::visible_width(&body);
                    let pad = " ".repeat(band_w.saturating_sub(vis));
                    format!("{side_margin}{bg}{body}{pad}\x1b[39m\x1b[49m")
                } else {
                    let prefix = if idx == 0 {
                        if self.styled && !accent.is_empty() {
                            format!("{accent}\x1b[1m❯\x1b[22m\x1b[39m {user_fg}")
                        } else {
                            "❯ ".to_owned()
                        }
                    } else if self.styled && !user_fg.is_empty() {
                        format!("  {user_fg}")
                    } else {
                        "  ".to_owned()
                    };
                    format!("{margin}{prefix}{line}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        format!("\n{block}")
    }
    pub(crate) fn add_margin(&self, text: &str) -> String {
        if self.output_pad == 0 || text.is_empty() {
            return text.to_owned();
        }
        let margin = " ".repeat(self.output_pad);
        text.split('\n')
            .map(|line| {
                if line.is_empty() {
                    String::new()
                } else {
                    format!("{margin}{line}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
    pub(crate) fn render_untransformed(&self, src: &str, width: usize) -> String {
        let safe = trim_partial_closing_fence(&printable(src).replace('\t', "   "));
        let (safe, math) = extract_math(&safe);
        let safe = if self.preserve_backslash_escapes {
            protect_backslash_escapes(&safe)
        } else {
            safe
        };
        let safe = protect_single_tildes(&safe);
        let safe = autolink_bare_urls(&safe);
        // Math is put in before anything is measured, so wrapping, table layout
        // and line prefixes all see the text that will be drawn.
        let math: Vec<(String, String)> = math
            .into_iter()
            .map(|span| {
                let rendered = if self.render_latex
                    && !span.pending
                    && let Some(rendered) = latex::render(&span.text, span.display)
                {
                    rendered
                } else if span.trim_raw {
                    span.raw.trim().to_owned()
                } else {
                    span.raw
                };
                (span.placeholder, rendered)
            })
            .collect();
        let mut doc = Document::new(self, width, &safe, &math);
        let options =
            Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_TABLES;
        for (event, range) in Parser::new_ext(&safe, options).into_offset_iter() {
            if matches!(event, Event::Start(Tag::Table(_))) {
                doc.flush();
                doc.begin();
                doc.table = Some(table::Table::new(&substitute_math(&safe[range], &math)));
                continue;
            }
            doc.event(event, range);
        }
        doc.flush();
        // Anything left is outside the text events, such as math in a link target.
        let mut output = substitute_math(&doc.lines.join("\n"), &math);
        if self.preserve_backslash_escapes {
            output = restore_backslash_escapes(&output);
        }
        restore_single_tildes(&output)
    }
}

struct MathSpan {
    placeholder: String,
    raw: String,
    text: String,
    display: bool,
    pending: bool,
    trim_raw: bool,
}

fn placeholder(index: usize) -> String {
    format!("\u{e100}{index}\u{e101}")
}

fn substitute_math(text: &str, math: &[(String, String)]) -> String {
    // One pass: replacing each span over the whole text is quadratic in a
    // reply with many formulas, on every streamed repaint.
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('\u{e100}') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let body = &rest['\u{e100}'.len_utf8()..];
        let digits = body.len() - body.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let found = body[digits..].strip_prefix('\u{e101}').and_then(|after| {
            let (placeholder, rendered) = math.get(body[..digits].parse::<usize>().ok()?)?;
            rest.starts_with(placeholder.as_str()).then_some((rendered, after))
        });
        match found {
            Some((rendered, after)) => {
                out.push_str(rendered);
                rest = after;
            }
            None => {
                out.push('\u{e100}');
                rest = body;
            }
        }
    }
    out.push_str(rest);
    out
}

fn is_escaped(source: &str, index: usize) -> bool {
    let mut backslashes = 0;
    let bytes = source.as_bytes();
    let mut cursor = index;
    while cursor > 0 && bytes[cursor - 1] == b'\\' {
        backslashes += 1;
        cursor -= 1;
    }
    backslashes % 2 == 1
}

fn find_unescaped(source: &str, needle: &str, from: usize) -> Option<usize> {
    let mut index = source[from..].find(needle).map(|i| from + i)?;
    while is_escaped(source, index) {
        index = source[index + needle.len()..].find(needle)? + index + needle.len();
    }
    Some(index)
}

fn looks_like_pending_math(source: &str) -> bool {
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
            return true;
        }
        if "_^=+*/<>()[]|±≤≥≠≈∈→⇒∞∫∑√-".contains(c) {
            return true;
        }
    }
    false
}

fn environment_like(source: &str) -> bool {
    let mut chars = source.chars().peekable();
    match chars.peek() {
        Some(c) if c.is_ascii_uppercase() || *c == '_' => {}
        _ => return false,
    }
    while let Some(c) = chars.peek() {
        if c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_' {
            chars.next();
        } else {
            break;
        }
    }
    match chars.next() {
        None => true,
        Some(c) if !c.is_ascii_alphanumeric() && !c.is_whitespace() => chars.next().is_none(),
        _ => false,
    }
}

fn valid_dollar(content: &str, after: &str) -> bool {
    if content.is_empty()
        || content.ends_with(char::is_whitespace)
        || content.contains('`')
        || after.starts_with(|c: char| c.is_ascii_digit())
        || (environment_like(content)
            && after.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_'))
    {
        return false;
    }
    true
}

/// Extract the formulas from one line, which starts at byte `base` of the
/// source that `literal` indexes.
fn inline_math(
    line: &str,
    base: usize,
    literal: &[Range<usize>],
    spans: &mut Vec<MathSpan>,
) -> String {
    let mut out = String::with_capacity(line.len());
    // A formula cannot reach across a table's cell border: `|$2|$3|` holds two prices.
    let row = line.trim_start().starts_with('|');
    let mut i = 0;
    while i < line.len() {
        if line[i..].starts_with('`') {
            let run = line[i..].chars().take_while(|c| *c == '`').count();
            let marker = "`".repeat(run);
            let end = line[i + run..]
                .find(&marker)
                .map_or(line.len(), |j| i + run + j + run);
            out.push_str(&line[i..end]);
            i = end;
            continue;
        }
        let rest = &line[i..];
        let opening = if rest.starts_with("$$") {
            Some(("$$", "$$"))
        } else if rest.starts_with("\\(") {
            Some(("\\(", "\\)"))
        } else if rest.starts_with("\\[") {
            Some(("\\[", "\\]"))
        } else if rest.starts_with('$')
            && !rest[1..].starts_with(char::is_whitespace)
        {
            Some(("$", "$"))
        } else {
            None
        };
        if let Some((open, close)) = opening
            && !is_escaped(line, i)
            && !within(literal, base + i)
        {
            let content_start = i + open.len();
            let mut closer = find_unescaped(line, close, content_start);
            // One that closes only inside code or a URL is not still being written.
            let unfinished = closer.is_none();
            while let Some(at) = closer
                // A URL also ends on the delimiter that follows it (`\)`, or `$` after a TeX
                // command), so only one that goes on past the delimiter holds it.
                && (runs_past(literal, base + at, close.len())
                    || close == "$" && within(literal, base + at) && !line[content_start..at].contains('\\'))
            {
                closer = find_unescaped(line, close, at + close.len());
            }
            if let Some(close_start) = closer {
                let content = &line[content_start..close_start];
                let after = &line[close_start + close.len()..];
                if !content.is_empty()
                    && !content.contains('\n')
                    && !(row && content.contains('|'))
                    && (open != "$" || valid_dollar(content, after))
                {
                    let index = spans.len();
                    spans.push(MathSpan {
                        placeholder: placeholder(index),
                        raw: line[i..close_start + close.len()].to_owned(),
                        text: content.to_owned(),
                        display: false,
                        pending: false,
                        trim_raw: false,
                    });
                    out.push_str(&placeholder(index));
                    i = close_start + close.len();
                    continue;
                }
            } else if unfinished
                && (open.starts_with('\\')
                    || !(row && line[content_start..].contains('|')) && looks_like_pending_math(&line[content_start..]))
            {
                let index = spans.len();
                spans.push(MathSpan {
                    placeholder: placeholder(index),
                    raw: line[i..].to_owned(),
                    text: line[content_start..].to_owned(),
                    display: false,
                    pending: true,
                    trim_raw: false,
                });
                out.push_str(&placeholder(index));
                return out;
            }
        }
        let c = rest.chars().next().unwrap();
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// Byte ranges of code blocks and code spans, as the parser that draws them
/// sees them, so nothing rewrites what a reader may copy.
fn code_ranges(source: &str) -> Vec<Range<usize>> {
    Parser::new_ext(source, Options::ENABLE_TABLES)
        .into_offset_iter()
        .filter_map(|(event, range)| {
            matches!(
                event,
                Event::Start(Tag::CodeBlock(_)) | Event::Code(_)
            )
            .then_some(range)
        })
        .collect()
}

/// Whether `index` falls in one of `ranges`, which are in order and apart.
fn within(ranges: &[Range<usize>], index: usize) -> bool {
    let after = ranges.partition_point(|range| range.start <= index);
    after > 0 && index < ranges[after - 1].end
}

/// Whether the range holding `index` goes on after the `length` bytes from there.
fn runs_past(ranges: &[Range<usize>], index: usize, length: usize) -> bool {
    let after = ranges.partition_point(|range| range.start <= index);
    after > 0 && index + length < ranges[after - 1].end
}

/// The length of the bare URL at the start of `tail`, without the punctuation
/// that ends its sentence. A closing bracket stays when the URL opened it.
fn url_length(tail: &str) -> usize {
    // Chinese and Japanese text carries on after a URL with no space, so its sentence punctuation
    // ends one too, as does a full-width bracket the URL did not open.
    let mut open = 0usize;
    let end = tail
        .char_indices()
        .find(|&(_, c)| {
            if c == '\u{ff08}' {
                open += 1;
            } else if c == '\u{ff09}' {
                if open == 0 {
                    return true;
                }
                open -= 1;
            }
            c.is_whitespace()
                || matches!(c, '<' | '>' | '"' | '\'' | '`' | '\u{3002}' | '\u{3001}' | '\u{ff0c}' | '\u{ff1b}' | '\u{ff1a}' | '\u{ff01}' | '\u{ff1f}')
        })
        .map_or(tail.len(), |(j, _)| j);
    let mut url = &tail[..end];
    // How many more brackets of each kind close than open.
    let mut unopened = [0isize; 3];
    for c in url.chars() {
        match c {
            '(' => unopened[0] -= 1,
            ')' => unopened[0] += 1,
            '[' => unopened[1] -= 1,
            ']' => unopened[1] += 1,
            '{' => unopened[2] -= 1,
            '}' => unopened[2] += 1,
            _ => {}
        }
    }
    while let Some(last) = url.chars().next_back() {
        let bracket = match last {
            ')' => Some(0),
            ']' => Some(1),
            '}' => Some(2),
            '.' | ',' | ';' | ':' | '!' | '?' => None,
            _ => break,
        };
        if let Some(kind) = bracket {
            if unopened[kind] <= 0 {
                break;
            }
            unopened[kind] -= 1;
        }
        url = &url[..url.len() - 1];
    }
    url.len()
}

fn starts_url(text: &str, index: usize) -> bool {
    let tail = &text[index..];
    (tail.starts_with("http://") || tail.starts_with("https://"))
        && (index == 0 || !text.as_bytes()[index - 1].is_ascii_alphanumeric())
}

/// Code and URLs: the text in which `$` and `\(` are not math.
fn literal_ranges(source: &str) -> Vec<Range<usize>> {
    let mut ranges = code_ranges(source);
    // A URL inside the one before adds nothing, and measuring each would take quadratic time.
    let mut end = 0;
    for (index, _) in source.match_indices("http") {
        if index >= end && starts_url(source, index) {
            end = index + url_length(&source[index..]);
            ranges.push(index..end);
        }
    }
    ranges.sort_by_key(|range| range.start);
    ranges.dedup_by(|next, kept| {
        let overlaps = next.start < kept.end;
        if overlaps {
            kept.end = kept.end.max(next.end);
        }
        overlaps
    });
    ranges
}

const ESCAPE_SENTINEL: char = '\u{e200}';
const TILDE_SENTINEL: char = '\u{e201}';

fn protect_backslash_escapes(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let code = code_ranges(source);
    let mut chars = source.chars().peekable();
    let mut index = 0;
    while let Some(c) = chars.next() {
        let at = index;
        index += c.len_utf8();
        if c == '\\'
            && !within(&code, at)
            && chars
                .peek()
                .is_some_and(|next| next.is_ascii_punctuation())
        {
            out.push(ESCAPE_SENTINEL);
        }
        out.push(c);
    }
    out
}

fn restore_backslash_escapes(source: &str) -> String {
    source.replace(ESCAPE_SENTINEL, "\\")
}

/// `text` without the `**` around bold words. The stars of code, such as `a ** b` or `2**3`, stay.
pub(super) fn without_bold(text: &str) -> String {
    let mut stars: Vec<usize> = Parser::new(text)
        .into_offset_iter()
        .filter(|(event, range)| matches!(event, Event::Start(Tag::Strong)) && text[range.clone()].starts_with("**"))
        .filter(|(_, range)| !text[..range.start].ends_with(char::is_alphanumeric))
        .flat_map(|(_, range)| [range.start, range.end - 2])
        .collect();
    stars.sort_unstable();
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for at in stars {
        out.push_str(&text[from..at]);
        from = at + 2;
    }
    out + &text[from..]
}

fn protect_single_tildes(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '~' {
            out.push(c);
        } else if chars.peek() == Some(&'~') {
            out.push(c);
            while chars.next_if_eq(&'~').is_some() {
                out.push('~');
            }
        } else {
            out.push(TILDE_SENTINEL);
        }
    }
    out
}

fn restore_single_tildes(source: &str) -> String {
    source.replace(TILDE_SENTINEL, "~")
}

fn extract_math(source: &str) -> (String, Vec<MathSpan>) {
    let mut out = String::with_capacity(source.len());
    let mut spans = Vec::new();
    let literal = if source.contains(['$', '\\']) {
        literal_ranges(source)
    } else {
        Vec::new()
    };
    let mut i = 0;
    while i < source.len() {
        let line_end = source[i..]
            .find('\n')
            .map_or(source.len(), |j| i + j);
        let line = &source[i..line_end];
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        if indent <= 3
            && (trimmed.starts_with("$$") || trimmed.starts_with("\\["))
            && !is_escaped(source, i + indent)
            && !within(&literal, i + indent)
        {
            let close = if trimmed.starts_with("$$") { "$$" } else { "\\]" };
            let content_start = i + indent + 2;
            if let Some(close_start) = find_unescaped(source, close, content_start) {
                let content = &source[content_start..close_start];
                if !content.trim().is_empty() {
                    let close_end = close_start + close.len();
                    let close_line_end = source[close_end..]
                        .find('\n')
                        .map_or(source.len(), |j| close_end + j);
                    let index = spans.len();
                    spans.push(MathSpan {
                        placeholder: placeholder(index),
                        raw: source[i..close_end].to_owned(),
                        text: content.trim().to_owned(),
                        display: true,
                        pending: false,
                        trim_raw: true,
                    });
                    out.push_str(&placeholder(index));
                    // Text after the closing delimiter is ordinary line content.
                    out.push_str(&inline_math(
                        &source[close_end..close_line_end],
                        close_end,
                        &literal,
                        &mut spans,
                    ));
                    i = close_line_end;
                } else {
                    out.push_str(line);
                }
            } else {
                let content = &source[content_start..];
                if close == "\\]" || looks_like_pending_math(content) {
                    let index = spans.len();
                    spans.push(MathSpan {
                        placeholder: placeholder(index),
                        raw: source[i..].to_owned(),
                        text: content.to_owned(),
                        display: true,
                        pending: true,
                        trim_raw: true,
                    });
                    out.push_str(&placeholder(index));
                    i = source.len();
                } else {
                    out.push_str(line);
                }
            }
        } else {
            out.push_str(&inline_math(line, i, &literal, &mut spans));
        }
        if i <= line_end {
            i = line_end;
        }
        if i < source.len() && source[i..].starts_with('\n') {
            out.push('\n');
            i += 1;
        }
    }
    (out, spans)
}

fn trim_partial_closing_fence(src: &str) -> String {
    let Some((head, last)) = src.rsplit_once('\n') else {
        return src.to_owned();
    };
    let marker = last.trim();
    let Some(ch) = marker.chars().next() else {
        return src.to_owned();
    };
    if !matches!(ch, '`' | '~')
        || marker.len() < 2
        || marker.chars().any(|c| c != ch)
        || last.trim_start().len() != last.len()
    {
        return src.to_owned();
    }
    let mut closing: Option<usize> = None;
    for line in head.lines().rev() {
        let trimmed = line.trim_start();
        let opening = trimmed.chars().take_while(|c| *c == ch).count();
        if opening < 3 {
            continue;
        }
        if closing.is_none() {
            if opening > marker.len() {
                return head.trim_end_matches('\n').to_owned();
            }
            closing = Some(opening);
        } else if opening >= closing.unwrap() {
            break;
        }
    }
    src.to_owned()
}

fn autolink_bare_urls(src: &str) -> String {
    if !src.contains('@') && !src.contains("http://") && !src.contains("https://") {
        return src.to_owned();
    }
    let mut out = String::with_capacity(src.len());
    let mut done = 0;
    for code in code_ranges(src) {
        out.push_str(&autolink_lines(&src[done..code.start]));
        out.push_str(&src[code.clone()]);
        done = code.end;
    }
    out.push_str(&autolink_lines(&src[done..]));
    out
}

fn autolink_lines(text: &str) -> String {
    text.split('\n')
        .map(autolink_text)
        .collect::<Vec<_>>()
        .join("\n")
}

fn autolink_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let tail = &text[i..];
        if tail.starts_with('<') {
            if let Some(end) = tail.find('>') {
                out.push_str(&tail[..=end]);
                i += end + 1;
                continue;
            }
        }
        if starts_url(text, i) {
            let url = &tail[..url_length(tail)];
            // A link's own destination is already a link.
            if url.len() > "https://".len() {
                let bare = !text[..i].ends_with("](");
                if bare {
                    out.push('<');
                }
                out.push_str(url);
                if bare {
                    out.push('>');
                }
                i += url.len();
                continue;
            }
        }
        let email_char = |c: char| c.is_ascii_alphanumeric() || ".%+_-@".contains(c);
        let first = tail.chars().next().unwrap();
        if email_char(first) && first != '@' && !text[..i].ends_with("mailto:")
            && !text[..i].chars().next_back().is_some_and(email_char)
        {
            // Stop at the first other character: looking further for the end
            // of the word is quadratic in a long run without spaces.
            let end = tail.find(|c: char| !email_char(c)).unwrap_or(tail.len());
            let word = &tail[..end];
            if tail[end..].chars().next().is_none_or(|c| c.is_whitespace() || matches!(c, '(' | ')' | '<' | '>' | '"'))
                && word.contains('@')
                && word.rsplit_once('.').is_some_and(|(_, tld)| {
                    (2..=12).contains(&tld.len()) && tld.chars().all(|c| c.is_ascii_alphabetic())
                })
            {
                out.push('<');
                out.push_str(word);
                out.push('>');
                i += word.len();
                continue;
            }
        }
        let ch = tail.chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}
impl Default for Markdown {
    fn default() -> Self {
        Self::palette(include_str!("../../assets/export/system-dark.css"))
    }
}

struct ListState {
    start: Option<u64>,
    loose: bool,
    items: usize,
}

struct Document<'a> {
    theme: &'a Markdown,
    width: usize,
    source: &'a str,
    base_style: String,
    lines: Vec<String>,
    line: String,
    styles: Vec<String>,
    lists: Vec<ListState>,
    items: Vec<(String, usize, bool)>,
    item_quotes: Vec<usize>,
    quotes: usize,
    code: Option<String>,
    link: Option<(String, String, bool)>,
    space: bool,
    table: Option<table::Table>,
    /// Placeholder and replacement for each math span.
    math: &'a [(String, String)],
}
impl<'a> Document<'a> {
    fn new(theme: &'a Markdown, width: usize, source: &'a str, math: &'a [(String, String)]) -> Self {
        let base_style = if theme.styled {
            let mut style = String::new();
            if let Some(default) = &theme.default_style {
                if let Some(color) = &default.color {
                    style.push_str(color);
                }
                if default.italic {
                    style.push_str("\x1b[3m");
                }
            }
            style
        } else {
            String::new()
        };
        Self {
            theme,
            width: width.max(1),
            source,
            lines: vec![],
            line: base_style.clone(),
            base_style: base_style.clone(),
            styles: if base_style.is_empty() {
                vec![]
            } else {
                vec![base_style]
            },
            lists: vec![],
            items: vec![],
            item_quotes: vec![],
            quotes: 0,
            code: None,
            link: None,
            space: false,
            table: None,
            math,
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
    /// Quote bars to draw and list columns to indent. Both stop growing part
    /// way across the window: prefixes that deepen without end make output
    /// that grows with the square of the source and leaves no room for text.
    fn nesting(&self) -> (usize, usize) {
        (
            self.quotes.min((self.width / 4).max(1)),
            (self.items.len().saturating_sub(1) * 4).min(self.width / 2),
        )
    }
    fn flush(&mut self) {
        if self.line.is_empty() || self.line == self.base_style {
            return;
        }
        self.push_line();
    }
    /// Wrap the pending line into rows with its quote and list prefixes, even
    /// when it is blank.
    fn push_line(&mut self) {
        self.begin();
        let (quotes, indent) = self.nesting();
        let quote = self.painted("QuoteBorder", "│ ").repeat(quotes);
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
        // Quote bars and marker come first; the indent gets what is left, less a wide character.
        let indent = " ".repeat(indent.min(self.width.saturating_sub(2 * quotes + width + 2)));
        let continuation = " ".repeat(width);
        let available = self
            .width
            .saturating_sub(2 * quotes + indent.len() + width)
            .max(1);
        let next_seed = if self.quotes == 0 {
            self.base_style.clone()
        } else {
            String::new()
        };
        let mut line = std::mem::replace(&mut self.line, next_seed);
        if self.quotes > 0 && self.theme.styled {
            let quote_style = self.theme.style("Quote", "\x1b[3m");
            line = format!(
                "{quote_style}{}\x1b[0m",
                line.replace("\x1b[0m", &format!("\x1b[0m{quote_style}"))
            );
        }
        let reset = if line.contains("\x1b[") { "\x1b[0m" } else { "" };
        let marker_before_quote = self
            .item_quotes
            .last()
            .is_some_and(|depth| self.quotes > *depth);
        for (i, row) in crate::display_rows::display_rows(&line, available)
            .iter()
            .enumerate()
        {
            let base = if i > 0 && self.quotes == 0 {
                self.base_style.as_str()
            } else {
                ""
            };
            let marker = if i == 0 { &first } else { &continuation };
            if marker_before_quote {
                self.lines.push(format!(
                    "{indent}{marker}{quote}{base}{}{reset}",
                    row.text(&line)
                ));
            } else {
                self.lines.push(format!(
                    "{quote}{indent}{marker}{base}{}{reset}",
                    row.text(&line)
                ));
            }
        }
        if let Some(item) = self.items.last_mut() {
            item.2 = true;
        }
    }
    fn push_text(&mut self, text: &str) {
        let text = &substitute_math(text, self.math);
        if let Some(code) = &mut self.code {
            code.push_str(text);
        } else {
            if let Some((_, label, _)) = &mut self.link {
                label.push_str(text);
            }
            self.line.push_str(&printable(text));
        }
    }
    fn event(&mut self, event: Event<'_>, range: std::ops::Range<usize>) {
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
                    let (quotes, indent) = self.nesting();
                    let indent =
                        indent + self.items.last().map_or(0, |item| item.1) + quotes * 2;
                    self.line = table.render(
                        self.width.saturating_sub(indent),
                        self.theme.styled,
                        &self.theme.style("", "\x1b[1m"),
                        &self.theme.style("CodeBlockBorder", ""),
                    );
                    self.flush();
                    self.space = self.items.is_empty();
                    return;
                }
                _ => {}
            }
        }
        if self.theme.literal_delimiters {
            let element = &self.source[range.clone()];
            let strike = if element.starts_with("~~") { 2 } else { 1 };
            let typed = match event {
                Event::Start(Tag::Emphasis) => Some(&element[..1]),
                Event::End(TagEnd::Emphasis) => Some(&element[element.len() - 1..]),
                Event::Start(Tag::Strong) => Some(&element[..2]),
                Event::End(TagEnd::Strong) => Some(&element[element.len() - 2..]),
                Event::Start(Tag::Strikethrough) => Some(&element[..strike]),
                Event::End(TagEnd::Strikethrough) => Some(&element[element.len() - strike..]),
                Event::Start(Tag::Image { .. }) => Some("!["),
                Event::End(TagEnd::Image) => Some(&element[element.rfind("](").or_else(|| element.rfind(']')).unwrap_or(element.len())..]),
                _ => None,
            };
            if let Some(typed) = typed {
                self.push_text(typed);
                return;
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
                }
                Tag::Paragraph => {
                    self.flush();
                    self.begin();
                    if self.items.last().is_some_and(|item| item.2)
                        && self.lists.last().is_some_and(|list| list.loose)
                        && self.lines.last().is_some_and(|line| !line.is_empty())
                    {
                        self.lines.push(String::new());
                    }
                }
                Tag::Emphasis => self.push_style("", "\x1b[3m"),
                Tag::Strong => self.push_style("", "\x1b[1m"),
                Tag::Strikethrough => self.push_style("", "\x1b[9m"),
                Tag::BlockQuote(_) => {
                    self.flush();
                    self.begin();
                    if self.quotes == 0 && !self.base_style.is_empty() {
                        if self.styles.first() == Some(&self.base_style) {
                            self.styles.remove(0);
                        }
                        if self.line == self.base_style {
                            self.line.clear();
                        }
                    }
                    self.quotes += 1;
                }
                Tag::List(start) => {
                    self.flush();
                    if !blank_line_before(self.source, range.start) {
                        self.space = false;
                    }
                    self.begin();
                    let loose = self.source[range.clone()]
                        .lines()
                        .any(|line| line.trim().is_empty());
                    self.lists.push(ListState {
                        start,
                        loose,
                        items: 0,
                    });
                }
                Tag::Item => {
                    self.flush();
                    let gap = blank_line_before(self.source, range.start);
                    if gap && self.lists.last().is_some_and(|list| list.items > 0) {
                        self.lines.push(String::new());
                    }
                    if let Some(list) = self.lists.last_mut() {
                        list.items += 1;
                    }
                    let source = &self.source[range.clone()];
                    let preserved = self
                        .theme
                        .preserve_ordered_list_markers
                        .then(|| list_marker(source))
                        .flatten();
                    let marker = preserved.unwrap_or_else(|| match self.lists.last_mut() {
                        Some(ListState {
                            start: Some(n), ..
                        }) => {
                            let s = format!("{n}. ");
                            *n = n.saturating_add(1);
                            s
                        }
                        _ => "- ".into(),
                    });
                    self.items.push((marker.clone(), marker.len(), false));
                    self.item_quotes.push(self.quotes);
                }
                Tag::CodeBlock(kind) => {
                    self.flush();
                    self.begin();
                    let lang = match kind {
                        CodeBlockKind::Fenced(lang) => printable(&lang),
                        _ => String::new(),
                    };
                    // No fences, no label, no bar characters: the block is told apart by a tinted
                    // band, so selecting and copying it gives the code and nothing else.
                    let _ = lang;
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
                    if self.quotes == 0 && !self.base_style.is_empty() {
                        self.styles.insert(0, self.base_style.clone());
                        self.line = self.base_style.clone();
                    }
                    self.space = true;
                }
                TagEnd::Item => {
                    if self.items.last().is_some_and(|i| !i.2)
                        && (self.line.is_empty() || self.line == self.base_style)
                    {
                        self.line.push(' ');
                    }
                    self.flush();
                    self.items.pop();
                    self.item_quotes.pop();
                }
                TagEnd::List(_) => {
                    self.flush();
                    self.lists.pop();
                    self.space = self.items.is_empty();
                }
                TagEnd::CodeBlock => {
                    if let Some(code) = self.code.take() {
                        let first = self.lines.len();
                        // Every source line is a row, blank ones too; an empty block has none.
                        if !code.is_empty() {
                            for l in code.strip_suffix('\n').unwrap_or(&code).split('\n') {
                                self.span("CodeBlock", "", l);
                                self.push_line();
                            }
                        }
                        let band = self.theme.token_bg("toolPendingBg");
                        if !band.is_empty() {
                            for line in &mut self.lines[first..] {
                                let kept = line
                                    .replace("\x1b[0m", &format!("\x1b[0m{band}"))
                                    .replace("\x1b[49m", &band);
                                let fill = " ".repeat(self.width.saturating_sub(crate::width::visible_width(line)));
                                *line = format!("{band}{kept}{fill}\x1b[49m");
                            }
                        }
                    }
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
            Event::Text(text) => {
                let text = if self.theme.preserve_backslash_escapes || !self.theme.render_latex {
                    self.source[range.clone()].to_owned()
                } else {
                    text.to_string()
                };
                self.push_text(&text);
            }
            Event::InlineHtml(text) | Event::Html(text) => self.push_text(&text),
            Event::Code(text) => {
                let text = substitute_math(&text, self.math);
                if let Some((_, label, _)) = &mut self.link {
                    label.push_str(&text);
                }
                self.span("Code", "", &printable(&text));
            }
            Event::SoftBreak | Event::HardBreak => {
                self.line.push('\n');
                // What a person sent keeps its indentation; in a list or quote the layout sets it.
                if self.theme.literal_delimiters && self.lists.is_empty() && self.quotes == 0 {
                    let next = self.source[range.start..].split_once('\n').map_or("", |(_, next)| next);
                    self.line.push_str(&" ".repeat(next.len() - next.trim_start_matches(' ').len()));
                }
            }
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

fn blank_line_before(source: &str, offset: usize) -> bool {
    source[..offset.min(source.len())]
        .trim_end_matches([' ', '\t', '\r'])
        .ends_with("\n\n")
}

fn list_marker(source: &str) -> Option<String> {
    let line = source.lines().next()?;
    let indent = line.len() - line.trim_start().len();
    if indent > 3 {
        return None;
    }
    let line = &line[indent..];
    let mut chars = line.char_indices();
    let (_, first) = chars.next()?;
    if matches!(first, '-' | '+' | '*') {
        return match line[first.len_utf8()..].chars().next() {
            None | Some(' ' | '\t') => Some(format!("{first} ")),
            _ => None,
        };
    }
    if !first.is_ascii_digit() {
        return None;
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if digits > 9 {
        return None;
    }
    let sep = line.as_bytes().get(digits).copied()?;
    if !matches!(sep, b'.' | b')') {
        return None;
    }
    match line.as_bytes().get(digits + 1) {
        None => Some(format!("{}{} ", &line[..digits], sep as char)),
        Some(b' ' | b'\t') => Some(format!("{}{} ", &line[..digits], sep as char)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visible(text: &str) -> String {
        crate::interactive::strip_ansi_and_controls(text, true)
            .lines()
            .map(str::trim_end)
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn code_is_never_rewritten_as_math_or_links() {
        let theme = Markdown::with_styles(false);
        let line = "cp $a/$b http://x.io";
        for source in [
            format!("    {line}"),
            format!("- step:\n\n      {line}\n"),
            format!("> ```\n> {line}\n> ```"),
            format!("```ls``` lists files.\n\n```sh\n{line}\n```"),
            format!("```md\n```python\n{line}\n```"),
        ] {
            let out = visible(&theme.render(&source, 80, "assistant", false));
            assert!(out.contains(line), "{source:?} -> {out:?}");
        }
    }

    #[test]
    fn text_cannot_be_reversed_and_an_unfinished_code_hides_nothing() {
        let markdown = Markdown::with_styles(false);
        let rendered = markdown.render("safe \u{202e}reversed\u{202c} text \u{1b}] still \u{90}here", 80, "assistant", false);
        assert!(!rendered.contains(['\u{202c}', '\u{202e}']), "{rendered:?}");
        assert!(rendered.contains("still") && rendered.contains("here"), "{rendered:?}");
    }

    #[test]
    fn a_dollar_before_code_or_a_url_with_one_leaves_the_line_formatted() {
        let theme = Markdown::with_styles(false);
        for source in ["Unlike $HOME, `$XDG_CONFIG_HOME` is **optional**.", "Costs $5 (see `$PRICE`) **now**", "Pay $5 (at http://x.io/a_$b) **now**"] {
            let out = visible(&theme.render(source, 100, "assistant", false));
            assert!(!out.contains(['`', '*']), "{source:?} -> {out:?}");
        }
    }

    #[test]
    fn your_own_message_keeps_the_characters_you_typed() {
        let theme = Markdown::with_styles(false);
        for source in ["def __init__(self):", "return a**2 + b**2  # sum", "Which is bigger, 17*23 or 19*21?", "~~strike~~ ![img](x.png) _x_", "for i in $(seq 1 9); do echo old$i > f$i; done"] {
            let out = visible(&theme.render(source, 80, "user", false));
            assert!(out.contains(source), "{source:?} -> {out:?}");
        }
        assert!(!visible(&theme.render("**bold**", 80, "assistant", false)).contains('*'));
        let code = visible(&theme.render("def f(x):\n    if x:\n        return 1", 80, "user", false));
        assert!(code.contains("     if x:") && code.contains("         return 1"), "{code:?}");
    }

    #[test]
    fn code_in_your_own_message_keeps_single_backslashes() {
        let mut theme = Markdown::with_styles(false);
        theme.preserve_backslash_escapes = true;
        for source in ["```\ngrep 'a\\.b' x\n```", "run `grep 'a\\.b' x` now", "    grep 'a\\.b' x"] {
            let out = visible(&theme.render(source, 80, "user", false));
            assert!(out.contains("grep 'a\\.b' x"), "{source:?} -> {out:?}");
        }
    }

    #[test]
    fn a_url_with_dollars_or_brackets_is_left_whole() {
        // `with_styles` asks the terminal, via `TERM_PROGRAM`, whether it draws OSC-8 hyperlinks.
        // This test is about the URL surviving intact, not about that choice, so it pins the flag
        // and checks both answers. Inheriting it meant the test passed in CI, whose terminal
        // declares no hyperlink support, and failed on any developer machine whose terminal does:
        // with hyperlinks on, `[w](url)` shows the word `w` and keeps the URL in the escape
        // sequence, so the visible text assertion below is simply the wrong question to ask.
        let plain = Markdown { hyperlinks: false, ..Markdown::with_styles(false) };
        let linking = Markdown { hyperlinks: true, ..Markdown::with_styles(false) };
        for url in [
            "https://host/odata?$filter=x&$top=5",
            "https://en.wikipedia.org/wiki/Foo_(bar)",
        ] {
            // Bare URLs are left alone either way: no link markup to render.
            for theme in [&plain, &linking] {
                let out = visible(&theme.render(&format!("GET {url} only."), 200, "assistant", false));
                assert_eq!(out.trim(), format!("GET {url} only."));
            }
            // Without hyperlinks the target stays visible as text.
            let flat = plain.render(&format!("[w]({url})"), 200, "assistant", false);
            assert!(visible(&flat).contains(&format!("({url})")), "{flat:?}");
            // With hyperlinks the target moves into the escape sequence, still unmangled - no
            // truncation at `$` or `)`, which is what this test exists to catch.
            let linked = linking.render(&format!("[w]({url})"), 200, "assistant", false);
            assert!(linked.contains(url), "target lost or mangled in the hyperlink: {linked:?}");
            assert!(visible(&linked).contains('w'), "link text missing: {linked:?}");
        }
    }

    #[test]
    fn a_long_unbroken_run_is_scanned_once() {
        let text = format!("@{}", "a/".repeat(100_000));
        let started = std::time::Instant::now();
        assert_eq!(autolink_bare_urls(&text), text);
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
    }

    #[test]
    fn a_url_does_not_swallow_the_formula_after_it() {
        let theme = Markdown::with_styles(false);
        let shown = |source: &str| theme.render(source, 80, "assistant", false);
        for source in [
            "\u{89c1}http://a.com\u{ff0c}\u{516c}\u{5f0f}\u{662f}$x^2$\u{3002}",
            "\u{ff08}\u{89c1}http://a.com\u{ff09}$x^2$",
            "\\(f: http://x.io, x^2\\) and \\(x^2 http://x.io\\)",
            "$\\text{see http://a.com}$ $x^2$",
        ] {
            assert!(!shown(source).contains('$') && !shown(source).contains("\\)"), "{source}: {}", shown(source));
        }
        // A price before a URL that ends in `$` is still text.
        assert!(shown("$HOME is set, see http://h/?a=$").contains("$HOME"));
    }

    #[test]
    fn many_urls_in_one_word_are_measured_once() {
        let source = "http://a.io/p,".repeat(30_000);
        let started = std::time::Instant::now();
        assert_eq!(literal_ranges(&source).len(), 1);
        assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
    }

    #[test]
    fn quotes_and_lists_together_stay_inside_the_window() {
        let theme = Markdown::with_styles(false);
        let source = format!("{}{}hello world", "> ".repeat(20), "- ".repeat(12));
        for (width, kind) in [(80, "assistant"), (40, "assistant"), (40, "user"), (12, "assistant")] {
            let out = theme.render(&source, width, kind, false);
            assert!(out.lines().all(|line| crate::width::visible_width(line) <= width), "{width} {kind}: {out}");
        }
    }

    #[test]
    fn deep_lists_and_quotes_stay_inside_the_window() {
        let theme = Markdown::with_styles(false);
        for source in [format!("{}a", "- ".repeat(2000)), format!("{}a", "> ".repeat(2000))] {
            let out = theme.render(&source, 40, "assistant", false);
            assert!(out.len() < 200_000, "{}", out.len());
            assert!(out.lines().all(|line| crate::width::visible_width(line) <= 40));
        }
    }

    #[test]
    fn random_pieces_of_markdown_and_math_render_at_every_width() {
        const PIECES: &[&str] = &[
            "$", "$$", "\\(", "\\)", "\\[", "\\]", "\\", "`", "```", "~~~", "    ", "> ", "- ", "\n",
            "\n\n", " ", "http://", "a.b/", "@", "(", ")", "[", "]", "](", "<", ">", "|", "-|", "_",
            "^", "{", "}", "\\sum", "\\begin{matrix}", "\\end{matrix}", "&", "x", "é", "漢", "👍",
            "\u{301}", "\u{200d}", "\t", "\r", "\x1b[2J", "\x07", "\u{e100}", "\u{e200}",
        ];
        let mut theme = Markdown::with_styles(false);
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = move |below: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % below as u64) as usize
        };
        for case in 0..600 {
            let source: String = (0..next(40)).map(|_| PIECES[next(PIECES.len())]).collect();
            theme.preserve_backslash_escapes = case % 2 == 0;
            let width = [0, 1, 2, 7, 40][next(5)];
            let kind = if case % 3 == 0 { "user" } else { "assistant" };
            let out = theme.render(&source, width, kind, false);
            assert!(!out.contains(['\x07', '\r']) && !out.contains("\x1b[2J"), "case {case}: {source:?}");
        }
    }

    #[test]
    fn math_placeholders_are_substituted_in_one_pass() {
        let math: Vec<(String, String)> = (0..50_000)
            .map(|i| (placeholder(i), format!("m{i};")))
            .collect();
        let text = format!(
            "{0}{1}{0} | {1} |\u{e100}x\u{e100}{2}\u{e100}",
            placeholder(0),
            placeholder(1),
            placeholder(50_000),
        );
        assert_eq!(
            substitute_math(&text, &math),
            format!("m0;m1;m0; | m1; |\u{e100}x\u{e100}{}\u{e100}", placeholder(50_000))
        );
        let many: String = math.iter().map(|(placeholder, _)| placeholder.as_str()).collect();
        let started = std::time::Instant::now();
        let out = substitute_math(&many, &math);
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        assert!(out.starts_with("m0;m1;") && out.ends_with("m49999;"));
    }

    #[test]
    fn user_and_thinking_messages_apply_their_component_options() {
        let plain = Markdown { styled: false, output_pad: 0, ..Default::default() };
        let source = "4. alpha\n3. beta\n\n\\*quoted\\*";
        let user = plain.render(source, 60, "user", false);
        assert!(user.contains("3. beta"), "{user:?}");
        assert!(user.contains(r#"\*quoted\*"#), "{user:?}");
        let assistant = plain.render(source, 60, "assistant", false);
        assert!(assistant.contains("5. beta"), "{assistant:?}");
        assert!(assistant.contains("*quoted*"), "{assistant:?}");

        let theme = Markdown { styled: true, ..plain };
        let thinking = theme.render("thought", 60, "assistant-thinking", true);
        assert!(thinking.contains("\x1b[3mthought"), "{thinking:?}");
    }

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

    #[test]
    fn latex_formulas_render_in_assistant_markdown() {
        let markdown = Markdown {
            styled: false,
            hyperlinks: false,
            output_pad: 0,
            ..Default::default()
        };
        let cases = [
            (
                r"Inline $\mathbb{C}^3 \to \mathbb{C}^3$ and $x^2$.",
                "Inline ℂ³ → ℂ³ and x².",
            ),
            (
                "$$\nx=\\frac{-b\\pm\\sqrt{b^2-4ac}}{2a}\n$$",
                "    -b±√(b²-4ac)\nx = ────────────\n         2a",
            ),
            (
                "$$\n\\sum_{n=1}^{\\infty}\\frac{1}{n^2}=\\frac{\\pi^2}{6}\n$$",
                " ∞   1    π²\n ∑   ── = ──\nn=1  n²   6",
            ),
            (
                "$$\n\\int_0^\\infty e^{-x^2}\\,dx=\\frac{\\sqrt{\\pi}}{2}\n$$",
                "     2\n∞  -x      √π\n∫ e   dx = ──\n0          2",
            ),
        ];
        let mut snapshots = Vec::new();
        for (source, expected) in cases {
            let rendered = markdown.render(source, 80, "assistant", false);
            assert_eq!(rendered, expected);
            snapshots.push(rendered);
        }
        println!(
            "Markdown snapshots: {}",
            serde_json::to_string(&snapshots).unwrap()
        );
    }

    #[test]
    fn text_after_a_closing_display_delimiter_is_kept() {
        let markdown = Markdown { styled: false, hyperlinks: false, output_pad: 0, ..Default::default() };
        for (source, expected) in [
            ("$$x^2$$ is the area, keep this.", "x² is the area, keep this."),
            (r"\[x^2\] is the area, keep this.", "x² is the area, keep this."),
            ("$$a$$ and $$b$$ end", "a and b end"),
            ("$$\nx^2\n$$ after the block\n\nnext", "x² after the block\n\nnext"),
        ] {
            assert_eq!(markdown.render_untransformed(source, 80), expected, "{source:?}");
        }
    }

    #[test]
    fn math_is_measured_as_its_rendered_text_when_wrapping_and_laying_out_tables() {
        let plain = Markdown { styled: false, hyperlinks: false, output_pad: 0, ..Default::default() };
        let styled = Markdown { styled: true, ..plain.clone() };
        let long = r"$a_1+a_2+a_3+a_4+a_5+a_6+a_7+a_8+a_9+a_{10}+a_{11}+a_{12}$";
        for theme in [&plain, &styled] {
            for source in [
                format!("Sum: {long} done"),
                format!("| name | value |\n| --- | --- |\n| s | {long} |"),
                "$$a+b+c+d+e+f+g+h+i+j+k+l+m+n+o+p+q+r+s+t+u+v+w".to_owned(),
                format!("> {long}"),
                format!("- {long}"),
            ] {
                let out = theme.render_untransformed(&source, 24);
                assert!(
                    out.lines().all(|line| crate::width::visible_width(line) <= 24),
                    "{source:?}:\n{out}"
                );
            }
        }
        let table = plain.render_untransformed(&format!("| v |\n| --- |\n| {long} |"), 24);
        assert!(table.lines().all(|line| line.width() == table.lines().next().unwrap().width()), "{table}");
        // Multi-line math keeps the quote and list prefixes on every line.
        let quote = plain.render_untransformed("> $\\begin{pmatrix}1\\\\2\\end{pmatrix}$", 40);
        assert_eq!(quote, "│ ⎛ 1 ⎞\n│ ⎝ 2 ⎠");
        let list = plain.render_untransformed("- $\\begin{pmatrix}1\\\\2\\end{pmatrix}$", 40);
        assert_eq!(list, "- ⎛ 1 ⎞\n  ⎝ 2 ⎠");
    }

    #[test]
    fn a_price_in_a_table_stays_in_its_cell() {
        let plain = Markdown { styled: false, hyperlinks: false, output_pad: 0, ..Default::default() };
        let shown = plain.render("|item|cost|was|\n|---|---|---|\n|tea|$2|$4|\n|pie|free|$3|", 60, "assistant", false);
        for (item, cells) in [("tea", ["$2", "$4"]), ("pie", ["free", "$3"])] {
            let row = shown.lines().find(|line| line.contains(item)).unwrap();
            let found: Vec<_> = row.split('│').map(str::trim).filter(|cell| !cell.is_empty()).collect();
            assert_eq!(found, [item, cells[0], cells[1]], "{shown}");
        }
        let math = plain.render("|a|b|\n|---|---|\n|x|$x^2$|", 60, "assistant", false);
        assert!(math.contains("x²"), "{math}");
    }

    #[test]
    fn narrow_tables_never_squeeze_a_wide_character_into_one_cell() {
        let markdown = Markdown { styled: false, hyperlinks: false, ..Default::default() };
        let source = "| a | b | c |\n| --- | --- | --- |\n| word | 漢字漢字 | x |";
        for width in 8..=30 {
            let out = markdown.render_untransformed(source, width);
            assert!(out.lines().all(|line| crate::width::visible_width(line) <= width), "{width}:\n{out}");
            if out.starts_with('┌') {
                let first = crate::width::visible_width(out.lines().next().unwrap());
                assert!(out.lines().all(|line| crate::width::visible_width(line) == first), "{width}:\n{out}");
            }
        }
        assert!(markdown.render_untransformed(source, 16).starts_with('┌'));
    }

    #[test]
    fn unstyled_code_blocks_keep_their_blank_lines() {
        let markdown = Markdown { styled: false, hyperlinks: false, ..Default::default() };
        for (source, expected) in [
            ("```\n\na\n\n\nb\n```", "\na\n\n\nb"),
            ("> ```\n> a\n>\n> b\n> ```", "│ a\n│ \n│ b"),
            ("- ```\n  a\n\n  b\n  ```", "- a\n  \n  b"),
            ("```\n```", ""),
        ] {
            assert_eq!(markdown.render_untransformed(source, 40), expected, "{source:?}");
        }
    }

    #[test]
    fn empty_palette_slots_use_the_matching_terminal_default() {
        let theme = Markdown::palette("--selectedBg: ;\n--text: ;");
        assert_eq!(theme.colors.get("selectedBg").map(String::as_str), Some("\x1b[49m"));
        assert_eq!(theme.colors.get("text").map(String::as_str), Some("\x1b[39m"));
    }

    #[test]
    fn goal_prompt_renders_as_one_goal_line() {
        let md = Markdown::with_styles(false);
        let prompt = crate::tasks_loop::GoalState::new("Reply with the word hi and finish".into(), 3).initial_prompt();
        let out = md.render(&prompt, 100, "user", false);
        assert_eq!(out.trim_end(), " ◆ Goal: Reply with the word hi and finish");
        let narrow = md.render(&prompt, 30, "user", false);
        assert_eq!(narrow.trim_end(), " ◆ Goal: Reply with the word\n         hi and finish");
        // A look-alike with other text after the instructions is shown as typed.
        let pasted = format!("{prompt}\n\nAlso, here is my real question.");
        assert!(md.render(&pasted, 100, "user", false).contains("real question"));
        // An objective that contains the boundary line is kept whole.
        let tricky = crate::tasks_loop::GoalState::new("a\n\nWork autonomously b".into(), 3).initial_prompt();
        assert_eq!(crate::tasks_loop::goal_objective(&tricky), Some("a\n\nWork autonomously b"));
        // /resume sees the flattened first message.
        assert_eq!(
            crate::tasks_loop::goal_label_flat(&crate::session_list::clean(&prompt)).as_deref(),
            Some("◆ Goal: Reply with the word hi and finish")
        );
        // Nor is the greeting request of an agent mode shown as the user's words.
        for kickoff in [crate::tasks_loop::MODE_KICKOFF, crate::tasks_loop::MODE_KICKOFF_CARRIED] {
            assert_eq!(md.render(kickoff, 100, "user", false).trim_end(), " ◆ Agent mode started");
        }
        // Ordinary prompts are untouched.
        assert!(md.render("[Goal Mode Active] is a phrase", 80, "user", false).contains('❯'));
    }

    #[test]
    fn palette_indices_use_the_terminal_palette() {
        let theme = Markdown::palette("--accent: 5;\n--thinkingXhigh: 13;\n--toolPendingBg: 2;");
        assert_eq!(theme.colors.get("accent").map(String::as_str), Some("\x1b[35m"));
        assert_eq!(theme.colors.get("thinkingXhigh").map(String::as_str), Some("\x1b[95m"));
        assert_eq!(theme.colors.get("toolPendingBg").map(String::as_str), Some("\x1b[42m"));
    }

    #[test]
    fn system_theme_without_a_reported_background_uses_palette_signal_colours() {
        let css = crate::export::terminal_theme_vars(Some("system"), None, &Default::default()).unwrap();
        let theme = Markdown::palette(&css);
        // Unless this terminal answered OSC 11, links are the palette's blue and code bands are gone.
        if !crate::terminal_palette::has_background() {
            assert_eq!(theme.colors.get("mdLink").map(String::as_str), Some("\x1b[34m"));
            assert_eq!(theme.colors.get("toolPendingBg").map(String::as_str), Some("\x1b[49m"));
        }
    }

    #[test]
    fn paint_matches_file_theme_and_system_theme_fg_semantics() {
        let file_theme = Markdown {
            styled: true,
            ..Default::default()
        };
        assert_eq!(
            file_theme.paint("dim", "x"),
            format!("{}x\x1b[39m", file_theme.style("dim", ""))
        );

        let system = Markdown {
            styled: true,
            faint_dim: true,
            ..Default::default()
        };
        assert_eq!(system.paint("dim", "x"), "\x1b[39m\x1b[2mx\x1b[22;39m");
        assert_eq!(system.paint("warning", "x"), "\x1b[38;5;3mx\x1b[39m");
        assert_eq!(system.paint("error", "x"), "\x1b[38;5;1mx\x1b[39m");
        assert_eq!(system.paint("accent", "x"), format!("{}x\x1b[39m", system.style("accent", "")));
    }

    #[test]
    fn thinking_keeps_italic_style_on_every_paragraph_first_row() {
        let md = Markdown {
            styled: true,
            output_pad: 1,
            ..Default::default()
        };
        let rendered = md.render(
            "### Heading\n\nFirst paragraph line.\n\nSecond paragraph line.",
            80,
            "assistant-thinking",
            false,
        );
        let first_p = rendered
            .lines()
            .find(|l| l.contains("First paragraph"))
            .expect("first paragraph");
        let second_p = rendered
            .lines()
            .find(|l| l.contains("Second paragraph"))
            .expect("second paragraph");
        assert!(first_p.contains("\x1b[3m"), "first paragraph row 0 lost italic: {first_p:?}");
        assert!(second_p.contains("\x1b[3m"), "second paragraph row 0 lost italic: {second_p:?}");
    }

    #[test]
    fn the_color_blind_palette_moves_green_to_blue_and_leaves_red_and_amber_alone() {
        let css = "--mdLink: #60a5fa;\n--toolPendingBg: #111111;\n--success: #5eead4;\n--toolDiffAdded: #5eead4;\n--toolDiffRemoved: #f87171;\n--error: #f87171;\n--warning: #f5b971;\n--toolSuccessBg: #0a3d2e;\n";
        let out = color_blind_palette(css);
        assert!(out.contains("--success: #60a5fa;") && out.contains("--toolDiffAdded: #60a5fa;"), "{out}");
        assert!(out.contains("--toolSuccessBg: #111111;"), "{out}");
        assert!(out.contains("--error: #f87171;") && out.contains("--toolDiffRemoved: #f87171;") && out.contains("--warning: #f5b971;"), "{out}");
        // Without a blue to move to, nothing changes.
        assert_eq!(color_blind_palette("--success: #5eead4;"), "--success: #5eead4;");
    }
}
