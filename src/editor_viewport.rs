//! Scrollable transcript rows for the fullscreen editor.
use crate::display_rows::{DisplayRow, display_rows};
use crate::transcript_search::{
    AltScreenSearchIndex, SearchMatch, SearchOverlay, render_search_overlay,
};
use crate::terminal_image::{
    delete_all_kitty_images, delete_all_kitty_placements, delete_kitty_image,
    get_kitty_image_metadata, get_kitty_image_placement, is_image_line,
};
use std::collections::HashMap;
use std::io::{self, Write};
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation;

/// Upstream `ScrollView` hides a transient auto scrollbar after one second.
const SCROLLBAR_HIDE_DELAY: Duration = Duration::from_secs(1);
/// Upstream `AltScreenFlashContainer.DEFAULT_DURATION_MS`.
pub const FLASH_DURATION: Duration = Duration::from_millis(1000);
/// Matches the terminal image metadata registry's maximum number of live IDs.
const KITTY_RECOVERY_ID_LIMIT: usize = 1000;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Scrollbar {
    #[default]
    Auto,
    Always,
    Hidden,
}
impl Scrollbar {
    pub fn from_setting(value: &str) -> Self {
        match value {
            "always" => Self::Always,
            "hidden" => Self::Hidden,
            _ => Self::Auto,
        }
    }
    fn content_width(self, width: usize) -> usize {
        if self == Self::Always && width > 1 {
            width - 1
        } else {
            width
        }
    }
}

#[derive(Clone, Default)]
pub struct ScrollbarStyles {
    pub track: String,
    pub thumb: String,
    pub indicator: String,
}

/// Theme hooks for transcript search, mirroring Pi's
/// `searchMatchStyle`, `searchCurrentMatchStyle` and navigation button style.
#[derive(Clone)]
pub struct SearchStyles {
    pub match_prefix: String,
    pub match_suffix: String,
    pub current_prefix: String,
    pub current_suffix: String,
    pub button_prefix: String,
    pub button_suffix: String,
    pub button_hover_prefix: String,
    pub button_hover_suffix: String,
}

impl Default for SearchStyles {
    fn default() -> Self {
        Self {
            match_prefix: "\x1b[4m".to_owned(),
            match_suffix: "\x1b[24m".to_owned(),
            current_prefix: "\x1b[1;7m".to_owned(),
            current_suffix: "\x1b[22;27m".to_owned(),
            button_prefix: String::new(),
            button_suffix: String::new(),
            button_hover_prefix: String::new(),
            button_hover_suffix: String::new(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SearchSelectionMode {
    Retain,
    Query,
    Next,
    Previous,
}

struct SearchState {
    open: bool,
    query: String,
    /// Byte offset into `query`, always on a grapheme boundary.
    cursor: usize,
    index: AltScreenSearchIndex,
    matches: Vec<SearchMatch>,
    selected: Option<usize>,
    selected_key: Option<(usize, usize, usize, usize)>,
    anchor_row: usize,
    selection_mode: SearchSelectionMode,
    overlay: SearchOverlay,
    /// Zero-based `(row, column, height, width)` of the painted overlay.
    bounds: Option<(usize, usize, usize, usize)>,
    hovered: Option<bool>,
    previous_label: String,
    next_label: String,
}

impl Default for SearchState {
    fn default() -> Self {
        Self {
            open: false,
            query: String::new(),
            cursor: 0,
            index: AltScreenSearchIndex::default(),
            matches: Vec::new(),
            selected: None,
            selected_key: None,
            anchor_row: 0,
            selection_mode: SearchSelectionMode::Retain,
            overlay: SearchOverlay::default(),
            bounds: None,
            hovered: None,
            previous_label: "Shift+Enter".to_owned(),
            next_label: "Enter".to_owned(),
        }
    }
}

impl SearchState {
    fn reset(&mut self, anchor_row: usize) {
        *self = Self {
            open: true,
            anchor_row,
            selection_mode: SearchSelectionMode::Query,
            ..Self::default()
        };
    }

    fn move_left(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let before = &self.query[..self.cursor];
        self.cursor -= before.graphemes(true).next_back().map_or(1, str::len);
    }

    fn move_right(&mut self) {
        if self.cursor >= self.query.len() {
            return;
        }
        self.cursor += self.query[self.cursor..]
            .graphemes(true)
            .next()
            .map_or(1, str::len);
    }

    fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let start = self.query[..self.cursor]
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(index, _)| index);
        self.query.replace_range(start..self.cursor, "");
        self.cursor = start;
    }

    fn delete_forward(&mut self) {
        if self.cursor >= self.query.len() {
            return;
        }
        let end = self.cursor
            + self.query[self.cursor..]
                .graphemes(true)
                .next()
                .map_or(1, str::len);
        self.query.replace_range(self.cursor..end, "");
    }

    fn word_left(&mut self) {
        let chars: Vec<(usize, char)> = self.query[..self.cursor].char_indices().collect();
        let mut index = chars.len();
        while index > 0 && chars[index - 1].1.is_whitespace() {
            index -= 1;
        }
        while index > 0 && !chars[index - 1].1.is_whitespace() {
            index -= 1;
        }
        self.cursor = chars.get(index).map_or(0, |(at, _)| *at);
    }

    fn word_right(&mut self) {
        let tail = &self.query[self.cursor..];
        let mut offset = 0;
        let mut in_word = false;
        for character in tail.chars() {
            if character.is_whitespace() {
                if in_word {
                    break;
                }
            } else {
                in_word = true;
            }
            offset += character.len_utf8();
        }
        self.cursor += offset;
    }

    fn erase_word(&mut self) {
        let end = self.cursor;
        self.word_left();
        self.query.replace_range(self.cursor..end, "");
    }

    fn kill_end(&mut self) {
        self.query.truncate(self.cursor);
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Scroll {
    Top,
    Bottom,
    PageUp,
    PageDown,
    HalfUp,
    HalfDown,
    LineUp,
    LineDown,
    PreviousPrompt,
    NextPrompt,
}

struct Row {
    message: usize,
    content: DisplayRow,
}

/// A text selection inside the transcript, in content-row and cell columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: (usize, usize),
    pub focus: (usize, usize),
}

impl Selection {
    /// Upstream `getSelectionBounds`: the anchor and focus in reading order,
    /// and no selection while both ends are the same cell.
    fn bounds(self) -> Option<(usize, usize, usize, usize)> {
        let Selection { anchor, focus } = self;
        if anchor == focus {
            return None;
        }
        Some(if anchor <= focus {
            (anchor.0, anchor.1, focus.0, focus.1)
        } else {
            (focus.0, focus.1, anchor.0, anchor.1)
        })
    }
}

#[derive(Clone)]
struct Flash {
    message: String,
    expires: Instant,
}

#[derive(Clone, Copy)]
struct CachedKittyImage {
    transmission_generation: u64,
    transmission_bytes: usize,
    estimated_decoded_bytes: f64,
}

/// Pi `AltScreenTui`'s uploaded-image cache: placement-only repaints reuse an
/// existing transmission, and old offscreen images are freed by ID.
#[derive(Default)]
struct KittyCache {
    uploaded: HashMap<u64, CachedKittyImage>,
    order: Vec<u64>,
    recovery_ids: Vec<u64>,
    deletes_in_frame: Vec<u64>,
}

impl KittyCache {
    fn prepare(&mut self, lines: Vec<String>) -> (Vec<String>, String) {
        // Multiple draws can share a frame. Retire deletes only after the
        // editor confirms the entire frame reached the terminal.
        let mut deletion = String::new();
        for image_id in self.recovery_ids.drain(..) {
            deletion.push_str(&delete_kitty_image(image_id));
            self.deletes_in_frame.push(image_id);
        }

        let mut visible = std::collections::HashSet::new();
        let lines = lines
            .into_iter()
            .map(|line| {
                let Some(placement) = get_kitty_image_placement(&line) else {
                    return line;
                };
                let image_id = placement.image_id;
                visible.insert(image_id);
                let cached = self.uploaded.remove(&image_id);
                self.order.retain(|id| *id != image_id);
                self.uploaded.insert(
                    image_id,
                    CachedKittyImage {
                        transmission_generation: placement.transmission_generation,
                        transmission_bytes: placement.transmission_bytes,
                        estimated_decoded_bytes: placement.estimated_decoded_bytes,
                    },
                );
                self.order.push(image_id);
                if cached.is_some_and(|cached| {
                    cached.transmission_generation == placement.transmission_generation
                }) {
                    placement.replacement_line
                } else {
                    line
                }
            })
            .collect();

        let mut offscreen_count = 0;
        let mut offscreen_transmission_bytes = 0;
        let mut offscreen_decoded_bytes = 0.0;
        for (image_id, cached) in &self.uploaded {
            if visible.contains(image_id) {
                continue;
            }
            offscreen_count += 1;
            offscreen_transmission_bytes += cached.transmission_bytes;
            offscreen_decoded_bytes += cached.estimated_decoded_bytes;
        }

        for image_id in self.order.clone() {
            if offscreen_count <= 16
                && offscreen_transmission_bytes <= 32 * 1024 * 1024
                && offscreen_decoded_bytes <= 64.0 * 1024.0 * 1024.0
            {
                break;
            }
            if visible.contains(&image_id) {
                continue;
            }
            let Some(cached) = self.uploaded.remove(&image_id) else {
                continue;
            };
            self.order.retain(|id| *id != image_id);
            deletion.push_str(&delete_kitty_image(image_id));
            self.deletes_in_frame.push(image_id);
            offscreen_count -= 1;
            offscreen_transmission_bytes =
                offscreen_transmission_bytes.saturating_sub(cached.transmission_bytes);
            offscreen_decoded_bytes -= cached.estimated_decoded_bytes;
        }
        (lines, deletion)
    }
}

/// What the user started: a prompt, or a `!command`, which the session records like a
/// message. A note belongs before whichever of these came after it.
fn starts_turn((prompt, text): &(bool, String)) -> bool {
    *prompt
        || (text.contains('!')
            && crate::transcript_search::strip_terminal_sequences(text)
                .trim_start_matches('\n')
                .starts_with(" ! "))
}

/// Insert each note after the messages of the turn it followed: before the next
/// prompt or shell command, or at the end.
fn with_notes(messages: Vec<(bool, String)>, notes: &[(usize, String)]) -> Vec<(bool, String)> {
    let mut out = Vec::with_capacity(messages.len() + notes.len());
    let mut pending = notes.iter().peekable();
    let mut prompts = 0;
    for mut message in messages {
        if starts_turn(&message) {
            let mut noted = false;
            while let Some((_, text)) = pending.next_if(|(at, _)| *at <= prompts) {
                out.push((false, text.clone()));
                noted = true;
            }
            // A prompt brings its own leading row; a shell command needs one here.
            if noted && !message.0 && !message.1.starts_with('\n') {
                message.1.insert(0, '\n');
            }
            prompts += 1;
        }
        out.push(message);
    }
    out.extend(pending.map(|(_, text)| (false, text.clone())));
    out
}

fn laid_out(text: &str, width: usize) -> Option<String> {
    #[cfg(any(unix, windows))]
    return crate::interactive::laid_out(text, width);
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (text, width);
        None
    }
}

/// The rows of one transcript entry, laid out again if it is marked for that.
fn rows_of(text: &str, width: usize) -> Vec<DisplayRow> {
    let width = width.max(1);
    display_rows(laid_out(text, width).as_deref().unwrap_or(text), width)
}

/// The last messages of a transcript, kept for [`Recent::tail`].
pub(crate) struct Recent {
    messages: Vec<(bool, String)>,
    scrollbar: Scrollbar,
}

impl Recent {
    /// The newest `count` rows of the transcript wrapped at `width`, without touching
    /// what is on screen.
    pub(crate) fn tail(&self, width: usize, count: usize) -> Vec<String> {
        let width = self.scrollbar.content_width(width.max(1));
        let mut rows = Vec::new();
        for (_, text) in self.messages.iter().rev() {
            if rows.len() >= count {
                break;
            }
            let help = laid_out(text, width);
            let source = help.as_deref().unwrap_or(text);
            let wrapped = display_rows(source, width);
            rows.extend(wrapped.iter().rev().map(|row| crate::width::normalize_terminal_text(row.text(source)).to_string()));
        }
        rows.truncate(count);
        rows.reverse();
        rows
    }
}

pub struct Viewport {
    messages: Vec<(bool, String)>,
    /// Command notices, which the session does not record, with the number of user
    /// prompts before each, so a resize that reloads the transcript can put them back.
    notes: Vec<(usize, String)>,
    /// Set before a reload that shows the same session (a resize), so `replace_messages`
    /// keeps `notes`; any other reload drops them.
    pub keep_notes: bool,
    rows: Vec<Row>,
    prompts: Vec<usize>,
    /// Terminal width, including the scrollbar column.
    width: usize,
    /// Width used to wrap transcript rows.
    layout_width: usize,
    height: usize,
    /// Transcript rows the last draw put on screen (0 before any draw); fewer
    /// than `height` when the jump pill has its own row.
    painted: usize,
    top: usize,
    follow: bool,
    scrollbar: Scrollbar,
    styles: ScrollbarStyles,
    transient_scrollbar: bool,
    scrollbar_hide_at: Option<Instant>,
    selection: Option<Selection>,
    selection_press_active: bool,
    media_drag: Option<crate::media::Drag>,
    /// While the scrollbar is held: the row of the thumb under the pointer.
    scrollbar_drag: Option<usize>,
    last_click: Option<(Instant, usize, usize, u8)>,
    click_selection_count: u8,
    flashes: Vec<Flash>,
    has_live_tail: bool,
    dirty: bool,
    fullscreen: bool,
    kitty: KittyCache,
    kitty_started: bool,
    kitty_epoch: u64,
    /// Pi's `followSuppressedAtEnd`: search can scroll to the newest row
    /// without re-enabling follow mode.
    follow_suppressed_at_end: bool,
    search: SearchState,
    search_styles: SearchStyles,
    diff_pane: Option<DiffPane>,
}

struct DiffPane {
    path: std::path::PathBuf,
    title: String,
    stats: String,
    lines: Vec<String>,
    scroll: usize,
}

/// Set from `tuiMode`: regular mode leaves the mouse to the terminal, so it has no diff pane.
pub(crate) static REGULAR_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The diff pane opens only at this width and above.
pub(crate) const DIFF_PANE_WIDTH: usize = 80;
/// What the diff pane reads and keeps: it loads on the thread that draws the screen.
const DIFF_LINES: usize = 1500;
const DIFF_BYTES: usize = 4 << 20;
const FILE_BYTES: u64 = 256 << 10;

/// Where the hunks start: `---` and `+++` above this are file headers, below it changed lines.
fn first_hunk(lines: &[String]) -> usize {
    lines.iter().position(|l| l.starts_with("@@")).unwrap_or(lines.len())
}

impl DiffPane {
    fn load(path: std::path::PathBuf) -> Self {
        let title = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_owned)
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        let (lines, stats) = Self::read(&path).unwrap_or_else(|why| (vec![why], "+0 -0".into()));
        Self {
            path,
            title,
            stats,
            lines,
            scroll: 0,
        }
    }

    /// The rows to show and the `+N -M` count, or why there are none.
    fn read(path: &std::path::Path) -> Result<(Vec<String>, String), String> {
        // Opening a FIFO would wait for a writer for good, and a device may never end.
        if std::fs::metadata(path).is_ok_and(|meta| !meta.is_file()) {
            return Err(format!("(Not a regular file: {})", path.display()));
        }
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."));
        let in_repository = std::path::absolute(parent)
            .is_ok_and(|dir| dir.ancestors().any(|d| d.join(".git").exists()));
        if in_repository && let Some(name) = path.file_name() {
            let failed = |error: crate::Error| {
                format!("(Could not read the diff: {})", crate::interactive::strip_ansi_and_controls(&error.to_string(), false))
            };
            let name = name.to_string_lossy();
            // The hardened runner: the repository's config cannot make git run a program.
            let (git, _) = crate::subagent::git_inspect::Git::open(parent).map_err(failed)?;
            if git.run(&["rev-parse", "--verify", "--quiet", "HEAD"], 256).is_ok() {
                let patch = git
                    .run(
                        &["diff", "--no-ext-diff", "--no-textconv", "--no-color", "--ignore-submodules=all", "HEAD", "--", &name],
                        DIFF_BYTES + 1,
                    )
                    .map_err(failed)?;
                if !patch.is_empty() {
                    return Ok(Self::patch(&patch));
                }
                if git.run(&["ls-files", "--error-unmatch", "--", &name], 4096).is_ok() {
                    return Ok((vec![format!("(No uncommitted changes in {})", path.display())], "+0 -0".into()));
                }
            }
        }
        Self::new_file(path)
    }

    fn patch(patch: &str) -> (Vec<String>, String) {
        let cut = patch.len() > DIFF_BYTES;
        let (mut added, mut removed, mut in_hunk) = (0usize, 0usize, false);
        let (mut lines, mut hidden) = (Vec::new(), 0usize);
        for line in patch.lines() {
            if line.starts_with("diff --git ") {
                in_hunk = false;
            } else if line.starts_with("@@") {
                in_hunk = true;
            } else if in_hunk && line.starts_with('+') {
                added += 1;
            } else if in_hunk && line.starts_with('-') {
                removed += 1;
            }
            if lines.len() < DIFF_LINES {
                lines.push(crate::interactive::strip_ansi_and_controls(line, false));
            } else {
                hidden += 1;
            }
        }
        if cut {
            lines.push("… the rest of the diff is not shown".into());
        } else if hidden > 0 {
            lines.push(format!("… {hidden} more lines not shown"));
        }
        let more = if cut { " or more" } else { "" };
        (lines, format!("+{added} -{removed}{more}"))
    }

    /// An untracked file, or one outside a repository: every line is new.
    fn new_file(path: &std::path::Path) -> Result<(Vec<String>, String), String> {
        use std::io::Read as _;
        let unreadable = |_| format!("(Could not read diff or file: {})", path.display());
        let file = std::fs::File::open(path).map_err(unreadable)?;
        let size = file.metadata().map_err(unreadable)?.len();
        if size > FILE_BYTES {
            return Err(format!(
                "(New file {} is {} KiB — too large for inline diff preview)",
                path.display(),
                size / 1024
            ));
        }
        let mut bytes = Vec::new();
        // Bounded again: the file may have grown since it was measured.
        file.take(FILE_BYTES).read_to_end(&mut bytes).map_err(unreadable)?;
        if bytes.contains(&0) {
            return Err(format!("(Binary file: {})", path.display()));
        }
        let content = String::from_utf8_lossy(&bytes);
        let total = content.lines().count();
        let mut lines = vec![format!("@@ new file: {} @@", path.display())];
        for (idx, line) in content.lines().take(DIFF_LINES).enumerate() {
            lines.push(format!(
                "+{:>4} {}",
                idx + 1,
                crate::interactive::strip_ansi_and_controls(line, false)
            ));
        }
        if total > DIFF_LINES {
            lines.push(format!("… {} more lines not shown", total - DIFF_LINES));
        }
        Ok((lines, format!("+{total} -0")))
    }
}

impl Viewport {
    pub fn new(
        messages: Vec<(bool, String)>,
        scrollbar: Scrollbar,
        styles: ScrollbarStyles,
        fullscreen: bool,
    ) -> Self {
        Self {
            messages,
            rows: Vec::new(),
            prompts: Vec::new(),
            width: 0,
            layout_width: 0,
            height: 0,
            painted: 0,
            top: 0,
            follow: true,
            scrollbar,
            styles,
            transient_scrollbar: false,
            scrollbar_hide_at: None,
            selection: None,
            selection_press_active: false,
            media_drag: None,
            scrollbar_drag: None,
            last_click: None,
            click_selection_count: 0,
            flashes: Vec::new(),
            has_live_tail: false,
            dirty: true,
            fullscreen,
            kitty: KittyCache::default(),
            kitty_started: false,
            kitty_epoch: crate::terminal_image::uploads_epoch(),
            follow_suppressed_at_end: false,
            search: SearchState::default(),
            search_styles: SearchStyles::default(),
            diff_pane: None,
            notes: Vec::new(),
            keep_notes: false,
        }
    }

