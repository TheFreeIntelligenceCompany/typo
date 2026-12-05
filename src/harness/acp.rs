//! Generic Agent Client Protocol (ACP, JSON-RPC 2.0 over stdio) driver.
//!
//! Powers official ACP-compliant CLIs with zero temp files and zero argv secrets:
//! - OpenCode (`opencode acp`)
//! - Gemini CLI (`gemini --experimental-acp` / `--acp`, recommended with `GEMINI_API_KEY` / Vertex AI)
//! - Any user-configured custom ACP harness in `harnesses.json`
//!
//! Note: Typo intentionally omits Google Antigravity (`agy acp`) because Section 6
//! of the Google Antigravity Additional Terms of Service prohibits accessing the
//! service through third-party software or harnesses.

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
                &format!(
                    "Install `{}` on PATH and sign in with `{}`.",
                    spec.command,
                    spec.login_hint()
                ),
            );
        }
    };

    // If the harness specifies an explicit auth-check command (e.g. `opencode auth list`),
    // run it; otherwise `--version` exit 0 marks it installed & ready via ACP.
    if !spec.auth_check_args.is_empty() {
        if let Ok(out) = run_bounded_probe(
            &spec.command,
            &spec.auth_check_args,
            Duration::from_millis(2500),
        ) {
            if out.success() {
                let detail = first_line(&out.stdout);
                return HarnessProbeResult {
                    id: spec.id.clone(),
                    display_name: spec.display_name.clone(),
                    protocol: spec.protocol.as_str().to_owned(),
                    command: spec.command.clone(),
                    installed: true,
                    version: Some(first_line(&ver)),
                    auth: HarnessAuthState::Ready,
                    auth_detail: if detail.is_empty() {
                        "ACP ready".to_owned()
                    } else {
                        detail
                    },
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
                auth_detail: first_line(if !out.stderr.is_empty() {
                    &out.stderr
                } else {
                    "login required"
                }),
                enabled: spec.enabled,
                login_hint: spec.login_hint(),
            };
        }
    }

    HarnessProbeResult {
        id: spec.id.clone(),
        display_name: spec.display_name.clone(),
        protocol: spec.protocol.as_str().to_owned(),
        command: spec.command.clone(),
        installed: true,
        version: Some(first_line(&ver)),
        auth: HarnessAuthState::Ready,
        auth_detail: "ACP ready".to_owned(),
        enabled: spec.enabled,
        login_hint: spec.login_hint(),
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

    scrub_typo_secrets(&mut cmd);
    configure_isolated_process_group(&mut cmd);
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|e| {
        format!(
            "Failed to launch ACP harness `{}` (`{}`): {e}. Run `/provider harnesses` to verify installation.",
            spec.id, spec.command
        )
    })?;
    let pid = child.id();
    on_pid(pid);

    let stdin = Arc::new(Mutex::new(child.stdin.take()));
    let stdout = child.stdout.take().ok_or("missing ACP stdout")?;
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

    let session_id_holder: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let done_flag = Arc::new(AtomicBool::new(false));
    let timed_out = Arc::new(AtomicBool::new(false));
    let wd_done = done_flag.clone();
    let wd_timed_out = timed_out.clone();
    let wd_cancel = cancel.clone();
    let wd_stdin = stdin.clone();
    let wd_sid = session_id_holder.clone();
    let deadline = Instant::now() + Duration::from_secs(ctx.spec.timeout_secs);
    let watchdog = std::thread::Builder::new()
        .name(format!("typo-acp-wd-{}", ctx.spec.id))
        .spawn(move || {
            while !wd_done.load(Ordering::Relaxed) {
                let expired = Instant::now() >= deadline;
                if wd_cancel.aborted() || expired {
                    if expired {
                        wd_timed_out.store(true, Ordering::Relaxed);
                    }
                    // Send protocol-native `session/cancel` first, then close stdin, then reap PGID.
                    if let Some(sid) = wd_sid.lock().unwrap().clone() {
                        let cancel_note = object! {
                            jsonrpc: "2.0",
                            method: "session/cancel",
                            params: { sessionId: sid.as_str() }
                        };
                        if let Ok(mut g) = wd_stdin.lock()
                            && let Some(w) = g.as_mut()
                        {
                            let _ = writeln!(w, "{}", cancel_note.dump());
                            let _ = w.flush();
                        }
                    }
                    let grace = Instant::now() + Duration::from_millis(1200);
                    while !wd_done.load(Ordering::Relaxed) && Instant::now() < grace {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    if !wd_done.load(Ordering::Relaxed) {
                        *wd_stdin.lock().unwrap() = None;
                        terminate_process_group(pid, Duration::from_millis(800));
                    }
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        })
        .ok();

    let mut reader = BufReader::new(stdout);
    let run_result =
        drive_acp_protocol(spec, ctx, &stdin, &mut reader, &session_id_holder, on_event);

    done_flag.store(true, Ordering::Relaxed);
    *stdin.lock().unwrap() = None;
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
        return Err(format!(
            "ACP harness `{}` timed out after {}s",
            spec.id, ctx.spec.timeout_secs
        )
        .into());
    }
    match run_result {
        Ok(text) => {
            if text.is_empty() {
                let stderr = stderr_buf.lock().unwrap().trim().to_owned();
                if !stderr.is_empty() {
                    return Err(format!(
                        "ACP harness `{}` exited without output: {stderr}",
                        spec.id
                    )
                    .into());
                }
            }
            Ok(text)
        }
        Err(e) => {
            let stderr = stderr_buf.lock().unwrap().trim().to_owned();
            if stderr.is_empty() {
                Err(e)
            } else {
                Err(format!("{e} (stderr: {stderr})").into())
            }
        }
    }
}

fn send_acp(
    stdin: &Arc<Mutex<Option<std::process::ChildStdin>>>,
    msg: &Value,
) -> Result<(), Error> {
    let mut g = stdin.lock().unwrap();
    let Some(w) = g.as_mut() else {
        return Err("ACP stdin closed".into());
    };
    writeln!(w, "{}", msg.dump())?;
    w.flush()?;
    Ok(())
}

fn drive_acp_protocol(
    spec: &HarnessSpec,
    ctx: &HarnessLaunchContext,
    stdin: &Arc<Mutex<Option<std::process::ChildStdin>>>,
    reader: &mut BufReader<std::process::ChildStdout>,
    session_id_holder: &Arc<Mutex<Option<String>>>,
    on_event: &dyn Fn(HarnessEvent),
) -> Result<String, Error> {
    // 1) initialize
    send_acp(
        stdin,
        &object! {
            jsonrpc: "2.0",
            id: 1u64,
            method: "initialize",
            params: {
                protocolVersion: 1u64,
                clientInfo: {
                    name: "typo",
                    version: env!("CARGO_PKG_VERSION"),
                },
                clientCapabilities: {
                    fs: { readTextFile: false, writeTextFile: false },
                    terminal: false,
                }
            }
        },
    )?;
    let _init_res = read_until_id(1, spec, ctx, stdin, reader, &mut String::new(), on_event)?;

    // 2) session/new with inline typo_bus MCP server (zero temp files, zero argv secrets)
    let mcp_server = object! {
        name: "typo_bus",
        command: ctx.typo_exe.to_string_lossy().into_owned(),
        args: ["mcp", "bus-bridge"],
        env: [
            { name: ENV_BUS_SOCKET, value: ctx.bus_socket.to_string_lossy().into_owned() },
            { name: ENV_BUS_TOKEN, value: ctx.bus_token.as_str() },
            { name: "TYPO_SUBAGENT_ID", value: ctx.spec.id.as_str() },
            { name: "TYPO_SUBAGENT_HANDLE", value: ctx.spec.handle.as_str() },
            { name: "TYPO_SUBAGENT_ROLE", value: ctx.spec.role.as_str() },
            { name: "TYPO_SUBAGENT_DEPTH", value: ctx.spec.depth.to_string() },
            { name: "TYPO_SESSION_ID", value: ctx.session_id.as_str() },
            { name: "TYPO_HARNESS_NAME", value: ctx.harness_id.as_str() },
            { name: "TYPO_SUBAGENT_MODEL", value: ctx.spec.model.as_str() },
        ]
    };
    send_acp(
        stdin,
        &object! {
            jsonrpc: "2.0",
            id: 2u64,
            method: "session/new",
            params: {
                cwd: ctx.spec.cwd.to_string_lossy().into_owned(),
                mcpServers: [mcp_server],
            }
        },
    )?;
    let session_res = read_until_id(2, spec, ctx, stdin, reader, &mut String::new(), on_event)?;
    let session_id = session_res["sessionId"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("ACP session/new response missing sessionId")?
        .to_owned();
    *session_id_holder.lock().unwrap() = Some(session_id.clone());

    let mut next_id = 3u64;
    // Best-effort model override if explicitly requested and advertised.
    let desired_model = ctx
        .explicit_model
        .as_deref()
        .or(spec.default_model.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(m) = desired_model {
        let req_id = next_id;
        next_id += 1;
        let _ = send_acp(
            stdin,
            &object! {
                jsonrpc: "2.0",
                id: req_id,
                method: "session/set_model",
                params: { sessionId: session_id.as_str(), modelId: m }
            },
        );
        let _ = read_until_id(
            req_id,
            spec,
            ctx,
            stdin,
            reader,
            &mut String::new(),
            on_event,
        );
    }

    // 3) session/prompt
    let prompt_id = next_id;
    let combined_prompt = format!(
        "<typo_orchestration>\n{}\n</typo_orchestration>\n\n{}",
        ctx.orchestration_prompt, ctx.spec.task
    );
    send_acp(
        stdin,
        &object! {
            jsonrpc: "2.0",
            id: prompt_id,
            method: "session/prompt",
            params: {
                sessionId: session_id.as_str(),
                prompt: [{ "type": "text", "text": combined_prompt.as_str() }]
            }
        },
    )?;

    let mut streamed = String::new();
    let prompt_res = read_until_id(prompt_id, spec, ctx, stdin, reader, &mut streamed, on_event)?;
    if streamed.is_empty()
        && let Some(txt) = prompt_res["output"]
            .as_str()
            .or_else(|| prompt_res["text"].as_str())
    {
        streamed.push_str(txt);
    }
    Ok(streamed)
}

fn read_until_id(
    target_id: u64,
    spec: &HarnessSpec,
    ctx: &HarnessLaunchContext,
    stdin: &Arc<Mutex<Option<std::process::ChildStdin>>>,
    reader: &mut BufReader<std::process::ChildStdout>,
    streamed_text: &mut String,
    on_event: &dyn Fn(HarnessEvent),
) -> Result<Value, Error> {
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return Err("ACP server closed stdout unexpectedly".into());
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(msg) = json::parse(trimmed) else {
            continue;
        };

        // Bidirectional server-to-client request: `session/request_permission`
        if msg["method"] == "session/request_permission" && !msg["id"].is_null() {
            let reply = decide_acp_permission(&msg, spec, ctx.spec.read_only);
            let _ = send_acp(stdin, &reply);
            continue;
        }

        // Streaming notification: `session/update`
        if msg["method"] == "session/update" {
            handle_acp_update(&msg["params"], streamed_text, on_event);
            continue;
        }

        // Match response by JSON-RPC `id`
        if msg["id"].as_u64() == Some(target_id) {
            if !msg["error"].is_null() {
                let err_msg = msg["error"]["message"]
                    .as_str()
                    .unwrap_or("ACP JSON-RPC error")
                    .to_owned();
                return Err(err_msg.into());
            }
            return Ok(msg["result"].clone());
        }
    }
}

pub(crate) fn decide_acp_permission(req: &Value, spec: &HarnessSpec, read_only: bool) -> Value {
    let id = req["id"].clone();
    let tool_call = &req["params"]["toolCall"];
    let kind = tool_call["kind"]
        .as_str()
        .unwrap_or("")
        .to_ascii_lowercase();
    let title = tool_call["title"]
        .as_str()
        .or_else(|| tool_call["name"].as_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let is_typo_bus = title.contains("typo_bus")
        || matches!(
            title.as_str(),
            "send_message" | "list_peers" | "poll_messages" | "wait_for_message"
        );
    let allow = if is_typo_bus {
        true
    } else if read_only {
        matches!(kind.as_str(), "read" | "search" | "think" | "fetch")
    } else if spec.unsafe_bypass_permissions {
        true
    } else {
        match spec.permission_mode.as_str() {
            "plan" => matches!(kind.as_str(), "read" | "search" | "think"),
            _ => kind != "delete",
        }
    };

    let desired_kinds: &[&str] = if allow {
        &["allow_once", "allow_always"]
    } else {
        &["reject_once", "reject_always"]
    };
    let mut chosen_option_id: Option<String> = None;
    for want in desired_kinds {
        if let Some(opt) = req["params"]["options"]
            .members()
            .find(|o| o["kind"].as_str() == Some(*want))
            && let Some(oid) = opt["optionId"].as_str()
        {
            chosen_option_id = Some(oid.to_owned());
            break;
        }
    }
    let outcome = match chosen_option_id {
        Some(oid) => object! { outcome: "selected", optionId: oid.as_str() },
        None if allow => object! { outcome: "selected", optionId: "allow_once" },
        None => object! { outcome: "cancelled" },
    };
    object! {
        jsonrpc: "2.0",
        id: id,
        result: { outcome: outcome }
    }
}

pub(crate) fn handle_acp_update(
    params: &Value,
    streamed_text: &mut String,
    on_event: &dyn Fn(HarnessEvent),
) {
    let update = if params["update"].is_object() {
        &params["update"]
    } else {
        params
    };
    match update["sessionUpdate"].as_str() {
        Some("agent_message_chunk") => {
            let text = update["content"]["text"]
                .as_str()
                .or_else(|| update["agentMessageChunk"]["text"].as_str())
                .or_else(|| update["text"].as_str())
                .unwrap_or("");
            if !text.is_empty() {
                streamed_text.push_str(text);
                on_event(HarnessEvent::TextDelta(text.to_owned()));
            }
        }
        Some("agent_thought_chunk") => {
            on_event(HarnessEvent::ThinkingDelta);
        }
        Some("tool_call") => {
            let call_id = update["toolCallId"].as_str().unwrap_or("").to_owned();
            let name = update["title"]
                .as_str()
                .or_else(|| update["name"].as_str())
                .unwrap_or("tool")
                .to_owned();
            let summary = update["kind"].as_str().unwrap_or("").to_owned();
            on_event(HarnessEvent::ToolStart {
                call_id,
                name,
                summary,
            });
        }
        Some("tool_call_update") => {
            let status = update["status"].as_str().unwrap_or("");
            if matches!(status, "completed" | "failed" | "error" | "cancelled") {
                let call_id = update["toolCallId"].as_str().unwrap_or("").to_owned();
                let name = update["title"]
                    .as_str()
                    .or_else(|| update["name"].as_str())
                    .unwrap_or("")
                    .to_owned();
                on_event(HarnessEvent::ToolEnd {
                    call_id,
                    name,
                    is_error: status != "completed",
                });
            }
        }
        _ => {}
    }
}

fn first_line(s: &str) -> String {
    s.lines().next().unwrap_or("").trim().to_owned()
}
