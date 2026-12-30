//! Discover Pi extension modules and keep their Node host alive for the agent session.
pub(crate) mod boundary;
#[cfg(any(unix, windows))]
mod custom_ui;
pub(crate) mod oauth;
use crate::{Error, events::Events, provider::Cancellation, resource_paths, resources::Resources};
use json::{JsonValue as Value, object};
use typo::Args;
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{BufRead, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, RecvTimeoutError, Sender, SyncSender},
    },
    time::{Duration, Instant},
};

pub(crate) enum SessionAction {
    Model(Value),
    Thinking(String),
    AppendEntry(Value),
    PreflightTurn(crate::rpc::PreflightInput),
    SendMessage {
        draft: Value,
        options: Value,
        busy: bool,
        settled: bool,
    },
    SendUserMessage {
        content: Value,
        options: Value,
        busy: bool,
        settled: bool,
    },
    Compact {
        options: Value,
        operation_id: Value,
    },
    NewSession {
        options: Value,
    },
    Fork {
        entry_id: String,
        options: Value,
    },
    NavigateTree {
        target_id: String,
        options: Value,
    },
    SwitchSession {
        path: String,
        options: Value,
    },
    Reload,
    /// A tool call that an extension made through `ctx.executeTool()`.
    ///
    /// The reply is `Ok(Value::Null)` when the agent schedules the call and answers the
    /// extension later, and an outcome object when the agent ran it inline.
    ExecuteTool {
        name: String,
        arguments: Value,
        call_id: String,
        parent: Value,
        request_id: u64,
        cancel: Cancellation,
    },
    /// The extension aborted the signal it passed to `ctx.executeTool()`.
    CancelNestedTool {
        call_id: String,
    },
}

impl SessionAction {
    pub(crate) fn from_operation(operation: &Value, settled: bool) -> Option<Self> {
        let args = &operation["args"];
        Some(match operation["name"].as_str()? {
            "session.setModel" => Self::Model(args[0].clone()),
            "session.setThinkingLevel" => {
                Self::Thinking(args[0].as_str().unwrap_or("off").to_owned())
            }
            "session.appendEntry" => Self::AppendEntry(args[0].clone()),
            "session.sendMessage" => Self::SendMessage {
                draft: args[0].clone(),
                options: args[1].clone(),
                busy: args[2]["busy"] == true,
                settled,
            },
            "session.sendUserMessage" => Self::SendUserMessage {
                content: args[0].clone(),
                options: args[1].clone(),
                busy: args[2]["busy"] == true,
                settled,
            },
            "session.compact" => Self::Compact {
                options: args[0].clone(),
                operation_id: operation["id"].clone(),
            },
            "session.newSession" => Self::NewSession {
                options: args[0].clone(),
            },
            "session.fork" => Self::Fork {
                entry_id: args[0].as_str()?.to_owned(),
                options: args[1].clone(),
            },
            "session.navigateTree" => Self::NavigateTree {
                target_id: args[0].as_str()?.to_owned(),
                options: args[1].clone(),
            },
            "session.switchSession" => Self::SwitchSession {
                path: args[0].as_str()?.to_owned(),
                options: args[1].clone(),
            },
            "session.reload" => Self::Reload,
            _ => return None,
        })
    }

    pub(crate) fn message_error_event(&self) -> Option<&'static str> {
        match self {
            Self::SendMessage { .. } => Some("send_message"),
            Self::SendUserMessage { .. } => Some("send_user_message"),
            _ => None,
        }
    }
}

type HandleSessionAction<'a> = dyn FnMut(SessionAction) -> Result<Value, Error> + 'a;

pub(crate) fn package(dir: &Path) -> Vec<PathBuf> {
    let manifest = fs::read_to_string(dir.join("package.json"))
        .ok()
        .and_then(|s| json::parse(s.trim_start_matches('\u{feff}')).ok());
    if let Some(manifest) = manifest {
        let paths: Vec<_> = manifest["pi"]["extensions"]
            .members()
            .filter_map(Value::as_str)
            .filter_map(|p| crate::path_input::resolve(dir, Path::new(p)).ok())
            .filter(|p| p.is_file())
            .collect();
        if !paths.is_empty() {
            return paths;
        }
    }
    ["index.ts", "index.js"]
        .iter()
        .map(|p| dir.join(p))
        .find(|p| p.is_file())
        .into_iter()
        .collect()
}
/// `path.resolve`: join to `base` and collapse `.` and `..` without touching disk.
fn resolve_lexically(base: &Path, path: &Path) -> PathBuf {
    let mut resolved = PathBuf::new();
    for component in base.join(path).components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                resolved.pop();
            }
            other => resolved.push(other),
        }
    }
    resolved
}

/// Local `-e` paths that do not exist. Pi refuses to start rather than run
/// without an extension the user asked for; settings entries are only skipped.
pub(crate) fn missing_extension_paths(resources: &Resources) -> Vec<PathBuf> {
    const REMOTE: [&str; 7] = [
        "npm:", "git:", "github:", "http:", "https:", "ssh:", "builtin:",
    ];
    resources
        .extension_sources
        .iter()
        .map(|source| source.trim())
        .filter(|source| !REMOTE.iter().any(|prefix| source.starts_with(prefix)))
        .filter_map(|source| {
            let path = crate::path_input::normalize(source).unwrap_or_else(|_| source.into());
            let path = resolve_lexically(&resources.cwd, &path);
            (!path.exists()).then_some(path)
        })
        .collect()
}

pub(crate) fn discover(resources: &Resources, args: &Args) -> Vec<Value> {
    discover_reporting(resources, args, &mut Vec::new())
}

/// The extension paths to load. A path that was asked for and cannot be loaded
/// adds a message to `errors`.
fn discover_reporting(resources: &Resources, args: &Args, errors: &mut Vec<String>) -> Vec<Value> {
    let mut paths = Vec::new();
    let mut seen = HashSet::new();
    for root in resource_paths::roots(resources, "extensions", args.no_extensions, &[]) {
        let mut candidates = Vec::new();
        if root.path.is_file() {
            candidates.push(root.path.clone());
        } else if root.path.is_dir() {
            if root.source != "auto" {
                candidates = package(&root.path);
            }
            if candidates.is_empty()
                && root.source != "cli"
                && let Ok(dir) = root.path.read_dir().inspect_err(|error| {
                    // Once: the folders are read several times, later with the screen open.
                    static SAID: std::sync::Once = std::sync::Once::new();
                    SAID.call_once(|| eprintln!("Warning: extensions in {} were not loaded: {error}", root.path.display()));
                })
            {
                let mut entries: Vec<_> = dir.flatten().map(|e| e.path()).collect();
                entries.sort();
                for entry in entries {
                    if entry.is_dir() {
                        candidates.extend(package(&entry));
                    } else if matches!(
                        entry.extension().and_then(|e| e.to_str()),
                        Some("js" | "ts")
                    ) {
                        candidates.push(entry);
                    }
                }
            }
        }
        // A directory given with `-e` that holds nothing to load is an error.
        if root.source == "cli" && candidates.is_empty() && root.path.is_dir() {
            let path = root.path.display();
            errors.push(format!(
                "Failed to load extension \"{path}\": Failed to load extension: Cannot find module '{path}'"
            ));
        }
        for entry in candidates {
            if root.enabled(&entry)
                && seen.insert(entry.canonicalize().unwrap_or_else(|_| entry.clone()))
            {
                paths.push(root.info(&entry));
            }
        }
    }
    paths
}

#[derive(Clone)]
pub(crate) struct PreflightWatch {
    channel: SyncSender<crate::rpc::Input>,
    completion: crate::rpc::PreflightCompletion,
    suspended: Arc<std::sync::atomic::AtomicBool>,
    cancel: Cancellation,
    operations: Arc<ModelOperations>,
}

impl PreflightWatch {
    pub(crate) fn new(
        channel: SyncSender<crate::rpc::Input>,
        completion: crate::rpc::PreflightCompletion,
        cancel: Cancellation,
    ) -> Self {
        Self {
            channel,
            completion,
            cancel,
            suspended: Default::default(),
            operations: Default::default(),
        }
    }
}

/// A single reader observes extension-host replies in their wire order.
#[derive(Clone)]
pub(crate) struct OrderedHookCompletion {
    pub(crate) index: usize,
    pub(crate) ready: mpsc::Sender<usize>,
    /// `None` when the completion only orders arbitration. The follow-up
    /// prompt queued during preflight has no RPC request to settle, so it
    /// must not publish a preflight completion.
    pub(crate) completion: Option<(SyncSender<crate::rpc::Input>, crate::rpc::PreflightCompletion)>,
    pub(crate) delivered: Arc<std::sync::atomic::AtomicBool>,
}

impl OrderedHookCompletion {
    pub(crate) fn finish(&self) {
        if !self.delivered.swap(true, Ordering::AcqRel) {
            if let Some((channel, completion)) = &self.completion {
                let _ = channel.send(crate::rpc::Input::PreflightHookCompleted(
                    completion.clone(),
                ));
            }
            let _ = self.ready.send(self.index);
        }
    }
}

#[derive(Clone)]
struct RequestRoute {
    // Unbounded: a request waiting on a nested host call must not block the one
    // reader, which also delivers that call's answer.
    replies: Sender<Value>,
    ordered_hook: Option<OrderedHookCompletion>,
    preflight: Option<PreflightWatch>,
}

type Routes = Arc<Mutex<Option<HashMap<u64, RequestRoute>>>>;

/// Fail whatever waits for a frame that could not be parsed, such as one nested
/// beyond the parser's depth limit.
fn reject_frame(
    line: &str,
    routes: &Routes,
    hook_replies: &Mutex<HashMap<u64, SyncSender<Value>>>,
    hook_streams: &Mutex<HashMap<u64, mpsc::Sender<Value>>>,
) {
    let number = |key: &str| -> Option<u64> {
        let rest = &line[line.find(key)? + key.len()..];
        let end = rest.find(|c: char| !c.is_ascii_digit())?;
        rest[..end].parse().ok()
    };
    // Ids lead the frame, so they are read without parsing the rest.
    if line.starts_with("{\"requestId\":")
        && let Some(id) = number("\"requestId\":")
        && let Some(route) = routes.lock().unwrap().as_ref().and_then(|m| m.get(&id))
    {
        let _ = route.replies.send(object! {requestId:id,error:"Extension data could not be read: it is nested too deeply or is not valid JSON"});
    } else if let Some(id) = number("\"hookId\":") {
        hook_replies.lock().unwrap().remove(&id);
        hook_streams.lock().unwrap().remove(&id);
    }
}

#[derive(PartialEq)]
struct RegistryVersion {
    registrations: u64,
    files: [Option<(std::time::SystemTime, u64)>; 3],
}
struct RegistrySnapshot {
    version: RegistryVersion,
    data: Arc<Value>,
}
#[derive(Default)]
pub struct ModelOperations(Arc<Mutex<HashMap<u64, Cancellation>>>);

impl ModelOperations {
    pub(crate) fn cancel(&self, id: u64) {
        if let Some(operation) = self.0.lock().unwrap().remove(&id) {
            operation.abort();
        }
    }

    fn cancel_all(&self) {
        for (_, operation) in self.0.lock().unwrap().drain() {
            operation.abort();
        }
    }
}

impl Drop for ModelOperations {
    fn drop(&mut self) {
        self.cancel_all();
    }
}

#[derive(Debug)]
pub(crate) enum HookError {
    Aborted,
    Timeout,
    Callback(String),
    Host(String),
}

pub(crate) struct HookResponse {
    pub status: u16,
    pub headers: Value,
    pub body: String,
}

pub(crate) struct FetchStream {
    pub status: u16,
    pub reason: String,
    pub headers: Value,
    pub body: FetchBody,
}

/// Streams a custom `fetch` response body from the extension host. Reads wait
/// briefly so an abort can cancel the host-side reader without buffering the
/// response.
pub(crate) struct FetchBody {
    host: Arc<Host>,
    hook_id: u64,
    receiver: mpsc::Receiver<Value>,
    cancel: Cancellation,
    done: bool,
    pending: std::io::Cursor<Vec<u8>>,
}

impl FetchBody {
    fn stop(&mut self) {
        if !self.done {
            self.done = true;
            let _ = self.host.send(&object! {
                op:"model_operation_hook_cancel",
                hookId:self.hook_id,
            });
        }
        self.host.hook_streams.lock().unwrap().remove(&self.hook_id);
    }
}

impl Read for FetchBody {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        if self.done {
            return Ok(0);
        }
        if !self.cancel.aborted() {
            let count = self.pending.read(buffer)?;
            if count > 0 {
                return Ok(count);
            }
            self.host.send(&object! {op:"model_operation_hook_read",hookId:self.hook_id})
                .map_err(|error| std::io::Error::other(error.to_string()))?;
        }
        loop {
            if self.cancel.aborted() {
                self.stop();
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Interrupted,
                    "Request was aborted",
                ));
            }
            match self.receiver.recv_timeout(Duration::from_millis(25)) {
                Ok(frame) => match frame["op"].as_str() {
                    Some("model_operation_hook_chunk") => {
                        use base64::{Engine, engine::general_purpose::STANDARD};
                        let data = frame["data"]
                            .as_str()
                            .and_then(|data| STANDARD.decode(data).ok())
                            .ok_or_else(|| {
                                std::io::Error::new(
                                    std::io::ErrorKind::InvalidData,
                                    "Custom fetch returned an invalid body chunk",
                                )
                            })?;
                        self.pending = std::io::Cursor::new(data);
                        return self.pending.read(buffer);
                    }
                    Some("model_operation_hook_stream_end") => {
                        self.done = true;
                        self.host.hook_streams.lock().unwrap().remove(&self.hook_id);
                        return Ok(0);
                    }
                    Some("model_operation_hook_stream_error") => {
                        self.done = true;
                        self.host.hook_streams.lock().unwrap().remove(&self.hook_id);
                        if frame["timedOut"] == true && !self.cancel.aborted() {
                            return Err(std::io::Error::new(
                                std::io::ErrorKind::TimedOut,
                                "Request timed out.",
                            ));
                        }
                        let message = frame["error"]["message"]
                            .as_str()
                            .filter(|message| !message.is_empty())
                            .unwrap_or("Connection error.");
                        let kind = if frame["error"]["name"] == "AbortError" {
                            std::io::ErrorKind::Interrupted
                        } else {
                            std::io::ErrorKind::Other
                        };
                        return Err(std::io::Error::new(kind, message.to_owned()));
                    }
                    _ => continue,
                },
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    self.done = true;
                    self.host.hook_streams.lock().unwrap().remove(&self.hook_id);
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::Other,
                        EXITED,
                    ));
                }
            }
        }
    }
}

impl Drop for FetchBody {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Executes JavaScript `fetch`, `onPayload`, and `onResponse` callbacks for a
/// model operation running on a worker thread. Hook requests use their own
/// reply channel because `Host::request` is routed by the main request-ID loop.
#[derive(Clone)]
pub(crate) struct ModelHooks {
    host: Arc<Host>,
    operation_id: u64,
    fetch: bool,
    fetch_is_global: bool,
    payload: bool,
    response: bool,
    stream_event: bool,
    signal: bool,
}

impl ModelHooks {
    pub(crate) fn new(host: Arc<Host>, operation_id: u64, flags: &Value) -> Self {
        Self {
            host,
            operation_id,
            fetch: flags["fetch"] == true,
            fetch_is_global: flags["fetchIsGlobal"] == true,
            payload: flags["onPayload"] == true,
            response: flags["onResponse"] == true,
            stream_event: flags["onProviderStreamEvent"] == true,
            signal: flags["signal"] == true,
        }
    }

    pub(crate) fn has_any(&self) -> bool {
        self.fetch || self.payload || self.response || self.stream_event
    }

