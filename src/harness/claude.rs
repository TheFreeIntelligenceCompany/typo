//! Official Claude Code CLI (`claude`) streaming driver.
//!
//! Uses `claude -p --output-format stream-json --verbose --include-partial-messages`
//! with a `0600` RAII temp `--mcp-config` injecting `typo mcp bus-bridge` so
//! Claude Code runs using the user's official Claude subscription while speaking
//! directly on Typo's authenticated Tree Bus.

use super::process::{
    PrivateTempFile, configure_isolated_process_group, reap_harness_child, run_bounded_probe,
    scrub_typo_secrets, terminate_process_group,
};
use super::{
    HarnessAuthState, HarnessEvent, HarnessLaunchContext, HarnessProbeResult, HarnessSpec,
};
use crate::Error;
use crate::bus::{ENV_BUS_SOCKET, ENV_BUS_TOKEN};
use crate::subagent::Cancellation;
use json::{JsonValue as Value, object};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub fn probe(spec: &HarnessSpec) -> HarnessProbeResult {
    let ver_args = if spec.version_args.is_empty() {
        vec!["--version".to_owned()]
    } else {
        spec.version_args.clone()
    };
    let ver = match run_bounded_probe(&spec.command, &ver_args, Duration::from_millis(2500)) {
        Ok(out) if out.success() && !out.stdout.is_empty() => out.stdout,
        _ => {
            return HarnessProbeResult::not_installed(
                spec,
                "Install Claude Code CLI (`npm i -g @anthropic-ai/claude-code`) and run `claude auth login`.",
            );
        }
    };

    // Official documented auth check: `claude auth status --json` (fallback: `claude auth status`).
    let auth_args = vec!["auth".to_owned(), "status".to_owned(), "--json".to_owned()];
    match run_bounded_probe(&spec.command, &auth_args, Duration::from_millis(2500)) {
        Ok(out) => {
            if let Ok(parsed) = json::parse(&out.stdout) {
                let logged_in = parsed["loggedIn"].as_bool().unwrap_or(out.success());
                if logged_in {
                    let method = parsed["authMethod"]
                        .as_str()
                        .or_else(|| parsed["subscriptionType"].as_str())
                        .unwrap_or("claude.ai");
                    return HarnessProbeResult {
                        id: spec.id.clone(),
                        display_name: spec.display_name.clone(),
                        protocol: spec.protocol.as_str().to_owned(),
                        command: spec.command.clone(),
                        installed: true,
                        version: Some(first_line(&ver)),
                        auth: HarnessAuthState::Ready,
                        auth_detail: method.to_owned(),
                        enabled: spec.enabled,
                        login_hint: spec.login_hint(),
                    };
                }
                return HarnessProbeResult {
                    id: spec.id.clone(),
                    display_name: spec.display_name.clone(),
                    protocol: spec.protocol.as_str().to_owned(),
                    command: spec.command.clone(),
                    installed: true,
                    version: Some(first_line(&ver)),
                    auth: HarnessAuthState::LoginRequired,
                    auth_detail: "not logged in".to_owned(),
                    enabled: spec.enabled,
                    login_hint: spec.login_hint(),
                };
            }
            if out.success() {
                return HarnessProbeResult {
                    id: spec.id.clone(),
                    display_name: spec.display_name.clone(),
                    protocol: spec.protocol.as_str().to_owned(),
                    command: spec.command.clone(),
                    installed: true,
                    version: Some(first_line(&ver)),
                    auth: HarnessAuthState::Ready,
                    auth_detail: first_line(&out.stdout),
                    enabled: spec.enabled,
                    login_hint: spec.login_hint(),
                };
            }
            HarnessProbeResult {
                id: spec.id.clone(),
                display_name: spec.display_name.clone(),
                protocol: spec.protocol.as_str().to_owned(),
                command: spec.command.clone(),
                installed: true,
                version: Some(first_line(&ver)),
                auth: HarnessAuthState::LoginRequired,
                auth_detail: first_line(if !out.stderr.is_empty() {
                    &out.stderr
                } else {
                    "login required"
                }),
                enabled: spec.enabled,
                login_hint: spec.login_hint(),
            }
        }
        Err(_) => HarnessProbeResult {
            id: spec.id.clone(),
            display_name: spec.display_name.clone(),
            protocol: spec.protocol.as_str().to_owned(),
            command: spec.command.clone(),
            installed: true,
            version: Some(first_line(&ver)),
            auth: HarnessAuthState::Unknown,
            auth_detail: "auth status unavailable".to_owned(),
            enabled: spec.enabled,
            login_hint: spec.login_hint(),
        },
    }
}

