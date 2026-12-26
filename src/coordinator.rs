//! Coordinator Mode: hierarchical multi-model delegation profiles.
//!
//! A [`CoordinatorProfile`] defines a top-level Coordinator agent (provider,
//! model, thinking, tool allowlist, and instructions) plus a customizable list
//! of specialist sub-agents (e.g. `planner`, `implementor`, `reviewer`,
//! `tester`, `doc-writer`), each with its own model, tools, and `when_to_use`
//! routing description.
//!
//! Profiles are persisted in `~/.typo/agent/coordinators.json` (user scope)
//! and may be overridden in trusted projects via `.pi/coordinators.json`.

pub mod audit;

use crate::Error;
use crate::resources::Resources;
use json::{JsonValue as Value, object};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub const COORDINATORS_FILE: &str = "coordinators.json";
pub const SCHEMA_VERSION: u32 = 1;

/// Built-in tools that can be toggled in the Advanced tools tab for any agent.
pub const CONFIGURABLE_TOOLS: &[&str] = &[
    "read",
    "grep",
    "find",
    "ls",
    "edit",
    "write",
    "bash",
    "powershell",
];

/// Default built-in tools for the top-level Coordinator (read/search only;
/// edits are delegated to `implementor` unless customized in Advanced).
pub const DEFAULT_COORDINATOR_TOOLS: &[&str] = &["read", "grep", "find", "ls"];

/// Default built-in tools for a read-only specialist.
pub const DEFAULT_READ_ONLY_TOOLS: &[&str] = &["read", "grep", "find", "ls"];

/// Default built-in tools for a coding specialist.
pub const DEFAULT_CODING_TOOLS: &[&str] = &["read", "edit", "write", "bash", "grep", "find", "ls"];

