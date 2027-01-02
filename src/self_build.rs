//! Internal-only "Self-Build Mode" (compiled only with `--features self-build`).
//!
//! When enabled (`/self-build on` or `TYPO_SELF_BUILD=1`), Typo automatically
//! investigates turn failures, tool errors, operational warnings (e.g. skipped
//! checkpoints), and `/feedback <message>` requests in the background using the
//! official Claude Code CLI (`claude -p`) inside an isolated git worktree:
//!
//! 1. Deduplicates identical failure fingerprints and enforces a cooldown so
//!    repeated failures never spawn a storm of PRs.
//! 2. Streams live progress back to the harness via [`AsideManager::publish_status`].
//! 3. Instructs Claude Code to decide whether an incident is a real Typo bug
//!    (`NO_BUG: ...` if not), or to fix the bug / implement `/feedback`, commit,
//!    push, and open a PR via `gh pr create`.
//! 4. When commits are produced, builds a new `--features self-build` binary in
//!    a dedicated target dir, verifies it via [`crate::hot_reload::verify_binary`],
//!    stages it outside the worktree, and queues a [`HotReloadRequest`] so the
//!    interactive loop reloads in place at the next idle prompt.

use crate::{
    Error,
    aside::AsideManager,
    feedback::redact_text,
    harness::process::{configure_isolated_process_group, scrub_typo_secrets},
    hot_reload::{HotReloadRequest, verify_binary},
};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const ENV_ENABLED: &str = "TYPO_SELF_BUILD";
pub const ENV_REPO: &str = "TYPO_SELF_BUILD_REPO";
pub const ENV_TIMEOUT_SECS: &str = "TYPO_SELF_BUILD_TIMEOUT_SECS";

const DEFAULT_TIMEOUT_SECS: u64 = 15 * 60;
const FINGERPRINT_DEDUPE_WINDOW: Duration = Duration::from_secs(15 * 60);
const AUTO_LAUNCH_COOLDOWN: Duration = Duration::from_secs(45);
const MAX_HISTORY: usize = 12;
const MAX_DIGEST_CHARS: usize = 12_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IncidentKind {
    TurnFailure,
    ToolError,
    OperationalWarning,
    Feedback,
}

impl IncidentKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::TurnFailure => "turn-failure",
            Self::ToolError => "tool-error",
            Self::OperationalWarning => "warning",
            Self::Feedback => "feedback",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::TurnFailure => "turn failure",
            Self::ToolError => "tool error",
            Self::OperationalWarning => "operational warning",
            Self::Feedback => "/feedback",
        }
    }
}

#[derive(Clone, Debug)]
struct ActiveJob {
    id: u64,
    kind: IncidentKind,
    summary: String,
    branch: String,
    started_at: Instant,
    stage: String,
}

#[derive(Clone, Debug)]
struct CompletedJob {
    id: u64,
    kind: IncidentKind,
    summary: String,
    outcome: String,
    pr_url: Option<String>,
    elapsed_secs: u64,
}

struct SelfBuildState {
    enabled: bool,
    repo_root: Option<PathBuf>,
    next_id: u64,
    active: Option<ActiveJob>,
    history: VecDeque<CompletedJob>,
    seen_fingerprints: HashMap<String, Instant>,
    last_auto_launch: Option<Instant>,
    pending_reload: Option<HotReloadRequest>,
    notices: VecDeque<String>,
}

/// Thread-safe controller shared between `Agent`, interactive slash commands,
/// and background Claude Code worker threads.
pub struct SelfBuildController {
    state: Mutex<SelfBuildState>,
}

impl SelfBuildController {
    pub fn new() -> Arc<Self> {
        let enabled = env_truthy(ENV_ENABLED);
        let repo_root = detect_repo_root();
        Arc::new(Self {
            state: Mutex::new(SelfBuildState {
                enabled,
                repo_root,
                next_id: 1,
                active: None,
                history: VecDeque::new(),
                seen_fingerprints: HashMap::new(),
                last_auto_launch: None,
                pending_reload: None,
                notices: VecDeque::new(),
            }),
        })
    }

