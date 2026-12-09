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

pub const TOOL_NAMES: [&str; 4] = [
    "workflow_save",
    "workflow_list",
    "workflow_run",
    "workflow_status",
];

pub fn is_workflow_tool(name: &str) -> bool {
    TOOL_NAMES.contains(&name)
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
                        default: v["default"].as_str().map(str::to_owned),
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
                    default: item["default"].as_str().map(str::to_owned),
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
            if dep_val.is_array() {
                for dep in dep_val.members() {
                    let Some(d) = dep.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
                        return Err(format!("Step \"{id}\" has an invalid dependsOn entry").into());
                    };
                    depends_on.push(d.to_owned());
                }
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
            let preview: String = s.prompt.lines().next().unwrap_or("").chars().take(72).collect();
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
                let first: String = s.output.lines().next().unwrap_or("").chars().take(120).collect();
                out.push_str(&format!(" — {first}"));
            }
        }
        out
    }
}

/// Interpolate `{{inputs.k}}`, `{{steps.<id>}}`, `{{steps.<id>.status}}`, and `{{k}}`.
pub fn interpolate_template(
    template: &str,
    inputs: &BTreeMap<String, String>,
    step_outputs: &BTreeMap<String, (String, String)>,
) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            out.push_str("{{");
            rest = after;
            break;
        };
        let key = after[..end].trim();
        let replacement = if let Some(inp) = key.strip_prefix("inputs.") {
            inputs.get(inp).cloned()
        } else if let Some(step_expr) = key.strip_prefix("steps.") {
            if let Some(step_id) = step_expr.strip_suffix(".status") {
                step_outputs.get(step_id).map(|(st, _)| st.clone())
            } else if let Some(step_id) = step_expr.strip_suffix(".output") {
                step_outputs.get(step_id).map(|(_, out)| out.clone())
            } else {
                step_outputs.get(step_expr).map(|(_, out)| out.clone())
            }
        } else {
            inputs.get(key).cloned()
        };
        if let Some(val) = replacement {
            out.push_str(&val);
        } else {
            out.push_str("{{");
            out.push_str(key);
            out.push_str("}}");
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    out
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

fn write_atomic_0600(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        create_private_dir(parent)?;
    }
    let seq = RUN_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("tmp.{}.{seq}", std::process::id()));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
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
    let dir = match scope {
        "project" => project_workflows_dir(cwd),
        "global" | "" => global_workflows_dir(agent_dir),
        other => return Err(format!("Invalid workflow scope \"{other}\" (expected global or project)").into()),
    };
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{}.json", spec.name));
    let raw = json::stringify_pretty(spec.to_json(), 2);
    write_atomic_0600(&path, raw.as_bytes())?;
    Ok(path)
}

pub fn list_workflows(agent_dir: &Path, cwd: &Path, project_trusted: bool) -> Vec<SavedWorkflow> {
    let mut by_name: BTreeMap<String, SavedWorkflow> = BTreeMap::new();
    let mut dirs: Vec<(&'static str, PathBuf)> = vec![("global", global_workflows_dir(agent_dir))];
    if project_trusted {
        dirs.push(("project", project_workflows_dir(cwd)));
    }
    for (scope, dir) in dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            let Ok(val) = json::parse(&text) else {
                continue;
            };
            let Ok(spec) = WorkflowSpec::from_json(&val) else {
                continue;
            };
            by_name.insert(
                spec.name.clone(),
                SavedWorkflow { scope, path, spec },
            );
        }
    }
    by_name.into_values().collect()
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
    list_workflows(agent_dir, cwd, project_trusted)
        .into_iter()
        .find(|w| w.spec.name == name)
        .ok_or_else(|| format!("Workflow \"{name}\" not found").into())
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
    let dir = if scope == "project" {
        project_workflows_dir(cwd)
    } else {
        global_workflows_dir(agent_dir)
    };
    let path = dir.join(format!("{name}.json"));
    if !path.is_file() {
        return Err(format!("Workflow \"{name}\" not found at {}", path.display()).into());
    }
    fs::remove_file(&path)?;
    Ok(path)
}

