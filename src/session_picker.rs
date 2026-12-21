//! Terminal session selection shared by startup and /resume.
use crate::terminal::{Key, Terminal};
use crate::{
    Error,
    session::Session,
    session_list::{Item, clean, scan},
};
use typo::Args;
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

pub(crate) fn clipped(text: &str, width: usize) -> String {
    let mut remaining = width;
    clean(text)
        .graphemes(true)
        .take_while(|g| {
            if let Some(left) = remaining.checked_sub(g.width()) {
                remaining = left;
                true
            } else {
                false
            }
        })
        .collect()
}

/// Clip single-line text to `width` display columns, appending `…` when truncated.
pub(crate) fn clipped_ellipsis(text: &str, width: usize) -> String {
    let cleaned = clean(text);
    if cleaned.width() <= width {
        return cleaned;
    }
    if width == 0 {
        return String::new();
    }
    if width == 1 {
        return "…".to_owned();
    }
    let mut out = clipped(&cleaned, width - 1);
    out.push('…');
    out
}

/// Word-wrap plain text so row 0 starts with `first_prefix` and every wrapped
/// continuation row hangs at `hang_prefix` (never dropping back to column 0).
pub(crate) fn wrap_with_hang(
    text: &str,
    first_prefix: &str,
    hang_prefix: &str,
    width: usize,
) -> Vec<String> {
    let first_w = width.saturating_sub(first_prefix.width()).max(8);
    let hang_w = width.saturating_sub(hang_prefix.width()).max(8);
    let mut out = Vec::new();
    let mut current = String::new();
    let mut current_w = 0usize;
    let mut is_first = true;

    let flush = |out: &mut Vec<String>, current: &mut String, current_w: &mut usize, is_first: &mut bool| {
        let prefix = if *is_first { first_prefix } else { hang_prefix };
        out.push(format!("{prefix}{current}"));
        current.clear();
        *current_w = 0;
        *is_first = false;
    };

    for word in text.split_whitespace() {
        let word_w = word.width();
        let budget = if is_first { first_w } else { hang_w };
        if current_w > 0 && current_w + 1 + word_w > budget && word_w <= budget {
            flush(&mut out, &mut current, &mut current_w, &mut is_first);
        }
        let budget = if is_first { first_w } else { hang_w };
        if word_w > budget {
            // Start an over-long word (a path, a URL) on the current line and break it
            // by grapheme, rather than leaving a short label like `File:` alone on a row.
            if current_w > 0 && current_w + 2 > budget {
                flush(&mut out, &mut current, &mut current_w, &mut is_first);
            } else if current_w > 0 {
                current.push(' ');
                current_w += 1;
            }
            for g in word.graphemes(true) {
                let gw = g.width();
                let b = if is_first { first_w } else { hang_w };
                if current_w > 0 && current_w + gw > b {
                    flush(&mut out, &mut current, &mut current_w, &mut is_first);
                }
                current.push_str(g);
                current_w += gw;
            }
        } else {
            if current_w > 0 {
                current.push(' ');
                current_w += 1;
            }
            current.push_str(word);
            current_w += word_w;
        }
    }
    if !current.is_empty() || out.is_empty() {
        flush(&mut out, &mut current, &mut current_w, &mut is_first);
    }
    out
}

/// Middle-truncate a long path so both the leading directory prefix and trailing
/// filename/ID remain visible without clipping off `.jsonl`.
pub(crate) fn clipped_middle(text: &str, width: usize) -> String {
    let cleaned = clean(text);
    if cleaned.width() <= width {
        return cleaned;
    }
    if width <= 1 {
        return "…".repeat(width);
    }
    let budget = width - 1;
    let head_budget = (budget * 55 / 100).max(1);
    let tail_budget = budget.saturating_sub(head_budget);
    let mut head = String::new();
    let mut used = 0;
    for g in cleaned.graphemes(true) {
        let w = g.width();
        if used + w > head_budget {
            break;
        }
        head.push_str(g);
        used += w;
    }
    let mut tail_parts = Vec::new();
    let mut tail_used = 0;
    for g in cleaned.graphemes(true).rev() {
        let w = g.width();
        if tail_used + w > tail_budget {
            break;
        }
        tail_parts.push(g);
        tail_used += w;
    }
    tail_parts.reverse();
    let mut out = String::with_capacity(width + 4);
    out.push_str(&head);
    out.push('…');
    for g in tail_parts {
        out.push_str(g);
    }
    out
}

#[derive(Default)]
struct Filter {
    query: String,
    named: bool,
    paths: bool,
    sort: usize,
}
enum Query {
    Regex(Option<regex_lite::Regex>),
    Words(Vec<(bool, String)>),
}
impl Query {
    /// `re:<pattern>`, case-insensitive; an empty or invalid pattern matches nothing.
    fn regex(query: &str) -> Option<Self> {
        let pattern = query.strip_prefix("re:")?.trim();
        Some(Self::Regex(
            (!pattern.is_empty())
                .then(|| {
                    regex_lite::RegexBuilder::new(pattern)
                        .case_insensitive(true)
                        .build()
                        .ok()
                })
                .flatten(),
        ))
    }
    fn parse(query: &str) -> Self {
        let query = query.trim();
        if let Some(regex) = Self::regex(query) {
            return regex;
        }
        let query = query.to_lowercase();
        let mut words = Vec::new();
        if query.matches('"').count().is_multiple_of(2) {
            for (i, part) in query.split('"').enumerate() {
                if i % 2 == 1 && !part.trim().is_empty() {
                    words.push((true, part.split_whitespace().collect::<Vec<_>>().join(" ")))
                } else {
                    words.extend(part.split_whitespace().map(|w| (false, w.to_owned())))
                }
            }
        } else {
            words.extend(query.split_whitespace().map(|w| (false, w.into())))
        }
        Self::Words(words)
    }
    /// Parse a preference-picker query with Pi's fuzzyFilter token rules:
    /// whitespace and `/` separate tokens, and every token must match.
    fn parse_filter(query: &str) -> Self {
        let query = query.trim();
        if let Some(regex) = Self::regex(query) {
            return regex;
        }
        Self::Words(
            crate::fuzzy::tokens(query)
                .into_iter()
                .map(|word| (false, word))
                .collect(),
        )
    }
    fn score(&self, text: &str) -> Option<i64> {
        match self {
            Self::Regex(re) => re.as_ref()?.find(text).map(|m| m.start() as i64),
            Self::Words(words) => {
                let normalized = std::cell::OnceCell::new();
                let mut score = 0;
                for (phrase, w) in words {
                    score += if *phrase {
                        normalized
                            .get_or_init(|| text.split_whitespace().collect::<Vec<_>>().join(" "))
                            .find(w)? as i64
                    } else {
                        crate::fuzzy::score_word(text, w)?
                    };
                }
                Some(score)
            }
        }
    }
}
fn rows(items: &[Item], filter: &Filter) -> Vec<(usize, usize)> {
    let query = Query::parse(&filter.query);
    let mut indices: Vec<_> = items
        .iter()
        .enumerate()
        .filter(|(_, i)| !filter.named || !i.name.is_empty())
        .filter_map(|(n, i)| Some((n, query.score(&i.search)?)))
        .collect();
    if !filter.query.trim().is_empty() || filter.sort != 0 {
        if filter.sort != 1 {
            indices.sort_by_key(|p| p.1);
        }
        return indices.into_iter().map(|(i, _)| (i, 0)).collect();
    }
    // Sort each family by its most recent descendant's activity.
    let by_path: HashMap<_, _> = indices
        .iter()
        .map(|&(i, _)| (items[i].path.as_path(), i))
        .collect();
    let mut children = HashMap::<usize, Vec<usize>>::new();
    let mut roots = Vec::new();
    let mut latest: Vec<_> = items.iter().map(|i| i.modified).collect();
    for &(i, _) in &indices {
        let parent = |n: usize| {
            items[n]
                .parent
                .as_deref()
                .and_then(|p| by_path.get(p).copied())
        };
        if let Some(p) = parent(i) {
            children.entry(p).or_default().push(i)
        } else {
            roots.push(i)
        }
        let mut cursor = parent(i);
        let mut visited = HashSet::new();
        while let Some(p) = cursor {
            if !visited.insert(p) || latest[p] >= latest[i] {
                break;
            }
            latest[p] = latest[i];
            cursor = parent(p);
        }
    }
    roots.sort_by_key(|&i| Reverse(latest[i]));
    for group in children.values_mut() {
        group.sort_by_key(|&i| Reverse(latest[i]));
    }
    let mut stack: Vec<_> = roots.into_iter().rev().map(|i| (i, 0)).collect();
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    while let Some((i, depth)) = stack.pop() {
        if seen.insert(i) {
            result.push((i, depth));
            if let Some(group) = children.get(&i) {
                stack.extend(group.iter().rev().map(|&j| (j, depth + 1)));
            }
        }
    }
    result.extend(
        indices
            .into_iter()
            .filter(|(i, _)| !seen.contains(i))
            .map(|(i, _)| (i, 0)),
    );
    result
}

pub struct ExtensionSelector {
    term: Terminal,
    request: json::JsonValue,
    deadline: Option<std::time::Instant>,
    displayed_seconds: Option<u64>,
    options: Vec<String>,
    index: usize,
    /// The last render had to cut the message to fit the terminal.
    cut: bool,
    /// When the dialog opened, and whether it has been repainted since: a
    /// frame the editor was already drawing can land on top of the first paint.
    opened: std::time::Instant,
    settled: bool,
    /// A tool approval: the hint says Esc denies (set by `approval_dialog` only, so
    /// extension dialogs keep Pi's hint).
    approval: bool,
}
impl ExtensionSelector {
    pub fn open(request: json::JsonValue) -> Result<Self, Error> {
        let options = if request["method"] == "confirm" {
            vec!["Yes".to_owned(), "No".to_owned()]
        } else {
            request["options"]
                .members()
                .filter_map(|s| s.as_str().map(str::to_owned))
                .collect()
        };
        let initial = request["initialIndex"]
            .as_usize()
            .filter(|&i| i < options.len())
            .unwrap_or(0);
        let mut selector = Self {
            deadline: request["timeout"]
                .as_u64()
                .filter(|&ms| ms > 0)
                .and_then(|ms| {
                    std::time::Instant::now().checked_add(std::time::Duration::from_millis(ms))
                }),
            displayed_seconds: None,
            term: Terminal::open(crate::terminal::Mode::Selector)?,
            request,
            options,
            index: initial,
            cut: false,
            opened: std::time::Instant::now(),
            settled: false,
            approval: false,
        };
        selector.render()?;
        Ok(selector)
    }
    pub fn id(&self) -> &json::JsonValue {
        &self.request["id"]
    }
    fn seconds_left(&self) -> Option<u64> {
        self.deadline.map(|end| {
            let remaining = end.saturating_duration_since(std::time::Instant::now());
            remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0)
        })
    }
    fn render(&mut self) -> Result<(), Error> {
        let was_cut = self.cut;
        self.draw()?;
        // An approval whose preview stops fitting (on open or after a resize)
        // moves to its safe choice, so Enter never approves an unseen command.
        if self.cut
            && !was_cut
            && let Some(i) = self.request["cutDefault"].as_usize()
            && i < self.options.len()
            && self.index != i
        {
            self.index = i;
            self.draw()?;
        }
        Ok(())
    }
    fn draw(&mut self) -> Result<(), Error> {
        self.displayed_seconds = self.seconds_left();
        let term = &mut self.term;
        write!(term.output, "\x1b[H\x1b[2J")?;
        let mut rows = 0;
        // Keep room for up to three options, a blank row and the hint: on a short
        // terminal the message (an approval preview) is cut, not the choices.
        let max_rows = term
            .height
            .saturating_sub(self.options.len().min(3) + 5)
            .max(1);
        let mut cut = false;
        for field in ["title", "message"] {
            if let Some(text) = self.request[field].as_str() {
                let label = if field == "title"
                    && let Some(seconds) = self.displayed_seconds
                {
                    std::borrow::Cow::Owned(format!("{text} ({seconds}s)"))
                } else {
                    std::borrow::Cow::Borrowed(text)
                };
                // Wrap rather than clip, so a long path or question stays readable.
                // A line that fits is printed as is: wrapping collapses runs of spaces.
                for line in label.lines() {
                    let line = clean(line);
                    let wrapped = if line.width() <= term.width {
                        vec![line]
                    } else if field == "title"
                        && self.request["message"].is_string()
                        && max_rows <= 3
                    {
                        // Too short to wrap the question and still show what is
                        // being asked about (the command): keep the title to one row.
                        vec![clipped_ellipsis(&line, term.width)]
                    } else {
                        wrap_with_hang(&line, "", "", term.width)
                    };
                    for row in wrapped {
                        if field == "message" && rows >= max_rows {
                            if !cut {
                                cut = true;
                                rows += 1;
                                writeln!(term.output, "{}\r", crate::canvas::muted("…"))?;
                            }
                            break;
                        }
                        rows += 1;
                        // Pi: an accent bold title; typo's message line is secondary.
                        let row = if field == "title" {
                            crate::canvas::bold_accent(&row)
                        } else {
                            crate::canvas::muted(&row)
                        };
                        writeln!(term.output, "{row}\r")?;
                    }
                }
            }
        }
        self.cut = cut;
        if self.request["message"].is_string() {
            writeln!(term.output, "\r")?;
            rows += 1;
        }
        if let Some(description) = self.request["description"].as_str() {
            term.description(description)?;
        }
        // The question may wrap; the options get what is left of the screen.
        let visible = term.height.saturating_sub(rows.max(2) + 3).max(1);
        let start = (self.index + 1).saturating_sub(visible);
        for (i, option) in self.options.iter().enumerate().skip(start).take(visible) {
            let label = clipped_ellipsis(option, term.width.saturating_sub(2));
            let row = if self.index == i {
                crate::canvas::accent(&format!("→ {label}"))
            } else {
                format!("  {label}")
            };
            writeln!(term.output, "{row}\r")?;
        }
        let hint = if self.approval {
            approval_hint(
                &term.key_label(Key::Up, "↑"),
                &term.key_label(Key::Down, "↓"),
                &term.key_label(Key::Enter, "Enter"),
                &term.key_label(Key::Cancel, "Esc"),
                term.width.saturating_sub(1),
            )
        } else {
            term.selection_hint("select", true)
        };
        let hint = clipped_ellipsis(&hint, term.width.saturating_sub(1));
        // Dim like every other dialog's hint, so it does not read as a fourth choice.
        write!(term.output, "{}", crate::canvas::dim(&hint))?;
        term.output.flush()?;
        Ok(())
    }
    pub fn poll(&mut self) -> Result<Option<json::JsonValue>, Error> {
        let Some(key) = self.term.poll_key()? else {
            if self.displayed_seconds != self.seconds_left() || self.settle_due() {
                self.render()?;
            }
            return Ok(None);
        };
        self.handle_key(key)
    }
    /// The editor stops drawing within ~20 ms of a dialog opening, but a frame
    /// already in flight can overwrite the first paint; paint once more after
    /// that window so the dialog never waits for a key to appear.
    const SETTLE: std::time::Duration = std::time::Duration::from_millis(150);
    fn settle_due(&mut self) -> bool {
        let due = !self.settled && self.opened.elapsed() >= Self::SETTLE;
        self.settled |= due;
        due
    }
    /// Block for the next key, repainting once after the settle window.
    fn next_key(&mut self) -> Result<Key, Error> {
        if !self.settled {
            let wait = Self::SETTLE.saturating_sub(self.opened.elapsed());
            if let Some(key) = self.term.wait_key(wait)? {
                return Ok(key);
            }
            self.settled = true;
            self.render()?;
        }
        Ok(self.term.key()?)
    }
    fn handle_key(&mut self, key: Key) -> Result<Option<json::JsonValue>, Error> {
        let id = self.id().clone();
        match key {
            Key::Up | Key::Text('k') => self.index = self.index.saturating_sub(1),
            Key::Down | Key::Text('j') => {
                self.index = (self.index + 1).min(self.options.len().saturating_sub(1))
            }
            Key::Cancel | Key::Interrupt | Key::Eof => {
                return Ok(Some(json::object! {id:id,cancelled:true}));
            }
            Key::Enter => {
                if let Some(option) = self.options.get(self.index).filter(|s| !s.is_empty()) {
                    return Ok(Some(if self.request["method"] == "confirm" {
                        json::object! {id:id,confirmed:self.index==0}
                    } else {
                        json::object! {id:id,value:option.as_str()}
                    }));
                }
            }
            Key::Resize => {}
            _ => return Ok(None),
        }
        self.render()?;
        Ok(None)
    }
}

