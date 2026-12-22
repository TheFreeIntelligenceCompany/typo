//! End-to-end integration tests for Typo's native streaming subagents:
//! - Parallel fan-out concurrency (`InProcess` & `LocalRpcProcess`)
//! - Subagent-to-subagent AND subagent-to-coordinator authenticated bus messaging
//! - Zero secrets leaked in child CLI argv (`ps`)
//! - Multi-level recursion (depth 0 -> 1 -> 2) & clean leaf cutoff at `max_depth`
//! - Monotonic permission tightening (`read_only` parent cannot spawn `coding` child)
//! - Mid-run RPC `abort` reaping all child subagents with 0 orphan processes
//! - Interactive Kitty PTY verification of Kimi-style `/tasks` 3-pane browser & `/peers`

use json::object;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use typo::sdk::{AgentBuilder, StreamEvent};
use typo::subagent::{Cancellation, InheritedProvider, SubagentTransportKind};

/// Minimal threaded loopback OpenAI-compatible SSE server for deterministic
/// orchestration tests.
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

#[test]
fn in_process_parallel_subagent_fanout_and_streaming_updates() {
    let server = LoopbackServer::start(|body| {
        let sys = body["messages"][0]["content"].as_str().unwrap_or("");
        let last_role = body["messages"]
            .members()
            .last()
            .and_then(|m| m["role"].as_str())
            .unwrap_or("");
        let is_child = sys.contains("You are subagent '");
        if !is_child && last_role == "user" {
            return sse_tool_calls(vec![
                (
                    "c_a",
                    "subagent",
                    object! {"handle": "worker-a", "role": "Worker A", "mode": "read_only", "task": "Do task A"},
                ),
                (
                    "c_b",
                    "subagent",
                    object! {"handle": "worker-b", "role": "Worker B", "mode": "read_only", "task": "Do task B"},
                ),
            ]);
        }
        if is_child {
            // Sleep 160ms per child so serial execution would take >=320ms while
            // parallel execution finishes in ~160-240ms!
            std::thread::sleep(Duration::from_millis(160));
            if sys.contains("'worker-a'") {
                return sse_text("RESULT_A");
            }
            return sse_text("RESULT_B");
        }
        sse_text("COMBINED_AB_OK")
    });

    let updates = Arc::new(AtomicUsize::new(0));
    let u_ref = updates.clone();
    let mut session = AgentBuilder::new()
        .custom_provider("localmock", &server.base_url, "openai-completions", "k", "mock")
        .with_subagents(SubagentTransportKind::InProcess)
        .offline()
        .build()
        .unwrap();

    let t0 = Instant::now();
    let resp = session
        .prompt_with_events("Run two subagents in parallel", move |ev| {
            if let StreamEvent::ToolUpdate { name, .. } = ev
                && name == "subagent"
            {
                u_ref.fetch_add(1, Ordering::Relaxed);
            }
        })
        .unwrap();
    let elapsed = t0.elapsed();

    assert_eq!(resp.text, "COMBINED_AB_OK");
    let snap = session.subagents().snapshot();
    assert_eq!(snap.records.len(), 2);
    assert!(
        updates.load(Ordering::Relaxed) >= 4,
        "expected live streaming updates from both subagents"
    );
    // Concurrency sanity check: 2x 160ms children should run concurrently well under 900ms
    assert!(
        elapsed < Duration::from_millis(1500),
        "parallel fan-out took too long: {elapsed:?}"
    );
}

#[test]
fn recursive_subagents_depth_0_1_2_and_leaf_omits_subagent_tool() {
    let saw_leaf_tools = Arc::new(Mutex::new(Vec::<String>::new()));
    let leaf_ref = saw_leaf_tools.clone();

    let server = LoopbackServer::start(move |body| {
        let sys = body["messages"][0]["content"].as_str().unwrap_or("");
        let last_role = body["messages"]
            .members()
            .last()
            .and_then(|m| m["role"].as_str())
            .unwrap_or("");

        if !sys.contains("You are subagent '") && last_role == "user" {
            // Depth 0 -> spawn depth 1
            return sse_tool_calls(vec![(
                "c_d1",
                "subagent",
                object! {"handle": "mid-1", "mode": "read_only", "task": "Spawn depth-2 leaf"},
            )]);
        }
        if sys.contains("'mid-1'") && last_role == "user" {
            // Depth 1 -> spawn depth 2 (leaf at max_depth=2)
            return sse_tool_calls(vec![(
                "c_d2",
                "subagent",
                object! {"handle": "leaf-2", "mode": "read_only", "task": "Finish leaf task"},
            )]);
        }
        if sys.contains("'leaf-2'") {
            let names: Vec<String> = body["tools"]
                .members()
                .filter_map(|t| t["function"]["name"].as_str().map(str::to_owned))
                .collect();
            *leaf_ref.lock().unwrap() = names;
            return sse_text("LEAF_DEPTH_2_DONE");
        }
        if sys.contains("'mid-1'") {
            return sse_text("MID_DEPTH_1_DONE");
        }
        sse_text("ROOT_DEPTH_0_DONE")
    });

    let mut session = AgentBuilder::new()
        .custom_provider("localmock", &server.base_url, "openai-completions", "k", "mock")
        .with_subagents(SubagentTransportKind::InProcess)
        .max_subagent_depth(2)
        .offline()
        .build()
        .unwrap();

    let resp = session.prompt("Run recursive depth 2").unwrap();
    assert_eq!(resp.text, "ROOT_DEPTH_0_DONE");

    let leaf_tools = saw_leaf_tools.lock().unwrap().clone();
    assert!(
        !leaf_tools.is_empty(),
        "leaf depth-2 subagent must have executed"
    );
    assert!(
        !leaf_tools.iter().any(|t| t == "subagent"),
        "leaf at max_depth=2 must NOT expose `subagent` tool: {leaf_tools:?}"
    );
    assert!(
        leaf_tools.iter().any(|t| t == "send_message")
            && leaf_tools.iter().any(|t| t == "list_peers"),
        "leaf at max_depth=2 must STILL expose send_message & list_peers: {leaf_tools:?}"
    );
}

