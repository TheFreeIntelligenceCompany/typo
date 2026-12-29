//! Self-contained transcript exports. The bundled viewer is from Pi v1.0.0.
pub(crate) mod oklab;
mod theme;
use crate::{Error, session::Session};
use base64::{engine::general_purpose::STANDARD, write::EncoderWriter};
use json::{JsonValue as Value, object};
use std::{
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

pub fn resolve(path: &str) -> Result<PathBuf, Error> {
    crate::path_input::resolve(Path::new("."), &crate::path_input::normalize(path)?)
}

fn html_destination(path: &Path) -> Result<PathBuf, Error> {
    let mut destination = path.to_owned();
    for _ in 0..40 {
        match fs::symlink_metadata(&destination) {
            Ok(metadata) if metadata.is_symlink() => {
                let target = fs::read_link(&destination)?;
                destination = destination
                    .parent()
                    .unwrap_or_else(|| Path::new(""))
                    .join(target);
            }
            Ok(_) => return Ok(destination),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(destination),
            Err(error) => return Err(error.into()),
        }
    }
    Err("Too many symbolic links in the HTML export destination".into())
}

/// Whether writing to `path` loses nothing: it is free, empty, or an earlier export
/// (HTML or JSONL) of this same session.
fn may_replace(path: &Path, session_id: &Value) -> bool {
    if let Err(error) = fs::symlink_metadata(path) {
        return error.kind() == std::io::ErrorKind::NotFound;
    }
    // Reading a pipe or a device would wait forever.
    if !fs::metadata(path).is_ok_and(|file| file.is_file()) {
        return false;
    }
    let Ok(bytes) = fs::read(path) else { return false };
    // The session data every export viewer carries: base64 of `{"header":`.
    const HTML: &[u8] = br#"<script id="session-data" type="application/json">"#;
    bytes.is_empty()
        || bytes.windows(HTML.len()).position(|part| part == HTML).is_some_and(|at| {
            // The header comes first; a whole number of base64 groups decodes alone.
            let data = &bytes[at + HTML.len()..];
            let data = &data[..data.iter().position(|b| *b == b'<').unwrap_or(data.len()).min(4096)];
            let id = format!("\"id\":{}", session_id.dump());
            base64::Engine::decode(&base64::engine::general_purpose::STANDARD, data)
                .is_ok_and(|text| text.windows(id.len()).any(|part| part == id.as_bytes()))
        })
        || bytes.split(|b| *b == b'\n').next()
            .and_then(|line| std::str::from_utf8(line).ok())
            .and_then(|line| json::parse(line).ok())
            .is_some_and(|header| header["type"] == "session" && header["id"] == *session_id)
}

// Publish the completed export with one rename so an interrupted write cannot truncate it.
fn publish(
    path: &Path,
    source: &Path,
    session_id: &Value,
    write: impl FnOnce(&mut BufWriter<fs::File>) -> Result<(), Error>,
) -> Result<(), Error> {
    if let Ok(file) = source.canonicalize()
        && path.canonicalize().ok().as_ref() == Some(&file)
    {
        return Err("Export path points to the active session file".into());
    }
    if !may_replace(path, session_id) {
        return Err(format!(
            "{} already exists and is not an export of this session. Choose another name.",
            path.display()
        )
        .into());
    }
    let mut random = [0; 16];
    getrandom::getrandom(&mut random).map_err(|e| e.to_string())?;
    let tmp = path.with_file_name(format!(".typo-{:032x}.tmp", u128::from_be_bytes(random)));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    // For a missing or closed folder the advice says more than the OS error; a full disk needs naming.
    let failed = |error: std::io::Error| match error.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied => {
            format!("Could not save {}. Check that the folder exists and you can write to it.", path.display())
        }
        _ => {
            let error = error.to_string();
            format!("Could not save {}: {}.", path.display(), error.split(" (os error").next().unwrap_or(&error))
        }
    };
    let mut out = BufWriter::new(options.open(&tmp).map_err(failed)?);
    let result = (|| {
        write(&mut out)?;
        out.flush()?;
        // On disk before it replaces an earlier export.
        out.into_inner()?.sync_all()?;
        fs::rename(&tmp, path).map_err(failed)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

pub(crate) type ThemeFiles = std::collections::BTreeMap<String, PathBuf>;

pub(crate) fn theme_files(
    resources: &crate::resources::Resources,
    args: &typo::Args,
) -> ThemeFiles {
    let mut files = ThemeFiles::new();
    for root in crate::resource_paths::roots(resources, "themes", args.no_themes, &args.theme) {
        let mut from_root = ThemeFiles::new();
        let candidates = if root.path.is_dir() {
            if root.scope_is_discovered() && root.source != "auto" {
                crate::package_resources::resource_files(&root.path, "themes")
            } else {
                // Auto-discovered and temporary CLI directories are shallow.
                let mut paths: Vec<_> = root
                    .path
                    .read_dir()
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        p.is_file()
                            && p.extension().is_some_and(|v| v == "json")
                            && !p
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .starts_with('.')
                    })
                    .collect();
                paths.sort();
                paths
            }
        } else {
            vec![root.path.clone()]
        };
        for path in candidates {
            if !root.enabled(&path) || !path.is_file() {
                continue;
            }
            let Some(name) = path.file_stem().and_then(|n| n.to_str()) else {
                continue;
            };
            let declared = fs::read_to_string(&path)
                .ok()
                .and_then(|s| json::parse(s.trim_start_matches('\u{feff}')).ok())
                .and_then(|v| v["name"].as_str().map(str::to_owned));
            // Pi's theme registry is keyed by declaration name. Roots are
            // ordered by precedence (CLI, project, user, packages, explicit
            // paths), so the first root to provide a name owns it. Within one
            // root, keep the last sorted file, which matches the winner Pi
            // observes from Node's directory iteration for duplicate names.
            from_root.insert(declared.unwrap_or_else(|| name.to_owned()), path);
        }
        for (name, path) in from_root {
            files.entry(name).or_insert(path);
        }
    }
    files
}

/// Load theme JSON files supplied by an extension's `resources_discover`
/// handler. Directories are scanned one level deep, matching Pi's theme path
/// loader. Only documents with a non-empty declared name enter the registry.
pub(crate) fn discovered_themes(path: &Path) -> Vec<(String, PathBuf, Value)> {
    let mut files = Vec::new();
    if path.is_dir() {
        if let Ok(entries) = fs::read_dir(path) {
            files.extend(entries.flatten().map(|entry| entry.path()).filter(|file| {
                file.is_file()
                    && file
                        .extension()
                        .is_some_and(|extension| extension == "json")
            }));
            files.sort();
        }
    } else if path.is_file()
        && path
            .extension()
            .is_some_and(|extension| extension == "json")
    {
        files.push(path.to_owned());
    }
    let mut themes = Vec::new();
    for file in files {
        let Some(document) = fs::read_to_string(&file)
            .ok()
            .and_then(|text| json::parse(text.trim_start_matches('\u{feff}')).ok())
        else {
            continue;
        };
        let Some(name) = document["name"]
            .as_str()
            .map(str::trim)
            .filter(|name| !name.is_empty())
        else {
            continue;
        };
        themes.push((name.to_owned(), file, document));
    }
    themes
}

pub(crate) fn extension_themes(
    resources: &crate::resources::Resources,
    args: &typo::Args,
) -> Value {
    let files = theme_files(resources, args);
    let terminal = std::env::var("COLORFGBG").ok();
    let mut themes = Value::new_object();
    themes["system"] =
        json::object! {document:json::parse(include_str!("../assets/themes/system.json")).unwrap()};
    for (name, body) in [
        ("light", include_str!("../assets/themes/light.json")),
        ("dark", include_str!("../assets/themes/dark.json")),
    ] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets/themes")
            .join(format!("{name}.json"));
        themes[name] = json::object! {document:json::parse(body).unwrap(),path:path.is_file().then(||path.to_string_lossy().into_owned())};
    }
    for (name, path) in &files {
        if themes.has_key(name) {
            continue;
        }
        // Pi only exposes successfully loaded, named themes to extensions.
        let Ok(doc) = fs::read_to_string(path)
            .map_err(crate::Error::from)
            .and_then(|s| Ok(json::parse(s.trim_start_matches('\u{feff}'))?))
        else {
            continue;
        };
        if doc["name"]
            .as_str()
            .is_none_or(|declared| declared.trim().is_empty())
        {
            continue;
        }
        if theme_vars(Some(name), terminal.as_deref(), &files).is_err() {
            continue;
        }
        themes[name] = json::object! {path:path.to_string_lossy().as_ref(),document:doc};
    }
    themes
}