    fn reflow(&mut self, width: usize) {
        self.layout_width = width;
        self.rows.clear();
        self.prompts.clear();
        for (i, (prompt, text)) in self.messages.iter().enumerate() {
            if *prompt {
                self.prompts.push(self.rows.len());
            }
            let own = laid_out(text, width);
            self.rows.extend(display_rows(own.as_deref().unwrap_or(text), width).into_iter().map(|content| Row {
                message: i,
                // Rows are read from the stored message, so a new layout carries its own text.
                content: match (&own, content) {
                    (Some(own), DisplayRow::Plain(range)) => DisplayRow::Styled(own[range].to_owned()),
                    (_, content) => content,
                },
            }));
        }
    }

    /// The end of the transcript, to wrap later for a size not known yet.
    pub(crate) fn recent(&self) -> Recent {
        Recent {
            messages: self.messages[self.messages.len().saturating_sub(200)..].to_vec(),
            scrollbar: self.scrollbar,
        }
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Keep command notices and the live transcript in sync through reflow.
    fn replace_media(&mut self, changes: impl IntoIterator<Item = crate::media::Change>) -> bool {
        let mut changed = false;
        for change in changes {
            for (_, text) in self.messages.iter_mut().filter(|(user, _)| !user) {
                if text.contains(&change.old) {
                    *text = text.replace(&change.old, &change.new);
                    changed = true;
                }
            }
            for (_, note) in &mut self.notes {
                if note.contains(&change.old) {
                    *note = note.replace(&change.old, &change.new);
                }
            }
        }
        changed
    }

    pub fn refresh_audio(&mut self) {
        if self.replace_media(crate::media::update_audio()) {
            self.reflow(self.layout_width.max(1));
            self.dirty = true;
        }
    }

    pub fn media_pointer(&mut self, mouse: crate::terminal::Mouse) -> Result<bool, crate::Error> {
        if mouse.release {
            return Ok(self.media_drag.take().is_some());
        }
        if mouse.drag() && mouse.button & 3 == 0 && let Some(drag) = &mut self.media_drag {
            let change = crate::media::rotate(drag, mouse.x, mouse.y);
            if self.replace_media(change) {
                self.reflow(self.layout_width.max(1));
                self.dirty = true;
            }
            return Ok(true);
        }
        if !mouse.left_press() || mouse.y >= self.painted_rows() {
            return Ok(false);
        }
        self.media_drag = None;
        let index = self.top.saturating_add(mouse.y);
        let Some(row) = self.rows.get(index) else { return Ok(false) };
        let Some((false, text)) = self.messages.get(row.message) else { return Ok(false) };
        let first = self.rows.partition_point(|r| r.message < row.message);
        if let Some(drag) = crate::media::press(text, index - first, mouse.x, mouse.y, self.layout_width)? {
            self.media_drag = drag;
            self.refresh_audio();
            return Ok(true);
        }
        Ok(false)
    }

    pub fn presentation_succeeded(&mut self) {
        self.kitty.deletes_in_frame.clear();
    }

    /// A failed write may have lost both image uploads and eviction commands.
    /// Delete even offscreen IDs before retrying visible transmissions.
    pub fn presentation_failed(&mut self) {
        self.dirty = true;
        let kitty = &mut self.kitty;
        for id in kitty.uploaded.keys().copied().chain(kitty.deletes_in_frame.drain(..)) {
            if kitty.recovery_ids.len() < KITTY_RECOVERY_ID_LIMIT && !kitty.recovery_ids.contains(&id) {
                kitty.recovery_ids.push(id);
            }
        }
        kitty.uploaded.clear();
        kitty.order.clear();
        self.kitty_started = false;
    }

    /// Notices are painted when they are printed. After a theme change they are kept
    /// without their colours, in the new theme's text colour, rather than dropped.
    pub fn uncolour_notes(&mut self) {
        for (_, note) in &mut self.notes {
            // The mark says how the notice is laid out, so it is not a colour to lose.
            #[cfg(any(unix, windows))]
            let mark = [crate::interactive::HELP_MARK, crate::interactive::NOTE_MARK, crate::interactive::TIP_MARK]
                .into_iter()
                .find(|mark| note.contains(mark));
            #[cfg(not(any(unix, windows)))]
            let mark: Option<&str> = None;
            let text = crate::transcript_search::strip_terminal_sequences(note);
            *note = match mark {
                Some(mark) => {
                    let body = text.trim_start_matches('\n');
                    format!("{}{mark}{body}", &text[..text.len() - body.len()])
                }
                None => text,
            };
        }
        self.keep_notes = true;
    }

    pub fn replace_messages(&mut self, messages: Vec<(bool, String)>) {
        self.has_live_tail = false;
        self.messages = if std::mem::take(&mut self.keep_notes) {
            with_notes(messages, &self.notes)
        } else {
            self.notes.clear();
            messages
        };
        self.reflow(self.layout_width.max(1));
        let bottom = self.rows.len().saturating_sub(self.height);
        self.top = if self.follow {
            bottom
        } else {
            self.top.min(bottom)
        };
        self.follow = self.top == bottom;
        if self.rows.len() <= self.height {
            self.transient_scrollbar = false;
            self.scrollbar_hide_at = None;
        }
        self.selection = None;
        self.selection_press_active = false;
        if self.top < bottom {
            self.follow_suppressed_at_end = false;
        }
        self.dirty = true;
    }

    /// Add lines printed by a running turn below the transcript, keeping the
    /// reader's scroll position and selection.
    pub fn append(&mut self, text: &str) {
        self.push(false, text);
    }

    /// Record a notice already shown as part of a turn's output, so a resize reload
    /// puts it back after that turn.
    pub fn remember_note(&mut self, text: &str) {
        let prompts = self.messages.iter().filter(|message| starts_turn(message)).count();
        self.notes.push((prompts, text.replace('\r', "")));
    }

    /// Append a command notice that a resize must not lose.
    pub fn append_note(&mut self, text: &str) {
        let prompts = self.messages.iter().filter(|message| starts_turn(message)).count();
        self.push(false, text);
        if let Some((_, pushed)) = self.messages.last() {
            self.notes.push((prompts, pushed.clone()));
        }
    }

    /// Replace the trailing non-user status message if its plain text contains
    /// `marker`, otherwise append `text`. Prevents repeated shortcuts like
    /// `Shift+Tab` from stacking duplicate status lines in the transcript.
    /// Take back a status line that no longer holds.
    pub fn drop_status(&mut self, marker: &str) {
        // First, so a reply still streaming is never taken for the status line.
        self.clear_live_tail();
        let Some(index) = self
            .messages
            .iter()
            .rposition(|(prompt, text)| !prompt && text.contains(marker))
        else {
            return;
        };
        // Emptied rather than removed: rows and notes refer to messages by index.
        self.messages[index].1.clear();
        for (_, note) in &mut self.notes {
            if note.contains(marker) {
                note.clear();
            }
        }
        self.reflow(self.layout_width.max(1));
        if self.follow {
            self.top = self.rows.len().saturating_sub(self.height);
        }
        self.dirty = true;
    }

    pub fn replace_or_append_status(&mut self, marker: &str, text: &str) {
        self.clear_live_tail();
        if let Some((false, last)) = self.messages.last_mut()
            && last.contains(marker)
        {
            *last = text.to_owned();
            let width = self.layout_width.max(1);
            self.reflow(width);
            if self.follow {
                self.top = self.rows.len().saturating_sub(self.height);
            }
            self.dirty = true;
            return;
        }
        self.push(false, text);
    }

    /// Remove earlier rows belonging to a multiline partial tool result.
    pub fn rewind_output(&mut self, mut count: usize) {
        self.clear_live_tail();
        let mut changed = self.messages.len();
        // Notices written below the reply are not lines of it.
        let mut notices = Vec::new();
        while count > 0 {
            let index = self.messages.len().saturating_sub(1);
            let Some((false, last)) = self.messages.last_mut() else {
                break;
            };
            changed = index;
            let line = if let Some(at) = last.rfind('\n') {
                let line = last.split_off(at + 1);
                last.pop();
                line
            } else {
                self.messages.pop().map(|(_, text)| text).unwrap_or_default()
            };
            if line.contains(crate::turn_input::LIVE_NOTE) {
                notices.push(line);
            } else {
                count -= 1;
            }
        }
        self.rows
            .truncate(self.rows.partition_point(|row| row.message < changed));
        if let Some((_, text)) = self.messages.get(changed) {
            self.rows.extend(
                rows_of(text, self.layout_width.max(1))
                    .into_iter()
                    .map(|content| Row {
                        message: changed,
                        content,
                    }),
            );
        }
        if !notices.is_empty() {
            notices.reverse();
            self.push(false, &notices.join("\n"));
        }
        self.dirty = true;
    }

    /// Like `append`, for a prompt that prompt-to-prompt scrolling stops at.
    /// Submitting a new prompt always re-pins the viewport to the bottom so the
    /// new turn is immediately visible even if the user had scrolled up.
    pub fn append_prompt(&mut self, text: &str) {
        self.follow = true;
        self.follow_suppressed_at_end = false;
        self.push(true, text);
        self.top = self.rows.len().saturating_sub(self.height);
        self.dirty = true;
    }

    /// Clear the live unterminated streaming tail row(s), if present.
    pub fn clear_live_tail(&mut self) -> bool {
        if !self.has_live_tail {
            return false;
        }
        self.has_live_tail = false;
        if let Some(idx) = self.messages.len().checked_sub(1) {
            self.messages.pop();
            self.rows
                .truncate(self.rows.partition_point(|row| row.message < idx));
            if self.follow {
                self.top = self.rows.len().saturating_sub(self.height);
            }
            self.dirty = true;
        }
        true
    }

    /// Update the live unterminated streaming response directly below the last
    /// transcript message so streamed tokens stay in place instead of appearing
    /// at the bottom prompt frame and jumping up when the turn completes.
    pub fn set_live_tail(&mut self, text: &str) -> bool {
        let text = text.replace('\r', "");
        let text = text.strip_suffix('\n').unwrap_or(&text);
        if text.is_empty() {
            return self.clear_live_tail();
        }
        if self.has_live_tail {
            if self.messages.last().is_some_and(|(_, last)| last == text) {
                return false;
            }
            let idx = self.messages.len() - 1;
            self.messages[idx].1 = text.to_owned();
            self.rows
                .truncate(self.rows.partition_point(|row| row.message < idx));
            if self.layout_width > 0 {
                let rows = rows_of(&self.messages[idx].1, self.layout_width);
                self.rows.extend(rows.into_iter().map(|content| Row {
                    message: idx,
                    content,
                }));
            }
            if self.follow {
                self.top = self.rows.len().saturating_sub(self.height);
            }
            self.dirty = true;
            true
        } else {
            self.push(false, text);
            self.has_live_tail = true;
            true
        }
    }

    fn push(&mut self, prompt: bool, text: &str) {
        self.clear_live_tail();
        let text = text.replace('\r', "");
        let text = text.strip_suffix('\n').unwrap_or(&text).to_owned();
        let index = self.messages.len();
        self.messages.push((prompt, text));
        // Before the first draw there is no width; drawing wraps every message.
        if self.layout_width > 0 {
            if prompt {
                self.prompts.push(self.rows.len());
            }
            let rows = rows_of(&self.messages[index].1, self.layout_width);
            self.rows.extend(rows.into_iter().map(|content| Row {
                message: index,
                content,
            }));
        }
        if self.follow {
            self.top = self.rows.len().saturating_sub(self.height);
        }
        self.dirty = true;
    }

    pub fn set_search_styles(&mut self, styles: SearchStyles) {
        self.search_styles = styles;
        self.dirty = true;
    }

    pub fn set_search_labels(&mut self, previous: String, next: String) {
        if self.search.previous_label == previous && self.search.next_label == next {
            return;
        }
        self.search.previous_label = previous;
        self.search.next_label = next;
        self.dirty = true;
    }

    pub fn search_open(&self) -> bool {
        self.search.open
    }

    #[cfg(test)]
    pub fn search_overlay_bounds(&self) -> Option<(usize, usize, usize, usize)> {
        self.search.open.then_some(self.search.bounds).flatten()
    }

    #[cfg(test)]
    pub fn search_result(&self) -> (Option<usize>, usize) {
        (self.search.selected, self.search.matches.len())
    }

    #[cfg(test)]
    pub fn search_query(&self) -> &str {
        &self.search.query
    }

    /// Search keys repaint even when the edit is a no-op (Delete at the end,
    /// Left at the start), so the prompt frame cannot clear the overlay.
    pub fn search_touch(&mut self) {
        self.dirty = true;
    }

    pub fn open_search(&mut self) {
        if !self.search.open {
            self.search.reset(self.top);
            self.dirty = true;
        }
    }

    pub fn close_search(&mut self) {
        if self.search.open {
            let previous = std::mem::take(&mut self.search.previous_label);
            let next = std::mem::take(&mut self.search.next_label);
            self.search = SearchState {
                previous_label: previous,
                next_label: next,
                ..SearchState::default()
            };
            self.dirty = true;
        }
    }

    fn query_changed(&mut self) {
        self.search.anchor_row = self
            .search
            .selected
            .and_then(|index| self.search.matches.get(index))
            .and_then(|search_match| search_match.segments.first())
            .map_or(self.top, |segment| segment.row);
        self.search.selection_mode = SearchSelectionMode::Query;
        self.dirty = true;
    }

    pub fn search_insert(&mut self, text: &str) {
        if !self.search.open {
            return;
        }
        let text: String = text
            .chars()
            .filter(|character| !character.is_control() || *character == '\n' || *character == '\t')
            .map(|character| if matches!(character, '\n' | '\t') { ' ' } else { character })
            .collect();
        if text.is_empty() {
            return;
        }
        self.search.query.insert_str(self.search.cursor, &text);
        self.search.cursor += text.len();
        self.query_changed();
    }

    pub fn search_backspace(&mut self) {
        if self.search.open && self.search.cursor > 0 {
            self.search.backspace();
            self.query_changed();
        }
    }

    pub fn search_delete_forward(&mut self) {
        if self.search.open && self.search.cursor < self.search.query.len() {
            self.search.delete_forward();
            self.query_changed();
        }
    }

    pub fn search_move_left(&mut self) {
        if self.search.open {
            self.search.move_left();
            self.dirty = true;
        }
    }

    pub fn search_move_right(&mut self) {
        if self.search.open {
            self.search.move_right();
            self.dirty = true;
        }
    }

    pub fn search_word_left(&mut self) {
        if self.search.open {
            self.search.word_left();
            self.dirty = true;
        }
    }

    pub fn search_word_right(&mut self) {
        if self.search.open {
            self.search.word_right();
            self.dirty = true;
        }
    }

    pub fn search_home(&mut self) {
        if self.search.open {
            self.search.cursor = 0;
            self.dirty = true;
        }
    }

    pub fn search_end(&mut self) {
        if self.search.open {
            self.search.cursor = self.search.query.len();
            self.dirty = true;
        }
    }

    pub fn search_erase_word(&mut self) {
        if self.search.open && self.search.cursor > 0 {
            self.search.erase_word();
            self.query_changed();
        }
    }

    pub fn search_kill_end(&mut self) {
        if self.search.open && self.search.cursor < self.search.query.len() {
            self.search.kill_end();
            self.query_changed();
        }
    }

    pub fn search_clear(&mut self) {
        if self.search.open && !self.search.query.is_empty() {
            self.search.query.clear();
            self.search.cursor = 0;
            self.query_changed();
        }
    }

    pub fn search_navigate(&mut self, forward: bool) {
        if self.search.open && !self.search.query.trim().is_empty() {
            self.search.selection_mode = if forward {
                SearchSelectionMode::Next
            } else {
                SearchSelectionMode::Previous
            };
            self.dirty = true;
        }
    }

    /// Handle a pointer event while search is open. Returns whether search
    /// consumed it; wheel reports always fall through to transcript scrolling.
    pub fn search_pointer(&mut self, x: usize, y: usize, button: u8, release: bool) -> bool {
        if !self.search.open {
            return false;
        }
        if button & 64 != 0 {
            return false;
        }
        let Some((row, column, height, width)) = self.search.bounds else {
            return false;
        };
        let inside = x >= column && x < column + width && y >= row && y < row + height;
        if !inside {
            if self.search.hovered.take().is_some() {
                self.dirty = true;
            }
            return false;
        }
        let direction = self
            .search
            .overlay
            .navigation_direction(y - row, x - column);
        if self.search.hovered != direction {
            self.search.hovered = direction;
            self.dirty = true;
        }
        if direction.is_none() || release || button & 3 != 0 {
            return true;
        }
        self.search_navigate(direction == Some(true));
        true
    }

    /// Scroll the transcript a page at a time while search keeps focus.
    pub fn search_page(&mut self, forward: bool) {
        let page = self.height.saturating_sub(4).max(1) as i64;
        self.scroll_lines(if forward { page } else { -page });
    }

    pub fn set_scrollbar(&mut self, scrollbar: Scrollbar) {
        if self.scrollbar == scrollbar {
            return;
        }
        self.scrollbar = scrollbar;
        if scrollbar == Scrollbar::Auto {
            if self.transient_scrollbar {
                self.scrollbar_hide_at = Some(Instant::now() + SCROLLBAR_HIDE_DELAY);
            }
        } else {
            self.transient_scrollbar = false;
            self.scrollbar_hide_at = None;
        }
        self.dirty = true;
    }

    pub fn set_styles(&mut self, styles: ScrollbarStyles) {
        self.styles = styles;
        self.dirty = true;
    }

    pub fn scrolled_rows(&self) -> Option<Vec<String>> {
        (!self.follow).then(|| {
            self.rows
                .iter()
                .skip(self.top)
                .take(self.height)
                .map(|row| row.content.text(&self.messages[row.message].1).to_owned())
                .collect()
        })
    }

    pub fn scrollbar_visible(&self) -> bool {
        match self.scrollbar {
            Scrollbar::Always => self.height > 0,
            Scrollbar::Auto => self.rows.len() > self.height && self.transient_scrollbar,
            Scrollbar::Hidden => false,
        }
    }

    pub fn pending_hide(&self) -> Option<Duration> {
        self.scrollbar_hide_at
            .map(|at| at.saturating_duration_since(Instant::now()))
    }

    pub fn hide_scrollbar_if_due(&mut self, now: Instant) -> bool {
        if self.scrollbar_hide_at.is_some_and(|at| now >= at) {
            self.scrollbar_hide_at = None;
            self.transient_scrollbar = false;
            self.dirty = true;
            true
        } else {
            false
        }
    }

    fn mark_scrollbar_activity(&mut self) {
        if self.scrollbar != Scrollbar::Auto || self.rows.len() <= self.height {
            return;
        }
        self.transient_scrollbar = true;
        self.scrollbar_hide_at = Some(Instant::now() + SCROLLBAR_HIDE_DELAY);
    }

    /// Visible height in terminal rows; zero before the first draw.
    pub fn height(&self) -> usize {
        self.height
    }

    /// Scroll by `delta` rows (negative scrolls up), like upstream `scrollBy`.
    pub fn scroll_lines(&mut self, delta: i64) {
        let bottom = self.rows.len().saturating_sub(self.height);
        let next = (self.top as i64)
            .saturating_add(delta)
            .clamp(0, bottom as i64) as usize;
        if next != self.top {
            self.top = next;
            self.mark_scrollbar_activity();
        }
        self.follow_suppressed_at_end = false;
        self.follow = next == bottom;
        self.dirty = true;
    }

    fn scroll_to(&mut self, target: usize, disable_follow: bool) {
        let bottom = self.rows.len().saturating_sub(self.height);
        let next = target.min(bottom);
        let suppressed = disable_follow && next == bottom;
        let following = !suppressed && self.follow && next == bottom;
        if next == self.top
            && following == self.follow
            && suppressed == self.follow_suppressed_at_end
        {
            return;
        }
        let moved = next != self.top;
        self.top = next;
        self.follow = following;
        self.follow_suppressed_at_end = suppressed;
        if moved {
            self.mark_scrollbar_activity();
        }
        self.dirty = true;
    }

    fn painted_rows(&self) -> usize {
        if self.painted == 0 { self.height } else { self.painted }
    }

    /// Content row under `screen_row` (zero-based terminal row), clamped to the
    /// transcript like upstream `getScrollSelectionPoint`.
    fn content_row(&self, screen_row: usize) -> usize {
        let row = self
            .top
            .saturating_add(screen_row.min(self.painted_rows().saturating_sub(1)));
        row.min(self.rows.len().saturating_sub(1))
    }

    pub fn start_selection(&mut self, screen_row: usize, column: usize) {
        self.selection_press_active = true;
        let content_row = self.content_row(screen_row);
        let now = Instant::now();
        let count = match self.last_click {
            Some((at, prev_row, prev_col, prev_count))
                if now.duration_since(at) <= Duration::from_millis(400)
                    && prev_row == content_row
                    && (prev_count >= 2 || prev_col.abs_diff(column) <= 1) =>
            {
                if prev_count >= 3 { 1 } else { prev_count + 1 }
            }
            _ => 1,
        };
        self.last_click = Some((now, content_row, column, count));
        self.click_selection_count = count;

        if count == 2
            && let Some((word_start, word_end)) = self.word_bounds_at(content_row, column)
        {
            self.selection = Some(Selection {
                anchor: (content_row, word_start),
                focus: (content_row, word_end),
            });
            self.dirty = true;
            return;
        }
        if count == 3
            && let Some((line_start, line_end)) = self.line_bounds_at(content_row)
        {
            self.selection = Some(Selection {
                anchor: (content_row, line_start),
                focus: (content_row, line_end),
            });
            self.dirty = true;
            return;
        }
        let point = (content_row, column);
        self.selection = Some(Selection {
            anchor: point,
            focus: point,
        });
        self.dirty = true;
    }

    fn word_bounds_at(&self, content_row: usize, column: usize) -> Option<(usize, usize)> {
        let text = self.row_text(content_row);
        let cells = cell_spans(text);
        if cells.is_empty() {
            return None;
        }
        let idx = cells
            .iter()
            .position(|c| column >= c.start && column < c.end)
            .or_else(|| cells.iter().rposition(|c| c.start <= column))?;
        let is_word = |cell: &CellSpan| {
            let sliced = slice_cells(text, cell.start, cell.end);
            let plain = crate::display_rows::display_controls().replace_all(&sliced, "");
            plain
                .chars()
                .any(|ch| ch.is_alphanumeric() || matches!(ch, '_' | '-' | '.' | '/'))
        };
        if !is_word(&cells[idx]) {
            return None;
        }
        let mut start_idx = idx;
        while start_idx > 0 && is_word(&cells[start_idx - 1]) {
            start_idx -= 1;
        }
        let mut end_idx = idx;
        while end_idx + 1 < cells.len() && is_word(&cells[end_idx + 1]) {
            end_idx += 1;
        }
        let start_col = cells[start_idx].start;
        let end_col = cells[end_idx].end.saturating_sub(1);
        (end_col > start_col).then_some((start_col, end_col))
    }

    fn line_bounds_at(&self, content_row: usize) -> Option<(usize, usize)> {
        let text = self.row_text(content_row);
        let cells = cell_spans(text);
        let last = cells.last()?;
        let end_col = last.end.saturating_sub(1);
        (end_col > 0).then_some((0, end_col))
    }

    pub fn extend_selection(&mut self, screen_row: usize, column: usize) {
        let point = (self.content_row(screen_row), column);
        let Some(selection) = &mut self.selection else {
            self.selection = Some(Selection {
                anchor: point,
                focus: point,
            });
            self.dirty = true;
            return;
        };
        if selection.focus != point {
            selection.focus = point;
            self.dirty = true;
        }
    }

    /// A press is in progress, even before the drag makes the selection
    /// non-empty. Upstream tracks this as `selectionPressActive`.
    pub fn selecting(&self) -> bool {
        self.selection_press_active
    }

    pub fn release_selection(&mut self, row: usize, column: usize) {
        let content_row = self.content_row(row);
        let keep_multi_click = self.click_selection_count >= 2
            && self.last_click.is_some_and(|(_, click_row, click_col, _)| {
                click_row == content_row && click_col.abs_diff(column) <= 1
            });
        if !keep_multi_click {
            self.extend_selection(row, column);
        }
        self.selection_press_active = false;
    }

    pub fn copy_selection(&mut self) -> bool {
        let Some(text) = self.selection_text() else {
            return false;
        };
        match crate::clipboard::copy(&text) {
            Ok(()) => self.flash("Copied!", FLASH_DURATION),
            Err(error) => self.flash(error.to_string(), std::time::Duration::from_secs(5)),
        }
        true
    }

    /// Selected transcript text, mirroring upstream `getActiveSelectionText`:
    /// terminal sequences stripped, each line trimmed at the end, joined by
    /// newlines, `None` when nothing is selected.
    pub fn selection_text(&self) -> Option<String> {
        let (start_row, start_col, end_row, end_col) = self.selection?.bounds()?;
        let mut lines = Vec::new();
        for row in start_row..=end_row {
            let text = self.row_text(row);
            let cells = cell_spans(text);
            let line_width = cells.last().map_or(0, |cell| cell.end);
            let start = if row == start_row {
                grapheme_start(&cells, start_col).unwrap_or(start_col.min(line_width))
            } else {
                0
            };
            let end = if row == end_row {
                grapheme_end(&cells, end_col).unwrap_or(end_col.saturating_add(1).min(line_width))
            } else {
                line_width
            };
            lines.push(
                crate::display_rows::display_controls()
                    .replace_all(&slice_cells(text, start, end.max(start)), "")
                    .trim_end()
                    .to_owned(),
            );
        }
        let text = lines.join("\n");
        (!text.is_empty()).then_some(text)
    }

    /// Show a transient message at the top right, like upstream's flash
    /// container. The editor repaints when it expires.
    pub fn flash(&mut self, message: impl Into<String>, for_duration: Duration) {
        let message = message.into();
        if message.is_empty() {
            return;
        }
        self.flashes.push(Flash {
            message,
            expires: Instant::now() + for_duration,
        });
        self.dirty = true;
    }

    pub fn pending_flash_hide(&self) -> Option<Duration> {
        self.flashes
            .iter()
            .map(|flash| flash.expires.saturating_duration_since(Instant::now()))
            .min()
    }

    pub fn expire_flashes_if_due(&mut self, now: Instant) -> bool {
        let before = self.flashes.len();
        self.flashes.retain(|flash| now < flash.expires);
        if self.flashes.len() != before {
            self.dirty = true;
            true
        } else {
            false
        }
    }

    fn row_text(&self, row: usize) -> &str {
        match self.rows.get(row) {
            Some(row) => row.content.text(&self.messages[row.message].1),
            None => "",
        }
    }

    /// Run upstream `refreshSearch`: resolve the selected match, reveal it if
    /// the query or a navigation key moved the selection, and refresh the
    /// result label. Returns whether the transcript scrolled.
    fn refresh_search(&mut self) -> bool {
        if !self.search.open {
            return false;
        }
        if self.search.query.trim().is_empty() {
            self.search.matches.clear();
            self.search.selected = None;
            self.search.selected_key = None;
            self.search.selection_mode = SearchSelectionMode::Retain;
            return false;
        }
        let lines: Vec<String> = self
            .rows
            .iter()
            .map(|row| row.content.text(&self.messages[row.message].1).to_owned())
            .collect();
        let should_reveal = self.search.selection_mode != SearchSelectionMode::Retain;
        let shown = self.visible_height(self.height);
        let target = {
            let search = &mut self.search;
            let result = search.index.search(&lines, &search.query);
            search.matches = result.matches.clone();
            if !result.changed && search.selection_mode == SearchSelectionMode::Retain {
                return false;
            }
            let exact = if result.changed {
                search.selected_key.and_then(|key| {
                    search.matches.iter().position(|search_match| search_match.key() == Some(key))
                })
            } else {
                search.selected
            };
            let count = search.matches.len();
            search.selected = if count == 0 {
                None
            } else {
                Some(match search.selection_mode {
                    SearchSelectionMode::Query => {
                        let mut low = 0;
                        let mut high = count;
                        while low < high {
                            let middle = low + (high - low) / 2;
                            let row = search.matches[middle]
                                .segments
                                .first()
                                .map_or(0, |segment| segment.row);
                            if row < search.anchor_row {
                                low = middle + 1;
                            } else {
                                high = middle;
                            }
                        }
                        if low < count { low } else { 0 }
                    }
                    SearchSelectionMode::Next => {
                        let base = exact.unwrap_or_else(|| {
                            search.selected.map_or(0, |index| index.min(count - 1))
                        });
                        (base + 1) % count
                    }
                    SearchSelectionMode::Previous => {
                        let base = exact.unwrap_or_else(|| {
                            search.selected.map_or(count, |index| index.min(count - 1))
                        });
                        (base + count - 1) % count
                    }
                    SearchSelectionMode::Retain => exact.unwrap_or_else(|| {
                        search.selected.map_or(0, |index| index.min(count - 1))
                    }),
                })
            };
            search.selected_key = search
                .selected
                .and_then(|index| search.matches.get(index))
                .and_then(SearchMatch::key);
            search.selection_mode = SearchSelectionMode::Retain;
            if !should_reveal || self.height == 0 {
                None
            } else {
                search.selected.and_then(|index| {
                    let selected = search.matches.get(index)?;
                    let first = selected.segments.first()?;
                    let last = selected.segments.last()?;
                    let before = self.top;
                    let visible_bottom = before + shown - 1;
                    (first.row < before || last.row > visible_bottom)
                        .then(|| first.row.saturating_sub(self.height / 3))
                })
            }
        };
        if let Some(target) = target {
            self.scroll_to(target, true);
            true
        } else {
            false
        }
    }

    /// Transcript rows shown in a view `height` rows tall: while scrolled up, the
    /// bottom row belongs to the "Jump to latest message" pill.
    fn visible_height(&self, height: usize) -> usize {
        if !self.follow && self.rows.len() > height && height >= 10 {
            height - 1
        } else {
            height
        }
    }

    fn layout_search_overlay(&mut self, width: usize, height: usize) {
        if !self.search.open || width < 3 || height <= 1 {
            self.search.bounds = None;
            return;
        }
        let overlay_width = (width * 40 / 100).max(32).min(width - 2);
        if overlay_width < 3 {
            self.search.bounds = None;
            return;
        }
        let column = 1 + (width - 2 - overlay_width);
        let row = 1;
        let visible_height = height.saturating_sub(row).min(3);
        let selected = self.search.selected;
        let count = self.search.matches.len();
        self.search.overlay = render_search_overlay(
            overlay_width,
            &self.search.query,
            self.search.cursor,
            selected,
            count,
            &self.search.previous_label,
            &self.search.next_label,
            self.search.hovered,
            &self.search_styles.button_prefix,
            &self.search_styles.button_suffix,
            &self.search_styles.button_hover_prefix,
            &self.search_styles.button_hover_suffix,
        );
        self.search.bounds = Some((row, column, visible_height, overlay_width));
    }

    fn search_ranges(&self, height: usize, layout_width: usize) -> HashMap<usize, Vec<(usize, usize, bool)>> {
        let mut ranges: HashMap<usize, Vec<(usize, usize, bool)>> = HashMap::new();
        if !self.search.open || self.search.selected.is_none() {
            return ranges;
        }
        let selected = self.search.selected;
        for (index, search_match) in self.search.matches.iter().enumerate() {
            let current = selected == Some(index);
            for segment in &search_match.segments {
                if segment.row < self.top || segment.row >= self.top + height {
                    continue;
                }
                let start = segment.start_col.min(layout_width);
                let end = segment.end_col.min(layout_width);
                if end > start {
                    ranges.entry(segment.row).or_default().push((start, end, current));
                }
            }
        }
        ranges
    }

    fn paint_search(&self, width: usize, height: usize, out: &mut impl Write) -> io::Result<()> {
        let Some((row, column, visible_height, _)) = self.search.bounds else {
            return Ok(());
        };
        for (offset, line) in self
            .search
            .overlay
            .lines
            .iter()
            .take(visible_height)
            .enumerate()
        {
            write!(
                out,
                "\x1b[{};{}H{}",
                row + offset + 1,
                column + 1,
                crate::width::normalize_terminal_text(line)
            )?;
        }
        let _ = (width, height);
        Ok(())
    }

    /// Hardware-cursor cell inside the search input, if the overlay is visible.
    pub fn search_cursor(&self) -> Option<(usize, usize)> {
        let (row, column, height, width) = self.search.bounds?;
        if height < 2 {
            return None;
        }
        let inner_width = width.saturating_sub(2);
        let result = if self.search.query.is_empty() {
            String::new()
        } else if self.search.matches.is_empty() {
            "No matches".to_owned()
        } else {
            format!(
                "{}/{}",
                self.search.selected.map_or(0, |index| index + 1),
                self.search.matches.len()
            )
        };
        let result_width = if result.is_empty() {
            0
        } else {
            crate::width::visible_width(&result)
                .min(inner_width.saturating_sub(3))
                .saturating_add(2)
        };
        let input_width = inner_width.saturating_sub(result_width);
        let before = &self.search.query[..self.search.cursor.min(self.search.query.len())];
        let cursor = 1 + crate::width::visible_width(before);
        Some((row + 1, column + 1 + cursor.min(input_width.saturating_sub(1))))
    }

    pub fn show_initial(
        mut self,
        width: usize,
        height: usize,
        out: &mut impl Write,
    ) -> io::Result<Self> {
        let width = width.max(1);
        self.width = width;
        self.height = height;
        self.reflow(self.scrollbar.content_width(width));
        if self.fullscreen || self.scrollbar == Scrollbar::Always || self.rows.len() > height {
            self.draw(width, height, None, out)?;
        } else {
            self.dirty = false;
            for (_, text) in &self.messages {
                writeln!(out, "{}", crate::width::normalize_terminal_text(text))?;
            }
        }
        Ok(self)
    }

    pub fn diff_pane_open(&self) -> bool {
        self.diff_pane.is_some()
    }

    pub fn close_diff_pane(&mut self) -> bool {
        if self.diff_pane.take().is_some() {
            self.dirty = true;
            true
        } else {
            false
        }
    }

    fn split_left_width(&self, total_width: usize) -> Option<usize> {
        if self.diff_pane.is_some() && total_width >= DIFF_PANE_WIDTH {
            Some((total_width * 54 / 100).max(36))
        } else {
            None
        }
    }

    /// Extract a clickable `● Write` / `● Edit` file path at `screen_row`
    /// (matches either the header row or its compact summary line below it).
    fn write_file_at(&self, screen_row: usize) -> Option<std::path::PathBuf> {
        if self.rows.is_empty() || screen_row >= self.height {
            return None;
        }
        let content_row = self.content_row(screen_row);
        let row = self.rows.get(content_row)?;
        let msg = self.messages.get(row.message)?.1.as_str();
        let row_text = row.content.text(msg);
        let candidate_text = {
            let plain = crate::transcript_search::strip_terminal_sequences(row_text);
            let trimmed = plain.trim_start();
            if trimmed.starts_with("● Write ") || trimmed.starts_with("● Edit ") {
                row_text
            } else if content_row > 0
                && self.rows[content_row - 1].message == row.message
            {
                let prev = self.rows[content_row - 1].content.text(msg);
                let prev_plain = crate::transcript_search::strip_terminal_sequences(prev);
                let prev_trim = prev_plain.trim_start();
                if prev_trim.starts_with("● Write ") || prev_trim.starts_with("● Edit ") {
                    prev
                } else {
                    return None;
                }
            } else {
                return None;
            }
        };
        let plain = crate::transcript_search::strip_terminal_sequences(candidate_text);
        let trimmed = plain.trim_start();
        // Prefer embedded OSC 8 file:// URI for exact unclipped absolute path.
        if let Some(pos) = candidate_text.find("\x1b]8;;file://") {
            let start = pos + "\x1b]8;;".len();
            if let Some(end) = candidate_text[start..].find('\x07')
                && let Ok(url) = url::Url::parse(&candidate_text[start..start + end])
                && let Ok(path) = url.to_file_path()
            {
                return Some(path);
            }
        }
        // Fallback: parse path directly from the plain row.
        let after = trimmed
            .strip_prefix("● Write ")
            .or_else(|| trimmed.strip_prefix("● Edit "))?;
        let candidate = after.split(" · ").next().unwrap_or(after).trim();
        if candidate.is_empty() {
            return None;
        }
        let p = std::path::PathBuf::from(candidate);
        if p.is_absolute() {
            Some(p)
        } else {
            std::env::current_dir().ok().map(|cwd| cwd.join(p))
        }
    }

    /// Handle mouse wheel and clicks for the right-side Diff Pane and clickable
    /// `● Write` / `● Edit` rows. Returns `true` when the event was consumed.
    pub fn diff_pane_pointer(&mut self, mouse: crate::terminal::Mouse) -> bool {
        let split_left = self.split_left_width(self.width);
        // Wheel over the right diff pane scrolls the diff independently.
        if let (Some(left_w), Some(direction)) = (split_left, mouse.wheel())
            && mouse.x > left_w
        {
            if let Some(pane) = &mut self.diff_pane {
                let max_scroll = pane
                    .lines
                    .len()
                    .saturating_sub(self.height.saturating_sub(1).max(1));
                let step = if mouse.alt() { 15isize } else { 3isize };
                let next = (pane.scroll as isize + (direction as isize) * step)
                    .clamp(0, max_scroll as isize) as usize;
                if next != pane.scroll {
                    pane.scroll = next;
                    self.dirty = true;
                }
            }
            return true;
        }
        if !mouse.left_press() || mouse.y >= self.height {
            return false;
        }
        // Click on the right diff pane header `[×]` closes the pane.
        if let Some(left_w) = split_left
            && mouse.x > left_w
        {
            if mouse.y == 0 && mouse.x >= self.width.saturating_sub(6) {
                self.close_diff_pane();
            }
            return true;
        }
        // The scrollbar's column is for scrolling, also beside a clickable row.
        if self.scrollbar_visible() && mouse.x + 1 == split_left.unwrap_or(self.width) {
            return false;
        }
        // Click on a `● Write` / `● Edit` row in the left transcript opens/toggles its diff.
        if let Some(path) = self.write_file_at(mouse.y) {
            if self.width < DIFF_PANE_WIDTH {
                self.flash("Widen the window to 80 columns to see the diff.", FLASH_DURATION);
            } else if self
                .diff_pane
                .as_ref()
                .is_some_and(|p| p.path == path)
            {
                self.diff_pane = None;
            } else {
                self.diff_pane = Some(DiffPane::load(path));
            }
            self.dirty = true;
            return true;
        }
        false
    }

    fn paint_diff_pane(
        &self,
        left_w: usize,
        right_w: usize,
        height: usize,
        out: &mut impl Write,
    ) -> io::Result<()> {
        let Some(pane) = &self.diff_pane else {
            return Ok(());
        };
        if right_w < 12 || height == 0 {
            return Ok(());
        }
        let sep_col = left_w + 1; // 1-indexed terminal column
        let text_col = left_w + 2;
        let inner_w = right_w.saturating_sub(1);
        let sep = crate::canvas::border_accent("│");

        // Header row (row 1)
        let close_btn = "[×]";
        let close_w = crate::width::visible_width(close_btn);
        let head_left = format!(" Diff: {} ({})", pane.title, pane.stats);
        let clipped_head = crate::session_picker::clipped_ellipsis(
            &head_left,
            inner_w.saturating_sub(close_w + 1),
        );
        let gap = inner_w.saturating_sub(
            crate::width::visible_width(&clipped_head) + close_w,
        );
        let header_line = format!("{clipped_head}{}{close_btn}", " ".repeat(gap));
        write!(
            out,
            "\x1b[1;{sep_col}H{sep}\x1b[1;{text_col}H{}",
            crate::canvas::selected_row(&header_line)
        )?;

        // Diff body rows (rows 2..=height)
        let hunks = first_hunk(&pane.lines);
        for row_idx in 1..height {
            let term_row = row_idx + 1;
            let line_idx = pane.scroll + row_idx - 1;
            let content = if let Some(raw) = pane.lines.get(line_idx) {
                let clipped = crate::session_picker::clipped_ellipsis(raw, inner_w);
                let pad = inner_w.saturating_sub(crate::width::visible_width(&clipped));
                let styled = if raw.starts_with("@@") {
                    crate::canvas::accent(&clipped)
                } else if line_idx > hunks && raw.starts_with('+') {
                    crate::canvas::success(&clipped)
                } else if line_idx > hunks && raw.starts_with('-') {
                    crate::canvas::error(&clipped)
                } else {
                    crate::canvas::muted(&clipped)
                };
                format!("{styled}{}", " ".repeat(pad))
            } else {
                " ".repeat(inner_w)
            };
            write!(out, "\x1b[{term_row};{sep_col}H{sep}\x1b[{term_row};{text_col}H{content}")?;
        }
        Ok(())
    }

    pub fn draw(
        &mut self,
        width: usize,
        height: usize,
        movement: Option<Scroll>,
        out: &mut impl Write,
    ) -> io::Result<bool> {
        let width = width.max(1);
        // A pane that no longer fits closes, so no unseen pane takes the next Esc.
        if width < DIFF_PANE_WIDTH && self.diff_pane.take().is_some() {
            self.dirty = true;
        }
        let pane_split = self.split_left_width(width);
        let transcript_width = pane_split.unwrap_or(width);
        let layout_width = self.scrollbar.content_width(transcript_width);
        if self.width == width
            && self.layout_width == layout_width
            && self.height == height
            && movement.is_none()
            && !self.dirty
        {
            return Ok(false);
        }
        let media_changed = (self.width != width || self.height != height || self.layout_width != layout_width)
            && self.replace_media(crate::media::resize(width));
        if self.width != width || self.layout_width != layout_width || media_changed {
            self.width = width;
            self.reflow(layout_width);
        }
        self.height = height;
        let bottom = self.rows.len().saturating_sub(height);
        self.top = if self.follow {
            bottom
        } else {
            self.top.min(bottom)
        };
        if self.top < bottom {
            self.follow_suppressed_at_end = false;
        }
        if self.follow && self.top == bottom && !self.follow_suppressed_at_end {
            self.follow = true;
        } else if self.top != bottom {
            self.follow = false;
        }
        let page = height.saturating_sub(4).max(1);
        let half = (height / 2).max(1);
        let mut top_changed = false;
        if let Some(scroll) = movement {
            let previous = self.top;
            self.top = match scroll {
                Scroll::Top => 0,
                Scroll::Bottom => bottom,
                Scroll::PageUp => self.top.saturating_sub(page),
                Scroll::PageDown => self.top.saturating_add(page),
                Scroll::HalfUp => self.top.saturating_sub(half),
                Scroll::HalfDown => self.top.saturating_add(half),
                Scroll::LineUp => self.top.saturating_sub(1),
                Scroll::LineDown => self.top.saturating_add(1),
                Scroll::PreviousPrompt => self
                    .prompts
                    .iter()
                    .copied()
                    .rev()
                    .find(|i| *i < self.top)
                    .unwrap_or(self.top),
                Scroll::NextPrompt => self
                    .prompts
                    .iter()
                    .copied()
                    .find(|i| *i > self.top)
                    .unwrap_or(self.top),
            }
            .min(bottom);
            self.follow_suppressed_at_end = false;
            top_changed = self.top != previous;
            if top_changed {
                self.mark_scrollbar_activity();
            }
        }
        if movement.is_some() && !top_changed && !self.dirty {
            return Ok(false);
        }
        if movement.is_some() {
            self.follow = self.top == bottom;
        }

        self.refresh_search();
        let bottom = self.rows.len().saturating_sub(height);
        if self.top < bottom {
            self.follow_suppressed_at_end = false;
        }
        if self.follow && self.top == bottom && !self.follow_suppressed_at_end {
            self.follow = true;
        } else if self.top != bottom {
            self.follow = false;
        }
        self.layout_search_overlay(width, height);

        let show_jump_pill = !self.follow && self.rows.len() > height;
        let visible_height = self.visible_height(height);
        let reserve_jump_row = visible_height < height;
        self.painted = visible_height;
        let selection = self.selection.and_then(Selection::bounds);
        let search = self.search_ranges(visible_height, layout_width);
        let mut screen = self.visible_screen(visible_height, selection, layout_width, &search);

        let kitty = self.fullscreen
            && crate::terminal_image::get_capabilities().images
                == Some(crate::terminal_image::ImageProtocol::Kitty);
        let has_images = screen.iter().any(|line| is_image_line(line));
        let mut clear = String::new();
        self.forget_lost_uploads();
        if kitty {
            if !self.kitty_started || (self.kitty.uploaded.is_empty() && has_images) {
                clear = delete_all_kitty_images();
            } else if !self.kitty.uploaded.is_empty() {
                clear = delete_all_kitty_placements();
            }
        }
        let deletion = if kitty
            && (has_images
                || !self.kitty.uploaded.is_empty()
                || !self.kitty.recovery_ids.is_empty())
        {
            let (prepared, deletion) = self.kitty.prepare(screen);
            screen = prepared;
            deletion
        } else {
            String::new()
        };
        self.kitty_started = true;

        if kitty {
            write!(out, "{clear}{deletion}")?;
        }
        // Repaint every row in place rather than blanking the screen first
        // (`ESC[2J`), so a live update never shows an empty screen. Every row
        // is erased from column 1 before its text is written (canvas rows do
        // this in `paint_line`), so an erase can never wipe the last column
        // under a pending wrap, whatever width the terminal gives a character.
        let canvas_rows = self.fullscreen && crate::canvas::current().has_canvas();
        let erase = format!("{}\x1b[K", crate::canvas::reset_seq());
        let blank = if canvas_rows {
            crate::canvas::paint_line("")
        } else {
            erase.clone()
        };
        // Paint all text & blank spacer rows first, then emit Kitty/iTerm2
        // image placements last so subsequent canvas `paint_line` (`\x1b[K`)
        // calls on spacer rows never erase or cover an inline image.
        let mut deferred_images = Vec::new();
        // Start from default attributes, as the old full-screen clear did.
        write!(out, "{}", crate::canvas::reset_seq())?;
        let mut lines = screen.into_iter();
        for index in 0..visible_height {
            let row = index + 1;
            match lines.next() {
                Some(text) if is_image_line(&text) => {
                    write!(out, "\x1b[{row};1H{blank}")?;
                    deferred_images.push((index, text));
                }
                Some(text) => {
                    let normalized = crate::width::normalize_terminal_text(&text);
                    if canvas_rows {
                        let painted = crate::canvas::paint_line(&normalized);
                        write!(out, "\x1b[{row};1H{painted}")?;
                    } else {
                        write!(out, "\x1b[{row};1H{erase}{normalized}")?;
                    }
                }
                None => write!(out, "\x1b[{row};1H{blank}")?,
            }
        }
        for (index, text) in deferred_images {
            let normalized = crate::width::normalize_terminal_text(&text);
            write!(out, "\x1b[{};1H{normalized}", index + 1)?;
        }
        if show_jump_pill {
            if reserve_jump_row {
                // Clear the dedicated bottom row first so the jump pill never covers
                // transcript content and preserves the active canvas background.
                write!(out, "\x1b[{height};1H{blank}")?;
            }
            self.paint_indicator(transcript_width, height, out)?;
        }
        if self.scrollbar_visible() {
            self.paint_scrollbar(transcript_width, height, out)?;
        }
        if let Some(left_w) = pane_split {
            let right_w = width.saturating_sub(left_w + 1);
            self.paint_diff_pane(left_w, right_w, height, out)?;
        }
        self.paint_search(width, height, out)?;
        self.paint_flashes(width, out)?;
        self.dirty = false;
        // The prompt below erases from here down (`ESC[J`), which now also clears
        // rows a shrinking view gave up; reset first so they take the canvas colors.
        write!(out, "{}\x1b[{};1H", crate::canvas::reset_seq(), height + 1)?;
        Ok(true)
    }

    /// Send images again once the terminal has dropped the ones it held.
    fn forget_lost_uploads(&mut self) {
        let epoch = crate::terminal_image::uploads_epoch();
        if std::mem::replace(&mut self.kitty_epoch, epoch) != epoch {
            self.kitty.uploaded.clear();
            self.kitty.order.clear();
        }
    }

    /// Visible transcript rows, including Pi's partial-scroll Kitty crops.
    fn visible_screen(
        &self,
        height: usize,
        selection: Option<(usize, usize, usize, usize)>,
        layout_width: usize,
        search: &HashMap<usize, Vec<(usize, usize, bool)>>,
    ) -> Vec<String> {
        let mut screen: Vec<String> = self
            .rows
            .iter()
            .skip(self.top)
            .take(height)
            .enumerate()
            .map(|(index, row)| {
                let content_row = self.top + index;
                let text = row.content.text(&self.messages[row.message].1);
                let text = highlight_search(
                    text,
                    search.get(&content_row),
                    layout_width,
                    &self.search_styles,
                );
                highlight_selection(&text, content_row, selection, layout_width)
            })
            .collect();

        // A Kitty image taller than the visible area is cropped at the bottom.
        for (index, line) in screen.iter_mut().enumerate() {
            let Some(metadata) = get_kitty_image_metadata(line) else {
                continue;
            };
            let visible_rows = (height - index).min(metadata.rows as usize);
            if visible_rows < metadata.rows as usize {
                *line = crate::terminal_image::crop_kitty_image_line(
                    line,
                    0,
                    visible_rows as i64,
                );
            }
        }

        // When the scroll view starts inside an image, Pi paints the nearest
        // image line from above at the first visible row with its top clipped.
        // Rows beside an image may hold text (the Freepi header): keep that text.
        if self.top > 0 && height > 0 {
            let mut row = self.top;
            // ponytail: an image taller than 256 rows loses its top crop beyond that.
            while row > self.top.saturating_sub(256) {
                row -= 1;
                let line = self.row_text(row);
                if get_kitty_image_metadata(line).is_some() {
                    let hidden_rows = self.top - row;
                    if let Some(metadata) = get_kitty_image_metadata(line)
                        && hidden_rows < metadata.rows as usize
                    {
                        let visible_rows =
                            height.min(metadata.rows as usize - hidden_rows);
                        let image = crate::terminal_image::crop_kitty_image_line(
                            line,
                            hidden_rows as i64,
                            visible_rows as i64,
                        );
                        screen[0] = if screen[0].trim().is_empty() {
                            image
                        } else {
                            format!("{image}\r{}", screen[0])
                        };
                    }
                    break;
                }
            }
        }
        screen
    }

    /// Upstream composites flashes top-right, one row each, reverse video with
    /// a leading and trailing space.
    fn paint_flashes(&self, width: usize, out: &mut impl Write) -> io::Result<()> {
        for (row, flash) in self.flashes.iter().enumerate() {
            let message = format!(" {} ", flash.message);
            let mut cells = 0;
            let text: String = message
                .graphemes(true)
                .take_while(|grapheme| {
                    let grapheme_width = crate::width::grapheme_width(grapheme);
                    if cells + grapheme_width > width {
                        false
                    } else {
                        cells += grapheme_width;
                        true
                    }
                })
                .collect();
            if text.is_empty() {
                continue;
            }
            write!(
                out,
                "\x1b[{};{}H\x1b[7m{}\x1b[27m",
                row + 1,
                width.saturating_sub(cells) + 1,
                crate::width::normalize_terminal_text(&text)
            )?;
        }
        Ok(())
    }

    fn paint_indicator(&self, width: usize, height: usize, out: &mut impl Write) -> io::Result<()> {
        let label = " ↓ Jump to latest message · End ";
        let label_width = crate::width::visible_width(label);
        let column = width.saturating_sub(label_width) / 2;
        let right_edge = if self.scrollbar_visible() {
            width.saturating_sub(1)
        } else {
            width
        };
        let available = right_edge.saturating_sub(column);
        if available == 0 {
            return Ok(());
        }
        let mut cells = 0;
        let text: String = label
            .graphemes(true)
            .take_while(|grapheme| {
                let width = crate::width::grapheme_width(grapheme);
                if cells + width > available {
                    false
                } else {
                    cells += width;
                    true
                }
            })
            .collect();
        if text.is_empty() {
            return Ok(());
        }
        let reset = if self.fullscreen && crate::canvas::current().has_canvas() {
            crate::canvas::current().reset_to_base()
        } else {
            "\x1b[39m\x1b[49m".to_owned()
        };
        write!(
            out,
            "\x1b[{};{}H{}{}{reset}",
            height,
            column + 1,
            self.styles.indicator,
            text
        )
    }

    /// Images are not painted over, so the scrollbar has no cell on their rows.
    fn image_at(&self, screen_row: usize) -> bool {
        self.rows
            .get(self.top + screen_row)
            .is_some_and(|row| is_image_line(row.content.text(&self.messages[row.message].1)))
    }

    /// The first row and the height of the thumb on a track of `track_height` rows.
    fn thumb(&self, track_height: usize) -> (usize, usize) {
        let content_height = self.rows.len();
        let thumb_height = if content_height == 0 {
            track_height
        } else {
            let proportional = (track_height * track_height + content_height / 2) / content_height;
            track_height.min(2).max(track_height.min(proportional))
        };
        let max_scroll_top = content_height.saturating_sub(track_height);
        let max_thumb_top = track_height.saturating_sub(thumb_height);
        let thumb_offset = if max_scroll_top == 0 {
            0
        } else {
            (self.top * max_thumb_top + max_scroll_top / 2) / max_scroll_top
        };
        (thumb_offset, thumb_height)
    }

    /// A press on the drawn scrollbar, and the drag that follows it, scroll the
    /// transcript instead of selecting text. True when the report was used.
    pub(crate) fn scrollbar_pointer(&mut self, mouse: crate::terminal::Mouse) -> bool {
        if mouse.left_press() {
            let row = mouse.y;
            let on_bar = self.scrollbar_visible()
                && row < self.height
                && mouse.x + 1 == self.split_left_width(self.width).unwrap_or(self.width)
                && !self.image_at(row);
            self.scrollbar_drag = on_bar.then(|| {
                let (start, size) = self.thumb(self.height);
                // A press beside the thumb brings its middle there.
                if (start..start + size).contains(&row) { row - start } else { size / 2 }
            });
        }
        let Some(grab) = self.scrollbar_drag else {
            return false;
        };
        if mouse.release || mouse.button & 3 != 0 {
            self.scrollbar_drag = None;
            return true;
        }
        let (_, size) = self.thumb(self.height);
        let max_thumb_top = self.height.saturating_sub(size);
        if max_thumb_top > 0 {
            let max_scroll_top = self.rows.len().saturating_sub(self.height);
            let thumb_top = mouse.y.saturating_sub(grab).min(max_thumb_top);
            let top = (thumb_top * max_scroll_top + max_thumb_top / 2) / max_thumb_top;
            self.scroll_lines(top as i64 - self.top as i64);
            self.mark_scrollbar_activity();
        }
        true
    }

    fn paint_scrollbar(&self, width: usize, height: usize, out: &mut impl Write) -> io::Result<()> {
        let (thumb_offset, thumb_height) = self.thumb(height);
        for row in 0..height {
            if self.image_at(row) {
                continue;
            }
            let column = width.saturating_sub(1);
            let is_thumb = row >= thumb_offset && row < thumb_offset + thumb_height;
            let style = if is_thumb {
                &self.styles.thumb
            } else {
                &self.styles.track
            };
            // Auto/hidden scrollbars preserve the background of the transcript
            // cell they replace. Always scrollbars own the reserved column, so
            // upstream lets that cell fall back to the default background.
            let default_bg = if self.fullscreen && crate::canvas::current().has_canvas() {
                crate::canvas::current().bg.clone()
            } else {
                "\x1b[49m".to_owned()
            };
            let reset = if self.fullscreen && crate::canvas::current().has_canvas() {
                crate::canvas::current().reset_to_base()
            } else {
                "\x1b[39m\x1b[49m".to_owned()
            };
            let background = if self.scrollbar == Scrollbar::Always {
                default_bg
            } else if let Some(row) = self.rows.get(self.top + row) {
                background_at(row.content.text(&self.messages[row.message].1), column)
                    .unwrap_or(default_bg)
            } else {
                default_bg
            };
            write!(
                out,
                "\x1b[{};{}H{background}{style}{}{reset}",
                row + 1,
                column + 1,
                if is_thumb { "┃" } else { "│" }
            )?;
        }
        Ok(())
    }
}

/// Background SGR active in the cell at `target` (zero-based terminal columns).
fn background_at(text: &str, target: usize) -> Option<String> {
    let mut background = None;
    let mut column = 0;
    let mut index = 0;
    while index < text.len() {
        if text.as_bytes()[index] == 0x1b {
            if let Some(sequence) = text[index..].strip_prefix("\x1b[")
                && let Some(end) = sequence.find('m')
            {
                if let Some(value) = background_sequence(&sequence[..end]) {
                    background = value;
                }
                index += 2 + end + 1;
                continue;
            }
            // Skip OSC/APC/DCS sequences; they carry no cell width.
            if let Some(next) = text[index + 1..].chars().next()
                && matches!(next, ']' | '_' | 'P')
            {
                let rest = &text[index + 2..];
                let end = rest
                    .find('\x07')
                    .map(|i| i + 1)
                    .or_else(|| rest.find("\x1b\\").map(|i| i + 2))
                    .unwrap_or(rest.len());
                index += 2 + end;
                continue;
            }
            index += 1;
            continue;
        }
        let grapheme = text[index..].graphemes(true).next().unwrap_or("");
        let width = crate::width::grapheme_width(grapheme);
        if column <= target && column + width > target {
            return background;
        }
        column += width;
        index += grapheme.len();
        if column > target {
            break;
        }
    }
    None
}

/// One printable cell run of a styled row: terminal columns `start..end` and
/// the byte range that produced them.
struct CellSpan {
    start: usize,
    end: usize,
}

/// Byte length of the escape sequence starting at `text[0]` (which is ESC).
fn control_len(text: &str) -> usize {
    let bytes = text.as_bytes();
    if bytes.len() > 1 && bytes[1] == b'[' {
        let mut index = 2;
        while index < bytes.len() {
            if (0x40..=0x7e).contains(&bytes[index]) {
                return index + 1;
            }
            index += 1;
        }
        return bytes.len();
    }
    if bytes.len() > 1 && matches!(bytes[1], b']' | b'_' | b'P') {
        let rest = &bytes[2..];
        for (index, byte) in rest.iter().enumerate() {
            if *byte == 0x07 {
                return 2 + index + 1;
            }
            if *byte == 0x1b && rest.get(index + 1) == Some(&b'\\') {
                return 2 + index + 2;
            }
        }
        return bytes.len();
    }
    1
}

/// Printable cells of a styled row, in cell order.
fn cell_spans(text: &str) -> Vec<CellSpan> {
    let mut spans = Vec::new();
    let mut column = 0;
    let mut index = 0;
    while index < text.len() {
        if text.as_bytes()[index] == 0x1b {
            index += control_len(&text[index..]).max(1);
            continue;
        }
        let grapheme = text[index..].graphemes(true).next().unwrap_or("");
        if grapheme.is_empty() {
            break;
        }
        let width = crate::width::grapheme_width(grapheme);
        if width > 0 {
            spans.push(CellSpan {
                start: column,
                end: column + width,
            });
            column += width;
        }
        index += grapheme.len();
    }
    spans
}

fn grapheme_start(spans: &[CellSpan], column: usize) -> Option<usize> {
    spans
        .iter()
        .find(|span| column >= span.start && column < span.end)
        .map(|span| span.start)
}

fn grapheme_end(spans: &[CellSpan], column: usize) -> Option<usize> {
    spans
        .iter()
        .find(|span| column >= span.start && column < span.end)
        .map(|span| span.end)
}

/// Styled substring covering terminal columns `start..end`, keeping the SGR
/// state that leads into it, like upstream `sliceByColumn`.
fn slice_cells(text: &str, start: usize, end: usize) -> String {
    if start >= end {
        return String::new();
    }
    let mut out = String::new();
    let mut pending = String::new();
    let mut column = 0;
    let mut index = 0;
    while index < text.len() {
        if text.as_bytes()[index] == 0x1b {
            let length = control_len(&text[index..]).max(1);
            let sequence = &text[index..index + length];
            if column >= start && column < end {
                out.push_str(&pending);
                pending.clear();
                out.push_str(sequence);
            } else if column < start {
                // `sliceByColumn` carries styling from before the requested
                // range to the first visible cell, so a suffix keeps its
                // foreground/background after a highlighted match.
                pending.push_str(sequence);
            }
            index += length;
            continue;
        }
        let grapheme = text[index..].graphemes(true).next().unwrap_or("");
        if grapheme.is_empty() {
            break;
        }
        let width = crate::width::grapheme_width(grapheme);
        let selected = if width == 0 {
            column >= start && column <= end
        } else {
            column < end && column + width > start
        };
        if selected {
            if !pending.is_empty() {
                out.push_str(&pending);
                pending.clear();
            }
            out.push_str(grapheme);
        }
        column += width;
        index += grapheme.len();
        if column >= end {
            break;
        }
    }
    out
}

/// Upstream `applySelectionHighlight`: reverse video with the attribute
/// re-applied after every SGR sequence inside the selection.
fn highlight(text: &str) -> String {
    let mut out = String::from("\x1b[7m");
    let mut index = 0;
    while index < text.len() {
        if text.as_bytes()[index] == 0x1b {
            let length = control_len(&text[index..]).max(1);
            let sequence = &text[index..index + length];
            out.push_str(sequence);
            if sequence.ends_with('m') {
                out.push_str("\x1b[7m");
            }
            index += length;
            continue;
        }
        let grapheme = text[index..].graphemes(true).next().unwrap_or("");
        if grapheme.is_empty() {
            break;
        }
        out.push_str(grapheme);
        index += grapheme.len();
    }
    out.push_str("\x1b[27m");
    out
}

/// Apply Pi's search match style to plain runs while leaving terminal
/// sequences in place, like `applySearchTextHighlight`.
fn paint_search_runs(text: &str, prefix: &str, suffix: &str) -> String {
    let mut output = String::new();
    let mut plain_start = 0;
    let mut index = 0;
    while index < text.len() {
        if text.as_bytes()[index] == 0x1b {
            let length = control_len(&text[index..]).max(1);
            if index > plain_start {
                output.push_str(prefix);
                output.push_str(&text[plain_start..index]);
                output.push_str(suffix);
            }
            output.push_str(&text[index..index + length]);
            index += length;
            plain_start = index;
            continue;
        }
        index += text[index..].chars().next().map_or(1, char::len_utf8);
    }
    if plain_start < text.len() {
        output.push_str(prefix);
        output.push_str(&text[plain_start..]);
        output.push_str(suffix);
    }
    output
}

/// Upstream `applySearchHighlights`: ranges are applied right-to-left so the
/// earlier columns stay valid, clipped to the transcript's content width.
fn highlight_search(
    text: &str,
    ranges: Option<&Vec<(usize, usize, bool)>>,
    max_column: usize,
    styles: &SearchStyles,
) -> String {
    let Some(ranges) = ranges else {
        return text.to_owned();
    };
    let mut line = text.to_owned();
    let line_width = crate::width::visible_width(&line);
    let mut ranges: Vec<_> = ranges
        .iter()
        .map(|&(start, end, current)| (start.min(line_width), end.min(line_width), current))
        .filter(|(start, end, _)| end > start)
        .collect();
    ranges.sort_by(|left, right| right.0.cmp(&left.0));
    for (start, end, current) in ranges {
        let end = end.min(max_column);
        let start = start.min(end);
        if end <= start {
            continue;
        }
        let before = slice_cells(&line, 0, start);
        let highlighted = slice_cells(&line, start, end);
        let after = slice_cells(&line, end, usize::MAX);
        let (prefix, suffix) = if current {
            (&styles.current_prefix, &styles.current_suffix)
        } else {
            (&styles.match_prefix, &styles.match_suffix)
        };
        line = format!(
            "{before}{}{after}",
            paint_search_runs(&highlighted, prefix, suffix)
        );
    }
    line
}

/// The row text with the selected cells painted in reverse video.
fn highlight_selection(
    text: &str,
    row: usize,
    selection: Option<(usize, usize, usize, usize)>,
    max_column: usize,
) -> String {
    let Some((start_row, start_column, end_row, end_column)) = selection else {
        return text.to_owned();
    };
    if row < start_row || row > end_row {
        return text.to_owned();
    }
    let spans = cell_spans(text);
    let line_width = spans.last().map_or(0, |span| span.end);
    let start = if row == start_row {
        grapheme_start(&spans, start_column).unwrap_or(start_column.min(line_width))
    } else {
        0
    };
    let end = if row == end_row {
        grapheme_end(&spans, end_column).unwrap_or(end_column.saturating_add(1).min(line_width))
    } else {
        line_width
    };
    if end <= start {
        return text.to_owned();
    }
    let mut selected = slice_cells(text, start, end);
    if row != end_row && line_width < max_column {
        // Upstream pads every row that does not hold the focus to the right
        // edge of the transcript, so the highlight reads as one block.
        selected.push_str(&" ".repeat(max_column - line_width));
    }
    format!(
        "{}{}{}",
        slice_cells(text, 0, start),
        highlight(&selected),
        slice_cells(text, end, usize::MAX)
    )
}

fn background_sequence(params: &str) -> Option<Option<String>> {
    let tokens: Vec<_> = params.split(';').collect();
    let mut index = 0;
    let mut result = None;
    while index < tokens.len() {
        let Ok(code) = tokens[index].parse::<u16>() else {
            index += 1;
            continue;
        };
        index += 1;
        match code {
            0 => result = Some(None),
            40..=47 | 100..=107 => result = Some(Some(format!("\x1b[{code}m"))),
            48 => match tokens.get(index).copied() {
                Some("2") => {
                    if index + 3 < tokens.len() {
                        result = Some(Some(format!(
                            "\x1b[48;2;{};{};{}m",
                            tokens[index + 1],
                            tokens[index + 2],
                            tokens[index + 3]
                        )));
                    }
                    index += 4;
                }
                Some("5") => {
                    if let Some(value) = tokens.get(index + 1) {
                        result = Some(Some(format!("\x1b[48;5;{value}m")));
                    }
                    index += 2;
                }
                _ => {}
            },
            49 => result = Some(None),
            38 | 58 => match tokens.get(index).copied() {
                Some("2") => index += 4,
                Some("5") => index += 2,
                _ => index += 1,
            },
            _ => {}
        }
    }
    result
}

#[cfg(test)]
mod help_reflow_tests {
    use super::*;