    pub fn is_enabled(&self) -> bool {
        self.state.lock().unwrap().enabled
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.state.lock().unwrap().enabled = enabled;
    }

    pub fn repo_root(&self) -> Option<PathBuf> {
        self.state.lock().unwrap().repo_root.clone()
    }

    pub fn set_repo_root(&self, path: PathBuf) -> Result<PathBuf, Error> {
        let canonical = fs::canonicalize(&path)
            .map_err(|e| format!("Invalid self-build repo `{}`: {e}", path.display()))?;
        if !canonical.join(".git").exists() || !canonical.join("Cargo.toml").exists() {
            return Err(format!(
                "`{}` does not look like a Typo git repository (needs `.git` and `Cargo.toml`).",
                canonical.display()
            )
            .into());
        }
        self.state.lock().unwrap().repo_root = Some(canonical.clone());
        Ok(canonical)
    }

    pub fn take_pending_reload(&self) -> Option<HotReloadRequest> {
        self.state.lock().unwrap().pending_reload.take()
    }

    pub fn drain_notices(&self) -> Vec<String> {
        let mut st = self.state.lock().unwrap();
        st.notices.drain(..).collect()
    }

    pub fn status_summary(&self) -> String {
        let st = self.state.lock().unwrap();
        let mut lines = Vec::new();
        lines.push(format!(
            "Self-build mode: {}",
            if st.enabled { "on" } else { "off" }
        ));
        match &st.repo_root {
            Some(repo) => lines.push(format!("Repo: {}", repo.display())),
            None => lines.push(format!(
                "Repo: not detected (set `/self-build repo <path>` or `{ENV_REPO}`)"
            )),
        }
        if let Some(active) = &st.active {
            lines.push(format!(
                "Active job #{}: [{}] {} ({}, {}s elapsed, branch `{}`)",
                active.id,
                active.kind.label(),
                active.summary,
                active.stage,
                active.started_at.elapsed().as_secs(),
                active.branch,
            ));
        } else {
            lines.push("Active job: none".to_owned());
        }
        if !st.history.is_empty() {
            lines.push("Recent runs:".to_owned());
            for item in st.history.iter().rev().take(5) {
                let pr = item
                    .pr_url
                    .as_deref()
                    .map(|u| format!(" ({u})"))
                    .unwrap_or_default();
                lines.push(format!(
                    "  #{} [{}] {} -> {}{} ({}s)",
                    item.id,
                    item.kind.label(),
                    truncate_one_line(&item.summary, 60),
                    item.outcome,
                    pr,
                    item.elapsed_secs
                ));
            }
        }
        lines.join("\n")
    }

    /// Trigger an automatic background investigation for a turn failure, tool
    /// error, or operational warning. Returns `true` if a job was launched.
    pub fn on_failure(
        self: &Arc<Self>,
        kind: IncidentKind,
        summary: &str,
        detail: &str,
        session_digest: &str,
        aside: Arc<AsideManager>,
    ) -> bool {
        let now = Instant::now();
        let redacted_summary = redact_text(summary);
        let fp = fingerprint(kind, &redacted_summary);

        let (id, repo_root, branch) = {
            let mut st = self.state.lock().unwrap();
            if !st.enabled || st.active.is_some() {
                return false;
            }
            if st
                .last_auto_launch
                .is_some_and(|last| now.duration_since(last) < AUTO_LAUNCH_COOLDOWN)
            {
                return false;
            }
            st.seen_fingerprints
                .retain(|_, ts| now.duration_since(*ts) < FINGERPRINT_DEDUPE_WINDOW);
            if st.seen_fingerprints.contains_key(&fp) {
                return false;
            }
            let Some(repo_root) = st.repo_root.clone() else {
                st.notices.push_back(
                    "Self-build skipped: Typo repo not found. Run `/self-build repo <path>`."
                        .to_owned(),
                );
                return false;
            };
            let id = st.next_id;
            st.next_id += 1;
            let branch = make_branch_name(kind, &redacted_summary, id);
            st.seen_fingerprints.insert(fp, now);
            st.last_auto_launch = Some(now);
            st.active = Some(ActiveJob {
                id,
                kind,
                summary: truncate_one_line(&redacted_summary, 90),
                branch: branch.clone(),
                started_at: now,
                stage: "starting".to_owned(),
            });
            (id, repo_root, branch)
        };

        self.spawn_worker(
            id,
            kind,
            repo_root,
            branch,
            redacted_summary,
            redact_text(detail),
            truncate_chars(&redact_text(session_digest), MAX_DIGEST_CHARS),
            aside,
        );
        true
    }