pub fn file(input: &str, output: Option<&str>, args: &typo::Args) -> Result<PathBuf, Error> {
    let path = resolve(input)?;
    if !path.exists() {
        return Err(format!("File not found: {}", path.display()).into());
    }
    if path.is_dir() {
        return Err(format!("Not a session file: {} is a folder", path.display()).into());
    }
    let session = Session::read_export(path.clone()).map_err(|error| {
        if error.is::<crate::session::InvalidSessionHeader>() {
            format!("Session file is not a valid pi session: {}", path.display()).into()
        } else if error.is::<std::io::Error>() {
            format!("Cannot read {}: {error}", path.display()).into()
        } else {
            error
        }
    })?;
    let files = if args.use_theme.is_some() {
        let mut resources = crate::resources::Resources::load(
            &std::env::current_dir()?,
            args.project_trust_override,
        )?;
        resources.extension_sources = args.extension.clone();
        theme_files(&resources, args)
    } else {
        ThemeFiles::new()
    };
    html(
        (&session).into(),
        output,
        args.use_theme.as_deref(),
        &files,
        None,
    )
}

pub struct Snapshot<'a> {
    pub path: &'a Path,
    pub header: &'a Value,
    pub entries: &'a [Value],
    pub leaf: &'a Value,
    pub renderers: Option<(&'a crate::extensions::Commands, &'a Path)>,
}
impl<'a> From<&'a Session> for Snapshot<'a> {
    fn from(s: &'a Session) -> Self {
        Self {
            path: &s.path,
            header: &s.header,
            entries: &s.transcript,
            leaf: s.leaf_id(),
            renderers: None,
        }
    }
}
pub(crate) fn terminal_is_light(colorfgbg: Option<&str>) -> bool {
    crate::terminal_palette::terminal_theme(colorfgbg) == crate::terminal_palette::Appearance::Light
}

