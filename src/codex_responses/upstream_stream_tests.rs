//! Production Rust regressions for the upstream `openai-codex-stream` suite.
//!
//! The upstream suite mocks `fetch` and `WebSocket`.  These tests use the same
//! public wire surfaces instead: a loopback HTTP/1.1 server for Codex SSE and a
//! loopback WebSocket server for the cached socket transport.  Requests are
//! inspected after they leave the production code (including zstd bodies), and
//! responses are fed back through the normal provider path.

use super::websocket;
use crate::connection::Connection;
use crate::events::Events;
use crate::extensions::ProviderObserver;
use crate::provider::RequestOptions;
use json::{JsonValue as Value, object};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const TOKEN: &str = "eyJhbGciOiJub25lIn0.eyJodHRwczovL2FwaS5vcGVuYWkuY29tL2F1dGgiOiB7ImNoYXRncHRfYWNjb3VudF9pZCI6ICJhY2N0LXRlc3QifX0.sig";
const OTHER_TOKEN: &str = "eyJhbGciOiJub25lIn0.eyJodHRwczovL2FwaS5vcGVuYWkuY29tL2F1dGgiOiB7ImNoYXRncHRfYWNjb3VudF9pZCI6ICJvdGhlci1hY2NvdW50In19.sig";

#[derive(Clone)]
struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    withhold_headers: bool,
    split: Option<usize>,
    hold: Duration,
}

impl Reply {
    fn sse(body: impl Into<String>) -> Self {
        Self {
            status: 200,
            headers: vec![("content-type".into(), "text/event-stream".into())],
            body: body.into().into_bytes(),
            withhold_headers: false,
            split: None,
            hold: Duration::ZERO,
        }
    }
    fn status(status: u16, body: impl Into<String>) -> Self {
        Self {
            status,
            headers: vec![("content-type".into(), "application/json".into())],
            body: body.into().into_bytes(),
            withhold_headers: false,
            split: None,
            hold: Duration::ZERO,
        }
    }
    fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }
    fn without_headers(mut self) -> Self {
        self.withhold_headers = true;
        self
    }
    fn split(mut self, at: usize, hold: Duration) -> Self {
        self.split = Some(at);
        self.hold = hold;
        self
    }
}

#[derive(Clone)]
struct Request {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(String::as_str)
    }
    fn json(&self) -> Value {
        let bytes = match self.header("content-encoding") {
            Some(encoding) if encoding.contains("zstd") => {
                zstd::decode_all(&self.body[..]).unwrap()
            }
            _ => self.body.clone(),
        };
        json::parse(std::str::from_utf8(&bytes).unwrap()).unwrap()
    }
}

struct HttpServer {
    url: String,
    requests: Arc<Mutex<Vec<Request>>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl HttpServer {
    fn new(replies: Vec<Reply>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}/codex/responses", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let count = Arc::new(AtomicUsize::new(0));
        let handle = {
            let requests = Arc::clone(&requests);
            let stop = Arc::clone(&stop);
            let count = Arc::clone(&count);
            thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            stream.set_nonblocking(false).unwrap();
                            let requests = Arc::clone(&requests);
                            let count = Arc::clone(&count);
                            let replies = replies.clone();
                            thread::spawn(move || {
                                serve_http(stream, replies, count, requests);
                            });
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => break,
                    }
                }
            })
        };
        Self {
            url,
            requests,
            stop,
            handle: Some(handle),
        }
    }
    fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap().clone()
    }
}

impl Drop for HttpServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(
            self.url
                .trim_start_matches("http://")
                .split('/')
                .next()
                .unwrap(),
        );
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn read_http_request(stream: &mut TcpStream) -> Option<Request> {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut data = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        let read = stream.read(&mut chunk).ok()?;
        if read == 0 {
            return None;
        }
        data.extend_from_slice(&chunk[..read]);
        if let Some(index) = data.windows(4).position(|window| window == b"\r\n\r\n") {
            break index + 4;
        }
        if data.len() > 1 << 20 {
            return None;
        }
    };
    let head = std::str::from_utf8(&data[..head_end]).ok()?;
    let mut lines = head.split("\r\n");
    let mut request_line = lines.next()?.split_whitespace();
    let method = request_line.next()?.to_owned();
    let path = request_line.next()?.to_owned();
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
        }
    }
    if headers
        .get("expect")
        .is_some_and(|value| value.eq_ignore_ascii_case("100-continue"))
    {
        stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").ok()?;
    }
    let length = headers
        .get("content-length")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or_default();
    while data.len() < head_end + length {
        let read = stream.read(&mut chunk).ok()?;
        if read == 0 {
            break;
        }
        data.extend_from_slice(&chunk[..read]);
    }
    Some(Request {
        method,
        path,
        headers,
        body: data[head_end..head_end + length].to_vec(),
    })
}

fn serve_http(
    mut stream: TcpStream,
    replies: Vec<Reply>,
    count: Arc<AtomicUsize>,
    requests: Arc<Mutex<Vec<Request>>>,
) {
    let Some(request) = read_http_request(&mut stream) else {
        return;
    };
    requests.lock().unwrap().push(request);
    let index = count.fetch_add(1, Ordering::Relaxed);
    let reply = replies
        .get(index)
        .or_else(|| replies.last())
        .cloned()
        .unwrap_or_else(|| Reply::status(500, "{}"));
    if reply.withhold_headers {
        // Keep the connection open until the client cancels its header read.
        let _ = stream.read(&mut [0]);
        return;
    }
    let reason = match reply.status {
        200 => "OK",
        201 => "Created",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "Error",
    };
    let mut head = format!("HTTP/1.1 {} {}\r\n", reply.status, reason);
    for (name, value) in &reply.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str(&format!(
        "content-length: {}\r\nconnection: close\r\n\r\n",
        reply.body.len()
    ));
    if stream.write_all(head.as_bytes()).is_err() {
        return;
    }
    if let Some(at) = reply.split {
        let at = at.min(reply.body.len());
        if stream.write_all(&reply.body[..at]).is_err() {
            return;
        }
        let _ = stream.flush();
        thread::sleep(reply.hold);
        let _ = stream.write_all(&reply.body[at..]);
    } else {
        let _ = stream.write_all(&reply.body);
    }
    let _ = stream.flush();
    if !reply.hold.is_zero() {
        thread::sleep(reply.hold);
    }
}

fn text_events(text: &str) -> Vec<Value> {
    vec![
        object! {type:"response.output_item.added", output_index:0, item:{type:"message", id:"msg_1", role:"assistant", content:[]}},
        object! {type:"response.content_part.added", output_index:0, content_index:0, part:{type:"output_text", text:""}},
        object! {type:"response.output_text.delta", output_index:0, content_index:0, delta:text},
        object! {type:"response.output_item.done", output_index:0, item:{type:"message", id:"msg_1", role:"assistant", content:[{type:"output_text", text:text}]}},
    ]
}

fn completed(text: &str, tier: Option<&str>, usage: Value) -> Value {
    let service_tier = tier.unwrap_or("default");
    object! {
        type:"response.completed",
        response:{
            id:"resp_1",
            status:"completed",
            service_tier:service_tier,
            end_turn:true,
            output:[{type:"message", id:"msg_1", role:"assistant", content:[{type:"output_text", text:text}]}],
            usage:usage
        }
    }
}

fn default_usage() -> Value {
    object! {input_tokens:5, output_tokens:2, total_tokens:7}
}

fn sse(events: &[Value]) -> String {
    events
        .iter()
        .map(|event| format!("data: {}\n\n", event.dump()))
        .collect()
}

fn completion_sse(text: &str, tier: Option<&str>, usage: Value) -> String {
    let mut events = text_events(text);
    events.push(completed(text, tier, usage));
    sse(&events)
}

fn model(id: &str) -> Value {
    object! {
        id:id,
        name:id,
        api:"openai-codex-responses",
        provider:"openai-codex",
        baseUrl:"http://127.0.0.1",
        reasoning:true,
        input:["text"],
        cost:{input:1.0, output:2.0, cacheRead:0.0, cacheWrite:0.0},
        contextWindow:400000,
        maxTokens:128000
    }
}

fn user(text: &str) -> Value {
    object! {role:"user", content:text, timestamp:1}
}

fn transcript(system: Option<&str>, text: &str) -> Value {
    let mut messages = Vec::new();
    if let Some(system) = system {
        messages.push(object! {role:"system", content:system, timestamp:0});
    }
    messages.push(user(text));
    Value::from(messages)
}

