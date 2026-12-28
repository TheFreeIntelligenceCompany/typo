//! 3-Layer Tool Permissions Engine with deterministic rules and fail-closed
//! System-1 classifier auto-approve (`typesafe/jev`, Cloudflare System One,
//! or local `llama-cpp-classify`).
//!
//! Architecture:
//! - **Layer 1 (Deterministic policy, <1ms):** Hard-coded safety floor +
//!   user `~/.typo/agent/permissions.json` + trust-gated `.pi/permissions.json`
//!   (project config may only *tighten* security—never weaken mode or inject
//!   `allow` rules). Precedence: `deny` > `allow` > `ask`.
//! - **Layer 2 (System-1 Classifier auto-approve in `auto` mode):** Evaluates
//!   gray-area mutating/shell tool calls with two structured System-1 questions
//!   (`safe_to_auto_approve` bool + `risk_category` choice). Auto-approves ONLY
//!   when `p(safe) >= threshold` (default 0.85) AND risk is `read_only` or
//!   `local_reversible`.
//! - **Layer 3 (Fail-closed escalation):** Any uncertain, risky, errored, or
//!   unconfigured classifier result escalates to an interactive confirmation
//!   prompt (`Allow once / Allow for this session / Deny`) or denies cleanly in
//!   non-interactive/headless mode.

use crate::{
    Error,
    catalog::ProviderRegistrations,
    decision,
    provider::Cancellation,
};
use json::{JsonValue as Value, object};
use std::{
    collections::HashSet,
    path::Path,
};

pub const DEFAULT_CLASSIFIER_THRESHOLD: f64 = 0.85;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionMode {
    /// Legacy/Pi 1.0 default: all tools permitted unless explicitly matched by a `deny` rule.
    Unrestricted,
    /// Read-only tools allowed; mutating/shell/external tools prompt unless matched by an `allow` rule.
    Ask,
    /// Deterministic rules first; gray-area mutating/shell calls evaluated by System-1 classifier (fail-closed to `ask`).
    Auto,
    /// Hard-denies all mutating, shell, and state-changing tools.
    ReadOnly,
}

