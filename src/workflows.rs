//! Savable, reusable multi-agent DAG workflows built on top of `SubagentManager`.
//!
//! Workflows are stored as plain JSON files in:
//! - Global:  `~/.typo/agent/workflows/<name>.json`
//! - Project: `<project>/.pi/workflows/<name>.json` (loaded only in trusted projects)
//!
//! Each workflow run persists its step state and outputs to
//! `~/.typo/agent/workflow-runs/<run-id>.json` (mode `0600`), enabling live
//! inspection and resuming failed runs from the exact failing step without
//! re-running completed stages.

use crate::{
    Error,
    agents_mode::AgentModes,
    provider::Cancellation,
    resources,
    subagent::{InheritedProvider, SubagentManager},
};
use json::{JsonValue as Value, object};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

static RUN_SEQ: AtomicU64 = AtomicU64::new(1);

/// The one tool the model has for workflows, loaded on demand.
pub const TOOL_NAME: &str = "workflow";

/// The built-in workflow: `SubagentManager::run_build`, not a step graph. The name is reserved.
pub const BUILD: &str = "build";

const BUILD_DESCRIPTION: &str =
    "A planner splits the goal into tasks, workers do them in parallel, and a reviewer can send work back.";

/// How the name of a run of steps that were never saved begins; a digest of the steps follows, so
/// that such a run is only resumed with the same steps. The space keeps it from being a saved one's.
pub(crate) const UNSAVED: &str = "unsaved steps";

/// `show` for the built-in workflow.
pub(crate) fn build_summary() -> String {
    format!(
        "Workflow: {BUILD} (built-in)\n  {BUILD_DESCRIPTION}\n  Inputs:\n    - goal [required]: What to build.\n  Steps:\n    - planner (start): splits the goal into tasks\n    - workers (after planner): do the tasks in parallel\n    - reviewer (after workers): checks the result, and can send work back up to 3 times"
    )
}

/// The lines of `/workflow list` and `typo workflow list`: the built-in first, then the saved ones.
pub(crate) fn listing(agent_dir: &Path, cwd: &Path, project_trusted: bool) -> Vec<String> {
    let mut lines = vec![format!("{BUILD} [built-in] — {BUILD_DESCRIPTION}")];
    let (saved, broken) = scan_workflows(agent_dir, cwd, project_trusted);
    // A file that was just added and cannot be used is named, with why.
    if saved.is_empty() && broken.is_empty() {
        lines.push(format!(
            "No saved workflows yet. Ask the agent to save one, or add JSON under {}.",
            global_workflows_dir(agent_dir).display()
        ));
    }
    for wf in saved.into_values() {
        let step_ids: Vec<&str> = wf.spec.steps.iter().map(|s| s.id.as_str()).collect();
        let description = if wf.spec.description.is_empty() { "(no description)" } else { wf.spec.description.as_str() };
        lines.push(format!(
            "{} [{}] — {description} ({} steps: {})",
            wf.spec.name,
            wf.scope,
            wf.spec.steps.len(),
            step_ids.join(" → ")
        ));
    }
    lines.extend(broken.into_values().map(|why| format!("cannot be used: {why}")));
    lines
}

/// The goal of a `build` run, whose only input it is.
pub(crate) fn build_goal(inputs: &BTreeMap<String, String>) -> Result<String, Error> {
    if let Some(key) = inputs.keys().find(|key| *key != "goal") {
        return Err(format!("unknown input \"{key}\"; this workflow takes goal").into());
    }
    match inputs.get("goal").map(|goal| goal.trim()).filter(|goal| !goal.is_empty()) {
        Some(goal) => Ok(goal.to_owned()),
        None => Err("The `build` workflow needs a goal: inputs {\"goal\":\"...\"}, or `/workflow run build goal=\"...\"`.".into()),
    }
}

/// What one `workflow` tool call asks for.
pub(crate) enum Call {
    List,
    Status { run_id: Option<String>, limit: usize },
    Save { spec: Box<WorkflowSpec>, scope: String },
    Build(String),
    Run { target: Target, inputs: BTreeMap<String, String>, resume: Option<String> },
}

pub(crate) enum Target {
    Saved(String),
    Steps(Box<WorkflowSpec>),
}

/// Check the arguments of a `workflow` call. Nothing is read or started here.
pub(crate) fn parse_call(arguments: &Value) -> Result<Call, Error> {
    let text = |key: &str| arguments[key].as_str().map(str::trim).filter(|text| !text.is_empty());
    match arguments["action"].as_str() {
        Some("list") => Ok(Call::List),
        Some("status") => Ok(Call::Status {
            run_id: text("runId").map(str::to_owned),
            limit: arguments["limit"].as_usize().unwrap_or(10).clamp(1, 50),
        }),
        Some("save") => {
            if text("name").is_none() || arguments["steps"].is_empty() {
                return Err("workflow `save` needs `name` and `steps`.".into());
            }
            Ok(Call::Save {
                spec: Box::new(WorkflowSpec::from_json(arguments)?),
                scope: arguments["scope"].as_str().unwrap_or("global").to_owned(),
            })
        }
        Some("run") => {
            let mut inputs = BTreeMap::new();
            for (key, value) in arguments["inputs"].entries() {
                if !value.is_null() {
                    inputs.insert(key.to_owned(), value.as_str().map_or_else(|| value.dump(), str::to_owned));
                }
            }
            let resume = text("resumeRunId").map(str::to_owned);
            let target = match (text("name"), arguments["steps"].is_empty()) {
                (Some(BUILD), true) => {
                    if resume.is_some() {
                        return Err("`build` runs are not saved, so they cannot be resumed. Leave `resumeRunId` out to run it again.".into());
                    }
                    return Ok(Call::Build(build_goal(&inputs)?));
                }
                (Some(name), true) => Target::Saved(name.to_owned()),
                (None, false) => {
                    let mut spec = WorkflowSpec::from_json(&object! { name: "once", steps: arguments["steps"].clone() })?;
                    let digest = crate::timp_command::sha256_hex(format!("{:?}", spec.steps).as_bytes());
                    spec.name = format!("{UNSAVED} {}", &digest[..12]);
                    Target::Steps(Box::new(spec))
                }
                (Some(_), false) => return Err("workflow `run` takes `name` or `steps`, not both.".into()),
                (None, true) => return Err(format!(
                    "workflow `run` needs `name` (a saved workflow or `{BUILD}`) or `steps`. To resume a run of unsaved steps, send the `steps` again with `resumeRunId`."
                ).into()),
            };
            Ok(Call::Run { target, inputs, resume })
        }
        _ => Err("workflow needs `action`: run, save, list or status.".into()),
    }
}

#[derive(Clone, Debug)]
pub struct WorkflowInput {
    pub name: String,
    pub description: String,
    pub default: Option<String>,
    pub required: bool,
}

#[derive(Clone, Debug)]
pub struct WorkflowStep {
    pub id: String,
    pub prompt: String,
    pub depends_on: Vec<String>,
    pub agent: Option<String>,
    pub role: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub thinking: Option<String>,
    pub tools: Option<Vec<String>>,
    pub read_only: Option<bool>,
    pub on_error: String, // "fail" (default) | "continue"
}

#[derive(Clone, Debug)]
pub struct WorkflowSpec {
    pub name: String,
    pub description: String,
    pub inputs: Vec<WorkflowInput>,
    pub steps: Vec<WorkflowStep>,
}

#[derive(Clone, Debug)]
pub struct SavedWorkflow {
    pub scope: &'static str, // "project" | "global"
    pub path: PathBuf,
    pub spec: WorkflowSpec,
}

