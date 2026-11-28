//! Self-contained transcript exports. The bundled viewer is from Pi v1.0.0.
mod oklab;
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

// Publish the completed export with one rename so an interrupted write cannot truncate it.
fn publish(
    path: &Path,
    source: &Path,
    write: impl FnOnce(&mut BufWriter<fs::File>) -> Result<(), Error>,
) -> Result<(), Error> {
    if let Ok(file) = source.canonicalize()
        && path.canonicalize().ok().as_ref() == Some(&file)
    {
        return Err("Export path points to the active session file".into());
    }
    let mut random = [0; 16];
    getrandom::getrandom(&mut random).map_err(|e| e.to_string())?;
    let tmp = path.with_file_name(format!(".pi-port-{:032x}.tmp", u128::from_be_bytes(random)));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut out = BufWriter::new(options.open(&tmp)?);
    let result = (|| {
        write(&mut out)?;
        out.flush()?;
        drop(out);
        fs::rename(&tmp, path)?;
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
    args: &pi_port::Args,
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
    args: &pi_port::Args,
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

pub fn file(input: &str, output: Option<&str>, args: &pi_port::Args) -> Result<PathBuf, Error> {
    let path = resolve(input)?;
    if !path.exists() {
        return Err(format!("File not found: {}", path.display()).into());
    }
    let session = Session::read_export(path.clone()).map_err(|error| {
        if error.is::<crate::session::InvalidSessionHeader>() {
            format!("Session file is not a valid pi session: {}", path.display()).into()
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
    colorfgbg
        .and_then(|s| s.rsplit(';').next())
        .map(str::trim)
        .filter(|s| s.len() <= 2 && s.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|s| s.parse::<u8>().ok())
        .is_some_and(|n| matches!(n, 7 | 9..=15))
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

// System palettes are generated from Pi v1.0.0's indexed-color fallback for
// terminals that have not reported RGB colors. COLORFGBG chooses the background.
pub(crate) fn theme_vars(
    theme: Option<&str>,
    colorfgbg: Option<&str>,
    files: &ThemeFiles,
) -> Result<std::borrow::Cow<'static, str>, Error> {
    let (selected, light) = resolve_theme(theme, colorfgbg);
    Ok(match selected {
        Some("light") => include_str!("../assets/export/light.css"),
        None | Some("system") if light => include_str!("../assets/export/system-light.css"),
        None | Some("system") => include_str!("../assets/export/system-dark.css"),
        Some("dark") => include_str!("../assets/export/dark.css"),
        Some(name) => {
            return Ok(theme::load(
                files
                    .get(name)
                    .ok_or_else(|| format!("Theme not found: {name}"))?,
                light,
            )?
            .into());
        }
    }
    .into())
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
    publish(&html_destination(&output)?, session.path, |out| {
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
        out.write_all(b"\n<!-- pi-port by dennisonbertram. Viewer from Pi v1.0.0.\n")?;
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
    publish(&output, &session.path, |out| {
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
