//! Terminal image protocols and capability detection from Pi 1.0.0
//! (`packages/tui/src/terminal-image.ts` and
//! `packages/tui/src/components/image.ts`).
//!
//! The transcript and the extension host use the negotiated protocol and
//! cell dimensions to render tool output. The test adapter also exercises
//! the placement and cropping functions from the pinned upstream suite.
#![allow(dead_code)]

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{LazyLock, Mutex};

use json::JsonValue;

const KITTY_PREFIX: &str = "\x1b_G";
const ITERM2_PREFIX: &str = "\x1b]1337;File=";
const KITTY_CHUNK_SIZE: usize = 4096;
const KITTY_METADATA_LIMIT: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageProtocol {
    Kitty,
    Iterm2,
}

impl ImageProtocol {
    /// Stored setting (highest precedence), then `PI_IMAGE_PROTOCOL`, then
    /// environment detection. This keeps the `imageProtocol` snapshot on
    /// `Agent` in sync with the capability cache used by the renderer.
    pub(crate) fn detect(setting: &JsonValue) -> Option<Self> {
        let mut capabilities = detect_capabilities();
        if let Some(images) = terminal_images_override(setting) {
            capabilities.images = images;
        }
        capabilities.images
    }

    /// Official Pi hides iTerm2 images in the alternate-screen TUI and keeps
    /// Kitty placements; regular mode supports both.
    pub(crate) fn available_in(self, fullscreen: bool) -> bool {
        !fullscreen || self == Self::Kitty
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Kitty => "kitty",
            Self::Iterm2 => "iterm2",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    pub images: Option<ImageProtocol>,
    pub true_color: bool,
    pub hyperlinks: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellDimensions {
    pub width_px: f64,
    pub height_px: f64,
}

impl Default for CellDimensions {
    fn default() -> Self {
        Self {
            width_px: 9.0,
            height_px: 18.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageDimensions {
    pub width_px: f64,
    pub height_px: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ImageRenderOptions {
    pub max_width_cells: Option<f64>,
    pub max_height_cells: Option<f64>,
    pub preserve_aspect_ratio: Option<bool>,
    /// Kitty image ID. If provided, reuses/replaces an existing image.
    pub image_id: Option<u64>,
    /// Whether Kitty should apply its default cursor movement after placement.
    pub move_cursor: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageCellSize {
    pub columns: f64,
    pub rows: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KittyImageMetadata {
    pub image_id: u64,
    pub columns: f64,
    pub rows: f64,
    pub width_px: f64,
    pub height_px: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KittyImagePlacement {
    pub image_id: u64,
    pub transmission_generation: u64,
    pub transmission_bytes: usize,
    pub estimated_decoded_bytes: f64,
    pub sequence: String,
    pub replacement_line: String,
}

pub struct RenderedImage {
    pub sequence: String,
    pub columns: f64,
    pub rows: f64,
    pub image_id: Option<u64>,
}

#[derive(Clone, Copy, Default)]
struct CapabilityOverrides {
    images: Option<Option<ImageProtocol>>,
    true_color: Option<bool>,
    hyperlinks: Option<bool>,
}

#[derive(Clone)]
struct RegisteredKittyImageMetadata {
    metadata: KittyImageMetadata,
    transmission_generation: u64,
}

#[derive(Default)]
struct KittyRegistry {
    metadata: HashMap<u64, RegisteredKittyImageMetadata>,
    order: Vec<u64>,
    generation: u64,
}

#[derive(Default)]
struct CapabilityState {
    cached: Option<Capabilities>,
    overrides: CapabilityOverrides,
}

static CAPABILITY_STATE: LazyLock<Mutex<CapabilityState>> =
    LazyLock::new(|| Mutex::new(CapabilityState::default()));
static CELL_DIMENSIONS: LazyLock<Mutex<CellDimensions>> =
    LazyLock::new(|| Mutex::new(CellDimensions::default()));
static KITTY_REGISTRY: LazyLock<Mutex<KittyRegistry>> =
    LazyLock::new(|| Mutex::new(KittyRegistry::default()));

/// Image IDs and rendered lines survive transcript re-renders (and therefore
/// repeated Kitty repaints) for one terminal lifetime. Pi's `Image` component
/// allocates an ID once and keeps it until the TUI is disposed; this cache is
/// the equivalent for a stateless transcript renderer. `reset_image_lifecycle`
/// clears it when Pi would mount a fresh component tree (startup, mode switch,
/// and the regular-screen transcript printed on exit).
#[derive(Default)]
struct ImageLifecycle {
    ids: HashMap<String, u64>,
    id_order: Vec<String>,
    renders: HashMap<ImageRenderCacheKey, Vec<String>>,
    render_order: Vec<ImageRenderCacheKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ImageRenderCacheKey {
    identity: String,
    width: usize,
    protocol: u8,
    mime: String,
    data_hash: u64,
    data_len: usize,
    max_width_cells: u64,
}

static IMAGE_LIFECYCLE: LazyLock<Mutex<ImageLifecycle>> =
    LazyLock::new(|| Mutex::new(ImageLifecycle::default()));

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

/// Environment access, injectable so the upstream-suite adapter can replay
/// Pi's `withEnv()` cases without mutating the process environment (which is
/// `unsafe` in edition 2024).
pub type EnvLookup<'a> = &'a dyn Fn(&str) -> Option<String>;

/// Reads the real process environment.
fn process_env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

fn env_nonempty<'a>(env: EnvLookup<'a>, name: &str) -> Option<String> {
    env(name).filter(|value| !value.is_empty())
}

fn parse_boolean_override(value: Option<&str>) -> Option<bool> {
    match value {
        Some("1") => Some(true),
        Some("0") => Some(false),
        _ => None,
    }
}

/// Checks whether the attached tmux client forwards OSC 8 hyperlinks.
/// tmux only re-emits them when `client_termfeatures` lists `hyperlinks`.
fn probe_tmux_hyperlinks() -> bool {
    let mut child = match std::process::Command::new("tmux")
        .args(["display-message", "-p", "#{client_termfeatures}"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(_) => return false,
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(250);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) | Err(_) => return false,
            Ok(None) if std::time::Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(5)),
        }
    }
    let mut output = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        use std::io::Read;
        if stdout.read_to_string(&mut output).is_err() {
            return false;
        }
    }
    output
        .split(',')
        .map(str::trim)
        .any(|feature| feature == "hyperlinks")
}

fn detect_capabilities_from_environment(
    env: EnvLookup<'_>,
    tmux_forwards_hyperlink: &dyn Fn() -> bool,
) -> Capabilities {
    let term_program = env("TERM_PROGRAM").unwrap_or_default().to_lowercase();
    let terminal_emulator = env("TERMINAL_EMULATOR").unwrap_or_default().to_lowercase();
    let term = env("TERM").unwrap_or_default().to_lowercase();
    let color_term = env("COLORTERM").unwrap_or_default().to_lowercase();
    let has_true_color_hint =
        color_term == "truecolor" || color_term == "24bit" || term.ends_with("-direct")
            // SSH passes TERM on, but not COLORTERM.
            || ["kitty", "alacritty", "foot"].iter().any(|name| term.contains(name));

    // Image protocols are unreliable through tmux, so leave `images` unset.
    if env_nonempty(env, "TMUX").is_some() || term.starts_with("tmux") {
        return Capabilities {
            images: None,
            true_color: has_true_color_hint,
            hyperlinks: tmux_forwards_hyperlink(),
        };
    }

    // screen does not forward OSC 8 hyperlinks.
    if term.starts_with("screen") {
        return Capabilities {
            images: None,
            true_color: has_true_color_hint,
            hyperlinks: false,
        };
    }

    let kitty = Capabilities {
        images: Some(ImageProtocol::Kitty),
        true_color: true,
        hyperlinks: true,
    };
    if env_nonempty(env, "KITTY_WINDOW_ID").is_some() || term_program == "kitty" {
        return kitty;
    }
    if term_program == "ghostty"
        || term.contains("ghostty")
        || env_nonempty(env, "GHOSTTY_RESOURCES_DIR").is_some()
    {
        return kitty;
    }
    if env_nonempty(env, "WEZTERM_PANE").is_some() || term_program == "wezterm" {
        return kitty;
    }
    // Warp supports the Kitty graphics protocol and OSC 8 hyperlinks.
    if term_program == "warpterminal"
        || env_nonempty(env, "WARP_SESSION_ID").is_some()
        || env_nonempty(env, "WARP_TERMINAL_SESSION_UUID").is_some()
    {
        return kitty;
    }
    if env_nonempty(env, "ITERM_SESSION_ID").is_some() || term_program == "iterm.app" {
        return Capabilities {
            images: Some(ImageProtocol::Iterm2),
            true_color: true,
            hyperlinks: true,
        };
    }
    if env_nonempty(env, "WT_SESSION").is_some() {
        return Capabilities {
            images: None,
            true_color: true,
            hyperlinks: true,
        };
    }
    if matches!(term_program.as_str(), "alacritty" | "vscode" | "zed") {
        return Capabilities {
            images: None,
            true_color: true,
            hyperlinks: true,
        };
    }
    if terminal_emulator == "jetbrains-jediterm" {
        return Capabilities {
            images: None,
            true_color: true,
            hyperlinks: false,
        };
    }
    // Windows consoles support truecolor even when WT_SESSION is absent.
    if cfg!(windows) {
        return Capabilities {
            images: None,
            true_color: true,
            hyperlinks: false,
        };
    }
    // Unknown terminal: be conservative about OSC 8.
    Capabilities {
        images: None,
        true_color: has_true_color_hint,
        hyperlinks: false,
    }
}

/// Pi `detectCapabilities`, reading capabilities and overrides from `env`.
/// `probe` is `None` when the caller wants the real tmux probe.
pub fn detect_capabilities_in(
    env: EnvLookup<'_>,
    probe: Option<&dyn Fn() -> bool>,
) -> Capabilities {
    let hyperlinks = parse_boolean_override(env("PI_HYPERLINKS").as_deref());
    let detected = match hyperlinks {
        Some(override_value) => detect_capabilities_from_environment(env, &|| override_value),
        None => detect_capabilities_from_environment(env, probe.unwrap_or(&probe_tmux_hyperlinks)),
    };
    let image_protocol = env("PI_IMAGE_PROTOCOL").unwrap_or_default().to_lowercase();
    let images = match image_protocol.as_str() {
        "kitty" => Some(Some(ImageProtocol::Kitty)),
        "iterm2" => Some(Some(ImageProtocol::Iterm2)),
        "none" | "0" => Some(None),
        _ => None,
    };
    let true_color = parse_boolean_override(env("PI_TRUE_COLOR").as_deref());
    Capabilities {
        images: images.unwrap_or(detected.images),
        true_color: true_color.unwrap_or(detected.true_color),
        hyperlinks: hyperlinks.unwrap_or(detected.hyperlinks),
    }
}

/// Pi `detectCapabilities` with a caller-provided tmux forwarding probe.
pub fn detect_capabilities_with(tmux_forwards_hyperlink: &dyn Fn() -> bool) -> Capabilities {
    detect_capabilities_in(&process_env, Some(tmux_forwards_hyperlink))
}

/// Pi `detectCapabilities` with the real tmux probe.
pub fn detect_capabilities() -> Capabilities {
    detect_capabilities_in(&process_env, None)
}

pub fn get_capabilities_in(env: EnvLookup<'_>, probe: Option<&dyn Fn() -> bool>) -> Capabilities {
    let overrides = {
        let state = lock(&CAPABILITY_STATE);
        if let Some(cached) = state.cached {
            return cached;
        }
        state.overrides
    };
    let detected = match overrides.hyperlinks {
        Some(hyperlinks) => detect_capabilities_in(env, Some(&|| hyperlinks)),
        None => detect_capabilities_in(env, probe),
    };
    let capabilities = Capabilities {
        images: overrides.images.unwrap_or(detected.images),
        true_color: overrides.true_color.unwrap_or(detected.true_color),
        hyperlinks: overrides.hyperlinks.unwrap_or(detected.hyperlinks),
    };
    let mut state = lock(&CAPABILITY_STATE);
    if state.cached.is_none() {
        state.cached = Some(capabilities);
    }
    state.cached.unwrap_or(capabilities)
}

pub fn get_capabilities() -> Capabilities {
    get_capabilities_in(&process_env, None)
}

/// Stored `terminal.images` overrides. Pi accepts only the two protocol names
/// or `false`; `true` and unknown strings leave auto-detection in charge.
fn terminal_images_override(setting: &JsonValue) -> Option<Option<ImageProtocol>> {
    if setting == false {
        return Some(None);
    }
    match setting.as_str() {
        Some("kitty") => Some(Some(ImageProtocol::Kitty)),
        Some("iterm2") => Some(Some(ImageProtocol::Iterm2)),
        _ => None,
    }
}

/// Apply Pi's stored `terminal.images/trueColor/hyperlinks` overrides. Called
/// before extensions initialize and before `Agent` snapshots its settings, so
/// the native renderer and the extension host agree on one capability set.
pub(crate) fn configure_from_settings(terminal: &JsonValue) {
    let images = terminal_images_override(&terminal["images"]);
    let true_color = terminal["trueColor"].as_bool();
    let hyperlinks = terminal["hyperlinks"].as_bool();
    set_capability_overrides(images, true_color, hyperlinks);
}

/// Capabilities visible to the active TUI layout. Pi drops iTerm2 images
/// while the alternate screen owns the terminal, and restores them when the
/// inline layout resumes.
pub(crate) fn effective_capabilities(fullscreen: bool) -> Capabilities {
    let mut capabilities = get_capabilities();
    if fullscreen && capabilities.images == Some(ImageProtocol::Iterm2) {
        capabilities.images = None;
    }
    capabilities
}

pub(crate) fn capabilities_json(capabilities: Capabilities) -> JsonValue {
    json::object! {
        images: match capabilities.images {
            Some(ImageProtocol::Kitty) => JsonValue::from("kitty"),
            Some(ImageProtocol::Iterm2) => JsonValue::from("iterm2"),
            None => JsonValue::Null,
        },
        trueColor: capabilities.true_color,
        hyperlinks: capabilities.hyperlinks,
    }
}

pub fn reset_capabilities_cache() {
    lock(&CAPABILITY_STATE).cached = None;
}

/// Overrides the cached capabilities, for callers that already negotiated them.
pub fn set_capabilities(capabilities: Capabilities) {
    lock(&CAPABILITY_STATE).cached = Some(capabilities);
}

/// Override selected auto-detected capabilities.
pub fn set_capability_overrides(
    images: Option<Option<ImageProtocol>>,
    true_color: Option<bool>,
    hyperlinks: Option<bool>,
) {
    let mut state = lock(&CAPABILITY_STATE);
    let current = state.overrides;
    if current.images == images
        && current.true_color == true_color
        && current.hyperlinks == hyperlinks
    {
        return;
    }
    state.overrides = CapabilityOverrides {
        images,
        true_color,
        hyperlinks,
    };
    state.cached = None;
}

pub fn get_cell_dimensions() -> CellDimensions {
    *lock(&CELL_DIMENSIONS)
}

pub fn set_cell_dimensions(dimensions: CellDimensions) {
    *lock(&CELL_DIMENSIONS) = dimensions;
}

pub fn is_image_line(line: &str) -> bool {
    line.starts_with(KITTY_PREFIX)
        || line.starts_with(ITERM2_PREFIX)
        || line.contains(KITTY_PREFIX)
        || line.contains(ITERM2_PREFIX)
}

/// Random image ID in `[1, 0xffffffff]`, avoiding collisions the way Pi's
/// `allocateImageId` does.
pub fn allocate_image_id() -> u64 {
    let mut bytes = [0_u8; 4];
    if getrandom::getrandom(&mut bytes).is_err() {
        return 1;
    }
    u64::from(u32::from_ne_bytes(bytes)) % 0xffff_fffe + 1
}

/// Stable Kitty ID for one logical image (a tool result plus its image index).
/// Identical bytes in different messages deliberately get different IDs.
pub fn stable_image_id(identity: &str) -> u64 {
    let mut lifecycle = lock(&IMAGE_LIFECYCLE);
    if let Some(id) = lifecycle.ids.get(identity) {
        return *id;
    }
    let id = allocate_image_id();
    lifecycle.ids.insert(identity.to_owned(), id);
    lifecycle.id_order.push(identity.to_owned());
    while lifecycle.id_order.len() > 4096 {
        let oldest = lifecycle.id_order.remove(0);
        lifecycle.ids.remove(&oldest);
        // A rendered line embeds the ID it was generated with. Drop those
        // entries too so a later render cannot replay an evicted ID.
        lifecycle.renders.retain(|key, _| key.identity != oldest);
        lifecycle.render_order.retain(|key| key.identity != oldest);
    }
    id
}

/// Drop image IDs and rendered lines, as when Pi disposes and re-mounts its
/// image components. The next render allocates new IDs.
pub fn reset_image_lifecycle() {
    *lock(&IMAGE_LIFECYCLE) = ImageLifecycle::default();
}

static UPLOADS_LOST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Entering the alternate screen makes the terminal drop the images it held.
pub(crate) fn uploads_lost() {
    UPLOADS_LOST.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// Changes each time uploaded images were lost.
pub(crate) fn uploads_epoch() -> u64 {
    UPLOADS_LOST.load(std::sync::atomic::Ordering::Relaxed)
}

fn data_hash(data: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    data.hash(&mut hasher);
    hasher.finish()
}

/// Render one tool-result image with identity-stable Kitty IDs, caching the
/// encoded lines per width exactly like Pi's `Image.render(width)` cache.
/// Kitty only carries PNG, so supported non-PNG inputs are converted first.
pub fn render_tool_image(
    identity: &str,
    base64_data: &str,
    mime_type: &str,
    width: usize,
    max_width_cells: Option<f64>,
    protocol: ImageProtocol,
) -> Vec<String> {
    let cache_key = ImageRenderCacheKey {
        identity: identity.to_owned(),
        width,
        protocol: match protocol {
            ImageProtocol::Kitty => 1,
            ImageProtocol::Iterm2 => 2,
        },
        mime: mime_type.to_owned(),
        data_hash: data_hash(base64_data),
        data_len: base64_data.len(),
        max_width_cells: max_width_cells.unwrap_or(0.0).to_bits(),
    };
    if let Some(lines) = lock(&IMAGE_LIFECYCLE).renders.get(&cache_key).cloned() {
        return lines;
    }

    let mut data = base64_data.to_owned();
    let mut mime = mime_type.to_owned();
    let mut dimensions = get_image_dimensions(base64_data, mime_type);
    if protocol == ImageProtocol::Kitty && mime_type != "image/png" {
        match convert_to_png(base64_data, mime_type) {
            Some((converted, converted_dimensions)) => {
                data = converted;
                mime = "image/png".to_owned();
                dimensions = Some(converted_dimensions);
            }
            None => {
                let fallback = image_fallback(mime_type, dimensions, None);
                let lines = vec![crate::footer::truncate(&fallback, width.max(1), "...")];
                let mut lifecycle = lock(&IMAGE_LIFECYCLE);
                lifecycle.renders.insert(cache_key.clone(), lines.clone());
                lifecycle.render_order.push(cache_key);
                trim_render_cache(&mut lifecycle);
                return lines;
            }
        }
    }

    let image_id = (protocol == ImageProtocol::Kitty).then(|| stable_image_id(identity));
    let mut image = Image::new(
        data,
        mime,
        ImageTheme::new(|text| text.to_owned()),
        ImageOptions {
            max_width_cells,
            image_id,
            ..ImageOptions::default()
        },
        dimensions,
    );
    let lines = image.render_for(Some(protocol), width);
    let mut lifecycle = lock(&IMAGE_LIFECYCLE);
    lifecycle.renders.insert(cache_key.clone(), lines.clone());
    lifecycle.render_order.push(cache_key);
    trim_render_cache(&mut lifecycle);
    lines
}

fn trim_render_cache(lifecycle: &mut ImageLifecycle) {
    while lifecycle.render_order.len() > 1024 {
        let oldest = lifecycle.render_order.remove(0);
        lifecycle.renders.remove(&oldest);
    }
}

/// Convert a supported non-PNG image to PNG, applying EXIF orientation the way
/// Pi's Photon-backed `convertToPng` does. Returns the PNG payload and its
/// dimensions.
pub fn convert_to_png(base64_data: &str, mime_type: &str) -> Option<(String, ImageDimensions)> {
    if mime_type == "image/png" {
        return get_image_dimensions(base64_data, mime_type)
            .map(|dimensions| (base64_data.to_owned(), dimensions));
    }
    let bytes = crate::image::decode_image_data(base64_data);
    let decoded = image_codec::load_from_memory(&bytes).ok()?;
    let orientation = crate::image::exif_orientation(&bytes).unwrap_or(1);
    let pixels = crate::image::orient(decoded.into_rgba8(), orientation);
    let png = crate::image::encode_png(&pixels)?;
    use base64::Engine;
    let encoded = base64::engine::general_purpose::STANDARD.encode(png);
    let dimensions = ImageDimensions {
        width_px: f64::from(pixels.width()),
        height_px: f64::from(pixels.height()),
    };
    Some((encoded, dimensions))
}

pub fn encode_kitty(
    base64_data: &str,
    columns: Option<f64>,
    rows: Option<f64>,
    image_id: Option<u64>,
    move_cursor: Option<bool>,
) -> String {
    let mut params = vec!["a=T".to_owned(), "f=100".to_owned(), "q=2".to_owned()];
    if move_cursor == Some(false) {
        params.push("C=1".to_owned());
    }
    // Pi checks `if (options.columns)`, so zero is omitted.
    if let Some(columns) = columns.filter(|value| *value != 0.0) {
        params.push(format!("c={columns}"));
    }
    if let Some(rows) = rows.filter(|value| *value != 0.0) {
        params.push(format!("r={rows}"));
    }
    if let Some(image_id) = image_id.filter(|value| *value != 0) {
        params.push(format!("i={image_id}"));
    }
    let controls = params.join(",");
    if base64_data.len() <= KITTY_CHUNK_SIZE {
        return format!("\x1b_G{controls};{base64_data}\x1b\\");
    }
    let mut chunks = Vec::new();
    let mut offset = 0;
    let mut first = true;
    while offset < base64_data.len() {
        let end = (offset + KITTY_CHUNK_SIZE).min(base64_data.len());
        let chunk = &base64_data[offset..end];
        let last = offset + KITTY_CHUNK_SIZE >= base64_data.len();
        if first {
            chunks.push(format!("\x1b_G{controls},m=1;{chunk}\x1b\\"));
            first = false;
        } else if last {
            chunks.push(format!("\x1b_Gm=0;{chunk}\x1b\\"));
        } else {
            chunks.push(format!("\x1b_Gm=1;{chunk}\x1b\\"));
        }
        offset += KITTY_CHUNK_SIZE;
    }
    chunks.concat()
}

/// Delete a Kitty graphics image by ID, freeing its data.
pub fn delete_kitty_image(image_id: u64) -> String {
    format!("\x1b_Ga=d,d=I,i={image_id},q=2\x1b\\")
}

/// Delete all visible Kitty graphics images, freeing their data.
pub fn delete_all_kitty_images() -> String {
    "\x1b_Ga=d,d=A,q=2\x1b\\".to_owned()
}

/// Delete all visible Kitty placements while retaining uploaded image data.
pub fn delete_all_kitty_placements() -> String {
    "\x1b_Ga=d,d=a,q=2\x1b\\".to_owned()
}

/// Decoded byte length matching Node's `Buffer.byteLength(data, "base64")`.
fn decoded_base64_len(data: &str) -> usize {
    let mut symbols = 0;
    for byte in data.bytes() {
        if matches!(byte, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'+' | b'/') {
            symbols += 1;
        }
    }
    let remainder = match symbols % 4 {
        2 => 1,
        3 => 2,
        _ => 0,
    };
    symbols / 4 * 3 + remainder
}

#[derive(Default)]
pub struct Iterm2Options {
    pub width: Option<String>,
    pub height: Option<String>,
    pub name: Option<String>,
    pub preserve_aspect_ratio: Option<bool>,
    pub inline: Option<bool>,
}

pub fn encode_iterm2(base64_data: &str, options: &Iterm2Options) -> String {
    let mut params = vec![
        format!(
            "inline={}",
            if options.inline.unwrap_or(true) { 1 } else { 0 }
        ),
        format!("size={}", decoded_base64_len(base64_data)),
    ];
    if let Some(width) = &options.width {
        params.push(format!("width={width}"));
    }
    if let Some(height) = &options.height {
        params.push(format!("height={height}"));
    }
    if let Some(name) = options.name.as_deref().filter(|name| !name.is_empty()) {
        use base64::Engine;
        let encoded = base64::engine::general_purpose::STANDARD.encode(name);
        params.push(format!("name={encoded}"));
    }
    if options.preserve_aspect_ratio == Some(false) {
        params.push("preserveAspectRatio=0".to_owned());
    }
    format!("\x1b]1337;File={}:{base64_data}\x07", params.join(";"))
}

pub fn register_kitty_image_metadata(metadata: KittyImageMetadata) {
    let mut registry = lock(&KITTY_REGISTRY);
    registry.generation += 1;
    let generation = registry.generation;
    if registry.metadata.remove(&metadata.image_id).is_some() {
        registry.order.retain(|id| *id != metadata.image_id);
    }
    registry.metadata.insert(
        metadata.image_id,
        RegisteredKittyImageMetadata {
            metadata,
            transmission_generation: generation,
        },
    );
    registry.order.push(metadata.image_id);
    if registry.metadata.len() > KITTY_METADATA_LIMIT
        && let Some(oldest) = registry.order.first().copied()
    {
        registry.metadata.remove(&oldest);
        registry.order.remove(0);
    }
}

/// First `\x1b_G<controls>;` control string in a line.
fn kitty_controls(line: &str) -> Option<(usize, &str)> {
    let start = line.find(KITTY_PREFIX)?;
    let controls_start = start + KITTY_PREFIX.len();
    let end = line[controls_start..].find(';')? + controls_start;
    Some((start, &line[controls_start..end]))
}

fn control_value<'a>(controls: &'a str, key: &str) -> Option<&'a str> {
    controls.split(',').find_map(|control| {
        let (name, value) = control.split_once('=')?;
        (name == key).then_some(value)
    })
}

fn registered_metadata(line: &str) -> Option<RegisteredKittyImageMetadata> {
    let (_, controls) = kitty_controls(line)?;
    let image_id: u64 = control_value(controls, "i")?.parse().ok()?;
    lock(&KITTY_REGISTRY).metadata.get(&image_id).cloned()
}

pub fn get_kitty_image_metadata(line: &str) -> Option<KittyImageMetadata> {
    registered_metadata(line).map(|registered| registered.metadata)
}

/// Build a placement-only command for an image line emitted by [`render_image`].
pub fn get_kitty_image_placement(line: &str) -> Option<KittyImagePlacement> {
    let metadata = registered_metadata(line)?;
    let (match_start, first_controls) = kitty_controls(line)?;
    let mut command_start = match_start;
    let mut command_controls = first_controls;
    let mut transmission_end;
    loop {
        let terminator = line[command_start + KITTY_PREFIX.len()..].find("\x1b\\")?
            + command_start
            + KITTY_PREFIX.len();
        transmission_end = terminator + 2;
        let continues = command_controls.split(',').any(|control| control == "m=1");
        if !continues {
            break;
        }
        command_start = transmission_end;
        if !line[command_start..].starts_with(KITTY_PREFIX) {
            return None;
        }
        let controls_start = command_start + KITTY_PREFIX.len();
        let controls_end = line[controls_start..].find(';')? + controls_start;
        command_controls = &line[controls_start..controls_end];
    }

    const PLACEMENT_KEYS: &[&str] = &[
        "i", "p", "x", "y", "w", "h", "X", "Y", "c", "r", "C", "U", "z", "P", "Q", "H", "V",
    ];
    let controls: Vec<&str> = first_controls
        .split(',')
        .filter(|control| {
            let key = control.split_once('=').map_or(*control, |(name, _)| name);
            PLACEMENT_KEYS.contains(&key)
        })
        .collect();
    let sequence = format!("\x1b_Ga=p,q=2,{}\x1b\\", controls.join(","));
    Some(KittyImagePlacement {
        image_id: metadata.metadata.image_id,
        transmission_generation: metadata.transmission_generation,
        transmission_bytes: transmission_end - match_start,
        estimated_decoded_bytes: metadata.metadata.width_px * metadata.metadata.height_px * 4.0,
        replacement_line: format!(
            "{}{}{}",
            &line[..match_start],
            sequence,
            &line[transmission_end..]
        ),
        sequence,
    })
}

/// Re-place a partially scrolled Kitty image by cropping its source rows.
pub fn crop_kitty_image_line(line: &str, hidden_rows: i64, visible_rows: i64) -> String {
    let Some(metadata) = get_kitty_image_metadata(line) else {
        return line.to_owned();
    };
    let Some((match_start, controls)) = kitty_controls(line) else {
        return line.to_owned();
    };
    let rows = metadata.rows;
    if hidden_rows < 0 || hidden_rows as f64 >= rows || visible_rows <= 0 {
        return line.to_owned();
    }
    let cropped_rows = (visible_rows as f64).min(rows - hidden_rows as f64);
    if hidden_rows == 0 && cropped_rows == rows {
        return line.to_owned();
    }
    let source_y = (metadata.height_px * hidden_rows as f64 / rows).floor();
    let source_end = (metadata.height_px * (hidden_rows as f64 + cropped_rows) / rows).ceil();
    let source_height = 1.0_f64.max(metadata.height_px.min(source_end) - source_y);
    let mut cropped: Vec<String> = controls
        .split(',')
        .filter(|control| {
            !["y=", "h=", "r="]
                .iter()
                .any(|prefix| control.starts_with(prefix))
        })
        .map(str::to_owned)
        .collect();
    cropped.push(format!("y={source_y}"));
    cropped.push(format!("h={source_height}"));
    cropped.push(format!("r={cropped_rows}"));
    let controls_start = match_start + KITTY_PREFIX.len();
    let controls_end = controls_start + controls.len();
    format!(
        "{}{}{}",
        &line[..controls_start],
        cropped.join(","),
        &line[controls_end..]
    )
}

fn choose_less_distorted_cell_count(upper_count: f64, ideal_count: f64) -> f64 {
    if upper_count <= 1.0 {
        return upper_count;
    }
    let lower_count = upper_count - 1.0;
    let upper_distortion = (upper_count / ideal_count).max(ideal_count / upper_count);
    let lower_distortion = (lower_count / ideal_count).max(ideal_count / lower_count);
    if lower_distortion < upper_distortion {
        lower_count
    } else {
        upper_count
    }
}

pub fn calculate_image_cell_size(
    image_dimensions: ImageDimensions,
    max_width_cells: f64,
    max_height_cells: Option<f64>,
    cell_dimensions: CellDimensions,
    optimize_aspect_ratio: bool,
) -> ImageCellSize {
    let max_width = 1.0_f64.max(max_width_cells.floor());
    let max_height = max_height_cells.map(|height| 1.0_f64.max(height.floor()));
    let image_width = 1.0_f64.max(image_dimensions.width_px);
    let image_height = 1.0_f64.max(image_dimensions.height_px);

    let width_scale = max_width * cell_dimensions.width_px / image_width;
    let height_scale = match max_height {
        Some(max_height) => max_height * cell_dimensions.height_px / image_height,
        None => width_scale,
    };
    let scale = width_scale.min(height_scale);

    let scaled_width_px = image_width * scale;
    let scaled_height_px = image_height * scale;
    let mut columns =
        1.0_f64.max(max_width.min((scaled_width_px / cell_dimensions.width_px).ceil()));
    let height_rows = scaled_height_px / cell_dimensions.height_px;
    let mut rows = 1.0_f64.max(height_rows.ceil());
    if let Some(max_height) = max_height {
        rows = max_height.min(rows);
    }

    if !optimize_aspect_ratio {
        return ImageCellSize { columns, rows };
    }

    if width_scale <= height_scale {
        let ideal_rows = columns * cell_dimensions.width_px * image_height
            / (image_width * cell_dimensions.height_px);
        rows = choose_less_distorted_cell_count(rows, ideal_rows);
    } else {
        let ideal_columns = rows * cell_dimensions.height_px * image_width
            / (image_height * cell_dimensions.width_px);
        columns = choose_less_distorted_cell_count(columns, ideal_columns);
    }
    ImageCellSize { columns, rows }
}

pub fn calculate_image_rows(
    image_dimensions: ImageDimensions,
    target_width_cells: f64,
    cell_dimensions: CellDimensions,
) -> f64 {
    calculate_image_cell_size(
        image_dimensions,
        target_width_cells,
        None,
        cell_dimensions,
        false,
    )
    .rows
}

pub fn render_image(
    base64_data: &str,
    image_dimensions: ImageDimensions,
    options: &ImageRenderOptions,
) -> Option<RenderedImage> {
    render_image_in(&process_env, base64_data, image_dimensions, options)
}

pub fn render_image_in(
    env: EnvLookup<'_>,
    base64_data: &str,
    image_dimensions: ImageDimensions,
    options: &ImageRenderOptions,
) -> Option<RenderedImage> {
    let protocol = get_capabilities_in(env, None).images?;
    render_image_with(base64_data, image_dimensions, options, protocol)
}

fn render_image_with(
    base64_data: &str,
    image_dimensions: ImageDimensions,
    options: &ImageRenderOptions,
    protocol: ImageProtocol,
) -> Option<RenderedImage> {
    // The data comes from a tool result and is spliced into an escape sequence:
    // anything outside the base64 alphabet could end it and start another.
    if !base64_data
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'='))
    {
        return None;
    }
    let max_width = options.max_width_cells.unwrap_or(80.0);
    let size = calculate_image_cell_size(
        image_dimensions,
        max_width,
        options.max_height_cells,
        get_cell_dimensions(),
        protocol == ImageProtocol::Kitty,
    );
    match protocol {
        ImageProtocol::Kitty => {
            if let Some(image_id) = options.image_id {
                register_kitty_image_metadata(KittyImageMetadata {
                    image_id,
                    columns: size.columns,
                    rows: size.rows,
                    width_px: image_dimensions.width_px,
                    height_px: image_dimensions.height_px,
                });
            }
            let sequence = encode_kitty(
                base64_data,
                Some(size.columns),
                Some(size.rows),
                options.image_id,
                options.move_cursor,
            );
            Some(RenderedImage {
                sequence,
                columns: size.columns,
                rows: size.rows,
                image_id: options.image_id,
            })
        }
        ImageProtocol::Iterm2 => {
            let sequence = encode_iterm2(
                base64_data,
                &Iterm2Options {
                    width: Some(format!("{}", size.columns)),
                    height: Some("auto".to_owned()),
                    preserve_aspect_ratio: Some(options.preserve_aspect_ratio.unwrap_or(true)),
                    ..Iterm2Options::default()
                },
            );
            Some(RenderedImage {
                sequence,
                columns: size.columns,
                rows: size.rows,
                image_id: None,
            })
        }
    }
}

/// Wrap text in an OSC 8 hyperlink sequence.
pub fn hyperlink(text: &str, url: &str) -> String {
    format!("\x1b]8;;{url}\x1b\\{text}\x1b]8;;\x1b\\")
}

/// Shorten home-prefixed absolute paths to `~/...` for compact display.
pub fn shorten_image_path(filename: &str) -> String {
    let Some(home) = crate::path_input::home_dir() else {
        return filename.to_owned();
    };
    let home = home.to_string_lossy();
    let home = home.trim_end_matches('/');
    if home.is_empty() {
        return filename.to_owned();
    }
    if filename == home {
        return "~".to_owned();
    }
    if filename
        .strip_prefix(home)
        .is_some_and(|rest| rest.starts_with('/') || rest.starts_with('\\'))
    {
        return format!("~{}", &filename[home.len()..]);
    }
    filename.to_owned()
}

fn file_url(path: &str) -> Option<String> {
    url::Url::from_file_path(std::path::Path::new(path))
        .ok()
        .map(Into::into)
}

/// Text fallback when the terminal cannot render inline images.
pub fn image_fallback(
    mime_type: &str,
    dimensions: Option<ImageDimensions>,
    filename: Option<&str>,
) -> String {
    image_fallback_in(&process_env, mime_type, dimensions, filename)
}

pub fn image_fallback_in(
    env: EnvLookup<'_>,
    mime_type: &str,
    dimensions: Option<ImageDimensions>,
    filename: Option<&str>,
) -> String {
    let mut parts = Vec::new();
    if let Some(filename) = filename.filter(|name| !name.is_empty()) {
        // Both labels can come from a tool or MCP server and are printed as text.
        // The URL below is safe: `file_url` percent-encodes control characters.
        let display = crate::interactive::strip_ansi_and_controls(&shorten_image_path(filename), false);
        let absolute = std::path::Path::new(filename).is_absolute();
        if get_capabilities_in(env, None).hyperlinks && absolute {
            match file_url(filename) {
                Some(url) => parts.push(hyperlink(&display, &url)),
                None => parts.push(display),
            }
        } else {
            parts.push(display);
        }
    }
    let mime_type = crate::interactive::strip_ansi_and_controls(mime_type, false);
    parts.push(format!("[{mime_type}]"));
    if let Some(dimensions) = dimensions {
        parts.push(format!("{}x{}", dimensions.width_px, dimensions.height_px));
    }
    format!("[Image: {}]", parts.join(" "))
}

fn read_u32_be(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

fn read_u16_be(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_be_bytes(
        bytes.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

fn read_u16_le(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        bytes.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

fn png_dimensions(bytes: &[u8]) -> Option<ImageDimensions> {
    if bytes.len() < 24 || !bytes.starts_with(b"\x89PNG") {
        return None;
    }
    Some(ImageDimensions {
        width_px: f64::from(read_u32_be(bytes, 16)?),
        height_px: f64::from(read_u32_be(bytes, 20)?),
    })
}

fn jpeg_dimensions(bytes: &[u8]) -> Option<ImageDimensions> {
    if bytes.len() < 2 || bytes[0] != 0xff || bytes[1] != 0xd8 {
        return None;
    }
    let mut offset = 2;
    while offset + 9 < bytes.len() {
        if bytes[offset] != 0xff {
            offset += 1;
            continue;
        }
        let marker = bytes[offset + 1];
        if (0xc0..=0xc2).contains(&marker) {
            return Some(ImageDimensions {
                width_px: f64::from(read_u16_be(bytes, offset + 7)?),
                height_px: f64::from(read_u16_be(bytes, offset + 5)?),
            });
        }
        let length = read_u16_be(bytes, offset + 2)?;
        if length < 2 {
            return None;
        }
        offset += 2 + length as usize;
    }
    None
}

fn gif_dimensions(bytes: &[u8]) -> Option<ImageDimensions> {
    if bytes.len() < 10 {
        return None;
    }
    let signature = &bytes[..6];
    if signature != b"GIF87a" && signature != b"GIF89a" {
        return None;
    }
    Some(ImageDimensions {
        width_px: f64::from(read_u16_le(bytes, 6)?),
        height_px: f64::from(read_u16_le(bytes, 8)?),
    })
}

fn webp_dimensions(bytes: &[u8]) -> Option<ImageDimensions> {
    if bytes.len() < 30 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return None;
    }
    match &bytes[12..16] {
        b"VP8 " => Some(ImageDimensions {
            width_px: f64::from(read_u16_le(bytes, 26)? & 0x3fff),
            height_px: f64::from(read_u16_le(bytes, 28)? & 0x3fff),
        }),
        b"VP8L" => {
            let bits = read_u32_le(bytes, 21)?;
            Some(ImageDimensions {
                width_px: f64::from((bits & 0x3fff) + 1),
                height_px: f64::from(((bits >> 14) & 0x3fff) + 1),
            })
        }
        b"VP8X" => Some(ImageDimensions {
            width_px: f64::from(
                (u32::from(bytes[24]) | (u32::from(bytes[25]) << 8) | (u32::from(bytes[26]) << 16))
                    + 1,
            ),
            height_px: f64::from(
                (u32::from(bytes[27]) | (u32::from(bytes[28]) << 8) | (u32::from(bytes[29]) << 16))
                    + 1,
            ),
        }),
        _ => None,
    }
}

pub fn get_image_dimensions(base64_data: &str, mime_type: &str) -> Option<ImageDimensions> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(base64_data)
        .ok()?;
    match mime_type {
        "image/png" => png_dimensions(&bytes),
        "image/jpeg" => jpeg_dimensions(&bytes),
        "image/gif" => gif_dimensions(&bytes),
        "image/webp" => webp_dimensions(&bytes),
        _ => None,
    }
}

/// Theme used by the image fallback text (Pi `ImageTheme`).
pub struct ImageTheme {
    fallback_color: Box<dyn Fn(&str) -> String>,
}

impl ImageTheme {
    pub fn new(fallback_color: impl Fn(&str) -> String + 'static) -> Self {
        Self {
            fallback_color: Box::new(fallback_color),
        }
    }
}

/// Pi's `Image` component (`packages/tui/src/components/image.ts`).
pub struct Image {
    base64_data: String,
    mime_type: String,
    dimensions: ImageDimensions,
    theme: ImageTheme,
    options: ImageOptions,
    image_id: Option<u64>,
    cached_lines: Option<Vec<String>>,
    cached_width: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct ImageOptions {
    pub max_width_cells: Option<f64>,
    pub max_height_cells: Option<f64>,
    pub filename: Option<String>,
    pub image_id: Option<u64>,
}

impl Image {
    pub fn new(
        base64_data: impl Into<String>,
        mime_type: impl Into<String>,
        theme: ImageTheme,
        options: ImageOptions,
        dimensions: Option<ImageDimensions>,
    ) -> Self {
        let base64_data = base64_data.into();
        let mime_type = mime_type.into();
        let dimensions = dimensions
            .or_else(|| get_image_dimensions(&base64_data, &mime_type))
            .unwrap_or(ImageDimensions {
                width_px: 800.0,
                height_px: 600.0,
            });
        let image_id = options.image_id;
        Self {
            base64_data,
            mime_type,
            dimensions,
            theme,
            options,
            image_id,
            cached_lines: None,
            cached_width: None,
        }
    }

    /// Kitty image ID used by this image, if any.
    pub fn image_id(&self) -> Option<u64> {
        self.image_id
    }

    pub fn invalidate(&mut self) {
        self.cached_lines = None;
        self.cached_width = None;
    }

    pub fn render(&mut self, width: usize) -> Vec<String> {
        self.render_in(&process_env, width)
    }

    pub fn render_in(&mut self, env: EnvLookup<'_>, width: usize) -> Vec<String> {
        if let (Some(cached), Some(cached_width)) = (&self.cached_lines, self.cached_width)
            && cached_width == width
        {
            return cached.clone();
        }
        let capabilities = get_capabilities_in(env, None);
        self.render_with(env, capabilities, width)
    }

    /// Render with an explicit protocol, used by the transcript renderer so
    /// fullscreen iTerm2 suppression does not mutate the global capabilities.
    pub fn render_for(&mut self, images: Option<ImageProtocol>, width: usize) -> Vec<String> {
        self.invalidate();
        let capabilities = Capabilities {
            images,
            ..get_capabilities()
        };
        self.render_with(&process_env, capabilities, width)
    }

    fn render_with(
        &mut self,
        env: EnvLookup<'_>,
        capabilities: Capabilities,
        width: usize,
    ) -> Vec<String> {
        let max_width = ((width as f64) - 2.0)
            .min(self.options.max_width_cells.unwrap_or(60.0))
            .max(1.0);
        let cell_dimensions = get_cell_dimensions();
        let default_max_height =
            1.0_f64.max((max_width * cell_dimensions.width_px / cell_dimensions.height_px).ceil());
        let max_height = self.options.max_height_cells.unwrap_or(default_max_height);

        let lines = if capabilities.images.is_some() {
            if capabilities.images == Some(ImageProtocol::Kitty) && self.image_id.is_none() {
                self.image_id = Some(allocate_image_id());
            }
            let rendered = render_image_with(
                &self.base64_data,
                self.dimensions,
                &ImageRenderOptions {
                    max_width_cells: Some(max_width),
                    max_height_cells: Some(max_height),
                    image_id: self.image_id,
                    move_cursor: Some(false),
                    ..ImageRenderOptions::default()
                },
                capabilities.images.unwrap(),
            );
            match rendered {
                Some(rendered) => {
                    if let Some(image_id) = rendered.image_id {
                        self.image_id = Some(image_id);
                    }
                    if capabilities.images == Some(ImageProtocol::Kitty) {
                        let mut lines = vec![rendered.sequence];
                        for _ in 0..(rendered.rows as usize).saturating_sub(1) {
                            lines.push(String::new());
                        }
                        lines
                    } else {
                        let row_offset = (rendered.rows as usize).saturating_sub(1);
                        let mut lines = vec![String::new(); row_offset];
                        let move_up = if row_offset > 0 {
                            format!("\x1b[{row_offset}A")
                        } else {
                            String::new()
                        };
                        lines.push(format!("{move_up}{}", rendered.sequence));
                        lines
                    }
                }
                None => self.fallback(env, width),
            }
        } else {
            self.fallback(env, width)
        };

        self.cached_lines = Some(lines.clone());
        self.cached_width = Some(width);
        lines
    }

    fn fallback(&self, env: EnvLookup<'_>, width: usize) -> Vec<String> {
        let fallback = image_fallback_in(
            env,
            &self.mime_type,
            Some(self.dimensions),
            self.options.filename.as_deref(),
        );
        vec![crate::footer::truncate(&(self.theme.fallback_color)(&fallback), width, "...")]
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::collections::HashMap;

    use json::JsonValue;

    use super::*;

    #[test]
    fn image_data_that_is_not_base64_never_reaches_the_terminal() {
        let dimensions = ImageDimensions { width_px: 8.0, height_px: 8.0 };
        let options = ImageRenderOptions::default();
        let injected = "iVBOR\x1b\\\x1b]52;c;aGk=\x07";
        // Long enough to be chunked, with a chunk boundary inside a character.
        let non_ascii = format!("a{}", "é".repeat(KITTY_CHUNK_SIZE));
        for protocol in [ImageProtocol::Kitty, ImageProtocol::Iterm2] {
            for data in [injected, non_ascii.as_str()] {
                assert!(render_image_with(data, dimensions, &options, protocol).is_none());
            }
            assert!(render_image_with("iVBORw0KGgo+/=", dimensions, &options, protocol).is_some());
        }
    }

    #[test]
    fn image_fallback_strips_escape_sequences_from_its_labels() {
        let env: EnvLookup<'_> = &|_| None;
        let fallback = image_fallback_in(
            env,
            "image/png\x1b]52;c;aGk=\x07\u{9d}52;c;aGk=\x07",
            None,
            Some("shot\x1b]52;c;aGk=\x07.png"),
        );
        assert_eq!(fallback, "[Image: shot.png [image/png]]");
    }

    fn text(value: &JsonValue) -> &str {
        value.as_str().unwrap_or_default()
    }

    fn number(value: &JsonValue) -> Option<f64> {
        value.as_f64()
    }

    fn dimensions(value: &JsonValue) -> Option<ImageDimensions> {
        Some(ImageDimensions {
            width_px: number(&value["widthPx"])?,
            height_px: number(&value["heightPx"])?,
        })
    }

    fn dimensions_json(value: ImageDimensions) -> JsonValue {
        json::object! { widthPx: value.width_px, heightPx: value.height_px }
    }

    fn cell_dimensions(value: &JsonValue) -> CellDimensions {
        CellDimensions {
            width_px: number(&value["widthPx"]).unwrap_or(9.0),
            height_px: number(&value["heightPx"]).unwrap_or(18.0),
        }
    }

    fn protocol(value: &JsonValue) -> Option<ImageProtocol> {
        match value.as_str() {
            Some("kitty") => Some(ImageProtocol::Kitty),
            Some("iterm2") => Some(ImageProtocol::Iterm2),
            _ => None,
        }
    }

    fn capabilities_json(value: Capabilities) -> JsonValue {
        let images = match value.images {
            Some(ImageProtocol::Kitty) => JsonValue::from("kitty"),
            Some(ImageProtocol::Iterm2) => JsonValue::from("iterm2"),
            None => JsonValue::Null,
        };
        json::object! {
            images: images,
            trueColor: value.true_color,
            hyperlinks: value.hyperlinks,
        }
    }

    fn capabilities_from(value: &JsonValue) -> Capabilities {
        Capabilities {
            images: protocol(&value["images"]),
            true_color: value["trueColor"].as_bool().unwrap_or(false),
            hyperlinks: value["hyperlinks"].as_bool().unwrap_or(false),
        }
    }

    /// Encodes "absent" / "none" / a protocol name for override inputs.
    fn override_protocol(value: &JsonValue) -> Option<Option<ImageProtocol>> {
        match value.as_str() {
            Some("absent") => None,
            Some("none") => Some(None),
            name => Some(protocol(&JsonValue::from(name.unwrap_or_default()))),
        }
    }

    fn override_boolean(value: &JsonValue) -> Option<bool> {
        if value.as_str() == Some("absent") {
            None
        } else {
            value.as_bool()
        }
    }

    fn render_options(value: &JsonValue) -> ImageRenderOptions {
        ImageRenderOptions {
            max_width_cells: number(&value["maxWidthCells"]),
            max_height_cells: number(&value["maxHeightCells"]),
            preserve_aspect_ratio: value["preserveAspectRatio"].as_bool(),
            image_id: number(&value["imageId"]).map(|id| id as u64),
            move_cursor: value["moveCursor"].as_bool(),
        }
    }

    fn image_options(value: &JsonValue) -> ImageOptions {
        ImageOptions {
            max_width_cells: number(&value["maxWidthCells"]),
            max_height_cells: number(&value["maxHeightCells"]),
            filename: value["filename"].as_str().map(str::to_owned),
            image_id: number(&value["imageId"]).map(|id| id as u64),
        }
    }

    fn kitty_metadata_json(value: KittyImageMetadata) -> JsonValue {
        json::object! {
            imageId: value.image_id,
            columns: value.columns,
            rows: value.rows,
            widthPx: value.width_px,
            heightPx: value.height_px,
        }
    }

    fn placement_json(value: KittyImagePlacement) -> JsonValue {
        json::object! {
            imageId: value.image_id,
            transmissionGeneration: value.transmission_generation,
            transmissionBytes: value.transmission_bytes,
            estimatedDecodedBytes: value.estimated_decoded_bytes,
            sequence: value.sequence,
            replacementLine: value.replacement_line,
        }
    }

    fn rendered_json(value: Option<RenderedImage>) -> JsonValue {
        match value {
            Some(rendered) => json::object! {
                sequence: rendered.sequence,
                columns: rendered.columns,
                rows: rendered.rows,
                imageId: match rendered.image_id {
                    Some(image_id) => JsonValue::from(image_id),
                    None => JsonValue::Null,
                },
            },
            None => JsonValue::Null,
        }
    }

    const PNG_FIXTURE: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAIAAAB7QOjdAAAADUlEQVR4nGP4z8AARAAI/gH/xp559wAAAABJRU5ErkJggg==";
    const GIF_FIXTURE: &str = "R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==";
    const JPEG_PORTRAIT_FIXTURE: &str = concat!(
        "/9j/4QAiRXhpZgAASUkqAAgAAAABABIBAwABAAAABgAAAAAAAAD//gAQTGF2YzYyLjExLjEwMAD/",
        "2wBDAAgEBAQEBAUFBQUFBQYGBgYGBgYGBgYGBgYHBwcICAgHBwcGBgcHCAgICAkJCQgICAgJCQoKCgwM",
        "CwsODg4RERT/xABaAAEBAAAAAAAAAAAAAAAAAAAABwEBAQEAAAAAAAAAAAAAAAAAAAIHEAAABwEAAAAAAAAAAAAAAAAAAgQDBbN0NBEAAQUBAAAAAAAAAAAAAAAABgUDALQ2df/AABEIAAEAAgMBEgACEgADEgD/2gAMAwEAAhEDEQA/AJFId6vQ9YYJDvV6HrDDagTDi/DSaTMAmHF+Gk0mZJnsCPsqdt2DPYEfZU7bs//Z",
    );

    #[test]
    fn converts_gif_and_exif_oriented_jpeg_to_png() {
        let (gif, gif_dimensions) =
            convert_to_png(GIF_FIXTURE, "image/gif").expect("GIF conversion");
        assert!(gif.starts_with("iVBORw0KGgo"), "GIF is encoded as PNG");
        assert_eq!(
            (gif_dimensions.width_px, gif_dimensions.height_px),
            (1.0, 1.0)
        );

        let (jpeg, jpeg_dimensions) =
            convert_to_png(JPEG_PORTRAIT_FIXTURE, "image/jpeg").expect("JPEG conversion");
        assert!(jpeg.starts_with("iVBORw0KGgo"), "JPEG is encoded as PNG");
        // The fixture carries EXIF orientation 6, so Photon (and this port)
        // reports the rotated 1x2 dimensions.
        assert_eq!(
            (jpeg_dimensions.width_px, jpeg_dimensions.height_px),
            (1.0, 2.0)
        );
        let bytes = crate::image::decode_image_data(&jpeg);
        let decoded = image_codec::load_from_memory(&bytes).expect("decode converted PNG");
        assert_eq!((decoded.width(), decoded.height()), (1, 2));
    }

    #[test]
    fn kitty_ids_are_stable_per_identity_and_cached_per_width() {
        reset_image_lifecycle();
        let first = render_tool_image(
            "tool-a:1",
            PNG_FIXTURE,
            "image/png",
            40,
            Some(20.0),
            ImageProtocol::Kitty,
        );
        let first_placement = get_kitty_image_placement(&first[0]).expect("first placement");
        let repeated = render_tool_image(
            "tool-a:1",
            PNG_FIXTURE,
            "image/png",
            40,
            Some(20.0),
            ImageProtocol::Kitty,
        );
        let repeated_placement =
            get_kitty_image_placement(&repeated[0]).expect("repeated placement");
        assert_eq!(first, repeated);
        assert_eq!(
            first_placement.image_id, repeated_placement.image_id,
            "same logical image reuses its Kitty ID"
        );
        assert_eq!(
            first_placement.transmission_generation, repeated_placement.transmission_generation,
            "an unchanged render does not invalidate its transmission"
        );

        let other = render_tool_image(
            "tool-b:1",
            PNG_FIXTURE,
            "image/png",
            40,
            Some(20.0),
            ImageProtocol::Kitty,
        );
        let other_placement = get_kitty_image_placement(&other[0]).expect("other placement");
        assert_ne!(
            first_placement.image_id, other_placement.image_id,
            "identical bytes in a different message get a different Kitty ID"
        );

        let resized = render_tool_image(
            "tool-a:1",
            PNG_FIXTURE,
            "image/png",
            30,
            Some(15.0),
            ImageProtocol::Kitty,
        );
        let resized_placement = get_kitty_image_placement(&resized[0]).expect("resized placement");
        assert_eq!(
            first_placement.image_id, resized_placement.image_id,
            "a width change keeps the image ID"
        );
        assert!(
            resized_placement.transmission_generation > first_placement.transmission_generation,
            "a width change requires a fresh transmission"
        );
        reset_image_lifecycle();
    }

    fn env_of(value: &JsonValue) -> HashMap<String, String> {
        value
            .entries()
            .filter_map(|(name, value)| Some((name.to_owned(), value.as_str()?.to_owned())))
            .collect()
    }

    /// Encodes a `number | string | undefined` iTerm2 option.
    fn text_option(value: &JsonValue) -> Option<String> {
        // `json` stores short strings inline, so match through `as_str`.
        if let Some(text) = value.as_str() {
            return Some(text.to_owned());
        }
        number(value).map(|number| format!("{number}"))
    }

    fn lines_json(lines: Vec<String>) -> JsonValue {
        JsonValue::Array(lines.into_iter().map(JsonValue::from).collect())
    }

    fn row_offset_json(value: Option<KittyImageMetadata>) -> JsonValue {
        value.map_or(JsonValue::Null, kitty_metadata_json)
    }

    /// Replays the recorded adapter calls of `test/terminal-image.test.ts`
    /// against this module. `tests/reference/terminal-image-suite.py` records
    /// them from the pinned suite running on Pi's own TypeScript modules.
    #[test]
    #[ignore = "driven by tests/reference/terminal-image-suite.py on the pinned Pi checkout"]
    fn upstream_suite_adapter() {
        let inputs = std::fs::read_to_string(
            std::env::var_os("PI_UPSTREAM_INPUTS").expect("PI_UPSTREAM_INPUTS"),
        )
        .expect("read adapter inputs");
        let inputs = json::parse(&inputs).expect("parse adapter inputs");
        let mut images: Vec<Image> = Vec::new();
        let mut results = JsonValue::new_array();
        for call in inputs.members() {
            let env = env_of(&call["env"]);
            let lookup = |name: &str| env.get(name).cloned();
            let args = &call["args"];
            let op = call["op"].as_str().expect("operation name");
            let value = match op {
                "isImageLine" => JsonValue::from(is_image_line(text(&args[0]))),
                "detectCapabilities" => {
                    let provided = args[0].as_bool().unwrap_or(false);
                    let expected_invocation = args[1].as_bool().unwrap_or(false);
                    let returned = args[2].as_bool().unwrap_or(false);
                    let invoked = Cell::new(false);
                    let capabilities = detect_capabilities_in(
                        &lookup,
                        Some(&|| {
                            invoked.set(true);
                            returned
                        }),
                    );
                    assert!(
                        provided || !invoked.get(),
                        "probe ran although none was given"
                    );
                    assert_eq!(
                        invoked.get(),
                        expected_invocation,
                        "Pi and Rust disagree on whether the tmux probe runs"
                    );
                    json::object! {
                        caps: capabilities_json(capabilities),
                        probeInvoked: invoked.get(),
                    }
                }
                "getCapabilities" => capabilities_json(get_capabilities_in(&lookup, None)),
                "setCapabilities" => {
                    set_capabilities(capabilities_from(&args[0]));
                    JsonValue::Null
                }
                "setCapabilityOverrides" => {
                    let overrides = &args[0];
                    set_capability_overrides(
                        override_protocol(&overrides["images"]),
                        override_boolean(&overrides["trueColor"]),
                        override_boolean(&overrides["hyperlinks"]),
                    );
                    JsonValue::Null
                }
                "resetCapabilitiesCache" => {
                    reset_capabilities_cache();
                    JsonValue::Null
                }
                "setCellDimensions" => {
                    set_cell_dimensions(cell_dimensions(&args[0]));
                    JsonValue::Null
                }
                "getCellDimensions" => {
                    let value = get_cell_dimensions();
                    json::object! { widthPx: value.width_px, heightPx: value.height_px }
                }
                "encodeKitty" => {
                    let options = &args[1];
                    JsonValue::from(encode_kitty(
                        text(&args[0]),
                        number(&options["columns"]),
                        number(&options["rows"]),
                        number(&options["imageId"]).map(|id| id as u64),
                        options["moveCursor"].as_bool(),
                    ))
                }
                "encodeITerm2" => {
                    let options = &args[1];
                    JsonValue::from(encode_iterm2(
                        text(&args[0]),
                        &Iterm2Options {
                            width: text_option(&options["width"]),
                            height: text_option(&options["height"]),
                            name: options["name"].as_str().map(str::to_owned),
                            preserve_aspect_ratio: options["preserveAspectRatio"].as_bool(),
                            inline: options["inline"].as_bool(),
                        },
                    ))
                }
                "deleteKittyImage" => JsonValue::from(delete_kitty_image(
                    number(&args[0]).unwrap_or_default() as u64,
                )),
                "registerKittyImageMetadata" => {
                    let metadata = &args[0];
                    register_kitty_image_metadata(KittyImageMetadata {
                        image_id: number(&metadata["imageId"]).expect("image id") as u64,
                        columns: number(&metadata["columns"]).expect("columns"),
                        rows: number(&metadata["rows"]).expect("rows"),
                        width_px: number(&metadata["widthPx"]).expect("width"),
                        height_px: number(&metadata["heightPx"]).expect("height"),
                    });
                    JsonValue::Null
                }
                "deleteAllKittyImages" => JsonValue::from(delete_all_kitty_images()),
                "deleteAllKittyPlacements" => JsonValue::from(delete_all_kitty_placements()),
                "renderImage" => rendered_json(render_image_in(
                    &lookup,
                    text(&args[0]),
                    dimensions(&args[1]).expect("image dimensions"),
                    &render_options(&args[2]),
                )),
                "getKittyImageMetadata" => {
                    row_offset_json(get_kitty_image_metadata(text(&args[0])))
                }
                "getKittyImagePlacement" => get_kitty_image_placement(text(&args[0]))
                    .map_or(JsonValue::Null, placement_json),
                "cropKittyImageLine" => JsonValue::from(crop_kitty_image_line(
                    text(&args[0]),
                    number(&args[1]).unwrap_or_default() as i64,
                    number(&args[2]).unwrap_or_default() as i64,
                )),
                "calculateImageCellSize" => {
                    let size = calculate_image_cell_size(
                        dimensions(&args[0]).expect("image dimensions"),
                        number(&args[1]).expect("max width"),
                        number(&args[2]),
                        cell_dimensions(&args[3]),
                        args[4].as_bool().unwrap_or(false),
                    );
                    json::object! { columns: size.columns, rows: size.rows }
                }
                "calculateImageRows" => JsonValue::from(calculate_image_rows(
                    dimensions(&args[0]).expect("image dimensions"),
                    number(&args[1]).expect("target width"),
                    cell_dimensions(&args[2]),
                )),
                "hyperlink" => JsonValue::from(hyperlink(text(&args[0]), text(&args[1]))),
                "imageFallback" => JsonValue::from(image_fallback_in(
                    &lookup,
                    text(&args[0]),
                    dimensions(&args[1]),
                    args[2].as_str(),
                )),
                "getImageDimensions" => get_image_dimensions(text(&args[0]), text(&args[1]))
                    .map_or(JsonValue::Null, dimensions_json),
                "imageNew" => {
                    let style = &args[2];
                    let prefix = text(&style[0]).to_owned();
                    let suffix = text(&style[1]).to_owned();
                    images.push(Image::new(
                        text(&args[0]).to_owned(),
                        text(&args[1]).to_owned(),
                        ImageTheme::new(move |value| format!("{prefix}{value}{suffix}")),
                        image_options(&args[3]),
                        dimensions(&args[4]),
                    ));
                    JsonValue::from((images.len() - 1) as u64)
                }
                "imageRender" => {
                    let handle = number(&args[0]).expect("image handle") as usize;
                    let width = number(&args[1]).expect("render width") as usize;
                    lines_json(images[handle].render_in(&lookup, width))
                }
                "imageGetImageId" => {
                    let handle = number(&args[0]).expect("image handle") as usize;
                    images[handle]
                        .image_id()
                        .map_or(JsonValue::Null, JsonValue::from)
                }
                "imageInvalidate" => {
                    let handle = number(&args[0]).expect("image handle") as usize;
                    images[handle].invalidate();
                    JsonValue::Null
                }
                "visibleWidth" => {
                    JsonValue::from(crate::width::visible_width(text(&args[0])) as u64)
                }
                other => panic!("unknown adapter operation {other}"),
            };
            results.push(value).expect("append adapter result");
        }
        let outputs = std::env::var_os("PI_UPSTREAM_OUTPUTS").expect("PI_UPSTREAM_OUTPUTS");
        std::fs::write(outputs, results.dump()).expect("write adapter outputs");
    }
}
