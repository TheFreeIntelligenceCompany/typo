//! Startup resource listings use the same discovered sources as the session.
use super::{Agent, Value, printable};
use std::{collections::BTreeMap, path::Path};

fn display_path(path: &Path) -> String {
    let shown = crate::path_input::home_dir()
        .and_then(|home| path.strip_prefix(home).ok())
        .map(|relative| Path::new("~").join(relative));
    printable(&shown.as_deref().unwrap_or(path).to_string_lossy())
}

fn extension_path(path: &Path) -> &Path {
    if matches!(
        path.file_name().and_then(|s| s.to_str()),
        Some("index.ts" | "index.js")
    ) {
        path.parent().unwrap_or(path)
    } else {
        path
    }
}

fn listed_section<'a>(
    title: &str,
    items: impl Iterator<Item = (&'a str, &'a Value)>,
    expanded: bool,
) -> Option<String> {
    let items: Vec<_> = items.collect();
    if items.is_empty() {
        return None;
    }
    let mut lines = vec![format!("[{title}]")];
    let mut groups = BTreeMap::new();
    let mut labels = Vec::new();
    for (name, info) in &items {
        let path = Path::new(info["path"].as_str().unwrap_or(""));
        let path = if title == "Extensions" {
            extension_path(path)
        } else {
            path
        };
        let source = info["source"].as_str().unwrap_or("");
        let package = source.starts_with("npm:") || source.starts_with("git:");
        let label = match title {
            "Prompts" => format!("/{name}"),
            "Skills" => name.trim_start_matches("skill:").to_string(),
            _ if expanded => String::new(),
            _ if package => {
                let source = crate::packages::display_source(source);
                let path = info["baseDir"]
                    .as_str()
                    .and_then(|base| path.strip_prefix(base).ok())
                    .unwrap_or(path);
                let path = path.strip_prefix("extensions").unwrap_or(path);
                if path.as_os_str().is_empty() {
                    source
                } else {
                    format!("{source}:{}", path.to_string_lossy())
                }
            }
            _ => {
                let mut suffix = path
                    .file_name()
                    .map(std::path::PathBuf::from)
                    .unwrap_or_default();
                let mut ancestors = path.ancestors().skip(1);
                while items
                    .iter()
                    .filter(|(_, other)| {
                        extension_path(Path::new(other["path"].as_str().unwrap_or("")))
                            .ends_with(&suffix)
                    })
                    .count()
                    > 1
                {
                    let Some(part) = ancestors.next().and_then(Path::file_name) else {
                        break;
                    };
                    suffix = Path::new(part).join(suffix);
                }
                suffix.to_string_lossy().into_owned()
            }
        };
        if !expanded {
            labels.push(printable(&label));
            continue;
        }
        let scope = match info["scope"].as_str() {
            Some("user") => (0, "user"),
            Some("project") => (1, "project"),
            _ => (2, "path"),
        };
        let path = if package {
            info["baseDir"]
                .as_str()
                .and_then(|base| path.strip_prefix(base).ok())
                .unwrap_or(path)
        } else {
            path
        };
        let item = if title == "Prompts" {
            label
        } else {
            display_path(path)
        };
        groups
            .entry(scope)
            .or_insert_with(BTreeMap::new)
            .entry(if package { source } else { "" })
            .or_insert_with(Vec::new)
            .push(item);
    }
    if expanded {
        for ((_, scope), sources) in groups {
            lines.push(format!("  {scope}"));
            for (package, mut paths) in sources {
                paths.sort();
                let indent = if package.is_empty() {
                    "    "
                } else {
                    lines.push(format!("    {}", printable(package)));
                    "      "
                };
                lines.extend(paths.into_iter().map(|s| format!("{indent}{s}")));
            }
        }
    } else {
        labels.sort();
        lines.push(format!("  {}", labels.join(", ")));
    }
    Some(lines.join("\n"))
}

pub(super) fn details(agent: &Agent) -> Vec<(bool, String)> {
    let diagnostics = &agent.prompt_resources.templates.diagnostics;
    let prompt_warnings = || {
        let mut lines = vec!["[Prompt conflicts]".to_owned()];
        for (path, message) in diagnostics {
            lines.push(format!("  {}", display_path(path)));
            lines.push(format!("    {}", printable(message)));
        }
        (false, lines.join("\n"))
    };
    if !agent.settings.show_startup_details {
        return (!diagnostics.is_empty()).then(prompt_warnings).into_iter().collect();
    }
    let expanded =
        agent.settings.verbose || agent.settings.transcript_display.lock().unwrap().expanded;
    let r = &agent.prompt_resources;
    let mut rows = Vec::new();
    if !r.context_paths.is_empty() {
        let paths = r
            .context_paths
            .iter()
            .map(|path| {
                if !expanded && let Ok(relative) = path.strip_prefix(&agent.settings.shell.cwd) {
                    return printable(&relative.to_string_lossy());
                }
                display_path(path)
            })
            .collect::<Vec<_>>();
        rows.push((
            false,
            format!(
                "[Context]\n  {}",
                paths.join(if expanded { "\n  " } else { ", " })
            ),
        ));
    }
    for (name, commands) in [
        ("Skills", &r.skills.commands),
        ("Prompts", &r.templates.commands),
    ] {
        if let Some(text) = listed_section(
            name,
            commands
                .iter()
                .filter_map(|c| Some((c["name"].as_str()?, &c["sourceInfo"]))),
            expanded,
        ) {
            rows.push((false, text));
        }
    }
    if let Some(text) = listed_section(
        "Extensions",
        r.extension_sources.iter().map(|info| ("", info)),
        expanded,
    ) {
        rows.push((false, text));
    }
    if !diagnostics.is_empty() {
        rows.push(prompt_warnings());
    }
    rows
}