    #[test]
    fn a_new_help_layout_is_not_read_from_the_old_message() {
        let help = crate::interactive::help_notice();
        let stored = format!("{}x", crate::interactive::HELP_MARK);
        let mut viewport = Viewport::new(vec![(false, stored.clone())], Scrollbar::Hidden, ScrollbarStyles::default(), true);
        viewport.reflow(60);
        let shown: Vec<_> = viewport.rows.iter().map(|row| row.content.text(&stored).to_owned()).collect();
        let expected: Vec<_> = display_rows(&help, 60).iter().map(|row| row.text(&help).to_owned()).collect();
        assert_eq!(shown, expected);
    }

    #[test]
    fn a_notice_keeps_its_margin_after_a_theme_change() {
        let mut view = Viewport::new(Vec::new(), Scrollbar::Hidden, ScrollbarStyles::default(), true);
        view.append_note(&format!("\n{}\x1b[2mNew session started.\x1b[0m\n", crate::interactive::NOTE_MARK));
        view.uncolour_notes();
        view.replace_messages(Vec::new());
        view.reflow(60);
        let rows = view.rows.iter().map(|row| crate::transcript_search::strip_terminal_sequences(row.content.text(&view.messages[row.message].1))).collect::<Vec<_>>();
        assert!(rows.iter().any(|row| row == " New session started."), "{rows:?}");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn dropping_a_status_ignores_the_same_words_still_streaming() {
        let mut viewport = Viewport::new(Vec::new(), Scrollbar::Hidden, styles(), true);
        viewport.draw(60, 10, None, &mut Vec::new()).unwrap();
        viewport.append("Press Esc again to stop");
        viewport.set_live_tail("The footer says Press Esc again to stop");
        viewport.drop_status("Press Esc again to stop");
        assert!(viewport.messages.iter().all(|(_, text)| !text.contains("Press Esc")));
    }

    #[test]
    fn notes_return_to_their_turn_after_a_reload() {
        let messages = vec![
            (false, "header".to_owned()),
            (true, "p1".to_owned()),
            (false, "r1".to_owned()),
            (true, "p2".to_owned()),
        ];
        let notes = [(1, "after p1".to_owned()), (2, "after p2".to_owned())];
        let out: Vec<String> = with_notes(messages, &notes).into_iter().map(|m| m.1).collect();
        assert_eq!(out, ["header", "p1", "r1", "after p1", "p2", "after p2"]);
    }

    use super::*;

    fn styles() -> ScrollbarStyles {
        ScrollbarStyles {
            track: "\x1b[38;2;72;78;82m".into(),
            thumb: "\x1b[38;2;151;160;165m".into(),
            indicator: "\x1b[38;2;222;224;225m\x1b[48;2;33;59;73m".into(),
        }
    }

    fn messages(count: usize) -> Vec<(bool, String)> {
        (0..count)
            .map(|index| (index % 2 == 0, format!("line-{index:02}")))
            .collect()
    }

    fn viewport(messages: Vec<(bool, String)>, scrollbar: Scrollbar) -> Viewport {
        Viewport::new(messages, scrollbar, styles(), true)
    }

    /// A real git repository in a temporary folder.
    struct Repo(std::path::PathBuf);

    impl Repo {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "typo-diff-pane-{name}-{}-{}",
                std::process::id(),
                crate::session::millis()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            let repo = Self(dir);
            repo.git(&["init", "-q"]);
            for (key, value) in [("user.email", "t@example.com"), ("user.name", "T"), ("commit.gpgsign", "false")] {
                repo.git(&["config", key, value]);
            }
            repo
        }
        fn git(&self, args: &[&str]) {
            let out = std::process::Command::new("git").current_dir(&self.0).args(args).output().unwrap();
            assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        }
        fn write(&self, name: &str, text: &str) -> std::path::PathBuf {
            let path = self.0.join(name);
            std::fs::write(&path, text).unwrap();
            path
        }
        fn commit(&self) {
            self.git(&["add", "."]);
            self.git(&["commit", "-qm", "x"]);
        }
    }

    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_diff_pane_shows_no_new_file_for_a_committed_one() {
        let repo = Repo::new("committed");
        let path = repo.write("a.rs", "one\ntwo\n");
        repo.commit();
        let pane = DiffPane::load(path);
        assert!(pane.lines.len() == 1 && pane.lines[0].starts_with("(No uncommitted changes in "), "{:?}", pane.lines);
        assert_eq!(pane.stats, "+0 -0");
        let pane = DiffPane::load(repo.write("new.rs", "one\n"));
        assert!(pane.lines[0].starts_with("@@ new file"), "{:?}", pane.lines);
    }