    /// Trigger an explicit background Claude Code run from `/feedback <message>`.
    pub fn on_feedback(
        self: &Arc<Self>,
        feedback: &str,
        session_digest: &str,
        aside: Arc<AsideManager>,
    ) -> Result<String, Error> {
        let trimmed = feedback.trim();
        if trimmed.is_empty() {
            return Err("Usage: /feedback <what you want changed or fixed>".into());
        }
        let redacted_feedback = redact_text(trimmed);
        let now = Instant::now();

        let (id, repo_root, branch) = {
            let mut st = self.state.lock().unwrap();
            if !st.enabled {
                return Err("Self-build mode is off. Run `/self-build on` first.".into());
            }
            if let Some(active) = &st.active {
                return Err(format!(
                    "Self-build job #{} ([{}] {}) is already running. Wait for it to finish or check `/self-build status`.",
                    active.id,
                    active.kind.label(),
                    active.summary
                )
                .into());
            }
            let Some(repo_root) = st.repo_root.clone() else {
                return Err(format!(
                    "Self-build repo not detected. Set `/self-build repo <path>` or `{ENV_REPO}`."
                )
                .into());
            };
            let id = st.next_id;
            st.next_id += 1;
            let branch = make_branch_name(IncidentKind::Feedback, &redacted_feedback, id);
            st.active = Some(ActiveJob {
                id,
                kind: IncidentKind::Feedback,
                summary: truncate_one_line(&redacted_feedback, 90),
                branch: branch.clone(),
                started_at: now,
                stage: "starting".to_owned(),
            });
            (id, repo_root, branch)
        };

        self.spawn_worker(
            id,
            IncidentKind::Feedback,
            repo_root,
            branch.clone(),
            redacted_feedback.clone(),
            redacted_feedback,
            truncate_chars(&redact_text(session_digest), MAX_DIGEST_CHARS),
            aside,
        );
        Ok(format!(
            "Self-build #{id} started in background on `{branch}` (progress streams to Aside)."
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_worker(
        self: &Arc<Self>,
        id: u64,
        kind: IncidentKind,
        repo_root: PathBuf,
        branch: String,
        summary: String,
        detail: String,
        session_digest: String,
        aside: Arc<AsideManager>,
    ) {
        let controller = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name(format!("typo-self-build-{id}"))
            .spawn(move || {
                let started = Instant::now();
                let result = run_job(
                    &controller,
                    id,
                    kind,
                    &repo_root,
                    &branch,
                    &summary,
                    &detail,
                    &session_digest,
                    &aside,
                );
                let elapsed = started.elapsed().as_secs();
                match result {
                    Ok(JobOutcome::NoBug(reason)) => {
                        let msg = format!(
                            "Self-build #{id}: not a Typo bug — {}",
                            truncate_one_line(&reason, 120)
                        );
                        aside.publish_status("self-build", msg.clone(), false);
                        controller.finish_job(
                            id,
                            kind,
                            summary,
                            format!("not a bug: {}", truncate_one_line(&reason, 80)),
                            None,
                            elapsed,
                            Some(msg),
                        );
                    }
                    Ok(JobOutcome::NoChanges(note)) => {
                        let msg = format!(
                            "Self-build #{id}: finished without code changes ({})",
                            truncate_one_line(&note, 100)
                        );
                        aside.publish_status("self-build", msg.clone(), false);
                        controller.finish_job(
                            id,
                            kind,
                            summary,
                            "no changes".to_owned(),
                            None,
                            elapsed,
                            Some(msg),
                        );
                    }
                    Ok(JobOutcome::ReadyToReload {
                        staged_binary,
                        version,
                        pr_url,
                    }) => {
                        let pr_note = pr_url
                            .as_deref()
                            .map(|u| format!("PR {u}"))
                            .unwrap_or_else(|| format!("branch `{branch}`"));
                        let msg = format!(
                            "Self-build #{id}: built {version} ({pr_note}) — reloading in place at next idle prompt."
                        );
                        aside.publish_status("self-build", msg.clone(), false);
                        {
                            let mut st = controller.state.lock().unwrap();
                            st.pending_reload = Some(HotReloadRequest {
                                reason: format!("Self-build #{id} ({pr_note})"),
                                continue_prompt: None,
                                binary_path: Some(staged_binary),
                            });
                        }
                        controller.finish_job(
                            id,
                            kind,
                            summary,
                            format!("built {version}, reload queued"),
                            pr_url,
                            elapsed,
                            Some(msg),
                        );
                    }
                    Err(err) => {
                        let msg = format!(
                            "Self-build #{id} failed: {}",
                            truncate_one_line(&err.to_string(), 140)
                        );
                        aside.publish_status("self-build", msg.clone(), false);
                        controller.finish_job(
                            id,
                            kind,
                            summary,
                            format!("error: {}", truncate_one_line(&err.to_string(), 80)),
                            None,
                            elapsed,
                            Some(msg),
                        );
                    }
                }
            });
    }

    fn set_stage(&self, id: u64, stage: &str) {
        let mut st = self.state.lock().unwrap();
        if let Some(active) = st.active.as_mut()
            && active.id == id
        {
            active.stage = stage.to_owned();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_job(
        &self,
        id: u64,
        kind: IncidentKind,
        summary: String,
        outcome: String,
        pr_url: Option<String>,
        elapsed_secs: u64,
        notice: Option<String>,
    ) {
        let mut st = self.state.lock().unwrap();
        if st.active.as_ref().is_some_and(|a| a.id == id) {
            st.active = None;
        }
        st.history.push_back(CompletedJob {
            id,
            kind,
            summary,
            outcome,
            pr_url,
            elapsed_secs,
        });
        while st.history.len() > MAX_HISTORY {
            st.history.pop_front();
        }
        if let Some(notice) = notice {
            st.notices.push_back(notice);
        }
    }
}

enum JobOutcome {
    NoBug(String),
    NoChanges(String),
    ReadyToReload {
        staged_binary: PathBuf,
        version: String,
        pr_url: Option<String>,
    },
}

struct WorktreeGuard {
    repo_root: PathBuf,
    worktree_path: PathBuf,
}

impl Drop for WorktreeGuard {
    fn drop(&mut self) {
        let _ = Command::new("git")
            .args(["worktree", "remove", "--force"])
            .arg(&self.worktree_path)
            .current_dir(&self.repo_root)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = fs::remove_dir_all(&self.worktree_path);
    }
}

#[allow(clippy::too_many_arguments)]
fn run_job(
    controller: &SelfBuildController,
    id: u64,
    kind: IncidentKind,
    repo_root: &Path,
    branch: &str,
    summary: &str,
    detail: &str,
    session_digest: &str,
    aside: &AsideManager,
) -> Result<JobOutcome, Error> {
    let short_summary = truncate_one_line(summary, 70);
    controller.set_stage(id, "creating worktree");
    aside.publish_status(
        "self-build",
        format!("Self-build #{id}: preparing worktree for {} ({short_summary})...", kind.display_name()),
        true,
    );

    let state_dir = repo_root.join(".self-build");
    let wt_dir = state_dir.join(format!("wt-{id}-{}", unix_secs()));
    fs::create_dir_all(&state_dir)?;

    let base_ref = resolve_base_ref(repo_root);
    let wt_out = Command::new("git")
        .args(["worktree", "add", "-b", branch])
        .arg(&wt_dir)
        .arg(&base_ref)
        .current_dir(repo_root)
        .stdin(Stdio::null())
        .output()?;
    if !wt_out.status.success() {
        let stderr = String::from_utf8_lossy(&wt_out.stderr);
        return Err(format!("git worktree add failed: {}", stderr.trim()).into());
    }
    let _guard = WorktreeGuard {
        repo_root: repo_root.to_path_buf(),
        worktree_path: wt_dir.clone(),
    };

    controller.set_stage(id, "running Claude Code");
    aside.publish_status(
        "self-build",
        format!("Self-build #{id}: Claude Code investigating {} ({short_summary})...", kind.display_name()),
        true,
    );

    let prompt = build_claude_prompt(kind, branch, summary, detail, session_digest);
    let timeout = Duration::from_secs(
        std::env::var(ENV_TIMEOUT_SECS)
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(DEFAULT_TIMEOUT_SECS)
            .clamp(60, 3600),
    );
    let claude_output = run_claude_in_worktree(&wt_dir, id, &prompt, timeout, aside)?;

    if let Some(reason) = parse_marker(&claude_output, "NO_BUG:") {
        return Ok(JobOutcome::NoBug(reason));
    }

    let commits = count_commits(&wt_dir, &base_ref)?;
    if commits == 0 {
        let note = last_non_empty_line(&claude_output)
            .unwrap_or("Claude Code exited without committing any changes");
        return Ok(JobOutcome::NoChanges(note.to_owned()));
    }

    let pr_url = parse_marker(&claude_output, "PR_URL:").or_else(|| extract_github_pr_url(&claude_output));
    controller.set_stage(id, "building new binary");
    aside.publish_status(
        "self-build",
        format!(
            "Self-build #{id}: {commits} commit(s) ready{} — building `typo`...",
            pr_url
                .as_deref()
                .map(|u| format!(" ({u})"))
                .unwrap_or_default()
        ),
        true,
    );

    let target_dir = state_dir.join("target");
    let build_out = Command::new("cargo")
        .args(["build", "--locked", "--features", "self-build", "--bin", "typo"])
        .env("CARGO_TARGET_DIR", &target_dir)
        .current_dir(&wt_dir)
        .stdin(Stdio::null())
        .output()?;
    if !build_out.status.success() {
        let stderr = String::from_utf8_lossy(&build_out.stderr);
        let tail: String = stderr
            .lines()
            .rev()
            .take(8)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join(" | ");
        return Err(format!("cargo build failed: {tail}").into());
    }

    let exe_name = if cfg!(windows) { "typo.exe" } else { "typo" };
    let built_bin = target_dir.join("debug").join(exe_name);
    let version = verify_binary(&built_bin)?;

    let bin_dir = state_dir.join("bin");
    fs::create_dir_all(&bin_dir)?;
    let staged_bin = bin_dir.join(format!("typo-{id}-{}{}", unix_secs(), if cfg!(windows) { ".exe" } else { "" }));
    let staged_tmp = bin_dir.join(format!(".typo-{id}-{}.tmp", unix_secs()));
    fs::copy(&built_bin, &staged_tmp)?;
    fs::rename(&staged_tmp, &staged_bin)?;

    Ok(JobOutcome::ReadyToReload {
        staged_binary: staged_bin,
        version,
        pr_url,
    })
}

fn run_claude_in_worktree(
    worktree: &Path,
    id: u64,
    prompt: &str,
    timeout: Duration,
    aside: &AsideManager,
) -> Result<String, Error> {
    let mut cmd = Command::new("claude");
    cmd.args([
        "-p",
        "--output-format",
        "stream-json",
        "--verbose",
        "--permission-mode",
        "acceptEdits",
    ])
    .current_dir(worktree)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    scrub_typo_secrets(&mut cmd);
    configure_isolated_process_group(&mut cmd);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Could not launch `claude` CLI: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        let prompt_bytes = prompt.as_bytes().to_vec();
        let _ = std::thread::Builder::new()
            .name(format!("typo-self-build-stdin-{id}"))
            .spawn(move || {
                let _ = stdin.write_all(&prompt_bytes);
                let _ = stdin.flush();
            });
    }

    let stdout = child
        .stdout
        .take()
        .ok_or("Claude Code stdout pipe unavailable")?;
    let stderr = child.stderr.take();
    let stderr_handle = stderr.map(|err| {
        std::thread::spawn(move || {
            let mut buf = String::new();
            let _ = std::io::Read::read_to_string(&mut BufReader::new(err), &mut buf);
            buf
        })
    });

    let deadline = Instant::now() + timeout;
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    let mut final_text = String::new();
    let mut last_aside = Instant::now() - Duration::from_secs(10);

    loop {
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("Claude Code timed out after {}s", timeout.as_secs()).into());
        }
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if let Ok(ev) = json::parse(trimmed) {
                    if let Some(progress) = summarize_claude_event(&ev)
                        && last_aside.elapsed() >= Duration::from_secs(2)
                    {
                        aside.publish_status(
                            "self-build",
                            format!("Self-build #{id}: {progress}"),
                            true,
                        );
                        last_aside = Instant::now();
                    }
                    if let Some(text) = extract_claude_result_text(&ev) {
                        final_text = text;
                    }
                }
            }
            Err(e) => return Err(format!("Reading Claude Code output failed: {e}").into()),
        }
    }

