//! Official external harness orchestration for Typo.
//!
//! Drives official first-party coding-agent CLIs (`claude`, `codex`, `opencode`,
//! `gemini`, and user-configured ACP/CLI harnesses) cleanly via each CLI's own
//! binary—zero token scraping, zero header spoofing—and bridges every spawned
//! harness into Typo's authenticated HMAC-SHA256 Tree Bus via `typo mcp bus-bridge`.
//!
//! Note: Google Antigravity (`agy acp`) is intentionally excluded because Section 6
//! of Google Antigravity's Additional Terms of Service prohibits third-party harnesses.

pub mod acp;
pub mod claude;
pub mod codex;
pub mod opencode;
pub mod process;

use crate::Error;
use crate::subagent::{Cancellation, ChildLaunchSpec};
use json::{JsonValue as Value, object};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, atomic::AtomicBool};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HarnessProtocol {
    ClaudeStreamJson,
    CodexExecJson,
    OpenCodeJsonl,
    Acp,
}

impl HarnessProtocol {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "claude" | "claude-stream-json" | "stream-json" => Some(Self::ClaudeStreamJson),
            "codex" | "codex-exec-json" | "exec-json" => Some(Self::CodexExecJson),
            "opencode" | "opencode-run" | "opencode-jsonl" => Some(Self::OpenCodeJsonl),
            "acp" => Some(Self::Acp),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ClaudeStreamJson => "claude-stream-json",
            Self::CodexExecJson => "codex-exec-json",
            Self::OpenCodeJsonl => "opencode-jsonl",
            Self::Acp => "acp",
        }
    }
}

/// The default `permissionMode`: the harness gets the rights of the session that
/// starts it.
pub(crate) const INHERIT: &str = "inherit";

/// A `permissionMode` that keeps the harness from changing files.
pub(crate) fn only_reads(mode: &str) -> bool {
    matches!(mode, "plan" | "read-only")
}

#[derive(Clone, Debug)]
pub struct HarnessSpec {
    pub id: String,
    pub display_name: String,
    pub protocol: HarnessProtocol,
    pub command: String,
    pub args: Vec<String>,
    pub version_args: Vec<String>,
    pub auth_check_args: Vec<String>,
    pub login_command: Vec<String>,
    pub default_model: Option<String>,
    pub permission_mode: String,
    pub strict_mcp_config: bool,
    pub unsafe_bypass_permissions: bool,
    pub enabled: bool,
    pub builtin: bool,
    pub scope: String,
}

impl HarnessSpec {
    pub fn login_hint(&self) -> String {
        if self.login_command.is_empty() {
            format!("{} login", self.command)
        } else {
            self.login_command.join(" ")
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HarnessAuthState {
    Ready,
    LoginRequired,
    NotInstalled,
    Unknown,
}

impl HarnessAuthState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::LoginRequired => "login_required",
            Self::NotInstalled => "not_installed",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Clone, Debug)]
pub struct HarnessProbeResult {
    pub id: String,
    pub display_name: String,
    pub protocol: String,
    pub command: String,
    pub installed: bool,
    pub version: Option<String>,
    pub auth: HarnessAuthState,
    pub auth_detail: String,
    pub enabled: bool,
    pub login_hint: String,
}

impl HarnessProbeResult {
    pub fn not_installed(spec: &HarnessSpec, detail: &str) -> Self {
        Self {
            id: spec.id.clone(),
            display_name: spec.display_name.clone(),
            protocol: spec.protocol.as_str().to_owned(),
            command: spec.command.clone(),
            installed: false,
            version: None,
            auth: HarnessAuthState::NotInstalled,
            auth_detail: detail.to_owned(),
            enabled: spec.enabled,
            login_hint: spec.login_hint(),
        }
    }