    #[test]
    #[cfg(unix)]
    fn the_diff_pane_runs_no_program_from_the_repository_config() {
        let repo = Repo::new("programs");
        let path = repo.write("a.txt", "one\n");
        repo.commit();
        let marker = repo.0.join("ran");
        let run = format!("touch '{}'; true", marker.display());
        repo.git(&["config", "diff.external", &run]);
        repo.git(&["config", "core.fsmonitor", &run]);
        repo.write("a.txt", "two\n");
        let pane = DiffPane::load(path);
        assert!(pane.lines.iter().any(|l| l == "+two"), "{:?}", pane.lines);
        assert!(!marker.exists(), "a configured program ran");
    }

    #[test]
    #[cfg(unix)]
    fn the_diff_pane_reads_only_regular_files_and_says_what_it_left_out() {
        let repo = Repo::new("limits");
        let fifo = repo.0.join("pipe");
        assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || send.send(DiffPane::load(fifo).lines));
        let lines = receive.recv_timeout(Duration::from_secs(10)).expect("a FIFO blocked the pane");
        assert!(lines[0].starts_with("(Not a regular file"), "{lines:?}");
        let pane = DiffPane::load(repo.write("big.txt", &"x\n".repeat(5000)));
        assert_eq!(pane.stats, "+5000 -0");
        assert_eq!(pane.lines.last().unwrap(), "… 3500 more lines not shown");
    }