pub(crate) fn resolve_theme<'a>(
    theme: Option<&'a str>,
    colorfgbg: Option<&str>,
) -> (Option<&'a str>, bool) {
    let light = terminal_is_light(colorfgbg);
    let selected = theme.and_then(|setting| {
        if let Some((day, night)) = setting.split_once('/') {
            let (day, night) = (day.trim(), night.trim());
            if day.is_empty() || night.is_empty() || night.contains('/') {
                return None;
            }
            Some(if light { day } else { night })
        } else {
            Some(setting)
        }
    });
    (selected, light)
}

fn default_system_color(appearance: crate::terminal_palette::Appearance) -> &'static str {
    match appearance {
        crate::terminal_palette::Appearance::Dark => "#e5e5e7",
        crate::terminal_palette::Appearance::Light => "#000000",
    }
}

fn default_system_background(appearance: crate::terminal_palette::Appearance) -> &'static str {
    match appearance {
        crate::terminal_palette::Appearance::Dark => "#000000",
        crate::terminal_palette::Appearance::Light => "#ffffff",
    }
}

fn parse_css_hex(value: &str) -> Option<[u8; 3]> {
    let hex = value.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let rgb = u32::from_str_radix(hex, 16).ok()?;
    Some([(rgb >> 16) as u8, ((rgb >> 8) & 255) as u8, (rgb & 255) as u8])
}

