//! Official OpenAI Codex CLI (`codex`) streaming driver.
//!
//! Uses `codex exec --json --ephemeral --skip-git-repo-check --sandbox <mode> -`
//! with `-c mcp_servers.typo_bus.env_vars=[...]` and private `Command::env(...)`
//! so ZERO secrets appear in CLI argv and ZERO temp files are written to disk.

use super::process::{
    ErrorOutput, next_line, unfinished,
    apply_bus_bridge_env, configure_isolated_process_group, feed_stdin, finish_harness_child, Watchdog, run_bounded_probe,
    scrub_typo_secrets,
};
use super::{
    HarnessAuthState, HarnessEvent, HarnessLaunchContext, HarnessProbeResult, HarnessSpec,
};
use crate::Error;
use crate::subagent::Cancellation;
use json::JsonValue as Value;
use std::io::BufReader;
use std::process::{Command, Stdio};
use std::time::Duration;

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
                "Install OpenAI Codex CLI (`npm i -g @openai/codex`) and run `codex login`.",
            );
        }
    };

    let auth_args = vec!["login".to_owned(), "status".to_owned()];
    match run_bounded_probe(&spec.command, &auth_args, Duration::from_millis(2500)) {
        Ok(out) if out.success() => HarnessProbeResult {
            id: spec.id.clone(),
            display_name: spec.display_name.clone(),
            protocol: spec.protocol.as_str().to_owned(),
            command: spec.command.clone(),
            installed: true,
            version: Some(first_line(&ver)),
            auth: HarnessAuthState::Ready,
            auth_detail: {
                let line = first_line(if !out.stdout.is_empty() {
                    &out.stdout
                } else {
                    &out.stderr
                });
                if line.is_empty() {
                    "logged in".to_owned()
                } else {
                    line
                }
            },
            enabled: spec.enabled,
            login_hint: spec.login_hint(),
        },
        Ok(out) => HarnessProbeResult {
            id: spec.id.clone(),
            display_name: spec.display_name.clone(),
            protocol: spec.protocol.as_str().to_owned(),
            command: spec.command.clone(),
            installed: true,
            version: Some(first_line(&ver)),
            auth: HarnessAuthState::LoginRequired,
            auth_detail: {
                let line = first_line(if !out.stderr.is_empty() {
                    &out.stderr
                } else {
                    &out.stdout
                });
                if line.is_empty() {
                    "login required".to_owned()
                } else {
                    line
                }
            },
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

pub(crate) fn run(
    spec: &HarnessSpec,
    ctx: &HarnessLaunchContext,
    cancel: &Cancellation,
    on_pid: &dyn Fn(u32),
    on_event: &dyn Fn(HarnessEvent),
) -> Result<String, Error> {
    let mut cmd = Command::new(&spec.command);
    cmd.current_dir(&ctx.spec.cwd);
    for a in &spec.args {
        cmd.arg(a);
    }
    let sandbox = if ctx.spec.read_only
        || super::only_reads(&spec.permission_mode)
    {
        "read-only"
    } else if ctx.unrestricted(spec) {
        "danger-full-access"
    } else {
        "workspace-write"
    };
    let typo_exe_toml = toml_quote(&ctx.typo_exe.to_string_lossy());
    cmd.arg("exec")
        .arg("--json")
        .arg("-C")
        .arg(&ctx.spec.cwd)
        .arg("--ephemeral")
        .arg("--skip-git-repo-check")
        .arg("--sandbox")
        .arg(sandbox)
        .arg("-c")
        .arg(format!("mcp_servers.typo_bus.command={typo_exe_toml}"))
        .arg("-c")
        .arg(r#"mcp_servers.typo_bus.args=["mcp","bus-bridge"]"#)
        .arg("-c")
        .arg("mcp_servers.typo_bus.enabled=true")
        .arg("-c")
        .arg(r#"mcp_servers.typo_bus.env_vars=["TYPO_BUS_SOCKET","TYPO_BUS_TOKEN","TYPO_SUBAGENT_ID","TYPO_SUBAGENT_HANDLE","TYPO_SUBAGENT_ROLE","TYPO_SUBAGENT_DEPTH","TYPO_SESSION_ID","TYPO_HARNESS_NAME","TYPO_SUBAGENT_MODEL"]"#);

    let model = ctx
        .explicit_model
        .as_deref()
        .or(spec.default_model.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(m) = model {
        cmd.arg("-m").arg(m);
    }
    if let Some(thinking) = ctx.spec.thinking.as_deref()
        && matches!(thinking, "low" | "medium" | "high" | "xhigh")
    {
        cmd.arg("-c")
            .arg(format!("model_reasoning_effort={}", toml_quote(thinking)));
    }
    cmd.arg("-");

    scrub_typo_secrets(&mut cmd);
    apply_bus_bridge_env(&mut cmd, ctx);
    configure_isolated_process_group(&mut cmd);
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|e| {
        format!(
            "Failed to launch OpenAI Codex harness (`{}`): {e}. Run `/provider harnesses` to check installation.",
            spec.command
        )
    })?;
    let pid = child.id();
    on_pid(pid);

    // Pipe orchestration context + task over stdin and close stdin cleanly.
    if let Some(stdin) = child.stdin.take() {
        let full_prompt = format!(
            "<typo_orchestration>\n{}\n</typo_orchestration>\n\n{}",
            ctx.orchestration_prompt, ctx.spec.task
        );
        feed_stdin(stdin, full_prompt);
    }

    let stdout = child.stdout.take().ok_or("missing codex stdout")?;
    let (errors, stderr_thread) = ErrorOutput::drain(child.stderr.take());

    let mut watchdog = Watchdog::start(pid, cancel, Duration::from_secs(ctx.spec.timeout_secs));

    let mut reader = BufReader::new(watchdog.output(stdout));
    let mut line = String::new();
    let mut final_text = String::new();
    let mut turn_error: Option<String> = None;

    let mut read_error = None;
    let mut completed = false;
    loop {
        match next_line(&mut reader, &mut line) {
            Ok(true) => {}
            Ok(false) => break,
            Err(error) => {
                read_error = Some(error);
                break;
            }
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(ev) = json::parse(trimmed) else {
            continue;
        };
        completed |= ev["type"] == "turn.completed";
        parse_codex_event(&ev, &mut final_text, &mut turn_error, on_event);
    }

    let timed_out = watchdog.finish();
    let status = finish_harness_child(&mut child, pid, stderr_thread);

    if cancel.aborted() {
        return Err("Operation aborted".into());
    }
    if timed_out {
        return Err(format!("OpenAI Codex harness timed out after {}s", ctx.spec.timeout_secs).into());
    }
    if let Some(error) = read_error {
        return Err(format!("Could not read the output of the OpenAI Codex harness (`{}`): {error}. Run the task again.", spec.command).into());
    }
    if let Some(err) = turn_error {
        return Err(err.into());
    }
    if !completed {
        return Err(unfinished("OpenAI Codex", status, &errors.text(), &final_text).into());
    }
    if final_text.is_empty() {
        let stderr = errors.text();
        if !stderr.is_empty() {
            return Err(format!("OpenAI Codex exited without output: {stderr}").into());
        }
    }
    Ok(final_text)
}

pub(crate) fn parse_codex_event(
    ev: &Value,
    final_text: &mut String,
    turn_error: &mut Option<String>,
    on_event: &dyn Fn(HarnessEvent),
) {
    match ev["type"].as_str() {
        Some("item.started") => {
            let item = &ev["item"];
            let call_id = item["id"].as_str().unwrap_or("").to_owned();
            match item["type"].as_str() {
                Some("reasoning") => on_event(HarnessEvent::ThinkingDelta),
                Some("command_execution") => {
                    let cmd = item["command"].as_str().unwrap_or("").to_owned();
                    on_event(HarnessEvent::ToolStart {
                        call_id,
                        name: "bash".to_owned(),
                        summary: clip(&cmd, 60),
                    });
                }
                Some("mcp_tool_call") => {
                    let name = item["tool"]
                        .as_str()
                        .or_else(|| item["name"].as_str())
                        .unwrap_or("mcp")
                        .to_owned();
                    let server = item["server"].as_str().unwrap_or("");
                    let label = if server.is_empty() {
                        name
                    } else {
                        format!("{server}/{name}")
                    };
                    on_event(HarnessEvent::ToolStart {
                        call_id,
                        name: label,
                        summary: String::new(),
                    });
                }
                Some("file_change") => {
                    on_event(HarnessEvent::ToolStart {
                        call_id,
                        name: "edit".to_owned(),
                        summary: item["path"].as_str().unwrap_or("").to_owned(),
                    });
                }
                _ => {}
            }
        }
        Some("item.updated") => {
            let item = &ev["item"];
            if item["type"] == "reasoning" {
                on_event(HarnessEvent::ThinkingDelta);
            } else if item["type"] == "agent_message"
                && let Some(delta) = item["delta"].as_str()
                && !delta.is_empty()
            {
                on_event(HarnessEvent::TextDelta(delta.to_owned()));
            }
        }
        Some("item.completed") => {
            let item = &ev["item"];
            let call_id = item["id"].as_str().unwrap_or("").to_owned();
            match item["type"].as_str() {
                Some("agent_message") => {
                    if let Some(text) = item["text"].as_str()
                        && !text.is_empty()
                    {
                        if !final_text.is_empty() {
                            final_text.push('\n');
                        }
                        final_text.push_str(text);
                        on_event(HarnessEvent::TextDelta(text.to_owned()));
                    }
                }
                Some("command_execution") => {
                    let is_error = item["exit_code"].as_i32().is_some_and(|c| c != 0)
                        || item["status"] == "failed";
                    on_event(HarnessEvent::ToolEnd {
                        call_id,
                        name: "bash".to_owned(),
                        is_error,
                    });
                }
                Some("mcp_tool_call") => {
                    let is_error = item["status"] == "failed" || !item["error"].is_null();
                    on_event(HarnessEvent::ToolEnd {
                        call_id,
                        name: item["tool"].as_str().unwrap_or("mcp").to_owned(),
                        is_error,
                    });
                }
                Some("file_change") => {
                    let is_error = item["status"] == "failed";
                    on_event(HarnessEvent::ToolEnd {
                        call_id,
                        name: "edit".to_owned(),
                        is_error,
                    });
                }
                _ => {}
            }
        }
        Some("turn.completed") => {
            // An `error` before this was one Codex recovered from, such as a reconnect.
            *turn_error = None;
            let u = &ev["usage"];
            if u.is_object() {
                let input = u["input_tokens"].as_u64().unwrap_or(0);
                let output = u["output_tokens"].as_u64().unwrap_or(0);
                on_event(HarnessEvent::Usage {
                    input,
                    output,
                    total: input + output,
                    cost: 0.0,
                });
            }
        }
        Some("turn.failed") => {
            let msg = ev["error"]["message"]
                .as_str()
                .or_else(|| ev["message"].as_str())
                .unwrap_or("Codex turn failed")
                .to_owned();
            *turn_error = Some(msg);
        }
        Some("error") => {
            if let Some(msg) = ev["message"].as_str().filter(|s| !s.is_empty()) {
                *turn_error = Some(msg.to_owned());
            }
        }
        _ => {}
    }
}

fn toml_quote(s: &str) -> String {
    let escaped = s.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

fn clip(s: &str, max: usize) -> String {
    let first = s.lines().next().unwrap_or("").trim();
    let mut out: String = first.chars().take(max).collect();
    if first.chars().count() > max {
        out.push('…');
    }
    out
}

fn first_line(s: &str) -> String {
    s.lines().next().unwrap_or("").trim().to_owned()
}
