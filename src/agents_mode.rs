//! First-class Agent / Mode definitions discovered from `.pi/agents/*.md` and
//! `~/.typo/agent/agents/*.md` (Claude-style agent personas with YAML frontmatter
//! and Markdown system-prompt instructions).

use crate::resources::Resources;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentMode {
    pub name: String,
    pub description: String,
    pub harness: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub thinking: Option<String>,
    pub service_tier: Option<String>,
    pub tools: Option<Vec<String>>,
    pub read_only: Option<bool>,
    pub replace_system_prompt: bool,
    pub max_subagent_depth: Option<u32>,
    pub instructions: String,
    pub path: PathBuf,
    pub scope: String,
}

pub(crate) type RoleLimits = std::collections::HashMap<String, (bool, Option<Vec<String>>)>;

#[derive(Clone, Debug, Default)]
pub struct AgentModes {
    pub modes: Vec<AgentMode>,
    pub diagnostics: Vec<(PathBuf, String)>,
}

impl AgentModes {
    /// Discover agent/mode definitions from user (`~/.typo/agent/agents`) and
    /// trusted project (`<cwd>/.pi/agents`) roots. Project definitions override
    /// user definitions with the same name (case-insensitive).
    pub fn load(resources: &Resources) -> Self {
        Self::load_from_dirs(&resources.agent, &resources.cwd, resources.trusted)
    }

    pub fn load_from_dirs(agent_dir: &Path, cwd: &Path, trusted: bool) -> Self {
        let mut by_key: HashMap<String, AgentMode> = HashMap::new();
        let mut diagnostics = Vec::new();

        // Load built-in agents first, then user scope, then trusted project scope so
        // user and project definitions can override built-in personas cleanly.
        let mut roots: Vec<(PathBuf, &str)> = vec![
            (agent_dir.join("builtin").join("agents"), "builtin"),
            (agent_dir.join("agents"), "user"),
        ];
        if trusted {
            roots.push((cwd.join(".pi").join("agents"), "project"));
        }

        for (dir, scope) in roots {
            if !dir.is_dir() {
                continue;
            }
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            let mut files: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file()
                        && p.extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case("md"))
                })
                .collect();
            files.sort();
            for path in files {
                match parse_agent_file(&path, scope) {
                    Ok(mode) => {
                        by_key.insert(mode.name.to_ascii_lowercase(), mode);
                    }
                    Err(err) => {
                        diagnostics.push((path, err));
                    }
                }
            }
        }

        let mut modes: Vec<AgentMode> = by_key.into_values().collect();
        modes.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
        Self { modes, diagnostics }
    }

    pub fn find(&self, name: &str) -> Option<&AgentMode> {
        let needle = name.trim().to_ascii_lowercase();
        self.modes
            .iter()
            .find(|m| m.name.to_ascii_lowercase() == needle)
    }

    /// Groups and workflows use the built-in roles. When the user has an agent file
    /// with the same name, its limits still apply: (read-only, tools), by role.
    pub(crate) fn role_limits(&self) -> RoleLimits {
        let coding = |t: &String| ["bash", "edit", "write"].contains(&t.as_str());
        self.modes
            .iter()
            .map(|m| {
                let read_only = m.read_only == Some(true)
                    || m.tools.as_ref().is_some_and(|tools| !tools.iter().any(coding));
                (m.name.to_ascii_lowercase(), (read_only, m.tools.clone()))
            })
            .collect()
    }

    /// Format `<available_agents>` system-prompt block when at least one user or
    /// project agent definition is loaded; returns empty string otherwise (preserving
    /// exact Pi 1.0.0 system prompt when no custom agents exist).
    pub fn prompt_block(&self) -> String {
        if !self.modes.iter().any(|m| m.scope != "builtin") {
            return String::new();
        }
        let mut out = String::from(
            "The following specialized agent modes are available. You can invoke them via `subagent(agent: \"<name>\", task: \"...\")` or the user can switch the main session with `/agent <name>`:\n<available_agents>\n",
        );
        for m in &self.modes {
            let mut attrs = Vec::new();
            if let Some(harness) = &m.harness {
                attrs.push(format!("harness={harness}"));
            }
            if let Some(model) = &m.model {
                if let Some(prov) = &m.provider {
                    attrs.push(format!("model={prov}/{model}"));
                } else {
                    attrs.push(format!("model={model}"));
                }
            }
            if m.read_only == Some(true) {
                attrs.push("mode=read_only".to_owned());
            }
            let attr_str = if attrs.is_empty() {
                String::new()
            } else {
                format!(" [{}]", attrs.join(", "))
            };
            let desc = if m.description.is_empty() {
                "Custom agent mode"
            } else {
                m.description.as_str()
            };
            out.push_str(&format!("- `{}` ({}){attr_str}: {desc}\n", m.name, m.scope));
        }
        out.push_str("</available_agents>");
        out
    }
}