    #[test]
    fn the_diff_pane_counts_removed_sql_comments() {
        let repo = Repo::new("dashes");
        let path = repo.write("q.sql", "-- note\nselect 1;\n");
        repo.commit();
        repo.write("q.sql", "++x\nselect 1;\n");
        assert_eq!(DiffPane::load(path).stats, "+1 -1");
    }

    #[test]
    fn a_narrow_window_says_why_no_diff_opens() {
        let click = crate::terminal::Mouse { x: 5, y: 0, button: 0, release: false };
        let mut out = Vec::new();
        let mut view = viewport(vec![(false, "● Write a.rs".into())], Scrollbar::Hidden)
            .show_initial(60, 10, &mut out)
            .unwrap();
        assert!(view.diff_pane_pointer(click));
        assert!(!view.diff_pane_open(), "an unseen pane opened");
        assert!(view.flashes.iter().any(|f| f.message.contains("80 columns")));
    }

    #[test]
    fn the_scrollbar_beside_a_write_row_does_not_open_the_diff() {
        let mut out = Vec::new();
        let mut rows = vec![(false, "● Write a.rs".to_owned())];
        rows.extend(messages(30));
        let mut view = viewport(rows, Scrollbar::Always).show_initial(100, 10, &mut out).unwrap();
        view.scroll_lines(-100);
        let click = |x| crate::terminal::Mouse { x, y: 0, button: 0, release: false };
        assert!(!view.diff_pane_pointer(click(99)));
        assert!(!view.diff_pane_open());
        assert!(view.diff_pane_pointer(click(5)), "the row itself still opens it");
    }

