//! Hot-reload & self-extending harness primitives:
//! - Permission policy (`ask` | `auto` | `deny`) + RL circuit-breaker
//! - `save_capability` tool (validated atomic creation of skills, plugins, agents, prompts)
//! - `reload_harness` tool (`resources` soft reload vs `exec` binary reload)
//! - Atomic `0600` handoff JSON + pre-exec `--version` verification + safe `CommandExt::exec`
//! - Passive binary update watcher (`BinaryFingerprint`)

use crate::Error;
use json::{JsonValue as Value, object};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const ENV_HANDOFF: &str = "TYPO_RELOAD_HANDOFF";
pub const ENV_POLICY: &str = "TYPO_HOT_RELOAD_POLICY";
pub const HANDOFF_VERSION: u32 = 1;
pub const DEFAULT_MAX_RELOADS_PER_WINDOW: u32 = 5;
pub const RELOAD_WINDOW_MS: u64 = 5 * 60 * 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotReloadPolicy {
    Ask,
    Auto,
    Deny,
}

impl HotReloadPolicy {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "ask" | "prompt" | "confirm" => Some(Self::Ask),
            "auto" | "allow" | "always" => Some(Self::Auto),
            "deny" | "off" | "never" => Some(Self::Deny),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Auto => "auto",
            Self::Deny => "deny",
        }
    }
}

#[derive(Clone, Debug)]
pub struct HotReloadRequest {
    pub reason: String,
    pub continue_prompt: Option<String>,
    pub binary_path: Option<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct HandoffState {
    pub version: u32,
    pub session_path: Option<PathBuf>,
    pub cwd: PathBuf,
    pub original_args: Vec<String>,
    pub subagent_state_path: Option<PathBuf>,
    pub active_agent: Option<String>,
    pub active_coordinator: Option<String>,
    pub composer_draft: String,
    pub scroll_offset: usize,
    pub continue_prompt: Option<String>,
    pub reload_reason: String,
    pub reload_count_window: u32,
    pub reload_window_start_ms: u64,
    pub last_error_diagnostic: Option<String>,
    /// `/loop` and `cron_*` jobs, which live only in this process.
    pub scheduled: Option<Value>,
    /// Documents and comments of the `/doc` panel, with edits not saved to a file.
    pub documents: Option<Value>,
    /// Internal self-build mode state preserved across in-place reloads.
    pub self_build_enabled: bool,
}

impl HandoffState {
    pub fn to_json(&self) -> Value {
        let mut args_arr = Value::new_array();
        for a in &self.original_args {
            let _ = args_arr.push(a.as_str());
        }
        object! {
            version: HANDOFF_VERSION,
            sessionPath: self.session_path.as_ref().map(|p| p.to_string_lossy().into_owned()),
            cwd: self.cwd.to_string_lossy().into_owned(),
            originalArgs: args_arr,
            subagentStatePath: self.subagent_state_path.as_ref().map(|p| p.to_string_lossy().into_owned()),
            activeAgent: self.active_agent.clone(),
            activeCoordinator: self.active_coordinator.clone(),
            composerDraft: self.composer_draft.clone(),
            scrollOffset: self.scroll_offset,
            continuePrompt: self.continue_prompt.clone(),
            reloadReason: self.reload_reason.clone(),
            reloadCountWindow: self.reload_count_window,
            reloadWindowStartMs: self.reload_window_start_ms,
            lastErrorDiagnostic: self.last_error_diagnostic.clone(),
            mcpHttpSessions: json::array![],
            scheduled: self.scheduled.clone(),
            documents: self.documents.clone(),
            selfBuildEnabled: self.self_build_enabled,
        }
    }