/// Mutating tools that cannot be combined with `read_only = true`.
pub const MUTATING_TOOLS: &[&str] = &["edit", "write", "bash", "powershell"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoordinatorNode {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub thinking: Option<String>,
    pub tools: Vec<String>,
    pub instructions: String,
}

impl CoordinatorNode {
    pub fn model_ref(&self) -> Option<String> {
        match (&self.provider, &self.model) {
            (Some(p), Some(m)) if !p.is_empty() && !m.is_empty() => Some(format!("{p}/{m}")),
            (None, Some(m)) if !m.is_empty() => Some(m.clone()),
            _ => None,
        }
    }

    /// An empty list means no built-in tools: unticking the last one stays off.
    pub fn effective_tools(&self) -> Vec<String> {
        self.tools.clone()
    }

    pub fn to_json(&self) -> Value {
        let mut obj = object! {
            instructions: self.instructions.as_str(),
        };
        if let Some(p) = &self.provider {
            obj["provider"] = p.as_str().into();
        }
        if let Some(m) = &self.model {
            obj["model"] = m.as_str().into();
        }
        if let Some(t) = &self.thinking {
            obj["thinking"] = t.as_str().into();
        }
        let mut tools = Value::new_array();
        for t in &self.tools {
            let _ = tools.push(t.as_str());
        }
        obj["tools"] = tools;
        obj
    }

    pub fn from_json(v: &Value) -> Result<Self, String> {
        Ok(Self {
            provider: non_empty_str(&v["provider"]),
            model: non_empty_str(&v["model"]),
            thinking: non_empty_str(&v["thinking"]),
            tools: tool_list(v, "the coordinator", DEFAULT_COORDINATOR_TOOLS)?,
            instructions: v["instructions"].as_str().unwrap_or("").trim().to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecialistAgent {
    pub name: String,
    pub when_to_use: String,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub thinking: Option<String>,
    pub read_only: bool,
    pub tools: Vec<String>,
    pub instructions: String,
    /// Advanced opt-in: delegate this specialist to another saved coordinator
    /// profile (runs as a nested coordinator subagent). `None` by default.
    pub delegate_coordinator: Option<String>,
}

impl SpecialistAgent {
    pub fn model_ref(&self) -> Option<String> {
        match (&self.provider, &self.model) {
            (Some(p), Some(m)) if !p.is_empty() && !m.is_empty() => Some(format!("{p}/{m}")),
            (None, Some(m)) if !m.is_empty() => Some(m.clone()),
            _ => None,
        }
    }

    pub fn effective_tools(&self) -> Vec<String> {
        self.tools.clone()
    }

    pub fn to_json(&self) -> Value {
        let mut obj = object! {
            name: self.name.as_str(),
            whenToUse: self.when_to_use.as_str(),
            readOnly: self.read_only,
            instructions: self.instructions.as_str(),
        };
        if let Some(p) = &self.provider {
            obj["provider"] = p.as_str().into();
        }
        if let Some(m) = &self.model {
            obj["model"] = m.as_str().into();
        }
        if let Some(t) = &self.thinking {
            obj["thinking"] = t.as_str().into();
        }
        let mut arr = Value::new_array();
        for tool in &self.tools {
            let _ = arr.push(tool.as_str());
        }
        obj["tools"] = arr;
        if let Some(coord) = &self.delegate_coordinator {
            obj["delegateCoordinator"] = coord.as_str().into();
        }
        obj
    }

    pub fn from_json(v: &Value) -> Result<Self, String> {
        let name = non_empty_str(&v["name"]).ok_or_else(|| "specialist agent missing `name`".to_owned())?;
        let when_to_use = v["whenToUse"]
            .as_str()
            .or_else(|| v["when_to_use"].as_str())
            .or_else(|| v["description"].as_str())
            .unwrap_or("")
            .trim()
            .to_owned();
        // A mistyped restriction must not quietly grant the unrestricted default.
        if let Some((key, _)) = v.entries().find(|(key, _)| {
            matches!(key.to_ascii_lowercase().replace('_', "").as_str(), "readonly" | "tools")
                && !matches!(*key, "readOnly" | "read_only" | "tools")
        }) {
            return Err(format!("specialist `{name}` has `{key}`; write `readOnly` or `tools`"));
        }
        let flag = if v.has_key("readOnly") { &v["readOnly"] } else { &v["read_only"] };
        let read_only = match flag.as_bool() {
            Some(read_only) => read_only,
            None if flag.is_null() => false,
            None => return Err(format!("specialist `{name}`: `readOnly` must be true or false")),
        };
        let defaults = if read_only { DEFAULT_READ_ONLY_TOOLS } else { DEFAULT_CODING_TOOLS };
        let tools = tool_list(v, &format!("specialist `{name}`"), defaults)?;
        let delegate_coordinator = non_empty_str(&v["delegateCoordinator"])
            .or_else(|| non_empty_str(&v["delegate_coordinator"]));
        Ok(Self {
            name,
            when_to_use,
            provider: non_empty_str(&v["provider"]),
            model: non_empty_str(&v["model"]),
            thinking: non_empty_str(&v["thinking"]),
            read_only,
            tools,
            instructions: v["instructions"].as_str().unwrap_or("").trim().to_owned(),
            delegate_coordinator,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoordinatorProfile {
    pub name: String,
    pub description: String,
    pub coordinator: CoordinatorNode,
    pub agents: Vec<SpecialistAgent>,
    pub scope: String,
}

impl CoordinatorProfile {
    /// Synthesize the default starter profile (`coordinator` + `planner`,
    /// `implementor`, `reviewer`), seeded with an optional `(provider, model)`
    /// fallback when the user has not yet customized individual models.
    pub fn starter_default(fallback: Option<(&str, &str)>) -> Self {
        let prov = fallback.map(|(p, _)| p.to_owned());
        let model = fallback.map(|(_, m)| m.to_owned());
        Self {
            name: "default".to_owned(),
            description: "Balanced coordinator with planner, implementor, and reviewer".to_owned(),
            coordinator: CoordinatorNode {
                provider: prov.clone(),
                model: model.clone(),
                thinking: Some("high".to_owned()),
                tools: DEFAULT_COORDINATOR_TOOLS
                    .iter()
                    .map(|s| (*s).to_owned())
                    .collect(),
                instructions: "You are the top-level Coordinator. Understand the user's goal, inspect context as needed, delegate planning, implementation, and review to the specialists below via `subagent(agent: \"<name>\", task: \"...\")`, synthesize their outputs, and verify results before answering.".to_owned(),
            },
            agents: vec![
                SpecialistAgent {
                    name: "planner".to_owned(),
                    when_to_use: "Use before non-trivial or multi-file changes to explore the codebase, identify affected files, and produce a concrete step-by-step plan.".to_owned(),
                    provider: prov.clone(),
                    model: model.clone(),
                    thinking: Some("high".to_owned()),
                    read_only: true,
                    tools: DEFAULT_READ_ONLY_TOOLS.iter().map(|s| (*s).to_owned()).collect(),
                    instructions: "Explore the codebase thoroughly and return a concise, file-referenced implementation plan with risks and verification steps. Do not modify files.".to_owned(),
                    delegate_coordinator: None,
                },
                SpecialistAgent {
                    name: "implementor".to_owned(),
                    when_to_use: "Use for writing, editing, or refactoring code, adding tests, and running targeted build or test commands to carry out a task or approved plan.".to_owned(),
                    provider: prov.clone(),
                    model: model.clone(),
                    thinking: Some("medium".to_owned()),
                    read_only: false,
                    tools: DEFAULT_CODING_TOOLS.iter().map(|s| (*s).to_owned()).collect(),
                    instructions: "Implement the requested changes cleanly, keep edits focused, update tests and docs as needed, and report exact files changed and verification results.".to_owned(),
                    delegate_coordinator: None,
                },
                SpecialistAgent {
                    name: "reviewer".to_owned(),
                    when_to_use: "Use after implementation to inspect changes for bugs, edge cases, regressions, security issues, and adherence to repository standards.".to_owned(),
                    provider: prov,
                    model,
                    thinking: Some("high".to_owned()),
                    read_only: true,
                    tools: DEFAULT_READ_ONLY_TOOLS.iter().map(|s| (*s).to_owned()).collect(),
                    instructions: "Review the diff and surrounding code critically. Report concrete defects with file paths and line references, prioritized by severity. Do not modify files.".to_owned(),
                    delegate_coordinator: None,
                },
            ],
            scope: "builtin".to_owned(),
        }
    }

    pub fn find_agent(&self, name: &str) -> Option<&SpecialistAgent> {
        let needle = name.trim().to_ascii_lowercase();
        self.agents
            .iter()
            .find(|a| a.name.to_ascii_lowercase() == needle)
    }

    pub fn to_json(&self) -> Value {
        let mut agents = Value::new_array();
        for a in &self.agents {
            let _ = agents.push(a.to_json());
        }
        object! {
            name: self.name.as_str(),
            description: self.description.as_str(),
            coordinator: self.coordinator.to_json(),
            agents: agents,
        }
    }

    pub fn from_json(v: &Value, scope: &str) -> Result<Self, String> {
        let name = non_empty_str(&v["name"])
            .ok_or_else(|| "coordinator profile missing `name`".to_owned())?;
        let description = v["description"].as_str().unwrap_or("").trim().to_owned();
        let coordinator = CoordinatorNode::from_json(&v["coordinator"])?;
        let mut agents = Vec::new();
        if v["agents"].is_array() {
            for entry in v["agents"].members() {
                agents.push(SpecialistAgent::from_json(entry)?);
            }
        }
        Ok(Self {
            name,
            description,
            coordinator,
            agents,
            scope: scope.to_owned(),
        })
    }

    /// Format the `<coordinator_profile>` block injected into the top-level
    /// system prompt while this profile is active.
    pub fn prompt_block(&self) -> String {
        let mut out = format!("<coordinator_profile name=\"{}\">\n", self.name);
        if !self.coordinator.instructions.trim().is_empty() {
            out.push_str(self.coordinator.instructions.trim());
            out.push_str("\n\n");
        }
        out.push_str(
            "Delegate specialized work to the configured sub-agents below using `subagent(agent: \"<name>\", task: \"...\")`. Give each sub-agent a clear, self-contained task and expected output.\n",
        );
        if self.agents.is_empty() {
            out.push_str("No specialist agents are configured in this profile yet.\n");
        } else {
            out.push_str("<coordinator_agents>\n");
            for a in &self.agents {
                let mut attrs = Vec::new();
                if let Some(sub_coord) = &a.delegate_coordinator {
                    attrs.push(format!("sub_coordinator={sub_coord}"));
                } else if let Some(m) = a.model_ref() {
                    attrs.push(format!("model={m}"));
                }
                if a.read_only {
                    attrs.push("read_only".to_owned());
                }
                let attr_str = if attrs.is_empty() {
                    String::new()
                } else {
                    format!(" [{}]", attrs.join(", "))
                };
                let when = if a.when_to_use.trim().is_empty() {
                    "General specialist agent"
                } else {
                    a.when_to_use.trim()
                };
                out.push_str(&format!("- `{}`{attr_str}: {when}\n", a.name));
            }
            out.push_str("</coordinator_agents>\n");
        }
        out.push_str("</coordinator_profile>");
        out
    }
}

#[derive(Clone, Debug, Default)]
pub struct CoordinatorStore {
    pub default_profile: String,
    pub profiles: Vec<CoordinatorProfile>,
    pub diagnostics: Vec<(PathBuf, String)>,
}

impl CoordinatorStore {
    /// Load coordinator profiles from `~/.typo/agent/coordinators.json` (user
    /// scope) and, when `resources.trusted`, `<cwd>/.pi/coordinators.json`
    /// (project scope, overriding same-name profiles case-insensitively).
    /// Always ensures at least the starter `default` profile is present.
    pub(crate) fn load(resources: &Resources, fallback_model: Option<(&str, &str)>) -> Self {
        let mut by_key: HashMap<String, CoordinatorProfile> = HashMap::new();
        let mut diagnostics = Vec::new();
        let mut default_profile = "default".to_owned();

        let mut roots: Vec<(PathBuf, &str)> = vec![(resources.agent.join(COORDINATORS_FILE), "user")];
        if resources.trusted {
            roots.push((resources.cwd.join(".pi").join(COORDINATORS_FILE), "project"));
        }

        for (path, scope) in roots {
            if !path.is_file() {
                continue;
            }
            let (file_default, list, errors) = load_file(&path, scope);
            if let Some(def) = file_default {
                default_profile = def;
            }
            for profile in list {
                by_key.insert(profile.name.to_ascii_lowercase(), profile);
            }
            diagnostics.extend(errors.into_iter().map(|err| (path.clone(), err)));
        }

        if by_key.is_empty() {
            let starter = CoordinatorProfile::starter_default(fallback_model);
            by_key.insert(starter.name.to_ascii_lowercase(), starter);
        }

        let mut profiles: Vec<CoordinatorProfile> = by_key.into_values().collect();
        profiles.sort_by(|a, b| {
            let a_def = a.name.eq_ignore_ascii_case(&default_profile);
            let b_def = b.name.eq_ignore_ascii_case(&default_profile);
            b_def
                .cmp(&a_def)
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
        });

        Self {
            default_profile,
            profiles,
            diagnostics,
        }
    }

    /// What could not be loaded, one line each, with what to do.
    pub fn problems(&self) -> Vec<String> {
        self.diagnostics
            .iter()
            .map(|(path, err)| format!("{}: {err}. Fix the file, then run /coordinator.", path.display()))
            .collect()
    }

    pub fn find(&self, name: &str) -> Option<&CoordinatorProfile> {
        let needle = name.trim().to_ascii_lowercase();
        self.profiles
            .iter()
            .find(|p| p.name.to_ascii_lowercase() == needle)
    }

    pub fn default_or_first(&self) -> Option<&CoordinatorProfile> {
        self.find(&self.default_profile)
            .or_else(|| self.profiles.first())
    }

    /// Save (insert or update) a profile into `~/.typo/agent/coordinators.json`.
    pub fn save_profile_user(
        profile: &CoordinatorProfile,
        set_as_default: bool,
    ) -> Result<(), Error> {
        let dir = crate::resources::agent_dir()?;
        Self::save_profile_to_dir(&dir, profile, set_as_default)
    }

    pub fn save_profile_to_dir(
        dir: &Path,
        profile: &CoordinatorProfile,
        set_as_default: bool,
    ) -> Result<(), Error> {
        crate::resources::update_json(dir, COORDINATORS_FILE, |root| {
            let entries = &root["profiles"];
            let unreadable = !entries.is_null() && !entries.is_array()
                || entries.members().any(|existing| {
                    existing["name"]
                        .as_str()
                        .is_some_and(|n| n.trim().eq_ignore_ascii_case(&profile.name))
                        && CoordinatorProfile::from_json(existing, "user").is_err()
                });
            if unreadable {
                return Err(format!(
                    "Not saved: {COORDINATORS_FILE} has an entry Typo cannot read, and saving would replace it. Fix the file, then save again."
                )
                .into());
            }
            root["version"] = SCHEMA_VERSION.into();
            if set_as_default || non_empty_str(&root["defaultProfile"]).is_none() {
                root["defaultProfile"] = profile.name.as_str().into();
            }
            let mut next = Value::new_array();
            let mut replaced = false;
            if root["profiles"].is_array() {
                for existing in root["profiles"].members() {
                    if existing["name"]
                        .as_str()
                        .is_some_and(|n| n.eq_ignore_ascii_case(&profile.name))
                    {
                        let _ = next.push(profile.to_json());
                        replaced = true;
                    } else {
                        let _ = next.push(existing.clone());
                    }
                }
            }
            if !replaced {
                let _ = next.push(profile.to_json());
            }
            root["profiles"] = next;
            Ok(())
        })?;
        Ok(())
    }

    /// Delete a saved profile by name from `~/.typo/agent/coordinators.json`.
    pub fn delete_profile_user(name: &str) -> Result<bool, Error> {
        let dir = crate::resources::agent_dir()?;
        Self::delete_profile_from_dir(&dir, name)
    }

    pub fn delete_profile_from_dir(dir: &Path, name: &str) -> Result<bool, Error> {
        let mut removed = false;
        crate::resources::update_json(dir, COORDINATORS_FILE, |root| {
            root["version"] = SCHEMA_VERSION.into();
            let mut next = Value::new_array();
            if root["profiles"].is_array() {
                for existing in root["profiles"].members() {
                    if existing["name"]
                        .as_str()
                        .is_some_and(|n| n.eq_ignore_ascii_case(name))
                    {
                        removed = true;
                    } else {
                        let _ = next.push(existing.clone());
                    }
                }
            }
            root["profiles"] = next;
            if root["defaultProfile"]
                .as_str()
                .is_some_and(|d| d.eq_ignore_ascii_case(name))
            {
                if let Some(first) = root["profiles"][0]["name"].as_str() {
                    root["defaultProfile"] = first.into();
                } else {
                    root.remove("defaultProfile");
                }
            }
            Ok(())
        })?;
        Ok(removed)
    }

    /// Check if setting `from_profile` -> `target_profile` would introduce a
    /// self-reference or cycle in nested coordinator delegation.
    pub fn would_create_cycle(&self, from_profile: &str, target_profile: &str) -> bool {
        let from_low = from_profile.trim().to_ascii_lowercase();
        let target_low = target_profile.trim().to_ascii_lowercase();
        if from_low == target_low {
            return true;
        }
        let mut visited = HashSet::new();
        let mut stack = vec![target_low];
        while let Some(cur) = stack.pop() {
            if cur == from_low {
                return true;
            }
            if !visited.insert(cur.clone()) {
                continue;
            }
            if let Some(prof) = self.find(&cur) {
                for agent in &prof.agents {
                    if let Some(next) = &agent.delegate_coordinator {
                        stack.push(next.trim().to_ascii_lowercase());
                    }
                }
            }
        }
        false
    }

    /// Run fast, deterministic static checks on a coordinator profile.
    pub fn validate_profile(
        &self,
        profile: &CoordinatorProfile,
        available_models: Option<&[Value]>,
    ) -> Vec<ValidationIssue> {
        let mut issues = Vec::new();
        if profile.name.trim().is_empty() {
            issues.push(ValidationIssue {
                severity: Severity::Error,
                agents: vec!["coordinator".to_owned()],
                message: "Coordinator profile name cannot be empty.".to_owned(),
                suggestion: Some("Give the profile a short name like `default` or `backend`.".to_owned()),
            });
        }
        if let Some(avail) = available_models {
            check_model_available(
                "coordinator",
                profile.coordinator.provider.as_deref(),
                profile.coordinator.model.as_deref(),
                avail,
                &mut issues,
            );
        }

        let mut seen_names: HashSet<String> = HashSet::new();
        for agent in &profile.agents {
            let key = agent.name.trim().to_ascii_lowercase();
            if key.is_empty() {
                issues.push(ValidationIssue {
                    severity: Severity::Error,
                    agents: vec!["<unnamed>".to_owned()],
                    message: "A specialist agent has an empty name.".to_owned(),
                    suggestion: Some("Set a short unique identifier such as `tester` or `doc-writer`.".to_owned()),
                });
                continue;
            }
            if !seen_names.insert(key) {
                issues.push(ValidationIssue {
                    severity: Severity::Error,
                    agents: vec![agent.name.clone()],
                    message: format!("Duplicate specialist agent name `{}`.", agent.name),
                    suggestion: Some("Rename or remove the duplicate specialist.".to_owned()),
                });
            }
            if agent.when_to_use.trim().is_empty() {
                issues.push(ValidationIssue {
                    severity: Severity::Warning,
                    agents: vec![agent.name.clone()],
                    message: format!(
                        "Agent `{}` has no `when to use` description; the coordinator won't know when to delegate to it.",
                        agent.name
                    ),
                    suggestion: Some("Add a clear routing trigger or run AI Improve Description.".to_owned()),
                });
            }
            if agent.read_only {
                let bad: Vec<&str> = agent
                    .tools
                    .iter()
                    .map(String::as_str)
                    .filter(|t| MUTATING_TOOLS.contains(t))
                    .collect();
                if !bad.is_empty() {
                    issues.push(ValidationIssue {
                        severity: Severity::Error,
                        agents: vec![agent.name.clone()],
                        message: format!(
                            "Agent `{}` is marked read-only but includes mutating tool(s): {}.",
                            agent.name,
                            bad.join(", ")
                        ),
                        suggestion: Some(
                            "Either disable read-only mode or remove mutating tools in the Advanced tab."
                                .to_owned(),
                        ),
                    });
                }
            }
            if let Some(sub_coord) = &agent.delegate_coordinator {
                if self.find(sub_coord).is_none() {
                    issues.push(ValidationIssue {
                        severity: Severity::Error,
                        agents: vec![agent.name.clone()],
                        message: format!(
                            "Agent `{}` delegates to unknown coordinator profile `{sub_coord}`.",
                            agent.name
                        ),
                        suggestion: Some(
                            "Create that profile or clear the nested coordinator setting.".to_owned(),
                        ),
                    });
                } else if self.would_create_cycle(&profile.name, sub_coord) {
                    issues.push(ValidationIssue {
                        severity: Severity::Error,
                        agents: vec![agent.name.clone()],
                        message: format!(
                            "Nested coordinator delegation `{}` -> `{sub_coord}` creates a cycle.",
                            profile.name
                        ),
                        suggestion: Some("Remove the circular sub-coordinator reference.".to_owned()),
                    });
                } else {
                    let depth = self.max_delegation_depth(sub_coord, &mut HashSet::new()) + 1;
                    if depth > crate::subagent::DEFAULT_MAX_DEPTH {
                        issues.push(ValidationIssue {
                            severity: Severity::Warning,
                            agents: vec![agent.name.clone()],
                            message: format!(
                                "Nested coordinator chain via `{}` reaches depth {depth}, exceeding default max subagent depth ({}).",
                                agent.name,
                                crate::subagent::DEFAULT_MAX_DEPTH
                            ),
                            suggestion: Some(
                                "Flatten the hierarchy or increase `maxSubagentDepth` in /settings."
                                    .to_owned(),
                            ),
                        });
                    }
                }
            } else if let Some(avail) = available_models {
                check_model_available(
                    &agent.name,
                    agent.provider.as_deref(),
                    agent.model.as_deref(),
                    avail,
                    &mut issues,
                );
            }
        }
        issues
    }

    fn max_delegation_depth(&self, profile_name: &str, seen: &mut HashSet<String>) -> u32 {
        let low = profile_name.to_ascii_lowercase();
        if !seen.insert(low.clone()) {
            return 0;
        }
        let Some(prof) = self.find(&low) else {
            return 0;
        };
        let mut best = 1;
        for a in &prof.agents {
            if let Some(next) = &a.delegate_coordinator {
                best = best.max(1 + self.max_delegation_depth(next, seen));
            }
        }
        seen.remove(&low);
        best
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

impl Severity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Error => "ERROR",
            Self::Warning => "WARN",
            Self::Info => "INFO",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidationIssue {
    pub severity: Severity,
    pub agents: Vec<String>,
    pub message: String,
    pub suggestion: Option<String>,
}

fn check_model_available(
    agent_label: &str,
    provider: Option<&str>,
    model: Option<&str>,
    available: &[Value],
    issues: &mut Vec<ValidationIssue>,
) {
    let (Some(p), Some(m)) = (provider, model) else {
        return;
    };
    let found = available.iter().any(|entry| {
        entry["provider"]
            .as_str()
            .is_some_and(|ep| ep.eq_ignore_ascii_case(p))
            && entry["id"]
                .as_str()
                .is_some_and(|em| em.eq_ignore_ascii_case(m))
    });
    if !found {
        issues.push(ValidationIssue {
            severity: Severity::Warning,
            agents: vec![agent_label.to_owned()],
            message: format!(
                "`{agent_label}` is configured for `{p}/{m}`, which is not currently in your authenticated model catalog."
            ),
            suggestion: Some(
                "Pick an available model in /coordinator or configure the provider via /provider."
                    .to_owned(),
            ),
        });
    }
}

/// One bad profile is reported and skipped; the others still load.
fn load_file(path: &Path, scope: &str) -> (Option<String>, Vec<CoordinatorProfile>, Vec<String>) {
    let parsed = fs::read_to_string(path)
        .map_err(|e| format!("could not be read ({e})"))
        .and_then(|raw| {
            if raw.trim().is_empty() {
                return Ok(Value::new_object());
            }
            json::parse(&raw).map_err(|e| format!("is not valid JSON ({e})"))
        });
    let parsed = match parsed {
        Ok(parsed) => parsed,
        Err(err) => return (None, Vec::new(), vec![err]),
    };
    let mut profiles = Vec::new();
    let mut errors = Vec::new();
    if parsed["profiles"].is_array() {
        for item in parsed["profiles"].members() {
            match CoordinatorProfile::from_json(item, scope) {
                Ok(profile) => profiles.push(profile),
                Err(err) => errors.push(format!(
                    "profile `{}` was skipped: {err}",
                    item["name"].as_str().unwrap_or("?")
                )),
            }
        }
    } else if !parsed["profiles"].is_null() {
        errors.push("`profiles` must be a list".to_owned());
    }
    (non_empty_str(&parsed["defaultProfile"]), profiles, errors)
}

/// The `tools` of an entry: `defaults` when absent, none when the list is empty.
fn tool_list(v: &Value, who: &str, defaults: &[&str]) -> Result<Vec<String>, String> {
    let tools = &v["tools"];
    if tools.is_null() {
        return Ok(defaults.iter().map(|s| (*s).to_owned()).collect());
    }
    if !tools.is_array() || tools.members().any(|t| !t.is_string()) {
        return Err(format!("{who}: `tools` must be a list of tool names"));
    }
    Ok(parse_string_list(tools))
}

fn non_empty_str(v: &Value) -> Option<String> {
    v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn parse_string_list(v: &Value) -> Vec<String> {
    if !v.is_array() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for item in v.members() {
        if let Some(s) = item.as_str().map(str::trim).filter(|s| !s.is_empty())
            && !out.iter().any(|x: &String| x == s)
        {
            out.push(s.to_owned());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starter_profile_has_planner_implementor_reviewer() {
        let p = CoordinatorProfile::starter_default(Some(("anthropic", "claude-sonnet-4-5")));
        assert_eq!(p.name, "default");
        assert_eq!(p.coordinator.effective_tools(), vec!["read", "grep", "find", "ls"]);
        let names: Vec<&str> = p.agents.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, vec!["planner", "implementor", "reviewer"]);
        assert!(p.agents[0].read_only);
        assert!(!p.agents[1].read_only);
        assert!(p.agents[2].read_only);
    }

    #[test]
    fn round_trips_json_and_renders_prompt_block() {
        let p = CoordinatorProfile::starter_default(Some(("openai", "gpt-5.3-codex")));
        let json_val = p.to_json();
        let parsed = CoordinatorProfile::from_json(&json_val, "user").expect("round-trip");
        assert_eq!(parsed.name, p.name);
        assert_eq!(parsed.agents.len(), 3);
        let prompt = parsed.prompt_block();
        assert!(prompt.contains("<coordinator_profile name=\"default\">"));
        assert!(prompt.contains("`planner`"));
        assert!(prompt.contains("`implementor`"));
        assert!(prompt.contains("`reviewer`"));
    }

    #[test]
    fn detects_cycles_and_read_only_tool_conflicts() {
        let mut a = CoordinatorProfile::starter_default(None);
        a.name = "alpha".to_owned();
        a.agents.push(SpecialistAgent {
            name: "sub-b".to_owned(),
            when_to_use: "Delegate to beta".to_owned(),
            provider: None,
            model: None,
            thinking: None,
            read_only: false,
            tools: Vec::new(),
            instructions: String::new(),
            delegate_coordinator: Some("beta".to_owned()),
        });
        // Add a read-only agent with a mutating tool.
        a.agents.push(SpecialistAgent {
            name: "broken-ro".to_owned(),
            when_to_use: "Audit".to_owned(),
            provider: None,
            model: None,
            thinking: None,
            read_only: true,
            tools: vec!["read".to_owned(), "edit".to_owned()],
            instructions: String::new(),
            delegate_coordinator: None,
        });

        let mut b = CoordinatorProfile::starter_default(None);
        b.name = "beta".to_owned();
        b.agents.push(SpecialistAgent {
            name: "sub-a".to_owned(),
            when_to_use: "Delegate back to alpha".to_owned(),
            provider: None,
            model: None,
            thinking: None,
            read_only: false,
            tools: Vec::new(),
            instructions: String::new(),
            delegate_coordinator: Some("alpha".to_owned()),
        });

        let store = CoordinatorStore {
            default_profile: "alpha".to_owned(),
            profiles: vec![a.clone(), b],
            diagnostics: Vec::new(),
        };

        assert!(store.would_create_cycle("alpha", "alpha"));
        assert!(store.would_create_cycle("alpha", "beta"));
        let issues = store.validate_profile(&a, None);
        assert!(issues.iter().any(|i| i.message.contains("creates a cycle")));
        assert!(issues.iter().any(|i| i.message.contains("mutating tool")));
    }

    #[test]
    fn save_and_delete_profile_in_temp_dir() {
        let dir = std::env::temp_dir().join(format!(
            "typo-coord-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let mut p = CoordinatorProfile::starter_default(Some(("anthropic", "claude-opus-4-5")));
        p.name = "custom".to_owned();
        CoordinatorStore::save_profile_to_dir(&dir, &p, true).unwrap();

        let (def, loaded, errors) = load_file(&dir.join(COORDINATORS_FILE), "user");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(def.as_deref(), Some("custom"));
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "custom");

        assert!(CoordinatorStore::delete_profile_from_dir(&dir, "custom").unwrap());
        let (_, after, _) = load_file(&dir.join(COORDINATORS_FILE), "user");
        assert!(after.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("typo-coord-{label}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_bad_profile_is_reported_skipped_and_never_saved_over() {
        let dir = temp_dir("bad-entry");
        let path = dir.join(COORDINATORS_FILE);
        let text = r#"{"profiles":[{"name":"default","description":"MINE","agents":[{"whenToUse":"x"}]},{"name":"other"}]}"#;
        fs::write(&path, text).unwrap();
        let (_, loaded, errors) = load_file(&path, "user");
        assert_eq!(loaded.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["other"]);
        assert!(errors[0].contains("profile `default` was skipped"), "{errors:?}");
        let starter = CoordinatorProfile::starter_default(None);
        let refused = CoordinatorStore::save_profile_to_dir(&dir, &starter, false).unwrap_err();
        assert!(refused.to_string().contains("Fix the file"), "{refused}");
        assert_eq!(fs::read_to_string(&path).unwrap(), text);

        let object = r#"{"profiles":{"name":"default"}}"#;
        fs::write(&path, object).unwrap();
        assert!(load_file(&path, "user").2[0].contains("must be a list"));
        assert!(CoordinatorStore::save_profile_to_dir(&dir, &starter, false).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), object);
        fs::write(&path, "{").unwrap();
        assert!(load_file(&path, "user").2[0].contains("is not valid JSON"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_mistyped_restriction_is_refused_and_an_empty_tool_list_stays_empty() {
        for entry in [
            r#"{"name":"a","readOnly":"true"}"#,
            r#"{"name":"a","readonly":true}"#,
            r#"{"name":"a","Read_Only":true}"#,
            r#"{"name":"a","tools":"read"}"#,
            r#"{"name":"a","tools":[1]}"#,
        ] {
            let err = SpecialistAgent::from_json(&json::parse(entry).unwrap()).unwrap_err();
            assert!(err.contains("`a`"), "{entry}: {err}");
        }
        let none = SpecialistAgent::from_json(&json::parse(r#"{"name":"a","tools":[]}"#).unwrap()).unwrap();
        assert!(none.effective_tools().is_empty());
        let again = SpecialistAgent::from_json(&none.to_json()).unwrap();
        assert!(again.effective_tools().is_empty(), "saving must not restore the defaults");
        let node = CoordinatorNode::from_json(&json::parse(r#"{"tools":[]}"#).unwrap()).unwrap();
        assert!(node.effective_tools().is_empty());
        let absent = SpecialistAgent::from_json(&json::parse(r#"{"name":"a"}"#).unwrap()).unwrap();
        assert_eq!(absent.effective_tools(), DEFAULT_CODING_TOOLS);
    }
}
