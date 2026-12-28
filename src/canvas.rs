//! Active terminal color theme and fullscreen canvas painting.
//!
//! Typo's curated color modes (`freepi`, `freepi-day`, `obsidian`, `ember`, `nord`, `paper`) paint a
//! consistent full-screen background and foreground canvas (defaulting to
//! `freepi`: night `#09090c` with crisp off-white `#f5f5f3` text and blue accents)
//! while preserving terminal-native rendering for `system`, `dark`, and `light`.

use std::sync::{LazyLock, Mutex};

#[derive(Clone, Debug)]
pub(crate) struct CanvasTheme {
    pub(crate) styled: bool,
    pub(crate) bg: String,
    pub(crate) fg: String,
    pub(crate) accent: String,
    pub(crate) border: String,
    pub(crate) border_accent: String,
    pub(crate) bash_mode: String,
    pub(crate) muted: String,
    pub(crate) dim: String,
    pub(crate) success: String,
    pub(crate) warning: String,
    pub(crate) error: String,
    pub(crate) selected_bg: String,
    /// Built-in canvas background RGB for the active theme, if known.
    pub(crate) canvas_rgb: Option<[u8; 3]>,
    /// The Freepi themes draw their bots; see `crate::crew`.
    pub(crate) crew: bool,
}

impl Default for CanvasTheme {
    fn default() -> Self {
        Self {
            styled: false,
            bg: String::new(),
            fg: String::new(),
            accent: String::new(),
            border: String::new(),
            border_accent: String::new(),
            bash_mode: String::new(),
            muted: String::new(),
            dim: String::new(),
            success: String::new(),
            warning: String::new(),
            error: String::new(),
            selected_bg: String::new(),
            canvas_rgb: None,
            crew: false,
        }
    }
}

impl CanvasTheme {
    pub(crate) fn has_canvas(&self) -> bool {
        self.styled && !self.bg.is_empty()
    }

    pub(crate) fn base_seq(&self) -> String {
        if !self.styled {
            return String::new();
        }
        format!("{}{}", self.bg, self.fg)
    }

    pub(crate) fn reset_to_base(&self) -> String {
        if !self.styled {
            return String::new();
        }
        if self.bg.is_empty() && self.fg.is_empty() {
            "\x1b[0m".to_owned()
        } else {
            format!("\x1b[0m{}{}", self.bg, self.fg)
        }
    }
}

static ACTIVE: LazyLock<Mutex<CanvasTheme>> = LazyLock::new(|| Mutex::new(CanvasTheme::default()));

/// Curated Typo color modes shown in first-run onboarding and `/theme`.
pub(crate) const CURATED_THEMES: &[(&str, &str, &str)] = &[
    (
        "freepi",
        "FreePi",
        "Night canvas, blue accents, and a bot for each agent (default)",
    ),
    (
        "freepi-day",
        "FreePi Day",
        "White canvas, blue accents, and a bot for each agent",
    ),
    (
        "obsidian",
        "Obsidian",
        "Pure black canvas with crisp off-white text & cyan accents",
    ),
    (
        "ember",
        "Ember",
        "Deep espresso dark canvas with warm cream text & amber accents",
    ),
    (
        "nord",
        "Nord",
        "Cool polar night slate with frost white text & glacier blue",
    ),
    (
        "paper",
        "Paper",
        "Warm off-white daylight canvas with charcoal ink & cobalt blue",
    ),
    (
        "system",
        "System",
        "Inherit your terminal's native background and color palette",
    ),
];