    pub fn from_json(v: &Value) -> Option<Self> {
        let version = v["version"].as_u32().unwrap_or(0);
        if version != HANDOFF_VERSION {
            return None;
        }
        let original_args = v["originalArgs"]
            .members()
            .filter_map(|m| m.as_str().map(str::to_owned))
            .collect();
        Some(Self {
            version,
            session_path: v["sessionPath"].as_str().map(PathBuf::from),
            cwd: PathBuf::from(v["cwd"].as_str().unwrap_or(".")),
            original_args,
            subagent_state_path: v["subagentStatePath"].as_str().map(PathBuf::from),
            active_agent: v["activeAgent"].as_str().map(str::to_owned),
            active_coordinator: v["activeCoordinator"].as_str().map(str::to_owned),
            composer_draft: v["composerDraft"].as_str().unwrap_or("").to_owned(),
            scroll_offset: v["scrollOffset"].as_usize().unwrap_or(0),
            continue_prompt: v["continuePrompt"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            reload_reason: v["reloadReason"].as_str().unwrap_or("").to_owned(),
            reload_count_window: v["reloadCountWindow"].as_u32().unwrap_or(0),
            reload_window_start_ms: v["reloadWindowStartMs"].as_u64().unwrap_or(0),
            last_error_diagnostic: v["lastErrorDiagnostic"].as_str().map(str::to_owned),
            scheduled: Some(v["scheduled"].clone()).filter(|saved| !saved.is_null()),
            documents: Some(v["documents"].clone()).filter(|saved| !saved.is_null()),
            self_build_enabled: v["selfBuildEnabled"].as_bool().unwrap_or(false),
        })
    }

    /// Write handoff state atomically (`0600`) under the private runtime directory.
    pub fn write_secure(&self) -> Result<PathBuf, Error> {
        #[cfg(unix)]
        let dir = crate::bus::runtime_root()?;
        // The Windows temp directory is already private to the current user.
        #[cfg(not(unix))]
        let dir = std::env::temp_dir();
        let pid = std::process::id();
        let now = now_ms();
        let path = dir.join(format!("reload-{pid}-{now}.json"));
        let tmp = dir.join(format!(".reload-{pid}-{now}.tmp"));
        let payload = self.to_json().dump();
        write_private_file(&tmp, payload.as_bytes())?;
        fs::rename(&tmp, &path)?;
        Ok(path)
    }

    /// Load and consume (delete) a handoff file if present via `--reload-handoff` or env.
    pub fn take_from_path(path: &Path) -> Option<Self> {
        let raw = fs::read_to_string(path).ok()?;
        let _ = fs::remove_file(path);
        let parsed = json::parse(&raw).ok()?;
        Self::from_json(&parsed)
    }
}

/// Circuit breaker tracking auto-reloads inside a sliding 5-minute window so an
/// autonomous/RL loop cannot spiral into infinite reloads.
#[derive(Clone, Debug, Default)]
pub struct ReloadWindow {
    pub count: u32,
    pub window_start_ms: u64,
}

impl ReloadWindow {
    pub fn from_handoff(count: u32, window_start_ms: u64) -> Self {
        Self {
            count,
            window_start_ms,
        }
    }

    pub fn try_record(&mut self, max_per_window: u32) -> Result<(u32, u64), String> {
        let now = now_ms();
        if self.window_start_ms == 0 || now.saturating_sub(self.window_start_ms) >= RELOAD_WINDOW_MS {
            self.window_start_ms = now;
            self.count = 0;
        }
        if max_per_window == 0 || self.count >= max_per_window {
            let remaining_s = RELOAD_WINDOW_MS
                .saturating_sub(now.saturating_sub(self.window_start_ms))
                .div_ceil(1000);
            return Err(format!(
                "Hot-reload circuit breaker tripped ({}/{} reloads in 5m window; resets in {}s). Inspect recent diagnostics before retrying.",
                self.count, max_per_window, remaining_s
            ));
        }
        self.count += 1;
        Ok((self.count, self.window_start_ms))
    }
}

/// Tracks the running executable's `(mtime, size)` so Typo can show a passive
/// `↻ New typo binary ready · /reload-app` notice if a fresh build is installed.
#[derive(Clone, Debug)]
pub struct BinaryFingerprint {
    pub path: PathBuf,
    pub mtime_ns: u128,
    pub len: u64,
}

impl BinaryFingerprint {
    pub fn capture_current() -> Option<Self> {
        let path = std::env::current_exe().ok()?;
        Self::capture(&path)
    }

    pub fn capture(path: &Path) -> Option<Self> {
        let meta = fs::metadata(path).ok()?;
        let mtime_ns = meta
            .modified()
            .ok()?
            .duration_since(UNIX_EPOCH)
            .ok()?
            .as_nanos();
        Some(Self {
            path: path.to_path_buf(),
            mtime_ns,
            len: meta.len(),
        })
    }

    pub fn has_changed(&self) -> bool {
        Self::capture(&self.path)
            .is_some_and(|now| now.mtime_ns != self.mtime_ns || now.len != self.len)
    }
}

/// Development hot-reload (`TYPO_DEV_RELOAD=1`): watch the running executable so a rebuild
/// is picked up automatically once the prompt is empty and no turn is running.
pub fn dev_reload_watch() -> Option<BinaryFingerprint> {
    let on = std::env::var("TYPO_DEV_RELOAD").is_ok_and(|v| !matches!(v.as_str(), "" | "0" | "false"));
    on.then(BinaryFingerprint::capture_current).flatten()
}

/// Tracks a changed executable until it stops changing, so a half-written build is never run.
pub struct BinarySettle {
    state: Option<(Instant, u128, u64)>,
}

impl BinarySettle {
    pub fn new() -> Self {
        Self { state: None }
    }

