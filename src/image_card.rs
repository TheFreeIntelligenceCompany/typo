//! Framed inline `ImageCard` and side-by-side contact-sheet `ImageGridCard`.
//!
//! Renders an inline terminal image inside a clean rounded box (`╭─ title ─╮`)
//! with a clickable caption bar:
//! - Kitty / Ghostty / WezTerm / Warp / iTerm2: native inline graphics protocol
//!   (keeping Kitty reserved rows empty `""` so viewport cropping and deferred
//!   painting in [`crate::editor_viewport`] work cleanly).
//! - Truecolor terminals without graphics (VS Code, Windows Terminal, tmux,
//!   Alacritty, SSH): crisp 24-bit Unicode half-block (`▀`) thumbnails.
//! - Other terminals: framed `[Image: <path>]` metadata card.
//! - Clicking opens the vetted local image in the OS native viewer (disabled
//!   over SSH; strictly gated by [`validate_local_image`] and extension-vs-MIME
//!   verification).

use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use base64::Engine as _;

use crate::image_render::{GridOptions, compose_image_grid, decode_rgba, render_half_block};
use crate::terminal_image::{Capabilities, ImageProtocol, get_capabilities, render_tool_image};

pub const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
pub const DEFAULT_MAX_W: usize = 56;
pub const DEFAULT_MAX_H: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageMime {
    Png,
    Jpeg,
    Webp,
    Gif,
}

impl ImageMime {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
            Self::Gif => "image/gif",
        }
    }

    pub fn ext(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
            Self::Gif => "gif",
        }
    }

    pub fn allowed_extensions(self) -> &'static [&'static str] {
        match self {
            Self::Png => &["png"],
            Self::Jpeg => &["jpg", "jpeg"],
            Self::Webp => &["webp"],
            Self::Gif => &["gif"],
        }
    }
}

/// Sniff real image magic bytes; never trusts file extensions alone.
pub fn sniff_image_mime(bytes: &[u8]) -> Option<ImageMime> {
    if bytes.len() >= 8 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
        return Some(ImageMime::Png);
    }
    if bytes.len() >= 3 && bytes[0] == 0xff && bytes[1] == 0xd8 && bytes[2] == 0xff {
        return Some(ImageMime::Jpeg);
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(ImageMime::Webp);
    }
    if bytes.len() >= 6 && (&bytes[0..6] == b"GIF87a" || &bytes[0..6] == b"GIF89a") {
        return Some(ImageMime::Gif);
    }
    None
}

#[derive(Clone, Debug)]
pub struct ValidatedImage {
    pub real_path: PathBuf,
    pub data: Vec<u8>,
    pub mime: ImageMime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageValidationError {
    OutsideAllowedRoots,
    NotAFile,
    SizeOutOfBounds,
    NotAnImage,
    Unreadable,
}

impl ImageValidationError {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OutsideAllowedRoots => "outside_allowed_roots",
            Self::NotAFile => "not_a_file",
            Self::SizeOutOfBounds => "size_out_of_bounds",
            Self::NotAnImage => "not_an_image",
            Self::Unreadable => "unreadable",
        }
    }
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub(crate) fn is_inside_root(root: &Path, target: &Path) -> bool {
    target.starts_with(root)
}