pub(crate) fn run(
    spec: &HarnessSpec,
    ctx: &HarnessLaunchContext,
    cancel: &Cancellation,
    on_pid: &dyn Fn(u32),
    on_event: &dyn Fn(HarnessEvent),
) -> Result<String, Error> {
    let mut env_obj = object! {
        TYPO_SUBAGENT_ID: ctx.spec.id.as_str(),
        TYPO_SUBAGENT_HANDLE: ctx.spec.handle.as_str(),
        TYPO_SUBAGENT_ROLE: ctx.spec.role.as_str(),
        TYPO_SUBAGENT_DEPTH: ctx.spec.depth.to_string(),
        TYPO_SESSION_ID: ctx.session_id.as_str(),
        TYPO_HARNESS_NAME: ctx.harness_id.as_str(),
        TYPO_SUBAGENT_MODEL: ctx.spec.model.as_str(),
    };
    env_obj[ENV_BUS_SOCKET] = ctx.bus_socket.to_string_lossy().into_owned().into();
    env_obj[ENV_BUS_TOKEN] = ctx.bus_token.as_str().into();
    let mcp_cfg = object! {
        mcpServers: {
            typo_bus: {
                command: ctx.typo_exe.to_string_lossy().into_owned(),
                args: ["mcp", "bus-bridge"],
                env: env_obj,
            }
        }
    };
    let mcp_file = PrivateTempFile::create(
        &format!("claude-mcp-{}", ctx.spec.id),
        "json",
        mcp_cfg.dump().as_bytes(),
    )?;

    let mut cmd = Command::new(&spec.command);
    cmd.current_dir(&ctx.spec.cwd);
    for a in &spec.args {
        cmd.arg(a);
    }
    cmd.arg("-p")
        .arg("--output-format")
        .arg("stream-json")
        .arg("--verbose")
        .arg("--include-partial-messages")
        .arg("--mcp-config")
        .arg(mcp_file.path())
        .arg("--append-system-prompt")
        .arg(&ctx.orchestration_prompt);

    if spec.strict_mcp_config {
        cmd.arg("--strict-mcp-config");
    }
    // `-p` skips Claude Code's own trust question, and project settings can run commands.
    if !ctx.project_trusted && has_project_settings(&ctx.spec.cwd) {
        cmd.arg("--setting-sources").arg("user");
    }

    let model = ctx
        .explicit_model
        .as_deref()
        .or(spec.default_model.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(m) = model {
        cmd.arg("--model").arg(m);
    }
    if let Some(max_turns) = ctx.spec.max_turns {
        cmd.arg("--max-turns").arg(max_turns.to_string());
    }
    if ctx.spec.read_only {
        cmd.arg("--permission-mode")
            .arg("plan")
            .arg("--disallowedTools")
            .arg("Edit")
            .arg("Write")
            .arg("NotebookEdit")
            .arg("Bash");
    } else if ctx.unrestricted(spec) {
        cmd.arg("--dangerously-skip-permissions");
    } else {
        let perm = match spec.permission_mode.as_str() {
            mode if super::only_reads(mode) => "plan",
            "default" => "default",
            _ => "acceptEdits",
        };
        cmd.arg("--permission-mode").arg(perm);
    }

    scrub_typo_secrets(&mut cmd);
    configure_isolated_process_group(&mut cmd);
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|e| {
        format!(
            "Failed to launch Claude Code harness (`{}`): {e}. Run `/provider harnesses` to check installation.",
            spec.command
        )
    })?;
    let pid = child.id();
    on_pid(pid);

    // Deliver task prompt over stdin (never argv) and close stdin cleanly.
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(ctx.spec.task.as_bytes());
        let _ = stdin.flush();
    }

    let stdout = child.stdout.take().ok_or("missing claude stdout")?;
    let stderr_buf = Arc::new(Mutex::new(String::new()));
    let stderr_buf_t = stderr_buf.clone();
    let stderr_thread = child.stderr.take().map(|err_pipe| {
        std::thread::spawn(move || {
            let mut reader = BufReader::new(err_pipe);
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 0 {
                let mut g = stderr_buf_t.lock().unwrap();
                if g.len() < 8192 {
                    g.push_str(&line);
                }
                line.clear();
            }
        })
    });

    let done_flag = Arc::new(AtomicBool::new(false));
    let timed_out = Arc::new(AtomicBool::new(false));
    let wd_done = done_flag.clone();
    let wd_timed_out = timed_out.clone();
    let wd_cancel = cancel.clone();
    let deadline = Instant::now() + Duration::from_secs(ctx.spec.timeout_secs);
    let watchdog = std::thread::Builder::new()
        .name(format!("typo-claude-wd-{}", ctx.spec.id))
        .spawn(move || {
            while !wd_done.load(Ordering::Relaxed) {
                let expired = Instant::now() >= deadline;
                if wd_cancel.aborted() || expired {
                    if expired {
                        wd_timed_out.store(true, Ordering::Relaxed);
                    }
                    terminate_process_group(pid, Duration::from_millis(1200));
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        })
        .ok();

    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    let mut streamed_text = String::new();
    let mut final_result_text = String::new();
    let mut turn_error: Option<String> = None;

    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(ev) = json::parse(trimmed) else {
            continue;
        };
        parse_claude_event(
            &ev,
            &mut streamed_text,
            &mut final_result_text,
            &mut turn_error,
            on_event,
        );
    }

    done_flag.store(true, Ordering::Relaxed);
    reap_harness_child(&mut child, pid);
    if let Some(w) = watchdog {
        let _ = w.join();
    }
    if let Some(t) = stderr_thread {
        let _ = t.join();
    }
    drop(mcp_file);

    if cancel.aborted() {
        return Err("Operation aborted".into());
    }
    if timed_out.load(Ordering::Relaxed) {
        return Err(format!("Claude Code harness timed out after {}s", ctx.spec.timeout_secs).into());
    }
    if let Some(err) = turn_error {
        let env_key = std::env::var("ANTHROPIC_API_KEY").is_ok_and(|k| !k.is_empty());
        return Err(explain_error(err, env_key).into());
    }
    let output = if !final_result_text.is_empty() {
        final_result_text
    } else {
        streamed_text
    };
    if output.is_empty() {
        let stderr = stderr_buf.lock().unwrap().trim().to_owned();
        if !stderr.is_empty() {
            return Err(format!("Claude Code exited without output: {stderr}").into());
        }
    }
    Ok(output)
}