    /// True once the file differs from `watched` and has not changed for a second.
    pub fn settled(&mut self, watched: &BinaryFingerprint) -> bool {
        let Some(now) = BinaryFingerprint::capture(&watched.path) else {
            self.state = None;
            return false;
        };
        if now.mtime_ns == watched.mtime_ns && now.len == watched.len {
            self.state = None;
            return false;
        }
        match self.state {
            Some((since, mtime, len)) if mtime == now.mtime_ns && len == now.len => {
                since.elapsed() >= Duration::from_millis(1000)
            }
            _ => {
                self.state = Some((Instant::now(), now.mtime_ns, now.len));
                false
            }
        }
    }
}

/// Is `candidate` a newer release than `running`? Unparseable versions are never newer.
fn version_newer(candidate: &str, running: &str) -> bool {
    use node_semver::Version;
    matches!(
        (Version::parse(candidate.trim()), Version::parse(running)),
        (Ok(candidate), Ok(running)) if candidate > running
    )
}

fn program_name() -> &'static str {
    if cfg!(windows) { "typo.exe" } else { "typo" }
}

/// A Cargo build output is a development build: it is never replaced by an
/// installed release. Cargo locks each output directory with `.cargo-lock`, which
/// also identifies custom target directories, target triples and profiles.
pub(crate) fn is_development_build(path: &Path) -> bool {
    if path.parent().is_some_and(|dir| dir.join(".cargo-lock").is_file()) {
        return true;
    }
    let parts: Vec<_> = path.components().map(|c| c.as_os_str().to_owned()).collect();
    parts
        .windows(2)
        .any(|pair| pair[0] == "target" && (pair[1] == "debug" || pair[1] == "release"))
}

/// The newer release current in the managed install at `root`, if `executable`
/// belongs to that install. The launcher exports the root, so other copies of
/// Typo started from a managed session's shell inherit it.
fn managed_release(root: &Path, executable: &Path) -> Option<PathBuf> {
    let releases = fs::canonicalize(root.join("releases")).ok()?;
    if !fs::canonicalize(executable).is_ok_and(|path| path.starts_with(releases)) {
        return None;
    }
    let version = fs::read_to_string(root.join("current-version")).ok()?;
    let version = version.trim();
    let release = root.join("releases").join(version).join("bin").join(program_name());
    (version_newer(version, env!("CARGO_PKG_VERSION"))
        && !version.contains(['/', '\\'])
        && release.is_file())
    .then_some(release)
}

/// The first `typo` on `PATH`. Empty and relative entries would name a file in
/// the project, so they are skipped.
fn path_candidate(path: &std::ffi::OsStr) -> Option<PathBuf> {
    std::env::split_paths(path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(program_name()))
        .find(|candidate| candidate.is_file())
}

/// A newer build than the one running, if one is installed:
/// - a newer release made current in a managed install (`install.sh`, `typo update --self`),
/// - a rebuilt or reinstalled file at the running path (`cargo build`, `cargo install`, npm),
/// - a newer `typo` on `PATH` (Homebrew), unless this is a development build.
///
/// `check_path` runs `--version` on the `PATH` candidate, so only ask on an explicit request.
pub fn newer_binary(fingerprint: Option<&BinaryFingerprint>, check_path: bool) -> Option<PathBuf> {
    let running = env!("CARGO_PKG_VERSION");
    let current = std::env::current_exe().ok()?;
    let startup = fingerprint.map_or(current.as_path(), |f| f.path.as_path());
    if let Some(root) = std::env::var_os("PI_MANAGED_INSTALL_ROOT").filter(|v| !v.is_empty())
        && let Some(release) = managed_release(Path::new(&root), startup)
    {
        return Some(release);
    }
    if let Some(changed) = fingerprint.filter(|f| f.has_changed()) {
        // The path from startup: on Linux a replaced executable reads back as `... (deleted)`.
        return Some(changed.path.clone());
    }
    if check_path && !is_development_build(&current) {
        let canonical = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let running_path = canonical(&current);
        let path = std::env::var_os("PATH")?;
        let found = path_candidate(&path)?;
        if canonical(&found) != running_path
            && verify_binary(&found).is_ok_and(|version| version_newer(&version, running))
        {
            return Some(found);
        }
    }
    None
}

/// Verify that a target binary exists, is executable, and exits 0 on `--version`
/// within 3 seconds before replacing the running process via `exec()`.
pub fn verify_binary(binary: &Path) -> Result<String, String> {
    if !binary.is_file() {
        return Err(format!(
            "Target binary does not exist or is not a file: {}",
            binary.display()
        ));
    }
    let mut child = Command::new(binary)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to spawn `{}` --version: {e}", binary.display()))?;

    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let output = child
                    .wait_with_output()
                    .map_err(|e| format!("Failed reading `{}` output: {e}", binary.display()))?;
                let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
                if status.success() {
                    return Ok(stdout);
                }
                return Err(format!(
                    "Pre-exec health check failed: `{}` --version exited with {:?}.\nstdout: {}\nstderr: {}",
                    binary.display(),
                    status.code(),
                    stdout,
                    stderr
                ));
            }
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "Pre-exec health check timed out after 3s running `{}` --version",
                    binary.display()
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(e) => {
                return Err(format!(
                    "Failed waiting on `{}` --version: {e}",
                    binary.display()
                ));
            }
        }
    }
}

