use super::{
    http::{BatchFrame, BatchReplies, Http},
    stdio::StdioTransport,
};
use crate::Error;
use json::{JsonValue as Value, object};
use std::{
    collections::HashSet,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

type ProgressCallback<'a> = dyn FnMut(&Value) -> Result<(), Error> + 'a;

#[cfg(all(test, unix))]
mod batch_tests {
    use super::*;

    #[test]
    fn routes_out_of_order_responses_and_progress_past_invalid_frames() {
        let script = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/mcp_out_of_order.py"
        );
        let config = object! {command:"python3",args:[script],timeout:5,env:{MCP_BATCH_NOISE:"1"}};
        let (mut client, _, _) =
            Client::connect("batch", &config, None, &std::env::current_dir().unwrap()).unwrap();
        let mut progress = Vec::new();
        let results = client
            .request_batch_with_progress(
                "tools/call",
                vec![
                    object! {name:"first",arguments:{}},
                    object! {name:"second",arguments:{}},
                ],
                &crate::provider::Cancellation::default(),
                |index, params| {
                    progress.push((index, params["message"].to_string()));
                    Ok(())
                },
                |_, _| Ok(()),
            )
            .unwrap();
        assert_eq!(progress, [(1, "second".into()), (0, "first".into())]);
        assert_eq!(results[0].as_ref().unwrap()["content"][0]["text"], "first");
        assert_eq!(results[1].as_ref().unwrap()["content"][0]["text"], "second");
        assert!(client.request("ping", object! {}).unwrap().is_object());
    }

    #[test]
    fn an_oversized_message_closes_the_connection_and_names_the_server() {
        // Answers the handshake, then a line over the limit; stays up.
        let script = r#"
import sys, json
for line in sys.stdin:
    m = json.loads(line)
    if m.get("method") == "initialize":
        r = {"protocolVersion": "2025-06-18", "capabilities": {}, "serverInfo": {"name": "big", "version": "1"}}
        print(json.dumps({"jsonrpc": "2.0", "id": m["id"], "result": r}), flush=True)
    elif "id" in m:
        print("x" * (17 * 1024 * 1024), flush=True)
"#;
        let config = object! {command:"python3",args:["-c",script],timeout:20};
        let (mut client, _, _) =
            Client::connect("big", &config, None, &std::env::temp_dir()).unwrap();
        let said = client.request("ping", object! {}).unwrap_err().to_string();
        assert!(said.starts_with("MCP server \"big\": ") && said.contains("exceeds"), "{said}");
        assert!(client.is_closed());
    }

    /// A listener that takes connections and never answers. The receiver reports
    /// each one that the client closes, which it does when its curl has ended.
    fn silent_listener() -> (String, std::sync::mpsc::Receiver<()>) {
        use std::io::Read as _;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/mcp", listener.local_addr().unwrap());
        let (closed, seen) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for mut peer in listener.incoming().flatten() {
                let closed = closed.clone();
                std::thread::spawn(move || {
                    let mut buf = [0; 4096];
                    while peer.read(&mut buf).is_ok_and(|n| n > 0) {}
                    let _ = closed.send(());
                });
            }
        });
        (url, seen)
    }

    #[test]
    fn cancelling_ends_a_handshake_and_a_request_the_server_never_answers() {
        let cwd = std::env::current_dir().unwrap();
        for handshake in [true, false] {
            let (url, closed) = silent_listener();
            // An authorization header keeps the stored sign-ins out of the test.
            let config = object! {url:url,headers:{authorization:"Bearer test"},timeout:30};
            let cancel = crate::provider::Cancellation::default();
            let stop = cancel.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(500));
                stop.abort();
            });
            let began = Instant::now();
            let error = if handshake {
                Client::connect_with_cancel("silent", &config, None, &cwd, Some(&cancel))
                    .err()
                    .unwrap()
            } else {
                let mut client = Client {
                    server_name: "silent".into(),
                    instructions: String::new(),
                    offered_tools: Vec::new(),
                    transport: Transport::Http(Box::new(
                        Http::new("silent", &config, None).unwrap(),
                    )),
                    root: workspace_root(&cwd),
                    request_ids: Default::default(),
                    tools_changed: false,
                    tool_refresh: None,
                    http_tool_refresh: None,
                    refreshed_tools: None,
                    timeout: Duration::from_secs(30),
                    has_tools: false,
                    established: true,
                    recovering_session: false,
                    closed: false,
                };
                client
                    .request_with_cancel("ping", object! {}, Some(&cancel))
                    .unwrap_err()
            };
            assert_eq!(error.to_string(), "MCP request aborted");
            assert!(began.elapsed() < Duration::from_secs(5), "{:?}", began.elapsed());
            closed
                .recv_timeout(Duration::from_secs(2))
                .expect("the curl child must be gone");
        }
    }

    #[test]
    fn a_slow_result_handler_does_not_expire_a_buffered_reply() {
        let script = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/mcp_out_of_order.py"
        );
        let config = object! {command:"python3",args:[script],timeout:5};
        let (mut client, _, _) =
            Client::connect("batch", &config, None, &std::env::current_dir().unwrap()).unwrap();
        client.timeout = Duration::from_millis(500);
        let results = client
            .request_batch_with_progress(
                "tools/call",
                vec![
                    object! {name:"first",arguments:{}},
                    object! {name:"second",arguments:{}},
                ],
                &crate::provider::Cancellation::default(),
                |_, _| Ok(()),
                |index, result| {
                    assert!(result.is_ok());
                    if index == 1 {
                        std::thread::sleep(Duration::from_millis(600));
                    }
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(results[0].as_ref().unwrap()["content"][0]["text"], "first");
        assert_eq!(results[1].as_ref().unwrap()["content"][0]["text"], "second");
    }

    #[test]
    fn cancelling_a_pending_batch_keeps_the_connection_usable() {
        let script = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/mcp_out_of_order.py"
        );
        let config = object! {command:"python3",args:[script],timeout:5,env:{MCP_BATCH_HOLD:"1"}};
        let (mut client, _, _) =
            Client::connect("batch", &config, None, &std::env::current_dir().unwrap()).unwrap();
        let cancellation = crate::provider::Cancellation::with_timeout(Duration::from_millis(100));
        let mut completion_order = Vec::new();
        let results = client
            .request_batch_with_progress(
                "tools/call",
                vec![
                    object! {name:"first",arguments:{}},
                    object! {name:"second",arguments:{}},
                ],
                &cancellation,
                |_, _| Ok(()),
                |index, _| {
                    completion_order.push(index);
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(results[0].as_ref().unwrap_err(), "MCP request aborted");
        assert_eq!(results[1].as_ref().unwrap_err(), "MCP request aborted");
        assert_eq!(completion_order, [0, 1]);
        assert!(client.request("ping", object! {}).unwrap().is_object());
    }
}

#[derive(Default)]
pub(super) struct Batch {
    pending: std::collections::BTreeMap<u64, PendingCall>,
    buffered: Option<BatchFrame>,
    http_replies: BatchReplies,
}

struct PendingCall {
    index: usize,
    method: &'static str,
    params: Value,
    started: Instant,
    cancel: Option<crate::provider::Cancellation>,
    session_generation: u64,
    session_recovered: bool,
}

impl Batch {
    pub(super) fn pending_indices(self) -> impl Iterator<Item = usize> {
        self.pending.into_values().map(|call| call.index)
    }

    fn complete(&mut self, id: u64) -> Option<PendingCall> {
        self.http_replies.finish(id);
        self.pending.remove(&id)
    }
}

#[derive(Default)]
pub(super) struct Pages {
    cursors: HashSet<String>,
    names: HashSet<String>,
    pub(super) items: Vec<Value>,
}

impl Pages {
    pub(super) fn append(
        &mut self,
        // Named in the warning about a tool listed twice.
        server: &str,
        method: &str,
        key: &str,
        page: &Value,
    ) -> Result<Option<Value>, Error> {
        for item in page[key].members() {
            // A provider refuses a request that declares one tool name twice.
            if key == "tools"
                && let Some(name) = item["name"].as_str()
                && !self.names.insert(name.to_owned())
            {
                eprintln!("Warning: MCP: {server}: lists the tool \"{name}\" twice; the first is used.");
                continue;
            }
            self.items.push(item.clone());
        }
        let Some(cursor) = page["nextCursor"].as_str().filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        if !self.cursors.insert(cursor.to_owned()) {
            return Err(format!("MCP {method} returned duplicate cursor: {cursor}").into());
        }
        if self.cursors.len() == 1000 {
            return Err(format!("MCP {method} exceeded 1000 pages").into());
        }
        Ok(Some(object! {cursor:cursor}))
    }
}

struct ToolRefresh {
    id: u64,
    sent: Instant,
    pages: Pages,
}

struct HttpToolRefresh {
    result: mpsc::Receiver<Result<(Vec<Value>, bool), String>>,
    cancel: crate::provider::Cancellation,
}

impl Drop for HttpToolRefresh {
    fn drop(&mut self) {
        self.cancel.abort();
    }
}

pub(crate) enum BatchEvent {
    Waiting,
    Progress(usize, Value),
    Completed(usize, Result<Value, String>),
}

enum Transport {
    Stdio(StdioTransport),
    Http(Box<Http>),
}
pub(super) struct Client {
    server_name: String,
    pub(super) instructions: String,
    pub(super) offered_tools: Vec<String>,
    transport: Transport,
    root: Value,
    request_ids: Arc<AtomicU64>,
    tools_changed: bool,
    tool_refresh: Option<ToolRefresh>,
    http_tool_refresh: Option<HttpToolRefresh>,
    refreshed_tools: Option<Vec<Value>>,
    timeout: Duration,
    has_tools: bool,
    established: bool,
    recovering_session: bool,
    closed: bool,
}
fn workspace_root(cwd: &Path) -> Value {
    let name = cwd.file_name().unwrap_or_default().to_string_lossy();
    let path = cwd.to_string_lossy();
    #[cfg(windows)]
    let path = path.replace('\\', "/");
    let mut uri = String::from("file://");
    if !path.starts_with('/') {
        uri.push('/');
    }
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"!$&'()*+,-./:;=@_".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            use std::fmt::Write;
            write!(uri, "%{byte:02X}").expect("formatting into a string");
        }
    }
    object! {uri:uri,name:name.as_ref()}
}