    pub(crate) fn has_payload(&self) -> bool {
        self.payload
    }

    pub(crate) fn has_response(&self) -> bool {
        self.response
    }

    pub(crate) fn has_custom_fetch(&self) -> bool {
        self.fetch && !self.fetch_is_global
    }

    pub(crate) fn has_fetch(&self) -> bool {
        self.fetch
    }

    pub(crate) fn has_stream_event(&self) -> bool {
        self.stream_event
    }

    pub(crate) fn has_signal(&self) -> bool {
        self.signal
    }

    /// Send a fire-and-forget frame to the extension host. Debug counters use
    /// this to keep the public accessors synchronous without a round trip.
    pub(crate) fn notify(&self, message: &Value) {
        let _ = self.host.send(message);
    }

    fn invoke(
        &self,
        hook: &str,
        args: Value,
        cancel: &Cancellation,
        timeout: Option<Duration>,
        abortable: bool,
    ) -> Result<Value, HookError> {
        let hook_id = self.host.hook_sequence.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = mpsc::sync_channel(1);
        self.host
            .hook_replies
            .lock()
            .unwrap()
            .insert(hook_id, sender);
        let mut message = object! {
            op:"model_operation_hook",
            operationId:self.operation_id,
            hookId:hook_id,
            hook:hook,
        };
        for (key, value) in args.entries() {
            message[key] = value.clone();
        }
        if let Some(timeout) = timeout {
            message["timeoutMs"] = (timeout.as_millis() as u64).into();
        }
        if let Err(error) = self.host.send(&message) {
            self.host.hook_replies.lock().unwrap().remove(&hook_id);
            return Err(HookError::Host(error.to_string()));
        }
        loop {
            if abortable && cancel.aborted() {
                let _ = self.host.send(&object! {
                    op:"model_operation_hook_cancel",
                    operationId:self.operation_id,
                    hookId:hook_id,
                });
                self.host.hook_replies.lock().unwrap().remove(&hook_id);
                return Err(HookError::Aborted);
            }
            match receiver.recv_timeout(Duration::from_millis(25)) {
                Ok(reply) => {
                    if reply["timedOut"] == true && !cancel.aborted() {
                        return Err(HookError::Timeout);
                    }
                    let error = &reply["error"];
                    if error.is_object() {
                        let name = error["name"].as_str().unwrap_or_default();
                        let message = error["message"]
                            .as_str()
                            .unwrap_or("Model operation hook failed");
                        if abortable && name == "AbortError" && cancel.aborted() {
                            return Err(HookError::Aborted);
                        }
                        return Err(HookError::Callback(message.to_owned()));
                    }
                    return Ok(reply["result"].clone());
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    self.host.hook_replies.lock().unwrap().remove(&hook_id);
                    return Err(HookError::Host(EXITED.into()));
                }
            }
        }
    }

    fn invoke_stream(
        &self,
        hook: &str,
        args: Value,
        cancel: &Cancellation,
        timeout: Option<Duration>,
    ) -> Result<(Value, u64, mpsc::Receiver<Value>), HookError> {
        let hook_id = self.host.hook_sequence.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = mpsc::sync_channel(1);
        let (stream, chunks) = mpsc::channel();
        self.host
            .hook_replies
            .lock()
            .unwrap()
            .insert(hook_id, sender);
        self.host
            .hook_streams
            .lock()
            .unwrap()
            .insert(hook_id, stream);
        let mut message = object! {
            op:"model_operation_hook",
            operationId:self.operation_id,
            hookId:hook_id,
            hook:hook,
            stream:true,
        };
        for (key, value) in args.entries() {
            message[key] = value.clone();
        }
        if let Some(timeout) = timeout {
            message["timeoutMs"] = (timeout.as_millis() as u64).into();
        }
        if let Err(error) = self.host.send(&message) {
            self.host.hook_replies.lock().unwrap().remove(&hook_id);
            self.host.hook_streams.lock().unwrap().remove(&hook_id);
            return Err(HookError::Host(error.to_string()));
        }
        loop {
            if cancel.aborted() {
                let _ = self.host.send(&object! {
                    op:"model_operation_hook_cancel",
                    operationId:self.operation_id,
                    hookId:hook_id,
                });
                self.host.hook_replies.lock().unwrap().remove(&hook_id);
                self.host.hook_streams.lock().unwrap().remove(&hook_id);
                return Err(HookError::Aborted);
            }
            match receiver.recv_timeout(Duration::from_millis(25)) {
                Ok(reply) => {
                    if reply["timedOut"] == true && !cancel.aborted() {
                        self.host.hook_streams.lock().unwrap().remove(&hook_id);
                        return Err(HookError::Timeout);
                    }
                    let error = &reply["error"];
                    if error.is_object() {
                        self.host.hook_streams.lock().unwrap().remove(&hook_id);
                        let name = error["name"].as_str().unwrap_or_default();
                        let message = error["message"]
                            .as_str()
                            .unwrap_or("Model operation hook failed");
                        if name == "AbortError" && cancel.aborted() {
                            return Err(HookError::Aborted);
                        }
                        return Err(HookError::Callback(message.to_owned()));
                    }
                    return Ok((reply["result"].clone(), hook_id, chunks));
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    self.host.hook_replies.lock().unwrap().remove(&hook_id);
                    self.host.hook_streams.lock().unwrap().remove(&hook_id);
                    return Err(HookError::Host(EXITED.into()));
                }
            }
        }
    }

    pub(crate) fn on_payload(
        &self,
        payload: &Value,
        model: &Value,
        cancel: &Cancellation,
    ) -> Result<Value, HookError> {
        self.invoke(
            "onPayload",
            object! {payload:payload.clone(),model:model.clone()},
            cancel,
            None,
            false,
        )
    }

    pub(crate) fn on_response(
        &self,
        status: u16,
        headers: &Value,
        model: &Value,
        cancel: &Cancellation,
    ) -> Result<(), HookError> {
        self.invoke(
            "onResponse",
            object! {status:status,headers:headers.clone(),model:model.clone()},
            cancel,
            None,
            false,
        )?;
        Ok(())
    }

    pub(crate) fn fetch(
        &self,
        url: &str,
        headers: Value,
        body: &str,
        cancel: &Cancellation,
        timeout: Option<Duration>,
        signal: bool,
    ) -> Result<HookResponse, HookError> {
        let reply = self.invoke(
            "fetch",
            object! {
                url:url,
                init:{method:"POST",headers:headers,body:body},
                signal:signal,
            },
            cancel,
            timeout,
            true,
        )?;
        let status = reply["status"]
            .as_u64()
            .and_then(|status| u16::try_from(status).ok())
            .ok_or_else(|| HookError::Host("Custom fetch returned an invalid status".into()))?;
        let body = reply["body"]
            .as_str()
            .ok_or_else(|| HookError::Host("Custom fetch returned an invalid body".into()))?;
        Ok(HookResponse {
            status,
            headers: reply["headers"].clone(),
            body: body.to_owned(),
        })
    }

    pub(crate) fn fetch_stream(
        &self,
        url: &str,
        headers: Value,
        body: &str,
        cancel: &Cancellation,
        timeout: Option<Duration>,
    ) -> Result<FetchStream, HookError> {
        let (reply, hook_id, chunks) = self.invoke_stream(
            "fetch",
            object! {
                url:url,
                init:{method:"POST",headers:headers,body:body},
                signal:true,
            },
            cancel,
            timeout,
        )?;
        let status = reply["status"]
            .as_u64()
            .and_then(|status| u16::try_from(status).ok())
            .ok_or_else(|| HookError::Host("Custom fetch returned an invalid status".into()))?;
        Ok(FetchStream {
            status,
            reason: reply["statusText"].as_str().unwrap_or_default().to_owned(),
            headers: reply["headers"].clone(),
            body: FetchBody {
                host: Arc::clone(&self.host),
                hook_id,
                receiver: chunks,
                cancel: cancel.clone(),
                done: false,
                pending: Default::default(),
            },
        })
    }