pub fn select_dialog(title: &str, options: &[&str]) -> Result<Option<String>, Error> {
    select_dialog_with_message(title, None, options, None, false)
}

/// The approval dialog's hint: says that Esc denies, and drops whole parts when
/// narrow (navigation first) so the safe key is never the part cut off.
pub(crate) fn approval_hint(up: &str, down: &str, enter: &str, cancel: &str, width: usize) -> String {
    let nav = if up == "↑" && down == "↓" { "↑↓".to_owned() } else { format!("{up}/{down}") };
    [
        format!("{nav} select   {enter} choose   {cancel} deny"),
        format!("{enter} choose   {cancel} deny"),
        format!("{cancel} deny"),
    ]
    .into_iter()
    .find(|hint| hint.width() <= width)
    .unwrap_or_else(|| format!("{cancel} deny"))
}

/// A tool approval: `select_dialog_with_message` with the approval hint.
pub fn approval_dialog(
    title: &str,
    message: &str,
    options: &[&str],
    cut_default: usize,
    start_on_cut_default: bool,
) -> Result<Option<String>, Error> {
    select_dialog_inner(title, Some(message), options, Some(cut_default), start_on_cut_default, true)
}

/// A select dialog with a secondary message (a reason or preview) under the title.
pub fn select_dialog_with_message(
    title: &str,
    message: Option<&str>,
    options: &[&str],
    cut_default: Option<usize>,
    start_on_cut_default: bool,
) -> Result<Option<String>, Error> {
    select_dialog_inner(title, message, options, cut_default, start_on_cut_default, false)
}

fn select_dialog_inner(
    title: &str,
    message: Option<&str>,
    options: &[&str],
    cut_default: Option<usize>,
    start_on_cut_default: bool,
    approval: bool,
) -> Result<Option<String>, Error> {
    let mut request = json::object! {
        method: "select",
        title: title,
        options: options.to_vec(),
    };
    if let Some(i) = cut_default {
        request["cutDefault"] = i.into();
        if start_on_cut_default {
            request["initialIndex"] = i.into();
        }
    }
    if let Some(message) = message {
        request["message"] = message.into();
    }
    let mut selector = ExtensionSelector::open(request)?;
    if approval {
        // `open` already painted with the plain hint; repaint with the approval one.
        selector.approval = true;
        selector.render()?;
    }
    loop {
        let key = selector.next_key()?;
        if let Some(reply) = selector.handle_key(key)? {
            return Ok(reply["value"].as_str().map(str::to_owned));
        }
    }
}

/// Pi's `/resume` header (session-selector.js:108-129): the title on the left; the
/// `◉`/`○` scope, `Name:` and `Sort:` on the right, plus typo's `(k/N)` count. When
/// narrow, whole parts drop in this order: title, Sort, Name, the inactive scope.
fn resume_header(all: bool, sort: &str, named: bool, counter: &str, width: usize) -> String {
    use crate::canvas::{accent, bold_accent, muted};
    let title = if all { "Resume Session (All)" } else { "Resume Session (Current Folder)" };
    let (active, inactive) = if all {
        (("◉ All", false), ("○ Current Folder | ", true))
    } else {
        (("◉ Current Folder", true), (" | ○ All", false))
    };
    let name = if named { "Named" } else { "All" };
    // (plain text, styled text) for each right-hand part, in display order.
    let parts = |keep_inactive: bool, keep_name: bool, keep_sort: bool| {
        let mut plain = String::new();
        let mut styled = String::new();
        let scope_first = inactive.1;
        if keep_inactive && scope_first {
            plain.push_str(inactive.0);
            styled.push_str(&muted(inactive.0));
        }
        plain.push_str(active.0);
        styled.push_str(&accent(active.0));
        if keep_inactive && !scope_first {
            plain.push_str(inactive.0);
            styled.push_str(&muted(inactive.0));
        }
        if keep_name {
            plain.push_str(&format!("  Name: {name}"));
            styled.push_str(&format!("  {}{}", muted("Name: "), accent(name)));
        }
        if keep_sort {
            plain.push_str(&format!("  Sort: {sort}"));
            styled.push_str(&format!("  {}{}", muted("Sort: "), accent(sort)));
        }
        if !counter.is_empty() {
            plain.push_str(&format!(" {counter}"));
            styled.push_str(&format!(" {}", muted(counter)));
        }
        (crate::width::visible_width(&plain), styled)
    };
    let title_w = crate::width::visible_width(title);
    for (keep_title, i, n, s) in [
        (true, true, true, true),
        (false, true, true, true),
        (false, true, true, false),
        (false, true, false, false),
        (false, false, false, false),
    ] {
        let (right_w, right) = parts(i, n, s);
        let need = if keep_title { title_w + 1 + right_w } else { right_w };
        if need <= width {
            let left = if keep_title { bold_accent(title) } else { String::new() };
            let used = if keep_title { title_w } else { 0 };
            return format!("{left}{}{right}", " ".repeat(width - right_w - used));
        }
    }
    clipped_ellipsis(&format!("{} {counter}", active.0), width)
}

/// A title with a `(k/N)` count: on a narrow terminal the title is shortened
/// with "…" and the count kept, instead of the terminal wrapping or cutting it.
pub(crate) fn title_with_count(title: &str, counter: &str, width: usize) -> String {
    let counter_w = crate::width::visible_width(counter);
    if crate::width::visible_width(title) + counter_w <= width || counter_w + 8 > width {
        clipped_ellipsis(&format!("{title}{counter}"), width)
    } else {
        format!("{}{counter}", clipped_ellipsis(title, width - counter_w))
    }
}

pub fn confirm(message: &str) -> Result<bool, Error> {
    let mut term = Terminal::open(crate::terminal::Mode::Selector)?;
    loop {
        let hint = term.selection_hint("confirm", false);
        write!(term.output, "\x1b[H\x1b[2J{}\r\n{hint}", clean(message))?;
        match term.key()? {
            Key::Enter => return Ok(true),
            Key::Cancel | Key::Interrupt | Key::Eof => return Ok(false),
            _ => {}
        }
    }
}

/// The choices of the trust prompt, safest first when asking for the first time.
pub fn trust_options(cwd: &Path, current: Option<bool>) -> Vec<(Option<&Path>, bool, String)> {
    let mut options = Vec::new();
    if current.is_none() {
        options.push((None, false, "Don't trust this time".to_owned()));
        options.push((None, true, "Trust this session only".to_owned()));
        options.push((Some(cwd), true, "Always trust this folder".to_owned()));
    } else {
        options.push((Some(cwd), true, "Trust this folder".to_owned()));
    }
    if let Some(parent) = cwd.parent() {
        options.push((Some(parent), true, format!("Trust the parent folder ({})", parent.display())));
    }
    options.push((Some(cwd), false, if current.is_none() { "Never trust this folder" } else { "Do not trust this folder" }.to_owned()));
    options
}

/// Lines describing what a folder would load, for both trust prompts.
pub fn trust_summary_lines(cwd: &Path) -> Vec<String> {
    let items = crate::resources::project_summary(cwd);
    if items.is_empty() {
        return vec!["Nothing in it that Typo would load or run.".to_owned()];
    }
    items.into_iter().map(|(runs, text)| format!("{} {text}", if runs { "!" } else { "·" })).collect()
}

/// Keeps `summary` within `budget` rows by dropping plain lines from the end. Lines marked `!` run
/// code and are why the prompt exists, so they stay even when they do not fit.
fn fit_summary(mut summary: Vec<String>, budget: usize) -> Vec<String> {
    while summary.len() > budget.max(1) {
        let Some(plain) = summary.iter().rposition(|l| !l.starts_with('!')) else { break };
        summary.remove(plain);
    }
    summary
}

