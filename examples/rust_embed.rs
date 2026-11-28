//! Self-contained offline example of embedding Typo directly inside a Rust
//! application using `typo::AgentBuilder`, `typo::AgentSession`, streaming
//! `typo::StreamEvent`s, and a native in-process Rust `typo::CustomTool`.
//!
//! Run with:
//!   cargo run --locked --example rust_embed

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;
use typo::{AgentBuilder, CustomTool, StreamEvent, object};

/// Minimal mock OpenAI Chat Completions server for offline demonstration.
/// Turn 1 asks Typo to call the native Rust `lookup_metric` tool; Turn 2 returns
/// a final answer incorporating the tool result.
fn spawn_mock_openai_server() -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let base_url = format!("http://127.0.0.1:{}/v1", addr.port());

    let handle = thread::spawn(move || {
        for turn in 0..2 {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut reader = BufReader::new(stream.try_clone().expect("clone stream"));
            let mut content_length = 0usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some((k, v)) = line.split_once(':')
                    && k.eq_ignore_ascii_case("content-length")
                {
                    content_length = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; content_length];
            if content_length > 0 {
                let _ = reader.read_exact(&mut body);
            }
            let req = String::from_utf8_lossy(&body);

            let sse = if turn == 0 {
                concat!(
                    "data: {\"id\":\"chatcmpl-1\",\"object\":\"chat.completion.chunk\",\"model\":\"demo-model\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"tool_calls\":[{\"index\":0,\"id\":\"call_rust_1\",\"type\":\"function\",\"function\":{\"name\":\"lookup_metric\",\"arguments\":\"{\\\"metric\\\":\\\"throughput_tps\\\"}\"}}]},\"finish_reason\":null}]}\n\n",
                    "data: {\"id\":\"chatcmpl-1\",\"object\":\"chat.completion.chunk\",\"model\":\"demo-model\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
                    "data: [DONE]\n\n"
                )
                .to_owned()
            } else {
                let saw_value = req.contains("4200 tok/s");
                let text = if saw_value {
                    "Measured throughput_tps is 4200 tok/s (from native Rust tool)."
                } else {
                    "Did not see expected tool output."
                };
                format!(
                    "data: {{\"id\":\"chatcmpl-2\",\"object\":\"chat.completion.chunk\",\"model\":\"demo-model\",\"choices\":[{{\"index\":0,\"delta\":{{\"role\":\"assistant\",\"content\":\"{text}\"}},\"finish_reason\":null}}]}}\n\n\
                     data: {{\"id\":\"chatcmpl-2\",\"object\":\"chat.completion.chunk\",\"model\":\"demo-model\",\"choices\":[{{\"index\":0,\"delta\":{{}},\"finish_reason\":\"stop\"}}]}}\n\n\
                     data: [DONE]\n\n"
                )
            };

            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                sse.len(),
                sse
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
    });

    (base_url, handle)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (base_url, server) = spawn_mock_openai_server();

    // Register a native in-process Rust tool (zero subprocesses, zero Node.js).
    let tool_calls = Arc::new(Mutex::new(Vec::<String>::new()));
    let recorded = tool_calls.clone();
    let metric_tool = CustomTool::new(
        "lookup_metric",
        "Look up a live runtime telemetry metric in-process.",
        object! {
            "type": "object",
            "properties": {
                "metric": { "type": "string", "description": "Metric name" }
            },
            "required": ["metric"]
        },
        move |args| {
            let metric = args["metric"].as_str().unwrap_or("unknown").to_owned();
            recorded.lock().unwrap().push(metric.clone());
            Ok(format!("{metric} = 4200 tok/s"))
        },
    );

    let mut session = AgentBuilder::new()
        .custom_provider("local-mock", base_url, "openai-completions", "test-key", "demo-model")
        .no_builtin_tools()
        .offline()
        .in_memory()
        .with_tool(metric_tool)
        .build()?;

    println!(
        "Embedded Typo session ready: provider={:?} model={:?}",
        session.provider(),
        session.model()
    );

    let events = Arc::new(Mutex::new(Vec::<String>::new()));
    let ev = events.clone();
    let reply = session.prompt_with_events(
        "Check throughput_tps using lookup_metric.",
        move |event| match event {
            StreamEvent::ToolStart { name, .. } => {
                ev.lock().unwrap().push(format!("tool_start:{name}"));
            }
            StreamEvent::ToolEnd { name, is_error, .. } => {
                ev.lock()
                    .unwrap()
                    .push(format!("tool_end:{name}:err={is_error}"));
            }
            StreamEvent::TextDelta(delta) => {
                ev.lock().unwrap().push(format!("text:{delta}"));
            }
            StreamEvent::TurnEnd => {
                ev.lock().unwrap().push("turn_end".into());
            }
            _ => {}
        },
    )?;

    let _ = server.join();

    println!("Assistant reply: {}", reply.text);
    println!("Native Rust tool invocations: {:?}", *tool_calls.lock().unwrap());
    println!("Streamed events captured: {}", events.lock().unwrap().len());

    assert!(reply.text.contains("4200 tok/s"), "unexpected reply: {}", reply.text);
    assert_eq!(*tool_calls.lock().unwrap(), vec!["throughput_tps"]);
    println!("rust_embed: OK");
    Ok(())
}
