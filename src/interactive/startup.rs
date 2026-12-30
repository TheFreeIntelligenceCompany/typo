//! Startup resource listings use the same discovered sources as the session.
use super::{Agent, Value, printable};
use std::{collections::BTreeMap, path::Path};

pub(super) fn display_path(path: &Path) -> String {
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
    let mut lines = vec![crate::canvas::muted(&format!(" [{title}]"))];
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
            // typo's own /dream prompt and typo skill ship inside the binary.
            _ if source == "builtin" => (3, "built-in"),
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
            printable(&label)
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
            lines.push(crate::canvas::muted(&format!("   {scope}")));
            for (package, mut paths) in sources {
                paths.sort();
                let indent = if package.is_empty() {
                    "     "
                } else {
                    lines.push(crate::canvas::dim(&format!("     {}", printable(package))));
                    "       "
                };
                lines.extend(
                    paths
                        .into_iter()
                        .map(|s| crate::canvas::dim(&format!("{indent}{s}"))),
                );
            }
        }
    } else {
        labels.sort();
        let summary = if labels.len() > 8 {
            let shown = labels[..6].join(", ");
            let rest = labels.len() - 6;
            if title == "Skills" {
                format!("{shown}, … (+{rest} more · /skill:<name>)")
            } else {
                format!("{shown}, … (+{rest} more)")
            }
        } else {
            labels.join(", ")
        };
        let wrap_w = super::terminal_width().saturating_sub(2).max(32);
        let wrapped = crate::session_picker::wrap_with_hang(&summary, "   ", "   ", wrap_w);
        for row in wrapped {
            lines.push(crate::canvas::dim(&row));
        }
    }
    Some(lines.join("\n"))
}

fn source_label(info: &json::JsonValue) -> String {
    let source = info["source"].as_str().unwrap_or("local");
    let scope = info["scope"].as_str().unwrap_or("project");
    if source == "local" {
        return match scope {
            "user" => "user".into(),
            "project" => "project".into(),
            "temporary" => "path (temp)".into(),
            _ => "path".into(),
        };
    }
    if source == "cli" {
        return if scope == "temporary" {
            "path (temp)".into()
        } else {
            "path".into()
        };
    }
    let scope = match scope {
        "user" => Some("user"),
        "project" => Some("project"),
        "temporary" => Some("temp"),
        _ => None,
    };
    scope.map_or_else(|| source.to_owned(), |scope| format!("{source} ({scope})"))
}

fn diagnostic_path(agent: &Agent, path: &std::path::Path) -> String {
    let Some(info) = agent.prompt_resources.skills.source_info(path) else {
        return display_path(path);
    };
    format!("{} {}", source_label(info), display_path(path))
}

fn skill_diagnostics(agent: &Agent) -> Option<String> {
    let diagnostics = agent.prompt_resources.skills.diagnostics();
    if diagnostics.is_empty() {
        return None;
    }
    let mut collisions: Vec<(&str, Vec<&crate::skills::Diagnostic>)> = Vec::new();
    let mut other = Vec::new();
    for diagnostic in diagnostics {
        if let Some(collision) = &diagnostic.collision {
            if let Some((_, group)) = collisions
                .iter_mut()
                .find(|(name, _)| *name == collision.name)
            {
                group.push(diagnostic);
            } else {
                collisions.push((&collision.name, vec![diagnostic]));
            }
        } else {
            other.push(diagnostic);
        }
    }
    let mut lines = Vec::new();
    for (name, group) in collisions {
        let Some(first) = group
            .first()
            .and_then(|diagnostic| diagnostic.collision.as_ref())
        else {
            continue;
        };
        lines.push(format!("  \"{name}\" collision:"));
        lines.push(format!("    ✓ {}", diagnostic_path(agent, &first.winner)));
        for diagnostic in group {
            let Some(collision) = &diagnostic.collision else {
                continue;
            };
            lines.push(format!(
                "    ✗ {} (skipped)",
                diagnostic_path(agent, &collision.loser)
            ));
        }
    }
    for diagnostic in other {
        lines.push(format!("  {}", diagnostic_path(agent, &diagnostic.path)));
        lines.push(format!("    {}", printable(&diagnostic.message).replace('\n', "\n    ")));
    }
    Some(format!("[Skill conflicts]\n{}", lines.join("\n")))
}

pub(super) fn details(agent: &Agent) -> Vec<(bool, String)> {
    let expanded =
        agent.settings.verbose || agent.settings.transcript_display.lock().unwrap().expanded;
    let r = &agent.prompt_resources;
    let mut rows = Vec::new();
    if agent.settings.show_startup_details {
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
            let wrap_w = super::terminal_width().saturating_sub(2).max(32);
            let body = if expanded {
                paths
                    .iter()
                    .map(|p| crate::canvas::dim(&format!("   {p}")))
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                crate::session_picker::wrap_with_hang(&paths.join(", "), "   ", "   ", wrap_w)
                    .into_iter()
                    .map(|r| crate::canvas::dim(&r))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            rows.push((
                false,
                format!("{}\n{body}", crate::canvas::muted(" [Context]")),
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
    }
    if let Some(text) = skill_diagnostics(agent) {
        rows.push((false, text));
    }
    let mut diagnostics = r.templates.diagnostics.clone();
    for command in &r.templates.commands {
        let (name, info) = (command["name"].as_str().unwrap_or(""), &command["sourceInfo"]);
        if info["source"] != "builtin" && crate::editor_completion::is_builtin(name) {
            let message = format!("/{name} is a built-in command, so this template cannot run; rename the file");
            diagnostics.push((info["path"].as_str().unwrap_or(name).into(), message));
        }
    }
    if !diagnostics.is_empty() {
        let mut lines = vec!["[Prompt conflicts]".to_owned()];
        for (path, message) in &diagnostics {
            lines.push(format!("  {}", display_path(path)));
            lines.push(format!("    {}", printable(message)));
        }
        rows.push((false, lines.join("\n")));
    }
    if !r.agents.diagnostics.is_empty() {
        let mut lines = vec!["[Agent files not loaded]".to_owned()];
        for (path, message) in &r.agents.diagnostics {
            lines.push(format!("  {}", display_path(path)));
            lines.push(format!("    {}", printable(message)));
        }
        rows.push((false, lines.join("\n")));
    }
    if let Some(message) = &agent.model_fallback_message {
        rows.push((false, format!("Warning: {}", printable(message))));
    }
    rows
}

#[cfg(test)]
mod agent_file_tests {
    #[test]
    fn a_broken_agent_file_is_named_at_start_and_when_chosen() {
        let args = crate::Args { offline: true, no_context_files: true, no_extensions: true, no_session: true, ..Default::default() };
        let mut agent = crate::agent::Agent::load(&args, None).unwrap();
        std::sync::Arc::make_mut(&mut agent.prompt_resources).agents.diagnostics.push(("/tmp/bad.md".into(), "unclosed YAML frontmatter".into()));
        assert!(super::details(&agent).iter().any(|(_, row)| row.contains("bad.md") && row.contains("unclosed YAML frontmatter")));
        assert!(agent.agent_not_found("bad").contains("was not loaded: unclosed YAML frontmatter"));
    }
}
