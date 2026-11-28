//! Discover skill metadata and expand explicit /skill:name invocations.
use crate::resources::{Resources, read_frontmatter};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy)]
enum Scan {
    PiRoot,
    Declared,
    AgentsRoot,
    AgentsChild,
}
impl Scan {
    fn child(self) -> Self {
        match self {
            Self::AgentsRoot | Self::AgentsChild => Self::AgentsChild,
            _ => Self::Declared,
        }
    }
}

#[derive(Clone)]
struct Skill {
    name: String,
    description: String,
    path: PathBuf,
    source_info: json::JsonValue,
    hidden: bool,
}
#[derive(Clone)]
pub(crate) struct Collision {
    pub name: String,
    pub winner: PathBuf,
    pub loser: PathBuf,
}
#[derive(Clone)]
pub(crate) struct Diagnostic {
    pub message: String,
    pub path: PathBuf,
    pub collision: Option<Collision>,
}
#[derive(Clone, Default)]
pub struct Skills {
    items: Vec<Skill>,
    by_name: HashMap<String, usize>,
    files: HashSet<PathBuf>,
    pub commands: Vec<json::JsonValue>,
    diagnostics: Vec<Diagnostic>,
}
struct Discovery {
    skills: Skills,
    collisions: Vec<Diagnostic>,
}

impl Skills {
    pub fn load(r: &Resources, disabled: bool, extra: &[String]) -> Self {
        let mut discovery = Discovery {
            skills: Self::default(),
            collisions: Vec::new(),
        };
        for root in crate::resource_paths::roots(r, "skills", disabled, extra) {
            if root.path.is_dir() {
                for path in discovered_paths(&root.path, root.agents) {
                    discovery.add(&path, &root);
                }
            } else if root.path.is_file() {
                if root
                    .path
                    .extension()
                    .is_none_or(|extension| extension != "md")
                {
                    if root.explicit {
                        discovery.skills.diagnostics.push(Diagnostic {
                            message: "skill path is not a markdown file".into(),
                            path: root.path.clone(),
                            collision: None,
                        });
                    }
                } else {
                    discovery.add(&root.path, &root);
                }
            } else if root.explicit {
                discovery.skills.diagnostics.push(Diagnostic {
                    message: "skill path does not exist".into(),
                    path: root.path.clone(),
                    collision: None,
                });
            }
        }
        discovery.skills.diagnostics.extend(discovery.collisions);
        discovery.skills
    }

    pub fn add_discovered(&mut self, path: &Path, source: &str, base_dir: Option<&Path>) {
        let mut discovery = Discovery {
            skills: std::mem::take(self),
            collisions: Vec::new(),
        };
        let paths = if path.is_dir() {
            discovered_paths(path, false)
        } else {
            vec![path.to_owned()]
        };
        for file in paths {
            if file.is_file() {
                discovery.add_with_info(
                    &file,
                    crate::resource_paths::discovered_info(&file, source, base_dir),
                );
            }
        }
        discovery.skills.diagnostics.extend(discovery.collisions);
        *self = discovery.skills;
    }

    pub(crate) fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    pub(crate) fn source_info(&self, path: &Path) -> Option<&json::JsonValue> {
        self.items
            .iter()
            .find(|skill| skill.path == path)
            .map(|skill| &skill.source_info)
    }
}