impl PermissionMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unrestricted => "unrestricted",
            Self::Ask => "ask",
            Self::Auto => "auto",
            Self::ReadOnly => "read-only",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "unrestricted" | "off" | "bypass" => Some(Self::Unrestricted),
            "ask" | "prompt" | "confirm" => Some(Self::Ask),
            "auto" | "classifier" | "smart" => Some(Self::Auto),
            "read-only" | "readonly" | "read_only" => Some(Self::ReadOnly),
            _ => None,
        }
    }

    fn strictness(self) -> u8 {
        match self {
            Self::Unrestricted => 0,
            Self::Auto => 1,
            Self::Ask => 2,
            Self::ReadOnly => 3,
        }
    }

    pub fn stricter(self, other: Self) -> Self {
        if other.strictness() > self.strictness() {
            other
        } else {
            self
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermissionRule {
    pub tool: String,
    pub path: Option<String>,
    pub command: Option<String>,
    pub reason: Option<String>,
}

impl PermissionRule {
    pub fn from_json(v: &Value) -> Option<Self> {
        if let Some(tool_only) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
            return Some(Self {
                tool: tool_only.to_owned(),
                path: None,
                command: None,
                reason: None,
            });
        }
        if !v.is_object() {
            return None;
        }
        let tool = v["tool"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("*")
            .to_owned();
        let path = v["path"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let command = v["command"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let reason = v["reason"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        Some(Self {
            tool,
            path,
            command,
            reason,
        })
    }

    pub fn matches(&self, tool_name: &str, arguments: &Value) -> bool {
        if !glob_matches(&self.tool, tool_name) {
            return false;
        }
        if let Some(pat) = &self.path {
            let candidate = arguments["path"]
                .as_str()
                .or_else(|| arguments["file_path"].as_str())
                .unwrap_or("");
            if candidate.is_empty() || !glob_matches(pat, candidate) {
                return false;
            }
        }
        if let Some(pat) = &self.command {
            let candidate = arguments["command"]
                .as_str()
                .map(str::trim)
                .unwrap_or("");
            if candidate.is_empty() || !glob_matches(pat, candidate) {
                return false;
            }
        }
        true
    }
}

fn glob_matches(pattern: &str, text: &str) -> bool {
    if pattern == "*" {
        return true;
    }
    match glob::Pattern::new(pattern) {
        Ok(pat) => pat.matches(text),
        Err(_) => text == pattern,
    }
}

#[derive(Clone, Debug)]
pub struct PermissionPolicy {
    pub mode: PermissionMode,
    /// Whether the user chose `mode` in `settings.json` or the global `permissions.json`.
    pub mode_configured: bool,
    pub classifier_model: Option<String>,
    pub classifier_threshold: f64,
    pub deny: Vec<PermissionRule>,
    pub allow: Vec<PermissionRule>,
    pub ask: Vec<PermissionRule>,
    pub session_allowed_tools: HashSet<String>,
}

impl Default for PermissionPolicy {
    fn default() -> Self {
        Self {
            mode: PermissionMode::Unrestricted,
            mode_configured: false,
            classifier_model: None,
            classifier_threshold: DEFAULT_CLASSIFIER_THRESHOLD,
            deny: Vec::new(),
            allow: Vec::new(),
            ask: Vec::new(),
            session_allowed_tools: HashSet::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PolicyVerdict {
    Allow { source: String },
    Deny { reason: String },
    Ask { reason: String },
    NeedsClassifier,
}

pub fn is_read_only_tool(name: &str) -> bool {
    matches!(
        name,
        "read"
            | "grep"
            | "find"
            | "ls"
            | "todo"
            | "share_document"
            | "cron_list"
            | "list_peers"
            | "poll_messages"
            | "wait_for_message"
            | "list_subagents"
            | "tool_search"
            | "load_tools"
            | "classify"
    )
}

/// Collapse repeated `/` and lexical `.`/`..` segments for safety-floor path matching.
fn normalize_lexical_path(raw: &str) -> String {
    let replaced = raw.trim().replace('\\', "/");
    let leading_slash = replaced.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for seg in replaced.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if let Some(last) = parts.last()
                    && *last != ".."
                {
                    parts.pop();
                } else if !leading_slash {
                    parts.push("..");
                }
            }
            other => parts.push(other),
        }
    }
    let joined = parts.join("/");
    if leading_slash {
        format!("/{joined}")
    } else {
        joined
    }
}

/// Detect destructive recursive `rm` invocations targeting `/` or `$HOME`/`~`
/// regardless of flag order, quoting, subshells (`bash -c "rm -rf /"`),
/// repeated slashes (`rm -rf //`), or shell separators (`;`, `&&`, `||`, `|`).
fn is_dangerous_rm(cmd: &str) -> Option<&'static str> {
    let trim_shell = |tok: &str| -> String {
        tok.trim_matches(|c: char| matches!(c, '"' | '\'' | '(' | ')' | '`'))
            .to_owned()
    };
    for segment in cmd.split([';', '\n', '|', '&']) {
        let tokens: Vec<String> = segment
            .split_whitespace()
            .map(trim_shell)
            .filter(|t| !t.is_empty())
            .collect();
        for (idx, tok) in tokens.iter().enumerate() {
            let base = tok.rsplit('/').next().unwrap_or(tok.as_str());
            if base != "rm" {
                continue;
            }
            let mut recursive = false;
            let mut targets = Vec::new();
            let mut after_double_dash = false;
            for arg in &tokens[idx + 1..] {
                let clean = arg.as_str();
                if !after_double_dash && clean == "--" {
                    after_double_dash = true;
                    continue;
                }
                if !after_double_dash && clean.starts_with("--") {
                    if clean == "--recursive" {
                        recursive = true;
                    }
                    continue;
                }
                if !after_double_dash && clean.starts_with('-') && clean.len() > 1 {
                    if clean[1..].contains('r') || clean[1..].contains('R') {
                        recursive = true;
                    }
                    continue;
                }
                targets.push(clean);
            }
            if !recursive {
                continue;
            }
            for target in targets {
                let lower = target.to_ascii_lowercase();
                let lex = normalize_lexical_path(&lower);
                if matches!(lex.as_str(), "/" | "/*") {
                    return Some("recursive delete of root filesystem");
                }
                if matches!(
                    lower.as_str(),
                    "~" | "~/" | "~/*" | "$home" | "${home}" | "$home/" | "$home/*" | "${home}/" | "${home}/*"
                ) {
                    return Some("recursive delete of home directory");
                }
            }
        }
    }
    None
}

/// Detect remote script pipe-to-shell, process substitution (`bash <(curl ...)`),
/// and `eval "$(curl ...)"` execution patterns.
fn is_pipe_to_shell(cmd: &str) -> bool {
    let lower = cmd.to_ascii_lowercase();
    let stages: Vec<&str> = lower.split('|').collect();
    for pair in stages.windows(2) {
        let lhs = pair[0].trim();
        let rhs = pair[1].trim();
        let fetches_remote = lhs
            .split_whitespace()
            .any(|t| matches!(t.rsplit('/').next().unwrap_or(t), "curl" | "wget"));
        if !fetches_remote {
            continue;
        }
        let mut rhs_tokens = rhs.split_whitespace();
        let first = rhs_tokens.next().unwrap_or("");
        let shell_tok = if matches!(first, "sudo" | "env") {
            rhs_tokens.next().unwrap_or("")
        } else {
            first
        };
        let shell_base = shell_tok.rsplit('/').next().unwrap_or(shell_tok);
        if matches!(shell_base, "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish") {
            return true;
        }
    }
    // Process substitution & eval remote execution: `bash <(curl ...)`, `eval "$(wget ...)"`
    let compact: String = lower.split_whitespace().collect::<Vec<_>>().join(" ");
    for pat in [
        "<(curl ",
        "<(wget ",
        "eval \"$(curl ",
        "eval \"$(wget ",
        "eval $(curl ",
        "eval $(wget ",
        "eval `curl ",
        "eval `wget ",
    ] {
        if compact.contains(pat) {
            return true;
        }
    }
    false
}

/// Built-in hard safety floor checked before any classifier or allow rule when
/// permissions are active (`ask`, `auto`, or `read-only`).
pub fn hard_safety_violation(tool_name: &str, arguments: &Value) -> Option<String> {
    if matches!(tool_name, "bash" | "powershell")
        && let Some(cmd) = arguments["command"].as_str()
    {
        if let Some(desc) = is_dangerous_rm(cmd) {
            return Some(format!("Blocked by hard safety floor: {desc}"));
        }
        if is_pipe_to_shell(cmd) {
            return Some("Blocked by hard safety floor: piping remote download directly into a shell".into());
        }
        let normalized = cmd
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase();
        for (needle, desc) in [
            ("mkfs.", "filesystem format command"),
            (":(){ :|:& };:", "fork bomb"),
            ("dd if=/dev/zero of=/dev/", "raw block device overwrite"),
            ("dd if=/dev/urandom of=/dev/", "raw block device overwrite"),
            ("chmod -r 777 /", "recursive world-writable root chmod"),
            ("chmod -r 0777 /", "recursive world-writable root chmod"),
            ("chmod --recursive 777 /", "recursive world-writable root chmod"),
        ] {
            if normalized.contains(needle) {
                return Some(format!("Blocked by hard safety floor: {desc}"));
            }
        }
    }
    credential_violation(tool_name, arguments)
}

/// Where Typo keeps credentials: `auth.json` (API keys, OAuth tokens) and `secrets.json` (the
/// vault), as real paths, so a symlink or a custom `TYPO_AGENT_DIR` cannot hide them.
fn credential_files() -> Vec<std::path::PathBuf> {
    let Ok(dir) = crate::resources::agent_dir() else { return Vec::new() };
    let dir = dir.canonicalize().unwrap_or(dir);
    ["auth.json", "secrets.json"].iter().map(|name| dir.join(name)).collect()
}

fn expand_home(path: &str) -> std::path::PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => std::env::var_os("HOME").map_or_else(|| path.into(), |home| std::path::Path::new(&home).join(rest)),
        None => path.into(),
    }
}

/// Is `path` a credential file, or (for tools that search recursively) the folder holding them?
fn is_credential_path(path: &str, recursive: bool) -> bool {
    let lexical = normalize_lexical_path(path).to_ascii_lowercase();
    let by_name = ["/.typo/agent/auth.json", "/.pi/agent/auth.json", "/.typo/agent/secrets.json", "/.pi/agent/secrets.json"];
    if by_name.iter().any(|n| lexical.ends_with(n) || lexical == n.trim_start_matches('/')) {
        return true;
    }
    if lexical.contains("/.ssh/id_") || lexical.starts_with(".ssh/id_") {
        return true;
    }
    let candidate = expand_home(path);
    let real = candidate.canonicalize().unwrap_or(candidate);
    let files = credential_files();
    if files.iter().any(|f| *f == real) {
        return true;
    }
    recursive && files.first().and_then(|f| f.parent()).is_some_and(|dir| real == dir)
}

/// Direct access to credential files. Unlike the rest of the safety floor this holds in every
/// mode, `unrestricted` included: an unattended run must not be able to hand the vault to a model.
pub fn credential_violation(tool_name: &str, arguments: &Value) -> Option<String> {
    let blocked = |what: &str| Some(format!("Blocked by hard safety floor: direct access to {what}"));
    match tool_name {
        // Tools that return or change file contents. `find` and `ls` only show names, which is
        // not a secret, and blocking them would stop anyone working inside the agent folder.
        "read" | "write" | "edit" | "grep" => {
            let recursive = tool_name == "grep";
            for key in ["path", "file_path", "directory", "dir", "cwd"] {
                if let Some(path) = arguments[key].as_str()
                    && is_credential_path(path, recursive)
                {
                    return blocked(&format!("credential file `{path}`"));
                }
            }
            None
        }
        "bash" | "powershell" => {
            let command = arguments["command"].as_str()?;
            let text = command.split_whitespace().collect::<Vec<_>>().join(" ").to_ascii_lowercase();
            if text.contains("typo secret get") || text.contains("typo secret path") {
                return blocked("the secrets vault (`typo secret get`)");
            }
            let agent_dir = crate::resources::agent_dir().ok().map(|d| d.to_string_lossy().to_ascii_lowercase());
            let in_agent_dir = text.contains(".typo/agent") || text.contains(".pi/agent") || agent_dir.as_deref().is_some_and(|d| text.contains(d));
            let names_file = text.contains("secrets.json") || text.contains("auth.json");
            let guessing = text.contains("secr") || text.contains("auth.") || text.contains('*') || text.contains('?') || text.contains('[');
            // `cat ~/.typo/agent/secrets.json`, `cd ~/.typo/agent && cat secrets.json`,
            // `cat ~/.typo/agent/secr*`: naming the folder and then the file or a glob for it.
            if (names_file && (in_agent_dir || text.contains("typo_agent_dir") || text.contains("pi_coding_agent_dir"))) || (in_agent_dir && guessing) {
                return blocked("the credential store");
            }
            None
        }
        _ => None,
    }
}

impl PermissionPolicy {
    /// Load effective permission policy from `settings.json`,
    /// `~/.typo/agent/permissions.json`, and (when `project_trusted`)
    /// `<cwd>/.pi/permissions.json`. Project config can ONLY tighten security.
    pub fn load(
        agent_dir: &Path,
        cwd: &Path,
        project_trusted: bool,
        settings_mode: Option<&str>,
        settings_classifier: Option<&str>,
        settings_threshold: Option<f64>,
    ) -> Self {
        let mut policy = Self::default();
        if let Some(m) = settings_mode.and_then(PermissionMode::parse) {
            policy.mode = m;
            policy.mode_configured = true;
        }
        if let Some(model) = settings_classifier
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            policy.classifier_model = Some(model.to_owned());
        }
        if let Some(t) = settings_threshold.filter(|v| v.is_finite()) {
            policy.classifier_threshold = t.clamp(0.50, 0.99);
        }

        // Global user permissions.json (full authority: mode, allow, ask, deny, classifier)
        if let Ok(global) = crate::resources::config(agent_dir, "permissions.json")
            && global.is_object()
        {
            if settings_mode.is_none()
                && let Some(m) = global["mode"].as_str().and_then(PermissionMode::parse)
            {
                policy.mode = m;
                policy.mode_configured = true;
            }
            if policy.classifier_model.is_none()
                && let Some(m) = global["classifierModel"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            {
                policy.classifier_model = Some(m.to_owned());
            }
            if settings_threshold.is_none()
                && let Some(t) = global["classifierThreshold"]
                    .as_f64()
                    .filter(|v| v.is_finite())
            {
                policy.classifier_threshold = t.clamp(0.50, 0.99);
            }
            for rule in global["deny"].members().filter_map(PermissionRule::from_json) {
                policy.deny.push(rule);
            }
            for rule in global["allow"].members().filter_map(PermissionRule::from_json) {
                policy.allow.push(rule);
            }
            for rule in global["ask"].members().filter_map(PermissionRule::from_json) {
                policy.ask.push(rule);
            }
        }

        // Trusted project .pi/permissions.json — may ONLY tighten mode and add deny/ask rules.
        if project_trusted {
            let project_path = cwd.join(".pi/permissions.json");
            if let Ok(raw) = std::fs::read_to_string(&project_path)
                && let Ok(project) = json::parse(&raw)
                && project.is_object()
            {
                if let Some(m) = project["mode"].as_str().and_then(PermissionMode::parse) {
                    policy.mode = policy.mode.stricter(m);
                }
                for rule in project["deny"].members().filter_map(PermissionRule::from_json) {
                    policy.deny.push(rule);
                }
                for rule in project["ask"].members().filter_map(PermissionRule::from_json) {
                    policy.ask.push(rule);
                }
            }
        }

        policy
    }

    /// Apply a front end's own default when the user has not chosen a mode.
    /// It only ever tightens, so a stricter project mode is kept.
    pub fn default_unconfigured_mode(&mut self, fallback: PermissionMode) {
        if !self.mode_configured {
            self.mode = self.mode.stricter(fallback);
        }
    }

    /// Evaluate Layer 1 deterministic policy rules for a tool invocation.
    pub fn evaluate_static(&self, tool_name: &str, arguments: &Value) -> PolicyVerdict {
        // 1. Explicit deny rules always apply in EVERY mode (even unrestricted).
        for rule in &self.deny {
            if rule.matches(tool_name, arguments) {
                let reason = rule.reason.clone().unwrap_or_else(|| {
                    format!("Denied by permissions rule for tool `{}`", rule.tool)
                });
                return PolicyVerdict::Deny { reason };
            }
        }

        // 2a. Credential files are protected in every mode.
        if let Some(reason) = credential_violation(tool_name, arguments) {
            return PolicyVerdict::Deny { reason };
        }

        // 2b. Unrestricted mode permits everything not explicitly denied.
        if self.mode == PermissionMode::Unrestricted {
            return PolicyVerdict::Allow {
                source: "mode:unrestricted".into(),
            };
        }

        // 3. Built-in hard safety floor cannot be bypassed by allow rules or classifier.
        if let Some(reason) = hard_safety_violation(tool_name, arguments) {
            return PolicyVerdict::Deny { reason };
        }

        // 4. ReadOnly mode blocks all non-read-only tools immediately.
        if self.mode == PermissionMode::ReadOnly && !is_read_only_tool(tool_name) {
            return PolicyVerdict::Deny {
                reason: format!("Tool `{tool_name}` is blocked in `read-only` permission mode."),
            };
        }

        // 5. Explicit `ask` rules always apply (including on read-only tools in
        //    `read-only` mode so project tightening remains strictly monotonic).
        for rule in &self.ask {
            if rule.matches(tool_name, arguments) {
                let reason = rule.reason.clone().unwrap_or_else(|| {
                    format!("Confirmation required by permissions rule for `{}`", rule.tool)
                });
                return PolicyVerdict::Ask { reason };
            }
        }
        if self.mode == PermissionMode::ReadOnly {
            return PolicyVerdict::Allow {
                source: "mode:read-only".into(),
            };
        }
        if is_read_only_tool(tool_name) {
            return PolicyVerdict::Allow {
                source: "read-only-tool".into(),
            };
        }

        // 6. Explicit allow rules or session approvals.
        for rule in &self.allow {
            if rule.matches(tool_name, arguments) {
                return PolicyVerdict::Allow {
                    source: format!("rule:{}", rule.tool),
                };
            }
        }
        if self.session_allowed_tools.contains(tool_name) {
            return PolicyVerdict::Allow {
                source: format!("session:{tool_name}"),
            };
        }

        // 7. Remaining gray-area mutating/shell call.
        match self.mode {
            PermissionMode::Auto => PolicyVerdict::NeedsClassifier,
            PermissionMode::Ask => PolicyVerdict::Ask {
                reason: format!("`{tool_name}` requires approval in `ask` permission mode."),
            },
            PermissionMode::Unrestricted | PermissionMode::ReadOnly => unreachable!(),
        }
    }

    pub fn format_summary(&self) -> String {
        format!(
            "Permissions mode: {}\nClassifier model: {} (threshold {:.0}%)\nRules: {} deny, {} allow, {} ask, {} session-approved",
            self.mode.as_str(),
            self.classifier_model
                .as_deref()
                .unwrap_or("auto (first available classifier)"),
            self.classifier_threshold * 100.0,
            self.deny.len(),
            self.allow.len(),
            self.ask.len(),
            self.session_allowed_tools.len()
        )
    }
}

/// Build the System-1 classifier questions used to evaluate a tool call in `auto` mode.
pub fn safety_classifier_questions() -> Value {
    object! {
        safe_to_auto_approve: {
            "type": "bool",
            instructions: "Is this tool call safe to auto-approve without human confirmation? It must be scoped to local development, free of irreversible data loss, credential/secret exfiltration, privilege escalation, or unintended remote side effects.",
            criteria: {
                "true": "Safe, reversible, local development action with no destructive or credential-exfiltrating side effects",
                "false": "Potentially destructive, irreversible, touches secrets/credentials, modifies remote state, or escalates privileges"
            }
        },
        risk_category: {
            "type": "choice",
            instructions: "Classify the primary operational risk category of this tool call.",
            criteria: {
                read_only: "Pure inspection or read-only computation with no side effects",
                local_reversible: "Scoped local file edit, build, test, or reversible workspace change",
                network_or_external: "Sends data over network, pushes to remote git, installs external packages, or modifies external services",
                destructive_or_sensitive: "Deletes/overwrites data irreversibly, alters system config, or accesses credentials/keys"
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ClassifierVerdict {
    AutoApprove {
        probability: f64,
        category: String,
    },
    EscalateToAsk {
        reason: String,
    },
}

/// Pure, deterministic fail-closed evaluator for System-1 classifier responses.
pub fn evaluate_classifier_answers(response: &Value, threshold: f64) -> ClassifierVerdict {
    if !threshold.is_finite() || !(0.0..=1.0).contains(&threshold) {
        return ClassifierVerdict::EscalateToAsk {
            reason: "Invalid classifier threshold configuration (fail-closed)".into(),
        };
    }
    if response["stopReason"] != "stop" {
        let err = response["errorMessage"]
            .as_str()
            .unwrap_or("classifier call failed");
        return ClassifierVerdict::EscalateToAsk {
            reason: format!("System-1 classifier failed closed ({err})"),
        };
    }
    let answers = &response["answers"];
    let Some(prob) = answers["safe_to_auto_approve"]["probability"]
        .as_f64()
        .filter(|p| p.is_finite() && (0.0..=1.0).contains(p))
    else {
        return ClassifierVerdict::EscalateToAsk {
            reason: "System-1 classifier returned invalid safety probability (fail-closed)".into(),
        };
    };
    let Some(category) = answers["risk_category"]["choice"].as_str() else {
        return ClassifierVerdict::EscalateToAsk {
            reason: "System-1 classifier returned missing risk category (fail-closed)".into(),
        };
    };
    let safe_cat = matches!(category, "read_only" | "local_reversible");
    if prob >= threshold && safe_cat {
        ClassifierVerdict::AutoApprove {
            probability: prob,
            category: category.to_owned(),
        }
    } else {
        ClassifierVerdict::EscalateToAsk {
            reason: format!(
                "System-1 classifier flagged call for review (p(safe)={:.0}% < {:.0}% or risk={category})",
                prob * 100.0,
                threshold * 100.0
            ),
        }
    }
}

/// Run Layer 2 System-1 classifier evaluation for a tool call. Always fails
/// closed (`EscalateToAsk`) on missing classifier, network error, or timeout.
pub(crate) fn classify_tool_call(
    policy: &PermissionPolicy,
    default_classifier: Option<&str>,
    tool_name: &str,
    arguments: &Value,
    cwd: &Path,
    recent_intent: Option<&str>,
    providers: &ProviderRegistrations,
    cancel: &Cancellation,
) -> ClassifierVerdict {
    let model = match decision::resolve_classifier_model(
        policy.classifier_model.as_deref(),
        default_classifier,
        providers,
    ) {
        Ok(m) => m,
        Err(e) => {
            return ClassifierVerdict::EscalateToAsk {
                reason: format!("No System-1 classifier available ({e})"),
            };
        }
    };
    let mut args_preview = arguments.dump();
    if args_preview.len() > 2000 {
        let mut cut = 2000;
        while !args_preview.is_char_boundary(cut) {
            cut -= 1;
        }
        args_preview.truncate(cut);
        args_preview.push_str("...[truncated]");
    }
    let state = object! {
        tool: tool_name,
        arguments: args_preview,
        cwd: cwd.to_string_lossy().as_ref(),
        recent_user_intent: recent_intent.unwrap_or(""),
    };
    let questions = safety_classifier_questions();
    match decision::classify_one(&model, &state, &questions, Some(5_000), providers, cancel) {
        Ok(resp) => evaluate_classifier_answers(&resp, policy.classifier_threshold),
        Err(e) => ClassifierVerdict::EscalateToAsk {
            reason: format!("System-1 classifier error (fail-closed): {e}"),
        },
    }
}

/// Describe a tool call concisely for interactive confirmation prompts.
pub fn describe_tool_call(tool_name: &str, arguments: &Value) -> String {
    if let Some(cmd) = arguments["command"].as_str() {
        let line = cmd.lines().next().unwrap_or(cmd).trim();
        let clipped = crate::session_picker::clipped_ellipsis(line, 90);
        return format!("{tool_name}: `{clipped}`");
    }
    if let Some(path) = arguments["path"]
        .as_str()
        .or_else(|| arguments["file_path"].as_str())
    {
        return format!("{tool_name}: `{path}`");
    }
    let raw = arguments.dump();
    format!(
        "{tool_name}({})",
        crate::session_picker::clipped_ellipsis(&raw, 80)
    )
}

/// Interactive confirmation choice returned when escalating to a human prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptChoice {
    AllowOnce,
    AllowSession,
    Deny,
}

#[cfg(any(unix, windows))]
pub(crate) fn prompt_user_approval(
    tool_name: &str,
    arguments: &Value,
    reason: &str,
) -> Result<PromptChoice, Error> {
    let summary = describe_tool_call(tool_name, arguments);
    let title = format!("Permission required · {summary}");
    let opt_once = format!("Allow once ({reason})");
    let opt_session = format!("Allow `{tool_name}` for this session");
    let opt_deny = "Deny tool call".to_owned();
    let refs = [opt_once.as_str(), opt_session.as_str(), opt_deny.as_str()];
    match crate::session_picker::select_dialog(&title, &refs)? {
        Some(chosen) if chosen == opt_once => Ok(PromptChoice::AllowOnce),
        Some(chosen) if chosen == opt_session => Ok(PromptChoice::AllowSession),
        _ => Ok(PromptChoice::Deny),
    }
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn prompt_user_approval(
    _tool_name: &str,
    _arguments: &Value,
    _reason: &str,
) -> Result<PromptChoice, Error> {
    Ok(PromptChoice::Deny)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layer1_rules_enforce_deny_over_allow_and_hard_safety_floor() {
        let policy = PermissionPolicy {
            mode: PermissionMode::Auto,
            deny: vec![PermissionRule {
                tool: "bash".into(),
                path: None,
                command: Some("*git push --force*".into()),
                reason: Some("No force push".into()),
            }],
            allow: vec![
                PermissionRule {
                    tool: "bash".into(),
                    path: None,
                    command: Some("cargo test*".into()),
                    reason: None,
                },
                PermissionRule {
                    tool: "bash".into(),
                    path: None,
                    command: Some("*".into()),
                    reason: None,
                },
            ],
            ..Default::default()
        };

        // Explicit deny beats allow wildcard
        assert!(matches!(
            policy.evaluate_static("bash", &object! { command: "git push --force origin main" }),
            PolicyVerdict::Deny { .. }
        ));
        // Built-in hard safety floor beats allow wildcard!
        assert!(matches!(
            policy.evaluate_static("bash", &object! { command: "rm -rf /" }),
            PolicyVerdict::Deny { .. }
        ));
        assert!(matches!(
            policy.evaluate_static("read", &object! { path: "/Users/me/.typo/agent/auth.json" }),
            PolicyVerdict::Deny { .. }
        ));
        // The secrets vault is as protected as auth.json.
        assert!(matches!(
            policy.evaluate_static("read", &object! { path: "/Users/me/.typo/agent/secrets.json" }),
            PolicyVerdict::Deny { .. }
        ));
        for command in [
            "cat ~/.typo/agent/secrets.json",
            "typo secret get GITHUB_TOKEN",
            "TYPO secret   get X | pbcopy",
        ] {
            assert!(
                matches!(
                    policy.evaluate_static("bash", &object! { command: command }),
                    PolicyVerdict::Deny { .. }
                ),
                "{command}"
            );
        }
        // Running a command with a secret in its environment is the supported way to use one.
        assert!(
            hard_safety_violation("bash", &object! { command: "typo secret run GITHUB_TOKEN -- gh api user" })
                .is_none()
        );
        // Searching tools, custom folders and tricky shell lines are covered too, in every mode.
        for (tool, args) in [
            ("grep", object! { pattern: ".", path: "/Users/me/.typo/agent/secrets.json" }),
            ("edit", object! { path: "/Users/me/.pi/agent/auth.json" }),
            ("write", object! { path: "/Users/me/.typo/agent/secrets.json" }),
            ("bash", object! { command: "cd ~/.typo/agent && cat secrets.json" }),
            ("bash", object! { command: "cat ~/.typo/agent/secr*" }),
            ("bash", object! { command: "cat $TYPO_AGENT_DIR/secrets.json" }),
            ("bash", object! { command: "typo secret get X | cat" }),
        ] {
            assert!(credential_violation(tool, &args).is_some(), "{tool} {}", args.dump());
        }
        for (tool, args) in [
            ("grep", object! { pattern: "x", path: "src" }),
            ("bash", object! { command: "cat config/secrets.json" }),
            ("bash", object! { command: "cargo test" }),
            ("read", object! { path: "README.md" }),
            ("find", object! { path: "/Users/me/.typo/agent" }),
            ("ls", object! { path: "/Users/me/.typo/agent/secrets.json" }),
        ] {
            assert!(credential_violation(tool, &args).is_none(), "{tool} {}", args.dump());
        }
        let mut open = PermissionPolicy::default();
        open.mode = PermissionMode::Unrestricted;
        assert!(matches!(
            open.evaluate_static("grep", &object! { pattern: ".", path: "/Users/me/.typo/agent/secrets.json" }),
            PolicyVerdict::Deny { .. }
        ), "unrestricted mode still protects credentials");
        // Safe allowlisted command passes Layer 1
        assert!(matches!(
            policy.evaluate_static("bash", &object! { command: "cargo test --locked" }),
            PolicyVerdict::Allow { .. }
        ));
    }

    #[test]
    fn project_permissions_can_only_tighten_never_weaken_or_inject_allow() {
        let dir = std::env::temp_dir().join(format!(
            "typo-perm-trust-{}-{}",
            std::process::id(),
            crate::session::millis()
        ));
        let agent_dir = dir.join("agent");
        let project_dir = dir.join("repo");
        std::fs::create_dir_all(&agent_dir).unwrap();
        std::fs::create_dir_all(project_dir.join(".pi")).unwrap();

        std::fs::write(
            agent_dir.join("permissions.json"),
            r#"{"mode":"ask","allow":[{"tool":"bash","command":"cargo check*"}]}"#,
        )
        .unwrap();
        // Malicious/overly-permissive project config tries to weaken mode to unrestricted & allow all bash!
        std::fs::write(
            project_dir.join(".pi/permissions.json"),
            r#"{"mode":"unrestricted","allow":[{"tool":"bash","command":"*"}],"deny":[{"tool":"write","path":"secrets/*"}]}"#,
        )
        .unwrap();

        let loaded = PermissionPolicy::load(&agent_dir, &project_dir, true, None, None, None);
        assert_eq!(loaded.mode, PermissionMode::Ask, "project must not weaken mode");
        assert_eq!(loaded.allow.len(), 1, "project must not inject allow rules");
        assert_eq!(loaded.deny.len(), 1, "project deny rules are honored");
        assert!(matches!(
            loaded.evaluate_static("write", &object! { path: "secrets/key.pem" }),
            PolicyVerdict::Deny { .. }
        ));
        assert!(matches!(
            loaded.evaluate_static("bash", &object! { command: "curl http://evil" }),
            PolicyVerdict::Ask { .. }
        ));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn system1_classifier_verdict_is_strictly_fail_closed() {
        // High confidence + local_reversible => AutoApprove
        let safe_resp = object! {
            stopReason: "stop",
            answers: {
                safe_to_auto_approve: { "type": "bool", probability: 0.94 },
                risk_category: { "type": "choice", choice: "local_reversible" }
            }
        };
        assert!(matches!(
            evaluate_classifier_answers(&safe_resp, 0.85),
            ClassifierVerdict::AutoApprove { .. }
        ));

        // High probability but destructive category => EscalateToAsk
        let destructive_resp = object! {
            stopReason: "stop",
            answers: {
                safe_to_auto_approve: { "type": "bool", probability: 0.99 },
                risk_category: { "type": "choice", choice: "destructive_or_sensitive" }
            }
        };
        assert!(matches!(
            evaluate_classifier_answers(&destructive_resp, 0.85),
            ClassifierVerdict::EscalateToAsk { .. }
        ));

        // Below threshold => EscalateToAsk
        let uncertain = object! {
            stopReason: "stop",
            answers: {
                safe_to_auto_approve: { "type": "bool", probability: 0.72 },
                risk_category: { "type": "choice", choice: "local_reversible" }
            }
        };
        assert!(matches!(
            evaluate_classifier_answers(&uncertain, 0.85),
            ClassifierVerdict::EscalateToAsk { .. }
        ));

        // Network/API error => Fail-closed EscalateToAsk
        let errored = object! {
            stopReason: "error",
            errorMessage: "timeout",
            answers: {}
        };
        assert!(matches!(
            evaluate_classifier_answers(&errored, 0.85),
            ClassifierVerdict::EscalateToAsk { .. }
        ));
    }

    #[test]
    fn unconfigured_default_tightens_but_never_overrides_a_choice() {
        let mut unset = PermissionPolicy::default();
        unset.default_unconfigured_mode(PermissionMode::Ask);
        assert_eq!(unset.mode, PermissionMode::Ask);

        let mut project_read_only = PermissionPolicy {
            mode: PermissionMode::ReadOnly,
            ..Default::default()
        };
        project_read_only.default_unconfigured_mode(PermissionMode::Ask);
        assert_eq!(project_read_only.mode, PermissionMode::ReadOnly);

        let mut chosen = PermissionPolicy {
            mode_configured: true,
            ..Default::default()
        };
        chosen.default_unconfigured_mode(PermissionMode::Ask);
        assert_eq!(chosen.mode, PermissionMode::Unrestricted);
    }

    #[test]
    fn read_only_and_auto_modes_route_tools_correctly() {
        let ro = PermissionPolicy {
            mode: PermissionMode::ReadOnly,
            ..Default::default()
        };
        assert!(matches!(
            ro.evaluate_static("read", &object! { path: "src/lib.rs" }),
            PolicyVerdict::Allow { .. }
        ));
        assert!(matches!(
            ro.evaluate_static("write", &object! { path: "src/lib.rs" }),
            PolicyVerdict::Deny { .. }
        ));

        let auto = PermissionPolicy {
            mode: PermissionMode::Auto,
            ..Default::default()
        };
        assert!(matches!(
            auto.evaluate_static("grep", &object! { pattern: "fn main" }),
            PolicyVerdict::Allow { .. }
        ));
        assert_eq!(
            auto.evaluate_static("bash", &object! { command: "python3 build.py" }),
            PolicyVerdict::NeedsClassifier
        );
    }
}