/// Replace the running process image in-place using safe `CommandExt::exec` (Unix).
/// Preserves the current terminal/TTY and PID while swapping in the target binary.
#[cfg(unix)]
pub fn exec_replace(binary: &Path, args: &[String], handoff_path: &Path) -> Result<(), Error> {
    crate::agent::finish_closing();
    use std::os::unix::process::CommandExt;

    let mut cmd = Command::new(binary);
    cmd.args(args);
    cmd.env(ENV_HANDOFF, handoff_path);
    // The packaged docs and examples belong to the release being started, not the old one.
    if std::env::var_os("PI_PACKAGE_DIR").is_some()
        && let Some(package) = binary.parent().filter(|p| p.ends_with("bin")).and_then(Path::parent)
    {
        cmd.env("PI_PACKAGE_DIR", package);
    }
    // What this process is still doing ends here.
    let _ending = crate::finish_before_exit();
    let err = cmd.exec();
    Err(format!("exec({}) failed: {err}", binary.display()).into())
}

#[cfg(not(unix))]
pub fn exec_replace(_binary: &Path, _args: &[String], _handoff_path: &Path) -> Result<(), Error> {
    Err("In-place exec hot-reload is currently supported on Unix/macOS only".into())
}

/// Build CLI argv for re-execing Typo cleanly: drops startup prompts, `@file`
/// arguments and one-shot flags, and pins `--session <path>` so the exact
/// conversation transcript resumes.
pub fn build_reexec_args(original_args: &[String], session_path: Option<&Path>) -> Vec<String> {
    let mut out = Vec::new();
    let mut args = original_args.iter().peekable();
    while let Some(arg) = args.next() {
        // Everything after `--` is a prompt.
        if arg == "--" {
            break;
        }
        // Values are consumed with their flag, so a bare word is a prompt.
        if !arg.starts_with('-') || arg.starts_with("---") {
            continue;
        }
        let value = args.next_if(|next| takes_value(arg, next));
        let flag = arg.split_once('=').map_or(arg.as_str(), |(flag, _)| flag);
        if matches!(
            flag,
            "--reload-handoff" | "--fork" | "--session-id" | "--session" | "--continue" | "-c"
                | "--resume" | "-r" | "--new" | "--import"
        ) {
            continue;
        }
        out.push(arg.clone());
        out.extend(value.cloned());
    }
    if let Some(sp) = session_path {
        out.push("--session".to_owned());
        out.push(sp.to_string_lossy().into_owned());
    }
    out
}

/// Whether the parser reads `next` as the value of `flag`.
fn takes_value(flag: &str, next: &str) -> bool {
    if next.starts_with('-') {
        return crate::REQUIRED_VALUE_FLAGS.contains(&flag) || matches!(flag, "--name" | "-n");
    }
    // `-p` takes a message, which is a prompt like any other.
    if matches!(flag, "--print" | "-p") {
        return false;
    }
    let parsed = crate::parse_args([flag.to_owned(), next.to_owned()]);
    parsed.messages.is_empty() && parsed.file_args.is_empty()
}

pub fn is_harness_tool(name: &str) -> bool {
    matches!(name, "save_capability" | "reload_harness")
}