fn valid_stdio_message(msg: &Value) -> bool {
    if !msg.is_object() || msg["jsonrpc"] != "2.0" {
        return false;
    }
    if !msg.has_key("id") {
        return msg["method"].is_string();
    }
    if !msg["id"].is_string() && !msg["id"].is_number() {
        return false;
    }
    if msg["method"].is_string() {
        return true;
    }
    if msg.has_key("result") {
        return !msg.has_key("error");
    }
    msg["error"]["code"].is_number() && msg["error"]["message"].is_string()
}

impl Client {
    fn decode_message(&self, line: &str) -> Result<Option<Value>, Error> {
        if matches!(self.transport, Transport::Stdio(_)) {
            // Like Pi, discard invalid stdout frames and keep waiting for the reply.
            return Ok(json::parse(line).ok().filter(valid_stdio_message));
        }
        Ok(Some(json::parse(line)?))
    }

    pub(super) fn start_batch_request(
        &mut self,
        batch: &mut Batch,
        index: usize,
        method: &'static str,
        params: Value,
        cancel: Option<crate::provider::Cancellation>,
    ) -> Result<(), Error> {
        self.start_batch_request_recovering(batch, index, method, params, cancel, false)
    }

    fn start_batch_request_recovering(
        &mut self,
        batch: &mut Batch,
        index: usize,
        method: &'static str,
        params: Value,
        cancel: Option<crate::provider::Cancellation>,
        session_recovered: bool,
    ) -> Result<(), Error> {
        let base_params = params.clone();
        let mut params = params;
        let id = self.next_request_id();
        if method == "tools/call" {
            params["_meta"]["progressToken"] = id.into();
        }
        let message = object! {jsonrpc:"2.0",id:id,method:method,params:params};
        let session_generation = match &self.transport {
            Transport::Http(transport) => transport.session_generation(),
            Transport::Stdio(_) => 0,
        };
        let started = match &mut self.transport {
            Transport::Stdio(transport) => {
                transport.send(message)?;
                Instant::now()
            }
            Transport::Http(transport) => {
                let started = Instant::now();
                transport.start_batch_post(&mut batch.http_replies, id, message);
                started
            }
        };
        // Report requests that expire together in the order they were sent.
        batch.pending.insert(
            id,
            PendingCall {
                index,
                method,
                params: base_params,
                started,
                cancel,
                session_generation,
                session_recovered,
            },
        );
        Ok(())
    }

