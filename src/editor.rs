//! Terminal prompt editing and history.
use crate::{
    Error,
    events::EditorChange,
    terminal::{EditKey, EditorEvent, Key, Terminal},
};
use regex_lite::Regex;
use std::{io::Write, sync::LazyLock};
use unicode_segmentation::UnicodeSegmentation;

fn dictionary_word(c: char) -> bool {
    use icu_properties::{
        CodePointMapData, CodePointSetData,
        props::{Ideographic, LineBreak, Script, WordBreak},
    };
    if c.is_ascii() {
        return false;
    }
    CodePointSetData::new::<Ideographic>().contains(c)
        || CodePointMapData::<Script>::new().get(c) == Script::Hiragana
        || CodePointMapData::<WordBreak>::new().get(c) == WordBreak::Katakana
        || (c.is_alphabetic()
            && CodePointMapData::<LineBreak>::new().get(c) == LineBreak::ComplexContext)
}

// Count the UTF-8 bytes traversed on one line by a word motion.
fn word_bytes(text: &str, backward: bool) -> usize {
    let line = if backward {
        text.rsplit('\n').next()
    } else {
        text.split('\n').next()
    }
    .unwrap_or("");
    if line.is_empty() {
        return usize::from(!text.is_empty());
    }
    let segmenter = icu_segmenter::WordSegmenter::new_dictionary(Default::default());
    let parts = segmenter
        .segment_str(line)
        .iter_with_word_type()
        .skip(1)
        .scan(0, |start, (end, kind)| {
            let segment = &line[*start..end];
            *start = end;
            // ICU4X can tag the final word of a dictionary run as None when
            // its cache empties at a punctuation boundary.
            let word_like = kind.is_word_like() || segment.chars().any(dictionary_word);
            Some((segment, word_like))
        });
    let mut parts: Box<dyn Iterator<Item = (&str, bool)>> = if backward {
        Box::new(parts.collect::<Vec<_>>().into_iter().rev())
    } else {
        Box::new(parts)
    };
    let mut bytes = 0;
    for (segment, word_like) in parts.by_ref() {
        if segment.chars().any(typo::ecmascript_whitespace) {
            bytes += segment.len();
            continue;
        }
        if word_like {
            let punctuation = |c: char| c.is_ascii_punctuation() && c != '_';
            bytes += if backward {
                segment.rsplit(punctuation).next().unwrap_or("").len()
            } else {
                segment.split(punctuation).next().unwrap_or("").len()
            };
        } else {
            bytes += segment.len()
                + parts
                    .take_while(|(segment, word_like)| {
                        !word_like && !segment.chars().any(typo::ecmascript_whitespace)
                    })
                    .map(|(segment, _)| segment.len())
                    .sum::<usize>();
        }
        break;
    }
    bytes
}

static MARKER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\[paste #([1-9][0-9]*)((?: (?:\+[0-9]+ lines|[0-9]+ chars))?)\]").unwrap()
});
static IMAGE_MARKER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[Image #([1-9][0-9]*)\]").unwrap());
static DROPPED_IMAGE_MARKER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[image ([1-9][0-9]*)\]").unwrap());

/// Process-local registry of dragged/dropped local image file paths shown as
/// compact `[image 1]` chips in the prompt editor (never deletes user files).
static DROPPED_IMAGES: LazyLock<std::sync::Mutex<Vec<std::path::PathBuf>>> =
    LazyLock::new(|| std::sync::Mutex::new(Vec::new()));

fn is_image_extension(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "heic" | "heif" | "tif" | "tiff"
            )
        })
}

fn unescape_dropped_path(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('\'') && trimmed.ends_with('\''))
            || (trimmed.starts_with('"') && trimmed.ends_with('"')))
    {
        return trimmed[1..trimmed.len() - 1].to_owned();
    }
    #[cfg(unix)]
    {
        let mut out = String::with_capacity(trimmed.len());
        let mut chars = trimmed.chars();
        while let Some(c) = chars.next() {
            if c == '\\'
                && let Some(next) = chars.next()
            {
                out.push(next);
            } else {
                out.push(c);
            }
        }
        out
    }
    #[cfg(not(unix))]
    {
        trimmed.to_owned()
    }
}

fn parse_dropped_image_path(raw: &str) -> Option<std::path::PathBuf> {
    if raw.contains(['\n', '\r']) {
        return None;
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = std::path::PathBuf::from(unescape_dropped_path(trimmed));
    if !is_image_extension(&candidate) {
        return None;
    }
    std::fs::metadata(&candidate)
        .ok()
        .filter(|meta| meta.is_file())
        .map(|_| candidate)
}

fn register_dropped_image_path(raw: &str) -> Option<usize> {
    let path = parse_dropped_image_path(raw)?;
    let mut guard = DROPPED_IMAGES.lock().ok()?;
    if let Some(pos) = guard.iter().position(|known| known == &path) {
        return Some(pos + 1);
    }
    guard.push(path);
    Some(guard.len())
}

fn dropped_image_path(id: usize) -> Option<std::path::PathBuf> {
    let guard = DROPPED_IMAGES.lock().ok()?;
    guard.get(id.checked_sub(1)?).cloned()
}

/// Cached 24-bit half-block thumbnails keyed by `(path, backdrop_rgb)` so
/// redrawing the prompt on every keystroke never re-decodes image files.
static DRAFT_THUMB_CACHE: LazyLock<
    std::sync::Mutex<std::collections::HashMap<(std::path::PathBuf, [u8; 3]), Vec<String>>>,
> = LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

const DRAFT_THUMB_COLS: usize = 16;
const DRAFT_THUMB_ROWS: usize = 4;

fn cached_draft_thumbnail(path: &std::path::Path, bg_rgb: [u8; 3]) -> Option<Vec<String>> {
    let key = (path.to_path_buf(), bg_rgb);
    if let Ok(cache) = DRAFT_THUMB_CACHE.lock()
        && let Some(rows) = cache.get(&key)
    {
        return Some(rows.clone());
    }
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > 14 * 1024 * 1024 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let img = crate::image_render::decode_rgba(&bytes)?;
    let rendered = crate::image_render::render_half_block(&img, DRAFT_THUMB_COLS, DRAFT_THUMB_ROWS, bg_rgb);
    if rendered.is_empty() {
        return None;
    }
    if let Ok(mut cache) = DRAFT_THUMB_CACHE.lock() {
        if cache.len() >= 16 {
            cache.clear();
        }
        cache.insert(key, rendered.clone());
    }
    Some(rendered)
}

fn draft_image_refs(draft: &str, freepi_mode: bool) -> Vec<(String, std::path::PathBuf)> {
    if !draft.contains("[image ") && (!freepi_mode || !draft.contains("[Image #")) {
        return Vec::new();
    }
    let mut found: Vec<(usize, String, std::path::PathBuf)> = Vec::new();
    if draft.contains("[image ") {
        for cap in DROPPED_IMAGE_MARKER.captures_iter(draft) {
            if let (Some(m), Ok(id)) = (cap.get(0), cap[1].parse::<usize>())
                && let Some(path) = dropped_image_path(id)
            {
                found.push((m.start(), m.as_str().to_owned(), path));
            }
        }
    }
    if freepi_mode && draft.contains("[Image #") {
        for cap in IMAGE_MARKER.captures_iter(draft) {
            if let (Some(m), Ok(id)) = (cap.get(0), cap[1].parse::<u64>())
                && let Some(path) = crate::media_file::pasted_image_path(id)
            {
                found.push((m.start(), m.as_str().to_owned(), path));
            }
        }
    }
    found.sort_by_key(|(pos, _, _)| *pos);
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (_, label, path) in found {
        if seen.insert(label.clone()) {
            out.push((label, path));
        }
    }
    out
}

/// Build compact right-aligned thumbnail card(s) pinned directly above the chat
/// input box whenever the current prompt draft references `[image N]` or `[Image #N]`.
fn render_draft_image_thumbnails(
    draft: &str,
    freepi_mode: bool,
    width: usize,
    height: usize,
) -> Vec<String> {
    if width < 32
        || height < 14
        || std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty())
        || !crate::terminal_image::get_capabilities().true_color
    {
        return Vec::new();
    }
    let refs = draft_image_refs(draft, freepi_mode);
    if refs.is_empty() {
        return Vec::new();
    }
    let bg_rgb = crate::canvas::image_backdrop_rgb();
    let max_cards = ((width.saturating_sub(4)) / (DRAFT_THUMB_COLS + 3)).clamp(1, 3);
    let start = refs.len().saturating_sub(max_cards);
    let mut cards: Vec<(usize, Vec<String>)> = Vec::new();
    for (label, path) in &refs[start..] {
        let Some(thumb) = cached_draft_thumbnail(path, bg_rgb) else {
            continue;
        };
        let inner_w = thumb
            .iter()
            .map(|r| crate::width::visible_width(r))
            .max()
            .unwrap_or(DRAFT_THUMB_COLS)
            .max(label.chars().count() + 3)
            .min(DRAFT_THUMB_COLS);
        let card_w = inner_w + 2;
        let border = crate::canvas::border_accent;
        let mut card = Vec::with_capacity(thumb.len() + 2);
        card.push(border(&format!("╭{}╮", "─".repeat(inner_w))));
        for row in &thumb {
            let vis = crate::width::visible_width(row);
            let pad_l = inner_w.saturating_sub(vis) / 2;
            let pad_r = inner_w.saturating_sub(vis + pad_l);
            card.push(format!(
                "{}{}{}{}{}",
                border("│"),
                " ".repeat(pad_l),
                row,
                " ".repeat(pad_r),
                border("│")
            ));
        }
        let clipped_label = crate::session_picker::clipped_ellipsis(label, inner_w.saturating_sub(3));
        let label_w = crate::width::visible_width(&clipped_label);
        let dashes = inner_w.saturating_sub(label_w + 3);
        card.push(format!(
            "{} {} {}",
            border("╰─"),
            crate::canvas::muted(&clipped_label),
            border(&format!("{}╯", "─".repeat(dashes)))
        ));
        cards.push((card_w, card));
    }
    if cards.is_empty() {
        return Vec::new();
    }
    let max_h = cards.iter().map(|(_, c)| c.len()).max().unwrap_or(0);
    let total_w: usize = cards.iter().map(|(w, _)| *w).sum::<usize>() + cards.len().saturating_sub(1);
    let left_pad = " ".repeat(width.saturating_sub(total_w + 1));
    let mut rows = Vec::with_capacity(max_h);
    for r in 0..max_h {
        let mut line = left_pad.clone();
        for (i, (card_w, card)) in cards.iter().enumerate() {
            if i > 0 {
                line.push(' ');
            }
            let offset = max_h - card.len();
            if r >= offset {
                line.push_str(&card[r - offset]);
            } else {
                line.push_str(&" ".repeat(*card_w));
            }
        }
        rows.push(line);
    }
    rows
}

#[derive(Default)]
pub(crate) struct Pastes(Vec<String>, bool);

impl Pastes {
    /// Move the registry out for undo. The FreePi paste rules stay.
    fn take(&mut self) -> Self {
        Self(std::mem::take(&mut self.0), self.1)
    }

    fn insert(&mut self, text: String) -> String {
        let trimmed = text.trim();
        let start = text.len() - text.trim_start().len();
        let end = text.trim_end().len();
        if let Some(id) =
            crate::media_file::pasted_image_id_for_path(std::path::Path::new(trimmed))
        {
            if self.1 {
                return format!("{}[Image #{id}]{}", &text[..start], &text[end..]);
            }
            return text;
        }
        if let Some(id) = register_dropped_image_path(trimmed) {
            return format!("{}[image {id}]{}", &text[..start], &text[end..]);
        }
        let lines = text.split('\n').count();
        let chars = text.encode_utf16().count();
        let size = if self.1 && lines >= 4 {
            format!("+{lines} lines")
        } else if self.1 && chars > 400 {
            format!("{chars} chars")
        } else if lines > 10 {
            format!("+{lines} lines")
        } else if chars > 1000 {
            format!("{chars} chars")
        } else {
            return text;
        };
        self.0.push(text);
        format!("[paste #{} {size}]", self.0.len())
    }

    fn prepare_paste(&self, text: &str, before: &str, after: &str) -> String {
        let clipboard_image =
            crate::media_file::pasted_image_id_for_path(std::path::Path::new(text.trim()))
                .is_some();
        if clipboard_image && !self.1 {
            return text.to_owned();
        }
        let dropped_image = !clipboard_image && parse_dropped_image_path(text).is_some();
        let image = dropped_image || (self.1 && clipboard_image);
        if !self.1 && !dropped_image {
            return text.to_owned();
        }
        let windows_path = text
            .trim_start()
            .as_bytes()
            .get(0..3)
            .is_some_and(|prefix| {
                prefix[0].is_ascii_alphabetic()
                    && prefix[1] == b':'
                    && matches!(prefix[2], b'\\' | b'/')
            });
        if !image && (!windows_path || text.contains(['\n', '\r'])) {
            return text.to_owned();
        }
        let left = before.chars().last();
        let right = after.chars().next();
        let mut prepared = String::with_capacity(text.len() + 2);
        if left.is_some_and(|character| !character.is_whitespace()) {
            prepared.push(' ');
        }
        prepared.push_str(text);
        if image && right.is_some_and(|character| !character.is_whitespace()) {
            prepared.push(' ');
        }
        prepared
    }

    fn content(&self, captures: &regex_lite::Captures<'_>) -> Option<&str> {
        let id = captures[1].parse::<usize>().ok()?;
        self.0.get(id.checked_sub(1)?).map(String::as_str)
    }

    fn image_path(&self, captures: &regex_lite::Captures<'_>) -> Option<std::path::PathBuf> {
        if !self.1 {
            return None;
        }
        let id = captures[1].parse::<u64>().ok()?;
        crate::media_file::pasted_image_path(id)
    }

    fn dropped_image_path(&self, captures: &regex_lite::Captures<'_>) -> Option<std::path::PathBuf> {
        let id = captures[1].parse::<usize>().ok()?;
        dropped_image_path(id)
    }

    fn marker_spans(&self, text: &str) -> Vec<std::ops::Range<usize>> {
        if (self.0.is_empty() || !text.contains("[paste #"))
            && (!self.1 || !text.contains("[Image #"))
            && !text.contains("[image ")
        {
            return Vec::new();
        }
        let mut spans = MARKER
            .captures_iter(text)
            .filter(|captures| self.content(captures).is_some())
            .filter_map(|captures| captures.get(0).map(|marker| marker.range()))
            .collect::<Vec<_>>();
        if self.1 {
            spans.extend(
                IMAGE_MARKER
                    .captures_iter(text)
                    .filter(|captures| self.image_path(captures).is_some())
                    .filter_map(|captures| captures.get(0).map(|marker| marker.range())),
            );
        }
        if text.contains("[image ") {
            spans.extend(
                DROPPED_IMAGE_MARKER
                    .captures_iter(text)
                    .filter(|captures| self.dropped_image_path(captures).is_some())
                    .filter_map(|captures| captures.get(0).map(|marker| marker.range())),
            );
        }
        spans.sort_by_key(|span| span.start);
        spans
    }

    pub fn units<'a>(&self, text: &'a str) -> Box<dyn Iterator<Item = (usize, &'a str)> + 'a> {
        let spans = self.marker_spans(text);
        if spans.is_empty() {
            return Box::new(text.grapheme_indices(true));
        }
        let mut result = Vec::new();
        let mut pos = 0;
        for span in spans {
            result.extend(
                text[pos..span.start]
                    .grapheme_indices(true)
                    .map(|(i, g)| (pos + i, g)),
            );
            result.push((span.start, &text[span.clone()]));
            pos = span.end;
        }
        result.extend(
            text[pos..]
                .grapheme_indices(true)
                .map(|(i, g)| (pos + i, g)),
        );
        Box::new(result.into_iter())
    }

    pub fn snap(&self, text: &str, pos: usize) -> usize {
        for span in self.marker_spans(text) {
            if span.start < pos && pos < span.end {
                return span.start;
            }
        }
        pos
    }

    fn expand(&self, text: &str) -> String {
        let mut expanded = MARKER
            .replace_all(text, |c: &regex_lite::Captures<'_>| {
                self.content(c).unwrap_or(&c[0]).to_owned()
            })
            .into_owned();
        if self.1 {
            let next = IMAGE_MARKER
                .replace_all(&expanded, |c: &regex_lite::Captures<'_>| {
                    let Some(path) = self.image_path(c) else {
                        return c[0].to_owned();
                    };
                    // A sent message recalled from history already names the file.
                    let path = format!(" ({})", path.display());
                    let named = c
                        .get(0)
                        .is_some_and(|chip| expanded[chip.end()..].starts_with(&path));
                    format!("{}{}", &c[0], if named { "" } else { &path })
                })
                .into_owned();
            expanded = next;
        }
        if expanded.contains("[image ") {
            let next = DROPPED_IMAGE_MARKER
                .replace_all(&expanded, |c: &regex_lite::Captures<'_>| {
                    let Some(path) = self.dropped_image_path(c) else {
                        return c[0].to_owned();
                    };
                    let path = format!(" ({})", path.display());
                    let named = c
                        .get(0)
                        .is_some_and(|chip| expanded[chip.end()..].starts_with(&path));
                    format!("{}{}", &c[0], if named { "" } else { &path })
                })
                .into_owned();
            expanded = next;
        }
        expanded
    }

    fn contains_id(text: &str, target: usize) -> bool {
        text.contains("[paste #")
            && MARKER
                .captures_iter(text)
                .any(|c| c[1].parse::<usize>().ok() == Some(target))
    }

    fn marker_id(marker: &str) -> Option<usize> {
        marker
            .strip_prefix("[paste #")
            .and_then(|rest| rest.split_once([' ', ']']))
            .and_then(|(id, _)| id.parse::<usize>().ok())
    }

    fn renumber_after_removal(text: &mut String, removed: usize) {
        if text.contains("[paste #") {
            let updated = MARKER.replace_all(text, |c: &regex_lite::Captures<'_>| {
                match c[1].parse::<usize>() {
                    Ok(id) if id > removed => {
                        format!("[paste #{}{}]", id - 1, &c[2])
                    }
                    _ => c[0].to_owned(),
                }
            });
            *text = updated.into_owned();
        }
    }

    pub(super) fn motion(&self, text: &str, back: bool, word: bool) -> usize {
        let mut plain = text;
        let spans = self.marker_spans(text);
        let nearest = if back { spans.last() } else { spans.first() };
        if let Some(marker) = nearest {
            plain = if back {
                &text[marker.end..]
            } else {
                &text[..marker.start]
            };
            if plain.is_empty()
                || (word && !plain.contains('\n') && plain.chars().all(typo::ecmascript_whitespace))
            {
                return plain.len() + marker.len();
            }
        }
        if word {
            return word_bytes(plain, back);
        }
        let mut graphemes = plain.graphemes(true);
        if back {
            graphemes.next_back()
        } else {
            graphemes.next()
        }
        .map_or(0, str::len)
    }
}

/// One kill-ring entry. It owns the contents of the paste markers it holds, so a
/// yank still works after the draft's registry was cleared or renumbered.
struct Kill {
    text: String,
    pastes: Vec<(std::ops::Range<usize>, String)>,
}

impl Kill {
    fn new(text: String, pastes: &Pastes) -> Self {
        let found = MARKER
            .captures_iter(&text)
            .filter_map(|captures| {
                let content = pastes.content(&captures)?.to_owned();
                Some((captures.get(0)?.range(), content))
            })
            .collect();
        Self { text, pastes: found }
    }

    fn append(&mut self, other: Self) {
        let offset = self.text.len();
        self.text.push_str(&other.text);
        self.pastes.extend(
            other
                .pastes
                .into_iter()
                .map(|(span, content)| (span.start + offset..span.end + offset, content)),
        );
    }

    /// The text to insert, with its markers renumbered into `pastes`.
    fn restore(&self, pastes: &mut Pastes) -> String {
        let mut restored = String::new();
        let mut copied = 0;
        for (span, content) in &self.pastes {
            let id = match pastes.0.iter().position(|known| known == content) {
                Some(index) => index + 1,
                None => {
                    pastes.0.push(content.clone());
                    pastes.0.len()
                }
            };
            // Keep the size label: everything after the id.
            let label = self.text[span.clone()]
                .trim_start_matches("[paste #")
                .trim_start_matches(|c: char| c.is_ascii_digit());
            restored.push_str(&self.text[copied..span.start]);
            restored.push_str(&format!("[paste #{id}{label}"));
            copied = span.end;
        }
        restored.push_str(&self.text[copied..]);
        restored
    }
}

#[derive(Clone, PartialEq)]
enum Action {
    Typing,
    Other,
    Kill,
    /// The text the last yank inserted.
    Yank(String),
}

#[cfg(any(not(windows), test))]
fn split_editor_command(command: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut token_started = false;
    for ch in command.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            token_started = true;
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            } else {
                current.push(ch);
            }
            continue;
        }
        if in_double {
            match ch {
                '"' => in_double = false,
                '\\' => escaped = true,
                _ => current.push(ch),
            }
            continue;
        }
        match ch {
            '\\' => {
                escaped = true;
                token_started = true;
            }
            '\'' => {
                in_single = true;
                token_started = true;
            }
            '"' => {
                in_double = true;
                token_started = true;
            }
            c if c.is_whitespace() => {
                if token_started {
                    args.push(std::mem::take(&mut current));
                    token_started = false;
                }
            }
            _ => {
                current.push(ch);
                token_started = true;
            }
        }
    }
    if escaped {
        current.push('\\');
    }
    if token_started {
        args.push(current);
    }
    args
}

/// Runs `run`, a program that has the terminal, so that a Ctrl+C the terminal sends to it and
/// to Typo ends that program and not Typo; Typo's own handling is back afterwards, also when
/// `run` fails or panics. Used for the external editor and for `claude auth login`.
#[cfg(not(windows))]
pub(crate) fn sparing_typo<T>(run: impl FnOnce() -> T) -> T {
    use std::sync::{Arc, OnceLock, atomic::{AtomicBool, Ordering}};
    static ENDS_TYPO: OnceLock<Arc<AtomicBool>> = OnceLock::new();
    struct Back(&'static AtomicBool);
    impl Drop for Back {
        fn drop(&mut self) {
            crate::oauth_http::signals::spare_typo(false);
            self.0.store(true, Ordering::SeqCst);
        }
    }
    let ends_typo = ENDS_TYPO.get_or_init(|| {
        let flag = Arc::new(AtomicBool::new(true));
        let _ = signal_hook::flag::register_conditional_default(signal_hook::consts::SIGINT, flag.clone());
        flag
    });
    crate::oauth_http::signals::spare_typo(true);
    ends_typo.store(false, Ordering::SeqCst);
    let _back = Back(ends_typo);
    run()
}

#[cfg(windows)]
pub(crate) fn sparing_typo<T>(run: impl FnOnce() -> T) -> T {
    run()
}

#[cfg(not(windows))]
fn run_external_editor(
    command: &str,
    path: &std::path::Path,
) -> std::io::Result<std::process::ExitStatus> {
    // The terminal sends Ctrl+C to the editor and to Typo. It may end the editor, not Typo and
    // the draft in it.
    let mut parts = split_editor_command(command).into_iter();
    sparing_typo(|| crate::process_env::command(parts.next().unwrap_or_default())
        .args(parts)
        .arg(path)
        .status())
}

#[cfg(windows)]
fn run_external_editor(
    command: &str,
    path: &std::path::Path,
) -> std::io::Result<std::process::ExitStatus> {
    use std::os::windows::process::CommandExt;

    let shell = std::env::var_os("ComSpec")
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "cmd.exe".into());
    // cmd strips the outer quotes with /S. Expand the path once so its percent
    // signs and shell metacharacters stay inside the quoted filename argument.
    crate::process_env::command(shell)
        .args(["/d", "/v:off", "/s", "/c"])
        .env("PI_PORT_EXTERNAL_EDITOR_FILE", path)
        .raw_arg(format!("\"{command} \"%PI_PORT_EXTERNAL_EDITOR_FILE%\"\""))
        .status()
}

fn external_edit(command: &str, content: &str) -> Result<String, Error> {
    use std::fs;
    #[cfg(unix)]
    use std::os::unix::fs::DirBuilderExt;
    let mut random = [0u8; 16];
    getrandom::getrandom(&mut random).map_err(|e| e.to_string())?;
    let directory =
        std::env::temp_dir().join(format!("pi-editor-{:032x}", u128::from_ne_bytes(random)));
    #[cfg(unix)]
    fs::DirBuilder::new().mode(0o700).create(&directory)?;
    #[cfg(windows)]
    fs::create_dir(&directory)?;
    let result = (|| {
        let path = directory.join("prompt.md");
        fs::write(&path, content)?;
        println!(
            "Launching external editor: {command}\ntypo will resume when the editor exits."
        );
        let status = run_external_editor(command, &path)?;
        if !status.success() {
            return Err(status.to_string().into());
        }
        // A byte that is not UTF-8 costs that character, never the whole edit.
        let text = String::from_utf8_lossy(&fs::read(path)?).into_owned();
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let text = text.strip_suffix('\n').unwrap_or(text);
        Ok(text
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\t', "    ")
            .chars()
            .filter(|c| !c.is_control() || *c == '\n')
            .collect())
    })();
    let _ = fs::remove_dir_all(directory);
    result
}