/// Files `collectSkillEntries` would discover below one auto/local root.
pub(crate) fn discovered_paths(dir: &Path, agents: bool) -> Vec<PathBuf> {
    fn walk(
        dir: &Path,
        mode: Scan,
        seen: &mut HashSet<PathBuf>,
        rules: &mut Vec<crate::ignore::Rule>,
        paths: &mut Vec<PathBuf>,
    ) {
        let Ok(real) = dir.canonicalize() else { return };
        if !seen.insert(real) {
            return;
        }
        let inherited = rules.len();
        rules.extend(crate::ignore::Rule::load(dir));
        walk_children(dir, mode, seen, rules, paths);
        rules.truncate(inherited);
    }
    fn walk_children(
        dir: &Path,
        mode: Scan,
        seen: &mut HashSet<PathBuf>,
        rules: &mut Vec<crate::ignore::Rule>,
        paths: &mut Vec<PathBuf>,
    ) {
        let declared = dir.join("SKILL.md");
        if declared.is_file() && !crate::ignore::Rule::ignores(&declared, rules) {
            paths.push(declared);
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for path in entries.flatten().map(|entry| entry.path()) {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if name.starts_with('.') || name == "node_modules" {
                continue;
            }
            if crate::ignore::Rule::ignores(&path, rules) {
                continue;
            }
            if path.is_dir() {
                walk(&path, mode.child(), seen, rules, paths);
            } else if matches!(mode, Scan::PiRoot | Scan::AgentsChild)
                && path.is_file()
                && path.extension().is_some_and(|extension| extension == "md")
            {
                paths.push(path);
            }
        }
    }

    let mut paths = Vec::new();
    walk(
        dir,
        if agents {
            Scan::AgentsRoot
        } else {
            Scan::PiRoot
        },
        &mut HashSet::new(),
        &mut Vec::new(),
        &mut paths,
    );
    paths
}

impl Discovery {
    fn add(&mut self, path: &Path, root: &crate::resource_paths::Root) {
        if !root.enabled(path) {
            return;
        }
        self.add_with_info(path, root.info(path));
    }
    fn add_with_info(&mut self, path: &Path, source_info: json::JsonValue) {
        if path.extension().is_none_or(|e| e != "md") {
            return;
        }
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_owned());
        if self.skills.files.contains(&canonical) {
            return;
        }
        let declared = path.file_name().is_some_and(|name| name == "SKILL.md");
        let (fields, _) = match read_frontmatter(path) {
            Ok(f) => f,
            Err(error) => {
                if declared || error.is::<std::io::Error>() {
                    self.skills.diagnostics.push(Diagnostic {
                        message: error.to_string(),
                        path: path.to_owned(),
                        collision: None,
                    });
                }
                return;
            }
        };
        let description = fields["description"].as_str();
        let has_description = description.is_some_and(|text| !text.trim().is_empty());
        if !declared && !has_description {
            return;
        }
        let mut diagnostics = Vec::new();
        let mut warning = |message: String| {
            diagnostics.push(Diagnostic {
                message,
                path: path.to_owned(),
                collision: None,
            })
        };
        match description {
            Some(description) => {
                let description_length = description.encode_utf16().count();
                if description_length > 1024 {
                    warning(format!(
                        "description exceeds 1024 characters ({description_length})"
                    ));
                }
            }
            None => warning("description is required".into()),
        }
        if description.is_some() && !has_description {
            warning("description is required".into());
            // A whitespace-only description is still not a usable skill, but
            // name validation diagnostics are emitted before it is skipped.
        }
        let name = fields["name"]
            .as_str()
            .filter(|name| !name.is_empty())
            .or_else(|| path.parent()?.file_name()?.to_str())
            .unwrap_or("");
        let name_length = name.encode_utf16().count();
        if name_length > 64 {
            warning(format!("name exceeds 64 characters ({name_length})"));
        }
        if name.is_empty()
            || !name
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        {
            warning(
                "name contains invalid characters (must be lowercase a-z, 0-9, hyphens only)"
                    .into(),
            );
        }
        if name.starts_with('-') || name.ends_with('-') {
            warning("name must not start or end with a hyphen".into());
        }
        if name.contains("--") {
            warning("name must not contain consecutive hyphens".into());
        }
        self.skills.diagnostics.extend(diagnostics);
        if !has_description {
            return;
        }
        let description = description.unwrap_or_default();
        if let Some(&index) = self.skills.by_name.get(name) {
            self.collisions.push(Diagnostic {
                message: format!("name \"{name}\" collision"),
                path: path.to_owned(),
                collision: Some(Collision {
                    name: name.to_owned(),
                    winner: self.skills.items[index].path.clone(),
                    loser: path.to_owned(),
                }),
            });
        } else {
            self.skills.files.insert(canonical);
            self.skills
                .by_name
                .insert(name.to_owned(), self.skills.items.len());
            self.skills.commands.push(json::object!{name:format!("skill:{name}"),description:description,source:"skill",sourceInfo:source_info.clone()});
            self.skills.items.push(Skill {
                name: name.into(),
                description: description.into(),
                path: path.to_owned(),
                source_info,
                hidden: fields["disable-model-invocation"].as_bool() == Some(true),
            })
        }
    }
}

impl Skills {
    pub fn metadata(&self) -> Vec<json::JsonValue> {
        self.items
            .iter()
            .map(|skill| {
                let base_dir = skill.path.parent().unwrap_or(Path::new("."));
                json::object! {
                    name: skill.name.as_str(),
                    description: skill.description.as_str(),
                    filePath: skill.path.to_string_lossy().as_ref(),
                    baseDir: base_dir.to_string_lossy().as_ref(),
                    sourceInfo: skill.source_info.clone(),
                    disableModelInvocation: skill.hidden,
                }
            })
            .collect()
    }