pub fn harness_tool_definitions() -> Vec<Value> {
    vec![
        object! {
            type: "function",
            function: {
                name: "save_capability",
                description: "Save a reusable self-improvement for Typo as a `skill` (SKILL.md), `plugin` (TypeScript/JavaScript extension with custom tools/commands/hooks), `agent` (Claude-style agent/mode persona with frontmatter + instructions), or `prompt` (slash template). Validates naming and frontmatter and writes atomically to `.pi/` (project) or `~/.typo/agent/` (user). Before writing a `plugin`, read `typo guide extensions`; after saving it, run `typo extension check NAME`. Call `reload_harness` afterwards to activate immediately.",
                parameters: {
                    type: "object",
                    properties: {
                        kind: {
                            type: "string",
                            enum: ["skill", "plugin", "agent", "prompt"],
                            description: "Capability type to save."
                        },
                        name: {
                            type: "string",
                            description: "Slug name (lowercase letters, digits, hyphens, underscores; e.g. `db-inspector` or `security-reviewer`)."
                        },
                        scope: {
                            type: "string",
                            enum: ["project", "user"],
                            description: "Where to save: `project` (.pi/) or `user` (~/.typo/agent/). Defaults to `project`."
                        },
                        content: {
                            type: "string",
                            description: "Full file contents (Markdown with optional YAML frontmatter for skill/agent/prompt, or JS/TS extension source for plugin)."
                        },
                        description: {
                            type: "string",
                            description: "Short description (used to auto-generate YAML frontmatter for skill/agent/prompt if `content` does not start with `---`)."
                        },
                        filename: {
                            type: "string",
                            description: "Optional filename inside the capability directory (for `plugin` defaults to `index.ts`; for `skill` defaults to `SKILL.md`)."
                        }
                    },
                    required: ["kind", "name", "content"]
                }
            }
        },
        object! {
            type: "function",
            function: {
                name: "reload_harness",
                description: "Hot-reload Typo so newly created or updated skills, plugins/extensions, agent modes, prompts, or a freshly built Typo binary become active immediately while keeping running background subagents alive. Subject to `hotReloadPolicy` (`ask` prompts the user; `auto` runs autonomously with circuit-breaker).",
                parameters: {
                    type: "object",
                    properties: {
                        mode: {
                            type: "string",
                            enum: ["resources", "exec"],
                            description: "`resources` (default, fast in-process reload of skills/plugins/agents/prompts/themes/settings) or `exec` (in-place binary hot-restart preserving session, draft, and running subagents)."
                        },
                        reason: {
                            type: "string",
                            description: "Brief explanation of what changed and why reloading now."
                        },
                        continue_prompt: {
                            type: "string",
                            description: "Optional continuation instruction automatically resumed after an `exec` reload finishes."
                        },
                        binary_path: {
                            type: "string",
                            description: "Optional path to a newly built Typo binary for `mode: \"exec\"` (defaults to current executable; verified with `--version` before exec)."
                        }
                    },
                    required: ["reason"]
                }
            }
        },
    ]
}

/// Validate a capability slug to prevent path traversal or shell metacharacters.
pub fn validate_slug(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err("Capability `name` must be 1 to 64 characters".to_owned());
    }
    if trimmed.starts_with('.') || trimmed.starts_with('-') || trimmed.contains("..") {
        return Err(format!("Invalid capability name `{trimmed}`"));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err(format!(
            "Invalid capability name `{trimmed}` (use ASCII letters, digits, `-`, or `_`)"
        ));
    }
    Ok(trimmed.to_owned())
}

#[derive(Debug)]
pub struct SavedCapability {
    pub kind: String,
    pub name: String,
    pub scope: String,
    pub path: PathBuf,
    pub bytes: usize,
    pub note: String,
}

/// The kind, name, scope and place (below `.pi/` or the agent folder) of a `save_capability` call.
/// The permission rules look at the place too.
pub(crate) fn capability_place(args: &Value) -> Result<(&'static str, String, &'static str, PathBuf), String> {
    let kind = args["kind"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let kind = match kind.as_str() {
        "skill" => "skill",
        "plugin" | "extension" => "plugin",
        "agent" | "mode" => "agent",
        "prompt" => "prompt",
        other => {
            return Err(format!(
                "Invalid capability kind `{other}` (expected skill, plugin, agent, or prompt)"
            ));
        }
    };
    let name = validate_slug(args["name"].as_str().unwrap_or(""))?;
    let scope = match args["scope"]
        .as_str()
        .unwrap_or("project")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "project" | "local" | "" => "project",
        "user" | "global" => "user",
        other => {
            return Err(format!(
                "Invalid scope `{other}` (expected `project` or `user`)"
            ));
        }
    };
    let file = |default: &str| sanitize_filename(args["filename"].as_str().unwrap_or(default));
    let place = match kind {
        "skill" => Path::new("skills").join(&name).join(file("SKILL.md")?),
        "plugin" => Path::new("extensions").join(&name).join(file("index.ts")?),
        "agent" => Path::new("agents").join(format!("{name}.md")),
        _ => Path::new("prompts").join(format!("{name}.md")),
    };
    Ok((kind, name, scope, place))
}