fn normalize_editor_text(text: String) -> String {
    if text.contains(['\r', '\t']) {
        text.replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\t', "    ")
    } else {
        text
    }
}

enum PasteUndo {
    Truncate(usize),
    Restore(Pastes),
    Reinsert { index: usize, content: String },
}

/// How to undo replacing the draft `old_before` + `old_after` with `text`.
/// Queued messages are restored in front of the draft, whose paste markers
/// are then still on screen and keep their contents.
fn replaced_pastes(text: &str, old_before: &str, old_after: &str, pastes: &mut Pastes) -> PasteUndo {
    let draft = format!("{old_before}{old_after}");
    if !draft.is_empty() && text.ends_with(&draft) {
        PasteUndo::Truncate(pastes.0.len())
    } else {
        PasteUndo::Restore(pastes.take())
    }
}

fn apply_changes(
    changes: Vec<EditorChange>,
    before: &mut String,
    after: &mut String,
    pastes: &mut Pastes,
    undo: &mut Vec<(String, String, PasteUndo)>,
) {
    for change in changes {
        match change {
            EditorChange::Set(text) => {
                let text = normalize_editor_text(text);
                if text.strip_prefix(before.as_str()) == Some(after.as_str()) {
                    before.push_str(after);
                    after.clear();
                    continue;
                }
                let paste_undo = replaced_pastes(&text, before, after, pastes);
                undo.push((
                    std::mem::replace(before, text),
                    std::mem::take(after),
                    paste_undo,
                ));
            }
            EditorChange::Paste(text) if !text.is_empty() => {
                undo.push((
                    before.clone(),
                    after.clone(),
                    PasteUndo::Truncate(pastes.0.len()),
                ));
                let text = pastes.prepare_paste(&text, before, after);
                let inserted = pastes.insert(text);
                before.push_str(&inserted);
            }
            EditorChange::Restore { text, cursor } => {
                let paste_undo = replaced_pastes(&text, before, after, pastes);
                undo.push((
                    std::mem::replace(before, text[..cursor].into()),
                    std::mem::replace(after, text[cursor..].into()),
                    paste_undo,
                ));
            }
            _ => {}
        }
    }
}

// The same editing session spans a provider turn and the idle prompt that follows.
struct EditingState {
    before: String,
    after: String,
    pastes: Pastes,
    undo: Vec<(String, String, PasteUndo)>,
    action: Action,
    preferred: Option<crate::editor_layout::VerticalPosition>,
    jump_forward: Option<bool>,
    history_draft: (String, String),
    history_index: usize,
    menu: crate::editor_completion::Menu,
}

impl EditingState {
    fn new(history_index: usize) -> Self {
        Self {
            before: String::new(),
            after: String::new(),
            pastes: Pastes::default(),
            undo: Vec::new(),
            action: Action::Other,
            preferred: None,
            jump_forward: None,
            history_draft: Default::default(),
            history_index,
            menu: Default::default(),
        }
    }
}