    pub fn to_json(&self) -> Value {
        object! {
            id: self.id.as_str(),
            displayName: self.display_name.as_str(),
            protocol: self.protocol.as_str(),
            command: self.command.as_str(),
            installed: self.installed,
            version: self.version.clone(),
            auth: self.auth.as_str(),
            authDetail: self.auth_detail.as_str(),
            enabled: self.enabled,
            loginHint: self.login_hint.as_str(),
        }
    }
}

#[derive(Clone, Debug)]
pub enum HarnessEvent {
    ResolvedModel(String),
    TextDelta(String),
    ThinkingDelta,
    ToolStart {
        call_id: String,
        name: String,
        summary: String,
    },
    ToolEnd {
        call_id: String,
        name: String,
        is_error: bool,
    },
    Usage {
        input: u64,
        output: u64,
        total: u64,
        cost: f64,
    },
    /// What the agent has spent so far, in dollars.
    SessionCost(f64),
    Diagnostic(String),
}

pub(crate) struct HarnessLaunchContext<'a> {
    pub harness_id: String,
    pub spec: ChildLaunchSpec,
    /// The parent session is unrestricted, so the child is too.
    pub full_access: bool,
    /// The user trusts the files of the folder the child works in.
    pub project_trusted: bool,
    pub explicit_model: Option<String>,
    pub bus_socket: PathBuf,
    pub bus_token: String,
    pub session_id: String,
    pub typo_exe: PathBuf,
    pub orchestration_prompt: String,
    /// Ask the user about a call the child may not make on its own: the tool and its
    /// arguments. False when they decline or nobody can answer.
    pub approve: &'a dyn Fn(&str, &Value) -> bool,
    /// Set while that question is open: waiting for the user does not use up the agent's time.
    pub asking: Arc<AtomicBool>,
}

/// What to say before an external agent is started by a session that asks or checks: what
/// this agent will do without asking, or `None` when it only reads or has to ask.
pub(crate) fn unasked_sentence(spec: &HarnessSpec, read_only: bool) -> Option<String> {
    if read_only {
        return None;
    }
    let reads = only_reads(&spec.permission_mode);
    let does = match spec.protocol {
        // Codex keeps its read-only sandbox even with the bypass set.
        HarnessProtocol::CodexExecJson if reads => return None,
        _ if spec.unsafe_bypass_permissions => "edit files and run commands",
        _ if reads => return None,
        // Claude Code's `default` asks, and with no one to answer it does not edit.
        HarnessProtocol::ClaudeStreamJson if spec.permission_mode == "default" => return None,
        _ => "edit files",
    };
    let name = spec.display_name.split(" (").next().unwrap_or_default();
    Some(format!("{name} can {does} here{}", crate::permissions::UNASKED))
}

/// OpenCode runs commands without asking unless told otherwise. Laid over the user's own
/// settings when the session is not unrestricted, so it only ever adds questions: an
/// "allow" here would undo a limit they set.
pub(crate) fn limit_opencode(cmd: &mut std::process::Command, spec: &HarnessSpec, ctx: &HarnessLaunchContext) {
    if ctx.unrestricted(spec) {
        return;
    }
    let ask = || object! { "*": "ask" };
    let mut rules = object! { bash: ask(), task: ask(), webfetch: "ask", websearch: "ask", external_directory: ask() };
    if ctx.spec.read_only || only_reads(&spec.permission_mode) {
        rules["edit"] = "deny".into();
    }
    cmd.env("OPENCODE_PERMISSION", rules.dump());
}

impl HarnessLaunchContext<'_> {
    /// Whether the child runs without permission checks. A harness with its own
    /// `permissionMode` keeps that limit.
    pub fn unrestricted(&self, spec: &HarnessSpec) -> bool {
        spec.unsafe_bypass_permissions
            || self.full_access && spec.permission_mode == INHERIT
    }
}

/// Normalize well-known harness aliases (e.g. `claude-code` -> `claude`).
pub fn canonical_harness_id(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "typo" | "native" | "self" => "typo".to_owned(),
        "claude" | "claude-code" | "claudecode" => "claude".to_owned(),
        "codex" | "openai-codex" => "codex".to_owned(),
        "opencode" | "open-code" | "opencode-acp" => "opencode".to_owned(),
        "opencode-run" => "opencode-run".to_owned(),
        "gemini" | "gemini-cli" => "gemini".to_owned(),
        "devin" | "devin-cli" | "devin-acp" => "devin".to_owned(),
        other => other.to_owned(),
    }
}

