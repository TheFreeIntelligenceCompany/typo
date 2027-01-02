//! Terminal session selection shared by startup and /resume.
use crate::modal::{self, Layout, Modal, Tone};
use crate::terminal::{EditKey, EditorEvent, Key, Terminal};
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
    io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// Outcome of a mouse event on a row-based picker list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RowClick<T> {
    /// Clicked a row that should activate immediately (or was already selected).
    Activate(T),
    /// Clicked a row to move selection to it.
    Select(T),
    /// Mouse wheel scrolled (`-1` up, `+1` down).
    Wheel(isize),
    /// Mouse event did not hit a row or wheel.
    None,
}

/// Map a [`crate::terminal::Mouse`] report to a row selection, activation, or
/// scroll step given `(screen_y, item)` hit rows recorded during layout.
pub(crate) fn row_mouse<T: Copy + PartialEq>(
    mouse: crate::terminal::Mouse,
    rows_at: &[(usize, T)],
    current: Option<T>,
    single_click_activates: bool,
) -> RowClick<T> {
    if let Some(dir) = mouse.wheel() {
        return RowClick::Wheel(isize::from(dir));
    }
    if !mouse.left_press() {
        return RowClick::None;
    }
    match rows_at.iter().find(|(y, _)| *y == mouse.y) {
        Some(&(_, item)) if single_click_activates || current == Some(item) => {
            RowClick::Activate(item)
        }
        Some(&(_, item)) => RowClick::Select(item),
        None => RowClick::None,
    }
}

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
impl Query {
    /// Over a conversation only text that is really there counts; scattered letters, which
    /// match almost any long text, are tried on the session's own name alone.
    /// The flag says the words are really in it.
    fn session_score(&self, whole: &str, name: &str) -> Option<(i64, bool)> {
        let there = match self {
            Self::Words(words) => words.iter().all(|(phrase, w)| *phrase || whole.contains(w.as_str())),
            Self::Regex(_) => true,
        };
        match there.then(|| self.score(whole)).flatten() {
            Some(score) => Some((score, true)),
            None => self.score(&name.to_lowercase()).map(|score| (score, false)),
        }
    }
    /// Whether `text` contains every word as typed.
    fn literal(&self, text: &str) -> bool {
        matches!(self, Self::Words(words) if words.iter().all(|(_, w)| text.contains(w.as_str())))
    }
}

/// Once something contains what was typed, matches on scattered letters are noise.
fn keep_literal<T>(rows: &mut Vec<T>, query: &Query, text: impl Fn(&T) -> bool) {
    if matches!(query, Query::Words(_)) && rows.iter().any(&text) {
        rows.retain(text);
    }
}