/// CSS for the generated system theme. Terminal CSS keeps empty foreground
/// tokens so the terminal's own default color is used. Export CSS resolves
/// them to concrete colors because a browser has no terminal defaults.
fn system_css(
    colors: &crate::terminal_palette::TerminalColors,
    appearance: crate::terminal_palette::Appearance,
    resolve_defaults: bool,
) -> String {
    let generated = crate::system_theme::generate(colors, appearance);
    let mut css = String::new();
    for (token, color) in &generated.colors {
        let color = if color.is_empty() && resolve_defaults {
            if crate::system_theme::is_background_token(token) {
                colors
                    .background
                    .map(crate::terminal_palette::Rgb::hex)
                    .unwrap_or_else(|| default_system_background(appearance).to_owned())
            } else {
                colors
                    .foreground
                    .map(crate::terminal_palette::Rgb::hex)
                    .unwrap_or_else(|| default_system_color(appearance).to_owned())
            }
        } else {
            color.clone()
        };
        css.push_str(&crate::system_theme::css_line(token, &color));
        css.push('\n');
    }
    let base = generated
        .colors
        .iter()
        .find(|(token, _)| *token == "userMessageBg")
        .and_then(|(_, value)| parse_css_hex(value))
        .or(colors.background.map(crate::terminal_palette::Rgb::array))
        .unwrap_or([0, 0, 0]);
    let [page, card, info] = theme::backgrounds(base);
    css.push_str(&format!("--exportPageBg: {page};\n"));
    css.push_str(&format!("--exportCardBg: {card};\n"));
    css.push_str(&format!("--exportInfoBg: {info};\n"));
    css
}

// System palettes are generated from the colors the terminal reports. Without
// a reported background, use Pi's indexed-color fallback and COLORFGBG.
pub(crate) fn theme_vars(
    theme: Option<&str>,
    colorfgbg: Option<&str>,
    files: &ThemeFiles,
) -> Result<std::borrow::Cow<'static, str>, Error> {
    let (selected, light) = resolve_theme(theme, colorfgbg);
    Ok(match selected {
        Some("obsidian") => {
            std::borrow::Cow::Borrowed(include_str!("../assets/export/obsidian.css"))
        }
        Some("freepi") => std::borrow::Cow::Borrowed(include_str!("../assets/export/freepi.css")),
        Some("freepi-day") => std::borrow::Cow::Borrowed(include_str!("../assets/export/freepi-day.css")),
        Some("ember") => std::borrow::Cow::Borrowed(include_str!("../assets/export/ember.css")),
        Some("nord") => std::borrow::Cow::Borrowed(include_str!("../assets/export/nord.css")),
        Some("paper") => std::borrow::Cow::Borrowed(include_str!("../assets/export/paper.css")),
        Some("light") => std::borrow::Cow::Borrowed(include_str!("../assets/export/light.css")),
        None | Some("system") if crate::terminal_palette::has_background() => {
            let colors = crate::terminal_palette::colors();
            std::borrow::Cow::Owned(system_css(
                &colors,
                if light {
                    crate::terminal_palette::Appearance::Light
                } else {
                    crate::terminal_palette::Appearance::Dark
                },
                true,
            ))
        }
        None | Some("system") if light => {
            std::borrow::Cow::Borrowed(include_str!("../assets/export/system-light.css"))
        }
        None | Some("system") => {
            std::borrow::Cow::Borrowed(include_str!("../assets/export/system-dark.css"))
        }
        Some("dark") => std::borrow::Cow::Borrowed(include_str!("../assets/export/dark.css")),
        Some(name) => {
            return Ok(theme::load(
                files
                    .get(name)
                    .ok_or_else(|| format!("Theme not found: {name}"))?,
                light,
                &crate::terminal_palette::colors(),
                true,
            )?
            .into());
        }
    })
}