pub fn parse_agent_file(path: &Path, scope: &str) -> Result<AgentMode, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("failed to read agent file: {e}"))?;
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("agent")
        .trim()
        .to_owned();
    parse_agent_markdown(&raw, &stem, path, scope)
}

pub fn parse_agent_markdown(
    raw: &str,
    default_name: &str,
    path: &Path,
    scope: &str,
) -> Result<AgentMode, String> {
    let text = raw.replace("\r\n", "\n");
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let fence = |line: &str| line.trim_end() == "---";
    let mut lines = text.split_inclusive('\n');
    let opening = lines.next().filter(|line| fence(line));
    let (frontmatter, body) = if let Some(opening) = opening {
        let start = opening.len();
        let mut end = start;
        let Some(closing) = lines.find(|line| {
            let found = fence(line);
            if !found {
                end += line.len();
            }
            found
        }) else {
            return Err("unclosed YAML frontmatter (`---` missing closing fence)".to_owned());
        };
        (Some(&text[start..end]), text[end + closing.len()..].trim())
    } else {
        (None, text.trim())
    };

    let mut name = default_name.to_owned();
    let mut description = String::new();
    let mut harness: Option<String> = None;
    let mut provider: Option<String> = None;
    let mut model: Option<String> = None;
    let mut thinking: Option<String> = None;
    let mut service_tier: Option<String> = None;
    let mut tools: Option<Vec<String>> = None;
    let mut read_only: Option<bool> = None;
    let mut replace_system_prompt = false;
    let mut max_subagent_depth: Option<u32> = None;

    if let Some(fm) = frontmatter {
        // A key with no value on its line owns the indented lines and list items below it, and a
        // `|` or `>` owns the indented text. Only `tools` reads its list; the rest is skipped.
        let mut open_key: Option<String> = None;
        let mut block: Option<(String, bool, Vec<&str>)> = None;
        let mut lines = fm.lines().peekable();
        while let Some(line) = lines.next() {
            let trimmed = line.trim();
            let indented = line.starts_with([' ', '\t']);
            if let Some((key, folded, collected)) = &mut block {
                if indented || trimmed.is_empty() {
                    collected.push(trimmed);
                }
                if lines.peek().is_none_or(|next| !next.trim().is_empty() && !next.starts_with([' ', '\t'])) {
                    if key == "description" {
                        description = collected.join(if *folded { " " } else { "\n" }).trim().to_owned();
                    }
                    block = None;
                }
                if indented || trimmed.is_empty() {
                    continue;
                }
            }
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some(key) = &open_key
                && (indented || trimmed.starts_with("- "))
            {
                if key == "tools"
                    && let Some(item) = trimmed.strip_prefix("- ")
                {
                    let clean = unquote(without_comment(item.trim()));
                    if !clean.is_empty() {
                        tools.get_or_insert_with(Vec::new).push(clean);
                    }
                }
                continue;
            }
            open_key = None;
            let Some((k, v)) = trimmed.split_once(':') else {
                // A plain value carried onto the next line.
                if indented {
                    continue;
                }
                return Err(format!("invalid frontmatter line (expected `key: value`): {trimmed}"));
            };
            let header = v.trim();
            if header.starts_with(['|', '>']) && header.len() <= 2 {
                let key = k.trim().to_ascii_lowercase();
                if lines.peek().is_some_and(|next| next.starts_with([' ', '\t']) || next.trim().is_empty()) {
                    block = Some((key, header.starts_with('>'), Vec::new()));
                }
                continue;
            }
            if header.is_empty() {
                open_key = Some(k.trim().to_ascii_lowercase());
            }
            let key = k.trim().to_ascii_lowercase();
            // As in YAML, ` #` after a value starts a comment. A description is prose.
            let val = unquote(if key == "description" { v.trim() } else { without_comment(v.trim()) });
            match key.as_str() {
                "name" if !val.is_empty() => name = val,
                "description" => description = val,
                "harness" if !val.is_empty() => {
                    let canon = crate::harness::canonical_harness_id(&val);
                    if canon != "typo" {
                        harness = Some(canon);
                    }
                }
                "provider" if !val.is_empty() => {
                    if let Some(rest) = val.strip_prefix("harness:") {
                        let canon = crate::harness::canonical_harness_id(rest);
                        if canon != "typo" {
                            harness = Some(canon);
                        }
                    } else {
                        provider = Some(val);
                    }
                }
                "model" if !val.is_empty() => {
                    if let Some(rest) = val.strip_prefix("harness:") {
                        if let Some((h, inner)) = rest.split_once('/') {
                            let canon = crate::harness::canonical_harness_id(h);
                            if canon != "typo" {
                                harness = Some(canon);
                            }
                            if !inner.trim().is_empty() {
                                model = Some(inner.trim().to_owned());
                            }
                        } else {
                            let canon = crate::harness::canonical_harness_id(rest);
                            if canon != "typo" {
                                harness = Some(canon);
                            }
                        }
                    } else if let Some((p, m)) = val.split_once('/')
                        && provider.is_none()
                    {
                        provider = Some(p.trim().to_owned());
                        model = Some(m.trim().to_owned());
                    } else {
                        model = Some(val);
                    }
                }
                "thinking" | "thinkinglevel" | "thinking_level" if !val.is_empty() => {
                    thinking = Some(val.to_ascii_lowercase());
                }
                "servicetier" | "service_tier" | "fast" if !val.is_empty() => {
                    service_tier = Some(val.to_ascii_lowercase());
                }
                "mode" => match val.to_ascii_lowercase().as_str() {
                    "read_only" | "readonly" | "read-only" | "review" | "audit" => {
                        read_only = Some(true);
                    }
                    "coding" | "write" | "full" => read_only = Some(false),
                    "" => {}
                    other => {
                        return Err(format!(
                            "invalid `mode: {other}` (expected `coding` or `read_only`)"
                        ));
                    }
                },
                "read_only" | "readonly" => match val.to_ascii_lowercase().as_str() {
                    "true" | "yes" | "1" => read_only = Some(true),
                    "false" | "no" | "0" => read_only = Some(false),
                    other => return Err(format!("invalid boolean for `{key}`: {other}")),
                },
                "replace_system_prompt" | "replace_prompt" | "replacesystemprompt" => {
                    match val.to_ascii_lowercase().as_str() {
                        "true" | "yes" | "1" => replace_system_prompt = true,
                        "false" | "no" | "0" => replace_system_prompt = false,
                        other => return Err(format!("invalid boolean for `{key}`: {other}")),
                    }
                }
                "maxsubagentdepth" | "max_subagent_depth" if !val.is_empty() => {
                    let parsed = val.parse::<u32>().map_err(|_| {
                        format!("invalid integer for `{key}`: {val}")
                    })?;
                    max_subagent_depth = Some(parsed);
                }
                "tools" => {
                    if val.is_empty() {
                        tools = Some(Vec::new());
                    } else {
                        let inner = val
                            .strip_prefix('[')
                            .and_then(|s| s.strip_suffix(']'))
                            .unwrap_or(&val);
                        let list: Vec<String> = inner
                            .split(',')
                            .map(|s| unquote(s.trim()))
                            .filter(|s| !s.is_empty())
                            .collect();
                        tools = Some(list);
                    }
                }
                _ => {}
            }
        }
    }

    if name.trim().is_empty() {
        return Err("agent name cannot be empty".to_owned());
    }
    Ok(AgentMode {
        name,
        description,
        harness,
        provider,
        model,
        thinking,
        service_tier,
        // Claude Code agent files spell the same tools `Read`, `Grep` or `Bash`.
        tools: tools.map(|tools| {
            tools
                .into_iter()
                .map(|t| {
                    let lower = t.to_ascii_lowercase();
                    let builtin = ["read", "grep", "find", "ls", "bash", "edit", "write"];
                    if builtin.contains(&lower.as_str()) { lower } else { t }
                })
                .collect()
        }),
        read_only,
        replace_system_prompt,
        max_subagent_depth,
        instructions: body.to_owned(),
        path: path.to_path_buf(),
        scope: scope.to_owned(),
    })
}