fn assistant_message(model: &Value, text: &str, id: &str) -> Value {
    let signature = object! {v:1,id:id}.dump();
    object! {
        role:"assistant",
        content:[{type:"text",text:text,textSignature:signature.clone()}],
        api:model["api"].clone(),
        provider:model["provider"].clone(),
        model:model["id"].clone(),
        stopReason:"stop",
        timestamp:1
    }
}

#[derive(Clone)]
struct Run {
    session: Option<String>,
    retention: Option<String>,
    transport: String,
    tier: Option<String>,
    timeout: Option<u64>,
    connect_timeout: Option<u64>,
    max_retries: Option<u32>,
    max_delay: Option<u64>,
    thinking: &'static str,
    tool_choice: Option<Value>,
    system: Option<String>,
    key: String,
    cache_idle: Option<Duration>,
}

impl Default for Run {
    fn default() -> Self {
        Self {
            session: None,
            retention: None,
            transport: "sse".into(),
            tier: None,
            timeout: None,
            connect_timeout: None,
            max_retries: None,
            max_delay: None,
            thinking: "off",
            tool_choice: None,
            system: Some("You are a helpful assistant.".into()),
            key: TOKEN.into(),
            cache_idle: None,
        }
    }
}

impl Run {
    fn session(mut self, session: &str) -> Self {
        self.session = Some(session.into());
        self
    }
    fn retention(mut self, retention: &str) -> Self {
        self.retention = Some(retention.into());
        self
    }
    fn transport(mut self, transport: &str) -> Self {
        self.transport = transport.into();
        self
    }
    fn tier(mut self, tier: &str) -> Self {
        self.tier = Some(tier.into());
        self
    }
    fn timeout(mut self, timeout: u64) -> Self {
        self.timeout = Some(timeout);
        self
    }
    fn connect_timeout(mut self, timeout: u64) -> Self {
        self.connect_timeout = Some(timeout);
        self
    }
    fn retries(mut self, retries: u32, max_delay: u64) -> Self {
        self.max_retries = Some(retries);
        self.max_delay = Some(max_delay);
        self
    }
    fn thinking(mut self, thinking: &'static str) -> Self {
        self.thinking = thinking;
        self
    }
    fn tool_choice(mut self, choice: Value) -> Self {
        self.tool_choice = Some(choice);
        self
    }
    fn system(mut self, system: &str) -> Self {
        self.system = Some(system.into());
        self
    }
    fn key(mut self, key: &str) -> Self {
        self.key = key.into();
        self
    }
    fn cache_idle(mut self, idle: Duration) -> Self {
        self.cache_idle = Some(idle);
        self
    }
}

fn execute(
    server: &HttpServer,
    model: &Value,
    text: &str,
    run: &Run,
) -> (Result<(Value, String), crate::Error>, Events) {
    execute_observed(server, model, text, run, None)
}

fn execute_observed(
    server: &HttpServer,
    model: &Value,
    text: &str,
    run: &Run,
    observer: Option<&ProviderObserver<'_>>,
) -> (Result<(Value, String), crate::Error>, Events) {
    let mut connection =
        Connection::for_upstream_test(model.clone(), run.thinking, run.tool_choice.clone());
    connection.set_test_key(&run.key);
    connection.url = server.url.clone();
    connection.transport = run.transport.clone();
    connection.http_timeouts.provider = run.timeout;
    connection.websocket_connect_timeout_ms = run.connect_timeout;
    connection.websocket_cache_idle = run.cache_idle;
    connection.operation_service_tier = run.tier.clone().map(Value::from);
    if let Some(retries) = run.max_retries {
        connection.provider_retries.apply(&object! {
            maxRetries:retries,
            maxRetryDelayMs:run.max_delay.unwrap_or(60_000)
        });
    }
    let (messages, definitions) =
        crate::provider::wire_context(&transcript(run.system.as_deref(), text), model).unwrap();
    let options = RequestOptions {
        message_start: None,
        observer,
        output_limit: 0,
        block_images: false,
        cache_retention: run.retention.as_deref(),
        cache_session: run.session.as_deref(),
        sdk_hooks: None,
        request_metadata: None,
    };
    let mut stream = crate::stream::Stream::default();
    let events = Events::new(false);
    let result = crate::provider::complete(
        &connection,
        &messages,
        &definitions,
        &options,
        &mut stream,
        &events,
    );
    (result, events)
}

fn text_of(message: &Value) -> String {
    if let Some(text) = message["content"].as_str() {
        return text.to_owned();
    }
    message["content"]
        .members()
        .filter_map(|block| block["text"].as_str())
        .collect::<Vec<_>>()
        .join("")
}

fn request_body(server: &HttpServer, index: usize) -> Value {
    server
        .requests()
        .get(index)
        .expect("request captured")
        .json()
}

#[test]
fn upstream_codex_streams_sse_events_and_text() {
    let events = vec![
        object! {type:"response.output_item.added", item:{type:"message", id:"msg_1", role:"assistant", status:"in_progress", content:[]}},
        object! {type:"response.content_part.added", part:{type:"output_text", text:""}},
        object! {type:"response.output_text.delta", delta:"Hello"},
        object! {type:"response.output_item.done", item:{type:"message", id:"msg_1", role:"assistant", status:"completed", content:[{type:"output_text", text:"Hello"}]}},
        object! {type:"response.completed", response:{status:"completed", usage:{input_tokens:5, output_tokens:3, total_tokens:8, input_tokens_details:{cached_tokens:0}}}},
    ];
    let server = HttpServer::new(vec![Reply::sse(sse(&events))]);
    let mut listened = HashSet::new();
    listened.insert("provider_stream_event".into());
    let captured = Arc::new(Mutex::new(Vec::new()));
    let observer = ProviderObserver::for_capture(&listened, Arc::clone(&captured));
    let (result, _) = execute_observed(
        &server,
        &model("gpt-5.1-codex"),
        "Say hello",
        &Run::default(),
        Some(&observer),
    );
    let (message, stop) = result.unwrap();
    assert_eq!(stop, "stop");
    assert_eq!(text_of(&message), "Hello");
    let request = &server.requests()[0];
    assert_eq!(
        request.header("authorization"),
        Some(format!("Bearer {TOKEN}").as_str())
    );
    assert_eq!(request.header("chatgpt-account-id"), Some("acct-test"));
    assert_eq!(
        request.header("openai-beta"),
        Some("responses=experimental")
    );
    assert_eq!(request.header("originator"), Some("pi"));
    assert_eq!(request.header("user-agent"), Some(crate::connection::user_agent()));
    assert_eq!(request.header("accept"), Some("text/event-stream"));
    assert!(request.header("x-api-key").is_none());
    let captured = captured.lock().unwrap().clone();
    assert_eq!(captured.len(), events.len());
    assert_eq!(
        captured
            .iter()
            .map(|event| event["data"]["type"].as_str().unwrap())
            .collect::<Vec<_>>(),
        events
            .iter()
            .map(|event| event["type"].as_str().unwrap())
            .collect::<Vec<_>>()
    );
    for event in &captured {
        assert_eq!(event["type"], "provider_stream_event");
        assert_eq!(event["provider"], "openai-codex");
        assert_eq!(event["api"], "openai-codex-responses");
        assert_eq!(event["model"], "gpt-5.1-codex");
        assert_eq!(
            event["data"],
            events[captured.iter().position(|item| item == event).unwrap()]
        );
    }
}

