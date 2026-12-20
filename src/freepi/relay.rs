//! Opt-in FreePi Hive and Remote relay transport.
//!
//! This module deliberately exposes typed, bounded events instead of a generic
//! JSON interface. Callers must separately enforce project and tool policy.
use json::{JsonValue as Value, object};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned, pki_types::ServerName};
use std::{
    net::{TcpStream, ToSocketAddrs},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tungstenite::{Message, WebSocket, client::IntoClientRequest, protocol::WebSocketConfig};

const MAX_FRAME: usize = 64 * 1024;
const MAX_PROMPT: usize = 8192;
const MAX_CHAT: usize = 2048;
const MAX_ASSISTANT: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelayMode {
    Hive,
    Remote,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelayEvent {
    Ready {
        linked: bool,
        link_url: Option<String>,
    },
    Room {
        id: String,
        url: String,
    },
    HiveState {
        driver: String,
        revision: i64,
        settled: bool,
    },
    Members {
        providers: Vec<(String, String)>,
    },
    Chat {
        handle: String,
        text: String,
    },
    Prompt {
        id: String,
        handle: String,
        provider_id: Option<String>,
        revision: Option<i64>,
        text: String,
    },
    ControlRequested {
        id: String,
        handle: String,
        provider_id: String,
        revision: i64,
    },
    DriverChanged {
        driver: String,
        revision: i64,
    },
    ApprovalAnswer {
        id: String,
        choice: String,
    },
    Stop,
    Disconnected,
    Closed {
        reason: String,
    },
    ServerError {
        code: String,
    },
    Error,
}

enum Command {
    Send(Value),
    Close,
}

/// One explicit, authenticated relay connection. Credentials never enter argv,
/// logs, or events. `connect` rejects plain HTTP and non same-origin paths.
pub struct RelayClient {
    tx: mpsc::SyncSender<Command>,
    rx: mpsc::Receiver<RelayEvent>,
    worker: Option<JoinHandle<()>>,
    ready: Arc<AtomicBool>,
    mode: RelayMode,
    finished: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
    settled: Arc<AtomicBool>,
}

impl RelayClient {
    pub fn connect(
        mode: RelayMode,
        origin: &str,
        token: &str,
        session_id: &str,
        title: &str,
    ) -> Result<Self, String> {
        if token.is_empty() || token.len() > 4096 || session_id.is_empty() || session_id.len() > 64
        {
            return Err("invalid relay credentials or session".into());
        }
        let origin = url::Url::parse(origin).map_err(|_| "invalid relay origin")?;
        if origin.scheme() != "https"
            || origin.host_str().is_none()
            || !origin.username().is_empty()
            || origin.password().is_some()
            || origin.query().is_some()
            || origin.fragment().is_some()
        {
            return Err("relay requires a clean HTTPS origin".into());
        }
        let credential_origin = origin.to_string();
        let path = match mode {
            RelayMode::Hive => "/hive/ws",
            RelayMode::Remote => "/remote/ws",
        };
        let mut url = origin;
        url.set_path(path);
        let url = url.to_string().replacen("https://", "wss://", 1);
        let token = token.to_owned();
        let session = session_id.to_owned();
        let title = title.chars().take(80).collect::<String>();
        let (tx, cmd_rx) = mpsc::sync_channel(64);
        let (evt_tx, rx) = mpsc::sync_channel(64);
        let ready = Arc::new(AtomicBool::new(false));
        let finished = Arc::new(AtomicBool::new(false));
        let worker_finished = Arc::clone(&finished);
        let generation = Arc::new(AtomicU64::new(0));
        let worker_generation = Arc::clone(&generation);
        let settled = Arc::new(AtomicBool::new(true));
        let worker_settled = Arc::clone(&settled);
        let worker_ready = Arc::clone(&ready);
        let worker = thread::Builder::new()
            .name("freepi-relay".into())
            .spawn(move || {
                relay_worker(
                    mode,
                    &url,
                    &credential_origin,
                    &token,
                    &session,
                    &title,
                    cmd_rx,
                    evt_tx,
                    worker_ready,
                    worker_finished,
                    worker_generation,
                    worker_settled,
                    0,
                )
            })
            .map_err(|_| "could not start relay worker")?;
        Ok(Self {
            tx,
            rx,
            worker: Some(worker),
            ready,
            mode,
            finished,
            generation,
            settled,
        })
    }
    pub fn ready(&self) -> bool {
        self.ready.load(Ordering::Acquire)
    }
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }
    pub fn finished(&self) -> bool {
        self.finished.load(Ordering::Acquire)
    }
    pub fn drain(&self) -> Vec<RelayEvent> {
        let mut out = Vec::new();
        while let Ok(v) = self.rx.try_recv() {
            out.push(v)
        }
        out
    }
    /// Guest control requires an explicit local host decision.
    pub fn grant_control(&self, request_id: &str, revision: i64, granted: bool) {
        self.send(object!{"type":"control_result", "request_id":request_id, "revision":revision, "granted":granted});
    }
    /// Resolve a guest prompt only after the local idle/consent check.
    pub fn set_busy(&self, settled: bool) {
        self.settled.store(settled, Ordering::Release);
        self.send(object! {"type":"busy", "settled":settled});
    }
    pub fn end_room(&self) {
        self.send(object! {"type":"end"});
    }
    pub fn take_control(&self, revision: i64) {
        self.send(object! {"type":"set_driver", "driver":"host", "revision":revision});
    }
    pub fn kick(&self, provider_id: &str) {
        if provider_id.len() <= 64 {
            self.send(object! {"type":"kick", "provider_id":provider_id});
        }
    }
    pub fn prompt_result(&self, id: &str, revision: i64, accepted: bool, reason: &str) {
        if self.mode == RelayMode::Hive {
            self.send(object!{"type":"prompt_result", "prompt_id":id, "revision":revision, "accepted":accepted, "reason":reason});
        } else {
            self.send(object!{"type":"prompt_result", "prompt_id":id, "accepted":accepted, "reason":reason});
        }
    }
    /// Only safe, already-redacted transcript entries may be mirrored.
    pub fn mirror_prompt(&self, text: &str) {
        if text.chars().count() <= MAX_PROMPT {
            self.entry(object! {"kind":"prompt", "text":text});
        }
    }
    pub fn mirror_assistant(&self, text: &str) {
        let bounded: String = text.chars().take(MAX_ASSISTANT * 16).collect();
        for part in bounded.chars().collect::<Vec<_>>().chunks(MAX_ASSISTANT) {
            let text: String = part.iter().collect();
            self.entry(object! {"kind":"assistant", "text":text});
        }
    }
    pub fn mirror_tool_outcome(&self, name: &str, is_error: bool) {
        if name.len() <= 128 {
            self.entry(object! {"kind":"tool", "name":name, "is_error":is_error});
        }
    }
    pub fn mirror_settled(&self) {
        self.entry(object! {"kind":"settled"});
    }
    pub fn stop(&mut self) {
        let _ = self.tx.try_send(Command::Close);
        reap_bounded(self.worker.take());
    }
    fn entry(&self, entry: Value) {
        self.send(object! {"type":"entry", "entry":entry});
    }
    fn send(&self, v: Value) {
        if self.ready() {
            let _ = self.tx.try_send(Command::Send(v));
        }
    }
}
impl Drop for RelayClient {
    fn drop(&mut self) {
        let _ = self.tx.try_send(Command::Close);
        reap_bounded(self.worker.take());
    }
}
fn reap_bounded(worker: Option<JoinHandle<()>>) {
    let Some(worker) = worker else {
        return;
    };
    let deadline = Instant::now() + Duration::from_millis(500);
    while !worker.is_finished() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    if worker.is_finished() {
        let _ = worker.join();
    }
    // DNS lookup is platform blocking. If it outlives this bound, detach instead
    // of hanging the terminal while waiting for a resolver we cannot cancel.
}

type TlsSocket = WebSocket<StreamOwned<ClientConnection, TcpStream>>;
fn roots() -> Result<Arc<ClientConfig>, String> {
    static CONFIG: OnceLock<Result<Arc<ClientConfig>, String>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let mut roots = RootCertStore::empty();
            let loaded = rustls_native_certs::load_native_certs();
            roots.add_parsable_certificates(loaded.certs);
            if roots.is_empty() {
                return Err("no trusted TLS roots available".into());
            }
            ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .map_err(|e| e.to_string())
                .map(|c| Arc::new(c.with_root_certificates(roots).with_no_client_auth()))
        })
        .clone()
}
fn close_requested(commands: &mpsc::Receiver<Command>) -> bool {
    loop {
        match commands.try_recv() {
            Ok(Command::Close) | Err(mpsc::TryRecvError::Disconnected) => return true,
            Ok(Command::Send(_)) => continue,
            Err(mpsc::TryRecvError::Empty) => return false,
        }
    }
}
fn relay_worker(
    mode: RelayMode,
    url: &str,
    credential_origin: &str,
    token: &str,
    session: &str,
    title: &str,
    commands: mpsc::Receiver<Command>,
    events: mpsc::SyncSender<RelayEvent>,
    ready: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
    settled: Arc<AtomicBool>,
    retry: usize,
) {
    let mut retryable = false;
    if close_requested(&commands) {
        finished.store(true, Ordering::Release);
        return;
    }
    let run = (|| -> Result<(), String> {
        let parsed = url::Url::parse(url).map_err(|_| "invalid websocket url")?;
        let host = parsed.host_str().ok_or("missing host")?.to_owned();
        let port = parsed.port_or_known_default().ok_or("missing port")?;
        let addr = (host.as_str(), port)
            .to_socket_addrs()
            .map_err(|e| {
                retryable = true;
                e.to_string()
            })?
            .next()
            .ok_or_else(|| {
                retryable = true;
                "host has no address".to_owned()
            })?;
        if close_requested(&commands) {
            return Ok(());
        }
        let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(10)).map_err(|e| {
            retryable = true;
            e.to_string()
        })?;
        tcp.set_read_timeout(Some(Duration::from_secs(10)))
            .map_err(|e| e.to_string())?;
        tcp.set_write_timeout(Some(Duration::from_secs(10)))
            .map_err(|e| e.to_string())?;
        if close_requested(&commands) {
            return Ok(());
        }
        let tls = ClientConnection::new(
            roots()?,
            ServerName::try_from(host).map_err(|_| "invalid TLS server name")?,
        )
        .map_err(|e| e.to_string())?;
        let request = url.into_client_request().map_err(|e| e.to_string())?;
        let config = WebSocketConfig::default()
            .max_message_size(Some(MAX_FRAME))
            .max_frame_size(Some(MAX_FRAME))
            .max_write_buffer_size(256 * 1024);
        let mut ws: TlsSocket = tungstenite::client::client_with_config(
            request,
            StreamOwned::new(tls, tcp),
            Some(config),
        )
        .map_err(|e| {
            match &e {
                tungstenite::HandshakeError::Failure(tungstenite::Error::Http(response)) => {
                    retryable = retry_http_status(response.status().as_u16());
                }
                tungstenite::HandshakeError::Failure(tungstenite::Error::Io(_)) => retryable = true,
                _ => {}
            }
            e.to_string()
        })?
        .0;
        if close_requested(&commands) {
            let _ = ws.close(None);
            return Ok(());
        }
        ws.get_mut()
            .sock
            .set_read_timeout(Some(Duration::from_millis(100)))
            .map_err(|e| e.to_string())?;
        ws.send(Message::Text(
            object! {"type":"auth","token":token}.dump().into(),
        ))
        .map_err(|e| {
            retryable = true;
            e.to_string()
        })?;
        if mode == RelayMode::Remote {
            ws.send(Message::Text(
                object! {"type":"hello","session_id":session,"title":title}
                    .dump()
                    .into(),
            ))
            .map_err(|e| {
                retryable = true;
                e.to_string()
            })?;
        }
        let mut last_activity = Instant::now();
        loop {
            match commands.try_recv() {
                Ok(Command::Close) => {
                    let _ = ws.close(None);
                    break;
                }
                Ok(Command::Send(v)) => ws
                    .send(Message::Text(v.dump().into()))
                    .map_err(|e| e.to_string())?,
                Err(mpsc::TryRecvError::Disconnected) => break,
                Err(mpsc::TryRecvError::Empty) => {}
            }
            match ws.read() {
                Ok(Message::Text(t)) => {
                    last_activity = Instant::now();
                    if t.len() > MAX_FRAME {
                        break;
                    }
                    if let Some(e) = parse_event(mode, &t) {
                        match &e {
                            RelayEvent::Ready { .. }
                            | RelayEvent::Room { .. }
                            | RelayEvent::HiveState { .. } => ready.store(true, Ordering::Release),
                            RelayEvent::Closed { .. } | RelayEvent::Error => {
                                ready.store(false, Ordering::Release)
                            }
                            _ => {}
                        }
                        let restart = matches!(&e, RelayEvent::Closed { reason } if mode==RelayMode::Remote && reason=="shutdown");
                        let terminal =
                            matches!(&e, RelayEvent::Closed { .. } | RelayEvent::Error) && !restart;
                        if restart {
                            retryable = true;
                        }
                        if matches!(&e, RelayEvent::Ready { .. } | RelayEvent::Room { .. })
                            && !settled.load(Ordering::Acquire)
                        {
                            let _ = ws.send(Message::Text(
                                object! {"type":"busy","settled":false}.dump().into(),
                            ));
                        }
                        let _ = events.try_send(e);
                        if restart || terminal {
                            break;
                        }
                    }
                }
                Ok(Message::Ping(p)) => {
                    last_activity = Instant::now();
                    let _ = ws.send(Message::Pong(p));
                }
                Ok(Message::Close(frame)) => {
                    retryable = mode == RelayMode::Remote
                        && ready.load(Ordering::Acquire)
                        && frame.as_ref().is_none_or(|f| f.reason != "unauthorized");
                    ready.store(false, Ordering::Release);
                    break;
                }
                Ok(_) => {}
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    if mode == RelayMode::Remote
                        && last_activity.elapsed() > Duration::from_secs(60)
                    {
                        retryable = ready.load(Ordering::Acquire);
                        break;
                    }
                }
                Err(_) => {
                    retryable = mode == RelayMode::Remote && ready.load(Ordering::Acquire);
                    break;
                }
            }
        }
        Ok(())
    })();
    ready.store(false, Ordering::Release);
    const DELAYS: [Duration; 5] = [
        Duration::from_secs(1),
        Duration::from_secs(2),
        Duration::from_secs(5),
        Duration::from_secs(15),
        Duration::from_secs(30),
    ];
    if retryable && mode == RelayMode::Remote && retry < DELAYS.len() {
        generation.fetch_add(1, Ordering::AcqRel);
        let _ = events.try_send(RelayEvent::Disconnected);
        let deadline = std::time::Instant::now() + DELAYS[retry];
        while std::time::Instant::now() < deadline {
            match commands.recv_timeout(
                (deadline - std::time::Instant::now()).min(Duration::from_millis(100)),
            ) {
                Ok(Command::Close) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                    finished.store(true, Ordering::Release);
                    return;
                }
                Ok(Command::Send(_)) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
        loop {
            match commands.try_recv() {
                Ok(Command::Close) | Err(mpsc::TryRecvError::Disconnected) => {
                    finished.store(true, Ordering::Release);
                    return;
                }
                Ok(Command::Send(_)) => continue,
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        // Retry only while the same stored, origin-bound credential remains
        // current. Never reuse a captured JWT after login/logout or refresh.
        if !credential_is_current(credential_origin, token) {
            finished.store(true, Ordering::Release);
            let _ = events.try_send(RelayEvent::Error);
            return;
        }
        return relay_worker(
            mode,
            url,
            credential_origin,
            token,
            session,
            title,
            commands,
            events,
            ready,
            finished,
            generation,
            settled,
            retry + 1,
        );
    }
    finished.store(true, Ordering::Release);
    if run.is_err() || retryable {
        let _ = events.try_send(RelayEvent::Error);
    }
}

fn credential_is_current(origin: &str, initial_token: &str) -> bool {
    let Ok(agent_dir) = crate::resources::agent_dir() else {
        return false;
    };
    let current = crate::freepi::credentials::load_credential(&agent_dir, origin);
    credential_matches(
        initial_token,
        current.as_ref().map(|credential| credential.token.as_str()),
    )
}

fn credential_matches(initial: &str, current: Option<&str>) -> bool {
    current.is_some_and(|token| token == initial)
}

fn retry_http_status(status: u16) -> bool {
    status == 429 || status >= 500
}
fn parse_event(mode: RelayMode, raw: &str) -> Option<RelayEvent> {
    let v = json::parse(raw).ok()?;
    let ty = v["type"].as_str()?;
    match (mode, ty) {
        (RelayMode::Hive, "room") => Some(RelayEvent::Room {
            id: bounded(&v["id"], 64)?,
            url: bounded(&v["url"], 2048)?,
        }),
        (RelayMode::Hive, "state") => Some(RelayEvent::HiveState {
            driver: bounded(&v["driver"], 64)?,
            revision: v["revision"].as_i64()?,
            settled: v["settled"].as_bool()?,
        }),
        (RelayMode::Hive, "members") => {
            let members = &v["members"];
            if !members.is_array() {
                return None;
            }
            let mut providers = Vec::new();
            for m in members.members() {
                providers.push((bounded(&m["provider_id"], 64)?, bounded(&m["handle"], 64)?));
            }
            Some(RelayEvent::Members { providers })
        }
        (RelayMode::Hive, "chat") => {
            let text = v["text"].as_str()?;
            let handle = v["handle"].as_str()?;
            if text.chars().count() > MAX_CHAT {
                return None;
            }
            Some(RelayEvent::Chat {
                handle: handle.into(),
                text: text.into(),
            })
        }
        (RelayMode::Hive, "prompt") => {
            let text = v["text"].as_str()?;
            if text.chars().count() > MAX_PROMPT {
                return None;
            }
            Some(RelayEvent::Prompt {
                id: bounded(&v["prompt_id"], 64)?,
                handle: bounded(&v["handle"], 64)?,
                provider_id: v["provider_id"].as_str().map(str::to_owned),
                revision: v["revision"].as_i64(),
                text: text.into(),
            })
        }
        (RelayMode::Hive, "control_requested") => Some(RelayEvent::ControlRequested {
            id: bounded(&v["request_id"], 64)?,
            handle: bounded(&v["handle"], 64)?,
            provider_id: bounded(&v["provider_id"], 64)?,
            revision: v["revision"].as_i64()?,
        }),
        (RelayMode::Hive, "driver") => Some(RelayEvent::DriverChanged {
            driver: bounded(&v["driver"], 64)?,
            revision: v["revision"].as_i64()?,
        }),
        (RelayMode::Remote, "ready") => Some(RelayEvent::Ready {
            linked: v["linked"].as_bool()?,
            link_url: v["link_url"].as_str().map(str::to_owned),
        }),
        (RelayMode::Remote, "prompt") => {
            let text = v["text"].as_str()?;
            if text.chars().count() > MAX_PROMPT {
                return None;
            }
            Some(RelayEvent::Prompt {
                id: bounded(&v["prompt_id"], 64)?,
                handle: "owner".into(),
                provider_id: None,
                revision: None,
                text: text.into(),
            })
        }
        (RelayMode::Remote, "answer") => Some(RelayEvent::ApprovalAnswer {
            id: bounded(&v["question_id"], 64)?,
            choice: bounded(&v["choice"], 8)?,
        }),
        (RelayMode::Remote, "stop") => Some(RelayEvent::Stop),
        (_, "closed") => Some(RelayEvent::Closed {
            reason: bounded(&v["reason"], 64)?,
        }),
        (_, "error") => Some(RelayEvent::ServerError {
            code: bounded(&v["code"], 64)?,
        }),
        _ => None,
    }
}
fn bounded(v: &Value, max: usize) -> Option<String> {
    let s = v.as_str()?;
    (!s.is_empty() && s.len() <= max).then(|| s.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retries_require_the_original_credential() {
        assert!(credential_matches("original", Some("original")));
        assert!(!credential_matches("original", Some("refreshed")));
        assert!(!credential_matches("original", None));
    }
    #[test]
    fn parsing_separates_chat_and_prompts() {
        assert!(matches!(
            parse_event(
                RelayMode::Hive,
                r#"{"type":"chat","handle":"g","text":"hi"}"#
            ),
            Some(RelayEvent::Chat { .. })
        ));
        assert!(matches!(
            parse_event(
                RelayMode::Hive,
                r#"{"type":"prompt","prompt_id":"p","handle":"g","text":"go"}"#
            ),
            Some(RelayEvent::Prompt { .. })
        ));
        assert!(
            parse_event(
                RelayMode::Remote,
                r#"{"type":"chat","handle":"g","text":"hi"}"#
            )
            .is_none()
        );
    }
    #[test]
    fn malformed_oversized_and_unknown_frames_fail_closed() {
        assert!(parse_event(RelayMode::Hive, "{").is_none());
        assert!(parse_event(RelayMode::Hive, r#"{"type":"what"}"#).is_none());
        let big = "x".repeat(MAX_PROMPT + 1);
        let raw = format!(r#"{{"type":"prompt","prompt_id":"p","handle":"h","text":"{big}"}}"#);
        assert!(parse_event(RelayMode::Hive, &raw).is_none());
    }
    #[test]
    fn hive_state_and_control_frames_preserve_revision_and_identity() {
        assert!(matches!(
            parse_event(
                RelayMode::Hive,
                r#"{"type":"state","driver":"g1","revision":4,"settled":true,"members":[],"transcript":[]}"#
            ),
            Some(RelayEvent::HiveState { revision: 4, .. })
        ));
        assert!(matches!(
            parse_event(
                RelayMode::Hive,
                r#"{"type":"control_requested","request_id":"r","conn_id":"c","provider_id":"p","handle":"g","revision":9}"#
            ),
            Some(RelayEvent::ControlRequested { revision: 9, .. })
        ));
        assert!(
            parse_event(
                RelayMode::Hive,
                r#"{"type":"control_requested","request_id":"r","handle":"g"}"#
            )
            .is_none()
        );
    }
    #[test]
    fn remote_stop_is_a_turn_event_not_a_socket_close() {
        assert_eq!(
            parse_event(RelayMode::Remote, r#"{"type":"stop"}"#),
            Some(RelayEvent::Stop)
        );
        assert!(parse_event(RelayMode::Hive, r#"{"type":"stop"}"#).is_none());
    }
    #[test]
    fn retry_status_excludes_auth_and_missing_remote_endpoints() {
        assert!(!retry_http_status(401));
        assert!(!retry_http_status(403));
        assert!(!retry_http_status(404));
        assert!(retry_http_status(429));
        assert!(retry_http_status(503));
    }
    #[test]
    fn origin_requires_https() {
        assert!(
            RelayClient::connect(RelayMode::Hive, "http://localhost:1", "x", "s", "t").is_err()
        );
    }
}