    #[test]
    fn the_scrollbar_is_dragged_not_selected() {
        let mouse = |x, y, button, release| crate::terminal::Mouse { x, y, button, release };
        let mut out = Vec::new();
        let mut view = viewport(messages(60), Scrollbar::Auto).show_initial(40, 10, &mut out).unwrap();
        let bottom = view.top;
        // Hidden, so the last column is text like any other.
        assert!(!view.scrollbar_pointer(mouse(39, 5, 0, false)));
        view.scroll_lines(-10);
        // Another column is left to selection, and so is a drag that starts there.
        assert!(!view.scrollbar_pointer(mouse(38, 5, 0, false)));
        assert!(!view.scrollbar_pointer(mouse(39, 2, 32, false)));
        assert!(view.scrollbar_pointer(mouse(39, 9, 0, false)));
        assert!(view.scrollbar_pointer(mouse(10, 0, 32, false)));
        assert_eq!(view.top, 0);
        assert!(view.scrollbar_pointer(mouse(39, 9, 32, false)));
        assert_eq!((view.top, view.follow), (bottom, true));
        assert!(view.scrollbar_pointer(mouse(39, 9, 0, true)));
        assert!(view.selection.is_none());
        assert!(!view.scrollbar_pointer(mouse(39, 3, 32, false)), "released");
    }