/// Claude settings files at or above `cwd`, other than the user's own in the home folder.
fn has_project_settings(cwd: &std::path::Path) -> bool {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    cwd.ancestors()
        .filter(|dir| home.as_deref() != Some(*dir))
        .any(|dir| dir.join(".claude/settings.json").is_file() || dir.join(".claude/settings.local.json").is_file())
}

pub(crate) fn parse_claude_event(
    ev: &Value,
    streamed_text: &mut String,
    final_result_text: &mut String,
    turn_error: &mut Option<String>,
    on_event: &dyn Fn(HarnessEvent),
) {
    match ev["type"].as_str() {
        Some("system") => {
            if let Some(model) = ev["model"].as_str().filter(|s| !s.is_empty()) {
                on_event(HarnessEvent::ResolvedModel(model.to_owned()));
            }
            if ev["mcp_server_errors"].is_array() && !ev["mcp_server_errors"].is_empty() {
                on_event(HarnessEvent::Diagnostic(format!(
                    "MCP server warnings: {}",
                    ev["mcp_server_errors"].dump()
                )));
            }
        }
        Some("stream_event") => {
            let inner = &ev["event"];
            if inner["type"] == "content_block_delta" {
                let delta = &inner["delta"];
                match delta["type"].as_str() {
                    Some("text_delta") => {
                        if let Some(t) = delta["text"].as_str()
                            && !t.is_empty()
                        {
                            streamed_text.push_str(t);
                            on_event(HarnessEvent::TextDelta(t.to_owned()));
                        }
                    }
                    Some("thinking_delta") => {
                        on_event(HarnessEvent::ThinkingDelta);
                    }
                    _ => {}
                }
            }
        }
        Some("assistant") => {
            let msg = &ev["message"];
            for block in msg["content"].members() {
                match block["type"].as_str() {
                    Some("tool_use") => {
                        let call_id = block["id"].as_str().unwrap_or("").to_owned();
                        let name = block["name"].as_str().unwrap_or("tool").to_owned();
                        let summary = summarize_input(&block["input"]);
                        on_event(HarnessEvent::ToolStart {
                            call_id,
                            name,
                            summary,
                        });
                    }
                    Some("text") => {
                        if streamed_text.is_empty()
                            && let Some(t) = block["text"].as_str()
                            && !t.is_empty()
                        {
                            streamed_text.push_str(t);
                            on_event(HarnessEvent::TextDelta(t.to_owned()));
                        }
                    }
                    _ => {}
                }
            }
        }
        Some("user") => {
            for block in ev["message"]["content"].members() {
                if block["type"] == "tool_result" {
                    let call_id = block["tool_use_id"].as_str().unwrap_or("").to_owned();
                    let is_error = block["is_error"] == true;
                    on_event(HarnessEvent::ToolEnd {
                        call_id,
                        name: String::new(),
                        is_error,
                    });
                }
            }
        }
        Some("result") => {
            let u = &ev["usage"];
            let input = u["input_tokens"].as_u64().unwrap_or(0)
                + u["cache_read_input_tokens"].as_u64().unwrap_or(0)
                + u["cache_creation_input_tokens"].as_u64().unwrap_or(0);
            let output = u["output_tokens"].as_u64().unwrap_or(0);
            let total = input + output;
            let cost = ev["total_cost_usd"].as_f64().unwrap_or(0.0);
            if total > 0 || cost > 0.0 {
                on_event(HarnessEvent::Usage {
                    input,
                    output,
                    total,
                    cost,
                });
            }
            if ev["is_error"] == true {
                let err = ev["result"]
                    .as_str()
                    .or_else(|| ev["error"].as_str())
                    .unwrap_or("Claude Code returned an error")
                    .to_owned();
                *turn_error = Some(err);
            } else if let Some(res) = ev["result"].as_str()
                && !res.is_empty()
            {
                *final_result_text = res.to_owned();
            }
        }
        _ => {}
    }
}