    pub(super) fn next_batch_event(
        &mut self,
        batch: &mut Batch,
        cancel: &crate::provider::Cancellation,
        max_wait: Duration,
    ) -> Result<Option<BatchEvent>, Error> {
        while !batch.pending.is_empty() {
            self.poll_http_tool_refresh();
            let aborted = cancel.aborted();
            if !aborted && batch.buffered.is_none() {
                let wait = batch
                    .pending
                    .values()
                    .map(|call| self.timeout.saturating_sub(call.started.elapsed()))
                    .min()
                    .unwrap_or(Duration::ZERO)
                    .min(max_wait);
                batch.buffered = match &self.transport {
                    Transport::Http(transport) => {
                        transport.recv_batch(&mut batch.http_replies, wait)
                    }
                    Transport::Stdio(transport) => match transport.messages.recv_timeout(wait) {
                        Ok(frame) => {
                            let (received, line) = match frame {
                                Ok(frame) => frame,
                                Err(error) => return Err(self.frame_error(error)),
                            };
                            Some(BatchFrame {
                                received,
                                request: None,
                                message: Ok(line),
                            })
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                            self.closed = true;
                            return Err(transport.closed_error(&self.server_name));
                        }
                    },
                };
            }
            // A hook can occupy the agent while replies are already buffered.
            // Expire requests against the arrival time of the next frame.
            let now = batch
                .buffered
                .as_ref()
                .map_or_else(Instant::now, |frame| frame.received);
            self.expire_tool_refresh(now);
            let expired = batch.pending.iter().find_map(|(&id, call)| {
                let aborted = aborted
                    || call
                        .cancel
                        .as_ref()
                        .is_some_and(crate::provider::Cancellation::aborted);
                (aborted || now.saturating_duration_since(call.started) >= self.timeout)
                    .then_some((id, aborted))
            });
            if let Some((id, aborted)) = expired {
                let index = batch.complete(id).expect("pending request").index;
                let reason = if aborted {
                    "Aborted"
                } else {
                    "Request timed out"
                };
                let message = object! {jsonrpc:"2.0",method:"notifications/cancelled",params:{requestId:id,reason:reason}};
                let _ = self.send_batch_notification(message);
                let result = Err(if aborted {
                    "MCP request aborted".into()
                } else {
                    format!(
                        "MCP request timed out after {}ms",
                        self.timeout.as_secs_f64() * 1000.0
                    )
                });
                return Ok(Some(BatchEvent::Completed(index, result)));
            }
            let Some(frame) = batch.buffered.take() else {
                return Ok(Some(BatchEvent::Waiting));
            };
            if frame
                .request
                .is_some_and(|id| !batch.pending.contains_key(&id))
            {
                continue;
            }
            let message = frame
                .message
                .map_err(Error::from)
                .and_then(|line| self.decode_message(&line))
                .and_then(|message| {
                    if message
                        .as_ref()
                        .is_some_and(|message| message["jsonrpc"] != "2.0")
                    {
                        return Err("Invalid JSON-RPC version".into());
                    }
                    Ok(message)
                });
            let msg = match message {
                Ok(Some(message)) => message,
                Ok(None) => continue,
                Err(error) => {
                    if super::http::is_session_expired(&error)
                        && self.established
                        && !self.recovering_session
                        && let Some(id) = frame.request
                        && batch
                            .pending
                            .get(&id)
                            .is_some_and(|call| !call.session_recovered)
                    {
                        let call = batch.complete(id).expect("pending MCP batch request");
                        let outcome = match self.recover_fresh_session(call.session_generation, call.cancel.as_ref()) {
                            Ok(()) => self.start_batch_request_recovering(
                                batch,
                                call.index,
                                call.method,
                                call.params.clone(),
                                call.cancel.clone(),
                                true,
                            ),
                            Err(error) => Err(error),
                        };
                        return match outcome {
                            Ok(()) => Ok(Some(BatchEvent::Waiting)),
                            Err(recovery_error) => Ok(Some(BatchEvent::Completed(
                                call.index,
                                Err(recovery_error.to_string()),
                            ))),
                        };
                    }
                    if let Some(call) = frame.request.and_then(|id| batch.complete(id)) {
                        return Ok(Some(BatchEvent::Completed(
                            call.index,
                            Err(error.to_string()),
                        )));
                    }
                    return Err(error);
                }
            };
            if let Some(notification) = msg["method"].as_str() {
                if notification == "notifications/progress"
                    && msg["params"]["progress"].is_number()
                    && let Some(id) = msg["params"]["progressToken"].as_u64()
                    && let Some(call) = batch.pending.get_mut(&id)
                    && call.method == "tools/call"
                {
                    call.started = frame.received;
                    return Ok(Some(BatchEvent::Progress(
                        call.index,
                        msg["params"].clone(),
                    )));
                }
                self.handle_method(notification, &msg, true)?;
                self.start_tool_refresh();
                continue;
            }
            if self.accept_tool_refresh(&msg) {
                continue;
            }
            let Some(id) = msg["id"].as_u64() else {
                continue;
            };
            let Some(call) = batch.complete(id) else {
                continue;
            };
            let result =
                if call.method == "resources/templates/list" && msg["error"]["code"] == -32601 {
                    Ok(object! {resourceTemplates:[]})
                } else if msg.has_key("error") {
                    Err(msg["error"]["message"]
                        .as_str()
                        .unwrap_or("MCP request failed")
                        .to_owned())
                } else if !msg.has_key("result") {
                    Err("Missing MCP result".into())
                } else {
                    validated_result(call.method, msg["result"].clone())
                        .map_err(|error| error.to_string())
                };
            return Ok(Some(BatchEvent::Completed(call.index, result)));
        }
        Ok(None)
    }