/// Built-in canvas background/foreground RGB pairs for Typo's full-screen themes.
pub(crate) fn builtin_canvas_rgb(name: &str) -> Option<([u8; 3], [u8; 3])> {
    match name {
        "obsidian" => Some(([0, 0, 0], [236, 234, 228])),
        "freepi" => Some(([9, 9, 12], [245, 245, 243])),
        "freepi-day" => Some(([255, 255, 255], [5, 5, 5])),
        "ember" => Some(([11, 9, 8], [243, 236, 226])),
        "nord" => Some(([20, 25, 35], [236, 239, 244])),
        "paper" => Some(([248, 246, 241], [26, 28, 32])),
        // Its colours are unreadable on a dark terminal, so it brings its own white.
        "light" => Some(([255, 255, 255], [59, 63, 65])),
        _ => None,
    }
}

pub(crate) fn is_builtin_theme(name: &str) -> bool {
    matches!(
        name,
        "obsidian" | "freepi" | "freepi-day" | "ember" | "nord" | "paper" | "dark" | "light" | "system"
    )
}

/// The escape that sets the text colour, in the 256-colour palette when the terminal has
/// not said it shows 24-bit colour (`COLORTERM`), which could otherwise paint anything.
pub(crate) fn fg_color(rgb: [u8; 3]) -> String {
    color_seq(38, rgb, None)
}

/// [`fg_color`] for the background.
pub(crate) fn bg_color(rgb: [u8; 3]) -> String {
    color_seq(48, rgb, None)
}

/// A theme's colour, written as a text colour. Without 24-bit colour it is rounded to the
/// lighter or the darker side: text away from what is under it and a surface away from the
/// text on it, so no pair loses contrast.
pub(crate) fn theme_color(rgb: [u8; 3], lighter: bool) -> String {
    color_seq(38, rgb, Some(lighter))
}

/// Whether a theme whose surface is `rgb` puts light text on it.
pub(crate) fn is_dark(rgb: [u8; 3]) -> bool {
    luminance(rgb) < 0.18
}

fn color_seq(layer: u8, rgb: [u8; 3], lighter: Option<bool>) -> String {
    if crate::terminal_image::get_capabilities().true_color {
        let [r, g, b] = rgb;
        format!("\x1b[{layer};2;{r};{g};{b}m")
    } else {
        format!("\x1b[{layer};5;{}m", palette_index(rgb, lighter))
    }
}