/// Markdown's terminal palette keeps empty foreground tokens as `SGR 39` so
/// body text follows the terminal default, as Pi's generated system theme does.
pub(crate) fn terminal_theme_vars(
    theme: Option<&str>,
    colorfgbg: Option<&str>,
    files: &ThemeFiles,
) -> Result<std::borrow::Cow<'static, str>, Error> {
    let (selected, light) = resolve_theme(theme, colorfgbg);
    if matches!(selected, None | Some("system")) && crate::terminal_palette::has_background() {
        return Ok(system_css(
            &crate::terminal_palette::colors(),
            if light {
                crate::terminal_palette::Appearance::Light
            } else {
                crate::terminal_palette::Appearance::Dark
            },
            false,
        )
        .into());
    }
    match selected {
        Some(name) if !crate::canvas::is_builtin_theme(name) => Ok(theme::load(
            files
                .get(name)
                .ok_or_else(|| format!("Theme not found: {name}"))?,
            light,
            &crate::terminal_palette::colors(),
            false,
        )?
        .into()),
        None | Some("system") => {
            // No reported background (tmux, SSH, terminals without OSC 11): keep the css
            // greys for neutral text, but take signal colours from the terminal's own
            // palette (ANSI indices) and draw no panel backgrounds, as Pi's system theme
            // does. Fixed navy/green/maroon ignored the user's palette and read badly.
            let base = theme_vars(theme, colorfgbg, files)?;
            let appearance = if light {
                crate::terminal_palette::Appearance::Light
            } else {
                crate::terminal_palette::Appearance::Dark
            };
            let generated = crate::system_theme::generate(&Default::default(), appearance);
            let overrides: std::collections::HashMap<&str, &str> = generated
                .colors
                .iter()
                .filter(|(token, color)| !color.is_empty() || crate::system_theme::is_background_token(token))
                .map(|(token, color)| (*token, color.as_str()))
                .collect();
            // Replace each overridden line in place, so every reader (including the
            // colour-blind remap, which takes the first declaration) sees one value.
            let mut css: String = base
                .lines()
                .map(|line| {
                    let key = line.strip_prefix("--").and_then(|l| l.split_once(':')).map(|(k, _)| k);
                    match key.and_then(|k| overrides.get_key_value(k)) {
                        Some((token, color)) => crate::system_theme::css_line(token, color),
                        None => line.to_owned(),
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            css.push('\n');
            for (token, color) in &overrides {
                if !base.contains(&format!("--{token}:")) {
                    css.push_str(&crate::system_theme::css_line(token, color));
                    css.push('\n');
                }
            }
            Ok(css.into())
        }
        _ => theme_vars(theme, colorfgbg, files),
    }
}

pub fn html(
    session: Snapshot<'_>,
    output: Option<&str>,
    theme: Option<&str>,
    files: &ThemeFiles,
    runtime: Option<(&Value, &Value)>,
) -> Result<PathBuf, Error> {
    if session.path.as_os_str().is_empty() {
        return Err("Cannot export in-memory session to HTML".into());
    }
    if !session.path.exists() {
        return Err("Nothing to export yet - start a conversation first".into());
    }
    let basename = session
        .path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    let output = output
        .filter(|s| !s.is_empty())
        .map(crate::path_input::normalize)
        .transpose()?
        .unwrap_or_else(|| {
            format!(
                "pi-session-{}.html",
                basename
                    .strip_suffix(".jsonl")
                    .filter(|stem| !stem.is_empty())
                    .unwrap_or(&basename)
            )
            .into()
        });
    let rendered_tools = session
        .renderers
        .map(|(commands, cwd)| commands.render_export_tools(session.entries, cwd))
        .unwrap_or(Value::Null);
    publish(&html_destination(&output)?, session.path, &session.header["id"], |out| {
        let vars = theme_vars(theme, std::env::var("COLORFGBG").ok().as_deref(), files)?;
        let color = |prefix: &str| {
            vars.lines()
                .find_map(|line| line.strip_prefix(prefix))
                .and_then(|value| value.strip_suffix(';'))
                .expect("bundled export background")
        };
        let css = include_str!("../assets/export/template.css")
            .replace("{{THEME_VARS}}", vars.trim_end())
            .replace("{{BODY_BG}}", color("--exportPageBg: "))
            .replace("{{CONTAINER_BG}}", color("--exportCardBg: "))
            .replace("{{INFO_BG}}", color("--exportInfoBg: "));
        let template = include_str!("../assets/export/template.html");
        let mut remaining = template;
        for (marker, replacement) in [
            ("{{CSS}}", css.as_str()),
            ("{{SESSION_DATA}}", ""),
            (
                "{{MARKED_JS}}",
                include_str!("../assets/export/vendor/marked.min.js"),
            ),
            (
                "{{HIGHLIGHT_JS}}",
                include_str!("../assets/export/vendor/highlight.min.js"),
            ),
            ("{{JS}}", include_str!("../assets/export/template.js")),
        ] {
            let (before, after) = remaining
                .split_once(marker)
                .expect("bundled template marker");
            out.write_all(before.as_bytes())?;
            if marker == "{{SESSION_DATA}}" {
                let mut data = EncoderWriter::new(&mut *out, &STANDARD);
                data.write_all(br#"{"header":"#)?;
                session.header.write(&mut data)?;
                data.write_all(br#","entries":["#)?;
                for (i, e) in session.entries.iter().enumerate() {
                    if i > 0 {
                        data.write_all(b",")?;
                    }
                    e.write(&mut data)?;
                }
                data.write_all(br#"],"leafId":"#)?;
                session.leaf.write(&mut data)?;
                if !rendered_tools.is_empty() {
                    data.write_all(br#","renderedTools":"#)?;
                    rendered_tools.write(&mut data)?;
                }
                if let Some((prompt, tools)) = runtime {
                    data.write_all(br#","systemPrompt":"#)?;
                    prompt.write(&mut data)?;
                    data.write_all(br#","tools":["#)?;
                    for (i, tool) in tools.members().enumerate() {
                        if i > 0 {
                            data.write_all(b",")?;
                        }
                        let function = &tool["function"];
                        exported_tool(function).write(&mut data)?;
                    }
                    data.write_all(b"]")?;
                }
                data.write_all(b"}")?;
                data.finish()?;
            } else {
                out.write_all(replacement.as_bytes())?;
            }
            remaining = after;
        }
        out.write_all(remaining.as_bytes())?;
        out.write_all(b"\n<!-- typo by dennisonbertram. Viewer from Pi v1.0.0.\n")?;
        for license in [
            include_str!("../tests/reference/LICENSE"),
            include_str!("../assets/export/vendor/marked.LICENSE"),
            include_str!("../assets/export/vendor/highlight.LICENSE"),
        ] {
            out.write_all(license.replace("--", "- -").as_bytes())?;
        }
        out.write_all(b"\n-->\n")?;
        Ok(())
    })?;
    Ok(output)
}

fn exported_tool(function: &Value) -> Value {
    let mut tool = Value::new_object();
    for key in ["name", "description", "parameters"] {
        if function.has_key(key) {
            tool[key] = function[key].clone();
        }
    }
    tool
}

pub fn jsonl(session: &Session, path: &str) -> Result<PathBuf, Error> {
    branch_jsonl(session, path, None)
}

pub(crate) fn branch_jsonl(
    session: &Session,
    path: &str,
    share_context: Option<(&Value, &Value)>,
) -> Result<PathBuf, Error> {
    let output = resolve(path)?;
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }
    publish(&output, &session.path, &session.header["id"], |out| {
        let header = object! {"type":"session",version:3,id:session.header["id"].clone(),timestamp:crate::session::timestamp(crate::session::millis()),cwd:session.header["cwd"].clone()};
        header.write(out)?;
        out.write_all(b"\n")?;
        let mut branch: Vec<_> = session.branch_entries().collect();
        branch.reverse();
        let mut parent = Value::Null;
        for entry in branch {
            let mut entry = entry.clone();
            entry["parentId"] = parent;
            parent = entry["id"].clone();
            entry.write(out)?;
            out.write_all(b"\n")?;
        }
        if let Some((prompt, definitions)) = share_context {
            let tools: Vec<_> = definitions
                .members()
                .map(|def| exported_tool(&def["function"]))
                .collect();
            let mut id = [0; 4];
            getrandom::getrandom(&mut id).map_err(|e| e.to_string())?;
            let entry = object! { type:"custom",customType:"pi.share",id:format!("{:08x}",u32::from_be_bytes(id)),parentId:parent,timestamp:header["timestamp"].clone(),data:{systemPrompt:prompt.clone(),tools:tools}};
            entry.write(out)?;
            out.write_all(b"\n")?;
        }
        Ok(())
    })?;
    Ok(output)
}

#[cfg(test)]
mod system_css_tests {
    use super::*;

    #[test]
    fn fallback_system_themes_keep_panels_visible() {
        // Used when the terminal does not report its colours (tmux, many SSH
        // sessions). Panels equal to the background hid code blocks and prompts.
        for (css, background) in [
            (include_str!("../assets/export/system-dark.css"), "#000000"),
            (include_str!("../assets/export/system-light.css"), "#ffffff"),
        ] {
            for token in ["selectedBg", "userMessageBg", "customMessageBg", "toolPendingBg", "toolSuccessBg", "toolErrorBg"] {
                let line = css.lines().find(|l| l.starts_with(&format!("--{token}:"))).unwrap();
                assert!(!line.contains(background), "{line}");
            }
        }
    }
    use crate::terminal_palette::{Appearance, Rgb, TerminalColors};

    fn sample() -> TerminalColors {
        let palette = [
            0x45475a, 0xe78284, 0xa6d189, 0xe5c890, 0x8caaee, 0xca9ee6, 0x81c8be,
            0xbabfc6, 0x515467, 0xe78284, 0xa6d189, 0xe5c890, 0x8caaee, 0xca9ee6,
            0x81c8be, 0xbabfc6,
        ];
        TerminalColors {
            foreground: Some(Rgb::new(0xcd, 0xd6, 0xf4)),
            background: Some(Rgb::new(0x1e, 0x1e, 0x2e)),
            palette: Some(
                palette
                    .into_iter()
                    .map(|color| {
                        Rgb::new((color >> 16) as u8, ((color >> 8) & 255) as u8, color as u8)
                    })
                    .collect(),
            ),
        }
    }

    #[test]
    fn export_resolves_defaults_and_derives_export_backgrounds() {
        let css = system_css(&sample(), Appearance::Dark, true);
        for line in [
            "--text: #cdd6f4;",
            "--userMessageText: #cdd6f4;",
            "--toolTitle: #cdd6f4;",
            "--userMessageBg: #203056;",
            "--exportPageBg: rgb(22, 34, 60);",
            "--exportCardBg: rgb(27, 41, 73);",
            "--exportInfoBg: rgb(52, 63, 86);",
        ] {
            assert!(css.lines().any(|candidate| candidate == line), "{line}\n{css}");
        }
    }

    #[test]
    fn terminal_css_keeps_default_foregrounds() {
        let css = system_css(&sample(), Appearance::Dark, false);
        for line in [
            "--text: ;",
            "--userMessageText: ;",
            "--toolTitle: ;",
            "--userMessageBg: #203056;",
        ] {
            assert!(css.lines().any(|candidate| candidate == line), "{line}\n{css}");
        }
    }
}

#[cfg(test)]
mod may_replace_tests {
    #[test]
    fn a_missing_output_folder_is_named() {
        let path = std::env::temp_dir().join(format!("typo-no-folder-{}/out.html", std::process::id()));
        let error = super::publish(&path, std::path::Path::new("none"), &json::JsonValue::from("s1"), |_| Ok(()))
            .unwrap_err()
            .to_string();
        assert!(error.contains(&path.display().to_string()), "{error}");
    }

    #[test]
    fn only_an_earlier_export_is_replaced() {
        let dir = std::env::temp_dir().join(format!("typo-may-replace-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let id = json::JsonValue::from("s1");
        let may = |name: &str, text: &str| {
            std::fs::write(dir.join(name), text).unwrap();
            super::may_replace(&dir.join(name), &id)
        };
        assert!(super::may_replace(&dir.join("new.html"), &id));
        assert!(may("empty", ""));
        let html = |data: &str| format!("<html><script id=\"session-data\" type=\"application/json\">{data}</script>");
        assert!(may("old.html", &html("eyJoZWFkZXIiOnsidHlwZSI6InNlc3Npb24iLCJpZCI6InMxIn19")));
        assert!(!may("other.html", &html("eyJoZWFkZXIiOnsidHlwZSI6InNlc3Npb24iLCJpZCI6InMyIn19")));
        assert!(may("old.jsonl", "{\"type\":\"session\",\"id\":\"s1\"}\n{}\n"));
        assert!(!may("other.jsonl", "{\"type\":\"session\",\"id\":\"s2\"}\n"));
        assert!(!may("calc.py", "print(1)\n"));
        assert!(!may("template.html", "<script id=\"session-data\" type=\"application/json\">{{SESSION_DATA}}</script>"));
        assert!(!super::may_replace(&dir, &id));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A conversation is as deep as it is long, so the viewer may not recurse per entry.
    /// Its tree functions run under `node`; without it there is nothing to run them with.
    #[test]
    fn the_viewer_builds_the_tree_of_a_long_conversation() {
        let script = include_str!("../assets/export/template.js");
        let from = script.find("      function buildTree()").unwrap();
        let to = script.find("      function buildTreePrefix(").unwrap();
        let program = format!(
            "const labelMap = new Map(); const byId = new Map(); const entries = [];\n\
             for (let i = 0; i < 100000; i++) entries.push({{ id: 'e' + i, parentId: i ? 'e' + (i - 1) : null, timestamp: i }});\n\
             for (const e of entries) byId.set(e.id, e);\n{}\n\
             const rows = flattenTree(buildTree(), buildActivePathIds('e99999'));\n\
             console.log(rows.length + ' ' + findNewestLeaf('e0'));",
            &script[from..to]
        );
        let path = std::env::temp_dir().join(format!("typo-viewer-{}.js", std::process::id()));
        std::fs::write(&path, program).unwrap();
        let output = std::process::Command::new("node").arg(&path).output();
        std::fs::remove_file(&path).unwrap();
        let Ok(output) = output else { return };
        assert_eq!(String::from_utf8_lossy(&output.stdout), "100000 e99999\n", "{}", String::from_utf8_lossy(&output.stderr));
    }

    /// The viewer renders what the file says: a foreign session may hold text where a number belongs.
    #[test]
    fn a_compaction_with_text_for_its_token_count_stays_text_in_the_viewer() {
        let script = include_str!("../assets/export/template.js");
        let cut = |a: &str, b: &str| {
            let from = script.find(a).unwrap();
            &script[from..from + script[from..].find(b).unwrap()]
        };
        let program = format!(
            "{}\n{}\n{}\n{}\n\
             const html = renderEntry({{ id: 'c1', type: 'compaction', timestamp: 1, summary: 's', tokensBefore: '<img src=x onerror=alert(1)>' }});\n\
             console.log(html.includes('<img') ? 'INJECTED' : 'ok');",
            cut("      function escapeHtml(", "      function sanitizeMarkdownUrl("),
            cut("      function formatTimestamp(", "      function replaceTabs("),
            cut("      function renderCopyLinkButton(", "      function renderEntry("),
            cut("      function renderEntry(", "      function computeStats("),
        );
        let path = std::env::temp_dir().join(format!("typo-viewer-text-{}.js", std::process::id()));
        std::fs::write(&path, program).unwrap();
        let output = std::process::Command::new("node").arg(&path).output();
        std::fs::remove_file(&path).unwrap();
        let Ok(output) = output else { return };
        assert_eq!(String::from_utf8_lossy(&output.stdout), "ok\n", "{}", String::from_utf8_lossy(&output.stderr));
    }
}