/// Validates that `file_path` is a real, regular image file contained within
/// one of `allowed_roots` (defaulting to `[cwd]`), with a 10 MiB size bound
/// and magic-byte sniffing.
pub fn validate_local_image(
    cwd: &Path,
    file_path: &str,
    allowed_roots: &[PathBuf],
) -> Result<ValidatedImage, ImageValidationError> {
    let raw_roots: Vec<PathBuf> = if allowed_roots.is_empty() {
        vec![normalize_lexical(cwd)]
    } else {
        allowed_roots.iter().map(|r| normalize_lexical(r)).collect()
    };
    let real_roots: Vec<PathBuf> = raw_roots
        .iter()
        .map(|r| fs::canonicalize(r).unwrap_or_else(|_| r.clone()))
        .collect();

    let base_root = &raw_roots[0];
    let candidate = {
        let p = Path::new(file_path);
        if p.is_absolute() {
            normalize_lexical(p)
        } else {
            normalize_lexical(&base_root.join(p))
        }
    };

    let in_any_raw = raw_roots.iter().any(|r| is_inside_root(r, &candidate));
    let in_any_real = real_roots.iter().any(|r| is_inside_root(r, &candidate));
    if !in_any_raw && !in_any_real {
        return Err(ImageValidationError::OutsideAllowedRoots);
    }

    // Stat before open so FIFOs / sockets / devices are never opened.
    let meta = fs::metadata(&candidate).map_err(|_| ImageValidationError::Unreadable)?;
    if !meta.is_file() {
        return Err(ImageValidationError::NotAFile);
    }

    let real_path = fs::canonicalize(&candidate).map_err(|_| ImageValidationError::Unreadable)?;
    if !real_roots.iter().any(|r| is_inside_root(r, &real_path)) {
        return Err(ImageValidationError::OutsideAllowedRoots);
    }

    let mut file = File::open(&real_path).map_err(|_| ImageValidationError::Unreadable)?;
    let fd_meta = file
        .metadata()
        .map_err(|_| ImageValidationError::Unreadable)?;
    if !fd_meta.is_file() {
        return Err(ImageValidationError::NotAFile);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let path_meta = fs::metadata(&real_path).map_err(|_| ImageValidationError::Unreadable)?;
        if fd_meta.dev() != path_meta.dev() || fd_meta.ino() != path_meta.ino() {
            return Err(ImageValidationError::NotAFile);
        }
    }

    let size = fd_meta.len() as usize;
    if size == 0 || size > MAX_IMAGE_BYTES {
        return Err(ImageValidationError::SizeOutOfBounds);
    }

    let mut data = Vec::with_capacity(size.min(MAX_IMAGE_BYTES));
    let mut limited = (&mut file).take((MAX_IMAGE_BYTES + 1) as u64);
    limited
        .read_to_end(&mut data)
        .map_err(|_| ImageValidationError::Unreadable)?;
    if data.is_empty() || data.len() > MAX_IMAGE_BYTES {
        return Err(ImageValidationError::SizeOutOfBounds);
    }

    let mime = sniff_image_mime(&data).ok_or(ImageValidationError::NotAnImage)?;
    Ok(ValidatedImage {
        real_path,
        data,
        mime,
    })
}

pub fn is_ssh_session() -> bool {
    std::env::var_os("SSH_CONNECTION").is_some_and(|v| !v.is_empty())
        || std::env::var_os("SSH_TTY").is_some_and(|v| !v.is_empty())
}

/// Open a vetted local image in the OS native viewer (Preview / xdg-open /
/// Windows Photos). Disabled over SSH and strictly gated by
/// [`validate_local_image`] plus extension-vs-MIME verification.
pub fn open_local_image(cwd: &Path, file_path: &str, allowed_roots: &[PathBuf]) -> bool {
    if is_ssh_session() {
        return false;
    }
    let Ok(check) = validate_local_image(cwd, file_path, allowed_roots) else {
        return false;
    };
    let ext = check
        .real_path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if !check.mime.allowed_extensions().contains(&ext.as_str()) {
        return false;
    }
    open_path_in_os_viewer(&check.real_path)
}