    let status = child.wait()?;
    let stderr_text = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    if !status.success() && final_text.is_empty() {
        return Err(format!(
            "Claude Code exited with {status}: {}",
            truncate_one_line(&stderr_text, 200)
        )
        .into());
    }
    Ok(final_text)
}

fn summarize_claude_event(ev: &json::JsonValue) -> Option<String> {
    match ev["type"].as_str()? {
        "assistant" => {
            for block in ev["message"]["content"].members() {
                match block["type"].as_str() {
                    Some("tool_use") => {
                        let name = block["name"].as_str().unwrap_or("tool");
                        let target = block["input"]["file_path"]
                            .as_str()
                            .or_else(|| block["input"]["path"].as_str())
                            .or_else(|| block["input"]["command"].as_str())
                            .map(|s| truncate_one_line(s, 48));
                        return Some(match target {
                            Some(t) => format!("Claude Code -> {name} ({t})"),
                            None => format!("Claude Code -> {name}"),
                        });
                    }
                    Some("text") => {
                        let text = block["text"].as_str().unwrap_or("").trim();
                        if !text.is_empty() {
                            return Some(format!("Claude Code: {}", truncate_one_line(text, 90)));
                        }
                    }
                    _ => {}
                }
            }
            None
        }
        "result" => {
            let cost = ev["total_cost_usd"].as_f64();
            let suffix = cost.map(|c| format!(" (${c:.2})")).unwrap_or_default();
            Some(format!("Claude Code finished{suffix}"))
        }
        _ => None,
    }
}