fn without_comment(value: &str) -> &str {
    if value.starts_with('#') {
        return "";
    }
    // A quoted value or a list may hold ` #` itself: look only after it closes.
    let closes = match value.chars().next() {
        Some('[') => Some(']'),
        Some(quote @ ('"' | '\'')) => Some(quote),
        _ => None,
    };
    let from = closes.and_then(|end| value[1..].find(end)).map_or(0, |at| at + 2);
    match value[from..].find(" #").into_iter().chain(value[from..].find("\t#")).min() {
        Some(at) => value[..from + at].trim_end(),
        None => value,
    }
}

fn unquote(s: &str) -> String {
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        s[1..s.len() - 1].to_owned()
    } else {
        s.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_text_and_lists_under_other_keys_do_not_reject_the_file() {
        let raw = "---\nname: r\ndescription: |\n  Reviews code.\n  mode: not a key\nskills:\n  - a\n  - b\nmetadata:\n  owner: me\nmode: read_only\ntools:\n  - read\n---\nReview.";
        let mode = parse_agent_markdown(raw, "r", Path::new("r.md"), "user").unwrap();
        assert_eq!(mode.description, "Reviews code.\nmode: not a key");
        assert_eq!(mode.read_only, Some(true));
        assert_eq!(mode.tools.as_deref(), Some(&["read".to_owned()][..]));
    }

    #[test]
    fn a_byte_order_mark_or_padded_fence_does_not_drop_the_limits() {
        for raw in [
            "\u{feff}---\nmode: read_only\ntools: [read]\n---\nReview.",
            "--- \nmode: read_only\ntools: [read]\n---  \nReview.",
        ] {
            let mode = parse_agent_markdown(raw, "r", Path::new("r.md"), "user").unwrap();
            assert_eq!(mode.read_only, Some(true), "{raw:?}");
            assert_eq!(mode.tools.as_deref(), Some(&["read".to_owned()][..]));
            assert_eq!(mode.instructions, "Review.");
        }
    }

    #[test]
    fn a_group_item_keeps_the_limit_of_the_users_agent_file() {
        let mode = |name: &str, extra: &str| {
            let src = format!("---\nname: {name}\ndescription: d\n{extra}\n---\n\nDo it.\n");
            parse_agent_markdown(&src, name, Path::new("/tmp/a.md"), "user").unwrap()
        };
        let modes = AgentModes {
            modes: vec![
                mode("reviewer", "mode: read_only"),
                mode("scout", "tools: [Read, Grep]"),
                mode("worker", "tools: [read, edit]"),
            ],
            diagnostics: Vec::new(),
        };
        let limits = modes.role_limits();
        let tools = |names: &[&str]| Some(names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>());
        assert_eq!(limits["reviewer"], (true, None));
        assert_eq!(limits["scout"], (true, tools(&["read", "grep"])));
        assert_eq!(limits["worker"], (false, tools(&["read", "edit"])));
        assert!(!limits.contains_key("planner"));
    }

    #[test]
    fn parses_agent_markdown_with_frontmatter_and_tools() {
        let src = "---\nname: security-auditor\ndescription: Audits smart contracts and auth paths\nmodel: anthropic/claude-sonnet-4-5\nthinking: high\nmode: read_only\ntools: [read, grep, find]\n---\n\nAlways verify authorization checks and boundary conditions.\n";
        let mode = parse_agent_markdown(
            src,
            "fallback",
            Path::new("/tmp/security-auditor.md"),
            "project",
        )
        .expect("valid agent");
        assert_eq!(mode.name, "security-auditor");
        assert_eq!(mode.description, "Audits smart contracts and auth paths");
        assert_eq!(mode.provider.as_deref(), Some("anthropic"));
        assert_eq!(mode.model.as_deref(), Some("claude-sonnet-4-5"));
        assert_eq!(mode.thinking.as_deref(), Some("high"));
        assert_eq!(mode.read_only, Some(true));
        assert_eq!(
            mode.tools.as_deref(),
            Some(&["read".to_owned(), "grep".to_owned(), "find".to_owned()][..])
        );
        assert!(mode.instructions.contains("authorization checks"));
    }

    #[test]
    fn reports_unclosed_frontmatter_as_diagnostic() {
        let err = parse_agent_markdown(
            "---\nname: broken\ndescription: missing fence\n",
            "broken",
            Path::new("/tmp/broken.md"),
            "project",
        )
        .unwrap_err();
        assert!(err.contains("unclosed YAML frontmatter"), "{err}");
    }

    #[test]
    fn parses_replace_system_prompt_flag() {
        let md = "---\nname: coordinator\ndescription: Pure orchestrator\nreplace_system_prompt: true\ntools:\n  - subagent\n  - send_message\n---\nCoordinate workers only.\n";
        let mode = parse_agent_markdown(md, "fallback", Path::new("coordinator.md"), "builtin")
            .expect("valid markdown");
        assert!(mode.replace_system_prompt);
        assert_eq!(
            mode.tools.as_deref(),
            Some(&["subagent".to_owned(), "send_message".to_owned()][..])
        );
    }

    #[test]
    fn a_comment_after_a_value_is_not_part_of_it() {
        let raw = "---\nname: r # short\ndescription: Fixes issue #12\nmode: read_only # never edits\nmodel: \"acme/m-1\" # pinned\ntools: [read, grep] # look only\n---\nReview.";
        let mode = parse_agent_markdown(raw, "r", Path::new("r.md"), "user").unwrap();
        assert_eq!((mode.name.as_str(), mode.model.as_deref()), ("r", Some("m-1")));
        assert_eq!(mode.description, "Fixes issue #12");
        assert_eq!(mode.tools, Some(vec!["read".to_owned(), "grep".to_owned()]));
    }
}
