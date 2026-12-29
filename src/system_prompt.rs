use crate::resources::{Resources, read_text};
use std::{
    collections::HashSet,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

pub(crate) const DEFAULT_PREAMBLE: &str = concat!(
    "You are an expert coding assistant operating inside Typo, a coding agent harness. ",
    "You help users by reading files, running commands, editing code, and writing new files.\n\n",
    "- Read the relevant code before changing it. Keep the existing interface and style, and follow explicit format requirements literally.\n",
    "- Ask the user only when the decision is theirs to make. Otherwise pick a sensible default and say what you chose.\n",
    "- Before spawning subagents or starting a multi-file edit batch, give the user a one-sentence heads-up on what you are about to do, and pass a short plain-English `description` on bash calls.\n",
    "- For bulk work, process inputs on disk in one pass with a single process, and try a slow transformation on a small copy first.\n",
    "- If a required runtime is missing, use a temporary standalone one when practical.\n",
    "- Check each requirement with the smallest conclusive test: run the program or its tests on a small example and one edge case. ",
    "Run stress tests only when asked. Report anything you could not run.\n",
    "- Stop once the request is done and checked.",
);

fn js_trim(text: &str) -> &str {
    text.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

/// Pi renders a prompt snippet as one whitespace-normalized line.
pub(crate) fn normalize_snippet(text: &str) -> Option<String> {
    let line = text
        .split(|c: char| c.is_whitespace() || c == '\u{feff}')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (!line.is_empty()).then_some(line)
}

/// Pi trims, drops empty, and deduplicates each tool's prompt guidelines.
pub(crate) fn normalize_guidelines(guidelines: &[json::JsonValue]) -> Vec<String> {
    let mut unique = HashSet::new();
    guidelines
        .iter()
        .filter_map(json::JsonValue::as_str)
        .map(js_trim)
        .filter(|guideline| !guideline.is_empty())
        .filter(|guideline| unique.insert(guideline.to_owned()))
        .map(str::to_owned)
        .collect()
}

/// The instruction files Typo loads from each folder, in the order it looks for them.
pub(crate) const CONTEXT_FILES: [&str; 5] = [
    "AGENTS.override.md",
    "AGENTS.md",
    "AGENTS.MD",
    "CLAUDE.md",
    "CLAUDE.MD",
];

/// The system prompt files Typo loads from the agent folder and a project's `.pi`.
pub(crate) const PROMPT_FILES: [&str; 2] = ["SYSTEM.md", "APPEND_SYSTEM.md"];

fn context_path(dir: &Path) -> Option<PathBuf> {
    CONTEXT_FILES
    .into_iter()
    .map(|f| dir.join(f))
    .find(|p| fs::symlink_metadata(p).is_ok_and(|metadata| metadata.file_type().is_file()))
}

/// Context files may live in an untrusted checkout. Open the file itself without
/// following a link and cap the bytes read, including when it grows during startup.
fn read_context_file(path: &Path) -> Option<String> {
    const LIMIT: u64 = 64 * 1024 * 1024;
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(
            (rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32,
        );
    }
    let result = (|| -> std::io::Result<Vec<u8>> {
        let file = options.open(path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.len() > LIMIT {
            return Err(std::io::Error::other("not a regular context file under 64 MiB"));
        }
        let mut bytes = Vec::new();
        file.take(LIMIT + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > LIMIT {
            return Err(std::io::Error::other("context file grew beyond 64 MiB while reading"));
        }
        Ok(bytes)
    })();
    match result {
        Ok(bytes) => Some(
            String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))
                .into_owned(),
        ),
        Err(error) => {
            eprintln!("Warning: Could not read {}: {error}", path.display());
            None
        }
    }
}

/// In a nested linked worktree, the checked-out instruction file shadows its main-tree copy.
fn shadowed(cwd: &Path) -> Option<PathBuf> {
    let root = cwd.ancestors().find(|a| a.join(".git").exists())?;
    let gitfile = fs::read_to_string(root.join(".git")).ok()?;
    let gitdir = root.join(gitfile.trim().strip_prefix("gitdir: ")?);
    let common = fs::read_to_string(gitdir.join("commondir")).ok()?;
    let common = gitdir.join(common.trim()).canonicalize().ok()?;
    let main = common.parent()?;
    if !root.starts_with(main) || root == main || main.join(".git").canonicalize().ok()? != common {
        return None;
    }
    Some(main.join(context_path(root)?.file_name()?))
}
fn context(r: &Resources, loaded: &mut Vec<PathBuf>) -> (String, json::JsonValue) {
    let skip = shadowed(&r.cwd);
    let mut paths = HashSet::new();
    let mut files = Vec::new();
    let mut loaded_files = Vec::new();
    let dirs: Vec<_> = r.cwd.ancestors().collect();
    for dir in std::iter::once(r.agent.as_path()).chain(dirs.into_iter().rev()) {
        if let Some(path) = context_path(dir)
            && skip.as_ref() != Some(&path)
            && paths.insert(path.clone())
            && let Some(content) = read_context_file(&path)
        {
            loaded.push(path.clone());
            files.push(format!(
                "<project_instructions path=\"{}\">\n{content}\n</project_instructions>",
                path.display()
            ));
            loaded_files.push(json::object! {path:path.to_string_lossy().as_ref(), content:content});
        }
    }
    let body = if files.is_empty() {
        String::new()
    } else {
        format!(
            "Project-specific instructions and guidelines:\n\n{}",
            files.join("\n\n")
        )
    };
    (body, loaded_files.into())
}

fn resolve(input: &str, cwd: &Path, loaded: &mut Vec<PathBuf>) -> String {
    let path = cwd.join(input);
    if path.is_file()
        && let Some(content) = read_text(&path)
    {
        loaded.push(path);
        return content;
    }
    input.to_owned()
}
fn section(sections: &mut json::JsonValue, name: &str, body: &str) {
    if !body.is_empty() {
        sections[name] = format!("<{name}>\n{body}\n</{name}>").into()
    }
}

/// Base-built-in tools Pi keeps in its registry even when they are inactive.
/// `codemode` and `tool_search` are registered by built-in extensions after
/// user extensions, so their prompt metadata follows `extensions.prompt_order`.
pub(crate) const BUILTIN_PROMPT_NAMES: [&str; 8] = [
    "read",
    "bash",
    "powershell",
    "edit",
    "write",
    "grep",
    "find",
    "ls",
];

pub(crate) fn builtin_prompt(tool: &str) -> Option<(&'static str, &'static [&'static str])> {
    Some(match tool {
        "read" => (
            "Read file contents",
            &["Use read to examine files instead of cat or sed."],
        ),
        "codemode" => (
            "Run JavaScript that calls other tools",
            &[
                "Use codemode to batch independent tool calls (Promise.allSettled), chain them, or filter large output, instead of many separate calls.",
                "Only a few tools are loaded up front. Before saying a capability is unavailable (a database, an API, a browser, documentation lookup), find a tool for it in codemode with searchTools(query), then call tools.<name>(args).",
            ],
        ),
        "load_tools" => (
            "Load optional tools that are not listed yet",
            &[
                "Some of Typo's own tools are not loaded up front (scheduling, classifying, saving skills). Before saying you cannot do something like that, call load_tools with a few words describing it, then use the tools it adds.",
            ],
        ),
        "search_skills" => (
            "Search installed global skills by keyword or task description",
            &[
                "When many global skills are installed, only built-in and project skills are listed in `<available_skills>`. Call search_skills(query) to find specialized skills and load them with read.",
            ],
        ),
        "background_shell" => (
            "Run long commands in the background without blocking, or check/wait/stop them",
            &[
                "Use background_shell(action: \"start\", command, label) for slow builds, test suites, or dev servers so you can keep working while they run; check progress with status/wait/stop.",
            ],
        ),
        "tool_search" => (
            "Search for tools that are not loaded yet and load the matches",
            &[
                "Only a few tools are loaded up front. Before saying a capability is unavailable (a database, an API, a browser, documentation lookup), call tool_search with a short, specific query, then use the tools it loads. Do not search for tools you already have.",
            ],
        ),
        "ls" => ("List directory contents", &[]),
        "find" => ("Find files by glob pattern (respects .gitignore)", &[]),
        "grep" => (
            "Search file contents for patterns (respects .gitignore)",
            &[],
        ),
        "powershell" => (
            "Execute PowerShell commands",
            &["You can inspect PI_* environment variables for current model and session details."],
        ),
        "bash" => (
            "Execute bash commands (ls, grep, find, etc.)",
            &["You can inspect PI_* environment variables for current model and session details."],
        ),
        "edit" => (
            "Make precise file edits with exact text replacement, including multiple disjoint edits in one call",
            &[
                "Use edit for precise changes (edits[].oldText must match exactly)",
                "When changing multiple separate locations in one file, use one edit call with multiple entries in edits[] instead of multiple edit calls",
                "Each edits[].oldText is matched against the original file, not after earlier edits are applied. Do not emit overlapping or nested edits. Merge nearby changes into one edit.",
                "Keep edits[].oldText as small as possible while still being unique in the file. Do not pad with large unchanged regions.",
            ],
        ),
        "write" => (
            "Create or overwrite files",
            &["Use write only for new files or complete rewrites."],
        ),
        _ => return None,
    })
}

pub(crate) fn tool_sections(
    sections: &mut json::JsonValue,
    tools: &[&str],
    extension_prompts: &std::collections::HashMap<String, json::JsonValue>,
) {
    let mut visible = Vec::new();
    let mut rules: Vec<String> = Vec::new();
    // Pi's buildRules: trimmed, deduplicated, shell guidance first.
    let add_rule = |rules: &mut Vec<String>, rule: &str| {
        let rule = js_trim(rule);
        if !rule.is_empty() && !rules.iter().any(|r| r == rule) {
            rules.push(rule.to_owned());
        }
    };
    let has_bash = tools.contains(&"bash");
    let has_powershell = tools.contains(&"powershell");
    if (has_bash || has_powershell) && !tools.iter().any(|n| matches!(*n, "grep" | "find" | "ls")) {
        add_rule(
            &mut rules,
            if has_bash && has_powershell {
                "Use bash or PowerShell for file operations like listing, searching, and finding files"
            } else if has_powershell {
                "Use PowerShell for file operations like listing, searching, and finding files"
            } else {
                "Use bash for file operations like ls, rg, find"
            },
        );
    }
    if has_bash || has_powershell {
        add_rule(
            &mut rules,
            "Allow long-running installs and builds to finish. If a command times out, check for partial changes and restore a consistent state before proceeding.",
        );
    }
    for &tool in tools {
        if let Some(custom) = extension_prompts.get(tool) {
            if let Some(line) = custom["snippet"].as_str().and_then(normalize_snippet) {
                visible.push(format!("- {tool}: {line}"));
            }
            for guideline in custom["guidelines"]
                .members()
                .filter_map(json::JsonValue::as_str)
            {
                add_rule(&mut rules, guideline);
            }
            continue;
        }
        let Some((description, guidelines)) = builtin_prompt(tool) else {
            continue;
        };
        visible.push(format!("- {tool}: {description}"));
        for guideline in guidelines {
            add_rule(&mut rules, guideline);
        }
    }
    if visible.is_empty() {
        visible.push("(none)".into())
    }
    section(
        sections,
        "tools",
        &format!(
            "{}\n\nIn addition to the tools above, you may have access to other custom tools depending on the project.",
            visible.join("\n")
        ),
    );
    add_rule(&mut rules, "Be concise in your responses");
    add_rule(
        &mut rules,
        "Show file paths clearly when working with files",
    );
    // Typo's additions to Pi's rules: each closed a measured gap against Claude Code
    // (docs/ux-walker/run9-parity/SUMMARY.md, docs/ux-walker/run5/parity/SUMMARY.md).
    for rule in TYPO_RULES {
        add_rule(&mut rules, rule);
    }
    section(
        sections,
        "rules",
        &rules
            .iter()
            .map(|s| format!("- {s}"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
}

/// Rules typo adds after Pi 1.0.0's defaults. Mirrored in `extensions/host.cjs`.
pub(crate) const TYPO_RULES: [&str; 3] = [
    "When you fix a bug, look for the same pattern in related and sibling code and fix it there too before you finish",
    "When you write or change text a user will read (error messages, help, prompts), make it actionable: say what went wrong and what the user can do next, with a concrete example when one helps",
    "In your final message, claim only what you verified",
];

pub(crate) struct Built {
    pub sections: json::JsonValue,
    pub loaded: Vec<PathBuf>,
    pub custom_prompt: Option<String>,
    pub append_system_prompt: String,
    pub context_files: json::JsonValue,
}

pub fn build(
    r: &Resources,
    tools: &[&str],
    extension_prompts: &std::collections::HashMap<String, json::JsonValue>,
    base: Option<&str>,
    append: &[String],
    no_context: bool,
    skills: &str,
) -> Built {
    let mut loaded = Vec::new();
    let custom = match base {
        Some(s) => Some(resolve(s, &r.cwd, &mut loaded)),
        None => r
            .discover("SYSTEM.md")
            .and_then(|p| read_text(&p).inspect(|_| loaded.push(p))),
    };
    let mut sections = json::JsonValue::new_object();
    if let Some(custom) = custom.as_deref().filter(|s| !s.is_empty()) {
        sections["preamble"] = custom.into()
    } else {
        sections["preamble"] = DEFAULT_PREAMBLE.into();
        tool_sections(&mut sections, tools, extension_prompts);
        section(
            &mut sections,
            "docs",
            &crate::package_docs::docs_section_body(),
        );
    }
    let addendum = if append.is_empty() {
        r.discover("APPEND_SYSTEM.md")
            .and_then(|p| read_text(&p).inspect(|_| loaded.push(p)))
            .unwrap_or_default()
    } else {
        append
            .iter()
            .filter(|s| !s.is_empty())
            .map(|s| resolve(s, &r.cwd, &mut loaded))
            .collect::<Vec<_>>()
            .join("\n\n")
    };
    section(&mut sections, "addendum", &addendum);
    let (project_context, context_files) = if no_context {
        (String::new(), json::JsonValue::new_array())
    } else {
        context(r, &mut loaded)
    };
    section(&mut sections, "project_context", &project_context);
    section(&mut sections, "skills", skills);
    section(
        &mut sections,
        "cwd",
        &r.cwd.to_string_lossy().replace('\\', "/"),
    );
    Built {
        sections,
        loaded,
        custom_prompt: custom.filter(|s| !s.is_empty()),
        append_system_prompt: addendum,
        context_files,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn rules_for(tools: &[&str]) -> String {
        let mut sections = json::JsonValue::new_object();
        tool_sections(&mut sections, tools, &HashMap::new());
        sections["rules"].as_str().unwrap().to_owned()
    }

    #[test]
    fn shell_guidance_matches_pi_for_each_shell_combination() {
        assert!(rules_for(&["powershell"]).contains(
            "Use PowerShell for file operations like listing, searching, and finding files"
        ));
        assert!(rules_for(&["bash", "powershell"]).contains(
            "Use bash or PowerShell for file operations like listing, searching, and finding files"
        ));
        assert!(rules_for(&["bash"]).contains("Use bash for file operations like ls, rg, find"));
        // Dedicated search tools replace the shell guidance.
        assert!(!rules_for(&["bash", "grep"]).contains("for file operations"));
    }

    #[test]
    fn shared_shell_guideline_is_not_duplicated() {
        let rules = rules_for(&["bash", "powershell"]);
        assert_eq!(
            rules
                .matches("You can inspect PI_* environment variables")
                .count(),
            1
        );
    }

    #[test]
    fn extension_snippets_and_guidelines_match_pi_normalization() {
        let prompts = HashMap::from([(
            "multi".to_owned(),
            json::object! {
                snippet: "  first line\n\n second\t line  ",
                guidelines: vec!["  rule one  ", "rule one", "rule two"],
            },
        )]);
        let mut sections = json::JsonValue::new_object();
        tool_sections(&mut sections, &["multi"], &prompts);
        assert!(
            sections["tools"]
                .as_str()
                .unwrap()
                .contains("- multi: first line second line")
        );
        let rules = sections["rules"].as_str().unwrap();
        assert!(rules.contains("- rule one\n- rule two"));
        assert_eq!(rules.matches("- rule one").count(), 1);
    }

    #[test]
    fn typo_rules_follow_pis_defaults_in_both_prompt_builders() {
        let mut sections = json::JsonValue::new_object();
        tool_sections(&mut sections, &[], &HashMap::new());
        let rules = sections["rules"].as_str().unwrap();
        let pi_last = rules.find("Show file paths clearly").unwrap();
        let host = include_str!("extensions/host.cjs");
        let (mut in_rules, mut in_host) = (pi_last, 0);
        for rule in TYPO_RULES {
            // Each rule once, after Pi's, in the declared order in both builders.
            assert_eq!(rules.matches(rule).count(), 1, "{rule}");
            let at = rules.find(rule).unwrap();
            assert!(at > in_rules, "out of order: {rule}");
            in_rules = at;
            let quoted = format!("\"{rule}\"");
            assert_eq!(host.matches(&quoted).count(), 1, "host.cjs must mirror once: {rule}");
            let at = host.find(&quoted).unwrap();
            assert!(at > in_host, "host.cjs out of order: {rule}");
            in_host = at;
        }
    }

    #[test]
    fn empty_tool_list_shows_none_like_pi() {
        let mut sections = json::JsonValue::new_object();
        tool_sections(&mut sections, &[], &HashMap::new());
        assert!(sections["tools"].as_str().unwrap().contains("(none)"));
        assert!(
            sections["rules"]
                .as_str()
                .unwrap()
                .contains("Show file paths clearly when working with files")
        );
    }

    #[test]
    fn tool_discovery_guidance_appears_only_with_the_tools_that_do_the_searching() {
        let mut with = json::JsonValue::new_object();
        tool_sections(&mut with, &["read", "codemode", "tool_search"], &Default::default());
        let rules = with["rules"].as_str().unwrap();
        assert!(rules.contains("searchTools(query)"), "{rules}");
        assert!(rules.contains("call tool_search with a short, specific query"), "{rules}");
        let mut without = json::JsonValue::new_object();
        tool_sections(&mut without, &["read", "bash"], &Default::default());
        let rules = without["rules"].as_str().unwrap();
        assert!(!rules.contains("searchTools") && !rules.contains("tool_search"), "{rules}");
    }

    #[test]
    fn the_default_preamble_is_short_and_names_no_other_product() {
        assert!(DEFAULT_PREAMBLE.len() < 1200, "{}", DEFAULT_PREAMBLE.len());
        assert!(DEFAULT_PREAMBLE.starts_with("You are an expert coding assistant operating inside Typo"));
        assert!(!DEFAULT_PREAMBLE.split(|c: char| !c.is_alphanumeric()).any(|word| word.eq_ignore_ascii_case("pi")));
    }
}