#[cfg(test)]
pub(crate) enum SuiteCommand {
    Set(String),
    Padding(usize),
    Width(usize),
    Height(usize),
    BorderColor(Option<(String, String)>),
    Provider(std::sync::Arc<dyn crate::editor_completion::AutocompleteProvider>),
    Tick(u64),
    Reset {
        width: usize,
        height: usize,
        padding: usize,
    },
    History(String),
    InsertText(String),
    Observe(&'static str),
    ReadKey(Vec<u8>),
}

#[cfg(test)]
pub(crate) struct SuiteSnapshot {
    pub kind: &'static str,
    pub text: String,
    pub cursor: usize,
    pub expanded: String,
    pub rows: Vec<String>,
    pub autocomplete: bool,
}

/// Replays the provider calls recorded from the upstream editor suite. This is
/// a harness for the `AutocompleteProvider` seam only; production extension
/// completion still goes through the JavaScript host RPC in `Menu::update`.
#[cfg(test)]
struct ReplayProvider {
    triggers: Vec<String>,
    interactions: Vec<ReplayInteraction>,
    consumed: std::sync::Mutex<Vec<bool>>,
    unexpected: std::sync::Mutex<Vec<String>>,
    pending_abort: std::sync::Mutex<Option<usize>>,
    aborts: std::sync::atomic::AtomicUsize,
    expected_aborts: usize,
}

#[cfg(test)]
enum ReplayInteraction {
    Suggest {
        lines: Vec<String>,
        line: usize,
        column: usize,
        force: bool,
        result: Option<json::JsonValue>,
        aborted: bool,
    },
    Apply {
        lines: Vec<String>,
        line: usize,
        column: usize,
        item: json::JsonValue,
        prefix: String,
        result: json::JsonValue,
    },
    Should {
        lines: Vec<String>,
        line: usize,
        column: usize,
        result: bool,
    },
}

#[cfg(test)]
fn replay_lines(value: &json::JsonValue) -> Vec<String> {
    value
        .members()
        .filter_map(|line| line.as_str())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
fn replay_provider(
    value: &json::JsonValue,
) -> std::sync::Arc<dyn crate::editor_completion::AutocompleteProvider> {
    let triggers = value["triggers"]
        .members()
        .filter_map(|trigger| trigger.as_str())
        .map(str::to_owned)
        .collect();
    let interactions = value["interactions"]
        .members()
        .filter_map(|interaction| match interaction["kind"].as_str()? {
            "suggest" => Some(ReplayInteraction::Suggest {
                lines: replay_lines(&interaction["lines"]),
                line: interaction["line"].as_usize().unwrap_or(0),
                column: interaction["column"].as_usize().unwrap_or(0),
                force: interaction["force"] == true,
                result: (interaction["result"].is_object() || interaction["result"].is_array())
                    .then(|| interaction["result"].clone()),
                aborted: interaction["aborted"] == true,
            }),
            "apply" => Some(ReplayInteraction::Apply {
                lines: replay_lines(&interaction["lines"]),
                line: interaction["line"].as_usize().unwrap_or(0),
                column: interaction["column"].as_usize().unwrap_or(0),
                item: interaction["item"].clone(),
                prefix: interaction["prefix"].as_str().unwrap_or("").to_owned(),
                result: interaction["result"].clone(),
            }),
            "should" => Some(ReplayInteraction::Should {
                lines: replay_lines(&interaction["lines"]),
                line: interaction["line"].as_usize().unwrap_or(0),
                column: interaction["column"].as_usize().unwrap_or(0),
                result: interaction["result"] == true,
            }),
            _ => None,
        })
        .collect::<Vec<_>>();
    let expected_aborts = value["aborts"].as_usize().unwrap_or(0);
    std::sync::Arc::new(ReplayProvider {
        triggers,
        consumed: std::sync::Mutex::new(vec![false; interactions.len()]),
        interactions,
        unexpected: std::sync::Mutex::new(Vec::new()),
        pending_abort: std::sync::Mutex::new(None),
        aborts: std::sync::atomic::AtomicUsize::new(0),
        expected_aborts,
    })
}

#[cfg(test)]
impl crate::editor_completion::AutocompleteProvider for ReplayProvider {
    fn trigger_characters(&self) -> Vec<String> {
        self.triggers.clone()
    }
    fn should_trigger_file_completion(&self, lines: &[String], line: usize, column: usize) -> bool {
        let mut consumed = self.consumed.lock().unwrap();
        for (index, interaction) in self.interactions.iter().enumerate() {
            if consumed[index] {
                continue;
            }
            if let ReplayInteraction::Should {
                lines: expected_lines,
                line: expected_line,
                column: expected_column,
                result,
            } = interaction
                && expected_lines == lines
                && *expected_line == line
                && *expected_column == column
            {
                consumed[index] = true;
                return *result;
            }
        }
        if self
            .interactions
            .iter()
            .any(|interaction| matches!(interaction, ReplayInteraction::Should { .. }))
        {
            self.unexpected.lock().unwrap().push(format!(
                "should_trigger_file_completion({lines:?}, {line}, {column})"
            ));
        }
        true
    }
    fn get_suggestions(
        &self,
        lines: &[String],
        line: usize,
        column: usize,
        force: bool,
    ) -> Result<Option<json::JsonValue>, Error> {
        let mut consumed = self.consumed.lock().unwrap();
        for (index, interaction) in self.interactions.iter().enumerate() {
            if consumed[index] {
                continue;
            }
            if let ReplayInteraction::Suggest {
                lines: expected_lines,
                line: expected_line,
                column: expected_column,
                force: expected_force,
                result,
                aborted,
            } = interaction
                && expected_lines == lines
                && *expected_line == line
                && *expected_column == column
                && *expected_force == force
            {
                if *aborted {
                    *self.pending_abort.lock().unwrap() = Some(index);
                    return Ok(None);
                }
                consumed[index] = true;
                return Ok(result.clone());
            }
        }
        self.unexpected.lock().unwrap().push(format!(
            "get_suggestions({lines:?}, {line}, {column}, force={force})"
        ));
        Ok(None)
    }
    fn apply_completion(
        &self,
        lines: &[String],
        line: usize,
        column: usize,
        item: &json::JsonValue,
        prefix: &str,
    ) -> Result<json::JsonValue, Error> {
        let mut consumed = self.consumed.lock().unwrap();
        for (index, interaction) in self.interactions.iter().enumerate() {
            if consumed[index] {
                continue;
            }
            if let ReplayInteraction::Apply {
                lines: expected_lines,
                line: expected_line,
                column: expected_column,
                item: expected_item,
                prefix: expected_prefix,
                result,
            } = interaction
                && expected_lines == lines
                && *expected_line == line
                && *expected_column == column
                && expected_item == item
                && expected_prefix == prefix
            {
                consumed[index] = true;
                return Ok(result.clone());
            }
        }
        self.unexpected.lock().unwrap().push(format!(
            "apply_completion({lines:?}, {line}, {column}, {item}, {prefix:?})"
        ));
        Err("unexpected autocomplete apply".into())
    }
    fn awaiting_abort(&self) -> bool {
        self.pending_abort.lock().unwrap().is_some()
    }
    fn cancel_current(&self) {
        let pending = self.pending_abort.lock().unwrap().take();
        if let Some(index) = pending {
            self.consumed.lock().unwrap()[index] = true;
            self.aborts
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
    fn finish(&self) -> Result<(), String> {
        let consumed = self.consumed.lock().unwrap();
        let missing: Vec<_> = self
            .interactions
            .iter()
            .enumerate()
            .filter(|(index, _)| !consumed[*index])
            .map(|(index, interaction)| match interaction {
                ReplayInteraction::Suggest { lines, line, column, force, .. } => {
                    format!("missing get_suggestions #{index}({lines:?}, {line}, {column}, force={force})")
                }
                ReplayInteraction::Apply { line, column, prefix, .. } => {
                    format!("missing apply_completion #{index}({line}, {column}, {prefix:?})")
                }
                ReplayInteraction::Should { line, column, .. } => {
                    format!("missing should_trigger #{index}({line}, {column})")
                }
            })
            .collect();
        let unexpected = self.unexpected.lock().unwrap().clone();
        let aborts = self.aborts.load(std::sync::atomic::Ordering::Relaxed);
        let abort_problem = (aborts != self.expected_aborts)
            .then(|| format!("aborts {aborts} != {}", self.expected_aborts));
        if missing.is_empty() && unexpected.is_empty() && abort_problem.is_none() {
            Ok(())
        } else {
            Err(format!(
                "missing={missing:?} unexpected={unexpected:?} abort={abort_problem:?}"
            ))
        }
    }
}

#[cfg(test)]
#[derive(Default)]
pub(crate) struct SuiteState {
    pub commands: std::collections::VecDeque<SuiteCommand>,
    pub snapshots: Vec<SuiteSnapshot>,
    pub providers: Vec<std::sync::Arc<dyn crate::editor_completion::AutocompleteProvider>>,
}

/// DEC synchronized output (mode 2026) brackets around each presented frame.
const SYNC_BEGIN: &[u8] = b"\x1b[?2026h";
const SYNC_END: &[u8] = b"\x1b[?2026l";
/// Largest frame buffer kept between frames. A rare huge frame (a long
/// transcript replay or a large image) is freed after it is sent instead of
/// holding its allocation for the rest of the session.
const PAINT_RETAIN: usize = 1 << 20;

/// Empty `paint` for the next frame, keeping its allocation unless it grew
/// past `PAINT_RETAIN`.
fn reset_paint(paint: &mut Vec<u8>) {
    if paint.capacity() > PAINT_RETAIN {
        *paint = SYNC_BEGIN.to_vec();
    } else {
        paint.truncate(SYNC_BEGIN.len());
    }
}

// A live inline status would otherwise be printed at the draft's caret.
fn inline_notice(event: EditorEvent, live: bool, viewing: bool) -> bool {
    !viewing && (event == EditorEvent::Dequeue
        || (live && matches!(event, EditorEvent::ToggleThinking | EditorEvent::ExpandTools)))
}

// Shared by both wordings of the offer, to find the status again.
const ESC_OFFER: &str = "again to stop";
const ESC_CONFIRM: std::time::Duration = std::time::Duration::from_secs(5);

fn esc_offer(ctrl_c_stops: bool) -> String {
    let keys = if ctrl_c_stops { "Esc or Ctrl+C" } else { "Esc" };
    format!("Press {keys} {ESC_OFFER}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AgentEsc {
    /// Nothing to protect: Esc does what it always did.
    NoAgents,
    Offer,
    Stop,
}

fn agent_esc(
    offered: &mut Option<std::time::Instant>,
    running: usize,
    now: std::time::Instant,
) -> AgentEsc {
    let asked = offered.take();
    if running == 0 {
        AgentEsc::NoAgents
    } else if asked.is_some_and(|at| now.duration_since(at) < ESC_CONFIRM) {
        AgentEsc::Stop
    } else {
        *offered = Some(now);
        AgentEsc::Offer
    }
}

/// Warnings and notices that stay above the prompt, at any window size, until the next
/// message is sent. Global: the renderer of a running reply adds to it too.
static PINNED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub(crate) fn pin_notice(text: &str) {
    let mut pinned = PINNED.lock().unwrap();
    // A newer notice of the same kind takes the place of the last one.
    let kind = |line: &str| line.split(' ').next().map(str::to_owned);
    pinned.retain(|old| kind(old) != kind(text));
    pinned.push(crate::width::normalize_terminal_text(text).into_owned());
}

/// The reply this warning was about is over.
pub(crate) fn unpin_exit_notice() {
    PINNED.lock().unwrap().retain(|line| !line.starts_with("Exiting"));
}

/// The screen now shows another conversation or another point in it.
pub(crate) fn unpin_notices() {
    PINNED.lock().unwrap().clear();
}

/// Returned by the editor instead of a typed line: run a turn that answers waiting agents.
pub(crate) const ANSWER_AGENTS: &str = "\u{1}answer-agents";

pub struct Editor {
    pub(crate) markdown: Option<crate::interactive::markdown::Markdown>,
    /// Live-turn hooks: while a model turn runs the editor keeps the console
    /// and hands streamed output to the turn for placement above the frame.
    turn: Option<crate::turn_input::Hooks>,
    continued_input: Option<EditingState>,
    /// Development hot-reload: the executable as started, when `TYPO_DEV_RELOAD` is set.
    binary_watch: Option<crate::hot_reload::BinaryFingerprint>,
    pub(crate) room_notices: Vec<crate::freepi::rooms::Notice>,
    pub(crate) room_prompt: Option<String>,
    /// A model is connected and the session is online: a waiting agent may start a turn.
    pub(crate) agent_turns: bool,
    /// The executable as started, to notice an auto-update replacing it while the prompt is idle.
    exe_fingerprint: Option<crate::hot_reload::BinaryFingerprint>,
    update_notified: bool,
    /// Set when the submission came from Alt+Enter (a follow-up, not a steer).
    pub(crate) submitted_follow_up: bool,
    /// Commands and `!` lines still waiting when the next turn starts; that turn takes them.
    pub(crate) waiting_lines: Vec<String>,
    term: Terminal,
    pub commands: crate::editor_completion::Catalog,
    /// Title, description and single-line flag while this editor is a dialog box (`read_dialog`).
    dialog: Option<(String, String, bool)>,
    widget_host: Option<std::sync::Arc<crate::extensions::Host>>,
    widget_revision: u64,
    shown_working: usize,
    completion_pending: bool,
    header_changed: bool,
    last_display: crate::interactive::transcript::Display,
    last_input: std::time::Instant,
    widget_data: json::JsonValue,
    footer: Option<crate::footer::Footer>,
    widgets: crate::editor_layout::Widgets,
    freepi_ad_hovered: bool,
    freepi_ad_rows: Option<std::ops::Range<usize>>,
    freepi_ui_revision: u64,
    pub(crate) media_images: crate::interactive::transcript::Images,
    pub(crate) freepi_mode: bool,
    viewport: Option<crate::editor_viewport::Viewport>,
    /// The view must be drawn before the next wait for input: it was just
    /// created, or a turn added lines to it.
    viewport_pending: bool,
    pending_tool_toggle: bool,
    pending_open_shells: bool,
    scrollbar: crate::editor_viewport::Scrollbar,
    scrollbar_styles: crate::editor_viewport::ScrollbarStyles,
    search_styles: crate::editor_viewport::SearchStyles,
    history: std::collections::VecDeque<String>,
    padding_x: usize,
    bottom_margin: usize,
    show_hardware_cursor: bool,
    copy_on_select: bool,
    wheel: crate::wheel_scroll::WheelScrollAccelerator,
    kills: Vec<Kill>,
    last_interrupt: Option<std::time::Instant>,
    last_empty_escape: Option<std::time::Instant>,
    /// When Esc last offered to stop the background agents.
    stop_agents_offered: Option<std::time::Instant>,
    /// Lines to print above the prompt when it is next drawn; see `show_status_later`.
    held_lines: Vec<String>,
    /// First visible layout row. Pi keeps this offset while the cursor stays in
    /// view and only moves it when the cursor leaves the visible page.
    scroll: usize,
    /// The message box's text as last drawn.
    drawn_draft: String,
    /// When the window was last resized, outside the viewport, see `box_width`.
    resized: Option<std::time::Instant>,
    border_color: Option<(String, String)>,
    autocomplete_provider:
        Option<std::sync::Arc<dyn crate::editor_completion::AutocompleteProvider>>,
    subagents: Option<std::sync::Arc<crate::subagent::SubagentManager>>,
    aside: Option<std::sync::Arc<crate::aside::AsideManager>>,
    aside_idle_ctx: Option<crate::aside::AsideRuntimeContext>,
    /// Live scrollable, closeable shared document panel above the prompt.
    doc_panel: Option<std::sync::Arc<crate::doc_panel::DocPanelManager>>,
    /// Relative row range inside `turn_rows`, top-row `×` column range, and per-row block index for mouse hits.
    doc_panel_hit: Option<(std::ops::Range<usize>, std::ops::Range<usize>, Vec<Option<usize>>)>,
    todos: Option<std::sync::Arc<std::sync::Mutex<crate::tasks_loop::TodoList>>>,
    goal: Option<std::sync::Arc<std::sync::Mutex<Option<crate::tasks_loop::GoalState>>>>,
    crons: Option<std::sync::Arc<std::sync::Mutex<crate::tasks_loop::CronScheduler>>>,
    last_subagent_fp: (usize, usize, usize, u64),
    next_subagent_frame: std::time::Instant,
    /// The frame being drawn; `present` sends it to the terminal in one write.
    paint: Vec<u8>,
    /// While set, `present` keeps the frame so an app event's transcript,
    /// status and the redrawn prompt reach the terminal as one frame. Only
    /// set around one `on_event` call inside a single read iteration.
    staging: bool,
    /// The cursor sits at the top of a released inline turn frame whose rows
    /// are still on screen; erase them before anything is written there.
    erase_pending: bool,
    #[cfg(test)]
    suite: Option<SuiteState>,
}

impl Editor {
    /// What leaving now would stop.
    fn running_work(&self) -> Option<String> {
        crate::interactive::running_work(
            self.subagents.as_ref().map_or(0, |agents| agents.running_agents()),
            crate::background_shells::manager().running_count(),
        )
    }

    /// Leaving now would lose an edit in the document panel, so it goes through /quit, which asks.
    fn unsaved_edit(&self) -> bool {
        self.doc_panel.as_ref().is_some_and(|doc| doc.leaving_loses().is_some())
    }

    /// Inline, a line that waited for a turn joins the chat when its own turn comes.
    /// Full screen, that turn shows it.
    pub(crate) fn echo_line(&mut self, line: &str) -> std::io::Result<()> {
        if self.viewport.is_some() || self.term.is_fullscreen() {
            return Ok(());
        }
        self.finish_prompt(&crate::editor_layout::Frame::default(), line)
    }

    fn finish_prompt(
        &mut self,
        frame: &crate::editor_layout::Frame,
        source: &str,
    ) -> std::io::Result<()> {
        if self.dialog.is_some() {
            return Ok(());
        }
        if self.turn.is_some() {
            // A live turn renders the queued message in its own rows. Printing
            // the prompt here would duplicate the injected user message.
            return frame.clear(&mut self.term.output);
        }
        if self.viewport.is_some() && !source.starts_with(['/', '!']) {
            // The turn repaints every row. Until it starts, a question about this message
            // may open, and the prompt area must not disappear behind it.
            return Ok(());
        }
        if let Some(markdown) = &self.markdown
            && !source.starts_with(['/', '!'])
        {
            let rendered =
                markdown.render(source, crate::interactive::terminal_width(), "user", false);
            frame.clear(&mut self.term.output)?;
            return writeln!(self.term.output, "{rendered}");
        }
        // Clear the editor frame before opening an interactive overlay slash
        // command. Inline, closing the overlay would otherwise leave a stale
        // bordered `/settings` box in scrollback; fullscreen, the submitted
        // `/model` text and its cursor would stay visible under the dialog.
        {
            let cmd = source.trim().split_whitespace().next().unwrap_or("");
            if matches!(
                cmd,
                "/settings"
                    | "/model"
                    | "/theme"
                    | "/panel"
                    | "/tasks"
                    | "/subagents"
                    | "/scoped-models"
                    | "/favorites"
                    | "/favourites"
                    | "/resume"
                    | "/tree"
                    | "/fork"
                    | "/thinking"
                    | "/trust"
                    | "/provider"
                    | "/setup"
                    | "/login"
                    | "/logout"
                    | "/peers"
            ) {
                return frame.clear(&mut self.term.output);
            }
        }
        // Other slash commands and `!` commands echo as a `❯` line like prompts, instead of
        // leaving the editor frame (and its cursor block) behind in scrollback.
        if let Some(markdown) = &self.markdown
            && source.starts_with(['/', '!'])
            && !self.term.is_fullscreen()
        {
            let rendered =
                markdown.render(source.trim(), crate::interactive::terminal_width(), "user", false);
            frame.clear(&mut self.term.output)?;
            return writeln!(self.term.output, "{rendered}");
        }
        frame.finish(&mut self.term.output)
    }

    /// `read_dialog`'s draft, in the shared modal box.
    fn draw_dialog(
        &mut self,
        (title, description, single): &(String, String, bool),
        text: &str,
        cursor: usize,
        pastes: &Pastes,
    ) -> std::io::Result<()> {
        use crate::modal::{self, Layout, Modal};
        let layout = Layout::of(&self.term);
        let w = layout.width;
        let single = *single;
        let draft = crate::editor_layout::Layout::new(text, cursor, w.saturating_sub(3).max(1), pastes);
        let ranges = draft.row_ranges();
        let current = ranges.partition_point(|row| row.start <= cursor).saturating_sub(1);
        let mut rows = Vec::new();
        if crate::width::visible_width(title) + 2 > w {
            rows = modal::text(title, w, crate::session_picker::plain);
        }
        rows.extend(modal::text(description, w, crate::canvas::muted));
        // A multi-line editor keeps a few rows, so the box does not grow with every line.
        // They give way to the description, down to two.
        let reserved = if single { 1 } else { layout.rows.saturating_sub(rows.len() + 1).clamp(2, 6) };
        let room = layout.rows.saturating_sub(reserved + 1);
        if rows.len() > room {
            rows.truncate(room.saturating_sub(1));
            if room > 0 {
                rows.push(crate::canvas::muted("…"));
            }
        }
        if !rows.is_empty() {
            rows.push(String::new());
        }
        let above = rows.len();
        let height = layout.rows.saturating_sub(above).max(1);
        let start = (current + 1).saturating_sub(height);
        for (i, range) in ranges.iter().enumerate().skip(start).take(height) {
            use crate::editor_layout::drawable;
            let source = &text[range.clone()];
            let line = if i == current {
                let at = cursor.saturating_sub(range.start).min(source.len());
                let end = (at + pastes.motion(&text[cursor..], false, false)).min(source.len());
                let under = drawable(&source[at..end]);
                let under = if under.is_empty() { " " } else { &under };
                format!("{}\x1b[7m{under}\x1b[27m{}", drawable(&source[..at]), drawable(&source[end..]))
            } else {
                drawable(source).into_owned()
            };
            let prompt = if i == 0 { crate::canvas::accent("> ") } else { "  ".to_owned() };
            rows.push(format!("{prompt}{line}"));
        }
        let verb = if title == "Report a bug" { "next" } else { "save" };
        let mut hint = self.term.selection_hint(verb, false);
        if !single {
            // Arrows, Enter, other keys, Esc.
            let longer = hint.replacen("   ", "   Shift+Enter new line   ", 1);
            if crate::width::visible_width(&longer) <= w {
                hint = longer;
            }
        }
        Modal {
            title: title.clone(),
            min_rows: above + reserved,
            rows,
            hint,
            ..Modal::default()
        }
        .draw(&mut self.term)
    }

    pub fn open(mode: crate::terminal::Mode) -> Result<Self, Error> {
        Ok(Self {
            term: Terminal::open(mode)?,
            dialog: None,
            commands: Default::default(),
            markdown: None,
            turn: None,
            continued_input: None,
            binary_watch: crate::hot_reload::dev_reload_watch(),
            room_notices: Vec::new(),
            room_prompt: None,
            agent_turns: false,
            exe_fingerprint: crate::hot_reload::BinaryFingerprint::capture_current(),
            update_notified: false,
            submitted_follow_up: false,
            waiting_lines: Vec::new(),
            widget_host: None,
            widget_revision: 0,
            shown_working: 0,
            completion_pending: false,
            header_changed: false,
            last_display: Default::default(),
            last_input: std::time::Instant::now(),
            widget_data: json::JsonValue::Null,
            footer: None,
            widgets: Default::default(),
            freepi_ad_hovered: false,
            freepi_ad_rows: None,
            freepi_ui_revision: 0,
            media_images: Default::default(),
            freepi_mode: false,
            viewport: None,
            viewport_pending: false,
            pending_tool_toggle: false,
            pending_open_shells: false,
            scrollbar: crate::editor_viewport::Scrollbar::default(),
            scrollbar_styles: Default::default(),
            search_styles: Default::default(),
            history: Default::default(),
            padding_x: 0,
            bottom_margin: 0,
            show_hardware_cursor: false,
            copy_on_select: true,
            wheel: crate::wheel_scroll::WheelScrollAccelerator::new(Default::default()),
            kills: Vec::new(),
            last_interrupt: None,
            last_empty_escape: None,
            stop_agents_offered: None,
            held_lines: Vec::new(),
            scroll: 0,
            drawn_draft: String::new(),
            resized: None,
            border_color: None,
            autocomplete_provider: None,
            subagents: None,
            aside: None,
            aside_idle_ctx: None,
            doc_panel: None,
            doc_panel_hit: None,
            todos: None,
            goal: None,
            crons: None,
            last_subagent_fp: (0, 0, 0, 0),
            next_subagent_frame: std::time::Instant::now(),
            paint: SYNC_BEGIN.to_vec(),
            staging: false,
            erase_pending: false,
            #[cfg(test)]
            suite: None,
        })
    }

    pub fn query_terminal_colors(&mut self) -> Result<(), Error> {
        self.term.query_terminal_colors()
    }

    pub fn wait_for_terminal_colors(&mut self) -> Result<(), Error> {
        self.term.wait_for_terminal_colors()
    }

    #[cfg(test)]
    fn for_suite(term: Terminal) -> Self {
        Self {
            term,
            dialog: None,
            commands: Default::default(),
            markdown: None,
            turn: None,
            continued_input: None,
            binary_watch: crate::hot_reload::dev_reload_watch(),
            room_notices: Vec::new(),
            room_prompt: None,
            agent_turns: false,
            exe_fingerprint: crate::hot_reload::BinaryFingerprint::capture_current(),
            update_notified: false,
            submitted_follow_up: false,
            waiting_lines: Vec::new(),
            widget_host: None,
            widget_revision: 0,
            shown_working: 0,
            completion_pending: false,
            header_changed: false,
            last_display: Default::default(),
            last_input: std::time::Instant::now(),
            widget_data: json::JsonValue::Null,
            footer: None,
            widgets: Default::default(),
            freepi_ad_hovered: false,
            freepi_ad_rows: None,
            freepi_ui_revision: 0,
            media_images: Default::default(),
            freepi_mode: false,
            viewport: None,
            viewport_pending: false,
            pending_tool_toggle: false,
            pending_open_shells: false,
            scrollbar: crate::editor_viewport::Scrollbar::default(),
            scrollbar_styles: Default::default(),
            search_styles: Default::default(),
            history: Default::default(),
            padding_x: 0,
            bottom_margin: 0,
            show_hardware_cursor: false,
            copy_on_select: true,
            wheel: crate::wheel_scroll::WheelScrollAccelerator::new(Default::default()),
            kills: Vec::new(),
            last_interrupt: None,
            last_empty_escape: None,
            stop_agents_offered: None,
            held_lines: Vec::new(),
            scroll: 0,
            drawn_draft: String::new(),
            resized: None,
            border_color: None,
            autocomplete_provider: None,
            subagents: None,
            aside: None,
            aside_idle_ctx: None,
            doc_panel: None,
            doc_panel_hit: None,
            todos: None,
            goal: None,
            crons: None,
            last_subagent_fp: (0, 0, 0, 0),
            next_subagent_frame: std::time::Instant::now(),
            paint: SYNC_BEGIN.to_vec(),
            staging: false,
            erase_pending: false,
            suite: Some(SuiteState::default()),
        }
    }

    pub fn set_padding_x(&mut self, padding_x: usize) {
        if self.padding_x != padding_x {
            self.padding_x = padding_x;
            self.rebuild_widgets();
        }
    }

    pub fn set_bottom_margin(&mut self, bottom_margin: usize) {
        if self.bottom_margin != bottom_margin {
            self.bottom_margin = bottom_margin;
            self.rebuild_widgets();
            if self.term.is_fullscreen() {
                self.viewport_pending = true;
            }
        }
    }

    pub fn set_subagents(&mut self, subagents: std::sync::Arc<crate::subagent::SubagentManager>) {
        self.subagents = Some(subagents);
    }

    pub fn set_aside(&mut self, aside: std::sync::Arc<crate::aside::AsideManager>) {
        self.aside = Some(aside);
    }
    pub(crate) fn set_aside_idle_context(&mut self, ctx: crate::aside::AsideRuntimeContext) {
        self.aside_idle_ctx = Some(ctx);
    }
    pub fn set_doc_panel(&mut self, doc_panel: std::sync::Arc<crate::doc_panel::DocPanelManager>) {
        self.doc_panel = Some(doc_panel);
    }

    /// End the goal at once (`/goal clear` typed during a run). False if none was set.
    pub fn clear_goal(&self) -> bool {
        let (Some(todos), Some(goal)) = (&self.todos, &self.goal) else { return false };
        crate::tasks_loop::cancel_goal(todos, goal)
    }

    pub(crate) fn footer_cost(&self) -> Option<f64> {
        self.footer.as_ref().map(crate::footer::Footer::cost)
    }

    pub fn set_tasks_and_crons(
        &mut self,
        todos: std::sync::Arc<std::sync::Mutex<crate::tasks_loop::TodoList>>,
        goal: std::sync::Arc<std::sync::Mutex<Option<crate::tasks_loop::GoalState>>>,
        crons: std::sync::Arc<std::sync::Mutex<crate::tasks_loop::CronScheduler>>,
    ) {
        self.todos = Some(todos);
        self.goal = Some(goal);
        self.crons = Some(crons);
    }

    /// Install the completion source used by the prompt. Passing a new
    /// provider cancels the current request and replaces any custom trigger
    /// characters, matching the component API.
    #[allow(dead_code)]
    pub fn set_autocomplete_provider(
        &mut self,
        provider: std::sync::Arc<dyn crate::editor_completion::AutocompleteProvider>,
    ) {
        self.autocomplete_provider = Some(provider.clone());
        if let Some(state) = &mut self.continued_input {
            state.menu.set_provider(provider.clone());
        }
        #[cfg(test)]
        if let Some(suite) = &mut self.suite {
            suite.providers.push(provider);
        }
    }

    /// Attach (or detach) the live-turn hooks that let a running model turn
    /// keep the prompt interactive.
    pub(crate) fn set_turn(&mut self, turn: Option<crate::turn_input::Hooks>) {
        // Also at the idle prompt: a background agent's approval takes the keys there.
        self.term.live_reader = true;
        self.turn = turn;
        self.submitted_follow_up = false;
    }

    pub(crate) fn finish_turn_input(&mut self, draft: &mut crate::events::Draft, queued: String) {
        let state = self
            .continued_input
            .get_or_insert_with(|| EditingState::new(self.history.len()));
        state.pastes.1 = self.freepi_mode;
        apply_changes(
            std::mem::take(&mut draft.changes),
            &mut state.before,
            &mut state.after,
            &mut state.pastes,
            &mut state.undo,
        );
        if !queued.is_empty() {
            let current = format!("{}{}", state.before, state.after);
            let combined = crate::turn_input::restored_editor_text(queued, &current);
            apply_changes(
                vec![EditorChange::Set(combined)],
                &mut state.before,
                &mut state.after,
                &mut state.pastes,
                &mut state.undo,
            );
            self.scroll = 0;
            state.menu.dismiss();
            state.action = Action::Other;
        }
        draft.before = state.pastes.expand(&state.before);
        draft.after = state.pastes.expand(&state.after);
    }

    pub(crate) fn turn_key_label<'a>(&'a self, key: Key, fallback: &'a str) -> &'a str {
        self.term.key_label(key, fallback)
    }

    /// Place finished lines from a live turn. A fullscreen transcript view owns
    /// the screen, so they join it and survive repaints, scrolling and
    /// selection. Otherwise they join the frame being drawn, ahead of the prompt.
    fn write_turn_output(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        match &mut self.viewport {
            Some(viewport) => {
                viewport.append(&String::from_utf8_lossy(bytes));
                self.viewport_pending = true;
            }
            None => {
                self.take_erase();
                crate::editor_layout::push_output(&mut self.paint, bytes);
            }
        }
    }

    /// Send the drawn frame in one write, wrapped in DEC synchronized output
    /// (`?2026h` … `?2026l`), so the terminal never shows an erased prompt or
    /// transcript before its repaint. Terminals without the mode ignore it.
    /// `paint` always starts with `SYNC_BEGIN`; an empty frame is not sent.
    /// While `staging`, the frame is kept for the prompt draw that follows.
    fn present(&mut self) -> std::io::Result<()> {
        if self.staging {
            return Ok(());
        }
        if self.paint.len() <= SYNC_BEGIN.len() {
            return self.term.output.flush();
        }
        if crate::modal::take_stale() {
            // A dialog is still on screen: clear it inside this frame, not before it.
            let clear = crate::canvas::clear_screen_seq();
            self.paint.splice(SYNC_BEGIN.len()..SYNC_BEGIN.len(), clear.bytes());
        }
        self.paint.extend_from_slice(SYNC_END);
        let result = self
            .term
            .output
            .write_all(&self.paint)
            .and_then(|()| self.term.output.flush());
        reset_paint(&mut self.paint);
        if result.is_err() {
            // Some callers log and ignore this error, so repaint the whole view
            // next time, re-sending any image the lost frame carried. Best
            // effort: a partly written frame must not leave the terminal
            // holding its display.
            if let Some(viewport) = self.viewport.as_mut() {
                viewport.presentation_failed();
            }
            let _ = self.term.output.write_all(SYNC_END);
            let _ = self.term.output.flush();
        } else if let Some(viewport) = self.viewport.as_mut() {
            viewport.presentation_succeeded();
        }
        result
    }

    /// Publish the last transcript update before the terminal progress indicator
    /// clears. The editor will lay out the idle prompt on its next read.
    pub(crate) fn finish_turn_output(
        &mut self,
        turn: &crate::turn_input::Hooks,
    ) -> std::io::Result<()> {
        self.apply_turn_output(turn, true);
        if let Some(viewport) = &mut self.viewport {
            let height = viewport.height();
            viewport.draw(self.term.width, height, None, &mut self.paint)?;
        }
        self.present()
    }

    fn apply_turn_output(&mut self, turn: &crate::turn_input::Hooks, finish: bool) {
        crate::interactive::transcript::VIEWPORT_ACTIVE
            .store(self.viewport.is_some(), std::sync::atomic::Ordering::Relaxed);
        let (rewind, output) = turn.take_output(self.viewport.is_some(), finish);
        if rewind > 0
            && let Some(viewport) = &mut self.viewport
        {
            viewport.rewind_output(rewind);
        }
        self.write_turn_output(&output);
        if let Some(viewport) = &mut self.viewport {
            for note in turn.take_notes() {
                viewport.remember_note(&note);
            }
            if finish {
                if viewport.clear_live_tail() {
                    self.viewport_pending = true;
                }
            } else {
                let tail = turn.live_tail_text();
                if viewport.set_live_tail(&tail) {
                    self.viewport_pending = true;
                }
            }
        }
    }

    /// Whether a waiting agent may start a turn: never over typed text, or a goal the user paused.
    fn may_answer_agents(&self, draft_empty: bool) -> bool {
        self.turn.is_none()
            && self.agent_turns
            && draft_empty
            && !self.goal.as_ref().is_some_and(|goal| goal.lock().unwrap().as_ref().is_some_and(|goal| goal.user_stopped))
    }

    /// Say quietly that agents have sent something, when no turn is about to show it.
    fn note_agent_messages(&mut self) -> bool {
        let Some(subagents) = self.subagents.clone() else { return false };
        let fresh = subagents.poll_inbox();
        if self.may_answer_agents(self.drawn_draft.trim().is_empty()) && subagents.reply_wanted(false) {
            return true;
        }
        let mut noted = false;
        // Stop requests are the control itself, not something anybody wrote.
        for env in fresh.iter().filter(|env| env.topic.as_deref() != Some("abort")) {
            let from = if env.from.handle.is_empty() { &env.from.agent_id } else { &env.from.handle };
            let from = crate::interactive::strip_ansi_and_controls(from, false);
            self.show_status_later(&if subagents.wants_reply(env) {
                format!("{from} is waiting for a reply · send a message and it is read with yours")
            } else {
                format!("Message from {from} · read with your next message")
            });
            noted = true;
        }
        noted
    }

    /// The echo printed on submit lies outside the transcript view, so give the
    /// view its own copy of the prompt that starts a turn.
    pub(crate) fn show_turn_prompt(&mut self, source: &str) {
        // A turn that answers agents has no prompt of the user's to show.
        if source.is_empty() {
            return;
        }
        let Some(viewport) = &mut self.viewport else {
            return;
        };
        match &self.markdown {
            Some(markdown) => viewport.append_prompt(&markdown.render(
                source,
                crate::interactive::terminal_width(),
                "user",
                false,
            )),
            None => viewport.append_prompt(source),
        }
        self.viewport_pending = true;
    }

    /// Report a failure that happened outside the turn's own output.
    pub(crate) fn show_turn_error(&mut self, error: &str) {
        crate::interactive::tool_rows::interrupt();
        match &mut self.viewport {
            Some(viewport) => {
                viewport.append(error);
                self.viewport_pending = true;
            }
            None => {
                self.flush_erase();
                eprintln!("{error}");
            }
        }
    }

    /// Esc never stops running agents at once: the first press says what a second
    /// one would do, and leaves the turn running.
    pub(crate) fn escape_agents(&mut self) -> AgentEsc {
        let Some(subagents) = self.subagents.clone() else {
            return AgentEsc::NoAgents;
        };
        let running = subagents.running_agents();
        let answer = agent_esc(&mut self.stop_agents_offered, running, std::time::Instant::now());
        let agents = if running == 1 { "agent" } else { "agents" };
        match answer {
            AgentEsc::NoAgents => {}
            AgentEsc::Offer => {
                // Name the key that was pressed: Ctrl+C also stops a command of Typo's own.
                let ctrl_c = self.turn.as_ref().is_some_and(|turn| turn.interrupt_stops);
                self.show_status_replacing(ESC_OFFER, &format!("{} {running} {agents}", esc_offer(ctrl_c)))
            }
            AgentEsc::Stop => {
                let _ = std::thread::Builder::new()
                    .name("typo-abort-subagents".into())
                    .spawn(move || subagents.user_stop_all());
                self.show_status_replacing(ESC_OFFER, &format!("Stopped {running} {agents}"));
            }
        }
        answer
    }

    /// The offer must not outlive the time in which a second Esc would act on it.
    fn withdraw_stop_offer(&mut self) {
        if self.stop_agents_offered.take().is_some()
            && let Some(viewport) = &mut self.viewport
        {
            viewport.drop_status(ESC_OFFER);
            self.viewport_pending = true;
        }
    }

    pub(crate) fn show_dequeue_status(&mut self, count: usize) {
        match count {
            0 => self.show_status("No queued messages to restore"),
            1 => self.show_status("Restored 1 queued message to editor"),
            _ => self.show_status(&format!("Restored {count} queued messages to editor")),
        }
    }

    /// Append a status line to the transcript, like upstream `showStatus`, so a
    /// repaint cannot erase it. Inline mode prints it, where terminal scrollback
    /// already keeps it above the next prompt.
    /// Take back a notice that no longer holds. Inline output is already in the scrollback.
    pub(crate) fn drop_status(&mut self, marker: &str) {
        if let Some(viewport) = &mut self.viewport {
            viewport.drop_status(marker);
            self.viewport_pending = true;
        }
    }

    pub(crate) fn show_status(&mut self, text: &str) {
        crate::interactive::tool_rows::interrupt();
        let Some(viewport) = &mut self.viewport else {
            self.print_line(&crate::interactive::notice_block(text));
            return;
        };
        let styled = if text.contains('\x1b') {
            text.to_owned()
        } else {
            self.markdown
                .as_ref()
                .map_or_else(|| text.to_owned(), |markdown| markdown.paint("dim", text))
        };
        let note = if styled.contains(crate::interactive::HELP_MARK) || styled.contains(crate::interactive::TIP_MARK) {
            format!(" {styled}")
        } else {
            format!("{}{styled}", crate::interactive::NOTE_MARK)
        };
        viewport.append_note(&format!("\n{note}\n"));
        self.viewport_pending = true;
    }

    /// `show_status` while the prompt waits for a key. Inline, a line printed at once would push
    /// the drawn rows down and leave the first one behind, so the next draw prints it.
    fn show_status_later(&mut self, text: &str) {
        if self.viewport.is_some() {
            self.show_status(text);
        } else {
            self.held_lines.push(crate::interactive::notice_block(text));
        }
    }

    /// Like `show_status`, but replaces the trailing status line in-place when
    /// it already matches `marker` (e.g. repeated `Shift+Tab` thinking cycles).
    pub(crate) fn show_status_replacing(&mut self, marker: &str, text: &str) {
        crate::interactive::tool_rows::interrupt();
        let Some(viewport) = &mut self.viewport else {
            self.print_line(text);
            return;
        };
        let line = if text.contains('\x1b') {
            text.to_owned()
        } else {
            self.markdown
                .as_ref()
                .map_or_else(|| text.to_owned(), |markdown| markdown.paint("dim", text))
        };
        viewport.replace_or_append_status(marker, &format!("\n{}{line}\n", crate::interactive::NOTE_MARK));
        self.viewport_pending = true;
    }

    /// Print a line through the frame buffer, so inline output from an app
    /// event lands after the transcript it follows and before the prompt
    /// redrawn below it, all in one frame.
    /// With no staged frame and no pending erase it prints directly.
    pub(crate) fn print_line(&mut self, text: &str) {
        crate::interactive::tool_rows::interrupt();
        if !self.staging && !self.erase_pending {
            println!("{text}");
            return;
        }
        self.queue_line(text);
        let _ = self.present();
    }

    /// Include inline output in the next prompt draw, without an erase-only frame.
    pub(crate) fn queue_line(&mut self, text: &str) {
        self.take_erase();
        let _ = writeln!(self.paint, "{text}");
    }

    /// Print an app event's error to stderr after sending the frame drawn so
    /// far, so the error follows the erase and transcript it came after.
    pub(crate) fn print_error(&mut self, text: &str) {
        let staging = std::mem::take(&mut self.staging);
        self.take_erase();
        let _ = self.present();
        self.staging = staging;
        eprintln!("{text}");
    }

    pub(crate) fn has_viewport(&self) -> bool {
        self.viewport.is_some()
    }

    /// Hand back a live turn's prompt frame as the turn ends, without sending
    /// a frame that only erases the prompt: the cursor just returns to the
    /// frame's top. Inline, the old rows are erased from there only when
    /// something is written over them (the turn's last lines, a status or
    /// error line); otherwise the next prompt draw erases and redraws them in
    /// one frame. A transcript view repaints its own rows.
    fn release_turn_frame(&mut self, frame: &crate::editor_layout::Frame) -> std::io::Result<()> {
        frame.move_to_top(&mut self.paint)?;
        self.erase_pending = self.viewport.is_none();
        Ok(())
    }

    /// Erase a released turn frame's rows before writing over them.
    fn take_erase(&mut self) {
        if std::mem::take(&mut self.erase_pending) {
            self.paint.extend_from_slice(crate::editor_layout::ERASE_BELOW);
        }
    }

    /// Send a pending erase before a line printed outside the frame buffer.
    pub(crate) fn flush_erase(&mut self) {
        if self.erase_pending {
            self.take_erase();
            let _ = self.present();
        }
    }

    /// Move the turn's pending lines above the prompt frame. Returns whether the
    /// transcript view received them and needs to be drawn.
    fn absorb_turn_output(
        &mut self,
        frame: &mut crate::editor_layout::Frame,
    ) -> std::io::Result<bool> {
        let Some(turn) = self.turn.clone().filter(|turn| turn.needs_flush()) else {
            return Ok(false);
        };
        let viewing = self.viewport.is_some();
        if !viewing {
            frame.narrowed(self.term.width);
            frame.clear(&mut self.paint)?;
        }
        let from = self.paint.len();
        self.apply_turn_output(&turn, false);
        if !viewing {
            *frame = frame.after_output(&self.paint[from..]);
        }
        Ok(viewing)
    }

    /// Rows the live turn owns above the prompt: the unterminated streamed
    /// line, the working line, and the pending message queue. When idle, also
    /// displays Kimi's graphical subagent panel if background subagents are
    /// running or have recently completed.
    fn turn_rows(&self, width: usize, height: usize) -> Vec<String> {
        self.turn_rows_with_doc_hit(width, height).0
    }

    fn turn_rows_with_doc_hit(
        &self,
        width: usize,
        height: usize,
    ) -> (
        Vec<String>,
        Option<(std::ops::Range<usize>, std::ops::Range<usize>, Vec<Option<usize>>)>,
    ) {
        let mut rows = self.turn_work_rows(width, height);
        // Below the reply and the working line, so it does not scroll away.
        for notice in PINNED.lock().unwrap().iter() {
            rows.push(String::new());
            rows.extend(
                crate::wrap::wrap_text_with_ansi(notice, width.saturating_sub(2).max(1))
                    .into_iter()
                    .map(|line| format!(" {}", crate::canvas::warning(&line))),
            );
        }
        let mut doc_hit = None;
        if let Some(doc_panel) = &self.doc_panel {
            let _ = doc_panel.take_dirty();
            doc_panel.set_mouse_captured(self.viewport.is_some());
            if let Some(rendered) = doc_panel.render_panel(width, height) {
                let start = rows.len();
                for row in rendered.rows {
                    rows.push(crate::editor_layout::status_line(&row, width));
                }
                let end = rows.len();
                doc_hit = Some((start..end, rendered.close_cols, rendered.row_blocks));
            }
        }
        rows.extend(render_draft_image_thumbnails(
            &self.drawn_draft,
            self.freepi_mode,
            width,
            height,
        ));
        (rows, doc_hit)
    }

    fn turn_work_rows(&self, width: usize, height: usize) -> Vec<String> {
        let mut rows = Vec::new();
        if let Some(todos) = &self.todos {
            let todo_guard = todos.lock().unwrap();
            let goal_guard = self.goal.as_ref().map(|g| g.lock().unwrap());
            let goal_ref = goal_guard.as_ref().and_then(|g| g.as_ref());
            for line in todo_guard.panel_lines(goal_ref) {
                rows.push(crate::editor_layout::status_line(&line, width));
            }
        }
        if let Some(turn) = &self.turn {
            rows.extend(turn.rows_for(width, height, self.viewport.is_none()));
            return rows;
        }
        // Keep a steady 1-row status slot above the composer in fullscreen so
        // `Waiting for model…` appearing and disappearing doesn't jump the screen.
        if self.term.is_fullscreen() {
            rows.push(crate::editor_layout::status_line("", width));
        }
        if let Some(aside) = &self.aside {
            let _ = aside.take_dirty();
            for row in aside.render_panel_lines(width) {
                rows.push(crate::editor_layout::status_line(&row, width));
            }
        }
        if let Some(subagents) = &self.subagents {
            let records = subagents.live_panel_records();
            rows.extend(
                crate::interactive::tasks::render_live_panel(&records, width, true)
                    .into_iter()
                    .map(|row| crate::editor_layout::status_line(&row, width)),
            );
        }
        rows
    }

    /// Draw the prompt frame, keeping a live turn's rows and streamed output in
    /// the right order: streamed lines first, then the turn rows, then the
    /// prompt and its widgets.
    fn draw_draft(
        &mut self,
        text: &str,
        cursor: usize,
        pastes: &Pastes,
        frame: &mut crate::editor_layout::Frame,
        widgets: Option<&crate::editor_layout::Widgets>,
    ) -> std::io::Result<()> {
        if let Some(dialog) = self.dialog.take() {
            let drawn = self.draw_dialog(&dialog, text, cursor, pastes);
            self.dialog = Some(dialog);
            return drawn;
        }
        crate::session_picker::DRAFT_HELD.store(!text.is_empty(), std::sync::atomic::Ordering::SeqCst);
        text.clone_into(&mut self.drawn_draft);
        let width = self.layout_width();
        if self.absorb_turn_output(frame)? {
            let rows = crate::editor_layout::Layout::new(text, cursor, width, pastes).row_count();
            let height = self.layout_viewport_height(rows);
            if let Some(viewport) = &mut self.viewport
                && viewport.draw(self.term.width, height, None, &mut self.paint)?
            {
                *frame = crate::editor_layout::Frame::default();
            }
        }
        let (extra, doc_hit) = self.turn_rows_with_doc_hit(self.box_width(), self.term.height);
        self.doc_panel_hit = doc_hit;
        // An ad counts as seen only when at least half of its card fits on screen.
        let ad_seen = widgets.is_none() && self.freepi_ad_rows.as_ref().is_some_and(|rows| {
            extra.len() + rows.start + rows.len().div_ceil(2) <= self.term.height.saturating_sub(4)
        });
        let widgets = widgets.unwrap_or(&self.widgets);
        let combined;
        let widgets = if extra.is_empty() {
            widgets
        } else {
            combined = widgets.prepend_above(extra);
            &combined
        };
        let frame_border = self.frame_border(text);
        // The prompt draw erases from the cursor down itself.
        self.erase_pending = false;
        frame.narrowed(self.term.width);
        crate::editor_layout::Layout::new(text, cursor, width, pastes).draw(
            text,
            cursor,
            self.box_width(),
            self.term.height,
            widgets,
            self.padding_x,
            frame,
            &mut self.scroll,
            frame_border.as_ref().map(|(start, end)| (start.as_str(), end.as_str())),
            self.viewport.is_some(),
            &mut self.paint,
        )?;
        crate::interactive::transcript::BOX_ROWS.store(frame.rows(), std::sync::atomic::Ordering::Relaxed);
        if ad_seen {
            crate::freepi::ads::banner_drawn();
        }
        if let Some((row, column)) = self
            .viewport
            .as_ref()
            .and_then(crate::editor_viewport::Viewport::search_cursor)
        {
            write!(self.paint, "\x1b[{};{}H", row + 1, column + 1)?;
        }
        self.paint.extend_from_slice(if self.show_hardware_cursor {
            b"\x1b[?25h"
        } else {
            b"\x1b[?25l"
        });
        self.present()
    }

    /// Upstream `ui.setShowHardwareCursor`: the terminal cursor stays parked on
    /// the caret cell after every layout draw; this only shows or hides it.
    pub fn set_show_hardware_cursor(&mut self, show: bool) {
        if self.show_hardware_cursor == show {
            return;
        }
        self.show_hardware_cursor = show;
        let _ = write!(
            self.term.output,
            "{}",
            if show { "\x1b[?25h" } else { "\x1b[?25l" }
        );
        let _ = self.term.output.flush();
    }

    /// Upstream `setCopyOnSelect` on the fullscreen renderer.
    pub fn set_copy_on_select(&mut self, copy: bool) {
        self.copy_on_select = copy;
    }

    /// Upstream `setWheelScrollLines` on the fullscreen renderer.
    pub fn set_wheel_scroll_lines(&mut self, lines: crate::wheel_scroll::WheelScrollLines) {
        self.wheel.set_lines(lines);
    }

    fn set_search_key(&mut self, key: &mut Key, raw: Option<&[u8]>) -> Result<bool, Error> {
        if self.viewport.is_none() || !self.term.is_fullscreen() {
            return Ok(false);
        }
        let binding = |action: &str| raw.is_some_and(|raw| self.term.matches_binding(raw, action));
        let open = self
            .viewport
            .as_ref()
            .is_some_and(|viewport| viewport.search_open());
        let toggle = binding("tui.altScreen.search") || *key == Key::Edit(EditKey::Search);
        if !open {
            if !toggle {
                return Ok(false);
            }
            let (previous, next) = self.term.search_binding_labels();
            if let Some(viewport) = &mut self.viewport {
                viewport.set_search_labels(previous, next);
                viewport.open_search();
            }
            *key = Key::Edit(EditKey::RefreshWidgets);
            return Ok(true);
        }
        if toggle {
            if let Some(viewport) = &mut self.viewport {
                viewport.close_search();
            }
            *key = Key::Edit(EditKey::RefreshWidgets);
            return Ok(true);
        }
        if binding("tui.altScreen.searchClose") || *key == Key::Cancel {
            if let Some(viewport) = &mut self.viewport {
                viewport.close_search();
            }
            *key = Key::Edit(EditKey::RefreshWidgets);
            return Ok(true);
        }
        if binding("tui.altScreen.searchNext") || *key == Key::Enter {
            if let Some(viewport) = &mut self.viewport {
                viewport.search_navigate(true);
            }
            *key = Key::Edit(EditKey::RefreshWidgets);
            return Ok(true);
        }
        if binding("tui.altScreen.searchPrevious") || matches!(key, Key::Edit(EditKey::FollowUp)) {
            if let Some(viewport) = &mut self.viewport {
                viewport.search_navigate(false);
            }
            *key = Key::Edit(EditKey::RefreshWidgets);
            return Ok(true);
        }
        if matches!(key, Key::PageUp | Key::PageDown) {
            let forward = *key == Key::PageDown;
            if let Some(viewport) = &mut self.viewport {
                viewport.search_page(forward);
            }
            *key = Key::Edit(EditKey::RefreshWidgets);
            return Ok(true);
        }
        let Some(viewport) = &mut self.viewport else {
            return Ok(false);
        };
        let handled = match key {
            Key::Paste => {
                let bytes = self.term.paste_bytes()?;
                viewport.search_insert(&Terminal::normalize_paste(&bytes));
                true
            }
            Key::Text(character) => {
                viewport.search_insert(&character.to_string());
                true
            }
            Key::Erase => {
                viewport.search_backspace();
                true
            }
            Key::Delete => {
                viewport.search_delete_forward();
                true
            }
            Key::WordErase => {
                viewport.search_erase_word();
                true
            }
            Key::Clear => {
                viewport.search_clear();
                true
            }
            Key::Edit(EditKey::KillEnd) => {
                viewport.search_kill_end();
                true
            }
            Key::Edit(EditKey::DeleteForward) => {
                viewport.search_delete_forward();
                true
            }
            Key::Edit(EditKey::WordLeft) => {
                viewport.search_word_left();
                true
            }
            Key::Edit(EditKey::WordRight) => {
                viewport.search_word_right();
                true
            }
            Key::Left => {
                viewport.search_move_left();
                true
            }
            Key::Right => {
                viewport.search_move_right();
                true
            }
            Key::Home => {
                viewport.search_home();
                true
            }
            Key::End => {
                viewport.search_end();
                true
            }
            Key::Interrupt
            | Key::Resize
            | Key::Release
            | Key::Eof
            | Key::Mouse(_)
            | Key::Edit(EditKey::RefreshWidgets) => false,
            _ => true,
        };
        if handled {
            if let Some(viewport) = &mut self.viewport {
                viewport.search_touch();
            }
            *key = Key::Edit(EditKey::RefreshWidgets);
        }
        Ok(handled)
    }

    /// Upstream `pendingSelectionAutoScroll`-free subset of the fullscreen mouse
    /// handling: wheel scrolling, search navigation and drag selection.
    /// Returns `true` only when visual state changed and a repaint is needed.
    fn handle_mouse(&mut self, mouse: crate::terminal::Mouse) -> Result<bool, Error> {
        let live_rows = if self.freepi_ad_rows.is_some() {
            self.turn_rows(self.term.width, self.term.height).len()
        } else {
            0
        };
        let Some(viewport) = &mut self.viewport else {
            return Ok(false);
        };
        if viewport.diff_pane_pointer(mouse) {
            return Ok(true);
        }
        let mut changed = false;
        let row = mouse.y;
        let column = mouse.x;
        let vp_height = viewport.height();
        if let (Some(doc_panel), Some((rel_rows, close_cols, row_blocks))) =
            (&self.doc_panel, &self.doc_panel_hit)
        {
            let doc_start = vp_height + rel_rows.start;
            let doc_end = vp_height + rel_rows.end;
            let over_doc = row >= doc_start && row < doc_end;
            let over_close = row == doc_start && close_cols.contains(&column);
            if let Some(direction) = mouse.wheel()
                && over_doc
            {
                let lines = self.wheel.next(direction, wheel_now_millis()) as i64;
                let lines = if mouse.alt() { lines * 5 } else { lines };
                return Ok(doc_panel.scroll_by(
                    i64::from(direction) * lines,
                    self.term.width,
                    self.term.height,
                ));
            }
            if over_close && mouse.left_press() {
                return Ok(doc_panel.close());
            }
            if !mouse.release {
                changed |= doc_panel.set_close_hovered(over_close);
            }
            if over_doc && mouse.left_press() {
                let rel = row.saturating_sub(doc_start);
                let block_idx = row_blocks.get(rel).copied().flatten();
                return Ok(doc_panel.enter_focus(block_idx) || changed);
            }
        }
        if let Some(direction) = mouse.wheel() {
            let lines = self.wheel.next(direction, wheel_now_millis()) as i64;
            let lines = if mouse.alt() { lines * 5 } else { lines };
            viewport.scroll_lines(i64::from(direction) * lines);
            return Ok(true);
        }
        if viewport.search_pointer(mouse.x, mouse.y, mouse.button, mouse.release) {
            viewport.search_touch();
            return Ok(true);
        }
        if viewport.scrollbar_pointer(mouse) {
            return Ok(true);
        }
        if viewport.indicator_pointer(mouse) {
            return Ok(true);
        }
        if mouse.left_press()
            && self.term.is_fullscreen()
            && row + 1 == self.term.height.saturating_sub(self.bottom_margin)
            && crate::background_shells::manager().running_count() > 0
        {
            self.pending_open_shells = true;
            return Ok(true);
        }
        if viewport.is_tool_row_click(mouse) {
            self.pending_tool_toggle = true;
            return Ok(true);
        }
        // Selection only starts on the primary button, like upstream. Other
        // buttons and motion reports without a press are ignored.
        if let Some(ref rel) = self.freepi_ad_rows {
            // A live turn draws its own rows between the transcript and the card.
            let ad_start = vp_height + live_rows + rel.start;
            // Rows that do not fit above the prompt are not drawn.
            let ad_end = vp_height + (live_rows + rel.end).min(self.term.height.saturating_sub(4));
            let over_ad = row >= ad_start && row < ad_end;
            if over_ad && mouse.left_press() {
                if let Some(url) = crate::freepi::ads::active_banner_url() {
                    if crate::freepi::auth::open_browser(&url) {
                        crate::freepi::ads::banner_clicked();
                    }
                }
                if self.freepi_ad_hovered {
                    self.freepi_ad_hovered = false;
                    self.rebuild_widgets();
                    return Ok(true);
                }
                return Ok(changed);
            }
            if !mouse.release && (mouse.button & 32 != 0 || over_ad != self.freepi_ad_hovered) {
                if over_ad != self.freepi_ad_hovered {
                    self.freepi_ad_hovered = over_ad;
                    self.rebuild_widgets();
                    return Ok(true);
                }
            }
        }
        match viewport.media_pointer(mouse) {
            Ok(true) => return Ok(true),
            Err(error) => {
                self.show_status(&crate::interactive::strip_ansi_and_controls(
                    &error.to_string(),
                    false,
                ));
                return Ok(true);
            }
            Ok(false) => {}
        }
        if mouse.left_press() && row < vp_height {
            viewport.start_selection(row, column);
            changed = true;
        } else if viewport.selecting() {
            if mouse.release && matches!(mouse.button & 3, 0 | 3) {
                viewport.release_selection(row, column);
                if self.copy_on_select {
                    viewport.copy_selection();
                }
                changed = true;
            } else if mouse.drag() && mouse.button & 3 == 0 {
                viewport.extend_selection(row, column);
                changed = true;
            }
        }
        if viewport.search_open() && changed {
            viewport.search_touch();
        }
        Ok(changed)
    }

    pub fn viewport_flash_pending(&self) -> Option<std::time::Duration> {
        self.viewport.as_ref().and_then(|v| v.pending_flash_hide())
    }

    pub fn expire_viewport_flashes_if_due(&mut self) -> bool {
        let now = std::time::Instant::now();
        self.viewport
            .as_mut()
            .is_some_and(|v| v.expire_flashes_if_due(now))
    }

    fn layout_width(&self) -> usize {
        crate::editor_layout::metrics(self.box_width(), self.padding_x).2
    }

    /// The width the message box and the rows around it are drawn for. While the window is
    /// being dragged smaller, the terminal wraps every row wider than the window onto a second
    /// one before Typo hears of it, and that pushes rows into the scrollback with each step.
    /// Rows of half the width stay whole; the full width comes back when the size is settled.
    fn box_width(&self) -> usize {
        let width = self.term.width;
        // An extension lays its own message box out for the whole width.
        if self.resized.is_some() && self.viewport.is_none() && self.widgets.editor.is_none() { (width / 2).max(width.min(20)) } else { width }
    }

    pub fn scrolled_transcript(&self) -> Option<Vec<String>> {
        self.viewport.as_ref()?.scrolled_rows()
    }

    pub fn dimensions(&self) -> (usize, usize) {
        (self.term.width, self.term.height)
    }

    pub fn debug_rows(&self, before: &str, after: &str) -> Result<Vec<String>, Error> {
        let text = format!("{before}{after}");
        let layout = crate::editor_layout::Layout::new(
            &text,
            before.len(),
            self.layout_width(),
            &Pastes::default(),
        );
        let mut output = Vec::new();
        let mut scroll = self.scroll;
        layout.draw_contents(
            &text,
            before.len(),
            self.term.width,
            self.term.height,
            &self.widgets,
            self.padding_x,
            &mut scroll,
            self.frame_border(&text)
                .as_ref()
                .map(|(start, end)| (start.as_str(), end.as_str())),
            &mut output,
        )?;
        Ok(String::from_utf8(output)?
            .split("\r\n")
            .map(str::to_owned)
            .collect())
    }

    pub fn model_cycle_label(&self) -> &str {
        self.term.key_label(
            Key::Edit(EditKey::App(EditorEvent::CycleModel(
                crate::model_scope::Direction::Forward,
            ))),
            "Ctrl+P",
        )
    }
    pub fn set_widget_host(&mut self, host: Option<std::sync::Arc<crate::extensions::Host>>) {
        if self
            .widget_host
            .as_ref()
            .zip(host.as_ref())
            .is_some_and(|(a, b)| std::sync::Arc::ptr_eq(a, b))
        {
            return;
        }
        self.header_changed |= self.widget_data["header"].is_array();
        self.widget_host = host;
        self.widget_revision = 0;
        self.widget_data = json::JsonValue::Null;
        self.widgets = Default::default();
    }
    /// The footer of a running turn after `Shift+Tab`; the turn's end rebuilds it.
    pub(crate) fn set_footer_thinking(&mut self, level: &str) {
        if let Some(footer) = &mut self.footer {
            footer.set_thinking(level);
            self.rebuild_widgets();
        }
    }

    pub fn set_footer(&mut self, footer: crate::footer::Footer) {
        self.footer = Some(footer);
        self.rebuild_widgets();
    }

    fn default_footer(&self) -> Vec<String> {
        match (&self.footer, &self.markdown) {
            (Some(footer), Some(theme)) => footer.render_padded(
                self.box_width(),
                self.padding_x,
                theme,
                self.widget_data["status"].as_str(),
            ),
            _ => Vec::new(),
        }
    }

    fn rebuild_widgets(&mut self) {
        let footer = self.default_footer();
        let mut widgets =
            crate::editor_layout::Widgets::new(&self.widget_data, self.box_width(), &footer);
        widgets.title = self.footer.as_ref().and_then(crate::footer::Footer::title);
        if self.footer.as_ref().is_some_and(|f| f.is_freepi()) {
            let (freepi_rows, ad_range) = crate::freepi::ads::render_above_editor_widget(
                self.box_width(),
                self.freepi_ad_hovered,
            );
            self.freepi_ad_rows = ad_range;
            if !freepi_rows.is_empty() {
                widgets = widgets.prepend_above(freepi_rows);
            }
        } else {
            self.freepi_ad_rows = None;
            self.freepi_ad_hovered = false;
        }
        if self.term.is_fullscreen() && self.bottom_margin > 0 && self.term.height >= 12 {
            widgets.append_below_margin(self.bottom_margin.min(2));
        }
        self.widgets = widgets;
    }

    fn refresh_widgets(&mut self) -> bool {
        let mut changed = false;
        let freepi_rev = crate::freepi::ui_revision();
        if freepi_rev != self.freepi_ui_revision {
            self.freepi_ui_revision = freepi_rev;
            self.header_changed = true;
            changed = true;
        }
        if let Some((revision, data)) = self
            .widget_host
            .as_ref()
            .and_then(|host| host.widget_layout(self.widget_revision))
        {
            self.widget_revision = revision;
            self.header_changed |= self.widget_data["header"] != data["header"];
            self.widget_data = data;
            changed = true;
        }
        if changed {
            self.rebuild_widgets();
        }
        changed
    }
    pub fn sync_header(&mut self) -> bool {
        self.refresh_widgets();
        std::mem::take(&mut self.header_changed)
    }
    pub fn update_header(&mut self, messages: Vec<(bool, String)>) -> Result<(), Error> {
        if self.viewport.is_some() {
            let height = self.viewport_height(1);
            if let Some(viewport) = &mut self.viewport {
                viewport.replace_messages(messages);
                viewport.draw(self.term.width, height, None, &mut self.paint)?;
            }
            Ok(self.present()?)
        } else {
            self.redraw_transcript(messages)
        }
    }
    pub fn set_scrollbar(
        &mut self,
        scrollbar: crate::editor_viewport::Scrollbar,
        styles: crate::editor_viewport::ScrollbarStyles,
    ) {
        self.scrollbar = scrollbar;
        self.scrollbar_styles = styles;
        if let Some(viewport) = &mut self.viewport {
            viewport.set_scrollbar(scrollbar);
            viewport.set_styles(self.scrollbar_styles.clone());
        }
    }
    pub fn set_search_styles(&mut self, styles: crate::editor_viewport::SearchStyles) {
        self.search_styles = styles;
        if let Some(viewport) = &mut self.viewport {
            viewport.set_search_styles(self.search_styles.clone());
        }
    }
    fn sync_search_labels(&self, viewport: &mut crate::editor_viewport::Viewport) {
        let (previous, next) = self.term.search_binding_labels();
        viewport.set_search_labels(previous, next);
    }
    pub fn viewport_hide_pending(&self) -> Option<std::time::Duration> {
        self.viewport.as_ref().and_then(|v| v.pending_hide())
    }
    pub fn hide_viewport_scrollbar_if_due(&mut self) -> bool {
        self.viewport
            .as_mut()
            .is_some_and(|v| v.hide_scrollbar_if_due(std::time::Instant::now()))
    }
    fn viewport_height(&self, editor_rows: usize) -> usize {
        // A live turn draws its own rows between the transcript and the prompt.
        let turn_rows = self.turn_rows(self.term.width, self.term.height).len();
        self.term
            .height
            .saturating_sub(2 + editor_rows + turn_rows + self.widgets.height(self.term.height))
            .max(1)
    }
    fn layout_viewport_height(&self, rows: usize) -> usize {
        let limit = self
            .term
            .height
            .saturating_sub(3 + self.widgets.height(self.term.height))
            .max(1);
        self.viewport_height(
            rows.min(limit)
                .min(crate::editor_layout::max_visible_lines(self.term.height)),
        )
    }

    pub fn show_initial_transcript(&mut self, messages: Vec<(bool, String)>) -> Result<(), Error> {
        // On the alternate screen the prompt box is appended right below the
        // transcript, so a viewport taller than the draw loop will use pushes
        // the box past the last row: its line feeds scroll the frame, cutting
        // off the top rows and shifting mouse coordinates until the next
        // repaint. Inline mode appends the box on purpose and keeps its height.
        let initial_height = if self.term.is_fullscreen() {
            self.viewport_height(1)
        } else {
            self.term.height.saturating_sub(1)
        };
        self.take_erase();
        let mut viewport = crate::editor_viewport::Viewport::new(
            messages,
            self.scrollbar,
            self.scrollbar_styles.clone(),
            self.term.is_fullscreen(),
        )
        .show_initial(self.term.width, initial_height, &mut self.paint)?;
        self.present()?;
        viewport.set_search_styles(self.search_styles.clone());
        self.sync_search_labels(&mut viewport);
        self.viewport = Some(viewport);
        self.viewport_pending = self.term.is_fullscreen();
        Ok(())
    }

    /// A dialog is open and the terminal has a new size: give it the latest messages
    /// wrapped for that size, to show below its box.
    fn rewrap_under_dialog(&self, painted_for: &mut (usize, usize)) {
        let size = self.term.size_now();
        if size != *painted_for && self.viewport.is_some() {
            *painted_for = size;
            crate::modal::set_backdrop(size, self.under_dialog()(size));
        }
    }

    /// Draws the latest messages, the message box and the footer for any terminal size,
    /// to stay in view below a dialog.
    fn under_dialog(&self) -> impl Fn((usize, usize)) -> crate::modal::Under + Send + use<> {
        let viewport = self.viewport.as_ref().map(|v| v.recent());
        let footer = self.footer.clone();
        let theme = self.markdown.clone();
        let data = self.widget_data.to_string();
        let draft = self.drawn_draft.clone();
        let border = self.frame_border(&draft);
        let padding = self.padding_x;
        move |(width, height)| {
            let data = json::parse(&data).unwrap_or(json::JsonValue::Null);
            let default = match (&footer, &theme) {
                (Some(footer), Some(theme)) => footer.render_padded(width, padding, theme, data["status"].as_str()),
                _ => Vec::new(),
            };
            let columns = crate::editor_layout::metrics(width, padding).2;
            let mut drawn = Vec::new();
            let mut none = crate::editor_layout::Widgets::new(&json::JsonValue::Null, width, &[]);
            none.title = footer.as_ref().and_then(crate::footer::Footer::title);
            let pastes = Pastes::default();
            // Writing to a `Vec` cannot fail.
            let _ = crate::editor_layout::Layout::new(&draft, draft.len(), columns, &pastes).draw_contents(
                &draft,
                draft.len(),
                width,
                height,
                &none,
                padding,
                &mut 0,
                border.as_ref().map(|(start, end)| (start.as_str(), end.as_str())),
                &mut drawn,
            );
            crate::modal::Under {
                chat: viewport.as_ref().map(|v| v.tail(width, height)).unwrap_or_default(),
                message_box: String::from_utf8_lossy(&drawn).lines().map(str::to_owned).collect(),
                footer: crate::editor_layout::Widgets::new(&data, width, &default).below().to_vec(),
            }
        }
    }

    pub fn mark_viewport_dirty(&mut self) {
        self.term.refresh_dimensions();
        if let Some(viewport) = &mut self.viewport {
            viewport.mark_dirty();
        }
        self.viewport_pending = self.term.is_fullscreen();
    }

    /// `redraw_transcript` for the same session and branch (after a dialog closed):
    /// command notices shown before it stay on screen.
    pub fn redraw_transcript_keeping_notes(&mut self, messages: Vec<(bool, String)>) -> Result<(), Error> {
        if let Some(viewport) = &mut self.viewport {
            viewport.keep_notes = true;
        }
        self.redraw_transcript(messages)
    }
    /// [`Self::redraw_transcript_keeping_notes`] after the theme changed.
    pub fn redraw_transcript_in_new_theme(&mut self, messages: Vec<(bool, String)>) -> Result<(), Error> {
        if let Some(viewport) = &mut self.viewport {
            viewport.uncolour_notes();
        }
        self.redraw_transcript(messages)
    }
    pub fn redraw_transcript(&mut self, messages: Vec<(bool, String)>) -> Result<(), Error> {
        self.term.refresh_dimensions();
        self.widgets.suggestions.clear();
        if let Some(host) = &self.widget_host {
            self.last_display = host.transcript_display.lock().unwrap().clone();
        }
        if self.viewport.is_none() {
            return self.show_initial_transcript(messages);
        }
        self.set_transcript(messages);
        if self.term.is_fullscreen() {
            self.viewport_pending = true;
        } else {
            let height = self.viewport_height(1);
            if let Some(viewport) = &mut self.viewport {
                viewport.draw(self.term.width, height, None, &mut self.paint)?;
            }
            self.present()?;
        }
        Ok(())
    }
    /// Typo's own change to how replies are drawn, made before a turn, needs no redraw after it:
    /// that redraw would drop a message that was not sent, and why.
    pub(crate) fn sync_display(&mut self) {
        if let Some(host) = &self.widget_host {
            self.last_display = host.transcript_display.lock().unwrap().clone();
        }
    }
    pub fn replace_header(&mut self, messages: Vec<(bool, String)>) {
        if let Some(viewport) = &mut self.viewport {
            viewport.keep_notes = true;
            viewport.replace_messages(messages);
        }
    }
    pub fn set_transcript(&mut self, messages: Vec<(bool, String)>) {
        if let Some(viewport) = &mut self.viewport {
            viewport.replace_messages(messages);
        } else {
            let mut viewport = crate::editor_viewport::Viewport::new(
                messages,
                self.scrollbar,
                self.scrollbar_styles.clone(),
                self.term.is_fullscreen(),
            );
            viewport.set_search_styles(self.search_styles.clone());
            self.sync_search_labels(&mut viewport);
            self.viewport = Some(viewport);
        }
    }

    pub fn set_shortcuts(&mut self, shortcuts: &[json::JsonValue]) {
        self.term.set_shortcuts(shortcuts);
    }

    /// Border for the current prompt: bash-mode color when starting with `!`,
    /// distinct FreePi lavender when connected to a FreePi provider, or the
    /// standard theme border in normal (own-provider) mode.
    fn frame_border(&self, text: &str) -> Option<(String, String)> {
        let base = self.border_color.as_ref()?;
        if text.starts_with('!') {
            return Some(crate::canvas::bash_border_pair().unwrap_or_else(|| base.clone()));
        }
        if self.footer.as_ref().is_some_and(|f| f.is_freepi())
            && std::env::var_os("NO_COLOR").is_none()
        {
            return Some((crate::canvas::fg_color([167, 152, 226]), "\x1b[39m".to_owned()));
        }
        Some(base.clone())
    }

    /// Override the focused/unfocused border colors used by the editor frame.
    pub fn set_border_color(&mut self, color: Option<(String, String)>) {
        self.border_color = color;
    }
    pub fn hotkeys_text(&self) -> String {
        self.term.hotkeys_text()
    }
    pub fn reload_bindings(&mut self) {
        self.term.reload_bindings();
        if let Some(viewport) = &mut self.viewport {
            let (previous, next) = self.term.search_binding_labels();
            viewport.set_search_labels(previous, next);
        }
    }

    pub fn add_history(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() || self.history.back().is_some_and(|last| last == text) {
            return;
        }
        if self.history.len() == 100 {
            self.history.pop_front();
        }
        self.history.push_back(text.to_owned());
    }

    /// Make `text` the entry the next ↑ finds, also for a box already open over a reply.
    pub(crate) fn recall_next(&mut self, text: &str) {
        self.add_history(text);
        if let Some(state) = &mut self.continued_input {
            state.history_index = self.history.len();
        }
    }

    pub fn read(
        &mut self,
        changes: Vec<EditorChange>,
        external_editor: &str,
        shutdown_requested: impl Fn() -> bool,
        warm_status: impl Fn() -> (bool, bool),
        idle: Option<crate::idle_compaction::Window>,
        on_event: impl FnMut(&mut Self, EditorEvent, String, String) -> Vec<EditorChange>,
    ) -> Result<Option<String>, Error> {
        crate::modal::set_backdrop_source(None);
        crate::modal::drop_backdrop();
        let line = self.read_prompt(changes, external_editor, shutdown_requested, warm_status, idle, on_event);
        // A command may open a dialog before the editor reads keys again: a resize must
        // still find the chat, the message box and the footer to draw under it.
        self.drawn_draft.clear();
        if self.viewport.is_some() {
            crate::modal::set_backdrop_source(Some(Box::new(self.under_dialog())));
        }
        line
    }

    fn read_prompt(
        &mut self,
        changes: Vec<EditorChange>,
        external_editor: &str,
        shutdown_requested: impl Fn() -> bool,
        warm_status: impl Fn() -> (bool, bool),
        mut idle: Option<crate::idle_compaction::Window>,
        mut on_event: impl FnMut(&mut Self, EditorEvent, String, String) -> Vec<EditorChange>,
    ) -> Result<Option<String>, Error> {
        use std::time::{Duration, Instant};
        let branch_interval = Duration::from_secs(1);
        let mut next_branch_check = Instant::now() + branch_interval;
        let mut next_cron_check = Instant::now();
        let mut next_binary_check = Instant::now();
        let mut next_update_check = Instant::now() + Duration::from_secs(1);
        let mut binary_settle = crate::hot_reload::BinarySettle::new();
        // The terminal size the conversation below an open dialog was last wrapped for.
        let mut painted_for = (self.term.width, self.term.height);
        self.read_with(
            changes,
            external_editor,
            false,
            |editor, event, before, after| Ok(on_event(editor, event, before, after)),
            |editor| loop {
                if shutdown_requested() {
                    return Ok(Key::Eof);
                }
                // A background agent's approval owns the screen: draw nothing over it,
                // then repaint once.
                if editor.turn.is_none() && crate::working_indicator::open_dialogs() > 0 {
                    let mut painted_for = (editor.term.width, editor.term.height);
                    while crate::working_indicator::open_dialogs() > 0 && !shutdown_requested() {
                        editor.rewrap_under_dialog(&mut painted_for);
                        std::thread::sleep(std::time::Duration::from_millis(20));
                    }
                    crate::modal::drop_backdrop();
                    editor.mark_viewport_dirty();
                    return Ok(Key::Edit(EditKey::RefreshWidgets));
                }
                // What was typed while an approval was open goes into the draft first.
                if crate::working_indicator::open_dialogs() == 0 {
                    painted_for = (editor.term.width, editor.term.height);
                    let kept = crate::session_picker::take_kept_keys();
                    editor.term.replay_component_input(kept);
                }
                if let Some(turn) = editor.turn.clone() {
                    if turn.finished() {
                        return Ok(Key::Eof);
                    }
                    if crate::freepi::rooms::active() {
                        // Reject new prompts while busy, but process a Telegram
                        // stop even when a local approval dialog owns the TTY.
                        for notice in crate::freepi::rooms::poll(false) {
                            if notice == crate::freepi::rooms::Notice::StopTurn {
                                turn.stop_from_remote();
                            } else if editor.room_notices.len() < 32 {
                                editor.room_notices.push(notice);
                            }
                        }
                    }
                    // An extension dialog reads the console itself; stay out of
                    // its way until it closes, then repaint once.
                    if turn.blocked() {
                        editor.rewrap_under_dialog(&mut painted_for);
                        std::thread::sleep(std::time::Duration::from_millis(20));
                        if !turn.blocked() {
                            crate::modal::drop_backdrop();
                            painted_for = (editor.term.width, editor.term.height);
                            editor.mark_viewport_dirty();
                            return Ok(Key::Edit(EditKey::RefreshWidgets));
                        }
                        continue;
                    }
                    if turn.needs_redraw() {
                        // A fast continuous stream must still yield to a pending
                        // key before requesting another frame.
                        if let Some(key) = editor.term.poll_key()? {
                            editor.last_input = Instant::now();
                            return Ok(turn.intercept(key));
                        }
                        return Ok(Key::Edit(EditKey::RefreshWidgets));
                    }
                }
                if editor.resized.is_some_and(|at| at.elapsed() >= Duration::from_secs(1)) {
                    editor.resized = None;
                    editor.rebuild_widgets();
                    return Ok(Key::Edit(EditKey::RefreshWidgets));
                }
                if editor.hide_viewport_scrollbar_if_due() {
                    return Ok(Key::Edit(EditKey::RefreshWidgets));
                }
                if editor.expire_viewport_flashes_if_due() {
                    return Ok(Key::Edit(EditKey::RefreshWidgets));
                }
                if crate::audio_card::tick()
                    && let Some(viewport) = &mut editor.viewport
                {
                    viewport.refresh_audio();
                    return Ok(Key::Edit(EditKey::RefreshWidgets));
                }
                if editor.turn.is_none()
                    && (crate::freepi::rooms::active() || !editor.room_notices.is_empty())
                {
                    editor.room_notices.extend(crate::freepi::rooms::poll(true));
                    if !editor.room_notices.is_empty() {
                        return Ok(Key::Edit(EditKey::App(EditorEvent::RoomActivity)));
                    }
                }
                if editor.turn.is_none() && crate::freepi::dream::ready() {
                    return Ok(Key::Edit(EditKey::App(EditorEvent::DreamActivity)));
                }
                if editor.turn.is_none() && crate::freepi::video_notify::active() {
                    let completed = crate::freepi::video_notify::drain();
                    if !completed.is_empty() {
                        for (cwd, id, result) in completed {
                            let summary = result["content"][0]["text"]
                                .as_str()
                                .unwrap_or("Check video status with resume_video.");
                            let card = if std::env::current_dir().is_ok_and(|dir| dir == cwd) {
                                crate::media::tool_card(
                                    "resume_video",
                                    &result,
                                    &id,
                                    editor.media_images,
                                    editor.term.is_fullscreen(),
                                    editor.term.width,
                                )
                            } else {
                                None
                            };
                            editor.show_status_later(&card.unwrap_or_else(|| {
                                format!(
                                    "Video {id} · {}",
                                    crate::interactive::strip_ansi_and_controls(summary, true)
                                )
                            }));
                        }
                        return Ok(Key::Edit(EditKey::RefreshWidgets));
                    }
                }
                // The footer's rows are kept between frames: during a turn, rebuild them when
                // an agent starts or stops, so its count matches the panel.
                if editor.turn.is_some()
                    && let Some(working) = editor.subagents.as_ref().map(|s| s.working_count())
                    && std::mem::replace(&mut editor.shown_working, working) != working
                {
                    editor.rebuild_widgets();
                    return Ok(Key::Edit(EditKey::RefreshWidgets));
                }
                let mut idle_subagent_active = false;
                if editor.turn.is_none()
                    && let Some(aside) = &editor.aside
                    && aside.take_dirty()
                {
                    return Ok(Key::Edit(EditKey::RefreshWidgets));
                }
                if editor.turn.is_none()
                    && let Some(doc_panel) = &editor.doc_panel
                {
                    if doc_panel.take_dirty() {
                        return Ok(Key::Edit(EditKey::RefreshWidgets));
                    }
                    if doc_panel.has_replying() {
                        idle_subagent_active = true;
                        if Instant::now() >= editor.next_subagent_frame {
                            editor.next_subagent_frame =
                                Instant::now() + Duration::from_millis(120);
                            return Ok(Key::Edit(EditKey::RefreshWidgets));
                        }
                    }
                }
                if editor.turn.is_none()
                    && let Some(subagents) = &editor.subagents
                {
                    let fp = subagents.live_panel_fingerprint();
                    let changed = fp != editor.last_subagent_fp;
                    idle_subagent_active |= fp.0 > 0 || fp.1 > 0;
                    if changed {
                        editor.last_subagent_fp = fp;
                        // The footer counts agents too: rebuild it so it matches the panel.
                        editor.rebuild_widgets();
                        editor.next_subagent_frame =
                            Instant::now() + Duration::from_millis(120);
                        return Ok(Key::Edit(EditKey::RefreshWidgets));
                    }
                    if fp.0 > 0 && Instant::now() >= editor.next_subagent_frame {
                        editor.next_subagent_frame =
                            Instant::now() + Duration::from_millis(120);
                        if let Some(key) = editor.term.poll_key()? {
                            editor.last_input = Instant::now();
                            return Ok(key);
                        }
                        return Ok(Key::Edit(EditKey::RefreshWidgets));
                    }
                }
                if editor.turn.is_none() && editor.note_agent_messages() {
                    return Ok(Key::Edit(EditKey::RefreshWidgets));
                }
                if editor.stop_agents_offered.is_some_and(|at| at.elapsed() >= ESC_CONFIRM) {
                    editor.withdraw_stop_offer();
                    return Ok(Key::Edit(EditKey::RefreshWidgets));
                }
                if editor.turn.is_none()
                    && let Some(notice) = editor
                        .subagents
                        .as_ref()
                        .and_then(|subagents| subagents.take_finished_notice())
                {
                    editor.show_status_later(&notice);
                    return Ok(Key::Edit(EditKey::RefreshWidgets));
                }
                if editor.turn.is_none()
                    && let Some(notice) =
                        crate::background_shells::manager().take_finished_notice()
                {
                    // The footer still counts it until it is rebuilt.
                    editor.rebuild_widgets();
                    editor.show_status_later(&notice);
                    return Ok(Key::Edit(EditKey::RefreshWidgets));
                }
                // The live handler cannot rebuild from the agent until it settles.
                if editor.turn.is_none() && let Some(host) = &editor.widget_host {
                    let display = host.transcript_display.lock().unwrap();
                    if *display != editor.last_display {
                        editor.last_display = display.clone();
                        return Ok(Key::Edit(EditKey::App(EditorEvent::RefreshTranscript)));
                    }
                }
                let watch_branch = editor
                    .footer
                    .as_ref()
                    .is_some_and(crate::footer::Footer::watches_branch);
                if watch_branch && Instant::now() >= next_branch_check {
                    next_branch_check = Instant::now() + branch_interval;
                    if editor
                        .footer
                        .as_mut()
                        .is_some_and(crate::footer::Footer::refresh_branch)
                    {
                        editor.rebuild_widgets();
                        return Ok(Key::Edit(EditKey::RefreshWidgets));
                    }
                }
                if editor.turn.is_none()
                    && editor.binary_watch.is_some()
                    && Instant::now() >= next_binary_check
                {
                    next_binary_check = Instant::now() + Duration::from_millis(500);
                    if editor
                        .binary_watch
                        .as_ref()
                        .is_some_and(|watched| binary_settle.settled(watched))
                    {
                        return Ok(Key::Edit(EditKey::AutoReload));
                    }
                }
                if editor.turn.is_none()
                    && !editor.update_notified
                    && crate::auto_update::active()
                    && Instant::now() >= next_update_check
                {
                    next_update_check = Instant::now() + Duration::from_secs(1);
                    if crate::auto_update::notice_pending()
                        || crate::hot_reload::newer_binary(editor.exe_fingerprint.as_ref(), false).is_some()
                    {
                        editor.update_notified = true;
                        return Ok(Key::Edit(EditKey::App(EditorEvent::UpdateReady)));
                    }
                }
                let widgets_changed = editor.refresh_widgets();
                if editor.turn.is_none() && std::mem::take(&mut editor.header_changed) {
                    return Ok(Key::Edit(EditKey::App(EditorEvent::RefreshHeader)));
                }
                if widgets_changed {
                    return Ok(Key::Edit(EditKey::RefreshWidgets));
                }
                let (warming, pending) = warm_status();
                if pending {
                    return Ok(Key::Edit(EditKey::App(EditorEvent::CacheWarmed)));
                }
                if let Some(window) = idle {
                    let now = crate::session::millis();
                    if window.expired(now) {
                        idle = None;
                    } else if window.ready(now, editor.last_input.elapsed().as_millis() as u64) {
                        // Give physical input priority over background work.
                        if let Some(key) = editor.term.poll_key()? {
                            editor.last_input = Instant::now();
                            return Ok(key);
                        }
                        idle = None;
                        return Ok(Key::Edit(EditKey::App(EditorEvent::IdleCompaction)));
                    }
                }
                let has_crons = editor
                    .crons
                    .as_ref()
                    .is_some_and(|c| !c.lock().unwrap().is_empty());
                if editor.turn.is_none()
                    && has_crons
                    && Instant::now() >= next_cron_check
                {
                    next_cron_check = Instant::now() + Duration::from_millis(500);
                    if let Some(key) = editor.term.poll_key()? {
                        editor.last_input = Instant::now();
                        return Ok(key);
                    }
                    if editor
                        .crons
                        .as_ref()
                        .is_some_and(|c| c.lock().unwrap().has_due(crate::session::millis()))
                    {
                        return Ok(Key::Edit(EditKey::RefreshWidgets));
                    }
                }
                let interval = if editor.completion_pending {
                    Duration::from_millis(20)
                } else if editor.turn.is_some()
                    || editor.resized.is_some()
                    || editor.widget_host.is_some()
                    || warming
                    || idle_subagent_active
                    || editor.aside.as_ref().is_some_and(|a| a.is_busy())
                    || crate::audio_card::running()
                    || editor.viewport_hide_pending().is_some()
                    || editor.viewport_flash_pending().is_some()
                {
                    Duration::from_millis(80)
                } else if has_crons
                    || idle.is_some()
                    || crate::freepi::rooms::active()
                    || crate::freepi::video_notify::active()
                    || crate::freepi::dream::active()
                    || editor.binary_watch.is_some()
                    || (crate::auto_update::active() && !editor.update_notified)
                {
                    Duration::from_millis(500)
                } else if watch_branch {
                    next_branch_check.saturating_duration_since(Instant::now())
                } else {
                    let key = editor.term.key()?;
                    editor.last_input = Instant::now();
                    return Ok(key);
                };
                if let Some(key) = editor.term.wait_key(interval)? {
                    editor.last_input = Instant::now();
                    return Ok(match &editor.turn {
                        Some(turn) => turn.intercept(key),
                        None => key,
                    });
                }
                if editor.completion_pending {
                    return Ok(Key::Edit(EditKey::RefreshWidgets));
                }
            },
        )
    }

    pub fn read_dialog(
        request: &json::JsonValue,
        mut next_key: impl FnMut(&mut Terminal) -> Result<Key, Error>,
    ) -> Result<Option<String>, Error> {
        let input = request["method"] == "input";
        let mut editor = Self::open(if input {
            crate::terminal::Mode::DialogInput
        } else {
            crate::terminal::Mode::DialogEditor
        })?;
        let title: String = request["title"]
            .as_str()
            .unwrap_or("")
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let mut prefill = request["prefill"]
            .as_str()
            .unwrap_or("")
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\t', "    ");
        prefill.retain(|c| c == '\n' || !c.is_control());
        let description = request["description"].as_str().unwrap_or("").to_owned();
        editor.dialog = Some((title, description, input));
        editor.read_with(
            vec![EditorChange::Set(prefill)],
            request["externalEditor"].as_str().unwrap_or("nano"),
            input,
            |editor, _, _, _| {
                // An external editor may have left its own screen behind.
                write!(editor.term.output, "{}", crate::canvas::clear_screen_seq())?;
                crate::modal::forget();
                Ok(Vec::new())
            },
            |editor| loop {
                match next_key(&mut editor.term)? {
                    Key::Cancel | Key::Interrupt => return Ok(Key::Eof),
                    Key::Edit(EditKey::App(_)) => continue,
                    Key::Edit(EditKey::External) if input => continue,
                    Key::Edit(EditKey::Newline) if input => continue,
                    Key::Delete if input => return Ok(Key::Edit(EditKey::DeleteForward)),
                    key => return Ok(key),
                }
            },
        )
    }

    fn read_with(
        &mut self,
        changes: Vec<EditorChange>,
        external_editor: &str,
        single_line: bool,
        mut on_event: impl FnMut(
            &mut Self,
            EditorEvent,
            String,
            String,
        ) -> Result<Vec<EditorChange>, Error>,
        mut next_key: impl FnMut(&mut Self) -> Result<Key, Error>,
    ) -> Result<Option<String>, Error> {
        crate::terminal::ParentTerminal::capture().publish();
        let EditingState {
            mut before,
            mut after,
            mut pastes,
            mut undo,
            mut action,
            mut preferred,
            mut jump_forward,
            history_draft: mut draft,
            history_index: mut index,
            mut menu,
        } = self
            .continued_input
            .take()
            .unwrap_or_else(|| EditingState::new(self.history.len()));
        pastes.1 = self.freepi_mode;
        #[cfg(test)]
        if self.suite.is_some() {
            menu.set_virtual_clock();
        }
        if let Some(provider) = self.autocomplete_provider.clone() {
            menu.set_provider(provider);
        }
        let mut frame = crate::editor_layout::Frame::default();
        let mut synced_editor_text: Option<String> = None;
        self.widgets.suggestions = menu.rows(&self.commands, self.layout_width() + 1, self.term.height);
        if changes
            .iter()
            .any(|change| matches!(change, EditorChange::Set(_)))
        {
            self.scroll = 0;
        }
        apply_changes(changes, &mut before, &mut after, &mut pastes, &mut undo);
        self.refresh_widgets();
        let text = format!("{before}{after}");
        // Draw before waiting for input: a finished turn may have left lines in
        // the view, and the footer and extension widgets can change after the
        // initial history draw, before the first mouse event. Otherwise leave
        // the screen alone, so output from a local command stays visible.
        if std::mem::take(&mut self.viewport_pending) {
            let layout = crate::editor_layout::Layout::new(
                &text,
                before.len(),
                self.layout_width(),
                &pastes,
            );
            let height = self.layout_viewport_height(layout.row_count());
            // Joins the prompt's frame: `draw_draft` presents both together.
            if let Some(viewport) = &mut self.viewport {
                viewport.draw(self.term.width, height, None, &mut self.paint)?;
            }
        }
        self.draw_draft(&text, before.len(), &pastes, &mut frame, None)?;
        loop {
            self.term.menu_visible = menu.visible();
            self.completion_pending = menu.pending();
            if let Some(turn) = self.turn.clone() {
                // Extension draft edits and the cursor stay live mid-turn.
                let changes = turn.sync_draft(pastes.expand(&before), pastes.expand(&after));
                if !changes.is_empty() {
                    apply_changes(changes, &mut before, &mut after, &mut pastes, &mut undo);
                    index = self.history.len();
                    preferred = None;
                }
            }
            let mut captured_paste = None;
            self.term.editor_input = self.widgets.editor.as_ref().map(|_| Vec::new());
            // Windows console output uses buffered stdout.
            self.term.output.flush()?;
            let _ = self.term.take_last_raw();
            #[cfg(test)]
            let suite_command = self
                .suite
                .as_mut()
                .and_then(|suite| suite.commands.pop_front());
            #[cfg(test)]
            let mut suite_control = false;
            #[cfg(test)]
            let mut key = if let Some(command) = suite_command {
                suite_control = !matches!(command, SuiteCommand::ReadKey(_));
                match command {
                    SuiteCommand::Set(text) => {
                        apply_changes(
                            vec![EditorChange::Set(text)],
                            &mut before,
                            &mut after,
                            &mut pastes,
                            &mut undo,
                        );
                        index = self.history.len();
                        preferred = None;
                        jump_forward = None;
                        action = Action::Other;
                        self.scroll = 0;
                        Key::Ignore
                    }
                    SuiteCommand::Padding(padding) => {
                        self.padding_x = padding;
                        Key::Ignore
                    }
                    SuiteCommand::Width(width) => {
                        self.term.width = width;
                        Key::Ignore
                    }
                    SuiteCommand::Height(height) => {
                        self.term.height = height;
                        Key::Ignore
                    }
                    SuiteCommand::BorderColor(color) => {
                        self.set_border_color(color);
                        Key::Ignore
                    }
                    SuiteCommand::Provider(provider) => {
                        self.set_autocomplete_provider(provider);
                        menu.set_provider(self.autocomplete_provider.clone().unwrap());
                        Key::Ignore
                    }
                    SuiteCommand::Tick(milliseconds) => {
                        menu.tick(milliseconds, &self.widget_data)?;
                        if menu.should_apply() {
                            undo.push((
                                before.clone(),
                                after.clone(),
                                PasteUndo::Truncate(pastes.0.len()),
                            ));
                            menu.apply(&self.commands, &mut before, &mut after)?;
                            menu.dismiss();
                            action = Action::Other;
                        }
                        self.widgets.suggestions =
                            menu.rows(&self.commands, self.layout_width() + 1, self.term.height);
                        Key::Ignore
                    }
                    SuiteCommand::History(text) => {
                        self.add_history(&text);
                        index = self.history.len();
                        Key::Ignore
                    }
                    SuiteCommand::Reset {
                        width,
                        height,
                        padding,
                    } => {
                        before.clear();
                        after.clear();
                        pastes = Pastes::default();
                        undo.clear();
                        index = 0;
                        preferred = None;
                        jump_forward = None;
                        action = Action::Other;
                        self.term.width = width;
                        self.term.height = height;
                        self.padding_x = padding;
                        self.history.clear();
                        self.kills.clear();
                        self.scroll = 0;
                        self.viewport = None;
                        self.widgets = Default::default();
                        self.widget_data = json::JsonValue::Null;
                        self.completion_pending = false;
                        self.autocomplete_provider = None;
                        menu.clear_provider();
                        Key::Ignore
                    }
                    SuiteCommand::Observe(kind) => {
                        self.suite_snapshot(
                            kind,
                            menu.visible(),
                            &format!("{before}{after}"),
                            before.len(),
                            &pastes,
                        );
                        Key::Ignore
                    }
                    SuiteCommand::InsertText(text) => {
                        menu.dismiss();
                        if !text.is_empty() {
                            undo.push((
                                before.clone(),
                                after.clone(),
                                PasteUndo::Truncate(pastes.0.len()),
                            ));
                            action = Action::Other;
                            index = self.history.len();
                            before.push_str(&normalize_editor_text(text));
                        }
                        Key::Ignore
                    }
                    SuiteCommand::ReadKey(bytes) => {
                        self.term.replay_component_input(bytes);
                        next_key(self)?
                    }
                }
            } else {
                next_key(self)?
            };
            #[cfg(not(test))]
            let mut key = next_key(self)?;
            // Development hot-reload: with an empty prompt, a rebuilt program is switched to
            // as if `/reload` had been typed. A draft is never discarded; this retries until
            // the prompt is empty.
            if key == Key::Edit(EditKey::AutoReload) {
                if !before.is_empty() || !after.is_empty() {
                    continue;
                }
                self.binary_watch = crate::hot_reload::BinaryFingerprint::capture_current();
                before = "/reload".to_owned();
                key = Key::Enter;
            }
            #[cfg(test)]
            if key == Key::Ignore && suite_control {
                // Suite bookkeeping is not an editing action. In particular an
                // observation step must not break kill accumulation or an
                // active yank chain.
                continue;
            }
            let last_raw = self.term.take_last_raw();
            let raw = self.term.editor_input.take();
            // Also for a request made in the panel: it is sent first, and the draft stays.
            if key == Key::Eof
                && (self.turn.as_ref().is_some_and(|turn| turn.finished()) || self.turn.is_none() && crate::interactive::panel::asked())
            {
                self.release_turn_frame(&frame)?;
                self.continued_input = Some(EditingState {
                    before,
                    after,
                    pastes,
                    undo,
                    action,
                    preferred,
                    jump_forward,
                    history_draft: draft,
                    history_index: index,
                    menu,
                });
                return Ok(None);
            }
            let search_handled = self.set_search_key(&mut key, last_raw.as_deref())?;
            if !search_handled
                && let Some(host) = self.widget_host.clone()
                && self.widgets.editor.is_some()
            {
                let text = pastes.expand(&format!("{before}{after}"));
                let mut data = raw.unwrap_or_default();
                if key == Key::Paste {
                    let bytes = self.term.paste_bytes()?;
                    captured_paste = Some(Terminal::normalize_paste(&bytes));
                    data.extend(bytes);
                    data.extend_from_slice(b"\x1b[201~");
                }
                let input = (!data.is_empty()).then(|| String::from_utf8_lossy(&data));
                if input.is_some() || synced_editor_text.as_ref() != Some(&text) {
                    let reply = host.editor_event(&text, input.as_deref())?;
                    self.refresh_widgets();
                    if let Some(submit) = reply["submit"].as_str() {
                        self.add_history(submit);
                        self.finish_prompt(&frame, submit)?;
                        self.scroll = 0;
                        return Ok(Some(submit.to_owned()));
                    }
                    if let Some(updated) = reply["text"].as_str()
                        && updated != text
                    {
                        before = updated.to_owned();
                        after.clear();
                    }
                    synced_editor_text = Some(reply["text"].as_str().unwrap_or(&text).to_owned());
                    if input.is_some() && reply["native"] != true {
                        self.term.menu_action = None;
                        key = Key::Edit(EditKey::RefreshWidgets);
                    }
                }
            } else {
                synced_editor_text = None;
            }
            if key == Key::Release {
                continue;
            }

            if let Some(menu_action) = self.term.menu_action.take() {
                match menu_action {
                    Key::Up | Key::Down => {
                        menu.navigate(matches!(menu_action, Key::Up));
                        key = Key::Edit(EditKey::RefreshWidgets);
                    }
                    Key::Enter if key == Key::Enter && menu.guesses(&before) => menu.dismiss(),
                    Key::Scope | Key::Enter => {
                        undo.push((
                            before.clone(),
                            after.clone(),
                            PasteUndo::Truncate(pastes.0.len()),
                        ));
                        let submit = menu.submit_after_apply(&before);
                        menu.apply(&self.commands, &mut before, &mut after)?;
                        menu.dismiss();
                        // A completion ends the yank chain and kill run.
                        action = Action::Other;
                        key = if submit && menu_action == Key::Enter && key == Key::Enter {
                            Key::Enter
                        } else {
                            Key::Edit(EditKey::RefreshWidgets)
                        };
                    }
                    Key::Cancel => {
                        menu.dismiss();
                        key = Key::Edit(EditKey::RefreshWidgets);
                    }
                    _ => {}
                }
            } else if key == Key::Scope {
                menu.update(
                    &self.commands,
                    &before,
                    &after,
                    true,
                    &self.widget_data,
                    self.widget_host.as_ref(),
                )?;
                key = Key::Edit(EditKey::RefreshWidgets);
            }
            // Dialogs read their own keys, so an Esc that closed one never gets
            // here. Any other key withdraws the offer. A pointer that only moves
            // (and a report with no meaning) is not a key.
            if !matches!(
                key,
                Key::Cancel
                    | Key::Release
                    | Key::Resize
                    | Key::Edit(_)
                    | Key::Mouse(_)
                    | Key::Ignore
            ) {
                self.withdraw_stop_offer();
            }
            if key == Key::Cancel
                && self.turn.is_none()
                && self.aside.as_ref().is_some_and(|a| a.has_visible_content())
            {
                if let Some(aside) = &self.aside {
                    aside.clear();
                }
                key = Key::Edit(EditKey::RefreshWidgets);
            }
            if key == Key::Cancel
                && self.turn.is_none()
                && self.viewport.as_mut().is_some_and(|v| v.close_diff_pane())
            {
                key = Key::Edit(EditKey::RefreshWidgets);
            }
            if key == Key::Cancel && self.turn.is_none() && self.escape_agents() != AgentEsc::NoAgents {
                key = Key::Edit(EditKey::RefreshWidgets);
            }
            if self.doc_panel.as_ref().is_some_and(|d| d.is_focused()) {
                let handled_doc_key = if let Some(doc_panel) = self.doc_panel.clone() {
                    match key {
                        Key::Cancel => {
                            doc_panel.cancel_or_unfocus();
                            true
                        }
                        Key::Up => {
                            doc_panel.move_selection(-1);
                            true
                        }
                        Key::Down => {
                            doc_panel.move_selection(1);
                            true
                        }
                        Key::Enter if doc_panel.is_composing() => {
                            let cfg = self
                                .aside
                                .as_ref()
                                .map(|a| a.config())
                                .unwrap_or_default();
                            let ctx = self
                                .turn
                                .as_ref()
                                .and_then(|t| t.aside_context())
                                .or_else(|| self.aside_idle_ctx.clone());
                            doc_panel.submit_comment_async(cfg, ctx);
                            true
                        }
                        Key::Erase if doc_panel.is_composing() => {
                            doc_panel.backspace_comment();
                            true
                        }
                        Key::Paste if doc_panel.is_composing() => {
                            // An extension editor may have read the paste already.
                            let text = match captured_paste.take() {
                                Some(text) => text,
                                None => self.term.paste()?,
                            };
                            doc_panel.paste_comment(&text);
                            true
                        }
                        Key::Text(ch) if !ch.is_control() => doc_panel.push_comment_char(ch),
                        _ => false,
                    }
                } else {
                    false
                };
                if handled_doc_key {
                    key = Key::Edit(EditKey::RefreshWidgets);
                }
            }
            if key == Key::Cancel && before.trim().is_empty() && after.trim().is_empty() {
                let now = std::time::Instant::now();
                if self.last_empty_escape.take().is_some_and(|last| {
                    now.duration_since(last) < std::time::Duration::from_millis(500)
                }) {
                    key = Key::Edit(EditKey::App(EditorEvent::DoubleEscape));
                } else {
                    self.last_empty_escape = Some(now);
                }
            }
            let mut movement = None;
            let width = self.layout_width();
            if !matches!(
                key,
                Key::Up
                    | Key::Down
                    | Key::PageUp
                    | Key::PageDown
                    | Key::Resize
                    | Key::Edit(EditKey::RefreshWidgets)
                    | Key::Mouse(_)
                    | Key::Ignore
            ) {
                preferred = None;
            }
            let previous = std::mem::replace(&mut action, Action::Other);
            let mut remember = || {
                undo.push((
                    before.clone(),
                    after.clone(),
                    PasteUndo::Truncate(pastes.0.len()),
                ));
                index = self.history.len();
            };
            let pending_jump = if matches!(
                key,
                Key::Resize | Key::Edit(EditKey::RefreshWidgets) | Key::Mouse(_) | Key::Ignore
            ) {
                None
            } else {
                jump_forward.take()
            };
            match key {
                Key::Edit(EditKey::JumpForward | EditKey::JumpBackward) => {
                    if pending_jump.is_none() {
                        jump_forward = Some(matches!(key, Key::Edit(EditKey::JumpForward)));
                    }
                    continue;
                }
                Key::Text(c) if pending_jump.is_some() && !c.is_control() => {
                    let position = if pending_jump == Some(true) {
                        after
                            .char_indices()
                            .skip(1)
                            .find(|&(_, ch)| ch == c)
                            .map(|(i, _)| before.len() + i)
                    } else {
                        before.rfind(c)
                    };
                    if let Some(position) = position {
                        let text = format!("{before}{after}");
                        let offset = pastes.snap(&text, position);
                        before = text[..offset].into();
                        after = text[offset..].into();
                    }
                }
                Key::Mouse(mouse) => {
                    let loaded = self.viewport.is_none() && self.term.is_fullscreen();
                    if loaded {
                        on_event(
                            self,
                            EditorEvent::LoadTranscript,
                            pastes.expand(&before),
                            pastes.expand(&after),
                        )?;
                    }
                    self.pending_tool_toggle = false;
                    self.pending_open_shells = false;
                    let changed = self.handle_mouse(mouse)?;
                    if self.pending_open_shells {
                        self.pending_open_shells = false;
                        on_event(
                            self,
                            EditorEvent::SessionCommand("/shells"),
                            pastes.expand(&before),
                            pastes.expand(&after),
                        )?;
                    } else if self.pending_tool_toggle {
                        self.pending_tool_toggle = false;
                        on_event(
                            self,
                            EditorEvent::ExpandTools,
                            pastes.expand(&before),
                            pastes.expand(&after),
                        )?;
                    }
                    action = previous;
                    if !loaded && !changed {
                        continue;
                    }
                }
                Key::Edit(EditKey::Scroll(scroll)) => {
                    if self.viewport.is_none() {
                        on_event(
                            self,
                            EditorEvent::LoadTranscript,
                            pastes.expand(&before),
                            pastes.expand(&after),
                        )?;
                    }
                    movement = Some(scroll);
                }
                Key::Edit(EditKey::App(EditorEvent::CopyMessage))
                    if !self.copy_on_select
                        && self.term.is_fullscreen()
                        && self.viewport.as_mut().is_some_and(|v| v.copy_selection()) => {}
                Key::Edit(EditKey::App(event)) => {
                    let edits_queue =
                        matches!(event, EditorEvent::AbortTurn | EditorEvent::Dequeue)
                            // Like queue edits, an idle notice in a viewport can
                            // redraw in place without first erasing the draft.
                            || (event == EditorEvent::IdleCompaction && self.viewport.is_some())
                            || (self.turn.is_some()
                                && matches!(
                                    event,
                                    EditorEvent::ToggleThinking | EditorEvent::ExpandTools
                                ));
                    let refresh = matches!(
                        event,
                        EditorEvent::RefreshHeader | EditorEvent::RefreshTranscript | EditorEvent::TerminalColors
                    );
                    // A live turn ignores header and transcript refreshes (the
                    // session redraws after it), so leave its prompt and view alone.
                    let untouched = edits_queue || (refresh && self.turn.is_some());
                    // Idle toggles and refreshes only repaint the transcript and
                    // print a status: draw them into this iteration's frame, so the
                    // erase, transcript, status and prompt reach the terminal together.
                    let inline = inline_notice(event, self.turn.is_some(), self.viewport.is_some());
                    let staged = inline || (!untouched
                        && (refresh
                            || matches!(
                                event,
                                EditorEvent::ToggleThinking | EditorEvent::ExpandTools
                            )));
                    // Fullscreen keeps the view whatever the event: dropping it left a
                    // blank screen when the handler only said something.
                    let mut kept = false;
                    if !untouched
                        // A copy reports into the live viewport, so its notice survives repaints.
                        && !matches!(
                            event,
                            EditorEvent::RefreshHeader | EditorEvent::TerminalColors | EditorEvent::Debug | EditorEvent::CopyMessage | EditorEvent::CopyCode(_) | EditorEvent::RoomActivity | EditorEvent::DreamActivity
                        )
                        // Fullscreen keeps its view and replaces the messages; the
                        // loop then draws it at the prompt's real height.
                        && !(staged && self.term.is_fullscreen())
                    {
                        kept = self.term.is_fullscreen() && self.viewport.is_some();
                        if !kept {
                            self.viewport = None;
                        }
                    }
                    // A live viewport renders its own status. Inline, make space
                    // above the draft and include the status in its next frame.
                    if !untouched || inline {
                        if staged {
                            frame.clear(&mut self.paint)?;
                        } else {
                            frame.clear(&mut self.term.output)?;
                        }
                        frame = crate::editor_layout::Frame::default();
                    }
                    let history_len = self.history.len();
                    // Queue restoration uses the visible editor text, including paste labels.
                    let (left, right) = if edits_queue && event != EditorEvent::IdleCompaction {
                        (before.clone(), after.clone())
                    } else {
                        (pastes.expand(&before), pastes.expand(&after))
                    };
                    self.staging = staged;
                    let dialogs = crate::modal::DRAWS.load(std::sync::atomic::Ordering::Relaxed);
                    let changes = on_event(self, event, left, right);
                    self.staging = false;
                    // A dialog covered the view: paint it again.
                    if kept
                        && crate::modal::DRAWS.load(std::sync::atomic::Ordering::Relaxed) != dialogs
                        && let Some(viewport) = &mut self.viewport
                    {
                        viewport.mark_dirty();
                        self.viewport_pending = true;
                    }
                    let changes = changes?;
                    if event == EditorEvent::RoomActivity
                        && let Some(prompt) = self.room_prompt.take()
                    {
                        return Ok(Some(prompt));
                    }
                    if history_len != self.history.len() {
                        index = self.history.len();
                    }
                    if !changes.is_empty() {
                        apply_changes(changes, &mut before, &mut after, &mut pastes, &mut undo);
                        index = self.history.len();
                        preferred = None;
                    }
                }
                Key::Edit(EditKey::External) => {
                    self.viewport = None;
                    let original = pastes.expand(&format!("{before}{after}"));
                    let edited = self
                        .term
                        .foreground(|| external_edit(external_editor, &original))?;
                    on_event(
                        self,
                        EditorEvent::RefreshTranscript,
                        pastes.expand(&before),
                        pastes.expand(&after),
                    )?;
                    match edited {
                        Ok(text) => {
                            if !pastes.0.is_empty() || text != original {
                                undo.push((
                                    std::mem::take(&mut before),
                                    std::mem::take(&mut after),
                                    PasteUndo::Restore(pastes.take()),
                                ));
                            }
                            index = self.history.len();
                            before = text;
                            after.clear();
                        }
                        Err(error) => {
                            if self.viewport.is_some() {
                                self.show_status(&format!("External editor failed: {error}"));
                            } else {
                                writeln!(self.term.output, "External editor failed: {error}")?;
                            }
                        }
                    }
                    frame = crate::editor_layout::Frame::default();
                }
                Key::Edit(EditKey::RefreshWidgets) => {
                    if !self.held_lines.is_empty() {
                        frame.narrowed(self.term.width);
                        frame.clear(&mut self.paint)?;
                        frame = crate::editor_layout::Frame::default();
                        for line in std::mem::take(&mut self.held_lines) {
                            self.queue_line(&line);
                        }
                    }
                    if self.turn.is_none()
                        && before.trim().is_empty()
                        && after.trim().is_empty()
                        && let Some((id, prompt)) = self
                            .crons
                            .as_ref()
                            .and_then(|c| c.lock().unwrap().pop_due(crate::session::millis()))
                    {
                        let submitted = crate::tasks_loop::loop_tick_prompt(&id, &prompt);
                        self.finish_prompt(&frame, &submitted)?;
                        return Ok(Some(submitted));
                    }
                    if self.may_answer_agents(before.trim().is_empty() && after.trim().is_empty())
                        && self.subagents.as_ref().is_some_and(|s| s.reply_wanted(true))
                    {
                        frame.clear(&mut self.term.output)?;
                        return Ok(Some(ANSWER_AGENTS.to_owned()));
                    }
                    action = previous;
                }
                Key::Resize => {
                    if let Some(viewport) = &mut self.viewport {
                        // Same session at a new width: keep command notices.
                        viewport.keep_notes = true;
                        on_event(
                            self,
                            EditorEvent::LoadTranscript,
                            pastes.expand(&before),
                            pastes.expand(&after),
                        )?;
                        if let Some(viewport) = &mut self.viewport {
                            viewport.keep_notes = false;
                        }
                    } else if self.dialog.is_none() && frame.width() != self.term.width {
                        self.resized = Some(std::time::Instant::now());
                    }
                    if let Some(host) = &self.widget_host {
                        host.resize_widgets(self.term.width, self.term.height)?;
                    }
                    if self.widget_host.is_some() || self.footer.is_some() {
                        self.rebuild_widgets();
                    }
                    action = previous;
                }
                Key::Enter if !single_line && before.ends_with('\\') => {
                    remember();
                    before.pop();
                    undo.push((
                        before.clone(),
                        after.clone(),
                        PasteUndo::Truncate(pastes.0.len()),
                    ));
                    before.push('\n');
                }
                // A blank message is never sent: while a reply runs it would cost a paid
                // reply of its own, and when idle it only adds a line to the chat. An
                // extension's input box may be answered with nothing.
                Key::Enter | Key::Edit(EditKey::FollowUp)
                    if (self.dialog.is_none() || self.turn.is_some() || key != Key::Enter)
                        && pastes.expand(&format!("{before}{after}")).trim().is_empty() =>
                {
                    continue;
                }
                Key::Enter | Key::Edit(EditKey::FollowUp) => {
                    // Full screen, the frame stays as it is until the turn repaints it.
                    let stays = self.viewport.is_some()
                        && !before.trim_start().starts_with(['/', '!']);
                    if !self.widgets.is_empty() && !stays {
                        let text = format!("{before}{after}");
                        let empty = crate::editor_layout::Widgets::default();
                        self.draw_draft(&text, before.len(), &pastes, &mut frame, Some(&empty))?;
                    }
                    // What was sent is no draft: a question the command opens may be answered.
                    if self.dialog.is_none() {
                        crate::session_picker::DRAFT_HELD.store(false, std::sync::atomic::Ordering::SeqCst);
                    }
                    self.submitted_follow_up = matches!(key, Key::Edit(EditKey::FollowUp));
                    before.push_str(&after);
                    // Image chips expand without a registered paste.
                    before = pastes.expand(&before);
                    let before = if single_line {
                        before
                    } else {
                        before.trim().to_owned()
                    };
                    if let Some(host) = &self.widget_host
                        && self.widgets.editor.is_some()
                    {
                        host.editor_event("", None)?;
                    }
                    if !before.is_empty() {
                        unpin_notices();
                    }
                    self.finish_prompt(&frame, &before)?;
                    self.add_history(&before);
                    return Ok(Some(before));
                }
                Key::Eof => {
                    if self.turn.is_some() {
                        // The idle editor starts a fresh frame; erase the one
                        // this read still owns instead of leaving its rows.
                        // `finish_turn_output` sends this with the turn's end.
                        self.release_turn_frame(&frame)?;
                    }
                    return Ok(None);
                }
                Key::Delete if before.is_empty() && after.is_empty() => {
                    // With work running or an edit not saved, Ctrl+D is /quit, which asks first.
                    if !single_line && self.dialog.is_none() && (self.running_work().is_some() || self.unsaved_edit()) {
                        self.finish_prompt(&frame, "/quit")?;
                        return Ok(Some("/quit".into()));
                    }
                    return Ok(None);
                }
                Key::Cancel
                    if before
                        .chars()
                        .chain(after.chars())
                        .find(|c| !c.is_whitespace())
                        == Some('!') =>
                {
                    apply_changes(
                        vec![EditorChange::Set(String::new())],
                        &mut before,
                        &mut after,
                        &mut pastes,
                        &mut undo,
                    );
                    self.scroll = 0;
                    index = self.history.len();
                }
                Key::Interrupt => {
                    let now = std::time::Instant::now();
                    if self.last_interrupt.is_some_and(|last| {
                        now.duration_since(last) < std::time::Duration::from_millis(500)
                    }) {
                        if !single_line && self.dialog.is_none() && self.unsaved_edit() {
                            self.finish_prompt(&frame, "/quit")?;
                            return Ok(Some("/quit".into()));
                        }
                        return Ok(None);
                    }
                    self.last_interrupt = Some(now);
                    let work = self.running_work();
                    if self.turn.is_none() {
                        let stops = work.map_or_else(String::new, |work| format!(" That stops {work}."));
                        let hint = if before.is_empty() && after.is_empty() {
                            format!("To exit, press Ctrl+C twice quickly, or Ctrl+D.{stops}")
                        } else {
                            "Input cleared. Ctrl+- brings it back.".to_owned()
                        };
                        let replaced = if before.is_empty() && after.is_empty() { "press Ctrl+C twice" } else { "Input cleared." };
                        self.show_status_replacing(replaced, &crate::canvas::dim(&hint));
                    } else if before.is_empty() && after.is_empty() {
                        // Ctrl+C is often meant as "stop": say which key stops what.
                        let stops = work.map_or_else(String::new, |work| format!(" and stops {work}"));
                        let what = if self.turn.as_ref().is_some_and(|turn| turn.own_work) { "Esc stops it." } else { "Esc stops the reply." };
                        let hint = format!("{what} Ctrl+C twice quickly exits Typo{stops}.");
                        self.show_status_replacing(what, &crate::canvas::dim(&hint));
                    }
                    apply_changes(
                        vec![EditorChange::Set(String::new())],
                        &mut before,
                        &mut after,
                        &mut pastes,
                        &mut undo,
                    );
                    self.scroll = 0;
                    index = self.history.len();
                }
                Key::Delete | Key::Edit(EditKey::DeleteForward) => {
                    let len = pastes.motion(&after, false, false);
                    if len > 0 {
                        let removed = Pastes::marker_id(&after[..len]);
                        if let Some(id) = removed
                            && id >= 1
                            && id <= pastes.0.len()
                            && !Pastes::contains_id(&before, id)
                            && !Pastes::contains_id(&after[len..], id)
                        {
                            let content = pastes.0.remove(id - 1);
                            undo.push((
                                before.clone(),
                                after.clone(),
                                PasteUndo::Reinsert {
                                    index: id - 1,
                                    content,
                                },
                            ));
                            after.drain(..len);
                            Pastes::renumber_after_removal(&mut before, id);
                            Pastes::renumber_after_removal(&mut after, id);
                        } else {
                            remember();
                            after.drain(..len);
                        }
                    }
                    index = self.history.len();
                }
                Key::Edit(EditKey::Undo) => {
                    if let Some((left, right, paste_undo)) = undo.pop() {
                        (before, after) = (left, right);
                        match paste_undo {
                            PasteUndo::Truncate(count) => pastes.0.truncate(count),
                            PasteUndo::Restore(saved) => pastes = saved,
                            PasteUndo::Reinsert { index, content } => {
                                pastes.0.insert(index, content)
                            }
                        }
                        index = self.history.len();
                    }
                }
                Key::Edit(EditKey::Newline) => {
                    remember();
                    before.push('\n');
                }
                Key::Text(c) if !c.is_control() => {
                    if c.is_whitespace() || previous != Action::Typing {
                        remember();
                    }
                    action = Action::Typing;
                    before.push(c);
                    if self.show_hardware_cursor
                        && c.is_ascii()
                        && after.is_empty()
                        && before.len() <= width
                        && !before.contains('\n')
                        && !menu.visible()
                        && !before.contains('@')
                        && self.widgets.editor.is_none()
                        && !self.widget_data["completionTriggers"].is_array()
                        && !before.trim_start().starts_with('/')
                        // `!` changes the border, so it takes a full redraw.
                        && !before.starts_with('!')
                        && !menu.has_provider()
                    {
                        write!(self.term.output, "{c}")?;
                        continue;
                    }
                }
                Key::Paste => {
                    menu.dismiss();
                    let mut paste = match captured_paste {
                        Some(text) => text,
                        None => self.term.paste()?,
                    };
                    if !paste.is_empty() {
                        remember();
                        if single_line {
                            paste.retain(|c| c != '\n' && c != '\r');
                        } else {
                            paste = pastes.prepare_paste(&paste, &before, &after);
                            if paste.starts_with(['/', '~', '.'])
                                && before.ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
                            {
                                paste.insert(0, ' ');
                            }
                        }
                        if single_line {
                            before.push_str(&paste);
                        } else {
                            before.push_str(&pastes.insert(paste));
                        }
                    }
                }
                Key::Left | Key::Home | Key::Edit(EditKey::WordLeft) => {
                    let n = match key {
                        Key::Home => before.rsplit('\n').next().unwrap_or("").len(),
                        Key::Left => pastes.motion(&before, true, false),
                        _ => pastes.motion(&before, true, true),
                    };
                    after.insert_str(0, &before[before.len() - n..]);
                    before.truncate(before.len() - n);
                }
                Key::Edit(EditKey::DocScrollUp) => {
                    if let Some(doc_panel) = &self.doc_panel {
                        doc_panel.scroll_by(-3, self.term.width, self.term.height);
                    }
                    action = previous;
                }
                Key::Edit(EditKey::DocScrollDown) => {
                    if let Some(doc_panel) = &self.doc_panel {
                        doc_panel.scroll_by(3, self.term.width, self.term.height);
                    }
                    action = previous;
                }
                Key::Edit(EditKey::DocClose) => {
                    if let Some(doc_panel) = &self.doc_panel {
                        doc_panel.close();
                    }
                    action = previous;
                }
                Key::Right | Key::End | Key::Edit(EditKey::WordRight) => {
                    if matches!(key, Key::Right)
                        && before.is_empty()
                        && after.is_empty()
                        && let Some(doc_panel) = &self.doc_panel
                        && doc_panel.is_open()
                    {
                        doc_panel.enter_focus(None);
                    } else {
                        let n = match key {
                            Key::End => after.split('\n').next().unwrap_or("").len(),
                            Key::Right => pastes.motion(&after, false, false),
                            _ => pastes.motion(&after, false, true),
                        };
                        before.push_str(&after[..n]);
                        after.drain(..n);
                    }
                }
                Key::Erase => {
                    let n = pastes.motion(&before, true, false);
                    if n > 0 {
                        let start = before.len() - n;
                        // Motion returned one grapheme or one complete registered paste marker.
                        let removed = Pastes::marker_id(&before[start..]);
                        if let Some(id) = removed
                            && id >= 1
                            && id <= pastes.0.len()
                            && !Pastes::contains_id(&before[..start], id)
                            && !Pastes::contains_id(&after, id)
                        {
                            let content = pastes.0.remove(id - 1);
                            undo.push((
                                before.clone(),
                                after.clone(),
                                PasteUndo::Reinsert {
                                    index: id - 1,
                                    content,
                                },
                            ));
                            before.truncate(start);
                            Pastes::renumber_after_removal(&mut before, id);
                            Pastes::renumber_after_removal(&mut after, id);
                        } else {
                            remember();
                            before.truncate(start);
                        }
                    }
                    index = self.history.len();
                }
                Key::Clear
                | Key::WordErase
                | Key::Edit(EditKey::KillWordForward | EditKey::KillEnd) => {
                    let backward = matches!(key, Key::Clear | Key::WordErase);
                    if (backward && before.is_empty()) || (!backward && after.is_empty()) {
                        index = self.history.len();
                        action = previous;
                        continue;
                    }
                    remember();
                    let deleted = match key {
                        Key::Clear => {
                            let n = before
                                .rsplit('\n')
                                .next()
                                .unwrap_or("")
                                .len()
                                .max(usize::from(before.ends_with('\n')));
                            before.split_off(before.len() - n)
                        }
                        Key::WordErase => {
                            before.split_off(before.len() - pastes.motion(&before, true, true))
                        }
                        Key::Edit(EditKey::KillEnd) => {
                            let n = after
                                .split('\n')
                                .next()
                                .unwrap_or("")
                                .len()
                                .max(usize::from(after.starts_with('\n')));
                            after.drain(..n).collect()
                        }
                        _ => {
                            let n = pastes.motion(&after, false, true);
                            after.drain(..n).collect()
                        }
                    };
                    if deleted.is_empty() {
                        action = previous;
                        continue;
                    }
                    let mut deleted = Kill::new(deleted, &pastes);
                    if previous == Action::Kill
                        && let Some(last) = self.kills.last_mut()
                    {
                        if backward {
                            std::mem::swap(last, &mut deleted);
                        }
                        last.append(deleted);
                    } else {
                        const MAX_KILLS: usize = 100;
                        if self.kills.len() >= MAX_KILLS {
                            self.kills.remove(0);
                        }
                        self.kills.push(deleted);
                    }
                    action = Action::Kill;
                }
                Key::Edit(EditKey::Yank | EditKey::YankPop) => {
                    if self.kills.is_empty() {
                        continue;
                    }
                    if matches!(key, Key::Edit(EditKey::YankPop)) {
                        let Action::Yank(yanked) = &previous else {
                            continue;
                        };
                        if self.kills.len() < 2 || !before.ends_with(yanked.as_str()) {
                            continue;
                        }
                        remember();
                        before.truncate(before.len() - yanked.len());
                        self.kills.rotate_right(1);
                    } else {
                        remember();
                    }
                    if let Some(kill) = self.kills.last() {
                        let text = kill.restore(&mut pastes);
                        before.push_str(&text);
                        action = Action::Yank(text);
                    }
                }
                Key::Up
                | Key::Down
                | Key::PageUp
                | Key::PageDown
                | Key::Edit(EditKey::HistoryPrevious | EditKey::HistoryNext) => {
                    let history = matches!(key, Key::Edit(_));
                    let text = format!("{before}{after}");
                    let up = matches!(
                        key,
                        Key::Up | Key::PageUp | Key::Edit(EditKey::HistoryPrevious)
                    );
                    let page = matches!(key, Key::PageUp | Key::PageDown);
                    let layout =
                        crate::editor_layout::Layout::new(&text, before.len(), width, &pastes);
                    // In fullscreen mode, PageUp/PageDown scrolls the transcript viewport
                    // whenever the composer is single-page (or already at its top/bottom edge).
                    if page
                        && self.term.is_fullscreen()
                        && ((up && layout.at_top()) || (!up && layout.at_bottom()))
                    {
                        if self.viewport.is_none() {
                            on_event(
                                self,
                                EditorEvent::LoadTranscript,
                                pastes.expand(&before),
                                pastes.expand(&after),
                            )?;
                        }
                        movement = Some(if up {
                            crate::editor_viewport::Scroll::HalfUp
                        } else {
                            crate::editor_viewport::Scroll::HalfDown
                        });
                        action = previous;
                    } else if !history
                        && (page || (up && !layout.at_top()) || (!up && !layout.at_bottom()))
                    {
                        let rows = if page {
                            crate::editor_layout::max_visible_lines(self.term.height) as isize
                        } else {
                            1
                        };
                        let pos = layout.vertical(
                            &text,
                            before.len(),
                            if up { -rows } else { rows },
                            &mut preferred,
                            &pastes,
                        );
                        before = text[..pos].into();
                        after = text[pos..].into();
                    } else if up && (history || before.is_empty() || index < self.history.len()) {
                        if index == 0 {
                            continue;
                        }
                        if index == self.history.len() {
                            draft = (before.clone(), after.clone());
                            undo.push((
                                before.clone(),
                                after.clone(),
                                PasteUndo::Truncate(pastes.0.len()),
                            ));
                        }
                        index -= 1;
                        before.clear();
                        after.clone_from(&self.history[index]);
                        preferred = None;
                        self.scroll = 0;
                    } else if !up && index < self.history.len() {
                        index += 1;
                        if let Some(saved) = self.history.get(index) {
                            before.clone_from(saved);
                            after.clear();
                        } else {
                            (before, after) = draft.clone();
                        }
                        preferred = None;
                        self.scroll = 0;
                    } else if history {
                        continue;
                    } else if up {
                        after.insert_str(0, &before);
                        before.clear();
                        preferred = None;
                    } else {
                        before.push_str(&after);
                        after.clear();
                        preferred = None;
                    }
                }
                _ => continue,
            }
            menu.update(
                &self.commands,
                &before,
                &after,
                false,
                &self.widget_data,
                self.widget_host.as_ref(),
            )?;
            if menu.should_apply() {
                undo.push((
                    before.clone(),
                    after.clone(),
                    PasteUndo::Truncate(pastes.0.len()),
                ));
                menu.apply(&self.commands, &mut before, &mut after)?;
                menu.dismiss();
                action = Action::Other;
            }
            let text = format!("{before}{after}");
            if !search_handled
                && let Some(host) = self.widget_host.clone()
                && self.widgets.editor.is_some()
            {
                let expanded = pastes.expand(&text);
                if synced_editor_text.as_ref() != Some(&expanded) {
                    host.editor_event(&expanded, None)?;
                    synced_editor_text = Some(expanded);
                    self.refresh_widgets();
                }
            }
            let layout = crate::editor_layout::Layout::new(&text, before.len(), width, &pastes);
            self.widgets.suggestions = menu.rows(&self.commands, self.layout_width() + 1, self.term.height);
            // Turn output and the transcript join the prompt's frame below:
            // `draw_draft` presents them in one synchronized write.
            self.absorb_turn_output(&mut frame)?;
            let viewport_height = self.layout_viewport_height(layout.row_count());
            if let Some(viewport) = &mut self.viewport
                && viewport.draw(self.term.width, viewport_height, movement, &mut self.paint)?
            {
                self.viewport_pending = false;
                frame = crate::editor_layout::Frame::default();
            }
            self.draw_draft(&text, before.len(), &pastes, &mut frame, None)?;
        }
    }
}

#[cfg(test)]
impl Editor {
    fn suite_snapshot(
        &mut self,
        kind: &'static str,
        autocomplete: bool,
        text: &str,
        cursor: usize,
        pastes: &Pastes,
    ) {
        let rows = if kind == "render" {
            let layout =
                crate::editor_layout::Layout::new(text, cursor, self.layout_width(), pastes);
            let mut output = Vec::new();
            let frame_border = self.frame_border(text);
            layout
                .draw_contents(
                    text,
                    cursor,
                    self.term.width,
                    self.term.height,
                    &self.widgets,
                    self.padding_x,
                    &mut self.scroll,
                    frame_border
                        .as_ref()
                        .map(|(start, end)| (start.as_str(), end.as_str())),
                    &mut output,
                )
                .unwrap();
            String::from_utf8(output)
                .unwrap()
                .split("\r\n")
                .map(str::to_owned)
                .collect()
        } else {
            Vec::new()
        };
        self.suite.as_mut().unwrap().snapshots.push(SuiteSnapshot {
            kind,
            text: text.to_owned(),
            cursor,
            expanded: pastes.expand(text),
            rows,
            autocomplete,
        });
    }
}

fn wheel_now_millis() -> f64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let start = START.get_or_init(std::time::Instant::now);
    start.elapsed().as_secs_f64() * 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    const ICON: &[u8] = include_bytes!("../docs/brand/icon-512.png");

    #[cfg(unix)]
    #[test]
    fn an_external_edit_that_is_not_utf8_keeps_the_rest_of_the_text() {
        let dir = std::env::temp_dir().join(format!("typo-latin1-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("editor.sh");
        std::fs::write(&script, "printf 'long prompt, caf\\351\\n' > \"$1\"\n").unwrap();
        let edited = external_edit(&format!("sh {}", script.display()), "draft");
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(edited.unwrap(), "long prompt, caf\u{fffd}");
    }

    #[test]
    fn inline_turn_notices_share_the_draft_frame() {
        for event in [EditorEvent::ToggleThinking, EditorEvent::ExpandTools, EditorEvent::Dequeue] {
            assert!(inline_notice(event, true, false));
            assert!(!inline_notice(event, true, true));
        }
        assert!(!inline_notice(EditorEvent::AbortTurn, true, false));
        assert!(!inline_notice(EditorEvent::RefreshHeader, true, false));
    }

    #[test]
    fn frame_buffer_drops_an_oversized_allocation_after_presenting() {
        let mut paint = SYNC_BEGIN.to_vec();
        paint.extend_from_slice(&[b'x'; 4096]);
        let normal = paint.capacity();
        reset_paint(&mut paint);
        assert_eq!(paint, SYNC_BEGIN);
        assert_eq!(paint.capacity(), normal, "a normal frame's buffer is reused");

        paint.resize(PAINT_RETAIN * 4, b'x');
        reset_paint(&mut paint);
        assert_eq!(paint, SYNC_BEGIN, "the next frame still starts synchronized");
        assert!(paint.capacity() <= PAINT_RETAIN, "capacity {}", paint.capacity());
    }

    #[cfg(windows)]
    #[test]
    fn external_editor_preserves_windows_command_and_draft_arguments() {
        use std::fs;

        let directory = std::env::temp_dir().join(format!(
            "pi-editor-test-{}",
            crate::session::uuid().unwrap()
        ));
        fs::create_dir(&directory).unwrap();
        let editor = directory.join("test editor.cmd");
        let draft = directory.join("a & b! %literal%.md");
        let receipt = directory.join("arguments.txt");
        fs::write(
            &editor,
            format!(
                "@echo off\r\nset PI_EDITOR_TEST_LABEL=%1\r\nset PI_EDITOR_TEST_DRAFT=%2\r\n> \"{}\" set PI_EDITOR_TEST_\r\n",
                receipt.display()
            ),
        )
        .unwrap();
        fs::write(&draft, "seed").unwrap();

        let command = format!("\"{}\" \"quoted value\"", editor.display());
        let status = run_external_editor(&command, &draft).unwrap();
        let arguments = fs::read_to_string(&receipt);
        fs::remove_dir_all(directory).unwrap();

        assert!(status.success(), "{status}");
        let arguments = arguments.unwrap();
        assert!(
            arguments
                .lines()
                .any(|line| line == "PI_EDITOR_TEST_LABEL=\"quoted value\"")
        );
        let expected = format!("PI_EDITOR_TEST_DRAFT=\"{}\"", draft.display());
        assert!(arguments.lines().any(|line| line == expected));
    }

    #[test]
    fn split_editor_command_handles_quotes_escapes_and_extra_spaces() {
        assert_eq!(
            split_editor_command("  code   --wait  "),
            vec!["code", "--wait"]
        );
        assert_eq!(
            split_editor_command(r#""/Applications/Visual Studio Code.app/bin/code" --wait"#),
            vec!["/Applications/Visual Studio Code.app/bin/code", "--wait"]
        );
        assert_eq!(
            split_editor_command(r#"sh -c 'vim "$1"' _"#),
            vec!["sh", "-c", r#"vim "$1""#, "_"]
        );
        assert_eq!(
            split_editor_command(r#"/my\ path/editor --arg="a \"b\"""#),
            vec!["/my path/editor", r#"--arg=a "b""#]
        );
    }

    #[test]
    fn pastes_contains_id_protects_duplicated_markers() {
        let mut pastes = Pastes::default();
        let m1 = pastes.insert("x".repeat(1001));
        let m2 = pastes.insert("y".repeat(1001));
        let text = format!("{m1} {m1} {m2}");
        assert!(Pastes::contains_id(&text, 1));
        assert!(Pastes::contains_id(&text, 2));
        assert!(!Pastes::contains_id(&text, 3));
        assert_eq!(Pastes::marker_id(&m1), Some(1));
        assert_eq!(Pastes::marker_id(&m2), Some(2));
        // Removing one copy of m1 while another remains leaves pastes intact.
        let after_one_delete = format!("{m1} {m2}");
        assert!(Pastes::contains_id(&after_one_delete, 1));
        assert_eq!(
            pastes.expand(&after_one_delete),
            format!("{} {}", "x".repeat(1001), "y".repeat(1001))
        );
    }

    #[test]
    fn vertical_navigation_preserves_column_through_wrapped_paste_markers() {
        use crate::editor_layout::Layout;
        let mut pastes = Pastes::default();
        let marker = pastes.insert(vec!["line"; 100].join("\n"));
        let text = format!("abcdefgh{marker}ijklmnopqr\n123456789012345678");
        let marker_end = 8 + marker.len();
        let last_line = text.find('\n').unwrap() + 1;
        for (start, second) in [(3, last_line + 3), (6, marker_end)] {
            let mut cursor = start;
            let mut state = None;
            // Pi 1.0 moves below the marker when the requested column lies
            // inside its continuation, or onto the adjacent text when it fits.
            for (direction, expected) in [(1, 8), (1, second), (-1, 8), (-1, start)] {
                cursor = Layout::new(&text, cursor, 20, &pastes)
                    .vertical(&text, cursor, direction, &mut state, &pastes);
                assert_eq!(cursor, expected);
            }
        }
    }

    #[test]
    fn vertical_navigation_recovers_unsnapped_grapheme_column() {
        use crate::editor_layout::Layout;
        let pastes = Pastes::default();
        let text = "abcdef\nab🦀cd\n123456";
        let mut cursor = 3;
        let mut state = None;
        for (direction, expected) in [
            (1, text.find('🦀').unwrap()),
            (1, text.find('4').unwrap()),
            (-1, text.find('🦀').unwrap()),
            (-1, 3),
        ] {
            cursor = Layout::new(text, cursor, 40, &pastes)
                .vertical(text, cursor, direction, &mut state, &pastes);
            assert_eq!(cursor, expected);
        }
    }

    #[test]
    fn paste_size_uses_utf16_and_counts_trailing_lines() {
        let mut pastes = Pastes::default();
        let short = "😀".repeat(500);
        assert_eq!(pastes.insert(short.clone()), short);
        let long = format!("{short}a");
        assert_eq!(pastes.insert(long.clone()), "[paste #1 1001 chars]");
        let short = "x\n".repeat(9);
        assert_eq!(pastes.insert(short.clone()), short);
        let lines = "x\n".repeat(10);
        assert_eq!(pastes.insert(lines.clone()), "[paste #2 +11 lines]");
        assert_eq!(
            pastes.expand("[paste #1][paste #2][paste #3]"),
            format!("{long}{lines}[paste #3]")
        );
    }

    #[test]
    fn freepi_paste_thresholds_change_only_in_freepi_mode() {
        let four_lines = "first\nsecond\nthird\nfourth";
        let mut pi = Pastes::default();
        assert_eq!(pi.insert(four_lines.to_owned()), four_lines);
        assert_eq!(pi.insert("x".repeat(401)), "x".repeat(401));

        let mut freepi = Pastes::default();
        freepi.1 = true;
        assert_eq!(freepi.insert(four_lines.to_owned()), "[paste #1 +4 lines]");
        assert_eq!(freepi.insert("x".repeat(400)), "x".repeat(400));
        assert_eq!(freepi.insert("x".repeat(401)), "[paste #2 401 chars]");
        assert_eq!(
            freepi.expand("[paste #1 +4 lines][paste #2 401 chars]"),
            format!("{four_lines}{}", "x".repeat(401))
        );
    }

    #[test]
    fn freepi_paste_threshold_counts_utf16_and_preserves_non_latin_text() {
        let mut pastes = Pastes::default();
        pastes.1 = true;
        let non_latin = "界".repeat(401);
        assert_eq!(pastes.insert(non_latin.clone()), "[paste #1 401 chars]");
        let astral = "😀".repeat(201);
        assert_eq!(pastes.insert(astral.clone()), "[paste #2 402 chars]");
        assert_eq!(
            pastes.expand("[paste #1 401 chars][paste #2 402 chars]"),
            format!("{non_latin}{astral}")
        );
    }

    #[test]
    fn dropped_image_paths_collapse_to_atomic_image_chips_and_expand_on_submit() {
        let root = std::env::temp_dir().join(format!(
            "typo-dropped-image-{}",
            crate::freepi::new_uuid()
        ));
        std::fs::create_dir(&root).unwrap();
        let file = root.join("Screenshot 2026-12-26 at 10.38.52 AM.png");
        std::fs::write(&file, b"png").unwrap();
        #[cfg(unix)]
        let dropped = file.to_string_lossy().replace(' ', r"\ ");
        #[cfg(not(unix))]
        let dropped = format!("\"{}\"", file.display());
        let mut pastes = Pastes::default();
        let chip = pastes.insert(dropped);
        assert!(chip.starts_with("[image ") && chip.ends_with(']'), "{chip}");
        let text = format!("check {chip} please");
        assert_eq!(
            pastes.motion(&text[..6 + chip.len()], true, false),
            chip.len()
        );
        let expanded = pastes.expand(&text);
        assert_eq!(
            expanded,
            format!("check {chip} ({}) please", file.display())
        );
        // Recalling an already-expanded prompt from history does not double-append the path.
        assert_eq!(pastes.expand(&expanded), expanded);

        // Non-existent image paths and non-image files stay literal.
        let missing = root.join("missing.png").to_string_lossy().into_owned();
        assert_eq!(pastes.insert(missing.clone()), missing);
        let txt = root.join("notes.txt");
        std::fs::write(&txt, b"hello").unwrap();
        let txt_s = txt.to_string_lossy().into_owned();
        assert_eq!(pastes.insert(txt_s.clone()), txt_s);

        // Real PNG renders a right-aligned thumbnail card labeled `[image N]`.
        let real_png = root.join("thumb.png");
        std::fs::write(&real_png, ICON).unwrap();
        let real_chip = pastes.insert(real_png.to_string_lossy().into_owned());
        let cached = cached_draft_thumbnail(&real_png, [0, 0, 0]).expect("decoded thumb");
        assert!(!cached.is_empty());
        assert!(cached[0].contains('▀'));
        let refs = draft_image_refs(&format!("look {real_chip}"), false);
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].0, real_chip);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn unregistered_image_chips_stay_literal_and_non_atomic() {
        let pastes = Pastes(Vec::new(), true);
        let marker = "[Image #999999]";
        assert_eq!(pastes.expand(marker), marker);
        assert_eq!(pastes.units(marker).count(), marker.graphemes(true).count());
    }

    #[test]
    fn registered_image_chips_are_atomic_and_expand_to_the_owned_file() {
        let root =
            std::env::temp_dir().join(format!("typo-editor-paste-{}", crate::freepi::new_uuid()));
        std::fs::create_dir(&root).unwrap();
        let (path, id) = crate::media_file::write_paste_for_test(&root, ICON).unwrap();
        let mut pastes = Pastes::default();
        pastes.1 = true;
        let chip = pastes.insert(path.to_string_lossy().into_owned());
        assert_eq!(chip, format!("[Image #{id}]"));
        let text = format!("left{chip}right");
        let units = pastes.units(&text).collect::<Vec<_>>();
        assert_eq!(units[4], (4, chip.as_str()));
        assert_eq!(
            pastes.motion(&text[..4 + chip.len()], true, false),
            chip.len()
        );
        assert_eq!(pastes.expand(&chip), format!("{chip} ({})", path.display()));
        crate::media_file::clear_paste_for_test(id);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn submitting_an_image_chip_sends_its_path_once() {
        let root =
            std::env::temp_dir().join(format!("typo-editor-chip-{}", crate::freepi::new_uuid()));
        std::fs::create_dir(&root).unwrap();
        let (path, id) = crate::media_file::write_paste_for_test(&root, ICON).unwrap();
        std::fs::write(root.join("keys"), []).unwrap();
        let input = std::fs::File::open(root.join("keys")).unwrap();
        let output = std::fs::File::create(root.join("screen")).unwrap();
        let mut editor = Editor::for_suite(Terminal::for_suite(input, output, 80, 10));
        editor.freepi_mode = true;
        let paste = format!("\x1b[200~{}\x1b[201~", path.display());
        // Paste and send, then recall that message from history and send it again.
        let mut submitted = Vec::new();
        for keys in [[paste.as_str(), "\r"], ["\x1b[A", "\r"]] {
            editor.suite.as_mut().unwrap().commands = keys
                .iter()
                .map(|key| SuiteCommand::ReadKey(key.as_bytes().to_vec()))
                .collect();
            let text = editor
                .read_with(Vec::new(), "", false, |_, _, _, _| Ok(Vec::new()), |editor| {
                    editor.term.key()
                })
                .unwrap();
            submitted.push(text.unwrap());
        }
        crate::media_file::clear_paste_for_test(id);
        std::fs::remove_dir_all(root).unwrap();
        let sent = format!("[Image #{id}] ({})", path.display());
        assert_eq!(submitted, [sent.clone(), sent]);
    }

    /// Press `keys` in the real key loop of a fresh editor, returning what it submitted.
    #[cfg(unix)]
    fn submit_keys(
        editor: &mut Editor,
        keys: &[&str],
        on_event: impl FnMut(&mut Editor, EditorEvent, String, String) -> Result<Vec<EditorChange>, Error>,
    ) -> Option<String> {
        editor.suite.as_mut().unwrap().commands = keys
            .iter()
            .map(|key| SuiteCommand::ReadKey(key.as_bytes().to_vec()))
            .collect();
        editor
            .read_with(Vec::new(), "", false, on_event, |editor| editor.term.key())
            .unwrap()
    }

    #[cfg(unix)]
    fn key_editor(name: &str) -> (Editor, std::path::PathBuf) {
        let root = std::env::temp_dir().join(format!("typo-editor-{name}-{}", crate::freepi::new_uuid()));
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("keys"), []).unwrap();
        let input = std::fs::File::open(root.join("keys")).unwrap();
        let output = std::fs::File::create(root.join("screen")).unwrap();
        (Editor::for_suite(Terminal::for_suite(input, output, 80, 20)), root)
    }

    /// While a reply runs, Enter and Alt+Enter on a box with nothing but spaces and line
    /// breaks send nothing: each blank message would cost a reply of its own.
    #[cfg(unix)]
    #[test]
    fn a_blank_box_is_not_sent_while_a_reply_runs() {
        let (mut editor, root) = key_editor("blank");
        editor.set_turn(Some(crate::turn_input::Hooks::new(
            Default::default(),
            Default::default(),
            Default::default(),
        )));
        let keys = ["\r", "\x1b\r", " ", "\r", "\x1b[13;2u", "\r", "\x1b\r", "h", "i", "\r"];
        let sent = submit_keys(&mut editor, &keys, |_, _, _, _| Ok(Vec::new()));
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(sent.as_deref(), Some("hi"));
    }

    /// A sent command is no draft: the question it opens must not say that text comes back.
    #[cfg(unix)]
    #[test]
    fn a_sent_command_is_not_a_held_draft() {
        // Other tests draw their own editors, which set the same flag: one clean run is enough.
        assert!((0..50).any(|_| {
            let (mut editor, root) = key_editor("held");
            let sent = submit_keys(&mut editor, &["/", "x", " ", "y", "\r"], |_, _, _, _| Ok(Vec::new()));
            let held = crate::session_picker::DRAFT_HELD.load(std::sync::atomic::Ordering::SeqCst);
            std::fs::remove_dir_all(root).unwrap();
            assert_eq!(sent.as_deref(), Some("/x y"));
            !held
        }));
    }

    /// When idle too, Enter on an empty box sends nothing.
    #[cfg(unix)]
    #[test]
    fn a_blank_box_is_not_sent_when_idle() {
        let (mut editor, root) = key_editor("blank-idle");
        let keys = ["\r", " ", "\r", "h", "i", "\r"];
        let sent = submit_keys(&mut editor, &keys, |_, _, _, _| Ok(Vec::new()));
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(sent.as_deref(), Some("hi"));
    }

    /// Shift+Tab only says something. In fullscreen the conversation stays in the view,
    /// so the next command's dialog leaves it to paint again.
    #[cfg(unix)]
    #[test]
    fn a_shortcut_that_only_says_something_keeps_the_fullscreen_transcript() {
        let (mut editor, root) = key_editor("keep-view");
        editor.term.make_fullscreen();
        editor.set_transcript(vec![(true, "hello".to_owned())]);
        let sent = submit_keys(&mut editor, &["\x1b[Z", "x", "\r"], |editor, event, _, _| {
            assert!(event == EditorEvent::CycleThinking);
            editor.show_status_replacing("Thinking level: ", "Thinking level: low");
            Ok(Vec::new())
        });
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(sent.as_deref(), Some("x"));
        let shown = editor.viewport.as_ref().expect("the view was dropped").recent().tail(80, 20).join("\n");
        assert!(shown.contains("hello") && shown.contains("Thinking level: low"), "{shown}");
    }

    #[test]
    fn freepi_windows_path_spacing_keeps_path_spaces() {
        let mut pastes = Pastes::default();
        pastes.1 = true;
        let path = r"C:\Users\Ada Lovelace\draft image.png";
        assert_eq!(pastes.prepare_paste(path, "see", ""), format!(" {path}"));
        assert_eq!(pastes.prepare_paste(path, "see ", ""), path);
    }

    /// Set `draft`, then press each of `keys` through the real key loop, with
    /// time for the file lookup before each. Returns what was submitted.
    fn complete_and_submit(dir: &std::path::Path, draft: &str, keys: &[&str]) -> Option<String> {
        std::fs::write(dir.join("keys"), []).unwrap();
        let input = std::fs::File::open(dir.join("keys")).unwrap();
        let output = std::fs::File::create(dir.join("screen")).unwrap();
        let mut editor = Editor::for_suite(Terminal::for_suite(input, output, 80, 24));
        editor.commands = crate::editor_completion::Catalog::for_files(dir.to_path_buf())
            .with_command("model");
        editor.suite.as_mut().unwrap().commands = [SuiteCommand::Set(draft.into())].into();
        let mut keys = keys.iter();
        let mut waits = 0;
        editor
            .read_with(Vec::new(), "", false, |_, _, _, _| Ok(Vec::new()), |editor| {
                if waits < 20 {
                    waits += 1;
                    std::thread::sleep(std::time::Duration::from_millis(10));
                    return Ok(Key::Edit(EditKey::RefreshWidgets));
                }
                waits = 0;
                if let Some(key) = keys.next() {
                    editor.term.replay_component_input(key.as_bytes().to_vec());
                }
                editor.term.key()
            })
            .unwrap()
    }

    #[test]
    fn enter_on_a_completion_submits_only_slash_commands() {
        let dir = std::env::temp_dir().join(format!("typo-submit-{}", crate::freepi::new_uuid()));
        std::fs::create_dir(&dir).unwrap();
        for name in ["sub.txt", "sun.txt", "Cargo.lock", "Cargo.toml"] {
            std::fs::write(dir.join(name), []).unwrap();
        }
        let path = dir.display();
        // Absolute path completions: Enter only inserts the path.
        for draft in [
            format!("!touch RAN {path}/su"),
            format!("look at {path}/su"),
            format!("first line\n{path}/su"),
        ] {
            assert_eq!(complete_and_submit(&dir, &draft, &["\t", "\r"]), None, "{draft}");
        }
        // Nor does one in a draft that merely begins with `/`.
        let draft = format!("/etc/hosts is broken, compare with {path}/su");
        assert_eq!(complete_and_submit(&dir, &draft, &["\t", "\r"]), None, "{draft}");
        // An `@` menu opens by itself.
        for draft in ["/etc/hosts is broken, compare with @Car", "/model @Car"] {
            assert_eq!(complete_and_submit(&dir, draft, &["\r"]), None, "{draft}");
        }
        // The same keys did apply a completion: a second Enter sends it.
        assert_eq!(
            complete_and_submit(&dir, "see @Cargo.l", &["\r", "\r"]).as_deref(),
            Some("see @Cargo.lock")
        );
        assert_eq!(
            complete_and_submit(&dir, &format!("look at {path}/su"), &["\t", "\r", "\r"]),
            Some(format!("look at {path}/sub.txt"))
        );
        // A command name, and a command argument, still run on one Enter.
        assert_eq!(
            complete_and_submit(&dir, "/mod", &["\t", "\r"]).as_deref(),
            Some("/model")
        );
        // Typing the last character opens the argument menu.
        assert_eq!(
            complete_and_submit(&dir, "/panel a", &["g", "\r"]).as_deref(),
            Some("/panel agents")
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Drive the real key loop: `key` bytes, then read back the observed drafts.
    fn run_keys(commands: Vec<json::JsonValue>) -> json::JsonValue {
        suite_case(&json::object! { commands: json::JsonValue::Array(commands) })
    }

    fn key(data: &str) -> json::JsonValue {
        json::object! { op: "key", data: data }
    }

    fn paste_key(text: &str) -> json::JsonValue {
        key(&format!("\x1b[200~{text}\x1b[201~"))
    }

    fn observe() -> json::JsonValue {
        json::object! { op: "expanded" }
    }

    fn expanded(result: &json::JsonValue) -> Vec<String> {
        result["snapshots"]
            .members()
            .map(|snapshot| snapshot["expanded"].as_str().unwrap().to_owned())
            .collect()
    }

    fn lines(name: &str) -> String {
        (0..16).map(|n| format!("{name} {n}")).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn yanked_paste_markers_keep_their_content() {
        let (a, b) = (lines("alpha"), lines("beta"));
        let (ctrl_c, ctrl_u, ctrl_w, ctrl_y) = ("\x03", "\x15", "\x17", "\x19");
        // Clearing the prompt drops the registry; the kill ring must not.
        let result = run_keys(vec![
            paste_key(&a), key(ctrl_u), key(ctrl_c), key(ctrl_y), observe(),
            // A later paste must not take over the killed marker.
            key(ctrl_u), key("\r"), paste_key(&b), key(ctrl_y), observe(),
        ]);
        assert_eq!(expanded(&result), [a.clone(), format!("{b}{a}")]);
        // Consecutive kills merge, and keep both contents.
        let result = run_keys(vec![
            paste_key(&a), paste_key(&b), key(ctrl_w), key(ctrl_w), key(ctrl_c),
            key(ctrl_y), observe(),
        ]);
        assert_eq!(expanded(&result), [format!("{a}{b}")]);
    }

    #[test]
    fn removing_a_marker_does_not_rebind_killed_markers() {
        let (a, b, c) = (lines("alpha"), lines("beta"), lines("gamma"));
        // Kill B (marker #2), then delete A so that numbering shifts.
        let result = run_keys(vec![
            paste_key(&a), paste_key(&b), key("\x17"), key("\x7f"), paste_key(&c),
            key("\x19"), observe(),
        ]);
        assert_eq!(expanded(&result), [format!("{c}{b}")]);
    }

    #[test]
    fn yank_pop_replaces_exactly_what_was_yanked() {
        let a = lines("alpha");
        let result = run_keys(vec![
            key("x"), key("y"), key("\x15"), key("q"), key("\r"),
            paste_key(&a), key("\x15"), key("\x03"),
            key("\x19"), observe(), key("\x1by"), observe(), key("\x1by"), observe(),
        ]);
        assert_eq!(expanded(&result), [a.clone(), "xy".to_owned(), a]);
    }

    #[test]
    fn restoring_queued_messages_keeps_the_drafts_pastes() {
        let content = lines("alpha");
        let queued = |draft: &str| format!("queued\n\n{draft}");
        let restored = |draft: &str| EditorChange::Restore {
            text: queued(draft),
            cursor: queued(draft).len(),
        };
        let set = |draft: &str| EditorChange::Set(queued(draft));
        let same = |draft: &str| EditorChange::Set(draft.to_owned());
        for (change, expected) in [
            (&restored as &dyn Fn(&str) -> EditorChange, queued(&content)),
            (&set, queued(&content)),
            (&same, content.clone()),
        ] {
            let mut pastes = Pastes::default();
            pastes.1 = true;
            let mut before = pastes.insert(content.clone());
            let (mut after, mut undo) = (String::new(), Vec::new());
            let change = change(&before);
            apply_changes(vec![change], &mut before, &mut after, &mut pastes, &mut undo);
            assert_eq!(pastes.expand(&before), expected);
        }
        // Replacing the draft drops its pastes but not the FreePi paste rules.
        let mut pastes = Pastes::default();
        pastes.1 = true;
        let mut before = pastes.insert(content.clone());
        let (mut after, mut undo) = (String::new(), Vec::new());
        apply_changes(
            vec![
                EditorChange::Set("new".into()),
                EditorChange::Paste("a\nb\nc\nd".into()),
            ],
            &mut before,
            &mut after,
            &mut pastes,
            &mut undo,
        );
        assert_eq!(before, "new[paste #1 +4 lines]");
    }

    #[test]
    fn yank_pop_after_tab_completion_leaves_the_completion_alone() {
        let root =
            std::env::temp_dir().join(format!("typo-editor-yank-{}", crate::freepi::new_uuid()));
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("aéééé"), "").unwrap();
        std::fs::write(root.join("keys"), []).unwrap();
        let input = std::fs::File::open(root.join("keys")).unwrap();
        let output = std::fs::File::create(root.join("screen")).unwrap();
        let mut editor = Editor::for_suite(Terminal::for_suite(input, output, 80, 10));
        editor.commands = crate::editor_completion::Catalog::for_files(root.clone());
        let mut keys = [
            "z", "z", "\x15", "@", "a", "\x1b", "\x15", "\x19", "\t", "\x1by", "\r",
        ]
        .into_iter();
        let sent = editor
            .read_with(Vec::new(), "", false, |_, _, _, _| Ok(Vec::new()), |editor| {
                // Let each file lookup finish before the next key.
                if editor.completion_pending {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                    return Ok(Key::Edit(EditKey::RefreshWidgets));
                }
                let Some(key) = keys.next() else {
                    return Ok(Key::Eof);
                };
                editor.term.replay_component_input(key.as_bytes().to_vec());
                editor.term.key()
            })
            .unwrap();
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(sent.as_deref(), Some("@aéééé"));
    }

    /// What a fullscreen terminal reads while the pointer moves with no button
    /// held, and a report the editor has no use for.
    fn idle_keys() -> [Key; 2] {
        let motion = crate::terminal::decode_escape_sequence(
            b"\x1b[<35;5;5M",
            crate::terminal::Mode::FullscreenEditor,
        );
        assert!(matches!(motion, Key::Mouse(_)));
        [motion, Key::Ignore]
    }

    /// Run the key loop over decoded keys. Returns what was sent, and whether an
    /// offer made beforehand still stood once every key had been handled.
    fn drive(keys: Vec<Key>) -> (Option<String>, bool) {
        let root =
            std::env::temp_dir().join(format!("typo-editor-mouse-{}", crate::freepi::new_uuid()));
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("keys"), []).unwrap();
        let input = std::fs::File::open(root.join("keys")).unwrap();
        let output = std::fs::File::create(root.join("screen")).unwrap();
        let mut editor = Editor::for_suite(Terminal::for_suite(input, output, 80, 10));
        editor.stop_agents_offered = Some(std::time::Instant::now());
        let mut stands = false;
        let mut keys = keys.into_iter();
        let sent = editor
            .read_with(Vec::new(), "", false, |_, _, _, _| Ok(Vec::new()), |editor| {
                Ok(keys.next().unwrap_or_else(|| {
                    stands = editor.stop_agents_offered.is_some();
                    Key::Eof
                }))
            })
            .unwrap();
        std::fs::remove_dir_all(root).unwrap();
        (sent, stands)
    }

    #[test]
    fn mouse_motion_keeps_a_pending_jump_and_column() {
        let text = |text: &str| text.chars().map(Key::Text).collect::<Vec<_>>();
        for idle in idle_keys() {
            let mut keys = text("abc");
            keys.extend([Key::Home, Key::Edit(EditKey::JumpForward), idle]);
            keys.extend([Key::Text('c'), Key::Text('|'), Key::Enter]);
            assert_eq!(drive(keys).0.as_deref(), Some("ab|c"));

            let mut keys = text("abcdef");
            keys.push(Key::Edit(EditKey::Newline));
            keys.extend(text("x"));
            keys.push(Key::Edit(EditKey::Newline));
            keys.extend(text("abcdef"));
            keys.extend([Key::Up, idle, Key::Up, Key::Text('|'), Key::Enter]);
            assert_eq!(drive(keys).0.as_deref(), Some("abcdef|\nx\nabcdef"));
        }
    }

    #[test]
    fn mouse_motion_keeps_the_stop_offer() {
        for idle in idle_keys() {
            assert!(drive(vec![idle]).1);
        }
    }

    // Pi's word-navigation tests use a large paste between "hello" and "world".
    #[test]
    fn valid_paste_markers_are_atomic_in_both_directions() {
        let mut pastes = Pastes::default();
        let marker = pastes.insert("x".repeat(1001));
        for back in [true, false] {
            let adjacent = if back {
                format!("hello!{marker}")
            } else {
                format!("{marker}!world")
            };
            for word in [true, false] {
                assert_eq!(pastes.motion(&adjacent, back, word), marker.len());
            }
            let spaced = if back {
                format!("{marker}  ")
            } else {
                format!("  {marker}")
            };
            assert_eq!(pastes.motion(&spaced, back, true), marker.len() + 2);
            assert_eq!(pastes.motion(&spaced, back, false), 1);
            let punct = if back {
                format!("{marker}...")
            } else {
                format!("...{marker}")
            };
            assert_eq!(pastes.motion(&punct, back, true), 3);
            assert_eq!(pastes.motion("[paste #99]", back, false), 1);
        }
    }

    // Ported from packages/tui/test/word-navigation.test.ts in Pi 1.0.0.
    #[test]
    fn word_navigation_stops_at_punctuation_and_skips_whitespace() {
        let cases: &[(&str, &[usize], &[usize])] = &[
            ("hello world", &[5, 11], &[6, 0]),
            ("你好世界 test", &[6, 12, 17], &[13, 6, 0]),
            ("你好，世界", &[6, 9, 15], &[9, 6, 0]),
            ("ภาษาไทย!", &[12, 21, 22], &[21, 12, 0]),
            ("foo.bar", &[3, 4, 7], &[4, 3, 0]),
            ("foo:bar", &[3, 4, 7], &[4, 3, 0]),
            ("path/to/file", &[4, 5, 7, 8, 12], &[8, 7, 5, 4, 0]),
            ("  hello  ", &[7, 9], &[2, 0]),
            ("foo...bar", &[3, 6, 9], &[6, 3, 0]),
        ];
        for &(text, forward, backward) in cases {
            let mut cursor = 0;
            for &next in forward {
                cursor += word_bytes(&text[cursor..], false);
                assert_eq!(cursor, next, "{text}");
            }
            for &next in backward {
                cursor -= word_bytes(&text[..cursor], true);
                assert_eq!(cursor, next, "{text}");
            }
        }
        for backward in [false, true] {
            assert_eq!(word_bytes("", backward), 0);
        }
    }

    #[test]
    fn word_navigation_treats_paste_markers_as_atomic_segments() {
        let pastes = Pastes(vec!["a\nb\nc\nd\ne".into()], false);
        let text = "hello [paste #1 +5 lines] world";
        assert_eq!(text.len() - pastes.motion(text, true, true), 26);
        assert_eq!(26 - pastes.motion(&text[..26], true, true), 6);
        assert_eq!(6 + pastes.motion(&text[6..], false, true), 25);
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        if self.term.is_fullscreen()
            && crate::terminal_image::get_capabilities().images
                == Some(crate::terminal_image::ImageProtocol::Kitty)
        {
            let _ = write!(
                self.term.output,
                "{}",
                crate::terminal_image::delete_all_kitty_images()
            );
        }
    }
}

#[cfg(test)]
fn suite_json_strings(values: Vec<String>) -> json::JsonValue {
    json::JsonValue::Array(values.into_iter().map(json::JsonValue::from).collect())
}

#[cfg(test)]
fn suite_case(case: &json::JsonValue) -> json::JsonValue {
    use std::collections::VecDeque;
    use std::fs::File;
    use std::io::Read;

    let width = case["width"].as_usize().unwrap_or(80);
    let padding = case["padding"].as_usize().unwrap_or(0);
    let directory = std::env::temp_dir().join(format!(
        "pi-editor-suite-{}",
        crate::session::uuid().unwrap()
    ));
    std::fs::create_dir(&directory).unwrap();
    let input_path = directory.join("keys");
    let output_path = directory.join("screen");
    let bytes = Vec::new();
    let mut commands = VecDeque::new();
    for command in case["commands"].members() {
        match command["op"].as_str().unwrap_or("") {
            "key" => {
                let data = command["data"].as_str().unwrap_or("").as_bytes().to_vec();
                commands.push_back(SuiteCommand::ReadKey(data));
            }
            "set" => commands.push_back(SuiteCommand::Set(
                command["text"].as_str().unwrap_or("").to_owned(),
            )),
            "insert" => commands.push_back(SuiteCommand::InsertText(
                command["text"].as_str().unwrap_or("").to_owned(),
            )),
            "padding" => commands.push_back(SuiteCommand::Padding(
                command["value"].as_usize().unwrap_or(padding),
            )),
            "height" => commands.push_back(SuiteCommand::Height(
                command["value"].as_usize().unwrap_or(24),
            )),
            "border_color" => commands.push_back(SuiteCommand::BorderColor(Some((
                command["start"].as_str().unwrap_or("").to_owned(),
                command["end"].as_str().unwrap_or("").to_owned(),
            )))),
            "provider" => commands.push_back(SuiteCommand::Provider(replay_provider(command))),
            "tick" => commands.push_back(SuiteCommand::Tick(
                command["milliseconds"].as_u64().unwrap_or(0),
            )),
            "autocomplete" => commands.push_back(SuiteCommand::Observe("autocomplete")),
            "history" => commands.push_back(SuiteCommand::History(
                command["text"].as_str().unwrap_or("").to_owned(),
            )),
            "reset" => commands.push_back(SuiteCommand::Reset {
                width: command["width"].as_usize().unwrap_or(width),
                height: command["height"].as_usize().unwrap_or(24),
                padding: command["padding"].as_usize().unwrap_or(0),
            }),
            "render" => {
                commands.push_back(SuiteCommand::Width(
                    command["width"].as_usize().unwrap_or(width),
                ));
                commands.push_back(SuiteCommand::Height(
                    command["height"].as_usize().unwrap_or(24),
                ));
                commands.push_back(SuiteCommand::Observe("render"));
            }
            "text" => commands.push_back(SuiteCommand::Observe("text")),
            "cursor" => commands.push_back(SuiteCommand::Observe("cursor")),
            "lines" => commands.push_back(SuiteCommand::Observe("lines")),
            "expanded" => commands.push_back(SuiteCommand::Observe("expanded")),
            other => panic!("unsupported suite command {other}"),
        }
    }
    std::fs::write(&input_path, bytes).unwrap();
    let input = File::open(&input_path).unwrap();
    let output = File::create(&output_path).unwrap();
    let mut editor = Editor::for_suite(Terminal::for_suite(input, output, width, 10));
    editor.set_padding_x(padding);
    for entry in case["history"].members() {
        if let Some(text) = entry.as_str() {
            editor.add_history(text);
        }
    }
    editor.suite.as_mut().unwrap().commands = commands;

    let mut submitted = Vec::new();
    loop {
        match editor
            .read_with(
                Vec::new(),
                "",
                false,
                |_, _, _, _| Ok(Vec::new()),
                |editor| editor.term.key(),
            )
            .unwrap()
        {
            Some(text) => submitted.push(text),
            None => break,
        }
    }
    if let Some(suite) = &editor.suite {
        for provider in &suite.providers {
            if let Err(problem) = provider.finish() {
                panic!("autocomplete replay: {problem}");
            }
        }
    }
    let snapshots = editor
        .suite
        .take()
        .unwrap()
        .snapshots
        .into_iter()
        .map(|snapshot| {
            let before = &snapshot.text[..snapshot.cursor];
            let line = before.matches('\n').count();
            let col = before
                .rsplit('\n')
                .next()
                .unwrap_or("")
                .encode_utf16()
                .count();
            json::object! {
                kind: snapshot.kind,
                text: snapshot.text,
                cursor: { line: line, col: col },
                cursor_byte: snapshot.cursor,
                expanded: snapshot.expanded,
                rows: suite_json_strings(snapshot.rows),
                autocomplete: snapshot.autocomplete,
            }
        })
        .collect::<Vec<_>>();
    drop(editor);
    let mut screen = String::new();
    File::open(&output_path)
        .unwrap()
        .read_to_string(&mut screen)
        .unwrap();
    let _ = std::fs::remove_dir_all(&directory);
    json::object! {
        title: case["title"].as_str().unwrap_or("").to_owned(),
        snapshots: json::JsonValue::Array(snapshots),
        submitted: json::JsonValue::Array(submitted.into_iter().map(json::JsonValue::from).collect()),
        screen: screen,
    }
}

#[cfg(test)]
fn suite_word_wrap(case: &json::JsonValue) -> (bool, String) {
    let args = case["args"].members().collect::<Vec<_>>();
    let line = args.first().and_then(|value| value.as_str()).unwrap_or("");
    let width = args.get(1).and_then(|value| value.as_usize()).unwrap_or(0);
    let expected = case["result"]
        .members()
        .filter_map(|chunk| chunk["text"].as_str())
        .collect::<Vec<_>>();
    let mut rows = Vec::new();
    let mut units: Vec<(usize, &str)> = Vec::new();
    if let Some(segments) = args.get(2).filter(|value| value.is_array()) {
        let mut byte = 0;
        for segment in segments.members() {
            let text = segment["segment"].as_str().unwrap_or("");
            units.push((byte, text));
            byte += text.len();
        }
    } else {
        units.extend(line.grapheme_indices(true));
    }
    crate::display_rows::wrap_line(&mut rows, line, 0, width, &mut units.into_iter());
    let chunks = rows
        .iter()
        .map(|row| line[row.clone()].to_owned())
        .collect::<Vec<_>>();
    let reconstructed = chunks.concat();
    let mut problems = Vec::new();
    if chunks != expected {
        problems.push(format!("chunks {chunks:?} != {expected:?}"));
    }
    for chunk in &chunks {
        let chunk_width = crate::width::visible_width(chunk);
        if chunk_width > width {
            problems.push(format!("chunk {chunk:?} width {chunk_width} > {width}"));
        }
    }
    if reconstructed != line {
        problems.push(format!("reconstructed {reconstructed:?} != {line:?}"));
    }
    (problems.is_empty(), problems.join("; "))
}

#[cfg(test)]
#[test]
fn editor_suite_adapter() {
    // The parity driver supplies the exported cases. A normal `cargo test` run
    // has no case file and should not fail this driver entry point.
    let Ok(path) = std::env::var("PI_EDITOR_SUITE_CASES") else {
        return;
    };
    let cases = json::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut results = Vec::new();
    let mut failures = Vec::new();
    for case in cases["cases"].members() {
        let title = case["title"].as_str().unwrap_or("").to_owned();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| suite_case(case)));
        match result {
            Ok(value) => results.push(value),
            Err(error) => {
                let message = error
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| error.downcast_ref::<&str>().map(|text| (*text).to_owned()))
                    .unwrap_or_else(|| "panic".into());
                failures.push(format!("{title}: {message}"));
                results.push(json::object! { title: title, error: message });
            }
        }
    }
    for case in cases["wrap_cases"].members() {
        let title = case["title"].as_str().unwrap_or("").to_owned();
        let (ok, reason) = suite_word_wrap(case);
        results.push(json::object! { title: title.clone(), ok: ok, error: reason.clone() });
        if !ok {
            failures.push(format!("{title}: {reason}"));
        }
    }
    let output = cases["output"].as_str().unwrap_or("editor-suite-rust.json");
    std::fs::write(output, json::stringify(json::JsonValue::Array(results))).unwrap();
    for failure in &failures {
        eprintln!("MISMATCH {failure}");
    }
    assert!(failures.is_empty(), "{} mismatches", failures.len());
}

#[cfg(test)]
mod agent_esc_tests {
    use super::{AgentEsc, agent_esc};
    use std::time::{Duration, Instant};

    #[test]
    fn running_agents_need_two_presses_within_five_seconds() {
        let start = Instant::now();
        let at = |secs| start + Duration::from_secs(secs);
        let mut offered = None;
        assert_eq!(agent_esc(&mut offered, 0, at(0)), AgentEsc::NoAgents);
        assert_eq!(agent_esc(&mut offered, 3, at(0)), AgentEsc::Offer);
        assert_eq!(agent_esc(&mut offered, 3, at(4)), AgentEsc::Stop);
        assert_eq!(agent_esc(&mut offered, 3, at(5)), AgentEsc::Offer);
        assert_eq!(agent_esc(&mut offered, 3, at(10)), AgentEsc::Offer, "the offer expired");
        // The agents finished in between: the next Esc is an ordinary one.
        assert_eq!(agent_esc(&mut offered, 0, at(11)), AgentEsc::NoAgents);
        assert_eq!(agent_esc(&mut offered, 1, at(12)), AgentEsc::Offer);
    }

    #[test]
    fn the_stop_offer_names_ctrl_c_only_where_it_stops() {
        assert_eq!(super::esc_offer(true), "Press Esc or Ctrl+C again to stop");
        assert_eq!(super::esc_offer(false), "Press Esc again to stop");
    }
}
