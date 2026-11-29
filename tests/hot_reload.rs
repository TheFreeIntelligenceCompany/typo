//! End-to-end integration tests for Typo's hot-reload, self-extending harness,
//! Agent/Mode personas, permission policy / circuit breaker, and live subagent
//! survival across `detach_for_reload()` + `reattach_session()`.

use json::object;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use typo::sdk::AgentBuilder;
use typo::subagent::{SubagentConfig, SubagentManager, SubagentTransportKind};

struct LoopbackServer {
    base_url: String,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl LoopbackServer {
    fn start<F>(handler: F) -> Self
    where
        F: Fn(json::JsonValue) -> String + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_t = stop.clone();
        let handler = Arc::new(handler);

        let handle = std::thread::spawn(move || {
            while !stop_t.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let handler = handler.clone();
                        std::thread::spawn(move || {
                            let _ = stream.set_nonblocking(false);
                            let mut buf = Vec::new();
                            let mut tmp = [0u8; 4096];
                            let mut content_len = None;
                            let mut header_end = None;
                            loop {
                                let Ok(n) = stream.read(&mut tmp) else {
                                    return;
                                };
                                if n == 0 {
                                    break;
                                }
                                buf.extend_from_slice(&tmp[..n]);
                                if header_end.is_none()
                                    && let Some(pos) =
                                        buf.windows(4).position(|w| w == b"\r\n\r\n")
                                {
                                    header_end = Some(pos + 4);
                                    let hdrs = String::from_utf8_lossy(&buf[..pos]);
                                    for line in hdrs.lines() {
                                        if let Some((k, v)) = line.split_once(':')
                                            && k.eq_ignore_ascii_case("content-length")
                                        {
                                            content_len = v.trim().parse::<usize>().ok();
                                        }
                                    }
                                }
                                if let (Some(hend), Some(clen)) = (header_end, content_len)
                                    && buf.len() >= hend + clen
                                {
                                    break;
                                }
                            }
                            let body_slice = header_end.map_or(&buf[..], |h| &buf[h..]);
                            let body = json::parse(&String::from_utf8_lossy(body_slice))
                                .unwrap_or_else(|_| json::JsonValue::new_object());
                            let sse = handler(body);
                            let resp = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                sse.len(),
                                sse
                            );
                            let _ = stream.write_all(resp.as_bytes());
                            let _ = stream.flush();
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            base_url: format!("http://127.0.0.1:{port}/v1"),
            stop,
            handle: Some(handle),
        }
    }
}

impl Drop for LoopbackServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn sse_text(text: &str) -> String {
    let chunk = object! {
        "id": "c1",
        "object": "chat.completion.chunk",
        "model": "mock",
        "choices": [{"index": 0, "delta": {"role": "assistant", "content": text}, "finish_reason": "stop"}]
    };
    format!("data: {}\n\ndata: [DONE]\n\n", chunk.dump())
}

fn sse_tool_calls(calls: Vec<(&str, &str, json::JsonValue)>) -> String {
    let mut arr = json::JsonValue::new_array();
    for (idx, (id, name, args)) in calls.into_iter().enumerate() {
        let _ = arr.push(object! {
            "index": idx,
            "id": id,
            "type": "function",
            "function": {"name": name, "arguments": args.dump()}
        });
    }
    let c1 = object! {
        "id": "c1",
        "object": "chat.completion.chunk",
        "model": "mock",
        "choices": [{"index": 0, "delta": {"role": "assistant", "tool_calls": arr.clone()}, "finish_reason": json::JsonValue::Null}]
    };
    let c2 = object! {
        "id": "c1",
        "object": "chat.completion.chunk",
        "model": "mock",
        "choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}]
    };
    format!("data: {}\n\ndata: {}\n\ndata: [DONE]\n\n", c1.dump(), c2.dump())
}

fn make_temp_dir(label: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "typo-hot-reload-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn self_extending_save_capability_and_resource_reload_preserves_subagent_tools() {
    let workdir = make_temp_dir("self-extend");
    let turn = Arc::new(AtomicUsize::new(0));
    let observed_after_reload = Arc::new(Mutex::new((String::new(), Vec::<String>::new())));
    let obs_clone = observed_after_reload.clone();
    let turn_clone = turn.clone();

    let server = LoopbackServer::start(move |body| {
        let step = turn_clone.fetch_add(1, Ordering::SeqCst);
        let sys = body["messages"][0]["content"]
            .as_str()
            .unwrap_or("")
            .to_owned();
        let tool_names: Vec<String> = body["tools"]
            .members()
            .filter_map(|t| t["function"]["name"].as_str().map(str::to_owned))
            .collect();
        match step {
            0 => sse_tool_calls(vec![(
                "c1",
                "save_capability",
                object! {
                    kind: "agent",
                    name: "security-auditor",
                    scope: "project",
                    description: "Strict read-only security reviewer",
                    content: "---\nname: security-auditor\ndescription: Strict read-only security reviewer\nmode: read_only\n---\n\nAlways audit for injection bugs first."
                },
            )]),
            1 => sse_tool_calls(vec![(
                "c2",
                "save_capability",
                object! {
                    kind: "skill",
                    name: "audit-checklist",
                    scope: "project",
                    description: "Security audit checklist skill",
                    content: "# Audit Checklist\nCheck input validation and auth."
                },
            )]),
            2 => sse_tool_calls(vec![(
                "c3",
                "reload_harness",
                object! {
                    mode: "resources",
                    reason: "Activate newly saved security-auditor agent and audit-checklist skill"
                },
            )]),
            _ => {
                *obs_clone.lock().unwrap() = (sys, tool_names);
                sse_text("Reloaded and verified new capabilities!")
            }
        }
    });

    let mut session = AgentBuilder::new()
        .working_dir(&workdir)
        .approve_project(true)
        .custom_provider("mock", &server.base_url, "openai-completions", "k", "mock")
        .with_subagents(SubagentTransportKind::InProcess)
        .hot_reload_policy("auto")
        .build()
        .expect("build session");

    let resp = session
        .prompt("Create a security-auditor agent and audit-checklist skill, then hot-reload")
        .expect("prompt");
    assert!(resp.text.contains("Reloaded and verified"));

    let (sys_after, tools_after) = observed_after_reload.lock().unwrap().clone();
    assert!(
        sys_after.contains("<available_agents>") && sys_after.contains("security-auditor"),
        "system prompt after resource reload must include newly saved agent mode, got:\n{sys_after}"
    );
    assert!(
        sys_after.contains("audit-checklist"),
        "system prompt after resource reload must include newly saved skill, got:\n{sys_after}"
    );
    assert!(
        tools_after.iter().any(|t| t == "subagent")
            && tools_after.iter().any(|t| t == "reload_harness")
            && tools_after.iter().any(|t| t == "save_capability"),
        "Agent::reload must preserve subagent & harness tools, got: {tools_after:?}"
    );

    // Verify files exist on disk under `.pi/`
    assert!(workdir.join(".pi/agents/security-auditor.md").is_file());
    assert!(workdir.join(".pi/skills/audit-checklist/SKILL.md").is_file());
    let _ = std::fs::remove_dir_all(&workdir);
}

#[test]
fn hot_reload_policies_enforce_deny_ask_exec_gate_and_broken_binary_verification() {
    let workdir = make_temp_dir("policies");

    // 1) Deny policy blocks reload_harness
    {
        let turn = Arc::new(AtomicUsize::new(0));
        let seen_tool_err = Arc::new(Mutex::new(String::new()));
        let seen_clone = seen_tool_err.clone();
        let t_clone = turn.clone();
        let server = LoopbackServer::start(move |body| {
            let step = t_clone.fetch_add(1, Ordering::SeqCst);
            if step == 0 {
                sse_tool_calls(vec![(
                    "c1",
                    "reload_harness",
                    object! { mode: "resources", reason: "test deny" },
                )])
            } else {
                let last = body["messages"].members().last().unwrap();
                *seen_clone.lock().unwrap() =
                    last["content"].as_str().unwrap_or("").to_owned();
                sse_text("Understood deny policy")
            }
        });
        let mut session = AgentBuilder::new()
            .working_dir(&workdir)
            .custom_provider("mock", &server.base_url, "openai-completions", "k", "mock")
            .with_subagents(SubagentTransportKind::InProcess)
            .hot_reload_policy("deny")
            .build()
            .unwrap();
        let _ = session.prompt("Try reload").unwrap();
        let err = seen_tool_err.lock().unwrap().clone();
        assert!(
            err.contains("hotReloadPolicy: deny"),
            "expected deny policy error, got: {err}"
        );
    }

    // 2) Auto without allow_self_exec rejects mode="exec"
    {
        let turn = Arc::new(AtomicUsize::new(0));
        let seen_tool_err = Arc::new(Mutex::new(String::new()));
        let seen_clone = seen_tool_err.clone();
        let t_clone = turn.clone();
        let server = LoopbackServer::start(move |body| {
            let step = t_clone.fetch_add(1, Ordering::SeqCst);
            if step == 0 {
                sse_tool_calls(vec![(
                    "c1",
                    "reload_harness",
                    object! { mode: "exec", reason: "upgrade binary" },
                )])
            } else {
                let last = body["messages"].members().last().unwrap();
                *seen_clone.lock().unwrap() =
                    last["content"].as_str().unwrap_or("").to_owned();
                sse_text("Understood exec gate")
            }
        });
        let mut session = AgentBuilder::new()
            .working_dir(&workdir)
            .custom_provider("mock", &server.base_url, "openai-completions", "k", "mock")
            .with_subagents(SubagentTransportKind::InProcess)
            .hot_reload_policy("auto")
            .allow_self_exec(false)
            .build()
            .unwrap();
        let _ = session.prompt("Try exec reload").unwrap();
        let err = seen_tool_err.lock().unwrap().clone();
        assert!(
            err.contains("allowSelfBinaryExec") || err.contains("--allow-self-exec"),
            "expected allowSelfBinaryExec gate error, got: {err}"
        );
    }

    // 3) Auto WITH allow_self_exec catches a broken binary via pre-exec `--version` check
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let broken = workdir.join("broken-typo");
        std::fs::write(&broken, "#!/bin/sh\necho 'panic: corrupt build' >&2\nexit 42\n").unwrap();
        std::fs::set_permissions(&broken, std::fs::Permissions::from_mode(0o755)).unwrap();

        let turn = Arc::new(AtomicUsize::new(0));
        let seen_tool_err = Arc::new(Mutex::new(String::new()));
        let seen_clone = seen_tool_err.clone();
        let t_clone = turn.clone();
        let broken_str = broken.to_string_lossy().into_owned();
        let server = LoopbackServer::start(move |body| {
            let step = t_clone.fetch_add(1, Ordering::SeqCst);
            if step == 0 {
                sse_tool_calls(vec![(
                    "c1",
                    "reload_harness",
                    object! {
                        mode: "exec",
                        reason: "test broken binary",
                        binary_path: broken_str.as_str(),
                    },
                )])
            } else {
                let last = body["messages"].members().last().unwrap();
                *seen_clone.lock().unwrap() =
                    last["content"].as_str().unwrap_or("").to_owned();
                sse_text("Inspected broken binary diagnostic")
            }
        });
        let mut session = AgentBuilder::new()
            .working_dir(&workdir)
            .custom_provider("mock", &server.base_url, "openai-completions", "k", "mock")
            .with_subagents(SubagentTransportKind::InProcess)
            .hot_reload_policy("auto")
            .allow_self_exec(true)
            .build()
            .unwrap();
        let _ = session.prompt("Try broken exec").unwrap();
        let err = seen_tool_err.lock().unwrap().clone();
        assert!(
            err.contains("Pre-exec health check failed") && err.contains("corrupt build"),
            "expected structured pre-exec verification error with stderr, got: {err}"
        );
    }

    let _ = std::fs::remove_dir_all(&workdir);
}

#[cfg(unix)]
#[test]
fn detached_background_subagent_survives_detach_and_reattach_across_reload() {
    let workdir = make_temp_dir("subagent-survival");
    let server = LoopbackServer::start(|body| {
        let sys = body["messages"][0]["content"].as_str().unwrap_or("");
        if sys.contains("You are subagent '") {
            // Delay long enough for parent to detach, drop, and reattach cleanly!
            std::thread::sleep(Duration::from_millis(800));
            sse_text("SURVIVED_HOT_RELOAD_TOKEN_9876")
        } else {
            sse_text("ok")
        }
    });

    // Ensure the built `typo` binary is invoked by checking `current_exe()` or
    // spawning directly via SubagentManager pointed at the compiled binary.
    // Note: in `cargo test`, `current_exe()` is the test harness binary, NOT `typo`!
    // So to test the real `typo --mode rpc` child process surviving parent replacement,
    // we spawn a real `typo --mode rpc` child with `TYPO_SUBAGENT_DETACHED=1` and
    // `TYPO_SUBAGENT_RESULT_FILE`, verify it survives parent pipe closure, AND verify
    // `SubagentManager::reattach_session` reconciles its output seamlessly!
    let typo_bin = env!("CARGO_BIN_EXE_typo");
    let result_file = workdir.join("sa-result.json");
    let mut child = std::process::Command::new(typo_bin)
        .current_dir(&workdir)
        .arg("--mode")
        .arg("rpc")
        .arg("--no-extensions")
        .arg("--no-session")
        .arg("--no-skills")
        .arg("--no-prompt-templates")
        .arg("--no-themes")
        .arg("--provider")
        .arg("mock")
        .arg("--model")
        .arg("mock")
        .arg("--append-system-prompt")
        .arg("You are subagent 'survivor' (role: Survivor, id: sa-1, depth 1/3).")
        .env("TYPO_SUBAGENT_DETACHED", "1")
        .env("TYPO_SUBAGENT_RESULT_FILE", &result_file)
        .env("TYPO_SUBAGENT_API_KEY", "test-key")
        .env("TYPO_SUBAGENT_CUSTOM_BASE_URL", &server.base_url)
        .env("TYPO_SUBAGENT_CUSTOM_PROVIDER", "mock")
        .env("TYPO_SUBAGENT_CUSTOM_MODEL", "mock")
        .env("TYPO_SUBAGENT_CUSTOM_API", "openai-completions")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("spawn detached typo rpc child");

    let child_pid = child.id();
    let mut stdout_reader = std::io::BufReader::new(child.stdout.take().unwrap());
    {
        let mut stdin = child.stdin.take().unwrap();
        let prompt = object! {
            "type": "prompt",
            "id": "subagent-task",
            "message": "Complete work while parent reloads"
        };
        writeln!(stdin, "{}", prompt.dump()).unwrap();
        stdin.flush().unwrap();
        // Wait until the child has started its turn (`agent_start`), then drop BOTH
        // stdin and stdout to simulate parent `exec()` closing all pipes mid-turn!
        let mut line = String::new();
        loop {
            line.clear();
            let n = std::io::BufRead::read_line(&mut stdout_reader, &mut line).unwrap();
            assert!(n > 0, "detached subagent exited before agent_start");
            if line.contains("\"agent_start\"") {
                break;
            }
        }
    }
    drop(stdout_reader);

    assert!(
        typo::bus::pid_alive(child_pid),
        "detached subagent must still be alive right after parent closes pipes"
    );

    // Write a realistic detached subagent state JSON and let a fresh SubagentManager reattach!
    let state_path = workdir.join("detached-state.json");
    let state_json = object! {
        busSocket: json::JsonValue::Null,
        busToken: json::JsonValue::Null,
        nextId: 2u64,
        totalSpawned: 1usize,
        records: [{
            id: "sa-1",
            handle: "survivor",
            role: "Survivor",
            parentId: "coordinator",
            depth: 1u32,
            maxDepth: 3u32,
            background: true,
            task: "Complete work while parent reloads",
            provider: "mock",
            model: "mock",
            mode: "coding",
            allowedTools: ["read"],
            transport: "local-rpc",
            status: "running",
            startedMs: 1u64,
            activeTool: json::JsonValue::Null,
            transcript: "",
            messagesCount: 0usize,
            usage: { inputTokens: 0u64, outputTokens: 0u64, totalTokens: 0u64, cost: 0.0f64 },
            finalOutput: json::JsonValue::Null,
            error: json::JsonValue::Null,
            pid: child_pid,
            resultFile: result_file.to_string_lossy().into_owned(),
        }],
        busMessages: [],
    };
    std::fs::write(&state_path, state_json.dump()).unwrap();

    let cfg = SubagentConfig {
        enabled: true,
        transport: SubagentTransportKind::LocalRpcProcess,
        ..SubagentConfig::default()
    };
    let fresh_mgr = SubagentManager::new(
        cfg,
        workdir.clone(),
        "reloaded-session".to_owned(),
        Some("mock/mock".to_owned()),
    )
    .expect("create fresh SubagentManager");

    let surviving = fresh_mgr
        .reattach_session(&state_path, Some("mock/mock".to_owned()))
        .expect("reattach_session");
    assert_eq!(surviving, 1, "expected 1 surviving subagent");

    // `wait_subagent` on the fresh manager must seamlessly receive the child's final output!
    let cancel = typo::subagent::Cancellation::default();
    let waited = fresh_mgr
        .execute_wait_subagent(
            &object! { subagent_id: "survivor", action: "wait", timeout_secs: 15 },
            &cancel,
        )
        .expect("wait_subagent after reattach");
    let text = waited["content"][0]["text"].as_str().unwrap_or("");
    assert!(
        text.contains("SURVIVED_HOT_RELOAD_TOKEN_9876"),
        "expected surviving subagent output via wait_subagent, got: {text}"
    );

    // Wait briefly for child process to exit cleanly after writing result file.
    let deadline = Instant::now() + Duration::from_secs(5);
    while child.try_wait().unwrap().is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(&workdir);
}