    #[test]
    fn live_tail_streams_in_place_under_last_message_without_jumping() {
        let mut output = Vec::new();
        let mut viewport = viewport(vec![(true, " ❯ hello".into())], Scrollbar::Auto)
            .show_initial(60, 20, &mut output)
            .unwrap();
        assert!(viewport.set_live_tail(" Hi! What can"));
        output.clear();
        assert!(viewport.draw(60, 20, None, &mut output).unwrap());
        let mid_frame = String::from_utf8(output.clone()).unwrap();
        // Row 1 is the user prompt, row 2 is the streaming reply (NOT row 20 at bottom!).
        assert!(mid_frame.contains("\x1b[2;1H"), "{mid_frame:?}");
        assert!(mid_frame.contains("Hi! What can"), "{mid_frame:?}");

        // More tokens update row 2 in place.
        assert!(viewport.set_live_tail(" Hi! What can I help you with?"));
        // Finalizing replaces the live tail with the committed line on the exact same row 2.
        viewport.append(" Hi! What can I help you with?\n");
        output.clear();
        assert!(viewport.draw(60, 20, None, &mut output).unwrap());
        let final_frame = String::from_utf8(output).unwrap();
        assert!(final_frame.contains("\x1b[2;1H"), "{final_frame:?}");
        assert!(final_frame.contains("Hi! What can I help you with?"), "{final_frame:?}");
        let row3 = final_frame.split("\x1b[3;1H").nth(1).and_then(|r| r.split("\x1b[4;1H").next());
        assert!(!row3.unwrap_or("").contains("Hi!"), "must not duplicate on row 3: {final_frame:?}");
    }

    /// A streamed token must repaint the view in place. Blanking the whole
    /// screen (`ESC[2J`) first shows an empty screen between the clear and the
    /// repaint, and on the main screen it also wipes the prompt below the view.
    #[test]
    fn live_redraw_repaints_rows_in_place_without_clearing_the_screen() {
        for fullscreen in [true, false] {
            let mut output = Vec::new();
            let messages = vec![(true, " ❯ hello".to_owned())];
            let mut viewport = Viewport::new(messages, Scrollbar::Auto, styles(), fullscreen)
                .show_initial(60, 20, &mut output)
                .unwrap();
            assert!(viewport.set_live_tail(" Hi! What can I help you with today?"));
            assert!(viewport.draw(60, 20, None, &mut output).unwrap());
            // A shorter tail replaces the longer one while the view shrinks.
            assert!(viewport.set_live_tail(" Hi!"));
            output.clear();
            assert!(viewport.draw(60, 18, None, &mut output).unwrap());
            let frame = String::from_utf8(output).unwrap();
            // Bytes from the cursor move to row `n` up to the move to row `n + 1`.
            let row = |n: usize| {
                let start = frame.find(&format!("\x1b[{n};1H")).unwrap();
                let end = frame[start..].find(&format!("\x1b[{};1H", n + 1)).unwrap();
                frame[start..start + end].to_owned()
            };
            assert!(!frame.contains("\x1b[2J"), "fullscreen={fullscreen}: {frame:?}");
            assert!(!frame.contains("help"), "stale suffix, fullscreen={fullscreen}: {frame:?}");
            // The row is erased before its text, never after it.
            let (erase, text) = (row(2).find("\x1b[K"), row(2).find("Hi!"));
            assert!(matches!((erase, text), (Some(e), Some(t)) if e < t), "{:?}", row(2));
            assert!(row(18).contains("\x1b[K"), "last row not erased: {:?}", row(18));
            assert!(frame.ends_with("\x1b[19;1H"), "fullscreen={fullscreen}: {frame:?}");
        }
    }

    #[test]
    fn double_and_triple_click_select_word_and_line() {
        let mut output = Vec::new();
        let mut viewport = viewport(vec![(false, "hello snake.html world".into())], Scrollbar::Auto)
            .show_initial(40, 5, &mut output)
            .unwrap();
        // Single click without drag clears selection.
        viewport.start_selection(0, 8);
        viewport.release_selection(0, 8);
        assert_eq!(viewport.selection_text(), None);
        // Double click selects the whole token `snake.html`.
        viewport.start_selection(0, 8);
        viewport.release_selection(0, 8);
        assert_eq!(viewport.selection_text().as_deref(), Some("snake.html"));
        // Triple click selects the full line.
        viewport.start_selection(0, 8);
        viewport.release_selection(0, 8);
        assert_eq!(
            viewport.selection_text().as_deref(),
            Some("hello snake.html world")
        );
    }

    #[test]
    fn auto_scrollbar_appears_on_scroll_and_hides_after_one_second() {
        let mut output = Vec::new();
        let mut viewport = viewport(messages(30), Scrollbar::Auto)
            .show_initial(20, 10, &mut output)
            .unwrap();
        assert!(!viewport.scrollbar_visible());
        assert!(!output.windows(3).any(|bytes| bytes == "│".as_bytes()));

        output.clear();
        assert!(
            viewport
                .draw(20, 10, Some(Scroll::PageUp), &mut output)
                .unwrap()
        );
        assert!(viewport.scrollbar_visible());
        let text = String::from_utf8(output.clone()).unwrap();
        assert!(text.contains('│'));
        assert!(text.contains('┃'));
        assert!(text.contains("Jump to latest"));
        assert!(text.contains("\x1b[38;2;72;78;82m"));
        assert!(text.contains("\x1b[38;2;151;160;165m"));
        assert!(text.contains("\x1b[48;2;33;59;73m"));
        assert!(viewport.pending_hide().is_some());

        output.clear();
        let due = Instant::now() + SCROLLBAR_HIDE_DELAY + Duration::from_millis(1);
        assert!(viewport.hide_scrollbar_if_due(due));
        assert!(!viewport.scrollbar_visible());
        viewport.draw(20, 10, None, &mut output).unwrap();
        let text = String::from_utf8(output).unwrap();
        assert!(!text.contains('│'));
        assert!(!text.contains('┃'));
    }

    #[test]
    fn always_scrollbar_is_visible_for_short_transcripts() {
        let mut output = Vec::new();
        let viewport = viewport(messages(2), Scrollbar::Always)
            .show_initial(8, 5, &mut output)
            .unwrap();
        assert!(viewport.scrollbar_visible());
        let text = String::from_utf8(output).unwrap();
        assert!(text.contains('┃'));
        assert!(!text.contains('│'));
    }

    #[test]
    fn selection_across_rows_joins_trimmed_lines() {
        let mut output = Vec::new();
        let mut viewport = viewport(messages(4), Scrollbar::Always)
            .show_initial(20, 4, &mut output)
            .unwrap();
        assert_eq!(viewport.row_text(0), "line-00");
        viewport.start_selection(0, 2);
        // A press alone selects nothing until the pointer moves, like upstream.
        assert!(!viewport.selection_text().is_some());
        assert_eq!(viewport.selection_text(), None);
        viewport.extend_selection(1, 3);
        assert!(viewport.selection_text().is_some());
        assert_eq!(viewport.selection_text().as_deref(), Some("ne-00\nline"));

        output.clear();
        viewport.draw(20, 4, None, &mut output).unwrap();
        let text = String::from_utf8(output.clone()).unwrap();
        assert!(text.contains("\x1b[7m"), "{text:?}");
        assert!(text.contains("\x1b[27m"), "{text:?}");

        // Dragging upwards copies the same range in reading order.
        viewport.start_selection(1, 3);
        viewport.extend_selection(0, 2);
        assert_eq!(viewport.selection_text().as_deref(), Some("ne-00\nline"));
    }

    #[test]
    fn wheel_scrolling_moves_rows_and_keeps_following_at_the_bottom() {
        let mut output = Vec::new();
        let mut viewport = viewport(messages(30), Scrollbar::Auto)
            .show_initial(20, 10, &mut output)
            .unwrap();
        assert!(viewport.follow);
        assert_eq!(viewport.top, 20);
        viewport.scroll_lines(-3);
        assert!(!viewport.follow);
        assert_eq!(viewport.top, 17);
        assert_eq!(viewport.row_text(viewport.top), "line-17");
        viewport.scroll_lines(-1000);
        assert_eq!(viewport.top, 0);
        viewport.scroll_lines(1000);
        assert_eq!(viewport.top, 20);
        assert!(viewport.follow);
        // A short transcript cannot scroll at all.
        let mut short_output = Vec::new();
        let mut short = Viewport::new(messages(2), Scrollbar::Hidden, styles(), true)
            .show_initial(20, 10, &mut short_output)
            .unwrap();
        short.scroll_lines(-5);
        assert_eq!(short.top, 0);
        assert!(short.follow);
    }

    #[test]
    fn search_reveals_a_match_hidden_under_the_jump_pill() {
        let mut output = Vec::new();
        let mut viewport = viewport(messages(30), Scrollbar::Hidden)
            .show_initial(60, 10, &mut output)
            .unwrap();
        viewport.scroll_lines(-10);
        viewport.draw(60, 10, None, &mut output).unwrap();
        assert_eq!(viewport.top, 10);
        // Row 19 is the tenth of ten rows: the pill's row, so it is not on screen.
        viewport.open_search();
        viewport.search_insert("line-19");
        viewport.draw(60, 10, None, &mut output).unwrap();
        assert_ne!(viewport.top, 10, "the match must be scrolled into view");
        assert!((viewport.top..viewport.top + 9).contains(&19), "top {}", viewport.top);
    }

    #[test]
    fn dragging_onto_the_jump_pill_does_not_copy_the_line_under_it() {
        let mut output = Vec::new();
        let mut viewport = viewport(messages(30), Scrollbar::Hidden)
            .show_initial(60, 10, &mut output)
            .unwrap();
        viewport.scroll_lines(-10);
        viewport.draw(60, 10, None, &mut output).unwrap();
        // Screen rows 0..9 show lines 10..18; row 9 is the pill, line 19 is not shown.
        viewport.start_selection(8, 0);
        viewport.extend_selection(9, 50);
        assert_eq!(viewport.selection_text().as_deref(), Some("line-18"));
    }

