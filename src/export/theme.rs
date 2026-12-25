//! Pi custom theme colors used by standalone and interactive transcript exports.
use crate::Error;
use json::JsonValue as Value;
use std::{collections::HashSet, fmt::Write, fs};

type Rgb = [u8; 3];

fn indexed(index: u8) -> Rgb {
    const BASIC: [Rgb; 16] = [
        [0, 0, 0],
        [128, 0, 0],
        [0, 128, 0],
        [128, 128, 0],
        [0, 0, 128],
        [128, 0, 128],
        [0, 128, 128],
        [192, 192, 192],
        [128, 128, 128],
        [255, 0, 0],
        [0, 255, 0],
        [255, 255, 0],
        [0, 0, 255],
        [255, 0, 255],
        [0, 255, 255],
        [255, 255, 255],
    ];
    const STEPS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    match index {
        0..=15 => BASIC[index as usize],
        16..=231 => {
            let i = usize::from(index - 16);
            [STEPS[i / 36], STEPS[i / 6 % 6], STEPS[i % 6]]
        }
        _ => [8 + (index - 232) * 10; 3],
    }
}

fn hex([r, g, b]: Rgb) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}
fn rgb([r, g, b]: Rgb) -> String {
    format!("rgb({r}, {g}, {b})")
}
fn hex_rgb(value: &str) -> Option<Rgb> {
    let s = value.strip_prefix('#')?;
    if !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(s, 16).ok()?;
    match s.len() {
        3 => Some([
            ((n >> 8) as u8) * 17,
            ((n >> 4) as u8 & 15) * 17,
            (n as u8 & 15) * 17,
        ]),
        6 => Some([(n >> 16) as u8, (n >> 8) as u8, n as u8]),
        _ => None,
    }
}

fn resolve<'a>(mut value: &'a Value, vars: &'a Value) -> Result<&'a Value, Error> {
    let mut visited = HashSet::new();
    while let Some(name) = value.as_str() {
        if name.is_empty()
            || name.starts_with('#')
            || name.to_ascii_lowercase().starts_with("oklch(")
            || name.to_ascii_lowercase().starts_with("okhsl(")
        {
            break;
        }
        if !visited.insert(name) {
            return Err(format!("Circular variable reference detected: {name}").into());
        }
        if !vars.has_key(name) {
            return Err(format!("Variable reference not found: {name}").into());
        }
        value = &vars[name];
    }
    Ok(value)
}

fn color(value: &Value) -> Result<Rgb, Error> {
    if let Some(n) = value
        .as_f64()
        .filter(|n| n.fract() == 0.0 && (0.0..=255.0).contains(n))
    {
        return Ok(indexed(n as u8));
    }
    value
        .as_str()
        .and_then(|s| hex_rgb(s).or_else(|| super::oklab::parse(s)))
        .ok_or_else(|| format!("Invalid color value: {value}").into())
}

