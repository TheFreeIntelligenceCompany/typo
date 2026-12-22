//! Official OpenCode CLI (`opencode`) driver.
//!
//! - Primary transport: `opencode acp` (delegated to `super::acp`).
//! - Fallback JSONL transport (`opencode-run`): `opencode run --format json` with
//!   `OPENCODE_CONFIG_CONTENT` private env injection of `typo mcp bus-bridge`.

use super::process::{
    configure_isolated_process_group, reap_harness_child, run_bounded_probe, scrub_typo_secrets,
    terminate_process_group,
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
                "Install OpenCode CLI (`curl -fsSL https://opencode.ai/install | bash`) and run `opencode auth login`.",
            );
        }
    };

    let auth_args = vec!["auth".to_owned(), "list".to_owned()];
    match run_bounded_probe(&spec.command, &auth_args, Duration::from_millis(2500)) {
        Ok(out) if out.success() && !out.stdout.trim().is_empty() => HarnessProbeResult {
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
        },
        Ok(_) => HarnessProbeResult {
            id: spec.id.clone(),
            display_name: spec.display_name.clone(),
            protocol: spec.protocol.as_str().to_owned(),
            command: spec.command.clone(),
            installed: true,
            version: Some(first_line(&ver)),
            auth: HarnessAuthState::LoginRequired,
            auth_detail: "no providers logged in".to_owned(),
            enabled: spec.enabled,
            login_hint: spec.login_hint(),
        },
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

/// Run OpenCode in JSONL mode (`opencode run --format json`) with private env
/// config injection (`OPENCODE_CONFIG_CONTENT`).
pub(crate) fn run_jsonl(
    spec: &HarnessSpec,
    ctx: &HarnessLaunchContext,
    cancel: &Cancellation,
    on_pid: &dyn Fn(u32),
    on_event: &dyn Fn(HarnessEvent),
) -> Result<String, Error> {
    if ctx.spec.read_only || super::only_reads(&spec.permission_mode) {
        return Err("`opencode-run` cannot be limited to reading. Use the `opencode` harness for a read-only agent.".into());
    }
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
    let inline_cfg = object! {
        mcp: {
            typo_bus: {
                "type": "local",
                command: [ctx.typo_exe.to_string_lossy().into_owned(), "mcp", "bus-bridge"],
                enabled: true,
                environment: env_obj,
            }
        }
    };

    let mut cmd = Command::new(&spec.command);
    cmd.current_dir(&ctx.spec.cwd);
    cmd.arg("run").arg("--format").arg("json");
    let model = ctx
        .explicit_model
        .as_deref()
        .or(spec.default_model.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(m) = model {
        cmd.arg("-m").arg(m);
    }

    scrub_typo_secrets(&mut cmd);
    cmd.env("OPENCODE_CONFIG_CONTENT", inline_cfg.dump());
    super::limit_opencode(&mut cmd, spec, ctx);
    configure_isolated_process_group(&mut cmd);
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|e| {
        format!(
            "Failed to launch OpenCode harness (`{}`): {e}. Run `/provider harnesses` to check installation.",
            spec.command
        )
    })?;
    let pid = child.id();
    on_pid(pid);

    if let Some(mut stdin) = child.stdin.take() {
        let full_prompt = format!(
            "<typo_orchestration>\n{}\n</typo_orchestration>\n\n{}",
            ctx.orchestration_prompt, ctx.spec.task
        );
        let _ = stdin.write_all(full_prompt.as_bytes());
        let _ = stdin.flush();
    }

    let stdout = child.stdout.take().ok_or("missing opencode stdout")?;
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
        .name(format!("typo-oc-wd-{}", ctx.spec.id))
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
    let mut final_text = String::new();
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
        parse_opencode_event(&ev, &mut final_text, &mut turn_error, on_event);
    }

    done_flag.store(true, Ordering::Relaxed);
    reap_harness_child(&mut child, pid);
    if let Some(w) = watchdog {
        let _ = w.join();
    }
    if let Some(t) = stderr_thread {
        let _ = t.join();
    }

    if cancel.aborted() {
        return Err("Operation aborted".into());
    }
    if timed_out.load(Ordering::Relaxed) {
        return Err(format!("OpenCode harness timed out after {}s", ctx.spec.timeout_secs).into());
    }
    if let Some(err) = turn_error {
        return Err(err.into());
    }
    if final_text.is_empty() {
        let stderr = stderr_buf.lock().unwrap().trim().to_owned();
        if !stderr.is_empty() {
            return Err(format!("OpenCode exited without output: {stderr}").into());
        }
    }
    Ok(final_text)
}

pub(crate) fn parse_opencode_event(
    ev: &Value,
    final_text: &mut String,
    turn_error: &mut Option<String>,
    on_event: &dyn Fn(HarnessEvent),
) {
    match ev["type"].as_str() {
        Some("text") => {
            if let Some(t) = ev["part"]["text"].as_str().or_else(|| ev["text"].as_str())
                && !t.is_empty()
            {
                final_text.push_str(t);
                on_event(HarnessEvent::TextDelta(t.to_owned()));
            }
        }
        Some("tool_use") => {
            let part = &ev["part"];
            let call_id = part["callID"].as_str().unwrap_or("").to_owned();
            let name = part["tool"].as_str().unwrap_or("tool").to_owned();
            let status = part["state"]["status"].as_str().unwrap_or("running");
            match status {
                "completed" => on_event(HarnessEvent::ToolEnd {
                    call_id,
                    name,
                    is_error: false,
                }),
                "error" | "failed" => on_event(HarnessEvent::ToolEnd {
                    call_id,
                    name,
                    is_error: true,
                }),
                _ => on_event(HarnessEvent::ToolStart {
                    call_id,
                    name,
                    summary: String::new(),
                }),
            }
        }
        Some("step_finish") => {
            let part = &ev["part"];
            let tok = &part["tokens"];
            let input = tok["input"].as_u64().unwrap_or(0);
            let output = tok["output"].as_u64().unwrap_or(0);
            let cost = part["cost"].as_f64().unwrap_or(0.0);
            if input + output > 0 || cost > 0.0 {
                on_event(HarnessEvent::Usage {
                    input,
                    output,
                    total: input + output,
                    cost,
                });
            }
        }
        Some("error") => {
            let msg = ev["error"]["message"]
                .as_str()
                .or_else(|| ev["message"].as_str())
                .unwrap_or("OpenCode error")
                .to_owned();
            *turn_error = Some(msg);
        }
        _ => {}
    }
}

fn first_line(s: &str) -> String {
    s.lines().next().unwrap_or("").trim().to_owned()
}