#[derive(Clone, Debug)]
pub struct StepResult {
    pub id: String,
    pub status: String, // "pending" | "running" | "completed" | "failed" | "skipped"
    pub handle: Option<String>,
    pub output: String,
    pub error: Option<String>,
    pub started_at: Option<u64>,
    pub finished_at: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct WorkflowRun {
    pub run_id: String,
    pub workflow_name: String,
    pub status: String, // "running" | "completed" | "failed" | "aborted"
    pub inputs: BTreeMap<String, String>,
    pub steps: Vec<StepResult>,
    pub created_at: u64,
    pub updated_at: u64,
}

/// Validate a workflow or step identifier (`[a-zA-Z0-9_-]`, 1..=64 chars).
pub fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Inputs are text, so a number or boolean default is its written form.
fn scalar_default(name: &str, value: &Value) -> Result<Option<String>, Error> {
    if value.is_null() {
        Ok(None)
    } else if let Some(text) = value.as_str() {
        Ok(Some(text.to_owned()))
    } else if value.is_number() || value.is_boolean() {
        Ok(Some(value.dump()))
    } else {
        Err(format!("Workflow input \"{name}\" needs a text, number or boolean default").into())
    }
}

impl WorkflowSpec {
    pub fn from_json(val: &Value) -> Result<Self, Error> {
        if !val.is_object() {
            return Err("Workflow must be a JSON object".into());
        }
        let name = val["name"]
            .as_str()
            .map(str::trim)
            .unwrap_or("")
            .to_owned();
        if !is_valid_id(&name) {
            return Err(format!(
                "Invalid workflow name \"{name}\" (use 1-64 ASCII letters, digits, '-' or '_')"
            )
            .into());
        }
        let description = val["description"]
            .as_str()
            .map(str::trim)
            .unwrap_or("")
            .to_owned();

        let mut inputs = Vec::new();
        if val["inputs"].is_object() {
            for (k, v) in val["inputs"].entries() {
                if !is_valid_id(k) {
                    return Err(format!("Invalid workflow input name \"{k}\"").into());
                }
                if v.is_object() {
                    inputs.push(WorkflowInput {
                        name: k.to_owned(),
                        description: v["description"].as_str().unwrap_or("").to_owned(),
                        default: scalar_default(k, &v["default"])?,
                        required: v["required"].as_bool().unwrap_or(v["default"].is_null()),
                    });
                } else {
                    inputs.push(WorkflowInput {
                        name: k.to_owned(),
                        description: v.as_str().unwrap_or("").to_owned(),
                        default: None,
                        required: true,
                    });
                }
            }
        } else if val["inputs"].is_array() {
            for item in val["inputs"].members() {
                let k = item["name"].as_str().map(str::trim).unwrap_or("");
                if !is_valid_id(k) {
                    return Err(format!("Invalid workflow input name \"{k}\"").into());
                }
                inputs.push(WorkflowInput {
                    name: k.to_owned(),
                    description: item["description"].as_str().unwrap_or("").to_owned(),
                    default: scalar_default(k, &item["default"])?,
                    required: item["required"]
                        .as_bool()
                        .unwrap_or(item["default"].is_null()),
                });
            }
        }

        if !val["steps"].is_array() || val["steps"].is_empty() {
            return Err("Workflow requires a non-empty `steps` array".into());
        }
        let mut steps = Vec::new();
        for item in val["steps"].members() {
            if !item.is_object() {
                return Err("Each workflow step must be a JSON object".into());
            }
            let id = item["id"].as_str().map(str::trim).unwrap_or("").to_owned();
            if !is_valid_id(&id) {
                return Err(format!(
                    "Invalid step id \"{id}\" (use 1-64 ASCII letters, digits, '-' or '_')"
                )
                .into());
            }
            let prompt = item["prompt"]
                .as_str()
                .or_else(|| item["task"].as_str())
                .map(str::trim)
                .unwrap_or("")
                .to_owned();
            if prompt.is_empty() {
                return Err(format!("Step \"{id}\" requires a non-empty `prompt`").into());
            }
            let mut depends_on = Vec::new();
            let dep_val = if !item["dependsOn"].is_null() {
                &item["dependsOn"]
            } else {
                &item["depends_on"]
            };
            if !dep_val.is_null() && !dep_val.is_array() {
                return Err(format!("Step \"{id}\" needs `dependsOn` to be a list of step ids").into());
            }
            if dep_val.is_array() {
                for dep in dep_val.members() {
                    let Some(d) = dep.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
                        return Err(format!("Step \"{id}\" has an invalid dependsOn entry").into());
                    };
                    depends_on.push(d.to_owned());
                }
            }
            // A limit of the wrong type would be dropped, and the step would run without it.
            for key in ["readOnly", "read_only"] {
                if !item[key].is_null() && item[key].as_bool().is_none() {
                    return Err(format!("Step \"{id}\" needs `{key}` to be true or false, without quotes").into());
                }
            }
            if !item["tools"].is_null()
                && !(item["tools"].is_array() && item["tools"].members().all(|t| t.as_str().is_some()))
            {
                return Err(format!("Step \"{id}\" needs `tools` to be a list of tool names").into());
            }
            let tools = if item["tools"].is_array() {
                Some(
                    item["tools"]
                        .members()
                        .filter_map(|t| t.as_str().map(|s| s.trim().to_owned()))
                        .filter(|s| !s.is_empty())
                        .collect(),
                )
            } else {
                None
            };
            let on_error = item["onError"]
                .as_str()
                .or_else(|| item["on_error"].as_str())
                .unwrap_or("fail")
                .to_ascii_lowercase();
            if !matches!(on_error.as_str(), "fail" | "continue") {
                return Err(format!(
                    "Step \"{id}\" has invalid onError \"{on_error}\" (expected \"fail\" or \"continue\")"
                )
                .into());
            }
            steps.push(WorkflowStep {
                id,
                prompt,
                depends_on,
                agent: item["agent"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
                role: item["role"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
                provider: item["provider"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
                model: item["model"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
                thinking: item["thinking"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
                tools,
                read_only: item["readOnly"]
                    .as_bool()
                    .or_else(|| item["read_only"].as_bool()),
                on_error,
            });
        }

        let spec = Self {
            name,
            description,
            inputs,
            steps,
        };
        spec.validate()?;
        Ok(spec)
    }

    /// Validate uniqueness, dependency references, and acyclicity (Kahn's algorithm).
    pub fn validate(&self) -> Result<(), Error> {
        let mut ids = BTreeSet::new();
        for step in &self.steps {
            if !ids.insert(step.id.as_str()) {
                return Err(format!("Duplicate workflow step id \"{}\"", step.id).into());
            }
        }
        let mut indegree: BTreeMap<&str, usize> =
            self.steps.iter().map(|s| (s.id.as_str(), 0)).collect();
        let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for step in &self.steps {
            for dep in &step.depends_on {
                if dep == &step.id {
                    return Err(format!("Step \"{}\" cannot depend on itself", step.id).into());
                }
                if !ids.contains(dep.as_str()) {
                    return Err(format!(
                        "Step \"{}\" depends on unknown step \"{dep}\"",
                        step.id
                    )
                    .into());
                }
                *indegree.get_mut(step.id.as_str()).unwrap() += 1;
                adj.entry(dep.as_str()).or_default().push(step.id.as_str());
            }
        }
        let mut q: VecDeque<&str> = indegree
            .iter()
            .filter_map(|(&id, &deg)| (deg == 0).then_some(id))
            .collect();
        let mut visited = 0usize;
        while let Some(u) = q.pop_front() {
            visited += 1;
            if let Some(nexts) = adj.get(u) {
                for &v in nexts {
                    let deg = indegree.get_mut(v).unwrap();
                    *deg -= 1;
                    if *deg == 0 {
                        q.push_back(v);
                    }
                }
            }
        }
        if visited != self.steps.len() {
            return Err("Workflow steps contain a dependency cycle".into());
        }
        // Compute transitive upstream dependencies per step and ensure every {{steps.<id>}}
        // reference points to an actual upstream dependency.
        let by_id: BTreeMap<&str, &WorkflowStep> = self.steps.iter().map(|s| (s.id.as_str(), s)).collect();
        for step in &self.steps {
            let references = referenced_step_ids(&step.prompt);
            if references.is_empty() {
                continue;
            }
            let mut seen = BTreeSet::new();
            let mut stack: Vec<&str> = step.depends_on.iter().map(String::as_str).collect();
            while let Some(d) = stack.pop() {
                if seen.insert(d)
                    && let Some(dep_step) = by_id.get(d)
                {
                    for parent in &dep_step.depends_on {
                        stack.push(parent.as_str());
                    }
                }
            }
            for referenced in references {
                if !seen.contains(referenced.as_str()) {
                    return Err(format!(
                        "Step \"{}\" references {{{{steps.{referenced}}}}}, which is not an upstream dependency (add \"{referenced}\" to dependsOn)",
                        step.id
                    )
                    .into());
                }
            }
        }
        Ok(())
    }

    pub fn to_json(&self) -> Value {
        let mut inputs_obj = Value::new_object();
        for inp in &self.inputs {
            let mut item = object! {
                description: inp.description.as_str(),
                required: inp.required,
            };
            if let Some(def) = &inp.default {
                item["default"] = def.as_str().into();
            }
            inputs_obj[inp.name.as_str()] = item;
        }
        let mut steps_arr = Value::new_array();
        for s in &self.steps {
            let mut item = object! {
                id: s.id.as_str(),
                prompt: s.prompt.as_str(),
            };
            if !s.depends_on.is_empty() {
                let mut deps = Value::new_array();
                for d in &s.depends_on {
                    let _ = deps.push(d.as_str());
                }
                item["dependsOn"] = deps;
            }
            if let Some(v) = &s.agent {
                item["agent"] = v.as_str().into();
            }
            if let Some(v) = &s.role {
                item["role"] = v.as_str().into();
            }
            if let Some(v) = &s.provider {
                item["provider"] = v.as_str().into();
            }
            if let Some(v) = &s.model {
                item["model"] = v.as_str().into();
            }
            if let Some(v) = &s.thinking {
                item["thinking"] = v.as_str().into();
            }
            if let Some(tools) = &s.tools {
                let mut arr = Value::new_array();
                for t in tools {
                    let _ = arr.push(t.as_str());
                }
                item["tools"] = arr;
            }
            if let Some(ro) = s.read_only {
                item["readOnly"] = ro.into();
            }
            if s.on_error != "fail" {
                item["onError"] = s.on_error.as_str().into();
            }
            let _ = steps_arr.push(item);
        }
        object! {
            name: self.name.as_str(),
            description: self.description.as_str(),
            inputs: inputs_obj,
            steps: steps_arr,
        }
    }

    /// Format a compact, readable DAG summary for terminal display.
    pub fn format_summary(&self) -> String {
        let mut out = format!("Workflow: {}", self.name);
        if !self.description.is_empty() {
            out.push_str(&format!("\n  {}", self.description));
        }
        if !self.inputs.is_empty() {
            out.push_str("\n  Inputs:");
            for inp in &self.inputs {
                let req = if inp.required { "required" } else { "optional" };
                let def = inp
                    .default
                    .as_deref()
                    .map(|d| format!(" (default: {d})"))
                    .unwrap_or_default();
                out.push_str(&format!(
                    "\n    - {} [{req}]{def}: {}",
                    inp.name, inp.description
                ));
            }
        }
        out.push_str("\n  Steps:");
        for s in &self.steps {
            let deps = if s.depends_on.is_empty() {
                "start".to_owned()
            } else {
                format!("after {}", s.depends_on.join(", "))
            };
            let meta: Vec<String> = [
                s.agent.as_ref().map(|a| format!("agent={a}")),
                s.model.as_ref().map(|m| format!("model={m}")),
            ]
            .into_iter()
            .flatten()
            .collect();
            let meta_str = if meta.is_empty() {
                String::new()
            } else {
                format!(" [{}]", meta.join(", "))
            };
            let preview = shortened(&s.prompt, 72);
            out.push_str(&format!("\n    - {} ({deps}){meta_str}: {preview}", s.id));
        }
        out
    }
}

impl WorkflowRun {
    pub fn to_json(&self) -> Value {
        let mut inputs = Value::new_object();
        for (k, v) in &self.inputs {
            inputs[k.as_str()] = v.as_str().into();
        }
        let mut steps = Value::new_array();
        for s in &self.steps {
            let mut item = object! {
                id: s.id.as_str(),
                status: s.status.as_str(),
                output: s.output.as_str(),
            };
            if let Some(h) = &s.handle {
                item["handle"] = h.as_str().into();
            }
            if let Some(e) = &s.error {
                item["error"] = e.as_str().into();
            }
            if let Some(t) = s.started_at {
                item["startedAt"] = t.into();
            }
            if let Some(t) = s.finished_at {
                item["finishedAt"] = t.into();
            }
            let _ = steps.push(item);
        }
        object! {
            runId: self.run_id.as_str(),
            workflow: self.workflow_name.as_str(),
            status: self.status.as_str(),
            inputs: inputs,
            steps: steps,
            createdAt: self.created_at,
            updatedAt: self.updated_at,
        }
    }

    pub fn from_json(val: &Value) -> Result<Self, Error> {
        let run_id = val["runId"]
            .as_str()
            .ok_or("Missing runId")?
            .to_owned();
        let workflow_name = val["workflow"]
            .as_str()
            .ok_or("Missing workflow")?
            .to_owned();
        let status = val["status"].as_str().unwrap_or("unknown").to_owned();
        let mut inputs = BTreeMap::new();
        if val["inputs"].is_object() {
            for (k, v) in val["inputs"].entries() {
                if let Some(s) = v.as_str() {
                    inputs.insert(k.to_owned(), s.to_owned());
                }
            }
        }
        let mut steps = Vec::new();
        for s in val["steps"].members() {
            steps.push(StepResult {
                id: s["id"].as_str().unwrap_or("").to_owned(),
                status: s["status"].as_str().unwrap_or("pending").to_owned(),
                handle: s["handle"].as_str().map(str::to_owned),
                output: s["output"].as_str().unwrap_or("").to_owned(),
                error: s["error"].as_str().map(str::to_owned),
                started_at: s["startedAt"].as_u64(),
                finished_at: s["finishedAt"].as_u64(),
            });
        }
        Ok(Self {
            run_id,
            workflow_name,
            status,
            inputs,
            steps,
            created_at: val["createdAt"].as_u64().unwrap_or(0),
            updated_at: val["updatedAt"].as_u64().unwrap_or(0),
        })
    }

    pub fn format_report(&self) -> String {
        let mut out = format!(
            "Workflow run `{}` ({}) — status: {}",
            self.run_id, self.workflow_name, self.status
        );
        for s in &self.steps {
            let icon = match s.status.as_str() {
                "completed" => "✓",
                "failed" => "✗",
                "running" => "◐",
                "skipped" => "⊘",
                _ => "·",
            };
            out.push_str(&format!("\n  {icon} {} [{}]", s.id, s.status));
            if let Some(err) = &s.error {
                out.push_str(&format!(" — error: {err}"));
            } else if !s.output.is_empty() {
                let first = shortened(&s.output, 120);
                out.push_str(&format!(" — {first}"));
            }
        }
        out
    }
}

/// The first line, up to `max` characters, ending in `…` when anything was left out.
fn shortened(text: &str, max: usize) -> String {
    let text = text.trim();
    let mut short: String = text.lines().next().unwrap_or("").chars().take(max).collect();
    if short.len() < text.len() {
        short.push('…');
    }
    short
}

const MAX_INTERPOLATED_STEP_CHARS: usize = 16_384;

/// Extract step IDs referenced via `{{steps.<id>}}`, `{{steps.<id>.output}}`, or `{{steps.<id>.status}}`.
fn referenced_step_ids(template: &str) -> Vec<String> {
    placeholders(template)
        .filter_map(|key| key.strip_prefix("steps."))
        .map(|expr| expr.strip_suffix(".status").or_else(|| expr.strip_suffix(".output")).unwrap_or(expr))
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The names inside each `{{…}}` of a template.
fn placeholders(template: &str) -> impl Iterator<Item = &str> {
    // As when they are filled in, a placeholder opens at the last `{{` before its `}}`.
    template.split_inclusive("}}").filter_map(|part| part.strip_suffix("}}")?.rsplit_once("{{")).map(|(_, key)| key.trim())
}

/// The `key=value` words after `/workflow run`. A word without `=` is refused by name, with the
/// quoting that was probably meant; `key` is the input to suggest when none was typed.
pub(crate) fn parse_inputs(words: &[String], key: &str) -> Result<BTreeMap<String, String>, String> {
    let Some(at) = words.iter().position(|w| !w.contains('=')) else {
        return Ok(words.iter().filter_map(|w| w.split_once('=')).map(|(k, v)| (k.to_owned(), v.to_owned())).collect());
    };
    // The words before the first refused one all have a `=`: the last of them was cut at a space.
    let (key, mut value) = match words[..at].last().and_then(|w| w.split_once('=')) {
        Some((key, start)) => (key, vec![start]),
        None => (key, vec![]),
    };
    value.extend(words[at..].iter().map(String::as_str).take_while(|w| !w.contains('=')));
    Err(format!("\"{}\" is not key=value. Put quotes around a value with spaces: {key}=\"{}\"", words[at], value.join(" ")))
}

/// A mistyped input name would leave the default in place without a word.
fn reject_unknown_inputs(spec: &WorkflowSpec, provided: &BTreeMap<String, String>) -> Result<(), Error> {
    if spec.inputs.is_empty() {
        return Ok(());
    }
    let used = |key: &str| {
        spec.steps.iter().flat_map(|s| placeholders(&s.prompt)).any(|p| p.strip_prefix("inputs.").unwrap_or(p) == key)
    };
    match provided.keys().find(|k| !spec.inputs.iter().any(|i| i.name == **k) && !used(k)) {
        Some(key) => {
            let names: Vec<&str> = spec.inputs.iter().map(|i| i.name.as_str()).collect();
            Err(format!("unknown input \"{key}\"; this workflow takes {}", names.join(", ")).into())
        }
        None => Ok(()),
    }
}

fn cap_step_output(text: &str) -> String {
    if text.chars().count() <= MAX_INTERPOLATED_STEP_CHARS {
        return text.to_owned();
    }
    let truncated: String = text.chars().take(MAX_INTERPOLATED_STEP_CHARS).collect();
    format!("{truncated}\n...[truncated to {MAX_INTERPOLATED_STEP_CHARS} chars]")
}

/// Split shell-style quoted words (supports `"..."` and `'...'` for `/workflow run name k="v with spaces"`).
pub fn split_shell_words(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => cur.push(c),
            // Between two letters it is an apostrophe, as in `what's`.
            None if c == '\'' && cur.ends_with(char::is_alphanumeric) && chars.peek().is_some_and(|n| n.is_alphanumeric()) => cur.push(c),
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c.is_whitespace() => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            None => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Interpolate `{{inputs.k}}`, `{{steps.<id>}}`, `{{steps.<id>.status}}`, and `{{k}}`.
/// Caps upstream step outputs at `MAX_INTERPOLATED_STEP_CHARS` to protect downstream context windows.
pub fn interpolate_template(
    template: &str,
    inputs: &BTreeMap<String, String>,
    step_outputs: &BTreeMap<String, (String, String)>,
) -> String {
    interpolate_template_checked(template, inputs, step_outputs).unwrap_or_else(|_| template.to_owned())
}

/// Strict interpolation that rejects unresolved `{{inputs.k}}` or `{{steps.id}}` placeholders.
pub fn interpolate_template_checked(
    template: &str,
    inputs: &BTreeMap<String, String>,
    step_outputs: &BTreeMap<String, (String, String)>,
) -> Result<String, Error> {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(first) = rest.find("{{") {
        let Some(close) = rest[first + 2..].find("}}").map(|i| first + 2 + i) else {
            break;
        };
        // The placeholder opens at the last `{{` before the `}}`; earlier braces are text.
        let start = rest[..close].rfind("{{").unwrap_or(first);
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let end = close - start - 2;
        let key = after[..end].trim();
        let replacement = if let Some(inp) = key.strip_prefix("inputs.") {
            match inputs.get(inp) {
                Some(v) => Some(v.clone()),
                None => return Err(format!("Unresolved workflow input placeholder `{{{{inputs.{inp}}}}}`").into()),
            }
        } else if let Some(step_expr) = key.strip_prefix("steps.") {
            if let Some(step_id) = step_expr.strip_suffix(".status") {
                match step_outputs.get(step_id) {
                    Some((st, _)) => Some(st.clone()),
                    None => return Err(format!("Unresolved workflow step placeholder `{{{{steps.{step_expr}}}}}`").into()),
                }
            } else if let Some(step_id) = step_expr.strip_suffix(".output") {
                match step_outputs.get(step_id) {
                    Some((_, text)) => Some(cap_step_output(text)),
                    None => return Err(format!("Unresolved workflow step placeholder `{{{{steps.{step_expr}}}}}`").into()),
                }
            } else {
                match step_outputs.get(step_expr) {
                    Some((_, text)) => Some(cap_step_output(text)),
                    None => return Err(format!("Unresolved workflow step placeholder `{{{{steps.{step_expr}}}}}`").into()),
                }
            }
        } else {
            inputs.get(key).cloned()
        };
        match replacement {
            Some(val) => out.push_str(&val),
            None => out.push_str(&rest[start..close + 2]),
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

pub fn global_workflows_dir(agent_dir: &Path) -> PathBuf {
    agent_dir.join("workflows")
}

pub fn project_workflows_dir(cwd: &Path) -> PathBuf {
    cwd.join(".pi").join("workflows")
}

pub fn runs_dir(agent_dir: &Path) -> PathBuf {
    agent_dir.join("workflow-runs")
}

fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

pub(crate) fn reject_symlink(path: &Path) -> Result<(), Error> {
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        return Err(format!("Refusing to follow symlink at {}", path.display()).into());
    }
    Ok(())
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8], private: bool) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        if private {
            create_private_dir(parent)?;
        } else {
            fs::create_dir_all(parent)?;
        }
    }
    let seq = RUN_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("tmp.{}.{seq}", std::process::id()));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(if private { 0o600 } else { 0o644 });
    }
    let mut file = opts.open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, path)?;
    Ok(())
}

pub fn save_workflow(
    spec: &WorkflowSpec,
    scope: &str,
    agent_dir: &Path,
    cwd: &Path,
) -> Result<PathBuf, Error> {
    spec.validate()?;
    if spec.name == BUILD {
        return Err(format!("`{BUILD}` is built in. Save this workflow under another name.").into());
    }
    let (dir, private) = match scope {
        "project" => {
            let dot_pi = cwd.join(".pi");
            reject_symlink(&dot_pi)?;
            let wf_dir = project_workflows_dir(cwd);
            reject_symlink(&wf_dir)?;
            (wf_dir, false)
        }
        "global" | "" => (global_workflows_dir(agent_dir), true),
        other => {
            return Err(
                format!("Invalid workflow scope \"{other}\" (expected global or project)").into(),
            );
        }
    };
    let path = dir.join(format!("{}.json", spec.name));
    reject_symlink(&path)?;
    let raw = json::stringify_pretty(spec.to_json(), 2);
    write_atomic(&path, raw.as_bytes(), private)?;
    Ok(path)
}

pub fn list_workflows(agent_dir: &Path, cwd: &Path, project_trusted: bool) -> Vec<SavedWorkflow> {
    scan_workflows(agent_dir, cwd, project_trusted).0.into_values().collect()
}

/// The usable workflows by name, and why each unusable file was refused, keyed by its file name. A
/// broken project file hides the global workflow of the same name rather than letting it run.
fn scan_workflows(
    agent_dir: &Path,
    cwd: &Path,
    project_trusted: bool,
) -> (BTreeMap<String, SavedWorkflow>, BTreeMap<String, String>) {
    let mut by_name: BTreeMap<String, SavedWorkflow> = BTreeMap::new();
    let mut broken: BTreeMap<String, String> = BTreeMap::new();
    let mut dirs: Vec<(&'static str, PathBuf)> = vec![("global", global_workflows_dir(agent_dir))];
    if project_trusted {
        dirs.push(("project", project_workflows_dir(cwd)));
    }
    for (scope, dir) in dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        // Two files can hold one name: `<name>.json` wins, then the first by file name, so the
        // choice does not depend on the order the directory is read in.
        let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        paths.sort();
        let mut found: BTreeMap<String, SavedWorkflow> = BTreeMap::new();
        let mut unusable = Vec::new();
        for path in paths {
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let stem = path.file_stem().and_then(|s| s.to_str()).map(str::to_owned);
            match read_workflow(&path) {
                Ok(spec) => {
                    if stem.as_deref() == Some(spec.name.as_str()) || !found.contains_key(&spec.name) {
                        found.insert(spec.name.clone(), SavedWorkflow { scope, path, spec });
                    }
                }
                Err(error) => {
                    if let Some(stem) = stem {
                        unusable.push((stem, format!("{}: {error}", path.display())));
                    }
                }
            }
        }
        for (name, workflow) in found {
            broken.remove(&name);
            by_name.insert(name, workflow);
        }
        for (stem, why) in unusable {
            by_name.remove(&stem);
            broken.insert(stem, why);
        }
    }
    // A file never replaces the built-in.
    by_name.remove(BUILD);
    broken.remove(BUILD);
    (by_name, broken)
}

fn read_workflow(path: &Path) -> Result<WorkflowSpec, Error> {
    // A pipe or a device would block the read or never end it.
    if !fs::metadata(path)?.is_file() {
        return Err("not a regular file".into());
    }
    let text = fs::read_to_string(path)?;
    WorkflowSpec::from_json(&json::parse(text.trim_start_matches('\u{feff}'))?)
}

pub fn load_workflow(
    name: &str,
    agent_dir: &Path,
    cwd: &Path,
    project_trusted: bool,
) -> Result<SavedWorkflow, Error> {
    if !is_valid_id(name) {
        return Err(format!("Invalid workflow name \"{name}\"").into());
    }
    let (mut by_name, broken) = scan_workflows(agent_dir, cwd, project_trusted);
    by_name.remove(name).ok_or_else(|| match broken.get(name) {
        Some(why) => format!("Workflow \"{name}\" cannot be used: {why}").into(),
        None => format!("Workflow \"{name}\" not found").into(),
    })
}

pub fn delete_workflow(
    name: &str,
    scope: &str,
    agent_dir: &Path,
    cwd: &Path,
) -> Result<PathBuf, Error> {
    if !is_valid_id(name) {
        return Err(format!("Invalid workflow name \"{name}\"").into());
    }
    if name == BUILD {
        return Err(format!("`{BUILD}` is built in and cannot be deleted.").into());
    }
    let dir = if scope == "project" {
        project_workflows_dir(cwd)
    } else {
        global_workflows_dir(agent_dir)
    };
    // The file `list` and `show` use, which need not be named after the workflow. `<name>.json`
    // is the fallback, so that a broken file can still be deleted.
    let found = scan_workflows(agent_dir, cwd, true).0.remove(name);
    let listed = match scope {
        "project" => found.as_ref().filter(|w| w.scope == "project").map(|w| w.path.clone()),
        _ => scan_workflows(agent_dir, cwd, false).0.remove(name).map(|w| w.path),
    };
    let path = listed.unwrap_or_else(|| dir.join(format!("{name}.json")));
    if !path.is_file() {
        let hint = if scope != "project" && found.is_some_and(|w| w.scope == "project") {
            ". It is a project workflow; add --project."
        } else {
            ""
        };
        return Err(format!("Workflow \"{name}\" not found at {}{hint}", path.display()).into());
    }
    fs::remove_file(&path)?;
    Ok(path)
}

pub fn save_run(agent_dir: &Path, run: &WorkflowRun) -> Result<PathBuf, Error> {
    let path = runs_dir(agent_dir).join(format!("{}.json", run.run_id));
    let raw = json::stringify_pretty(run.to_json(), 2);
    write_atomic(&path, raw.as_bytes(), true)?;
    Ok(path)
}

pub fn load_run(agent_dir: &Path, run_id: &str) -> Result<WorkflowRun, Error> {
    if !is_valid_id(run_id) {
        return Err(format!("Invalid run id \"{run_id}\"").into());
    }
    let path = runs_dir(agent_dir).join(format!("{run_id}.json"));
    let text = fs::read_to_string(&path)
        .map_err(|_| format!("Workflow run \"{run_id}\" not found"))?;
    let val = json::parse(&text)?;
    let mut run = WorkflowRun::from_json(&val)?;
    // The file's name is the run: it is what gets locked, and where progress is saved.
    run.run_id = run_id.to_owned();
    Ok(run)
}

pub fn list_runs(agent_dir: &Path, limit: usize) -> Vec<WorkflowRun> {
    let Ok(entries) = fs::read_dir(runs_dir(agent_dir)) else {
        return Vec::new();
    };
    let mut runs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if let Ok(text) = fs::read_to_string(&path)
            && let Ok(val) = json::parse(&text)
            && let Ok(mut run) = WorkflowRun::from_json(&val)
            && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
        {
            run.run_id = stem.to_owned();
            runs.push(run);
        }
    }
    runs.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    runs.truncate(limit);
    runs
}

/// Resolve and validate inputs against `spec.inputs`.
pub fn resolve_inputs(
    spec: &WorkflowSpec,
    provided: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, Error> {
    let mut out = provided.clone();
    for inp in &spec.inputs {
        if !out.contains_key(&inp.name) {
            if let Some(def) = &inp.default {
                out.insert(inp.name.clone(), def.clone());
            } else if inp.required {
                return Err(format!(
                    "Workflow \"{}\" requires input \"{}\"",
                    spec.name, inp.name
                )
                .into());
            }
        }
    }
    Ok(out)
}

/// Build or resume a `WorkflowRun` from `spec`, carrying over already-completed step
/// outputs by step ID so spec edits (added/removed steps) never panic on resume.
pub fn prepare_run(
    spec: &WorkflowSpec,
    provided_inputs: &BTreeMap<String, String>,
    resume_run_id: Option<&str>,
    agent_dir: &Path,
) -> Result<WorkflowRun, Error> {
    spec.validate()?;
    reject_unknown_inputs(spec, provided_inputs)?;
    let now = crate::session::millis();
    if let Some(rid) = resume_run_id {
        let prev = load_run(agent_dir, rid)?;
        if prev.workflow_name != spec.name {
            if prev.workflow_name.starts_with(UNSAVED) && spec.name.starts_with(UNSAVED) {
                return Err(format!("Run \"{rid}\" had other steps. Resume it with exactly the same `steps`, or start a new run without `resumeRunId`.").into());
            }
            return Err(format!(
                "Run \"{rid}\" belongs to workflow \"{}\", not \"{}\"",
                prev.workflow_name, spec.name
            )
            .into());
        }
        // Where runs are locked, holding the lock proves a `running` run's process is gone.
        if prev.status == "running" && !cfg!(unix) {
            return Err(format!(
                "Run \"{rid}\" is currently marked `running`; wait for it to finish or abort it before resuming"
            )
            .into());
        }
        // Reject input overrides that differ from the prior run's inputs to avoid mixing stale outputs.
        for (k, v) in provided_inputs {
            if let Some(old) = prev.inputs.get(k)
                && old != v
            {
                return Err(format!(
                    "Cannot override input \"{k}\" when resuming run \"{rid}\" (previous: \"{old}\", new: \"{v}\"); start a new run instead"
                )
                .into());
            }
        }
        let mut merged_inputs = prev.inputs.clone();
        for (k, v) in provided_inputs {
            merged_inputs.insert(k.clone(), v.clone());
        }
        let inputs = resolve_inputs(spec, &merged_inputs)?;
        let prev_by_id: BTreeMap<String, StepResult> = prev
            .steps
            .into_iter()
            .map(|s| (s.id.clone(), s))
            .collect();
        // A result is kept only when every step it was built on is kept too: one that runs
        // again (a failed `onError: continue` step) takes its dependants with it.
        let mut kept: BTreeSet<&str> = spec
            .steps
            .iter()
            .filter(|s| prev_by_id.get(&s.id).is_some_and(|old| old.status == "completed"))
            .map(|s| s.id.as_str())
            .collect();
        while let Some(stale) = spec
            .steps
            .iter()
            .find(|s| kept.contains(s.id.as_str()) && !s.depends_on.iter().all(|d| kept.contains(d.as_str())))
        {
            kept.remove(stale.id.as_str());
        }
        let steps = spec
            .steps
            .iter()
            .map(|s| {
                if let Some(old) = prev_by_id.get(&s.id)
                    && kept.contains(s.id.as_str())
                {
                    old.clone()
                } else {
                    StepResult {
                        id: s.id.clone(),
                        status: "pending".to_owned(),
                        handle: None,
                        output: String::new(),
                        error: None,
                        started_at: None,
                        finished_at: None,
                    }
                }
            })
            .collect();
        Ok(WorkflowRun {
            run_id: prev.run_id,
            workflow_name: prev.workflow_name,
            status: "running".to_owned(),
            inputs,
            steps,
            created_at: prev.created_at,
            updated_at: now,
        })
    } else {
        let inputs = resolve_inputs(spec, provided_inputs)?;
        let seq = RUN_SEQ.fetch_add(1, Ordering::Relaxed);
        let run_id = format!("wf-{now}-{}-{seq}", std::process::id());
        let steps = spec
            .steps
            .iter()
            .map(|s| StepResult {
                id: s.id.clone(),
                status: "pending".to_owned(),
                handle: None,
                output: String::new(),
                error: None,
                started_at: None,
                finished_at: None,
            })
            .collect();
        Ok(WorkflowRun {
            run_id,
            workflow_name: spec.name.clone(),
            status: "running".to_owned(),
            inputs,
            steps,
            created_at: now,
            updated_at: now,
        })
    }
}

/// Held while a run executes, so two processes never drive one run and a run whose process died
/// can be told apart from a live one.
fn lock_run(agent_dir: &Path, run_id: &str) -> Result<fs::File, Error> {
    if !is_valid_id(run_id) {
        return Err(format!("Invalid run id \"{run_id}\"").into());
    }
    let dir = runs_dir(agent_dir);
    fs::create_dir_all(&dir)?;
    crate::fsutil::lock(&dir.join(format!("{run_id}.lock")), false)?
        .ok_or_else(|| format!("Run \"{run_id}\" is already running; wait for it to finish").into())
}

/// Lock a run to resume it. A run that is not there is not locked: that would leave a lock file
/// for every id a model tries.
fn lock_existing_run(agent_dir: &Path, run_id: &str) -> Result<fs::File, Error> {
    if !is_valid_id(run_id) {
        return Err(format!("Invalid run id \"{run_id}\"").into());
    }
    if !runs_dir(agent_dir).join(format!("{run_id}.json")).is_file() {
        return Err(format!("Workflow run \"{run_id}\" not found").into());
    }
    lock_run(agent_dir, run_id)
}

/// The `subagent` call one step makes: its prompt, its agent file, then its own settings.
pub(crate) fn step_arguments(
    def: &WorkflowStep,
    mut prompt: String,
    agents: &AgentModes,
) -> Value {
    let mut args = object! {
        task: prompt.as_str(),
        role: def.role.as_deref().unwrap_or(def.id.as_str()),
    };
    if let Some(agent_name) = def.agent.as_deref()
        && let Some(mode) = agents.find(agent_name)
    {
        if def.role.is_none() {
            args["role"] = mode.name.as_str().into();
        }
        if let Some(h) = &mode.harness {
            args["harness"] = h.as_str().into();
        }
        if def.provider.is_none()
            && let Some(p) = &mode.provider
        {
            args["provider"] = p.as_str().into();
        }
        if def.model.is_none()
            && let Some(m) = &mode.model
        {
            args["model"] = m.as_str().into();
        }
        if def.thinking.is_none()
            && let Some(t) = &mode.thinking
        {
            args["thinking"] = t.as_str().into();
        }
        if let Some(tier) = &mode.service_tier {
            args["service_tier"] = tier.as_str().into();
        }
        if def.read_only.is_none()
            && let Some(ro) = mode.read_only
        {
            args["read_only"] = ro.into();
        }
        if def.tools.is_none()
            && let Some(tools) = &mode.tools
        {
            let mut arr = Value::new_array();
            for t in tools {
                let _ = arr.push(t.as_str());
            }
            args["tools"] = arr;
        }
        if !mode.instructions.trim().is_empty() {
            prompt = format!(
                "<agent_mode name=\"{}\">\n{}\n</agent_mode>\n\n{}",
                mode.name,
                mode.instructions.trim(),
                prompt
            );
            args["task"] = prompt.as_str().into();
        }
    }
    if let Some(p) = &def.provider {
        args["provider"] = p.as_str().into();
    }
    if let Some(m) = &def.model {
        args["model"] = m.as_str().into();
    }
    if let Some(t) = &def.thinking {
        args["thinking"] = t.as_str().into();
    }
    if let Some(ro) = def.read_only {
        args["read_only"] = ro.into();
    }
    if let Some(tools) = &def.tools {
        let mut arr = Value::new_array();
        for t in tools {
            let _ = arr.push(t.as_str());
        }
        args["tools"] = arr;
    }
    args
}

/// Execute a workflow DAG wave-by-wave using `SubagentManager`.
/// Each wave of ready steps runs concurrently in bounded batches via `std::thread::scope`.
#[allow(clippy::too_many_arguments)]
pub fn execute_workflow(
    spec: &WorkflowSpec,
    provided_inputs: &BTreeMap<String, String>,
    resume_run_id: Option<&str>,
    agent_dir: &Path,
    subagents: &Arc<SubagentManager>,
    agents: &AgentModes,
    parent_tools: &[String],
    inherited: &InheritedProvider,
    cancel: &Cancellation,
) -> Result<WorkflowRun, Error> {
    // Validate agent personas up front so typos fail immediately before spawning subagents.
    for step in &spec.steps {
        if let Some(agent_name) = step.agent.as_deref()
            && agents.find(agent_name).is_none()
        {
            return Err(format!(
                "Step \"{}\" references unknown agent persona \"{agent_name}\"",
                step.id
            )
            .into());
        }
    }
    let resumed_lock = resume_run_id.map(|id| lock_existing_run(agent_dir, id)).transpose()?;
    let mut run = prepare_run(spec, provided_inputs, resume_run_id, agent_dir)?;
    let _run_lock = match resumed_lock {
        Some(lock) => lock,
        None => lock_run(agent_dir, &run.run_id)?,
    };
    save_run(agent_dir, &run)?;

    let step_map: BTreeMap<&str, &WorkflowStep> =
        spec.steps.iter().map(|s| (s.id.as_str(), s)).collect();

    // Stopping every agent stops the workflow that launches them, not only the ones now running.
    let stops = subagents.stop_generation();
    let stopped = || cancel.aborted() || subagents.stop_generation() != stops;

    loop {
        if stopped() {
            run.status = "aborted".to_owned();
            run.updated_at = crate::session::millis();
            save_run(agent_dir, &run)?;
            return Ok(run);
        }

        let status_by_id: BTreeMap<String, String> = run
            .steps
            .iter()
            .map(|s| (s.id.clone(), s.status.clone()))
            .collect();

        // Find all pending steps whose dependencies are satisfied.
        let mut ready: Vec<usize> = Vec::new();
        let mut blocked: Vec<usize> = Vec::new();
        for (idx, sr) in run.steps.iter().enumerate() {
            if sr.status != "pending" {
                continue;
            }
            let Some(def) = step_map.get(sr.id.as_str()).copied() else {
                continue;
            };
            let mut all_ready = true;
            for dep in &def.depends_on {
                let dep_st = status_by_id.get(dep).map(String::as_str).unwrap_or("pending");
                let Some(dep_def) = step_map.get(dep.as_str()).copied() else {
                    all_ready = false;
                    continue;
                };
                match dep_st {
                    "completed" => {}
                    "failed" | "skipped" if dep_def.on_error == "continue" => {}
                    "failed" | "skipped" => {
                        blocked.push(idx);
                        all_ready = false;
                    }
                    _ => {
                        all_ready = false;
                    }
                }
            }
            if all_ready {
                ready.push(idx);
            }
        }

        if ready.is_empty() {
            // Skip only what waits on a failure, then look again: a step after a skipped one
            // that says `continue` still runs.
            if blocked.is_empty() {
                break;
            }
            for idx in blocked {
                run.steps[idx].status = "skipped".to_owned();
            }
            continue;
        }

        // A step is launched as a single agent, which is refused when every slot is taken, so wait
        // for one. With no slots at all none would ever free, and the launch says so.
        let max = subagents.config.max_concurrent;
        while max > 0 && subagents.running_count() >= max && !stopped() {
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        if stopped() {
            continue;
        }
        // At most 4 per wave, so that wide waves do not exhaust OS threads.
        let free_slots = max.saturating_sub(subagents.running_count()).clamp(1, 4);
        ready.truncate(free_slots);

        let outputs_snapshot: BTreeMap<String, (String, String)> = run
            .steps
            .iter()
            .filter(|s| s.status != "pending" && s.status != "running")
            .map(|s| (s.id.clone(), (s.status.clone(), s.output.clone())))
            .collect();

        // Build per-step subagent args (validating templates before marking running).
        let mut wave_jobs: Vec<(usize, Value)> = Vec::with_capacity(ready.len());
        for &idx in &ready {
            let def = step_map[run.steps[idx].id.as_str()];
            // `{{name}}` of an input with no value is as unfilled as `{{inputs.name}}`. Other
            // braces are left alone, for prompts that are about templates.
            let unset = placeholders(&def.prompt)
                .find(|p| !run.inputs.contains_key(*p) && spec.inputs.iter().any(|i| i.name == *p));
            let filled = match unset {
                Some(name) => Err(format!("Unresolved workflow input placeholder `{{{{{name}}}}}`").into()),
                None => interpolate_template_checked(&def.prompt, &run.inputs, &outputs_snapshot),
            };
            let prompt = match filled {
                Ok(prompt) => prompt,
                Err(error) => {
                    let step = &mut run.steps[idx];
                    step.status = "failed".to_owned();
                    step.error = Some(error.to_string());
                    step.finished_at = Some(crate::session::millis());
                    continue;
                }
            };
            wave_jobs.push((idx, step_arguments(def, prompt, agents)));
        }

        // Mark wave steps running and persist before spawning.
        let wave_start = crate::session::millis();
        for &(idx, _) in &wave_jobs {
            run.steps[idx].status = "running".to_owned();
            run.steps[idx].started_at = Some(wave_start);
        }
        run.updated_at = wave_start;
        save_run(agent_dir, &run)?;

        // Execute the ready wave concurrently in OS threads (tokio-free), preserving each step's idx.
        let wave_results: Vec<(usize, Result<Value, String>)> = std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(wave_jobs.len());
            for (idx, args) in wave_jobs {
                let sub = subagents.clone();
                let c = cancel.clone();
                handles.push((
                    idx,
                    scope.spawn(move || {
                        sub.execute_subagent(&args, parent_tools, inherited, &c, |_| {})
                            .map_err(|e| e.to_string())
                    }),
                ));
            }
            handles
                .into_iter()
                .map(|(idx, h)| {
                    let res = h
                        .join()
                        .unwrap_or_else(|_| Err("Workflow worker thread panicked".to_owned()));
                    (idx, res)
                })
                .collect()
        });

        let wave_end = crate::session::millis();
        for (idx, outcome) in wave_results {
            let sr = &mut run.steps[idx];
            sr.finished_at = Some(wave_end);
            match outcome {
                Ok(val) => {
                    let is_err = val["isError"] == true;
                    let text = step_text(&val);
                    sr.handle = val["details"]["handle"].as_str().map(str::to_owned);
                    if is_err {
                        sr.status = "failed".to_owned();
                        sr.error = Some(text);
                    } else {
                        sr.status = "completed".to_owned();
                        sr.output = text;
                    }
                }
                Err(err) => {
                    sr.status = "failed".to_owned();
                    sr.error = Some(err);
                }
            }
        }
        run.updated_at = wave_end;
        save_run(agent_dir, &run)?;
    }

    let any_failed = run.steps.iter().any(|s| s.status == "failed");
    run.status = if stopped() {
        "aborted".to_owned()
    } else if any_failed {
        "failed".to_owned()
    } else {
        "completed".to_owned()
    };
    run.updated_at = crate::session::millis();
    save_run(agent_dir, &run)?;
    Ok(run)
}

/// A step's answer alone. The tool text puts Typo's own agent header above it, which belongs
/// neither in the report nor in the next step's prompt.
fn step_text(val: &Value) -> String {
    if val["isError"] != true
        && let Some(answer) = val["details"]["finalOutput"].as_str()
    {
        return answer.to_owned();
    }
    let mut parts = Vec::new();
    for item in val["content"].members() {
        if let Some(t) = item["text"].as_str() {
            parts.push(t);
        }
    }
    parts.join("\n")
}

/// Deferred tool definitions loaded on demand via `load_tools`.
pub fn tool_definitions() -> Vec<Value> {
    vec![object! {
        "type": "function",
        function: {
            name: TOOL_NAME,
            description: "Several agents following set steps. `run` starts a saved workflow by `name`, or your own `steps` once without saving them. A step waits for the steps in its `dependsOn`, and {{steps.<id>}} in its prompt passes an earlier answer on. Steps that do not wait for each other run in parallel. The built-in `build` (inputs {\"goal\":\"...\"}) is a planner, parallel workers and a reviewer that can send work back; you accept the result. `save` keeps steps to reuse, `list` shows what exists, `status` shows runs.",
            parameters: {
                "type": "object",
                properties: {
                    action: { "type": "string", "enum": ["run", "save", "list", "status"] },
                    name: { "type": "string", description: "run, save: workflow name (ASCII letters, digits, '-' or '_')." },
                    inputs: { "type": "object", description: "run: values for {{inputs.<k>}}. save: the input schema { inputName: { description, default?, required? } }." },
                    steps: {
                        "type": "array",
                        description: "save, or run without `name`: the steps.",
                        items: {
                            "type": "object",
                            properties: {
                                id: { "type": "string" },
                                prompt: { "type": "string", description: "Task prompt; supports {{inputs.<k>}} and {{steps.<id>}}." },
                                dependsOn: { "type": "array", items: { "type": "string" } },
                                agent: { "type": "string", description: "Optional agent persona from agents/*.md." },
                                role: { "type": "string" },
                                provider: { "type": "string" },
                                model: { "type": "string" },
                                thinking: { "type": "string" },
                                tools: { "type": "array", items: { "type": "string" } },
                                readOnly: { "type": "boolean" },
                                onError: { "type": "string", "enum": ["fail", "continue"] }
                            },
                            required: ["id", "prompt"]
                        }
                    },
                    description: { "type": "string", description: "save: what this workflow does." },
                    scope: { "type": "string", "enum": ["global", "project"], description: "save: 'global' (~/.typo/agent/workflows, default) or 'project' (.pi/workflows)." },
                    resumeRunId: { "type": "string", description: "run: a previous run to continue from its failed and pending steps." },
                    runId: { "type": "string", description: "status: one run to show (omit to list recent runs)." },
                    limit: { "type": "integer", description: "status: most runs to list (default 10)." }
                },
                required: ["action"]
            }
        }
    }]
}

/// Workflow files and step outputs are not ours, so their control codes never reach the terminal.
fn print_clean(text: &str) {
    println!("{}", crate::interactive::strip_controls_keep_tabs(text));
}

/// CLI handler for `typo workflow <list|show|runs|status|delete|help>`.
pub fn run_cli(args: Vec<String>) -> Result<ExitCode, Error> {
    let agent_dir = resources::agent_dir()?;
    let cwd = std::env::current_dir()?;
    let cmd = args.first().map(String::as_str).unwrap_or("list");
    match cmd {
        "list" | "ls" => {
            for line in listing(&agent_dir, &cwd, true) {
                print_clean(&line);
            }
            Ok(ExitCode::SUCCESS)
        }
        "show" => {
            let name = args
                .get(1)
                .ok_or("Usage: typo workflow show <name>")?;
            if name == BUILD {
                print_clean(&build_summary());
                return Ok(ExitCode::SUCCESS);
            }
            let wf = load_workflow(name, &agent_dir, &cwd, true)?;
            print_clean(&wf.spec.format_summary());
            print_clean(&format!("  File: {}", wf.path.display()));
            Ok(ExitCode::SUCCESS)
        }
        "runs" => {
            let runs = list_runs(&agent_dir, 20);
            if runs.is_empty() {
                println!("No workflow runs recorded yet.");
            } else {
                for r in runs {
                    print_clean(&r.format_report());
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        "status" => {
            let run_id = args
                .get(1)
                .ok_or("Usage: typo workflow status <run-id>")?;
            let run = load_run(&agent_dir, run_id)?;
            print_clean(&run.format_report());
            for s in &run.steps {
                if !s.output.is_empty() {
                    print_clean(&format!("\n--- {} ---\n{}", s.id, s.output));
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        "delete" | "rm" if !crate::asks_help(&args[1..]) => {
            if let Some(extra) = args.iter().skip(2).find(|a| *a != "--project" && *a != "-p") {
                return Err(format!("Unexpected argument \"{extra}\". Nothing was deleted.").into());
            }
            let name = args
                .get(1)
                .ok_or("Usage: typo workflow delete <name> [--project]")?;
            let scope = if args.iter().any(|a| a == "--project" || a == "-p") {
                "project"
            } else {
                "global"
            };
            let removed = delete_workflow(name, scope, &agent_dir, &cwd)?;
            println!("Removed workflow `{name}` ({})", removed.display());
            Ok(ExitCode::SUCCESS)
        }
        "-h" | "--help" | "help" | "delete" | "rm" => {
            println!(
                "Usage: typo workflow <subcommand>\n\n\
                 Subcommands:\n\
                   list                  List the built-in and saved workflows\n\
                   show <name>           Show workflow inputs and DAG steps\n\
                   runs                  List recent workflow runs\n\
                   status <run-id>       Inspect a run's step statuses and outputs\n\
                   delete <name>         Delete a saved workflow (--project for .pi/workflows)\n\n\
                 Inside an interactive session, use `/workflow list|show|run|runs|resume` or ask the agent to create/run workflows."
            );
            Ok(ExitCode::SUCCESS)
        }
        other => Err(format!(
            "Unknown workflow subcommand \"{other}\". Run `typo workflow --help`."
        )
        .into()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn resuming_a_run_that_does_not_exist_leaves_no_lock_file() {
        let dir = tempfile_dir("nolock");
        assert!(lock_existing_run(&dir, "nope").is_err());
        let left: Vec<_> = std::fs::read_dir(runs_dir(&dir)).map(|d| d.flatten().collect()).unwrap_or_default();
        assert!(left.is_empty(), "left behind: {left:?}");
    }

    fn tempfile_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("wf-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn chain(n: usize) -> Value {
        let mut steps = Value::new_array();
        for i in 0..n {
            let mut st = object! { id: format!("s{i}"), prompt: "go" };
            if i > 0 {
                st["dependsOn"] = json::array![format!("s{}", i - 1)];
            }
            steps.push(st).unwrap();
        }
        object! { name: "w", steps: steps }
    }

    #[test]
    fn a_long_chain_of_steps_is_checked_in_a_moment() {
        let spec = chain(3000);
        let start = std::time::Instant::now();
        WorkflowSpec::from_json(&spec).unwrap();
        let took = start.elapsed();
        eprintln!("chain 3000 took {took:?}");
        assert!(took < std::time::Duration::from_secs(5), "3000 chained steps took {took:?} to check");
    }

    use super::*;

    #[test]
    fn build_is_reserved_listed_once_and_first() {
        let dir = temp("reserved");
        let folder = global_workflows_dir(&dir);
        fs::create_dir_all(&folder).unwrap();
        let body = |name: &str| format!(r#"{{"name":"{name}","steps":[{{"id":"a","prompt":"x"}}]}}"#);
        // Named `build` by its file, and by what it declares.
        fs::write(folder.join("build.json"), body("build")).unwrap();
        fs::write(folder.join("zz.json"), body("build")).unwrap();
        fs::write(folder.join("alpha.json"), body("alpha")).unwrap();
        let lines = listing(&dir, &dir, false);
        assert!(lines[0].starts_with("build [built-in]"), "{lines:?}");
        assert!(lines[1].starts_with("alpha [global]") && lines.len() == 2, "{lines:?}");
        assert!(load_workflow("build", &dir, &dir, false).is_err());
        assert!(delete_workflow("build", "global", &dir, &dir).is_err());
        assert!(folder.join("build.json").exists());
        let spec = WorkflowSpec::from_json(&json::parse(&body("build")).unwrap()).unwrap();
        assert!(save_workflow(&spec, "global", &dir, &dir).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_listing_names_a_file_that_cannot_be_used() {
        let dir = temp("broken-listed");
        let folder = global_workflows_dir(&dir);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("mine.json"), r#"{"name":"mine","steps":[{"id":"a","prompt":"hi",}]}"#).unwrap();
        let lines = listing(&dir, &dir, false);
        assert!(lines.len() == 2 && lines[1].starts_with("cannot be used: ") && lines[1].contains("mine.json: "), "{lines:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_tool_call_names_what_is_missing() {
        let refused = |raw: &str| parse_call(&json::parse(raw).unwrap()).err().unwrap_or_else(|| panic!("accepted {raw}")).to_string();
        assert!(refused("{}").contains("`action`"));
        assert!(refused(r#"{"action":"delete"}"#).contains("run, save, list or status"));
        assert!(refused(r#"{"action":"save","name":"w"}"#).contains("`steps`"));
        assert!(refused(r#"{"action":"run"}"#).contains("`name`"));
        assert!(refused(r#"{"action":"run","name":"w","steps":[{"id":"a","prompt":"x"}]}"#).contains("not both"));
        assert!(refused(r#"{"action":"run","name":"build"}"#).contains("goal"));
        assert!(refused(r#"{"action":"run","name":"build","inputs":{"goal":"  "}}"#).contains("goal"));
        assert!(refused(r#"{"action":"run","name":"build","inputs":{"goal":"g","gaol":"x"}}"#).contains("gaol"));
        assert!(refused(r#"{"action":"run","name":"build","inputs":{"goal":"g"},"resumeRunId":"wf-1"}"#).contains("resumed"));
    }

    #[test]
    fn inline_steps_are_checked_like_a_saved_workflow() {
        let call = |steps: &str| parse_call(&json::parse(&format!(r#"{{"action":"run","steps":{steps}}}"#)).unwrap());
        let ok = r#"[{"id":"a","prompt":"x"},{"id":"b","prompt":"{{steps.a}}","dependsOn":["a"]}]"#;
        match call(ok) {
            Ok(Call::Run { target: Target::Steps(spec), .. }) => assert!(spec.name.starts_with(UNSAVED) && spec.steps.len() == 2),
            _ => panic!("inline steps were refused"),
        }
        // Other steps make another run, so a resume never takes over their answers.
        let name = |steps: &str| match call(steps) {
            Ok(Call::Run { target: Target::Steps(spec), .. }) => spec.name,
            _ => panic!("inline steps were refused"),
        };
        assert_eq!(name(r#"[{"id":"a","prompt":"x"}]"#), name(r#"[{"prompt":"x","id":"a"}]"#));
        assert_ne!(name(r#"[{"id":"a","prompt":"x"}]"#), name(r#"[{"id":"a","prompt":"y"}]"#));
        assert!(call(r#"[{"id":"a","prompt":"{{steps.b}}"}]"#).is_err());
        assert!(call(r#"[{"id":"a","prompt":"x","dependsOn":["a"]}]"#).is_err());
        assert!(call(r#"[{"id":"a","prompt":"x","readOnly":"true"}]"#).is_err());
        assert!(!is_valid_id(UNSAVED), "a saved workflow could take an unsaved run's name");
    }

    #[test]
    fn a_steps_output_is_the_answer_without_the_agent_header() {
        let mut val = object! {
            isError: false,
            content: [{ "type": "text", text: "[Subagent sa-1 (w1, depth 1/3, completed)]\ndone 1" }],
            details: { finalOutput: "done 1" },
        };
        assert_eq!(step_text(&val), "done 1");
        val["details"] = object! {};
        assert!(step_text(&val).ends_with("done 1"));
    }

    #[test]
    fn scalar_input_defaults_are_kept_as_text() {
        for inputs in [
            object! { n: { default: 5 }, b: { default: true } },
            json::parse(r#"[{"name":"n","default":5},{"name":"b","default":true}]"#).unwrap(),
        ] {
            let spec = WorkflowSpec::from_json(&object! { name: "d", inputs: inputs, steps: [{ id: "a", prompt: "x" }] }).unwrap();
            let resolved = resolve_inputs(&spec, &BTreeMap::new()).unwrap();
            assert_eq!((resolved["n"].as_str(), resolved["b"].as_str()), ("5", "true"));
        }
        let object_default = object! { name: "d", inputs: { n: { default: {} } }, steps: [{ id: "a", prompt: "x" }] };
        assert!(WorkflowSpec::from_json(&object_default).is_err());
    }

    #[test]
    fn a_dependency_that_is_not_a_list_is_an_error() {
        let spec = object! { name: "d", steps: [{ id: "a", prompt: "x" }, { id: "b", dependsOn: "a", prompt: "y" }] };
        assert!(WorkflowSpec::from_json(&spec).is_err());
    }

    #[test]
    fn a_broken_project_workflow_is_not_replaced_by_the_global_one_and_a_bom_is_accepted() {
        let dir = temp("shadow");
        let (agent_dir, cwd) = (dir.join("agent"), dir.join("proj"));
        let body = |description: &str| format!(r#"{{"name":"w","description":"{description}","steps":[{{"id":"a","prompt":"x"}}]}}"#);
        for (folder, text) in [(global_workflows_dir(&agent_dir), body("global")), (project_workflows_dir(&cwd), format!("\u{feff}{}", body("project")))] {
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("w.json"), text).unwrap();
        }
        assert_eq!(load_workflow("w", &agent_dir, &cwd, true).unwrap().spec.description, "project");

        fs::write(project_workflows_dir(&cwd).join("w.json"), "{ \"name\": \"w\", ").unwrap();
        let error = load_workflow("w", &agent_dir, &cwd, true).err().expect("broken file").to_string();
        assert!(error.contains("w.json"), "{error}");
        assert!(list_workflows(&agent_dir, &cwd, true).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

#[test]
    fn of_two_files_with_one_name_the_one_named_after_it_is_used() {
        let dir = temp("twins");
        let folder = global_workflows_dir(&dir);
        fs::create_dir_all(&folder).unwrap();
        let body = |description: &str| format!(r#"{{"name":"deploy","description":"{description}","steps":[{{"id":"a","prompt":"x"}}]}}"#);
        // Enough backups that directory order alone would not pick the right file.
        for n in 0..20 {
            fs::write(folder.join(format!("old{n}.json")), body("backup")).unwrap();
        }
        fs::write(folder.join("deploy.json"), body("current")).unwrap();
        assert_eq!(load_workflow("deploy", &dir, &dir, false).unwrap().spec.description, "current");
        fs::write(folder.join("deploy.json"), "{").unwrap();
        assert!(load_workflow("deploy", &dir, &dir, false).is_err(), "a backup ran in place of the broken file");
        let _ = fs::remove_dir_all(&dir);
    }

#[test]
    fn a_skipped_step_that_says_continue_does_not_block_the_next() {
        let dir = temp("skip-continue");
        let manager = crate::subagent::SubagentManager::new(Default::default(), dir.clone(), "sess-skip".into(), None).unwrap();
        let mut spec = WorkflowSpec::from_json(&object! { name: "s", steps: [
            { id: "a", prompt: "x" },
            { id: "b", dependsOn: ["a"], onError: "continue", prompt: "x" },
            { id: "c", dependsOn: ["b"], prompt: "x" },
        ] }).unwrap();
        // `a` and `c` fail on their templates before any agent is started, so no model is needed.
        for id in [0, 2] {
            spec.steps[id].prompt = "{{inputs.missing}}".into();
        }
        let provider = InheritedProvider {
            provider: "local".into(), model: "none".into(), thinking: None, service_tier: None,
            api_key: None, custom_base_url: None, custom_api: None,
            known_providers: Vec::new(), custom_providers: Vec::new(),
        };
        let run = execute_workflow(&spec, &BTreeMap::new(), None, &dir, &manager, &Default::default(), &[], &provider, &Cancellation::default()).unwrap();
        let states: Vec<&str> = run.steps.iter().map(|s| s.status.as_str()).collect();
        assert_eq!(states, ["failed", "skipped", "failed"]);
        let _ = fs::remove_dir_all(&dir);
    }

#[test]
    fn a_run_is_saved_to_the_file_it_was_read_from() {
        let dir = temp("run-id");
        fs::create_dir_all(runs_dir(&dir)).unwrap();
        fs::write(runs_dir(&dir).join("copy.json"), r#"{"runId":"../../escaped","workflow":"w","steps":[]}"#).unwrap();
        assert_eq!(load_run(&dir, "copy").unwrap().run_id, "copy");
        assert_eq!(list_runs(&dir, 5)[0].run_id, "copy");
        let _ = fs::remove_dir_all(&dir);
    }

#[test]
    fn braces_that_are_not_a_placeholder_are_left_as_written() {
        let inputs = BTreeMap::from([("topic".to_owned(), "tea".to_owned())]);
        for (template, filled) in [
            ("To write {{ literally. Topic: {{inputs.topic}}", "To write {{ literally. Topic: tea"),
            ("{{ .Values.name }}", "{{ .Values.name }}"),
            ("{{{inputs.topic}}}", "{tea}"),
            ("{{ inputs.topic }} and {{", "tea and {{"),
        ] {
            assert_eq!(interpolate_template_checked(template, &inputs, &BTreeMap::new()).unwrap(), filled);
        }
        assert_eq!(referenced_step_ids("{{ x {{{steps.a.output}}} {{steps.b}} }}"), ["a", "b"]);
    }

    #[test]
    fn an_apostrophe_inside_a_word_is_kept() {
        assert_eq!(split_shell_words("w q=what's n=2"), ["w", "q=what's", "n=2"]);
        assert_eq!(split_shell_words("w msg='two words' \"a b\""), ["w", "msg=two words", "a b"]);
        assert_eq!(split_shell_words("~/\"My Dir\"/a.png it/'s b'/c"), ["~/My Dir/a.png", "it/s b/c"]);
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("typo-wf-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_step_whose_template_cannot_be_filled_fails_the_run_instead_of_leaving_it_running() {
        let agent_dir = temp("unfilled");
        let spec = WorkflowSpec::from_json(&object! {
            name: "unfilled",
            inputs: { note: { required: false } },
            steps: [{ id: "a", prompt: "Say {{inputs.note}}" }, { id: "bare", prompt: "Say {{note}} {{ vue }}" }]
        })
        .unwrap();
        let subagents = SubagentManager::new(Default::default(), agent_dir.clone(), "wf".into(), None).unwrap();
        let inherited = InheritedProvider {
            provider: "local".into(),
            model: "none".into(),
            thinking: None,
            service_tier: None,
            api_key: None,
            custom_base_url: None,
            custom_api: None,
            known_providers: Vec::new(),
            custom_providers: Vec::new(),
        };
        let run = execute_workflow(
            &spec,
            &BTreeMap::new(),
            None,
            &agent_dir,
            &subagents,
            &AgentModes::default(),
            &[],
            &inherited,
            &Cancellation::default(),
        )
        .unwrap();
        assert_eq!(run.status, "failed");
        assert!(run.steps[0].error.as_deref().unwrap().contains("inputs.note"));
        assert!(run.steps[1].error.as_deref().unwrap().contains("{{note}}"));
        assert_eq!(load_run(&agent_dir, &run.run_id).unwrap().status, "failed");
        let _ = fs::remove_dir_all(&agent_dir);
    }

    #[test]
    fn a_step_limit_of_the_wrong_type_is_an_error_naming_the_step_and_field() {
        for (field, value) in [("readOnly", json::JsonValue::from("true")), ("read_only", 1.into()), ("tools", "read".into()), ("tools", json::array![1])] {
            let mut step = object! { id: "look", prompt: "x" };
            step[field] = value;
            let error = WorkflowSpec::from_json(&object! { name: "d", steps: [step] }).unwrap_err().to_string();
            assert!(error.contains("\"look\"") && error.contains(field), "{error}");
        }
    }

    #[test]
    fn a_mistyped_input_is_refused() {
        let dir = temp("inputs");
        let spec = WorkflowSpec::from_json(&object! {
            name: "d",
            inputs: { word: { default: "w" } },
            steps: [{ id: "a", prompt: "{{inputs.word}} {{ extra }}" }]
        })
        .unwrap();
        let given = |key: &str| BTreeMap::from([(key.to_owned(), "v".to_owned())]);
        let error = prepare_run(&spec, &given("wrod"), None, &dir).err().expect("refused").to_string();
        assert_eq!(error, "unknown input \"wrod\"; this workflow takes word");
        for known in ["word", "extra"] {
            assert!(prepare_run(&spec, &given(known), None, &dir).is_ok());
        }
        let words = |text: &str| text.split(' ').map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(
            parse_inputs(&words("topic=my cat"), "goal").unwrap_err(),
            "\"cat\" is not key=value. Put quotes around a value with spaces: topic=\"my cat\""
        );
        assert!(parse_inputs(&words("add a page"), "goal").unwrap_err().ends_with("goal=\"add a page\""));
        assert_eq!(parse_inputs(&words("a=b=c"), "goal"), Ok(BTreeMap::from([("a".to_owned(), "b=c".to_owned())])));
        assert_eq!(shortened("short", 5), "short");
        assert_eq!(shortened("longer", 5), "longe…");
        assert_eq!(shortened("one\ntwo", 5), "one…");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resume_runs_again_what_was_built_on_a_step_that_runs_again() {
        let dir = temp("rebuilt");
        // Listed out of dependency order on purpose.
        let spec = WorkflowSpec::from_json(&object! { name: "d", steps: [
            { id: "c", prompt: "z", dependsOn: ["b"] },
            { id: "b", prompt: "y", dependsOn: ["a"] },
            { id: "a", prompt: "x", onError: "continue" },
            { id: "other", prompt: "w" }
        ] })
        .unwrap();
        let mut run = prepare_run(&spec, &BTreeMap::new(), None, &dir).unwrap();
        for step in &mut run.steps {
            step.status = if step.id == "a" { "failed" } else { "completed" }.to_owned();
        }
        run.status = "failed".to_owned();
        save_run(&dir, &run).unwrap();
        let resumed = prepare_run(&spec, &BTreeMap::new(), Some(&run.run_id), &dir).unwrap();
        let states: Vec<&str> = resumed.steps.iter().map(|s| s.status.as_str()).collect();
        assert_eq!(states, ["pending", "pending", "pending", "completed"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_workflow_is_deleted_from_the_file_it_is_listed_from() {
        let dir = temp("renamed");
        let (agent_dir, cwd) = (dir.join("agent"), dir.join("proj"));
        let file = project_workflows_dir(&cwd).join("other-file.json");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, r#"{"name":"named","steps":[{"id":"a","prompt":"x"}]}"#).unwrap();
        let error = delete_workflow("named", "global", &agent_dir, &cwd).unwrap_err().to_string();
        assert!(error.ends_with("add --project."), "{error}");
        assert_eq!(delete_workflow("named", "project", &agent_dir, &cwd).unwrap(), file);
        assert!(!file.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_run_left_running_by_a_dead_process_can_be_resumed_but_a_live_one_cannot() {
        let agent_dir = temp("stale");
        let spec = WorkflowSpec::from_json(&object! { name: "stale", steps: [{ id: "a", prompt: "x" }] }).unwrap();
        let run = prepare_run(&spec, &BTreeMap::new(), None, &agent_dir).unwrap();
        save_run(&agent_dir, &run).unwrap();
        let held = lock_run(&agent_dir, &run.run_id).unwrap();
        assert!(lock_run(&agent_dir, &run.run_id).is_err(), "a live run is locked");
        drop(held);
        // A child another test is starting right now may still share the lock until it execs.
        let _held = (0..100)
            .find_map(|_| lock_run(&agent_dir, &run.run_id).ok().or_else(|| {
                std::thread::sleep(std::time::Duration::from_millis(20));
                None
            }))
            .expect("a dead run is unlocked");
        let resumed = prepare_run(&spec, &BTreeMap::new(), Some(&run.run_id), &agent_dir).unwrap();
        assert_eq!(resumed.steps[0].status, "pending");
        let _ = fs::remove_dir_all(&agent_dir);
    }

    #[test]
    fn validates_dag_and_rejects_cycles_and_unknown_deps() {
        let valid = object! {
            name: "review-pr",
            description: "Parallel review + synthesis",
            inputs: { target: { description: "Branch", required: true } },
            steps: [
                { id: "sec", prompt: "Audit {{inputs.target}}" },
                { id: "perf", prompt: "Profile {{inputs.target}}" },
                { id: "synth", dependsOn: ["sec", "perf"], prompt: "Combine {{steps.sec}} + {{steps.perf}}" }
            ]
        };
        let spec = WorkflowSpec::from_json(&valid).expect("valid DAG");
        assert_eq!(spec.steps.len(), 3);

        let cyclic = object! {
            name: "bad-cycle",
            steps: [
                { id: "a", dependsOn: ["b"], prompt: "x" },
                { id: "b", dependsOn: ["a"], prompt: "y" }
            ]
        };
        assert!(WorkflowSpec::from_json(&cyclic).is_err());

        let unknown = object! {
            name: "bad-dep",
            steps: [{ id: "a", dependsOn: ["ghost"], prompt: "x" }]
        };
        assert!(WorkflowSpec::from_json(&unknown).is_err());

        // Referencing a step that is NOT in dependsOn must be rejected.
        let non_upstream = object! {
            name: "bad-ref",
            steps: [
                { id: "a", prompt: "x" },
                { id: "b", prompt: "Uses {{steps.a}} without dependsOn" }
            ]
        };
        assert!(WorkflowSpec::from_json(&non_upstream).is_err());
    }

    #[test]
    fn resume_migrates_changed_spec_and_rejects_input_override_and_long_names_fit_run_id() {
        let tmp = std::env::temp_dir().join(format!("typo-wf-resume-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let agent_dir = tmp.join("agent");

        // 55-char workflow name still produces a valid <=64-char run_id.
        let long_name = "a".repeat(55);
        let spec_v1 = WorkflowSpec::from_json(&object! {
            name: long_name.as_str(),
            inputs: { target: { description: "t", required: true } },
            steps: [
                { id: "keep", prompt: "first {{inputs.target}}" },
                { id: "removed_step", dependsOn: ["keep"], prompt: "old" }
            ]
        })
        .unwrap();
        let mut inputs = BTreeMap::new();
        inputs.insert("target".to_owned(), "v1".to_owned());
        let mut run = prepare_run(&spec_v1, &inputs, None, &agent_dir).unwrap();
        assert!(is_valid_id(&run.run_id));
        run.status = "failed".to_owned();
        run.steps[0].status = "completed".to_owned();
        run.steps[0].output = "KEPT_OUT".to_owned();
        run.steps[1].status = "failed".to_owned();
        save_run(&agent_dir, &run).unwrap();

        // Spec v2 removed `removed_step` and added `added_step`.
        let spec_v2 = WorkflowSpec::from_json(&object! {
            name: long_name.as_str(),
            inputs: { target: { description: "t", required: true } },
            steps: [
                { id: "keep", prompt: "first {{inputs.target}}" },
                { id: "added_step", dependsOn: ["keep"], prompt: "new {{steps.keep}}" }
            ]
        })
        .unwrap();

        // Changing inputs on resume must be rejected.
        let mut bad_inputs = BTreeMap::new();
        bad_inputs.insert("target".to_owned(), "v2".to_owned());
        assert!(prepare_run(&spec_v2, &bad_inputs, Some(&run.run_id), &agent_dir).is_err());

        // Resuming with matching inputs keeps `keep` completed and adds `added_step` pending.
        let resumed = prepare_run(&spec_v2, &BTreeMap::new(), Some(&run.run_id), &agent_dir).unwrap();
        assert_eq!(resumed.steps.len(), 2);
        assert_eq!(resumed.steps[0].id, "keep");
        assert_eq!(resumed.steps[0].status, "completed");
        assert_eq!(resumed.steps[0].output, "KEPT_OUT");
        assert_eq!(resumed.steps[1].id, "added_step");
        assert_eq!(resumed.steps[1].status, "pending");

        // Shell word splitting preserves quoted values with spaces.
        assert_eq!(
            split_shell_words("run demo target=\"fix the bug\" extra='two words'"),
            vec!["run", "demo", "target=fix the bug", "extra=two words"]
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn interpolates_inputs_and_upstream_step_outputs() {
        let mut inputs = BTreeMap::new();
        inputs.insert("target".to_owned(), "HEAD~1..HEAD".to_owned());
        let mut outputs = BTreeMap::new();
        outputs.insert(
            "sec".to_owned(),
            ("completed".to_owned(), "No vulnerabilities".to_owned()),
        );
        let rendered = interpolate_template(
            "Review {{inputs.target}} | sec({{steps.sec.status}}): {{steps.sec}}",
            &inputs,
            &outputs,
        );
        assert_eq!(
            rendered,
            "Review HEAD~1..HEAD | sec(completed): No vulnerabilities"
        );
    }

    #[test]
    fn save_load_list_and_delete_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("typo-wf-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let agent_dir = tmp.join("agent");
        let cwd = tmp.join("proj");
        fs::create_dir_all(&cwd).unwrap();

        let spec = WorkflowSpec::from_json(&object! {
            name: "demo_flow",
            description: "Demo",
            steps: [{ id: "one", prompt: "Say hi" }]
        })
        .unwrap();

        let path = save_workflow(&spec, "global", &agent_dir, &cwd).unwrap();
        assert!(path.is_file());
        let listed = list_workflows(&agent_dir, &cwd, true);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].spec.name, "demo_flow");

        let loaded = load_workflow("demo_flow", &agent_dir, &cwd, true).unwrap();
        assert_eq!(loaded.spec.steps[0].prompt, "Say hi");

        delete_workflow("demo_flow", "global", &agent_dir, &cwd).unwrap();
        assert!(list_workflows(&agent_dir, &cwd, true).is_empty());

        let _ = fs::remove_dir_all(&tmp);
    }
}
