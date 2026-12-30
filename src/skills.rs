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
    /// Typo's own skill: listed in the prompt only, so it is not a `/skill:` command or part of the
    /// skill set that extensions and RPC clients see.
    builtin: Vec<Skill>,
    /// FreePi entry points currently offered in memory. Installed files are
    /// shared across sessions and are never removed by this state.
    freepi_paths: HashSet<PathBuf>,
    freepi_mode: Option<crate::freepi::skills::Mode>,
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

    /// Offer a built-in skill (such as `typo` or `timp`), read from `path` (see `builtin_files`), in the prompt's skill list.
    /// A skill of that name that the user wrote wins.
    pub(crate) fn add_builtin(&mut self, path: &Path) {
        let Ok((fields, _)) = read_frontmatter(path) else { return };
        let name = fields["name"]
            .as_str()
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .unwrap_or("typo");
        if self.by_name.contains_key(name) || self.builtin.iter().any(|s| s.name == name) {
            return;
        }
        let Some(description) = fields["description"].as_str().filter(|d| !d.trim().is_empty()) else { return };
        self.builtin.push(Skill {
            name: name.to_owned(),
            description: description.to_owned(),
            path: path.to_owned(),
            source_info: crate::resource_paths::discovered_info(path, "builtin", None),
            hidden: false,
        });
    }

    pub(crate) fn contains(&self, name: &str) -> bool {
        self.by_name.contains_key(name)
    }

    pub(crate) fn freepi_mode(&self) -> Option<crate::freepi::skills::Mode> {
        self.freepi_mode
    }

    /// Sync the appropriate FreePi workflow set alongside existing builtins.
    /// Hosted guides retain only Typo's security workflow; bundled mode keeps
    /// the local offline set. Only returned entry points are tracked in memory.
    pub(crate) fn sync_freepi(
        &mut self,
        agent_dir: &Path,
        cwd: &Path,
        mode: Option<crate::freepi::skills::Mode>,
    ) -> bool {
        if self.freepi_mode == mode {
            return false;
        }

        self.builtin
            .retain(|skill| !self.freepi_paths.contains(&skill.path));
        self.freepi_paths.clear();
        if let Some(mode) = mode {
            for path in crate::builtin_files::sync_freepi(agent_dir, cwd, mode) {
                let existing = self.builtin.len();
                self.add_builtin(&path);
                if self.builtin.len() > existing
                    && self
                        .builtin
                        .last()
                        .is_some_and(|skill| skill.path == path)
                {
                    self.freepi_paths.insert(path);
                }
            }
        }
        self.freepi_mode = mode;
        true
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
        let (fields, body) = match read_frontmatter(path) {
            Ok(f) => f,
            Err(error) => {
                if declared || error.is::<std::io::Error>() {
                    self.skills.diagnostics.push(Diagnostic {
                        message: if error.is::<std::io::Error>() {
                            error.to_string()
                        } else {
                            format!("the front matter could not be read:\n{error}")
                        },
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
        // An empty result can mean the block was never read, not that a field is missing.
        let unread = match fields.as_hash() {
            None => Some("the lines between the `---` lines are not `name: value` pairs (from line 2)"),
            Some(hash) if hash.is_empty() && body.starts_with("---") => {
                Some("no closing `---` line follows the one on line 1")
            }
            Some(_) => None,
        };
        if let Some(why) = unread {
            self.skills.diagnostics.push(Diagnostic {
                message: format!("the front matter could not be read: {why}"),
                path: path.to_owned(),
                collision: None,
            });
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

pub(crate) const SEARCH_TOOL_NAME: &str = "search_skills";
pub(crate) const SKILL_SEARCH_THRESHOLD: usize = 15;

pub(crate) fn search_tool_definition() -> json::JsonValue {
    json::object! {
        "type": "function",
        "function": {
            "name": SEARCH_TOOL_NAME,
            "description": "Search installed skills by keyword or task description and return matching skill names, descriptions, and file paths so you can load them with `read`. Pass `\"*\"` to list all installed skill names.",
            "parameters": {
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Keywords describing the task or skill name (e.g. \"cloudflare workers\", \"security audit\", \"video captions\", or \"*\" to list all)"
                    },
                    "limit": {
                        "type": "integer",
                        "description": "Maximum number of matching skills to return (default: 8, max: 25)"
                    }
                },
                "required": ["query"]
            }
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

    fn is_always_inline(skill: &Skill) -> bool {
        matches!(
            skill.source_info["source"].as_str(),
            Some("builtin" | "project")
        ) || skill.source_info["scope"].as_str() == Some("project")
    }

    /// True when enough global skills are installed that inlining every description
    /// into `<available_skills>` would bloat the system prompt; instead, only
    /// built-in and project-scoped skills are inlined and the rest are discovered
    /// on demand via `search_skills`.
    pub fn needs_search(&self) -> bool {
        let total_visible = self
            .items
            .iter()
            .chain(&self.builtin)
            .filter(|skill| !self.freepi_paths.contains(&skill.path))
            .filter(|s| !s.hidden)
            .count();
        if total_visible <= SKILL_SEARCH_THRESHOLD {
            return false;
        }
        self.items
            .iter()
            .any(|s| !s.hidden && !Self::is_always_inline(s))
    }

    /// Search visible skills by keyword/task description and format top matches
    /// with their exact `SKILL.md` paths for `read`.
    pub fn search(&self, query: &str, limit: usize) -> String {
        let cap = limit.clamp(1, 25);
        let visible: Vec<&Skill> = self
            .items
            .iter()
            .chain(&self.builtin)
            .filter(|s| !s.hidden)
            .collect();
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return format!(
                "Provide a non-empty `query` (or `\"*\"` to browse {} installed skills).",
                visible.len()
            );
        }
        let low = trimmed.to_ascii_lowercase();
        if low == "*" || low == "all" {
            let mut sorted = visible.clone();
            sorted.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
            let total = sorted.len();
            let mut out = format!(
                "Installed skills (showing {}/{}):\n",
                sorted.len().min(cap),
                total
            );
            for s in sorted.into_iter().take(cap) {
                let first_line = s.description.lines().next().unwrap_or("").trim();
                let short = if first_line.chars().count() > 110 {
                    let cut: String = first_line.chars().take(109).collect();
                    format!("{cut}…")
                } else {
                    first_line.to_owned()
                };
                out.push_str(&format!("- {} — {} ({})\n", s.name, short, s.path.display()));
            }
            if total > cap {
                out.push_str(&format!(
                    "...and {} more. Call search_skills with specific keywords to narrow down.\n",
                    total - cap
                ));
            }
            return out;
        }

        let tokens: Vec<String> = low
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
            .collect();
        let mut scored: Vec<(i32, &Skill)> = Vec::new();
        for skill in &visible {
            let name_low = skill.name.to_ascii_lowercase();
            let desc_low = skill.description.to_ascii_lowercase();
            let mut score = 0i32;
            if name_low == low {
                score += 120;
            } else if name_low.contains(&low) {
                score += 60;
            }
            for tok in &tokens {
                if name_low == *tok {
                    score += 50;
                } else if name_low.contains(tok.as_str()) {
                    score += 25;
                }
                if desc_low.contains(tok.as_str()) {
                    score += 10;
                }
            }
            if score > 0 {
                scored.push((score, skill));
            }
        }
        scored.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.name.to_ascii_lowercase().cmp(&b.1.name.to_ascii_lowercase()))
        });
        if scored.is_empty() {
            return format!(
                "No installed skills matched \"{}\" (searched {} skills). Try broader keywords or query \"*\".",
                trimmed,
                visible.len()
            );
        }
        let mut out = format!(
            "Matching skills for \"{}\" ({} of {} shown):\n",
            trimmed,
            scored.len().min(cap),
            scored.len()
        );
        for (_, s) in scored.into_iter().take(cap) {
            out.push_str(&format!(
                "- {}\n  description: {}\n  location: {}\n",
                s.name,
                s.description.trim(),
                s.path.display()
            ));
        }
        out.push_str("Use `read` on a skill's `location` path to load its full instructions.");
        out
    }

    pub fn section(&self, tools: &[&str]) -> String {
        let tool = if tools.contains(&"read") {
            "the read tool"
        } else if tools.contains(&"bash") {
            "bash"
        } else {
            return String::new();
        };
        let format_entry = |s: &Skill| {
            format!(
                "  <skill>\n    <name>{}</name>\n    <description>{}</description>\n    <location>{}</location>\n  </skill>",
                xml(&s.name),
                xml(&s.description),
                xml(&s.path.to_string_lossy())
            )
        };
        if !self.needs_search() {
            let visible = self
                .items
                .iter()
                .chain(&self.builtin)
                .filter(|s| !s.hidden)
                .map(format_entry)
                .collect::<Vec<_>>();
            if visible.is_empty() {
                return String::new();
            }
            return format!(
                "The following skills provide specialized instructions for specific tasks.\nUse {tool} to load a skill's file when the task matches its description.\nWhen a skill file references a relative path, resolve it against the skill directory (parent of SKILL.md / dirname of the path) and use that absolute path in tool commands.\n\n<available_skills>\n{}\n</available_skills>",
                visible.join("\n")
            );
        }

        let mut inlined = Vec::new();
        let mut deferred_count = 0usize;
        for s in self.items.iter().chain(&self.builtin).filter(|s| !s.hidden) {
            if Self::is_always_inline(s) {
                inlined.push(format_entry(s));
            } else {
                deferred_count += 1;
            }
        }
        let mut body = String::new();
        if !inlined.is_empty() {
            body.push_str(&inlined.join("\n"));
            body.push('\n');
        }
        body.push_str(&format!(
            "  <skill_catalog count=\"{deferred_count}\">{deferred_count} additional global skills are installed (not listed to save context). Call `{SEARCH_TOOL_NAME}(query: \"...\")` when a task may benefit from a specialized skill, or the user can invoke `/skill:<name>` directly.</skill_catalog>"
        ));
        format!(
            "The following skills provide specialized instructions for specific tasks.\nUse {tool} to load a skill's file when the task matches its description, or call `{SEARCH_TOOL_NAME}` to find skills from the installed catalog.\nWhen a skill file references a relative path, resolve it against the skill directory (parent of SKILL.md / dirname of the path) and use that absolute path in tool commands.\n\n<available_skills>\n{body}\n</available_skills>"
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
        let (name, args) = command.split_once(char::is_whitespace).unwrap_or((command, ""));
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
/// How a person sees a message that expanded a skill: `/skill:name what they typed`.
/// Also takes text flattened to one line or cut short, as session lists keep it.
pub(crate) fn skill_label(text: &str) -> Option<String> {
    let rest = text.trim_start().strip_prefix("<skill name=\"")?;
    let name = rest.split('"').next()?;
    let typed = rest.rsplit_once("</skill>").map_or("", |(_, typed)| typed.trim());
    Some(format!("/skill:{name} {typed}").trim_end().to_owned())
}

#[cfg(test)]
#[test]
fn a_skill_message_is_shown_as_the_command() {
    let block = "<skill name=\"deploy\" location=\"/a/SKILL.md\">\nBody\n</skill>\n\nto prod";
    assert_eq!(skill_label(block).unwrap(), "/skill:deploy to prod");
    assert_eq!(skill_label("<skill name=\"deploy\" location=\"/a").unwrap(), "/skill:deploy");
    assert_eq!(skill_label("hello"), None);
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

    fn suite_load_from_dir(dir: &Path, source: &str) -> Skills {
        let mut skills = Skills::default();
        skills.add_discovered(dir, source, None);
        skills
    }

    fn suite_load_options(options: &JsonValue, cwd: &Path) -> Skills {
        let resources = Resources::load(cwd, Some(true)).unwrap();
        assert_eq!(resources.agent, Path::new(options["agentDir"].as_str().unwrap()));
        let extra = options["skillPaths"].members()
            .map(|path| path.as_str().unwrap().to_owned())
            .collect::<Vec<_>>();
        Skills::load(&resources, options["includeDefaults"] == false, &extra)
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

    struct TempSkillHome(PathBuf);

    impl TempSkillHome {
        fn new() -> Self {
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "typo-freepi-skill-sync-{}-{nonce}",
                std::process::id()
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempSkillHome {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn freepi_skill_modes_switch_video_and_deactivate_only_freepi_entries() {
        let temp = TempSkillHome::new();
        let agent_dir = temp.0.join("agent");
        let cwd = temp.0.join("project");
        std::fs::create_dir_all(&cwd).unwrap();
        std::fs::write(cwd.join("project.godot"), "local project marker").unwrap();

        let builtins = crate::builtin_files::sync(&agent_dir).unwrap();
        let mut skills = Skills::default();
        skills.add_builtin(&builtins.skill);
        skills.add_builtin(&builtins.browser_skill);
        skills.add_builtin(&builtins.timp_skill);

        let checked_in = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/builtin_skills/freepi/skills/3d-cad/SKILL.md");
        let user_skill = cwd.join("skills/3d-cad/SKILL.md");
        std::fs::create_dir_all(user_skill.parent().unwrap()).unwrap();
        std::fs::copy(&checked_in, &user_skill).unwrap();
        skills.add_discovered(&user_skill, "local", None);
        let commands_before = skills.commands.clone();
        assert_eq!(skills.metadata().len(), 1);
        assert!(!skills.needs_search());

        let untouched = agent_dir.join("builtin/skills/unrelated/SKILL.md");
        std::fs::create_dir_all(untouched.parent().unwrap()).unwrap();
        std::fs::write(&untouched, "user-managed file").unwrap();

        assert_eq!(skills.freepi_mode(), None);
        assert!(!skills.sync_freepi(&agent_dir, &cwd, None));
        let hosted = crate::freepi::skills::Mode::Hosted;
        let bundled_off = crate::freepi::skills::Mode::Bundled { video: false };
        let bundled_on = crate::freepi::skills::Mode::Bundled { video: true };
        assert!(skills.sync_freepi(&agent_dir, &cwd, Some(hosted)));
        assert_eq!(skills.freepi_mode(), Some(hosted));
        assert!(skills
            .builtin
            .iter()
            .any(|skill| skill.name == "freepi-security-audit"));
        assert!(!skills.builtin.iter().any(|skill| skill.name == "mobile-dev"));
        assert!(!skills.builtin.iter().any(|skill| skill.name == "godot-game-ui"));
        assert!(!skills.builtin.iter().any(|skill| skill.name == "create-video"));

        assert!(skills.sync_freepi(&agent_dir, &cwd, Some(bundled_off)));
        assert_eq!(skills.freepi_mode(), Some(bundled_off));
        assert!(
            agent_dir
                .join("builtin/skills/mobile-dev/SKILL.md")
                .is_file()
        );
        assert!(
            agent_dir
                .join("builtin/skills/godot-game-ui/SKILL.md")
                .is_file()
        );
        assert!(
            !agent_dir
                .join("builtin/skills/create-video/SKILL.md")
                .exists()
        );
        assert!(
            skills
                .builtin
                .iter()
                .any(|skill| skill.name == "mobile-dev")
        );
        assert!(!skills.needs_search());

        assert!(skills.sync_freepi(&agent_dir, &cwd, Some(bundled_on)));
        assert_eq!(skills.freepi_mode(), Some(bundled_on));
        let video = agent_dir.join("builtin/skills/create-video/SKILL.md");
        let video_reference =
            agent_dir.join("builtin/skills/create-video/references/camera-references.md");
        assert!(video.is_file() && video_reference.is_file());
        assert!(!skills.sync_freepi(&agent_dir, &cwd, Some(bundled_on)));

        assert!(skills.sync_freepi(&agent_dir, &cwd, Some(bundled_off)));
        assert_eq!(skills.freepi_mode(), Some(bundled_off));
        assert!(
            skills
                .builtin
                .iter()
                .all(|skill| skill.name != "create-video")
        );
        assert!(video.is_file() && video_reference.is_file());
        assert!(
            agent_dir
                .join("builtin/skills/mobile-dev/SKILL.md")
                .is_file()
        );

        assert!(skills.sync_freepi(&agent_dir, &cwd, None));
        assert_eq!(skills.freepi_mode(), None);
        assert!(skills.freepi_paths.is_empty());
        assert!(skills.builtin.iter().all(|skill| {
            !matches!(
                skill.name.as_str(),
                "freepi-security-audit" | "mobile-dev" | "godot-game-ui" | "create-video"
            )
        }));
        assert!(
            agent_dir
                .join("builtin/skills/mobile-dev/SKILL.md")
                .is_file()
        );
        assert!(
            agent_dir
                .join("builtin/skills/godot-game-ui/SKILL.md")
                .is_file()
        );
        assert!(video.is_file() && video_reference.is_file());
        assert!(untouched.is_file());
        assert!(builtins.skill.is_file());
        assert!(builtins.browser_skill.is_file());
        assert!(builtins.timp_skill.is_file());
        for name in ["typo", "browser", "timp"] {
            assert!(
                skills.builtin.iter().any(|skill| skill.name == name),
                "unrelated builtin {name} remains active"
            );
        }

        assert!(skills.sync_freepi(&agent_dir, &cwd, Some(bundled_on)));
        assert_eq!(skills.freepi_mode(), Some(bundled_on));
        assert!(video.is_file());
        assert!(
            skills
                .builtin
                .iter()
                .any(|skill| skill.name == "create-video")
        );
        assert_eq!(skills.commands, commands_before);
        assert_eq!(skills.metadata().len(), 1);
        assert_eq!(
            skills.items[skills.by_name["3d-cad"]].path, user_skill,
            "the user's overlapping skill keeps precedence"
        );
    }

    #[test]
    fn large_skill_catalog_defers_global_skills_behind_search_skills() {
        let mut skills = Skills::default();
        skills.builtin.push(Skill {
            name: "typo".into(),
            description: "Configure Typo".into(),
            path: PathBuf::from("/builtin/typo/SKILL.md"),
            source_info: json::object! { source: "builtin", scope: "user" },
            hidden: false,
        });
        skills.items.push(Skill {
            name: "repo-guide".into(),
            description: "Project-local guide".into(),
            path: PathBuf::from("/repo/.pi/skills/repo-guide/SKILL.md"),
            source_info: json::object! { source: "local", scope: "project" },
            hidden: false,
        });
        for i in 0..20 {
            skills.items.push(Skill {
                name: format!("global-skill-{i}"),
                description: if i == 7 {
                    "Deploy Cloudflare Workers with wrangler".into()
                } else {
                    format!("Helper skill number {i}")
                },
                path: PathBuf::from(format!("/home/.agents/skills/global-skill-{i}/SKILL.md")),
                source_info: json::object! { source: "local", scope: "user" },
                hidden: false,
            });
        }
        assert!(skills.needs_search());
        let section = skills.section(&["read"]);
        assert!(section.contains("<name>typo</name>"));
        assert!(section.contains("<name>repo-guide</name>"));
        assert!(section.contains("<skill_catalog count=\"20\">"));
        assert!(!section.contains("<name>global-skill-7</name>"));

        let hits = skills.search("cloudflare wrangler", 5);
        assert!(hits.contains("global-skill-7"));
        assert!(hits.contains("/home/.agents/skills/global-skill-7/SKILL.md"));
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