    #[cfg(test)]
    fn request_batch_with_progress(
        &mut self,
        method: &'static str,
        requests: Vec<Value>,
        cancel: &crate::provider::Cancellation,
        mut progress: impl FnMut(usize, &Value) -> Result<(), Error>,
        mut completed: impl FnMut(usize, &Result<Value, String>) -> Result<(), Error>,
    ) -> Result<Vec<Result<Value, String>>, Error> {
        let mut results = vec![None; requests.len()];
        let mut batch = Batch::default();
        for (index, request) in requests.into_iter().enumerate() {
            self.start_batch_request(&mut batch, index, method, request, None)?;
        }
        while let Some(event) =
            self.next_batch_event(&mut batch, cancel, Duration::from_millis(5))?
        {
            match event {
                BatchEvent::Waiting => {}
                BatchEvent::Progress(index, params) => progress(index, &params)?,
                BatchEvent::Completed(index, result) => {
                    completed(index, &result)?;
                    results[index] = Some(result);
                }
            }
        }
        Ok(results
            .into_iter()
            .map(|result| result.expect("completed MCP request"))
            .collect())
    }

    fn send(
        &mut self,
        msg: Value,
        cancel: Option<&crate::provider::Cancellation>,
    ) -> Result<(), Error> {
        match &mut self.transport {
            Transport::Stdio(s) => {
                let result = s.send(msg);
                if result.is_err() {
                    self.closed = true;
                }
                result
            }
            Transport::Http(h) => h.send(msg, cancel),
        }
    }
    fn send_batch_notification(&mut self, msg: Value) -> Result<(), Error> {
        match &mut self.transport {
            Transport::Stdio(transport) => transport.send(msg),
            Transport::Http(transport) => {
                transport.notify_batch(msg);
                Ok(())
            }
        }
    }
    pub fn connect(
        name: &str,
        config: &Value,
        session_credentials: Option<&crate::catalog::ProviderRegistrations>,
        cwd: &Path,
    ) -> Result<(Self, Value, Vec<Value>), Error> {
        Self::connect_with_cancel(name, config, session_credentials, cwd, None)
    }

    /// Background startup uses the session cancellation so a quit, reload, or
    /// shutdown closes a handshake that is still in flight instead of leaving
    /// its child process behind.
    pub(super) fn connect_with_cancel(
        name: &str,
        config: &Value,
        session_credentials: Option<&crate::catalog::ProviderRegistrations>,
        cwd: &Path,
        cancel: Option<&crate::provider::Cancellation>,
    ) -> Result<(Self, Value, Vec<Value>), Error> {
        for delay in [250, 1000] {
            if cancel.is_some_and(crate::provider::Cancellation::aborted) {
                return Err("MCP request aborted".into());
            }
            match Self::connect_once(name, config, session_credentials, cwd, cancel) {
                Err(e)
                    if e.downcast_ref::<super::http::HttpError>()
                        .is_some_and(|http| http.transient()) =>
                {
                    std::thread::sleep(Duration::from_millis(delay));
                }
                outcome => return outcome,
            }
        }
        Self::connect_once(name, config, session_credentials, cwd, cancel)
    }

