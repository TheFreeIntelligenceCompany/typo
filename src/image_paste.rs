//! Session clipboard image paste store + atomic `[Image #N]` chips.
//!
//! Saves pasted clipboard images into a private per-session directory under
//! `<agent_dir>/pasted-images/` (`0o700` dir, `0o600` files) that
//! `look_at_image` and `capture_screenshot` explicitly allowlist, so pasting a
//! screenshot and asking the model about it works seamlessly without relaxing
//! the project-directory trust boundary for anything else.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use regex_lite::Regex;

use crate::image_card::{ImageMime, sniff_image_mime};

pub const MAX_PASTED_IMAGE_BYTES: usize = 5 * 1024 * 1024;

static IMAGE_CHIP_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[Image #([1-9][0-9]*)\]").unwrap());

pub fn default_paste_cache_dir() -> PathBuf {
    crate::resources::agent_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("typo"))
        .join("pasted-images")
}

/// Returns `[cwd, default_paste_cache_dir()]` for tools that may inspect both
/// project images and pasted clipboard screenshots.
pub fn allowed_roots_with_paste_cache(cwd: &Path) -> Vec<PathBuf> {
    vec![cwd.to_path_buf(), default_paste_cache_dir()]
}

pub fn format_image_chip(id: usize) -> String {
    format!("[Image #{id}]")
}

#[derive(Clone, Debug)]
pub struct PastedImageRecord {
    pub id: usize,
    pub path: PathBuf,
    pub chip: String,
    pub mime: ImageMime,
    pub bytes: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SavePastedImageError {
    Empty,
    TooLarge,
    NotAnImage,
    WriteFailed,
}

impl SavePastedImageError {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::TooLarge => "too_large",
            Self::NotAnImage => "not_an_image",
            Self::WriteFailed => "write_failed",
        }
    }
}

/// Manages pasted clipboard images for one CLI session.
pub struct ImagePasteStore {
    cache_dir: PathBuf,
    next_id: usize,
    records: BTreeMap<usize, PastedImageRecord>,
}

impl ImagePasteStore {
    pub fn new(cache_dir: PathBuf) -> Self {
        Self {
            cache_dir,
            next_id: 1,
            records: BTreeMap::new(),
        }
    }

    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    pub fn save(&mut self, data: &[u8]) -> Result<PastedImageRecord, SavePastedImageError> {
        if data.is_empty() {
            return Err(SavePastedImageError::Empty);
        }
        if data.len() > MAX_PASTED_IMAGE_BYTES {
            return Err(SavePastedImageError::TooLarge);
        }
        let mime = sniff_image_mime(data).ok_or(SavePastedImageError::NotAnImage)?;

        let id = self.next_id;
        self.next_id += 1;

        let mut rand_bytes = [0_u8; 4];
        let _ = getrandom::getrandom(&mut rand_bytes);
        let hex = format!(
            "{:02x}{:02x}{:02x}{:02x}",
            rand_bytes[0], rand_bytes[1], rand_bytes[2], rand_bytes[3]
        );
        let file_name = format!("paste-{id}-{hex}.{}", mime.ext());
        let full_path = self.cache_dir.join(file_name);

        if write_private_file(&self.cache_dir, &full_path, data).is_err() {
            return Err(SavePastedImageError::WriteFailed);
        }

        let record = PastedImageRecord {
            id,
            path: full_path,
            chip: format_image_chip(id),
            mime,
            bytes: data.len(),
        };
        self.records.insert(id, record.clone());
        Ok(record)
    }

    pub fn get(&self, id: usize) -> Option<&PastedImageRecord> {
        self.records.get(&id)
    }

    pub fn list(&self) -> Vec<PastedImageRecord> {
        self.records.values().cloned().collect()
    }

    /// Expand `[Image #N]` chips in a user prompt to include the saved
    /// paste-cache path so the model can inspect the image via `look_at_image`
    /// or `read`.
    pub fn resolve_chips(&self, text: &str) -> String {
        if self.records.is_empty() || !text.contains("[Image #") {
            return text.to_owned();
        }
        IMAGE_CHIP_RE
            .replace_all(text, |caps: &regex_lite::Captures<'_>| {
                let raw_id = &caps[1];
                if let Ok(id) = raw_id.parse::<usize>() {
                    if let Some(rec) = self.records.get(&id) {
                        return format!("{} ({})", &caps[0], rec.path.display());
                    }
                }
                caps[0].to_owned()
            })
            .into_owned()
    }

    /// Format a compact one-line attachment strip for display above the editor.
    pub fn format_strip(&self) -> Option<String> {
        if self.records.is_empty() {
            return None;
        }
        let parts: Vec<String> = self
            .records
            .values()
            .map(|r| {
                let kb = (r.bytes / 1024).max(1);
                format!("{} {}KB", r.chip, kb)
            })
            .collect();
        Some(format!("Attached: {}", parts.join(" · ")))
    }

    /// Delete only files created by this session store.
    pub fn cleanup(&mut self) {
        for rec in self.records.values() {
            let _ = fs::remove_file(&rec.path);
        }
        self.records.clear();
    }
}

fn write_private_file(dir: &Path, path: &Path, data: &[u8]) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?;
        file.write_all(data)?;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        file.write_all(data)
    }
}

static SESSION_STORE: LazyLock<Mutex<ImagePasteStore>> =
    LazyLock::new(|| Mutex::new(ImagePasteStore::new(default_paste_cache_dir())));

pub fn save_session_image(data: &[u8]) -> Result<PastedImageRecord, SavePastedImageError> {
    SESSION_STORE
        .lock()
        .map_err(|_| SavePastedImageError::WriteFailed)?
        .save(data)
}

pub fn resolve_session_chips(text: &str) -> String {
    SESSION_STORE
        .lock()
        .map(|store| store.resolve_chips(text))
        .unwrap_or_else(|_| text.to_owned())
}

pub fn session_attachment_strip() -> Option<String> {
    SESSION_STORE
        .lock()
        .ok()
        .and_then(|store| store.format_strip())
}

pub fn cleanup_session_images() {
    if let Ok(mut store) = SESSION_STORE.lock() {
        store.cleanup();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_png() -> Vec<u8> {
        let img = image_codec::RgbaImage::from_pixel(4, 4, image_codec::Rgba([10, 20, 30, 255]));
        crate::image::encode_png(&img).unwrap()
    }

    #[test]
    fn saves_expands_strips_and_cleans_up_session_images() {
        let dir = std::env::temp_dir().join(format!("typo-paste-store-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut store = ImagePasteStore::new(dir.clone());

        let rec = store.save(&sample_png()).expect("save png");
        assert_eq!(rec.id, 1);
        assert_eq!(rec.chip, "[Image #1]");
        assert!(rec.path.exists());

        let expanded = store.resolve_chips("Inspect [Image #1] and [Image #99]");
        assert!(expanded.contains(&rec.path.display().to_string()));
        assert!(expanded.contains("[Image #99]"));

        let strip = store.format_strip().expect("strip");
        assert!(strip.starts_with("Attached: [Image #1]"));

        store.cleanup();
        assert!(!rec.path.exists());
        assert!(store.format_strip().is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_empty_and_non_image_bytes() {
        let dir = std::env::temp_dir().join(format!("typo-paste-bad-{}", std::process::id()));
        let mut store = ImagePasteStore::new(dir);
        assert_eq!(store.save(&[]).unwrap_err(), SavePastedImageError::Empty);
        assert_eq!(
            store.save(b"hello world").unwrap_err(),
            SavePastedImageError::NotAnImage
        );
    }
}
