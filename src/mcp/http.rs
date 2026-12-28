mod events;
use crate::{
    Error,
    provider::{Cancellation, config_value},
};
use events::Listener;
use json::JsonValue as Value;
use std::{
    collections::BTreeMap,
    io::{self, BufRead, BufReader, Read, Write},
    process::{Child, ChildStdout, Stdio},
    sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TryRecvError, sync_channel},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

const MAX_MESSAGE: usize = 16 * 1024 * 1024;
type Message = io::Result<(Instant, String)>;

#[derive(Debug)]
pub(super) struct HttpError {
    status: Option<u16>,
    message: String,
}
impl HttpError {
    pub fn transient(&self) -> bool {
        matches!(self.status, None | Some(408 | 429 | 500 | 502..=599))
    }
}
impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(status) = self.status {
            write!(f, "MCP HTTP request failed with status {status}")?;
            if self.message.is_empty() {
                return Ok(());
            }
            write!(f, ": ")?;
            if self.message.encode_utf16().count() > 500 {
                let prefix: Vec<_> = self.message.encode_utf16().take(497).collect();
                return write!(f, "{}...", String::from_utf16_lossy(&prefix));
            }
        }
        f.write_str(&self.message)
    }
}
impl std::error::Error for HttpError {}

/// A POST was rejected with 404 while a session was established. The server
/// did not run the request, so callers may retry it once on a fresh session.
#[derive(Debug)]
pub(super) struct SessionExpired;
impl std::fmt::Display for SessionExpired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MCP session expired")
    }
}
impl std::error::Error for SessionExpired {}

pub(super) fn is_session_expired(error: &Error) -> bool {
    error.downcast_ref::<SessionExpired>().is_some() || error.to_string() == "MCP session expired"
}

#[derive(Debug)]
pub(super) struct AuthRequired {
    pub(super) resource: Option<url::Url>,
    pub(super) scope: Option<String>,
    pub(super) step_up: bool,
}
impl std::fmt::Display for AuthRequired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MCP server requires sign-in")
    }
}
impl std::error::Error for AuthRequired {}