    #[test]
    fn flashes_paint_top_right_and_expire() {
        let mut output = Vec::new();
        let mut viewport = viewport(messages(8), Scrollbar::Hidden)
            .show_initial(20, 10, &mut output)
            .unwrap();
        output.clear();
        viewport.flash("Copied!", FLASH_DURATION);
        assert!(viewport.pending_flash_hide().is_some());
        viewport.draw(20, 10, None, &mut output).unwrap();
        let text = String::from_utf8(output.clone()).unwrap();
        assert!(text.contains("\x1b[7m Copied! \x1b[27m"), "{text:?}");

        assert!(!viewport.expire_flashes_if_due(Instant::now()));
        let due = Instant::now() + FLASH_DURATION + Duration::from_millis(1);
        assert!(viewport.expire_flashes_if_due(due));
        assert!(viewport.pending_flash_hide().is_none());
        output.clear();
        viewport.draw(20, 10, None, &mut output).unwrap();
        assert!(!String::from_utf8(output).unwrap().contains("Copied!"));
    }

    #[test]
    fn hidden_scrollbar_never_paints() {
        let mut output = Vec::new();
        let mut viewport = viewport(messages(30), Scrollbar::Hidden)
            .show_initial(20, 10, &mut output)
            .unwrap();
        output.clear();
        viewport
            .draw(20, 10, Some(Scroll::PageUp), &mut output)
            .unwrap();
        assert!(!viewport.scrollbar_visible());
        let text = String::from_utf8(output).unwrap();
        assert!(!text.contains('│'));
        assert!(!text.contains('┃'));
        assert!(text.contains("Jump to latest"));
    }

    #[test]
    fn scrollbar_preserves_transcript_background() {
        let message = "\x1b[48;2;10;20;30mabcdefghij\x1b[49m".to_owned();
        let mut output = Vec::new();
        let mut viewport = viewport(vec![(false, message); 12], Scrollbar::Auto)
            .show_initial(10, 5, &mut output)
            .unwrap();
        output.clear();
        viewport
            .draw(10, 5, Some(Scroll::PageUp), &mut output)
            .unwrap();
        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("\x1b[48;2;10;20;30m\x1b[38;2;72;78;82m│"));
    }

    fn tall_kitty_lines(identity: &str) -> Vec<String> {
        let pixels = image_codec::RgbaImage::from_pixel(20, 200, image_codec::Rgba([20, 40, 60, 255]));
        let png = crate::image::encode_png(&pixels).expect("encode PNG");
        use base64::Engine;
        let data = base64::engine::general_purpose::STANDARD.encode(png);
        crate::terminal_image::render_tool_image(
            identity,
            &data,
            "image/png",
            20,
            Some(20.0),
            crate::terminal_image::ImageProtocol::Kitty,
        )
    }

    #[test]
    fn kitty_images_crop_at_viewport_edges() {
        use crate::terminal_image::get_kitty_image_metadata;

        let lines = tall_kitty_lines("viewport-crop");
        let line = lines[0].clone();
        let metadata = get_kitty_image_metadata(&line).expect("image metadata");
        assert!(metadata.rows > 2.0, "fixture spans several rows");
        let mut output = Vec::new();
        let mut viewport =
            Viewport::new(vec![(false, lines.join("\n"))], Scrollbar::Hidden, styles(), true)
                .show_initial(20, 5, &mut output)
                .unwrap();

        viewport.top = 0;
        let bottom = viewport.visible_screen(2, None, 20, &HashMap::new());
        let bottom_controls = crate::terminal_image::get_kitty_image_placement(&bottom[0])
            .expect("bottom crop placement")
            .sequence;
        assert!(bottom_controls.contains("r=2"), "{bottom_controls:?}");
        assert!(bottom_controls.contains("y=0"), "{bottom_controls:?}");

        viewport.top = 1;
        let top = viewport.visible_screen(2, None, 20, &HashMap::new());
        let top_controls = crate::terminal_image::get_kitty_image_placement(&top[0])
            .expect("top crop placement")
            .sequence;
        let expected_y = (metadata.height_px / metadata.rows).floor();
        let expected_end = (metadata.height_px * 3.0 / metadata.rows).ceil();
        assert!(
            top_controls.contains(&format!("y={expected_y}")),
            "{top_controls:?}"
        );
        assert!(
            top_controls.contains(&format!("h={}", expected_end - expected_y)),
            "{top_controls:?}"
        );
        assert!(top_controls.contains("r=2"), "{top_controls:?}");
    }

    #[test]
    fn kitty_cache_replaces_uploads_and_evicts_offscreen_images() {
        let line = tall_kitty_lines("kitty-cache").remove(0);
        let mut cache = KittyCache::default();
        let (first, deletion) = cache.prepare(vec![line.clone()]);
        assert!(deletion.is_empty());
        assert!(first[0].contains("a=T"), "first paint transmits: {:?}", first[0]);
        assert!(!first[0].contains("a=p"), "first paint has no placement-only line");

        let (repaint, deletion) = cache.prepare(vec![line.clone()]);
        assert!(deletion.is_empty());
        assert!(
            repaint[0].contains("a=p"),
            "a repaint reuses the upload: {:?}",
            repaint[0]
        );
        assert!(!repaint[0].contains("a=T"));

        for index in 0..16 {
            cache.prepare(vec![tall_kitty_lines(&format!("evict-{index}")).remove(0)]);
        }
        let (_, evicted) = cache.prepare(Vec::new());
        assert!(
            evicted.starts_with("\x1b_Ga=d,d=I,i="),
            "offscreen images over the limit are deleted: {evicted:?}"
        );
    }

    #[test]
    fn kitty_upload_is_resent_after_a_failed_terminal_write() {
        let line = tall_kitty_lines("kitty-write-failure").remove(0);
        let mut viewport = Viewport::new(Vec::new(), Scrollbar::Hidden, styles(), true);
        let (first, _) = viewport.kitty.prepare(vec![line.clone()]);
        assert!(first[0].contains("a=T"), "first paint transmits: {:?}", first[0]);
        let (repaint, _) = viewport.kitty.prepare(vec![line.clone()]);
        assert!(
            repaint[0].contains("a=p") && !repaint[0].contains("a=T"),
            "a normal repaint reuses the upload: {:?}",
            repaint[0]
        );

        // An ordinary repaint request keeps the uploads.
        viewport.mark_dirty();
        let (dirty, _) = viewport.kitty.prepare(vec![line.clone()]);
        assert!(
            dirty[0].contains("a=p") && !dirty[0].contains("a=T"),
            "mark_dirty still reuses the upload: {:?}",
            dirty[0]
        );

        // `Editor::present` calls this when the frame's write or flush fails,
        // so the terminal may never have received the transmission above.
        // State after a successful draw: images started, nothing to repaint.
        viewport.kitty_started = true;
        viewport.dirty = false;
        viewport.presentation_failed();
        assert!(viewport.dirty, "the whole view is repainted");
        assert!(!viewport.kitty_started, "the next draw deletes every image first");
        let (recovery, _) = viewport.kitty.prepare(vec![line]);
        assert!(
            recovery[0].contains("a=T"),
            "recovery after a failed write transmits the image again: {:?}",
            recovery[0]
        );
    }

    #[test]
    fn images_beside_text_survive_scrolling_and_screen_switches() {
        let mut lines = tall_kitty_lines("viewport-beside-text");
        lines[1].push_str("    Typo by Freepi");
        lines.extend((0..30).map(|n| format!("row {n}")));
        let mut viewport = Viewport::new(vec![(false, lines.join("\n"))], Scrollbar::Hidden, styles(), true)
            .show_initial(20, 5, &mut Vec::new())
            .unwrap();
        viewport.top = 1;
        let screen = viewport.visible_screen(5, None, 20, &HashMap::new());
        assert!(is_image_line(&screen[0]) && screen[0].ends_with("\r    Typo by Freepi"), "{:?}", screen[0]);

        let draw = |viewport: &mut Viewport| {
            let mut out = Vec::new();
            let screen = viewport.visible_screen(5, None, 20, &HashMap::new());
            viewport.forget_lost_uploads();
            out.extend(viewport.kitty.prepare(screen).0.join("\n").into_bytes());
            String::from_utf8(out).unwrap()
        };
        draw(&mut viewport);
        crate::terminal_image::uploads_lost();
        assert!(draw(&mut viewport).contains("a=T"), "sent again after the screen was switched");
        // Clearing the screen must not make the terminal delete image data.
        assert!(!crate::canvas::clear_screen_seq().contains("\x1b[2J"));
    }

    #[test]
    fn kitty_failed_frame_recovers_offscreen_and_evicted_upload_ids() {
        let lines: Vec<_> = (0..18)
            .map(|index| tall_kitty_lines(&format!("failed-evict-{index}"))[0].clone())
            .collect();
        let ids: Vec<_> = lines
            .iter()
            .map(|line| {
                crate::terminal_image::get_kitty_image_metadata(line)
                    .expect("registered Kitty image")
                    .image_id
            })
            .collect();

        let mut viewport = Viewport::new(Vec::new(), Scrollbar::Hidden, styles(), true);
        viewport.kitty.prepare(lines.clone());
        let (_, evicted) = viewport.kitty.prepare(Vec::new());
        assert!(evicted.contains(&format!("i={}", ids[0])));
        assert!(evicted.contains(&format!("i={}", ids[1])));

        // The terminal may have received only part of the frame, including
        // neither these eviction deletes nor transmissions from the first draw.
        viewport.presentation_failed();
        let (recovery, cleanup) = viewport.kitty.prepare(vec![lines[17].clone()]);
        for id in &ids {
            assert!(
                cleanup.contains(&format!("i={id}")),
                "recovery deletes possibly retained image {id}: {cleanup:?}"
            );
        }
        assert!(recovery[0].contains("a=T"), "visible image is uploaded again");
        viewport.kitty.prepare(vec![lines[17].clone()]);
        viewport.presentation_failed();
        let (_, retried) = viewport.kitty.prepare(vec![lines[17].clone()]);
        assert!(retried.contains(&format!("i={}", ids[0])));
        viewport.presentation_succeeded();
        assert!(viewport.kitty.deletes_in_frame.is_empty());
        assert!(viewport.kitty.prepare(vec![lines[17].clone()]).1.is_empty());
    }

    #[test]
    fn replacing_messages_preserves_scroll_position() {
        let mut output = Vec::new();
        let mut viewport = viewport(messages(30), Scrollbar::Auto)
            .show_initial(20, 10, &mut output)
            .unwrap();
        viewport
            .draw(20, 10, Some(Scroll::PageUp), &mut output)
            .unwrap();
        let top = viewport.top;
        assert!(top > 0);
        viewport.replace_messages(messages(32));
        assert_eq!(viewport.top, top);
        assert!(!viewport.follow);
        assert!(viewport.scrollbar_visible());
    }
    fn search_messages() -> Vec<(bool, String)> {
        (0..30)
            .map(|index| {
                let text = if index == 2 || index == 25 {
                    format!("needle row {index}")
                } else {
                    format!("line-{index:02}")
                };
                (false, text)
            })
            .collect()
    }

    #[test]
    fn search_highlights_reveals_and_paints_overlay() {
        let mut output = Vec::new();
        let mut viewport = viewport(search_messages(), Scrollbar::Hidden)
            .show_initial(70, 10, &mut output)
            .unwrap();
        viewport.open_search();
        viewport.search_insert("needle");
        assert_eq!(viewport.search_query(), "needle");
        output.clear();
        viewport.draw(70, 10, None, &mut output).unwrap();
        let text = String::from_utf8_lossy(&output).to_string();
        assert!(text.contains("\x1b[1;7mneedle"), "{text:?}");
        assert_eq!(viewport.search_result(), (Some(1), 2));
        assert_eq!(viewport.search_overlay_bounds(), Some((1, 37, 3, 32)));
        assert!(text.contains("\x1b[2;38H"));
        assert!(text.contains("\x1b[4;38H"));
        assert!(text.contains("Shift+Enter"));

        viewport.search_navigate(false);
        output.clear();
        viewport.draw(70, 10, None, &mut output).unwrap();
        assert_eq!(viewport.search_result(), (Some(0), 2));
        assert_eq!(viewport.top, 0);

        viewport.search_navigate(true);
        output.clear();
        viewport.draw(70, 10, None, &mut output).unwrap();
        assert_eq!(viewport.search_result(), (Some(1), 2));
        assert_eq!(viewport.top, 20);
        assert!(!viewport.follow);
        assert!(viewport.follow_suppressed_at_end);
        let text = String::from_utf8_lossy(&output).to_string();
        assert!(text.contains("Jump to latest"));
        assert!(text.contains("\x1b[1;7mneedle"));
    }

    #[test]
    fn search_pointer_only_navigates_on_buttons() {
        let mut output = Vec::new();
        let mut viewport = viewport(search_messages(), Scrollbar::Hidden)
            .show_initial(70, 10, &mut output)
            .unwrap();
        viewport.open_search();
        viewport.search_insert("needle");
        viewport.draw(70, 10, None, &mut output).unwrap();
        let (row, column, _, _) = viewport.search_overlay_bounds().unwrap();
        let bottom = row + 2;
        let (start, end) = viewport.search.overlay.next_button.unwrap();
        let next = column + start;
        let middle = column + (start + end) / 2;

        assert!(viewport.search_pointer(middle, bottom, 0, false));
        assert_eq!(viewport.search.hovered, Some(true));
        viewport.draw(70, 10, None, &mut output).unwrap();
        assert_eq!(viewport.search_result().0, Some(0));
        assert!(!viewport.search_pointer(middle, bottom, 64, false));
        assert_eq!(viewport.search_result().0, Some(0));

        // Box drawing and blank parts of the border never navigate.
        assert!(viewport.search_pointer(column, bottom, 0, false));
        assert_eq!(viewport.search_result().0, Some(0));
        assert!(viewport.search_pointer(middle, bottom, 0, true));
        assert_eq!(viewport.search_result().0, Some(0));

        let (start, _) = viewport.search.overlay.previous_button.unwrap();
        let previous = column + start;
        assert!(viewport.search_pointer(previous, bottom, 0, false));
        viewport.draw(70, 10, None, &mut output).unwrap();
        assert_eq!(viewport.search_result().0, Some(1));
        assert_eq!(next, column + viewport.search.overlay.next_button.unwrap().0);
        assert!(previous < next);
    }

}

#[cfg(test)]
mod note_order_tests {
    use super::with_notes;

    #[test]
    fn a_shell_command_stays_below_the_notices_printed_before_it() {
        let messages = vec![(false, "header".to_owned()), (false, " \x1b[1m! ls\x1b[0m\n   a.txt".to_owned())];
        let out = with_notes(messages, &[(0, " help".to_owned())]);
        let texts: Vec<_> = out.iter().map(|(_, text)| text.as_str()).collect();
        assert_eq!(texts, ["header", " help", "\n \x1b[1m! ls\x1b[0m\n   a.txt"]);
    }
}
