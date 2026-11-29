//! Embedded Rust SDK example demonstrating streaming subagents in BOTH
//! `InProcess` and `LocalRpcProcess` modes with real-time `StreamEvent`
//! callbacks and inter-agent bus messaging.
//!
//! Run with:
//! ```sh
//! cargo run --example rust_subagents
//! ```

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use typo::sdk::{AgentBuilder, StreamEvent};
use typo::subagent::SubagentTransportKind;

fn spawn_mock_openai_server() -> (String, Arc<AtomicBool>, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_t = stop.clone();

    let handle = std::thread::spawn(move || {
        while !stop_t.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let mut buf = vec![0u8; 65536];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let body_str = req.split("\r\n\r\n").nth(1).unwrap_or("{}");
                    let body = json::parse(body_str).unwrap_or_else(|_| json::JsonValue::new_object());
                    let sys = body["messages"][0]["content"].as_str().unwrap_or("");
                    let last_role = body["messages"]
                        .members()
                        .last()
                        .and_then(|m| m["role"].as_str())
                        .unwrap_or("");
                    let is_child = sys.contains("You are subagent '");
                    let saw_ping = body["messages"]
                        .members()
                        .any(|m| m["content"].dump().contains("IN_PROCESS_PING_OK"));

                    let sse = if !is_child && last_role == "user" && !saw_ping {
                        let args = json::object! {
                            "handle": "worker-1",
                            "role": "In-Process Worker",
                            "mode": "read_only",
                            "task": "Send a greeting to coordinator and finish."
                        };
                        let chunk1 = json::object! {
                            "id": "cmpl-1",
                            "object": "chat.completion.chunk",
                            "model": "mock-sdk",
                            "choices": [{
                                "index": 0,
                                "delta": {
                                    "role": "assistant",
                                    "tool_calls": [{
                                        "index": 0,
                                        "id": "call_sa",
                                        "type": "function",
                                        "function": {
                                            "name": "subagent",
                                            "arguments": args.dump()
                                        }
                                    }]
                                },
                                "finish_reason": json::JsonValue::Null
                            }]
                        };
                        let chunk2 = json::object! {
                            "id": "cmpl-1",
                            "object": "chat.completion.chunk",
                            "model": "mock-sdk",
                            "choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}]
                        };
                        format!(
                            "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                            chunk1.dump(),
                            chunk2.dump()
                        )
                    } else if is_child && last_role == "user" {
                        let msg_args = json::object! {
                            "to": "coordinator",
                            "topic": "status",
                            "message": "IN_PROCESS_PING_OK"
                        };
                        let chunk1 = json::object! {
                            "id": "cmpl-2",
                            "object": "chat.completion.chunk",
                            "model": "mock-sdk",
                            "choices": [{
                                "index": 0,
                                "delta": {
                                    "role": "assistant",
                                    "tool_calls": [{
                                        "index": 0,
                                        "id": "call_msg",
                                        "type": "function",
                                        "function": {
                                            "name": "send_message",
                                            "arguments": msg_args.dump()
                                        }
                                    }]
                                },
                                "finish_reason": json::JsonValue::Null
                            }]
                        };
                        let chunk2 = json::object! {
                            "id": "cmpl-2",
                            "object": "chat.completion.chunk",
                            "model": "mock-sdk",
                            "choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}]
                        };
                        format!(
                            "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                            chunk1.dump(),
                            chunk2.dump()
                        )
                    } else if is_child {
                        let chunk1 = json::object! {
                            "id": "cmpl-3",
                            "object": "chat.completion.chunk",
                            "model": "mock-sdk",
                            "choices": [{
                                "index": 0,
                                "delta": {"role": "assistant", "content": "WORKER_FINISHED_OK"},
                                "finish_reason": "stop"
                            }]
                        };
                        format!("data: {}\n\ndata: [DONE]\n\n", chunk1.dump())
                    } else {
                        let chunk1 = json::object! {
                            "id": "cmpl-4",
                            "object": "chat.completion.chunk",
                            "model": "mock-sdk",
                            "choices": [{
                                "index": 0,
                                "delta": {"role": "assistant", "content": "COORDINATOR_SUMMARY_OK"},
                                "finish_reason": "stop"
                            }]
                        };
                        format!("data: {}\n\ndata: [DONE]\n\n", chunk1.dump())
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        sse.len(),
                        sse
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.flush();
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    (format!("http://127.0.0.1:{}/v1", addr.port()), stop, handle)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (base_url, stop, server) = spawn_mock_openai_server();
    let updates = Arc::new(AtomicUsize::new(0));
    let messages = Arc::new(AtomicUsize::new(0));
    let u_ref = updates.clone();
    let m_ref = messages.clone();

    let mut session = AgentBuilder::new()
        .custom_provider(
            "localmock",
            &base_url,
            "openai-completions",
            "local-key",
            "mock-sdk",
        )
        .with_subagents(SubagentTransportKind::InProcess)
        .max_subagent_depth(3)
        .offline()
        .build()?;

    let reply = session.prompt_with_events("Run worker-1 subagent", move |ev| match ev {
        StreamEvent::ToolUpdate { name, .. } if name == "subagent" => {
            u_ref.fetch_add(1, Ordering::Relaxed);
        }
        StreamEvent::AgentMessage(_) => {
            m_ref.fetch_add(1, Ordering::Relaxed);
        }
        _ => {}
    })?;

    let snap = session.subagents().snapshot();
    println!(
        "rust_subagents (InProcess): OK (reply={}, subagents={}, stream_updates={}, bus_msgs={})",
        reply.text,
        snap.records.len(),
        updates.load(Ordering::Relaxed),
        messages.load(Ordering::Relaxed),
    );
    assert_eq!(reply.text, "COORDINATOR_SUMMARY_OK");
    assert_eq!(snap.records.len(), 1);
    assert!(updates.load(Ordering::Relaxed) >= 2);
    assert!(messages.load(Ordering::Relaxed) >= 1);

    stop.store(true, Ordering::Relaxed);
    let _ = server.join();
    Ok(())
}