fn insufficient_scope(challenge: Option<&String>) -> bool {
    static INSUFFICIENT: std::sync::LazyLock<regex_lite::Regex> = std::sync::LazyLock::new(|| {
        regex_lite::Regex::new(r#"(?i)(?:^|[\s,])error="?insufficient_scope"?"#)
            .expect("valid OAuth challenge pattern")
    });
    challenge.is_some_and(|v| INSUFFICIENT.is_match(v))
}

// Only Bearer and DPoP carry MCP OAuth challenge parameters. Pi treats a
// scope error as a request for a new grant only when its value matches exactly.
fn asks_for_more_scope(header: Option<&String>) -> bool {
    static ERROR_FIELD: std::sync::LazyLock<regex_lite::Regex> = std::sync::LazyLock::new(|| {
        regex_lite::Regex::new(r#"(?i)(?:^|[,\s])error=(?:"([^"]*)"|([^\s,]+))"#)
            .expect("valid OAuth error field pattern")
    });
    challenge_field(header, &ERROR_FIELD) == Some("insufficient_scope")
}

fn resource_hint(header: Option<&String>) -> Option<url::Url> {
    static RESOURCE: std::sync::LazyLock<regex_lite::Regex> = std::sync::LazyLock::new(|| {
        regex_lite::Regex::new(r#"(?i)(?:^|[,\s])resource_metadata=(?:"([^"]*)"|([^\s,]+))"#)
            .unwrap()
    });
    url::Url::parse(challenge_field(header, &RESOURCE)?).ok()
}

fn challenge_field<'a>(header: Option<&'a String>, pattern: &regex_lite::Regex) -> Option<&'a str> {
    let header = header?;
    let scheme = header.split_whitespace().next()?;
    if !scheme.eq_ignore_ascii_case("bearer") && !scheme.eq_ignore_ascii_case("dpop") {
        return None;
    }
    pattern
        .captures(header)
        .and_then(|c| c.get(1).or_else(|| c.get(2)))
        .map(|m| m.as_str())
        .filter(|s| !s.is_empty())
}

/// The curl child is shared so a `Cancellation` can end it while its reader is blocked.
struct Transfer(Arc<Mutex<Child>>);
impl Transfer {
    fn child(&self) -> std::sync::MutexGuard<'_, Child> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}
impl Drop for Transfer {
    fn drop(&mut self) {
        let mut child = self.child();
        let _ = child.kill();
        let _ = child.wait();
    }
}

struct Response {
    body: BufReader<ChildStdout>,
    status: u16,
    headers: BTreeMap<String, String>,
}

#[derive(Clone)]
struct Endpoint {
    url: String,
    headers: BTreeMap<String, String>,
    session: Arc<Mutex<Option<String>>>,
    session_generation: Arc<Mutex<u64>>,
    provider: Option<(String, crate::catalog::ProviderRegistrations)>,
    oauth_settings: Arc<Value>,
    oauth_store: Option<Arc<super::oauth_store::Store>>,
    pub(super) version: Option<String>,
    timeout: Duration,
}

pub(super) struct Http {
    endpoint: Endpoint,
    owns_session: bool,
    uses_auth_provider: bool,
    listener: Option<Listener>,
    active: Option<Reply>,
    notifications: Vec<Listener>,
}

#[derive(Default)]
pub(super) struct BatchReplies {
    posts: BTreeMap<u64, BatchPost>,
    notification: Option<BatchFrame>,
}

struct BatchPost {
    reader: Listener,
    buffered: Option<BatchFrame>,
}

pub(super) struct BatchFrame {
    pub(super) received: Instant,
    pub(super) request: Option<u64>,
    pub(super) message: Result<String, String>,
}

impl BatchFrame {
    fn from_message(request: Option<u64>, message: Message) -> Self {
        let (received, message) = match message {
            Ok((received, line)) => (received, Ok(line)),
            Err(error) => (Instant::now(), Err(error.to_string())),
        };
        Self {
            received,
            request,
            message,
        }
    }
}

enum Reply {
    Json {
        _transfer: Transfer,
        messages: Receiver<Message>,
    },
    Events(Listener),
}
fn safe_value(value: &str) -> bool {
    !value.bytes().any(|b| (b < 32 && b != b'\t') || b == 127)
}
fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

pub(super) fn server_url(value: &str) -> Result<url::Url, &'static str> {
    url::Url::parse(value)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
        .ok_or("url must be an http or https URL")
}

pub(super) fn is_loopback(url: &url::Url) -> bool {
    matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
}
pub(super) fn secure_endpoint(url: &url::Url) -> bool {
    url.scheme() == "https" || is_loopback(url)
}

impl Http {
    pub fn new(
        name: &str,
        cfg: &Value,
        providers: Option<&crate::catalog::ProviderRegistrations>,
    ) -> Result<Self, Error> {
        let url = server_url(cfg["url"].as_str().ok_or("Missing MCP server URL")?)?;
        let provider = cfg["auth"]["provider"].as_str();
        if provider.is_some() && !secure_endpoint(&url) {
            return Err("MCP provider auth requires HTTPS or loopback HTTP".into());
        }
        if cfg.has_key("headers") && !cfg["headers"].is_object() {
            return Err("MCP headers must map names to strings".into());
        }
        let mut headers = BTreeMap::new();
        for (k, v) in cfg["headers"].entries() {
            let value = crate::connection::resolve_value(
                v.as_str().ok_or("Invalid MCP header value")?,
                &Value::Null,
                false,
            )?;
            if !safe_name(k) || !safe_value(&value) {
                return Err("Invalid MCP HTTP header".into());
            }
            headers.insert(k.to_ascii_lowercase(), value);
        }
        let oauth_store = if provider.is_none()
            && !headers.contains_key("authorization")
            && secure_endpoint(&url)
        {
            Some(Arc::new(super::oauth_store::Store::new(name, &url)?))
        } else {
            None
        };
        Ok(Self {
            uses_auth_provider: provider.is_some() || !headers.contains_key("authorization"),
            endpoint: Endpoint {
                url: url.to_string(),
                oauth_store,
                oauth_settings: Arc::new(cfg["oauth"].clone()),
                provider: provider
                    .zip(providers)
                    .map(|(name, registry)| (name.to_owned(), registry.clone())),
                headers,
                session: Default::default(),
                session_generation: Default::default(),
                version: None,
                timeout: Duration::try_from_secs_f64(cfg["timeout"].as_f64().unwrap_or(60.))?,
            },
            listener: None,
            active: None,
            owns_session: true,
            notifications: Vec::new(),
        })
    }

    pub fn set_version(&mut self, version: Option<&str>) {
        self.endpoint.version = version.map(str::to_owned);
    }

    pub(super) fn session_generation(&self) -> u64 {
        *self.endpoint.session_generation.lock().unwrap()
    }

    /// Detach the expired session without a DELETE. In-flight siblings keep
    /// their already-sent requests and recover through the shared generation.
    pub(super) fn begin_session_recovery(&mut self) {
        self.listener.take();
        self.active.take();
        // Previously dispatched requests still belong to the expired session.
        self.endpoint.session = Arc::new(Mutex::new(None));
    }

    pub(super) fn complete_session_recovery(&self) {
        *self.endpoint.session_generation.lock().unwrap() += 1;
    }
}

impl Endpoint {
    fn token(&self) -> Result<Option<String>, Error> {
        if let Some((name, registry)) = &self.provider {
            crate::connection::provider_key(name, registry)
        } else if let Some(store) = &self.oauth_store {
            store.request_token(&self.oauth_settings)
        } else {
            Ok(None)
        }
    }

    fn authorized<T>(
        &self,
        mut send: impl FnMut(Option<&str>) -> Result<(T, Response), Error>,
    ) -> Result<(T, Response), Error> {
        let token = self.token()?;
        let first = send(token.as_deref())?;
        if first.1.needs_authorization()
            && !asks_for_more_scope(first.1.headers.get("www-authenticate"))
            && let Some(store) = &self.oauth_store
            && let Some(current) = store.refresh(
                token.as_deref(),
                &self.oauth_settings,
                resource_hint(first.1.headers.get("www-authenticate")).as_ref(),
            )?
        {
            // Refresh the grant or use credentials another process replaced.
            // Retry the same JSON-RPC operation once with its replacement token.
            drop(first);
            return send(Some(&current));
        }
        Ok(first)
    }

    fn start(
        &self,
        method: &str,
        message: Option<&Value>,
        cursor: Option<&str>,
        token: Option<&str>,
        deadline_managed_by_client: bool,
    ) -> Result<(Transfer, BufReader<ChildStdout>), Error> {
        let mut headers = self.headers.clone();
        if let Some(token) = token {
            if !safe_value(token) {
                return Err("Invalid MCP HTTP bearer token".into());
            }
            headers.insert("authorization".into(), format!("Bearer {token}"));
        }
        if message.is_some() {
            headers.insert(
                "accept".into(),
                "application/json, text/event-stream".into(),
            );
            headers.insert("content-type".into(), "application/json".into());
        }
        if method == "GET" {
            headers.insert("accept".into(), "text/event-stream".into());
            if let Some(id) = cursor.filter(|id| safe_value(id)) {
                headers.insert("last-event-id".into(), id.into());
            }
        }
        if let Some(session) = self.session.lock().unwrap().as_ref() {
            headers.insert("mcp-session-id".into(), session.clone());
        }
        if let Some(version) = &self.version {
            headers.insert("mcp-protocol-version".into(), version.clone());
        }
        let mut config = format!("url = {}\n", config_value(&self.url));
        for (name, value) in headers {
            if name == "last-event-id" && value.is_empty() {
                // curl uses a semicolon to send an explicitly empty header.
                config.push_str("header = \"last-event-id;\"\n");
                continue;
            }
            config.push_str(&format!(
                "header = {}\n",
                config_value(&format!("{name}: {value}"))
            ));
        }
        if let Some(body) = message {
            config.push_str(&format!("data-binary = {}\n", config_value(&body.dump())));
        }
        // A goodbye must not hold up exit when the server has stopped answering.
        let goodbye = method == "DELETE"
            || message.is_some_and(|m| m["method"] == "notifications/cancelled");
        let timeout = if goodbye {
            self.timeout.min(Duration::from_secs(1))
        } else {
            self.timeout
        };
        let child = crate::process_env::command("curl")
            .args([
                "--disable",
                "--silent",
                "--show-error",
                "--globoff",
                "--no-buffer",
                "--include",
                "--suppress-connect-headers",
                "--proto",
                "=http,https",
                "--request",
                method,
                if method == "GET" || deadline_managed_by_client {
                    "--connect-timeout"
                } else {
                    "--max-time"
                },
                &format!("{:.3}", timeout.as_secs_f64().max(0.001)),
                "--config",
                "-",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // curl's own complaint would be drawn over the screen; it is read on failure.
            .stderr(Stdio::piped())
            .spawn()?;
        let transfer = Transfer(Arc::new(Mutex::new(child)));
        let stdin = transfer.child().stdin.take();
        stdin.expect("curl config pipe").write_all(config.as_bytes())?;
        let stdout = transfer.child().stdout.take();
        let body = BufReader::new(stdout.expect("curl response pipe"));
        Ok((transfer, body))
    }

    /// A server that could not be reached at all, in plain words.
    fn unanswered(&self, transfer: &Transfer, error: Error) -> Error {
        let mut said = String::new();
        let stderr = transfer.child().stderr.take();
        if let Some(mut stderr) = stderr {
            let _ = stderr.read_to_string(&mut said);
        }
        // 6: the name has no address; 7: nothing is listening there.
        if !(said.contains("curl: (6)") || said.contains("curl: (7)")) {
            return error;
        }
        let at = url::Url::parse(&self.url).ok().and_then(|url| {
            let host = url.host_str()?.to_owned();
            Some(url.port().map_or(host.clone(), |port| format!("{host}:{port}")))
        });
        HttpError {
            status: None,
            message: format!(
                "Nothing answered at {}. Start the server or fix its address.",
                at.as_deref().unwrap_or("that address")
            ),
        }
        .into()
    }

    fn transfer(
        &self,
        method: &str,
        message: Option<&Value>,
        cancel: Option<&Cancellation>,
    ) -> Result<(Transfer, Response), Error> {
        let send = |token: Option<&str>| {
            let (transfer, body) = self.start(method, message, None, token, false)?;
            let read = {
                let _active = cancel.map(|c| c.track(&transfer.0)).transpose()?;
                Response::read(body)
            };
            match read {
                Ok(response) => Ok((transfer, response)),
                Err(error) => Err(self.unanswered(&transfer, error)),
            }
        };
        if method == "DELETE" {
            return send(self.token()?.as_deref());
        }
        self.authorized(send)
    }

    fn check_post(&self, response: &mut Response, uses_auth_provider: bool) -> Result<(), Error> {
        if uses_auth_provider && response.needs_authorization() {
            let challenge = response.headers.get("www-authenticate");
            static SCOPE: std::sync::LazyLock<regex_lite::Regex> = std::sync::LazyLock::new(|| {
                regex_lite::Regex::new(r#"(?i)(?:^|[,\s])scope=(?:"([^"]*)"|([^\s,]+))"#).unwrap()
            });
            return Err(AuthRequired {
                resource: resource_hint(challenge),
                scope: challenge_field(challenge, &SCOPE).map(str::to_owned),
                step_up: asks_for_more_scope(challenge),
            }
            .into());
        }
        if response.status == 401 {
            // Pi's transport names this failure before any status formatting.
            return Err("MCP server requires authentication".into());
        }
        if response.status == 404 && self.session.lock().unwrap().is_some() {
            return Err(SessionExpired.into());
        }
        if !(200..300).contains(&response.status) {
            let mut buf = Vec::new();
            response.body.by_ref().take(4096).read_to_end(&mut buf)?;
            return Err(HttpError {
                status: Some(response.status),
                message: String::from_utf8_lossy(&buf).trim().into(),
            }
            .into());
        }
        self.capture_session(response)?;
        Ok(())
    }

    fn capture_session(&self, response: &Response) -> Result<(), Error> {
        if let Some(session) = response.headers.get("mcp-session-id") {
            if !safe_value(session) {
                return Err("Invalid MCP session ID header".into());
            }
            if !session.is_empty() {
                *self.session.lock().unwrap() = Some(session.clone());
            }
        }
        Ok(())
    }
}
impl Response {
    fn needs_authorization(&self) -> bool {
        self.status == 401
            || self.status == 403 && insufficient_scope(self.headers.get("www-authenticate"))
    }

    fn read(mut body: BufReader<ChildStdout>) -> Result<Self, Error> {
        loop {
            let mut head = String::new();
            let mut capped = body.by_ref().take(65536);
            if capped.read_line(&mut head)? == 0 {
                return Err(HttpError {
                    status: None,
                    message: "MCP HTTP connection closed before response headers".into(),
                }
                .into());
            }
            let status = head
                .strip_prefix("HTTP/")
                .and_then(|s| s.split_ascii_whitespace().nth(1))
                .and_then(|s| s.parse::<u16>().ok())
                .ok_or("Missing MCP HTTP response status")?;
            let mut headers: BTreeMap<String, String> = BTreeMap::new();
            loop {
                head.clear();
                if capped.read_line(&mut head)? == 0 || !head.ends_with('\n') {
                    return Err("Incomplete MCP HTTP headers".into());
                }
                if head.trim_end().is_empty() {
                    break;
                }
                if let Some((name, value)) = head.trim_end_matches(['\n', '\r']).split_once(':') {
                    let name = name.to_ascii_lowercase();
                    if name == "www-authenticate"
                        && let Some(previous) = headers.get_mut(&name)
                    {
                        previous.push_str(", ");
                        previous.push_str(value.trim());
                    } else {
                        headers.insert(name, value.trim().to_owned());
                    }
                }
            }
            if (100..200).contains(&status) {
                continue;
            }
            return Ok(Response {
                body,
                status,
                headers,
            });
        }
    }

    fn reply_content_type(&self) -> Result<String, Error> {
        if matches!(self.status, 202 | 204) {
            return Err("MCP HTTP request was acknowledged without a result".into());
        }
        let content_type = self.content_type();
        if !matches!(
            content_type.as_str(),
            "application/json" | "text/event-stream"
        ) {
            return Err(format!("Unexpected MCP HTTP content type: {content_type}").into());
        }
        Ok(content_type)
    }

    fn content_type(&self) -> String {
        self.headers
            .get("content-type")
            .and_then(|s| s.split(';').next())
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
    }
}

impl Http {
    pub(super) fn fork_for_request(&self) -> Self {
        Self {
            endpoint: self.endpoint.clone(),
            owns_session: false,
            uses_auth_provider: self.uses_auth_provider,
            listener: None,
            active: None,
            notifications: Vec::new(),
        }
    }

    pub(super) fn start_batch_post(&self, replies: &mut BatchReplies, id: u64, message: Value) {
        replies.posts.insert(
            id,
            BatchPost {
                reader: Listener::post(
                    self.endpoint.clone(),
                    Some(id),
                    message,
                    self.uses_auth_provider,
                ),
                buffered: None,
            },
        );
    }

    pub(super) fn notify_batch(&mut self, message: Value) {
        self.notifications.retain(|worker| !worker.is_finished());
        self.notifications.push(Listener::post(
            self.endpoint.clone(),
            None,
            message,
            self.uses_auth_provider,
        ));
    }

    pub(super) fn recv_batch(
        &self,
        replies: &mut BatchReplies,
        wait: Duration,
    ) -> Option<BatchFrame> {
        let started = Instant::now();
        loop {
            if replies.notification.is_none()
                && let Some(listener) = &self.listener
                && let Ok(message) = listener.events.try_recv()
            {
                replies.notification = Some(BatchFrame::from_message(None, message));
            }
            for (&id, post) in &mut replies.posts {
                if post.buffered.is_none() {
                    let message = match post.reader.events.try_recv() {
                        Ok(message) => message,
                        Err(TryRecvError::Empty) => continue,
                        Err(TryRecvError::Disconnected) => {
                            Err(io::Error::other("MCP server closed the response stream"))
                        }
                    };
                    post.buffered = Some(BatchFrame::from_message(Some(id), message));
                }
            }
            let post = replies
                .posts
                .values_mut()
                .filter_map(|post| {
                    post.buffered
                        .as_ref()
                        .map(|frame| frame.received)
                        .map(|received| (received, post))
                })
                .min_by_key(|(received, _)| *received);
            if let Some((received, post)) = post {
                if replies
                    .notification
                    .as_ref()
                    .is_none_or(|frame| received <= frame.received)
                {
                    return post.buffered.take();
                }
            }
            if replies.notification.is_some() {
                return replies.notification.take();
            }
            let remaining = wait.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                return None;
            }
            thread::sleep(remaining.min(Duration::from_millis(1)));
        }
    }

    /// Aborting `cancel` ends a POST that is still waiting for the server.
    pub fn send(&mut self, message: Value, cancel: Option<&Cancellation>) -> Result<(), Error> {
        let request = message.has_key("method") && message.has_key("id");
        if request && !self.owns_session {
            let id = message["id"].as_u64().ok_or("Missing MCP request ID")?;
            self.active = Some(Reply::Events(Listener::post(
                self.endpoint.clone(),
                Some(id),
                message,
                self.uses_auth_provider,
            )));
            return Ok(());
        }
        if request {
            self.active.take();
        }
        let (transfer, mut response) = self.endpoint.transfer("POST", Some(&message), cancel)?;
        {
            // An error status is explained by its body, which can stall too.
            let _active = cancel.map(|c| c.track(&transfer.0)).transpose()?;
            self.endpoint
                .check_post(&mut response, self.uses_auth_provider)?;
        }
        if !request {
            if message["method"] == "notifications/initialized" && self.listener.is_none() {
                self.listener = Some(Listener::start(self.endpoint.clone(), None));
            }
            return Ok(());
        }
        let content_type = response.reply_content_type()?;
        if content_type == "text/event-stream" {
            let id = message["id"].as_u64().ok_or("Missing MCP request ID")?;
            self.active = Some(Reply::Events(Listener::start(
                self.endpoint.clone(),
                Some((id, transfer, response.body)),
            )));
            return Ok(());
        }
        let (send, recv) = sync_channel(16);
        let mut body = response.body;
        thread::spawn(move || {
            if let Err(error) = read_messages(&mut body, &send) {
                let _ = send.send(Err(error));
            }
        });
        self.active = Some(Reply::Json {
            _transfer: transfer,
            messages: recv,
        });
        Ok(())
    }
    pub fn recv(&self, wait: Duration) -> Result<Message, RecvTimeoutError> {
        let post = match self.active.as_ref().ok_or(RecvTimeoutError::Disconnected)? {
            Reply::Json { messages, .. } => messages,
            Reply::Events(stream) => &stream.events,
        };
        let Some(listener) = &self.listener else {
            return post.recv_timeout(wait);
        };
        let started = Instant::now();
        loop {
            if let Ok(message) = listener.events.try_recv() {
                return Ok(message);
            }
            let remaining = wait.saturating_sub(started.elapsed());
            match post.recv_timeout(remaining.min(Duration::from_millis(20))) {
                Err(RecvTimeoutError::Timeout) if started.elapsed() < wait => continue,
                result => return result,
            }
        }
    }
}

impl BatchReplies {
    pub(super) fn finish(&mut self, id: u64) {
        self.posts.remove(&id);
    }
}

fn read_messages(body: &mut impl Read, send: &SyncSender<Message>) -> io::Result<()> {
    let text = read_json(body)?;
    let parsed = json::parse(&text)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))?;
    let received = Instant::now();
    if parsed.is_array() {
        for message in parsed.members() {
            if send.send(Ok((received, message.dump()))).is_err() {
                break;
            }
        }
    } else {
        let _ = send.send(Ok((received, text)));
    }
    Ok(())
}

fn read_json(reader: &mut impl Read) -> io::Result<String> {
    let mut buf = String::new();
    reader
        .take(MAX_MESSAGE as u64 + 1)
        .read_to_string(&mut buf)?;
    if buf.len() > MAX_MESSAGE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "MCP HTTP message too large",
        ));
    }
    Ok(buf)
}

impl Drop for Http {
    fn drop(&mut self) {
        self.active.take();
        self.listener.take();
        self.notifications.clear();
        if self.owns_session && self.endpoint.session.lock().unwrap().is_some() {
            let _ = self.endpoint.transfer("DELETE", None, None);
        }
    }
}
