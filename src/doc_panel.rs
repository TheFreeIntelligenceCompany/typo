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
//! - A comment's edit stays in the panel until `/doc save` writes the file. Whatever takes
//!   its place, the document is set aside with its comments and `/doc <name>` shows it again.
//! - Close the panel by clicking the top-right `×`, pressing `Alt+X`, or
//!   running `/doc close`.

use crate::Error;
use json::{JsonValue as Value, object};
use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

const MAX_FILE_BYTES: usize = 512 * 1024;
const MIN_PANEL_WIDTH: usize = 28;
/// Below this the box would push the message box and footer off the screen.
const MIN_PANEL_HEIGHT: usize = 16;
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

/// The file the current document was read from, and its text at that moment.
#[derive(Clone)]
struct Loaded {
    path: PathBuf,
    name: String,
    disk: String,
}

/// A document with its comments, while something else is shown in its place.
#[derive(Clone)]
struct Doc {
    shared: SharedDocument,
    blocks: Vec<DocBlock>,
    /// `None` for text that did not come from a file.
    loaded: Option<Loaded>,
    edited: bool,
    base: Option<String>,
}

impl Doc {
    /// Its file, or its title: what `/doc` finds it by.
    fn name(&self) -> String {
        doc_name(&self.shared, self.loaded.as_ref())
    }

    fn unsaved(&self) -> bool {
        unsaved_edit(self.edited, &self.shared, self.loaded.as_ref())
    }

    fn is_file(&self, path: &Path) -> bool {
        self.loaded.as_ref().is_some_and(|l| l.path == path)
    }
}

struct DocPanelState {
    loaded: Option<Loaded>,
    /// The model's text that the person's edits were made to.
    base: Option<String>,
    /// The current document holds an edit made by a comment.
    edited: bool,
    /// Every document with comments that something else took the place of, oldest first.
    /// Several can belong to one file: none ever replaces another.
    kept: Vec<Doc>,
    /// What is out of sight, and how to see it again. See [`refresh_notice`].
    notice: Option<String>,
    mouse: bool,
    active: Option<SharedDocument>,
    last: Option<SharedDocument>,
    blocks: Vec<DocBlock>,
    next_id: u64,
    scroll: usize,
    focus: DocFocus,
    selected_block: usize,
    ensure_selected_visible: bool,
    close_hovered: bool,
    /// Terminal size (columns, rows) of the last rendered frame, so scroll
    /// commands issued without one still use the real wrapping.
    view_size: (usize, usize),
    markdown: Option<crate::interactive::markdown::Markdown>,
    started_at: Instant,
}

impl Default for DocPanelState {
    fn default() -> Self {
        Self {
            loaded: None,
            base: None,
            edited: false,
            kept: Vec::new(),
            notice: None,
            mouse: true,
            active: None,
            last: None,
            blocks: Vec::new(),
            next_id: 1,
            scroll: 0,
            focus: DocFocus::Unfocused,
            selected_block: 0,
            ensure_selected_visible: false,
            close_hovered: false,
            view_size: (100, 36),
            markdown: None,
            started_at: Instant::now(),
        }
    }
}

pub struct DocPanelManager {
    state: Mutex<DocPanelState>,
    /// Held while a comment is answered: the next one is asked about the text this one leaves.
    answering: Mutex<()>,
    dirty: AtomicBool,
}