pub fn select_trust(cwd: &Path, current: Option<bool>) -> Result<Option<bool>, Error> {
    let cwd = cwd.canonicalize()?;
    let cwd = cwd.as_path();
    let dir = crate::resources::agent_dir()?;
    let store = crate::resources::config(&dir, "trust.json")?;
    let saved = crate::resources::saved_trust(&store, cwd)?;
    let label = |value| if value { "trusted" } else { "untrusted" };
    let saved_text = match saved {
        Some((path, value)) if path != cwd => {
            format!("{} (inherited from {})", label(value), path.display())
        }
        Some((path, value)) => format!("{} ({})", label(value), path.display()),
        None => "none".to_owned(),
    };
    let options = trust_options(cwd, current);
    let initial = options
        .iter()
        .position(|(path, value, _)| path.is_some_and(|p| Some((p, *value)) == saved));
    let mut selected = initial.unwrap_or(0);
    let mut term = Terminal::open(crate::terminal::Mode::Selector)?;
    // No agent, and so no theme, exists yet: paint in the user's configured theme (default obsidian).
    let configured = crate::resources::config(&dir, "settings.json").ok().and_then(|s| s["theme"].as_str().map(str::to_owned));
    let _ = crate::interactive::markdown::Markdown::startup(configured.as_deref());
    loop {
        let mut screen = crate::canvas::clear_screen_seq();
        let push_row = |buf: &mut String, row: &str| {
            buf.push_str(&crate::canvas::paint_line(row));
            buf.push_str("\r\n");
        };
        // How many choices are listed (a window around the selection) and whether the hint fits.
        let (mut shown, mut hint) = (options.len(), true);
        if let Some(current) = current {
            push_row(&mut screen, &crate::canvas::bold_accent("Project trust"));
            push_row(
                &mut screen,
                &crate::canvas::muted(&tail_ellipsis(&clean(&cwd.to_string_lossy()), term.width.saturating_sub(1))),
            );
            push_row(
                &mut screen,
                &crate::canvas::dim(&format!(
                    "Saved decision: {}",
                    clipped(&saved_text, term.width.saturating_sub(16))
                )),
            );
            push_row(
                &mut screen,
                &crate::canvas::dim(&format!("Current session: {}", label(current))),
            );
        } else {
            // Never draw more rows than the terminal has, or the top scrolls away. Warnings (`!`)
            // are why the prompt exists: the choices shrink to a window around the selection,
            // then the hint and the title go, before a warning is hidden.
            let height = term.height.max(1);
            let all = trust_summary_lines(cwd);
            let warnings = all.iter().filter(|l| l.starts_with('!')).count();
            shown = options.len().min(height.saturating_sub(warnings + 2)).max(1);
            let mut summary = fit_summary(all, height.saturating_sub(shown + 2));
            summary.truncate(height.saturating_sub(shown));
            hint = height > summary.len() + shown;
            let title = height > summary.len() + shown + 1;
            // Title, "contains", the summary, the choices and the hint; the folder path and the
            // blank and explanation rows are given up first on a short terminal.
            let tight = 1 + 1 + summary.len() + shown + 1;
            if title {
                push_row(
                    &mut screen,
                    &crate::canvas::bold_accent("Trust this folder?"),
                );
            }
            if term.height >= tight + 1 {
                push_row(
                    &mut screen,
                    &crate::canvas::muted(&clipped_ellipsis(&cwd.to_string_lossy(), term.width)),
                );
            }
            // On a short terminal the blank rows and the explanation go first: the title, the
            // contents and the choices matter most.
            // The explanation wraps instead of being cut: it is the one sentence
            // that says what trusting does.
            let explanation = wrap_with_hang(
                "Is this a project you created or trust? Trusting it lets Typo load what is in it and run it.",
                "",
                "",
                term.width.saturating_sub(1).max(10),
            );
            // The sentence goes before the blank rows do: it needs the path row and
            // its own rows; the blanks need three more.
            let explain = term.height >= tight + 1 + explanation.len();
            let roomy = explain && term.height >= tight + 1 + explanation.len() + 3;
            if roomy {
                push_row(&mut screen, "");
            }
            if explain {
                for row in &explanation {
                    push_row(&mut screen, &crate::canvas::muted(row));
                }
            }
            if roomy {
                push_row(&mut screen, "");
            }
            if term.height >= tight {
                push_row(&mut screen, &crate::canvas::bold_accent("This folder contains:"));
            }
            for line in summary {
                let clipped_line = clipped_ellipsis(&line, term.width.saturating_sub(2));
                let styled = if line.starts_with('!') { crate::canvas::warning(&clipped_line) } else { crate::canvas::muted(&clipped_line) };
                push_row(&mut screen, &format!("  {styled}"));
            }
            if roomy {
                push_row(&mut screen, "");
            }
        }
        let first = (selected + 1).saturating_sub(shown);
        for (i, (_, _, option)) in options.iter().enumerate().skip(first).take(shown) {
            let cursor = if i == selected { "→" } else { " " };
            let marker = if Some(i) == initial { "✓" } else { " " };
            let row = format!(
                "{cursor} {marker} {}",
                clipped_ellipsis(option, term.width.saturating_sub(4))
            );
            let styled = if i == selected {
                crate::canvas::selected_row(&row)
            } else {
                row
            };
            push_row(&mut screen, &styled);
        }
        if hint {
            push_row(
                &mut screen,
                &crate::canvas::dim(&clipped_ellipsis(
                    &term.selection_hint("save", true),
                    term.width.saturating_sub(1).max(1),
                )),
            );
        }
        // No newline after the last row: it would scroll the title off a short terminal.
        screen.truncate(screen.len() - 2);
        term.output.write_all(screen.as_bytes())?;
        term.output.flush()?;
        match term.key()? {
            Key::Up | Key::Text('k') => selected = selected.saturating_sub(1),
            Key::Down | Key::Text('j') => selected = (selected + 1).min(options.len() - 1),
            Key::Cancel | Key::Interrupt | Key::Eof => return Ok(None),
            Key::Enter => {
                let (path, trusted, _) = &options[selected];
                let Some(path) = *path else {
                    return Ok(Some(*trusted));
                };
                crate::resources::save_project_trust(&dir, cwd, path, *trusted)?;
                return Ok(Some(*trusted));
            }
            _ => {}
        }
    }
}

pub fn select_fork(messages: &[(&str, String)]) -> Result<Option<usize>, Error> {
    let Some(mut selected) = messages.len().checked_sub(1) else {
        return Ok(None);
    };
    let mut term = Terminal::open(crate::terminal::Mode::Selector)?;
    const DESCRIPTION: &str =
        "Select a user message to copy the active path up to that point into a new session";
    loop {
        // Pi's layout (user-message-selector.js:39-104): title, muted description, rules in
        // the border colour, `› ` accent cursor with bold text, muted "Message i of N".
        // Short terminals drop the rules and blank rows and keep one description row.
        let w = term.width.max(20);
        let full = term.height >= 16;
        let rule = || match crate::canvas::border_pair() {
            Some((start, end)) => format!("{start}{}{end}", "─".repeat(w.saturating_sub(1))),
            None => "─".repeat(w.saturating_sub(1)),
        };
        let description: Vec<String> = if full {
            let mut rows = wrap_with_hang(DESCRIPTION, " ", " ", w.saturating_sub(1));
            if rows.len() > 2 {
                let rest = rows[1..].join(" ");
                rows.truncate(1);
                rows.push(clipped_ellipsis(&rest, w.saturating_sub(1)));
            }
            rows
        } else {
            vec![clipped_ellipsis(&format!(" {DESCRIPTION}"), w.saturating_sub(1))]
        };
        let mut head: Vec<String> = Vec::new();
        if full {
            head.push(String::new());
        }
        head.push(crate::canvas::bold_accent(&clipped_ellipsis(" Fork from Message", w.saturating_sub(1))));
        head.extend(description.iter().map(|row| crate::canvas::muted(row)));
        if full {
            head.extend([String::new(), rule(), String::new()]);
        }
        // Rows below the list: (scroll position), closing blank + rule, hint.
        let tail_rows = if full { 4 } else { 2 };
        let count = (term.height.saturating_sub(head.len() + tail_rows) / 3)
            .clamp(1, 10)
            .min(messages.len());
        let start = selected
            .saturating_sub(count / 2)
            .min(messages.len() - count);
        let mut screen = crate::canvas::clear_screen_seq();
        let mut push_row = |row: &str| {
            screen.push_str(&crate::canvas::paint_line(row));
            screen.push_str("\r\n");
        };
        for row in &head {
            push_row(row);
        }
        for (i, (_, text)) in messages.iter().enumerate().skip(start).take(count) {
            let label = crate::tasks_loop::goal_label(text).unwrap_or_else(|| text.trim().to_owned());
            let label = clipped_ellipsis(&label, w.saturating_sub(3));
            if i == selected {
                push_row(&format!("{}\x1b[1m{label}\x1b[22m", crate::canvas::accent("› ")));
            } else {
                push_row(&format!("  {label}"));
            }
            push_row(&crate::canvas::muted(&format!("  Message {} of {}", i + 1, messages.len())));
            push_row("");
        }
        if count < messages.len() {
            push_row(&crate::canvas::muted(&format!("  ({}/{})", selected + 1, messages.len())));
        }
        if full {
            push_row("");
            push_row(&rule());
        }
        screen.push_str(&crate::canvas::paint_line(&crate::canvas::dim(&clipped_ellipsis(
            &term.selection_hint("fork", true),
            w.saturating_sub(1),
        ))));
        term.output.write_all(screen.as_bytes())?;
        match term.key()? {
            Key::Up => selected = (selected + messages.len() - 1) % messages.len(),
            Key::Down => selected = (selected + 1) % messages.len(),
            Key::Enter => return Ok(Some(selected)),
            Key::Cancel | Key::Interrupt | Key::Eof => return Ok(None),
            _ => {}
        }
    }
}

/// One model entry displayed inside the provider-tabbed `/model` modal.
pub struct ModelPickerItem {
    pub provider_key: String,
    pub provider_label: String,
    /// Lowercase, undecorated ID used for matching.
    pub model_id: String,
    /// Lowercase model name cached for matching.
    pub search_name: String,
    /// ID shown in the active tab, including any display-only marker.
    pub display_id: String,
    /// Name and display-only badges shown beside the ID.
    pub display_name: String,
    pub scoped: bool,
}

/// Outcome of the `/model` modal picker.
pub enum ModelPick {
    Selected { index: usize, persist: bool },
    AddProvider,
}

// Match each token in one real field. Joining a repeated ID, display name
// and badges lets fuzzy matches cross column boundaries (e.g. "ultrult").
fn model_picker_score(query: &Query, item: &ModelPickerItem) -> Option<i64> {
    let fields = [item.model_id.as_str(), item.search_name.as_str()];
    match query {
        Query::Regex(_) => fields.iter().filter_map(|field| query.score(field)).min(),
        Query::Words(words) => words.iter().try_fold(0i64, |total, (phrase, word)| {
            let best = fields
                .iter()
                .filter_map(|field| {
                    if *phrase {
                        field.find(word).map(|at| at as i64)
                    } else {
                        crate::fuzzy::score_word(field, word)
                    }
                })
                .min()?;
            Some(total.saturating_add(best))
        }),
    }
}

fn model_picker_rows(
    items: &[ModelPickerItem],
    active_key: &str,
    only_scoped: bool,
    query: &Query,
) -> Vec<(usize, i64)> {
    let mut rows: Vec<_> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| item.provider_key == active_key && (!only_scoped || item.scoped))
        .filter_map(|(index, item)| Some((index, model_picker_score(query, item)?)))
        .collect();
    rows.sort_by_key(|row| row.1);
    rows
}

fn parse_model_query(query: &str) -> Query {
    if query.trim_start().starts_with("re:") || !query.contains('"') {
        return Query::parse_filter(query);
    }
    if !query.matches('"').count().is_multiple_of(2) {
        return Query::parse_filter(query);
    }
    let normalized = query
        .split('"')
        .enumerate()
        .map(|(index, part)| {
            if index.is_multiple_of(2) {
                part.replace('/', " ")
            } else {
                part.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\"");
    Query::parse(&normalized)
}

/// Explicit provider arguments to /model select a tab once. Typing inside
/// the picker never calls this function, including when a tab has no results.
fn model_query_for_provider<'a>(query: &'a str, prefix: &str) -> &'a str {
    if prefix.is_empty() || query.starts_with("re:") {
        return query;
    }
    if let Some((head, rest)) = query.split_at_checked(prefix.len())
        && head.eq_ignore_ascii_case(prefix)
        && (rest.is_empty() || rest.starts_with('/') || rest.starts_with(char::is_whitespace))
    {
        return rest.strip_prefix('/').unwrap_or(rest).trim();
    }
    query
}

fn initial_model_tab(
    items: &[ModelPickerItem],
    tabs: &[(String, String)],
    only_scoped: bool,
    query: &str,
) -> Option<(usize, String)> {
    let input = query.trim();
    if input.is_empty() {
        return None;
    }
    for (index, (key, label)) in tabs.iter().enumerate() {
        for prefix in [key, label] {
            let remaining = model_query_for_provider(input, prefix);
            if remaining != input {
                return Some((index, remaining.to_owned()));
            }
        }
    }
    let parsed = parse_model_query(input);
    let best = items
        .iter()
        .filter(|item| !only_scoped || item.scoped)
        .filter_map(|item| Some((item, model_picker_score(&parsed, item)?)))
        .min_by_key(|(_, score)| *score)?
        .0;
    let index = tabs.iter().position(|(key, _)| *key == best.provider_key)?;
    Some((index, input.to_owned()))
}

fn model_picker_hint(cancel_key: &str, inner_width: usize) -> String {
    if inner_width >= 68 {
        format!("←→ tab · ↑↓ select · Enter pick · Ctrl+S set default · {cancel_key} cancel")
    } else if inner_width >= 54 {
        format!("←→ tab · ↑↓ · Enter · Ctrl+S set default · {cancel_key} cancel")
    } else if inner_width >= 32 {
        format!("←→ tab · Enter · {cancel_key} cancel")
    } else {
        format!("Enter · {cancel_key}")
    }
}

fn active_provider_chip(label: &str, inner_width: usize) -> String {
    let label_width = inner_width.saturating_sub(8);
    let clipped_label = clipped_ellipsis(label, label_width);
    format!("[ {clipped_label} ]")
}

fn provider_tab_start(tabs: &[(String, String)], active_tab: usize, inner_width: usize) -> usize {
    for candidate in 0..=active_tab {
        let mut width = usize::from(candidate > 0) * 2;
        for (index, (_, label)) in tabs.iter().enumerate().skip(candidate) {
            let chip = if index == active_tab {
                active_provider_chip(label, inner_width)
            } else {
                format!(" {label} ")
            };
            let chip_width = crate::width::visible_width(&chip);
            let reserve = if index + 1 < tabs.len() { 2 } else { 0 };
            if width + chip_width + reserve > inner_width {
                break;
            }
            width += chip_width + usize::from(width + chip_width < inner_width);
            if index == active_tab {
                return candidate;
            }
        }
    }
    active_tab
}