/// Validate and atomically write a capability (`skill`, `plugin`, `agent`, `prompt`).
pub fn write_capability(
    args: &Value,
    cwd: &Path,
    agent_dir: &Path,
) -> Result<SavedCapability, String> {
    let (kind, name, scope, place) = capability_place(args)?;
    let mut raw_content = args["content"].as_str().unwrap_or("");
    if raw_content.trim().is_empty() {
        return Err("Capability `content` cannot be empty".to_owned());
    }
    // Frontmatter the author wrote is kept: a second block in front would turn theirs, and a
    // limit such as `mode: read_only`, into text. It may follow a byte order mark or use CRLF.
    let unmarked = raw_content.trim_start_matches('\u{feff}').trim_start();
    let has_frontmatter = unmarked.starts_with("---\n") || unmarked.starts_with("---\r");
    if has_frontmatter {
        raw_content = unmarked;
    }
    let description = args["description"].as_str().unwrap_or("").trim();
    let base_root = if scope == "user" {
        agent_dir.to_path_buf()
    } else {
        cwd.join(".pi")
    };
    let path = base_root.join(place);

    let (target_path, final_content, note) = match kind {
        "skill" => {
            let content = if has_frontmatter
                || !path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|f| f.eq_ignore_ascii_case("SKILL.md"))
            {
                raw_content.to_owned()
            } else {
                let desc = if description.is_empty() {
                    format!("Reusable {name} skill")
                } else {
                    description.to_owned()
                };
                format!("---\nname: {name}\ndescription: {}\n---\n\n{raw_content}", quoted(&desc))
            };
            (
                path,
                content,
                "Call `reload_harness(mode: \"resources\")` to load this skill into `<available_skills>`."
                    .to_owned(),
            )
        }
        "plugin" => {
            (
                path,
                raw_content.to_owned(),
                format!("Run `typo extension check {name}` (if it says the folder is not trusted, ask the user whether to trust it), then call `reload_harness(mode: \"resources\")` to load this plugin."),
            )
        }
        "agent" => {
            let content = if has_frontmatter {
                raw_content.to_owned()
            } else {
                let desc = if description.is_empty() {
                    format!("Specialized {name} agent mode")
                } else {
                    description.to_owned()
                };
                format!("---\nname: {name}\ndescription: {desc}\n---\n\n{raw_content}")
            };
            // Validate agent markdown immediately so broken frontmatter is caught before saving!
            crate::agents_mode::parse_agent_markdown(&content, &name, &path, scope)?;
            (
                path,
                content,
                format!(
                    "Call `reload_harness(mode: \"resources\")` to activate; then use `/agent {name}` or `subagent(agent: \"{name}\", ...)`."
                ),
            )
        }
        "prompt" => {
            let content = if has_frontmatter || description.is_empty()
            {
                raw_content.to_owned()
            } else {
                format!("---\ndescription: {}\n---\n\n{raw_content}", quoted(description))
            };
            (
                path,
                content,
                format!(
                    "Call `reload_harness(mode: \"resources\")` to register `/{name}`."
                ),
            )
        }
        _ => unreachable!(),
    };

    if let Some(parent) = target_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating directory {}: {e}", parent.display()))?;
    }
    let tmp = target_path.with_extension(format!("tmp.{}", std::process::id()));
    fs::write(&tmp, final_content.as_bytes())
        .map_err(|e| format!("Failed writing temp file {}: {e}", tmp.display()))?;
    fs::rename(&tmp, &target_path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Failed committing {}: {e}", target_path.display())
    })?;

    Ok(SavedCapability {
        kind: kind.to_owned(),
        name,
        scope: scope.to_owned(),
        path: target_path,
        bytes: final_content.len(),
        note,
    })
}

/// A description as a YAML string, so that one containing `: ` or `#` still loads. A JSON
/// string is a YAML one.
fn quoted(text: &str) -> String {
    json::JsonValue::from(text).dump()
}

fn sanitize_filename(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.starts_with('.')
    {
        return Err(format!("Invalid filename `{trimmed}`"));
    }
    Ok(trimmed.to_owned())
}