impl DocPanelManager {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(DocPanelState::default()),
            answering: Mutex::new(()),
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
        // Too narrow to show the box, keys belong to the prompt; a draft waits for room.
        st.active.is_some()
            && st.focus != DocFocus::Unfocused
            && st.view_size.0 >= MIN_PANEL_WIDTH
            && st.view_size.1 >= MIN_PANEL_HEIGHT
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
        if st.active.is_some() {
            self.mark_dirty();
        }
    }

    pub fn open(&self, title: String, content: String, path: Option<PathBuf>) {
        let mut guard = self.state.lock().unwrap();
        let st = &mut *guard;
        let unsent = set_aside(st);
        let blocks = parse_blocks(&content, &mut st.next_id);
        let shared = SharedDocument { title: title.trim().to_owned(), content, path };
        show(st, Doc { shared, blocks, loaded: None, edited: false, base: None });
        refresh_notice(st, unsent);
        drop(guard);
        self.mark_dirty();
    }

    pub fn update(&self, title: Option<String>, content: String, path: Option<PathBuf>) {
        let mut guard = self.state.lock().unwrap();
        let st = &mut *guard;
        // Text for another file is another document: nothing of the opened file's text, title
        // or comments goes with it.
        if let Some(loaded) = &st.loaded
            && path.as_ref().or_else(|| st.active.as_ref()?.path.as_ref()) != Some(&loaded.path)
        {
            drop(guard);
            let title = title.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| {
                let name = path.as_deref().and_then(Path::file_name).and_then(|n| n.to_str());
                name.unwrap_or("Document").to_owned()
            });
            return self.open(title, content, path);
        }
        let next_title = title
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
            .or_else(|| st.last.as_ref().map(|d| d.title.clone()))
            .unwrap_or_else(|| "Document".to_owned());
        let next_path = path.or_else(|| st.active.as_ref().and_then(|d| d.path.clone()));
        let (mut content, mut said) = (content, None);
        if let Some(mut old) = current(st).filter(Doc::unsaved)
            && old.shared.content != content
            // The new text can be the edit and more: then nothing of it is lost.
            && !old.loaded.as_ref().is_some_and(|l| has_edit(&content, &l.disk, &old.shared.content))
        {
            if let Some(base) = &old.base
                && next_path == old.shared.path
                && let Some(both) = merged(base, &old.shared.content, &content)
            {
                st.base = Some(std::mem::replace(&mut content, both));
                said = Some("Your edit was put into the new text.".to_owned());
            } else {
                // A comment still being answered is about the new text.
                for block in &mut old.blocks {
                    block.comments.retain(|c| c.status != CommentStatus::Replying);
                }
                st.kept.push(old);
                st.edited = false;
            }
        }
        rewrite(st, &content);
        let doc = SharedDocument { title: next_title, content, path: next_path };
        st.active = Some(doc.clone());
        st.last = Some(doc);
        refresh_notice(st, said);
        drop(guard);
        self.mark_dirty();
    }

    pub fn append(&self, title: Option<String>, chunk: &str) {
        let title = title.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
        let mut guard = self.state.lock().unwrap();
        let st = &mut *guard;
        let Some(mut doc) = st.active.clone() else {
            drop(guard);
            return self.open(title.unwrap_or_else(|| "Document".to_owned()), chunk.to_owned(), None);
        };
        if let Some(t) = title {
            doc.title = t;
        }
        if !doc.content.is_empty() && !doc.content.ends_with('\n') && !chunk.starts_with('\n') {
            doc.content.push('\n');
        }
        doc.content.push_str(chunk);
        rewrite(st, &doc.content);
        st.active = Some(doc.clone());
        st.last = Some(doc);
        drop(guard);
        self.mark_dirty();
    }

    pub fn open_file(
        &self,
        cwd: &Path,
        raw_path: &str,
        title: Option<String>,
    ) -> Result<SharedDocument, Error> {
        if raw_path.trim().is_empty() {
            return Err("Document path cannot be empty".into());
        }
        // The same file the permission rules looked at: `a/../b`, `~/` and spaces mean one thing.
        let resolved = crate::tools::resolve_path(cwd, raw_path)?;
        let meta = match std::fs::metadata(&resolved) {
            Ok(meta) => meta,
            // Text that came from no file is found by its title.
            Err(e) => {
                return self.show_titled(raw_path).ok_or_else(|| {
                    format!("Cannot open document `{}`: {e}", resolved.display()).into()
                });
            }
        };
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
                    .unwrap_or(raw_path)
                    .to_owned()
            });
        self.load(display_title, content, resolved, cwd);
        Ok(self.active_snapshot().unwrap())
    }

    /// Show a file's text with the comments made on it, or the unsaved edit of it while the
    /// file is unchanged. Several edits of one file take turns.
    fn load(&self, title: String, content: String, path: PathBuf, cwd: &Path) {
        let mut guard = self.state.lock().unwrap();
        let st = &mut *guard;
        // The model's new text of this file, which nobody saved yet, when the file changed on disk.
        let theirs = current(st).filter(|doc| !doc.edited && doc.is_file(&path))
            .and_then(|doc| merged(&doc.loaded?.disk, &doc.shared.content, &content))
            .filter(|both| st.loaded.as_ref().is_some_and(|l| l.disk != content) && file_text(both, &content) != content);
        let mut said = set_aside(st);
        let found = st
            .kept
            .iter()
            .position(|k| k.is_file(&path) && k.unsaved())
            .or_else(|| st.kept.iter().rposition(|k| k.is_file(&path)))
            .map(|at| st.kept.remove(at));
        let loaded = Loaded { name: name_in(&path, cwd), path: path.clone(), disk: content.clone() };
        let doc = match found {
            Some(kept) if kept.unsaved() && kept.loaded.as_ref().is_some_and(|l| l.disk == content) => {
                Doc { loaded: Some(loaded), ..kept }
            }
            Some(mut kept) if kept.unsaved()
                && let Some(both) = kept.loaded.as_ref().and_then(|l| merged(&l.disk, &kept.shared.content, &content))
                && file_text(&both, &content) != content =>
            {
                said = Some(format!("{} changed on disk. Your edit was put into the new version.", loaded.name));
                kept.blocks = diff_blocks(kept.blocks, &both, &mut st.next_id);
                kept.shared.content = both;
                Doc { loaded: Some(loaded), base: Some(content), ..kept }
            }
            other if let Some(both) = theirs.filter(|_| !other.as_ref().is_some_and(Doc::unsaved)) => {
                said = Some(format!("{} changed on disk. The new text here was put into the new version.", loaded.name));
                let blocks = diff_blocks(other.map(|k| k.blocks).unwrap_or_default(), &both, &mut st.next_id);
                let shared = SharedDocument { title: title.trim().to_owned(), content: both, path: Some(path) };
                Doc { shared, blocks, loaded: Some(loaded), edited: false, base: None }
            }
            other => {
                if let Some((kept, before)) = other.as_ref().filter(|k| k.unsaved()).and_then(|k| Some((k, k.loaded.as_ref()?)))
                    && !has_edit(&content, &before.disk, &kept.shared.content)
                {
                    said = Some(format!("{} changed on disk. Your edit is crossed out; comment to redo it.", loaded.name));
                }
                let blocks = diff_blocks(other.map(|k| k.blocks).unwrap_or_default(), &content, &mut st.next_id);
                Doc {
                    shared: SharedDocument { title: title.trim().to_owned(), content, path: Some(path) },
                    blocks,
                    loaded: Some(loaded),
                    edited: false,
                    base: None,
                }
            }
        };
        show(st, doc);
        refresh_notice(st, said);
        drop(guard);
        self.mark_dirty();
    }

    /// Show text that did not come from a file again, with its comments, by its title.
    fn show_titled(&self, title: &str) -> Option<SharedDocument> {
        let title = one_line(title);
        let mut guard = self.state.lock().unwrap();
        let st = &mut *guard;
        let titled = |k: &Doc| k.loaded.is_none() && k.name() == title;
        let is_current = current(st).is_some_and(|c| titled(&c));
        let at = st.kept.iter().position(|k| titled(k) && k.unsaved());
        let at = if at.is_none() && !is_current { st.kept.iter().rposition(titled) } else { at };
        let mut unsent = None;
        match at.map(|at| st.kept.remove(at)) {
            Some(doc) => {
                unsent = set_aside(st);
                show(st, doc);
            }
            None if is_current => st.active = st.last.clone(),
            None => return None,
        }
        refresh_notice(st, unsent);
        let shown = st.active.clone();
        drop(guard);
        self.mark_dirty();
        shown
    }

    /// Another conversation starts: the document closes, and what is not saved stays within
    /// reach of `/doc`, named as seen from its folder.
    pub(crate) fn for_next_session(&self, cwd: &Path) {
        let mut guard = self.state.lock().unwrap();
        let st = &mut *guard;
        let unsent = set_aside(st);
        for loaded in st.kept.iter_mut().filter_map(|k| k.loaded.as_mut()) {
            loaded.name = name_in(&loaded.path, cwd);
        }
        refresh_notice(st, unsent);
        drop(guard);
        self.mark_dirty();
    }

    /// What leaving now would take from the person, or None when everything is saved.
    pub(crate) fn leaving_loses(&self) -> Option<String> {
        let st = self.state.lock().unwrap();
        let edits = unsaved_names(&st, true);
        let mut waiting: Vec<String> = Vec::new();
        for doc in st.kept.iter().cloned().chain(current(&st)) {
            let name = doc.name();
            if doc.blocks.iter().flat_map(|b| &b.comments).any(|c| c.status == CommentStatus::Replying)
                && !edits.contains(&name)
                && !waiting.contains(&name)
            {
                waiting.push(name);
            }
        }
        let mut parts = Vec::new();
        if !edits.is_empty() {
            let edit = if edits.len() == 1 { "edit" } else { "edits" };
            parts.push(format!("your unsaved {edit} of {}", edits.join(", ")));
        }
        if !waiting.is_empty() {
            parts.push(format!("the answer to your comment on {}", waiting.join(", ")));
        }
        (!parts.is_empty()).then(|| parts.join(" and "))
    }

    /// The documents and their comments, for the process that takes over at a hot restart.
    pub(crate) fn to_handoff(&self) -> Option<Value> {
        let st = self.state.lock().unwrap();
        let mut docs = json::array![];
        let now = current(&st);
        let has_current = now.is_some();
        for doc in st.kept.iter().cloned().chain(now) {
            let mut blocks = json::array![];
            for block in &doc.blocks {
                let mut comments = json::array![];
                for c in &block.comments {
                    let (key, text) = match &c.status {
                        CommentStatus::Replied(reply) => ("reply", reply.as_str()),
                        CommentStatus::Error(error) => ("error", error.as_str()),
                        CommentStatus::Replying => ("error", "Typo restarted before this was answered. Type it again."),
                    };
                    let mut entry = object! { text: c.user_text.as_str() };
                    entry[key] = text.into();
                    let _ = comments.push(entry);
                }
                let _ = blocks.push(object! {
                    raw: block.raw.as_str(),
                    before: block.prev_raw.as_deref(),
                    diff: format!("{:?}", block.diff),
                    blank: block.blank_before,
                    comments: comments,
                });
            }
            let _ = docs.push(object! {
                title: doc.shared.title.as_str(),
                content: doc.shared.content.as_str(),
                path: doc.shared.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
                file: doc.loaded.as_ref().map(|l| l.path.to_string_lossy().into_owned()),
                name: doc.loaded.as_ref().map(|l| l.name.clone()),
                disk: doc.loaded.as_ref().map(|l| l.disk.clone()),
                edited: doc.edited,
                base: doc.base.as_deref(),
                blocks: blocks,
            });
        }
        (!docs.is_empty()).then(|| object! { open: st.active.is_some(), current: has_current, docs: docs })
    }

    pub(crate) fn restore_handoff(&self, saved: &Value) {
        let mut guard = self.state.lock().unwrap();
        let st = &mut *guard;
        let mut new_id = || {
            st.next_id += 1;
            st.next_id - 1
        };
        for doc in saved["docs"].members() {
            let text = |key: &str| doc[key].as_str().map(str::to_owned);
            let blocks = doc["blocks"].members().map(|b| DocBlock {
                id: new_id(),
                raw: b["raw"].as_str().unwrap_or_default().to_owned(),
                prev_raw: b["before"].as_str().map(str::to_owned),
                diff: match b["diff"].as_str() {
                    Some("Modified") => BlockDiffKind::Modified,
                    Some("Added") => BlockDiffKind::Added,
                    Some("Deleted") => BlockDiffKind::Deleted,
                    _ => BlockDiffKind::Unchanged,
                },
                blank_before: b["blank"] == true,
                comments: b["comments"].members().map(|c| CommentEntry {
                    id: new_id(),
                    user_text: c["text"].as_str().unwrap_or_default().to_owned(),
                    status: match c["reply"].as_str() {
                        Some(reply) => CommentStatus::Replied(reply.to_owned()),
                        None => CommentStatus::Error(c["error"].as_str().unwrap_or_default().to_owned()),
                    },
                }).collect(),
            }).collect();
            st.kept.push(Doc {
                shared: SharedDocument {
                    title: text("title").unwrap_or_default(),
                    content: text("content").unwrap_or_default(),
                    path: text("path").map(PathBuf::from),
                },
                blocks,
                loaded: text("file").map(|path| Loaded {
                    path: path.into(),
                    name: text("name").unwrap_or_default(),
                    disk: text("disk").unwrap_or_default(),
                }),
                edited: doc["edited"] == true,
                base: text("base"),
            });
        }
        if saved["current"] == true && let Some(doc) = st.kept.pop() {
            show(st, doc);
            if saved["open"] != true {
                st.active = None;
            }
        }
        refresh_notice(st, None);
        drop(guard);
        self.mark_dirty();
    }

    /// Write the open document to the file it was read from. Only the person's `/doc save` calls this.
    pub fn save(&self) -> Result<String, Error> {
        let mut st = self.state.lock().unwrap();
        let Some(mut doc) = st.active.clone() else {
            return Err("No document is open. Use /doc <path>.".into());
        };
        let Some(loaded) = st.loaded.clone().filter(|l| doc.path.as_ref() == Some(&l.path)) else {
            return Err("Not saved: this document was not opened from a file. Ask Typo in the chat to write it to one.".into());
        };
        let name = &loaded.name;
        if hides_edit(&st) {
            return Err(format!(
                "Not saved: this text does not have your edit of {name}. /doc {name} shows your edit, and /doc save then writes it."
            )
            .into());
        }
        let now = crate::resources::read_regular(&loaded.path)
            .map_err(|e| format!("Not saved: {name} cannot be read ({e})."))?;
        if now != loaded.disk.as_bytes() {
            let both = std::str::from_utf8(&now).ok().and_then(|now| merged(&loaded.disk, &doc.content, now));
            let next = if both.is_some() { "puts your edit into the new version" } else { "shows the new version without your edit; comment again" };
            return Err(format!("Not saved: {name} changed on disk since it was opened. /doc {name} {next}, then /doc save.").into());
        }
        let text = file_text(&doc.content, &loaded.disk);
        if text == loaded.disk {
            return Ok(format!("Nothing to save: {name} already matches."));
        }
        let permissions = std::fs::metadata(&loaded.path)?.permissions();
        if permissions.readonly() {
            return Err(format!("Not saved: {name} is read-only.").into());
        }
        crate::fsutil::write_private(&loaded.path, text.as_bytes())
            .map_err(|e| format!("Not saved: could not write {name} ({e})."))?;
        // The safe write makes owner-only files; this one keeps who could read it.
        std::fs::set_permissions(&loaded.path, permissions)?;
        let message = format!("Saved to {name}.");
        doc.content = text.clone();
        st.active = Some(doc.clone());
        st.last = Some(doc);
        st.loaded = Some(Loaded { disk: text, ..loaded });
        st.edited = false;
        refresh_notice(&mut st, None);
        drop(st);
        self.mark_dirty();
        Ok(message)
    }

    /// Without mouse capture (regular mode) there is no wheel or close mark to offer.
    pub(crate) fn set_mouse_captured(&self, captured: bool) {
        self.state.lock().unwrap().mouse = captured;
    }

    pub fn close(&self) -> bool {
        let mut st = self.state.lock().unwrap();
        let unsent = stow_draft(&mut st);
        let was_open = st.active.take().is_some();
        st.focus = DocFocus::Unfocused;
        st.close_hovered = false;
        // Closing again dismisses the line left by the first close.
        let dismissed = !was_open && st.notice.take().is_some();
        if was_open {
            refresh_notice(&mut st, unsent);
        }
        drop(st);
        if was_open || dismissed {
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
        refresh_notice(&mut st, None);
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
        let mut st = self.state.lock().unwrap();
        if st.active.is_none() || st.blocks.is_empty() {
            return false;
        }
        match &mut st.focus {
            // A command, not a comment: give the key back to the message box.
            DocFocus::Navigating if ch == '/' => {
                st.focus = DocFocus::Unfocused;
                drop(st);
                self.mark_dirty();
                return false;
            }
            DocFocus::Navigating => {
                st.focus = DocFocus::Composing {
                    draft: ch.to_string(),
                };
            }
            DocFocus::Composing { draft } => {
                draft.push(ch);
            }
            DocFocus::Unfocused => return false,
        }
        st.ensure_selected_visible = true;
        drop(st);
        self.mark_dirty();
        true
    }

    /// Pasted text joins the comment as one line.
    pub fn paste_comment(&self, text: &str) {
        let text = crate::interactive::strip_ansi_and_controls(&text.replace(['\r', '\n', '\t'], " "), false);
        for ch in text.chars() {
            self.push_comment_char(ch);
        }
    }

    pub fn backspace_comment(&self) -> bool {
        let mut st = self.state.lock().unwrap();
        if let DocFocus::Composing { draft } = &mut st.focus {
            if draft.pop().is_some() {
                st.ensure_selected_visible = true;
                drop(st);
                self.mark_dirty();
                return true;
            }
        }
        false
    }

    /// Commit the current inline comment draft under the selected block and
    /// spawn a background companion model thread to reply & update the doc.
    pub(crate) fn submit_comment_async(
        self: &Arc<Self>,
        aside_cfg: crate::aside::AsideConfig,
        aside_ctx: Option<crate::aside::AsideRuntimeContext>,
    ) -> bool {
        let comment_id = {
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
            let id = add_comment(&mut st, draft, CommentStatus::Replying);
            st.focus = DocFocus::Navigating;
            st.ensure_selected_visible = true;
            id
        };
        self.mark_dirty();

        let mgr = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name("typo-doc-comment".into())
            .spawn(move || {
                let _one_at_a_time = mgr.answering.lock().unwrap_or_else(|e| e.into_inner());
                // Asked again when the text changed meanwhile, for example by the main agent.
                for _ in 0..3 {
                    let Some(ask) = mgr.comment_request(comment_id) else { return };
                    let withheld = ask.file.as_deref().and_then(|file| match &aside_ctx {
                        Some(ctx) => ctx.permissions.withheld("share_document", file),
                        None => Some("Your rules are not loaded yet, so this was not sent. Try again.".into()),
                    });
                    let result = match withheld {
                        Some(why) => Err(why.into()),
                        None => run_companion_comment(
                            &aside_cfg,
                            aside_ctx.as_ref(),
                            &ask.title,
                            &ask.markdown,
                            &ask.block,
                            &ask.thread,
                            &ask.comment,
                        ),
                    };
                    if mgr.finish_comment_reply(comment_id, &ask.markdown, result) {
                        return;
                    }
                }
                let error = "The document kept changing, so this edit was not made. Send the comment again.";
                mgr.finish_comment_reply(comment_id, "", Err(error.into()));
            });
        true
    }

    /// What to ask the model about a comment: its document as it is now, shown or set aside.
    fn comment_request(&self, comment_id: u64) -> Option<CommentRequest> {
        let st = self.state.lock().unwrap();
        let doc = current(&st).into_iter().chain(st.kept.iter().cloned()).find(|d| has_comment(&d.blocks, comment_id))?;
        let block = doc.blocks.iter().find(|b| b.comments.iter().any(|c| c.id == comment_id))?;
        Some(CommentRequest {
            markdown: reconstruct_live_markdown(&doc.blocks),
            block: block.raw.clone(),
            thread: block
                .comments
                .iter()
                .filter_map(|c| match &c.status {
                    CommentStatus::Replied(reply) => Some((c.user_text.clone(), reply.clone())),
                    _ => None,
                })
                .collect(),
            comment: block.comments.iter().find(|c| c.id == comment_id)?.user_text.clone(),
            title: doc.shared.title,
            file: doc.loaded.map(|l| l.path),
        })
    }

    /// Put the answer under its comment and its edit into the document. False, with nothing
    /// done, when the edit was made to other text than the document has now.
    fn finish_comment_reply(
        &self,
        comment_id: u64,
        asked: &str,
        result: Result<CompanionDocReply, Error>,
    ) -> bool {
        let (status, updated) = match result {
            Ok(outcome) => (
                CommentStatus::Replied(outcome.reply),
                outcome.updated_markdown.filter(|text| !text.trim().is_empty()),
            ),
            Err(err) => (CommentStatus::Error(err.to_string()), None),
        };
        let mut guard = self.state.lock().unwrap();
        let st = &mut *guard;
        let here = has_comment(&st.blocks, comment_id);
        let kept = st.kept.iter().position(|k| has_comment(&k.blocks, comment_id));
        let blocks = match kept {
            _ if here => &mut st.blocks,
            Some(at) => &mut st.kept[at].blocks,
            None => return true,
        };
        if updated.is_some() && reconstruct_live_markdown(blocks) != asked {
            return false;
        }
        for comment in blocks.iter_mut().flat_map(|b| &mut b.comments).filter(|c| c.id == comment_id) {
            comment.status = status.clone();
        }
        if let Some(text) = updated {
            if here {
                if !st.edited {
                    st.base = Some(asked.to_owned());
                }
                rewrite(st, &text);
                st.edited |= reconstruct_live_markdown(&st.blocks) != asked;
                if let Some(doc) = &mut st.last {
                    doc.content = text;
                }
                if st.active.is_some() {
                    st.active = st.last.clone();
                }
            } else if let Some(doc) = kept.map(|at| &mut st.kept[at]) {
                if !doc.edited {
                    doc.base = Some(asked.to_owned());
                }
                doc.blocks = diff_blocks(std::mem::take(&mut doc.blocks), &text, &mut st.next_id);
                doc.edited |= reconstruct_live_markdown(&doc.blocks) != asked;
                doc.shared.content = text;
            }
            refresh_notice(st, None);
        }
        drop(guard);
        self.mark_dirty();
        true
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
        let hidden = if st.active.is_none() {
            format!("{} Alt+X hides this.", st.notice.as_ref()?)
        } else if width < MIN_PANEL_WIDTH {
            "Document hidden: widen the terminal. Alt+X closes it.".to_owned()
        } else if term_height < MIN_PANEL_HEIGHT {
            "Document hidden: enlarge the terminal. Alt+X closes it.".to_owned()
        } else {
            String::new()
        };
        if st.active.is_some() {
            // A resize rewraps the text and can push the selection out of view.
            st.ensure_selected_visible |= st.view_size != (width, term_height);
            st.view_size = (width, term_height);
        }
        if !hidden.is_empty() {
            let rows: Vec<String> = wrap_plain_lines(&hidden, width.saturating_sub(2).max(1))
                .into_iter()
                .map(|row| format!(" {}", crate::canvas::muted(&row)))
                .collect();
            let row_blocks = vec![None; rows.len()];
            return Some(RenderedDocPanel { rows, close_cols: 0..0, row_blocks });
        }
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
        let box_w = width.saturating_sub(2);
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
        let x_glyph = if !st.mouse {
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
        let close_cols = if st.mouse {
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

        // Separator (or what is not saved) + mode-aware footer hint inside the box.
        let unsaved = if st.edited && st.loaded.is_none() {
            Some("Your edit is only here · ask Typo to save it to a file".to_owned())
        } else if hides_edit(&st) {
            None
        } else {
            unsaved_name(&st).map(|name| format!("Not saved to {name} · /doc save writes it"))
        };
        let mut status: Vec<String> = st.notice.iter().cloned().chain(unsaved).collect();
        if status.is_empty() {
            status.push(String::new());
        }
        for line in status {
            rows.push(frame_row(&crate::canvas::warning(&format!("  {line}")), " "));
            row_blocks.push(None);
        }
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
        } else if inner_w >= 54 && st.mouse {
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

    /// The file whose text this `share_document` call would give the model: the open document can
    /// be one the person chose with `/doc`.
    pub(crate) fn read_by(&self, args: &Value) -> Option<PathBuf> {
        let action = args["action"].as_str().unwrap_or_default().trim();
        let reads = ["read", "status"].iter().any(|name| action.eq_ignore_ascii_case(name));
        let st = self.state.lock().unwrap();
        st.active.as_ref().filter(|_| reads)?;
        st.loaded.as_ref().map(|loaded| loaded.path.clone())
    }

    /// The open document's name for the model. The title can be a line of the file's text.
    fn told_name(&self, given: Option<&str>) -> String {
        let st = self.state.lock().unwrap();
        match (given.map(str::trim).filter(|t| !t.is_empty()), &st.loaded) {
            (Some(title), _) => title.to_owned(),
            (None, Some(loaded)) => loaded.name.clone(),
            (None, None) => st.active.as_ref().map(|d| d.title.clone()).unwrap_or_default(),
        }
    }

    /// Execute the built-in `share_document` agent tool.
    pub fn execute_tool(&self, cwd: &Path, args: &Value) -> Result<String, Error> {
        let action = args["action"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("open")
            .to_ascii_lowercase();

        match action.as_str() {
            "read" | "status" => {
                let mut st = self.state.lock().unwrap();
                let Some(doc) = &st.active else {
                    return Ok("No shared document is currently open.".to_owned());
                };
                let mut out = format!("Title: {}\n\n{}\n", doc.title, doc.content);
                if let Some(name) = unsaved_name(&st) {
                    out.push_str(&format!(
                        "\nNot saved: {name} on disk does not have this text yet. The user can run /doc save.\n"
                    ));
                }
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
                // Without a file to save to, an edit has arrived once the model has read it.
                if st.loaded.is_none() {
                    st.edited = false;
                    drop(st);
                    self.mark_dirty();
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
                let path_arg = args["path"].as_str().filter(|s| !s.trim().is_empty());
                let content_arg = args["content"].as_str();

                if let Some(content) = content_arg {
                    // Spelled like a file's own path, so new text for the open file is known as such.
                    let path_buf = path_arg.map(|p| crate::tools::resolve_path(cwd, p).unwrap_or_else(|_| cwd.join(p)));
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
                    let mut out = format!(
                        "Shared document \"{}\" in the live scrollable panel ({line_count} lines).",
                        self.told_name(args["title"].as_str())
                    );
                    if let Some(note) = &self.state.lock().unwrap().notice {
                        out.push_str(&format!(" The panel tells the user: {note}"));
                    }
                    Ok(out)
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
                    self.told_name(args["title"].as_str())
                ))
            }
            other => Err(format!(
                "Unknown share_document action `{other}` (expected open, update, append, read, or close)"
            )
            .into()),
        }
    }
}

struct CommentRequest {
    title: String,
    markdown: String,
    block: String,
    thread: Vec<(String, String)>,
    comment: String,
    /// The file the document was read from.
    file: Option<PathBuf>,
}

struct CompanionDocReply {
    reply: String,
    updated_markdown: Option<String>,
}

fn run_companion_comment(
    _aside_cfg: &crate::aside::AsideConfig,
    aside_ctx: Option<&crate::aside::AsideRuntimeContext>,
    title: &str,
    full_markdown: &str,
    block_raw: &str,
    prior_thread: &[(String, String)],
    user_comment: &str,
) -> Result<CompanionDocReply, Error> {
    let ctx = aside_ctx.ok_or("No active model connection available to reply to inline comments.")?;
    // Always use the exact same model/connection as the main thread so plan
    // entitlements, provider auth, and model behavior stay consistent.
    let conn = ctx
        .fallback_connection
        .clone()
        .ok_or("No active model connection available to reply to inline comments.")?;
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

    // The answer can repeat the whole document: leave room for it and for thinking.
    let cap = conn.descriptor["maxTokens"].as_u64().unwrap_or(4096).max(1);
    let limit = (full_markdown.len() as u64 + 8192).min(cap);
    let (raw, cut) = crate::aside::run_one_shot_stopped(&conn, system, &prompt, limit)?;
    companion_reply(&raw, cut)
}

fn companion_reply(raw: &str, cut: bool) -> Result<CompanionDocReply, Error> {
    if cut {
        return Err("The answer was cut off, so the document is unchanged. Ask for a smaller change, or edit it in the main chat.".into());
    }
    parse_companion_reply(raw)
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
        && (parsed.has_key("reply") || parsed.has_key("updated_markdown"))
    {
        let updated_markdown = parsed["updated_markdown"]
            .as_str()
            .map(str::to_owned)
            .filter(|s| !s.trim().is_empty());
        let reply = parsed["reply"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(if updated_markdown.is_some() { "Updated the document." } else { "No change to the document." })
            .to_owned();
        return Ok(CompanionDocReply {
            reply,
            updated_markdown,
        });
    }
    if trimmed.starts_with('{') || trimmed.starts_with("```") || trimmed.contains("\"updated_markdown\"") {
        return Err("The answer could not be read, so the document is unchanged. Send the comment again.".into());
    }
    Ok(CompanionDocReply {
        reply: trimmed.lines().next().unwrap_or("Noted.").trim().to_owned(),
        updated_markdown: None,
    })
}

/// `content` with the line endings, final newline and byte order mark of the file it came from.
fn file_text(content: &str, disk: &str) -> String {
    let lf = content.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let disk_lf = disk.replace("\r\n", "\n");
    let end = &disk_lf[disk_lf.trim_end_matches('\n').len()..];
    let mut text = format!("{}{end}", lf.trim_end_matches('\n'));
    if disk.contains("\r\n") {
        text = text.replace('\n', "\r\n");
    }
    if disk.starts_with('\u{feff}') {
        text.insert(0, '\u{feff}');
    }
    text
}

fn unsaved_name(st: &DocPanelState) -> Option<String> {
    let doc = st.last.as_ref()?;
    let loaded = st.loaded.as_ref()?;
    (file_text(&doc.content, &loaded.disk) != loaded.disk).then(|| loaded.name.clone())
}

fn one_line(text: &str) -> String {
    let text = crate::interactive::strip_ansi_and_controls(&text.replace(['\r', '\n', '\t'], " "), false);
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn doc_name(doc: &SharedDocument, loaded: Option<&Loaded>) -> String {
    match loaded {
        Some(loaded) => loaded.name.clone(),
        None => one_line(&doc.title),
    }
}

fn name_in(path: &Path, cwd: &Path) -> String {
    path.strip_prefix(cwd).unwrap_or(path).display().to_string()
}

/// A person's edit that exists only here. Without a file, that is until the model reads it.
fn unsaved_edit(edited: bool, doc: &SharedDocument, loaded: Option<&Loaded>) -> bool {
    edited && loaded.is_none_or(|l| file_text(&doc.content, &l.disk) != l.disk)
}

/// Whether `text` surely has the edit that made `after` out of `before`: it changes the same
/// lines of `before` in the same way. More may be added next to them and changed elsewhere;
/// anything else counts as not having it, since the edit is then kept.
fn has_edit(text: &str, before: &str, after: &str) -> bool {
    let (text, after) = (file_text(text, before), file_text(after, before));
    let (edit, new) = (changes(before, &after), changes(before, &text));
    !edit.is_empty()
        && edit.iter().all(|(at, lines)| {
            new.iter().any(|(new_at, new_lines)| {
                at == new_at
                    && if lines.is_empty() { new_lines.is_empty() } else { new_lines.starts_with(lines) || new_lines.ends_with(lines) }
            })
        })
}

/// The runs of lines of `old` that are different in `new`, each with what stands there instead.
fn changes<'a>(old: &str, new: &'a str) -> Vec<(std::ops::Range<usize>, Vec<&'a str>)> {
    let (old, new): (Vec<_>, Vec<_>) = (old.lines().collect(), new.lines().collect());
    let mut runs: Vec<(std::ops::Range<usize>, Vec<&str>)> = Vec::new();
    for op in crate::edit::diff::line_operations(&old, &new) {
        if op.tag() == similar::DiffTag::Equal {
            continue;
        }
        let (at, lines) = (op.old_range(), &new[op.new_range()]);
        match runs.last_mut() {
            // Nothing equal lies between them.
            Some((last, there)) if last.end == at.start => {
                last.end = at.end;
                there.extend(lines);
            }
            _ => runs.push((at, lines.to_vec())),
        }
    }
    runs
}

/// `before` with the changes of both texts, or `None` where they meet: a line changed in two
/// ways, or something added at the same place in both.
fn merged(before: &str, ours: &str, theirs: &str) -> Option<String> {
    let lines: Vec<_> = before.lines().collect();
    let (ours, theirs) = (file_text(ours, before), file_text(theirs, before));
    let (ours, theirs) = (Edits::new(lines.len(), before, &ours), Edits::new(lines.len(), before, &theirs));
    let mut text: Vec<&str> = Vec::new();
    for at in 0..=lines.len() {
        match (&ours.added[at], &theirs.added[at]) {
            (one, two) if !one.is_empty() && !two.is_empty() && one != two => return None,
            (one, _) if !one.is_empty() && theirs.closed[at] => return None,
            (_, two) if !two.is_empty() && ours.closed[at] => return None,
            (one, two) => text.extend(if one.is_empty() { two } else { one }),
        }
        let Some(line) = lines.get(at) else { break };
        match (&ours.changed[at], &theirs.changed[at]) {
            (Some(one), Some(two)) if one != two => return None,
            (Some(new), _) | (_, Some(new)) => text.extend(&new.1),
            (None, None) => text.push(*line),
        }
    }
    Some(text.join("\n"))
}

/// What a text does to each line of the one it was made from.
struct Edits<'a> {
    /// The lines changed as one, and what stands there instead, at the first of them.
    changed: Vec<Option<(std::ops::Range<usize>, Vec<&'a str>)>>,
    /// Lines added before each line, and after the last.
    added: Vec<Vec<&'a str>>,
    /// Places in or beside a change that may have added something there itself.
    closed: Vec<bool>,
}

impl<'a> Edits<'a> {
    fn new(count: usize, before: &str, after: &'a str) -> Self {
        let mut edits = Self { changed: vec![None; count], added: vec![Vec::new(); count + 1], closed: vec![false; count + 1] };
        for (range, new) in changes(before, after) {
            if range.is_empty() {
                edits.added[range.start] = new;
            } else if new.is_empty() || new.len() == range.len() {
                for (nth, at) in range.clone().enumerate() {
                    edits.changed[at] = Some((at..at + 1, new.get(nth).copied().into_iter().collect()));
                    edits.closed[at] |= new.is_empty() && nth > 0;
                }
            } else {
                let grown = new.len() > range.len();
                for at in range.clone() {
                    edits.changed[at] = Some((range.clone(), if at == range.start { new.clone() } else { Vec::new() }));
                    edits.closed[at] |= grown || at > range.start;
                }
                edits.closed[range.end] |= grown;
            }
        }
        edits
    }
}

fn has_comment(blocks: &[DocBlock], id: u64) -> bool {
    blocks.iter().flat_map(|b| &b.comments).any(|c| c.id == id)
}

/// The document shown, or shown last.
fn current(st: &DocPanelState) -> Option<Doc> {
    Some(Doc {
        shared: st.last.clone()?,
        blocks: st.blocks.clone(),
        loaded: st.loaded.clone(),
        edited: st.edited,
        base: st.base.clone(),
    })
}

/// Edits that are out of sight and not saved; with `shown`, also the one on screen.
fn unsaved_names(st: &DocPanelState, shown: bool) -> Vec<String> {
    let mut names = Vec::new();
    let now = current(st).filter(|_| shown || st.active.is_none());
    for doc in st.kept.iter().cloned().chain(now).filter(Doc::unsaved) {
        let name = doc.name();
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// After every change: `said` if there is something to say about it, else the edits out of sight.
fn refresh_notice(st: &mut DocPanelState, said: Option<String>) {
    st.notice = said.or_else(|| {
        let names = unsaved_names(st, false);
        let last = names.last()?;
        Some(format!("Not saved: {}. /doc {last} shows your edit again.", names.join(", ")))
    });
}

/// The text shown is the model's, and the person's edit of the same file is set aside.
fn hides_edit(st: &DocPanelState) -> bool {
    !st.edited && st.loaded.as_ref().is_some_and(|l| st.kept.iter().any(|k| k.is_file(&l.path) && k.unsaved()))
}

fn add_comment(st: &mut DocPanelState, user_text: String, status: CommentStatus) -> u64 {
    let id = st.next_id;
    st.next_id = st.next_id.wrapping_add(1);
    let at = st.selected_block.min(st.blocks.len().saturating_sub(1));
    if let Some(block) = st.blocks.get_mut(at) {
        block.comments.push(CommentEntry { id, user_text, status });
    }
    id
}

/// A comment being typed when its document goes away stays under its block. Returns what to say.
fn stow_draft(st: &mut DocPanelState) -> Option<String> {
    let DocFocus::Composing { draft } = &st.focus else { return None };
    let draft = draft.trim().to_owned();
    let doc = current(st).filter(|d| !draft.is_empty() && !d.blocks.is_empty())?;
    add_comment(st, draft, CommentStatus::Error("Not sent. Type it again to send it.".into()));
    st.focus = DocFocus::Unfocused;
    let name = doc.name();
    Some(format!("Your comment was not sent. /doc {name} shows it."))
}

/// Make room for another document. One with comments stays within reach of `/doc`.
/// Returns what to say about a comment that was being typed.
fn set_aside(st: &mut DocPanelState) -> Option<String> {
    let unsent = stow_draft(st);
    if let Some(doc) = current(st).filter(|d| d.edited || d.blocks.iter().any(|b| !b.comments.is_empty())) {
        st.kept.push(doc);
    }
    st.active = None;
    st.last = None;
    st.loaded = None;
    st.edited = false;
    st.base = None;
    st.blocks.clear();
    st.focus = DocFocus::Unfocused;
    unsent
}

fn show(st: &mut DocPanelState, doc: Doc) {
    st.active = Some(doc.shared.clone());
    st.last = Some(doc.shared);
    st.blocks = doc.blocks;
    st.loaded = doc.loaded;
    st.edited = doc.edited;
    st.base = doc.base;
    st.scroll = 0;
    st.focus = DocFocus::Unfocused;
    st.selected_block = 0;
    st.ensure_selected_visible = false;
    st.close_hovered = false;
}

/// New text for the shown document: comments and the selection stay with their blocks.
fn rewrite(st: &mut DocPanelState, text: &str) {
    let selected = st.blocks.get(st.selected_block).map(|b| b.id);
    st.blocks = diff_blocks(std::mem::take(&mut st.blocks), text, &mut st.next_id);
    st.selected_block = st
        .blocks
        .iter()
        .position(|b| Some(b.id) == selected)
        .unwrap_or_else(|| st.selected_block.min(st.blocks.len().saturating_sub(1)));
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
    let Some(doc) = st.active.clone() else {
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

    if !doc.title.is_empty() && !first_is_h1 {
        let styled_title = crate::canvas::success(&doc.title);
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

    for (idx, block) in st.blocks.iter().enumerate() {
        if block.blank_before && !out.is_empty() && !out.last().unwrap().text.is_empty() {
            out.push(RenderedRow {
                text: String::new(),
                block_idx: None,
                selected: false,
            });
        }

        let is_selected = focused && idx == selected_idx;
        let block_lines = render_block_lines(md, block, text_w, styled);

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
                    for (ri, chunk) in wrap_plain_lines(reply, thread_w).into_iter().enumerate() {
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
                    for chunk in wrap_plain_lines(err, thread_w) {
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

/// A nested list item is a block of its own, which the renderer would draw at the
/// left edge: draw it without its indent, then put the indent back.
fn render_block_lines(
    md: &crate::interactive::markdown::Markdown,
    block: &DocBlock,
    text_w: usize,
    styled: bool,
) -> Vec<String> {
    let spaced = block.raw.replace('\t', "    ");
    let indent = spaced.len() - spaced.trim_start_matches(' ').len();
    if indent == 0 {
        return render_flush_lines(md, block, text_w, styled);
    }
    let dedent = |text: &str| {
        text.replace('\t', "    ")
            .lines()
            .map(|l| &l[l.len().min(indent).min(l.len() - l.trim_start_matches(' ').len())..])
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mut flush = block.clone();
    flush.raw = dedent(&block.raw);
    flush.prev_raw = block.prev_raw.as_deref().map(dedent);
    let pad = indent.min(text_w / 2);
    render_flush_lines(md, &flush, text_w - pad, styled)
        .into_iter()
        .map(|line| format!("{}{line}", " ".repeat(pad)))
        .collect()
}

fn render_flush_lines(
    md: &crate::interactive::markdown::Markdown,
    block: &DocBlock,
    text_w: usize,
    styled: bool,
) -> Vec<String> {
    match block.diff {
        BlockDiffKind::Deleted => {
            let mut lines = Vec::new();
            for raw_line in block.raw.lines() {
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
            let old = block.prev_raw.as_deref().unwrap_or("");
            let diffed = render_word_diff(old, &block.raw, styled);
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
            for raw_line in block.raw.lines() {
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

/// Diff `old_blocks` against `new_markdown`, preserving comment threads on
/// matched/modified/deleted blocks and marking word-level diffs.
fn diff_blocks(old_blocks: Vec<DocBlock>, new_markdown: &str, next_id: &mut u64) -> Vec<DocBlock> {
    let new_blocks = parse_blocks(new_markdown, next_id);
    if old_blocks.is_empty() {
        return new_blocks;
    }
    // Keep only non-deleted old blocks as the baseline, but carry forward any
    // previously deleted blocks that have user comments attached.
    let mut matched_old: HashSet<usize> = HashSet::new();
    let mut new_to_old: Vec<Option<usize>> = vec![None; new_blocks.len()];

    // Pass 1: exact text match.
    for (ni, nb) in new_blocks.iter().enumerate() {
        if let Some((oi, _)) = old_blocks
            .iter()
            .enumerate()
            .find(|(oi, ob)| !matched_old.contains(oi) && ob.diff != BlockDiffKind::Deleted && ob.raw == nb.raw)
        {
            matched_old.insert(oi);
            new_to_old[ni] = Some(oi);
        }
    }

    // Pass 2: fuzzy word-overlap match for edited blocks (e.g. "Questions for you" -> "Question for you").
    for (ni, nb) in new_blocks.iter().enumerate() {
        if new_to_old[ni].is_some() {
            continue;
        }
        let mut best: Option<(usize, f32)> = None;
        for (oi, ob) in old_blocks.iter().enumerate() {
            if matched_old.contains(&oi) || ob.diff == BlockDiffKind::Deleted {
                continue;
            }
            let sim = word_similarity(&ob.raw, &nb.raw);
            if sim >= 0.4 && best.is_none_or(|(_, s)| sim > s) {
                best = Some((oi, sim));
            }
        }
        if let Some((oi, _)) = best {
            matched_old.insert(oi);
            new_to_old[ni] = Some(oi);
        }
    }

    // Build output preserving deleted blocks in their approximate relative position.
    let mut result = Vec::new();
    let mut next_old_cursor = 0usize;

    for (ni, mut nb) in new_blocks.into_iter().enumerate() {
        if let Some(oi) = new_to_old[ni] {
            // Emit any unmatched old blocks that came before `oi` as Deleted.
            while next_old_cursor < oi {
                if !matched_old.contains(&next_old_cursor) {
                    let mut del = old_blocks[next_old_cursor].clone();
                    del.diff = BlockDiffKind::Deleted;
                    result.push(del);
                }
                next_old_cursor += 1;
            }
            // Moved text goes back in the list: what was passed is out already.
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
    while next_old_cursor < old_blocks.len() {
        if !matched_old.contains(&next_old_cursor) {
            let mut del = old_blocks[next_old_cursor].clone();
            del.diff = BlockDiffKind::Deleted;
            result.push(del);
        }
        next_old_cursor += 1;
    }

    result
}

fn word_similarity(a: &str, b: &str) -> f32 {
    let wa: HashSet<&str> = a.split_whitespace().collect();
    let wb: HashSet<&str> = b.split_whitespace().collect();
    if wa.is_empty() || wb.is_empty() {
        return 0.0;
    }
    let inter = wa.intersection(&wb).count() as f32;
    let union = wa.union(&wb).count() as f32;
    inter / union.max(1.0)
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
        )
        .unwrap();
        assert_eq!(parsed.reply, "Updated plan to Mac first.");
        assert_eq!(parsed.updated_markdown.as_deref(), Some("# Plan\nMac first."));
    }

    #[test]
    fn a_cut_or_unreadable_answer_is_an_error_and_prose_is_shown() {
        let whole = r##"{"reply":"Done.","updated_markdown":"# A"}"##;
        assert!(companion_reply(whole, true).is_err());
        assert!(companion_reply("```json\n{\"reply\": \"Done.\", \"updated_markdown\": \"# Rele", false).is_err());
        assert!(companion_reply("{\"reply\": \"Do", false).is_err());
        assert_eq!(companion_reply("The date is Monday.", false).unwrap().reply, "The date is Monday.");
    }

    #[test]
    fn nested_list_items_keep_their_indent() {
        let md = Markdown::with_styles(false);
        let mut id = 0;
        let rows: Vec<String> = parse_blocks("- one\n  - two\n    - three", &mut id)
            .iter()
            .flat_map(|b| render_block_lines(&md, b, 40, false))
            .collect();
        assert_eq!(rows, ["- one", "  - two", "    - three"]);
    }

    #[test]
    fn a_narrow_terminal_gets_a_short_notice_instead_of_a_cut_box() {
        let mgr = plain_mgr();
        mgr.append(Some("Plan".to_owned()), "# Plan\n\nShip it.");
        mgr.enter_focus(Some(1));
        let panel = mgr.render_panel(24, 30).unwrap();
        assert!(panel.rows.iter().all(|r| crate::width::visible_width(r) <= 24), "{:?}", panel.rows);
        assert!(panel.rows.join(" ").contains("Alt+X"));
        assert!(!mgr.is_focused(), "typing must not go to a box nobody sees");
        mgr.render_panel(80, 30);
        assert!(mgr.is_focused());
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
    fn the_model_is_told_which_file_it_reads_and_gets_nothing_of_it_otherwise() {
        let (dir, mgr) = plan("withheld");
        std::fs::write(dir.join("s.md"), "# Key 4711\n\nKey 4712\n").unwrap();
        let file = mgr.open_file(&dir, "s.md", None).unwrap().path.unwrap();
        for action in ["read", " Status "] {
            assert_eq!(mgr.read_by(&object! { action: action }).as_ref(), Some(&file));
        }
        assert_eq!(mgr.read_by(&object! { action: "append", content: "x" }), None);
        let id = comment(&mgr);
        assert_eq!(mgr.comment_request(id).unwrap().file.as_ref(), Some(&file));
        // Its title is a line of the file, so other calls name the file instead.
        let run = |args: Value| mgr.execute_tool(&dir, &args).unwrap();
        for args in [
            object! { action: "append", content: "x" },
            object! { action: "update", content: "y", path: "./s.md" },
            object! { action: "update", content: "z", path: "new.md" },
            object! { action: "read" },
        ] {
            let said = run(args.clone());
            assert!(!said.contains("471"), "{args}: {said}");
        }
        assert_eq!(mgr.read_by(&object! { action: "read" }), None, "now it is the model's own text");
        assert!(mgr.open_file(&dir, "s.md", None).unwrap().content.contains("4711"));
        mgr.close();
        assert_eq!(mgr.read_by(&object! { action: "read" }), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_long_refusal_is_shown_whole() {
        let (dir, mgr) = plan("refusal");
        let why = format!("{} the end.", "A rule covers this file. ".repeat(12));
        add_comment(&mut mgr.state.lock().unwrap(), "why?".into(), CommentStatus::Error(why));
        assert!(shown(&mgr).contains("the end."));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn comment(mgr: &DocPanelManager) -> u64 {
        add_comment(&mut mgr.state.lock().unwrap(), "change".into(), CommentStatus::Replying)
    }

    fn answer(mgr: &DocPanelManager, comment: u64, asked: &str, markdown: &str) -> bool {
        let reply = CompanionDocReply { reply: "Updated.".into(), updated_markdown: Some(markdown.into()) };
        mgr.finish_comment_reply(comment, asked, Ok(reply))
    }

    fn comment_edit(mgr: &DocPanelManager, markdown: &str) {
        let id = comment(mgr);
        let asked = mgr.comment_request(id).unwrap().markdown;
        assert!(answer(mgr, id, &asked, markdown));
    }

    fn shown(mgr: &DocPanelManager) -> String {
        mgr.render_panel(100, 45).unwrap().rows.join("\n")
    }

    /// A folder with `p.md` ("Color: red", "Size: small") and `o.md`, and `p.md` open.
    fn plan(name: &str) -> (PathBuf, Arc<DocPanelManager>) {
        let dir = std::env::temp_dir().join(format!("typo-doc-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("p.md"), "Color: red\n\nSize: small\n").unwrap();
        std::fs::write(dir.join("o.md"), "other").unwrap();
        let mgr = plain_mgr();
        mgr.open_file(&dir, "p.md", None).unwrap();
        (dir, mgr)
    }

    #[test]
    fn save_never_replaces_an_edit_that_is_set_aside() {
        let (dir, mgr) = plan("aside");
        comment_edit(&mgr, "Color: green\n\nSize: small");
        mgr.update(None, "Rewritten".into(), None);
        assert!(mgr.save().unwrap_err().to_string().contains("/doc p.md shows your edit"));
        assert!(std::fs::read_to_string(dir.join("p.md")).unwrap().contains("red"));
        // A comment edit of the model's text is a second one: they take turns, neither is lost.
        comment_edit(&mgr, "Rewritten twice");
        assert!(mgr.open_file(&dir, "p.md", None).unwrap().content.contains("green"));
        assert!(mgr.open_file(&dir, "p.md", None).unwrap().content.contains("twice"));
        assert!(mgr.open_file(&dir, "p.md", None).unwrap().content.contains("green"));
        mgr.save().unwrap();
        assert!(shown(&mgr).contains("Not saved: p.md."), "the other edit is still named");
        // The file has moved on from it: said once, and visible under its comment.
        mgr.open_file(&dir, "p.md", None).unwrap();
        assert!(shown(&mgr).contains("changed on disk. Your edit is crossed out"));
        assert_eq!(mgr.leaving_loses(), None);
        // New text that has the edit is the edit and more.
        comment_edit(&mgr, "Color: blue\n\nSize: small");
        mgr.update(None, "Color: blue\n\nSize: small\n\nMore".into(), None);
        mgr.save().unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("p.md")).unwrap(), "Color: blue\n\nSize: small\n\nMore\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_edit_is_only_given_up_for_text_that_surely_has_it() {
        let before = "# One\nColor: red\n\n# Two\nColor: red\n";
        let edit = "# One\nColor: blue\n\n# Two\nColor: red";
        let has = |text| has_edit(text, before, edit);
        assert!(has(edit));
        assert!(has("# One\nColor: blue\nMore\n\n# Two\nColor: green\nEnd\n"));
        assert!(!has("# One\nColor: red\n\n# Two\nColor: blue"), "the other of two equal lines");
        assert!(!has("# One\n\n# Two\nColor: blue\nColor: red"), "moved");
        assert!(!has(before));
        // How often a line stands there counts too.
        assert!(!has_edit("a\na\nb\n", "a\na\n", "a\n"));
        assert!(!has_edit("a\nb\n", "a\n", "a\na\n"));
        // Neither line endings nor a mark the file starts with make it another edit.
        assert!(has_edit("x\nb\nc", "\u{feff}a\r\nb\r\n", "x\nb"));

        let (dir, mgr) = plan("repeated");
        std::fs::write(dir.join("p.md"), before).unwrap();
        mgr.open_file(&dir, "p.md", None).unwrap();
        comment_edit(&mgr, edit);
        mgr.update(None, "# One\nColor: green\n\n# Two\nColor: blue".into(), None);
        assert!(mgr.save().unwrap_err().to_string().contains("/doc p.md shows your edit"));
        assert_eq!(std::fs::read_to_string(dir.join("p.md")).unwrap(), before);
        assert_eq!(mgr.open_file(&dir, "p.md", None).unwrap().content, edit);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn changes_to_different_lines_are_merged_and_only_a_real_overlap_is_not() {
        let base = "a\nb\nc\nd\n";
        let both = |ours, theirs| {
            let one = merged(base, ours, theirs);
            assert_eq!(one, merged(base, theirs, ours));
            one
        };
        assert_eq!(both("a\nB\nc\nd", "a\nb\nC\nd").unwrap(), "a\nB\nC\nd", "lines next to each other");
        assert_eq!(both("a\nB\nc\nd", "a\nb\nnew\nc\nd").unwrap(), "a\nB\nnew\nc\nd", "a line added next to it");
        assert_eq!(both("a\nB\nc\nd", "a\nb\nd").unwrap(), "a\nB\nd", "a line removed next to it");
        assert_eq!(both("A\nB\nc\nd", "A\nb\nC\nD\nE").as_deref(), Some("A\nB\nC\nD\nE"), "the same change in both counts once");
        assert_eq!(both("a\nb\nc\nd\nmine", "x").unwrap(), "x\nmine");
        assert_eq!(both("a\nB\nc\nd", "a\nbb\nc\nd"), None, "one line, two ways");
        assert_eq!(both("a\nB\nc\nd", "a\nc\nd"), None, "changed and removed");
        assert_eq!(both("a\nmine\nb\nc\nd", "a\nyours\nb\nc\nd"), None, "added at the same place");
        assert_eq!(both("a\nB\nmine\nc\nd", "a\nb\nyours\nc\nd"), None, "added at the same place, one with a change");
        assert_eq!(both("a\nb\nmine\nc\nd", "a\nd"), None, "added in what the other removed");

        // The same in the panel: nothing is set aside, on an update and after a change on disk.
        let (dir, mgr) = plan("merge");
        std::fs::write(dir.join("p.md"), base).unwrap();
        mgr.open_file(&dir, "p.md", None).unwrap();
        comment_edit(&mgr, "a\nB\nc\nd");
        mgr.update(None, "a\nb\nC\nd".into(), None);
        assert_eq!(mgr.active_snapshot().unwrap().content, "a\nB\nC\nd");
        mgr.update(None, "a\nb\nC2\nd".into(), None);
        assert_eq!(mgr.active_snapshot().unwrap().content, "a\nB\nC2\nd", "the model changes its own line again");
        assert!(shown(&mgr).contains("Not saved to p.md"));
        std::fs::write(dir.join("p.md"), "A\nb\nc\nd\n").unwrap();
        assert!(mgr.save().unwrap_err().to_string().contains("puts your edit into the new version"));
        assert_eq!(mgr.open_file(&dir, "p.md", None).unwrap().content, "A\nB\nC2\nd");
        mgr.save().unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("p.md")).unwrap(), "A\nB\nC2\nd\n");
        // The model's own new text that nobody saved is not lost either.
        let disk = std::fs::read_to_string(dir.join("p.md")).unwrap();
        mgr.open_file(&dir, "p.md", None).unwrap();
        mgr.update(None, disk.replace('d', "D"), None);
        std::fs::write(dir.join("p.md"), disk.replace('A', "AA")).unwrap();
        assert!(mgr.save().is_err());
        assert_eq!(mgr.open_file(&dir, "p.md", None).unwrap().content, "AA\nB\nC2\nD");
        mgr.save().unwrap();
        // An edit never goes into the text of another file.
        mgr.open("T".into(), base.into(), Some("a.md".into()));
        comment_edit(&mgr, "a\nB\nc\nd");
        mgr.update(None, "a\nb\nC\nd".into(), Some("b.md".into()));
        assert_eq!(mgr.active_snapshot().unwrap().content, "a\nb\nC\nd");
        // Text without a file, too.
        mgr.open("T".into(), base.into(), None);
        comment_edit(&mgr, "a\nB\nc\nd");
        mgr.update(None, "a\nb\nC\nd".into(), None);
        assert_eq!(mgr.active_snapshot().unwrap().content, "a\nB\nC\nd");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_answer_to_text_that_changed_meanwhile_is_asked_again() {
        let (dir, mgr) = plan("stale");
        let (first, second) = (comment(&mgr), comment(&mgr));
        let asked = mgr.comment_request(first).unwrap().markdown;
        assert!(answer(&mgr, first, &asked, "Color: blue\n\nSize: small"));
        assert!(!answer(&mgr, second, &asked, "Color: red\n\nSize: large"));
        let asked = mgr.comment_request(second).unwrap().markdown;
        assert_eq!(asked, "Color: blue\n\nSize: small");
        // The main agent writes while the second answer is on its way.
        mgr.update(None, "Color: blue\n\nSize: small\n\nMore".into(), None);
        assert!(!answer(&mgr, second, &asked, "Color: blue\n\nSize: large"));
        let asked = mgr.comment_request(second).unwrap().markdown;
        assert!(answer(&mgr, second, &asked, "Color: blue\n\nSize: large\n\nMore"));
        assert_eq!(mgr.active_snapshot().unwrap().content, "Color: blue\n\nSize: large\n\nMore");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_running_comment_survives_reopening_and_other_documents() {
        let (dir, mgr) = plan("pending");
        let id = comment(&mgr);
        mgr.open_file(&dir, "p.md", None).unwrap();
        assert!(shown(&mgr).contains("Replying..."));
        assert_eq!(mgr.leaving_loses().unwrap(), "the answer to your comment on p.md");
        mgr.open_file(&dir, "o.md", None).unwrap();
        let asked = mgr.comment_request(id).unwrap().markdown;
        assert!(answer(&mgr, id, &asked, "Color: blue\n\nSize: small"));
        assert!(shown(&mgr).contains("Not saved: p.md. /doc p.md shows your edit again."));
        assert!(mgr.open_file(&dir, "p.md", None).unwrap().content.contains("blue"));
        // A comment still being typed stays too.
        mgr.enter_focus(Some(0));
        "half a thought".chars().for_each(|ch| assert!(mgr.push_comment_char(ch)));
        mgr.open("Plan: b".into(), "text".into(), None);
        assert!(shown(&mgr).contains("Your comment was not sent. /doc p.md shows it."));
        // Text without a file is found by its title.
        comment_edit(&mgr, "text two");
        mgr.open_file(&dir, "p.md", None).unwrap();
        assert!(shown(&mgr).contains("half a thought"));
        assert_eq!(mgr.open_file(&dir, "Plan: b", None).unwrap().content, "text two");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unsaved_edits_stay_named_through_close_a_new_session_and_a_restart() {
        let (dir, mgr) = plan("named");
        comment_edit(&mgr, "Color: blue\n\nSize: small");
        mgr.open_file(&dir, "o.md", None).unwrap();
        mgr.close();
        mgr.reopen();
        assert!(shown(&mgr).contains("Not saved: p.md."));
        mgr.for_next_session(&dir.join("elsewhere"));
        assert!(!mgr.is_open());
        assert!(mgr.state.lock().unwrap().notice.as_ref().unwrap().contains(&dir.join("p.md").display().to_string()));
        mgr.for_next_session(&dir);
        mgr.open_file(&dir, "p.md", None).unwrap();
        let saved = json::parse(&mgr.to_handoff().unwrap().dump()).unwrap();
        let after = plain_mgr();
        after.restore_handoff(&saved);
        assert_eq!(shown(&after), shown(&mgr));
        assert_eq!(after.leaving_loses().unwrap(), "your unsaved edit of p.md");
        after.save().unwrap();
        assert_eq!(after.leaving_loses(), None);
        assert!(plain_mgr().to_handoff().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_comment_edit_is_kept_shown_as_unsaved_and_written_only_by_save() {
        let dir = std::env::temp_dir().join(format!("typo-doc-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("r.md"), "# Rules\r\n\r\n- Friday\r\n").unwrap();
        std::fs::write(dir.join("o.md"), "other").unwrap();
        let mgr = plain_mgr();
        let shown = |mgr: &DocPanelManager| mgr.render_panel(100, 30).unwrap().rows.join("\n");
        mgr.open_file(&dir, "r.md", None).unwrap();
        comment_edit(&mgr, "# Rules\n\n- Monday");
        assert!(shown(&mgr).contains("Not saved to r.md"));
        assert!(std::fs::read_to_string(dir.join("r.md")).unwrap().contains("Friday"));
        mgr.close();
        assert!(shown(&mgr).contains("/doc r.md shows your edit again"));
        mgr.open_file(&dir, "o.md", None).unwrap();
        assert!(shown(&mgr).contains("/doc r.md shows your edit again"));
        assert!(mgr.open_file(&dir, "r.md", None).unwrap().content.contains("Monday"));
        mgr.execute_tool(&dir, &object! { action: "open", content: "new", path: "r.md" }).unwrap();
        assert!(mgr.open_file(&dir, "r.md", None).unwrap().content.contains("Monday"));
        assert_eq!(mgr.save().unwrap(), "Saved to r.md.");
        assert_eq!(std::fs::read(dir.join("r.md")).unwrap(), b"# Rules\r\n\r\n- Monday\r\n");
        assert!(unsaved_name(&mgr.state.lock().unwrap()).is_none());
        comment_edit(&mgr, "# Rules\n\n- Sunday");
        std::fs::write(dir.join("r.md"), "changed elsewhere").unwrap();
        assert!(mgr.save().unwrap_err().to_string().contains("changed on disk"));
        assert_eq!(std::fs::read(dir.join("r.md")).unwrap(), b"changed elsewhere");
        mgr.open(String::new(), "text".into(), None);
        assert!(mgr.save().is_err(), "no file to write");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn short_regular_mode_resize_and_slash_keep_the_screen_usable() {
        let mgr = plain_mgr();
        let body = (1..=30).map(|i| format!("Paragraph {i} with enough words to wrap when the terminal gets narrow.")).collect::<Vec<_>>();
        mgr.open("P".into(), body.join("\n\n"), None);
        mgr.set_mouse_captured(false);
        let panel = mgr.render_panel(100, 30).unwrap();
        let text = panel.rows.join("\n");
        assert!(!text.contains('×') && !text.contains("wheel") && panel.close_cols.is_empty());
        mgr.enter_focus(Some(10));
        mgr.render_panel(100, 30);
        assert!(mgr.render_panel(50, 30).unwrap().rows.join("\n").contains("Paragraph 11"));
        assert!(!mgr.push_comment_char('/'), "a command goes to the message box");
        assert!(!mgr.is_focused());
        let short = mgr.render_panel(100, 12).unwrap();
        assert_eq!(short.rows.len(), 1);
        assert!(short.rows[0].contains("enlarge the terminal"));
    }
}