/// WCAG relative luminance.
fn luminance(rgb: [u8; 3]) -> f64 {
    let [r, g, b] = rgb.map(|c| {
        let c = f64::from(c) / 255.;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// The levels of the 6×6×6 cube at palette entries 16 to 231.
const CUBE: [u8; 6] = [0, 95, 135, 175, 215, 255];

/// The nearest of palette entries 16 to 255. The first 16 are the user's own colours,
/// so they are never chosen.
fn palette_index(rgb: [u8; 3], lighter: Option<bool>) -> u8 {
    let wanted = luminance(rgb);
    (16..=255u8)
        .filter(|&index| match lighter {
            Some(true) => luminance(palette_rgb(index)) >= wanted,
            Some(false) => luminance(palette_rgb(index)) <= wanted,
            None => true,
        })
        .min_by_key(|&index| distance(palette_rgb(index), rgb))
        // Black and white are both in the palette, so there is always one.
        .unwrap_or(16)
}

fn palette_rgb(index: u8) -> [u8; 3] {
    if index >= 232 {
        return [8 + 10 * (index - 232); 3];
    }
    let cube = index - 16;
    [cube / 36, cube / 6 % 6, cube % 6].map(|level| CUBE[usize::from(level)])
}

/// Squared distance, weighted as the eye is: green most, blue least.
fn distance(a: [u8; 3], b: [u8; 3]) -> u32 {
    [3, 4, 2].iter().zip(a.iter().zip(b)).map(|(weight, (&a, b))| weight * u32::from(a.abs_diff(b)).pow(2)).sum()
}

/// Resolve the effective theme name for interactive rendering.
///
/// Fullscreen interactive mode defaults to `"freepi"` (night + blue accents)
/// when the user has not saved an explicit theme preference yet. Regular mode
/// and non-interactive/extension queries keep `"system"` for Pi compatibility.
pub(crate) fn effective_theme_name<'a>(
    explicit: Option<&'a str>,
    fullscreen: bool,
) -> Option<&'a str> {
    match explicit {
        Some(name) => Some(name),
        None if fullscreen => Some("freepi"),
        None => None,
    }
}

pub(crate) fn sync_from_markdown(
    resolved_name: Option<&str>,
    fullscreen: bool,
    md: &crate::interactive::markdown::Markdown,
) {
    let styled = md.is_styled();
    let (bg, fg) = if styled && fullscreen {
        resolved_name
            .and_then(builtin_canvas_rgb)
            .map(|(bg, fg)| {
                let dark = is_dark(bg);
                (theme_color(bg, !dark).replacen("38;", "48;", 1), theme_color(fg, dark))
            })
            .unwrap_or_default()
    } else {
        (String::new(), String::new())
    };
    let theme = if styled {
        CanvasTheme {
            styled: true,
            bg,
            fg,
            accent: md.token_fg("accent"),
            border: md.token_fg("border"),
            border_accent: md.token_fg("borderAccent"),
            bash_mode: md.token_fg("bashMode"),
            muted: md.token_fg("muted"),
            dim: md.token_fg("dim"),
            success: md.token_fg("success"),
            warning: md.token_fg("warning"),
            error: md.token_fg("error"),
            selected_bg: md.token_bg("selectedBg"),
            canvas_rgb: resolved_name.and_then(builtin_canvas_rgb).map(|(bg, _)| bg),
            crew: matches!(resolved_name, Some("freepi" | "freepi-day")),
        }
    } else {
        CanvasTheme::default()
    };
    if let Ok(mut guard) = ACTIVE.lock() {
        *guard = theme;
    }
}

/// Page background RGB that transparent image pixels should blend into:
/// the active theme's canvas, or a neutral dark when the terminal owns it.
pub(crate) fn image_backdrop_rgb() -> [u8; 3] {
    current().canvas_rgb.unwrap_or([24, 24, 27])
}

pub(crate) fn current() -> CanvasTheme {
    ACTIVE.lock().map(|g| g.clone()).unwrap_or_default()
}

pub(crate) fn border_accent(text: &str) -> String {
    let theme = current();
    if !theme.styled {
        return text.to_owned();
    }
    let color = if !theme.border_accent.is_empty() {
        &theme.border_accent
    } else {
        &theme.accent
    };
    style_with(color, text)
}

#[allow(dead_code)]
pub(crate) fn reset() {
    if let Ok(mut guard) = ACTIVE.lock() {
        *guard = CanvasTheme::default();
    }
}

/// Reset text attributes to the active canvas background/foreground, so a
/// following erase fills cells with the canvas instead of leftover styling.
pub(crate) fn reset_seq() -> String {
    let theme = current();
    if theme.has_canvas() {
        format!("\x1b[0m{}", theme.base_seq())
    } else {
        "\x1b[0m".to_owned()
    }
}

/// Clear screen while filling every cell with the active canvas background/foreground.
/// `ESC[2J` would also delete the images the terminal holds (Ghostty, Kitty), and the
/// next repaint only places them again. So take images off the screen, keep their data,
/// and erase from the top down.
pub(crate) fn clear_screen_seq() -> String {
    use crate::terminal_image::{ImageProtocol, delete_all_kitty_placements, get_capabilities};
    let images = if get_capabilities().images == Some(ImageProtocol::Kitty) { delete_all_kitty_placements() } else { String::new() };
    format!("{images}{}\x1b[H\x1b[J", reset_seq())
}

/// Ensure a rendered line preserves the active full-screen canvas background
/// across embedded SGR resets and clears the row with the canvas background
/// *before* drawing content so the final terminal column is never erased under
/// disabled autowrap (`DECAWM` off).
pub(crate) fn paint_line(line: &str) -> String {
    let theme = current();
    if !theme.has_canvas() {
        return line.to_owned();
    }
    let base = theme.base_seq();
    let mut out = String::with_capacity(line.len() + base.len() * 3 + 12);
    out.push_str("\x1b[0m");
    out.push_str(&base);
    out.push_str("\x1b[K");
    let replaced = line
        .replace("\x1b[0m", &format!("\x1b[0m{base}"))
        .replace("\x1b[m", &format!("\x1b[0m{base}"))
        .replace("\x1b[49m", &theme.bg)
        .replace("\x1b[39m", &theme.fg);
    out.push_str(&replaced);
    out.push_str("\x1b[0m");
    out.push_str(&base);
    out
}

pub(crate) fn style_with(prefix: &str, text: &str) -> String {
    let theme = current();
    if !theme.styled || prefix.is_empty() {
        return text.to_owned();
    }
    format!("{prefix}{text}{}", theme.reset_to_base())
}

pub(crate) fn accent(text: &str) -> String {
    let theme = current();
    style_with(&theme.accent, text)
}

pub(crate) fn bold_accent(text: &str) -> String {
    let theme = current();
    if !theme.styled {
        return text.to_owned();
    }
    format!("\x1b[1m{}{text}{}", theme.accent, theme.reset_to_base())
}

pub(crate) fn muted(text: &str) -> String {
    let theme = current();
    style_with(&theme.muted, text)
}

pub(crate) fn dim(text: &str) -> String {
    let theme = current();
    if !theme.styled {
        return text.to_owned();
    }
    if theme.dim.is_empty() {
        format!("\x1b[2m{text}{}", theme.reset_to_base())
    } else {
        format!("{}{text}{}", theme.dim, theme.reset_to_base())
    }
}

/// Bash mode (`!command`) color, bold when `bold` is set; plain text without a styled theme.
pub(crate) fn bash(text: &str, bold: bool) -> String {
    let theme = current();
    if !theme.styled || theme.bash_mode.is_empty() {
        return text.to_owned();
    }
    let weight = if bold { "\x1b[1m" } else { "" };
    format!("{}{weight}{text}\x1b[22m{}", theme.bash_mode, theme.reset_to_base())
}

pub(crate) fn success(text: &str) -> String {
    let theme = current();
    style_with(&theme.success, text)
}

pub(crate) fn warning(text: &str) -> String {
    let theme = current();
    style_with(&theme.warning, text)
}

pub(crate) fn error(text: &str) -> String {
    let theme = current();
    style_with(&theme.error, text)
}

/// A selected row that keeps its own title colour (Pi's session list): the selection
/// background and bold, with `color` ("accent", "warning", or "" for the default text).
pub(crate) fn selected_row_colored(text: &str, color: &str) -> String {
    let theme = current();
    if !theme.styled {
        return text.to_owned();
    }
    let fg = match color {
        "accent" => theme.accent.as_str(),
        "warning" => theme.warning.as_str(),
        _ => theme.fg.as_str(),
    };
    format!("{}\x1b[1m{fg}{text}{}", theme.selected_bg, theme.reset_to_base())
}

pub(crate) fn selected_row(text: &str) -> String {
    let theme = current();
    if !theme.styled {
        return text.to_owned();
    }
    format!(
        "{}\x1b[1m{}{text}{}",
        theme.selected_bg,
        theme.accent,
        theme.reset_to_base()
    )
}

/// Apply the active theme's `selected_bg` token across a row while preserving
/// any embedded foreground/diff styling inside `text`.
pub(crate) fn selected_bg_row(text: &str) -> String {
    let theme = current();
    if !theme.styled || theme.selected_bg.is_empty() {
        return text.to_owned();
    }
    let bg = &theme.selected_bg;
    let body = text
        .replace("\x1b[0m", &format!("\x1b[0m{bg}{}", theme.fg))
        .replace("\x1b[49m", bg);
    format!("{bg}{body}{}", theme.reset_to_base())
}

/// True when the active theme has a light canvas background (e.g. `paper`).
pub(crate) fn is_light_canvas() -> bool {
    let theme = current();
    theme.canvas_rgb.is_some_and(|[r, g, b]| {
        (u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114) / 1000 >= 140
    })
}

/// Editor border while the prompt starts with `!` (bash mode); falls back to the normal border.
pub(crate) fn bash_border_pair() -> Option<(String, String)> {
    let theme = current();
    if !theme.styled || theme.bash_mode.is_empty() {
        return None;
    }
    Some((theme.bash_mode.clone(), theme.reset_to_base()))
}

pub(crate) fn border_pair() -> Option<(String, String)> {
    let theme = current();
    if !theme.styled {
        return None;
    }
    let start = if !theme.border.is_empty() {
        theme.border.clone()
    } else if !theme.dim.is_empty() {
        theme.dim.clone()
    } else {
        return None;
    };
    Some((start, theme.reset_to_base()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freepi_is_the_default_fullscreen_theme() {
        assert_eq!(effective_theme_name(None, true), Some("freepi"));
        assert_eq!(effective_theme_name(None, false), None);
        assert_eq!(effective_theme_name(Some("obsidian"), true), Some("obsidian"));
        assert_eq!(CURATED_THEMES[0].0, "freepi");
    }

    #[test]
    fn bundled_themes_keep_borders_and_text_readable() {
        fn luminance(hex: &str) -> f64 {
            let channel = |i: usize| {
                let c = f64::from(u8::from_str_radix(&hex[i..i + 2], 16).unwrap()) / 255.;
                if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5)
        }
        let contrast = |a: &str, b: &str| {
            let (a, b) = (luminance(a), luminance(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        let files = Default::default();
        let mut low = Vec::new();
        // `dark` paints on the terminal's own background: black is the case it is made for.
        for name in ["obsidian", "freepi", "freepi-day", "ember", "nord", "paper", "light", "dark"] {
            let css = crate::export::theme_vars(Some(name), None, &files).unwrap();
            let token = |key: &str| {
                let prefix = format!("--{key}: ");
                css.lines().find_map(|line| line.strip_prefix(prefix.as_str())).unwrap()[..7].to_owned()
            };
            let canvas = builtin_canvas_rgb(name)
                .map_or_else(|| "#000000".to_owned(), |([r, g, b], _)| format!("#{r:02x}{g:02x}{b:02x}"));
            let selected = token("selectedBg");
            // And again as a terminal without 24-bit colour shows them.
            let rgb = |hex: &str| {
                let [_, r, g, b] = u32::from_str_radix(&hex[1..], 16).unwrap().to_be_bytes();
                [r, g, b]
            };
            let dark = is_dark(rgb(&canvas));
            let near = |hex: &str, lighter: bool| {
                let [r, g, b] = palette_rgb(palette_index(rgb(hex), Some(lighter)));
                format!("#{r:02x}{g:02x}{b:02x}")
            };
            for (key, needed, on_selected) in [
                ("border", 3.0, false),
                ("borderAccent", 3.0, false),
                ("text", 4.5, true),
                ("muted", 4.5, true),
                ("accent", 4.5, true),
                ("success", 4.5, true),
                ("warning", 4.5, false),
                ("error", 4.5, false),
                ("dim", 4.5, false),
                ("thinkingText", 4.5, false),
                ("bashMode", 4.5, false),
            ] {
                for background in [Some(&canvas), on_selected.then_some(&selected)].into_iter().flatten() {
                    for (colors, ratio) in [
                        ("24-bit", contrast(&token(key), background)),
                        ("256", contrast(&near(&token(key), dark), &near(background, !dark))),
                    ] {
                        if ratio < needed {
                            low.push(format!("{name} {key} on {background}, {colors}: {ratio:.2}"));
                        }
                    }
                }
            }
        }
        assert!(low.is_empty(), "{}", low.join("\n"));
    }
}