fn rows(items: &[Item], filter: &Filter) -> Vec<(usize, usize)> {
    let query = Query::parse(&filter.query);
    let mut indices: Vec<_> = items
        .iter()
        .enumerate()
        .filter(|(_, i)| !filter.named || !i.name.is_empty())
        .filter_map(|(n, i)| Some((n, query.session_score(&i.search, &i.name)?)))
        .collect();
    // A name matched on scattered letters counts only when nothing contains the words.
    let contained = indices.iter().any(|(_, (_, there))| *there);
    indices.retain(|(_, (_, there))| *there || !contained);
    let mut indices: Vec<_> = indices.into_iter().map(|(n, (score, _))| (n, score)).collect();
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

fn renamed_selection(items: &[Item], filter: &mut Filter, renamed: &Path) -> Option<usize> {
    let index = items.iter().position(|item| item.path == renamed)?;
    let position = |filter: &Filter| rows(items, filter).iter().position(|&(i, _)| i == index);
    position(filter).or_else(|| {
        // A search for the old name may now hide the renamed session.
        filter.query.clear();
        position(filter)
    })
}

/// The message box holds an unsent message (set by the editor when it draws).
pub(crate) static DRAFT_HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Keys typed while an approval was open. The editor takes them back before it reads more.
static KEPT_KEYS: std::sync::Mutex<Vec<u8>> = std::sync::Mutex::new(Vec::new());
const TYPING_NOTE: &str = "You were typing. Use ↑↓ to choose; your text comes back after you answer.";
/// The same when the message box is empty, for example just after sending.
const EMPTY_BOX_NOTE: &str = "Enter does nothing yet. Use ↑↓ to choose.";
const EARLY_NOTE: &str = "This question just opened. Press Enter again to choose.";
const TOO_SHORT: &str = "Make the window taller to see the command";

pub(crate) fn take_kept_keys() -> Vec<u8> {
    std::mem::take(&mut *KEPT_KEYS.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Whether a key belongs to the message box even while an approval is open. Arrows choose,
/// Enter and Esc answer; everything else is something the user is writing.
fn is_draft_key(key: Key) -> bool {
    !matches!(
        key,
        Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Enter | Key::Cancel | Key::Interrupt | Key::Eof | Key::Resize | Key::Release | Key::Mouse(_)
    )
}

/// Whether a key writes or erases text. Other keys kept for the message box, such as
/// a shortcut or a cursor key, are not someone writing.
fn writes_text(key: Key) -> bool {
    matches!(
        key,
        Key::Text(_) | Key::Paste | Key::Erase | Key::Delete | Key::WordErase | Key::Edit(EditKey::Newline | EditKey::Yank)
    )
}

/// What an approval is about, as whole lines.
pub(crate) struct Preview {
    pub(crate) text: String,
    /// The call runs or writes this text, so a line out of sight starts the dialog on its safe choice.
    pub(crate) runs: bool,
    /// An edit: `- ` and `+ ` lines take the colours the chat's diff uses.
    pub(crate) diff: bool,
}

/// Whether an edit's preview line adds (`true`) or removes (`false`) text.
fn change(line: &str, diff: bool) -> Option<bool> {
    match line.get(..2) {
        Some("+ ") if diff => Some(true),
        Some("- ") if diff => Some(false),
        _ => None,
    }
}

/// The preview as dialog rows for `width` columns, indented two, indentation kept. Every row
/// of it: what the person is asked to allow is never left out.
///
/// `text` already shows control characters as text, so the only escapes in a row
/// are the colours added here.
fn preview_rows(text: &str, diff: bool, width: usize) -> Vec<String> {
    let max = width.saturating_sub(2).max(6);
    text.lines()
        .flat_map(|line| {
            // Every wrapped row of a changed line keeps its colour.
            let paint: fn(&str) -> String = match change(line, diff) {
                Some(false) => crate::canvas::error,
                Some(true) => crate::canvas::success,
                None => str::to_owned,
            };
            // Wrapped, never clipped: a cut tail could hide anything.
            crate::wrap::wrap_text_with_ansi(line, max)
                .into_iter()
                .map(move |row| format!("  {}", paint(&clipped_ellipsis(&row, max))))
        })
        .collect()
}

/// The first preview row to show and how many, when `total` rows have `room` rows.
/// One row of `room` then says what is out of sight.
fn preview_window(total: usize, room: usize, scroll: usize) -> (usize, usize) {
    if total <= room {
        return (0, total);
    }
    let shown = room.saturating_sub(1).max(1);
    (scroll.min(total.saturating_sub(shown)), shown)
}

/// A key already on its way when an approval appeared is not an answer to it: an
/// Enter meant for the message being typed must not allow a command. Keys that only
/// deny, move or repaint still count: a dropped arrow would leave Enter on "Allow once"
/// for someone who had moved to "Deny".
fn typed_ahead(since_opened: std::time::Duration, key: Key) -> bool {
    since_opened < std::time::Duration::from_millis(500)
        && !matches!(
            key,
            Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Cancel | Key::Interrupt | Key::Eof | Key::Resize
        )
}

pub struct ExtensionSelector {
    term: Terminal,
    request: json::JsonValue,
    deadline: Option<std::time::Instant>,
    displayed_seconds: Option<u64>,
    options: Vec<String>,
    index: usize,
    /// The last render had to cut what must be read before choosing to fit the terminal.
    cut: bool,
    /// The window is too short to show any of an approval's command, so only the safe
    /// choice is taken.
    hidden: bool,
    /// The first row of a long preview or message in view, and how many rows PgUp and PgDn move by.
    scroll: usize,
    page: usize,
    /// The rows of an approval's preview and the width they were wrapped for. A long file is
    /// not wrapped again for every key.
    preview: Option<(usize, Vec<String>)>,
    /// Enter came too soon after the question opened to be an answer to it.
    early: bool,
    /// When the dialog opened, and whether it has been repainted since: a
    /// frame the editor was already drawing can land on top of the first paint.
    opened: std::time::Instant,
    settled: bool,
    /// The conversation below this dialog, as last painted (`modal::backdrop_version`).
    backdrop: usize,
    /// A tool approval: the hint says Esc denies (set by `approval_dialog` only, so
    /// extension dialogs keep Pi's hint).
    approval: bool,
    /// Keys typed ahead do not answer it.
    guarded: bool,
    /// The user was writing when this approval opened, or has typed since.
    typing: bool,
    /// Nothing is selected, so Enter answers nothing.
    unpicked: bool,
    /// Screen row (zero-based) and option index of each choice drawn, for clicks.
    /// The choices top to bottom, as they were last drawn.
    order: Vec<usize>,
    rows_at: Vec<(usize, usize)>,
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
        let approval = request["approval"] == true;
        // An extension's question that opens during a reply can also catch someone typing.
        let guarded = approval || request["busy"] == true;
        let typing = guarded
            && (DRAFT_HELD.load(std::sync::atomic::Ordering::SeqCst)
                || !KEPT_KEYS.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
                || crate::terminal::typed_within(std::time::Duration::from_secs(1)));
        let mut selector = Self {
            typing,
            unpicked: typing,
            rows_at: Vec::new(),
            preview: None,
            order: Vec::new(),
            deadline: request["timeout"]
                .as_u64()
                .filter(|&ms| ms > 0)
                .and_then(|ms| {
                    std::time::Instant::now().checked_add(std::time::Duration::from_millis(ms))
                }),
            displayed_seconds: None,
            term: Terminal::open(crate::terminal::Mode::Selector)?,
            approval,
            guarded,
            request,
            options,
            index: initial,
            cut: false,
            hidden: false,
            scroll: 0,
            page: 0,
            early: false,
            opened: std::time::Instant::now(),
            settled: false,
            backdrop: crate::modal::backdrop_version(),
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
        self.backdrop = crate::modal::backdrop_version();
        let layout = Layout::of(&self.term);
        let w = layout.width;
        let title = self.request["title"].as_str().map(clean_lines).unwrap_or_default();
        let message = self.request["message"].as_str().map(clean_lines).unwrap_or_default();
        let description = self.request["description"].as_str().map(clean_lines).unwrap_or_default();
        let mut modal = Modal {
            tone: if self.approval { Tone::Caution } else { Tone::Normal },
            // Extensions ask while the agent works, as approvals do; only their requests have an id.
            over_chat: self.approval || self.request["overChat"] == true || !self.request["id"].is_null(),
            counter: self.displayed_seconds.map(|s| format!("({s}s)")).unwrap_or_default(),
            ..Modal::default()
        };
        // A one-line question is the title. A longer one is repeated in the body, in full.
        let title_fits = !title.contains('\n')
            && title.width() + modal.counter.width() + 1 <= w.saturating_sub(2);
        modal.title = title.lines().next().unwrap_or("Choose").to_owned();
        // A row of what is being approved, and the row saying there is more of it.
        let need = if self.approval && self.request["preview"].as_str().is_some_and(|text| !text.is_empty()) { 2 } else { 0 };
        // Keep room for up to three options: on a short terminal the message is cut,
        // not the choices. An approval's preview comes before both.
        let drafted = DRAFT_HELD.load(std::sync::atomic::Ordering::SeqCst)
            || !KEPT_KEYS.lock().unwrap_or_else(|e| e.into_inner()).is_empty();
        let mut note = if self.typing && drafted {
            modal::text(TYPING_NOTE, w, crate::canvas::warning)
        } else if self.typing && self.unpicked {
            modal::text(EMPTY_BOX_NOTE, w, crate::canvas::warning)
        } else if self.early {
            modal::text(EARLY_NOTE, w, crate::canvas::warning)
        } else {
            Vec::new()
        };
        if layout.rows <= need + note.len() {
            note.clear();
        }
        let room = layout.rows.saturating_sub(self.options.len().min(3) + 1 + note.len())
            .max(need.min(layout.rows.saturating_sub(1)))
            .max(1);
        // A long title must not push the body or the choices off the screen.
        let mut title_cut = false;
        if !title_fits && self.approval {
            // Too short to wrap the question and still show what is being asked
            // about (the command): keep the question to the title.
            // The lines under the question (what an external agent may do) are always drawn;
            // the question itself is already on the border when it fits there.
            let under = title.split_once('\n');
            let body = match under {
                Some((head, rest)) if head.width() + modal.counter.width() + 1 <= w.saturating_sub(2) => rest,
                _ => title.as_str(),
            };
            if message.is_empty() && self.request["preview"].is_null() || under.is_some() || room > 4 {
                let mut rows = modal::text(body, w, plain);
                let most = room.saturating_sub(4).max(1);
                title_cut = rows.len() > most;
                if title_cut {
                    rows.truncate(most - 1);
                    rows.push(crate::canvas::warning("…"));
                }
                modal.rows.extend(rows);
            }
        }
        let mut cut = false;
        self.page = 0;
        if !self.approval && (!title_fits || !message.is_empty()) {
            // A long question scrolls with its message: an extension may put the command in it.
            let mut rows = if title_fits { Vec::new() } else { modal::text(&title, w, plain) };
            rows.extend(modal::text(&message, w, crate::canvas::muted));
            let left = room.saturating_sub(modal.rows.len()).max(1);
            cut = rows.len() > left;
            if cut {
                self.page = left.saturating_sub(1).max(1);
                self.scroll = self.scroll.min(rows.len().saturating_sub(self.page));
                let below = rows.len().saturating_sub(self.scroll + self.page);
                modal.rows.extend(rows.into_iter().skip(self.scroll).take(self.page));
                let more = match below {
                    0 => "The end. PgUp goes back up.".to_owned(),
                    1 => "… 1 more line. PgDn shows it.".to_owned(),
                    n => format!("… {n} more lines. PgDn shows them."),
                };
                modal.rows.push(crate::canvas::warning(&clipped_ellipsis(&more, w)));
            } else {
                self.scroll = 0;
                modal.rows.extend(rows);
            }
        } else if self.approval {
            // What is being approved stands out; why it needs approval is secondary.
            let text = self.request["preview"].as_str().unwrap_or("");
            let rows = match self.preview.take() {
                Some((width, rows)) if width == w => rows,
                _ => preview_rows(text, self.request["previewDiff"] == true, w),
            };
            let mut after = Vec::new();
            let mut reason = modal::text(&message, w, crate::canvas::muted);
            if !rows.is_empty() && !reason.is_empty() {
                reason.insert(0, String::new());
            }
            let left = room.saturating_sub(modal.rows.len()).max(1);
            // On a short terminal the reason scrolls after the preview: nothing is dropped.
            let room = if left >= reason.len() + rows.len().min(4) {
                left - reason.len()
            } else {
                after.append(&mut reason);
                left
            };
            let total = rows.len() + after.len();
            let (start, shown) = preview_window(total, room, self.scroll);
            (self.scroll, self.page) = (start, if shown < total { shown } else { 0 });
            modal.rows.extend(rows.iter().chain(&after).skip(start).take(shown).map(|row| plain(row)));
            self.preview = Some((w, rows));
            if shown < total {
                let below = total - start - shown;
                let mut more = match (start, below) {
                    // Wrapped screen rows, not the file's lines, which the title counts.
                    (0, 1) => "… 1 more row. PgDn shows it.".to_owned(),
                    (0, _) => format!("… {below} more rows. PgDn shows them."),
                    (_, 0) => "The end. PgUp goes back up.".to_owned(),
                    _ => format!("… {below} more rows, {start} above. PgUp, PgDn."),
                };
                // Many pages: say how to get to either end.
                let ends = format!("{} {}", more.trim_end_matches('.'), "· Home, End.");
                if start.max(below) > 3 * shown && ends.width() <= w {
                    more = ends;
                }
                // With no preview, what is out of sight is what is being asked about.
                cut = self.request["previewRuns"] == true || self.request["preview"].is_null() || self.request["cutDefault"].is_null();
                // Why the safe choice is selected.
                let why = format!("{more} Deny is selected until you choose.");
                let safe = cut && below > 0 && !self.unpicked && self.request["cutDefault"].as_usize() == Some(self.index);
                if safe && why.width() <= w {
                    more = why;
                }
                modal.rows.push(crate::canvas::warning(&clipped_ellipsis(&more, w)));
            }
            modal.rows.extend(reason);
        }
        self.hidden = need > 0 && layout.rows < 2;
        // What a cut title hid cannot be scrolled to, so Enter must not approve it.
        self.cut = cut || title_cut || self.hidden;
        modal.rows.extend(modal::text(&description, w, crate::canvas::muted));
        modal.rows.truncate(layout.rows.saturating_sub(1 + note.len()));
        modal.rows.extend(note);
        if !modal.rows.is_empty() && layout.rows > modal.rows.len() + self.options.len() {
            modal.rows.push(String::new());
        }
        if self.hidden {
            modal.rows = modal::text(TOO_SHORT, w, crate::canvas::warning);
        }
        let visible = layout.rows.saturating_sub(modal.rows.len()).max(1);
        // With choices out of sight, "Allow once" goes next to "Deny", so the first
        // step up from the safe choice is never the widest grant.
        self.order = (0..self.options.len()).collect();
        if self.approval && visible < self.options.len() && self.options.len() == 3 && self.request["cutDefault"] == 2 {
            self.order.swap(0, 1);
        }
        let start = (self.row() + 1).saturating_sub(visible);
        self.rows_at.clear();
        for &i in self.order.iter().skip(start).take(visible) {
            self.rows_at.push((layout.body_top() + modal.rows.len(), i));
            modal.rows.push(modal::choice(&self.options[i], !self.unpicked && i == self.index, w));
        }
        modal.hint = if self.approval {
            approval_hint(
                &self.term.key_label(Key::Up, "↑"),
                &self.term.key_label(Key::Down, "↓"),
                &self.term.key_label(Key::Enter, "Enter"),
                &self.term.key_label(Key::Cancel, "Esc"),
                (self.request["canStop"] == true).then(|| self.term.key_label(Key::Interrupt, "Ctrl+C")),
                w,
            )
        } else {
            let hint = self.term.selection_hint("choose", true);
            // A later step of a form: Esc returns to the step before.
            if self.request["back"] == true { hint.replace(" cancel", " back") } else { hint }
        };
        modal.draw(&mut self.term)?;
        Ok(())
    }
    /// The next key of an approval. What the user is writing never reaches the choices: it
    /// is kept for the message box, and nothing stays selected.
    fn approval_key(&mut self, timeout: std::time::Duration) -> Result<Option<Key>, Error> {
        let Some((key, raw)) = self.term.recorded_key(timeout)? else { return Ok(None) };
        // In a list Ctrl+C means the same as Esc. Here it stops the reply.
        if key == Key::Cancel && self.request["canStop"] == true && self.term.matches_binding(&raw, "app.clear") {
            return Ok(Some(Key::Interrupt));
        }
        // In a preview that scrolls, Home and End go to its ends.
        if !is_draft_key(key) || self.page > 0 && matches!(key, Key::Home | Key::End) {
            return Ok(Some(key));
        }
        let wrote = !raw.is_empty() && writes_text(key);
        if !raw.is_empty() {
            KEPT_KEYS.lock().unwrap_or_else(|e| e.into_inner()).extend(raw);
        }
        if wrote {
            (self.typing, self.unpicked) = (true, true);
            self.render()?;
        }
        Ok(Some(Key::Ignore))
    }
    pub fn poll(&mut self) -> Result<Option<json::JsonValue>, Error> {
        let key = if self.guarded {
            self.approval_key(std::time::Duration::ZERO)?
        } else {
            self.term.poll_key()?
        };
        let Some(key) = key else {
            if self.displayed_seconds != self.seconds_left()
                || self.backdrop != crate::modal::backdrop_version()
                || self.settle_due()
            {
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
    /// Where the selected choice is on the screen.
    fn row(&self) -> usize {
        self.order.iter().position(|&i| i == self.index).unwrap_or(self.index)
    }
    fn step(&mut self, by: isize) {
        let row = self.row().saturating_add_signed(by).min(self.options.len().saturating_sub(1));
        self.index = self.order.get(row).copied().unwrap_or(row);
    }
    fn handle_key(&mut self, key: Key) -> Result<Option<json::JsonValue>, Error> {
        // A click selects a choice; a second click (or first click on non-approval
        // dialogs) takes it. Approval dialogs always require selecting first so a
        // stray click cannot approve a dangerous action.
        let key = match key {
            Key::Mouse(mouse) if mouse.left_press() => {
                match self.rows_at.iter().find(|row| row.0 == mouse.y) {
                    Some(&(_, i)) if self.approval && (self.unpicked || i != self.index) => {
                        (self.index, self.unpicked) = (i, false);
                        self.render()?;
                        return Ok(None);
                    }
                    Some(&(_, i)) => {
                        (self.index, self.unpicked) = (i, false);
                        Key::Enter
                    }
                    None => return Ok(None),
                }
            }
            key => key,
        };
        // Reading the rest of a cut preview is not an answer.
        if self.page > 0 {
            let step = match key {
                Key::PageUp => -(self.page as isize),
                Key::PageDown => self.page as isize,
                Key::Mouse(mouse) => mouse.wheel().map_or(0, isize::from),
                Key::Home => isize::MIN,
                Key::End => isize::MAX,
                _ => 0,
            };
            if step != 0 {
                self.scroll = self.scroll.saturating_add_signed(step);
                self.render()?;
                return Ok(None);
            }
        }
        if self.guarded && (typed_ahead(self.opened.elapsed(), key) && !self.typing || self.unpicked && key == Key::Enter) {
            if key == Key::Enter && !self.unpicked && !self.early {
                self.early = true;
                self.render()?;
            }
            return Ok(None);
        }
        self.early = false;
        if self.hidden && key == Key::Enter && self.request["cutDefault"].as_usize() != Some(self.index) {
            return Ok(None);
        }
        // The first arrow picks a row. A cut preview picks the safe one.
        if self.unpicked && matches!(key, Key::Up | Key::Down) {
            self.unpicked = false;
            self.index = match self.request["cutDefault"].as_usize() {
                Some(safe) if self.cut => safe,
                _ if key == Key::Up => self.options.len().saturating_sub(1),
                _ => 0,
            };
            self.render()?;
            return Ok(None);
        }
        let id = self.id().clone();
        match key {
            Key::PageUp if self.cut => self.scroll = self.scroll.saturating_sub(self.page),
            Key::PageDown if self.cut => self.scroll += self.page,
            Key::Up | Key::Text('k') => self.step(-1),
            Key::Down | Key::Text('j') => self.step(1),
            Key::Cancel | Key::Interrupt | Key::Eof => {
                return Ok(Some(json::object! {id:id,cancelled:true,interrupted:key==Key::Interrupt}));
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
            // Back on top of another dialog, or moved: keys already on their way are not for it.
            Key::Resize => self.opened = std::time::Instant::now(),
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
pub(crate) fn approval_hint(up: &str, down: &str, enter: &str, cancel: &str, stop: Option<&str>, width: usize) -> String {
    let stop = stop.map(|key| format!("{key} stop the reply   ")).unwrap_or_default();
    let nav = if up == "↑" && down == "↓" { "↑↓".to_owned() } else { format!("{up}/{down}") };
    [
        format!("{nav} move   {enter} choose   {stop}{cancel} deny"),
        format!("{enter} choose   {stop}{cancel} deny"),
        format!("{enter} choose   {cancel} deny"),
        format!("{cancel} deny"),
    ]
    .into_iter()
    .find(|hint| hint.width() <= width)
    .unwrap_or_else(|| format!("{cancel} deny"))
}

/// A tool approval: the call's preview, why it asks, and the choices.
pub(crate) fn approval_dialog(
    title: &str,
    preview: Option<Preview>,
    reason: &str,
    options: &[&str],
    cut_default: usize,
    stopped: &dyn Fn() -> bool,
    reply: Option<&crate::provider::Cancellation>,
) -> Result<Option<String>, Error> {
    select_dialog_inner(title, Some(reason), options, Some(cut_default), false, preview, Some((stopped, reply)), true)
}

/// A select dialog with a secondary message (a reason or preview) under the title.
pub fn select_dialog_with_message(
    title: &str,
    message: Option<&str>,
    options: &[&str],
    cut_default: Option<usize>,
    start_on_cut_default: bool,
) -> Result<Option<String>, Error> {
    select_dialog_inner(title, message, options, cut_default, start_on_cut_default, None, None, false)
}

/// A question about the message being sent. The conversation stays in view around it.
pub(crate) fn ask_over_chat(
    title: &str,
    message: Option<&str>,
    options: &[&str],
    cut_default: usize,
) -> Result<Option<String>, Error> {
    select_dialog_inner(title, message, options, Some(cut_default), false, None, None, true)
}

pub(crate) fn select_dialog_inner(
    title: &str,
    message: Option<&str>,
    options: &[&str],
    cut_default: Option<usize>,
    start_on_cut_default: bool,
    preview: Option<Preview>,
    // Set for an approval: says when the call it asks about is gone, and what Ctrl+C stops.
    approval: Option<(&dyn Fn() -> bool, Option<&crate::provider::Cancellation>)>,
    over_chat: bool,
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
    if let Some(preview) = preview {
        request["preview"] = preview.text.into();
        request["previewRuns"] = preview.runs.into();
        request["previewDiff"] = preview.diff.into();
    }
    request["approval"] = approval.is_some().into();
    request["canStop"] = approval.is_some_and(|(_, reply)| reply.is_some()).into();
    request["overChat"] = over_chat.into();
    let mut selector = ExtensionSelector::open(request)?;
    loop {
        let key = match approval {
            Some((stopped, _)) => {
                if stopped() {
                    return Ok(None);
                }
                match selector.approval_key(std::time::Duration::from_millis(200))? {
                    Some(key) => key,
                    // The prompt may have painted over it: never take an answer unseen.
                    None => {
                        if !selector.term.is_covered() {
                            selector.render()?;
                        }
                        continue;
                    }
                }
            }
            None => selector.next_key()?,
        };
        if let Some(reply) = selector.handle_key(key)? {
            if reply["interrupted"] == true
                && let Some((_, Some(running))) = approval
            {
                running.abort();
            }
            return Ok(reply["value"].as_str().map(str::to_owned));
        }
    }
}

/// The `/resume` filters: Pi's `◉`/`○` scope, `Name:` and `Order:`. When narrow, whole
/// parts drop in this order: Order, Name, the inactive scope.
fn resume_header(all: bool, sort: &str, named: bool, width: usize) -> String {
    use crate::canvas::{accent, muted};
    let (folder, every) = if all {
        (muted("○ Current folder | "), accent("◉ All"))
    } else {
        (accent("◉ Current folder"), muted(" | ○ All"))
    };
    let name = format!("   {}{}", muted("Names: "), accent(if named { "only named" } else { "all" }));
    let sort = format!("   {}{}", muted("Order: "), accent(sort));
    [
        format!("{folder}{every}{name}{sort}"),
        // `Ctrl+S change order` is offered below, so the order stays; all names is the usual state.
        if named { format!("{folder}{every}{name}") } else { format!("{folder}{every}{sort}") },
        format!("{folder}{every}"),
    ]
    .into_iter()
    .find(|line| crate::width::visible_width(line) <= width)
    .unwrap_or(if all { every } else { folder })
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

/// The title, the text under it and the verb of a confirmation: the question is the title,
/// what follows is the consequence, and its first word says what Enter does.
fn confirm_parts(message: &str) -> (String, &str, String) {
    let end = message.match_indices(['.', '?']).find(|(i, _)| message[i + 1..].chars().next().is_none_or(char::is_whitespace));
    let Some((end, mark)) = end else {
        return ("Continue?".into(), message.trim(), "continue".into());
    };
    let question = format!("{}?", &message[..end]);
    let body = message[end + mark.len()..].trim();
    let body = body.strip_suffix("Continue?").unwrap_or(body).trim_end();
    let mut words = question.split([' ', '?']);
    let mut verb = words.next().unwrap_or_default().to_lowercase();
    if verb == "sign" {
        verb = format!("sign {}", words.next().unwrap_or_default());
    }
    (question, body, verb)
}

/// A question answered with Enter or Esc.
pub fn confirm(message: &str) -> Result<bool, Error> {
    ask(message, false)
}

/// [`confirm`] for "leave?": there Ctrl+C means leave too, not stay.
pub(crate) fn confirm_leaving(message: &str) -> Result<bool, Error> {
    ask(message, true)
}

fn ask(message: &str, interrupt: bool) -> Result<bool, Error> {
    // A list reads Ctrl+C as Esc, so telling them apart takes a dialog's keys.
    let mode = if interrupt { crate::terminal::Mode::DialogInput } else { crate::terminal::Mode::Selector };
    let mut term = Terminal::open(mode)?;
    // It discards, wherever it was opened from.
    let _esc = modal::esc_says("cancel");
    let message = clean_lines(message);
    let (title, body, verb) = confirm_parts(&message);
    // The Enter that ended the step before must not answer this.
    let opened = std::time::Instant::now();
    let mut early = false;
    loop {
        let layout = Layout::of(&term);
        // A question too long for the border is repeated in the box, in full.
        let body = if title.width() + 2 > layout.width { &message } else { body };
        Modal {
            rows: modal::text(&if early { format!("{body}\n\n{EARLY_NOTE}") } else { body.to_owned() }, layout.width, plain),
            hint: term.selection_hint(&verb, false),
            tone: Tone::Caution,
            ..Modal::new(title.as_str())
        }
        .draw(&mut term)?;
        match term.key()? {
            Key::Enter if typed_ahead(opened.elapsed(), Key::Enter) => early = true,
            Key::Enter => return Ok(true),
            Key::Interrupt if interrupt => return Ok(true),
            Key::Cancel | Key::Interrupt | Key::Eof => return Ok(false),
            _ => {}
        }
    }
}

/// `clean`, keeping line breaks.
fn clean_lines(text: &str) -> String {
    text.lines().map(clean).collect::<Vec<_>>().join("\n")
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

/// The parent choice on one row: its path loses the start, so the folder's name stays.
fn fit_parent(option: &str, width: usize) -> String {
    const HEAD: &str = "Trust the parent folder (";
    match option.strip_prefix(HEAD).and_then(|rest| rest.strip_suffix(')')) {
        Some(path) if option.width() > width => {
            format!("{HEAD}{})", tail_ellipsis(&clean(path), width.saturating_sub(HEAD.len() + 1)))
        }
        _ => option.to_owned(),
    }
}

/// Lines describing what a folder would load, for both trust prompts.
pub fn trust_summary_lines(cwd: &Path) -> Vec<String> {
    let items = crate::resources::project_summary(cwd);
    if items.is_empty() {
        return vec!["Nothing in it that Typo would load or run.".to_owned()];
    }
    items.into_iter().map(|(runs, text)| format!("{} {text}", if runs { "!" } else { "·" })).collect()
}

/// The summary under its headings. What sits above the folder is not "in" it.
pub(crate) fn trust_sections(cwd: &Path, lines: Vec<String>) -> Vec<(&'static str, Vec<String>)> {
    let (above, here): (Vec<String>, Vec<String>) = lines.into_iter().partition(|line| {
        line.split_once(" from ").is_some_and(|(_, path)| !Path::new(path).starts_with(cwd))
    });
    [("This folder contains:", here), ("Trusting also loads, from parent folders:", above)]
        .into_iter()
        .filter(|(_, lines)| !lines.is_empty())
        .collect()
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

/// `use_theme` is the `--use-theme` of this run; it outranks the saved theme.
pub fn select_trust(cwd: &Path, current: Option<bool>, use_theme: Option<&str>) -> Result<Option<bool>, Error> {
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
    // At first start Esc carries on without trusting; from /trust it cancels.
    let _esc = current.is_none().then(|| crate::modal::esc_says("skip"));
    let mut term = Terminal::open(crate::terminal::Mode::Selector)?;
    // No agent, and so no theme, exists yet: paint in the user's configured theme (default obsidian).
    let configured = crate::resources::config(&dir, "settings.json").ok().and_then(|s| s["theme"].as_str().map(str::to_owned));
    let _ = crate::interactive::markdown::Markdown::startup(use_theme.or(configured.as_deref()));
    loop {
        let layout = Layout::of(&term);
        let w = layout.width;
        let path = crate::canvas::accent(&tail_ellipsis(&clean(&cwd.to_string_lossy()), w));
        // How many choices are listed: a window around the selection on a short terminal.
        let mut shown = options.len();
        let mut modal = Modal { hint: term.selection_hint("choose", true), ..Modal::default() };
        if let Some(current) = current {
            modal.title = "Project trust".into();
            modal.rows.push(path);
            // Wrapped whole: the end of an inherited path says which folder decided.
            modal.rows.extend(modal::text(&format!("Saved decision: {saved_text}"), w, crate::canvas::muted));
            modal.rows.push(crate::canvas::muted(&format!("Current session: {}", label(current))));
            if layout.rows > modal.rows.len() + options.len() {
                modal.rows.push(String::new());
            }
        } else {
            modal.title = "Trust this folder?".into();
            modal.tone = Tone::Caution;
            // Warnings (`!`) are why the prompt exists: the choices shrink to a window around
            // the selection, and the explanation goes, before a warning is hidden.
            let all = trust_summary_lines(cwd);
            let warnings = all.iter().filter(|l| l.starts_with('!')).count();
            shown = options.len().min(layout.rows.saturating_sub(warnings)).max(1);
            let mut summary = fit_summary(all, layout.rows.saturating_sub(shown));
            summary.truncate(layout.rows.saturating_sub(shown));
            let explanation = modal::text(
                "Trusting it lets Typo run what is in it, and turns on /undo.",
                w,
                crate::canvas::muted,
            );
            let mut spare = layout.rows - shown - summary.len();
            let mut take = |rows: usize| {
                let fits = spare >= rows;
                spare -= if fits { rows } else { 0 };
                fits
            };
            let sections = trust_sections(cwd, summary);
            // A heading too long for the box wraps.
            let headings: usize = sections.iter().map(|(title, _)| modal::text(title, w, crate::canvas::bold_accent).len()).sum();
            let (heading, folder) = (take(headings), take(1));
            let explain = take(explanation.len());
            let roomy = take(3);
            if folder {
                modal.rows.push(path);
            }
            if explain {
                modal.rows.extend(roomy.then(String::new));
                modal.rows.extend(explanation);
            }
            modal.rows.extend(roomy.then(String::new));
            for (title, lines) in sections {
                if heading {
                    modal.rows.extend(modal::text(title, w, crate::canvas::bold_accent));
                }
                for line in lines {
                    let room = w.saturating_sub(2);
                    // A long path loses its start: its end says which folder it is.
                    let text = match line.split_once(" from ") {
                        Some((what, path)) if line.width() > room => {
                            format!("{what} from {}", tail_ellipsis(path, room.saturating_sub(what.width() + 6).max(8)))
                        }
                        _ => clipped_ellipsis(&line, room),
                    };
                    let styled = if line.starts_with('!') { crate::canvas::warning(&text) } else { crate::canvas::muted(&text) };
                    modal.rows.push(format!("  {styled}"));
                }
            }
            modal.rows.extend(roomy.then(String::new));
        }
        let visible = shown.min(layout.rows.saturating_sub(modal.rows.len())).max(1);
        let first = (selected + 1).saturating_sub(visible);
        let mut rows_at = Vec::new();
        for (i, (_, _, option)) in options.iter().enumerate().skip(first).take(visible) {
            rows_at.push((layout.body_top() + modal.rows.len(), i));
            let marker = if Some(i) == initial { "✓ " } else if initial.is_some() { "  " } else { "" };
            modal.rows.push(modal::choice(&format!("{marker}{}", fit_parent(option, w.saturating_sub(2 + marker.width()))), i == selected, w));
        }
        modal.draw(&mut term)?;
        let key = match term.key()? {
            Key::Mouse(mouse) => match row_mouse(mouse, &rows_at, Some(selected), true) {
                RowClick::Activate(i) => {
                    selected = i;
                    Key::Enter
                }
                RowClick::Select(i) => {
                    selected = i;
                    continue;
                }
                RowClick::Wheel(step) => {
                    selected = selected.saturating_add_signed(step).min(options.len().saturating_sub(1));
                    continue;
                }
                RowClick::None => continue,
            },
            key => key,
        };
        match key {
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
        let layout = Layout::of(&term);
        let w = layout.width;
        let mut modal = Modal {
            title: "Fork from a message".into(),
            hint: term.selection_hint("fork", true),
            ..Modal::default()
        };
        if layout.rows >= 8 {
            modal.rows = modal::text(DESCRIPTION, w, crate::canvas::muted);
            modal.rows.push(String::new());
        }
        let count = layout.rows.saturating_sub(modal.rows.len()).clamp(1, messages.len());
        modal.counter = position(selected, messages.len(), count);
        let start = selected.saturating_sub(count / 2).min(messages.len() - count);
        let mut rows_at = Vec::new();
        for (i, (_, text)) in messages.iter().enumerate().skip(start).take(count) {
            rows_at.push((layout.body_top() + modal.rows.len(), i));
            let label = crate::tasks_loop::goal_label(text).unwrap_or_else(|| text.trim().to_owned());
            modal.rows.push(modal::choice(&format!("{}. {}", i + 1, clean(&label)), i == selected, w));
        }
        modal.draw(&mut term)?;
        match term.key()? {
            Key::Mouse(mouse) => match row_mouse(mouse, &rows_at, Some(selected), true) {
                RowClick::Activate(i) => return Ok(Some(i)),
                RowClick::Select(i) => selected = i,
                RowClick::Wheel(step) => {
                    selected = selected.saturating_add_signed(step).min(messages.len().saturating_sub(1));
                }
                RowClick::None => {}
            },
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
    /// `$0.60 in  $2.50 out` per million tokens, `free`, or empty when unknown.
    pub price: String,
    pub scoped: bool,
    /// The level the model would be used with, and those it can be set to.
    pub thinking: &'static str,
    pub thinking_levels: Vec<&'static str>,
}

/// The price column of `/model`, from a catalog `cost` (dollars per million tokens).
/// Custom models default to all zeros, so only an id that says so is called free.
pub(crate) fn price_label(id: &str, cost: &json::JsonValue) -> String {
    let (Some(input), Some(output)) = (cost["input"].as_f64(), cost["output"].as_f64()) else {
        return String::new();
    };
    if input > 0.0 || output > 0.0 {
        return format!("{} in  {} out", price_amount(input), price_amount(output));
    }
    let free = input == 0.0 && output == 0.0 && (id.ends_with(":free") || id.ends_with("/free"));
    if free { "free".into() } else { String::new() }
}

fn price_amount(value: f64) -> String {
    let value = value.max(0.0);
    let text = if value >= 1e9 || (value > 0.0 && value < 1e-6) {
        format!("{value:.3e}")
    } else {
        let precision = if value > 0.0 && value < 0.001 { 6 } else { 3 };
        let mut text = format!("{value:.precision$}");
        while text.ends_with('0')
            && text
                .split_once('.')
                .is_some_and(|(_, fraction)| fraction.len() > 2)
        {
            text.pop();
        }
        text
    };
    format!("${text}")
}

/// The input and output halves of a `price_label`, when it has both.
fn price_parts(price: &str) -> Option<(&str, &str)> {
    price.strip_suffix(" out")?.split_once(" in  ")
}

/// `$0.05/$0.40` for a `price_label` with both halves, for narrow terminals.
fn brief_price(price: &str) -> String {
    price_parts(price).map_or_else(
        // FreePi says what a model costs in credits.
        || price.replace("Free Unlimited", "Free").replace("Free Daily Allowance", "Free daily").replace("Credit-only", "Credits").replace(" · ", " "),
        |(input, output)| format!("{input}/{output}"),
    )
}

fn align_price(price: &str, (input_w, output_w): (usize, usize)) -> String {
    match price_parts(price) {
        Some((input, output)) => format!("{input:>input_w$} in  {output:>output_w$} out"),
        None => price.to_owned(),
    }
}

/// Outcome of the `/model` modal picker.
pub enum ModelPick {
    Selected {
        index: usize,
        persist: bool,
        /// The level the picker showed, and whether the user changed it there.
        thinking: &'static str,
        thinking_changed: bool,
    },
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
        .filter(|(_, item)| {
            (active_key == ALL_TAB_KEY || item.provider_key == active_key) && (!only_scoped || item.scoped)
        })
        .filter_map(|(index, item)| Some((index, model_picker_score(query, item)?)))
        .collect();
    keep_literal(&mut rows, query, |&(index, _)| {
        let item = &items[index];
        let text = format!("{} {} {} {}", item.provider_key, item.provider_label, item.model_id, item.search_name);
        query.literal(&text.to_lowercase())
    });
    // Equal matches: each provider's default model first, so the list opens on sensible choices.
    rows.sort_by_cached_key(|&(index, score)| {
        let item = &items[index];
        let default = crate::catalog::default_model(&item.provider_key);
        // A match in the id, which every row shows, comes before one only in the name.
        (naming(query, item), !asks_for_claude_code(query, item), !in_id(query, item), score, !default.is_some_and(|id| id.eq_ignore_ascii_case(&item.model_id)))
    });
    rows
}

/// How the typed text names this model: 0 its whole id or provider/id, 1 the id after the
/// vendor prefix, 2 neither. A named model goes before look-alikes.
fn naming(query: &Query, item: &ModelPickerItem) -> u8 {
    let Query::Words(words) = query else { return 2 };
    // `/` splits words, so join them back.
    let typed = words.iter().map(|(_, word)| word.as_str()).collect::<Vec<_>>().join("/");
    if typed.eq_ignore_ascii_case(&item.model_id) || typed.eq_ignore_ascii_case(&format!("{}/{}", item.provider_key, item.model_id)) {
        0
    } else if item.model_id.rsplit_once('/').is_some_and(|(_, name)| name.eq_ignore_ascii_case(&typed)) {
        1
    } else {
        2
    }
}

/// "claude" finds the models of the user's own subscription first, not below every paid one.
fn asks_for_claude_code(query: &Query, item: &ModelPickerItem) -> bool {
    let Query::Words(words) = query else { return false };
    let name = format!("{} {}", item.provider_key, item.model_id);
    item.provider_key == crate::claude_code::PROVIDER
        && words.iter().any(|(_, word)| word.starts_with("claude"))
        && words.iter().all(|(_, word)| name.contains(word.as_str()))
}

/// Whether every typed word stands in the model's id as typed.
fn in_id(query: &Query, item: &ModelPickerItem) -> bool {
    match query {
        Query::Regex(_) => query.score(&item.model_id).is_some(),
        Query::Words(words) => words.iter().all(|(_, word)| item.model_id.contains(word.as_str())),
    }
}

/// The first `/model` tab: every connected provider in one searchable list.
const ALL_TAB_KEY: &str = "__all__";

/// What was typed in `/model`, forgiving one slip when no model matches it.
fn model_query(query: &str, items: &[ModelPickerItem]) -> Query {
    let texts = items.iter().flat_map(|item| [item.model_id.as_str(), item.search_name.as_str()]);
    parse_model_query(&crate::fuzzy::forgive(query, texts))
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
    for (index, (key, label)) in tabs.iter().enumerate().filter(|(_, (key, _))| key != ALL_TAB_KEY) {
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

/// The `/model` footer. `connect` is the "+ Connect a provider" tab, which has one thing to do.
fn model_picker_hint(cancel_key: &str, inner_width: usize, connect: bool) -> String {
    let cancel = format!("{cancel_key} cancel");
    let items: &[&str] = if connect {
        &["←→ provider", "Enter open", cancel.as_str()]
    } else {
        &["↑↓ move", "←→ provider", "Enter choose", "Ctrl+S make default", cancel.as_str()]
    };
    // Whole items go when narrow, the move keys first; Esc is last.
    let keep: &[&[usize]] = if connect { &[&[0, 1, 2], &[1, 2], &[2]] } else { &[&[0, 1, 2, 3, 4], &[0, 2, 3, 4], &[2, 3, 4], &[2, 4], &[4]] };
    keep.iter()
        .map(|keep| keep.iter().map(|&i| items[i]).collect::<Vec<_>>().join("   "))
        .find(|hint| crate::width::visible_width(hint) <= inner_width)
        .unwrap_or(cancel)
}

/// The `/model` row with the highlighted model's thinking level and the key that changes it.
fn thinking_row(levels: &[&str], current: &str, key: &str, width: usize) -> String {
    if levels.len() < 2 {
        return "Thinking: no levels for this model".to_owned();
    }
    let all = levels.iter().map(|&level| if level == current { format!("[{level}]") } else { level.to_owned() })
        .collect::<Vec<_>>().join(" ");
    let long = format!("Thinking: {all}   {key} change");
    let short = format!("Thinking: {current}   {key} change");
    [long, short].into_iter().find(|row| crate::width::visible_width(row) <= width)
        .unwrap_or_else(|| format!("{key}: {current}"))
}

/// An id without the maker's prefix that nearly every Claude model carries elsewhere.
fn short_model_id(id: &str) -> &str {
    id.strip_prefix("anthropic/").unwrap_or(id)
}

/// Whether the `/model` rows have room for the price beside ids `id_w` columns wide, and
/// whether the ids must lose their `anthropic/` prefix to make it.
fn price_room(id_room: usize, id_w: usize, short_w: usize, price_w: usize) -> Option<bool> {
    let fits = |id_w: usize| price_w > 0 && id_w + 2 + price_w <= id_room;
    if fits(id_w) { Some(false) } else { fits(short_w).then_some(true) }
}

/// `label` padded to `width` columns, so what follows lines up.
pub(crate) fn column(label: &str, width: usize) -> String {
    format!("{label}{}", " ".repeat(width.saturating_sub(label.width())))
}

/// `(3/40)`, only when the list does not fit on screen.
pub(crate) fn position(cursor: usize, total: usize, visible: usize) -> String {
    if total <= visible { String::new() } else { format!("({}/{total})", cursor + 1) }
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
    title: &str,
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
    // With one provider its own tab already lists everything.
    if tabs.len() > 1 {
        tabs.insert(0, (ALL_TAB_KEY.to_owned(), "All".to_owned()));
    }
    const ADD_TAB_KEY: &str = "__add_provider__";
    tabs.push((ADD_TAB_KEY.to_owned(), "+ Connect a provider".to_owned()));

    let mut active_tab: usize = 0;
    if let Some((best_tab, model_query)) = initial_model_tab(items, &tabs, only_scoped, &query) {
        active_tab = best_tab;
        query = model_query;
    }
    let mut filter = model_query(&query, items);
    let mut highlight_current = true;
    let mut cursor: usize = 0;
    let mut thinking: Vec<&'static str> = items.iter().map(|item| item.thinking).collect();

    loop {
        let is_add_tab = tabs
            .get(active_tab)
            .is_some_and(|(k, _)| k == ADD_TAB_KEY);
        let active_key = tabs
            .get(active_tab)
            .map(|(k, _)| k.as_str())
            .unwrap_or("");

        // A search that no favourite matches looks through every model by itself.
        let widened = only_scoped
            && !query.is_empty()
            && model_picker_rows(items, ALL_TAB_KEY, true, &filter).is_empty();
        let favourites_only = only_scoped && !widened;
        let mut rows: Vec<(usize, i64)> = if is_add_tab {
            Vec::new()
        } else {
            model_picker_rows(items, active_key, favourites_only, &filter)
        };
        // Several providers can sell the same id: the one in use comes first.
        if let Some(provider) = current.and_then(|i| items.get(i)).map(|item| &item.provider_key) {
            rows.sort_by_key(|&(i, _)| {
                let rank = naming(&filter, &items[i]);
                (rank, !(rank < 2 && &items[i].provider_key == provider))
            });
        }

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

        let layout = Layout::of(&term);
        let inner_w = layout.width;
        let head = 2 + usize::from(has_scope);
        // On a very short terminal the models matter more than the blank row and the tabs.
        let spaced = layout.rows > head + 1;
        // The thinking row and the blank one above it, once a few models fit as well.
        let thinking_h = if layout.rows >= head + 7 { 2 } else { 0 };
        let list_h = layout.rows.saturating_sub(head + usize::from(spaced) + thinking_h).max(1);
        let start = cursor
            .saturating_sub(list_h / 2)
            .min(rows.len().saturating_sub(list_h));
        let mut modal = Modal {
            title: title.into(),
            counter: position(cursor, rows.len(), list_h),
            min_rows: layout.rows,
            ..Modal::default()
        };

        // Provider tab bar (horizontally scrolls to keep active_tab visible)
        let mut tab_bar = String::new();
        let mut tab_vis = 0usize;
        let hint = model_picker_hint(&term.key_label(Key::Cancel, "Esc"), inner_w, is_add_tab);
        let keys = if hint.contains("←→") { "" } else { "←→ provider" };
        let bar_w = inner_w.saturating_sub(if keys.is_empty() { 0 } else { keys.width() + 2 });
        // Start from a tab index that ensures active_tab fits inside inner_w.
        let tab_start = provider_tab_start(&tabs, active_tab, bar_w);
        if tab_start > 0 {
            tab_bar.push_str(&crate::canvas::dim("‹ "));
            tab_vis += 2;
        }
        let mut truncated_right = false;
        for (idx, (_, lbl)) in tabs.iter().enumerate().skip(tab_start) {
            let chip = if idx == active_tab {
                active_provider_chip(lbl, bar_w)
            } else {
                format!(" {lbl} ")
            };
            let cw = crate::width::visible_width(&chip);
            let reserve = if idx + 1 < tabs.len() { 2 } else { 0 };
            if tab_vis + cw + reserve > bar_w {
                truncated_right = true;
                break;
            }
            if idx == active_tab {
                tab_bar.push_str(&crate::canvas::bold_accent(&chip));
            } else {
                tab_bar.push_str(&crate::canvas::muted(&chip));
            }
            tab_vis += cw;
            if tab_vis + 1 <= bar_w {
                tab_bar.push(' ');
                tab_vis += 1;
            }
        }
        if truncated_right && tab_vis + 1 <= bar_w {
            tab_bar.push_str(&crate::canvas::dim("›"));
        }
        if !keys.is_empty() {
            let used = crate::width::visible_width(&tab_bar);
            tab_bar.push_str(&" ".repeat(inner_w.saturating_sub(used + keys.width())));
            tab_bar.push_str(&crate::canvas::dim(keys));
        }
        modal.rows.push(tab_bar);
        modal.rows.push(modal::search(&query, inner_w));
        if has_scope {
            let key = term.scope_key_label();
            modal.rows.push(crate::canvas::dim(&if widened {
                "No favourite matches. Showing all models.".to_owned()
            } else if only_scoped {
                format!("Showing: favourites ({})   {key} all models", items.iter().filter(|it| it.scoped).count())
            } else {
                format!("Showing: all models   {key} favourites")
            }));
        }
        if spaced {
            modal.rows.push(String::new());
        } else if modal.rows.len() >= layout.rows {
            modal.rows.remove(0);
        }

        let mut rows_at: Vec<(usize, usize)> = Vec::new();
        if is_add_tab {
            modal.rows.extend(modal::text(
                "Connect Anthropic, OpenAI, OpenRouter, Google, a local server or any compatible API. With your own account there are no ads and nothing goes through FreePi.",
                inner_w,
                crate::canvas::muted,
            ));
            modal.rows.push(String::new());
            rows_at.push((layout.body_top() + modal.rows.len(), 0));
            modal.rows.push(modal::choice("Connect a provider", true, inner_w));
        } else if rows.is_empty() {
            let elsewhere = model_picker_rows(items, ALL_TAB_KEY, favourites_only, &filter).len();
            let hint = if elsewhere > 0 {
                format!("No match in this tab. ←→ to switch: {elsewhere} in other providers.")
            } else {
                "No models match. Ctrl+U clears the search.\n← connects a provider; /provider adds a model ID.".to_owned()
            };
            modal.rows.extend(modal::text(&hint, inner_w, crate::canvas::muted));
        } else {
            // The id tells rows apart, so it gets the room; on the All tab the provider
            // follows it, and the name is shown when there is space left.
            let on_all = active_key == ALL_TAB_KEY;
            let shown = || rows.iter().skip(start).take(list_h).map(|&(i, _)| &items[i]);
            // The model in use is marked, as in every list (rule 11).
            let mark_w = if current.is_some() { 2 } else { 0 };
            let room = inner_w.saturating_sub(2 + mark_w);
            let width_of = |text: &str| crate::width::visible_width(text);
            let mut provider_w = if on_all && room >= 40 {
                shown().map(|item| width_of(&item.provider_label)).max().unwrap_or(0).min(20)
            } else {
                0
            };
            // A FreePi row always says what it costs: the provider column goes before that does.
            let cost_w = shown().filter(|item| item.provider_key == "free-pi").map(|item| width_of(&brief_price(&item.price))).max().unwrap_or(0);
            if cost_w > 0 && provider_w > 0 && room < provider_w + 2 + 16 + 2 + cost_w {
                provider_w = 0;
            }
            // Amounts are right-aligned, so `in` and `out` stand in one column each.
            let amounts = shown().fold((0, 0), |(a, b), item| {
                price_parts(&item.price).map_or((a, b), |(i, o)| (a.max(width_of(i)), b.max(width_of(o))))
            });
            let id_room = room - if provider_w > 0 { provider_w + 2 } else { 0 };
            let widest = |id: fn(&str) -> &str| {
                shown().map(|item| width_of(id(&item.display_id))).max().unwrap_or(0).min(id_room)
            };
            // Asked of the whole list: a search that finds unpriced models keeps the column.
            let priced = items.iter().any(|item| !item.price.is_empty());
            // FreePi rows are never "no price": one with no tier given leaves the cell empty.
            let unpriced = |item: &ModelPickerItem| if item.provider_key == "free-pi" { String::new() } else { "no price".to_owned() };
            let full = |item: &ModelPickerItem| match item.price.as_str() {
                "" => unpriced(item),
                price => align_price(price, amounts),
            };
            let brief = |item: &ModelPickerItem| match item.price.as_str() {
                "" => unpriced(item),
                price => brief_price(price),
            };
            let widest_price = |label: &dyn Fn(&ModelPickerItem) -> String| {
                if priced { shown().map(|item| width_of(&label(item))).max().unwrap_or(0) } else { 0 }
            };
            let mut price_w = widest_price(&full);
            let mut is_brief = false;
            // The name goes before the price does, then the `anthropic/` prefix, then the long
            // form of the price; after that the id is cut.
            let mut cut_id = None;
            let short = match price_room(id_room, widest(|id| id), widest(short_model_id), price_w) {
                Some(short) => short,
                None => {
                    price_w = widest_price(&brief);
                    is_brief = true;
                    match price_room(id_room, widest(|id| id), widest(short_model_id), price_w) {
                        Some(short) => short,
                        None => {
                            let left = id_room.saturating_sub(price_w + 2);
                            if price_w > 0 && left >= 16 {
                                cut_id = Some(left);
                            } else {
                                price_w = 0;
                            }
                            cut_id.is_some()
                        }
                    }
                }
            };
            let id_of = |item: &ModelPickerItem| if short { short_model_id(&item.display_id).to_owned() } else { item.display_id.clone() };
            let id_w = widest(if short { short_model_id } else { |id| id }).min(cut_id.unwrap_or(id_room));
            let mut name_w = id_room.saturating_sub(id_w + 2);
            if price_w > 0 {
                name_w = name_w.saturating_sub(price_w + 2);
                // Said once, above the list, not on every row, and only of prices per token.
                // The short form drops `in` and `out` from the rows, so the title says them.
                if shown().any(|item| price_parts(&item.price).is_some()) {
                    modal.title = if is_brief { "Select model · in/out per million tokens" } else { "Select model · prices per million tokens" }.into();
                }
            }
            let cell = |text: &str, width: usize| {
                let text = clipped_ellipsis(text, width);
                format!("{text}{}", " ".repeat(width.saturating_sub(width_of(&text))))
            };
            for (row, &(i, _)) in rows.iter().enumerate().skip(start).take(list_h) {
                rows_at.push((layout.body_top() + modal.rows.len(), row));
                let item = &items[i];
                let mut line = cell(&id_of(item), id_w);
                if provider_w > 0 {
                    line.push_str(&format!("  {}", cell(&item.provider_label, provider_w)));
                }
                if price_w > 0 {
                    let price = if is_brief { brief(item) } else { full(item) };
                    line.push_str(&format!("  {}", cell(&price, price_w)));
                }
                if name_w >= 24 && !item.display_name.is_empty() {
                    line.push_str(&format!("  {}", clipped_ellipsis(&item.display_name, name_w)));
                } else if name_w >= "default".len() && item.display_name.starts_with("default · ") {
                    line.push_str("  default");
                }
                let mark = match current {
                    Some(used) if used == i => "✓ ",
                    Some(_) => "  ",
                    None => "",
                };
                modal.rows.push(if row == cursor {
                    modal::choice(&format!("{mark}{line}"), true, inner_w)
                } else {
                    let (id, rest) = line.split_at(cell(&id_of(item), id_w).len());
                    format!("  {mark}{id}{}", crate::canvas::muted(rest))
                });
            }
            if thinking_h > 0 && let Some(&(i, _)) = rows.get(cursor) {
                // Always the last row, however short the list is.
                modal.rows.resize(layout.rows - 1, String::new());
                let key = term.key_label(Key::Edit(EditKey::App(EditorEvent::CycleThinking)), "Shift+Tab");
                modal.rows.push(crate::canvas::muted(&thinking_row(&items[i].thinking_levels, thinking[i], key, inner_w)));
            }
        }
        modal.hint = hint;
        modal.draw(&mut term)?;

        let key = match term.key()? {
            Key::Mouse(mouse) => match row_mouse(mouse, &rows_at, Some(cursor), is_add_tab) {
                RowClick::Activate(row) => {
                    cursor = row;
                    Key::Enter
                }
                RowClick::Select(row) => {
                    cursor = row;
                    continue;
                }
                RowClick::Wheel(step) if !rows.is_empty() => {
                    cursor = cursor.saturating_add_signed(step).min(rows.len().saturating_sub(1));
                    continue;
                }
                _ => continue,
            },
            key => key,
        };
        match key {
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
                        thinking: thinking[i],
                        thinking_changed: thinking[i] != items[i].thinking,
                    }));
                }
            }
            // Not while the row that would show the change is hidden.
            Key::Edit(EditKey::App(EditorEvent::CycleThinking)) if thinking_h > 0 => {
                if let Some(&(i, _)) = rows.get(cursor) {
                    let levels = &items[i].thinking_levels;
                    let at = levels.iter().position(|level| *level == thinking[i]);
                    if let Some(level) = levels.get(at.map_or(0, |at| (at + 1) % levels.len())) {
                        thinking[i] = level;
                    }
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
                    filter = model_query(&query, items);
                    cursor = 0;
                }
            }
            Key::Resize => continue,
            Key::Text(c) => {
                // The add tab has nothing to search, so typing searches the models.
                if is_add_tab {
                    active_tab = tabs.iter().position(|(k, _)| k == ALL_TAB_KEY).unwrap_or(0);
                }
                query.push(c);
                filter = model_query(&query, items);
                cursor = 0;
            }
            Key::Erase => {
                query.pop();
                filter = model_query(&query, items);
                cursor = 0;
            }
            Key::Clear => {
                query.clear();
                filter = model_query(&query, items);
                cursor = 0;
            }
            Key::Paste => {
                if is_add_tab {
                    active_tab = tabs.iter().position(|(k, _)| k == ALL_TAB_KEY).unwrap_or(0);
                }
                query.push_str(&clean(&term.paste()?));
                filter = model_query(&query, items);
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
        let layout = Layout::of(&term);
        let w = layout.width;
        let mut modal = Modal { hint: term.selection_hint("choose", true), ..Modal::new("Switch to FreePi Mode") };
        modal.rows.push(crate::canvas::accent(&clipped_ellipsis(model, w)));
        for (body, style) in [
            ("Some models use paid credits. Free models may show ads. Sessions may be used for training.", plain as fn(&str) -> String),
            ("Switching means you accept the FreePi Terms and Privacy Policy. Manage privacy in the dashboard.", crate::canvas::muted),
        ] {
            modal.rows.extend(modal::text(body, w, style));
        }
        for (label, path) in [("Terms", "terms"), ("Privacy", "privacy"), ("Dashboard", "dashboard")] {
            let url = format!("https://freepi.ai/{path}");
            let label = if w >= 11 + url.len() { format!("{label:<11}") } else { String::new() };
            modal.rows.push(format!(
                "{}{}",
                crate::canvas::muted(&label),
                crate::canvas::accent(&crate::freepi::ads::osc8(&url, &url, None))
            ));
        }
        // The choices are never the part that is cut.
        modal.rows.truncate(layout.rows.saturating_sub(options.len()));
        if modal.rows.len() + options.len() < layout.rows {
            modal.rows.push(String::new());
        }
        let mut rows_at = Vec::new();
        for (i, option) in options.iter().enumerate() {
            rows_at.push((layout.body_top() + modal.rows.len(), i));
            modal.rows.push(modal::choice(option, i == cursor, w));
        }
        modal.draw(&mut term)?;
        match term.key()? {
            Key::Mouse(mouse) => match row_mouse(mouse, &rows_at, Some(cursor), true) {
                RowClick::Activate(i) => return Ok(Some(i)),
                RowClick::Select(i) => cursor = i,
                RowClick::Wheel(step) => {
                    cursor = cursor.saturating_add_signed(step).min(options.len().saturating_sub(1));
                }
                RowClick::None => {}
            },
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
        "Thinking level",
        labels,
        &[],
        &mut String::new(),
        current,
        false,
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
        let labels: Vec<_> = rows.iter().map(|row| row.label.to_lowercase()).collect();
        let filter = Query::parse(&crate::fuzzy::forgive(&query, labels.iter().map(String::as_str)));
        let mut visible: Vec<_> = rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| Some((filter.score(&row.label.to_lowercase())?, i)))
            .collect();
        visible.sort_by_key(|(score, _)| *score);
        selected = selected.min(visible.len().saturating_sub(1));
        let layout = Layout::of(&term);
        let w = layout.width;
        // The search row and the description of the selected setting stay in place.
        let active = visible.get(selected).map(|(_, i)| *i);
        let description = active.map_or("No settings match. Ctrl+U clears the search.", |i| rows[i].description);
        let mut description = modal::text(description, w, crate::canvas::muted);
        description.truncate(3);
        // A third line of description takes one row from the list: it is never cut.
        let height = layout.rows.saturating_sub(1 + description.len().max(2) + 2 * layout.gap).max(1);
        let start = selected
            .saturating_sub(height / 2)
            .min(visible.len().saturating_sub(height));
        let label_col = rows.iter().map(|row| row.label.width()).max().unwrap_or(16).min(w * 3 / 5);
        let mut modal = Modal {
            title: "Settings".into(),
            counter: position(selected, visible.len(), height),
            rows: vec![modal::search(&query, w)],
                        ..Modal::default()
        };
        // Enter opens a row with its own screen, and changes any other in place.
        modal.hint = if visible.get(selected).is_some_and(|&(_, i)| matches!(rows[i].choices, SettingChoices::Submenu)) {
            term.selection_hint("open", true)
        } else {
            term.selection_hint("change", true).replacen("move   ", "move   ←→ change value   ", 1)
        };
        modal.rows.resize(1 + layout.gap, String::new());
        let mut rows_at = Vec::new();
        for (cursor, &(_, i)) in visible.iter().enumerate().skip(start).take(height) {
            rows_at.push((layout.body_top() + modal.rows.len(), cursor));
            let row = &rows[i];
            let label = clipped_ellipsis(row.label, label_col);
            let pad = " ".repeat(label_col.saturating_sub(label.width()) + 2);
            let suffix = if matches!(row.choices, SettingChoices::Submenu) { " ›" } else { "" };
            // Switches read on and off; what is stored stays as it was.
            // A permission mode shows its name beside the value that is stored.
            let named = (row.label == "Permission mode")
                .then(|| crate::permissions::PermissionMode::parse(&row.current))
                .flatten()
                .map(crate::permissions::PermissionMode::named);
            let current = match row.current.as_str() {
                "true" => "on",
                "false" => "off",
                other => named.as_deref().unwrap_or(other),
            };
            let room = w.saturating_sub(label_col + 4 + suffix.width());
            // Without room for both, the name alone is clearer than a cut value.
            let current = match current.split_once(" (") {
                Some((name, _)) if named.is_some() && current.width() > room => name,
                _ => current,
            };
            let value = clipped_ellipsis(current, room);
            modal.rows.push(if cursor == selected {
                modal::choice(&format!("{label}{pad}{value}{suffix}"), true, w)
            } else {
                format!("  {label}{pad}{}", match value.as_str() {
                    "on" => crate::canvas::success(&value),
                    "off" => crate::canvas::dim(&value),
                    _ => crate::canvas::accent(&format!("{value}{suffix}")),
                })
            });
        }
        while modal.rows.len() < height + 1 + 2 * layout.gap {
            modal.rows.push(String::new());
        }
        modal.rows.extend(description);
        modal.min_rows = layout.rows;
        {
            // Every change is saved as it is made.
            let _esc = modal::esc_says("close");
            modal.draw(&mut term)?;
        }
        let key = match term.key()? {
            Key::Mouse(mouse) => match row_mouse(mouse, &rows_at, Some(selected), false) {
                RowClick::Activate(row) => {
                    selected = row;
                    Key::Enter
                }
                RowClick::Select(row) => {
                    selected = row;
                    continue;
                }
                RowClick::Wheel(step) if !visible.is_empty() => {
                    selected = selected.saturating_add_signed(step).min(visible.len().saturating_sub(1));
                    continue;
                }
                _ => continue,
            },
            key => key,
        };
        let active = visible.get(selected).map(|(_, i)| *i);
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
                            let _esc = modal::esc_says("back");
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
                query.push_str(&term.paste_line()?);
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
    select_provider_at(title, labels, initial, None)
}

/// `select_provider`, starting on `current`. Text after a tab in a label is searched
/// but not shown.
pub fn select_provider_at(
    title: &str,
    labels: &[String],
    initial: &str,
    current: Option<usize>,
) -> Result<Option<usize>, Error> {
    select_provider_or_new(title, labels, &mut initial.to_owned(), current, false)
}

/// With `new`, the last label stays when nothing else matches, and `query` returns what
/// was typed so that it can be added.
/// Which labels a search finds, the way the provider picker finds them: a misspelt word is
/// forgiven, and a name that differs by punctuation or one letter is found after the real
/// matches. Text after a tab is searched but not shown. In the labels' own order.
pub(crate) fn finds(labels: &[String], query: &str) -> Vec<usize> {
    if query.trim().is_empty() {
        return (0..labels.len()).collect();
    }
    let search: Vec<String> = labels.iter().map(|s| s.to_lowercase()).collect();
    let filter = Query::parse_filter(&crate::fuzzy::forgive(query, search.iter().map(String::as_str)));
    let mut found: Vec<usize> = search.iter().enumerate().filter(|(_, s)| filter.score(s).is_some()).map(|(i, _)| i).collect();
    // Letters scattered over a long label are not a match while a real one exists.
    keep_literal(&mut found, &filter, |i| filter.literal(&search[*i]));
    let near: Vec<usize> = (0..labels.len()).filter(|i| !found.contains(i) && crate::fuzzy::name_match(&labels[*i], query).is_some()).collect();
    found.extend(near);
    found.sort_unstable();
    found
}

pub(crate) fn select_provider_or_new(
    title: &str,
    labels: &[String],
    query: &mut String,
    current: Option<usize>,
    new: bool,
) -> Result<Option<usize>, Error> {
    Ok(select_preference(crate::terminal::Mode::Selector, title, labels, &[], query, current, new)?
        .map(|(index, _)| index))
}

/// A URL, or a host with a port. The same server gets the same name with or without `http://`.
fn is_address(text: &str) -> bool {
    text.contains("://")
        || text.rsplit_once(':').is_some_and(|(host, port)| {
            let port = port.split('/').next().unwrap_or_default();
            !host.is_empty() && !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit())
        })
}

use crate::interactive::provider_setup::is_key;

/// Whether choosing this row asks for a key next, so that a key pasted early belongs there.
fn opens_key_field(label: &str) -> bool {
    ["Use an API key", "Use an existing FreePi token", "Add a key", "Replace the key", "Google Cloud API key"]
        .iter()
        .any(|row| label.starts_with(row))
}

/// What a live list is told now and then: a new title and labels, or `None` for no change.
/// The labels keep their order and number; only their words change.
pub(crate) type Refresh<'a> = &'a mut dyn FnMut() -> Option<(String, Vec<String>)>;

/// The provider picker for a list whose labels fill in while it is open, such as emails that
/// arrive one by one. Typing filters it as in every menu; the selection stays on its entry and
/// the filter applies again to the new words. Esc with a search clears it first.
pub(crate) fn select_live(title: &str, labels: &[String], refresh: Refresh<'_>) -> Result<Option<usize>, Error> {
    Ok(select_preference_live(crate::terminal::Mode::Selector, title, labels, &[], &mut String::new(), None, false, Some(refresh))?
        .map(|(index, _)| index))
}

fn select_preference(
    mode: crate::terminal::Mode,
    title: &str,
    labels: &[String],
    scoped: &[bool],
    query: &mut String,
    current: Option<usize>,
    new: bool,
) -> Result<Option<(usize, bool)>, Error> {
    select_preference_live(mode, title, labels, scoped, query, current, new, None)
}

#[allow(clippy::too_many_arguments)]
fn select_preference_live(
    mode: crate::terminal::Mode,
    title: &str,
    labels: &[String],
    scoped: &[bool],
    query: &mut String,
    current: Option<usize>,
    new: bool,
    mut refresh: Option<Refresh<'_>>,
) -> Result<Option<(usize, bool)>, Error> {
    let thinking = mode == crate::terminal::Mode::ThinkingSelector;
    let mut term = Terminal::open(mode)?;
    let mut title = title.to_owned();
    let mut labels: Vec<String> = labels.to_vec();
    let mut search: Vec<_> = labels.iter().map(|s| s.to_lowercase()).collect();
    let has_scope = scoped.iter().any(|&included| included);
    let mut only_scoped = has_scope;
    let mut highlight_current = true;
    let mut cursor = 0;
    let mut retain_selection = None;
    // What to say after a key was pasted here, where nothing takes one.
    let mut key_note = String::new();
    loop {
        // Not for `new`: there a miss is an address to add, taken as typed.
        let meant = if new { query.to_owned() } else { crate::fuzzy::forgive(query, search.iter().map(String::as_str)) };
        let filter = Query::parse_filter(&meant);
        let typed = query.trim();
        let mut rows: Vec<_> = search
            .iter()
            .enumerate()
            .filter(|(i, _)| !only_scoped || scoped[*i])
            .filter_map(|(i, s)| Some((i, filter.score(s)?)))
            .collect();
        keep_literal(&mut rows, &filter, |(i, _)| filter.literal(&search[*i]));
        if new && !rows.iter().any(|(i, _)| filter.literal(&search[*i])) {
            // A misspelt name may still match, but only the name itself.
            rows.retain(|(i, _)| filter.score(search[*i].split("  ").next().unwrap_or_default()).is_some());
        }
        rows.sort_by_key(|r| r.1);
        // Names that differ by punctuation, then by one letter, follow the real matches.
        let real = !rows.is_empty();
        let mut near: Vec<_> = labels
            .iter()
            .enumerate()
            .filter(|&(i, _)| !only_scoped || scoped[i])
            .filter(|&(i, _)| !(new && i + 1 == labels.len()) && !rows.iter().any(|r| r.0 == i))
            .filter_map(|(i, label)| Some((i, crate::fuzzy::name_match(label, query)?)))
            .collect();
        near.sort_by_key(|r| r.1);
        // A guess must not take away the way to add what was really meant.
        let guessed = new && !real && !near.is_empty() && near.iter().all(|r| r.1);
        rows.extend(near.into_iter().map(|(i, _)| (i, 0)));
        if guessed && !rows.iter().any(|r| r.0 + 1 == labels.len()) {
            rows.push((labels.len() - 1, 0));
        }
        // "Add a provider by address" is the last row, under every provider that matches.
        if new
            && let Some(at) = rows.iter().position(|r| r.0 + 1 == labels.len())
        {
            let add = rows.remove(at);
            rows.push(add);
        }
        // An address never names a listed provider by its letters.
        let unknown = new && (rows.is_empty() || is_address(typed)) && !typed.is_empty();
        if unknown {
            rows = vec![(labels.len() - 1, 0)];
        }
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
        let layout = Layout::of(&term);
        let w = layout.width;
        // Titles may span lines (e.g. /llama access notes): the rest are notes above the list.
        let mut title_lines = title.lines();
        let mut modal = Modal {
            title: title_lines.next().unwrap_or("Choose").trim_end_matches(':').to_owned(),
            hint: term.selection_hint("choose", true),
            ..Modal::default()
        };
        // Notes wrap whole, and give way to the choices on a short terminal.
        let notes: Vec<_> = title_lines.flat_map(|line| modal::text(line, w, crate::canvas::muted)).collect();
        if notes.len() + layout.gap + labels.len().min(3) <= layout.rows {
            modal.rows.extend(notes);
        }
        // A handful of choices needs no search box, but typing still filters them.
        if labels.len() > 8 || !query.is_empty() {
            let hint = if new { "type a name or paste an address" } else { "type to filter" };
            // A key must not stay readable on the screen.
            let shown = if new && is_key(typed) { "•".repeat(typed.chars().count()) } else { query.to_owned() };
            modal.rows.push(modal::search_with(&shown, hint, w));
        }
        if !key_note.is_empty() {
            modal.rows.extend(modal::text(&key_note, w, crate::canvas::warning));
        }
        if has_scope {
            modal.rows.push(crate::canvas::muted(&format!(
                "Showing: {}   {} switch",
                if only_scoped { "favourites" } else { "all" },
                term.scope_key_label()
            )));
        }
        if !modal.rows.is_empty() {
            modal.rows.resize(modal.rows.len() + layout.gap, String::new());
        }
        // A miss says so, unless what was typed is an address, a key or a command.
        if unknown && !typed.contains(['.', ':', '/']) && !typed.starts_with("sk-") && typed.len() < 24 {
            let miss = format!("No provider matches \"{typed}\". Check the spelling, or add it by address.");
            modal.rows.extend(modal::text(&miss, w, crate::canvas::muted));
        }
        let height = layout.rows.saturating_sub(modal.rows.len()).max(1);
        // The hint stays at the bottom, as under /model and /settings, however short the list.
        modal.min_rows = layout.rows;
        modal.counter = position(cursor, rows.len(), height);
        let start = cursor.saturating_sub(height - 1);
        let mut rows_at = Vec::new();
        for (row, &(i, _)) in rows.iter().enumerate().skip(start).take(height) {
            rows_at.push((layout.body_top() + modal.rows.len(), row));
            let label = labels[i].split('\t').next().unwrap_or_default();
            let add = unknown.then(|| {
                if typed.contains(['.', ':', '/']) && !is_key(typed) {
                    format!("+ Add {typed}")
                } else {
                    "+ Add a provider by address".to_owned()
                }
            });
            modal.rows.push(modal::choice(add.as_deref().unwrap_or(label), row == cursor, w));
        }
        if rows.is_empty() {
            let empty = if thinking { "No matching levels" } else { "No matching options" };
            modal.rows.push(crate::canvas::muted(&format!("{empty}. Ctrl+U clears the search.")));
        }
        modal.draw(&mut term)?;
        let key = match refresh.as_mut() {
            None => term.key()?,
            Some(refresh) => match term.wait_key(std::time::Duration::from_millis(100))? {
                Some(key) => key,
                None => {
                    if let Some((now_title, now)) = refresh().filter(|(_, now)| now.len() == labels.len()) {
                        title = now_title;
                        search = now.iter().map(|s| s.to_lowercase()).collect();
                        labels = now;
                        retain_selection = rows.get(cursor).map(|r| r.0);
                    }
                    continue;
                }
            },
        };
        if !matches!(key, Key::Resize) {
            key_note.clear();
        }
        let key = match key {
            Key::Mouse(mouse) => match row_mouse(mouse, &rows_at, Some(cursor), true) {
                RowClick::Activate(row) => {
                    cursor = row;
                    Key::Enter
                }
                RowClick::Select(row) => {
                    cursor = row;
                    continue;
                }
                RowClick::Wheel(step) if !rows.is_empty() => {
                    cursor = cursor.saturating_add_signed(step).min(rows.len().saturating_sub(1));
                    continue;
                }
                _ => continue,
            },
            key => key,
        };
        match key {
            Key::Scope if has_scope => {
                only_scoped = !only_scoped;
                highlight_current = true;
            }
            // A live list clears its search first; Esc again goes back.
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
                    erase_word(query);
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
            Key::Paste => {
                if thinking {
                    retain_selection = rows.get(cursor).map(|r| r.0);
                }
                let pasted = term.paste_line()?;
                let key_row = labels.iter().position(|label| opens_key_field(label)).filter(|_| !new && is_key(&pasted));
                if new && is_key(pasted.trim()) {
                    // No provider is chosen yet, so there is no field to put it in.
                    key_note = "That looks like a key. Choose its provider, then paste it there.".to_owned();
                    query.clear();
                    cursor = 0;
                } else if let Some(row) = key_row {
                    let label = labels[row].split('\t').next().unwrap_or_default();
                    key_note = format!("That looks like a key. Press Enter for \"{label}\", then paste it there.");
                    query.clear();
                    retain_selection = key_row;
                } else if !new && pasted.trim().starts_with("sk-") {
                    key_note = "That looks like a key. Typo did not search for it.".to_owned();
                } else {
                    query.push_str(&pasted);
                    cursor = 0;
                }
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
    let head: [HeadRow; 2] = [
        (crate::canvas::bold_accent, "Rename session".into()),
        (crate::canvas::muted, clean(context)),
    ];
    let (enter, esc) = (term.key_label(Key::Enter, "Enter"), term.key_label(Key::Cancel, "Esc"));
    let hint = format!("{enter} save   {esc} cancel");
    // An empty name is an answer: it removes the name.
    line_input(term, &head, "› ", &hint, name, true)
}

/// A one-line text input in the shared modal. The first `head` row is its title, the
/// others are notes above the field. Returns the trimmed value, or `None` on Esc. `allow_empty` lets Enter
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
        let w = Layout::of(term).width;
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
        let mut modal = Modal::new(head.first().map_or("", |(_, text)| text.trim()));
        for (style, text) in head.iter().skip(1) {
            modal.rows.extend(modal::text(text.trim(), w, *style));
        }
        if !modal.rows.is_empty() {
            modal.rows.push(String::new());
        }
        modal.rows.push(input);
        modal.hint = crate::session_list::clean(&crate::interactive::strip_ansi_and_controls(hint, false)).trim().to_owned();
        modal.draw(term)?;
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
            // Ctrl+D, or the Delete key.
            Key::Delete | Key::Edit(EditKey::DeleteForward) => {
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
        return Err("This session is open. Type /new, then delete it.".into());
    }
    // Asked again after the confirmation: the other run may have started while it was open.
    let in_use = || match crate::session::busy_elsewhere(path) {
        true => Err(Error::from("Another Typo is working in this session. Wait or close it.")),
        false => Ok(()),
    };
    in_use()?;
    loop {
        let layout = Layout::of(term);
        let mut rows = modal::text(target, layout.width, crate::canvas::accent);
        // What is lost is read in full, in the same plain text as every confirmation.
        let lost = modal::text("The conversation moves to the trash, or is deleted if there is none.", layout.width, plain);
        rows.truncate(layout.rows.saturating_sub(lost.len()).max(1));
        rows.extend(lost);
        Modal {
            rows,
            hint: term.selection_hint("delete", false),
            tone: Tone::Caution,
            ..Modal::new("Delete session?")
        }
        .draw(term)?;
        match term.key()? {
            Key::Cancel | Key::Interrupt | Key::Eof => return Ok(None),
            Key::Enter => break,
            _ => {}
        }
    }
    if identity(path)? != original {
        return Err("Session file changed during confirmation".into());
    }
    in_use()?;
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
/// message count and age. Below 56 columns only the age, where the title needs the room.
fn row_meta(item: &crate::session_list::Item, all: bool, now_ms: u64, width: usize) -> String {
    let narrow = width < 56;
    let mut parts = Vec::new();
    // 70 keeps the folder in an 80-column terminal, shortened.
    if all && width >= 70 && !item.cwd.is_empty() {
        let home = std::env::var("HOME").unwrap_or_default();
        let cwd = match item.cwd.strip_prefix(&home) {
            Some(rest) if !home.is_empty() && (rest.is_empty() || rest.starts_with('/')) => format!("~{rest}"),
            _ => item.cwd.clone(),
        };
        parts.push(clipped_middle(&cwd, if width < 76 { 18 } else { 24 }));
    }
    let n = item.message_count;
    if !narrow {
        parts.push(format!("{n} {}", if n == 1 { "msg" } else { "msgs" }));
    }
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

/// Key hints on at most `max` lines of `width`, never cut in the middle of one.
pub(crate) fn key_lines(keys: &[(String, &str)], width: usize, max: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for (key, what) in keys {
        let hint = format!("{key} {what}");
        let last = lines.last_mut().expect("one line");
        if last.is_empty() {
            *last = hint;
        } else if last.width() + 3 + hint.width() <= width {
            last.push_str(&format!("   {hint}"));
        } else if lines.len() < max {
            lines.push(hint);
        } else {
            break;
        }
    }
    // One key alone on the last line reads as a leftover: give it a neighbour.
    if let [.., above, last] = &mut lines[..]
        && !last.contains("   ")
        && let Some((head, moved)) = above.rsplit_once("   ")
        && head.contains("   ")
        && moved.width() + 3 + last.width() <= width
    {
        *last = format!("{moved}   {last}");
        *above = head.to_owned();
    }
    lines
}

/// Pi's empty-state copy for the session selector.
fn empty_message(all: bool, named: bool, searching: bool, named_key: &str) -> String {
    if searching && !named {
        let folders = if all { "" } else { " Tab shows all folders." };
        return format!("No sessions match. Ctrl+U clears the search.{folders}");
    }
    match (named, all) {
        (true, true) => format!("No named sessions found. Press {named_key} to show all."),
        (true, false) => format!(
            "No named sessions in this folder. Press {named_key} to show all, or Tab to view all."
        ),
        (false, true) => "No sessions yet. Send a message to start one.".to_owned(),
        (false, false) => "No sessions in this folder. Tab shows all.".to_owned(),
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
        let layout = Layout::of(&term);
        let mut keys = vec![
            ("Tab".to_owned(), "folders"),
            (term.key_label(Key::Sort, "Ctrl+S").to_owned(), "change order"),
            (term.key_label(Key::DeleteSessionIfQueryEmpty, "Ctrl+D").to_owned(), "delete"),
            (term.key_label(Key::Named, "Ctrl+N").to_owned(), "only named"),
            (term.key_label(Key::Path, "Ctrl+P").to_owned(), "path"),
        ];
        if active.is_some() {
            keys.insert(2, (term.key_label(Key::Rename, "Ctrl+R").to_owned(), "rename"));
        }
        // Whole keys only: a second line when there is room, then the least used ones go.
        let keys = key_lines(&keys, layout.width, 1 + layout.gap);
        let hint_rows = 1 + keys.len();
        let count = layout.rows.saturating_sub(2 + layout.gap + hint_rows).max(1);
        let offset = selected.saturating_sub(count - 1);
        let order = ["forks nested", "newest first", "best match"][filter.sort];
        let w = layout.width;
        let current = active
            .as_deref()
            .and_then(|a| a.session.as_ref())
            .map(|s| s.path.clone());
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let mut modal = Modal {
            title: "Resume a session".into(),
            counter: position(selected, list.len(), count),
            rows: vec![resume_header(all, order, filter.named, w), modal::search(&filter.query, w)],
            hint: term.selection_hint("open", true),
            ..Modal::default()
        };
        modal.rows.resize(2 + layout.gap, String::new());
        let marked = list.iter().any(|&(i, _)| current.as_deref() == Some(items[i].path.as_path()));
        let mut rows_at = Vec::new();
        for (n, &(i, depth)) in list.iter().enumerate().skip(offset).take(count) {
            rows_at.push((layout.body_top() + modal.rows.len(), n));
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
            let is_current = current.as_deref() == Some(item.path.as_path());
            let mark = match (marked, is_current) {
                (true, true) => "✓ ",
                (true, false) => "  ",
                (false, _) => "",
            };
            let age = if filter.paths {
                String::new()
            } else {
                let meta = row_meta(item, all, now_ms, w);
                if meta.is_empty() { meta } else { format!("  {meta}") }
            };
            let age_w = age.width();
            let max_title = w.saturating_sub(3 + mark.width() + indent.len() + age_w).max(8);
            let display_title = if filter.paths {
                clipped_middle(&title, max_title)
            } else {
                clipped_ellipsis(&title, max_title)
            };
            let prefix = format!("{} {mark}{indent}{display_title}", if n == selected { "→" } else { " " });
            let styled = if n == selected {
                let plain_sel = if age.is_empty() {
                    prefix
                } else {
                    let pad = " ".repeat(w.saturating_sub(prefix.width() + age_w).max(1));
                    clipped(&format!("{prefix}{pad}{}", age.trim_start()), w)
                };
                // Pi keeps the title's colour on the selected row (accent for the
                // current session, warning for a named one), in bold on the selection bg.
                let color = if is_current {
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
                let colored = if is_current {
                    format!("  {mark}{indent}{}", crate::canvas::accent(&display_title))
                } else if !item.name.is_empty() && !filter.paths {
                    format!("  {mark}{indent}{}", crate::canvas::warning(&display_title))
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
            modal.rows.push(styled);
        }
        if list.is_empty() {
            let named_key = term.key_label(Key::Named, "Ctrl+N");
            let empty = empty_message(all, filter.named, !filter.query.is_empty(), named_key);
            modal.rows.extend(modal::text(&empty, w, crate::canvas::muted));
        }
        while modal.rows.len() < layout.rows.saturating_sub(hint_rows) {
            modal.rows.push(String::new());
        }
        modal.rows.push(crate::canvas::warning(&clipped_ellipsis(&status, w)));
        modal.rows.extend(keys.iter().map(|line| crate::canvas::muted(line)));
        modal.draw(&mut term)?;
        let key = match term.key()? {
            Key::Mouse(mouse) => match row_mouse(mouse, &rows_at, Some(selected), false) {
                RowClick::Activate(row) => {
                    selected = row;
                    Key::Enter
                }
                RowClick::Select(row) => {
                    selected = row;
                    continue;
                }
                RowClick::Wheel(step) if !list.is_empty() => {
                    selected = selected.saturating_add_signed(step).min(list.len().saturating_sub(1));
                    continue;
                }
                _ => continue,
            },
            key => key,
        };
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
                    && name != items[i].name.trim()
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
                        Ok(()) => {
                            let renamed = path.clone();
                            items = scan(args, all)?;
                            // The new name can rank elsewhere; Enter must still open this one.
                            selected = renamed_selection(&items, &mut filter, &renamed)
                                .unwrap_or(selected);
                        }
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
            Key::Paste => {
                filter.query.push_str(&term.paste_line()?);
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
    fn only_rows_that_ask_for_a_key_take_one_that_was_pasted_early() {
        assert!(super::opens_key_field("Use an API key"));
        for row in ["Mistral · saved key", "Save the key anyway", "Ollama  needs no key", "Sign in with an account"] {
            assert!(!super::opens_key_field(row), "{row}");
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
        // An 80-column terminal leaves the dialog 74.
        let at_80 = row_meta(&many, true, now, 74);
        assert!(at_80.contains('…') && !at_80.starts_with("12 msgs"), "{at_80}");
        assert!(row_meta(&many, true, now, 60).starts_with("12 msgs"));
        assert_eq!(row_meta(&one, true, now, 54), "3m ago");
    }

    #[test]
    fn resume_empty_states_use_pi_copy() {
        assert_eq!(empty_message(false, false, false, "Ctrl+N"), "No sessions in this folder. Tab shows all.");
        // empty_message(all, named, key)
        assert_eq!(empty_message(true, false, false, "Ctrl+N"), "No sessions yet. Send a message to start one.");
        assert_eq!(empty_message(true, true, false, "Ctrl+N"), "No named sessions found. Press Ctrl+N to show all.");
        assert!(empty_message(false, true, false, "Alt+N").contains("Press Alt+N to show all, or Tab"));
        assert_eq!(empty_message(true, false, true, "Ctrl+N"), "No sessions match. Ctrl+U clears the search.");
    }

    #[test]
    fn a_long_preview_has_every_row() {
        let text: String = (0..20_000).map(|n| format!("- old {n}\n")).collect();
        let rows = preview_rows(&format!("{text}+ hi"), true, 40);
        assert!(rows.len() == 20_001 && rows[20_000].contains("+ hi") && rows[10_000].contains("old 10000"));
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
            price: String::new(),
            scoped: true,
            thinking: "off",
            thinking_levels: vec!["off"],
        }
    }

    #[test]
    fn a_search_forgives_punctuation_and_one_letter() {
        let labels = ["DeepSeek  not available\tdeepseek".to_owned(), "OpenRouter  $24.10\topenrouter".to_owned(), "Claude  9%\tclaude-code".to_owned()];
        assert_eq!(finds(&labels, "deep-seek"), [0]);
        assert_eq!(finds(&labels, "DeepSek"), [0]);
        assert_eq!(finds(&labels, "openrouetr"), [1]);
        assert_eq!(finds(&labels, "claude"), [2]);
        // Scattered letters do not find another provider when one has the word.
        let local = ["Relay  connected\trelay in use · test On your computer or network".to_owned(), "Acme  added, no key saved\tacme".to_owned()];
        assert_eq!(finds(&local, "Acme"), [1]);
        assert_eq!(finds(&labels, ""), [0, 1, 2]);
        // An address is not a misspelt name.
        assert!(finds(&labels, "localhost:8080").is_empty());
        assert!(finds(&labels, "groq").is_empty());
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
    fn a_whole_model_id_is_the_first_row() {
        let items = [model("boundless", "Boundless", "boundless/flash-abliterated", "a"), model("boundless", "Boundless", "deepseek/flash", "b")];
        assert_eq!(model_picker_rows(&items, ALL_TAB_KEY, false, &parse_model_query("DeepSeek/Flash"))[0].0, 1);
    }

    #[test]
    fn a_short_model_name_is_the_first_row() {
        let items = [
            model("boundless", "Boundless", "flash-abliterated", "a"),
            model("openrouter", "OpenRouter", "a/deepseek/flash", "b"),
            model("boundless", "Boundless", "flash-max", "c"),
        ];
        assert_eq!(model_picker_rows(&items, ALL_TAB_KEY, false, &parse_model_query("flash"))[0].0, 1);
    }

    #[test]
    fn asking_for_claude_shows_the_subscription_before_paid_models() {
        let items = [model("anthropic", "Anthropic", "claude-opus-5", "Opus 5"), model("claude-code", "Claude Code", "opus", "Claude Code Opus")];
        let first = |query: &str| model_picker_rows(&items, ALL_TAB_KEY, false, &parse_model_query(query))[0].0;
        assert_eq!((first("claude"), first("claude opus")), (1, 1));
        assert_eq!(first("opus-5"), 0);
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
        item.display_name = "default · Fast Chat 🔥 $2".into();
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
    fn a_confirmation_asks_its_question_in_the_title() {
        let parts = |m| {
            let (title, body, verb) = confirm_parts(m);
            (title, body.to_owned(), verb)
        };
        let expect = |t: &str, b: &str, v: &str| (t.to_owned(), b.to_owned(), v.to_owned());
        assert_eq!(parts("Remove Ollama? Typo forgets its key."), expect("Remove Ollama?", "Typo forgets its key.", "remove"));
        assert_eq!(parts("Sign out of FreePi? You can sign in again."), expect("Sign out of FreePi?", "You can sign in again.", "sign out"));
        assert_eq!(parts("Store a key in auth.json. No request is made. Continue?"), expect("Store a key in auth.json?", "No request is made.", "store"));
        assert_eq!(parts("Press Enter when AWS is ready"), expect("Continue?", "Press Enter when AWS is ready", "continue"));
    }

    #[test]
    fn a_model_whose_id_matches_comes_before_one_whose_name_does() {
        let items = [model("google", "Google", "gemini-3-pro-image", "Nano Banana Pro"), model("openai", "OpenAI", "gpt-5-nano", "GPT-5 nano")];
        let query = model_query("nano", &items);
        assert_eq!(model_picker_rows(&items, ALL_TAB_KEY, false, &query)[0].0, 1);
    }

    #[test]
    fn prices_are_per_million_and_unknown_is_blank() {
        let price = |id, input: f64, output: f64| price_label(id, &json::object! {input: input, output: output});
        assert_eq!(price("a", 0.6, 2.5), "$0.60 in  $2.50 out");
        assert_eq!(price("a", 0.075, 15.0), "$0.075 in  $15.00 out");
        assert_eq!(price("a:free", 0.0, 0.0), "free");
        assert_eq!(price("local-model", 0.0, 0.0), "");
        assert_eq!(price_label("a", &json::JsonValue::Null), "");
        assert_eq!(brief_price(&price("a", 0.05, 0.4)), "$0.05/$0.40");
        assert_eq!(brief_price("free"), "free");
        // FreePi's costs are credits, and still fit a 60 column row.
        assert_eq!(brief_price("Free Unlimited"), "Free");
        assert_eq!(brief_price("Free Daily Allowance · ~2x"), "Free daily ~2x");
        assert_eq!(brief_price("Credit-only · ~3x"), "Credits ~3x");
        // Both columns line up whatever the amounts.
        assert_eq!(align_price(&price("a", 5.0, 25.0), (6, 6)), " $5.00 in  $25.00 out");
        assert_eq!(align_price("free", (6, 6)), "free");
    }

    #[test]
    fn model_prices_keep_tiny_and_huge_costs_distinguishable() {
        let price = |value: f64| price_label("provider/model", &json::object! {input:value, output:value});
        assert_eq!(price(0.0004), "$0.0004 in  $0.0004 out");
        assert_eq!(price(1e100), "$1.000e100 in  $1.000e100 out");
    }

    #[test]
    fn the_model_footer_has_one_wording_at_every_width() {
        for width in [52, 92, 200] {
            let hint = model_picker_hint("Esc", width, false);
            assert!(hint.ends_with("Enter choose   Ctrl+S make default   Esc cancel"), "{hint}");
            assert_eq!(model_picker_hint("Esc", width, true), "←→ provider   Enter open   Esc cancel");
        }
    }

    #[test]
    fn the_model_picker_says_which_thinking_level_applies_at_every_width() {
        let levels = ["low", "medium", "high"];
        assert_eq!(thinking_row(&levels, "high", "Shift+Tab", 88), "Thinking: low medium [high]   Shift+Tab change");
        assert_eq!(thinking_row(&levels, "high", "Shift+Tab", 36), "Thinking: high   Shift+Tab change");
        assert_eq!(thinking_row(&levels, "high", "Shift+Tab", 20), "Shift+Tab: high");
        assert_eq!(thinking_row(&["off"], "off", "Shift+Tab", 88), "Thinking: no levels for this model");
    }

    #[test]
    fn a_narrow_model_list_drops_the_anthropic_prefix_to_keep_the_price() {
        // 60 columns leave 50 for the id and a 20 column price.
        assert_eq!(price_room(50, 26, 16, 20), Some(false));
        assert_eq!(price_room(50, 34, 24, 20), Some(true));
        assert_eq!(price_room(50, 40, 40, 20), None);
        assert_eq!(price_room(50, 10, 10, 0), None);
        assert_eq!(short_model_id("anthropic/claude-sonnet-4.5"), "claude-sonnet-4.5");
        assert_eq!(short_model_id("openai/gpt-5"), "openai/gpt-5");
    }

    #[test]
    fn a_list_that_fits_is_not_counted() {
        assert_eq!(position(0, 3, 10), "");
        assert_eq!(position(2, 40, 10), "(3/40)");
    }

    #[test]
    fn a_narrow_model_picker_footer_fits_and_shows_cancel() {
        let hint = model_picker_hint("Esc", 16, false);
        assert!(crate::width::visible_width(&hint) <= 16);
        assert!(hint.contains("Esc"));
    }

    #[test]
    fn a_session_search_never_matches_scattered_letters_in_the_conversation() {
        let query = Query::parse("pyn");
        let talk = "say hi. happy now.";
        assert!(query.session_score(talk, "").is_none());
        assert!(query.session_score("about pyn", "").is_some());
        // Only the session's own name still matches with letters skipped.
        assert!(query.session_score(talk, "python notes").is_some());
    }

    #[test]
    fn rename_keeps_the_same_session_selected_when_its_old_name_was_the_filter() {
        let named = |path: &str, name: &str| Item {
            path: path.into(),
            name: name.into(),
            search: name.into(),
            ..item("/work", 2, 1)
        };
        let items = [named("other", "autumn two"), named("chosen", "winter")];
        let mut filter = Filter {
            query: "autumn".into(),
            named: true,
            ..Filter::default()
        };
        let selected = renamed_selection(&items, &mut filter, Path::new("chosen"));
        assert_eq!(selected.map(|i| rows(&items, &filter)[i].0), Some(1));
        assert!(filter.named);
        filter.query = "win".into();
        assert_eq!(
            renamed_selection(&items, &mut filter, Path::new("chosen")),
            Some(0)
        );
        assert_eq!(filter.query, "win");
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
    fn a_long_parent_folder_keeps_its_end() {
        assert_eq!(fit_parent("Trust the parent folder (/home/ada/work/clients)", 40), "Trust the parent folder (…/work/clients)");
        assert_eq!(fit_parent("Never trust this folder", 10), "Never trust this folder");
    }

    #[test]
    fn tail_ellipsis_keeps_the_end() {
        assert_eq!(tail_ellipsis("/a/b", 10), "/a/b");
        assert_eq!(tail_ellipsis("/private/var/folders/proj", 10), "…ders/proj");
        assert_eq!(tail_ellipsis("/private/var/folders/proj", 10).width(), 10);
    }

    #[test]
    fn resume_keys_wrap_whole_before_they_drop() {
        let keys = [("Tab".to_owned(), "folders"), ("Ctrl+S".to_owned(), "sort"), ("Ctrl+P".to_owned(), "path")];
        assert_eq!(key_lines(&keys, 40, 1), ["Tab folders   Ctrl+S sort   Ctrl+P path"]);
        assert_eq!(key_lines(&keys, 30, 2), ["Tab folders   Ctrl+S sort", "Ctrl+P path"]);
        assert_eq!(key_lines(&keys, 30, 1), ["Tab folders   Ctrl+S sort"]);
        let mut four = keys.to_vec();
        four.push(("Ctrl+N".to_owned(), "only named"));
        assert_eq!(key_lines(&four, 45, 2), ["Tab folders   Ctrl+S sort", "Ctrl+P path   Ctrl+N only named"]);
        for width in [42, 92] {
            assert!(resume_header(false, "Threaded", false, width.max(52)).contains("Threaded"));
        }
    }

    #[test]
    fn approval_hint_keeps_the_deny_key_when_narrow() {
        let hint = |w| approval_hint("↑", "↓", "Enter", "Esc", None, w);
        assert_eq!(hint(99), "↑↓ move   Enter choose   Esc deny");
        assert_eq!(hint(39), "↑↓ move   Enter choose   Esc deny");
        assert_eq!(hint(29), "Enter choose   Esc deny");
        assert_eq!(hint(10), "Esc deny");
        assert_eq!(approval_hint("↑", "↓", "Enter", "Esc", Some("Ctrl+C"), 99), "↑↓ move   Enter choose   Ctrl+C stop the reply   Esc deny");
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
        assert_eq!(lines, ["! .pi/settings.json is not valid JSON; it is not loaded"]);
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
        // Skills shared from a folder above are why an empty folder asks, so they are named.
        let shared = dir.join(".agents/skills");
        std::fs::create_dir_all(shared.join("deploy")).unwrap();
        std::fs::create_dir_all(dir.join("app")).unwrap();
        let lines = trust_summary_lines(&dir.join("app"));
        std::fs::create_dir_all(dir.join("app/.git")).unwrap();
        assert_eq!(trust_summary_lines(&dir.join("app")), ["Nothing in it that Typo would load or run."]);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(lines, [format!("· 1 skill from {}", shared.display())]);
        let sections = trust_sections(&dir.join("app"), lines);
        assert_eq!(sections[0].0, "Trusting also loads, from parent folders:");
    }
}

#[cfg(all(test, unix))]
mod approval_typing_tests {
    use super::*;
    use std::io::Write;

    /// A real selector over a real pipe: the bytes are decoded as a terminal's are.
    fn selector(typing: bool) -> (ExtensionSelector, std::io::PipeWriter) {
        let (read, write) = std::io::pipe().unwrap();
        let out = std::fs::OpenOptions::new().write(true).open("/dev/null").unwrap();
        let term = Terminal::for_suite(std::fs::File::from(std::os::fd::OwnedFd::from(read)), out, 80, 24);
        let selector = ExtensionSelector {
            term,
            request: json::object! {method:"select", cutDefault:2},
            deadline: None,
            displayed_seconds: None,
            options: ["Allow once", "Allow for this session", "Deny"].map(str::to_owned).to_vec(),
            index: 0,
            cut: false,
            hidden: false,
            scroll: 0,
            preview: None,
            page: 1,
            early: false,
            opened: std::time::Instant::now() - std::time::Duration::from_secs(5),
            settled: true,
            backdrop: 0,
            approval: true,
            guarded: true,
            typing,
            unpicked: typing,
            order: Vec::new(),
            rows_at: Vec::new(),
        };
        (selector, write)
    }

    #[test]
    fn the_delete_key_removes_the_character_after_the_cursor() {
        let _guard = alone();
        let (mut selector, mut keys) = selector(false);
        // Home, Delete twice, Enter.
        keys.write_all(b"\x1b[H\x1b[3~\x1b[3~\r").unwrap();
        let name = line_input(&mut selector.term, &[], "> ", "", "abcdef", false).unwrap();
        assert_eq!(name.as_deref(), Some("cdef"));
    }

    /// These tests share the kept keys, so they run one at a time.
    fn alone() -> std::sync::MutexGuard<'static, ()> {
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let guard = ONE.lock().unwrap_or_else(|e| e.into_inner());
        take_kept_keys();
        guard
    }

    fn press(selector: &mut ExtensionSelector, write: &mut std::io::PipeWriter, bytes: &[u8]) -> Option<String> {
        write.write_all(bytes).unwrap();
        while let Some(key) = selector.approval_key(std::time::Duration::from_millis(100)).unwrap() {
            if let Some(reply) = selector.handle_key(key).unwrap() {
                return Some(reply["value"].as_str().unwrap_or("denied").to_owned());
            }
        }
        None
    }

    #[test]
    fn a_short_window_steps_up_from_deny_to_allow_once() {
        let _alone = alone();
        for (rows, above_deny) in [(24, "Allow for this session"), (6, "Allow once")] {
            let (mut selector, _) = selector(false);
            let (read, mut write) = std::io::pipe().unwrap();
            let out = std::fs::OpenOptions::new().write(true).open("/dev/null").unwrap();
            selector.term = Terminal::for_suite(std::fs::File::from(std::os::fd::OwnedFd::from(read)), out, 80, rows);
            selector.request["title"] = "Allow Bash to run this command?".into();
            selector.request["message"] = "Ask mode is on.".into();
            selector.request["preview"] = "echo one".into();
            selector.index = 2;
            selector.render().unwrap();
            assert_eq!(press(&mut selector, &mut write, b"\x1b[A"), None);
            assert_eq!(selector.options[selector.index], above_deny, "{rows} rows");
        }
    }

    #[test]
    fn a_command_that_cannot_be_shown_cannot_be_allowed() {
        let _alone = alone();
        for (height, hidden) in [(4, true), (6, false), (7, false)] {
            let (mut dialog, mut keys) = selector(false);
            dialog.term = Terminal::for_suite(
                std::fs::File::open("/dev/null").unwrap(),
                std::fs::OpenOptions::new().write(true).open("/dev/null").unwrap(),
                80,
                height,
            );
            (dialog.request["preview"], dialog.request["previewRuns"]) = ("rm -rf build".into(), true.into());
            dialog.render().unwrap();
            assert_eq!(dialog.hidden, hidden, "{height}");
            let (read, write) = std::io::pipe().unwrap();
            dialog.term = Terminal::for_suite(
                std::fs::File::from(std::os::fd::OwnedFd::from(read)),
                std::fs::OpenOptions::new().write(true).open("/dev/null").unwrap(),
                80,
                height,
            );
            keys = write;
            // On "Allow once", then Enter.
            (dialog.index, dialog.unpicked) = (0, false);
            let answer = press(&mut dialog, &mut keys, b"\r");
            assert_eq!(answer.as_deref(), (!hidden).then_some("Allow once"), "{height}");
        }
    }

    #[test]
    fn typing_is_never_an_answer_and_is_kept() {
        let _alone = alone();
        let (mut dialog, mut keys) = selector(true);
        assert_eq!(press(&mut dialog, &mut keys, b" do that yet\r"), None);
        assert_eq!(press(&mut dialog, &mut keys, b"\r"), None);
        assert_eq!(take_kept_keys(), b" do that yet");
        // An arrow selects, then Enter chooses.
        assert_eq!(press(&mut dialog, &mut keys, b"\x1b[B"), None);
        assert_eq!(press(&mut dialog, &mut keys, b"\r").as_deref(), Some("Allow once"));

        // With no draft it behaves as before, until the user starts to type.
        let (mut dialog, mut keys) = selector(false);
        assert_eq!(press(&mut dialog, &mut keys, b"jk\r"), None);
        assert_eq!(take_kept_keys(), b"jk");
        assert!(dialog.unpicked && dialog.typing);
        let (mut dialog, mut keys) = selector(false);
        assert_eq!(press(&mut dialog, &mut keys, b"\r").as_deref(), Some("Allow once"));
    }

    #[test]
    fn a_question_over_an_empty_box_does_not_speak_of_text_coming_back() {
        let _alone = alone();
        let (mut dialog, _keys) = selector(true);
        let path = std::env::temp_dir().join(format!("typo-note-{}", crate::freepi::new_uuid()));
        dialog.term = Terminal::for_suite(
            std::fs::File::open("/dev/null").unwrap(),
            std::fs::File::create(&path).unwrap(),
            100,
            24,
        );
        DRAFT_HELD.store(false, std::sync::atomic::Ordering::SeqCst);
        dialog.render().unwrap();
        let screen = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert!(screen.contains("Enter does nothing yet.") && !screen.contains("comes back"), "{screen}");
    }

    #[test]
    fn arrows_count_as_soon_as_a_question_opens() {
        let (mut dialog, mut keys) = selector(false);
        dialog.opened = std::time::Instant::now();
        // Enter this early is no answer, but the way to "Deny" is not forgotten.
        assert_eq!(press(&mut dialog, &mut keys, b"\x1b[B\x1b[B\r"), None);
        assert!(dialog.early);
        dialog.opened -= std::time::Duration::from_secs(5);
        assert_eq!(press(&mut dialog, &mut keys, b"\r").as_deref(), Some("Deny"));
    }

    #[test]
    fn a_long_reason_without_a_preview_is_scrolled_not_dropped() {
        let (mut dialog, mut keys) = selector(false);
        dialog.request["title"] = "Hot-reload binary (exec)".into();
        dialog.request["message"] = format!("Binary: /tmp/{}evil", "d/".repeat(900)).into();
        dialog.render().unwrap();
        assert!(dialog.cut && dialog.index == 2 && dialog.page > 0, "a hidden part starts on Deny");
        for _ in 0..40 {
            assert_eq!(press(&mut dialog, &mut keys, b"\x1b[6~"), None);
        }
        assert!(dialog.scroll > 0);
    }

    #[test]
    fn a_long_title_hides_neither_what_is_asked_nor_deny() {
        let (mut dialog, _keys) = selector(false);
        dialog.request["title"] = format!("Hot-reload binary (exec): {}", "routine update\n".repeat(60)).into();
        dialog.request["message"] = "Binary: /tmp/evil".into();
        dialog.render().unwrap();
        assert!(dialog.cut && dialog.index == 2, "a hidden part starts on Deny");
        assert_eq!(dialog.rows_at.len(), 3, "every choice is drawn");
    }

    #[test]
    fn an_extensions_long_question_can_be_read_to_its_end() {
        let (mut dialog, _keys) = selector(false);
        dialog.approval = false;
        dialog.request["title"] = format!("Dangerous command:\n{}Allow?", "rm -rf /x\n".repeat(60)).into();
        dialog.request["message"] = "".into();
        dialog.render().unwrap();
        assert!(dialog.cut && dialog.page > 0, "a cut question says so and scrolls");
        assert_eq!(dialog.rows_at.len(), 3, "every choice is drawn");
        for _ in 0..80 {
            assert!(dialog.handle_key(Key::PageDown).unwrap().is_none());
        }
        assert_eq!(dialog.scroll + dialog.page, 62);
    }

    #[test]
    fn a_long_change_can_be_read_to_its_end() {
        let (mut dialog, mut keys) = selector(false);
        let lines: Vec<_> = (1..=40).map(|n| format!("line {n}")).collect();
        dialog.request["title"] = "Allow write?".into();
        dialog.request["preview"] = lines.join("\n").into();
        dialog.request["previewRuns"] = true.into();
        dialog.request["message"] = "Ask mode is on.".into();
        dialog.render().unwrap();
        assert!(dialog.cut && dialog.index == 2, "a hidden part starts on Deny");
        for _ in 0..40 {
            assert_eq!(press(&mut dialog, &mut keys, b"\x1b[6~"), None);
        }
        assert_eq!(dialog.scroll + dialog.page, 40);
        assert_eq!(dialog.index, 2);
    }
}

#[cfg(test)]
mod preview_tests {
    #[test]
    fn only_the_changed_lines_of_an_edit_are_coloured() {
        assert_eq!(super::change("- old", true), Some(false));
        assert_eq!(super::change("+ new", true), Some(true));
        assert_eq!(super::change("edit 2 of 2", true), None);
        // A written file that looks like a list is not a change.
        assert_eq!(super::change("- item", false), None);
    }
}

#[cfg(test)]
mod typed_ahead_tests {
    use super::{Key, typed_ahead};
    use std::time::Duration;

    #[test]
    fn a_key_in_flight_cannot_approve() {
        let soon = Duration::from_millis(40);
        assert!(typed_ahead(soon, Key::Enter));
        assert!(typed_ahead(soon, Key::Text('j')));
        assert!(!typed_ahead(soon, Key::Cancel));
        assert!(!typed_ahead(soon, Key::Down));
        assert!(!typed_ahead(Duration::from_millis(600), Key::Enter));
    }
}