pub fn save_run(agent_dir: &Path, run: &WorkflowRun) -> Result<PathBuf, Error> {
    let path = runs_dir(agent_dir).join(format!("{}.json", run.run_id));
    let raw = json::stringify_pretty(run.to_json(), 2);
    write_atomic_0600(&path, raw.as_bytes())?;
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
    WorkflowRun::from_json(&val)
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
            && let Ok(run) = WorkflowRun::from_json(&val)
        {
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

/// Execute a workflow DAG wave-by-wave using `SubagentManager`.
/// Each wave of ready steps runs concurrently in OS threads via `std::thread::scope`.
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
    spec.validate()?;
    let now = crate::session::millis();
    let mut run = if let Some(rid) = resume_run_id {
        let mut prev = load_run(agent_dir, rid)?;
        if prev.workflow_name != spec.name {
            return Err(format!(
                "Run \"{rid}\" belongs to workflow \"{}\", not \"{}\"",
                prev.workflow_name, spec.name
            )
            .into());
        }
        for (k, v) in provided_inputs {
            prev.inputs.insert(k.clone(), v.clone());
        }
        prev.inputs = resolve_inputs(spec, &prev.inputs)?;
        // Reset failed/aborted/running steps back to pending while keeping completed steps!
        for step in &mut prev.steps {
            if step.status != "completed" {
                step.status = "pending".to_owned();
                step.error = None;
            }
        }
        prev.status = "running".to_owned();
        prev.updated_at = now;
        prev
    } else {
        let inputs = resolve_inputs(spec, provided_inputs)?;
        let seq = RUN_SEQ.fetch_add(1, Ordering::Relaxed);
        let run_id = format!("wf-{}-{now}-{seq}", spec.name);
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
        WorkflowRun {
            run_id,
            workflow_name: spec.name.clone(),
            status: "running".to_owned(),
            inputs,
            steps,
            created_at: now,
            updated_at: now,
        }
    };
    let _ = save_run(agent_dir, &run);

    let step_map: BTreeMap<&str, &WorkflowStep> =
        spec.steps.iter().map(|s| (s.id.as_str(), s)).collect();

    loop {
        if cancel.aborted() {
            run.status = "aborted".to_owned();
            run.updated_at = crate::session::millis();
            let _ = save_run(agent_dir, &run);
            return Ok(run);
        }

        let status_by_id: BTreeMap<String, String> = run
            .steps
            .iter()
            .map(|s| (s.id.clone(), s.status.clone()))
            .collect();

        // Find all pending steps whose dependencies are satisfied.
        let mut ready: Vec<usize> = Vec::new();
        let mut any_failed_blocking = false;
        for (idx, sr) in run.steps.iter().enumerate() {
            if sr.status != "pending" {
                continue;
            }
            let def = step_map[sr.id.as_str()];
            let mut all_ready = true;
            for dep in &def.depends_on {
                let dep_st = status_by_id.get(dep).map(String::as_str).unwrap_or("pending");
                let dep_def = step_map[dep.as_str()];
                match dep_st {
                    "completed" => {}
                    "failed" | "skipped" if dep_def.on_error == "continue" => {}
                    "failed" | "skipped" => {
                        any_failed_blocking = true;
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
            if any_failed_blocking {
                for sr in &mut run.steps {
                    if sr.status == "pending" {
                        sr.status = "skipped".to_owned();
                    }
                }
            }
            break;
        }

        let outputs_snapshot: BTreeMap<String, (String, String)> = run
            .steps
            .iter()
            .map(|s| (s.id.clone(), (s.status.clone(), s.output.clone())))
            .collect();

        // Mark wave steps running and persist before spawning.
        let wave_start = crate::session::millis();
        for &idx in &ready {
            run.steps[idx].status = "running".to_owned();
            run.steps[idx].started_at = Some(wave_start);
        }
        run.updated_at = wave_start;
        let _ = save_run(agent_dir, &run);

        // Build per-step subagent args.
        let mut wave_jobs: Vec<(usize, Value)> = Vec::with_capacity(ready.len());
        for &idx in &ready {
            let def = step_map[run.steps[idx].id.as_str()];
            let mut prompt = interpolate_template(&def.prompt, &run.inputs, &outputs_snapshot);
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
            wave_jobs.push((idx, args));
        }

        // Execute the ready wave concurrently in OS threads (tokio-free).
        let wave_results: Vec<(usize, Result<Value, String>)> = std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(wave_jobs.len());
            for (idx, args) in wave_jobs {
                let sub = subagents.clone();
                let c = cancel.clone();
                handles.push(scope.spawn(move || {
                    let res = sub
                        .execute_subagent(&args, parent_tools, inherited, &c, |_| {})
                        .map_err(|e| e.to_string());
                    (idx, res)
                }));
            }
            handles
                .into_iter()
                .map(|h| {
                    h.join()
                        .unwrap_or_else(|_| (0, Err("Workflow worker thread panicked".to_owned())))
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
                    let text = extract_tool_text(&val);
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
        let _ = save_run(agent_dir, &run);
    }

    let any_failed = run.steps.iter().any(|s| s.status == "failed");
    run.status = if cancel.aborted() {
        "aborted".to_owned()
    } else if any_failed {
        "failed".to_owned()
    } else {
        "completed".to_owned()
    };
    run.updated_at = crate::session::millis();
    let _ = save_run(agent_dir, &run);
    Ok(run)
}

fn extract_tool_text(val: &Value) -> String {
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
    vec![
        object! {
            "type": "function",
            function: {
                name: "workflow_save",
                description: "Create or update a savable, reusable multi-agent DAG workflow (saved to ~/.typo/agent/workflows/<name>.json or .pi/workflows/<name>.json). Steps with satisfied dependsOn run in parallel via subagents, and prompts support {{inputs.<k>}} and {{steps.<id>}} interpolation.",
                parameters: {
                    "type": "object",
                    properties: {
                        scope: { "type": "string", "enum": ["global", "project"], description: "Where to save: 'global' (~/.typo/agent/workflows) or 'project' (.pi/workflows). Default: global." },
                        name: { "type": "string", description: "Workflow name (ASCII letters, digits, '-' or '_')." },
                        description: { "type": "string", description: "What this workflow does." },
                        inputs: { "type": "object", description: "Optional input schema map: { inputName: { description, default?, required? } }." },
                        steps: {
                            "type": "array",
                            description: "DAG steps. Steps with no dependsOn (or all dependencies done) run in parallel.",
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
                        }
                    },
                    required: ["name", "steps"]
                }
            }
        },
        object! {
            "type": "function",
            function: {
                name: "workflow_list",
                description: "List all saved reusable workflows (global and trusted project) along with their inputs and step graphs.",
                parameters: {
                    "type": "object",
                    properties: {}
                }
            }
        },
        object! {
            "type": "function",
            function: {
                name: "workflow_run",
                description: "Run a saved reusable workflow by name (or resume a failed run via resumeRunId). Executes independent steps concurrently via subagents and persists full run state under ~/.typo/agent/workflow-runs/.",
                parameters: {
                    "type": "object",
                    properties: {
                        name: { "type": "string", description: "Saved workflow name." },
                        inputs: { "type": "object", description: "Key-value string inputs for {{inputs.<k>}}." },
                        resumeRunId: { "type": "string", description: "Optional previous runId to resume from failed/pending steps." }
                    },
                    required: ["name"]
                }
            }
        },
        object! {
            "type": "function",
            function: {
                name: "workflow_status",
                description: "Inspect a workflow run's status and full step outputs by runId, or list recent workflow runs when runId is omitted.",
                parameters: {
                    "type": "object",
                    properties: {
                        runId: { "type": "string", description: "Specific workflow runId to inspect (omit to list recent runs)." },
                        limit: { "type": "integer", description: "Max recent runs to list (default: 10)." }
                    }
                }
            }
        },
    ]
}

/// CLI handler for `typo workflow <list|show|runs|status|delete|help>`.
pub fn run_cli(args: Vec<String>) -> Result<ExitCode, Error> {
    let agent_dir = resources::agent_dir()?;
    let cwd = std::env::current_dir()?;
    let cmd = args.first().map(String::as_str).unwrap_or("list");
    match cmd {
        "list" | "ls" => {
            let items = list_workflows(&agent_dir, &cwd, true);
            if items.is_empty() {
                println!(
                    "No saved workflows yet. Create one with `workflow_save` or save a JSON file under {}.",
                    global_workflows_dir(&agent_dir).display()
                );
            } else {
                for wf in items {
                    let step_ids: Vec<&str> = wf.spec.steps.iter().map(|s| s.id.as_str()).collect();
                    println!(
                        "{} [{}] — {} ({} steps: {})",
                        wf.spec.name,
                        wf.scope,
                        if wf.spec.description.is_empty() {
                            "(no description)"
                        } else {
                            wf.spec.description.as_str()
                        },
                        wf.spec.steps.len(),
                        step_ids.join(" → ")
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        "show" => {
            let name = args
                .get(1)
                .ok_or("Usage: typo workflow show <name>")?;
            let wf = load_workflow(name, &agent_dir, &cwd, true)?;
            println!("{}", wf.spec.format_summary());
            println!("  File: {}", wf.path.display());
            Ok(ExitCode::SUCCESS)
        }
        "runs" => {
            let runs = list_runs(&agent_dir, 20);
            if runs.is_empty() {
                println!("No workflow runs recorded yet.");
            } else {
                for r in runs {
                    println!("{}", r.format_report());
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        "status" => {
            let run_id = args
                .get(1)
                .ok_or("Usage: typo workflow status <run-id>")?;
            let run = load_run(&agent_dir, run_id)?;
            println!("{}", run.format_report());
            for s in &run.steps {
                if !s.output.is_empty() {
                    println!("\n--- {} ---\n{}", s.id, s.output);
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        "delete" | "rm" => {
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
        "-h" | "--help" | "help" => {
            println!(
                "Usage: typo workflow <subcommand>\n\n\
                 Subcommands:\n\
                   list                  List saved global & project workflows\n\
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
    use super::*;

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