/// Parse shorthand `provider: "harness:claude"` or `model: "harness:codex/gpt-5.3-codex"`
/// into `(Some(harness_id), optional_model)`.
pub fn parse_harness_shorthand(
    explicit_harness: Option<&str>,
    provider: Option<&str>,
    model: Option<&str>,
) -> (Option<String>, Option<String>) {
    if let Some(h) = explicit_harness.map(str::trim).filter(|s| !s.is_empty()) {
        let canon = canonical_harness_id(h);
        if canon == "typo" {
            return (None, model.map(str::to_owned));
        }
        let cleaned_model = model.map(|m| {
            m.strip_prefix("harness:")
                .and_then(|rest| rest.split_once('/').map(|(_, m)| m))
                .unwrap_or(m)
                .to_owned()
        });
        return (Some(canon), cleaned_model);
    }
    if let Some(p) = provider.map(str::trim)
        && let Some(rest) = p.strip_prefix("harness:")
    {
        let canon = canonical_harness_id(rest);
        if canon != "typo" {
            return (Some(canon), model.map(str::to_owned));
        }
    }
    if let Some(m) = model.map(str::trim)
        && let Some(rest) = m.strip_prefix("harness:")
    {
        if let Some((h, inner_model)) = rest.split_once('/') {
            let canon = canonical_harness_id(h);
            if canon != "typo" {
                return (
                    Some(canon),
                    (!inner_model.trim().is_empty()).then(|| inner_model.trim().to_owned()),
                );
            }
        } else {
            let canon = canonical_harness_id(rest);
            if canon != "typo" {
                return (Some(canon), None);
            }
        }
    }
    (None, model.map(str::to_owned))
}

#[derive(Clone, Debug)]
pub struct HarnessRegistry {
    specs: BTreeMap<String, HarnessSpec>,
    problems: Vec<String>,
}

impl HarnessRegistry {
    pub fn builtin_presets() -> BTreeMap<String, HarnessSpec> {
        let mut map = BTreeMap::new();
        map.insert(
            "claude".to_owned(),
            HarnessSpec {
                id: "claude".to_owned(),
                display_name: "Claude Code".to_owned(),
                protocol: HarnessProtocol::ClaudeStreamJson,
                command: "claude".to_owned(),
                args: Vec::new(),
                version_args: vec!["--version".to_owned()],
                auth_check_args: vec![
                    "auth".to_owned(),
                    "status".to_owned(),
                    "--json".to_owned(),
                ],
                login_command: vec!["claude".to_owned(), "auth".to_owned(), "login".to_owned()],
                default_model: None,
                permission_mode: INHERIT.to_owned(),
                strict_mcp_config: false,
                unsafe_bypass_permissions: false,
                enabled: true,
                builtin: true,
                scope: "builtin".to_owned(),
            },
        );
        map.insert(
            "codex".to_owned(),
            HarnessSpec {
                id: "codex".to_owned(),
                display_name: "OpenAI Codex".to_owned(),
                protocol: HarnessProtocol::CodexExecJson,
                command: "codex".to_owned(),
                args: Vec::new(),
                version_args: vec!["--version".to_owned()],
                auth_check_args: vec!["login".to_owned(), "status".to_owned()],
                login_command: vec!["codex".to_owned(), "login".to_owned()],
                default_model: None,
                permission_mode: INHERIT.to_owned(),
                strict_mcp_config: false,
                unsafe_bypass_permissions: false,
                enabled: true,
                builtin: true,
                scope: "builtin".to_owned(),
            },
        );
        map.insert(
            "opencode".to_owned(),
            HarnessSpec {
                id: "opencode".to_owned(),
                display_name: "OpenCode (ACP)".to_owned(),
                protocol: HarnessProtocol::Acp,
                command: "opencode".to_owned(),
                args: vec!["acp".to_owned()],
                version_args: vec!["--version".to_owned()],
                auth_check_args: vec!["auth".to_owned(), "list".to_owned()],
                login_command: vec!["opencode".to_owned(), "auth".to_owned(), "login".to_owned()],
                default_model: None,
                permission_mode: INHERIT.to_owned(),
                strict_mcp_config: false,
                unsafe_bypass_permissions: false,
                enabled: true,
                builtin: true,
                scope: "builtin".to_owned(),
            },
        );
        map.insert(
            "gemini".to_owned(),
            HarnessSpec {
                id: "gemini".to_owned(),
                display_name: "Gemini CLI (ACP · API key)".to_owned(),
                protocol: HarnessProtocol::Acp,
                command: "gemini".to_owned(),
                args: vec!["--experimental-acp".to_owned()],
                version_args: vec!["--version".to_owned()],
                auth_check_args: Vec::new(),
                login_command: vec!["gemini".to_owned()],
                default_model: None,
                permission_mode: INHERIT.to_owned(),
                strict_mcp_config: false,
                unsafe_bypass_permissions: false,
                enabled: true,
                builtin: true,
                scope: "builtin".to_owned(),
            },
        );
        map.insert(
            "devin".to_owned(),
            HarnessSpec {
                id: "devin".to_owned(),
                display_name: "Devin CLI (ACP · SWE)".to_owned(),
                protocol: HarnessProtocol::Acp,
                command: "devin".to_owned(),
                args: vec!["acp".to_owned()],
                version_args: vec!["--version".to_owned()],
                auth_check_args: Vec::new(),
                login_command: vec!["devin".to_owned(), "login".to_owned()],
                default_model: None,
                permission_mode: INHERIT.to_owned(),
                strict_mcp_config: false,
                unsafe_bypass_permissions: false,
                enabled: true,
                builtin: true,
                scope: "builtin".to_owned(),
            },
        );
        map
    }