    fn connect_once(
        name: &str,
        config: &Value,
        session_credentials: Option<&crate::catalog::ProviderRegistrations>,
        cwd: &Path,
        cancel: Option<&crate::provider::Cancellation>,
    ) -> Result<(Self, Value, Vec<Value>), Error> {
        let transport = if config["url"].is_string() && config["type"] != "stdio" {
            Transport::Http(Box::new(Http::new(name, config, session_credentials)?))
        } else {
            Transport::Stdio(StdioTransport::start(config, cwd)?)
        };
        let mut client = Self {
            server_name: name.to_owned(),
            instructions: String::new(),
            offered_tools: Vec::new(),
            transport,
            root: workspace_root(cwd),
            request_ids: Default::default(),
            tools_changed: false,
            tool_refresh: None,
            http_tool_refresh: None,
            refreshed_tools: None,
            timeout: Duration::try_from_secs_f64(config["timeout"].as_f64().unwrap_or(60.0))?,
            has_tools: false,
            established: false,
            recovering_session: false,
            closed: false,
        };
        let setup = (|| -> Result<_, Error> {
            let caps = client.initialize_with_cancel(cancel)?["capabilities"].clone();
            let tools = if caps.has_key("tools") {
                client.pages_with_cancel("tools/list", "tools", cancel)?
            } else {
                Vec::new()
            };
            Ok((caps, tools))
        })();
        match setup {
            Ok((caps, tools)) => {
                client.remember_offered_tools(&tools);
                client.established = true;
                Ok((client, caps, tools))
            }
            Err(error) => Err(match &mut client.transport {
                Transport::Stdio(s) => s.setup_error(error),
                Transport::Http(_) => error,
            }),
        }
    }

    pub fn initialize(&mut self) -> Result<Value, Error> {
        self.initialize_with_cancel(None)
    }

