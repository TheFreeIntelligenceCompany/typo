//! Live scrollable, closeable, interactively commentable document panel
//! displayed above the prompt while the agent is working (and kept visible
//! until dismissed).
//!
//! Documents can be shared by the agent via the built-in `share_document` tool
//! or opened directly by the user with `/doc <path>`.
//!
//! UX workflow:
//! - Scroll with the mouse wheel or `Shift+↑`/`Shift+↓`.
//! - Press `→` on an empty prompt (or click a block) to enter **Comment Mode**:
//!   `↑`/`↓` moves between document blocks (headings, paragraphs, bullet items),
//!   typing immediately opens an inline comment composer (`│ > ... ↵ send`)
//!   under the selected block, `Enter` submits it to a background companion
//!   model that replies inline (`✳ Replying...` → `● <reply>`) and applies live
//!   word-level inline diffs (red strikethrough + green additions) directly in
//!   the document while the main agent keeps working.
//! - Press `Esc` to cancel a comment draft or return focus to the main prompt.
//! - Close the panel by clicking the top-right `×`, pressing `Alt+X`, or
//!   running `/doc close`.

use crate::Error;
use json::{JsonValue as Value, object};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

const MAX_FILE_BYTES: usize = 512 * 1024;
const MIN_PANEL_WIDTH: usize = 28;
const SPINNER_FRAMES: &[char] = &['✳', '✢', '✦', '✶', '✻', '✽'];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedDocument {
    pub title: String,
    pub content: String,
    pub path: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommentStatus {
    Replying,
    Replied(String),
    Error(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommentEntry {
    pub id: u64,
    pub user_text: String,
    pub status: CommentStatus,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockDiffKind {
    Unchanged,
    Modified,
    Added,
    Deleted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocBlock {
    pub id: u64,
    pub raw: String,
    pub prev_raw: Option<String>,
    pub diff: BlockDiffKind,
    pub blank_before: bool,
    pub comments: Vec<CommentEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocFocus {
    Unfocused,
    Navigating,
    Composing { draft: String },
}

/// Rendered frame output for the document panel, including mouse hit-test metadata.
#[derive(Clone, Debug)]
pub struct RenderedDocPanel {
    pub rows: Vec<String>,
    pub close_cols: Range<usize>,
    /// For each rendered row index (relative to `rows`), the selectable block index
    /// (if any) shown on that row, enabling click-to-select-block.
    pub row_blocks: Vec<Option<usize>>,
}

struct RenderedRow {
    text: String,
    block_idx: Option<usize>,
    selected: bool,
}

struct DocPanelState {
    active: Option<SharedDocument>,
    last: Option<SharedDocument>,
    blocks: Vec<DocBlock>,
    next_id: u64,
    revision: u64,
    scroll: usize,
    focus: DocFocus,
    selected_block: usize,
    ensure_selected_visible: bool,
    close_hovered: bool,
    /// Terminal size (columns, rows) of the last rendered frame, so scroll
    /// commands issued without one still use the real wrapping.
    view_size: (usize, usize),
    markdown: Option<crate::interactive::markdown::Markdown>,
    /// Rendered lines by block id, valid for `cache_key` (revision, width, styled), so a
    /// frame or a scroll does not render a large document again.
    line_cache: HashMap<u64, Vec<String>>,
    cache_key: (u64, usize, bool),
    /// Whether mouse events reach the panel (fullscreen only).
    mouse: bool,
    started_at: Instant,
}

impl Default for DocPanelState {
    fn default() -> Self {
        Self {
            active: None,
            last: None,
            blocks: Vec::new(),
            next_id: 1,
            revision: 0,
            scroll: 0,
            focus: DocFocus::Unfocused,
            selected_block: 0,
            ensure_selected_visible: false,
            close_hovered: false,
            view_size: (100, 36),
            markdown: None,
            line_cache: HashMap::new(),
            cache_key: (0, 0, false),
            mouse: true,
            started_at: Instant::now(),
        }
    }
}

impl DocPanelState {
    /// Take in new content for the open document. The selection, and with it a comment
    /// being typed, stays on its block.
    fn replace_content(&mut self, content: &str) {
        let selected = self.blocks.get(self.selected_block).map(|b| b.id);
        let composing = matches!(self.focus, DocFocus::Composing { .. });
        if self.blocks.is_empty() {
            self.blocks = parse_blocks(content, &mut self.next_id);
        } else {
            let old = std::mem::take(&mut self.blocks);
            let keep = selected.filter(|_| composing);
            self.blocks = diff_blocks(old, content, &mut self.next_id, keep);
        }
        self.selected_block = selected
            .and_then(|id| self.blocks.iter().position(|b| b.id == id))
            .unwrap_or_else(|| self.selected_block.min(self.blocks.len().saturating_sub(1)));
        self.revision = self.revision.wrapping_add(1);
    }
}

/// Text from a model or a file as it may reach the terminal: no control codes.
fn clean(text: &str) -> String {
    text.split('\n')
        .map(|line| {
            crate::interactive::strip_ansi_and_controls(&line.replace('\t', "   "), false)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn clean_title(title: &str) -> String {
    clean(title).replace('\n', " ").trim().to_owned()
}

pub struct DocPanelManager {
    state: Mutex<DocPanelState>,
    dirty: AtomicBool,
}

impl DocPanelManager {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(DocPanelState::default()),
            dirty: AtomicBool::new(false),
        })
    }

    pub fn take_dirty(&self) -> bool {
        self.dirty.swap(false, Ordering::SeqCst)
    }

    fn mark_dirty(&self) {
        self.dirty.store(true, Ordering::SeqCst);
    }

    pub fn is_open(&self) -> bool {
        self.state.lock().unwrap().active.is_some()
    }

    pub fn is_focused(&self) -> bool {
        let st = self.state.lock().unwrap();
        st.active.is_some() && st.focus != DocFocus::Unfocused
    }

    pub fn is_composing(&self) -> bool {
        let st = self.state.lock().unwrap();
        st.active.is_some() && matches!(st.focus, DocFocus::Composing { .. })
    }

    pub fn has_replying(&self) -> bool {
        let st = self.state.lock().unwrap();
        st.active.is_some()
            && st.blocks.iter().any(|b| {
                b.comments
                    .iter()
                    .any(|c| matches!(c.status, CommentStatus::Replying))
            })
    }

    pub fn title(&self) -> Option<String> {
        self.state
            .lock()
            .unwrap()
            .active
            .as_ref()
            .map(|d| d.title.clone())
    }

    /// Terminal size (columns, rows) the panel was last rendered at.
    pub fn view_size(&self) -> (usize, usize) {
        self.state.lock().unwrap().view_size
    }

    pub fn active_snapshot(&self) -> Option<SharedDocument> {
        self.state.lock().unwrap().active.clone()
    }

    pub(crate) fn set_markdown_theme(&self, markdown: crate::interactive::markdown::Markdown) {
        let mut st = self.state.lock().unwrap();
        st.markdown = Some(markdown);
        st.line_cache.clear();
        if st.active.is_some() {
            self.mark_dirty();
        }
    }

    /// Regular mode gets no mouse events, so it offers neither the wheel nor the `×`.
    pub(crate) fn set_mouse(&self, mouse: bool) {
        self.state.lock().unwrap().mouse = mouse;
    }

    pub fn open(&self, title: String, content: String, path: Option<PathBuf>) {
        let doc = SharedDocument {
            title: clean_title(&title),
            content: content.clone(),
            path,
        };
        let mut st = self.state.lock().unwrap();
        let blocks = parse_blocks(&content, &mut st.next_id);
        st.active = Some(doc.clone());
        st.last = Some(doc);
        st.blocks = blocks;
        st.revision = st.revision.wrapping_add(1);
        st.scroll = 0;
        st.focus = DocFocus::Unfocused;
        st.selected_block = 0;
        st.ensure_selected_visible = false;
        st.close_hovered = false;
        drop(st);
        self.mark_dirty();
    }

    pub fn update(&self, title: Option<String>, content: String, path: Option<PathBuf>) {
        let mut st = self.state.lock().unwrap();
        let next_title = title
            .map(|t| clean_title(&t))
            .filter(|t| !t.is_empty())
            .or_else(|| st.active.as_ref().map(|d| d.title.clone()))
            .or_else(|| st.last.as_ref().map(|d| d.title.clone()))
            .unwrap_or_else(|| "Document".to_owned());
        let next_path = path.or_else(|| st.active.as_ref().and_then(|d| d.path.clone()));
        let doc = SharedDocument {
            title: next_title,
            content: content.clone(),
            path: next_path,
        };
        st.replace_content(&content);
        st.active = Some(doc.clone());
        st.last = Some(doc);
        drop(st);
        self.mark_dirty();
    }

    pub fn append(&self, title: Option<String>, chunk: &str) {
        let mut st = self.state.lock().unwrap();
        // A closed panel still holds the document: appending continues it.
        let mut doc = st.active.clone().or_else(|| st.last.clone()).unwrap_or_else(|| SharedDocument {
            title: "Document".to_owned(),
            content: String::new(),
            path: None,
        });
        if let Some(t) = title.map(|t| clean_title(&t)).filter(|t| !t.is_empty()) {
            doc.title = t;
        }
        if !doc.content.is_empty() && !doc.content.ends_with('\n') && !chunk.starts_with('\n') {
            doc.content.push('\n');
        }
        doc.content.push_str(chunk);
        let new_content = doc.content.clone();
        st.replace_content(&new_content);
        st.active = Some(doc.clone());
        st.last = Some(doc);
        drop(st);
        self.mark_dirty();
    }

    pub fn open_file(
        &self,
        cwd: &Path,
        raw_path: &str,
        title: Option<String>,
    ) -> Result<SharedDocument, Error> {
        let mut trimmed = raw_path.trim();
        for quote in ['"', '\''] {
            if let Some(inner) = trimmed.strip_prefix(quote).and_then(|p| p.strip_suffix(quote)) {
                trimmed = inner;
                break;
            }
        }
        if trimmed.is_empty() {
            return Err("Document path cannot be empty".into());
        }
        // Joining an absolute path, such as an expanded `~`, replaces `cwd`.
        let resolved = cwd.join(
            crate::path_input::expand_home(trimmed).unwrap_or_else(|| PathBuf::from(trimmed)),
        );
        let meta = std::fs::metadata(&resolved)
            .map_err(|e| format!("Cannot open document `{}`: {e}", resolved.display()))?;
        // The size limit below reads `len()`, which is zero for a FIFO, a character device or a
        // `/proc` entry, so without this the cap is passed and the read never ends.
        if !meta.is_file() && !meta.is_dir() {
            return Err(format!(
                "`{}` is not a regular file, so it cannot be opened as a document.",
                resolved.display()
            )
            .into());
        }
        if meta.is_dir() {
            return Err(format!(
                "`{}` is a directory, not a document file",
                resolved.display()
            )
            .into());
        }
        if meta.len() as usize > MAX_FILE_BYTES {
            return Err(format!(
                "Document `{}` is too large ({} bytes, limit {} bytes)",
                resolved.display(),
                meta.len(),
                MAX_FILE_BYTES
            )
            .into());
        }
        let bytes = std::fs::read(&resolved)
            .map_err(|e| format!("Failed reading `{}`: {e}", resolved.display()))?;
        let content = String::from_utf8(bytes)
            .map_err(|_| format!("Document `{}` is not valid UTF-8 text", resolved.display()))?;
        let display_title = title
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
            .or_else(|| first_h1_heading(&content))
            .unwrap_or_else(|| {
                resolved
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(trimmed)
                    .to_owned()
            });
        self.open(display_title, content, Some(resolved));
        Ok(self.active_snapshot().unwrap())
    }

    pub fn close(&self) -> bool {
        let mut st = self.state.lock().unwrap();
        let was_open = st.active.take().is_some();
        st.focus = DocFocus::Unfocused;
        st.close_hovered = false;
        drop(st);
        if was_open {
            self.mark_dirty();
        }
        was_open
    }

    pub fn reopen(&self) -> bool {
        let mut st = self.state.lock().unwrap();
        if st.active.is_some() {
            return true;
        }
        let Some(last) = st.last.clone() else {
            return false;
        };
        if st.blocks.is_empty() {
            st.blocks = parse_blocks(&last.content, &mut st.next_id);
        }
        st.active = Some(last);
        st.close_hovered = false;
        drop(st);
        self.mark_dirty();
        true
    }

    pub fn set_close_hovered(&self, hovered: bool) -> bool {
        let mut st = self.state.lock().unwrap();
        if st.active.is_none() || st.close_hovered == hovered {
            return false;
        }
        st.close_hovered = hovered;
        drop(st);
        self.mark_dirty();
        true
    }

    /// Enter interactive block-navigation / comment mode (triggered by `→` on
    /// an empty prompt or clicking a block).
    pub fn enter_focus(&self, block_idx: Option<usize>) -> bool {
        let mut st = self.state.lock().unwrap();
        if st.active.is_none() {
            return false;
        }
        if let Some(idx) = block_idx
            && !st.blocks.is_empty()
        {
            st.selected_block = idx.min(st.blocks.len() - 1);
        } else if !st.blocks.is_empty() {
            st.selected_block = st.selected_block.min(st.blocks.len() - 1);
        }
        st.focus = DocFocus::Navigating;
        st.ensure_selected_visible = true;
        drop(st);
        self.mark_dirty();
        true
    }

    pub fn cancel_or_unfocus(&self) -> bool {
        let mut st = self.state.lock().unwrap();
        if st.active.is_none() {
            return false;
        }
        match st.focus {
            DocFocus::Composing { .. } => {
                st.focus = DocFocus::Navigating;
                st.ensure_selected_visible = true;
                drop(st);
                self.mark_dirty();
                true
            }
            DocFocus::Navigating => {
                st.focus = DocFocus::Unfocused;
                drop(st);
                self.mark_dirty();
                true
            }
            DocFocus::Unfocused => false,
        }
    }

    pub fn move_selection(&self, delta: isize) -> bool {
        let mut st = self.state.lock().unwrap();
        if st.active.is_none() || st.blocks.is_empty() {
            return false;
        }
        let max_idx = st.blocks.len() - 1;
        let next = if delta < 0 {
            st.selected_block.saturating_sub(delta.unsigned_abs())
        } else {
            st.selected_block.saturating_add(delta as usize).min(max_idx)
        };
        if next == st.selected_block && st.focus == DocFocus::Navigating {
            return false;
        }
        st.selected_block = next;
        st.focus = DocFocus::Navigating;
        st.ensure_selected_visible = true;
        drop(st);
        self.mark_dirty();
        true
    }

    pub fn push_comment_char(&self, ch: char) -> bool {
        self.push_comment_text(ch.encode_utf8(&mut [0; 4]))
    }

    /// Typed or pasted text for the composer, which holds one line.
    pub(crate) fn push_comment_text(&self, text: &str) -> bool {
        let text = clean(&text.replace(['\r', '\n'], " "));
        let mut st = self.state.lock().unwrap();
        if st.active.is_none() || st.blocks.is_empty() || text.is_empty() {
            return false;
        }
        match &mut st.focus {
            DocFocus::Navigating => st.focus = DocFocus::Composing { draft: text },
            DocFocus::Composing { draft } => draft.push_str(&text),
            DocFocus::Unfocused => return false,
        }
        st.ensure_selected_visible = true;
        drop(st);
        self.mark_dirty();
        true
    }

    pub fn backspace_comment(&self) -> bool {
        self.edit_draft(|draft| {
            draft.pop();
        })
    }

    pub(crate) fn erase_comment_word(&self) -> bool {
        self.edit_draft(|draft| {
            let kept = draft.trim_end().trim_end_matches(|c: char| !c.is_whitespace()).len();
            draft.truncate(kept);
        })
    }

    pub(crate) fn clear_comment(&self) -> bool {
        self.edit_draft(String::clear)
    }

    fn edit_draft(&self, edit: impl FnOnce(&mut String)) -> bool {
        let mut st = self.state.lock().unwrap();
        let DocFocus::Composing { draft } = &mut st.focus else {
            return false;
        };
        let before = draft.len();
        edit(draft);
        if draft.len() == before {
            return false;
        }
        st.ensure_selected_visible = true;
        drop(st);
        self.mark_dirty();
        true
    }

    /// Commit the current inline comment draft under the selected block and
    /// spawn a background companion model thread to reply & update the doc.
    pub(crate) fn submit_comment_async(
        self: &Arc<Self>,
        aside: Option<Arc<crate::aside::AsideManager>>,
        aside_ctx: Option<crate::aside::AsideRuntimeContext>,
    ) -> bool {
        let (doc_title, full_markdown, block_id, block_raw, prior_thread, comment_id, user_text, revision) = {
            let mut st = self.state.lock().unwrap();
            let draft = match &st.focus {
                DocFocus::Composing { draft } => draft.trim().to_owned(),
                _ => return false,
            };
            if draft.is_empty() || st.blocks.is_empty() {
                st.focus = DocFocus::Navigating;
                drop(st);
                self.mark_dirty();
                return false;
            }
            let sel = st.selected_block.min(st.blocks.len() - 1);
            let comment_id = st.next_id;
            st.next_id = st.next_id.wrapping_add(1);
            let block_id = st.blocks[sel].id;
            let block_raw = st.blocks[sel].raw.clone();
            let prior_thread: Vec<(String, String)> = st.blocks[sel]
                .comments
                .iter()
                .filter_map(|c| match &c.status {
                    CommentStatus::Replied(reply) => Some((c.user_text.clone(), reply.clone())),
                    _ => None,
                })
                .collect();
            st.blocks[sel].comments.push(CommentEntry {
                id: comment_id,
                user_text: draft.clone(),
                status: CommentStatus::Replying,
            });
            st.focus = DocFocus::Navigating;
            st.ensure_selected_visible = true;
            let doc_title = st
                .active
                .as_ref()
                .map(|d| d.title.clone())
                .unwrap_or_else(|| "Document".to_owned());
            let full_markdown = reconstruct_live_markdown(&st.blocks);
            (
                doc_title,
                full_markdown,
                block_id,
                block_raw,
                prior_thread,
                comment_id,
                draft,
                st.revision,
            )
        };
        self.mark_dirty();

        let mgr = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name("typo-doc-comment".into())
            .spawn(move || {
                let result = run_companion_comment(
                    aside.as_deref(),
                    aside_ctx.as_ref(),
                    &doc_title,
                    &full_markdown,
                    &block_raw,
                    &prior_thread,
                    &user_text,
                );
                mgr.finish_comment_reply(block_id, comment_id, revision, result);
            });
        true
    }

    /// `revision` is the document's when the comment was sent: the reply's rewrite is of
    /// that text, so it applies to nothing newer and to no other document.
    fn finish_comment_reply(
        &self,
        block_id: u64,
        comment_id: u64,
        revision: u64,
        result: Result<CompanionDocReply, Error>,
    ) {
        let mut st = self.state.lock().unwrap();
        let block = st.blocks.iter().position(|b| b.id == block_id);
        let Some((block, comment)) = block.and_then(|at| {
            let comment = st.blocks[at].comments.iter().position(|c| c.id == comment_id)?;
            Some((at, comment))
        }) else {
            return;
        };
        match result {
            Ok(mut outcome) => {
                let update = outcome.updated_markdown.filter(|md| !md.trim().is_empty());
                let mut apply = None;
                if let Some(updated) = update {
                    if st.revision != revision {
                        outcome.reply.push_str(
                            " (Edit not applied: the document changed meanwhile. Send the comment again.)",
                        );
                    } else {
                        if st.last.as_ref().is_some_and(|d| d.path.is_some()) {
                            outcome.reply.push_str(" (Changed here only; the file is not saved.)");
                        }
                        apply = Some(updated);
                    }
                }
                st.blocks[block].comments[comment].status = CommentStatus::Replied(outcome.reply);
                if let Some(updated) = apply {
                    st.replace_content(&updated);
                    if let Some(doc) = st.active.as_mut() {
                        doc.content = updated.clone();
                    }
                    if let Some(doc) = st.last.as_mut() {
                        doc.content = updated;
                    }
                }
            }
            Err(err) => {
                st.blocks[block].comments[comment].status = CommentStatus::Error(err.to_string());
            }
        }
        drop(st);
        self.mark_dirty();
    }

    /// Scroll by `delta` lines (positive scrolls down toward the end, negative
    /// scrolls up toward the top). Returns true if the offset changed.
    pub fn scroll_by(&self, delta: i64, width: usize, term_height: usize) -> bool {
        if delta == 0 {
            return false;
        }
        let mut st = self.state.lock().unwrap();
        if st.active.is_none() {
            return false;
        }
        st.ensure_selected_visible = false;
        let total = render_all_rows(&mut st, width).len();
        let max_scroll = max_scroll_offset(total, max_body_rows(term_height));
        let prev = st.scroll.min(max_scroll);
        let next = if delta < 0 {
            prev.saturating_sub(delta.unsigned_abs() as usize)
        } else {
            prev.saturating_add(delta as usize).min(max_scroll)
        };
        if next == prev {
            return false;
        }
        st.scroll = next;
        drop(st);
        self.mark_dirty();
        true
    }

    pub fn scroll_to_top(&self) -> bool {
        let mut st = self.state.lock().unwrap();
        if st.active.is_none() || st.scroll == 0 {
            return false;
        }
        st.ensure_selected_visible = false;
        st.scroll = 0;
        drop(st);
        self.mark_dirty();
        true
    }

    pub fn scroll_to_bottom(&self, width: usize, term_height: usize) -> bool {
        let mut st = self.state.lock().unwrap();
        if st.active.is_none() {
            return false;
        }
        st.ensure_selected_visible = false;
        let total = render_all_rows(&mut st, width).len();
        let max_scroll = max_scroll_offset(total, max_body_rows(term_height));
        if st.scroll == max_scroll {
            return false;
        }
        st.scroll = max_scroll;
        drop(st);
        self.mark_dirty();
        true
    }

    /// Render the bordered, scrollable, interactive document card for the given
    /// terminal dimensions, or `None` if no document is currently open.
    pub fn render_panel(&self, width: usize, term_height: usize) -> Option<RenderedDocPanel> {
        let mut st = self.state.lock().unwrap();
        st.active.as_ref()?;
        st.view_size = (width, term_height);
        let width = width.max(MIN_PANEL_WIDTH);
        let body_budget = max_body_rows(term_height);
        let focused = st.focus != DocFocus::Unfocused;
        let composing = matches!(st.focus, DocFocus::Composing { .. });
        let close_hovered = st.close_hovered;
        let selected_has_comments = st
            .blocks
            .get(st.selected_block)
            .is_some_and(|b| !b.comments.is_empty());

        let all_rows = render_all_rows(&mut st, width);
        let total = all_rows.len();

        // Outer box sits inset by 1 cell on left & right (` ╭───...───╮ `) so it
        // aligns to the exact cell with Typo's Welcome card and footer text.
        let box_w = width.saturating_sub(2).max(MIN_PANEL_WIDTH);
        // Show the right-edge vertical scrollbar only when focused and overflowed,
        // keeping unfocused reading clean (matching Claude's document panel).
        let has_scrollbar = focused && total > body_budget;
        let inner_w = inner_content_width(width);
        let max_scroll = max_scroll_offset(total, body_budget);

        // Keep selected block (and its active composer/thread) visible when navigating.
        if st.ensure_selected_visible && focused {
            if let Some(first_sel) = all_rows.iter().position(|r| r.selected) {
                let last_sel = all_rows
                    .iter()
                    .rposition(|r| r.selected)
                    .unwrap_or(first_sel);
                let window = body_budget.saturating_sub(2).max(1);
                st.scroll = scroll_to_selection(
                    st.scroll,
                    first_sel,
                    last_sel,
                    window,
                    composing || selected_has_comments,
                );
            }
            st.ensure_selected_visible = false;
        }

        let scroll = st.scroll.min(max_scroll);
        st.scroll = scroll;

        let border_paint = |s: &str| -> String {
            if focused {
                crate::canvas::accent(s)
            } else {
                crate::canvas::border_accent(s)
            }
        };

        let mut rows = Vec::new();
        let mut row_blocks: Vec<Option<usize>> = Vec::new();

        // Top border: ` ╭───────────────────────────────×─╮ `
        let left_dashes = box_w.saturating_sub(4);
        let mouse = st.mouse;
        let x_glyph = if !mouse {
            border_paint("─")
        } else if close_hovered {
            crate::canvas::error("×")
        } else {
            crate::canvas::muted("×")
        };
        rows.push(format!(
            " {}{}{} ",
            border_paint(&format!("╭{}", "─".repeat(left_dashes))),
            x_glyph,
            border_paint("─╮"),
        ));
        row_blocks.push(None);
        // ` ` (1) + `╭` (1) + left_dashes -> column of `×`
        let x_col = 2 + left_dashes;
        let close_cols = if mouse {
            x_col.saturating_sub(1)..(x_col + 2).min(width)
        } else {
            0..0
        };

        // Reserve indicator row if overflowed.
        let has_above = scroll > 0;
        let mut visible_count = body_budget;
        let remaining = total.saturating_sub(scroll + visible_count);
        let show_indicator = has_above || remaining > 0;
        if show_indicator && visible_count > 1 {
            visible_count -= 1;
        }
        let end = (scroll + visible_count).min(total);
        let remaining = total.saturating_sub(end);

        // Precompute vertical scrollbar glyphs for the visible body rows.
        let visible_len = end.saturating_sub(scroll);
        let scrollbar = build_scrollbar(visible_len, scroll, total, has_scrollbar);

        let frame_row = |content: &str, scroll_glyph: &str| -> String {
            let clipped = crate::footer::truncate(content, inner_w, "");
            let vis = crate::width::visible_width(&clipped);
            let pad = inner_w.saturating_sub(vis);
            // ` │ ` (3) + inner_w + ` ` (1) + scroll_glyph (1) + ` │ ` (3) = width
            format!(
                " {} {}{} {} {} ",
                border_paint("│"),
                clipped,
                " ".repeat(pad),
                scroll_glyph,
                border_paint("│"),
            )
        };

        for (i, row) in all_rows[scroll..end].iter().enumerate() {
            let sb = scrollbar.get(i).map(String::as_str).unwrap_or(" ");
            rows.push(frame_row(&row.text, sb));
            row_blocks.push(row.block_idx);
        }

        // Compact overflow indicator matching Claude's `↑ 49 more · ↓ 1 more` style.
        if has_above || remaining > 0 {
            let mut parts = Vec::new();
            if has_above {
                parts.push(format!("↑ {scroll} more"));
            }
            if remaining > 0 {
                parts.push(format!("↓ {remaining} more"));
            }
            let indicator = format!("  {}", crate::canvas::muted(&parts.join(" · ")));
            rows.push(frame_row(&indicator, " "));
            row_blocks.push(None);
        }

        // Blank separator + mode-aware footer hint inside the box.
        rows.push(frame_row("", " "));
        row_blocks.push(None);
        let hint = if composing {
            "  esc to cancel"
        } else if focused {
            let verb = if selected_has_comments {
                "type to reply"
            } else {
                "type to comment"
            };
            if inner_w >= 44 {
                if verb == "type to reply" {
                    "  type to reply · ↑/↓ to move · esc to go back"
                } else {
                    "  type to comment · ↑/↓ to move · esc to go back"
                }
            } else {
                "  type · ↑/↓ · esc"
            }
        } else if inner_w >= 54 && mouse {
            "  → to comment · Shift+↑↓/wheel scroll · Alt+X close"
        } else if inner_w >= 48 {
            "  → to comment · Shift+↑↓ scroll · Alt+X close"
        } else if inner_w >= 34 {
            "  → to comment · Alt+X close"
        } else {
            "  → to comment"
        };
        rows.push(frame_row(&crate::canvas::muted(hint), " "));
        row_blocks.push(None);

        // Bottom border: ` ╰─────────────────────────────────╯ `
        rows.push(format!(
            " {} ",
            border_paint(&format!("╰{}╯", "─".repeat(box_w.saturating_sub(2))))
        ));
        row_blocks.push(None);
        // 1-row floating gap above the editor's top rule.
        rows.push(" ".repeat(width));
        row_blocks.push(None);

        Some(RenderedDocPanel {
            rows,
            close_cols,
            row_blocks,
        })
    }

    /// Execute the built-in `share_document` agent tool.
    pub fn execute_tool(&self, cwd: &Path, args: &Value) -> Result<String, Error> {
        let action = args["action"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("open")
            .to_ascii_lowercase();

        if matches!(action.as_str(), "open" | "update" | "close" | "clear" | "hide")
            && self.is_composing()
            && !(action == "update" && args["content"].as_str().is_some())
        {
            return Err("The user is typing a comment on the open document, so it was not replaced or closed. Use `update` with `content`, or `append`, or try again later.".into());
        }

        match action.as_str() {
            "read" | "status" => {
                let st = self.state.lock().unwrap();
                let Some(doc) = &st.active else {
                    return Ok("No shared document is currently open.".to_owned());
                };
                let mut out = format!("Title: {}\n\n{}\n", doc.title, doc.content);
                let mut comment_lines = Vec::new();
                for block in &st.blocks {
                    for c in &block.comments {
                        let status = match &c.status {
                            CommentStatus::Replying => "replying...".to_owned(),
                            CommentStatus::Replied(r) => r.clone(),
                            CommentStatus::Error(e) => format!("error: {e}"),
                        };
                        comment_lines.push(format!(
                            "- On `{}`: user said \"{}\" -> {}",
                            block.raw.lines().next().unwrap_or("").trim(),
                            c.user_text,
                            status
                        ));
                    }
                }
                if !comment_lines.is_empty() {
                    out.push_str("\nInline comments:\n");
                    out.push_str(&comment_lines.join("\n"));
                }
                Ok(out)
            }
            "close" | "clear" | "hide" => {
                let closed = self.close();
                if closed {
                    Ok("Closed the shared document panel.".to_owned())
                } else {
                    Ok("Shared document panel was already closed.".to_owned())
                }
            }
            "open" | "update" => {
                let title = args["title"].as_str().map(str::to_owned);
                let path_arg = args["path"].as_str().map(str::trim).filter(|s| !s.is_empty());
                let content_arg = args["content"].as_str();

                if let Some(content) = content_arg {
                    let path_buf = path_arg.map(|p| {
                        if Path::new(p).is_absolute() {
                            PathBuf::from(p)
                        } else {
                            cwd.join(p)
                        }
                    });
                    if action == "update" {
                        self.update(title, content.to_owned(), path_buf);
                    } else {
                        let resolved_title = title
                            .filter(|t| !t.trim().is_empty())
                            .or_else(|| {
                                path_arg.and_then(|p| {
                                    Path::new(p)
                                        .file_name()
                                        .and_then(|n| n.to_str())
                                        .map(str::to_owned)
                                })
                            })
                            .unwrap_or_else(|| "Document".to_owned());
                        self.open(resolved_title, content.to_owned(), path_buf);
                    }
                    let snap = self.active_snapshot().unwrap();
                    let line_count = snap.content.lines().count();
                    Ok(format!(
                        "Shared document \"{}\" in the live scrollable panel ({line_count} lines).",
                        snap.title
                    ))
                } else if let Some(path_str) = path_arg {
                    let doc = self.open_file(cwd, path_str, title)?;
                    let line_count = doc.content.lines().count();
                    Ok(format!(
                        "Shared file \"{}\" in the live scrollable panel ({line_count} lines).",
                        doc.title
                    ))
                } else {
                    Err("share_document requires either `content` or `path`".into())
                }
            }
            "append" => {
                let chunk = args["content"]
                    .as_str()
                    .ok_or("share_document(action=\"append\") requires `content`")?;
                let title = args["title"].as_str().map(str::to_owned);
                self.append(title, chunk);
                let snap = self.active_snapshot().unwrap();
                let line_count = snap.content.lines().count();
                Ok(format!(
                    "Appended to shared document \"{}\" ({line_count} lines total).",
                    snap.title
                ))
            }
            other => Err(format!(
                "Unknown share_document action `{other}` (expected open, update, append, read, or close)"
            )
            .into()),
        }
    }
}

struct CompanionDocReply {
    reply: String,
    updated_markdown: Option<String>,
}

fn run_companion_comment(
    aside: Option<&crate::aside::AsideManager>,
    aside_ctx: Option<&crate::aside::AsideRuntimeContext>,
    title: &str,
    full_markdown: &str,
    block_raw: &str,
    prior_thread: &[(String, String)],
    user_comment: &str,
) -> Result<CompanionDocReply, Error> {
    const NO_MODEL: &str =
        "No model is connected, so nothing was sent. Run /login, then /model, and comment again.";
    let ctx = aside_ctx.ok_or(NO_MODEL)?;
    // Always use the exact same model/connection as the main thread so plan
    // entitlements, provider auth, and model behavior stay consistent.
    let conn = ctx
        .fallback_connection
        .clone()
        .ok_or(NO_MODEL)?;
    let system = concat!(
        "You are a fast inline document editor responding to a user's comment on a live shared Markdown document.\n",
        "Return ONLY valid JSON with two keys:\n",
        "- \"reply\": a single concise sentence confirming the update or answering the user's comment.\n",
        "- \"updated_markdown\": the full updated Markdown document incorporating the user's answer/feedback ",
        "(remove answered questions or update the relevant lines cleanly), or null if no document edit is needed.\n",
        "Do not wrap in prose outside the JSON."
    );
    let mut prompt = format!(
        "Document title: {title}\n\nCurrent Markdown document:\n```markdown\n{full_markdown}\n```\n\nSelected block:\n{block_raw}\n"
    );
    if !prior_thread.is_empty() {
        prompt.push_str("\nPrevious comments on this block:\n");
        for (u, a) in prior_thread {
            prompt.push_str(&format!("User: {u}\nAssistant: {a}\n"));
        }
    }
    prompt.push_str(&format!("\nUser's new inline comment:\n{user_comment}\n"));

    // Sent the way Aside's requests are: inside the spending limit, and counted.
    let aside = aside.ok_or("Inline comments cannot be answered here.")?;
    let raw = aside.request(ctx, &conn, system, &prompt, reply_limit(&conn, full_markdown))?;
    parse_companion_reply(&raw)
}

/// Output tokens for a reply, which may have to hold the whole document rewritten.
fn reply_limit(conn: &crate::connection::Connection, markdown: &str) -> u64 {
    let needed = (markdown.len() as u64 / 3 + 1024).clamp(2048, 32_768);
    needed.min(conn.descriptor["maxTokens"].as_u64().unwrap_or(2048).max(2048))
}

fn parse_companion_reply(raw: &str) -> Result<CompanionDocReply, Error> {
    let trimmed = raw.trim();
    let candidate = if let Some(start) = trimmed.find('{')
        && let Some(end) = trimmed.rfind('}')
        && end > start
    {
        &trimmed[start..=end]
    } else {
        trimmed
    };
    if let Ok(parsed) = json::parse(candidate)
        && parsed.is_object()
    {
        let reply = parsed["reply"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Updated the document.")
            .to_owned();
        let updated_markdown = parsed["updated_markdown"]
            .as_str()
            .map(str::to_owned)
            .filter(|s| !s.trim().is_empty());
        return Ok(CompanionDocReply {
            reply,
            updated_markdown,
        });
    }
    // Unreadable JSON is most often an answer cut off at the output limit.
    if trimmed.starts_with('{')
        || trimmed.starts_with("```")
        || trimmed.contains("\"updated_markdown\"")
    {
        return Err("The reply was cut off or garbled, so nothing changed. Ask for less, or ask in the prompt.".into());
    }
    Ok(CompanionDocReply {
        reply: trimmed.lines().next().unwrap_or("Noted.").trim().to_owned(),
        updated_markdown: None,
    })
}

fn inner_content_width(width: usize) -> usize {
    // ` │ ` (3) + inner_w + ` ` (1) + scroll_glyph (1) + ` │ ` (3) = width
    width.saturating_sub(8).max(16)
}

fn first_h1_heading(markdown: &str) -> Option<String> {
    markdown
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .and_then(|l| l.strip_prefix("# "))
        .map(|h| h.trim().to_owned())
        .filter(|h| !h.is_empty())
}

fn max_body_rows(term_height: usize) -> usize {
    (term_height / 3).clamp(5, 16)
}

fn max_scroll_offset(total_lines: usize, body_budget: usize) -> usize {
    if total_lines <= body_budget {
        return 0;
    }
    let visible_when_overflow = body_budget.saturating_sub(1).max(1);
    total_lines.saturating_sub(visible_when_overflow)
}

/// Scroll offset that brings the selected rows into a `window`-row view. When
/// they are taller than the view, `keep_end` decides which end stays visible:
/// the composer / newest reply at the bottom, or the start of the block.
fn scroll_to_selection(
    scroll: usize,
    first: usize,
    last: usize,
    window: usize,
    keep_end: bool,
) -> usize {
    let end_visible = (last + 1).saturating_sub(window);
    if end_visible > first {
        if keep_end { end_visible } else { first }
    } else {
        scroll.clamp(end_visible, first)
    }
}

fn build_scrollbar(
    visible_len: usize,
    scroll: usize,
    total: usize,
    enabled: bool,
) -> Vec<String> {
    if !enabled || visible_len == 0 {
        return vec![" ".to_owned(); visible_len];
    }
    if visible_len <= 2 {
        return vec![crate::canvas::muted("┃"); visible_len];
    }
    let track_len = visible_len - 2;
    let thumb_len = ((track_len * visible_len) / total.max(1)).clamp(1, track_len);
    let max_scroll = total.saturating_sub(visible_len).max(1);
    let thumb_start = ((track_len.saturating_sub(thumb_len)) * scroll) / max_scroll;
    let thumb_end = thumb_start + thumb_len;

    let mut out = Vec::with_capacity(visible_len);
    out.push(crate::canvas::muted("↑"));
    for i in 0..track_len {
        if i >= thumb_start && i < thumb_end {
            out.push(crate::canvas::accent("┃"));
        } else {
            out.push(crate::canvas::dim("│"));
        }
    }
    out.push(crate::canvas::muted("↓"));
    out
}

fn render_all_rows(st: &mut DocPanelState, width: usize) -> Vec<RenderedRow> {
    let Some(title) = st.active.as_ref().map(|d| d.title.clone()) else {
        return Vec::new();
    };
    let inner_w = inner_content_width(width);
    // Reserve 2 cols for left gutter (`❯ ` or `~ ` or `  `).
    let text_w = inner_w.saturating_sub(2).max(10);
    let md = st
        .markdown
        .get_or_insert_with(|| crate::interactive::markdown::Markdown::startup(None));
    let styled = md.is_styled();
    let focused = st.focus != DocFocus::Unfocused;
    let selected_idx = st.selected_block;
    let draft_opt = match &st.focus {
        DocFocus::Composing { draft } => Some(draft.as_str()),
        _ => None,
    };
    let spinner_idx = ((st.started_at.elapsed().as_millis() / 120) as usize) % SPINNER_FRAMES.len();
    let spinner = SPINNER_FRAMES[spinner_idx];

    let mut out = Vec::new();

    // Document title header only when the document does not already begin with an `# H1` heading.
    let first_is_h1 = st
        .blocks
        .first()
        .is_some_and(|b| b.raw.trim().starts_with("# "));

    if !title.is_empty() && !first_is_h1 {
        let styled_title = crate::canvas::success(&title);
        for row in crate::display_rows::display_rows(&styled_title, text_w) {
            out.push(RenderedRow {
                text: format!("  {}", row.text(&styled_title)),
                block_idx: None,
                selected: false,
            });
        }
        if !st.blocks.is_empty() {
            out.push(RenderedRow {
                text: String::new(),
                block_idx: None,
                selected: false,
            });
        }
    }

    if st.cache_key != (st.revision, text_w, styled) {
        st.cache_key = (st.revision, text_w, styled);
        st.line_cache.clear();
    }

    for (idx, block) in st.blocks.iter().enumerate() {
        if block.blank_before && !out.is_empty() && !out.last().unwrap().text.is_empty() {
            out.push(RenderedRow {
                text: String::new(),
                block_idx: None,
                selected: false,
            });
        }

        let is_selected = focused && idx == selected_idx;
        let block_lines = st
            .line_cache
            .entry(block.id)
            .or_insert_with(|| render_block_lines(md, block, text_w, styled));

        for (line_i, line) in block_lines.iter().enumerate() {
            let gutter = if is_selected && line_i == 0 {
                if styled {
                    "\x1b[7m❯\x1b[27m ".to_owned()
                } else {
                    "> ".to_owned()
                }
            } else if line_i == 0 {
                match block.diff {
                    BlockDiffKind::Modified => format!("{} ", crate::canvas::muted("~")),
                    BlockDiffKind::Deleted => format!("{} ", crate::canvas::muted("-")),
                    BlockDiffKind::Added => format!("{} ", crate::canvas::success("+")),
                    BlockDiffKind::Unchanged => "  ".to_owned(),
                }
            } else {
                "  ".to_owned()
            };

            let composed = if is_selected && styled {
                let raw_row = format!("{gutter}{line}");
                let vis = crate::width::visible_width(&raw_row);
                let fill = " ".repeat(inner_w.saturating_sub(vis));
                crate::canvas::selected_bg_row(&format!("{raw_row}{fill}"))
            } else {
                format!("{gutter}{line}")
            };

            out.push(RenderedRow {
                text: composed,
                block_idx: Some(idx),
                selected: is_selected,
            });
        }

        // Inline comment threads attached directly underneath this block.
        let thread_bar = crate::canvas::accent("│");
        let thread_w = text_w.saturating_sub(4).max(8);
        for comment in &block.comments {
            for (ci, chunk) in wrap_plain_lines(&comment.user_text, thread_w)
                .into_iter()
                .enumerate()
            {
                let prefix = if ci == 0 {
                    format!("  {thread_bar} > ")
                } else {
                    format!("  {thread_bar}   ")
                };
                out.push(RenderedRow {
                    text: format!("{prefix}{chunk}"),
                    block_idx: Some(idx),
                    selected: is_selected,
                });
            }
            match &comment.status {
                CommentStatus::Replying => {
                    out.push(RenderedRow {
                        text: format!(
                            "  {thread_bar} {} {}",
                            crate::canvas::warning(&spinner.to_string()),
                            crate::canvas::muted("Replying..."),
                        ),
                        block_idx: Some(idx),
                        selected: is_selected,
                    });
                }
                CommentStatus::Replied(reply) => {
                    for (ri, chunk) in wrap_plain_lines(&clean(reply), thread_w).into_iter().enumerate() {
                        let lead = if ri == 0 {
                            format!("  {thread_bar} ● ")
                        } else {
                            format!("  {thread_bar}   ")
                        };
                        out.push(RenderedRow {
                            text: format!("{lead}{chunk}"),
                            block_idx: Some(idx),
                            selected: is_selected,
                        });
                    }
                }
                CommentStatus::Error(err) => {
                    for chunk in wrap_plain_lines(&clean(err), thread_w).into_iter().take(6) {
                        out.push(RenderedRow {
                            text: format!("  {thread_bar} {}", crate::canvas::error(&chunk)),
                            block_idx: Some(idx),
                            selected: is_selected,
                        });
                    }
                }
            }
        }

        // Inline comment composer when the user is typing on this block.
        if is_selected
            && let Some(draft) = draft_opt
        {
            for text in composer_rows(draft, &thread_bar, thread_w, styled) {
                out.push(RenderedRow {
                    text,
                    block_idx: Some(idx),
                    selected: true,
                });
            }
        }
    }

    if out.is_empty() {
        out.push(RenderedRow {
            text: format!("  {}", crate::canvas::muted("(empty document)")),
            block_idx: None,
            selected: false,
        });
    }
    out
}

/// Rows of the inline comment composer: the wrapped draft, the cursor after its
/// last character, and the send hint (on its own row when it does not fit).
fn composer_rows(draft: &str, thread_bar: &str, thread_w: usize, styled: bool) -> Vec<String> {
    const SEND_HINT: &str = " ↵ send";
    let cursor = if styled { "\x1b[7m \x1b[27m" } else { "_" };
    // Keep one cell free on every row so the cursor is never clipped.
    let mut chunks = wrap_plain_lines(draft, thread_w.saturating_sub(1).max(1));
    let last = chunks.pop().unwrap_or_default();
    let used = crate::width::visible_width(&last) + 1;
    let mut rows: Vec<String> = chunks;
    if used + crate::width::visible_width(SEND_HINT) <= thread_w {
        rows.push(format!("{last}{cursor}{}", crate::canvas::muted(SEND_HINT)));
    } else {
        rows.push(format!("{last}{cursor}"));
        rows.push(crate::canvas::muted(SEND_HINT.trim_start()));
    }
    rows.into_iter()
        .enumerate()
        .map(|(i, row)| format!("  {thread_bar} {} {row}", if i == 0 { ">" } else { " " }))
        .collect()
}

fn render_block_lines(
    md: &crate::interactive::markdown::Markdown,
    block: &DocBlock,
    text_w: usize,
    styled: bool,
) -> Vec<String> {
    match block.diff {
        BlockDiffKind::Deleted => {
            let mut lines = Vec::new();
            for raw_line in clean(&block.raw).lines() {
                for chunk in wrap_plain_lines(raw_line, text_w) {
                    if styled {
                        if crate::canvas::is_light_canvas() {
                            lines.push(format!("\x1b[48;2;252;220;222m\x1b[38;2;140;24;34m\x1b[9m{chunk}\x1b[29m\x1b[39m\x1b[49m"));
                        } else {
                            lines.push(format!("\x1b[48;2;115;35;42m\x1b[97m\x1b[9m{chunk}\x1b[29m\x1b[39m\x1b[49m"));
                        }
                    } else {
                        lines.push(format!("-{chunk}"));
                    }
                }
            }
            if lines.is_empty() {
                lines.push(String::new());
            }
            lines
        }
        BlockDiffKind::Modified => {
            let old = clean(block.prev_raw.as_deref().unwrap_or(""));
            let diffed = render_word_diff(&old, &clean(&block.raw), styled);
            let mut lines = Vec::new();
            for raw_line in diffed.lines() {
                for row in crate::display_rows::display_rows(raw_line, text_w) {
                    lines.push(row.text(raw_line).to_owned());
                }
            }
            if lines.is_empty() {
                lines.push(String::new());
            }
            lines
        }
        BlockDiffKind::Added => {
            let mut lines = Vec::new();
            for raw_line in clean(&block.raw).lines() {
                for chunk in wrap_plain_lines(raw_line, text_w) {
                    if styled {
                        if crate::canvas::is_light_canvas() {
                            lines.push(format!("\x1b[48;2;214;245;222m\x1b[38;2;20;90;38m{chunk}\x1b[39m\x1b[49m"));
                        } else {
                            lines.push(format!("\x1b[48;2;32;96;48m\x1b[97m{chunk}\x1b[39m\x1b[49m"));
                        }
                    } else {
                        lines.push(format!("+{chunk}"));
                    }
                }
            }
            if lines.is_empty() {
                lines.push(String::new());
            }
            lines
        }
        BlockDiffKind::Unchanged => {
            let rendered = md.render_untransformed(&block.raw, text_w);
            let mut lines = Vec::new();
            for raw_line in rendered.lines() {
                if raw_line.is_empty() {
                    continue;
                }
                for row in crate::display_rows::display_rows(raw_line, text_w) {
                    lines.push(row.text(raw_line).to_owned());
                }
            }
            if lines.is_empty() {
                lines.push(String::new());
            }
            lines
        }
    }
}

/// Split Markdown text into individually selectable blocks (headings, list items,
/// fenced code blocks, and paragraphs).
pub(crate) fn parse_blocks(markdown: &str, next_id: &mut u64) -> Vec<DocBlock> {
    let mut blocks = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut in_fence = false;
    let mut blank_before = false;
    let mut pending_blank = false;

    let flush = |blocks: &mut Vec<DocBlock>,
                 current: &mut Vec<String>,
                 blank_before: &mut bool,
                 next_id: &mut u64| {
        if current.is_empty() {
            return;
        }
        let raw = current.join("\n");
        current.clear();
        let id = *next_id;
        *next_id = next_id.wrapping_add(1);
        blocks.push(DocBlock {
            id,
            raw,
            prev_raw: None,
            diff: BlockDiffKind::Unchanged,
            blank_before: *blank_before,
            comments: Vec::new(),
        });
        *blank_before = false;
    };

    for line in markdown.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            if in_fence {
                current.push(line.to_owned());
                in_fence = false;
                flush(&mut blocks, &mut current, &mut blank_before, next_id);
            } else {
                flush(&mut blocks, &mut current, &mut blank_before, next_id);
                blank_before = pending_blank;
                pending_blank = false;
                in_fence = true;
                current.push(line.to_owned());
            }
            continue;
        }
        if in_fence {
            current.push(line.to_owned());
            continue;
        }
        if trimmed.is_empty() {
            flush(&mut blocks, &mut current, &mut blank_before, next_id);
            pending_blank = true;
            continue;
        }
        if trimmed.starts_with('#') {
            flush(&mut blocks, &mut current, &mut blank_before, next_id);
            blank_before = pending_blank;
            pending_blank = false;
            current.push(line.to_owned());
            flush(&mut blocks, &mut current, &mut blank_before, next_id);
            continue;
        }
        if is_list_item_start(trimmed) {
            flush(&mut blocks, &mut current, &mut blank_before, next_id);
            blank_before = pending_blank;
            pending_blank = false;
            current.push(line.to_owned());
            continue;
        }
        if current.is_empty() {
            blank_before = pending_blank;
            pending_blank = false;
        }
        current.push(line.to_owned());
    }
    flush(&mut blocks, &mut current, &mut blank_before, next_id);
    blocks
}

fn is_list_item_start(trimmed: &str) -> bool {
    if trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ") {
        return true;
    }
    let digits = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    digits > 0 && trimmed[digits..].starts_with(". ")
}

fn reconstruct_live_markdown(blocks: &[DocBlock]) -> String {
    let mut out = String::new();
    for block in blocks {
        if block.diff == BlockDiffKind::Deleted {
            continue;
        }
        if !out.is_empty() {
            if block.blank_before {
                out.push_str("\n\n");
            } else {
                out.push('\n');
            }
        }
        out.push_str(&block.raw);
    }
    out
}

/// How far from its expected place an edited block's old version is looked for. It keeps
/// an update of a large document from comparing every block with every other.
const MATCH_WINDOW: usize = 64;

/// Diff `old_blocks` against `new_markdown`, preserving comment threads and marking
/// word-level diffs. A deletion is shown until the next change, or for as long as the
/// block has comments or is `keep`, the block a comment is being typed on.
fn diff_blocks(
    old_blocks: Vec<DocBlock>,
    new_markdown: &str,
    next_id: &mut u64,
    keep: Option<u64>,
) -> Vec<DocBlock> {
    let new_blocks = parse_blocks(new_markdown, next_id);
    let mut matched_old = vec![false; old_blocks.len()];
    let mut new_to_old: Vec<Option<usize>> = vec![None; new_blocks.len()];

    // Pass 1: exact text match.
    let mut same_text: HashMap<&str, VecDeque<usize>> = HashMap::new();
    for (oi, ob) in old_blocks.iter().enumerate() {
        if ob.diff != BlockDiffKind::Deleted {
            same_text.entry(&ob.raw).or_default().push_back(oi);
        }
    }
    for (ni, nb) in new_blocks.iter().enumerate() {
        if let Some(oi) = same_text.get_mut(nb.raw.as_str()).and_then(VecDeque::pop_front) {
            matched_old[oi] = true;
            new_to_old[ni] = Some(oi);
        }
    }

    // Pass 2: fuzzy word-overlap match for edited blocks (e.g. "Questions for you" -> "Question for you").
    let words = |raw: &str| -> HashSet<String> { raw.split_whitespace().map(str::to_owned).collect() };
    let old_left: Vec<(usize, HashSet<String>)> = old_blocks
        .iter()
        .enumerate()
        .filter(|(oi, ob)| !matched_old[*oi] && ob.diff != BlockDiffKind::Deleted)
        .map(|(oi, ob)| (oi, words(&ob.raw)))
        .collect();
    let new_left: Vec<usize> = (0..new_blocks.len())
        .filter(|&ni| new_to_old[ni].is_none())
        .collect();
    for (k, &ni) in new_left.iter().enumerate() {
        let wanted = words(&new_blocks[ni].raw);
        let center = k * old_left.len() / new_left.len();
        let end = (center + MATCH_WINDOW + 1).min(old_left.len());
        let mut best: Option<(usize, f32)> = None;
        for (oi, have) in &old_left[center.saturating_sub(MATCH_WINDOW).min(end)..end] {
            if matched_old[*oi] {
                continue;
            }
            let sim = word_similarity(have, &wanted);
            if sim >= 0.4 && best.is_none_or(|(_, s)| sim > s) {
                best = Some((*oi, sim));
            }
        }
        if let Some((oi, _)) = best {
            matched_old[oi] = true;
            new_to_old[ni] = Some(oi);
        }
    }

    // Build output preserving deleted blocks in their approximate relative position.
    let deleted = |oi: usize| -> Option<DocBlock> {
        let old = &old_blocks[oi];
        let shown = old.diff != BlockDiffKind::Deleted
            || !old.comments.is_empty()
            || keep == Some(old.id);
        (!matched_old[oi] && shown).then(|| DocBlock {
            diff: BlockDiffKind::Deleted,
            ..old.clone()
        })
    };
    let mut result = Vec::new();
    let mut next_old_cursor = 0usize;

    for (ni, mut nb) in new_blocks.into_iter().enumerate() {
        if let Some(oi) = new_to_old[ni] {
            // Emit any unmatched old blocks that came before `oi` as Deleted.
            result.extend((next_old_cursor..oi).filter_map(&deleted));
            // Never backwards: a moved block must not repeat the deletions.
            next_old_cursor = next_old_cursor.max(oi + 1);

            let old_b = &old_blocks[oi];
            nb.id = old_b.id;
            nb.comments = old_b.comments.clone();
            if old_b.raw == nb.raw {
                nb.diff = BlockDiffKind::Unchanged;
                nb.prev_raw = None;
            } else {
                nb.diff = BlockDiffKind::Modified;
                nb.prev_raw = Some(old_b.raw.clone());
            }
            result.push(nb);
        } else {
            nb.diff = BlockDiffKind::Added;
            result.push(nb);
        }
    }

    // Emit any remaining unmatched old blocks at the tail as Deleted.
    result.extend((next_old_cursor..old_blocks.len()).filter_map(&deleted));
    result
}

fn word_similarity(a: &HashSet<String>, b: &HashSet<String>) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let inter = a.intersection(b).count();
    inter as f32 / (a.len() + b.len() - inter) as f32
}

/// Inline word-level diff: removed words rendered with red bg + strikethrough,
/// added words rendered with green bg.
fn render_word_diff(old: &str, new: &str, styled: bool) -> String {
    let a = tokenize_words(old);
    let b = tokenize_words(new);
    let n = a.len();
    let m = b.len();
    // Guard against pathological huge blocks.
    if n * m > 40_000 {
        return new.to_owned();
    }
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if a[i] == b[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }

    let mut out = String::new();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i] == b[j] {
            out.push_str(a[i]);
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            push_removed(&mut out, a[i], styled);
            i += 1;
        } else {
            push_added(&mut out, b[j], styled);
            j += 1;
        }
    }
    while i < n {
        push_removed(&mut out, a[i], styled);
        i += 1;
    }
    while j < m {
        push_added(&mut out, b[j], styled);
        j += 1;
    }
    out
}

fn push_removed(out: &mut String, tok: &str, styled: bool) {
    if tok.chars().all(char::is_whitespace) {
        out.push_str(tok);
        return;
    }
    if styled {
        if crate::canvas::is_light_canvas() {
            out.push_str("\x1b[48;2;252;220;222m\x1b[38;2;140;24;34m\x1b[9m");
        } else {
            out.push_str("\x1b[48;2;115;35;42m\x1b[97m\x1b[9m");
        }
        out.push_str(tok);
        out.push_str("\x1b[29m\x1b[39m\x1b[49m");
    } else {
        out.push_str("[-");
        out.push_str(tok);
        out.push_str("-]");
    }
}

fn push_added(out: &mut String, tok: &str, styled: bool) {
    if tok.chars().all(char::is_whitespace) {
        out.push_str(tok);
        return;
    }
    if styled {
        if crate::canvas::is_light_canvas() {
            out.push_str("\x1b[48;2;214;245;222m\x1b[38;2;20;90;38m");
        } else {
            out.push_str("\x1b[48;2;32;96;48m\x1b[97m");
        }
        out.push_str(tok);
        out.push_str("\x1b[39m\x1b[49m");
    } else {
        out.push_str("{+");
        out.push_str(tok);
        out.push_str("+}");
    }
}

fn tokenize_words(s: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut start = 0;
    let mut in_ws = None;
    for (idx, ch) in s.char_indices() {
        let ws = ch.is_whitespace();
        match in_ws {
            None => {
                in_ws = Some(ws);
                start = idx;
            }
            Some(prev) if prev != ws => {
                tokens.push(&s[start..idx]);
                start = idx;
                in_ws = Some(ws);
            }
            _ => {}
        }
    }
    if start < s.len() {
        tokens.push(&s[start..]);
    }
    tokens
}

fn wrap_plain_lines(text: &str, width: usize) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }
    crate::display_rows::display_rows(text, width.max(1))
        .into_iter()
        .map(|row| row.text(text).to_owned())
        .collect()
}