    pub fn section(&self, tools: &[&str]) -> String {
        let tool = if tools.contains(&"read") {
            "the read tool"
        } else if tools.contains(&"bash") {
            "bash"
        } else {
            return String::new();
        };
        let visible=self.items.iter().filter(|s|!s.hidden).map(|s|format!("  <skill>\n    <name>{}</name>\n    <description>{}</description>\n    <location>{}</location>\n  </skill>",xml(&s.name),xml(&s.description),xml(&s.path.to_string_lossy()))).collect::<Vec<_>>();
        if visible.is_empty() {
            return String::new();
        }
        format!(
            "The following skills provide specialized instructions for specific tasks.\nUse {tool} to load a skill's file when the task matches its description.\nWhen a skill file references a relative path, resolve it against the skill directory (parent of SKILL.md / dirname of the path) and use that absolute path in tool commands.\n\n<available_skills>\n{}\n</available_skills>",
            visible.join("\n")
        )
    }
    pub fn expand(
        &self,
        prompt: String,
        report: impl FnOnce(json::JsonValue) -> Result<(), crate::Error>,
    ) -> Result<String, crate::Error> {
        let Some(command) = prompt.strip_prefix("/skill:") else {
            return Ok(prompt);
        };
        let (name, args) = command.split_once(' ').unwrap_or((command, ""));
        let Some(&index) = self.by_name.get(name) else {
            return Ok(prompt);
        };
        let skill = &self.items[index];
        let body = read_frontmatter(&skill.path).map(|(_, body)| body);
        let body = match body {
            Ok(body) => body,
            Err(error) => {
                report(
                    json::object! {"type":"extension_error",extensionPath:skill.path.to_string_lossy().as_ref(),event:"skill_expansion",error:error.to_string()},
                )?;
                return Ok(prompt);
            }
        };
        let mut block = format!(
            "<skill name=\"{name}\" location=\"{}\">\nReferences are relative to {}.\n\n{}\n</skill>",
            skill.path.display(),
            skill.path.parent().unwrap_or(Path::new(".")).display(),
            body.trim()
        );
        if !args.trim().is_empty() {
            block.push_str("\n\n");
            block.push_str(args.trim())
        }
        Ok(block)
    }
}
fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::JsonValue;

    fn suite_source_info(path: &Path, source: &str) -> JsonValue {
        let (source, scope) = match source {
            "user" => ("local", "user"),
            "project" => ("local", "project"),
            "path" => ("local", "temporary"),
            other => (other, "temporary"),
        };
        let mut info = json::object! {
            path: path.to_string_lossy().as_ref(),
            source: source,
            scope: scope,
            origin: "top-level",
        };
        if let Some(parent) = path.parent() {
            info["baseDir"] = parent.to_string_lossy().as_ref().into();
        }
        info
    }

    fn suite_diagnostics(items: &[Diagnostic]) -> JsonValue {
        let mut output = json::array!();
        for item in items {
            let mut diagnostic = json::object! {
                type: "warning",
                message: item.message.as_str(),
                path: item.path.to_string_lossy().as_ref(),
            };
            if let Some(collision) = &item.collision {
                diagnostic["type"] = "collision".into();
                diagnostic["collision"] = json::object! {
                    resourceType: "skill",
                    name: collision.name.as_str(),
                    winnerPath: collision.winner.to_string_lossy().as_ref(),
                    loserPath: collision.loser.to_string_lossy().as_ref(),
                };
            }
            output.push(diagnostic).expect("diagnostic array");
        }
        output
    }

    fn suite_skills(skills: &Skills) -> JsonValue {
        json::object! {
            skills: skills.metadata(),
            diagnostics: suite_diagnostics(&skills.diagnostics),
        }
    }

    fn suite_add_dir(discovery: &mut Discovery, dir: &Path, source: &str) {
        for path in discovered_paths(dir, false) {
            let info = suite_source_info(&path, source);
            discovery.add_with_info(&path, info);
        }
    }

    fn suite_load_from_dir(dir: &Path, source: &str) -> Skills {
        let mut discovery = Discovery {
            skills: Skills::default(),
            collisions: Vec::new(),
        };
        suite_add_dir(&mut discovery, dir, source);
        discovery.skills.diagnostics.extend(discovery.collisions);
        discovery.skills
    }

    fn suite_resolve(raw: &str, cwd: &Path) -> PathBuf {
        let raw = raw.trim();
        match crate::path_input::normalize(raw) {
            Ok(path) => crate::path_input::resolve(cwd, &path).unwrap_or(path),
            Err(_) => PathBuf::from(raw),
        }
    }

    // Pi's loadSkills option plumbing around the same production discovery and
    // validation used by Skills::load. Explicit paths are classified exactly as
    // Pi's getSource(), without reading the user's home .agents roots.
    fn suite_load_options(options: &JsonValue, cwd: &Path) -> Skills {
        let agent_dir = PathBuf::from(options["agentDir"].as_str().unwrap_or_default());
        let include_defaults = options["includeDefaults"].as_bool().unwrap_or(false);
        let user_skills = agent_dir.join("skills");
        let project_skills = cwd.join(".pi").join("skills");
        let mut discovery = Discovery {
            skills: Skills::default(),
            collisions: Vec::new(),
        };

        if include_defaults {
            suite_add_dir(&mut discovery, &user_skills, "user");
            suite_add_dir(&mut discovery, &project_skills, "project");
        }

        for path in options["skillPaths"].members() {
            let Some(raw) = path.as_str() else { continue };
            let resolved = suite_resolve(raw, cwd);
            let source = if include_defaults {
                "path"
            } else if resolved.starts_with(&user_skills) {
                "user"
            } else if resolved.starts_with(&project_skills) {
                "project"
            } else {
                "path"
            };
            if !resolved.exists() {
                discovery.skills.diagnostics.push(Diagnostic {
                    message: "skill path does not exist".into(),
                    path: resolved,
                    collision: None,
                });
            } else if resolved.is_dir() {
                suite_add_dir(&mut discovery, &resolved, source);
            } else if resolved.extension().and_then(|value| value.to_str()) == Some("md") {
                let info = suite_source_info(&resolved, source);
                discovery.add_with_info(&resolved, info);
            } else {
                discovery.skills.diagnostics.push(Diagnostic {
                    message: "skill path is not a markdown file".into(),
                    path: resolved,
                    collision: None,
                });
            }
        }

        discovery.skills.diagnostics.extend(discovery.collisions);
        discovery.skills
    }

    fn suite_format(skills: &JsonValue, file_read_tool: &str) -> String {
        let mut instance = Skills::default();
        for value in skills.members() {
            instance.items.push(Skill {
                name: value["name"].as_str().unwrap_or_default().to_string(),
                description: value["description"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                path: PathBuf::from(value["filePath"].as_str().unwrap_or_default()),
                source_info: value["sourceInfo"].clone(),
                hidden: value["disableModelInvocation"].as_bool().unwrap_or(false),
            });
        }
        instance.section(&[file_read_tool])
    }

    #[test]
    #[ignore = "run by tests/reference/run-vitest-suite.mjs through PI_UPSTREAM_INPUTS"]
    fn upstream_suite_adapter() {
        let inputs = std::env::var("PI_UPSTREAM_INPUTS").expect("PI_UPSTREAM_INPUTS");
        let outputs = std::env::var("PI_UPSTREAM_OUTPUTS").expect("PI_UPSTREAM_OUTPUTS");
        let calls = json::parse(&std::fs::read_to_string(inputs).expect("read inputs"))
            .expect("parse inputs");
        let mut results = json::array!();
        for call in calls.members() {
            let args = &call["args"];
            let value = match call["op"].as_str().expect("operation") {
                "loadSkillsFromDir" => {
                    let dir = PathBuf::from(args[0]["dir"].as_str().expect("dir"));
                    let source = args[0]["source"].as_str().unwrap_or("path");
                    suite_skills(&suite_load_from_dir(&dir, source))
                }
                "loadSkills" => {
                    let cwd = PathBuf::from(args[0]["cwd"].as_str().expect("cwd"));
                    suite_skills(&suite_load_options(&args[0], &cwd))
                }
                "formatSkillsForPrompt" => {
                    let tool = args[1].as_str().unwrap_or("read");
                    JsonValue::String(suite_format(&args[0], tool))
                }
                operation => panic!("unsupported operation {operation}"),
            };
            results.push(value).expect("result array");
        }
        std::fs::write(outputs, results.dump()).expect("write outputs");
    }
}