    pub(crate) fn on_stream_event(
        &self,
        data: &mut Value,
        model: &Value,
        cancel: &Cancellation,
    ) -> Result<(), HookError> {
        *data = self.invoke(
            "onProviderStreamEvent",
            object! {data:data.clone(),model:model.clone()},
            cancel,
            None,
            false,
        )?;
        Ok(())
    }
}

fn write_message(writer: &Mutex<BufWriter<ChildStdin>>, message: &Value) -> Result<(), Error> {
    let mut writer = writer.lock().unwrap();
    message
        .write(&mut *writer)
        .and_then(|()| writer.write_all(b"\n"))
        .and_then(|()| writer.flush())
        .map_err(|error| -> Error {
            // Say what happened rather than "Broken pipe".
            match error.kind() {
                std::io::ErrorKind::BrokenPipe => EXITED.into(),
                _ => error.into(),
            }
        })
}

/// The program that runs the extensions has ended, as after Esc stopped one that hung.
const EXITED: &str = "Extension host exited. To start the extensions again, run /reload in the terminal; over RPC or ACP, restart Typo.";
/// Why a prompt is not sent once that program has ended. See [`Extensions::without_host`].
const UNSENT: &str = "Your message was not sent: the extensions have stopped, and one of them can change what is sent.";
/// Events whose handlers cannot change or stop what is sent or run. An exited host misses
/// them; every other event it listened to fails, so nothing goes on unchecked.
const MISSABLE_EVENTS: [&str; 25] = [
    "after_provider_response", "agent_before_settle", "agent_end", "agent_settled", "agent_start",
    "mcp_servers_change", "message_start", "message_update", "model_select", "provider_stream_event",
    "resources_discover", "session_compact", "session_compact_failed", "session_info_changed",
    "session_shutdown", "session_start", "session_tree", "thinking_level_select", "tool_execution_end",
    "tool_execution_start", "tool_execution_update", "turn_end", "turn_start", "ui_prompt_end", "ui_prompt_start",
];
/// Events whose handlers can change what a prompt sends to the model.
const PROMPT_EVENTS: [&str; 7] = [
    "input", "before_agent_start", "context", "context_with_system", "before_provider_request",
    "before_provider_headers", "message_end",
];

/// Whether a request failed because the program that runs the extensions has ended.
pub(crate) fn host_gone(error: &str) -> bool {
    error == EXITED || error.starts_with(UNSENT)
}

pub(crate) struct Host {
    child: Mutex<Child>,
    input: Arc<Mutex<BufWriter<ChildStdin>>>,
    routes: Routes,
    sequence: AtomicU64,
    input_listeners: Arc<std::sync::atomic::AtomicBool>,
    widget_layout: Arc<Mutex<(u64, Value)>>,
    active_theme: Arc<Mutex<Option<String>>>,
    pub(crate) transcript_display: crate::interactive::transcript::SharedDisplay,
    mcp_servers: Arc<Mutex<Option<Value>>>,
    active_tools: Arc<Mutex<Option<Value>>>,
    pub providers: crate::catalog::ProviderRegistrations,
    operation_registry: Mutex<Option<crate::catalog::ProviderRegistrations>>,
    registry_snapshot: Mutex<Option<RegistrySnapshot>>,
    hook_sequence: AtomicU64,
    hook_replies: Arc<Mutex<HashMap<u64, SyncSender<Value>>>>,
    hook_streams: Arc<Mutex<HashMap<u64, mpsc::Sender<Value>>>>,
    /// Events whose first handler was added after load.
    late_events: Arc<Mutex<HashSet<String>>>,
    /// The extension whose file is being loaded, and since when.
    loading: Loading,
    /// The person has been told that this host exited.
    exit_told: std::sync::atomic::AtomicBool,
}
type Loading = Arc<Mutex<Option<(String, std::time::Instant)>>>;
const LOAD_LIMIT: Duration = Duration::from_secs(30);
impl Drop for Host {
    fn drop(&mut self) {
        let child = self.child.get_mut().unwrap();
        // Ask first, so that the host can end the programs `pi.exec` started.
        #[cfg(unix)]
        if matches!(child.try_wait(), Ok(None))
            && let Some(pid) = i32::try_from(child.id()).ok().and_then(rustix::process::Pid::from_raw)
        {
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
            let deadline = std::time::Instant::now() + Duration::from_secs(1);
            while matches!(child.try_wait(), Ok(None)) && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}
impl Host {
    #[cfg(any(unix, windows))]
    pub(crate) fn keyboard_protocol(&self, active: bool) {
        let _ = self.send(&object! {op:"keyboard_protocol",active:active});
    }
    #[cfg(any(unix, windows))]
    pub(crate) fn working_frame(&self, active: bool, frame: &str, message: &str, verbatim: bool) {
        let _=self.send(&object!{op:"working_frame",active:active,frame:frame,message:message,verbatim:verbatim});
    }
    pub(crate) fn has_input_listeners(&self) -> bool {
        self.input_listeners
            .load(std::sync::atomic::Ordering::Acquire)
    }
    #[cfg(any(unix, windows))]
    pub(crate) fn terminal_input(&self, data: &str) -> Result<String, Error> {
        let response = self.request(
            object! {op:"terminal_input",data:data},
            &Cancellation::default(),
            |_| Ok(()),
        )?;
        response
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| "Invalid terminal input listener response".into())
    }
    #[cfg(any(unix, windows))]
    pub(crate) fn editor_event(&self, text: &str, data: Option<&str>) -> Result<Value, Error> {
        let mut message = object! {op:"editor_event",text:text};
        if let Some(data) = data {
            message["data"] = data.into();
        }
        self.request(message, &Cancellation::default(), |_| Ok(()))
    }
    pub fn widget_layout(&self, revision: u64) -> Option<(u64, Value)> {
        let current = self.widget_layout.lock().unwrap();
        (current.0 != revision).then(|| current.clone())
    }
    #[cfg(any(unix, windows))]
    pub fn resize_widgets(&self, width: usize, height: usize) -> Result<(), Error> {
        self.tell(&object! {op:"widget_resize",columns:width,rows:height})
    }
    pub(crate) fn terminal_capabilities(&self, capabilities: Value) -> Result<(), Error> {
        self.tell(&object! {op:"terminal_capabilities",capabilities:capabilities})
    }
    #[cfg(any(unix, windows))]
    pub(crate) fn footer_provider_count(&self, count: usize) -> Result<(), Error> {
        self.tell(&object! {op:"footer_provider_count",count:count})
    }
    #[cfg(any(unix, windows))]
    pub(crate) fn completion_query(&self, mut message: Value) -> Result<u64, Error> {
        let id = self.sequence.fetch_add(1, Ordering::Relaxed);
        message["id"] = id.into();
        self.send(&message)?;
        Ok(id)
    }
    #[cfg(any(unix, windows))]
    pub(crate) fn reply_completion_base(
        &self,
        id: u64,
        token: u64,
        result: Value,
    ) -> Result<(), Error> {
        self.send(&object! {op:"completion_base",id:id,token:token,result:result})
    }
    #[cfg(any(unix, windows))]
    pub(crate) fn cancel_completion(&self, id: u64) {
        let _ = self.send(&object! {op:"completion_cancel",id:id});
    }
    #[cfg(any(unix, windows))]
    pub(crate) fn apply_completion(&self, id: u64, index: usize) -> Result<Value, Error> {
        self.request(
            object! {op:"completion_apply",id:id,index:index},
            &Cancellation::default(),
            |_| Ok(()),
        )
    }
    fn new(cwd: &Path) -> Result<Self, Error> {
        let host = include_str!("extensions/host.cjs");
        let tool_html = include_str!("extensions/tool-html.cjs");
        let mut random = [0u8; 16];
        getrandom::getrandom(&mut random).map_err(|error| error.to_string())?;
        let secret: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
        // Read the embedded modules before handing stdin to the request loop.
        // The source itself can exceed the platform's command line limits.
        let mut child = crate::process_env::command("node")
            .args([
                // Node blames the user's package.json for every extension it loads.
                "--disable-warning=MODULE_TYPELESS_PACKAGE_JSON",
                "-e",
                // An extension stuck in a loop never sees its input close, so a second
                // thread ends the process once Typo is gone.
                r#"new (require('node:worker_threads').Worker)(`const parent = process.ppid;
setInterval(() => { if (process.ppid !== parent) process.kill(process.pid, 'SIGKILL'); }, 500);`, {eval:true}).unref();
const source = Buffer.alloc(Number(process.argv.splice(1, 1)[0]));
const {readSync} = require('node:fs');
for (let offset = 0; offset < source.length;) {
    const count = readSync(0, source, offset, source.length - offset, null);
    if (count === 0) throw Error('Incomplete extension host source');
    offset += count;
}
eval(source.toString('utf8'));"#,
                &(tool_html.len() + host.len()).to_string(),
            ])
            .env("TYPO_FRAME_MARK", &secret)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|error| match error.kind() {
                std::io::ErrorKind::NotFound => "Extensions need Node.js, and `node` was not found on PATH. Install Node.js 24 or newer, or start without extensions using \"typo -ne\".".into(),
                _ => Error::from(error),
            })?;
        let mut input = BufWriter::new(child.stdin.take().unwrap());
        if let Err(error) = input
            .write_all(tool_html.as_bytes())
            .and_then(|()| input.write_all(host.as_bytes()))
            .and_then(|()| input.flush())
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error.into());
        }
        let input = Arc::new(Mutex::new(input));
        let stdout = child.stdout.take().unwrap();
        let routes: Routes = Arc::new(Mutex::new(Some(HashMap::new())));
        let reader = routes.clone();
        let hook_replies: Arc<Mutex<HashMap<u64, SyncSender<Value>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let hook_reader = Arc::clone(&hook_replies);
        let hook_streams: Arc<Mutex<HashMap<u64, mpsc::Sender<Value>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let hook_stream_reader = Arc::clone(&hook_streams);
        let mcp_servers = Arc::new(Mutex::new(None));
        let active_tools = Arc::new(Mutex::new(None));
        let tool_updates = Arc::clone(&active_tools);
        let providers = crate::catalog::ProviderRegistrations::default();
        let provider_updates = providers.clone();
        let server_updates = Arc::clone(&mcp_servers);
        let widget_layout = Arc::new(Mutex::new((0u64, Value::Null)));
        let widget_updates = Arc::clone(&widget_layout);
        let late_events = Arc::new(Mutex::new(HashSet::new()));
        let late_event_updates = Arc::clone(&late_events);
        let active_theme = Arc::new(Mutex::new(None));
        let theme_updates = Arc::clone(&active_theme);
        let transcript_display = crate::interactive::transcript::SharedDisplay::default();
        let display_updates = Arc::clone(&transcript_display);
        let input_listeners = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let input_updates = Arc::clone(&input_listeners);
        let faux = Arc::new(crate::faux::HostBridge::default());
        let faux_reader = Arc::clone(&faux);
        let faux_writer = Arc::clone(&input);
        let loading = Loading::default();
        let loading_updates = Arc::clone(&loading);
        std::thread::spawn(move || {
            let mut faux_workers: HashMap<u64, Sender<Value>> = HashMap::new();
            let mut output = BufReader::new(stdout);
            let mut bytes = Vec::new();
            let mark = format!("\x1e{secret}").into_bytes();
            loop {
                bytes.clear();
                if !matches!(output.read_until(b'\n', &mut bytes), Ok(n) if n > 0) {
                    break;
                }
                // Anything before the frame marker is stray output.
                let marker = bytes.windows(mark.len()).rposition(|part| part == mark);
                let noise = &bytes[..marker.unwrap_or(bytes.len())];
                if !noise.is_empty() {
                    let _ = std::io::stderr().write_all(noise);
                }
                let Some(marker) = marker else { continue };
                let Ok(line) = std::str::from_utf8(&bytes[marker + mark.len()..]) else {
                    continue;
                };
                let Ok(mut frame) = json::parse(line.trim_end()) else {
                    reject_frame(line, &reader, &hook_reader, &hook_stream_reader);
                    continue;
                };
                if frame["workingStatus"].is_object() {
                    #[cfg(any(unix, windows))]
                    let _ = crate::working_indicator::configure(&frame["workingStatus"]);
                    continue;
                }
                if frame.has_key("loading") {
                    *loading_updates.lock().unwrap() = frame["loading"]
                        .as_str()
                        .map(|path| (path.to_owned(), std::time::Instant::now()));
                    continue;
                }
                if frame["subscribedEvents"].is_array() {
                    let names = frame["subscribedEvents"].members().filter_map(Value::as_str);
                    late_event_updates
                        .lock()
                        .unwrap()
                        .extend(names.map(str::to_owned));
                    continue;
                }
                if let Some(n) = frame["terminalInputListeners"].as_u64() {
                    input_updates.store(n > 0, std::sync::atomic::Ordering::Release);
                    continue;
                }
                if let Some(expanded) = frame["toolsExpanded"].as_bool() {
                    display_updates.lock().unwrap().expanded = expanded;
                    continue;
                }
                if frame.has_key("hiddenThinkingLabel") {
                    display_updates.lock().unwrap().hidden_label = frame["hiddenThinkingLabel"]
                        .as_str()
                        .map(crate::interactive::transcript::renderer_text)
                        .map(Arc::from);
                    continue;
                }
                if frame["themeSelection"].is_object() {
                    let selected = &frame["themeSelection"];
                    *theme_updates.lock().unwrap() = selected["name"].as_str().map(str::to_owned);
                    if let Some(name) = selected["persist"].as_str()
                        && let Err(error) = crate::resources::update_global_settings(|settings| {
                            settings["theme"] = name.into();
                            Ok(())
                        })
                    {
                        eprintln!("Could not save theme: {error}");
                    }
                    continue;
                }
                if let Some(text) = frame["lateNotice"].as_str() {
                    #[cfg(any(unix, windows))]
                    crate::editor::pin_notice(&crate::interactive::strip_ansi_and_controls(text, true));
                    // A new widget revision makes the editor draw again.
                    widget_updates.lock().unwrap().0 += 1;
                    continue;
                }
                if frame["widgetLayout"].is_object() {
                    let mut current = widget_updates.lock().unwrap();
                    current.0 = current.0.wrapping_add(1);
                    current.1 = frame["widgetLayout"].clone();
                    continue;
                }
                if frame["providers"].is_object() {
                    provider_updates.replace(frame["providers"].clone());
                    continue;
                }
                if frame["virtualModels"].is_object() {
                    provider_updates.replace_virtual_models(frame["virtualModels"].clone());
                    continue;
                }
                if frame["codexWebSocketDebug"].is_object() {
                    // The public debug accessors are synchronous in JavaScript,
                    // so the host mirrors the last snapshot and forwards the two
                    // stateful operations that must reach the native transport.
                    let request = &frame["codexWebSocketDebug"];
                    let session = request["session"].as_str().filter(|id| !id.is_empty());
                    match request["op"].as_str() {
                        Some("reset") => {
                            crate::codex_responses::stats::reset(session);
                            crate::codex_responses::websocket::clear_fallback(session);
                        }
                        Some("close") => match session {
                            Some(session) => {
                                crate::codex_responses::websocket::close_session(session)
                            }
                            None => crate::codex_responses::websocket::close_all(),
                        },
                        _ => {}
                    }
                    continue;
                }
                if frame["mcpRegistrationError"]["type"] == "extension_error" {
                    // Idle extension callbacks have no request route. RPC's frame
                    // writer serializes their diagnostics with normal responses.
                    let _ = crate::rpc::write(frame.remove("mcpRegistrationError"));
                    continue;
                }
                if frame["mcpServers"].is_array() {
                    *server_updates.lock().unwrap() = Some(frame["mcpServers"].clone());
                    continue;
                }
                if frame["activeToolsSelection"].is_array() {
                    *tool_updates.lock().unwrap() = Some(frame["activeToolsSelection"].clone());
                    continue;
                }
                if frame["fauxOperation"].is_object() {
                    let operation = frame["fauxOperation"].clone();
                    let op = operation["op"].as_str().unwrap_or_default();
                    if op == "next" {
                        let seq = operation["seq"].as_u64().unwrap_or(0);
                        if let Some(worker) = faux_workers.get(&seq) {
                            // Paced streams get one worker per stream; every
                            // token reuses it instead of creating a thread.
                            let _ = worker.send(operation);
                            continue;
                        }
                        // Unpaced chunks never sleep, so stay on the reader.
                        let mut reply = faux_reader.dispatch(&operation);
                        reply["op"] = "faux_result".into();
                        reply["id"] = operation["id"].clone();
                        if write_message(&faux_writer, &reply).is_err() {
                            break;
                        }
                        continue;
                    }
                    let mut reply = faux_reader.dispatch(&operation);
                    reply["op"] = "faux_result".into();
                    reply["id"] = operation["id"].clone();
                    if op == "start"
                        && reply["paced"].as_bool().unwrap_or(false)
                        && let Some(seq) = reply["seq"].as_u64()
                    {
                        let (sender, receiver) = mpsc::channel::<Value>();
                        let faux = Arc::clone(&faux_reader);
                        let writer = Arc::clone(&faux_writer);
                        std::thread::spawn(move || {
                            while let Ok(operation) = receiver.recv() {
                                let mut reply = faux.dispatch(&operation);
                                reply["op"] = "faux_result".into();
                                reply["id"] = operation["id"].clone();
                                if write_message(&writer, &reply).is_err() {
                                    break;
                                }
                            }
                        });
                        faux_workers.insert(seq, sender);
                    } else if op == "release"
                        && let Some(seq) = operation["seq"].as_u64()
                    {
                        faux_workers.remove(&seq);
                    }
                    if write_message(&faux_writer, &reply).is_err() {
                        break;
                    }
                    continue;
                }
                if frame["op"] == "model_operation_hook_result" {
                    if let Some(hook) = frame["hookId"]
                        .as_u64()
                        .and_then(|id| hook_reader.lock().unwrap().remove(&id))
                    {
                        let _ = hook.try_send(frame);
                    }
                    continue;
                }
                if matches!(
                    frame["op"].as_str(),
                    Some(
                        "model_operation_hook_chunk"
                            | "model_operation_hook_stream_end"
                            | "model_operation_hook_stream_error"
                    )
                ) {
                    let hook_id = frame["hookId"].as_u64();
                    let target = hook_id.and_then(|id| {
                        let streams = hook_stream_reader.lock().unwrap();
                        streams.get(&id).cloned()
                    });
                    if let Some(stream) = target {
                        let terminal = frame["op"] != "model_operation_hook_chunk";
                        let _ = stream.send(frame);
                        if terminal && let Some(id) = hook_id {
                            hook_stream_reader.lock().unwrap().remove(&id);
                        }
                    }
                    continue;
                }
                // A frame nothing here reads must not end the host for every extension.
                let Some(id) = frame["requestId"].as_u64() else {
                    continue;
                };
                let target = reader
                    .lock()
                    .unwrap()
                    .as_ref()
                    .and_then(|m| m.get(&id))
                    .cloned();
                if let Some(route) = target {
                    if (frame.has_key("result") || frame.has_key("error"))
                        && let Some(hook) = &route.ordered_hook
                    {
                        hook.finish();
                    }
                    if let Some(watch) = route.preflight
                        && watch.suspended.load(Ordering::Acquire)
                    {
                        // The extension can finish preflight while the agent
                        // worker is blocked inside another turn's transport.
                        if frame.has_key("result") {
                            let _ = watch
                                .channel
                                .send(crate::rpc::Input::PreflightHookCompleted(watch.completion));
                        } else if frame.has_key("update") {
                            let event = frame.remove("update");
                            if event["type"] == "extension_abort" {
                                watch.cancel.abort();
                            } else {
                                let _ = watch.channel.send(crate::rpc::Input::Event(event));
                            }
                            continue;
                        } else if frame["modelOperation"].is_object()
                            || frame["cancelModelOperation"].is_number()
                        {
                            let _ = watch.channel.send(crate::rpc::Input::PreflightOperation(
                                frame,
                                watch.operations,
                            ));
                            continue;
                        }
                    }
                    let _ = route.replies.send(frame);
                }
            }
            reader.lock().unwrap().take();
            // Nothing may wait for a host that is gone: no key, and no widget it drew.
            input_updates.store(false, std::sync::atomic::Ordering::Release);
            {
                let mut layout = widget_updates.lock().unwrap();
                *layout = (layout.0.wrapping_add(1), Value::Null);
            }
            hook_reader.lock().unwrap().clear();
            hook_stream_reader.lock().unwrap().clear();
        });
        Ok(Self {
            child: Mutex::new(child),
            input,
            routes,
            sequence: AtomicU64::new(1),
            widget_layout,
            active_theme,
            transcript_display,
            input_listeners,
            mcp_servers,
            active_tools,
            providers,
            operation_registry: Mutex::new(None),
            registry_snapshot: Mutex::new(None),
            hook_sequence: AtomicU64::new(1),
            hook_replies,
            hook_streams,
            late_events,
            loading,
            exit_told: Default::default(),
        })
    }
    pub(crate) fn exited(&self) -> bool {
        self.routes.lock().unwrap().is_none()
    }
    /// Keep the host up to date. One that has exited has nothing to keep.
    fn tell(&self, message: &Value) -> Result<(), Error> {
        match self.send(message) {
            Err(error) if host_gone(&error.to_string()) => Ok(()),
            sent => sent,
        }
    }
    /// Whether the host's event loop still handles requests.
    fn responds(&self) -> bool {
        let id = self.sequence.fetch_add(1, Ordering::Relaxed);
        let (replies, output) = mpsc::channel();
        match self.routes.lock().unwrap().as_mut() {
            Some(routes) => routes.insert(
                id,
                RequestRoute {
                    replies,
                    ordered_hook: None,
                    preflight: None,
                },
            ),
            None => return false,
        };
        let answered = self.send(&object! {op:"ping",requestId:id}).is_ok()
            && output.recv_timeout(Duration::from_secs(1)).is_ok();
        if let Some(routes) = self.routes.lock().unwrap().as_mut() {
            routes.remove(&id);
        }
        answered
    }
    pub fn stream_provider(
        &self,
        model: Value,
        messages: &Value,
        options: Value,
        start: Option<&crate::provider::MessageStart>,
        stream: &mut crate::stream::Stream,
        sink: &crate::events::Events,
    ) -> Result<(Value, String), Error> {
        let cancel = sink.cancel.clone();
        let result = self.request(
            object! {op:"provider_stream",model:model,messages:messages.clone(),options:options,messageUpdateContextId:sink.message_update_context_id()},
            &cancel,
            |event| {
                if event["type"] == "provider_hook_update" {
                    return sink.emit(event["event"].clone());
                }
                if event["type"] == "provider_hook_ready" {
                    return self.send(&object! {op:"provider_ready",requestId:event["streamId"].clone(),pending:sink.has_pending_messages()});
                }
                let partial = &event["partial"];
                if partial.is_object() {
                    stream.scripted = Some(partial.clone());
                    sink.set_usage(partial["usage"].clone());
                }
                if event["type"] == "start" {
                    if let Some(start) = start {
                        start.publish(Some(partial), sink)?;
                    }
                    self.send(
                        &object! {op:"provider_ready",requestId:event["streamId"].clone()},
                    )?;
                } else {
                    sink.scripted_update(event)?;
                }
                Ok(())
            },
        )?;
        if result["role"] != "assistant" || !result["content"].is_array() {
            return Err("Custom provider did not return an assistant message".into());
        }
        sink.set_usage(result["usage"].clone());
        stream.scripted = Some(result.clone());
        let reason = match result["stopReason"].as_str() {
            Some("toolUse") => "tool_calls",
            Some("length") => "length",
            Some("stop") => "stop",
            Some("error" | "aborted") => {
                return Err(result["errorMessage"]
                    .as_str()
                    .unwrap_or("Provider request failed")
                    .to_owned()
                    .into());
            }
            _ => return Err("Invalid custom provider stop reason".into()),
        };
        let reply =
            crate::session_message::decode(&result)?.ok_or("Missing custom provider message")?;
        Ok((reply, reason.to_owned()))
    }
    fn model_operation(&self, operation: Value, operations: &ModelOperations) -> Result<(), Error> {
        let providers = self
            .operation_registry
            .lock()
            .unwrap()
            .clone()
            .ok_or("Missing model registry")?;
        let host = providers.host.upgrade().ok_or(EXITED)?;
        let id = operation["id"]
            .as_u64()
            .ok_or("Missing model operation ID")?;
        let cancel = Cancellation::default();
        operations.0.lock().unwrap().insert(id, cancel.clone());
        let hooks = ModelHooks::new(host.clone(), id, &operation["hooks"]);
        let active = operations.0.clone();
        let started = std::thread::Builder::new()
            .name("extension-model-operation".into())
            .spawn(move || {
                let mut reply =
                    object! {op:"model_operation_result",operationId:operation["id"].clone()};
                if matches!(
                    operation["name"].as_str(),
                    Some(
                        "models.refreshPhase" | "models.persistRefresh" | "models.resolveRefreshed"
                    )
                ) {
                    let args = &operation["args"];
                    let result = (|| {
                        let provider = args[0].as_str().ok_or("Missing provider ID")?;
                        if operation["name"] == "models.resolveRefreshed" {
                            return crate::catalog::resolve_refreshed_models(
                                provider, &args[1], &providers,
                            );
                        }
                        if operation["name"] == "models.persistRefresh" {
                            return crate::catalog::persist_refresh(provider, &args[1], &cancel)
                                .map(Value::from);
                        }
                        let network = args[1] == true;
                        let enabled = args[2]["allowNetwork"]
                            .as_bool()
                            .unwrap_or_else(crate::process_env::model_network_enabled);
                        let mut phase = if network && !enabled {
                            Value::new_object()
                        } else {
                            crate::catalog::extension_refresh_phase(
                                provider, network, &providers, &cancel,
                            )?
                        };
                        phase["networkEnabled"] = enabled.into();
                        Ok::<_, Error>(phase)
                    })();
                    match result {
                        Ok(result) => reply["result"] = result,
                        Err(error) => reply["error"] = error.to_string().into(),
                    }
                    active.lock().unwrap().remove(&id);
                    let _ = host.send(&reply);
                    return;
                }
                if operation["name"] == "models.refresh" {
                    let result =
                        host.refresh_model_registry(&operation["args"][2], &providers, &cancel);
                    match result {
                        Ok(result) => reply["result"] = result,
                        Err(error) => reply["error"] = error.to_string().into(),
                    }
                    active.lock().unwrap().remove(&id);
                    let _ = host.send(&reply);
                    return;
                }
                if operation["name"] == "models.getAvailableOfType" {
                    let result = (|| {
                        let kind = operation["args"][0].as_str().ok_or("Missing model type")?;
                        let provider = operation["args"][1].as_str();
                        host.sync_registry_snapshot(false, None, Some(&cancel))?;
                        let snapshot = host
                            .registry_snapshot
                            .lock()
                            .unwrap()
                            .as_ref()
                            .map(|entry| entry.data.clone())
                            .ok_or("Missing registry snapshot")?;
                        crate::catalog::available_of_type(
                            kind, provider, &snapshot, &providers, &cancel,
                        )
                    })();
                    match result {
                        Ok(models) => reply["result"] = models.into(),
                        Err(error) => reply["error"] = error.to_string().into(),
                    }
                    active.lock().unwrap().remove(&id);
                    let _ = host.send(&reply);
                    return;
                }
                if operation["name"] == "models.refreshOAuth" {
                    let args = &operation["args"];
                    let gateway = args[2]["gateway"].as_str();
                    match args[0].as_str() {
                        Some(provider) => match oauth::refresh_credential(
                            provider,
                            &args[1],
                            gateway,
                            &cancel,
                        ) {
                            Ok(result) => reply["result"] = result,
                            Err(error) => reply["error"] = error.to_string().into(),
                        },
                        None => reply["error"] = "Missing OAuth provider".into(),
                    }
                    active.lock().unwrap().remove(&id);
                    let _ = host.send(&reply);
                    return;
                }
                if operation["name"] == "models.getProviderAuth" {
                    let provider = operation["args"][0].as_str().unwrap_or_default();
                    match crate::catalog::provider_auth_result(provider, &providers, &cancel, &operation["args"][1]) {
                        Ok(result) => reply["result"] = result.into(),
                        Err(error) => {
                            reply["error"] =
                                format!("API key auth failed for provider {provider}: {error}")
                                    .into()
                        }
                    }
                    active.lock().unwrap().remove(&id);
                    let _ = host.send(&reply);
                    return;
                }
                if operation["name"] == "models.getApiKeyAndHeaders" {
                    let reference = &operation["args"][0];
                    let kind = reference["type"].as_str().unwrap_or("chat");
                    let result = host
                        .sync_registry_snapshot(false, None, Some(&cancel))
                        .and_then(|()| {
                            // A caller may supply a model with static headers even when
                            // its provider has no entry in the registry.
                            if reference["api"].is_string() && reference["provider"].is_string() && reference["id"].is_string() {
                                return Ok(reference.clone());
                            }
                            let snapshot = host.registry_snapshot.lock().unwrap();
                            snapshot
                                .as_ref()
                                .and_then(|entry| {
                                    crate::catalog::snapshot_model(
                                        &entry.data,
                                        kind,
                                        reference["provider"].as_str()?,
                                        reference["id"].as_str()?,
                                    )
                                })
                                .map(|model| model.clone())
                                .ok_or_else(|| "Unknown model".into())
                        })
                        .and_then(|model| {
                            crate::connection::Connection::catalog_model(&model, &providers)
                        })
                        .and_then(|connection| connection.operation_auth(&cancel));
                    reply["result"] =
                        result.unwrap_or_else(|error| object! {ok:false,error:error.to_string()});
                    active.lock().unwrap().remove(&id);
                    let _ = host.send(&reply);
                    return;
                }
                if matches!(
                    operation["name"].as_str(),
                    Some("models.stream" | "models.streamSimple")
                ) {
                    let (sender, updates) = mpsc::sync_channel(16);
                    let hooks = ModelHooks::new(host.clone(), id, &operation["hooks"]);
                    let mut events = crate::events::Events::new(false);
                    events.channel = Some(sender);
                    events.cancel = cancel;
                    let result = std::thread::scope(|scope| {
                        scope.spawn(|| {
                            let mut arguments = HashMap::<usize, String>::new();
                            for update in updates {
                                if let crate::rpc::Input::Event(frame) = update
                                    && frame["assistantMessageEvent"].is_object()
                                {
                                    let event = &frame["assistantMessageEvent"];
                                    let mut reply = object! {op:"model_operation_event",
                                    operationId:id,event:event.clone()};
                                    if let Some(index) = event["contentIndex"].as_usize() {
                                        if event["type"] == "toolcall_delta"
                                            && let Some(delta) = event["delta"].as_str()
                                        {
                                            if frame.has_key("toolCall") {
                                                reply["toolCall"] = frame["toolCall"].clone();
                                            } else {
                                                let buffer = arguments.entry(index).or_default();
                                                buffer.push_str(delta);
                                                reply["arguments"] =
                                                    crate::stream_json::parse(buffer);
                                            }
                                        } else if event["type"] == "toolcall_end" {
                                            arguments.remove(&index);
                                        }
                                    }
                                    let _ = host.send(&reply);
                                }
                            }
                        });
                        let result = crate::model_call::chat(
                            &operation,
                            &providers,
                            &mut events,
                            Some(&hooks),
                        );
                        events.channel.take();
                        result
                    });
                    match result {
                        Ok(message) => reply["result"] = message,
                        Err(error) => reply["error"] = error.to_string().into(),
                    }
                    active.lock().unwrap().remove(&id);
                    let _ = host.send(&reply);
                    return;
                }
                let result = operation["name"]
                    .as_str()
                    .ok_or_else(|| "Missing model operation".into())
                    .and_then(|name| {
                        if operation["sdkProvider"] == true {
                            crate::model_call::Request::from_sdk_provider(name, &operation["args"])
                        } else {
                            crate::model_call::Request::prepare(name, &operation["args"], &providers)
                        }
                    });
                match result {
                    Ok(request) => reply["result"] = request.execute(&cancel, Some(&hooks)),
                    Err(error) => {
                        reply["result"] = crate::model_call::failed_operation(
                            operation["name"].as_str().unwrap_or_default(),
                            &operation["args"][0],
                            &error.to_string(),
                            cancel.aborted(),
                        );
                    }
                }
                active.lock().unwrap().remove(&id);
                let _ = host.send(&reply);
            });
        if let Err(error) = started {
            operations.cancel(id);
            return Err(error.into());
        }
        Ok(())
    }

    fn send(&self, message: &Value) -> Result<(), Error> {
        write_message(&self.input, message)
    }
    #[cfg(any(unix, windows))]
    fn text_dialog(
        &self,
        request: &Value,
        cancel: &Cancellation,
        output: &mpsc::Receiver<Value>,
        pending: &mut std::collections::VecDeque<Value>,
    ) -> Result<(), Error> {
        // JS may close or replace the dialog while the terminal is waiting for a key.
        let dismisses = |frame: &Value| {
            let dialog = &frame["terminalDialog"];
            frame.has_key("error")
                || frame.has_key("result")
                || (dialog.is_object()
                    && (dialog["closed"] != true || dialog["id"] == request["id"]))
        };
        let mut closed = pending.iter().any(dismisses);
        let value = crate::editor::Editor::read_dialog(request, |term| {
            loop {
                if closed || cancel.aborted() {
                    return Ok(crate::terminal::Key::Eof);
                }
                if let Some(key) = term.poll_key()? {
                    return Ok(key);
                }
                match output.recv_timeout(Duration::from_millis(15)) {
                    Ok(frame) => {
                        closed = dismisses(&frame);
                        pending.push_back(frame);
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => {
                        return Err(EXITED.into());
                    }
                }
            }
        })?;
        self.send(&object! {op:"ui_response",reply:{id:request["id"].clone(),cancelled:value.is_none(),value:value}})
    }

    fn refresh_model_registry(
        &self,
        options: &Value,
        providers: &crate::catalog::ProviderRegistrations,
        cancel: &Cancellation,
    ) -> Result<Value, Error> {
        let scope = if options["providers"].is_null() {
            None
        } else {
            if !options["providers"].is_array() {
                return Err("Expected an array of provider IDs".into());
            }
            Some(
                options["providers"]
                    .members()
                    .map(|id| {
                        id.as_str()
                            .map(str::to_owned)
                            .ok_or("Expected a provider ID")
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            )
        };
        let allow_network = options["allowNetwork"]
            .as_bool()
            .unwrap_or_else(crate::process_env::model_network_enabled);
        let mut errors = Vec::new();
        if allow_network && !cancel.aborted() {
            match crate::catalog::refresh_providers(
                scope.as_deref(),
                options["force"] == true,
                providers,
                cancel,
            ) {
                Ok(refresh_errors) => errors.extend(
                    refresh_errors
                        .into_iter()
                        .map(|(id, message)| json::array![id, message]),
                ),
                Err(error) if !cancel.aborted() => return Err(error),
                Err(_) => {}
            }
        }
        self.sync_registry_snapshot(true, scope.as_deref(), Some(cancel))?;
        Ok(object! {aborted:cancel.aborted(),errors:errors})
    }

    fn sync_registry_snapshot(
        &self,
        force: bool,
        scope: Option<&[String]>,
        cancel: Option<&Cancellation>,
    ) -> Result<(), Error> {
        let mut cached = self.registry_snapshot.lock().unwrap();
        if cancel.is_some_and(Cancellation::aborted) {
            return Ok(());
        }
        let Some(registry) = self.operation_registry.lock().unwrap().clone() else {
            return Ok(());
        };
        let dir = crate::resources::agent_dir()?;
        let version = RegistryVersion {
            registrations: registry.revision.load(Ordering::Acquire),
            files: ["models.json", "auth.json", "models-store.json"].map(|name| {
                let file = dir.join(name).metadata().ok()?;
                Some((file.modified().ok()?, file.len()))
            }),
        };
        if force || cached.as_ref().is_none_or(|entry| entry.version != version) {
            let snapshot = crate::catalog::extension_registry_snapshot(&registry);
            if cancel.is_some_and(Cancellation::aborted) {
                return Ok(());
            }
            let mut snapshot = snapshot?;
            if let Some((scope, previous)) = scope.zip(cached.as_ref()) {
                Self::retain_unselected_providers(&mut snapshot, &previous.data, scope);
            }
            let frame = object! {op:"model_registry",snapshot:snapshot};
            self.send(&frame)?;
            let mut frame = frame;
            *cached = Some(RegistrySnapshot {
                version,
                data: Arc::new(frame.remove("snapshot")),
            });
        }
        Ok(())
    }

    fn retain_unselected_providers(snapshot: &mut Value, previous: &Value, scope: &[String]) {
        use std::collections::{HashMap, HashSet};

        let selected: HashSet<_> = scope.iter().map(String::as_str).collect();
        let mut replacements: HashMap<_, Vec<_>> = HashMap::new();
        for entry in snapshot["models"].members() {
            let provider = entry["provider"].as_str().unwrap_or_default();
            if selected.contains(provider) {
                let kind = entry["type"].as_str().unwrap_or("chat");
                replacements
                    .entry((kind, provider))
                    .or_default()
                    .push(entry.clone());
            }
        }
        let mut models = Vec::new();
        for entry in previous["models"].members() {
            let provider = entry["provider"].as_str().unwrap_or_default();
            if selected.contains(provider) {
                let kind = entry["type"].as_str().unwrap_or("chat");
                if let Some(replacement) = replacements.remove(&(kind, provider)) {
                    models.extend(replacement);
                }
            } else {
                models.push(entry.clone());
            }
        }
        for entry in snapshot["models"].members() {
            let provider = entry["provider"].as_str().unwrap_or_default();
            let kind = entry["type"].as_str().unwrap_or("chat");
            if let Some(replacement) = replacements.remove(&(kind, provider)) {
                models.extend(replacement);
            }
        }
        snapshot["models"] = models.into();
        let mut providers = previous["providers"].clone();
        for id in scope {
            if snapshot["providers"].has_key(id) {
                providers[id.as_str()] = snapshot["providers"][id.as_str()].clone();
            } else {
                providers.remove(id);
            }
        }
        snapshot["providers"] = providers;
    }

    fn request(
        &self,
        message: Value,
        cancel: &Cancellation,
        update: impl FnMut(Value) -> Result<(), Error>,
    ) -> Result<Value, Error> {
        self.request_with_session_actions(message, cancel, update, None, None)
    }

    fn request_with_session_actions(
        &self,
        message: Value,
        cancel: &Cancellation,
        update: impl FnMut(Value) -> Result<(), Error>,
        select_session: Option<&mut HandleSessionAction<'_>>,
        entered: Option<&mut dyn FnMut()>,
    ) -> Result<Value, Error> {
        self.request_with_preflight(
            message,
            cancel,
            update,
            select_session,
            entered,
            None,
            None,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn request_with_preflight(
        &self,
        mut message: Value,
        cancel: &Cancellation,
        mut update: impl FnMut(Value) -> Result<(), Error>,
        mut select_session: Option<&mut HandleSessionAction<'_>>,
        mut entered: Option<&mut dyn FnMut()>,
        preflight: Option<(&crate::rpc::PreflightTurns, PreflightWatch)>,
        sent: Option<mpsc::Sender<()>>,
        ordered_hook: Option<OrderedHookCompletion>,
    ) -> Result<Value, Error> {
        if message.has_key("context") && message["op"] != "project_trust" {
            self.sync_registry_snapshot(false, None, None)?;
        }
        let id = self.sequence.fetch_add(1, Ordering::Relaxed);
        let (tx, output) = mpsc::channel();
        let (preflight_turns, watch) = match preflight {
            Some((turns, watch)) => (Some(turns), Some(watch)),
            None => (None, None),
        };
        let mut operations = watch.as_ref().map(|watch| watch.operations.clone());
        self.routes
            .lock()
            .unwrap()
            .as_mut()
            .ok_or(EXITED)?
            .insert(
                id,
                RequestRoute {
                    replies: tx,
                    ordered_hook,
                    preflight: watch.clone(),
                },
            );
        message["requestId"] = id.into();
        if select_session.is_some() {
            message["sessionActions"] = true.into();
        }
        // Boundary handlers can start after the model transport has already
        // been aborted. Their first synchronous read must see that signal.
        if cancel.aborted() {
            message["aborted"] = true.into();
        }
        let outcome = (|| {
            self.send(&message)?;
            if let Some(sent) = sent {
                let _ = sent.send(());
            }
            let mut abort_at = None;
            #[cfg(any(unix, windows))]
            let mut pending = std::collections::VecDeque::new();
            #[cfg(any(unix, windows))]
            let mut bash_input: Option<crate::terminal::BashInput> = None;
            #[cfg(any(unix, windows))]
            let mut summary_terminal = if message["event"]["type"] == "session_before_tree"
                && message["context"]["mode"] == "tui"
                && message["event"]["preparation"]["userWantsSummary"] == true
            {
                Some(crate::terminal::Terminal::branch_summary()?)
            } else if message["op"] == "oauth_login" {
                Some(crate::terminal::Terminal::open(
                    crate::terminal::Mode::Selector,
                )?)
            } else {
                None
            };
            #[cfg(any(unix, windows))]
            let mut custom = custom_ui::Views::default();
            #[cfg(any(unix, windows))]
            let mut dialog: Option<crate::session_picker::ExtensionSelector> = None;
            loop {
                if !cancel.aborted()
                    && let Some(turns) = preflight_turns
                    && let Some(watch) = &watch
                    && let Some(select) = &mut select_session
                {
                    let input = turns
                        .lock()
                        .unwrap()
                        .as_mut()
                        .and_then(|queue| queue.pop_front());
                    if let Some(input) = input {
                        let suspended = &watch.suspended;
                        suspended.store(true, Ordering::Release);
                        let result = select(SessionAction::PreflightTurn(input));
                        suspended.store(false, Ordering::Release);
                        result?;
                        continue;
                    }
                }
                #[cfg(any(unix, windows))]
                if dialog.is_none()
                    && !custom.active()
                    && let Some(terminal) = &mut summary_terminal
                    && terminal.summary_cancelled()?
                {
                    cancel.abort();
                }
                #[cfg(any(unix, windows))]
                if dialog.is_none()
                    && !custom.active()
                    && let Some(input) = &mut bash_input
                {
                    input.poll(cancel)?;
                }
                if cancel.aborted() {
                    if let Some(operations) = &operations {
                        operations.cancel_all();
                    }
                    if let Some(deadline) = abort_at {
                        if Instant::now() >= deadline {
                            // A handler that ignores the signal is abandoned. Only a
                            // blocked event loop costs the session its extensions.
                            if !self.responds() {
                                let _ = self.child.lock().unwrap().kill();
                            }
                            return Err("Extension operation aborted".into());
                        }
                    } else {
                        self.send(&object! {op:"abort",requestId:id})?;
                        abort_at = Some(Instant::now() + Duration::from_secs(1));
                    }
                }
                #[cfg(any(unix, windows))]
                if let Some(selector) = &mut dialog
                    && let Some(reply) = selector.poll()?
                {
                    dialog.take();
                    self.send(&object! {op:"ui_response",reply:reply})?;
                }
                #[cfg(any(unix, windows))]
                if dialog.is_none()
                    && let Some(event) = custom.poll()?
                {
                    self.send(&event)?;
                }
                if message["op"] == "initialize"
                    && let Some((path, since)) = self.loading.lock().unwrap().as_ref()
                    && since.elapsed() > LOAD_LIMIT
                {
                    let _ = self.child.lock().unwrap().kill();
                    let path = crate::interactive::strip_ansi_and_controls(&path, false);
                    return Err(format!("Error: Failed to load extension \"{path}\": it did not finish loading in {} seconds.\nHint: Start without extensions using \"typo -ne\".", LOAD_LIMIT.as_secs()).into());
                }
                let poll_ms = 50;
                #[cfg(any(unix, windows))]
                let poll_ms = if custom.active() { 16 } else { poll_ms };
                let receive = || output.recv_timeout(Duration::from_millis(poll_ms));
                #[cfg(any(unix, windows))]
                let frame = pending.pop_front().map_or_else(receive, Ok);
                #[cfg(not(any(unix, windows)))]
                let frame = receive();
                match frame {
                    Ok(mut reply) => {
                        if let Some(id) = reply["cancelModelOperation"].as_u64() {
                            if let Some(operations) = &operations {
                                operations.cancel(id);
                            }
                            continue;
                        }
                        if reply.has_key("nestedToolCall") {
                            let request = reply.remove("nestedToolCall");
                            let call_id = request["callId"].as_str().unwrap_or_default().to_owned();
                            let name = request["name"].as_str().unwrap_or_default().to_owned();
                            let arguments = request["args"].clone();
                            let parent = message["id"].clone();
                            // A custom signal replaces the caller's signal instead of linking to it.
                            let signal = if request["customSignal"] == true {
                                let signal = Cancellation::default();
                                if request["aborted"] == true {
                                    signal.abort();
                                }
                                signal
                            } else {
                                cancel.clone()
                            };
                            let outcome = if let Some(select) = &mut select_session {
                                select(SessionAction::ExecuteTool {
                                    name: name.clone(),
                                    arguments: arguments.clone(),
                                    call_id: call_id.clone(),
                                    parent: parent.clone(),
                                    request_id: id,
                                    cancel: signal,
                                })
                            } else {
                                Err("Nested tool calls are not available in this context".into())
                            };
                            match outcome {
                                // The agent schedules the call and answers it with a
                                // `nested_tool_result` frame.
                                Ok(value) if value.is_null() => {}
                                Ok(value) => self.send(
                                    &object! {op:"nested_tool_result",requestId:id,callId:call_id,outcome:value},
                                )?,
                                Err(error) => {
                                    let error = error.to_string();
                                    // A call that could not run keeps the `<caller>/0` id.
                                    let tool_call_id = Value::from(format!(
                                        "{}/0",
                                        parent.as_str().unwrap_or_default()
                                    ));
                                    self.send(&object! {
                                        op:"nested_tool_result",requestId:id,callId:call_id,
                                        outcome:object! {
                                            toolCall:{type:"toolCall",id:tool_call_id,name:name,arguments:arguments},
                                            result:object! {content:[{"type":"text",text:error.clone()}],details:{}},
                                            isError:true
                                        }
                                    })?;
                                }
                            }
                            continue;
                        }
                        if reply.has_key("nestedToolCancel") {
                            let call_id = reply.remove("nestedToolCancel")["callId"]
                                .as_str()
                                .unwrap_or_default()
                                .to_owned();
                            if let Some(select) = &mut select_session {
                                let _ = select(SessionAction::CancelNestedTool { call_id });
                            }
                            continue;
                        }
                        if reply["ensureTool"].is_object() {
                            // The host's grep/find tools delegate provisioning to
                            // the one updater so both tool sets share the agent
                            // `bin/` cache, asset selection and failure text.
                            let tool = reply["ensureTool"]["name"]
                                .as_str()
                                .and_then(crate::tools_manager::Tool::from_name);
                            let path = tool.and_then(|tool| {
                                crate::tools_manager::ensure(tool, |_| {})
                            });
                            let mut response = object! {
                                op:"tool_ensure_result",
                                ensureId:reply["ensureTool"]["id"].clone(),
                            };
                            response["path"] = match path {
                                Some(path) => path.to_string_lossy().into_owned().into(),
                                None => Value::Null,
                            };
                            self.send(&response)?;
                            continue;
                        }
                        if reply["modelOperation"].is_object() {
                            let operation = reply.remove("modelOperation");
                            let id = operation["id"].clone();
                            let selection = SessionAction::from_operation(
                                &operation,
                                message["event"]["type"] == "agent_settled",
                            );
                            if let Some(selection) = selection {
                                let message_error_event = selection.message_error_event();
                                // Pi's appendEntry is a plain session write, also after an abort.
                                let appends =
                                    matches!(selection, SessionAction::AppendEntry(_));
                                let result = if cancel.aborted() && !appends {
                                    Err("Extension operation aborted".into())
                                } else if let Some(select) = &mut select_session {
                                    select(selection)
                                } else {
                                    Err("Session selection is unavailable in this extension callback"
                                        .into())
                                };
                                let response = match result {
                                    Ok(value) => {
                                        object! {op:"model_operation_result",operationId:id,result:value}
                                    }
                                    Err(error) => {
                                        if let Some(event) = message_error_event
                                            && !cancel.aborted()
                                        {
                                            update(
                                                object! {"type":"extension_error",extensionPath:"<runtime>",
                                                event:event,error:error.to_string()},
                                            )?;
                                        }
                                        object! {op:"model_operation_result",operationId:id,error:error.to_string()}
                                    }
                                };
                                self.send(&response)?;
                                continue;
                            }
                            if let Err(error) = self.model_operation(
                                operation,
                                operations.get_or_insert_with(Default::default),
                            ) {
                                self.send(&object! {op:"model_operation_result",operationId:id,error:error.to_string()})?;
                            }
                            continue;
                        }
                        if let Some(error) = reply["error"].as_str() {
                            return Err(error.to_owned().into());
                        }
                        #[cfg(any(unix, windows))]
                        if reply.has_key("terminalDialog") {
                            let request = reply.remove("terminalDialog");
                            if request["method"] == "custom" {
                                if let Some(event) = custom.apply(request)? {
                                    self.send(&event)?;
                                }
                                continue;
                            }
                            if request["closed"] == true {
                                if dialog.as_ref().is_some_and(|d| *d.id() == request["id"]) {
                                    dialog.take();
                                }
                            } else {
                                #[cfg(any(unix, windows))]
                                if let Some(input) = &mut bash_input {
                                    input.replay();
                                }
                                if let Some(previous) = dialog.take() {
                                    self.send(&object! {op:"ui_response",reply:{id:previous.id().clone(),cancelled:true}})?;
                                }
                                if matches!(request["method"].as_str(), Some("input" | "editor")) {
                                    self.text_dialog(&request, cancel, &output, &mut pending)?;
                                } else {
                                    dialog = Some(crate::session_picker::ExtensionSelector::open(
                                        request,
                                    )?);
                                }
                            }
                            continue;
                        }
                        if reply["entered"] == true {
                            if let Some(entered) = &mut entered {
                                entered();
                            }
                            continue;
                        }
                        if reply.has_key("update") {
                            let event = reply.remove("update");
                            if event["bashStarted"] == true
                                && message["event"]["type"] == "user_bash"
                            {
                                #[cfg(any(unix, windows))]
                                {
                                    bash_input = crate::terminal::BashInput::active()?;
                                }
                            } else {
                                update(event)?;
                            }
                        } else if reply.has_key("result") {
                            return Ok(reply.remove("result"));
                        } else {
                            return Err("Invalid extension response".into());
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => {
                        return Err(match self.loading.lock().unwrap().as_ref() {
                            Some((path, _)) => format!("Error: Extension host exited while loading extension \"{}\".\nHint: Start without extensions using \"typo -ne\".", crate::interactive::strip_ansi_and_controls(path, false)).into(),
                            None => EXITED.into(),
                        });
                    }
                }
            }
        })();
        if outcome.is_err() && message["op"] == "provider_stream" {
            let _ = self.send(&object! {op:"abort",requestId:id});
        }
        if let Some(routes) = self.routes.lock().unwrap().as_mut() {
            routes.remove(&id);
        }
        outcome
    }
}

#[derive(Clone)]
pub(crate) struct ExtensionSettings {
    pub global: Value,
    pub project: Value,
}

#[derive(Clone, Default)]
pub struct Commands {
    settings: Option<Arc<Mutex<ExtensionSettings>>>,
    host: Option<Arc<Host>>,
    warnings: Vec<Value>,
    pub entries: Vec<Value>,
    pub(crate) llama_command: Option<String>,
    #[cfg(any(unix, windows))]
    pub shortcuts: Vec<Value>,
    pub intercepts_input: bool,
    renderers: HashSet<String>,
    message_renderers: HashSet<String>,
    entry_renderers: HashSet<String>,
    transforms_markdown: bool,
}
#[derive(Clone)]
pub(crate) struct MarkdownTransformer(Arc<Host>);

impl std::fmt::Debug for MarkdownTransformer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MarkdownTransformer")
    }
}

impl MarkdownTransformer {
    pub(crate) fn transform(
        &self,
        src: &str,
        width: usize,
        message_type: &str,
        streaming: bool,
    ) -> String {
        self.0
            .request(
                object! {op:"transform_markdown", markdown:src, context: {
                    availableWidth:width, messageType:message_type, isStreaming:streaming
                }},
                &Cancellation::default(),
                |_| Ok(()),
            )
            .ok()
            .and_then(|result| result.as_str().map(str::to_owned))
            .unwrap_or_else(|| src.to_owned())
    }
}

impl Commands {
    pub(crate) fn set_terminal_capabilities(&self, capabilities: Value) -> Result<(), Error> {
        if let Some(host) = &self.host {
            host.terminal_capabilities(capabilities)?;
        }
        Ok(())
    }

    pub(crate) fn dispose_print_context(&self) -> Result<(), Error> {
        if let Some(host) = &self.host {
            host.tell(&object! {op:"dispose_print_context"})?;
        }
        Ok(())
    }

    pub(crate) fn preflight_dispatched(&self, cancel: &Cancellation) -> Result<(), Error> {
        self.host
            .as_ref()
            .ok_or("Missing extension host")?
            .request(object! {op:"preflight_dispatched"}, cancel, |_| Ok(()))?;
        Ok(())
    }

    pub(crate) fn markdown_transformer(&self) -> Option<MarkdownTransformer> {
        self.host
            .as_ref()
            .filter(|_| self.transforms_markdown)
            .cloned()
            .map(MarkdownTransformer)
    }

    pub(crate) fn report_extensions(&self) -> Result<Value, Error> {
        let mut report = match &self.host {
            Some(host) => host.request(
                object! {op:"report_extensions"},
                &Cancellation::default(),
                |_| Ok(()),
            )?,
            None => object! {extensions:[],errors:[]},
        };
        report["warnings"] = self.warnings.clone().into();
        Ok(report)
    }

    /// The files this session loaded, with their sources, and what each registered.
    pub(crate) fn loaded_extensions(&self) -> Result<(Vec<Value>, Value), Error> {
        let Some(host) = &self.host else {
            return Ok((Vec::new(), object! {extensions:[],errors:[]}));
        };
        let ask = |registrations: bool| {
            host.request(
                object! {op:"report_extensions", registrations:registrations},
                &Cancellation::default(),
                |_| Ok(()),
            )
        };
        Ok((ask(false)?["extensions"].members().cloned().collect(), ask(true)?))
    }

    #[cfg(any(unix, windows))]
    pub(crate) fn widget_host(&self) -> Option<Arc<Host>> {
        self.host.clone()
    }
    pub fn clear_widgets(&self) -> Result<(), Error> {
        if let Some(host) = &self.host {
            let published = host.widget_layout.lock().unwrap().0 > 0;
            if host.exited() || !published && !host.has_input_listeners() {
                return Ok(());
            }
            host.request(
                object! {op:"clear_widgets"},
                &Cancellation::default(),
                |_| Ok(()),
            )?;
        }
        Ok(())
    }
    pub(crate) fn set_tools_expanded(&self, expanded: bool) -> Result<(), Error> {
        if let Some(host) = &self.host {
            host.tell(&object! {op:"tools_expanded",expanded:expanded})?;
        }
        Ok(())
    }
    pub(crate) fn terminal_header(&self) -> Option<Vec<String>> {
        let layout = self.host.as_ref()?.widget_layout.lock().unwrap();
        let lines = &layout.1["header"];
        lines.is_array().then(|| {
            lines
                .members()
                .filter_map(|v| {
                    v.as_str()
                        .map(crate::interactive::transcript::renderer_text)
                })
                .collect()
        })
    }
    pub(crate) fn active_theme(&self) -> Option<String> {
        self.host.as_ref()?.active_theme.lock().unwrap().clone()
    }
    /// A theme chosen from `/settings` replaces an extension-selected theme.
    pub(crate) fn clear_active_theme(&self) {
        if let Some(host) = &self.host {
            *host.active_theme.lock().unwrap() = None;
        }
    }
    pub fn has_renderers(&self) -> bool {
        !self.renderers.is_empty()
    }
    pub fn renders_tool(&self, name: &str) -> bool {
        self.renderers.contains(name)
    }
    pub(crate) fn render_custom(
        &self,
        item: &Value,
        expanded: bool,
        width: usize,
        output_pad: usize,
    ) -> Option<String> {
        let registry = if item["role"] == "custom" {
            &self.message_renderers
        } else {
            &self.entry_renderers
        };
        if !registry.contains(item["customType"].as_str()?) {
            return None;
        }
        self.host.as_ref()?.request(
            object!{op:"render_custom",item:item.clone(),expanded:expanded,width:width,outputPad:output_pad},
            &Cancellation::default(),
            |_| Ok(()),
        ).ok()?.as_str().map(str::to_owned)
    }
    pub fn render_tools(&self, items: Vec<Value>, display: Value) -> Value {
        if items.is_empty() {
            return Value::Null;
        }
        self.host
            .as_ref()
            .and_then(|host| {
                host.request(
                    object! {op:"render_tools",items:items,display:display},
                    &Cancellation::default(),
                    |_| Ok(()),
                )
                .ok()
            })
            .unwrap_or(Value::Null)
    }

    pub(crate) fn render_export_tools(&self, entries: &[Value], cwd: &Path) -> Value {
        if !self.has_renderers() {
            return Value::Null;
        }
        let entries: Vec<_> = entries
            .iter()
            .filter(|entry| {
                if entry["type"] != "message" {
                    return false;
                }
                let message = &entry["message"];
                match message["role"].as_str() {
                    Some("assistant") => message["content"].members().any(|part| {
                        part["type"] == "toolCall"
                            && part["name"]
                                .as_str()
                                .is_some_and(|name| self.renders_tool(name))
                    }),
                    Some("toolResult") => message["toolName"]
                        .as_str()
                        .is_some_and(|name| self.renders_tool(name)),
                    _ => false,
                }
            })
            .cloned()
            .collect();
        if entries.is_empty() {
            return Value::Null;
        }
        self.host
            .as_ref()
            .and_then(|host| {
                host.request(
                    object! {op:"render_export_tools",entries:entries,cwd:cwd.to_string_lossy().as_ref()},
                    &Cancellation::default(),
                    |_| Ok(()),
                )
                .ok()
            })
            .unwrap_or(Value::Null)
    }

    pub(crate) fn settings_snapshot(&self) -> Option<ExtensionSettings> {
        self.settings
            .as_ref()
            .map(|value| value.lock().unwrap().clone())
    }

    pub fn settings_changed(&self, saved: Value, paths: &[&[&str]]) -> Result<(), Error> {
        if let Some(settings) = &self.settings {
            let mut settings = settings.lock().unwrap();
            // Other harnesses may have written to the same file. Only reload
            // the fields this session changed until its next explicit reload.
            for path in paths {
                let mut source = &saved;
                let mut target = &mut settings.global;
                let Some((key, parents)) = path.split_last() else {
                    continue;
                };
                for parent in parents {
                    target = &mut target[*parent];
                    source = &source[*parent];
                }
                if source.has_key(key) {
                    target[*key] = source[*key].clone();
                } else {
                    target.remove(key);
                }
            }
            if let Some(host) = &self.host {
                let effective =
                    crate::resources::merge_settings(&settings.global, &settings.project);
                host.tell(&object! {op:"runtime_state",fields:{settings:effective}})?;
            }
        }
        Ok(())
    }

    pub fn resolve<'a>(&self, text: &'a str) -> Option<(&'a str, &'a str)> {
        let text = text.strip_prefix('/')?;
        let (name, args) = text.split_once(' ').unwrap_or((text, ""));
        self.entries
            .iter()
            .any(|c| c["name"] == name)
            .then_some((name, args))
    }
    /// Ends a host whose event loop is blocked: a command stuck there never
    /// reads the abort. A host that answers keeps running its commands.
    pub(crate) fn end_if_blocked(&self) {
        let Some(host) = self.host.clone() else { return };
        std::thread::spawn(move || {
            if !host.responds() {
                let _ = host.child.lock().unwrap().kill();
            }
        });
    }
    pub fn invoke(
        &self,
        name: &str,
        args: &str,
        context: Value,
        cancel: &Cancellation,
        update: impl FnMut(Value) -> Result<(), Error>,
        select_session: &mut HandleSessionAction<'_>,
    ) -> Result<(), Error> {
        let host = self.host.as_ref().ok_or("Missing extension host")?;
        host.request_with_session_actions(
            object! {op:"command",name:name,args:args,context:context},
            cancel,
            update,
            Some(select_session),
            None,
        )
        .inspect_err(|error| {
            if host_gone(&error.to_string()) {
                host.exit_told.store(true, Ordering::Relaxed);
            }
        })?;
        Ok(())
    }
    #[cfg(any(unix, windows))]
    pub fn shortcut(
        &self,
        index: usize,
        context: Value,
        cancel: &Cancellation,
        sink: &crate::events::Events,
        select_session: &mut HandleSessionAction<'_>,
    ) -> Result<(), Error> {
        let key = self
            .shortcuts
            .get(index)
            .and_then(|s| s["key"].as_str())
            .ok_or("Unknown extension shortcut")?;
        self.host
            .as_ref()
            .ok_or("Missing extension host")?
            .request_with_session_actions(
                object! {op:"shortcut", key:key, context:context},
                cancel,
                |event| sink.emit(event),
                Some(select_session),
                None,
            )?;
        Ok(())
    }
    pub fn input(
        &self,
        event: Value,
        context: Value,
        cancel: &Cancellation,
        update: impl FnMut(Value) -> Result<(), Error>,
        select_session: &mut HandleSessionAction<'_>,
    ) -> Result<Value, Error> {
        self.host
            .as_ref()
            .ok_or("Missing extension host")?
            .request_with_session_actions(
                object! {op:"input",event:event,context:context},
                cancel,
                update,
                Some(select_session),
                None,
            )
    }
    pub fn lifecycle(
        &self,
        event: &Value,
        context: Value,
        cancel: &Cancellation,
        update: impl FnMut(Value) -> Result<(), Error>,
    ) -> Result<Value, Error> {
        self.host.as_ref().ok_or("Missing extension host")?.request(
            object! {op:"lifecycle",event:event.clone(),context:context},
            cancel,
            update,
        )
    }

    /// Writes `appendEntry` calls made after a handler returned that still wait in
    /// the host. Paths that end the process without `session_shutdown` (an
    /// in-place restart) call this first. Not cancellable.
    pub(crate) fn flush_entries(
        &self,
        context: Value,
        update: impl FnMut(Value) -> Result<(), Error>,
        select_session: &mut HandleSessionAction<'_>,
    ) -> Result<(), Error> {
        let Some(host) = self.host.as_ref() else {
            return Ok(());
        };
        host.request_with_session_actions(
            object! {op:"flush_entries",context:context},
            &Cancellation::default(),
            update,
            Some(select_session),
            None,
        )?;
        Ok(())
    }
    pub(crate) fn lifecycle_with_session_actions(
        &self,
        event: Value,
        context: Value,
        cancel: &Cancellation,
        update: impl FnMut(Value) -> Result<(), Error>,
        select_session: &mut HandleSessionAction<'_>,
    ) -> Result<Value, Error> {
        self.lifecycle_with_preflight(event, context, cancel, update, select_session, None)
    }

    pub(crate) fn lifecycle_with_preflight(
        &self,
        event: Value,
        context: Value,
        cancel: &Cancellation,
        update: impl FnMut(Value) -> Result<(), Error>,
        select_session: &mut HandleSessionAction<'_>,
        preflight: Option<(&crate::rpc::PreflightTurns, PreflightWatch)>,
    ) -> Result<Value, Error> {
        self.lifecycle_with_preflight_sent(
            event,
            context,
            cancel,
            update,
            select_session,
            preflight,
            None,
            None,
        )
    }

    pub(crate) fn lifecycle_with_preflight_sent(
        &self,
        event: Value,
        context: Value,
        cancel: &Cancellation,
        update: impl FnMut(Value) -> Result<(), Error>,
        select_session: &mut HandleSessionAction<'_>,
        preflight: Option<(&crate::rpc::PreflightTurns, PreflightWatch)>,
        sent: Option<mpsc::Sender<()>>,
        ordered_hook: Option<OrderedHookCompletion>,
    ) -> Result<Value, Error> {
        self.host
            .as_ref()
            .ok_or("Missing extension host")?
            .request_with_preflight(
                object! {op:"lifecycle",event:event,context:context},
                cancel,
                update,
                Some(select_session),
                None,
                preflight,
                sent,
                ordered_hook,
            )
    }
    pub fn notify(
        &self,
        event: Value,
        context: Value,
        cancel: &Cancellation,
        update: impl FnMut(Value) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.host
            .as_ref()
            .ok_or("Missing extension host")?
            .request(
                object! {op:"notification",event:event,context:context},
                cancel,
                update,
            )?;
        Ok(())
    }
    pub fn ui_response(&self, reply: &Value) -> Result<(), Error> {
        if let Some(host) = &self.host {
            host.send(&object! {op:"ui_response",reply:reply.clone()})?;
        }
        Ok(())
    }

    pub(crate) fn respond_to_session_action(
        &self,
        id: Value,
        result: Result<Value, Error>,
    ) -> Result<(), Error> {
        self.respond_to_session_action_message(id, result.map_err(|error| error.to_string()))
    }
    pub(crate) fn respond_to_session_action_message(
        &self,
        id: Value,
        result: Result<Value, String>,
    ) -> Result<(), Error> {
        let response = match result {
            Ok(value) => object! {op:"model_operation_result",operationId:id,result:value},
            Err(error) => object! {op:"model_operation_result",operationId:id,error:error},
        };
        self.host
            .as_ref()
            .ok_or("Missing extension host")?
            .send(&response)
    }

    pub(crate) fn dispatch_model_operation(
        &self,
        operation: Value,
        operations: &ModelOperations,
    ) -> Result<(), Error> {
        let host = self.host.as_ref().ok_or("Missing extension host")?;
        let id = operation["id"].clone();
        if let Err(error) = host.model_operation(operation, operations) {
            self.respond_to_session_action(id, Err(error))?;
        }
        Ok(())
    }

    pub(crate) fn rpc_model_changed(&self, model: &Value) -> Result<(), Error> {
        if let Some(host) = &self.host {
            host.tell(&object! {op:"runtime_state",fields:{model:model.clone()}})?;
        }
        Ok(())
    }
}
/// The transcript stays fixed throughout a provider request. Send it once even
/// when the provider produces hundreds of streaming events.
pub struct ProviderObserver<'a> {
    events: &'a HashSet<String>,
    context: Option<Arc<RetainedContext>>,
    #[cfg(test)]
    captured: Option<Arc<Mutex<Vec<Value>>>>,
}
pub(crate) struct RetainedContext {
    host: Arc<Host>,
    context_id: Value,
}
impl<'a> ProviderObserver<'a> {
    #[cfg(test)]
    pub(crate) fn for_capture(
        events: &'a HashSet<String>,
        captured: Arc<Mutex<Vec<Value>>>,
    ) -> Self {
        Self {
            events,
            context: None,
            captured: Some(captured),
        }
    }
    pub fn listens(&self, kind: &str) -> bool {
        self.events.contains(kind)
            || self
                .context
                .as_ref()
                .is_some_and(|context| context.host.late_events.lock().unwrap().contains(kind))
    }
    pub fn dispatch(&self, event: &Value, sink: &crate::events::Events) -> Result<Value, Error> {
        #[cfg(test)]
        if let Some(captured) = &self.captured {
            captured.lock().unwrap().push(event.clone());
            return Ok(event.clone());
        }
        self.context
            .as_ref()
            .ok_or("Missing extension observer context")?
            .dispatch(event, sink)
    }
    pub(crate) fn message_update_context(&self) -> Option<Arc<RetainedContext>> {
        self.listens("message_update")
            .then(|| self.context.clone())
            .flatten()
    }
}
impl RetainedContext {
    pub(crate) fn id(&self) -> Value {
        self.context_id.clone()
    }
    pub(crate) fn publish_assistant_partial(
        &self,
        partial: &Value,
        frames: Vec<Value>,
        chat_sweep_start: Option<usize>,
        replaced_arguments: Vec<usize>,
    ) -> Result<(), Error> {
        let mut request = object! {op:"assistant_partial",contextId:self.context_id.clone(),partial:partial.clone(),frames:frames,chatSweepStart:chat_sweep_start};
        if !replaced_arguments.is_empty() {
            request["replacedArguments"] = replaced_arguments.into();
        }
        self.host.send(&request)
    }
    pub(crate) fn finish_assistant_partial(
        &self,
        message: &mut Value,
        sink: &crate::events::Events,
    ) -> Result<bool, Error> {
        let edits = self.host.request(
            object! {op:"finish_assistant_partial",contextId:self.context_id.clone(),message:message.clone()},
            &sink.cancel,
            |update| sink.emit(update),
        )?;
        let mut changed = false;
        for key in edits["remove"].members().filter_map(Value::as_str) {
            message.remove(key);
            changed = true;
        }
        for (key, value) in edits["set"].entries() {
            message[key] = value.clone();
            changed = true;
        }
        Ok(changed)
    }
    pub(crate) fn dispatch(
        &self,
        event: &Value,
        sink: &crate::events::Events,
    ) -> Result<Value, Error> {
        let pending = sink.has_pending_messages();
        self.host.request(
            object! {op:"lifecycle",contextId:self.context_id.clone(),pending:pending,event:event.clone()},
            &sink.cancel,
            |update| {
                if update["type"] == "message_update" {
                    sink.deliver_update(update)
                } else {
                    sink.emit(update)
                }
            },
        )
    }
}
impl Drop for RetainedContext {
    fn drop(&mut self) {
        let _ = self
            .host
            .send(&object! {op:"release_context",contextId:self.context_id.clone()});
    }
}
#[derive(Clone, Default)]
pub struct Extensions {
    host: Option<Arc<Host>>,
    pub commands: Commands,
    script_functions: Vec<Value>,
    direct_functions: Vec<Value>,
    sequential_tools: HashSet<String>,
    pub prompt: HashMap<String, Value>,
    pub prompt_order: Vec<String>,
    pub registered: HashSet<String>,
    loadout_hooks: HashSet<String>,
    events: HashSet<String>,
}

fn take_sequential_mode(function: &mut Value) -> bool {
    function.remove("executionMode") == "sequential"
}

impl Extensions {
    pub(crate) fn has_host(&self) -> bool {
        self.host.is_some()
    }

    fn exited(&self) -> bool {
        self.host.as_ref().is_some_and(|host| host.exited())
    }

    /// Whether a prompt can go on after the host exited: not when a handler could have
    /// changed it. Otherwise returns what to tell the person, once.
    pub(crate) fn without_host(&self, terminal: bool) -> Result<Option<String>, Error> {
        let Some(host) = self.host.as_ref().filter(|host| host.exited()) else {
            return Ok(None);
        };
        let restart = if terminal { "To start them again, run /reload." } else { "To start them again, restart Typo." };
        if PROMPT_EVENTS.iter().any(|event| self.listens(event)) {
            return Err(format!("{UNSENT} {restart}").into());
        }
        if host.exit_told.swap(true, Ordering::Relaxed) {
            return Ok(None);
        }
        let tools = if self.unchecked_tools().is_some() { " It runs no tools, because an extension checks them." } else { "" };
        Ok(Some(format!("The extensions have stopped, and Typo goes on without them.{tools} {restart}")))
    }

    /// Why no tool may run: the extension that checks calls or their results has stopped.
    pub(crate) fn unchecked_tools(&self) -> Option<&'static str> {
        (self.exited() && (self.listens("tool_call") || self.listens("tool_result")))
            .then_some("Not run: an extension checks tool calls, and the extensions have stopped. The user can start them again with /reload in the terminal; over RPC or ACP, by restarting Typo.")
    }

    fn unknown_builtin_errors(resources: &Resources) -> Vec<String> {
        const BUILTINS: [&str; 4] = [
            "builtin:codemode",
            "builtin:llama.cpp",
            "builtin:mcp",
            "builtin:tool-search",
        ];
        resources
            .extension_sources
            .iter()
            .filter(|source| source.starts_with("builtin:") && !BUILTINS.contains(&source.as_str()))
            .map(|source| {
                format!(
                    "Failed to load extension \"{source}\": Unknown built-in extension: {source}"
                )
            })
            .collect()
    }

    pub(crate) fn initialize<'a>(
        resources: &Resources,
        args: &Args,
        resource_commands: impl Iterator<Item = &'a Value>,
        scope: &[crate::model_scope::ScopedModel],
    ) -> Result<(Option<Arc<Host>>, Value), Error> {
        let mut source_errors = Self::unknown_builtin_errors(resources);
        let paths = discover_reporting(resources, args, &mut source_errors);
        if !resources.reloading {
            source_errors.extend(missing_extension_paths(resources).iter().map(|path| {
                let path = path.display();
                format!(
                    "Failed to load extension \"{path}\": Extension path does not exist: {path}"
                )
            }));
        }
        if paths.is_empty() {
            let mut all = Value::new_object();
            if !source_errors.is_empty() {
                all["errors"] = source_errors.into_iter().map(Value::from).collect::<Vec<_>>().into();
            }
            return Ok((None, all));
        }
        let host = match &resources.bootstrap_host {
            Some(host) => Arc::clone(host),
            None => Arc::new(Host::new(&resources.cwd)?),
        };
        let mut operation_registry = host.providers.clone();
        operation_registry.host = Arc::downgrade(&host);
        operation_registry.runtime_key = resources.runtime_key.clone();
        operation_registry.llama = resources.providers().llama;
        *host.operation_registry.lock().unwrap() = Some(operation_registry);
        host.sync_registry_snapshot(true, None, None)?;
        let scoped_models = scope
            .iter()
            .map(|entry| {
                let mut scoped = object! {model:entry.model.clone()};
                if let Some(level) = entry.level {
                    scoped["thinkingLevel"] = level.into();
                }
                scoped
            })
            .collect::<Vec<_>>();
        let commands = resources
            .providers()
            .llama
            .then(crate::llama::command)
            .into_iter()
            .chain(
                resources
                    .builtin_extension_enabled("builtin:mcp")
                    .then(crate::mcp::command_metadata),
            )
            .chain(resource_commands.cloned())
            .collect::<Vec<_>>();
        let mut request = object! {
            op:"initialize",scopedModels:scoped_models,paths:paths,resourceCommands:commands,
            builtinMcp:resources.builtin_extension_enabled("builtin:mcp"),
            namespaceBuiltinLlama:args.mode.as_deref() == Some("rpc") && resources.providers().llama
        };
        request["componentBindings"] = crate::keybinding_config::load(&resources.agent)
            .ok()
            .unwrap_or(Value::Null);
        let fullscreen = args.mode.is_none()
            && args.tui_mode.as_deref().map_or_else(
                || *resources.setting("tuiMode") != "regular",
                |mode| mode == "fullscreen",
            );
        #[cfg(any(unix, windows))]
        {
            request["kittyProtocolActive"] = crate::keyboard_protocol::is_kitty_protocol_active().into();
        }
        request["terminalCapabilities"] = crate::terminal_image::capabilities_json(
            crate::terminal_image::effective_capabilities(fullscreen),
        );
        request["themes"] = crate::export::extension_themes(resources, args);
        request["themeSetting"] = resources.initial_theme(args).into();
        request["themeAssetsDir"] = resources
            .agent
            .join("cache/themes/v1.0.0")
            .to_string_lossy()
            .as_ref()
            .into();
        if resources.bootstrap_host.is_none() {
            request["agentDir"] = resources
                .agent
                .to_string_lossy()
                .as_ref()
                .into();
            request["physicalModelIds"] =
                crate::catalog::physical_model_ids(&resources.providers())?;
            use base64::{Engine, engine::general_purpose::STANDARD};
            request["modules"] = STANDARD
                .encode(include_bytes!(concat!(
                    env!("OUT_DIR"),
                    "/extension-modules.deflate"
                )))
                .into();
        }
        let mut all = host.request(request, &Cancellation::default(), |_| Ok(()))?;
        all["warnings"] = crate::package_resources::extension_warnings(resources).into();
        if !source_errors.is_empty() {
            if !all["errors"].is_array() {
                all["errors"] = Value::new_array();
            }
            for error in source_errors {
                all["errors"].push(error).ok();
            }
        }
        // Factory registrations are queued until the runtime is bound, as in
        // Pi's ExtensionRunner.bindCore(). Invalid providers become extension
        // errors at this point instead of failing discovery/loading.
        host.request(
            object! {op:"bind_core"},
            &Cancellation::default(),
            |_| Ok(()),
        )?;
        Ok((Some(host), all))
    }

    pub fn prepare_providers(resources: &mut Resources, args: &Args) -> Result<(), Error> {
        let (host, _) = Self::initialize(resources, args, std::iter::empty(), &[])?;
        resources.bootstrap_host = host;
        Ok(())
    }
    pub fn project_trust(
        resources: &mut Resources,
        args: &Args,
        interactive: bool,
    ) -> Result<Option<bool>, Error> {
        let (host, all) = Self::initialize(resources, args, std::iter::empty(), &[])?;
        resources.bootstrap_host = host;
        if !all["events"]
            .members()
            .any(|event| event == "project_trust")
        {
            return Ok(None);
        }
        let mode = match args.mode.as_deref() {
            _ if args.help || args.list_models.is_some() => "print",
            Some("rpc") => "rpc",
            Some("json") => "json",
            _ if interactive => "tui",
            _ => "print",
        };
        let decision = resources
            .bootstrap_host
            .as_ref()
            .ok_or("Missing extension host")?
            .request(
                object! {op:"project_trust",mode:mode,hasUI:interactive},
                &Cancellation::default(),
                |_| Ok(()),
            )?;
        // Pi falls through when the hook returned no decision. A returned
        // decision grants trust only for the literal "yes".
        let trusted = oauth::js_truthy(&decision).then(|| decision["trusted"] == "yes");
        if let Some(value) = trusted
            && decision["remember"] == true
        {
            crate::resources::update_json(&resources.agent, "trust.json", |store| {
                crate::resources::saved_trust(store, &resources.cwd)?;
                store[resources.cwd.to_string_lossy().as_ref()] = value.into();
                Ok(())
            })?;
        }
        Ok(trusted)
    }

    /// What a session here would load, for `typo extension`: the host's report of each
    /// file's registrations and errors, and every load error.
    pub(crate) fn inspect(resources: &Resources, args: &Args) -> Result<(Value, Vec<String>), Error> {
        let (host, all) = Self::initialize(resources, args, std::iter::empty(), &[])?;
        let report = match host {
            Some(host) => host.request(
                object! {op:"report_extensions", registrations:true},
                &Cancellation::default(),
                |_| Ok(()),
            )?,
            None => object! {extensions:[],errors:[]},
        };
        let errors = all["errors"].members().filter_map(Value::as_str).map(str::to_owned).collect();
        Ok((report, errors))
    }

    pub fn help(resources: &Resources, args: &Args) -> Result<String, Error> {
        use std::fmt::Write;
        let (_, all) = Self::initialize(resources, args, std::iter::empty(), &[])?;
        let mut text = String::new();
        for flag in all["flags"].members() {
            if text.is_empty() {
                text.push_str("\nExtension CLI Flags:\n");
            }
            let value = if flag["type"] == "string" {
                " <value>"
            } else {
                ""
            };
            let label = format!("  --{}{value}", flag["name"]);
            let fallback = format!("Registered by {}", flag["extensionPath"]);
            writeln!(
                text,
                "{label:30}{}",
                flag["description"].as_str().unwrap_or(&fallback)
            )?;
        }
        Ok(text)
    }
    pub fn load(
        resources: &Resources,
        args: &Args,
        selected: &[String],
        defs: &mut Value,
        initialization: (Option<Arc<Host>>, Value),
    ) -> Result<Self, Error> {
        let (host, all) = initialization;
        let mut errors: Vec<_> = all["errors"]
            .members()
            .filter_map(Value::as_str)
            .map(|error| format!("Error: {error}"))
            .collect();
        let load_failed = !errors.is_empty();
        let types: HashMap<_, _> = all["flags"]
            .members()
            .filter_map(|f| Some((f["name"].as_str()?, f["type"].as_str()?)))
            .collect();
        let mut values = Vec::new();
        let mut unknown = Vec::new();
        for name in &args.flag_order {
            let value = match types.get(name.as_str()) {
                None => {
                    // `--model=x` reads as an extension's flag, as in Pi.
                    let flag = format!("--{name}");
                    if crate::takes_a_value(&flag)
                        && args.raw_args.iter().any(|a| a.starts_with(&format!("{flag}=")))
                    {
                        errors.push(format!("Error: write {flag} followed by a space and the value, not {flag}=value"));
                    } else {
                        unknown.push(flag);
                    }
                    continue;
                }
                Some(&"boolean") => true.into(),
                Some(_) => match args.unknown_flags.get(name).and_then(Option::as_deref) {
                    Some(value) => Value::from(value),
                    None => {
                        errors.push(format!("Extension flag \"--{name}\" requires a value"));
                        continue;
                    }
                },
            };
            values.push(json::array![name.as_str(), value]);
        }
        if !unknown.is_empty() {
            let noun = if unknown.len() == 1 {
                "option"
            } else {
                "options"
            };
            errors.push(format!("Error: Unknown {noun}: {}", unknown.join(", ")));
        }
        if load_failed {
            errors.push("Hint: Start without extensions using \"typo -ne\".".into());
        }
        if !errors.is_empty() {
            return Err(errors.join("\n").into());
        }
        let settings = Some(Arc::new(Mutex::new(ExtensionSettings {
            global: resources.user_settings.clone(),
            project: resources.project_settings.clone(),
        })));
        let Some(host) = host else {
            return Ok(Self {
                commands: Commands {
                    settings,
                    ..Commands::default()
                },
                ..Self::default()
            });
        };
        if !values.is_empty() {
            host.request(
                object! {op:"set_flags",values:values},
                &Cancellation::default(),
                |_| Ok(()),
            )?;
        }
        let builtins = if args.no_builtin_tools {
            Value::new_array()
        } else {
            crate::tools::definitions(&crate::tools::NAMES)
                .members()
                .map(|d| {
                    Self::builtin_info(
                        &d["function"],
                        d["function"]["name"].as_str().unwrap(),
                        "direct",
                    )
                })
                .collect::<Vec<_>>()
                .into()
        };
        let allowed = (args.tool_allowlist || args.no_tools).then_some(selected);
        host.send(&object!{op:"runtime_catalog",builtins:builtins,allowed:allowed.map(<[String]>::to_vec),excluded:args.exclude_tools.clone()})?;
        let mut direct_functions = Vec::new();
        let mut prompt = HashMap::new();
        let mut prompt_order = Vec::new();
        let mut registered = HashSet::new();
        let mut loadout_hooks = HashSet::new();
        let mut script_functions = Vec::new();
        let mut sequential_tools = HashSet::new();
        let scripts_only = resources.setting("codemode")["mode"] == "only"
            && defs.members().any(|f| f["function"]["name"] == "codemode");
        for function in all["functions"].members() {
            let Some(name) = function["name"].as_str() else {
                continue;
            };
            registered.insert(name.to_owned());
            let previous = defs.members().position(|d| d["function"]["name"] == name);
            if args.exclude_tools.iter().any(|s| s == name)
                || ((args.tool_allowlist || args.no_tools) && !selected.iter().any(|s| s == name))
            {
                continue;
            }
            let exposure = function["exposure"].as_str().unwrap_or("direct");
            let active = selected.iter().any(|s| s == name) || function["defaultActive"] != false;
            let mut function = function.clone();
            if take_sequential_mode(&mut function) {
                sequential_tools.insert(name.to_owned());
            }
            let output_schema = function.remove("outputSchema");
            let has_loadout_hook = function.remove("hasLoadoutHook") == true;
            function.remove("exposure");
            function.remove("defaultActive");
            let snippet = function.remove("promptSnippet");
            let guidelines = function.remove("promptGuidelines");
            let can_declare = exposure == "model-only" || exposure == "direct" && !scripts_only;
            if can_declare {
                if has_loadout_hook {
                    loadout_hooks.insert(name.to_owned());
                }
                prompt_order.push(name.to_owned());
                prompt.insert(
                    name.to_owned(),
                    object! {snippet:snippet,guidelines:guidelines},
                );
                direct_functions.push(function.clone());
            }
            if active && can_declare {
                let definition = crate::provider::tool_declaration(&function);
                if let Some(i) = previous {
                    defs[i] = definition;
                } else {
                    defs.push(definition)?;
                }
            } else if let Some(i) = previous {
                defs.array_remove(i);
            }
            if matches!(exposure, "codemode" | "deferred") || exposure == "direct" && active {
                if !output_schema.is_null() {
                    function["outputSchema"] = output_schema;
                }
                function["jsName"] = crate::codemode::identifier(name).into();
                script_functions.push(function);
            }
        }
        Ok(Self {
            commands: Commands {
                settings,
                host: Some(host.clone()),
                warnings: all["warnings"].members().cloned().collect(),
                llama_command: all["llamaCommand"].as_str().map(str::to_owned),
                transforms_markdown: all["transformsMarkdown"] == true,
                message_renderers: all["messageRenderers"]
                    .members()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect(),
                entry_renderers: all["entryRenderers"]
                    .members()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect(),
                renderers: all["renderers"]
                    .members()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect(),
                intercepts_input: all["events"].members().any(|name| name == "input"),
                #[cfg(any(unix, windows))]
                shortcuts: all["shortcuts"].members().cloned().collect(),
                entries: all["commands"].members().cloned().collect(),
            },
            host: Some(host),
            script_functions,
            direct_functions,
            sequential_tools,
            prompt,
            prompt_order,
            registered,
            loadout_hooks,
            events: all["events"]
                .members()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
        })
    }
    pub(crate) fn builtin_info(function: &Value, source: &str, exposure: &str) -> Value {
        let mut info = function.clone();
        info["exposure"] = exposure.into();
        info["sourceInfo"] = object! {path:format!("builtin:{source}"),source:"builtin",scope:"temporary",origin:"top-level"};
        if let Some((_, guidelines)) =
            crate::system_prompt::builtin_prompt(function["name"].as_str().unwrap_or(""))
            && !guidelines.is_empty()
        {
            info["promptGuidelines"] = guidelines.to_vec().into();
        }
        info
    }
    pub fn take_mcp_servers(&self) -> Option<Value> {
        self.host.as_ref()?.mcp_servers.lock().unwrap().take()
    }
    pub(crate) fn take_active_tools(&self) -> Option<Value> {
        self.host.as_ref()?.active_tools.lock().unwrap().take()
    }
    fn patch_runtime(&self, fields: impl FnOnce() -> Value) -> Result<(), Error> {
        if let Some(host) = &self.host {
            host.tell(&object! {op:"runtime_state",fields:fields()})?;
        }
        Ok(())
    }

    fn active_tool_names(definitions: &Value) -> Vec<&str> {
        definitions
            .members()
            .filter_map(|entry| entry["function"]["name"].as_str())
            .collect()
    }

    pub fn bind_runtime(
        &self,
        definitions: &Value,
        level: &str,
        session: Option<&crate::session::Session>,
        settings: &Value,
    ) -> Result<(), Error> {
        self.patch_runtime(|| object! {settings:settings.clone(),activeTools:Self::active_tool_names(definitions),thinkingLevel:level,sessionName:session.and_then(crate::session::Session::name)})
    }

    pub fn update_session_name(&self, session: &crate::session::Session) -> Result<(), Error> {
        self.patch_runtime(|| object! {sessionName:session.name()})
    }

    pub fn update_thinking(&self, level: &str) -> Result<(), Error> {
        self.patch_runtime(|| object! {thinkingLevel:level})
    }

    pub fn update_mcp_catalog(&self, mcp: &crate::mcp::Registry) -> Result<(), Error> {
        self.patch_runtime(|| {
            object! {mcpToolInfo:mcp.tool_info(),mcpGeneration:mcp.catalog_generations()}
        })
    }

    /// A publisher for servers that finish connecting while the agent is
    /// blocked in an extension hook. The full catalog is sent first, so these
    /// patches only add entries that the host has not seen yet.
    pub(crate) fn mcp_catalog_publisher(&self) -> Option<crate::mcp::CatalogPublisher> {
        let host = std::sync::Arc::clone(self.host.as_ref()?);
        Some(std::sync::Arc::new(move |server, generation, info| {
            let _ = host.send(&object! {
                op:"mcp_catalog_patch",server:server,generation:generation,mcpToolInfo:info
            });
        }))
    }

    pub fn update_tools(&self, definitions: &Value) -> Result<(), Error> {
        self.patch_runtime(|| object! {activeTools:Self::active_tool_names(definitions)})
    }

    pub(crate) fn has_loadout_hooks(&self) -> bool {
        !self.loadout_hooks.is_empty()
    }

    pub(crate) fn prepare_loadout(
        &self,
        definitions: &Value,
        sink: &Events,
    ) -> Result<Value, Error> {
        if !Self::active_tool_names(definitions)
            .iter()
            .any(|name| self.loadout_hooks.contains(*name))
        {
            return Ok(Value::Null);
        }
        let declared: Vec<_> = definitions
            .members()
            .map(crate::provider::transcript_tool)
            .collect();
        self.host.as_ref().ok_or("Missing extension host")?.request(
            object! {op:"prepare_loadout",declared:declared,context:{mode:sink.mode()}},
            &sink.cancel,
            |event| sink.emit(event),
        )
    }

    pub fn listens(&self, event: &str) -> bool {
        if MISSABLE_EVENTS.contains(&event) && self.exited() {
            return false;
        }
        self.events.contains(event)
            || self
                .host
                .as_ref()
                .is_some_and(|host| host.late_events.lock().unwrap().contains(event))
            // The host writes `appendEntry` calls made after a handler returned that are
            // still waiting while it handles `session_shutdown`, so it always gets one.
            || (event == "session_shutdown" && self.host.is_some())
    }
    pub fn emit(
        &self,
        event: Value,
        context: Value,
        cancel: &Cancellation,
        update: impl FnMut(Value) -> Result<(), Error>,
        select_session: &mut HandleSessionAction<'_>,
    ) -> Result<Value, Error> {
        self.host
            .as_ref()
            .ok_or("Missing extension host")?
            .request_with_session_actions(
                object! {op:"event",event:event,context:context},
                cancel,
                update,
                Some(select_session),
                None,
            )
    }
    pub(crate) fn emit_parallel(
        &self,
        event: Value,
        context: Value,
        cancel: &Cancellation,
        update: impl FnMut(Value) -> Result<(), Error>,
        select_session: &mut HandleSessionAction<'_>,
        sent: mpsc::Sender<()>,
    ) -> Result<Value, Error> {
        self.host
            .as_ref()
            .ok_or("Missing extension host")?
            .request_with_preflight(
                object! {op:"event",event:event,context:context},
                cancel,
                update,
                Some(select_session),
                None,
                None,
                Some(sent),
                None,
            )
    }
    pub(crate) fn route_virtual_model(
        &self,
        request: Value,
        context: Value,
        cancel: &Cancellation,
        update: impl FnMut(Value) -> Result<(), Error>,
    ) -> Result<Value, Error> {
        self.host.as_ref().ok_or("Missing extension host")?.request(
            object! {op:"virtual_route",routeRequest:request,context:context},
            cancel,
            update,
        )
    }

    pub fn observe_provider(
        &self,
        context: impl FnOnce() -> Result<Value, Error>,
        cancel: &Cancellation,
        observe_message_updates: bool,
    ) -> Result<Option<ProviderObserver<'_>>, Error> {
        if ![
            "context",
            "context_with_system",
            "before_provider_request",
            "before_provider_headers",
            "after_provider_response",
            "provider_stream_event",
        ]
        .iter()
        .any(|kind| self.listens(kind))
            && !(observe_message_updates && self.listens("message_update"))
        {
            return Ok(None);
        }
        let host = self.host.as_ref().ok_or("Missing extension host")?;
        let mut context = context()?;
        context["busy"] = true.into();
        let context_id = host.request(
            object! {op:"retain_context",context:context},
            cancel,
            |_| Ok(()),
        )?;
        Ok(Some(ProviderObserver {
            events: &self.events,
            context: Some(Arc::new(RetainedContext {
                host: host.clone(),
                context_id,
            })),
            #[cfg(test)]
            captured: None,
        }))
    }
    pub fn lifecycle(
        &self,
        event: &Value,
        context: Value,
        cancel: &Cancellation,
        update: impl FnMut(Value) -> Result<(), Error>,
    ) -> Result<Value, Error> {
        self.commands.lifecycle(event, context, cancel, update)
    }
    pub(crate) fn update_resource_commands(&self, commands: &[Value]) -> Result<(), Error> {
        if let Some(host) = &self.host {
            host.tell(&object! {op:"resource_commands",commands:commands})?;
        }
        Ok(())
    }

    pub(crate) fn add_themes(&self, themes: &Value) -> Result<(), Error> {
        if let Some(host) = &self.host {
            host.tell(&object! {op:"add_themes",themes:themes.clone()})?;
        }
        Ok(())
    }

    pub fn script_functions(&self) -> &[Value] {
        &self.script_functions
    }
    #[allow(dead_code)] // Used by the parallel tool scheduler when it is introduced.
    pub(crate) fn requires_sequential_tool_execution(&self, name: &str) -> bool {
        self.sequential_tools.contains(name)
    }
    pub fn model_only(&self, name: &str) -> bool {
        self.contains(name) && !self.script_functions.iter().any(|f| f["name"] == name)
    }
    pub fn contains(&self, name: &str) -> bool {
        self.direct_functions.iter().any(|f| f["name"] == name)
    }
    pub(crate) fn direct_definition(&self, name: &str) -> Option<Value> {
        self.direct_functions
            .iter()
            .find(|f| f["name"] == name)
            .map(crate::provider::tool_declaration)
    }
    pub(crate) fn direct_names(&self) -> impl Iterator<Item = &str> {
        self.direct_functions
            .iter()
            .filter_map(|f| f["name"].as_str())
    }
    pub fn validate_tool(
        &self,
        name: &str,
        args: Value,
        cancel: &Cancellation,
    ) -> Result<Value, Error> {
        self.host.as_ref().ok_or("Missing extension host")?.request(
            object! {op:"validate_tool",name:name,args:args},
            cancel,
            |_| Ok(()),
        )
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn call_with_validation(
        &self,
        name: &str,
        id: &Value,
        args: Value,
        context: Value,
        cancel: &Cancellation,
        update: impl FnMut(Value) -> Result<(), Error>,
        entered: &mut dyn FnMut(),
        select_session: &mut HandleSessionAction<'_>,
        validated: bool,
        callable_tools: &[Value],
    ) -> Result<Value, Error> {
        self.host.as_ref().ok_or("Missing extension host")?.request_with_session_actions(
            object! {op:"call",name:name,id:id.clone(),args:args,context:context,validated:validated,
            callableTools:callable_tools},
            cancel,
            update,
            Some(select_session),
            Some(entered),
        )
    }
    /// Resolve a `ctx.executeTool()` call the agent ran for this extension request.
    pub(crate) fn nested_tool_result(
        &self,
        request_id: u64,
        call_id: &str,
        outcome: Value,
    ) -> Result<(), Error> {
        self.host.as_ref().ok_or("Missing extension host")?.send(
            &object! {op:"nested_tool_result",requestId:request_id,callId:call_id,outcome:outcome},
        )
    }
    /// Deliver the partial result of a nested call to the extension that awaits it.
    pub(crate) fn nested_tool_update(
        &self,
        request_id: u64,
        call_id: &str,
        partial: Value,
    ) -> Result<(), Error> {
        self.host.as_ref().ok_or("Missing extension host")?.send(
            &object! {op:"nested_tool_update",requestId:request_id,callId:call_id,partialResult:partial},
        )
    }
}

#[cfg(test)]
mod execution_mode_tests {
    use super::*;

    #[test]
    fn execution_mode_is_recorded_without_leaking_into_provider_definitions() {
        for (mode, sequential) in [("sequential", true), ("parallel", false), ("other", false)] {
            let mut function = object! {name:"probe",executionMode:mode};
            assert_eq!(take_sequential_mode(&mut function), sequential);
            assert!(!function.has_key("executionMode"));
        }
        let mut function = object! {name:"probe"};
        assert!(!take_sequential_mode(&mut function));
    }
}

#[cfg(test)]
mod host_exit_tests {
    use super::*;

    const EXTENSION: &str = r#"export default pi => {
        pi.on("turn_start", () => { setTimeout(() => { throw new Error("late failure"); }, 1); });
        pi.on("tool_result", () => { throw new Error("no redaction"); });
    };"#;

    fn wait(what: &str, done: impl Fn() -> bool) {
        let started = Instant::now();
        while !done() {
            assert!(started.elapsed() < Duration::from_secs(20), "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn an_exited_host_leaves_typo_usable_and_nothing_unchecked() {
        let dir = std::env::temp_dir().join(format!("typo-host-exit-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("ext.mjs"), EXTENSION).unwrap();
        let args = typo::Args {
            extension: vec![dir.join("ext.mjs").to_str().unwrap().to_owned()],
            no_extensions: true,
            project_trust_override: Some(true),
            ..Default::default()
        };
        let resources = Resources::for_session(&dir, &args).unwrap();
        let host = Extensions::initialize(&resources, &args, std::iter::empty(), &[]).unwrap().0.unwrap();
        let cancel = Cancellation::default();
        let context = || object! {mode:"tui",entries:[]};

        // A handler that throws is shown in the terminal, not only on standard error.
        let mut shown = String::new();
        host.request(
            object! {op:"event",event:{"type":"tool_result",toolName:"bash",toolCallId:"1",input:{},content:[]},context:context()},
            &cancel,
            |event| {
                shown.push_str(event["message"].as_str().unwrap_or_default());
                Ok(())
            },
        )
        .unwrap();
        assert!(shown.starts_with("Error:") && shown.contains("no redaction"), "{shown}");
        host.request(object! {op:"lifecycle",event:{"type":"turn_start"},context:context()}, &cancel, |_| Ok(())).unwrap();
        wait("the late error is kept for /extensions", || {
            let report = host.request(object! {op:"report_extensions"}, &cancel, |_| Ok(())).unwrap();
            report["errors"].dump().contains("late failure")
        });

        let mut extensions = Extensions { host: Some(host.clone()), ..Default::default() };
        extensions.events.extend(["turn_start", "session_shutdown", "tool_call"].map(str::to_owned));
        assert!(extensions.listens("turn_start") && extensions.unchecked_tools().is_none());
        host.child.lock().unwrap().kill().unwrap();
        wait("the exit is noticed", || host.exited());
        assert!(!extensions.listens("turn_start") && !extensions.listens("session_shutdown"));
        extensions.update_thinking("off").unwrap();
        assert!(extensions.unchecked_tools().is_some());
        assert!(extensions.without_host(true).unwrap().unwrap().contains("/reload"));
        assert_eq!(extensions.without_host(true).unwrap(), None);
        extensions.events.insert("context".to_owned());
        assert!(host_gone(&extensions.without_host(true).unwrap_err().to_string()));
        fs::remove_dir_all(dir).unwrap();
    }
}

/// Test-only bridge for the pinned `extensions-discovery.test.ts` suite. The
/// upstream assertions run unchanged in Vitest against this single batch
/// process; it exercises the same `discover` and host initialization path as
/// the CLI without exposing a production command.
#[cfg(test)]
mod upstream_suite_adapter {
    use super::*;
    use std::path::Path;

    fn strings(value: &Value) -> Vec<String> {
        value
            .members()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect()
    }

    fn run_request(request: &Value) -> Result<Value, Error> {
        let cwd = request["cwd"].as_str().ok_or("Missing cwd")?;
        let load_only = request["mode"].as_str() == Some("load");
        let args = typo::Args {
            extension: strings(&request["configured"]),
            no_extensions: load_only,
            project_trust_override: Some(true),
            ..Default::default()
        };
        let resources = crate::resources::Resources::for_session(Path::new(cwd), &args)?;
        let (host, _) = Extensions::initialize(&resources, &args, std::iter::empty(), &[])?;
        match host {
            Some(host) => host.request(
                object! {op:"report_extensions", registrations:true},
                &Cancellation::default(),
                |_| Ok(()),
            ),
            None => Ok(object! {extensions:[],errors:[]}),
        }
    }

    #[test]
    #[ignore = "invoked with fixture input by extensions-discovery-suite.py"]
    fn run() {
        let request_path = std::env::var("PI_EXTENSIONS_DISCOVERY_REQUEST").unwrap();
        let request = json::parse(&fs::read_to_string(&request_path).unwrap()).unwrap();
        let output = request["output"].as_str().unwrap();
        let result = run_request(&request).unwrap();
        fs::write(output, result.dump()).unwrap();
    }
}