/// Claude Code prefers an `ANTHROPIC_API_KEY` from the environment over the
/// user's subscription, and its own error does not name the variable.
fn explain_error(err: String, env_key: bool) -> String {
    let lower = err.to_ascii_lowercase();
    if env_key && (lower.contains("api key") || lower.contains("credit balance")) {
        return format!(
            "{err}\nClaude Code used the ANTHROPIC_API_KEY set in this terminal instead of your Claude sign-in. To use your Claude subscription, quit Typo, run `unset ANTHROPIC_API_KEY` and start Typo again."
        );
    }
    err
}

fn summarize_input(input: &Value) -> String {
    for key in ["file_path", "path", "command", "pattern", "to", "topic", "query"] {
        if let Some(s) = input[key].as_str().map(str::trim).filter(|s| !s.is_empty()) {
            let first = s.lines().next().unwrap_or("");
            let mut out: String = first.chars().take(60).collect();
            if first.chars().count() > 60 {
                out.push('…');
            }
            return out;
        }
    }
    String::new()
}

fn first_line(s: &str) -> String {
    s.lines().next().unwrap_or("").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::explain_error;

    #[test]
    fn key_errors_name_the_environment_variable_that_caused_them() {
        let real = "Invalid API key · Fix external API key";
        assert!(explain_error(real.into(), true).contains("unset ANTHROPIC_API_KEY"));
        assert_eq!(explain_error(real.into(), false), real);
        assert_eq!(explain_error("Overloaded".into(), true), "Overloaded");
    }
}