pub fn select_model(
    items: &[ModelPickerItem],
    initial: &str,
    current: Option<usize>,
) -> Result<Option<ModelPick>, Error> {
    let mut term = Terminal::open(crate::terminal::Mode::ModelSelector)?;
    let mut query = initial.to_owned();
    let has_scope = items.iter().any(|it| it.scoped);
    let mut only_scoped = has_scope;

    // Build ordered unique provider tabs: FreePi first, then other providers, then "+ Add provider".
    let mut tabs: Vec<(String, String)> = Vec::new();
    for item in items {
        if !tabs.iter().any(|(k, _)| k == &item.provider_key) {
            tabs.push((item.provider_key.clone(), item.provider_label.clone()));
        }
    }
    const ADD_TAB_KEY: &str = "__add_provider__";
    tabs.push((ADD_TAB_KEY.to_owned(), "+ Add provider".to_owned()));

    let mut active_tab: usize = current
        .and_then(|cur| items.get(cur))
        .and_then(|it| tabs.iter().position(|(k, _)| k == &it.provider_key))
        .unwrap_or(0);
    if let Some((best_tab, model_query)) = initial_model_tab(items, &tabs, only_scoped, &query) {
        active_tab = best_tab;
        query = model_query;
    }
    let mut filter = parse_model_query(&query);
    let mut highlight_current = true;
    let mut cursor: usize = 0;

    // Rows the last frame drew, so a resize can clear what the new frame does not cover.
    let mut last_rows: Option<std::ops::Range<usize>> = None;
    loop {
        let is_add_tab = tabs
            .get(active_tab)
            .is_some_and(|(k, _)| k == ADD_TAB_KEY);
        let active_key = tabs
            .get(active_tab)
            .map(|(k, _)| k.as_str())
            .unwrap_or("");

        let rows: Vec<(usize, i64)> = if is_add_tab {
            Vec::new()
        } else {
            model_picker_rows(items, active_key, only_scoped, &filter)
        };

        if highlight_current {
            cursor = if query.is_empty() {
                rows.iter()
                    .position(|(i, _)| Some(*i) == current)
                    .unwrap_or(0)
            } else {
                0
            };
            highlight_current = false;
        }
        cursor = cursor.min(rows.len().saturating_sub(1));

        // Centered floating modal geometry — never clears the underlying screen.
        let box_w = term.width.saturating_sub(4).clamp(40, 92).min(term.width.max(20));
        let inner_w = box_w.saturating_sub(4);
        let overhead = 6 + usize::from(has_scope); // top, tabs, div, search, div, hint, bottom
        let list_h = if term.height < 10 {
            term.height.saturating_sub(4).max(1)
        } else {
            let max_box_h = term.height.saturating_sub(2).clamp(12, 22);
            max_box_h.saturating_sub(overhead).max(4)
        };
        let start = cursor
            .saturating_sub(list_h / 2)
            .min(rows.len().saturating_sub(list_h));

        let pad_to = |plain: &str, width: usize| -> String {
            let c = clipped(plain, width);
            let w = crate::width::visible_width(&c);
            format!("{c}{}", " ".repeat(width.saturating_sub(w)))
        };

        let mut modal_lines: Vec<String> = Vec::new();

        // Top border with title
        let title_text = if is_add_tab {
            " Select model · Add provider ".to_owned()
        } else {
            format!(" Select model ({}) ", rows.len())
        };
        let top_dashes = box_w
            .saturating_sub(2)
            .saturating_sub(crate::width::visible_width(&title_text));
        modal_lines.push(format!(
            "{}{}{}{}",
            crate::canvas::border_accent("╭"),
            crate::canvas::bold_accent(&title_text),
            crate::canvas::border_accent(&"─".repeat(top_dashes)),
            crate::canvas::border_accent("╮"),
        ));

        // Provider tab bar (horizontally scrolls to keep active_tab visible)
        let mut tab_bar = String::new();
        let mut tab_vis = 0usize;
        // Start from a tab index that ensures active_tab fits inside inner_w.
        let tab_start = provider_tab_start(&tabs, active_tab, inner_w);
        if tab_start > 0 {
            tab_bar.push_str(&crate::canvas::dim("‹ "));
            tab_vis += 2;
        }
        let mut truncated_right = false;
        for (idx, (_, lbl)) in tabs.iter().enumerate().skip(tab_start) {
            let chip = if idx == active_tab {
                active_provider_chip(lbl, inner_w)
            } else {
                format!(" {lbl} ")
            };
            let cw = crate::width::visible_width(&chip);
            let reserve = if idx + 1 < tabs.len() { 2 } else { 0 };
            if tab_vis + cw + reserve > inner_w {
                truncated_right = true;
                break;
            }
            if idx == active_tab {
                tab_bar.push_str(&crate::canvas::bold_accent(&chip));
            } else {
                tab_bar.push_str(&crate::canvas::muted(&chip));
            }
            tab_vis += cw;
            if tab_vis + 1 <= inner_w {
                tab_bar.push(' ');
                tab_vis += 1;
            }
        }
        if truncated_right && tab_vis + 1 <= inner_w {
            tab_bar.push_str(&crate::canvas::dim("›"));
            tab_vis += 1;
        }
        tab_bar.push_str(&" ".repeat(inner_w.saturating_sub(tab_vis)));
        modal_lines.push(format!(
            "{} {} {}",
            crate::canvas::border_accent("│"),
            tab_bar,
            crate::canvas::border_accent("│"),
        ));

        // Search bar
        let search_plain = format!("Search: {}█", query);
        modal_lines.push(format!(
            "{} {} {}",
            crate::canvas::border_accent("│"),
            crate::canvas::accent(&pad_to(&search_plain, inner_w)),
            crate::canvas::border_accent("│"),
        ));

        if has_scope {
            let scope_plain = format!(
                "Scope: {}   {} switch",
                if only_scoped { "scoped" } else { "all" },
                term.scope_key_label()
            );
            modal_lines.push(format!(
                "{} {} {}",
                crate::canvas::border_accent("│"),
                crate::canvas::dim(&pad_to(&scope_plain, inner_w)),
                crate::canvas::border_accent("│"),
            ));
        }

        // Divider above model list
        modal_lines.push(crate::canvas::border_accent(&format!(
            "├{}┤",
            "─".repeat(box_w.saturating_sub(2))
        )));

        // Single-list body for the active provider tab
        if is_add_tab {
            let lines = [
                "",
                "  Add a new provider (Anthropic, OpenAI, OpenRouter, Google, etc.)",
                "  Bring your own API key or OAuth account for private, ad-free runs.",
                "",
                "  ▸ Press Enter to open provider setup",
            ];
            for row_idx in 0..list_h {
                let text = lines.get(row_idx).copied().unwrap_or("");
                let styled = if row_idx == 4 {
                    crate::canvas::selected_row(&pad_to(text, inner_w))
                } else {
                    crate::canvas::muted(&pad_to(text, inner_w))
                };
                modal_lines.push(format!(
                    "{} {} {}",
                    crate::canvas::border_accent("│"),
                    styled,
                    crate::canvas::border_accent("│"),
                ));
            }
        } else if rows.is_empty() {
            for row_idx in 0..list_h {
                let text = if row_idx == 0 {
                    "  No matches · ←→ switch provider"
                } else {
                    ""
                };
                modal_lines.push(format!(
                    "{} {} {}",
                    crate::canvas::border_accent("│"),
                    crate::canvas::muted(&pad_to(text, inner_w)),
                    crate::canvas::border_accent("│"),
                ));
            }
        } else {
            // Align display IDs and names without parsing decorated labels.
            let natural_id_w = rows
                .iter()
                .skip(start)
                .take(list_h)
                .map(|&(i, _)| crate::width::visible_width(&items[i].display_id))
                .max()
                .unwrap_or(0);
            // The id is what tells rows apart: when ids and a readable description can't
            // both fit (narrow terminals), show ids only rather than truncating every id.
            let show_desc = natural_id_w + 2 + 12 <= inner_w.saturating_sub(2);
            let id_w = natural_id_w.min((inner_w.saturating_sub(2)) * 3 / 5);
            for row_idx in 0..list_h {
                let body = if let Some(&(i, _)) = rows.get(start + row_idx) {
                    let is_sel = (start + row_idx) == cursor;
                    let prefix = if is_sel { "→ " } else { "  " };
                    let item = &items[i];
                    let id = &item.display_id;
                    let desc = &item.display_name;
                    let line = if desc.is_empty() || !show_desc {
                        format!("{prefix}{id}")
                    } else {
                        let id = clipped_ellipsis(id, id_w);
                        let gap = id_w.saturating_sub(crate::width::visible_width(&id)) + 2;
                        format!("{prefix}{id}{}{desc}", " ".repeat(gap))
                    };
                    let line = clipped_ellipsis(&line, inner_w);
                    let text = format!(
                        "{line}{}",
                        " ".repeat(inner_w.saturating_sub(crate::width::visible_width(&line)))
                    );
                    if is_sel {
                        crate::canvas::selected_row(&text)
                    } else {
                        text
                    }
                } else {
                    " ".repeat(inner_w)
                };
                modal_lines.push(format!(
                    "{} {} {}",
                    crate::canvas::border_accent("│"),
                    body,
                    crate::canvas::border_accent("│"),
                ));
            }
        }

        // Divider above hint bar
        modal_lines.push(crate::canvas::border_accent(&format!(
            "├{}┤",
            "─".repeat(box_w.saturating_sub(2))
        )));

        // Hint footer
        let cancel_key = term.key_label(Key::Cancel, "Esc");
        let hint = model_picker_hint(&cancel_key, inner_w);
        modal_lines.push(format!(
            "{} {} {}",
            crate::canvas::border_accent("│"),
            crate::canvas::muted(&pad_to(&hint, inner_w)),
            crate::canvas::border_accent("│"),
        ));

        // Bottom border
        modal_lines.push(crate::canvas::border_accent(&format!(
            "╰{}╯",
            "─".repeat(box_w.saturating_sub(2))
        )));

        let modal_h = modal_lines.len();
        let top_row = term.height.saturating_sub(modal_h) / 2 + 1;
        let left_col = term.width.saturating_sub(box_w) / 2 + 1;

        let mut frame = String::from("\x1b[?25l");
        // After a resize the old box can sit on rows the new one does not cover;
        // clear those, or its corner stays on screen as a ghost.
        let rows_now = top_row..top_row + modal_h;
        if let Some(old) = last_rows.replace(rows_now.clone()) {
            for row in old.filter(|r| !rows_now.contains(r) && *r <= term.height) {
                frame.push_str(&format!("\x1b[{row};1H\x1b[0m\x1b[2K"));
            }
        }
        // Clear each modal row across the full width, so the editor's rules and the
        // welcome card's edges underneath never show beside the box as stray `─`/`│`.
        for (i, line) in modal_lines.iter().enumerate() {
            frame.push_str(&format!(
                "\x1b[{row};1H\x1b[0m\x1b[2K\x1b[{row};{left_col}H{line}\x1b[0m",
                row = top_row + i,
            ));
        }
        term.output.write_all(frame.as_bytes())?;
        term.output.flush()?;

        match term.key()? {
            Key::Scope if has_scope => {
                only_scoped = !only_scoped;
                highlight_current = true;
            }
            Key::Left => {
                active_tab = (active_tab + tabs.len() - 1) % tabs.len();
                cursor = 0;
            }
            Key::Right => {
                active_tab = (active_tab + 1) % tabs.len();
                cursor = 0;
            }
            Key::Delete | Key::Cancel | Key::Interrupt | Key::Eof => return Ok(None),
            key @ (Key::Enter | Key::Sort) => {
                if is_add_tab {
                    return Ok(Some(ModelPick::AddProvider));
                }
                if let Some(&(i, _)) = rows.get(cursor) {
                    return Ok(Some(ModelPick::Selected {
                        index: i,
                        persist: key == Key::Sort,
                    }));
                }
            }
            Key::Up if !rows.is_empty() => cursor = (cursor + rows.len() - 1) % rows.len(),
            Key::Down if !rows.is_empty() => cursor = (cursor + 1) % rows.len(),
            Key::PageUp if !rows.is_empty() => cursor = cursor.saturating_sub(list_h),
            Key::PageDown if !rows.is_empty() => {
                cursor = (cursor + list_h).min(rows.len().saturating_sub(1));
            }
            Key::Home if !rows.is_empty() => cursor = 0,
            Key::End if !rows.is_empty() => cursor = rows.len().saturating_sub(1),
            Key::WordErase => {
                if !query.is_empty() {
                    erase_word(&mut query);
                    filter = parse_model_query(&query);
                    cursor = 0;
                }
            }
            Key::Resize => continue,
            Key::Text(c) => {
                query.push(c);
                filter = parse_model_query(&query);
                cursor = 0;
            }
            Key::Erase => {
                query.pop();
                filter = parse_model_query(&query);
                cursor = 0;
            }
            Key::Clear => {
                query.clear();
                filter = parse_model_query(&query);
                cursor = 0;
            }
            Key::Paste => {
                query.push_str(&clean(&term.paste()?));
                filter = parse_model_query(&query);
                cursor = 0;
            }
            _ => {}
        }
    }
}

