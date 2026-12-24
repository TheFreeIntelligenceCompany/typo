//! Functions that Code Mode scripts saved with `saveTool()`, offered to later scripts as
//! `tools.<name>`. They run inside the calling script's sandbox, so each tool they use is
//! approved as if the script had called it directly.
//!
//! - Project: `<project>/.pi/codemode/<name>.js` (used only in trusted projects)
//! - Global:  `~/.typo/agent/codemode/<name>.js`
//!
//! The first line is `// @tool {"description": …, "inputs": …}` and the rest is one function.
//! Replacing a tool keeps the version before it as `<name>.previous`.

use crate::Error;
use crate::workflows::{reject_symlink, write_atomic};
use json::{JsonValue as Value, object};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const HEADER: &str = "// @tool ";
const MAX_FILE: u64 = 128 * 1024;
const MAX_DESCRIPTION: usize = 1000;
// ponytail: every saved tool is sent to the sandbox with each script; load on demand past this.
const MAX_TOOLS: usize = 200;

pub(crate) struct Saved {
    pub(crate) name: String,
    pub(crate) scope: &'static str,
    pub(crate) path: PathBuf,
    pub(crate) description: String,
    pub(crate) inputs: Value,
    pub(crate) source: String,
}

/// Lowercase letters, digits and `_`, so the name works after `tools.` and as a file name.
pub(crate) fn valid_name(name: &str) -> bool {
    name.len() <= 64
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn dir(scope: &str, agent_dir: &Path, cwd: &Path) -> PathBuf {
    if scope == "global" { agent_dir.join("codemode") } else { cwd.join(".pi").join("codemode") }
}

pub(crate) fn path(name: &str, scope: &str, agent_dir: &Path, cwd: &Path) -> PathBuf {
    dir(scope, agent_dir, cwd).join(format!("{name}.js"))
}

fn read(path: &Path, scope: &'static str) -> Option<Saved> {
    let name = path.file_stem()?.to_str().filter(|name| valid_name(name))?.to_owned();
    let meta = std::fs::symlink_metadata(path).ok()?;
    if path.extension()? != "js" || !meta.is_file() || meta.len() > MAX_FILE {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    let (header, source) = text.split_once('\n')?;
    let header = json::parse(header.strip_prefix(HEADER)?).ok()?;
    Some(Saved {
        name,
        scope,
        path: path.to_owned(),
        description: header["description"].as_str()?.to_owned(),
        inputs: header["inputs"].clone(),
        source: source.trim().to_owned(),
    })
}

/// Saved tools by name. A project tool hides a global one with the same name.
pub(crate) fn list(agent_dir: &Path, cwd: &Path, trusted: bool) -> Vec<Saved> {
    let mut found = BTreeMap::new();
    for scope in ["global", "project"] {
        if scope == "project" && !trusted {
            continue;
        }
        let entries = std::fs::read_dir(dir(scope, agent_dir, cwd));
        for tool in entries.into_iter().flatten().flatten().filter_map(|e| read(&e.path(), scope)) {
            found.insert(tool.name.clone(), tool);
        }
    }
    found.into_values().take(MAX_TOOLS).collect()
}

/// Check what a script asked to save. The sandbox already ran the function once.
pub(crate) fn check(request: &Value) -> Result<(), Error> {
    let name = request["name"].as_str().unwrap_or("");
    if !valid_name(name) {
        return Err("a name starts with a lowercase letter and uses only a-z, 0-9 and _ (at most 64)".into());
    }
    let description = request["description"].as_str().unwrap_or("").trim();
    if description.is_empty() || description.chars().count() > MAX_DESCRIPTION {
        return Err(format!("the description must have 1 to {MAX_DESCRIPTION} characters").into());
    }
    if request["inputs"]["type"] != "object" {
        return Err("inputs must be a JSON Schema of type object".into());
    }
    if request["source"].as_str().is_none_or(|s| s.trim().is_empty()) {
        return Err("the function has no source".into());
    }
    if file_text(request).len() as u64 > MAX_FILE {
        return Err("the function is larger than 128 KB".into());
    }
    Ok(())
}

pub(crate) fn file_text(tool: &Value) -> String {
    let header = object! {description: tool["description"].as_str().unwrap_or("").trim(), inputs: tool["inputs"].clone()};
    format!("{HEADER}{}\n{}\n", header.dump(), tool["source"].as_str().unwrap_or("").trim())
}

/// Write a checked tool. Returns its path and whether it replaced one.
pub(crate) fn save(request: &Value, scope: &str, agent_dir: &Path, cwd: &Path) -> Result<(PathBuf, bool), Error> {
    check(request)?;
    let global = scope == "global";
    let name = request["name"].as_str().unwrap_or("");
    // Only the first `MAX_TOOLS` names are listed, so one more would vanish or push another out.
    let existing = list(agent_dir, cwd, true);
    if existing.len() >= MAX_TOOLS && !existing.iter().any(|tool| tool.name == name) {
        return Err(format!("there are already {MAX_TOOLS} saved tools. Delete one with /codemode delete <name>").into());
    }
    let path = path(name, scope, agent_dir, cwd);
    if !global {
        reject_symlink(&cwd.join(".pi"))?;
        reject_symlink(&dir(scope, agent_dir, cwd))?;
    }
    reject_symlink(&path)?;
    let text = file_text(request);
    let old = std::fs::read(&path).ok();
    if let Some(old) = old.as_ref().filter(|old| old.as_slice() != text.as_bytes()) {
        write_atomic(&path.with_extension("previous"), old, global)?;
    }
    write_atomic(&path, text.as_bytes(), global)?;
    Ok((path, old.is_some()))
}

impl Saved {
    /// The function definition scripts see. `source` marks it as saved.
    pub(crate) fn function(&self) -> Value {
        object! {
            name: self.name.as_str(),
            jsName: self.name.as_str(),
            description: format!("{} (saved {} tool: {})", self.description, self.scope, self.path.display()),
            parameters: self.inputs.clone(),
            outputSchema: Value::new_object(),
            source: self.source.as_str(),
        }
    }

    pub(crate) fn request(&self) -> Value {
        object! {
            name: self.name.as_str(), description: self.description.as_str(),
            inputs: self.inputs.clone(), source: self.source.as_str(),
        }
    }
}

/// `/codemode`: list, show, delete, or copy a project tool to every project.
pub(crate) fn command(words: &[String], agent_dir: &Path, cwd: &Path, trusted: bool) -> String {
    const USAGE: &str = "Usage: /codemode [list | show <name> | global <name> | delete <name>]";
    let tools = list(agent_dir, cwd, trusted);
    let action = words.first().map_or("list", String::as_str);
    if action == "list" {
        if tools.is_empty() {
            return "No saved Code Mode tools yet. Ask the agent to save a script it wrote as a tool.\nIf it has no codemode tool, add \"+codemode\" to defaultTools in settings.json."
                .to_owned();
        }
        let mut lines: Vec<String> =
            tools.iter().map(|t| format!("  {} [{}] {}", t.name, t.scope, t.description)).collect();
        lines.push("/codemode show <name> · global <name> · delete <name>".to_owned());
        return lines.join("\n");
    }
    let Some(name) = words.get(1).filter(|_| matches!(action, "show" | "global" | "delete")) else {
        return USAGE.to_owned();
    };
    let Some(tool) = tools.iter().find(|t| t.name == *name) else {
        return format!("No saved tool named {name}. /codemode lists them.");
    };
    let done = match action {
        "show" => return format!("{}\n{}\n\n{}", tool.path.display(), tool.description, tool.source),
        "global" if tool.scope == "global" => return format!("{name} already works in every project."),
        // The project's copy goes only after the global one is written.
        "global" => save(&tool.request(), "global", agent_dir, cwd)
            .and_then(|saved| Ok(std::fs::remove_file(&tool.path).map(|()| saved)?))
            .map(|(path, replaced)| {
                let old = if replaced { " It replaced the global tool with that name, kept as .previous." } else { "" };
                format!("{name} now works in every project ({}).{old}", path.display())
            }),
        _ => std::fs::remove_file(&tool.path)
            .map(|()| format!("Deleted {name} ({}).", tool.path.display()))
            .map_err(Into::into),
    };
    done.unwrap_or_else(|error| format!("Error: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_past_the_limit_is_refused_instead_of_hidden() {
        let root = std::env::temp_dir().join(format!("typo-cm-limit-{}-{}", std::process::id(), crate::session::millis()));
        let (agent, cwd) = (root.join("agent"), root.join("project"));
        std::fs::create_dir_all(&cwd).unwrap();
        let tool = |name: String| object! {name: name, description: "d", inputs: {"type": "object"}, source: "async () => 1"};
        for i in 0..MAX_TOOLS {
            save(&tool(format!("m{i:03}")), "project", &agent, &cwd).unwrap();
        }
        assert!(save(&tool("z_new".into()), "project", &agent, &cwd).is_err());
        assert!(save(&tool("m000".into()), "project", &agent, &cwd).unwrap().1, "replacing stays allowed");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn saved_tools_keep_the_previous_version_and_need_trust_in_a_project() {
        let root = std::env::temp_dir().join(format!("typo-cm-library-{}-{}", std::process::id(), crate::session::millis()));
        let (agent, cwd) = (root.join("agent"), root.join("project"));
        std::fs::create_dir_all(&cwd).unwrap();
        let tool = |source: &str| object! {name: "count_lines", description: "Count lines", inputs: {"type": "object"}, source: source};
        assert!(!save(&tool("async () => 1"), "project", &agent, &cwd).unwrap().1);
        let (path, replaced) = save(&tool("async () => 2"), "project", &agent, &cwd).unwrap();
        assert!(replaced);
        assert!(std::fs::read_to_string(path.with_extension("previous")).unwrap().contains("=> 1"));

        assert!(list(&agent, &cwd, false).is_empty(), "an untrusted project adds no tools");
        assert_eq!(list(&agent, &cwd, true)[0].source, "async () => 2");
        let words = |text: &str| text.split(' ').map(str::to_owned).collect::<Vec<_>>();
        assert!(command(&words("global count_lines"), &agent, &cwd, true).contains("every project"));
        assert!(!path.exists());
        assert_eq!(list(&agent, &cwd, false)[0].scope, "global");
        assert!(command(&words("delete count_lines"), &agent, &cwd, true).starts_with("Deleted"));
        assert!(list(&agent, &cwd, true).is_empty());

        for name in ["", "../x", "Upper", "a-b", "1a"] {
            assert!(!valid_name(name), "{name}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