    fn initialize_with_cancel(
        &mut self,
        cancel: Option<&crate::provider::Cancellation>,
    ) -> Result<Value, Error> {
        let result = self.request_with_cancel("initialize",object!{
            protocolVersion:"2025-11-25",capabilities:{roots:{}},clientInfo:{name:"typo",version:env!("CARGO_PKG_VERSION")}
        }, cancel)?;
        if !result["protocolVersion"].is_string()
            || !result["capabilities"].is_object()
            || !result["serverInfo"]["name"].is_string()
            || !result["serverInfo"]["version"].is_string()
            || (result.has_key("instructions") && !result["instructions"].is_string())
        {
            return Err("Invalid MCP initialize result".into());
        }
        let version = result["protocolVersion"]
            .as_str()
            .expect("validated version");
        if !matches!(
            version,
            "2025-11-25" | "2025-06-18" | "2025-03-26" | "2024-11-05"
        ) {
            return Err(
                format!("MCP server selected unsupported protocol version {version}").into(),
            );
        }
        self.has_tools = result["capabilities"].has_key("tools");
        self.instructions = result["instructions"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_owned();
        if let Transport::Http(http) = &mut self.transport {
            http.set_version(result["protocolVersion"].as_str());
        }
        self.send(object! {jsonrpc:"2.0",method:"notifications/initialized"}, cancel)?;
        Ok(result)
    }

    #[cfg(test)]
    pub fn request(&mut self, method: &str, params: Value) -> Result<Value, Error> {
        self.request_with_cancel(method, params, None)
    }

    pub fn request_with_cancel(
        &mut self,
        method: &str,
        params: Value,
        cancel: Option<&crate::provider::Cancellation>,
    ) -> Result<Value, Error> {
        self.request_with_progress(method, params, cancel, None)
    }

    pub(super) fn request_with_progress(
        &mut self,
        method: &str,
        params: Value,
        cancel: Option<&crate::provider::Cancellation>,
        mut progress: Option<&mut ProgressCallback<'_>>,
    ) -> Result<Value, Error> {
        let generation = self.session_generation();
        let first = match progress.as_mut() {
            Some(callback) => Some(&mut **callback),
            None => None,
        };
        let outcome = self.request_once_with_progress(method, params.clone(), cancel, first);
        let error = match outcome {
            Ok(result) => return Ok(result),
            Err(error) => error,
        };
        if !self.can_recover_session(&error, method) {
            return Err(error);
        }
        // The server did not run this request. Retry it once on a fresh
        // session; a sibling that already recovered shares that session.
        self.recover_fresh_session(generation, cancel)?;
        let second = match progress.as_mut() {
            Some(callback) => Some(&mut **callback),
            None => None,
        };
        self.request_once_with_progress(method, params, cancel, second)
    }

    fn session_generation(&self) -> u64 {
        match &self.transport {
            Transport::Http(transport) => transport.session_generation(),
            Transport::Stdio(_) => 0,
        }
    }

    fn can_recover_session(&self, error: &Error, method: &str) -> bool {
        self.established
            && !self.recovering_session
            && method != "initialize"
            && matches!(self.transport, Transport::Http(_))
            && super::http::is_session_expired(error)
    }

    fn recover_fresh_session(
        &mut self,
        expected_generation: u64,
        cancel: Option<&crate::provider::Cancellation>,
    ) -> Result<(), Error> {
        if self.session_generation() != expected_generation {
            return Ok(());
        }
        self.recovering_session = true;
        if let Transport::Http(transport) = &mut self.transport {
            transport.begin_session_recovery();
        }
        let mut outcome = self.initialize_with_cancel(cancel).map(|_| ());
        if outcome.is_ok() && self.has_tools {
            match self.pages_with_cancel("tools/list", "tools", cancel) {
                Ok(tools) => {
                    self.remember_offered_tools(&tools);
                    self.refreshed_tools = Some(tools);
                }
                Err(error) => outcome = Err(error),
            }
        }
        if outcome.is_ok()
            && let Transport::Http(transport) = &self.transport
        {
            transport.complete_session_recovery();
        }
        self.recovering_session = false;
        outcome
    }

    fn request_once_with_progress(
        &mut self,
        method: &str,
        mut params: Value,
        cancel: Option<&crate::provider::Cancellation>,
        mut progress: Option<&mut ProgressCallback<'_>>,
    ) -> Result<Value, Error> {
        if cancel.is_some_and(|c| c.aborted()) {
            return Err("MCP request aborted".into());
        }
        let id = self.next_request_id();
        if progress.is_some() {
            params["_meta"]["progressToken"] = id.into();
        }
        let sent = self.send(object! {jsonrpc:"2.0",id:id,method:method,params:params}, cancel);
        if let Err(error) = sent
            && !cancel.is_some_and(crate::provider::Cancellation::aborted)
        {
            return Err(error);
        }
        // An abort during the send falls through, so the server is still told.
        let mut start = Instant::now();
        loop {
            let remaining = self.timeout.checked_sub(start.elapsed());
            let aborted = cancel.is_some_and(|c| c.aborted());
            if aborted || remaining.is_none() {
                if method != "initialize" {
                    let reason = if aborted {
                        "Aborted"
                    } else {
                        "Request timed out"
                    };
                    let _ = self.send(object!{jsonrpc:"2.0",method:"notifications/cancelled",params:{requestId:id,reason:reason}}, None);
                }
                return Err(if aborted {
                    "MCP request aborted".into()
                } else {
                    format!(
                        "MCP request timed out after {}ms",
                        self.timeout.as_secs_f64() * 1000.0
                    )
                    .into()
                });
            }
            let wait = remaining.expect("checked remaining request time");
            let interval = if cancel.is_some() {
                wait.min(Duration::from_millis(50))
            } else {
                wait
            };
            let (received, line) = match self.receive_frame(interval) {
                Ok(Ok(frame)) => frame,
                Ok(Err(error)) => return Err(self.frame_error(error)),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    self.expire_tool_refresh(Instant::now());
                    continue;
                }
                Err(_) if matches!(self.transport, Transport::Stdio(_)) => {
                    self.closed = true;
                    // During setup the caller adds the whole stderr tail itself.
                    return Err(match &self.transport {
                        Transport::Stdio(s) if self.established => s.closed_error(&self.server_name),
                        _ => "MCP connection closed".into(),
                    });
                }
                Err(_) => return Err("MCP server closed the response stream".into()),
            };
            self.expire_tool_refresh(received);
            let Some(msg) = self.decode_message(&line)? else {
                continue;
            };
            if msg["jsonrpc"] != "2.0" {
                return Err("Invalid JSON-RPC version".into());
            }
            if let Some(method) = msg["method"].as_str() {
                if method == "notifications/progress"
                    && msg["params"]["progressToken"].as_u64() == Some(id)
                    && msg["params"]["progress"].is_number()
                    && let Some(callback) = progress.as_mut()
                {
                    start = Instant::now();
                    callback(&msg["params"])?;
                }
                self.handle_method(method, &msg, false)?;
                continue;
            }
            if self.accept_tool_refresh(&msg) || msg["id"].as_u64() != Some(id) {
                continue;
            }
            if msg.has_key("error") {
                if method == "resources/templates/list"
                    && msg["error"]["code"].as_i32() == Some(-32601)
                {
                    return Ok(object! {resourceTemplates:[]});
                }
                return Err(msg["error"]["message"]
                    .as_str()
                    .unwrap_or("MCP request failed")
                    .into());
            }
            if !msg.has_key("result") {
                return Err("Missing MCP result".into());
            }
            return validated_result(method, msg["result"].clone());
        }
    }

    /// A stdio frame that cannot be read ends the reader, so the connection is over and the next
    /// call reconnects. HTTP errors pass through as they are.
    fn frame_error(&mut self, error: std::io::Error) -> Error {
        if !matches!(self.transport, Transport::Stdio(_)) {
            return error.into();
        }
        self.closed = true;
        if !self.established {
            return error.into();
        }
        format!(
            "MCP server \"{}\": {error}. The next call restarts it; ask the tool for less output if one result was too large.",
            self.server_name
        )
        .into()
    }

    fn receive_frame(
        &self,
        wait: Duration,
    ) -> Result<std::io::Result<(Instant, String)>, std::sync::mpsc::RecvTimeoutError> {
        match &self.transport {
            Transport::Stdio(s) => s.messages.recv_timeout(wait),
            Transport::Http(h) => h.recv(wait),
        }
    }