fn extract_claude_result_text(ev: &json::JsonValue) -> Option<String> {
    if ev["type"].as_str() == Some("result")
        && let Some(text) = ev["result"].as_str()
        && !text.trim().is_empty()
    {
        return Some(text.to_owned());
    }
    if ev["type"].as_str() == Some("assistant") {
        let mut combined = String::new();
        for block in ev["message"]["content"].members() {
            if block["type"].as_str() == Some("text")
                && let Some(t) = block["text"].as_str()
            {
                if !combined.is_empty() {
                    combined.push('\n');
                }
                combined.push_str(t);
            }
        }
        if !combined.trim().is_empty() {
            return Some(combined);
        }
    }
    None
}

pub(crate) fn build_claude_prompt(
    kind: IncidentKind,
    branch: &str,
    summary: &str,
    detail: &str,
    session_digest: &str,
) -> String {
    let version = env!("CARGO_PKG_VERSION");
    let task_instructions = match kind {
        IncidentKind::Feedback => format!(
            "You are running inside an isolated git worktree of `typo` (v{version}) on branch `{branch}`.\n\
             The user submitted live `/feedback` while using `typo`.\n\n\
             ## User Feedback\n\
             {detail}\n\n\
             ## Instructions\n\
             1. Implement this feedback cleanly in `typo`, following `AGENTS.md` (`unsafe_code = \"forbid\"`, `tokio`-free, update docs/help/completions when behavior changes).\n\
             2. Add or update focused unit/integration tests covering your change and verify they pass.\n\
             3. Bump nothing unless needed; commit your changes cleanly on `{branch}`.\n\
             4. Push `{branch}` and open a PR against `main` via `gh pr create` (if `~/.config/gh-app/env` exists, prefix `gh` with `GH_TOKEN=\"$(~/.local/bin/gh-app-token)\"`).\n\
             5. End your final message with `PR_URL: <url>` (or `FIXED_LOCAL: <summary>` if push/gh is unavailable)."
        ),
        _ => format!(
            "You are running inside an isolated git worktree of `typo` (v{version}) on branch `{branch}`.\n\
             Typo's internal Self-Build Mode captured a {} during a live session.\n\n\
             ## Incident Summary\n\
             {summary}\n\n\
             ## Incident Details\n\
             {detail}\n\n\
             ## Instructions\n\
             1. Investigate whether this is a real bug in `typo` (not a transient network/provider outage, quota limit, or purely user-side issue).\n\
             2. If this is NOT a bug in `typo`, make NO code changes and end your final message with a line starting with:\n\
                NO_BUG: <concise reason>\n\
             3. If this IS a bug in `typo`, diagnose and fix the root cause following `AGENTS.md` (`unsafe_code = \"forbid\"`, `tokio`-free, update docs/help if behavior changes).\n\
             4. Add a focused regression test for the bug and verify it passes.\n\
             5. Commit your fix cleanly on `{branch}`, push it, and open a PR against `main` via `gh pr create` (if `~/.config/gh-app/env` exists, prefix `gh` with `GH_TOKEN=\"$(~/.local/bin/gh-app-token)\"`).\n\
             6. End your final message with `PR_URL: <url>` (or `FIXED_LOCAL: <summary>` if push/gh is unavailable).",
            kind.display_name()
        ),
    };

    if session_digest.trim().is_empty() {
        task_instructions
    } else {
        format!("{task_instructions}\n\n## Redacted Session Context\n{session_digest}")
    }
}