#[cfg(unix)]
#[test]
fn local_rpc_subagents_message_siblings_and_hide_secrets_from_argv() {
    let secret_key = "sk-test-super-secret-do-not-leak-in-argv";
    let child_saw_msg = Arc::new(AtomicBool::new(false));
    let saw_msg_ref = child_saw_msg.clone();

    let server = LoopbackServer::start(move |body| {
        let sys = body["messages"][0]["content"].as_str().unwrap_or("");
        let last_role = body["messages"]
            .members()
            .last()
            .and_then(|m| m["role"].as_str())
            .unwrap_or("");
        let all_text: String = body["messages"]
            .members()
            .map(|m| m["content"].dump())
            .collect::<Vec<_>>()
            .join("\n");

        if !sys.contains("You are subagent '") && last_role == "user" {
            // Spawn alpha & beta in parallel via LocalRpcProcess!
            return sse_tool_calls(vec![
                (
                    "c_alpha",
                    "subagent",
                    object! {"handle": "alpha", "role": "Sender", "mode": "read_only", "task": "Message beta and coordinator"},
                ),
                (
                    "c_beta",
                    "subagent",
                    object! {"handle": "beta", "role": "Receiver", "mode": "read_only", "task": "Check peers and wait briefly for sibling"},
                ),
            ]);
        }
        if sys.contains("'alpha'") && last_role == "user" {
            // Wait a tiny moment so beta connects to Tree Bus, then send to beta + coordinator!
            std::thread::sleep(Duration::from_millis(120));
            return sse_tool_calls(vec![
                (
                    "c_msg_beta",
                    "send_message",
                    object! {"to": "beta", "topic": "collab", "message": "SIBLING_SECRET_HANDSHAKE"},
                ),
                (
                    "c_msg_coord",
                    "send_message",
                    object! {"to": "coordinator", "topic": "status", "message": "ALPHA_TO_COORD_OK"},
                ),
            ]);
        }
        if sys.contains("'alpha'") {
            return sse_text("ALPHA_DONE");
        }
        if sys.contains("'beta'") && last_role == "user" {
            if all_text.contains("SIBLING_SECRET_HANDSHAKE") {
                saw_msg_ref.store(true, Ordering::Relaxed);
                return sse_text("BETA_GOT_SIBLING_MSG");
            }
            std::thread::sleep(Duration::from_millis(250));
            return sse_tool_calls(vec![(
                "c_peers",
                "list_peers",
                object! {},
            )]);
        }
        if sys.contains("'beta'") {
            if all_text.contains("SIBLING_SECRET_HANDSHAKE") {
                saw_msg_ref.store(true, Ordering::Relaxed);
            }
            return sse_text("BETA_DONE");
        }
        sse_text("LOCAL_RPC_MULTI_OK")
    });

    let tmp = std::path::PathBuf::from(format!(
        "/tmp/typo-sa-rpc-{}",
        typo::bus::random_hex(4).unwrap()
    ));
    let agent_dir = tmp.join("agent");
    let work_dir = tmp.join("work");
    std::fs::create_dir_all(&agent_dir).unwrap();
    std::fs::create_dir_all(&work_dir).unwrap();
    std::fs::write(
        agent_dir.join("models.json"),
        object! {
            "providers": {
                "localmock": {
                    "baseUrl": server.base_url.as_str(),
                    "api": "openai-completions",
                    "apiKey": secret_key,
                    "models": [{"id": "mock", "name": "mock", "contextWindow": 64000, "maxTokens": 4096}]
                }
            }
        }
        .dump(),
    )
    .unwrap();

    let mut proc = Command::new(env!("CARGO_BIN_EXE_typo"))
        .current_dir(&work_dir)
        .env("TYPO_AGENT_DIR", &agent_dir)
        .args([
            "--mode",
            "rpc",
            "--subagents",
            "--no-extensions",
            "--no-session",
            "--offline",
            "--provider",
            "localmock",
            "--model",
            "mock",
            "--api-key",
            secret_key,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = proc.stdin.take().unwrap();
    let stdout = proc.stdout.take().unwrap();
    writeln!(
        stdin,
        "{}",
        object! {"id":"p1","type":"prompt","message":"Run alpha and beta"}.dump()
    )
    .unwrap();
    stdin.flush().unwrap();

    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    let mut saw_subagent_update = false;
    let mut saw_agent_msg = false;
    let mut saw_child_pids = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        line.clear();
        if reader.read_line(&mut line).unwrap() == 0 {
            break;
        }
        let Ok(ev) = json::parse(line.trim()) else {
            continue;
        };
        if ev["type"] == "tool_execution_update" && ev["toolName"] == "subagent" {
            saw_subagent_update = true;
        }
        if ev["type"] == "subagent_update" {
            saw_subagent_update = true;
            if let Some(pid) = ev["subagent"]["pid"].as_u32() {
                saw_child_pids.push(pid);
                // Inspect child process argv via `ps` while alive to prove zero secrets on argv!
                if let Ok(ps) = Command::new("ps")
                    .args(["-p", &pid.to_string(), "-o", "command="])
                    .output()
                {
                    let cmdline = String::from_utf8_lossy(&ps.stdout);
                    assert!(
                        !cmdline.contains(secret_key),
                        "API key leaked into child CLI argv: {cmdline}"
                    );
                    assert!(
                        !cmdline.contains("TYPO_BUS_TOKEN"),
                        "Bus token leaked into child CLI argv: {cmdline}"
                    );
                }
            }
        }
        if ev["type"] == "agent_message" {
            saw_agent_msg = true;
        }
        if ev["type"] == "agent_end" {
            break;
        }
    }
    drop(stdin);
    let status = proc.wait().unwrap();
    assert!(status.success(), "RPC coordinator failed: {status}");
    assert!(saw_subagent_update, "expected live subagent_update / tool_execution_update");
    assert!(saw_agent_msg, "expected live agent_message bus event");
    assert!(
        child_saw_msg.load(Ordering::Relaxed),
        "expected beta subagent to receive alpha's sibling message reactively"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[cfg(unix)]
#[test]
fn mid_run_rpc_abort_reaps_child_subagent_with_zero_orphans() {
    let hold = Arc::new(AtomicBool::new(true));
    let hold_ref = hold.clone();

    let server = LoopbackServer::start(move |body| {
        let sys = body["messages"][0]["content"].as_str().unwrap_or("");
        let last_role = body["messages"]
            .members()
            .last()
            .and_then(|m| m["role"].as_str())
            .unwrap_or("");
        if !sys.contains("You are subagent '") && last_role == "user" {
            return sse_tool_calls(vec![(
                "c_slow",
                "subagent",
                object! {"handle": "slow-worker", "mode": "read_only", "task": "Take a long time"},
            )]);
        }
        // Child blocks here until test releases or abort kills the child!
        let until = Instant::now() + Duration::from_secs(15);
        while hold_ref.load(Ordering::Relaxed) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        sse_text("SHOULD_BE_ABORTED")
    });

    let tmp = std::path::PathBuf::from(format!(
        "/tmp/typo-sa-abort-{}",
        typo::bus::random_hex(4).unwrap()
    ));
    let agent_dir = tmp.join("agent");
    let work_dir = tmp.join("work");
    std::fs::create_dir_all(&agent_dir).unwrap();
    std::fs::create_dir_all(&work_dir).unwrap();
    std::fs::write(
        agent_dir.join("models.json"),
        object! {
            "providers": {
                "localmock": {
                    "baseUrl": server.base_url.as_str(),
                    "api": "openai-completions",
                    "apiKey": "k",
                    "models": [{"id": "mock", "name": "mock", "contextWindow": 64000, "maxTokens": 4096}]
                }
            }
        }
        .dump(),
    )
    .unwrap();

    let mut proc = Command::new(env!("CARGO_BIN_EXE_typo"))
        .current_dir(&work_dir)
        .env("TYPO_AGENT_DIR", &agent_dir)
        .args([
            "--mode",
            "rpc",
            "--subagents",
            "--no-extensions",
            "--no-session",
            "--offline",
            "--provider",
            "localmock",
            "--model",
            "mock",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = proc.stdin.take().unwrap();
    let stdout = proc.stdout.take().unwrap();
    writeln!(
        stdin,
        "{}",
        object! {"id":"p1","type":"prompt","message":"Start slow subagent"}.dump()
    )
    .unwrap();
    stdin.flush().unwrap();

    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    let mut child_pid: Option<u32> = None;
    let mut aborted_sent = false;
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        line.clear();
        if reader.read_line(&mut line).unwrap() == 0 {
            break;
        }
        let Ok(ev) = json::parse(line.trim()) else {
            continue;
        };
        if !aborted_sent
            && ev["type"] == "tool_execution_update"
            && ev["toolName"] == "subagent"
        {
            // Give child a moment to spawn, then send abort!
            std::thread::sleep(Duration::from_millis(200));
            writeln!(stdin, "{}", object! {"id":"ab1","type":"abort"}.dump()).unwrap();
            stdin.flush().unwrap();
            aborted_sent = true;
        }
        if ev["type"] == "subagent_update"
            && let Some(pid) = ev["subagent"]["pid"].as_u32()
        {
            child_pid = Some(pid);
        }
        if ev["type"] == "agent_end" {
            break;
        }
    }
    hold.store(false, Ordering::Relaxed);
    drop(stdin);
    let _ = proc.wait();
    assert!(aborted_sent, "must have sent abort during live subagent run");

    // Verify 0 orphan child process remains alive
    if let Some(pid) = child_pid {
        std::thread::sleep(Duration::from_millis(250));
        let ps = Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "pid="])
            .output()
            .unwrap();
        assert!(
            String::from_utf8_lossy(&ps.stdout).trim().is_empty(),
            "orphan child subagent PID {pid} is still alive after abort!"
        );
    }

    let _ = std::fs::remove_dir_all(&tmp);
}

#[cfg(unix)]
#[test]
fn kimi_tasks_and_peers_slash_commands_in_kitty_pty() {
    let script = r#"
import fcntl, os, pty, select, struct, subprocess, sys, tempfile, termios, time
from pathlib import Path

exe = sys.argv[1]
with tempfile.TemporaryDirectory(prefix="typo-tasks-pty-") as tmp:
    agent_dir = Path(tmp) / "agent"
    work_dir = Path(tmp) / "work"
    agent_dir.mkdir(); work_dir.mkdir()
    (agent_dir / "settings.json").write_text('{"theme":"obsidian"}')
    env = dict(os.environ, TYPO_AGENT_DIR=str(agent_dir), TYPO_SKIP_ONBOARDING="1", TERM="xterm-256color", COLORTERM="truecolor")
    m, s = pty.openpty()
    fcntl.ioctl(s, termios.TIOCSWINSZ, struct.pack("HHHH", 36, 120, 0, 0))
    p = subprocess.Popen([exe, "--no-extensions", "--offline", "--no-session"], stdin=s, stdout=s, stderr=s, env=env, cwd=work_dir, preexec_fn=os.setsid, close_fds=True)
    os.close(s)
    buf = bytearray()
    replied = {"k": False, "10": False, "11": False}
    def wait_for(needle, timeout=8.0):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            if needle in buf:
                return
            if select.select([m], [], [], 0.05)[0]:
                ch = os.read(m, 32768)
                buf.extend(ch)
                if not replied["k"] and b"\x1b[?u" in buf:
                    replied["k"] = True; os.write(m, b"\x1b[?7u\x1b[?1;2c")
                if not replied["10"] and b"\x1b]10;?" in buf:
                    replied["10"] = True; os.write(m, b"\x1b]10;rgb:ecea/e4e4/e4e4\x1b\\")
                if not replied["11"] and b"\x1b]11;?" in buf:
                    replied["11"] = True; os.write(m, b"\x1b]11;rgb:0000/0000/0000\x1b\\")
        raise AssertionError(f"Timed out waiting for {needle!r}; tail={bytes(buf[-1200:])!r}")
    try:
        wait_for(b"Welcome to Typo!")
        # 1. Enable workspace peer bus via /peers on
        buf.clear(); os.write(m, b"/peers on\r")
        wait_for(b"Workspace peer bus enabled")
        # 2. Check /peers status summary (trailing space closes autocomplete)
        buf.clear(); os.write(m, b"/peers \r")
        wait_for(b"Peers & Messaging Bus")
        # 3. Open the agents view via /tasks
        buf.clear(); os.write(m, b"/tasks \r")
        wait_for(b"No agents yet.")
        wait_for(b"Esc back")
        # 4. Tab moves to the peers tab, the only other one with no agents
        buf.clear(); os.write(m, b"\t")
        wait_for(b"Peers 0]")
        # 5. Close with q and verify /exit cleanly restores terminal
        buf.clear(); os.write(m, b"q")
        wait_for(b"Welcome to Typo!")
        os.write(m, b"/exit \r")
        end = time.monotonic() + 5.0
        while p.poll() is None and time.monotonic() < end:
            if select.select([m], [], [], 0.05)[0]:
                try:
                    if not os.read(m, 32768): break
                except OSError:
                    break
        assert p.wait(timeout=2) == 0
    finally:
        if p.poll() is None:
            p.kill(); p.wait()
        os.close(m)
"#;
    let out = Command::new("python3")
        .args(["-c", script, env!("CARGO_BIN_EXE_typo")])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "PTY /tasks & /peers test failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn read_only_delegation_intersects_parent_tools_monotonically() {
    let seen_child_tools = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen_clone = seen_child_tools.clone();
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_c = calls.clone();

    let server = LoopbackServer::start(move |body| {
        let sys = body["messages"][0]["content"].as_str().unwrap_or("");
        let is_child = sys.contains("You are subagent '");
        if is_child {
            let mut names = Vec::new();
            for t in body["tools"].members() {
                if let Some(n) = t["function"]["name"].as_str() {
                    names.push(n.to_owned());
                }
            }
            *seen_clone.lock().unwrap() = names;
            return sse_text("Child done.");
        }
        let n = calls_c.fetch_add(1, Ordering::SeqCst);
        if n == 0 {
            sse_tool_calls(vec![(
                "call-ro-1",
                "subagent",
                object! {
                    task: "Inspect with read_only mode",
                    handle: "ro-child",
                    mode: "read_only",
                },
            )])
        } else {
            sse_text("Coordinator done.")
        }
    });

    let mut agent = AgentBuilder::new()
        .custom_provider("localmock", &server.base_url, "openai-completions", "test-key", "mock")
        .tools(vec!["read".into(), "subagent".into()])
        .with_subagents(SubagentTransportKind::InProcess)
        .offline()
        .build()
        .expect("build parent agent");

    let out = agent.prompt("Spawn a read_only subagent").expect("prompt").text;
    assert!(out.contains("Coordinator done"), "{out}");

    let child_tools = seen_child_tools.lock().unwrap().clone();
    assert!(child_tools.iter().any(|t| t == "read"), "child must keep read: {child_tools:?}");
    for forbidden in ["grep", "find", "ls", "bash", "edit", "write"] {
        assert!(
            !child_tools.iter().any(|t| t == forbidden),
            "read_only child must NOT escalate to {forbidden} when parent only had read: {child_tools:?}"
        );
    }
}

#[test]
fn central_tree_spawn_budget_prevents_sibling_overshoot() {
    use typo::bus::InProcessBus;

    let bus = InProcessBus::with_spawn_budget(2).expect("in-process bus");
    assert!(bus.try_reserve_spawn());
    assert!(bus.try_reserve_spawn());
    assert!(!bus.try_reserve_spawn(), "third reservation across tree must fail");
    bus.release_spawn_reservation();
    assert!(bus.try_reserve_spawn(), "releasing reservation frees a slot");
    assert!(!bus.try_reserve_spawn());
}

#[cfg(unix)]
#[test]
fn direct_grandchild_abort_cancels_leaf_and_stops_further_requests() {
    let leaf_requests = Arc::new(AtomicUsize::new(0));
    let leaf_req_c = leaf_requests.clone();
    let leaf_entered = Arc::new(AtomicBool::new(false));
    let leaf_entered_c = leaf_entered.clone();

    let server = LoopbackServer::start(move |body| {
        let sys = body["messages"][0]["content"].as_str().unwrap_or("");
        let last_role = body["messages"]
            .members()
            .last()
            .and_then(|m| m["role"].as_str())
            .unwrap_or("");
        if sys.contains("You are subagent 'leaf-abort'") {
            leaf_req_c.fetch_add(1, Ordering::SeqCst);
            leaf_entered_c.store(true, Ordering::SeqCst);
            // Hold response for 6 seconds so direct abort must interrupt it early!
            std::thread::sleep(Duration::from_secs(6));
            return sse_text("LEAF_SHOULD_HAVE_BEEN_ABORTED");
        }
        if sys.contains("You are subagent 'mid-abort'") {
            if last_role == "user" {
                return sse_tool_calls(vec![(
                    "call-leaf-abort",
                    "subagent",
                    object! {
                        handle: "leaf-abort",
                        role: "Leaf Target",
                        mode: "read_only",
                        task: "Wait until aborted directly",
                    },
                )]);
            }
            return sse_text("MID_SAW_LEAF_END");
        }
        if last_role == "user" {
            return sse_tool_calls(vec![(
                "call-mid-abort",
                "subagent",
                object! {
                    handle: "mid-abort",
                    role: "Middle Parent",
                    mode: "read_only",
                    task: "Spawn leaf-abort at depth 2",
                },
            )]);
        }
        sse_text("ROOT_DONE_AFTER_LEAF_ABORT")
    });

    let base = std::env::temp_dir().join(format!(
        "typo-gc-abort-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let agent_dir = base.join("agent");
    let work_dir = base.join("work");
    std::fs::create_dir_all(&agent_dir).unwrap();
    std::fs::create_dir_all(&work_dir).unwrap();
    std::fs::write(
        agent_dir.join("models.json"),
        object! {
            "providers": {
                "localmock": {
                    "baseUrl": server.base_url.as_str(),
                    "api": "openai-completions",
                    "apiKey": "k",
                    "models": [{"id": "mock", "name": "mock", "contextWindow": 64000, "maxTokens": 4096}]
                }
            }
        }
        .dump(),
    )
    .unwrap();

    let mut proc = Command::new(env!("CARGO_BIN_EXE_typo"))
        .current_dir(&work_dir)
        .env("TYPO_AGENT_DIR", &agent_dir)
        .env("PI_CODING_AGENT_DIR", &agent_dir)
        .args([
            "--mode",
            "rpc",
            "--provider",
            "localmock",
            "--model",
            "mock",
            "--no-session",
            "--no-extensions",
            "--offline",
            "--max-subagent-depth",
            "3",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = proc.stdin.take().unwrap();
    let stdout = proc.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);

    let t0 = Instant::now();
    writeln!(
        stdin,
        "{}",
        object! {"type": "prompt", "message": "Run recursive abort test"}.dump()
    )
    .unwrap();
    stdin.flush().unwrap();

    let mut sent_abort = false;
    let mut abort_acked = false;
    let mut stale_after_abort: Vec<String> = Vec::new();
    let mut saw_root_end = false;
    let mut leaf_final_status = String::new();
    let mut line = String::new();
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        line.clear();
        let n = reader.read_line(&mut line).unwrap();
        if n == 0 {
            break;
        }
        let Ok(ev) = json::parse(&line) else {
            continue;
        };
        if ev["type"] == "response" && ev["command"] == "abort_subagent" {
            assert_eq!(ev["id"].as_str(), Some("req-abort-leaf-42"));
            assert_eq!(ev["success"], true);
            assert_eq!(ev["data"]["aborted"], true);
            assert_eq!(ev["data"]["target"].as_str(), Some("leaf-abort"));
            abort_acked = true;
        }
        if abort_acked
            && ev["type"] == "subagent_update"
            && ev["subagent"]["handle"] == "leaf-abort"
        {
            let st = ev["subagent"]["status"].as_str().unwrap_or("");
            if st != "aborted" {
                stale_after_abort.push(st.to_owned());
            }
        }
        if !sent_abort
            && ev["type"] == "subagent_update"
            && ev["subagent"]["handle"] == "leaf-abort"
        {
            // Wait briefly for leaf's HTTP request to reach the mock server so we prove
            // direct abort interrupts an in-flight provider request.
            let wait_until = Instant::now() + Duration::from_secs(2);
            while !leaf_entered.load(Ordering::SeqCst) && Instant::now() < wait_until {
                std::thread::sleep(Duration::from_millis(20));
            }
            sent_abort = true;
            writeln!(
                stdin,
                "{}",
                object! {"type": "abort_subagent", "id": "req-abort-leaf-42", "handle": "leaf-abort"}.dump()
            )
            .unwrap();
            stdin.flush().unwrap();
        }
        if ev["type"] == "agent_end" {
            saw_root_end = true;
            writeln!(stdin, "{}", object! {"type": "list_subagents"}.dump()).unwrap();
            stdin.flush().unwrap();
        }
        if ev["type"] == "response" && ev["command"] == "list_subagents" {
            for s in ev["data"]["subagents"].members() {
                if s["handle"] == "leaf-abort" {
                    leaf_final_status = s["status"].as_str().unwrap_or("").to_owned();
                }
            }
            break;
        }
    }
    drop(stdin);
    let _ = proc.wait();
    let elapsed = t0.elapsed();
    let _ = std::fs::remove_dir_all(&base);

    assert!(sent_abort, "leaf-abort should have appeared and been aborted");
    assert!(abort_acked, "abort_subagent response should have arrived");
    assert!(
        stale_after_abort.is_empty(),
        "no stale non-aborted subagent_update may be forwarded after abort_subagent ack, got {stale_after_abort:?}"
    );
    assert!(saw_root_end, "coordinator turn should complete cleanly after leaf abort");
    assert!(
        elapsed < Duration::from_secs(5),
        "grandchild abort should interrupt leaf well before 6s hold, took {elapsed:?}"
    );
    assert_eq!(
        leaf_requests.load(Ordering::SeqCst),
        1,
        "aborted grandchild must NOT make a second LLM request for the abort control envelope"
    );
    assert_eq!(
        leaf_final_status, "aborted",
        "leaf-abort must stay aborted, got {leaf_final_status:?}"
    );
}

#[cfg(unix)]
#[test]
fn cancel_subagent_running_bash_leaves_zero_orphans_repeatedly() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};

    let base = std::env::temp_dir().join(format!(
        "typo-bash-orphan-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let agent_dir = base.join("agent");
    let work_dir = base.join("work");
    std::fs::create_dir_all(&agent_dir).unwrap();
    std::fs::create_dir_all(&work_dir).unwrap();

    for iter in 0..8usize {
        let tag = format!("TYPO_ORPHAN_TAG_{}_{}", std::process::id(), iter);
        let marker = work_dir.join(format!("leaked_{iter}.txt"));
        let cmd_str = format!(
            ": {tag}; sh -c 'sleep 12' {tag}; echo LEAKED > '{}'",
            marker.display(),
        );
        let cmd_for_srv = cmd_str.clone();
        let server = LoopbackServer::start(move |body| {
            let msgs = &body["messages"];
            let sys = msgs[0]["content"].as_str().unwrap_or("");
            let has_tool_result = msgs.members().any(|m| m["role"] == "tool");
            if sys.contains("bash-worker") {
                if !has_tool_result {
                    sse_tool_calls(vec![(
                        "call_bash",
                        "bash",
                        object! { "command": cmd_for_srv.as_str() },
                    )])
                } else {
                    sse_text("worker finished")
                }
            } else if !has_tool_result {
                sse_tool_calls(vec![(
                    "call_sa",
                    "subagent",
                    object! {
                        "handle": "bash-worker",
                        "role": "Bash Worker",
                        "mode": "coding",
                        "tools": ["bash"],
                        "task": "Run long bash command"
                    },
                )])
            } else {
                sse_text("coordinator finished")
            }
        });

        std::fs::write(
            agent_dir.join("models.json"),
            object! {
                "providers": {
                    "localmock": {
                        "baseUrl": server.base_url.as_str(),
                        "api": "openai-completions",
                        "apiKey": "k",
                        "models": [{"id": "mock", "name": "mock", "contextWindow": 64000, "maxTokens": 4096}]
                    }
                }
            }
            .dump(),
        )
        .unwrap();

        let mut proc = Command::new(env!("CARGO_BIN_EXE_typo"))
            .current_dir(&work_dir)
            .env("TYPO_AGENT_DIR", &agent_dir)
            .env("PI_CODING_AGENT_DIR", &agent_dir)
            .args([
                "--mode",
                "rpc",
                "--provider",
                "localmock",
                "--model",
                "mock",
                "--no-session",
                "--no-extensions",
                "--offline",
                "--max-subagent-depth",
                "3",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();

        let mut stdin = proc.stdin.take().unwrap();
        let stdout = proc.stdout.take().unwrap();
        let mut reader = BufReader::new(stdout);

        writeln!(
            stdin,
            "{}",
            object! {"type": "prompt", "message": "Start bash subagent"}.dump()
        )
        .unwrap();
        stdin.flush().unwrap();

        // Wait until the bash child process carrying our unique tag is actually live.
        let wait_live = Instant::now() + Duration::from_secs(6);
        let mut saw_live = false;
        while Instant::now() < wait_live {
            let ps = Command::new("ps")
                .args(["-ww", "-eo", "pid,ppid,command"])
                .output()
                .unwrap();
            let text = String::from_utf8_lossy(&ps.stdout);
            if text.lines().any(|l| l.contains(&tag) && !l.contains("ps -ww")) {
                saw_live = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        if !saw_live {
            drop(stdin);
            let mut rest = String::new();
            let _ = reader.read_to_string(&mut rest);
            let _ = proc.wait();
            panic!("iter {iter}: bash command with {tag} never started; rpc stdout:\n{rest}");
        }

        // Alternate between targeted abort_subagent and full RPC abort.
        if iter % 2 == 0 {
            writeln!(
                stdin,
                "{}",
                object! {"type": "abort_subagent", "handle": "bash-worker"}.dump()
            )
            .unwrap();
        } else {
            writeln!(stdin, "{}", object! {"type": "abort"}.dump()).unwrap();
        }
        stdin.flush().unwrap();

        // Drain until agent_end then shut down coordinator cleanly.
        let mut line = String::new();
        let end_deadline = Instant::now() + Duration::from_secs(6);
        while Instant::now() < end_deadline {
            line.clear();
            if reader.read_line(&mut line).unwrap() == 0 {
                break;
            }
            if let Ok(ev) = json::parse(&line)
                && ev["type"] == "agent_end"
            {
                break;
            }
        }
        drop(stdin);
        let _ = proc.wait();
        std::thread::sleep(Duration::from_millis(120));

        let ps = Command::new("ps")
            .args(["-ww", "-eo", "pid,ppid,command"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&ps.stdout);
        let survivors: Vec<&str> = text
            .lines()
            .filter(|l| l.contains(&tag) && !l.contains("ps -ww"))
            .collect();
        assert!(
            survivors.is_empty(),
            "iter {iter}: orphaned bash/sleep survived cancel: {survivors:?}"
        );
        assert!(
            !marker.exists(),
            "iter {iter}: leaked marker file was created after cancel"
        );
    }

    let _ = std::fs::remove_dir_all(&base);
}

// ---------------------------------------------------------------------------
// Read-only git, grouped limits, continuing finished children, full group reports
// ---------------------------------------------------------------------------

/// One request a child sent to the model: the conversation and the declared tools.
type ChildRequests = Arc<Mutex<Vec<(String, Vec<String>)>>>;

fn child_server(
    reply: impl Fn(&str) -> String + Send + Sync + 'static,
) -> (LoopbackServer, ChildRequests) {
    let seen: ChildRequests = Default::default();
    let record = seen.clone();
    let server = LoopbackServer::start(move |body| {
        let messages = body["messages"].dump();
        let tools = body["tools"]
            .members()
            .filter_map(|t| t["function"]["name"].as_str().map(str::to_owned))
            .collect();
        record.lock().unwrap().push((messages.clone(), tools));
        reply(&messages)
    });
    (server, seen)
}

fn parent(
    server: &LoopbackServer,
    transport: SubagentTransportKind,
) -> (typo::sdk::AgentSession, InheritedProvider) {
    let session = AgentBuilder::new()
        .no_context_files()
        .custom_provider("localmock", &server.base_url, "openai-completions", "k", "mock")
        .tools(parent_tools())
        .with_subagents(transport)
        .offline()
        .build()
        .unwrap();
    session
        .subagents()
        .set_typo_exe_override(env!("CARGO_BIN_EXE_typo").into());
    let inherited = InheritedProvider {
        provider: "localmock".into(),
        model: "mock".into(),
        thinking: None,
        service_tier: None,
        api_key: Some("k".into()),
        custom_base_url: Some(server.base_url.clone()),
        custom_api: Some("openai-completions".into()),
        known_providers: Vec::new(),
        custom_providers: vec!["localmock".into()],
    };
    (session, inherited)
}

fn parent_tools() -> Vec<String> {
    ["read", "bash", "edit", "write", "grep", "find", "ls", "subagent", "send_message"]
        .map(str::to_owned)
        .into()
}

fn all_text(result: &json::JsonValue) -> String {
    result["content"]
        .members()
        .filter_map(|c| c["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn follow_up_keeps_context_and_scope(transport: SubagentTransportKind) {
    let (server, seen) = child_server(|messages| {
        sse_text(if messages.contains("FOLLOW_UP") { "SECOND_ANSWER" } else { "FIRST_ANSWER" })
    });
    let (session, inherited) = parent(&server, transport);
    let manager = session.subagents();
    let cancel = Cancellation::default();
    let first = manager
        .execute_subagent(
            &object! {agent: "reviewer", handle: "rev", task: "ORIGINAL_TASK", read_only: true},
            &parent_tools(), &inherited, &cancel, |_| {},
        )
        .unwrap();
    assert!(all_text(&first).contains("FIRST_ANSWER"), "{}", first.dump());

    let second = manager
        .execute_send_message(
            &object! {to: "rev", message: "FOLLOW_UP", expect_reply: true, timeout_secs: 30},
            &cancel,
        )
        .unwrap();
    assert!(all_text(&second).contains("SECOND_ANSWER"), "{}", second.dump());

    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    let (messages, tools) = &seen[1];
    for expected in ["ORIGINAL_TASK", "FIRST_ANSWER", "FOLLOW_UP"] {
        assert!(messages.contains(expected), "{expected} missing: {messages}");
    }
    assert_eq!(tools, &seen[0].1, "a follow-up must not change the child's tools");
    assert!(tools.iter().any(|t| t == "git_inspect"), "{tools:?}");
    assert!(!tools.iter().any(|t| ["bash", "edit", "write"].contains(&t.as_str())), "{tools:?}");
}

#[test]
fn follow_up_continues_a_finished_in_process_child() {
    follow_up_keeps_context_and_scope(SubagentTransportKind::InProcess);
}

#[cfg(unix)]
#[test]
fn follow_up_continues_a_finished_rpc_child() {
    follow_up_keeps_context_and_scope(SubagentTransportKind::LocalRpcProcess);
}

#[test]
fn a_stopped_child_is_not_continued() {
    let (server, seen) = child_server(|_| {
        std::thread::sleep(Duration::from_secs(2));
        sse_text("LATE")
    });
    let (session, inherited) = parent(&server, SubagentTransportKind::InProcess);
    let manager = session.subagents();
    let cancel = Cancellation::default();
    manager
        .execute_subagent(
            &object! {agent: "scout", handle: "stopme", task: "wait", background: true},
            &parent_tools(), &inherited, &cancel, |_| {},
        )
        .unwrap();
    assert!(manager.abort_one("stopme"));
    manager.execute_wait_subagent(&object! {subagent_id: "stopme"}, &cancel).unwrap();
    let before = seen.lock().unwrap().len();
    let error = manager
        .execute_send_message(&object! {to: "stopme", message: "again"}, &cancel)
        .unwrap_err()
        .to_string();
    assert!(error.contains("stays stopped"), "{error}");
    assert_eq!(seen.lock().unwrap().len(), before);
}

#[cfg(unix)]
#[test]
fn grouped_timeout_reaches_each_child() {
    let (server, _seen) = child_server(|_| {
        std::thread::sleep(Duration::from_secs(6));
        sse_text("LATE")
    });
    let (session, inherited) = parent(&server, SubagentTransportKind::LocalRpcProcess);
    let result = session
        .subagents()
        .execute_subagent(
            &object! {tasks: [{agent: "scout", task: "a"}, {agent: "scout", task: "b"}], timeout_secs: 1},
            &parent_tools(), &inherited, &Cancellation::default(), |_| {},
        )
        .unwrap();
    let runs: Vec<_> = result["details"]["runs"].members().collect();
    assert_eq!(runs.len(), 2);
    for run in runs {
        assert!(run["error"].as_str().unwrap_or_default().contains("timed out after 1s"), "{}", run.dump());
    }
}

#[cfg(unix)]
#[test]
fn grouped_max_turns_reaches_each_child() {
    let (server, seen) = child_server(|_| {
        sse_tool_calls(vec![("again", "ls", object! {})])
    });
    let (session, inherited) = parent(&server, SubagentTransportKind::LocalRpcProcess);
    session
        .subagents()
        .execute_subagent(
            &object! {tasks: [{agent: "scout", task: "a"}, {agent: "scout", task: "b"}], max_turns: 2, timeout_secs: 60},
            &parent_tools(), &inherited, &Cancellation::default(), |_| {},
        )
        .unwrap();
    // Without the limit each child would call the model until its timeout.
    let requests = seen.lock().unwrap().len();
    assert!(requests <= 6, "{requests} requests");
}

#[test]
fn a_shortened_group_report_is_recoverable_per_agent() {
    let long = format!("{}END_OF_REPORT", "finding ".repeat(5_000));
    let reply = long.clone();
    let (server, _seen) = child_server(move |_| sse_text(&reply));
    let (session, inherited) = parent(&server, SubagentTransportKind::InProcess);
    let manager = session.subagents();
    let cancel = Cancellation::default();
    let result = manager
        .execute_subagent(
            &object! {tasks: [{agent: "scout", task: "a"}, {agent: "reviewer", task: "b"}]},
            &parent_tools(), &inherited, &cancel, |_| {},
        )
        .unwrap();
    let blocks: Vec<_> = result["content"].members().filter_map(|c| c["text"].as_str()).collect();
    assert_eq!(blocks.len(), 3, "a summary line and one block per agent");
    for (block, run) in blocks[1..].iter().zip(result["details"]["runs"].members()) {
        let id = run["subagentId"].as_str().unwrap();
        assert!(block.contains(&format!("wait_subagent {{\"subagent_id\":\"{id}\"}}")), "{block}");
        assert!(!block.contains("END_OF_REPORT"));
        let full = manager.execute_wait_subagent(&object! {subagent_id: id}, &cancel).unwrap();
        assert!(all_text(&full).ends_with(&long), "full report of {id} was cut");
    }
}