/// Launch the platform native viewer for an already-vetted local file path.
#[allow(dead_code)]
pub(crate) fn open_path_in_os_viewer(real_path: &Path) -> bool {
    if is_ssh_session() {
        return false;
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(real_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
    }
    #[cfg(target_os = "linux")]
    {
        Command::new("xdg-open")
            .arg(real_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("rundll32")
            .arg("url.dll,FileProtocolHandler")
            .arg(real_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = real_path;
        false
    }
}

/// Style helpers using `crate::canvas` so cards match the active Typo theme.
fn border_fg(s: &str) -> String {
    match crate::canvas::border_pair() {
        Some((start, end)) => format!("{start}{s}{end}"),
        None => s.to_owned(),
    }
}

fn pad_to_width(text: &str, inner_width: usize) -> String {
    let w = crate::width::visible_width(text);
    if w >= inner_width {
        text.to_owned()
    } else {
        format!("{text}{}", " ".repeat(inner_width - w))
    }
}

fn sanitize_label(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_owned()
}

fn file_hyperlink(path: &Path, label: &str, hyperlinks: bool) -> String {
    if !hyperlinks {
        return label.to_owned();
    }
    if let Ok(url) = url::Url::from_file_path(path) {
        format!("\x1b]8;;{url}\x07{label}\x1b]8;;\x07")
    } else {
        label.to_owned()
    }
}

fn extract_kitty_cols(line: &str) -> Option<usize> {
    let start = line.find("\x1b_G")?;
    let rest = &line[start + 3..];
    let controls = rest.split(';').next()?;
    for part in controls.split(',') {
        if let Some(val) = part.strip_prefix("c=") {
            if let Ok(n) = val.parse::<f64>() {
                if n.is_finite() && n > 0.0 {
                    return Some(n.round() as usize);
                }
            }
        }
    }
    None
}

/// Options for rendering a framed inline [`ImageCard`].
#[derive(Clone, Debug)]
pub struct ImageCardOptions {
    pub label: String,
    pub display_path: Option<String>,
    pub real_path: Option<PathBuf>,
    pub identity: String,
    pub show_images: bool,
    pub max_width_cells: usize,
    pub max_height_cells: usize,
    pub width: usize,
    pub fullscreen: bool,
    pub capabilities: Capabilities,
}

impl ImageCardOptions {
    pub fn for_path(
        identity: impl Into<String>,
        path: &str,
        real_path: Option<PathBuf>,
        width: usize,
        fullscreen: bool,
        show_images: bool,
    ) -> Self {
        let label = Path::new(path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(path)
            .to_owned();
        let mut capabilities = get_capabilities();
        if fullscreen && capabilities.images == Some(ImageProtocol::Iterm2) {
            capabilities.images = None;
        }
        Self {
            label,
            display_path: Some(path.to_owned()),
            real_path,
            identity: identity.into(),
            show_images,
            max_width_cells: DEFAULT_MAX_W,
            max_height_cells: DEFAULT_MAX_H,
            width,
            fullscreen,
            capabilities,
        }
    }
}

/// Render a framed inline image card from raw image bytes and MIME type.
pub fn render_image_card_from_bytes(
    bytes: &[u8],
    mime: &str,
    opts: &ImageCardOptions,
) -> Vec<String> {
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    render_image_card_from_b64(&b64, Some(bytes), mime, opts)
}

/// Render a framed inline image card from base64 data (and optional already-decoded
/// raw bytes to avoid re-decoding base64 when rendering half-block fallback).
pub fn render_image_card_from_b64(
    base64_data: &str,
    raw_bytes: Option<&[u8]>,
    mime: &str,
    opts: &ImageCardOptions,
) -> Vec<String> {
    let width = opts.width.max(12);
    let label = sanitize_label(&opts.label);
    let label = if label.is_empty() {
        "image".to_owned()
    } else {
        label
    };
    let box_w = width.min(opts.max_width_cells.saturating_add(4)).max(12);
    let inner_w = box_w.saturating_sub(4).max(4);

    let dims_suffix = crate::terminal_image::get_image_dimensions(base64_data, mime)
        .map(|d| format!(" · {}×{}", d.width_px as u32, d.height_px as u32))
        .unwrap_or_default();

    let can_click_open = opts.real_path.is_some() && !is_ssh_session();
    // The summary line above the card already shows the path, so the caption
    // carries only what it adds: the click hint or the format, and the size.
    let hint_plain = if can_click_open {
        format!("Click to open full size{dims_suffix}")
    } else {
        format!("{mime}{dims_suffix}")
    };

    let protocol = if opts.show_images {
        opts.capabilities
            .images
            .filter(|p| p.available_in(opts.fullscreen))
    } else {
        None
    };

    if let Some(proto) = protocol {
        let img_lines = render_tool_image(
            &opts.identity,
            base64_data,
            mime,
            inner_w + 2,
            Some((opts.max_width_cells.min(inner_w + 2)) as f64),
            proto,
        );
        let first_line = img_lines.first().map(String::as_str).unwrap_or("");
        let has_kitty_seq = proto == ImageProtocol::Kitty && first_line.contains("\x1b_G");
        let fit_box_w = if has_kitty_seq {
            extract_kitty_cols(first_line)
                .map(|c| {
                    let text_w = crate::width::visible_width(&hint_plain)
                        .max(crate::width::visible_width(&label) + 2);
                    (c.max(text_w) + 4).clamp(box_w.min(28), box_w)
                })
                .unwrap_or(box_w)
        } else {
            box_w
        };
        let fit_inner_w = fit_box_w.saturating_sub(4).max(4);
        let fit_title =
            crate::session_picker::clipped_ellipsis(&label, fit_inner_w.saturating_sub(2).max(1));
        let top_fill = fit_box_w.saturating_sub(5 + crate::width::visible_width(&fit_title));
        let top = format!(
            "{}{}{}",
            border_fg("╭─ "),
            border_fg(&fit_title),
            border_fg(&format!(" {}╮", "─".repeat(top_fill)))
        );
        let fit_hint = crate::session_picker::clipped_ellipsis(&hint_plain, fit_inner_w);
        let styled_hint = if let Some(real) = &opts.real_path {
            file_hyperlink(real, &crate::canvas::muted(&fit_hint), opts.capabilities.hyperlinks)
        } else {
            crate::canvas::muted(&fit_hint)
        };
        let bottom = border_fg(&format!("╰{}╯", "─".repeat(fit_box_w.saturating_sub(2))));

        let mut out = Vec::with_capacity(img_lines.len() + 4);
        out.push(top);
        if proto == ImageProtocol::Kitty && !has_kitty_seq {
            // Non-PNG conversion failed and returned a text fallback line — frame it cleanly.
            for line in img_lines {
                let clipped = crate::session_picker::clipped_ellipsis(&line, fit_inner_w);
                out.push(format!(
                    "{} {} {}",
                    border_fg("│"),
                    pad_to_width(&clipped, fit_inner_w),
                    border_fg("│")
                ));
            }
        } else {
            let rows = img_lines.len();
            out.extend(img_lines);
            if proto == ImageProtocol::Iterm2 && rows > 1 {
                out.push(String::new());
            }
        }
        out.push(format!(
            "{} {} {}",
            border_fg("│"),
            pad_to_width(&styled_hint, fit_inner_w),
            border_fg("│")
        ));
        out.push(bottom);
        return out;
    }

    let style_hint = |hint: &str| match &opts.real_path {
        Some(real) => file_hyperlink(real, &crate::canvas::muted(hint), opts.capabilities.hyperlinks),
        None => crate::canvas::muted(hint),
    };

    // 24-bit Unicode half-block fallback for truecolor terminals without Kitty/iTerm2.
    if opts.show_images && opts.capabilities.true_color {
        let owned;
        let bytes = match raw_bytes {
            Some(b) => b,
            None => {
                owned = crate::image::decode_image_data(base64_data);
                &owned
            }
        };
        if let Some(rgba) = decode_rgba(bytes) {
            let hb_lines = render_half_block(
                &rgba,
                inner_w,
                opts.max_height_cells.min(14),
                crate::canvas::image_backdrop_rgb(),
            );
            return frame_card(&label, &hb_lines, true, &hint_plain, style_hint, inner_w);
        }
    }

    // Text-only framed fallback.
    let fb_label = opts.display_path.as_deref().unwrap_or(&label);
    let fb = crate::session_picker::clipped_ellipsis(
        &format!("[Image: {}]", sanitize_label(fb_label)),
        inner_w,
    );
    frame_card(&label, &[fb], false, &hint_plain, style_hint, inner_w)
}

/// Frame `body` rows in a `╭─ title ─╮ … │ caption │ ╰──╯` card that shrinks to
/// its widest row, caption, or title (never wider than `max_inner + 4`
/// columns). `center` centres body rows such as half-block thumbnails.
fn frame_card(
    label: &str,
    body: &[String],
    center: bool,
    hint_plain: &str,
    style_hint: impl Fn(&str) -> String,
    max_inner: usize,
) -> Vec<String> {
    let vw = crate::width::visible_width;
    let body_w = body.iter().map(|l| vw(l)).max().unwrap_or(0);
    let mut inner = body_w
        .max(vw(hint_plain))
        .max(vw(label) + 2)
        .min(max_inner)
        .max(4);
    // An odd leftover can't split evenly; widen by one so centred rows sit
    // with equal margins.
    if center && (inner - body_w.min(inner)) % 2 == 1 && inner < max_inner {
        inner += 1;
    }
    let title = crate::session_picker::clipped_ellipsis(label, inner - 2);
    let top_fill = inner + 4 - 5 - vw(&title);
    let mut out = Vec::with_capacity(body.len() + 3);
    out.push(format!(
        "{}{}{}",
        border_fg("╭─ "),
        border_fg(&title),
        border_fg(&format!(" {}╮", "─".repeat(top_fill)))
    ));
    let row = |content: &str| format!("{} {} {}", border_fg("│"), content, border_fg("│"));
    for line in body {
        let left = if center { inner.saturating_sub(vw(line)) / 2 } else { 0 };
        out.push(row(&pad_to_width(&format!("{}{line}", " ".repeat(left)), inner)));
    }
    let hint = crate::session_picker::clipped_ellipsis(hint_plain, inner);
    out.push(row(&pad_to_width(&style_hint(&hint), inner)));
    out.push(border_fg(&format!("╰{}╯", "─".repeat(inner + 2))));
    out
}

/// Render a framed inline card for a local image file vetted against `allowed_roots`.
pub fn render_local_image_card(
    cwd: &Path,
    file_path: &str,
    allowed_roots: &[PathBuf],
    identity: &str,
    width: usize,
    fullscreen: bool,
    show_images: bool,
) -> Option<(Vec<String>, PathBuf)> {
    let validated = validate_local_image(cwd, file_path, allowed_roots).ok()?;
    let opts = ImageCardOptions::for_path(
        identity,
        file_path,
        Some(validated.real_path.clone()),
        width,
        fullscreen,
        show_images,
    );
    let lines = render_image_card_from_bytes(&validated.data, validated.mime.as_str(), &opts);
    Some((lines, validated.real_path))
}

/// Rendered side-by-side contact sheet and the ordered panel file paths (for click-to-open).
pub struct RenderedImageGrid {
    pub lines: Vec<String>,
    pub panel_paths: Vec<PathBuf>,
    pub columns: usize,
    pub rows: usize,
}

/// Render 1..N vetted local images as a framed contact sheet.
/// - Single image delegates directly to [`render_local_image_card`].
/// - Multi-image (2..N) composites into one side-by-side PNG for Kitty/iTerm2,
///   or a 24-bit half-block color grid on truecolor terminals without graphics.
pub fn render_image_grid_card(
    cwd: &Path,
    paths: &[String],
    allowed_roots: &[PathBuf],
    label: Option<&str>,
    identity: &str,
    width: usize,
    fullscreen: bool,
    show_images: bool,
) -> Option<RenderedImageGrid> {
    if paths.is_empty() {
        return None;
    }
    if paths.len() == 1 {
        let (lines, real_path) = render_local_image_card(
            cwd,
            &paths[0],
            allowed_roots,
            identity,
            width,
            fullscreen,
            show_images,
        )?;
        return Some(RenderedImageGrid {
            lines,
            panel_paths: vec![real_path],
            columns: 1,
            rows: 1,
        });
    }

    let mut valid = Vec::new();
    for p in paths {
        if let Ok(v) = validate_local_image(cwd, p, allowed_roots) {
            let decoded = decode_rgba(&v.data);
            valid.push((p.clone(), v, decoded));
        }
    }
    if valid.is_empty() {
        return None;
    }

    let mut caps = get_capabilities();
    if fullscreen && caps.images == Some(ImageProtocol::Iterm2) {
        caps.images = None;
    }

    let grid_entries: Vec<_> = valid
        .iter()
        .filter_map(|(_, v, dec)| dec.as_ref().map(|img| (v.real_path.clone(), img.clone())))
        .collect();
    let decoded_imgs: Vec<_> = grid_entries.iter().map(|(_, img)| img.clone()).collect();
    let composed = if show_images && (caps.images.is_some() || caps.true_color) {
        compose_image_grid(&decoded_imgs, GridOptions::default())
    } else {
        None
    };

    let max_w = 76_usize;
    let max_h = 20_usize;
    let box_w = width.min(max_w + 4).max(12);
    let inner_w = box_w.saturating_sub(4).max(8);

    let title_raw = label
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{} images", valid.len()));
    let title = crate::session_picker::clipped_ellipsis(&sanitize_label(&title_raw), inner_w.saturating_sub(2).max(1));
    let top_fill = box_w.saturating_sub(5 + crate::width::visible_width(&title));
    let top = format!(
        "{}{}{}",
        border_fg("╭─ "),
        border_fg(&title),
        border_fg(&format!(" {}╮", "─".repeat(top_fill)))
    );
    let hint_plain = if !is_ssh_session() {
        "Click a panel to open full size".to_owned()
    } else {
        paths.join(", ")
    };
    let hint_trim = crate::session_picker::clipped_ellipsis(&hint_plain, inner_w);
    let bottom = border_fg(&format!("╰{}╯", "─".repeat(box_w.saturating_sub(2))));

    if let Some(grid) = composed {
        let panel_paths: Vec<PathBuf> = grid_entries.into_iter().map(|(p, _)| p).collect();
        if let Some(proto) = caps.images.filter(|p| p.available_in(fullscreen)) {
            let b64 = base64::engine::general_purpose::STANDARD.encode(&grid.png);
            let img_lines = render_tool_image(
                identity,
                &b64,
                "image/png",
                inner_w + 2,
                Some((max_w.min(inner_w + 2)) as f64),
                proto,
            );
            let mut out = Vec::with_capacity(img_lines.len() + 4);
            out.push(top);
            let rows = img_lines.len();
            out.extend(img_lines);
            if proto == ImageProtocol::Iterm2 && rows > 1 {
                out.push(String::new());
            }
            out.push(format!(
                "{} {} {}",
                border_fg("│"),
                pad_to_width(&crate::canvas::muted(&hint_trim), inner_w),
                border_fg("│")
            ));
            out.push(bottom);
            return Some(RenderedImageGrid {
                lines: out,
                panel_paths,
                columns: grid.columns,
                rows: grid.rows,
            });
        }
        if caps.true_color {
            let hb = render_half_block(&grid.image, inner_w, max_h.min(14), crate::canvas::image_backdrop_rgb());
            let mut out = Vec::with_capacity(hb.len() + 3);
            out.push(top);
            for line in hb {
                out.push(format!(
                    "{} {} {}",
                    border_fg("│"),
                    pad_to_width(&line, inner_w),
                    border_fg("│")
                ));
            }
            out.push(format!(
                "{} {} {}",
                border_fg("│"),
                pad_to_width(&crate::canvas::muted(&hint_trim), inner_w),
                border_fg("│")
            ));
            out.push(bottom);
            return Some(RenderedImageGrid {
                lines: out,
                panel_paths,
                columns: grid.columns,
                rows: grid.rows,
            });
        }
    }

    let summary = valid
        .iter()
        .enumerate()
        .map(|(i, (p, _, _))| format!("[{}] {}", i + 1, sanitize_label(p)))
        .collect::<Vec<_>>()
        .join("  ");
    let sum_trim = crate::session_picker::clipped_ellipsis(&summary, inner_w);
    let panel_paths: Vec<PathBuf> = valid.into_iter().map(|(_, v, _)| v.real_path).collect();
    let cols = panel_paths.len();
    Some(RenderedImageGrid {
        lines: vec![
            top,
            format!(
                "{} {} {}",
                border_fg("│"),
                pad_to_width(&sum_trim, inner_w),
                border_fg("│")
            ),
            format!(
                "{} {} {}",
                border_fg("│"),
                pad_to_width(&crate::canvas::muted(&hint_trim), inner_w),
                border_fg("│")
            ),
            bottom,
        ],
        panel_paths,
        columns: cols,
        rows: 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image_codec::{Rgba, RgbaImage};

    fn sample_png() -> Vec<u8> {
        let img = RgbaImage::from_pixel(16, 16, Rgba([40, 160, 240, 255]));
        crate::image::encode_png(&img).expect("encode png")
    }

    #[test]
    fn sniff_detects_magic_bytes_and_rejects_text() {
        assert_eq!(sniff_image_mime(&sample_png()), Some(ImageMime::Png));
        assert_eq!(sniff_image_mime(b"\xff\xd8\xff\xe0hello"), Some(ImageMime::Jpeg));
        assert_eq!(sniff_image_mime(b"RIFF\x00\x00\x00\x00WEBP"), Some(ImageMime::Webp));
        assert_eq!(sniff_image_mime(b"GIF89a"), Some(ImageMime::Gif));
        assert_eq!(sniff_image_mime(b"not an image"), None);
    }

    #[test]
    fn validate_local_image_enforces_root_boundary() {
        let dir = std::env::temp_dir().join(format!("typo-img-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let img_path = dir.join("shot.png");
        fs::write(&img_path, sample_png()).unwrap();

        let ok = validate_local_image(&dir, "shot.png", &[]).expect("valid image");
        assert_eq!(ok.mime, ImageMime::Png);

        let escape = validate_local_image(&dir, "../etc/passwd", &[]);
        assert_eq!(escape.unwrap_err(), ImageValidationError::OutsideAllowedRoots);

        let fake = dir.join("fake.png");
        fs::write(&fake, b"plain text").unwrap();
        assert_eq!(
            validate_local_image(&dir, "fake.png", &[]).unwrap_err(),
            ImageValidationError::NotAnImage
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn card_renders_half_block_when_truecolor_without_graphics() {
        let png = sample_png();
        let opts = ImageCardOptions {
            label: "demo.png".into(),
            display_path: Some("demo.png".into()),
            real_path: None,
            identity: "test:0".into(),
            show_images: true,
            max_width_cells: 24,
            max_height_cells: 10,
            width: 40,
            fullscreen: false,
            capabilities: Capabilities {
                images: None,
                true_color: true,
                hyperlinks: false,
            },
        };
        let lines = render_image_card_from_bytes(&png, "image/png", &opts);
        assert!(lines.first().unwrap().contains("╭─ demo.png"));
        assert!(lines.iter().any(|l| l.contains('\u{2580}')));
        assert!(lines.last().unwrap().contains("╰"));
    }

    #[test]
    fn half_block_card_shrinks_to_fit_and_centres_narrow_images() {
        let tall = RgbaImage::from_pixel(8, 32, Rgba([200, 80, 40, 255]));
        let png = crate::image::encode_png(&tall).expect("encode png");
        let opts = ImageCardOptions {
            label: "tall.png".into(),
            display_path: Some("images/tall.png".into()),
            real_path: None,
            identity: "test-tall:0".into(),
            show_images: true,
            max_width_cells: 56,
            max_height_cells: 24,
            width: 95,
            fullscreen: false,
            capabilities: Capabilities {
                images: None,
                true_color: true,
                hyperlinks: false,
            },
        };
        let lines = render_image_card_from_bytes(&png, "image/png", &opts);
        let widths: Vec<_> = lines.iter().map(|l| crate::width::visible_width(l)).collect();
        assert!(widths.iter().all(|w| *w == widths[0]), "ragged card: {widths:?}");
        // Narrow image: the frame fits the caption (plus at most one column
        // to centre evenly), not the 60-column maximum.
        let caption = "image/png · 8×32";
        let caption_box = crate::width::visible_width(caption) + 4;
        assert!((caption_box..=caption_box + 1).contains(&widths[0]), "{widths:?}");
        assert!(lines[lines.len() - 2].contains(caption));
        assert!(!lines.iter().any(|l| l.contains("images/tall.png")));
        let row = crate::interactive::strip_ansi_and_controls(&lines[1], false);
        let inner = &row["│ ".len()..row.len() - " │".len()];
        let left = inner.chars().take_while(|c| *c == ' ').count();
        let right = inner.chars().rev().take_while(|c| *c == ' ').count();
        assert_eq!(left, right, "image not centred");
    }

    #[test]
    fn card_renders_kitty_with_tight_box_and_empty_reserved_rows() {
        let png = sample_png();
        let opts = ImageCardOptions {
            label: "kitty.png".into(),
            display_path: Some("kitty.png".into()),
            real_path: None,
            identity: "test-kitty:0".into(),
            show_images: true,
            max_width_cells: 40,
            max_height_cells: 16,
            width: 80,
            fullscreen: true,
            capabilities: Capabilities {
                images: Some(ImageProtocol::Kitty),
                true_color: true,
                hyperlinks: true,
            },
        };
        let lines = render_image_card_from_bytes(&png, "image/png", &opts);
        assert!(lines[0].contains("╭─ kitty.png"));
        assert!(lines[1].contains("\x1b_G"));
        assert!(lines.last().unwrap().contains("╰"));
    }
}