pub(crate) fn fingerprint(kind: IncidentKind, summary: &str) -> String {
    let mut normalized = String::with_capacity(summary.len().min(160));
    let mut prev_space = false;
    for ch in summary.chars().take(160) {
        if ch.is_ascii_digit() {
            if !normalized.ends_with('#') {
                normalized.push('#');
            }
            prev_space = false;
        } else if ch.is_whitespace() {
            if !prev_space {
                normalized.push(' ');
                prev_space = true;
            }
        } else {
            normalized.push(ch.to_ascii_lowercase());
            prev_space = false;
        }
    }
    format!("{}:{}", kind.label(), normalized.trim())
}

pub(crate) fn make_branch_name(kind: IncidentKind, summary: &str, id: u64) -> String {
    let slug: String = summary
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let compact: String = slug
        .split('-')
        .filter(|s| !s.is_empty())
        .take(5)
        .collect::<Vec<_>>()
        .join("-");
    let compact = if compact.is_empty() {
        "fix".to_owned()
    } else {
        compact.chars().take(32).collect()
    };
    format!("self-build/{}-{}-{id}-{}", kind.label(), compact, unix_secs())
}

pub(crate) fn parse_marker(text: &str, prefix: &str) -> Option<String> {
    text.lines()
        .rev()
        .find_map(|line| {
            let trimmed = line.trim();
            trimmed
                .strip_prefix(prefix)
                .map(|rest| rest.trim().to_owned())
                .filter(|s| !s.is_empty())
        })
}