#[test]
fn upstream_codex_streams_auto_websocket_events_and_end_turn() {
    let ws: Arc<WsHandler> = Arc::new(|_, socket, _| {
        for event in [
            object! {type:"response.output_item.added", item:{type:"message", id:"msg_1", role:"assistant", status:"in_progress", content:[]}},
            object! {type:"response.content_part.added", part:{type:"output_text", text:""}},
            object! {type:"response.output_text.delta", delta:"Hello"},
            object! {type:"response.output_item.done", item:{type:"message", id:"msg_1", role:"assistant", status:"completed", content:[{type:"output_text", text:"Hello"}]}},
            object! {type:"response.done", response:{status:"completed", end_turn:false, usage:default_usage()}},
        ] {
            ws_text(socket, &event);
        }
    });
    let server = CombinedServer::new(Arc::new(no_http), ws);
    let model = model("gpt-5.1-codex");
    let run = Run::default().transport("auto").session("session-auto");
    let mut listened = HashSet::new();
    listened.insert("provider_stream_event".into());
    let captured = Arc::new(Mutex::new(Vec::new()));
    let observer = ProviderObserver::for_capture(&listened, Arc::clone(&captured));
    let (result, _) = execute_combined_transcript_with(
        &server,
        &model,
        &transcript(Some("system"), "Say hello"),
        &run,
        Some(&observer),
    );
    let (message, stop) = result.unwrap();
    assert_eq!(stop, "stop");
    assert_eq!(text_of(&message), "Hello");
    assert_eq!(message["endTurn"], false);
    assert_eq!(server.connections(), 1);
    assert_eq!(server.http_requests().len(), 0);
    let headers = &server.connected_headers()[0];
    assert_eq!(headers["session-id"], "session-auto");
    assert_eq!(headers["x-client-request-id"], "session-auto");
    assert_eq!(headers["openai-beta"], "responses_websockets=2026-02-06");
    assert!(!headers.contains_key("session_id"));
    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    assert!(requests[0]["previous_response_id"].is_null());
    let captured = captured.lock().unwrap().clone();
    assert_eq!(
        captured
            .iter()
            .map(|event| event["data"]["type"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec![
            "response.output_item.added",
            "response.content_part.added",
            "response.output_text.delta",
            "response.output_item.done",
            "response.done",
        ]
    );
    assert!(captured.iter().all(|event| {
        event["type"] == "provider_stream_event"
            && event["provider"] == "openai-codex"
            && event["api"] == "openai-codex-responses"
            && event["model"] == "gpt-5.1-codex"
    }));
}

#[test]
fn upstream_codex_accepts_terminal_sse_event_without_trailing_blank_line() {
    let body = format!(
        "data: {}\n\ndata: {}\n\ndata: {}",
        text_events("Hello")[2].dump(),
        text_events("Hello")[3].dump(),
        completed("Hello", None, default_usage()).dump()
    );
    let server = HttpServer::new(vec![Reply::sse(body)]);
    let (result, _) = execute(
        &server,
        &model("gpt-5.1-codex"),
        "Say hello",
        &Run::default(),
    );
    let (message, stop) = result.unwrap();
    assert_eq!(stop, "stop");
    assert_eq!(text_of(&message), "Hello");
}

#[test]
fn upstream_codex_stops_reading_after_response_completed() {
    let mut events = text_events("Hello");
    let mut complete = completed("Hello", None, default_usage());
    complete["response"]["end_turn"] = Value::Boolean(false);
    events.push(complete);
    let body = format!("{}data: [DONE]\n\n", sse(&events));
    let server = HttpServer::new(vec![
        Reply::sse(body).split(usize::MAX, Duration::from_secs(2)),
    ]);
    let started = Instant::now();
    let (result, _) = execute(
        &server,
        &model("gpt-5.1-codex"),
        "Say hello",
        &Run::default(),
    );
    let (message, stop) = result.unwrap();
    assert_eq!(stop, "stop");
    assert_eq!(text_of(&message), "Hello");
    assert_eq!(message["endTurn"], false);
    assert!(started.elapsed() < Duration::from_millis(1500));
}

#[test]
fn upstream_codex_maps_response_incomplete_to_length() {
    let mut events = text_events("Hello");
    events.push(object! {
        type:"response.incomplete",
        response:{
            id:"resp_1",
            status:"incomplete",
            incomplete_details:{reason:"max_output_tokens"},
            output:[{type:"message", id:"msg_1", role:"assistant", content:[{type:"output_text", text:"Hello"}]}],
            usage:default_usage()
        }
    });
    let server = HttpServer::new(vec![
        Reply::sse(sse(&events)).split(usize::MAX, Duration::from_secs(2)),
    ]);
    let started = Instant::now();
    let (result, _) = execute(
        &server,
        &model("gpt-5.1-codex"),
        "Say hello",
        &Run::default(),
    );
    let (message, stop) = result.unwrap();
    assert_eq!(stop, "length");
    assert_eq!(text_of(&message), "Hello");
    assert!(started.elapsed() < Duration::from_millis(1500));
}

#[test]
fn upstream_codex_times_out_while_waiting_for_response_headers() {
    let server = HttpServer::new(vec![
        Reply::sse(completion_sse("Hello", None, default_usage()))
            .without_headers(),
    ]);
    let (result, _) = execute(
        &server,
        &model("gpt-5.1-codex"),
        "Say hello",
        &Run::default().timeout(1000),
    );
    let error = result.unwrap_err().to_string();
    assert_eq!(error, "Codex SSE response headers timed out after 1000ms");
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn upstream_codex_aborts_while_reading_the_response_body() {
    let mut events = text_events("one");
    events.push(object! {
        type:"response.output_text.delta",
        output_index:0,
        content_index:0,
        delta:"two"
    });
    let body = sse(&events);
    let split = body.find("delta\":\"two").unwrap();
    let server = HttpServer::new(vec![Reply::sse(body).split(split, Duration::from_secs(2))]);
    let (tx, rx) = mpsc::sync_channel(100);
    let model = model("gpt-5.1-codex");
    let mut connection = Connection::for_upstream_test(model.clone(), "off", None);
    connection.set_test_key(TOKEN);
    connection.url = server.url.clone();
    connection.transport = "sse".into();
    let messages = crate::provider::wire_context(&transcript(Some("system"), "Say hello"), &model)
        .unwrap()
        .0;
    let mut stream = crate::stream::Stream::default();
    let mut events = Events::new(false);
    events.channel = Some(tx);
    let cancel = events.cancel.clone();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let watched = Arc::clone(&seen);
    let watcher = thread::spawn(move || {
        let mut aborted = false;
        loop {
            match rx.recv_timeout(Duration::from_secs(3)) {
                Ok(crate::rpc::Input::Event(event)) if event["type"] == "message_update" => {
                    if let Some(delta) = event["assistantMessageEvent"]["delta"].as_str() {
                        watched.lock().unwrap().push(delta.to_owned());
                        if delta == "one" && !aborted {
                            aborted = true;
                            cancel.abort();
                        }
                    }
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
    });
    let result = crate::provider::complete(
        &connection,
        &messages,
        &Value::new_array(),
        &RequestOptions {
            message_start: None,
            observer: None,
            output_limit: 0,
            block_images: false,
            cache_retention: None,
            cache_session: None,
            sdk_hooks: None,
            request_metadata: None,
        },
        &mut stream,
        &events,
    );
    drop(events);
    watcher.join().unwrap();
    assert_eq!(result.unwrap_err().to_string(), "Request was aborted");
    assert_eq!(server.requests().len(), 1);
    let seen = seen.lock().unwrap();
    assert!(seen.iter().any(|delta| delta == "one"));
    assert!(!seen.iter().any(|delta| delta == "two"));
}

#[test]
fn upstream_codex_sends_session_and_cache_headers() {
    let server = HttpServer::new(vec![Reply::sse(completion_sse(
        "Hello",
        None,
        default_usage(),
    ))]);
    let session = "session-abc";
    let (result, _) = execute(
        &server,
        &model("gpt-5.1-codex"),
        "Say hello",
        &Run::default().session(session),
    );
    result.unwrap();
    let request = &server.requests()[0];
    assert_eq!(request.header("session-id"), Some(session));
    assert_eq!(request.header("x-client-request-id"), Some(session));
    assert!(request.header("session_id").is_none());
    let body = request.json();
    assert_eq!(body["prompt_cache_key"], session);
}

#[test]
fn upstream_codex_omits_cache_affinity_when_retention_is_none() {
    let server = HttpServer::new(vec![Reply::sse(completion_sse(
        "Hello",
        None,
        default_usage(),
    ))]);
    let (result, _) = execute(
        &server,
        &model("gpt-5.1-codex"),
        "Say hello",
        &Run::default().session("session-abc").retention("none"),
    );
    result.unwrap();
    let request = &server.requests()[0];
    assert!(request.header("session-id").is_none());
    assert!(request.header("x-client-request-id").is_none());
    let body = request.json();
    assert!(body["prompt_cache_key"].is_null());
}

#[test]
fn upstream_codex_clamps_prompt_cache_key_to_64_characters() {
    let server = HttpServer::new(vec![Reply::sse(completion_sse(
        "Hello",
        None,
        default_usage(),
    ))]);
    let long = "x".repeat(67);
    let (result, _) = execute(
        &server,
        &model("gpt-5.1-codex"),
        "Say hello",
        &Run::default().session(&long),
    );
    result.unwrap();
    assert_eq!(request_body(&server, 0)["prompt_cache_key"], "x".repeat(64));
}

#[test]
fn upstream_codex_clamps_session_id_header_to_64_characters() {
    let server = HttpServer::new(vec![Reply::sse(completion_sse(
        "Hello",
        None,
        default_usage(),
    ))]);
    let long = "x".repeat(67);
    let (result, _) = execute(
        &server,
        &model("gpt-5.1-codex"),
        "Say hello",
        &Run::default().session(&long),
    );
    result.unwrap();
    let request = &server.requests()[0];
    assert_eq!(request.header("session-id"), Some("x".repeat(64).as_str()));
    assert_eq!(
        request.header("x-client-request-id"),
        Some("x".repeat(64).as_str())
    );
}

#[test]
fn upstream_codex_honors_xhigh_reasoning_for_gpt_5_5() {
    let server = HttpServer::new(vec![Reply::sse(completion_sse(
        "Hello",
        None,
        default_usage(),
    ))]);
    let mut model = model("gpt-5.5");
    model["thinkingLevelMap"] = object! {xhigh:"xhigh"}.into();
    let thinking = crate::thinking::clamp(&model, "xhigh");
    assert_eq!(thinking, "xhigh");
    let (result, _) = execute(
        &server,
        &model,
        "Say hello",
        &Run::default().thinking(thinking),
    );
    result.unwrap();
    let body = request_body(&server, 0);
    assert_eq!(body["reasoning"]["effort"], "xhigh");
    assert_eq!(body["reasoning"]["summary"], "auto");
}

#[test]
fn upstream_codex_sends_required_tool_choice() {
    let server = HttpServer::new(vec![Reply::sse(completion_sse(
        "Hello",
        None,
        default_usage(),
    ))]);
    let (result, _) = execute(
        &server,
        &model("gpt-5.1-codex"),
        "Say hello",
        &Run::default().tool_choice(Value::from("required")),
    );
    result.unwrap();
    assert_eq!(request_body(&server, 0)["tool_choice"], "required");
}

#[test]
fn upstream_codex_sends_strict_tools_and_constrained_sampling() {
    let server = HttpServer::new(vec![Reply::sse(completion_sse(
        "Hello",
        None,
        default_usage(),
    ))]);
    let model = model("gpt-5.5");
    let mut connection = Connection::for_upstream_test(model.clone(), "off", None);
    connection.set_test_key(TOKEN);
    connection.url = server.url.clone();
    connection.transport = "sse".into();
    let messages = crate::provider::wire_context(&transcript(Some("system"), "Say hello"), &model)
        .unwrap()
        .0;
    let definitions = crate::provider::tool_declarations(
        &json::parse(
            r#"[{"name":"optional","description":"Optional","parameters":{"type":"object","properties":{"value":{"type":"string"}}},"constrainedSampling":false},{"name":"strict","description":"Strict","parameters":{"type":"object","properties":{"value":{"type":"string"}},"additionalProperties":false},"constrainedSampling":{"type":"json_schema","strict":"prefer"}}]"#,
        )
        .unwrap(),
    );
    let options = RequestOptions {
        message_start: None,
        observer: None,
        output_limit: 0,
        block_images: false,
        cache_retention: None,
        cache_session: None,
        sdk_hooks: None,
        request_metadata: None,
    };
    let mut stream = crate::stream::Stream::default();
    let events = Events::new(false);
    crate::provider::complete(
        &connection,
        &messages,
        &definitions,
        &options,
        &mut stream,
        &events,
    )
    .unwrap();
    let body = request_body(&server, 0);
    assert_eq!(body["tools"][0]["type"], "function");
    assert_eq!(body["tools"][0]["name"], "optional");
    assert_eq!(body["tools"][0]["strict"], Value::Null);
    assert_eq!(body["tools"][1]["type"], "function");
    assert_eq!(body["tools"][1]["name"], "strict");
    assert_eq!(body["tools"][1]["strict"], true);
    assert_eq!(body["tool_choice"], "auto");
    assert_eq!(body["parallel_tool_calls"], true);
}

#[test]
fn upstream_codex_clamps_minimal_reasoning_for_gpt_5_3_codex() {
    upstream_codex_minimal_clamp("gpt-5.3-codex");
}

#[test]
fn upstream_codex_clamps_minimal_reasoning_for_gpt_5_4() {
    upstream_codex_minimal_clamp("gpt-5.4");
}

#[test]
fn upstream_codex_clamps_minimal_reasoning_for_gpt_5_5() {
    upstream_codex_minimal_clamp("gpt-5.5");
}

fn upstream_codex_minimal_clamp(id: &str) {
    let server = HttpServer::new(vec![Reply::sse(completion_sse(
        "Hello",
        None,
        default_usage(),
    ))]);
    let mut model = model(id);
    model["thinkingLevelMap"] = object! {minimal:"low"}.into();
    let thinking = crate::thinking::clamp(&model, "minimal");
    let (result, _) = execute(
        &server,
        &model,
        "Say hello",
        &Run::default().thinking(thinking),
    );
    result.unwrap();
    let body = request_body(&server, 0);
    assert_eq!(body["reasoning"]["effort"], "low");
    assert_eq!(body["reasoning"]["summary"], "auto");
}

fn service_tier_case(id: &str, tier: &str, input: f64, output: f64) {
    let server = HttpServer::new(vec![Reply::sse(completion_sse(
        "Hello",
        Some("default"),
        object! {input_tokens:1_000_000, output_tokens:1_000_000, total_tokens:2_000_000},
    ))]);
    let (result, events) = execute(&server, &model(id), "Say hello", &Run::default().tier(tier));
    let (_, stop) = result.unwrap();
    assert_eq!(stop, "stop");
    assert_eq!(request_body(&server, 0)["service_tier"], tier);
    let usage = events.test_usage();
    assert_eq!(usage["cost"]["input"], input);
    assert_eq!(usage["cost"]["output"], output);
    assert_eq!(usage["cost"]["total"], input + output);
}

#[test]
fn upstream_codex_applies_flex_service_tier_pricing_for_gpt_5_1_codex() {
    service_tier_case("gpt-5.1-codex", "flex", 0.5, 1.0);
}

#[test]
fn upstream_codex_applies_priority_service_tier_pricing_for_gpt_5_1_codex() {
    service_tier_case("gpt-5.1-codex", "priority", 2.0, 4.0);
}

#[test]
fn upstream_codex_applies_flex_service_tier_pricing_for_gpt_5_5() {
    service_tier_case("gpt-5.5", "flex", 0.5, 1.0);
}

#[test]
fn upstream_codex_applies_priority_service_tier_pricing_for_gpt_5_5() {
    service_tier_case("gpt-5.5", "priority", 2.5, 5.0);
}

#[test]
fn upstream_codex_omits_session_headers_when_session_is_absent() {
    let server = HttpServer::new(vec![Reply::sse(completion_sse(
        "Hello",
        None,
        default_usage(),
    ))]);
    let (result, _) = execute(
        &server,
        &model("gpt-5.1-codex"),
        "Say hello",
        &Run::default(),
    );
    result.unwrap();
    let request = &server.requests()[0];
    assert!(request.header("session-id").is_none());
    assert!(request.header("x-client-request-id").is_none());
    assert!(request.json()["prompt_cache_key"].is_null());
}

// ---------------------------------------------------------------------------
// Cached WebSocket transport
// ---------------------------------------------------------------------------

struct PrefixedStream {
    prefix: Vec<u8>,
    at: usize,
    inner: TcpStream,
}

impl Read for PrefixedStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.at < self.prefix.len() {
            let count = (self.prefix.len() - self.at).min(buf.len());
            buf[..count].copy_from_slice(&self.prefix[self.at..self.at + count]);
            self.at += count;
            Ok(count)
        } else {
            self.inner.read(buf)
        }
    }
}

impl Write for PrefixedStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.inner.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

type Ws = tungstenite::WebSocket<PrefixedStream>;
type WsHandler = dyn Fn(usize, &mut Ws, &Value) + Send + Sync;

struct CombinedServer {
    url: String,
    requests: Arc<Mutex<Vec<Value>>>,
    request_records: Arc<Mutex<Vec<(usize, Value)>>>,
    http_requests: Arc<Mutex<Vec<Request>>>,
    connected_headers: Arc<Mutex<Vec<HashMap<String, String>>>>,
    connections: Arc<AtomicUsize>,
    closed: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    ws_delay: Arc<AtomicU64>,
    handle: Option<thread::JoinHandle<()>>,
}

impl CombinedServer {
    fn new(http: Arc<dyn Fn(Request) -> Reply + Send + Sync>, ws: Arc<WsHandler>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}/codex/responses", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let request_records = Arc::new(Mutex::new(Vec::new()));
        let http_requests = Arc::new(Mutex::new(Vec::new()));
        let connected_headers = Arc::new(Mutex::new(Vec::new()));
        let connections = Arc::new(AtomicUsize::new(0));
        let closed = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let ws_delay = Arc::new(AtomicU64::new(0));
        let handle = {
            let requests = Arc::clone(&requests);
            let request_records = Arc::clone(&request_records);
            let http_requests = Arc::clone(&http_requests);
            let connected_headers = Arc::clone(&connected_headers);
            let connections = Arc::clone(&connections);
            let closed = Arc::clone(&closed);
            let stop = Arc::clone(&stop);
            let ws_delay = Arc::clone(&ws_delay);
            thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            stream.set_nonblocking(false).unwrap();
                            stream
                                .set_read_timeout(Some(Duration::from_secs(5)))
                                .unwrap();
                            let mut first = [0u8; 4];
                            let mut got = 0;
                            while got < 4 {
                                match stream.peek(&mut first[got..]) {
                                    Ok(0) => break,
                                    Ok(read) => got += read,
                                    Err(error)
                                        if error.kind() == std::io::ErrorKind::WouldBlock =>
                                    {
                                        thread::sleep(Duration::from_millis(2));
                                    }
                                    Err(_) => break,
                                }
                            }
                            if got < 4 {
                                continue;
                            }
                            let requests = Arc::clone(&requests);
                            let request_records = Arc::clone(&request_records);
                            let http_requests = Arc::clone(&http_requests);
                            let connected_headers = Arc::clone(&connected_headers);
                            let connections = Arc::clone(&connections);
                            let closed = Arc::clone(&closed);
                            let http = Arc::clone(&http);
                            let ws = Arc::clone(&ws);
                            let ws_delay = Arc::clone(&ws_delay);
                            thread::spawn(move || {
                                if &first == b"GET " {
                                    let delay = ws_delay.load(Ordering::Relaxed);
                                    if delay > 0 {
                                        thread::sleep(Duration::from_millis(delay));
                                    }
                                    let id = connections.fetch_add(1, Ordering::Relaxed);
                                    let prefixed = PrefixedStream {
                                        prefix: Vec::new(),
                                        at: 0,
                                        inner: stream,
                                    };
                                    let headers = Arc::clone(&connected_headers);
                                    let mut socket = match tungstenite::accept_hdr(
                                        prefixed,
                                        |request: &tungstenite::handshake::server::Request,
                                         response: tungstenite::handshake::server::Response|
                                         -> Result<
                                            tungstenite::handshake::server::Response,
                                            tungstenite::handshake::server::ErrorResponse,
                                        > {
                                            headers.lock().unwrap().push(
                                                request
                                                    .headers()
                                                    .iter()
                                                    .filter_map(|(name, value)| {
                                                        Some((
                                                            name.as_str().to_owned(),
                                                            value.to_str().ok()?.to_owned(),
                                                        ))
                                                    })
                                                    .collect(),
                                            );
                                            Ok(response)
                                        },
                                    ) {
                                        Ok(socket) => socket,
                                        Err(error) => {
                                            eprintln!("WS ACCEPT ERROR: {error:?}");
                                            return;
                                        }
                                    };
                                    loop {
                                        let message = match socket.read() {
                                            Ok(message) => message,
                                            Err(_) => break,
                                        };
                                        let text = match message {
                                            tungstenite::Message::Text(text) => text.to_string(),
                                            tungstenite::Message::Close(_) => {
                                                closed.fetch_add(1, Ordering::Relaxed);
                                                break;
                                            }
                                            _ => continue,
                                        };
                                        let Ok(body) = json::parse(&text) else {
                                            break;
                                        };
                                        requests.lock().unwrap().push(body.clone());
                                        request_records.lock().unwrap().push((id, body.clone()));
                                        ws(id, &mut socket, &body);
                                    }
                                } else {
                                    let Some(request) = read_http_request(&mut stream) else {
                                        return;
                                    };
                                    http_requests.lock().unwrap().push(request.clone());
                                    let reply = http(request);
                                    write_reply(&mut stream, reply);
                                }
                            });
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => break,
                    }
                }
            })
        };
        Self {
            url,
            requests,
            request_records,
            http_requests,
            connected_headers,
            connections,
            closed,
            stop,
            ws_delay,
            handle: Some(handle),
        }
    }
    fn with_ws_delay(self, delay: Duration) -> Self {
        self.ws_delay
            .store(delay.as_millis() as u64, Ordering::Relaxed);
        self
    }
    fn requests(&self) -> Vec<Value> {
        self.requests.lock().unwrap().clone()
    }
    fn request_records(&self) -> Vec<(usize, Value)> {
        self.request_records.lock().unwrap().clone()
    }
    fn http_requests(&self) -> Vec<Request> {
        self.http_requests.lock().unwrap().clone()
    }
    fn connected_headers(&self) -> Vec<HashMap<String, String>> {
        self.connected_headers.lock().unwrap().clone()
    }
    fn connections(&self) -> usize {
        self.connections.load(Ordering::Relaxed)
    }
    fn closed(&self) -> usize {
        self.closed.load(Ordering::Relaxed)
    }
    fn wait_closed(&self, expected: usize) {
        let started = Instant::now();
        while self.closed() < expected && started.elapsed() < Duration::from_secs(2) {
            thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for CombinedServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(
            self.url
                .trim_start_matches("http://")
                .split('/')
                .next()
                .unwrap(),
        );
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn write_reply(stream: &mut TcpStream, reply: Reply) {
    let mut head = format!(
        "HTTP/1.1 {} OK\r\ncontent-length: {}\r\nconnection: close\r\n",
        reply.status,
        reply.body.len()
    );
    for (name, value) in &reply.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    if stream.write_all(head.as_bytes()).is_ok() {
        let _ = stream.write_all(&reply.body);
        let _ = stream.flush();
    }
}

fn ws_text(socket: &mut Ws, value: &Value) {
    let _ = socket.send(tungstenite::Message::Text(value.dump().into()));
}

fn no_http(_: Request) -> Reply {
    Reply::status(500, "{}")
}

fn execute_combined(
    server: &CombinedServer,
    model: &Value,
    text: &str,
    run: &Run,
) -> (Result<(Value, String), crate::Error>, Events) {
    let transcript = transcript(run.system.as_deref(), text);
    execute_combined_transcript(server, model, &transcript, run)
}

fn execute_combined_transcript(
    server: &CombinedServer,
    model: &Value,
    transcript: &Value,
    run: &Run,
) -> (Result<(Value, String), crate::Error>, Events) {
    execute_combined_transcript_with(server, model, transcript, run, None)
}

fn execute_combined_transcript_with(
    server: &CombinedServer,
    model: &Value,
    transcript: &Value,
    run: &Run,
    observer: Option<&ProviderObserver<'_>>,
) -> (Result<(Value, String), crate::Error>, Events) {
    let mut connection =
        Connection::for_upstream_test(model.clone(), run.thinking, run.tool_choice.clone());
    connection.set_test_key(&run.key);
    connection.url = server.url.clone();
    connection.transport = run.transport.clone();
    connection.http_timeouts.provider = run.timeout;
    connection.websocket_connect_timeout_ms = run.connect_timeout;
    connection.websocket_cache_idle = run.cache_idle;
    connection.operation_service_tier = run.tier.clone().map(Value::from);
    if let Some(retries) = run.max_retries {
        connection.provider_retries.apply(&object! {
            maxRetries:retries,
            maxRetryDelayMs:run.max_delay.unwrap_or(60_000)
        });
    }
    let (messages, definitions) = crate::provider::wire_context(transcript, model).unwrap();
    let options = RequestOptions {
        message_start: None,
        observer,
        output_limit: 0,
        block_images: false,
        cache_retention: run.retention.as_deref(),
        cache_session: run.session.as_deref(),
        sdk_hooks: None,
        request_metadata: None,
    };
    let mut stream = crate::stream::Stream::default();
    let events = Events::new(false);
    let result = crate::provider::complete(
        &connection,
        &messages,
        &definitions,
        &options,
        &mut stream,
        &events,
    );
    (result, events)
}

fn ws_completion(text: &str, response_id: &str, previous: Option<&str>) -> Vec<Value> {
    let mut created = object! {
        type:"response.created",
        response:{id:response_id, status:"in_progress", output:[]}
    };
    if let Some(previous) = previous {
        created["previous_response_id"] = previous.into();
    }
    vec![
        created,
        object! {type:"response.output_item.added", output_index:0, item:{type:"message", id:"msg_1", role:"assistant", content:[]}},
        object! {type:"response.output_text.delta", output_index:0, content_index:0, delta:text},
        object! {type:"response.output_item.done", output_index:0, item:{type:"message", id:"msg_1", role:"assistant", content:[{type:"output_text", text:text}]}},
        object! {
            type:"response.completed",
            response:{
                id:response_id,
                status:"completed",
                end_turn:true,
                output:[{type:"message", id:"msg_1", role:"assistant", content:[{type:"output_text", text:text}]}],
                usage:default_usage()
            }
        },
    ]
}

fn ws_send_completion(socket: &mut Ws, text: &str, response_id: &str) {
    for event in ws_completion(text, response_id, None) {
        ws_text(socket, &event);
    }
}

#[test]
fn upstream_codex_scopes_cached_websockets_by_account() {
    let ws: Arc<WsHandler> = Arc::new(|_, socket, _| {
        ws_send_completion(socket, "Hello", "resp_1");
    });
    let server = CombinedServer::new(Arc::new(no_http), ws);
    let model = model("gpt-5.1-codex");
    let run = Run::default().transport("websocket").session("shared");
    execute_combined(&server, &model, "First", &run).0.unwrap();
    execute_combined(&server, &model, "Second", &run.clone().key(OTHER_TOKEN))
        .0
        .unwrap();
    execute_combined(&server, &model, "Third", &run).0.unwrap();
    assert_eq!(server.connections(), 2);
    let headers = server.connected_headers();
    assert_eq!(headers[0]["chatgpt-account-id"], "acct-test");
    assert_eq!(headers[1]["chatgpt-account-id"], "other-account");
    assert_eq!(headers[0]["authorization"], format!("Bearer {TOKEN}"));
    assert_eq!(headers[1]["authorization"], format!("Bearer {OTHER_TOKEN}"));
    assert_eq!(server.requests().len(), 3);
    assert_eq!(server.http_requests().len(), 0);
}

#[test]
fn upstream_codex_closes_one_shot_websockets_when_cache_is_disabled() {
    let ws: Arc<WsHandler> = Arc::new(|_, socket, _| {
        ws_send_completion(socket, "Hello", "resp_1");
    });
    let server = CombinedServer::new(Arc::new(no_http), ws);
    let model = model("gpt-5.1-codex");
    let run = Run::default()
        .transport("websocket")
        .session("one-shot")
        .retention("none");
    execute_combined(&server, &model, "First", &run).0.unwrap();
    execute_combined(&server, &model, "Second", &run).0.unwrap();
    assert_eq!(server.connections(), 2);
    server.wait_closed(2);
    assert_eq!(server.closed(), 2);
    assert_eq!(server.http_requests().len(), 0);
    assert!(
        server
            .requests()
            .iter()
            .all(|body| body["prompt_cache_key"].is_null())
    );
}

#[test]
fn upstream_codex_opens_a_fresh_cached_websocket_before_the_age_limit() {
    let ws: Arc<WsHandler> = Arc::new(|_, socket, _| {
        ws_send_completion(socket, "Hello", "resp_1");
    });
    let server = CombinedServer::new(Arc::new(no_http), ws);
    let model = model("gpt-5.1-codex");
    let run = Run::default()
        .transport("websocket-cached")
        .session("aged-session");
    let mut conversation = transcript(run.system.as_deref(), "First");
    execute_combined_transcript(&server, &model, &conversation, &run)
        .0
        .unwrap();
    conversation
        .push(assistant_message(&model, "Hello", "msg_1"))
        .unwrap();
    conversation.push(user("Now finish")).unwrap();
    websocket::age_session_cache_for_test(
        "openai-codex",
        "acct-test",
        "aged-session",
        Duration::from_secs(56 * 60),
    );
    execute_combined_transcript(&server, &model, &conversation, &run)
        .0
        .unwrap();
    assert_eq!(server.connections(), 2);
    let stats = super::stats::snapshot("aged-session").unwrap();
    assert_eq!(stats["connectionsCreated"], 2);
    assert_eq!(stats["connectionsReused"], 0);
    let records = server.request_records();
    assert_eq!(
        records.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
        vec![0, 1]
    );
    assert!(
        records
            .iter()
            .all(|(_, body)| body["previous_response_id"].is_null())
    );
}

#[test]
fn upstream_codex_falls_back_to_sse_when_websocket_connect_times_out() {
    let http: Arc<dyn Fn(Request) -> Reply + Send + Sync> =
        Arc::new(|_| Reply::sse(completion_sse("Hello", None, default_usage())));
    let ws: Arc<WsHandler> = Arc::new(|_, socket, _| {
        ws_send_completion(socket, "late", "resp_late");
    });
    let server = CombinedServer::new(http, ws).with_ws_delay(Duration::from_millis(300));
    let model = model("gpt-5.1-codex");
    let (result, _) = execute_combined(
        &server,
        &model,
        "Say hello",
        &Run::default()
            .transport("auto")
            .session("connect-timeout")
            .connect_timeout(30),
    );
    let (message, stop) = result.unwrap();
    assert_eq!(stop, "stop");
    assert_eq!(text_of(&message), "Hello");
    assert_eq!(server.http_requests().len(), 1);
}

#[test]
fn upstream_codex_reconnects_once_when_websocket_hits_the_connection_limit() {
    let ws: Arc<WsHandler> = Arc::new(|id, socket, _| {
        if id == 0 {
            ws_text(
                socket,
                &object! {type:"error", code:"websocket_connection_limit_reached", message:"limit"},
            );
        } else {
            ws_send_completion(socket, "Recovered", "resp_2");
        }
    });
    let server = CombinedServer::new(Arc::new(no_http), ws);
    let model = model("gpt-5.1-codex");
    let (result, _) = execute_combined(
        &server,
        &model,
        "Say hello",
        &Run::default().transport("websocket").session("limit"),
    );
    let (message, stop) = result.unwrap();
    assert_eq!(stop, "stop");
    assert_eq!(text_of(&message), "Recovered");
    assert_eq!(server.connections(), 2);
}

#[test]
fn upstream_codex_falls_back_to_sse_when_websocket_is_idle_before_first_event() {
    let http: Arc<dyn Fn(Request) -> Reply + Send + Sync> =
        Arc::new(|_| Reply::sse(completion_sse("Hello", None, default_usage())));
    // Accept the upgrade and deliberately send no events.
    let ws: Arc<WsHandler> = Arc::new(|_, _, _| {});
    let server = CombinedServer::new(http, ws);
    let model = model("gpt-5.1-codex");
    let (result, _) = execute_combined(
        &server,
        &model,
        "Say hello",
        &Run::default()
            .transport("auto")
            .session("idle-before")
            .timeout(1000),
    );
    let (message, stop) = result.unwrap();
    assert_eq!(stop, "stop");
    assert_eq!(text_of(&message), "Hello");
    assert_eq!(server.http_requests().len(), 1);
}

#[test]
fn upstream_codex_reports_websocket_idle_timeout_after_stream_starts() {
    let ws: Arc<WsHandler> = Arc::new(|_, socket, _| {
        ws_text(
            socket,
            &object! {type:"response.output_item.added", output_index:0, item:{type:"message", id:"msg_1", role:"assistant", content:[]}},
        );
        // Leave the started stream open, just like the pinned mock WebSocket.
    });
    let server = CombinedServer::new(Arc::new(no_http), ws);
    let model = model("gpt-5.1-codex");
    let (result, _) = execute_combined(
        &server,
        &model,
        "Say hello",
        &Run::default()
            .transport("auto")
            .session("idle-after")
            .timeout(1000),
    );
    let error = result.unwrap_err().to_string();
    assert_eq!(error, "WebSocket idle timeout after 1000ms");
    assert_eq!(server.http_requests().len(), 0);
}

#[test]
fn upstream_codex_sends_only_input_deltas_on_cached_websocket_continuations() {
    let ws: Arc<WsHandler> = Arc::new(|_, socket, body| {
        let response_id = if body["previous_response_id"].is_null() {
            "resp_1"
        } else {
            "resp_2"
        };
        ws_send_completion(socket, "Done", response_id);
    });
    let server = CombinedServer::new(Arc::new(no_http), ws);
    let model = model("gpt-5.1-codex");
    let run = Run::default()
        .transport("websocket-cached")
        .session("delta");
    let mut conversation = transcript(run.system.as_deref(), "First");
    let (first, _) = execute_combined_transcript(&server, &model, &conversation, &run);
    first.unwrap();
    let _ = conversation.push(assistant_message(&model, "Done", "msg_1"));
    let _ = conversation.push(user("Second"));
    execute_combined_transcript(&server, &model, &conversation, &run)
        .0
        .unwrap();
    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(server.connections(), 1);
    assert_eq!(requests[1]["previous_response_id"], "resp_1");
    let input = requests[1]["input"].members().collect::<Vec<_>>();
    assert_eq!(input.len(), 1);
    assert_eq!(input[0]["role"], "user");
    assert_eq!(input[0]["content"][0]["text"], "Second");
}

#[test]
fn upstream_codex_recovers_from_previous_response_not_found_on_websocket() {
    let full_requests = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&full_requests);
    let ws: Arc<WsHandler> = Arc::new(move |_, socket, body| {
        if body["previous_response_id"].is_null() {
            let attempt = seen.fetch_add(1, Ordering::SeqCst);
            ws_send_completion(socket, if attempt == 0 { "Hello" } else { "Recovered" }, "resp_1");
        } else {
            ws_text(
                socket,
                &object! {type:"error", code:"previous_response_not_found", message:"not found"},
            );
        }
    });
    let server = CombinedServer::new(Arc::new(no_http), ws);
    let model = model("gpt-5.1-codex");
    let run = Run::default()
        .transport("websocket-cached")
        .session("recover-ws");
    let mut conversation = transcript(run.system.as_deref(), "First");
    let (first, _) = execute_combined_transcript(&server, &model, &conversation, &run);
    first.unwrap();
    let _ = conversation.push(assistant_message(&model, "Hello", "msg_1"));
    let _ = conversation.push(user("Second"));
    let (result, _) = execute_combined_transcript(&server, &model, &conversation, &run);
    // The production transport retries the full request on a new socket, so the
    // scripted server can distinguish the recovered completion from the first.
    let (message, stop) = result.unwrap();
    assert_eq!(stop, "stop");
    assert_eq!(text_of(&message), "Recovered");
    assert_eq!(server.http_requests().len(), 0);
    assert_eq!(server.requests().len(), 3);
    assert_eq!(server.connections(), 2);
    let records = server.request_records();
    assert_eq!(
        records.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
        vec![0, 0, 1]
    );
    assert!(records[0].1["previous_response_id"].is_null());
    assert_eq!(records[1].1["previous_response_id"], "resp_1");
    assert_eq!(records[1].1["input"].members().collect::<Vec<_>>().len(), 1);
    assert!(records[2].1["previous_response_id"].is_null());
    assert_eq!(records[2].1["input"].members().collect::<Vec<_>>().len(), 3);
    assert_eq!(records[2].1["input"][2]["role"], "user");
    assert_eq!(records[2].1["input"][2]["content"][0]["text"], "Second");
}

#[test]
fn upstream_codex_recovers_a_missing_continuation_with_a_full_retry_then_sse() {
    let http: Arc<dyn Fn(Request) -> Reply + Send + Sync> =
        Arc::new(|_| Reply::sse(completion_sse("Hello", None, default_usage())));
    let ws: Arc<WsHandler> = Arc::new(|id, socket, body| {
        if id == 0 && body["previous_response_id"].is_null() {
            ws_send_completion(socket, "Hello", "resp_1");
        } else if id == 0 {
            ws_text(
                socket,
                &object! {type:"error", code:"previous_response_not_found", message:"not found"},
            );
        } else {
            let _ = socket.close(None);
        }
    });
    let server = CombinedServer::new(http, ws);
    let model = model("gpt-5.1-codex");
    let run = Run::default()
        .transport("websocket-cached")
        .session("missing-continuation-sse");
    let mut conversation = transcript(run.system.as_deref(), "First");
    let (first, _) = execute_combined_transcript(&server, &model, &conversation, &run);
    first.unwrap();
    let _ = conversation.push(assistant_message(&model, "Hello", "msg_1"));
    let _ = conversation.push(user("Second"));
    let (result, _) = execute_combined_transcript(&server, &model, &conversation, &run);
    let (message, stop) = result.unwrap();
    assert_eq!(stop, "stop");
    assert_eq!(text_of(&message), "Hello");
    assert_eq!(server.connections(), 2);
    assert_eq!(server.requests().len(), 3);
    let records = server.request_records();
    assert_eq!(
        records.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
        vec![0, 0, 1]
    );
    assert_eq!(records[1].1["previous_response_id"], "resp_1");
    assert_eq!(records[1].1["input"].members().collect::<Vec<_>>().len(), 1);
    assert!(records[2].1["previous_response_id"].is_null());
    assert_eq!(records[2].1["input"].members().collect::<Vec<_>>().len(), 3);
    assert_eq!(server.http_requests().len(), 1);
}

// ---------------------------------------------------------------------------
// HTTP retries
// ---------------------------------------------------------------------------

#[test]
fn upstream_codex_honors_retry_after_milliseconds() {
    assert_eq!(
        crate::provider::classifier_http::server_delay_at(
            &object! {"retry-after-ms":"1500"},
            1_800_000_000
        ),
        Some(1_500.0)
    );
    let server = HttpServer::new(vec![
        Reply::status(429, r#"{"error":"rate limited"}"#).header("retry-after-ms", "10"),
        Reply::sse(completion_sse("Hello", None, default_usage())),
    ]);
    let started = Instant::now();
    let (result, _) = execute(
        &server,
        &model("gpt-5.1-codex"),
        "Say hello",
        &Run::default().retries(1, 60_000),
    );
    result.unwrap();
    assert_eq!(server.requests().len(), 2);
    assert!(started.elapsed() >= Duration::from_millis(10));
}

#[test]
fn upstream_codex_parses_retry_after_seconds() {
    let now = 1_800_000_000;
    assert_eq!(
        crate::provider::classifier_http::server_delay_at(&object! {"retry-after":"60"}, now),
        Some(60_000.0)
    );
    assert_eq!(
        crate::provider::classifier_http::server_delay_at(&Value::Null, now),
        None
    );
}

#[test]
fn upstream_codex_parses_retry_after_http_date() {
    let now = crate::session::parse_timestamp("2026-05-13T00:00:00Z").unwrap();
    assert_eq!(
        crate::provider::classifier_http::server_delay_at(
            &object! {"retry-after":httpdate(now as i64 / 1000 + 45)},
            now
        ),
        Some(45_000.0)
    );
    assert_eq!(
        crate::provider::classifier_http::server_delay_at(
            &object! {"retry-after":httpdate(now as i64 / 1000)},
            now
        ),
        Some(0.0)
    );
    assert_eq!(
        crate::provider::classifier_http::server_delay_at(
            &object! {"retry-after":httpdate(now as i64 / 1000 - 45)},
            now
        ),
        Some(0.0)
    );
}

fn httpdate(seconds: i64) -> String {
    // RFC 7231 IMF-fixdate, using a tiny civil-from-days conversion.
    let days = seconds.div_euclid(86_400);
    let rem = seconds.rem_euclid(86_400);
    let (hour, minute, second) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    let weekdays = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    let months = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!(
        "{}, {:02} {} {} {:02}:{:02}:{:02} GMT",
        weekdays[days.rem_euclid(7) as usize],
        d,
        months[(m - 1) as usize],
        y,
        hour,
        minute,
        second
    )
}

#[test]
fn upstream_codex_rejects_retry_after_above_the_configured_maximum() {
    let server = HttpServer::new(vec![
        Reply::status(429, "{}").header("retry-after", "2"),
        Reply::sse(completion_sse("Hello", None, default_usage())),
    ]);
    let (result, _) = execute(
        &server,
        &model("gpt-5.1-codex"),
        "Say hello",
        &Run::default().retries(3, 1_000),
    );
    assert_eq!(
        result.unwrap_err().to_string(),
        "Server requested 2s retry delay (max: 1s)"
    );
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn upstream_codex_rejects_retry_after_above_the_configured_maximum_for_503() {
    let server = HttpServer::new(vec![
        Reply::status(503, "{}").header("retry-after", "2"),
        Reply::sse(completion_sse("Hello", None, default_usage())),
    ]);
    let (result, _) = execute(
        &server,
        &model("gpt-5.1-codex"),
        "Say hello",
        &Run::default().retries(3, 1_000),
    );
    assert_eq!(
        result.unwrap_err().to_string(),
        "Server requested 2s retry delay (max: 1s)"
    );
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn upstream_codex_compresses_sse_request_bodies_with_zstd() {
    let server = HttpServer::new(vec![Reply::sse(completion_sse(
        "Hello",
        None,
        default_usage(),
    ))]);
    let mut system = String::new();
    for _ in 0..200 {
        system.push_str("You are a helpful assistant with a long prompt. ");
    }
    let (result, _) = execute(
        &server,
        &model("gpt-5.1-codex"),
        "Say hello",
        &Run::default().system(&system),
    );
    result.unwrap();
    let request = &server.requests()[0];
    assert_eq!(request.header("content-encoding"), Some("zstd"));
    assert_eq!(
        request.json()["input"][0]["content"][0]["text"],
        "Say hello"
    );

    let (result, _) = execute(&server, &model("gpt-5.1-codex"), "hi", &Run::default());
    result.unwrap();
    let request = &server.requests()[1];
    assert_eq!(request.header("content-encoding"), Some("zstd"));
    assert_eq!(request.json()["input"][0]["content"][0]["text"], "hi");
}

#[test]
fn upstream_codex_uses_exponential_backoff_without_retry_after() {
    let server = HttpServer::new(vec![
        Reply::status(429, r#"{"error":"rate limited"}"#),
        Reply::status(429, r#"{"error":"rate limited"}"#),
        Reply::status(429, r#"{"error":"rate limited"}"#),
        Reply::sse(completion_sse("Hello", None, default_usage())),
    ]);
    let started = Instant::now();
    let (result, _) = execute(
        &server,
        &model("gpt-5.1-codex"),
        "Say hello",
        &Run::default().retries(3, 60_000),
    );
    result.unwrap();
    assert_eq!(
        [0, 1, 2, 3].map(crate::provider::codex_backoff_delay),
        [1_000, 2_000, 4_000, 8_000]
    );
    assert_eq!(server.requests().len(), 4);
    assert!(started.elapsed() >= Duration::from_millis(6_500));
}

fn wait_until(label: &str, condition: impl Fn() -> bool) {
    let started = Instant::now();
    while !condition() && started.elapsed() < Duration::from_secs(2) {
        thread::sleep(Duration::from_millis(5));
    }
    assert!(condition(), "timed out waiting for {label}");
}

#[test]
fn upstream_codex_closes_an_idle_cached_websocket_without_a_later_request() {
    let session = "idle-without-request";
    websocket::clear_fallback_for_test(session);
    let ws = Arc::new(|_: usize, socket: &mut Ws, _: &Value| {
        ws_send_completion(socket, "idle reply", "resp_idle");
    }) as Arc<WsHandler>;
    let server = CombinedServer::new(Arc::new(no_http), ws);
    let model = model("gpt-5.1-codex");
    let run = Run::default()
        .session(session)
        .transport("auto")
        // 500ms, not 150. The `closed() == 0` assertion below states that the idle timer has NOT
        // fired yet, which no scheduler promises: on run 52343823216 the linux-x86-64 job took
        // longer than 150ms to get from the reply to that line and failed with `left: 1, right:
        // 0`, with nothing wrong. `wait_closed` and `wait_until` both allow 2s, so a 500ms window
        // still leaves four times the idle period to observe the close itself.
        //
        // This widens the margin rather than removing the race: an assertion that a timer has not
        // yet fired is timing-dependent by nature. Asserting the hold positively instead - a
        // second request inside the window reusing the connection - would remove it, but that is
        // a different test from this one, which is about the idle close happening unprompted.
        .cache_idle(Duration::from_millis(500));
    let (result, _) = execute_combined(&server, &model, "Say hello", &run);
    assert_eq!(text_of(&result.unwrap().0), "idle reply");
    assert_eq!(server.connections(), 1);
    assert_eq!(server.requests().len(), 1);
    assert_eq!(server.closed(), 0, "the cached socket must still be open before the idle window");
    server.wait_closed(1);
    assert_eq!(server.closed(), 1);
    assert_eq!(server.connections(), 1);
    assert_eq!(server.requests().len(), 1);
    wait_until("idle cache entry removal", || {
        websocket::cached_entry_count_for_test(session) == 0
    });
}

#[test]
fn upstream_codex_replaces_a_server_closed_cached_websocket_instead_of_falling_back() {
    let session = "server-closed-cache";
    websocket::clear_fallback_for_test(session);
    let ws = Arc::new(|_: usize, socket: &mut Ws, _: &Value| {
        ws_send_completion(socket, "closed reply", "resp_closed");
        let _ = socket.close(None);
    }) as Arc<WsHandler>;
    let server = CombinedServer::new(Arc::new(no_http), ws);
    let model = model("gpt-5.1-codex");
    let run = Run::default().session(session).transport("auto");

    let (result, _) = execute_combined(&server, &model, "first", &run);
    assert_eq!(text_of(&result.unwrap().0), "closed reply");
    assert_eq!(server.connections(), 1);
    assert_eq!(server.requests().len(), 1);

    // The server closed the cached socket after its response. Reusing it would
    // fail and force SSE fallback; Pi must notice the pending close first.
    let (result, _) = execute_combined(&server, &model, "second", &run);
    assert_eq!(text_of(&result.unwrap().0), "closed reply");
    assert_eq!(server.connections(), 2);
    assert_eq!(server.requests().len(), 2);
    assert_eq!(server.http_requests().len(), 0);
    assert!(!websocket::fallback_active_for_test(session));
    server.wait_closed(1);
    websocket::clear_fallback_for_test(session);
}

#[test]
fn upstream_codex_concurrent_accounts_keep_their_own_cached_connection() {
    let session = "concurrent-accounts";
    websocket::clear_fallback_for_test(session);
    let released = Arc::new((Mutex::new(false), Condvar::new()));
    let ws = {
        let released = Arc::clone(&released);
        Arc::new(move |id: usize, socket: &mut Ws, _: &Value| {
            if id == 0 {
                let (lock, ready) = &*released;
                let mut released = lock.lock().unwrap();
                while !*released {
                    released = ready.wait(released).unwrap();
                }
            }
            let reply = if id == 0 { "account A" } else { "account B" };
            ws_send_completion(socket, reply, "resp_account");
        }) as Arc<WsHandler>
    };
    let server = CombinedServer::new(Arc::new(no_http), ws);
    let model = model("gpt-5.1-codex");
    let run_a = Run::default().session(session).transport("auto").key(TOKEN);
    let run_b = Run::default()
        .session(session)
        .transport("auto")
        .key(OTHER_TOKEN);

    thread::scope(|scope| {
        let first_a = scope.spawn(|| {
            let (result, _) = execute_combined(&server, &model, "a1", &run_a);
            assert_eq!(text_of(&result.unwrap().0), "account A");
        });
        wait_until("first account websocket request", || {
            server.requests().len() == 1
        });
        assert_eq!(server.connections(), 1);

        let first_b = scope.spawn(|| {
            let (result, _) = execute_combined(&server, &model, "b1", &run_b);
            assert_eq!(text_of(&result.unwrap().0), "account B");
        });
        first_b.join().unwrap();
        assert_eq!(server.connections(), 2);
        assert_eq!(server.requests().len(), 2);

        {
            let (lock, ready) = &*released;
            *lock.lock().unwrap() = true;
            ready.notify_all();
        }
        first_a.join().unwrap();

        let (result, _) = execute_combined(&server, &model, "a2", &run_a);
        assert_eq!(text_of(&result.unwrap().0), "account A");
        let (result, _) = execute_combined(&server, &model, "b2", &run_b);
        assert_eq!(text_of(&result.unwrap().0), "account B");
    });

    let ids: Vec<_> = server
        .request_records()
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(ids, vec![0, 1, 0, 1]);
    assert_eq!(server.connections(), 2);
    let headers = server.connected_headers();
    assert_eq!(headers[0]["chatgpt-account-id"], "acct-test");
    assert_eq!(headers[1]["chatgpt-account-id"], "other-account");
}

#[test]
fn upstream_codex_fallback_survives_without_any_cached_socket() {
    let session = "fallback-without-socket";
    websocket::clear_fallback_for_test(session);
    let http =
        Arc::new(|_: Request| Reply::sse(completion_sse("fallback reply", None, default_usage())));
    let ws = Arc::new(|_: usize, socket: &mut Ws, _: &Value| {
        let _ = socket.close(None);
    }) as Arc<WsHandler>;
    let server = CombinedServer::new(http, ws);
    let model = model("gpt-5.1-codex");
    let run = Run::default().session(session).transport("auto");

    let (result, _) = execute_combined(&server, &model, "first", &run);
    assert_eq!(text_of(&result.unwrap().0), "fallback reply");
    assert!(websocket::fallback_active_for_test(session));
    assert_eq!(server.connections(), 1);
    assert_eq!(server.http_requests().len(), 1);
    assert_eq!(websocket::cached_entry_count_for_test(session), 0);

    let (result, _) = execute_combined(&server, &model, "second", &run);
    assert_eq!(text_of(&result.unwrap().0), "fallback reply");
    assert_eq!(server.connections(), 1);
    assert_eq!(server.requests().len(), 1);
    assert_eq!(server.http_requests().len(), 2);

    websocket::close_session(session);
    assert_eq!(websocket::cached_entry_count_for_test(session), 0);
    assert!(websocket::fallback_active_for_test(session));
    let (result, _) = execute_combined(&server, &model, "third", &run);
    assert_eq!(text_of(&result.unwrap().0), "fallback reply");
    assert_eq!(server.connections(), 1);
    assert_eq!(server.requests().len(), 1);
    assert_eq!(server.http_requests().len(), 3);
    websocket::clear_fallback_for_test(session);
}

// Keep the websocket module's public surface exercised from this test module so
// the test build does not warn about unused helpers in small configurations.
#[allow(dead_code)]
fn _ws_type_anchor(_: websocket::Options) {}