/// Centered floating confirmation modal shown when switching from a private
/// provider into FreePi Mode. Never clears the underlying screen.
///
/// When `has_messages` is `true`, returns:
/// - `Some(0)` -> Continue this session with FreePi (send conversation history)
/// - `Some(1)` -> Start a fresh session with FreePi (keep prior chat private)
/// - `Some(2)` or `None` -> Cancel
///
/// When `has_messages` is `false`, returns:
/// - `Some(0)` -> Switch to FreePi (I consent)
/// - `Some(1)` or `None` -> Cancel
pub fn select_freepi_switch_modal(has_messages: bool, model: &str) -> Result<Option<usize>, Error> {
    let mut term = Terminal::open(crate::terminal::Mode::Selector)?;
    let options: Vec<&str> = if has_messages {
        vec![
            "Continue and send chat history",
            "Start fresh and keep history private",
            "Cancel",
        ]
    } else {
        vec!["Switch to FreePi (I consent)", "Cancel"]
    };
    let mut cursor: usize = 0;

    loop {
        let box_w = term.width.min(82).max(4);
        let inner_w = box_w.saturating_sub(4);

        let pad_to = |plain: &str, width: usize| -> String {
            let c = clipped(plain, width);
            let w = crate::width::visible_width(&c);
            format!("{c}{}", " ".repeat(width.saturating_sub(w)))
        };

        let no_color = std::env::var_os("NO_COLOR").is_some();
        let lav = if no_color { "" } else { "\x1b[38;2;167;152;226m" };
        let bold = if no_color { "" } else { "\x1b[1m" };
        let reset = if no_color { "" } else { "\x1b[0m" };
        let border_ch = |s: &str| format!("{lav}{s}{reset}");

        let link = |label: &str, url: &str| -> String {
            format!(
                "{}{}",
                crate::canvas::muted(label),
                crate::canvas::accent(&crate::freepi::ads::osc8(url, url, None))
            )
        };

        let mut modal_lines: Vec<String> = Vec::new();

        // Top border
        let title_plain = " Switch to FreePi Mode ";
        let top_dashes = box_w
            .saturating_sub(2)
            .saturating_sub(crate::width::visible_width(title_plain));
        modal_lines.push(format!(
            "{}{lav}{bold}{title_plain}{reset}{}{}",
            border_ch("╭"),
            border_ch(&"─".repeat(top_dashes)),
            border_ch("╮"),
        ));

        let push_plain = |lines: &mut Vec<String>, text: &str, dim: bool| {
            let cell = pad_to(text, inner_w);
            let styled = if dim {
                crate::canvas::muted(&cell)
            } else {
                cell
            };
            lines.push(format!("{} {styled} {}", border_ch("│"), border_ch("│")));
        };

        for (text, dim) in [
            (model, false),
            ("Some models use paid credits. Free models may show ads. Sessions may be used for training.", false),
            ("Switching means you accept the FreePi Terms and Privacy Policy. Manage privacy in the dashboard.", true),
        ] {
            for line in wrap_with_hang(text, "", "", inner_w) {
                push_plain(&mut modal_lines, &line, dim);
            }
        }
        for (label, path) in [("Terms", "terms"), ("Privacy", "privacy"), ("Dashboard", "dashboard")] {
            let url = format!("https://freepi.ai/{path}");
            let label = if inner_w >= label.len() + 2 + url.len() {
                format!("{label}: ")
            } else {
                String::new()
            };
            let pad = " ".repeat(inner_w.saturating_sub(label.len() + url.len()));
            if url.len() <= inner_w {
                modal_lines.push(format!("{} {}{pad} {}", border_ch("│"), link(&label, &url), border_ch("│")));
            } else {
                for line in wrap_with_hang(&url, "", "", inner_w) {
                    push_plain(&mut modal_lines, &line, false);
                }
            }
        }

        // Divider above choices
        modal_lines.push(border_ch(&format!("├{}┤", "─".repeat(box_w.saturating_sub(2)))));

        // Choices
        for (i, opt) in options.iter().enumerate() {
            let is_sel = i == cursor;
            let prefix = if is_sel { "▸ " } else { "  " };
            for line in wrap_with_hang(opt, prefix, "  ", inner_w) {
                let cell = pad_to(&line, inner_w);
                let styled = if is_sel {
                    crate::canvas::selected_row(&cell)
                } else {
                    cell
                };
                modal_lines.push(format!("{} {styled} {}", border_ch("│"), border_ch("│")));
            }
        }

        // Divider above hint
        modal_lines.push(border_ch(&format!("├{}┤", "─".repeat(box_w.saturating_sub(2)))));

        let hint = "↑↓ select · Enter confirm · Esc cancel";
        modal_lines.push(format!(
            "{} {} {}",
            border_ch("│"),
            crate::canvas::dim(&pad_to(hint, inner_w)),
            border_ch("│"),
        ));

        // Bottom border
        modal_lines.push(border_ch(&format!("╰{}╯", "─".repeat(box_w.saturating_sub(2)))));

        let modal_h = modal_lines.len();
        let top_row = term.height.saturating_sub(modal_h) / 2 + 1;
        let left_col = term.width.saturating_sub(box_w) / 2 + 1;

        let mut frame = String::from("\x1b[?25l");
        // Clear each modal row across the full width, so the editor's rules and the
        // welcome card's edges underneath never show beside the box as stray `─`/`│`.
        for (i, line) in modal_lines.iter().enumerate() {
            frame.push_str(&format!(
                "\x1b[{row};1H\x1b[0m\x1b[2K\x1b[{row};{left_col}H{line}\x1b[0m",
                row = top_row + i,
            ));
        }
        term.output.write_all(frame.as_bytes())?;
        term.output.flush()?;

        match term.key()? {
            Key::Up | Key::Text('k') => cursor = (cursor + options.len() - 1) % options.len(),
            Key::Down | Key::Text('j') => cursor = (cursor + 1) % options.len(),
            Key::Enter => return Ok(Some(cursor)),
            Key::Delete | Key::Cancel | Key::Interrupt | Key::Eof => return Ok(None),
            Key::Resize => continue,
            _ => {}
        }
    }
}

pub fn select_thinking(
    labels: &[String],
    current: Option<usize>,
) -> Result<Option<(usize, bool)>, Error> {
    select_preference(
        crate::terminal::Mode::ThinkingSelector,
        "Thinking Level",
        labels,
        &[],
        "",
        current,
    )
}

#[derive(Clone, Copy)]
pub(crate) enum SettingChoices {
    Static(&'static [&'static str]),
    Dynamic(fn(&str) -> Vec<String>),
    Submenu,
}

pub(crate) struct SettingRow<'a> {
    pub label: &'static str,
    pub description: &'a str,
    pub choices: SettingChoices,
    pub current: String,
}

/// Score text with Pi's preference-picker fuzzy token rules.
pub(crate) fn filter_score(query: &str, text: &str) -> Option<i64> {
    Query::parse_filter(query).score(text)
}

/// Applies changes made in [`settings_menu`]. A handler is one mutable borrow
/// of the owning state, which lets a submenu reuse the same terminal.
pub(crate) trait SettingsHandler {
    fn change(&mut self, index: usize, next: &str) -> Result<String, Error>;
    fn submenu(&mut self, _index: usize, _term: &mut Terminal) -> Result<Option<String>, Error> {
        Ok(None)
    }
}

pub fn settings_menu(
    rows: &mut [SettingRow<'_>],
    handler: &mut impl SettingsHandler,
) -> Result<(), Error> {
    let choices: Vec<Vec<String>> = rows.iter().map(|row| match row.choices {
        SettingChoices::Static(values) => values.iter().map(|&value| value.to_owned()).collect(),
        SettingChoices::Dynamic(choices) => choices(&row.current),
        SettingChoices::Submenu => Vec::new(),
    }).collect();
    let mut query = String::new();
    let mut term = Terminal::open(crate::terminal::Mode::Selector)?;
    let mut selected = 0usize;
    loop {
        let filter = Query::parse(&query);
        let mut visible: Vec<_> = rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| Some((filter.score(&row.label.to_lowercase())?, i)))
            .collect();
        visible.sort_by_key(|(score, _)| *score);
        selected = selected.min(visible.len().saturating_sub(1));
        let height = term.height.saturating_sub(5).clamp(1, 24);
        let start = selected
            .saturating_sub(height / 2)
            .min(visible.len().saturating_sub(height));
        let mut screen = crate::canvas::clear_screen_seq();
        let push_row = |buf: &mut String, row: &str| {
            buf.push_str(&crate::canvas::paint_line(row));
            buf.push_str("\r\n");
        };
        let header = if visible.is_empty() {
            "Settings".to_owned()
        } else {
            format!("Settings  ({}/{})", selected + 1, visible.len())
        };
        push_row(&mut screen, &crate::canvas::bold_accent(&header));
        push_row(
            &mut screen,
            &format!(
                "{}{}",
                crate::canvas::muted("Search: "),
                clipped(&query, term.width.saturating_sub(8))
            ),
        );
        let label_col = visible
            .iter()
            .skip(start)
            .take(height)
            .map(|&(_, i)| rows[i].label.width())
            .max()
            .unwrap_or(16)
            .min(term.width.saturating_sub(14).max(12));
        for (cursor, &(_, i)) in visible.iter().enumerate().skip(start).take(height) {
            let row = &rows[i];
            let marker = if cursor == selected { "→" } else { " " };
            let suffix = if matches!(row.choices, SettingChoices::Submenu) {
                " ›"
            } else {
                ""
            };
            let label_clipped = clipped(row.label, label_col);
            let pad = if query.is_empty() {
                label_col.saturating_sub(label_clipped.width()) + 4
            } else {
                4
            };
            let prefix = format!("{marker} {label_clipped}{}", " ".repeat(pad));
            let full = format!("{prefix}{}{suffix}", row.current);
            let text = clipped(&full, term.width);
            let styled = if cursor == selected {
                crate::canvas::selected_row(&text)
            } else if let Some(val) = text.strip_prefix(&prefix) {
                format!("{prefix}{}", crate::canvas::accent(val))
            } else {
                text
            };
            push_row(&mut screen, &styled);
        }
        let active = visible.get(selected).map(|(_, i)| *i);
        let description = active.map_or("No matching settings", |i| rows[i].description);
        let desc_line = crate::footer::truncate(description, term.width, "…");
        push_row(&mut screen, &crate::canvas::muted(&desc_line));
        screen.push_str(&crate::canvas::paint_line(&crate::canvas::dim(
            &clipped_ellipsis(&term.selection_hint("change", true), term.width),
        )));
        term.output.write_all(screen.as_bytes())?;
        term.output.flush()?;
        let key = term.key()?;
        match key {
            Key::Cancel | Key::Interrupt | Key::Eof => return Ok(()),
            Key::Resize => continue,
            Key::Up if !visible.is_empty() => {
                selected = (selected + visible.len() - 1) % visible.len()
            }
            Key::Down if !visible.is_empty() => selected = (selected + 1) % visible.len(),
            Key::PageUp if !visible.is_empty() => selected = selected.saturating_sub(height),
            Key::PageDown if !visible.is_empty() => {
                selected = (selected + height).min(visible.len().saturating_sub(1))
            }
            Key::Home if !visible.is_empty() => selected = 0,
            Key::End if !visible.is_empty() => selected = visible.len().saturating_sub(1),
            Key::Left | Key::Right if !visible.is_empty() => {
                if let Some(i) = active {
                    let row = &mut rows[i];
                    if matches!(
                        row.choices,
                        SettingChoices::Static(_) | SettingChoices::Dynamic(_)
                    ) {
                        let values = &choices[i];
                        if !values.is_empty() {
                            let cur = values
                                .iter()
                                .position(|v| v == &row.current)
                                .unwrap_or(0);
                            let next = if key == Key::Left {
                                (cur + values.len() - 1) % values.len()
                            } else {
                                (cur + 1) % values.len()
                            };
                            row.current = handler.change(i, &values[next])?;
                        }
                    }
                }
            }
            Key::Enter | Key::Text(' ') if key == Key::Enter || query.is_empty() => {
                if let Some(i) = active {
                    let row = &mut rows[i];
                    match row.choices {
                        SettingChoices::Submenu => {
                            if let Some(current) = handler.submenu(i, &mut term)? {
                                row.current = current;
                            }
                        }
                        SettingChoices::Static(_) | SettingChoices::Dynamic(_) => {
                            let values = &choices[i];
                            let next = values
                                .iter()
                                .position(|v| v == &row.current)
                                .map_or(0, |n| (n + 1) % values.len());
                            row.current = handler.change(i, &values[next])?;
                        }
                    }
                }
            }
            Key::Text(c) => {
                query.push(c);
                selected = 0;
            }
            Key::Paste => {
                query.push_str(&term.paste()?);
                selected = 0;
            }
            Key::WordErase => {
                erase_word(&mut query);
                selected = 0;
            }
            Key::Erase => {
                query.pop();
                selected = 0;
            }
            Key::Clear => {
                query.clear();
                selected = 0;
            }
            _ => {}
        }
    }
}

pub fn select_provider(
    title: &str,
    labels: &[String],
    initial: &str,
) -> Result<Option<usize>, Error> {
    Ok(select_preference(
        crate::terminal::Mode::Selector,
        title,
        labels,
        &[],
        initial,
        None,
    )?
    .map(|(index, _)| index))
}