fn extract_github_pr_url(text: &str) -> Option<String> {
    text.split_whitespace()
        .rev()
        .find(|tok| tok.starts_with("https://github.com/") && tok.contains("/pull/"))
        .map(|tok| tok.trim_end_matches(|c: char| matches!(c, '.' | ',' | ')' | ']' | ';')).to_owned())
}

fn last_non_empty_line(text: &str) -> Option<&str> {
    text.lines().rev().map(str::trim).find(|l| !l.is_empty())
}

fn resolve_base_ref(repo_root: &Path) -> String {
    let ok = Command::new("git")
        .args(["rev-parse", "--verify", "--quiet", "origin/main"])
        .current_dir(repo_root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if ok {
        "origin/main".to_owned()
    } else {
        "HEAD".to_owned()
    }
}

fn count_commits(worktree: &Path, base_ref: &str) -> Result<usize, Error> {
    let out = Command::new("git")
        .args(["rev-list", "--count", &format!("{base_ref}..HEAD")])
        .current_dir(worktree)
        .stdin(Stdio::null())
        .output()?;
    if !out.status.success() {
        return Ok(0);
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<usize>()
        .unwrap_or(0))
}

fn detect_repo_root() -> Option<PathBuf> {
    if let Ok(raw) = std::env::var(ENV_REPO) {
        let p = PathBuf::from(raw.trim());
        if p.join(".git").exists() && p.join("Cargo.toml").exists() {
            return Some(p);
        }
    }
    if let Some(manifest) = option_env!("CARGO_MANIFEST_DIR") {
        let p = PathBuf::from(manifest);
        if p.join(".git").exists() && p.join("Cargo.toml").exists() {
            return Some(p);
        }
    }
    let exe = std::env::current_exe().ok()?;
    let mut cur = exe.parent();
    while let Some(dir) = cur {
        if dir.join(".git").exists() && dir.join("Cargo.toml").exists() {
            return Some(dir.to_path_buf());
        }
        cur = dir.parent();
    }
    None
}

fn env_truthy(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

fn unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn truncate_one_line(s: &str, max_chars: usize) -> String {
    let flat: String = s
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    truncate_chars(&flat, max_chars)
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_normalizes_numbers_and_whitespace() {
        let a = fingerprint(IncidentKind::ToolError, "Subagent timed out after 120s on task 3");
        let b = fingerprint(IncidentKind::ToolError, "subagent   timed out after 45s on task 99");
        assert_eq!(a, b);
        assert!(a.starts_with("tool-error:"));
    }

    #[test]
    fn branch_name_is_valid_git_ref_slug() {
        let branch = make_branch_name(
            IncidentKind::Feedback,
            "Make Jump to latest pill clickable!",
            7,
        );
        assert!(branch.starts_with("self-build/feedback-make-jump-to-latest-pill-7-"));
        assert!(!branch.contains(' '));
        assert!(!branch.contains('!'));
    }

    #[test]
    fn parse_marker_finds_last_matching_line() {
        let text = "Checked logs.\nNO_BUG: transient 503 from upstream\n";
        assert_eq!(
            parse_marker(text, "NO_BUG:").as_deref(),
            Some("transient 503 from upstream")
        );
        let pr_text = "Opened PR\nPR_URL: https://github.com/org/typo/pull/200\n";
        assert_eq!(
            parse_marker(pr_text, "PR_URL:").as_deref(),
            Some("https://github.com/org/typo/pull/200")
        );
        assert_eq!(
            extract_github_pr_url("See https://github.com/org/typo/pull/201.").as_deref(),
            Some("https://github.com/org/typo/pull/201")
        );
    }

    #[test]
    fn prompt_includes_no_bug_contract_for_failures_and_feedback_for_feedback() {
        let p_fail = build_claude_prompt(
            IncidentKind::OperationalWarning,
            "self-build/warning-checkpoint-1-1",
            "Checkpoint skipped",
            "Checkpoint operation exceeded its time limit.",
            "[USER #1] hello",
        );
        assert!(p_fail.contains("NO_BUG:"));
        assert!(p_fail.contains("Checkpoint skipped"));
        assert!(p_fail.contains("Redacted Session Context"));

        let p_fb = build_claude_prompt(
            IncidentKind::Feedback,
            "self-build/feedback-click-2-1",
            "make jump clickable",
            "make jump clickable",
            "",
        );
        assert!(!p_fb.contains("NO_BUG:"));
        assert!(p_fb.contains("User Feedback"));
    }

    #[test]
    fn disabled_controller_ignores_failures_and_rejects_feedback() {
        let ctrl = SelfBuildController::new();
        ctrl.set_enabled(false);
        let aside = AsideManager::new(Default::default());
        assert!(!ctrl.on_failure(
            IncidentKind::TurnFailure,
            "boom",
            "boom",
            "",
            aside.clone()
        ));
        assert!(ctrl.on_feedback("add click", "", aside).is_err());
    }
}