    fn handle_method(&mut self, method: &str, msg: &Value, in_batch: bool) -> Result<(), Error> {
        if !msg.has_key("id")
            && method == "notifications/message"
            && let Ok(dir) = crate::resources::agent_dir()
        {
            let _ = super::log::append(&dir, &self.server_name, msg);
        }
        if !msg.has_key("id") && method == "notifications/tools/list_changed" {
            self.tools_changed = true;
        }
        if msg.has_key("id") {
            let mut reply = object! {jsonrpc:"2.0",id:msg["id"].clone()};
            if method == "ping" {
                reply["result"] = Value::new_object();
            } else if method == "roots/list" {
                reply["result"] = object! {roots:vec![self.root.clone()]};
            } else {
                reply["error"] = object! {code:-32601,message:"Method not found"};
            }
            if in_batch {
                self.send_batch_notification(reply)?;
            } else {
                self.send(reply, None)?;
            }
        }
        Ok(())
    }

    pub fn changed_tools(
        &mut self,
        cancel: &crate::provider::Cancellation,
    ) -> Result<Option<Vec<Value>>, Error> {
        // At a request boundary, consume queued notifications and completed refresh
        // replies. A refresh started during a batch may still be in flight.
        for _ in 0..256 {
            let frame = match self.receive_frame(Duration::ZERO) {
                Ok(frame) => frame,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
                    if matches!(self.transport, Transport::Stdio(_)) =>
                {
                    self.closed = true;
                    let Transport::Stdio(s) = &self.transport else { unreachable!() };
                    return Err(s.closed_error(&self.server_name));
                }
                Err(_) => {
                    self.expire_tool_refresh(Instant::now());
                    break;
                }
            };
            let (received, line) = match frame {
                Ok(frame) => frame,
                Err(error) => return Err(self.frame_error(error)),
            };
            self.expire_tool_refresh(received);
            let Some(msg) = self.decode_message(&line)? else {
                continue;
            };
            if msg["jsonrpc"] != "2.0" {
                continue;
            }
            if let Some(method) = msg["method"].as_str() {
                self.handle_method(method, &msg, false)?;
            } else {
                self.accept_tool_refresh(&msg);
            }
        }
        self.poll_http_tool_refresh();
        if let Some(tools) = self.refreshed_tools.take() {
            self.start_tool_refresh();
            self.remember_offered_tools(&tools);
            return Ok(Some(tools));
        }
        if self.tool_refresh.is_some() || self.http_tool_refresh.is_some() {
            return Ok(None);
        }
        if !std::mem::take(&mut self.tools_changed) {
            return Ok(None);
        }
        let tools = self.pages_with_cancel("tools/list", "tools", Some(cancel))?;
        self.remember_offered_tools(&tools);
        Ok(Some(tools))
    }

    fn start_tool_refresh(&mut self) {
        if self.tool_refresh.is_some()
            || self.http_tool_refresh.is_some()
            || !std::mem::take(&mut self.tools_changed)
        {
            return;
        }
        if let Transport::Http(http) = &self.transport {
            // Paginate independently of both the tool batch and the next model request.
            // The fork shares HTTP auth, the session ID, and the request number sequence.
            let mut worker = Self {
                transport: Transport::Http(Box::new(http.fork_for_request())),
                request_ids: Arc::clone(&self.request_ids),
                root: self.root.clone(),
                server_name: self.server_name.clone(),
                instructions: String::new(),
                offered_tools: Vec::new(),
                tools_changed: false,
                tool_refresh: None,
                http_tool_refresh: None,
                refreshed_tools: None,
                timeout: self.timeout,
                has_tools: self.has_tools,
                established: true,
                recovering_session: false,
                closed: false,
            };
            let (send, result) = mpsc::sync_channel(1);
            let cancel = crate::provider::Cancellation::default();
            let worker_cancel = cancel.clone();
            std::thread::spawn(move || {
                let result = worker
                    .pages_with_cancel("tools/list", "tools", Some(&worker_cancel))
                    .map(|tools| (tools, worker.tools_changed))
                    .map_err(|error| error.to_string());
                let _ = send.send(result);
            });
            self.http_tool_refresh = Some(HttpToolRefresh { result, cancel });
        } else if let Err(error) = self.send_tool_list_page(Value::new_object(), Pages::default()) {
            self.warn_tool_refresh(&error);
        }
    }