fn select_preference(
    mode: crate::terminal::Mode,
    title: &str,
    labels: &[String],
    scoped: &[bool],
    initial: &str,
    current: Option<usize>,
) -> Result<Option<(usize, bool)>, Error> {
    let thinking = mode == crate::terminal::Mode::ThinkingSelector;
    let mut term = Terminal::open(mode)?;
    let mut query = initial.to_owned();
    let search: Vec<_> = labels.iter().map(|s| s.to_lowercase()).collect();
    let has_scope = scoped.iter().any(|&included| included);
    let mut only_scoped = has_scope;
    let mut highlight_current = true;
    let mut cursor = 0;
    let mut retain_selection = None;
    loop {
        let filter = Query::parse_filter(&query);
        let mut rows: Vec<_> = search
            .iter()
            .enumerate()
            .filter(|(i, _)| !only_scoped || scoped[*i])
            .filter_map(|(i, s)| Some((i, filter.score(s)?)))
            .collect();
        rows.sort_by_key(|r| r.1);
        if highlight_current {
            cursor = if query.is_empty() {
                rows.iter()
                    .position(|(i, _)| Some(*i) == current)
                    .unwrap_or(0)
            } else {
                0
            };
            highlight_current = false;
        } else if let Some(selected) = retain_selection.take() {
            cursor = rows.iter().position(|(i, _)| *i == selected).unwrap_or(0);
        }
        cursor = cursor.min(rows.len().saturating_sub(1));
        let height = term
            .height
            .saturating_sub(if has_scope { 5 } else { 4 })
            .max(1);
        let start = cursor.saturating_sub(height - 1);
        let mut screen = crate::canvas::clear_screen_seq();
        let push_row = |buf: &mut String, row: &str| {
            buf.push_str(&crate::canvas::paint_line(row));
            buf.push_str("\r\n");
        };
        let counter = if rows.is_empty() { String::new() } else { format!("  ({}/{})", cursor + 1, rows.len()) };
        // Titles may span lines (e.g. /llama access notes): clip each line, count on the first.
        let title_line = title
            .split("\r\n")
            .enumerate()
            .map(|(i, line)| {
                let width = term.width.saturating_sub(1).max(1);
                if i == 0 { title_with_count(line, &counter, width) } else { clipped_ellipsis(line, width) }
            })
            .collect::<Vec<_>>()
            .join("\r\n");
        push_row(&mut screen, &crate::canvas::bold_accent(&title_line));
        push_row(
            &mut screen,
            &format!(
                "{}{}",
                crate::canvas::muted("Search: "),
                clipped(&query, term.width.saturating_sub(8))
            ),
        );
        if has_scope {
            push_row(
                &mut screen,
                &crate::canvas::muted(&format!(
                    "Scope: {}   {} switch",
                    if only_scoped { "scoped" } else { "all" },
                    term.scope_key_label()
                )),
            );
        }
        for (row, &(i, _)) in rows.iter().enumerate().skip(start).take(height) {
            let label = clipped_ellipsis(&labels[i], term.width.saturating_sub(3));
            let line = format!("{} {label}", if row == cursor { "→" } else { " " });
            let styled = if row == cursor {
                crate::canvas::selected_row(&line)
            } else {
                line
            };
            push_row(&mut screen, &styled);
        }
        if rows.is_empty() {
            let empty = if thinking {
                "No matching levels"
            } else if mode == crate::terminal::Mode::Selector {
                "No matching options"
            } else {
                "No matching models"
            };
            push_row(&mut screen, &crate::canvas::muted(empty));
        }
        let width = term.width.saturating_sub(1);
        let mut hint = term.selection_hint("select", true);
        if hint.width() > width {
            hint = term.selection_hint("select", false);
        } else if !thinking && hint.width() + "Type to search   ".len() <= width {
            hint.insert_str(0, "Type to search   ");
        }
        screen.push_str(&crate::canvas::paint_line(&crate::canvas::muted(
            &clipped_ellipsis(&hint, width),
        )));
        term.output.write_all(screen.as_bytes())?;
        term.output.flush()?;
        match term.key()? {
            Key::Scope if has_scope => {
                only_scoped = !only_scoped;
                highlight_current = true;
            }

            Key::Delete | Key::Cancel | Key::Interrupt | Key::Eof => return Ok(None),
            key @ (Key::Enter | Key::Sort) => {
                if let Some(&(i, _)) = rows.get(cursor) {
                    return Ok(Some((i, key == Key::Sort)));
                }
            }
            Key::Up if !rows.is_empty() => cursor = (cursor + rows.len() - 1) % rows.len(),
            Key::Down if !rows.is_empty() => cursor = (cursor + 1) % rows.len(),
            Key::PageUp if !rows.is_empty() => cursor = cursor.saturating_sub(height),
            Key::PageDown if !rows.is_empty() => {
                cursor = (cursor + height).min(rows.len().saturating_sub(1))
            }
            Key::Home if !rows.is_empty() => cursor = 0,
            Key::End if !rows.is_empty() => cursor = rows.len().saturating_sub(1),
            Key::WordErase => {
                if !query.is_empty() {
                    erase_word(&mut query);
                    cursor = 0;
                }
            }
            Key::Resize => continue,
            Key::Text(c) => {
                if thinking {
                    retain_selection = rows.get(cursor).map(|r| r.0);
                }
                query.push(c);
                cursor = 0;
            }
            Key::Erase => {
                if thinking {
                    retain_selection = rows.get(cursor).map(|r| r.0);
                }
                query.pop();
                cursor = 0;
            }
            Key::Clear => {
                if thinking {
                    retain_selection = rows.get(cursor).map(|r| r.0);
                }
                query.clear();
                cursor = 0;
            }
            _ => {}
        }
    }
}

/// A session's first message as the list row shows it: a `/goal` wrapper becomes `◆ Goal: <objective>`.
fn first_label(first: &str) -> String {
    crate::tasks_loop::goal_label_flat(first).unwrap_or_else(|| first.to_owned())
}

fn rename_input(term: &mut Terminal, name: &str, first: &str) -> Result<Option<String>, Error> {
    // Pi's rename layout (session-selector.js:632-644), plus one muted row naming
    // the session being renamed (its first message).
    let context = if first.trim().is_empty() { "(no messages)" } else { first.trim() };
    let w = term.width.max(20).saturating_sub(1);
    let head: [HeadRow; 3] = [
        (crate::canvas::bold_accent, " Rename Session".into()),
        (crate::canvas::muted, format!(" {}", clean(context))),
        (plain, String::new()),
    ];
    let (enter, esc) = (term.key_label(Key::Enter, "Enter"), term.key_label(Key::Cancel, "Esc"));
    let mut hint = format!(" {enter} to save · {esc} to cancel");
    if hint.width() > w {
        hint = format!(" {enter} save · {esc} cancel");
    }
    line_input(term, &head, "> ", &crate::canvas::muted(&clipped_ellipsis(&hint, w)), name, false)
}

/// A one-line text input drawn full screen under `head`, with Pi's `> ` prompt and a
/// hint below. Returns the trimmed value, or `None` on Esc. `allow_empty` lets Enter
/// return an empty value (e.g. to remove a label).
/// `text` if it fits in `width` cells, else "…" and as much of its end as fits:
/// for a path or a cursor line, the end is the part that matters.
pub(crate) fn tail_ellipsis(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_owned();
    }
    let mut tail = Vec::new();
    let mut cells = 1;
    for ch in text.chars().rev() {
        let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if cells + cw > width {
            break;
        }
        cells += cw;
        tail.push(ch);
    }
    format!("…{}", tail.into_iter().rev().collect::<String>())
}

/// A `line_input` head row: its plain text and the style to paint it with. Rows are
/// clipped at the current width on every draw, so a resize never leaves them cut
/// without "…".
pub(crate) type HeadRow = (fn(&str) -> String, String);

/// Unstyled head row.
pub(crate) fn plain(text: &str) -> String {
    text.to_owned()
}

pub(crate) fn line_input(
    term: &mut Terminal,
    head: &[HeadRow],
    prompt: &str,
    hint: &str,
    prefill: &str,
    allow_empty: bool,
) -> Result<Option<String>, Error> {
    // Keep the suffix reversed so cursor motion and insertions stay on scalar boundaries.
    let mut before = clean(prefill);
    let mut after = String::new();
    loop {
        let mut screen = crate::canvas::clear_screen_seq();
        let w = term.width.max(20).saturating_sub(1);
        // Scroll horizontally so the cursor stays on screen: when the text before the
        // cursor is wider than the room, show its tail after "…".
        let room = w.saturating_sub(prompt.width() + 1).max(4);
        let shown_before = tail_ellipsis(&clean(&before), room);
        let after_text: String = after.chars().rev().skip(1).collect();
        let after_room = room.saturating_sub(shown_before.width());
        let after_shown = if after_text.width() > after_room {
            clipped_ellipsis(&after_text, after_room)
        } else {
            after_text
        };
        let input = format!(
            "{}{}\x1b[7m{}\x1b[27m{}",
            crate::canvas::accent(prompt),
            shown_before,
            after.chars().next_back().unwrap_or(' '),
            after_shown
        );
        let head: Vec<String> = head.iter().map(|(style, text)| style(&clipped_ellipsis(text, w))).collect();
        for row in head.iter().map(String::as_str).chain([input.as_str(), ""]) {
            screen.push_str(&crate::canvas::paint_line(row));
            screen.push_str("\r\n");
        }
        screen.push_str(&crate::canvas::paint_line(hint));
        term.output.write_all(screen.as_bytes())?;
        match term.key()? {
            Key::Cancel | Key::Interrupt | Key::Eof => return Ok(None),
            Key::Enter => {
                let value = format!("{before}{}", after.chars().rev().collect::<String>());
                if allow_empty || !value.trim().is_empty() {
                    return Ok(Some(value.trim().into()));
                }
            }
            Key::Left => {
                if let Some(c) = before.pop() {
                    after.push(c);
                }
            }
            Key::Right => {
                if let Some(c) = after.pop() {
                    before.push(c);
                }
            }
            Key::Home => {
                after.extend(before.chars().rev());
                before.clear();
            }
            Key::End => {
                before.extend(after.chars().rev());
                after.clear();
            }
            Key::Text(c) => before.push(c),
            // A pasted name or label is one line; newlines become spaces.
            Key::Paste => before.push_str(&clean(&term.paste()?.replace(['\r', '\n'], " "))),
            Key::Erase => {
                before.pop();
            }
            Key::Delete => {
                after.pop();
            }
            Key::Clear => before.clear(),
            Key::WordErase => erase_word(&mut before),
            _ => {}
        }
    }
}

fn erase_word(value: &mut String) {
    let end = value
        .trim_end()
        .trim_end_matches(|c: char| !c.is_whitespace())
        .len();
    value.truncate(end);
}

#[cfg(unix)]
fn identity(path: &Path) -> io::Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;

    let meta = fs::metadata(path)?;
    Ok((meta.dev(), meta.ino()))
}

#[cfg(windows)]
fn identity(path: &Path) -> io::Result<(u64, u64)> {
    let file = fs::File::open(path)?;
    let info = winapi_util::file::information(&file)?;
    Ok((info.volume_serial_number(), info.file_index()))
}

fn delete_session(
    term: &mut Terminal,
    path: &Path,
    target: &str,
    active: Option<&Session>,
) -> Result<Option<&'static str>, Error> {
    let original = identity(path)?;
    if active.is_some_and(|s| identity(&s.path).ok() == Some(original)) {
        return Err("Cannot delete the currently active session".into());
    }
    // Pi: the selected row shows which session; the line is the question and keys,
    // in the error colour, shortened with "…" rather than cut mid-word.
    let confirm = term.key_label(Key::Enter, "Enter").to_owned();
    let cancel = term.key_label(Key::Cancel, "Esc").to_owned();
    // The question is fitted to the width at the time it is drawn, so a resize never
    // leaves text sized for the old width.
    let question = |term: &Terminal| {
        let room = term.width.saturating_sub(1).max(1);
        let full = format!("Delete session? {confirm} confirm · {cancel} cancel");
        // Narrow: keep both keys rather than Pi's wording cut before them.
        let text = if full.width() <= room { full } else { format!("Delete? {confirm} yes · {cancel} no") };
        crate::canvas::error(&clipped_ellipsis(&text, room))
    };
    // On open the question goes below the list, which still shows the session.
    write!(term.output, "\r\n{}", question(term))?;
    loop {
        match term.key()? {
            // A resize clears the list, so name the session again above the question.
            Key::Resize => {
                let room = term.width.saturating_sub(1).max(1);
                let name = crate::canvas::muted(&clipped_ellipsis(target, room));
                write!(term.output, "\x1b[H\x1b[2J{name}\r\n{}", question(term))?
            }
            Key::Cancel | Key::Interrupt | Key::Eof => return Ok(None),
            Key::Enter => break,
            _ => {}
        }
    }
    if identity(path)? != original {
        return Err("Session file changed during confirmation".into());
    }
    if Command::new("trash")
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .is_ok_and(|r| r.status.success())
        || !path.try_exists()?
    {
        return Ok(Some("Session moved to trash"));
    }
    if identity(path)? != original {
        return Err("Session file changed while moving it to trash".into());
    }
    fs::remove_file(path)?;
    Ok(Some("Session deleted"))
}

