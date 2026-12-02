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
        if current_w > 0 && current_w + 1 + word_w > budget {
            flush(&mut out, &mut current, &mut current_w, &mut is_first);
        }
        let budget = if is_first { first_w } else { hang_w };
        if word_w > budget {
            if current_w > 0 {
                flush(&mut out, &mut current, &mut current_w, &mut is_first);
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
    fn parse(query: &str) -> Self {
        let query = query.trim();
        if let Some(pattern) = query.strip_prefix("re:") {
            let pattern = pattern.trim();
            return Self::Regex(
                (!pattern.is_empty())
                    .then(|| {
                        regex_lite::RegexBuilder::new(pattern)
                            .case_insensitive(true)
                            .build()
                            .ok()
                    })
                    .flatten(),
            );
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
        if let Some(pattern) = query.strip_prefix("re:") {
            let pattern = pattern.trim();
            return Self::Regex(
                (!pattern.is_empty())
                    .then(|| {
                        regex_lite::RegexBuilder::new(pattern)
                            .case_insensitive(true)
                            .build()
                            .ok()
                    })
                    .flatten(),
            );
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
            index: 0,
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
        self.displayed_seconds = self.seconds_left();
        let term = &mut self.term;
        write!(term.output, "\x1b[H\x1b[2J")?;
        for field in ["title", "message"] {
            if let Some(text) = self.request[field].as_str() {
                let label = if field == "title"
                    && let Some(seconds) = self.displayed_seconds
                {
                    std::borrow::Cow::Owned(format!("{text} ({seconds}s)"))
                } else {
                    std::borrow::Cow::Borrowed(text)
                };
                for line in label.lines() {
                    writeln!(term.output, "{}\r", clipped(line, term.width))?;
                }
            }
        }
        if let Some(description) = self.request["description"].as_str() {
            term.description(description)?;
        }
        let visible = term.height.saturating_sub(5).max(1);
        let start = (self.index + 1).saturating_sub(visible);
        for (i, option) in self.options.iter().enumerate().skip(start).take(visible) {
            let marker = if self.index == i { "→ " } else { "  " };
            writeln!(
                term.output,
                "{marker}{}\r",
                clipped(option, term.width.saturating_sub(2))
            )?;
        }
        let hint = term.selection_hint("select", true);
        write!(term.output, "{hint}")?;
        term.output.flush()?;
        Ok(())
    }
    pub fn poll(&mut self) -> Result<Option<json::JsonValue>, Error> {
        let Some(key) = self.term.poll_key()? else {
            if self.displayed_seconds != self.seconds_left() {
                self.render()?;
            }
            return Ok(None);
        };
        self.handle_key(key)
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
    let mut selector = ExtensionSelector::open(json::object! {
        method: "select",
        title: title,
        options: options.to_vec(),
    })?;
    loop {
        let key = selector.term.key()?;
        if let Some(reply) = selector.handle_key(key)? {
            return Ok(reply["value"].as_str().map(str::to_owned));
        }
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
    let mut options = vec![(Some(cwd), true, "Trust".to_owned())];
    if let Some(parent) = cwd.parent() {
        options.push((
            Some(parent),
            true,
            format!("Trust parent folder ({})", parent.display()),
        ));
    }
    if current.is_none() {
        options.push((None, true, "Trust (this session only)".to_owned()));
    }
    options.push((Some(cwd), false, "Do not trust".to_owned()));
    if current.is_none() {
        options.push((None, false, "Do not trust (this session only)".to_owned()));
    }
    let initial = options
        .iter()
        .position(|(path, value, _)| path.is_some_and(|p| Some((p, *value)) == saved));
    let mut selected = initial.unwrap_or(0);
    let mut term = Terminal::open(crate::terminal::Mode::Selector)?;
    loop {
        let mut screen = crate::canvas::clear_screen_seq();
        let push_row = |buf: &mut String, row: &str| {
            buf.push_str(&crate::canvas::paint_line(row));
            buf.push_str("\r\n");
        };
        if let Some(current) = current {
            push_row(&mut screen, &crate::canvas::bold_accent("Project trust"));
            push_row(
                &mut screen,
                &crate::canvas::muted(&clipped(&cwd.to_string_lossy(), term.width)),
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
            push_row(
                &mut screen,
                &crate::canvas::bold_accent("Trust project folder?"),
            );
            push_row(
                &mut screen,
                &crate::canvas::muted(&clipped(&cwd.to_string_lossy(), term.width)),
            );
            push_row(&mut screen, "");
            push_row(
                &mut screen,
                &crate::canvas::muted(
                    "Trust allows typo to load project settings and execute project extensions.",
                ),
            );
        }
        for (i, (_, _, option)) in options.iter().enumerate() {
            let cursor = if i == selected { "→" } else { " " };
            let marker = if Some(i) == initial { "✓" } else { " " };
            let row = format!(
                "{cursor} {marker} {}",
                clipped(option, term.width.saturating_sub(4))
            );
            let styled = if i == selected {
                crate::canvas::selected_row(&row)
            } else {
                row
            };
            push_row(&mut screen, &styled);
        }
        push_row(
            &mut screen,
            &crate::canvas::dim(&term.selection_hint("save", true)),
        );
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
    loop {
        let count = (term.height.saturating_sub(3) / 3)
            .clamp(1, 10)
            .min(messages.len());
        let start = selected
            .saturating_sub(count / 2)
            .min(messages.len() - count);
        let mut screen = String::from("\x1b[H\x1b[2JFork from Message\r\n");
        for (i, (_, text)) in messages.iter().enumerate().skip(start).take(count) {
            let mark = if i == selected { "› " } else { "  " };
            let label = clipped(text.trim(), term.width.saturating_sub(2));
            screen.push_str(&format!(
                "{mark}{label}\r\n  Message {} of {}\r\n\r\n",
                i + 1,
                messages.len()
            ));
        }
        screen.push_str(&clipped(&term.selection_hint("fork", true), term.width));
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

pub fn select_model(
    labels: &[String],
    scoped: &[bool],
    initial: &str,
    current: Option<usize>,
) -> Result<Option<(usize, bool)>, Error> {
    let mut term = Terminal::open(crate::terminal::Mode::ModelSelector)?;
    let mut query = initial.to_owned();
    let search: Vec<_> = labels.iter().map(|s| s.to_lowercase()).collect();
    let has_scope = scoped.iter().any(|&included| included);
    let mut only_scoped = has_scope;
    let mut highlight_current = true;
    // 0 = FreePi (left column), 1 = Bring your own provider (right column)
    let mut active_col: usize = 0;
    let mut left_cursor: usize = 0;
    let mut right_cursor: usize = 0;

    let is_freepi_label = |label: &str| {
        label.starts_with("🔥 free-pi")
            || label.starts_with("free-pi/")
            || label.starts_with("free-pi-defense/")
    };

    // Shorten left-column FreePi display label so it reads cleanly in a half-width column.
    let short_freepi = |label: &str| -> String {
        let mut s = label
            .replacen("free-pi/", "", 1)
            .replacen("free-pi-defense/", "defense/", 1);
        if let Some(stripped) = s.strip_suffix(" · FreePi") {
            s = stripped.to_owned();
        }
        s
    };

    loop {
        let filter = Query::parse_filter(&query);
        let mut rows: Vec<(usize, i64)> = search
            .iter()
            .enumerate()
            .filter(|(i, _)| !only_scoped || scoped[*i])
            .filter_map(|(i, s)| Some((i, filter.score(s)?)))
            .collect();
        rows.sort_by_key(|r| r.1);

        let mut left_items: Vec<usize> = Vec::new();
        let mut right_items: Vec<usize> = Vec::new();
        for &(i, _) in &rows {
            if is_freepi_label(&labels[i]) {
                left_items.push(i);
            } else {
                right_items.push(i);
            }
        }

        if highlight_current {
            if query.is_empty()
                && let Some(cur) = current
            {
                if let Some(pos) = left_items.iter().position(|&i| i == cur) {
                    active_col = 0;
                    left_cursor = pos;
                } else if let Some(pos) = right_items.iter().position(|&i| i == cur) {
                    active_col = 1;
                    right_cursor = pos;
                }
            }
            highlight_current = false;
        }

        // Auto-focus the non-empty column if the active column has no matches.
        if active_col == 0 && left_items.is_empty() && !right_items.is_empty() {
            active_col = 1;
        } else if active_col == 1 && right_items.is_empty() && !left_items.is_empty() {
            active_col = 0;
        }

        left_cursor = left_cursor.min(left_items.len().saturating_sub(1));
        right_cursor = right_cursor.min(right_items.len().saturating_sub(1));

        // Centered floating two-column modal geometry — never clears the underlying screen.
        let box_w = term.width.saturating_sub(4).clamp(52, 104);
        let inner_total = box_w.saturating_sub(2); // inside outer │ ... │
        // Split into left_w + 1 (middle │) + right_w = inner_total
        let left_w = (inner_total.saturating_sub(1)) / 2;
        let right_w = inner_total.saturating_sub(1).saturating_sub(left_w);
        let left_text_w = left_w.saturating_sub(2);
        let right_text_w = right_w.saturating_sub(2);

        let max_box_h = term.height.saturating_sub(2).clamp(12, 22);
        let overhead = 5 + usize::from(has_scope); // top, search, [scope], col-header, hint, bottom
        let list_h = max_box_h.saturating_sub(overhead).max(4);

        let left_start = left_cursor
            .saturating_sub(list_h / 2)
            .min(left_items.len().saturating_sub(list_h));
        let right_start = right_cursor
            .saturating_sub(list_h / 2)
            .min(right_items.len().saturating_sub(list_h));

        let pad_to = |plain: &str, width: usize| -> String {
            let c = clipped(plain, width);
            let w = crate::width::visible_width(&c);
            format!("{c}{}", " ".repeat(width.saturating_sub(w)))
        };

        let mut modal_lines: Vec<String> = Vec::new();

        // Top border
        let title_text = format!(" Select model ({}) ", rows.len());
        let top_dashes = inner_total.saturating_sub(crate::width::visible_width(&title_text));
        modal_lines.push(format!(
            "{}{}{}{}",
            crate::canvas::border_accent("╭"),
            crate::canvas::bold_accent(&title_text),
            crate::canvas::border_accent(&"─".repeat(top_dashes)),
            crate::canvas::border_accent("╮"),
        ));

        // Search bar
        let search_plain = format!("Search: {}█", query);
        modal_lines.push(format!(
            "{} {} {}",
            crate::canvas::border_accent("│"),
            crate::canvas::accent(&pad_to(&search_plain, inner_total.saturating_sub(2))),
            crate::canvas::border_accent("│"),
        ));

        if has_scope {
            let scope_plain = format!(
                "Scope: {}  ({} switch)",
                if only_scoped { "scoped" } else { "all" },
                term.scope_key_label()
            );
            modal_lines.push(format!(
                "{} {} {}",
                crate::canvas::border_accent("│"),
                crate::canvas::dim(&pad_to(&scope_plain, inner_total.saturating_sub(2))),
                crate::canvas::border_accent("│"),
            ));
        }

        // Column headers divider: ├ FreePi (N) ───┬ Bring your own provider (M) ───┤
        let l_hdr = format!(" FreePi ({}) ", left_items.len());
        let r_hdr = format!(" Bring your own provider ({}) ", right_items.len());
        let l_hdr_styled = if active_col == 0 {
            crate::canvas::bold_accent(&clipped(&l_hdr, left_w))
        } else {
            crate::canvas::muted(&clipped(&l_hdr, left_w))
        };
        let r_hdr_styled = if active_col == 1 {
            crate::canvas::bold_accent(&clipped(&r_hdr, right_w))
        } else {
            crate::canvas::muted(&clipped(&r_hdr, right_w))
        };
        let l_dashes = left_w.saturating_sub(crate::width::visible_width(&clipped(&l_hdr, left_w)));
        let r_dashes = right_w.saturating_sub(crate::width::visible_width(&clipped(&r_hdr, right_w)));
        modal_lines.push(format!(
            "{}{}{}{}{}{}{}",
            crate::canvas::border_accent("├"),
            l_hdr_styled,
            crate::canvas::border_accent(&"─".repeat(l_dashes)),
            crate::canvas::border_accent("┬"),
            r_hdr_styled,
            crate::canvas::border_accent(&"─".repeat(r_dashes)),
            crate::canvas::border_accent("┤"),
        ));

        // Two-column rows
        for row_idx in 0..list_h {
            let l_cell = if let Some(&idx) = left_items.get(left_start + row_idx) {
                let is_sel = active_col == 0 && (left_start + row_idx) == left_cursor;
                let prefix = if is_sel { "▸ " } else { "  " };
                let text = pad_to(&format!("{prefix}{}", short_freepi(&labels[idx])), left_text_w);
                if is_sel {
                    crate::canvas::selected_row(&text)
                } else {
                    text
                }
            } else if row_idx == 0 && left_items.is_empty() {
                crate::canvas::dim(&pad_to("  (no matches)", left_text_w))
            } else {
                " ".repeat(left_text_w)
            };

            let r_cell = if let Some(&idx) = right_items.get(right_start + row_idx) {
                let is_sel = active_col == 1 && (right_start + row_idx) == right_cursor;
                let prefix = if is_sel { "▸ " } else { "  " };
                let text = pad_to(&format!("{prefix}{}", labels[idx]), right_text_w);
                if is_sel {
                    crate::canvas::selected_row(&text)
                } else {
                    text
                }
            } else if row_idx == 0 && right_items.is_empty() {
                crate::canvas::dim(&pad_to("  (no matches)", right_text_w))
            } else {
                " ".repeat(right_text_w)
            };

            modal_lines.push(format!(
                "{} {} {} {} {}",
                crate::canvas::border_accent("│"),
                l_cell,
                crate::canvas::border_accent("│"),
                r_cell,
                crate::canvas::border_accent("│"),
            ));
        }

        // Divider above hint bar (closes middle column cleanly with ┴)
        modal_lines.push(format!(
            "{}{}{}{}{}",
            crate::canvas::border_accent("├"),
            crate::canvas::border_accent(&"─".repeat(left_w)),
            crate::canvas::border_accent("┴"),
            crate::canvas::border_accent(&"─".repeat(right_w)),
            crate::canvas::border_accent("┤"),
        ));

        // Hint footer
        let hint = "←→ switch column · ↑↓ select · Enter pick · Ctrl+S default · Esc cancel";
        modal_lines.push(format!(
            "{} {} {}",
            crate::canvas::border_accent("│"),
            crate::canvas::dim(&pad_to(hint, inner_total.saturating_sub(2))),
            crate::canvas::border_accent("│"),
        ));

        // Bottom border
        modal_lines.push(crate::canvas::border_accent(&format!(
            "╰{}╯",
            "─".repeat(inner_total)
        )));

        let modal_h = modal_lines.len();
        let top_row = term.height.saturating_sub(modal_h) / 2 + 1;
        let left_col = term.width.saturating_sub(box_w) / 2 + 1;

        let mut frame = String::from("\x1b[?25l");
        for (i, line) in modal_lines.iter().enumerate() {
            frame.push_str(&format!("\x1b[{};{}H\x1b[0m{line}\x1b[0m", top_row + i, left_col));
        }
        term.output.write_all(frame.as_bytes())?;
        term.output.flush()?;

        match term.key()? {
            Key::Scope if has_scope => {
                only_scoped = !only_scoped;
                highlight_current = true;
            }
            Key::Left => {
                if !left_items.is_empty() {
                    active_col = 0;
                }
            }
            Key::Right => {
                if !right_items.is_empty() {
                    active_col = 1;
                }
            }
            Key::Delete | Key::Cancel | Key::Interrupt | Key::Eof => return Ok(None),
            key @ (Key::Enter | Key::Sort) => {
                let picked = if active_col == 0 {
                    left_items.get(left_cursor).copied()
                } else {
                    right_items.get(right_cursor).copied()
                };
                if let Some(i) = picked {
                    return Ok(Some((i, key == Key::Sort)));
                }
            }
            Key::Up => {
                if active_col == 0 && !left_items.is_empty() {
                    left_cursor = (left_cursor + left_items.len() - 1) % left_items.len();
                } else if active_col == 1 && !right_items.is_empty() {
                    right_cursor = (right_cursor + right_items.len() - 1) % right_items.len();
                }
            }
            Key::Down => {
                if active_col == 0 && !left_items.is_empty() {
                    left_cursor = (left_cursor + 1) % left_items.len();
                } else if active_col == 1 && !right_items.is_empty() {
                    right_cursor = (right_cursor + 1) % right_items.len();
                }
            }
            Key::PageUp => {
                if active_col == 0 {
                    left_cursor = left_cursor.saturating_sub(list_h);
                } else {
                    right_cursor = right_cursor.saturating_sub(list_h);
                }
            }
            Key::PageDown => {
                if active_col == 0 && !left_items.is_empty() {
                    left_cursor = (left_cursor + list_h).min(left_items.len() - 1);
                } else if active_col == 1 && !right_items.is_empty() {
                    right_cursor = (right_cursor + list_h).min(right_items.len() - 1);
                }
            }
            Key::Home => {
                if active_col == 0 {
                    left_cursor = 0;
                } else {
                    right_cursor = 0;
                }
            }
            Key::End => {
                if active_col == 0 {
                    left_cursor = left_items.len().saturating_sub(1);
                } else {
                    right_cursor = right_items.len().saturating_sub(1);
                }
            }
            Key::WordErase => {
                if !query.is_empty() {
                    erase_word(&mut query);
                    left_cursor = 0;
                    right_cursor = 0;
                }
            }
            Key::Resize => continue,
            Key::Text(c) => {
                query.push(c);
                left_cursor = 0;
                right_cursor = 0;
            }
            Key::Erase => {
                query.pop();
                left_cursor = 0;
                right_cursor = 0;
            }
            Key::Clear => {
                query.clear();
                left_cursor = 0;
                right_cursor = 0;
            }
            Key::Paste => {
                query.push_str(&term.paste()?);
                left_cursor = 0;
                right_cursor = 0;
            }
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
            let marker = if cursor == selected { ">" } else { " " };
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
            &clipped(&term.selection_hint("change", true), term.width),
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
        let title_line = if rows.is_empty() {
            title.to_owned()
        } else {
            format!("{title}  ({}/{})", cursor + 1, rows.len())
        };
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
            let label = clipped(&labels[i], term.width.saturating_sub(3));
            let line = format!("{} {label}", if row == cursor { ">" } else { " " });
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
        screen.push_str(&crate::canvas::paint_line(&crate::canvas::dim(&clipped(
            &term.selection_hint("select", true),
            term.width,
        ))));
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

fn rename_input(term: &mut Terminal, name: &str) -> Result<Option<String>, Error> {
    // Keep the suffix reversed so cursor motion and insertions stay on scalar boundaries.
    let mut before = clean(name);
    let mut after = String::new();
    loop {
        let hint = term.selection_hint("save", false);
        write!(
            term.output,
            "\x1b[H\x1b[2JRename Session\r\n{}\x1b[7m{}\x1b[27m{}\r\n{hint}",
            clean(&before),
            after.chars().next_back().unwrap_or(' '),
            after.chars().rev().skip(1).collect::<String>()
        )?;
        match term.key()? {
            Key::Cancel | Key::Interrupt | Key::Eof => return Ok(None),
            Key::Enter => {
                let value = format!("{before}{}", after.chars().rev().collect::<String>());
                if !value.trim().is_empty() {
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
    active: Option<&Session>,
) -> Result<Option<&'static str>, Error> {
    let original = identity(path)?;
    if active.is_some_and(|s| identity(&s.path).ok() == Some(original)) {
        return Err("Cannot delete the currently active session".into());
    }
    let hint = term.selection_hint("confirm", false);
    let max_path = term
        .width
        .saturating_sub(hint.width() + 10)
        .max(16);
    let display_path = clipped_middle(&path.to_string_lossy(), max_path);
    let question = format!("Delete {display_path}? {hint}");
    write!(term.output, "\r\n{question}")?;
    loop {
        match term.key()? {
            Key::Resize => write!(term.output, "\x1b[H\x1b[2J{question}")?,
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
        let scope = if all { "All folders" } else { "Current folder" };
        let order = ["Threaded", "Recent", "Fuzzy"][filter.sort];
        let named = if filter.named { "Named" } else { "All names" };
        let w = term.width.max(20);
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
        let header = format!("Select session   {scope}   {order}   {named}{counter}");
        screen.push_str(&crate::canvas::paint_line(&crate::canvas::bold_accent(
            &clipped_ellipsis(&header, w),
        )));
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
                item.first.clone()
            } else {
                "(no messages)".into()
            };
            let indent = "  ".repeat(depth.min(8));
            let age = if !filter.paths && w >= 56 && item.modified > 0 && now_ms >= item.modified {
                let secs = (now_ms - item.modified) / 1000;
                let tag = if secs < 60 {
                    "just now".to_owned()
                } else if secs < 3600 {
                    format!("{}m ago", secs / 60)
                } else if secs < 86_400 {
                    format!("{}h ago", secs / 3600)
                } else {
                    format!("{}d ago", secs / 86_400)
                };
                format!("  {tag}")
            } else {
                String::new()
            };
            let age_w = age.width();
            let max_title = w.saturating_sub(3 + indent.len() + age_w).max(8);
            let display_title = if filter.paths {
                clipped_middle(&title, max_title)
            } else {
                clipped_ellipsis(&title, max_title)
            };
            let prefix = format!("{} {indent}{display_title}", if n == selected { ">" } else { " " });
            let styled = if n == selected {
                let plain_sel = if age.is_empty() {
                    prefix
                } else {
                    let pad = " ".repeat(w.saturating_sub(prefix.width() + age_w).max(1));
                    clipped(&format!("{prefix}{pad}{}", age.trim_start()), w)
                };
                crate::canvas::selected_row(&plain_sel)
            } else if age.is_empty() {
                prefix
            } else {
                let pad = " ".repeat(w.saturating_sub(prefix.width() + age_w).max(1));
                format!("{prefix}{pad}{}", crate::canvas::dim(age.trim_start()))
            };
            screen.push_str(&crate::canvas::paint_line(&styled));
            screen.push_str("\r\n");
        }
        if list.is_empty() {
            screen.push_str(&crate::canvas::paint_line(&crate::canvas::muted(
                "No matching sessions",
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
            let mut line2 = "^D delete".to_owned();
            if active.is_some() {
                line2.push_str("   ^R rename");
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
                format!("{named_key} named  {path_key} path  ^D del  ^R rename")
            } else {
                format!("{named_key} named  {path_key} path  ^D del")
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
                    match delete_session(
                        &mut term,
                        &items[i].path,
                        active.as_deref().and_then(|a| a.session.as_ref()),
                    ) {
                        Ok(Some(message)) => {
                            status = message.into();
                            items = scan(args, all)?;
                        }
                        Ok(None) => {}
                        Err(e) => status = e.to_string(),
                    }
                }
            }
            Key::Rename => {
                if let Some(current) = active.as_deref_mut()
                    && let Some(&(i, _)) = list.get(selected)
                    && let Some(name) = rename_input(&mut term, &items[i].name)?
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