fn linear(value: u8) -> f64 {
    let v = f64::from(value) / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

pub(super) fn backgrounds(base: Rgb) -> [String; 3] {
    let [r, g, b] = base;
    let luminance = 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
    let adjust = |factor: f64| rgb(base.map(|c| (f64::from(c) * factor).round() as u8));
    if luminance > 0.5 {
        [
            adjust(0.96),
            hex(base),
            rgb([
                r.saturating_add(10),
                g.saturating_add(5),
                b.saturating_sub(20),
            ]),
        ]
    } else {
        [
            adjust(0.7),
            adjust(0.85),
            rgb([r.saturating_add(20), g.saturating_add(15), b]),
        ]
    }
}

fn fallback(token: &str) -> &str {
    match token {
        "scrollbarTrack" => "muted",
        "scrollbarThumb" | "searchMatchText" => "text",
        "thinkingMax" => "thinkingXhigh",
        "searchMatchBg" => "selectedBg",
        _ => token,
    }
}

pub(super) fn load(
    path: &std::path::Path,
    terminal_light: bool,
    terminal: &crate::terminal_palette::TerminalColors,
    resolve_defaults: bool,
) -> Result<String, Error> {
    let unreadable = |error: String| format!("Cannot read theme {}: {error}", path.display());
    let source = fs::read_to_string(path).map_err(|e| unreadable(e.to_string()))?;
    let theme = json::parse(source.trim_start_matches('\u{feff}')).map_err(|e| unreadable(e.to_string()))?;
    let colors = &theme["colors"];
    let vars = &theme["vars"];
    let mut sheet = String::new();
    let mut base = [0x34, 0x35, 0x41];
    let mut pending = Vec::new();
    let mut averages = [(0.0, 0_u32); 2];
    for token in include_str!("../../assets/export/dark.css")
        .lines()
        .filter_map(|line| line.strip_prefix("--")?.split_once(':').map(|(key, _)| key))
        .filter(|key| !key.starts_with("export"))
    {
        let key = if colors.has_key(token) {
            token
        } else {
            fallback(token)
        };
        let named = |error: Error| unreadable(format!("colour \"{key}\": {error}"));
        if colors[key].is_null() {
            return Err(unreadable(format!("colour \"{key}\" is missing")).into());
        }
        let value = resolve(&colors[key], vars).map_err(named)?;
        let background = token.ends_with("Bg");
        let concrete = if value.as_str() == Some("") {
            None
        } else {
            Some(color(value).map_err(named)?)
        };
        if let Some(c) = concrete
            && value.as_u8().is_none_or(|n| n >= 16)
        {
            let [r, g, b] = c.map(linear);
            let l = (0.41222147 * r + 0.53633254 * g + 0.05144599 * b).cbrt();
            let m = (0.21190350 * r + 0.68069955 * g + 0.10739695 * b).cbrt();
            let s = (0.08830246 * r + 0.28171884 * g + 0.62997870 * b).cbrt();
            let (sum, count) = &mut averages[usize::from(background)];
            *sum += 0.21045427 * l + 0.79361777 * m - 0.00407204 * s;
            *count += 1;
        }
        pending.push((token, background, concrete));
    }
    let [fg, bg] = averages.map(|(sum, n)| (n > 0).then(|| sum / f64::from(n)));
    let light = match theme["appearance"].as_str() {
        Some("light") => true,
        Some("dark") => false,
        _ => match (fg, bg) {
            (Some(f), Some(b)) => b >= f,
            (Some(f), None) => f <= 0.5,
            (None, Some(b)) => b >= 0.5,
            _ => terminal_light,
        },
    };
    for (token, background, concrete) in pending {
        let terminal_default = if background {
            terminal.background
        } else {
            terminal.foreground
        };
        let c = concrete
            .or_else(|| terminal_default.map(crate::terminal_palette::Rgb::array))
            .unwrap_or(match (light, background) {
                (true, true) => [255; 3],
                (false, false) => [229, 229, 231],
                _ => [0; 3],
            });
        if token == "userMessageBg" {
            base = c;
        }
        if resolve_defaults || concrete.is_some() {
            writeln!(sheet, "--{token}: {};", hex(c))?;
        } else {
            writeln!(sheet, "--{token}: ;")?;
        }
    }
    for ((key, token), derived) in [
        ("pageBg", "PageBg"),
        ("cardBg", "CardBg"),
        ("infoBg", "InfoBg"),
    ]
    .into_iter()
    .zip(backgrounds(base))
    {
        let v = &theme["export"][key];
        let css = if v.is_null() {
            derived
        } else {
            let named = |error: Error| unreadable(format!("export colour \"{key}\": {error}"));
            let v = resolve(v, vars).map_err(named)?;
            if v.as_str() == Some("") {
                derived
            } else {
                let c = color(v).map_err(named)?;
                v.as_str()
                    .filter(|s| !s.to_ascii_lowercase().starts_with("okhsl("))
                    .map(str::to_owned)
                    .unwrap_or_else(|| hex(c))
            }
        };
        writeln!(sheet, "--export{token}: {css};")?;
    }
    Ok(sheet)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bad_colour_names_the_file_and_the_colour() {
        let path = std::env::temp_dir().join(format!("typo-theme-bad-{}.json", std::process::id()));
        let terminal = crate::terminal_palette::TerminalColors { foreground: None, background: None, palette: None };
        for (theme, said) in [(r#"{"colors":{"accent":"a"}}"#, "Variable reference not found: a"), (r#"{"colors":{}}"#, "is missing")] {
            fs::write(&path, theme).unwrap();
            let error = load(&path, false, &terminal, true).unwrap_err().to_string();
            assert!(error.contains("typo-theme-bad") && error.contains("colour \"") && error.contains(said), "{error}");
        }
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn terminal_keeps_empty_tokens_but_export_resolves_them() {
        let source = include_str!("../../assets/themes/dark.json")
            .replace(r#""text": "text""#, r#""text": """#)
            .replace(r#""selectedBg": "blueBg""#, r#""selectedBg": """#);
        let path = std::env::temp_dir().join(format!("typo-theme-{}.json", std::process::id()));
        fs::write(&path, source).unwrap();
        let terminal = crate::terminal_palette::TerminalColors {
            foreground: Some(crate::terminal_palette::Rgb::new(1, 2, 3)),
            background: Some(crate::terminal_palette::Rgb::new(4, 5, 6)),
            palette: None,
        };
        let terminal_css = load(&path, false, &terminal, false).unwrap();
        let export_css = load(&path, false, &terminal, true).unwrap();
        fs::remove_file(path).unwrap();
        assert!(terminal_css.contains("--text: ;"));
        assert!(terminal_css.contains("--selectedBg: ;"));
        assert!(export_css.contains("--text: #010203;"));
        assert!(export_css.contains("--selectedBg: #040506;"));
    }
}