    fn poll_http_tool_refresh(&mut self) {
        let Some(refresh) = &self.http_tool_refresh else {
            return;
        };
        let result = match refresh.result.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("MCP catalog refresh stopped".into()),
        };
        self.http_tool_refresh.take();
        match result {
            Ok((tools, changed)) => {
                self.refreshed_tools = Some(tools);
                self.tools_changed |= changed;
            }
            Err(error) => self.warn_tool_refresh(error),
        }
        self.start_tool_refresh();
    }

    fn next_request_id(&self) -> u64 {
        self.request_ids.fetch_add(1, Ordering::Relaxed) + 1
    }

    fn send_tool_list_page(&mut self, params: Value, pages: Pages) -> Result<(), Error> {
        let id = self.next_request_id();
        self.send(object! {jsonrpc:"2.0",id:id,method:"tools/list",params:params}, None)?;
        self.tool_refresh = Some(ToolRefresh {
            id,
            sent: Instant::now(),
            pages,
        });
        Ok(())
    }

    fn accept_tool_refresh(&mut self, msg: &Value) -> bool {
        let Some(mut refresh) = self
            .tool_refresh
            .take_if(|refresh| msg["id"].as_u64() == Some(refresh.id))
        else {
            return false;
        };
        let outcome = if msg.has_key("error") {
            Err(msg["error"]["message"]
                .as_str()
                .unwrap_or("MCP request failed")
                .to_owned()
                .into())
        } else {
            validated_result("tools/list", msg["result"].clone())
                .and_then(|page| refresh.pages.append(&self.server_name, "tools/list", "tools", &page))
        };
        match outcome {
            Ok(Some(params)) => {
                if let Err(error) = self.send_tool_list_page(params, refresh.pages) {
                    self.warn_tool_refresh(&error);
                }
            }
            Ok(None) => self.refreshed_tools = Some(refresh.pages.items),
            Err(error) => self.warn_tool_refresh(&error),
        }
        self.start_tool_refresh();
        true
    }

    fn expire_tool_refresh(&mut self, now: Instant) {
        let timeout = self.timeout;
        let Some(refresh) = self
            .tool_refresh
            .take_if(|request| now.saturating_duration_since(request.sent) >= timeout)
        else {
            return;
        };
        let id = refresh.id;
        let _ = self.send(object! {jsonrpc:"2.0",method:"notifications/cancelled",params:{requestId:id,reason:"Request timed out"}}, None);
        self.warn_tool_refresh(format_args!(
            "MCP request timed out after {}ms",
            timeout.as_secs_f64() * 1000.0
        ));
        self.start_tool_refresh();
    }

    fn warn_tool_refresh(&self, error: impl std::fmt::Display) {
        eprintln!("Warning: MCP: {}: {error}", self.server_name);
    }

    pub(super) fn peer_exited(&mut self) -> bool {
        match &mut self.transport {
            Transport::Stdio(peer) => peer.has_exited(),
            Transport::Http(_) => false,
        }
    }

    /// True once the stdio peer is gone; the registry reconnects on the next call.
    pub(super) fn is_closed(&self) -> bool {
        self.closed
    }

    pub(super) fn publish_reconnected_tools(&mut self, tools: Vec<Value>) {
        self.refreshed_tools = Some(tools);
    }

    fn remember_offered_tools(&mut self, tools: &[Value]) {
        self.offered_tools = tools
            .iter()
            .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
            .collect();
    }

    pub fn pages(&mut self, method: &str, key: &str) -> Result<Vec<Value>, Error> {
        self.pages_with_cancel(method, key, None)
    }
    pub(super) fn pages_with_cancel(
        &mut self,
        method: &str,
        key: &str,
        cancel: Option<&crate::provider::Cancellation>,
    ) -> Result<Vec<Value>, Error> {
        let mut params = Value::new_object();
        let mut pages = Pages::default();
        loop {
            let result = self.request_with_cancel(method, params, cancel)?;
            let Some(next) = pages.append(&self.server_name, method, key, &result)? else {
                return Ok(pages.items);
            };
            params = next;
        }
    }
}

fn validated_result(method: &str, mut result: Value) -> Result<Value, Error> {
    let key = match method {
        "tools/list" => "tools",
        "resources/list" => "resources",
        "resources/templates/list" => "resourceTemplates",
        "resources/read" => {
            if !result["contents"].is_array() {
                return Err("Invalid MCP resources/read result".into());
            }
            if result["contents"].members().any(|item| {
                !item["uri"].is_string() || !(item["text"].is_string() || item["blob"].is_string())
            }) {
                return Err("Invalid contents in MCP resources/read result".into());
            }
            return Ok(result);
        }
        "tools/call" => {
            if !result.is_object() || (result.has_key("content") && !result["content"].is_array()) {
                return Err("Invalid MCP tools/call result".into());
            }
            if result.has_key("structuredContent") && !result["structuredContent"].is_object() {
                return Err("Invalid MCP tools/call structured content".into());
            }
            if !result.has_key("content") {
                result["content"] = Value::new_array();
            }
            return Ok(result);
        }
        _ => return Ok(result),
    };
    if !result[key].is_array() {
        return Err(format!("Invalid MCP {method} result").into());
    }
    for (index, item) in result[key].members_mut().enumerate() {
        let wrong = if key == "tools" {
            if !item["name"].is_string() {
                Some("name string")
            } else {
                (!item["inputSchema"].is_object()).then_some("inputSchema object")
            }
        } else {
            let uri = if key == "resources" {
                "uri"
            } else {
                "uriTemplate"
            };
            if item[uri].is_string() && !item.has_key("name") {
                item["name"] = item[uri].clone();
            }
            if !item[uri].is_string() {
                Some(if key == "resources" { "uri string" } else { "uriTemplate string" })
            } else {
                (!item["name"].is_string()).then_some("name string")
            }
        };
        if let Some(wrong) = wrong {
            let entry = item["name"].as_str().map_or_else(|| format!("entry {}", index + 1), |name| format!("{name:?}"));
            return Err(format!("Invalid entry in MCP {method} result: {entry} has no {wrong}").into());
        }
    }
    if result["nextCursor"].is_null() || result["nextCursor"].as_str() == Some("") {
        result.remove("nextCursor");
    } else if !result["nextCursor"].is_string() {
        return Err(format!("Invalid MCP {method} cursor").into());
    }
    Ok(result)
}