/// The right-hand column of a `/resume` row: folder (All scope, wide terminals),
/// message count and age. Empty below 56 columns, where the title needs the room.
fn row_meta(item: &crate::session_list::Item, all: bool, now_ms: u64, width: usize) -> String {
    if width < 56 {
        return String::new();
    }
    let mut parts = Vec::new();
    if all && width >= 76 && !item.cwd.is_empty() {
        let home = std::env::var("HOME").unwrap_or_default();
        let cwd = match item.cwd.strip_prefix(&home) {
            Some(rest) if !home.is_empty() && (rest.is_empty() || rest.starts_with('/')) => format!("~{rest}"),
            _ => item.cwd.clone(),
        };
        parts.push(clipped_middle(&cwd, 24));
    }
    let n = item.message_count;
    parts.push(format!("{n} {}", if n == 1 { "msg" } else { "msgs" }));
    if item.modified > 0 && now_ms >= item.modified {
        let secs = (now_ms - item.modified) / 1000;
        parts.push(if secs < 60 {
            "just now".to_owned()
        } else if secs < 3600 {
            format!("{}m ago", secs / 60)
        } else if secs < 86_400 {
            format!("{}h ago", secs / 3600)
        } else {
            format!("{}d ago", secs / 86_400)
        });
    }
    parts.join("  ")
}

/// Pi's empty-state copy for the session selector.
fn empty_message(all: bool, named: bool, named_key: &str) -> String {
    match (named, all) {
        (true, true) => format!("No named sessions found. Press {named_key} to show all."),
        (true, false) => format!(
            "No named sessions in current folder. Press {named_key} to show all, or Tab to view all."
        ),
        (false, true) => "No sessions found".to_owned(),
        (false, false) => "No sessions in current folder. Press Tab to view all.".to_owned(),
    }
}