pub(crate) fn is_doc_panel_tool(name: &str) -> bool {
    name == "share_document"
}

pub(crate) fn tool_definitions() -> Vec<Value> {
    vec![object! {
        "type": "function",
        function: {
            name: "share_document",
            description: "Display, update, or read a live scrollable, closeable, interactively commentable Markdown document panel above the user's prompt while you continue working. Users can scroll, select individual blocks/questions, and leave inline comments that update the document live.",
            parameters: {
                "type": "object",
                properties: {
                    action: {
                        "type": "string",
                        "enum": ["open", "update", "append", "read", "close"],
                        description: "Panel operation: `open` (default, resets scroll), `update` (diffs new Markdown into the open document preserving scroll & inline comments), `append` (adds Markdown), `read` (inspect current document & inline user comments), or `close`."
                    },
                    title: {
                        "type": "string",
                        description: "Short document title shown at the top of the panel (e.g. `Plan: OAuth token refresh`)."
                    },
                    content: {
                        "type": "string",
                        description: "Markdown content to display in the panel."
                    },
                    path: {
                        "type": "string",
                        description: "Optional file path (relative to cwd or absolute) to load and display when `content` is omitted."
                    }
                }
            }
        }
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interactive::markdown::Markdown;

    fn plain_mgr() -> Arc<DocPanelManager> {
        let mgr = DocPanelManager::new();
        mgr.set_markdown_theme(Markdown::with_styles(false));
        mgr
    }

    #[test]
    fn open_scroll_indicators_and_close_lifecycle() {
        let mgr = plain_mgr();
        assert!(!mgr.is_open());
        assert!(mgr.render_panel(80, 30).is_none());

        let body = (1..=40)
            .map(|i| format!("- Item number {i} with enough detail to be readable"))
            .collect::<Vec<_>>()
            .join("\n");
        mgr.open("Plan: Live Doc Panel".into(), body, None);
        assert!(mgr.is_open());
        assert!(mgr.take_dirty());
        assert!(!mgr.take_dirty());

        let first = mgr.render_panel(80, 30).expect("panel should render");
        assert!(first.rows[0].contains('×'));
        assert!(first.rows.iter().any(|r| r.contains("Plan: Live Doc Panel")));
        assert!(first.rows.iter().any(|r| r.contains("↓ ") && r.contains("more")));
        assert!(!first.rows.iter().any(|r| r.contains("↑ ")));
        assert!(first.rows.iter().any(|r| r.contains("→ to comment")));

        // Scroll down and confirm both ↑ and ↓ indicators appear.
        assert!(mgr.scroll_by(5, 80, 30));
        assert!(mgr.take_dirty());
        let mid = mgr.render_panel(80, 30).unwrap();
        assert!(mid.rows.iter().any(|r| r.contains("↑ 5 more")));
        assert!(mid.rows.iter().any(|r| r.contains("↓ ") && r.contains("more")));

        // Scroll to bottom: ↑ appears, ↓ disappears.
        assert!(mgr.scroll_to_bottom(80, 30));
        let end = mgr.render_panel(80, 30).unwrap();
        assert!(end.rows.iter().any(|r| r.contains("↑ ")));
        assert!(!end.rows.iter().any(|r| r.contains("↓ ")));

        // Close and reopen preserves last document.
        assert!(mgr.close());
        assert!(!mgr.is_open());
        assert!(mgr.render_panel(80, 30).is_none());
        assert!(mgr.reopen());
        assert!(mgr.is_open());
        assert_eq!(mgr.title().as_deref(), Some("Plan: Live Doc Panel"));
    }

    #[test]
    fn focus_navigation_inline_composer_and_live_diff() {
        let mgr = plain_mgr();
        mgr.open(
            "Plan: Omi".into(),
            "## Questions for you\n- Do you already have a pendant?\n- iPhone or Mac first?".into(),
            None,
        );

        assert!(!mgr.is_focused());
        assert!(mgr.enter_focus(None));
        assert!(mgr.is_focused());
        assert!(mgr.move_selection(1));

        let nav = mgr.render_panel(80, 30).unwrap();
        assert!(nav.rows.iter().any(|r| r.contains("type to comment")));

        // Start typing an inline comment.
        for ch in "yes I have one".chars() {
            assert!(mgr.push_comment_char(ch));
        }
        assert!(mgr.is_composing());
        let composing = mgr.render_panel(80, 30).unwrap();
        assert!(composing.rows.iter().any(|r| r.contains("yes I have one") && r.contains("↵ send")));
        assert!(composing.rows.iter().any(|r| r.contains("esc to cancel")));

        // Backspace and cancel back to navigation, then unfocus.
        assert!(mgr.backspace_comment());
        assert!(mgr.cancel_or_unfocus());
        assert!(mgr.is_focused());
        assert!(!mgr.is_composing());
        assert!(mgr.cancel_or_unfocus());
        assert!(!mgr.is_focused());

        // Apply an update and verify word-level diff + deleted block markers.
        mgr.update(
            None,
            "## Question for you\n- iPhone or Mac first?".into(),
            None,
        );
        let diffed = mgr.render_panel(80, 30).unwrap();
        assert!(diffed.rows.iter().any(|r| r.contains("[-Questions-]") && r.contains("{+Question+}")));
        assert!(diffed.rows.iter().any(|r| r.contains("- - Do you already have a pendant?") || r.contains("-- Do you already have a pendant?")));
    }

    #[test]
    fn long_comment_draft_wraps_and_keeps_cursor_and_send_hint_visible() {
        let mgr = plain_mgr();
        mgr.open("Plan".into(), format!("{}\n\n- last", "long paragraph ".repeat(40)), None);
        assert!(mgr.enter_focus(None));
        // The block alone is taller than the panel, so every keystroke has to
        // keep the composer's end in view, whatever the draft length.
        let mut typed = String::new();
        for ch in "yes I have a pendant already and it is charged and paired with my phone now".chars() {
            typed.push(ch);
            assert!(mgr.push_comment_char(ch));
            let panel = mgr.render_panel(60, 26).unwrap();
            assert!(panel.rows.iter().any(|r| r.contains("↵ send")), "hint lost at {typed:?}");
            assert!(panel.rows.iter().any(|r| r.contains('_')), "cursor lost at {typed:?}");
            assert_eq!(panel.rows.len(), 13, "height changed at {typed:?}");
            for row in &panel.rows {
                assert_eq!(crate::width::visible_width(row), 60, "{row:?}");
            }
        }
        let panel = mgr.render_panel(60, 26).unwrap();
        let shown = panel.rows.join(" ");
        assert!(shown.contains("yes I have a pendant") && shown.contains("phone now_"));
    }

    #[test]
    fn view_size_tracks_last_render_so_bottom_reaches_the_end() {
        let mgr = plain_mgr();
        let body = (1..=20)
            .map(|i| format!("- Item {i} with enough words that it wraps on a narrow terminal but not a wide one"))
            .collect::<Vec<_>>()
            .join("\n");
        mgr.open("Plan".into(), body, None);
        mgr.render_panel(60, 26).unwrap();
        assert_eq!(mgr.view_size(), (60, 26));
        let (w, h) = mgr.view_size();
        assert!(mgr.scroll_to_bottom(w, h));
        let end = mgr.render_panel(60, 26).unwrap();
        assert!(!end.rows.iter().any(|r| r.contains("more") && r.contains("↓ ")));
    }

    #[test]
    fn selection_scroll_keeps_requested_end_of_tall_blocks() {
        // Fits: only move as far as needed.
        assert_eq!(scroll_to_selection(0, 2, 4, 6, false), 0);
        assert_eq!(scroll_to_selection(9, 2, 4, 6, false), 2);
        assert_eq!(scroll_to_selection(0, 8, 9, 6, false), 4);
        // Taller than the view: stable at the start or at the end.
        assert_eq!(scroll_to_selection(0, 3, 14, 6, false), 3);
        assert_eq!(scroll_to_selection(3, 3, 14, 6, true), 9);
        assert_eq!(scroll_to_selection(9, 3, 14, 6, true), 9);
    }

    #[test]
    fn borders_align_exact_width_across_sizes() {
        let mgr = plain_mgr();
        mgr.open(
            "Plan: Omi pendant as an optional OpenWispr accessory".into(),
            "**Main finding:** the pendant never holds transcripts.\n\n## What people get\n- Settings → Accessories → Connect Omi\n- Record a meeting live".into(),
            None,
        );
        for width in [36usize, 60, 80, 110] {
            let panel = mgr.render_panel(width, 32).unwrap();
            for row in &panel.rows {
                assert_eq!(
                    crate::width::visible_width(row),
                    width,
                    "row width mismatch at width={width}: {row:?}"
                );
            }
            assert!(panel.close_cols.start < panel.close_cols.end);
            assert!(panel.close_cols.end <= width);
        }
    }

    #[test]
    fn companion_json_parser_handles_fenced_and_plain_json() {
        let parsed = parse_companion_reply(
            "```json\n{\"reply\": \"Updated plan to Mac first.\", \"updated_markdown\": \"# Plan\\nMac first.\"}\n```",
        );
        let parsed = parsed.unwrap();
        assert_eq!(parsed.reply, "Updated plan to Mac first.");
        assert_eq!(parsed.updated_markdown.as_deref(), Some("# Plan\nMac first."));
    }

    #[test]
    fn tool_open_update_append_read_close_and_file_load() {
        let mgr = plain_mgr();
        let tmp = std::env::temp_dir().join(format!(
            "typo-doc-panel-test-{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&tmp);
        let file = tmp.join("spec.md");
        std::fs::write(&file, "# Spec\n\nHello from disk.").unwrap();

        let res = mgr
            .execute_tool(&tmp, &object! { action: "open", path: "spec.md" })
            .unwrap();
        assert!(res.contains("Spec"));
        assert!(mgr.is_open());

        let res = mgr
            .execute_tool(&tmp, &object! { action: "read" })
            .unwrap();
        assert!(res.contains("Hello from disk."));

        let res = mgr
            .execute_tool(&tmp, &object! { action: "append", content: "\n- Second line" })
            .unwrap();
        assert!(res.contains("Appended"));

        let res = mgr
            .execute_tool(
                &tmp,
                &object! { action: "update", title: "Updated Plan", content: "Fresh body" },
            )
            .unwrap();
        assert!(res.contains("Updated Plan"));
        assert_eq!(mgr.title().as_deref(), Some("Updated Plan"));

        let res = mgr
            .execute_tool(&tmp, &object! { action: "close" })
            .unwrap();
        assert!(res.contains("Closed"));
        assert!(!mgr.is_open());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn a_comment_sends_nothing_once_the_spending_limit_is_reached() {
        let subagents = crate::subagent::SubagentManager::new(
            Default::default(),
            std::env::temp_dir(),
            "sess-doc".into(),
            None,
        )
        .unwrap();
        let conn = crate::connection::Connection::for_upstream_test(
            json::object! {provider: "local", id: "m", api: "openai-completions",
                baseUrl: "http://127.0.0.1:9/v1", cost: {input: 1, output: 1}},
            "off",
            None,
        );
        let ctx = crate::aside::AsideRuntimeContext {
            cwd: std::env::temp_dir(),
            providers: Default::default(),
            fallback_connection: Some(conn),
            todos: Default::default(),
            goal: Default::default(),
            subagents,
            live_session: None,
            idle_transcript_tail: String::new(),
            idle_token_summary: String::new(),
            main_model_label: String::new(),
            session_id: "s".into(),
            spend: Some(crate::aside::SpendGate { saved: 1.0, baseline: 0.0, ceiling: 1.0 }),
            cancel: Default::default(),
        };
        let aside = crate::aside::AsideManager::new(Default::default());
        let error = run_companion_comment(Some(&aside), Some(&ctx), "t", "# t", "# t", &[], "why")
            .err()
            .expect("refused")
            .to_string();
        assert!(error.contains("spending limit"), "{error}");
    }

    /// A comment sent from the first block, without the model: the ids its reply needs.
    fn pending_comment(mgr: &DocPanelManager) -> (u64, u64, u64) {
        let mut st = mgr.state.lock().unwrap();
        st.next_id += 1;
        let comment = CommentEntry { id: st.next_id, user_text: "q".into(), status: CommentStatus::Replying };
        st.blocks[0].comments.push(comment);
        (st.blocks[0].id, st.next_id, st.revision)
    }

    fn rewrite(markdown: &str) -> Result<CompanionDocReply, Error> {
        Ok(CompanionDocReply { reply: "done".into(), updated_markdown: Some(markdown.into()) })
    }

    fn shown(mgr: &DocPanelManager) -> String {
        mgr.render_panel(120, 60).unwrap().rows.join("\n")
    }

    #[test]
    fn a_reply_does_not_touch_a_document_opened_meanwhile() {
        let mgr = plain_mgr();
        mgr.open("A".into(), "alpha".into(), None);
        let (block, comment, revision) = pending_comment(&mgr);
        mgr.open("B".into(), "bravo".into(), None);
        mgr.finish_comment_reply(block, comment, revision, rewrite("alpha answered"));
        assert_eq!(mgr.active_snapshot().unwrap().content, "bravo");
        assert!(!shown(&mgr).contains("alpha"));
    }

    #[test]
    fn a_late_reply_keeps_newer_content_and_says_so() {
        let mgr = plain_mgr();
        mgr.open("A".into(), "step 1 pending".into(), None);
        let (block, comment, revision) = pending_comment(&mgr);
        mgr.update(None, "step 1 done\n\nnew finding".into(), None);
        mgr.finish_comment_reply(block, comment, revision, rewrite("step 1 pending, noted"));
        assert_eq!(mgr.active_snapshot().unwrap().content, "step 1 done\n\nnew finding");
        assert!(shown(&mgr).contains("Edit not applied"));
    }

    #[test]
    fn an_applied_edit_of_a_file_says_it_is_not_saved() {
        let mgr = plain_mgr();
        mgr.open("A".into(), "old".into(), Some("/nowhere/plan.md".into()));
        let (block, comment, revision) = pending_comment(&mgr);
        mgr.close();
        mgr.finish_comment_reply(block, comment, revision, rewrite("new"));
        assert!(mgr.reopen());
        assert_eq!(mgr.active_snapshot().unwrap().content, "new");
        assert!(shown(&mgr).contains("file is not saved"));
    }

    #[test]
    fn control_characters_never_reach_the_rows() {
        let mgr = plain_mgr();
        mgr.open("# T\x1b]0;OWNED\x07".into(), "a".into(), None);
        let (block, comment, revision) = pending_comment(&mgr);
        mgr.finish_comment_reply(
            block,
            comment,
            revision,
            Ok(CompanionDocReply { reply: "r\x1b[2J\u{9b}2J".into(), updated_markdown: None }),
        );
        mgr.update(None, "a changed\x1b[2J\n\nnew\x1b]52;c;eA==\x07\tpara\x08".into(), None);
        let first = shown(&mgr);
        mgr.update(None, "other".into(), None);
        for rows in [first, shown(&mgr), mgr.title().unwrap()] {
            assert!(!rows.replace('\n', "").chars().any(char::is_control), "{rows:?}");
        }
    }

    #[test]
    fn a_large_rewrite_is_quick() {
        let mgr = plain_mgr();
        let body = |tag: &str| (0..9000).map(|i| format!("- {tag}{i} a b c")).collect::<Vec<_>>().join("\n");
        mgr.open("P".into(), body("x"), None);
        let started = Instant::now();
        mgr.update(None, body("y"), None);
        // Comparing every block with every other takes minutes in a test build.
        assert!(started.elapsed().as_secs() < 8, "{:?}", started.elapsed());
    }

    #[test]
    fn deletions_are_shown_once() {
        let mgr = plain_mgr();
        mgr.open("P".into(), "status 0".into(), None);
        for i in 1..20 {
            mgr.update(None, format!("update{i}"), None);
        }
        assert_eq!(mgr.state.lock().unwrap().blocks.len(), 2);
    }

    #[test]
    fn append_after_close_keeps_the_document() {
        let mgr = plain_mgr();
        mgr.open("Report".into(), "findings one".into(), None);
        mgr.close();
        mgr.append(None, "findings two");
        let doc = mgr.active_snapshot().unwrap();
        assert_eq!((doc.title.as_str(), doc.content.as_str()), ("Report", "findings one\nfindings two"));
    }

    #[test]
    fn a_comment_being_typed_survives_the_agent() {
        let mgr = plain_mgr();
        mgr.open("P".into(), "- one\n- two".into(), None);
        mgr.enter_focus(Some(1));
        mgr.push_comment_text("why");
        let cwd = std::env::temp_dir();
        for args in [object! { content: "x" }, object! { action: "close" }] {
            assert!(mgr.execute_tool(&cwd, &args).is_err());
        }
        assert!(mgr.is_composing());
        mgr.update(None, "- zero\n- one\n- two".into(), None);
        let st = mgr.state.lock().unwrap();
        assert_eq!(st.blocks[st.selected_block].raw, "- two");
    }

    #[test]
    fn pasting_and_word_delete_edit_the_draft() {
        let mgr = plain_mgr();
        mgr.open("P".into(), "one".into(), None);
        mgr.enter_focus(None);
        assert!(mgr.push_comment_text("two\nwords here"));
        assert!(mgr.erase_comment_word());
        assert_eq!(mgr.state.lock().unwrap().focus, DocFocus::Composing { draft: "two words ".into() });
    }

    #[test]
    fn a_cut_off_reply_is_an_error_not_a_brace() {
        for raw in ["{\n  \"reply\": \"Done\",\n  \"updated_markdown\": \"# P", "```json\n{\"reply\": \"x"] {
            let error = parse_companion_reply(raw).err().expect(raw).to_string();
            assert!(error.contains("cut off"), "{error}");
        }
        let conn = crate::connection::Connection::for_upstream_test(
            json::object! {provider: "local", id: "m", api: "openai-completions",
                baseUrl: "http://127.0.0.1:9/v1", maxTokens: 16000},
            "off",
            None,
        );
        assert_eq!(reply_limit(&conn, "short"), 2048);
        assert_eq!(reply_limit(&conn, &"x".repeat(30_000)), 11_024);
        assert_eq!(reply_limit(&conn, &"x".repeat(500_000)), 16_000);
    }

    #[test]
    fn no_model_says_how_to_get_one() {
        let error = run_companion_comment(None, None, "t", "b", "b", &[], "why").err().unwrap();
        assert!(error.to_string().contains("/login"), "{error}");
    }

    #[test]
    fn regular_mode_offers_no_mouse() {
        let mgr = plain_mgr();
        mgr.open("P".into(), "a".into(), None);
        mgr.set_mouse(false);
        let panel = mgr.render_panel(80, 30).unwrap();
        let rows = panel.rows.join("\n");
        assert!(!rows.contains('×') && !rows.contains("wheel") && panel.close_cols.is_empty(), "{rows}");
    }

    #[test]
    fn open_file_takes_quotes_and_tilde() {
        let dir = std::env::temp_dir().join(format!("typo-doc-quoted-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("my notes.md"), "x").unwrap();
        let mgr = plain_mgr();
        let quoted = mgr.open_file(&dir, "\"my notes.md\"", None);
        let home = mgr.open_file(&dir, "~/typo-no-such-file.md", None);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(quoted.is_ok(), "{quoted:?}");
        let error = home.unwrap_err().to_string();
        assert!(!error.contains('~'), "{error}");
    }
}
