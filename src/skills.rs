//! Discover skill metadata and expand explicit /skill:name invocations.
use crate::resources::{Resources, frontmatter, read_text};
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

struct Skill {
    name: String,
    description: String,
    path: PathBuf,
    source_info: json::JsonValue,
    hidden: bool,
}
#[derive(Default)]
pub struct Skills {
    items: Vec<Skill>,
    by_name: HashMap<String, usize>,
    pub commands: Vec<json::JsonValue>,
}
struct Discovery {
    skills: Skills,
    files: HashSet<PathBuf>,
}

impl Skills {
    pub fn load(r: &Resources, disabled: bool, extra: &[String]) -> Self {
        let mut discovery = Discovery {
            skills: Self::default(),
            files: HashSet::new(),
        };
        for root in crate::resource_paths::roots(r, "skills", disabled, extra) {
            if root.path.is_dir() {
                let mode = if root.agents {
                    Scan::AgentsRoot
                } else {
                    Scan::PiRoot
                };
                discovery.scan(
                    &root.path,
                    mode,
                    &mut HashSet::new(),
                    &mut Vec::new(),
                    &root,
                );
            } else if root.path.is_file() {
                discovery.add(&root.path, &root);
            }
        }
        discovery.skills
    }
}

impl Discovery {
    fn scan(
        &mut self,
        dir: &Path,
        mode: Scan,
        seen: &mut HashSet<PathBuf>,
        rules: &mut Vec<crate::ignore::Rule>,
        root: &crate::resource_paths::Root,
    ) {
        let Ok(real) = dir.canonicalize() else { return };
        if !seen.insert(real) {
            return;
        }
        let inherited = rules.len();
        rules.extend(crate::ignore::Rule::load(dir));
        self.scan_children(dir, mode, seen, rules, root);
        rules.truncate(inherited);
    }
    fn scan_children(
        &mut self,
        dir: &Path,
        mode: Scan,
        seen: &mut HashSet<PathBuf>,
        rules: &mut Vec<crate::ignore::Rule>,
        root: &crate::resource_paths::Root,
    ) {
        let declared = dir.join("SKILL.md");
        if declared.is_file() && !crate::ignore::Rule::ignores(&declared, rules) {
            self.add(&declared, root);
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut paths = entries.flatten().map(|e| e.path()).collect::<Vec<_>>();
        paths.sort();
        for path in paths {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if name.starts_with('.') || name == "node_modules" {
                continue;
            }
            if crate::ignore::Rule::ignores(&path, rules) {
                continue;
            }
            if path.is_dir() {
                self.scan(&path, mode.child(), seen, rules, root)
            } else if matches!(mode, Scan::PiRoot | Scan::AgentsChild) && path.is_file() {
                self.add(&path, root)
            }
        }
    }
    fn add(&mut self, path: &Path, root: &crate::resource_paths::Root) {
        if !root.enabled(path) || path.extension().is_none_or(|e| e != "md") {
            return;
        }
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_owned());
        if self.files.contains(&canonical) {
            return;
        }
        let declared = path.file_name().is_some_and(|name| name == "SKILL.md");
        let Some(text) = read_text(path) else { return };
        let (fields, _) = match frontmatter(&text) {
            Ok(f) => f,
            Err(e) => {
                if declared {
                    eprintln!("Warning: {}: {e}", path.display());
                }
                return;
            }
        };
        let Some(description) = fields["description"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
        else {
            if declared {
                eprintln!("Warning: {}: description is required", path.display());
            }
            return;
        };
        let name = fields["name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or_else(|| path.parent()?.file_name()?.to_str())
            .unwrap_or("");
        let warn = |message: &str| eprintln!("Warning: {}: {message}", path.display());
        let description_length = description.encode_utf16().count();
        if description_length > 1024 {
            warn(&format!(
                "description exceeds 1024 characters ({description_length})"
            ));
        }
        let name_length = name.encode_utf16().count();
        if name_length > 64 {
            warn(&format!("name exceeds 64 characters ({name_length})"));
        }
        if name.is_empty()
            || !name
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        {
            warn("name contains invalid characters (must be lowercase a-z, 0-9, hyphens only)");
        }
        if name.starts_with('-') || name.ends_with('-') {
            warn("name must not start or end with a hyphen");
        }
        if name.contains("--") {
            warn("name must not contain consecutive hyphens");
        }
        if let Some(&index) = self.skills.by_name.get(name) {
            eprintln!(
                "Warning: skill name {name:?} collision: {} and {}",
                self.skills.items[index].path.display(),
                path.display()
            );
        } else {
            self.files.insert(canonical);
            self.skills
                .by_name
                .insert(name.to_owned(), self.skills.items.len());
            let source_info = root.info(path);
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
        let body = fs::read(&skill.path)
            .map_err(crate::Error::from)
            .and_then(|text| frontmatter(&String::from_utf8_lossy(&text)).map(|(_, body)| body));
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