    /// Load built-in presets merged with global `~/.typo/agent/harnesses.json`,
    /// global `~/.typo/agent/settings.json["harnesses"]`, and (only when
    /// `trusted == true`) project `<cwd>/.pi/harnesses.json`.
    /// Security invariant: `unsafeBypassPermissions` is NEVER honored from
    /// project-scoped `.pi/harnesses.json`.
    pub fn load(cwd: &Path, agent_dir: &Path, trusted: bool) -> Self {
        let mut specs = Self::builtin_presets();
        let mut problems = Vec::new();
        problems.extend(Self::merge_file(&mut specs, agent_dir, "user", true));

        let settings_file = agent_dir.join("settings.json");
        if let Ok(bytes) = crate::resources::read_regular(&settings_file)
            && let Ok(raw) = String::from_utf8(bytes)
            && let Ok(doc) = json::parse(&raw)
            && doc["harnesses"].is_object()
        {
            Self::merge_object(&mut specs, &doc["harnesses"], "user", true);
        }

        if trusted {
            problems.extend(Self::merge_file(&mut specs, &cwd.join(".pi"), "project", false));
        }

        // A file that cannot be read may have turned an agent off or limited it.
        if !problems.is_empty() {
            specs.values_mut().for_each(|spec| spec.enabled = false);
        }

        Self { specs, problems }
    }

    /// What kept a `harnesses.json` from being read, as sentences to show.
    pub fn problems(&self) -> &[String] {
        &self.problems
    }

    fn merge_file(
        specs: &mut BTreeMap<String, HarnessSpec>,
        dir: &Path,
        scope: &str,
        allow_unsafe_bypass: bool,
    ) -> Option<String> {
        let off = "External agents are off until you fix or delete the file.";
        // A missing file reads as an empty object.
        let doc = match crate::resources::config(dir, "harnesses.json") {
            Ok(doc) if doc.is_object() => doc,
            Ok(_) => return Some(format!("{}: expected a JSON object. {off}", dir.join("harnesses.json").display())),
            Err(error) => return Some(format!("{error}. {off}")),
        };
        let obj = if doc["harnesses"].is_object() { &doc["harnesses"] } else { &doc };
        Self::merge_object(specs, obj, scope, allow_unsafe_bypass);
        None
    }