fn write_private_file(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        fs::write(path, bytes)?;
        Ok(())
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {

    #[test]
    fn only_strictly_newer_releases_replace_the_running_one() {
        assert!(super::version_newer("0.1.2", "0.1.1"));
        assert!(super::version_newer("1.0.0", "0.9.9"));
        assert!(!super::version_newer("0.1.1", "0.1.1"));
        assert!(!super::version_newer("0.1.0", "0.1.1"));
        assert!(!super::version_newer("not-a-version", "0.1.1"));
        assert!(!super::version_newer("", "0.1.1"));
    }

    #[test]
    fn cargo_build_outputs_are_development_builds() {
        assert!(super::is_development_build(Path::new("/work/typo/target/debug/typo")));
        assert!(super::is_development_build(Path::new("/work/typo/target/release/typo")));
        assert!(!super::is_development_build(Path::new("/opt/homebrew/Cellar/typo-code/0.1.1/bin/typo")));
        assert!(!super::is_development_build(Path::new("/home/me/.local/share/typo/releases/0.1.1/bin/typo")));
    }
    use super::*;

    #[test]
    fn slug_validation_blocks_path_traversal() {
        assert!(validate_slug("security-reviewer").is_ok());
        assert!(validate_slug("db_tool_2").is_ok());
        assert!(validate_slug("../escape").is_err());
        assert!(validate_slug("a/b").is_err());
        assert!(validate_slug("").is_err());
        assert!(validate_slug(".hidden").is_err());
    }

    #[test]
    fn write_capability_creates_skill_agent_plugin_and_validates_frontmatter() {
        let tmp = std::env::temp_dir().join(format!("typo_cap_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let cwd = tmp.join("project");
        let agent_dir = tmp.join("agent");
        fs::create_dir_all(&cwd).unwrap();
        fs::create_dir_all(&agent_dir).unwrap();

        let skill = write_capability(
            &object! {
                kind: "skill",
                name: "rust-perf",
                scope: "project",
                description: "Profile Rust hot loops",
                content: "# Steps\n1. Run cargo flamegraph."
            },
            &cwd,
            &agent_dir,
        )
        .expect("save skill");
        assert!(skill.path.ends_with(".pi/skills/rust-perf/SKILL.md"));
        let raw = fs::read_to_string(&skill.path).unwrap();
        assert!(raw.starts_with("---\nname: rust-perf\n"));

        let agent = write_capability(
            &object! {
                kind: "agent",
                name: "reviewer",
                scope: "user",
                content: "---\nname: reviewer\ndescription: Code reviewer\nmode: read_only\n---\nCheck diffs carefully."
            },
            &cwd,
            &agent_dir,
        )
        .expect("save agent");
        assert!(agent.path.ends_with("agents/reviewer.md"));

        // Broken frontmatter is rejected with diagnostic message
        let bad = write_capability(
            &object! {
                kind: "agent",
                name: "bad-agent",
                scope: "project",
                content: "---\nname: bad\nmode: bogus_mode\n---\nHi"
            },
            &cwd,
            &agent_dir,
        );
        assert!(bad.is_err());
        assert!(bad.unwrap_err().contains("invalid `mode: bogus_mode`"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn a_description_with_a_colon_is_saved_so_that_it_loads() {
        let dir = std::env::temp_dir().join(format!("typo_cap_colon_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for kind in ["skill", "prompt"] {
            let said = "Profile: \"hot\" loops # fast";
            let args = object! { kind: kind, name: "colon", scope: "user", description: said, content: "Do the steps." };
            let saved = write_capability(&args, &dir, &dir).unwrap();
            let (fields, _) = crate::resources::read_frontmatter(&saved.path).unwrap();
            assert_eq!(fields["description"].as_str(), Some(said), "{kind}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn frontmatter_with_crlf_or_a_byte_order_mark_is_kept() {
        let dir = std::env::temp_dir().join(format!("typo_cap_crlf_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for content in [
            "---\r\nname: ro\r\nmode: read_only\r\n---\r\nbody",
            "\u{feff}---\nname: ro\nmode: read_only\n---\nbody",
        ] {
            let args = object! { kind: "agent", name: "ro", scope: "user", content: content };
            let saved = write_capability(&args, &dir, &dir).unwrap();
            let raw = fs::read_to_string(&saved.path).unwrap();
            let mode = crate::agents_mode::parse_agent_markdown(&raw, "ro", &saved.path, "user").unwrap();
            assert_eq!(mode.read_only, Some(true), "{raw:?}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reload_window_circuit_breaker_enforces_limit() {
        let mut w = ReloadWindow::default();
        assert!(w.try_record(2).is_ok());
        assert!(w.try_record(2).is_ok());
        let err = w.try_record(2).unwrap_err();
        assert!(err.contains("circuit breaker tripped"), "{err}");
    }

    #[test]
    fn handoff_round_trips_and_build_reexec_args_pins_session() {
        let state = HandoffState {
            version: HANDOFF_VERSION,
            session_path: Some(PathBuf::from("/tmp/s.jsonl")),
            cwd: PathBuf::from("/tmp/work"),
            original_args: vec!["--model".into(), "gpt-6.1-sol".into()],
            subagent_state_path: Some(PathBuf::from("/tmp/sa.json")),
            active_agent: Some("reviewer".into()),
            active_coordinator: Some("default".into()),
            composer_draft: "check this".into(),
            scroll_offset: 4,
            continue_prompt: Some("Continue task".into()),
            reload_reason: "Loaded plugin".into(),
            reload_count_window: 2,
            reload_window_start_ms: 123456,
            last_error_diagnostic: None,
            scheduled: None,
            documents: None,
            self_build_enabled: true,
        };
        let parsed = HandoffState::from_json(&state.to_json()).expect("round trip");
        assert!(parsed.self_build_enabled);
        assert_eq!(parsed.active_agent.as_deref(), Some("reviewer"));
        assert_eq!(parsed.composer_draft, "check this");
        assert_eq!(parsed.continue_prompt.as_deref(), Some("Continue task"));
        assert_eq!(parsed.reload_count_window, 2);

        let args = build_reexec_args(
            &[
                "--continue".into(),
                "--model".into(),
                "foo".into(),
                "--reload-handoff".into(),
                "/tmp/old.json".into(),
            ],
            Some(Path::new("/tmp/s.jsonl")),
        );
        assert_eq!(args, vec!["--model", "foo", "--session", "/tmp/s.jsonl"]);
    }

    #[test]
    fn a_reload_never_resubmits_the_prompts_typo_was_started_with() {
        let session = Path::new("/tmp/s.jsonl");
        for original in [
            &["commit and push"][..],
            &["--model", "m", "@notes.md", "do it", "--verbose"],
            &["--", "hello"],
            &["--new"],
            &["--import", "codex"],
            &["--import=claude", "--offline"],
            &["-p", "once", "--api-key", "-k", "--name", "n", "again"],
        ] {
            let original: Vec<String> = original.iter().map(|a| a.to_string()).collect();
            let args = build_reexec_args(&original, Some(session));
            let parsed = crate::parse_args(args.clone());
            assert!(parsed.errors.is_empty(), "{args:?}: {:?}", parsed.errors);
            assert!(parsed.messages.is_empty() && parsed.file_args.is_empty(), "{args:?}");
            assert_eq!(parsed.session.as_deref(), Some("/tmp/s.jsonl"), "{args:?}");
            let before = crate::parse_args(original);
            assert_eq!(parsed.model, before.model, "{args:?}");
            assert_eq!(parsed.api_key, before.api_key, "{args:?}");
            assert_eq!(parsed.verbose, before.verbose, "{args:?}");
            assert_eq!(parsed.offline, before.offline, "{args:?}");
        }
    }

    #[test]
    fn only_a_binary_inside_the_managed_install_moves_to_its_current_release() {
        let root = std::env::temp_dir().join(format!("typo-managed-reload-{}", std::process::id()));
        let release = root.join("releases/999.0.0/bin");
        fs::create_dir_all(&release).unwrap();
        fs::create_dir_all(root.join("releases/0.0.1/bin")).unwrap();
        let old = root.join("releases/0.0.1/bin").join(super::program_name());
        let new = release.join(super::program_name());
        fs::write(&old, "").unwrap();
        fs::write(&new, "").unwrap();
        fs::write(root.join("current-version"), "999.0.0\n").unwrap();
        assert_eq!(super::managed_release(&root, &old), Some(new));
        assert_eq!(super::managed_release(&root, Path::new("/work/target/debug/typo")), None);
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)] // Windows has no relative path between two drives.
    #[test]
    fn a_relative_path_entry_never_supplies_the_next_binary() {
        // Cargo runs unit tests in the package root, so `Cargo.toml` stands in
        // for a file that a project could put there.
        let name = super::program_name();
        let dir = std::env::temp_dir().join(format!("typo-path-entry-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(name), "").unwrap();
        let relative = pathdiff_from_cwd(&dir);
        let path = std::env::join_paths([relative.as_path(), Path::new("")]).unwrap();
        assert_eq!(super::path_candidate(&path), None);
        let path = std::env::join_paths([&relative, &dir]).unwrap();
        assert_eq!(super::path_candidate(&path), Some(dir.join(name)));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    fn pathdiff_from_cwd(target: &Path) -> PathBuf {
        let cwd = std::env::current_dir().unwrap();
        let up: PathBuf = cwd.components().skip(1).map(|_| "..").collect();
        up.join(target.strip_prefix("/").unwrap())
    }

    #[test]
    fn any_cargo_output_directory_is_a_development_build() {
        let root = std::env::temp_dir().join(format!("typo-cargo-out-{}", std::process::id()));
        for profile in ["x86_64-unknown-linux-gnu/release", "dist"] {
            let dir = root.join("elsewhere").join(profile);
            fs::create_dir_all(&dir).unwrap();
            assert!(!super::is_development_build(&dir.join("typo")));
            fs::write(dir.join(".cargo-lock"), "").unwrap();
            assert!(super::is_development_build(&dir.join("typo")), "{profile}");
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn scheduled_jobs_cross_a_hot_restart() {
        let mut before = crate::tasks_loop::CronScheduler::default();
        before.create("30m", "check the build", Some("build".into()), Some(3), 1_000).unwrap();
        before.create("0 9 * * 1-5", "report", None, None, 1_000).unwrap();
        let handoff = HandoffState { scheduled: Some(before.to_handoff()), version: HANDOFF_VERSION, ..Default::default() };
        let read = HandoffState::from_json(&json::parse(&handoff.to_json().dump()).unwrap()).unwrap();
        let mut after = crate::tasks_loop::CronScheduler::from_handoff(&read.scheduled.unwrap());
        assert_eq!(after.to_handoff(), before.to_handoff());
        assert_eq!(after.create("1h", "next", None, None, 2_000).unwrap().id, "cron-3");
    }
}