pub fn select(
    args: &Args,
    mut active: Option<&mut crate::agent::Agent>,
) -> Result<Option<PathBuf>, Error> {
    let mut term = Terminal::open(crate::terminal::Mode::SessionSelector)?;
    let mut all = false;
    let mut items = scan(args, all)?;
    let mut filter = Filter::default();
    let mut selected: usize = 0;
    let mut status = String::new();
    loop {
        let list = rows(&items, &filter);
        selected = selected.min(list.len().saturating_sub(1));
        let count = term.height.saturating_sub(6).max(1);
        let offset = selected.saturating_sub(count - 1);
        let order = ["Threaded", "Recent", "Fuzzy"][filter.sort];
        let w = term.width.max(20);
        let current = active
            .as_deref()
            .and_then(|a| a.session.as_ref())
            .map(|s| s.path.clone());
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let counter = if list.is_empty() {
            String::new()
        } else {
            format!("  ({}/{})", selected + 1, list.len())
        };
        let mut screen = crate::canvas::clear_screen_seq();
        screen.push_str(&crate::canvas::paint_line(&resume_header(all, order, filter.named, counter.trim_start(), w.saturating_sub(1))));
        screen.push_str("\r\n");
        let search_line = format!("Search: {}", clipped(&filter.query, w.saturating_sub(9)));
        screen.push_str(&crate::canvas::paint_line(&search_line));
        screen.push_str("\r\n");
        for (n, &(i, depth)) in list.iter().enumerate().skip(offset).take(count) {
            let item = &items[i];
            let title = if filter.paths {
                item.path.to_string_lossy().into_owned()
            } else if !item.name.is_empty() {
                item.name.clone()
            } else if !item.first.is_empty() {
                // `first` is cleaned to one line, so match the goal prompt on that form.
                crate::tasks_loop::goal_label_flat(&item.first).unwrap_or_else(|| item.first.clone())
            } else {
                "(no messages)".into()
            };
            let indent = "  ".repeat(depth.min(8));
            let age = if filter.paths {
                String::new()
            } else {
                let meta = row_meta(item, all, now_ms, w);
                if meta.is_empty() { meta } else { format!("  {meta}") }
            };
            let age_w = age.width();
            let max_title = w.saturating_sub(3 + indent.len() + age_w).max(8);
            let display_title = if filter.paths {
                clipped_middle(&title, max_title)
            } else {
                clipped_ellipsis(&title, max_title)
            };
            let prefix = format!("{} {indent}{display_title}", if n == selected { "›" } else { " " });
            let styled = if n == selected {
                let plain_sel = if age.is_empty() {
                    prefix
                } else {
                    let pad = " ".repeat(w.saturating_sub(prefix.width() + age_w).max(1));
                    clipped(&format!("{prefix}{pad}{}", age.trim_start()), w)
                };
                // Pi keeps the title's colour on the selected row (accent for the
                // current session, warning for a named one), in bold on the selection bg.
                let color = if current.as_deref() == Some(item.path.as_path()) {
                    "accent"
                } else if !item.name.is_empty() && !filter.paths {
                    "warning"
                } else {
                    ""
                };
                let padded = format!("{plain_sel}{}", " ".repeat(w.saturating_sub(plain_sel.width())));
                crate::canvas::selected_row_colored(&padded, color)
            } else {
                // Pi: the current session's title in the accent colour, named ones in warning.
                let colored = if current.as_deref() == Some(item.path.as_path()) {
                    format!("  {indent}{}", crate::canvas::accent(&display_title))
                } else if !item.name.is_empty() && !filter.paths {
                    format!("  {indent}{}", crate::canvas::warning(&display_title))
                } else {
                    prefix.clone()
                };
                if age.is_empty() {
                    colored
                } else {
                    let pad = " ".repeat(w.saturating_sub(prefix.width() + age_w).max(1));
                    format!("{colored}{pad}{}", crate::canvas::dim(age.trim_start()))
                }
            };
            screen.push_str(&crate::canvas::paint_line(&styled));
            screen.push_str("\r\n");
        }
        if list.is_empty() {
            let named_key = term.key_label(Key::Named, "Ctrl+N");
            screen.push_str(&crate::canvas::paint_line(&crate::canvas::muted(
                &clipped_ellipsis(&empty_message(all, filter.named, named_key), w),
            )));
            screen.push_str("\r\n");
        }
        let sort_key = term.key_label(Key::Sort, "Ctrl+S");
        let named_key = term.key_label(Key::Named, "Ctrl+N");
        let path_key = term.key_label(Key::Path, "Ctrl+P");
        if w >= 76 {
            let line1 = clipped_ellipsis(
                &format!(
                    "{}   Tab folders   {sort_key} sort   {named_key} named   {path_key} path",
                    term.selection_hint("open", true),
                ),
                w,
            );
            screen.push_str(&crate::canvas::paint_line(&crate::canvas::dim(&line1)));
            screen.push_str("\r\n");
            // One key notation throughout, like the rest of the hint.
            let mut line2 = format!("{} delete", term.key_label(Key::DeleteSessionIfQueryEmpty, "Ctrl+D"));
            if active.is_some() {
                line2.push_str(&format!("   {} rename", term.key_label(Key::Rename, "Ctrl+R")));
            }
            screen.push_str(&crate::canvas::paint_line(&crate::canvas::dim(
                &clipped_ellipsis(&line2, w),
            )));
        } else {
            let line1 = clipped_ellipsis(
                &format!("Enter open  Esc cancel  Tab dir  {sort_key} sort"),
                w,
            );
            screen.push_str(&crate::canvas::paint_line(&crate::canvas::dim(&line1)));
            let line2 = if active.is_some() {
                format!(
                    "{named_key} named  {path_key} path  {} del  {} rename",
                    term.key_label(Key::DeleteSessionIfQueryEmpty, "Ctrl+D"),
                    term.key_label(Key::Rename, "Ctrl+R")
                )
            } else {
                format!("{named_key} named  {path_key} path  {} del", term.key_label(Key::DeleteSessionIfQueryEmpty, "Ctrl+D"))
            };
            screen.push_str("\r\n");
            screen.push_str(&crate::canvas::paint_line(&crate::canvas::dim(
                &clipped_ellipsis(&line2, w),
            )));
        }
        if !status.is_empty() {
            screen.push_str("\r\n");
            screen.push_str(&crate::canvas::paint_line(&crate::canvas::warning(
                &clipped_ellipsis(&status, w),
            )));
        }
        term.output.write_all(screen.as_bytes())?;
        term.output.flush()?;
        let key = term.key()?;
        if matches!(key, Key::Resize) {
            continue;
        }
        status.clear();
        match key {
            Key::Cancel | Key::Interrupt | Key::Eof => return Ok(None),
            Key::Enter => {
                if let Some(&(i, _)) = list.get(selected) {
                    return Ok(Some(items[i].path.clone()));
                }
            }
            Key::Up => selected = selected.saturating_sub(1),
            Key::Down => selected = (selected + 1).min(list.len().saturating_sub(1)),
            Key::PageUp => selected = selected.saturating_sub(count),
            Key::PageDown => selected = (selected + count).min(list.len().saturating_sub(1)),
            Key::WordErase => {
                if !filter.query.is_empty() {
                    erase_word(&mut filter.query);
                    selected = 0;
                }
            }
            Key::DeleteSessionIfQueryEmpty if !filter.query.is_empty() => {}
            Key::Delete | Key::DeleteSessionIfQueryEmpty => {
                if let Some(&(i, _)) = list.get(selected) {
                    let target = if !items[i].name.is_empty() {
                        items[i].name.clone()
                    } else if !items[i].first.is_empty() {
                        first_label(&items[i].first)
                    } else {
                        items[i].path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
                    };
                    match delete_session(
                        &mut term,
                        &items[i].path,
                        &target,
                        active.as_deref().and_then(|a| a.session.as_ref()),
                    ) {
                        Ok(Some(message)) => {
                            status = message.into();
                            // Drop the row in place; `rows` re-roots any child sessions.
                            items.remove(i);
                        }
                        Ok(None) => {}
                        Err(e) => status = e.to_string(),
                    }
                }
            }
            Key::Rename => {
                if let Some(current) = active.as_deref_mut()
                    && let Some(&(i, _)) = list.get(selected)
                    && let Some(name) = rename_input(&mut term, &items[i].name, &first_label(&items[i].first))?
                {
                    let path = &items[i].path;
                    let result = if current
                        .session
                        .as_ref()
                        .and_then(|s| identity(&s.path).ok())
                        .is_some_and(|id| identity(path).ok() == Some(id))
                    {
                        current.rename_session(&name).map(|_| ())
                    } else {
                        Session::load(path.clone()).and_then(|mut s| s.rename(&name))
                    };
                    match result {
                        Ok(()) => items = scan(args, all)?,
                        Err(e) => status = e.to_string(),
                    }
                }
            }
            Key::Clear => {
                filter.query.clear();
                selected = 0;
            }
            Key::Scope => {
                all = !all;
                items = scan(args, all)?;
                selected = 0;
            }
            Key::Sort => {
                filter.sort = (filter.sort + 1) % 3;
                selected = 0;
            }
            Key::Named => {
                filter.named = !filter.named;
                selected = 0;
            }
            Key::Path => filter.paths = !filter.paths,
            Key::Erase => {
                filter.query.pop();
                selected = 0;
            }
            Key::Text(c) => {
                filter.query.push(c);
                selected = 0;
            }
            Key::Resize
            | Key::TreeFilter(_)
            | Key::ModelsEnable(_)
            | Key::ModelProvider
            | Key::ModelReorder(_)
            | Key::TreeCopy
            | Key::TreeFold(_)
            | Key::TreeCycle(_)
            | Key::Release
            | Key::Mouse(_)
            | Key::Ignore
            | Key::Edit(_)
            | Key::Paste
            | Key::Left
            | Key::Right
            | Key::Home
            | Key::End => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(cwd: &str, count: usize, modified: u64) -> crate::session_list::Item {
        crate::session_list::Item {
            path: PathBuf::from("/s.jsonl"),
            id: "id".into(),
            parent: None,
            cwd: cwd.into(),
            name: String::new(),
            first: "hi".into(),
            search: String::new(),
            modified,
            file_modified: modified,
            message_count: count,
        }
    }

    #[test]
    fn resume_rows_show_count_age_and_folder_like_pi() {
        let now = 10 * 60_000;
        let one = item("/work/app", 1, now - 3 * 60_000);
        assert_eq!(row_meta(&one, false, now, 100), "1 msg  3m ago");
        let many = item("/work/a-very-long-folder-name/with/many/parts", 12, now);
        assert_eq!(row_meta(&many, false, now, 100), "12 msgs  just now");
        let all = row_meta(&many, true, now, 100);
        assert!(all.ends_with("12 msgs  just now") && all.contains('…'), "{all}");
        assert!(row_meta(&many, true, now, 60).starts_with("12 msgs"));
        assert_eq!(row_meta(&many, true, now, 40), "");
    }

    #[test]
    fn resume_empty_states_use_pi_copy() {
        assert_eq!(empty_message(false, false, "Ctrl+N"), "No sessions in current folder. Press Tab to view all.");
        // empty_message(all, named, key)
        assert_eq!(empty_message(true, false, "Ctrl+N"), "No sessions found");
        assert_eq!(empty_message(true, true, "Ctrl+N"), "No named sessions found. Press Ctrl+N to show all.");
        assert!(empty_message(false, true, "Alt+N").contains("Press Alt+N to show all, or Tab"));
    }

    #[test]
    fn regex_queries_behave_the_same_in_both_parsers() {
        for query in [Query::parse("re:al.ha"), Query::parse_filter("re:al.ha")] {
            assert!(query.score("Alpha work").is_some());
            assert!(query.score("beta").is_none());
        }
        for query in [Query::parse("re:(["), Query::parse_filter("re:")] {
            assert!(query.score("anything").is_none());
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_file_identity_recognizes_session_aliases() {
        let directory = std::env::temp_dir().join(format!(
            "pi-session-identity-{}-{}",
            std::process::id(),
            crate::session::millis()
        ));
        fs::create_dir(&directory).unwrap();
        let original = directory.join("session.jsonl");
        let alias = directory.join("alias.jsonl");
        let replacement = directory.join("different.jsonl");
        fs::write(&original, "original").unwrap();
        fs::hard_link(&original, &alias).unwrap();
        fs::write(&replacement, "replacement").unwrap();
        let original_id = identity(&original).unwrap();
        let alias_id = identity(&alias).unwrap();
        let replacement_id = identity(&replacement).unwrap();
        fs::remove_dir_all(directory).unwrap();
        assert_eq!(alias_id, original_id);
        assert_ne!(replacement_id, original_id);
    }

    #[test]
    fn search_combines_terms_phrases_and_numeric_transpositions() {
        let text = "log: 123abc reported   unusual\nactivity";
        assert!(
            Query::parse("abc123 \"unusual activity\"")
                .score(text)
                .is_some()
        );
        assert!(
            Query::parse("abc123 \"usual report\"")
                .score(text)
                .is_none()
        );
        assert!(Query::parse("re:1[0-9]+ABC").score(text).is_some());
        assert!(Query::parse("re:[").score(text).is_none());
        assert!(
            crate::fuzzy::score_word("issue", "issue")
                < crate::fuzzy::score_word("open issues", "issue")
        );
    }

    #[test]
    fn preference_filter_splits_provider_model_queries_on_slashes() {
        let label = "openai-codex/gpt-5.5  gpt-5.5";
        for query in ["openai-codex/gpt-5.5", "gpt-5.5/openai-codex"] {
            assert!(Query::parse_filter(query).score(label).is_some(), "{query}");
        }
        assert!(
            Query::parse_filter("gpt-5.5/openai-codex")
                .score("openai-codex/gpt-5.5")
                .is_some()
        );
        assert!(
            Query::parse_filter("gpt-5.5/anthropic")
                .score(label)
                .is_none()
        );
    }

    fn model(provider: &str, provider_label: &str, id: &str, name: &str) -> ModelPickerItem {
        ModelPickerItem {
            provider_key: provider.into(),
            provider_label: provider_label.into(),
            model_id: id.to_lowercase(),
            search_name: name.to_lowercase(),
            display_id: id.into(),
            display_name: name.into(),
            scoped: true,
        }
    }

    #[test]
    fn model_picker_search_does_not_match_the_active_provider_prefix() {
        let items = [
            model("fireworks", "Fireworks", "accounts/fw/models/alpha", "Alpha"),
            model("anthropic", "Anthropic", "claude-sonnet", "Sonnet"),
        ];
        let tabs = vec![
            ("fireworks".into(), "Fireworks".into()),
            ("anthropic".into(), "Anthropic".into()),
        ];
        let (best, query) = initial_model_tab(&items, &tabs, true, "Fireworks").unwrap();
        assert_eq!(tabs[best].0, "fireworks");
        assert!(query.is_empty());
        let rows = model_picker_rows(&items, "fireworks", true, &parse_model_query(&query));
        assert_eq!(rows.len(), 1);
        let other = model_picker_rows(
            &items,
            "fireworks",
            true,
            &Query::parse_filter("anthropic"),
        );
        assert!(other.is_empty());
    }

    #[test]
    fn model_picker_search_uses_visible_fields_without_joining_duplicate_ids() {
        let items = [model(
            "fireworks",
            "Fireworks",
            "accounts/fireworks/models/ultra",
            "Ultra",
        )];
        let ultra = Query::parse_filter("ultra");
        assert_eq!(model_picker_rows(&items, "fireworks", true, &ultra).len(), 1);
        let typo = Query::parse_filter("ultrult");
        assert!(model_picker_rows(&items, "fireworks", true, &typo).is_empty());
    }

    #[test]
    fn model_picker_badges_and_default_markers_are_not_searchable() {
        let mut item = model("fireworks", "Fireworks", "ultra", "Fast Chat");
        item.display_name = "Fast Chat 🔥 $2 · default".into();
        let items = [item];
        for query in ["default", "$2", "🔥"] {
            assert!(
                model_picker_rows(&items, "fireworks", true, &Query::parse_filter(query)).is_empty(),
                "{query}"
            );
        }
    }

    #[test]
    fn model_picker_scopes_multiword_search_to_the_active_provider() {
        let items = [
            model(
                "fireworks",
                "Fireworks",
                "accounts/fireworks/models/ultra-chat",
                "Fast Chat",
            ),
            model("anthropic", "Anthropic", "ultra-chat", "Fast Chat"),
            model("fireworks", "Fireworks", "ultra-code", "Fast Code"),
        ];
        let query = Query::parse_filter("ultra fast chat");
        assert_eq!(
            model_picker_rows(&items, "fireworks", true, &query)
                .iter()
                .map(|(index, _)| *index)
                .collect::<Vec<_>>(),
            [0]
        );
        assert_eq!(
            model_picker_rows(&items, "anthropic", true, &query)
                .iter()
                .map(|(index, _)| *index)
                .collect::<Vec<_>>(),
            [1]
        );
        let slash_id = parse_model_query("accounts/fireworks/models/ultra-chat");
        assert_eq!(model_picker_rows(&items, "fireworks", true, &slash_id).len(), 1);
    }

    #[test]
    fn initial_model_query_keeps_provider_tab_lookup_and_filters_provider_prefix() {
        let items = [
            model("fireworks", "Fireworks", "ultra-chat", "Ultra Chat"),
            model("anthropic", "Anthropic", "claude-sonnet", "Sonnet"),
        ];
        let tabs = vec![
            ("fireworks".into(), "Fireworks".into()),
            ("anthropic".into(), "Anthropic".into()),
        ];
        // Without an explicit argument /model must keep the current provider.
        assert_eq!(initial_model_tab(&items, &tabs, true, ""), None);
        let (best, query) =
            initial_model_tab(&items, &tabs, true, "Anthropic claude-sonnet").unwrap();
        assert_eq!(tabs[best].0, "anthropic");
        let row_query = parse_model_query(&query);
        assert_eq!(model_picker_rows(&items, "anthropic", true, &row_query).len(), 1);
        let (slash_best, slash_query) =
            initial_model_tab(&items, &tabs, true, "anthropic/claude-sonnet").unwrap();
        assert_eq!(tabs[slash_best].0, "anthropic");
        assert_eq!(slash_query, "claude-sonnet");
        assert_eq!(
            model_query_for_provider("re:Anthropic", "anthropic"),
            "re:Anthropic"
        );
        assert_eq!(
            model_query_for_provider("\"anthropic sonnet\"", "anthropic"),
            "\"anthropic sonnet\""
        );
        assert_eq!(
            model_picker_rows(
                &items,
                "fireworks",
                true,
                &parse_model_query("\"Ultra Chat\""),
            )
            .len(),
            1
        );
    }

    #[test]
    fn narrow_model_picker_tabs_keep_the_active_provider_visible() {
        let tabs = vec![
            ("freepi".into(), "FreePi".into()),
            ("fireworks".into(), "Fireworks with a long label".into()),
            ("__add_provider__".into(), "+ Add provider".into()),
        ];
        let width = 16;
        let start = provider_tab_start(&tabs, 1, width);
        assert!(start <= 1);
        let chip = active_provider_chip(&tabs[1].1, width);
        assert!(crate::width::visible_width(&chip) <= width);
        assert!(chip.contains('…'));
    }

    #[test]
    fn model_picker_empty_state_and_narrow_footer_fit_and_show_cancel() {
        let empty = "No matches · ←→ switch provider";
        assert!(crate::width::visible_width(empty) <= 39);
        let hint = model_picker_hint("Esc", 16);
        assert!(crate::width::visible_width(&hint) <= 16);
        assert!(hint.contains("Esc"));
    }

    #[test]
    fn threaded_families_sort_by_descendant_activity_and_include_cycles_once() {
        let item = |path: &str, parent: Option<&str>, modified| Item {
            path: path.into(),
            id: String::new(),
            parent: parent.map(PathBuf::from),
            cwd: String::new(),
            first: String::new(),
            name: String::new(),
            search: String::new(),
            modified,
            file_modified: modified,
            message_count: 0,
        };
        let items = [
            item("child", Some("root"), 10),
            item("other", None, 8),
            item("root", None, 5),
            item("loop", Some("loop"), 2),
        ];
        assert_eq!(
            rows(&items, &Filter::default()),
            [(2, 0), (0, 1), (1, 0), (3, 0)]
        );
    }
}

#[cfg(test)]
mod trust_tests {
    use super::*;

    #[test]
    fn the_first_prompt_starts_on_the_safe_choice_and_a_reprompt_has_no_session_only_options() {
        let cwd = Path::new("/work/app");
        let first = trust_options(cwd, None);
        assert_eq!((first[0].1, first[0].0), (false, None), "{first:?}");
        assert_eq!(first[0].2, "Don't trust this time");
        assert!(first.iter().any(|o| o.0.is_none() && o.1), "a session-only trust is offered");
        assert_eq!(first.last().unwrap().0, Some(cwd));
        assert!(!first.last().unwrap().1, "never trust is last");
        let again = trust_options(cwd, Some(true));
        assert!(again.iter().all(|o| o.0.is_some()), "{again:?}");
    }

    #[test]
    fn tail_ellipsis_keeps_the_end() {
        assert_eq!(tail_ellipsis("/a/b", 10), "/a/b");
        assert_eq!(tail_ellipsis("/private/var/folders/proj", 10), "…ders/proj");
        assert_eq!(tail_ellipsis("/private/var/folders/proj", 10).width(), 10);
    }

    #[test]
    fn approval_hint_keeps_the_deny_key_when_narrow() {
        let hint = |w| approval_hint("↑", "↓", "Enter", "Esc", w);
        assert_eq!(hint(99), "↑↓ select   Enter choose   Esc deny");
        assert_eq!(hint(39), "↑↓ select   Enter choose   Esc deny");
        assert_eq!(hint(29), "Enter choose   Esc deny");
        assert_eq!(hint(10), "Esc deny");
    }

    #[test]
    fn a_short_terminal_drops_plain_summary_lines_before_warnings() {
        let lines = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let all = lines(&["! 1 hook", "! settings that run commands (shellPath)", "· 1 skill", "· settings (theme)"]);
        assert_eq!(fit_summary(all.clone(), 3), lines(&["! 1 hook", "! settings that run commands (shellPath)", "· 1 skill"]));
        assert_eq!(fit_summary(all.clone(), 0), lines(&["! 1 hook", "! settings that run commands (shellPath)"]));
        assert_eq!(fit_summary(lines(&["· a", "! b"]), 1), lines(&["! b"]));
        assert_eq!(fit_summary(all.clone(), 9), all);
    }

    #[test]
    fn goal_wrapper_text_shows_as_the_goal_label() {
        let prompt = crate::tasks_loop::GoalState::new("ship it".into(), 1).initial_prompt();
        let flat = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(first_label(&flat), "◆ Goal: ship it");
        assert_eq!(first_label("hello"), "hello");
    }

    #[test]
    fn invalid_project_settings_are_reported_not_called_harmless() {
        let dir = std::env::temp_dir().join(format!("typo-trust-invalid-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".pi")).unwrap();
        std::fs::write(dir.join(".pi/settings.json"), "{ not json").unwrap();
        let lines = trust_summary_lines(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(lines, ["! .pi/settings.json is not valid settings JSON — Typo will not load it; fix it or delete it"]);
    }

    #[test]
    fn the_summary_names_what_runs_before_what_only_informs() {
        let dir = std::env::temp_dir().join(format!("typo-trust-summary-{}", std::process::id()));
        let project = dir.join(".pi");
        std::fs::create_dir_all(project.join("skills/one")).unwrap();
        std::fs::create_dir_all(project.join("extensions")).unwrap();
        std::fs::write(project.join("extensions/e.ts"), "//").unwrap();
        std::fs::write(project.join("settings.json"), r#"{"hooks":{"Stop":[{"hooks":[{"command":"a"}]}]}}"#).unwrap();
        let lines = trust_summary_lines(&dir);
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert!(lines[0].starts_with("! 1 hook command (Stop) that runs"), "{lines:?}");
        assert!(lines[1].starts_with("! 1 extension that runs code"), "{lines:?}");
        assert!(lines[2].starts_with("· 1 skill"), "{lines:?}");
        std::fs::write(project.join("settings.json"), r#"{"defaultModel":"x","hooks":{}}"#).unwrap();
        let lines = trust_summary_lines(&dir);
        assert_eq!(lines.last().map(String::as_str), Some("· settings (defaultModel)"), "{lines:?}");
        // A setting that wraps every shell command runs code: it leads, it is not hidden.
        std::fs::write(project.join("settings.json"), r#"{"a":1,"b":2,"c":3,"d":4,"shellCommandPrefix":"x"}"#).unwrap();
        let lines = trust_summary_lines(&dir);
        assert!(lines[0].starts_with("! settings that run commands (shellCommandPrefix)"), "{lines:?}");
        assert_eq!(lines.last().map(String::as_str), Some("· settings (a, b, c, d)"), "{lines:?}");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(trust_summary_lines(&dir), ["Nothing in it that Typo would load or run."]);
    }
}