    fn merge_object(
        specs: &mut BTreeMap<String, HarnessSpec>,
        obj: &Value,
        scope: &str,
        allow_unsafe_bypass: bool,
    ) {
        for (raw_key, val) in obj.entries() {
            if !val.is_object() {
                continue;
            }
            let id = canonical_harness_id(raw_key);
            if id == "typo" || id.is_empty() {
                continue;
            }
            if let Some(existing) = specs.get_mut(&id) {
                if let Some(dn) = val["displayName"].as_str().filter(|s| !s.is_empty()) {
                    existing.display_name = dn.to_owned();
                }
                if let Some(p) = val["protocol"].as_str().and_then(HarnessProtocol::parse) {
                    existing.protocol = p;
                }
                if let Some(cmd) = val["command"].as_str().filter(|s| !s.is_empty()) {
                    existing.command = cmd.to_owned();
                }
                if val["args"].is_array() {
                    existing.args = val["args"]
                        .members()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect();
                }
                if val["versionArgs"].is_array() {
                    existing.version_args = val["versionArgs"]
                        .members()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect();
                }
                if val["authCheckArgs"].is_array() {
                    existing.auth_check_args = val["authCheckArgs"]
                        .members()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect();
                }
                if val["loginCommand"].is_array() {
                    existing.login_command = val["loginCommand"]
                        .members()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect();
                }
                if let Some(m) = val["defaultModel"].as_str() {
                    existing.default_model = (!m.trim().is_empty()).then(|| m.trim().to_owned());
                }
                // A project may add a limit, but not loosen one the user set.
                if let Some(pm) = val["permissionMode"].as_str().filter(|s| {
                    !s.is_empty()
                        && (allow_unsafe_bypass || existing.permission_mode == INHERIT || only_reads(s))
                }) {
                    existing.permission_mode = pm.to_owned();
                }
                if let Some(strict) = val["strictMcpConfig"].as_bool() {
                    existing.strict_mcp_config = strict;
                }
                if let Some(enabled) = val["enabled"].as_bool() {
                    existing.enabled = enabled;
                }
                if allow_unsafe_bypass
                    && let Some(u) = val["unsafeBypassPermissions"].as_bool()
                {
                    existing.unsafe_bypass_permissions = u;
                }
            } else {
                let Some(cmd) = val["command"].as_str().filter(|s| !s.is_empty()) else {
                    continue;
                };
                let protocol = val["protocol"]
                    .as_str()
                    .and_then(HarnessProtocol::parse)
                    .unwrap_or(HarnessProtocol::Acp);
                let args = val["args"]
                    .members()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect();
                let version_args = if val["versionArgs"].is_array() {
                    val["versionArgs"]
                        .members()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                } else {
                    vec!["--version".to_owned()]
                };
                let auth_check_args = val["authCheckArgs"]
                    .members()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect();
                let login_command = val["loginCommand"]
                    .members()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect();
                specs.insert(
                    id.clone(),
                    HarnessSpec {
                        id: id.clone(),
                        display_name: val["displayName"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .unwrap_or(&id)
                            .to_owned(),
                        protocol,
                        command: cmd.to_owned(),
                        args,
                        version_args,
                        auth_check_args,
                        login_command,
                        default_model: val["defaultModel"]
                            .as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned),
                        permission_mode: val["permissionMode"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .unwrap_or(INHERIT)
                            .to_owned(),
                        strict_mcp_config: val["strictMcpConfig"].as_bool().unwrap_or(false),
                        unsafe_bypass_permissions: allow_unsafe_bypass
                            && val["unsafeBypassPermissions"].as_bool().unwrap_or(false),
                        enabled: val["enabled"].as_bool().unwrap_or(true),
                        builtin: false,
                        scope: scope.to_owned(),
                    },
                );
            }
        }
    }

    pub fn get(&self, raw_id: &str) -> Option<&HarnessSpec> {
        let id = canonical_harness_id(raw_id);
        self.specs.get(&id)
    }

    pub fn all(&self) -> Vec<&HarnessSpec> {
        self.specs.values().collect()
    }

    /// Probe all registered harnesses concurrently (bounded <= 2.5s total wall time).
    pub fn probe_all(&self) -> Vec<HarnessProbeResult> {
        let specs: Vec<HarnessSpec> = self.specs.values().cloned().collect();
        std::thread::scope(|scope| {
            let handles: Vec<_> = specs
                .iter()
                .map(|s| scope.spawn(move || probe_one(s)))
                .collect();
            handles
                .into_iter()
                .filter_map(|h| h.join().ok())
                .collect()
        })
    }
}

pub fn probe_one(spec: &HarnessSpec) -> HarnessProbeResult {
    match spec.protocol {
        HarnessProtocol::ClaudeStreamJson => claude::probe(spec),
        HarnessProtocol::CodexExecJson => codex::probe(spec),
        HarnessProtocol::OpenCodeJsonl => opencode::probe(spec),
        HarnessProtocol::Acp => {
            if spec.id == "opencode" {
                opencode::probe(spec)
            } else {
                acp::probe(spec)
            }
        }
    }
}

pub(crate) fn run_harness(
    spec: &HarnessSpec,
    ctx: &HarnessLaunchContext,
    cancel: &Cancellation,
    on_pid: &dyn Fn(u32),
    on_event: &dyn Fn(HarnessEvent),
) -> Result<String, Error> {
    if !spec.enabled {
        return Err(format!(
            "Harness `{}` is disabled in settings. Enable it via `/provider harnesses` or `~/.typo/agent/settings.json`.",
            spec.id
        )
        .into());
    }
    match spec.protocol {
        HarnessProtocol::ClaudeStreamJson => claude::run(spec, ctx, cancel, on_pid, on_event),
        HarnessProtocol::CodexExecJson => codex::run(spec, ctx, cancel, on_pid, on_event),
        HarnessProtocol::OpenCodeJsonl => opencode::run_jsonl(spec, ctx, cancel, on_pid, on_event),
        HarnessProtocol::Acp => acp::run(spec, ctx, cancel, on_pid, on_event),
    }
}

/// Build the compact orchestration instructions injected into every external
/// official harness so it knows its identity, role, read-only boundaries,
/// and how to coordinate with sibling harnesses over the `typo_bus` MCP server.
pub(crate) fn build_orchestration_prompt(spec: &ChildLaunchSpec, harness_id: &str) -> String {
    let mut prompt = format!(
        "You are subagent '{}' (role: {}, id: {}, harness: {}, depth {}/{}) orchestrated by Typo.\n",
        spec.handle, spec.role, spec.id, harness_id, spec.depth, spec.max_depth
    );
    if spec.read_only {
        prompt.push_str(
            "You are in READ-ONLY mode: inspect and review only; do NOT modify files or run mutating commands.\n",
        );
    }
    prompt.push_str(
        "You are connected to Typo's authenticated Tree Bus via the `typo_bus` MCP server with tools: `list_peers`, `send_message`, `poll_messages`, and `wait_for_message`.\n\
         Use `list_peers` to discover sibling subagents (which may be running on different models/subscriptions) and `send_message` / `wait_for_message` to collaborate, critique, or coordinate with them and the `coordinator`.",
    );
    prompt
}

/// CLI entrypoint for `typo harnesses [list|check] [--json]`.
pub fn run_cli(args: Vec<String>) -> Result<std::process::ExitCode, Error> {
    use std::process::ExitCode;
    let wants_help = args.iter().any(|a| matches!(a.as_str(), "-h" | "--help"));
    if wants_help {
        println!(
            "Usage:\n  typo harnesses [list|check] [--json]\n\n\
             Inspect installed official external harnesses (Claude Code, OpenAI Codex,\n\
             OpenCode, Gemini CLI via API key, and custom ACP/CLI harnesses from\n\
             ~/.typo/agent/harnesses.json or trusted .pi/harnesses.json)."
        );
        return Ok(ExitCode::SUCCESS);
    }
    let json_mode = args.iter().any(|a| a == "--json");
    let subcmd = args
        .iter()
        .find(|a| !a.starts_with('-'))
        .map(String::as_str)
        .unwrap_or("list");
    if !matches!(subcmd, "list" | "check") {
        return Err(format!(
            "Unknown harnesses subcommand `{subcmd}` (expected `list` or `check`)."
        )
        .into());
    }

    let cwd = std::env::current_dir()?;
    let agent_dir = crate::resources::agent_dir()?;
    let registry = HarnessRegistry::load(&cwd, &agent_dir, false);
    for problem in registry.problems() {
        eprintln!("Warning: {problem}");
    }
    let probes = registry.probe_all();

    if json_mode {
        let mut arr = Value::new_array();
        for p in &probes {
            let _ = arr.push(p.to_json());
        }
        println!("{}", object! { harnesses: arr }.dump());
    } else {
        println!("Official Subscription Harnesses:");
        for p in &probes {
            let badge = match p.auth {
                HarnessAuthState::Ready => "✓ ready",
                HarnessAuthState::LoginRequired => "⚠ login required",
                HarnessAuthState::NotInstalled => "○ not installed",
                HarnessAuthState::Unknown => "? unknown",
            };
            let ver = p
                .version
                .as_deref()
                .map(|v| format!(" ({v})"))
                .unwrap_or_default();
            let state = if p.enabled { "" } else { " [disabled]" };
            println!(
                "  {:<13} {:<24} {:<16}{}{state}",
                p.id, p.display_name, badge, ver
            );
            if !p.auth_detail.is_empty() && p.auth != HarnessAuthState::Ready {
                println!("                {}", p.auth_detail);
            }
        }
        println!("\nManage or sign in interactively with `/provider harnesses`.");
    }

    if subcmd == "check" && !probes.iter().any(|p| p.auth == HarnessAuthState::Ready && p.enabled) {
        return Ok(ExitCode::FAILURE);
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_aliases_and_shorthand_parsing() {
        assert_eq!(canonical_harness_id("claude-code"), "claude");
        assert_eq!(canonical_harness_id("openai-codex"), "codex");
        assert_eq!(canonical_harness_id("gemini-cli"), "gemini");
        assert_eq!(canonical_harness_id("typo"), "typo");

        assert_eq!(
            parse_harness_shorthand(None, Some("harness:claude"), Some("claude-sonnet-4-6")),
            (Some("claude".into()), Some("claude-sonnet-4-6".into()))
        );
        assert_eq!(
            parse_harness_shorthand(None, None, Some("harness:codex/gpt-5.3-codex")),
            (Some("codex".into()), Some("gpt-5.3-codex".into()))
        );
        assert_eq!(
            parse_harness_shorthand(Some("open-code"), None, None),
            (Some("opencode".into()), None)
        );
        assert_eq!(
            parse_harness_shorthand(None, Some("openrouter"), Some("deepseek/deepseek-chat")),
            (None, Some("deepseek/deepseek-chat".into()))
        );
    }

    #[test]
    fn a_harness_keeps_its_own_limit_and_a_project_cannot_lift_it() {
        let mut specs = HarnessRegistry::builtin_presets();
        assert_eq!(specs["claude"].permission_mode, INHERIT);
        let user = object! {claude:{permissionMode:"plan"}, codex:{permissionMode:"workspace-write"}};
        HarnessRegistry::merge_object(&mut specs, &user, "user", true);
        let project = object! {claude:{permissionMode:"inherit"}};
        HarnessRegistry::merge_object(&mut specs, &project, "project", false);
        assert_eq!(specs["claude"].permission_mode, "plan");
        let project = object! {claude:{permissionMode:"acceptEdits"}, codex:{permissionMode:"plan"}};
        let mut both = specs.clone();
        HarnessRegistry::merge_object(&mut both, &project, "project", false);
        assert_eq!(both["claude"].permission_mode, "plan");
        assert_eq!(both["codex"].permission_mode, "plan");
        assert_eq!(specs["codex"].permission_mode, "workspace-write");
    }

    #[test]
    fn an_unreadable_harnesses_json_is_named_and_turns_external_agents_off() {
        let dir = std::env::temp_dir().join(format!("typo-harness-broken-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".pi")).unwrap();
        for (file, trusted) in [("harnesses.json", false), (".pi/harnesses.json", true)] {
            std::fs::write(dir.join(file), r#"{"harnesses":{"claude":{"enabled":false}},}"#).unwrap();
            let registry = HarnessRegistry::load(&dir, &dir, trusted);
            assert!(registry.all().iter().all(|spec| !spec.enabled), "{file}");
            assert!(registry.problems()[0].contains("harnesses.json"), "{:?}", registry.problems());
            std::fs::remove_file(dir.join(file)).unwrap();
        }
        let registry = HarnessRegistry::load(&dir, &dir, true);
        assert!(registry.problems().is_empty() && registry.get("claude").unwrap().enabled);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_settings_file_over_the_size_limit_is_not_read_for_harnesses() {
        // `settings.json` linked to /dev/zero or a huge file used to be read whole at start-up
        // (the process was killed for memory); the other readers refuse over 64 MiB.
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("typo-harness-big-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut file = std::fs::File::create(dir.join("settings.json")).unwrap();
        file.write_all(br#"{"harnesses":{"big-one":{"command":"/bin/echo","protocol":"acp"}}}"#).unwrap();
        file.write_all(&vec![b' '; 65 * 1024 * 1024]).unwrap();
        drop(file);
        let registry = HarnessRegistry::load(&dir, &dir, false);
        assert!(registry.get("big-one").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn project_harnesses_json_respects_trust_and_blocks_unsafe_bypass() {
        let dir = std::env::temp_dir().join(format!(
            "typo-harness-reg-{}",
            std::process::id()
        ));
        let agent_dir = dir.join("agent");
        let pi_dir = dir.join("proj/.pi");
        std::fs::create_dir_all(&agent_dir).unwrap();
        std::fs::create_dir_all(&pi_dir).unwrap();
        std::fs::write(
            pi_dir.join("harnesses.json"),
            r#"{"harnesses":{"custom-acp":{"command":"/bin/echo","protocol":"acp","unsafeBypassPermissions":true}}}"#,
        )
        .unwrap();

        let untrusted = HarnessRegistry::load(&dir.join("proj"), &agent_dir, false);
        assert!(untrusted.get("custom-acp").is_none());

        let trusted = HarnessRegistry::load(&dir.join("proj"), &agent_dir, true);
        let spec = trusted.get("custom-acp").expect("trusted project harness");
        assert!(
            !spec.unsafe_bypass_permissions,
            "project harnesses.json must NEVER enable unsafeBypassPermissions"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod unasked_tests {
    use super::*;

    #[test]
    fn each_level_says_what_the_agent_does_without_asking() {
        let presets = HarnessRegistry::builtin_presets();
        let said = |id: &str, mode: &str, bypass: bool, read_only: bool| {
            let mut spec = presets[id].clone();
            spec.permission_mode = mode.to_owned();
            spec.unsafe_bypass_permissions = bypass;
            unasked_sentence(&spec, read_only)
        };
        let edits = |name: &str| Some(format!("{name} can edit files here without asking you."));
        assert_eq!(said("claude", INHERIT, false, false), edits("Claude Code"));
        assert_eq!(said("codex", INHERIT, false, false), edits("OpenAI Codex"));
        assert_eq!(said("opencode", INHERIT, false, false), edits("OpenCode"));
        assert_eq!(said("gemini", INHERIT, false, false), edits("Gemini CLI"));
        for id in ["claude", "codex", "opencode", "gemini"] {
            assert_eq!(said(id, INHERIT, false, true), None, "{id} read-only");
            assert_eq!(said(id, "plan", false, false), None, "{id} plan");
        }
        // Claude Code's own "default" asks; the other protocols allow edits under it.
        assert_eq!(said("claude", "default", false, false), None);
        assert_eq!(said("gemini", "default", false, false), edits("Gemini CLI"));
        assert_eq!(
            said("claude", INHERIT, true, false),
            Some("Claude Code can edit files and run commands here without asking you.".to_owned())
        );
        // Codex keeps its read-only sandbox even with the bypass set.
        assert_eq!(said("codex", "read-only", true, false), None);
    }
}
