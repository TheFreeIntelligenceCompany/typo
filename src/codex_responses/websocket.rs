//! Connection reuse and request continuation for Codex Responses.
use super::socket::Socket;
use super::stats;
use crate::{
    Error, events::Events, extensions::ProviderObserver, provider::Cancellation,
    responses::Response,
};
use json::{JsonValue as Value, object};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Condvar, Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};

const IDLE: Duration = Duration::from_secs(300);
const MAX_AGE: Duration = Duration::from_secs(55 * 60);
struct Continuation {
    request: Value,
    output: Vec<Value>,
    response_id: String,
}

impl Continuation {
    fn request(&self, body: &Value) -> Option<Value> {
        if !body
            .entries()
            .all(|(k, v)| k == "input" || self.request.has_key(k) && self.request[k] == *v)
            || !self
                .request
                .entries()
                .all(|(k, _)| k == "input" || body.has_key(k))
        {
            return None;
        }
        let mut input = body["input"].members();
        if !self.request["input"]
            .members()
            .chain(&self.output)
            .all(|expected| input.next() == Some(expected))
        {
            return None;
        }
        let mut request = body.clone();
        request["previous_response_id"] = self.response_id.as_str().into();
        request["input"] = input.cloned().collect::<Vec<_>>().into();
        Some(request)
    }
}

struct Entry {
    session: String,
    account: String,
    socket: Socket,
    opened: Instant,
    last_used: Instant,
    previous: Option<Continuation>,
    idle: Duration,
}
impl Entry {
    fn reusable(&mut self) -> bool {
        self.opened.elapsed() < MAX_AGE
            && self.last_used.elapsed() < self.idle
            && self.socket.reusable()
    }
}
#[derive(Default)]
pub(crate) struct Cache {
    entries: HashMap<String, Entry>,
    busy: HashSet<String>,
    closed: bool,
}
pub(crate) type SharedCache = Arc<Mutex<Cache>>;
static CACHES: OnceLock<Mutex<HashMap<String, SharedCache>>> = OnceLock::new();
static FALLBACKS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

struct Lease {
    cache: Option<SharedCache>,
    entry: Option<Entry>,
    keep: bool,
    reused: bool,
    account: String,
    session: Option<String>,
}
impl Drop for Lease {
    fn drop(&mut self) {
        let Some(cache) = self.cache.take() else {
            return;
        };
        let mut schedule = None;
        {
            let mut state = cache.lock().unwrap();
            state.busy.remove(&self.account);
            if self.keep
                && !state.closed
                && let Some(mut entry) = self.entry.take()
            {
                entry.last_used = Instant::now();
                let deadline = entry.last_used + entry.idle;
                state.entries.insert(entry.account.clone(), entry);
                schedule = Some(deadline);
            }
        }
        if let Some(deadline) = schedule {
            schedule_expiry(deadline);
        } else if let Some(session) = &self.session {
            // The lease was discarded without a cached entry. Drop an empty
            // session cache immediately instead of waiting for a later lookup.
            remove_cache_if_empty(session, &cache);
        }
    }
}
impl Lease {
    fn acquire(options: &Options<'_>, cancel: &Cancellation) -> Result<Self, Error> {
        let mut lease = Self {
            cache: None,
            entry: None,
            keep: false,
            reused: false,
            account: options.account.into(),
            session: options
                .session
                .filter(|session| !session.is_empty())
                .map(str::to_owned),
        };
        if let Some(session) = options.session.filter(|session| !session.is_empty()) {
            let mut state = options.cache.lock().unwrap();
            if !state.closed && !state.busy.contains(options.account) {
                state.busy.insert(options.account.into());
                lease.cache = Some(options.cache.clone());
                let entry = state.entries.remove(options.account);
                drop(state);
                lease.entry = entry.filter(|entry| entry.session == session);
                if lease.entry.as_mut().is_some_and(|entry| !entry.reusable()) {
                    lease.entry = None;
                }
                lease.reused = lease.entry.is_some();
            }
        }
        if lease.entry.is_none() {
            let socket = Socket::connect(
                &options.url,
                &options.headers,
                options.connect_timeout,
                cancel,
            )
            .map_err(|error| {
                if error.to_string().contains("timed out") {
                    format!(
                        "WebSocket connect timeout after {}ms",
                        options.connect_timeout.as_millis()
                    )
                    .into()
                } else {
                    error
                }
            })?;
            let now = Instant::now();
            lease.entry = Some(Entry {
                session: options.session.unwrap_or("").into(),
                account: options.account.into(),
                socket,
                opened: now,
                last_used: now,
                previous: None,
                idle: options.cache_idle,
            });
        }
        Ok(lease)
    }
}

pub(crate) struct Options<'a> {
    pub cache: SharedCache,
    pub transport: &'a str,
    pub cache_context: bool,
    pub session: Option<&'a str>,
    pub account: &'a str,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub connect_timeout: Duration,
    pub idle_timeout: Option<Duration>,
    pub cache_idle: Duration,
}

impl<'a> Options<'a> {
    pub fn new(
        connection: &'a crate::connection::Connection,
        session: Option<&'a str>,
        headers: &[String],
        account: &'a str,
    ) -> Result<Self, Error> {
        let id = match session.filter(|s| !s.is_empty()) {
            Some(id) => id.chars().take(64).collect(),
            None => crate::session::uuid()?,
        };
        let mut ws_headers: Vec<_> = headers
            .iter()
            .filter_map(|line| {
                let (name, value) = line
                    .split_once(':')
                    .or_else(|| line.strip_suffix(';').map(|k| (k, "")))?;
                if [
                    "openai-beta",
                    "session-id",
                    "x-client-request-id",
                    "accept",
                    "content-type",
                ]
                .iter()
                .any(|skip| name.eq_ignore_ascii_case(skip))
                {
                    return None;
                }
                Some((name.to_owned(), value.trim().to_owned()))
            })
            .collect();
        ws_headers.push((
            "OpenAI-Beta".into(),
            "responses_websockets=2026-02-06".into(),
        ));
        ws_headers.push(("session-id".into(), id.clone()));
        ws_headers.push(("x-client-request-id".into(), id));
        let url = connection
            .url
            .strip_prefix("https://")
            .map(|s| format!("wss://{s}"))
            .or_else(|| {
                connection
                    .url
                    .strip_prefix("http://")
                    .map(|s| format!("ws://{s}"))
            })
            .ok_or("Invalid Codex Responses URL")?;
        let connect_timeout =
            Duration::from_millis(connection.websocket_connect_timeout_ms.unwrap_or(15_000));
        // The same limit on silence as over SSE: the provider timeout, else `httpIdleTimeoutMs`.
        let idle_timeout = Some(Duration::from_millis(connection.http_timeouts.request_ms()));
        let cache_idle = cache_idle(connection);
        Ok(Self {
            cache: shared_cache(session),
            transport: &connection.transport,
            // Upstream gates continuation reuse on the transport the caller asked
            // for, not on the effective default: SDK callers that omit it get a
            // full-context request. Non-SDK calls have no caller options, so they
            // keep the configured transport's behavior.
            cache_context: match connection.operation_transport.as_deref() {
                Some(transport) => matches!(transport, "auto" | "websocket-cached"),
                None if connection.sdk_call => false,
                None => matches!(connection.transport.as_str(), "auto" | "websocket-cached"),
            },
            session,
            account,
            url,
            headers: ws_headers,
            connect_timeout,
            idle_timeout,
            cache_idle,
        })
    }
}

fn cache_idle(connection: &crate::connection::Connection) -> Duration {
    #[cfg(test)]
    {
        connection.websocket_cache_idle.unwrap_or(IDLE)
    }
    #[cfg(not(test))]
    {
        let _ = connection;
        IDLE
    }
}

fn shared_cache(session: Option<&str>) -> SharedCache {
    let Some(session) = session.filter(|session| !session.is_empty()) else {
        return Arc::new(Mutex::new(Cache::default()));
    };
    let mut caches = CACHES.get_or_init(Mutex::default).lock().unwrap();
    if let Some(cache) = caches.get(session) {
        let empty = {
            let state = cache.lock().unwrap();
            state.entries.is_empty() && state.busy.is_empty() && !state.closed
        };
        if empty && Arc::strong_count(cache) == 1 {
            caches.remove(session);
        } else {
            return cache.clone();
        }
    }
    let cache = Arc::new(Mutex::new(Cache::default()));
    caches.insert(session.to_owned(), cache.clone());
    cache
}

#[derive(Default)]
struct Expiry {
    deadline: Option<Instant>,
    started: bool,
}
static EXPIRY: OnceLock<(Mutex<Expiry>, Condvar)> = OnceLock::new();

fn expiry_state() -> &'static (Mutex<Expiry>, Condvar) {
    EXPIRY.get_or_init(|| (Mutex::new(Expiry::default()), Condvar::new()))
}

/// Ask the idle sweeper to wake at `deadline`.
///
/// One process-wide thread handles every cached entry, like upstream's
/// per-entry `setTimeout` but without leaving a sleeping thread behind for each
/// reuse. It re-reads deadlines after every wake, so extending an entry's idle
/// time never accumulates obsolete timers.
fn schedule_expiry(deadline: Instant) {
    let (lock, ready) = expiry_state();
    let mut state = lock.lock().unwrap();
    if state.deadline.is_none_or(|current| deadline < current) {
        state.deadline = Some(deadline);
        ready.notify_one();
    }
    if !state.started {
        state.started = true;
        let _ = thread::Builder::new()
            .name("codex-websocket-idle".into())
            .spawn(expiry_loop);
    }
}

fn expiry_loop() {
    let (lock, ready) = expiry_state();
    loop {
        {
            let mut state = lock.lock().unwrap();
            loop {
                match state.deadline {
                    None => state = ready.wait(state).unwrap(),
                    Some(deadline) => {
                        let now = Instant::now();
                        if deadline > now {
                            state = ready.wait_timeout(state, deadline - now).unwrap().0;
                        } else {
                            state.deadline = None;
                            break;
                        }
                    }
                }
            }
        }
        let next = expire_idle_entries();
        let mut state = lock.lock().unwrap();
        state.deadline = match (state.deadline, next) {
            (Some(current), Some(next)) => Some(current.min(next)),
            (current, next) => current.or(next),
        };
    }
}

/// Drop every cached entry whose idle time has elapsed and return the next
/// deadline. Sockets are closed after the cache locks are released.
fn expire_idle_entries() -> Option<Instant> {
    let Some(caches) = CACHES.get() else {
        return None;
    };
    let mut expired = Vec::new();
    let mut empty = Vec::new();
    let mut next = None;
    {
        let caches = caches.lock().unwrap();
        for (session, cache) in caches.iter() {
            let mut state = cache.lock().unwrap();
            let accounts: Vec<_> = state
                .entries
                .iter()
                .filter(|(_, entry)| entry.last_used.elapsed() >= entry.idle)
                .map(|(account, _)| account.clone())
                .collect();
            for account in accounts {
                if let Some(entry) = state.entries.remove(&account) {
                    expired.push(entry);
                }
            }
            for entry in state.entries.values() {
                let deadline = entry.last_used + entry.idle;
                next = Some(next.map_or(deadline, |next: Instant| next.min(deadline)));
            }
            if state.entries.is_empty() && state.busy.is_empty() && !state.closed {
                empty.push((session.clone(), cache.clone()));
            }
        }
    }
    drop(expired);
    for (session, cache) in empty {
        remove_cache_if_empty(&session, &cache);
    }
    next
}

fn remove_cache_if_empty(session: &str, cache: &SharedCache) {
    let Some(caches) = CACHES.get() else {
        return;
    };
    let mut caches = caches.lock().unwrap();
    let Some(current) = caches.get(session) else {
        return;
    };
    if !Arc::ptr_eq(current, cache) {
        return;
    }
    let empty = {
        let state = cache.lock().unwrap();
        state.entries.is_empty() && state.busy.is_empty() && !state.closed
    };
    if empty && Arc::strong_count(cache) <= 2 {
        caches.remove(session);
    }
}

/// Close all sockets cached for a session without disabling its SSE fallback.
///
/// This mirrors upstream `closeOpenAICodexWebSocketSessions(sessionId)`: the
/// fallback set is session policy, not socket state, and survives disposal.
pub(crate) fn close_session(session: &str) {
    let Some(caches) = CACHES.get() else {
        return;
    };
    let mut caches = caches.lock().unwrap();
    let Some(cache) = caches.remove(session) else {
        return;
    };
    let entries = {
        let mut state = cache.lock().unwrap();
        state.closed = true;
        state.busy.clear();
        std::mem::take(&mut state.entries)
    };
    drop(caches);
    drop(entries);
}

fn fallback_sessions() -> &'static Mutex<HashSet<String>> {
    FALLBACKS.get_or_init(Mutex::default)
}

/// Close every cached socket for every session, like upstream
/// `closeOpenAICodexWebSocketSessions()` with no argument. Fallback policy is
/// untouched.
pub(crate) fn close_all() {
    let Some(caches) = CACHES.get() else {
        return;
    };
    let caches = std::mem::take(&mut *caches.lock().unwrap());
    let mut entries = Vec::new();
    for (_, cache) in caches {
        let mut state = cache.lock().unwrap();
        state.closed = true;
        state.busy.clear();
        entries.extend(std::mem::take(&mut state.entries).into_values());
    }
    drop(entries);
}

/// Forget the permanent SSE fallback for one session, or for every session
/// when `session` is `None`. Upstream's reset accessor does exactly this.
pub(crate) fn clear_fallback(session: Option<&str>) {
    let mut fallbacks = fallback_sessions().lock().unwrap();
    match session.filter(|session| !session.is_empty()) {
        Some(session) => {
            fallbacks.remove(session);
        }
        None => fallbacks.clear(),
    }
}

fn is_fallback_session(session: Option<&str>) -> bool {
    session
        .filter(|session| !session.is_empty())
        .is_some_and(|session| fallback_sessions().lock().unwrap().contains(session))
}

fn record_fallback(session: Option<&str>) {
    if let Some(session) = session.filter(|session| !session.is_empty()) {
        fallback_sessions()
            .lock()
            .unwrap()
            .insert(session.to_owned());
    }
}

#[cfg(test)]
pub(crate) fn fallback_active_for_test(session: &str) -> bool {
    is_fallback_session(Some(session))
}

#[cfg(test)]
pub(crate) fn cached_entry_count_for_test(session: &str) -> usize {
    let Some(caches) = CACHES.get() else {
        return 0;
    };
    let cache = caches.lock().unwrap().get(session).cloned();
    cache
        .map(|cache| cache.lock().unwrap().entries.len())
        .unwrap_or(0)
}

#[cfg(test)]
pub(crate) fn clear_fallback_for_test(session: &str) {
    clear_fallback(Some(session));
}

#[cfg(test)]
pub(crate) fn age_session_cache_for_test(
    _provider: &str,
    account: &str,
    session: &str,
    age: Duration,
) {
    // The key is the account's id, then its workspace and user: every entry of that workspace.
    let cache = shared_cache(Some(session));
    for (key, entry) in cache.lock().unwrap().entries.iter_mut() {
        if key == account || key.split_once('#').is_some_and(|(_, who)| who.split('/').next() == Some(account)) {
            entry.opened -= age;
        }
    }
}

enum Failure {
    Transport(Error),
    Provider(Error),
    Retry(String, Error),
}
type Completion = (Value, String);

/// Push the session's current counters to the extension host, which answers the
/// public synchronous accessors from this snapshot.
fn publish_stats(hooks: Option<&crate::extensions::ModelHooks>, session: Option<&str>) {
    let (Some(hooks), Some(session)) = (hooks, session) else {
        return;
    };
    if let Some(snapshot) = stats::snapshot(session) {
        hooks.notify(&object! {
            op:"codex_websocket_stats",
            session:session,
            stats:snapshot,
        });
    }
}

/// The text of one request frame, with lone surrogates removed as on the HTTP paths.
fn frame_text(frame: &Value) -> String {
    crate::unicode::sanitized_dump(frame)
}

/// The wait an `error` event asks for: it carries the headers an HTTP answer would have had.
fn event_wait(event: &Value) -> Option<f64> {
    let mut headers = Value::new_object();
    for (name, value) in event["headers"].entries() {
        headers[name.to_ascii_lowercase()] = value.to_string().into();
    }
    crate::provider::classifier_http::server_delay(&headers)
}

pub(crate) fn complete(
    options: Options<'_>,
    body: &Value,
    response: &mut Response,
    model: &Value,
    sink: &Events,
    observer: Option<&ProviderObserver>,
    sdk_hook: Option<&crate::extensions::ModelHooks>,
    start: Option<&crate::provider::MessageStart>,
    asked_wait_ms: &mut Option<f64>,
) -> Result<Option<Completion>, Error> {
    let stats_session = options.session.filter(|session| !session.is_empty());
    if is_fallback_session(options.session) {
        if let Some(session) = stats_session {
            stats::record_sse_fallback(session);
            publish_stats(sdk_hook, Some(session));
            remove_cache_if_empty(session, &options.cache);
        }
        return Ok(None);
    }
    let mut retry_limit = true;
    let mut retry_missing = true;
    loop {
        *asked_wait_ms = None;
        let mut started = false;
        let attempt = (|| {
            let mut lease = Lease::acquire(&options, &sink.cancel).map_err(Failure::Transport)?;
            let cache_context = lease.cache.is_some() && options.cache_context;
            let entry = lease.entry.as_mut().unwrap();
            let mut frame = if cache_context {
                entry.previous.as_ref().and_then(|c| c.request(body))
            } else {
                None
            }
            .unwrap_or_else(|| body.clone());
            frame["type"] = "response.create".into();
            if let Some(session) = stats_session {
                stats::record_request(session, lease.reused, options.cache_context, &frame);
                publish_stats(sdk_hook, Some(session));
            }
            entry
                .socket
                .send_text(&frame_text(&frame), &sink.cancel)
                .map_err(Failure::Transport)?;
            loop {
                let idle = options.idle_timeout.unwrap_or(Duration::from_secs(180));
                let text = entry
                    .socket
                    .next_text(idle, &sink.cancel)
                    .map_err(|error| {
                        if error.to_string().contains("timed out") {
                            format!("WebSocket idle timeout after {}ms", idle.as_millis()).into()
                        } else {
                            error
                        }
                    })
                    .map_err(Failure::Transport)?;
                let mut event = json::parse(&text).map_err(|err| {
                    Failure::Provider(format!("Invalid Codex WebSocket JSON: {err}").into())
                })?;
                if let Some(hook) = sdk_hook.filter(|hook| hook.has_stream_event()) {
                    hook.on_stream_event(&mut event, model, &sink.cancel)
                        .map_err(|error| Failure::Provider(crate::model_call::hook_error(error)))?;
                }
                if let Some(observer) = observer {
                    observer.dispatch(&object! {type:"provider_stream_event",provider:model["provider"].clone(),api:model["api"].clone(),model:model["id"].clone(),data:event.clone()},sink).map_err(Failure::Provider)?;
                }
                let Some(kind) = event["type"].as_str() else {
                    continue;
                };
                if matches!(kind, "error" | "response.failed") {
                    let detail = if kind == "error" {
                        &event["error"]
                    } else {
                        &event["response"]["error"]
                    };
                    let code = event["code"]
                        .as_str()
                        .or(detail["code"].as_str())
                        .unwrap_or("");
                    let error = if kind == "error" {
                        super::event_error(&event)
                    } else {
                        super::failed_error(&event["response"])
                    };
                    *asked_wait_ms = event_wait(&event);
                    return Err(Failure::Retry(code.into(), error));
                }
                started = true;
                if let Some(start) = start {
                    start.publish(None, sink).map_err(Failure::Provider)?;
                }
                let result = response.event(&event, model, sink);
                sink.publish_message_updates(|partial| {
                    response
                        .clone()
                        .apply_partial(partial, model, result.as_ref().err())
                })
                .map_err(Failure::Provider)?;
                result.map_err(Failure::Provider)?;
                if matches!(
                    kind,
                    "response.completed" | "response.incomplete" | "response.done"
                ) {
                    let result = response.finish(model).map_err(Failure::Provider)?;
                    if cache_context
                        && let Some((response_id, output)) = response
                            .replay_completed(model, &result.0)
                            .map_err(Failure::Provider)?
                    {
                        entry.previous = Some(Continuation {
                            request: body.clone(),
                            output,
                            response_id,
                        });
                    } else {
                        entry.previous = None;
                    }
                    lease.keep = true;
                    return Ok(result);
                }
            }
        })();
        match attempt {
            Ok(done) => return Ok(Some(done)),
            Err(_) if sink.cancel.aborted() => return Err("Request aborted".into()),
            Err(Failure::Retry(code, _))
                if code == "previous_response_not_found" && retry_missing =>
            {
                retry_missing = false;
            }
            Err(Failure::Retry(code, _))
                if !started && code == "websocket_connection_limit_reached" && retry_limit =>
            {
                retry_limit = false;
            }
            Err(Failure::Provider(e)) => return Err(e),
            Err(Failure::Retry(code, e))
                if started || code != "websocket_connection_limit_reached" =>
            {
                return Err(e);
            }
            Err(Failure::Transport(e) | Failure::Retry(_, e)) => {
                if let Some((said, wait)) = e.downcast_ref::<super::socket::Refused>().and_then(super::socket::Refused::wait_and_retry) {
                    *asked_wait_ms = Some(wait);
                    return Err(said.into());
                }
                response.transport_failure(
                    options.transport,
                    &e.to_string(),
                    started,
                    body.dump().len(),
                );
                if let Some(session) = stats_session {
                    stats::record_failure(session, &e.to_string());
                    if !started {
                        stats::record_sse_fallback(session);
                    }
                    publish_stats(sdk_hook, Some(session));
                }
                record_fallback(options.session);
                if started {
                    return Err(e);
                }
                return Ok(None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_event_names_the_wait_in_its_headers() {
        let event = object! {type:"error",status:503,error:{message:"busy"},headers:{"Retry-After":"12"}};
        assert_eq!(event_wait(&event), Some(12_000.));
        assert!(crate::retry::retryable(&super::super::event_error(&event).to_string()));
        assert_eq!(event_wait(&object! {type:"error",headers:{"retry-after-ms":1500}}), Some(1500.));
        assert_eq!(event_wait(&object! {type:"error",error:{message:"busy"}}), None);
    }
    #[test]
    fn a_request_frame_carries_no_lone_surrogate() {
        let frame = object! {input: [json::parse(r#""cut \ud83d""#).unwrap()]};
        let text = frame_text(&frame);
        assert!(!text.to_ascii_lowercase().contains("\\ud83d"), "{text}");
    }
    #[test]
    fn continuation_requires_identical_options_and_full_prefix() {
        let original = object! {model:"m",input:["first"],tools:[]};
        let previous = Continuation {
            request: original,
            output: vec!["reply".into()],
            response_id: "r1".into(),
        };
        let current = object! {model:"m",tools:[],input:["first","reply","next"]};
        let wire = previous.request(&current).unwrap();
        assert_eq!(wire["input"], Value::from(vec!["next"]));
        assert_eq!(wire["previous_response_id"], "r1");
        for changed in [
            object! {model:"new",tools:[],input:["first","reply"]},
            object! {model:"m",input:["first","reply"]},
            object! {model:"m",tools:[],instructions:"new",input:["first","reply"]},
            object! {model:"m",tools:[],input:["first","edited"]},
        ] {
            assert!(previous.request(&changed).is_none());
        }
    }
    #[cfg(unix)]
    fn paired_cache() -> (
        SharedCache,
        tungstenite::WebSocket<std::os::unix::net::UnixStream>,
    ) {
        let (client, server) = std::os::unix::net::UnixStream::pair().unwrap();
        server
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let now = Instant::now();
        let cache = Cache {
            entries: HashMap::from([(
                "acct".into(),
                Entry {
                    session: "s".into(),
                    account: "acct".into(),
                    socket: Socket::from_upgraded(client).unwrap(),
                    opened: now,
                    last_used: now,
                    previous: None,
                    idle: IDLE,
                },
            )]),
            ..Default::default()
        };
        (
            Arc::new(Mutex::new(cache)),
            tungstenite::WebSocket::from_raw_socket(
                server,
                tungstenite::protocol::Role::Server,
                None,
            ),
        )
    }

    #[cfg(unix)]
    fn cached_options(cache: &SharedCache) -> Options<'_> {
        Options {
            cache: cache.clone(),
            transport: "auto",
            cache_context: true,
            session: Some("s"),
            account: "acct",
            url: "ws://127.0.0.1:0".into(),
            headers: Vec::new(),
            connect_timeout: Duration::from_secs(15),
            idle_timeout: None,
            cache_idle: IDLE,
        }
    }

    #[test]
    #[cfg(unix)]
    fn cached_turn_sends_only_new_input_over_same_socket() {
        use tungstenite::Message;
        let (cache, mut server) = paired_cache();
        let peer = std::thread::spawn(move || {
            for turn in 0..2 {
                let request = json::parse(server.read().unwrap().to_text().unwrap()).unwrap();
                assert_eq!(request["type"], "response.create");
                if turn == 0 {
                    assert!(!request.has_key("previous_response_id"));
                    assert_eq!(request["input"], Value::from(vec!["hello"]));
                } else {
                    assert_eq!(request["previous_response_id"], "r1");
                    assert_eq!(request["input"], Value::from(vec!["again"]));
                }
                let done = object! {type:"response.output_item.done",output_index:0,item:{type:"message",id:"msg1",role:"assistant",content:[{type:"output_text",text:"hello"}]}};
                server.send(Message::text(done.dump())).unwrap();
                let terminal = object! {type:"response.done",response:{id:"r1",status:"completed"}};
                server.send(Message::text(terminal.dump())).unwrap();
            }
        });
        let model = object! {provider:"openai-codex",api:"openai-codex-responses",id:"model"};
        let mut body = object! {model:"model",input:["hello"]};
        let mut sink = Events::new(false);
        let mut first = Response::default();
        let (reply, _) = complete(
            cached_options(&cache),
            &body,
            &mut first,
            &model,
            &mut sink,
            None,
            None,
            None,
            &mut None,
        )
        .unwrap()
        .unwrap();
        let (_, output) = first.replay_completed(&model, &reply).unwrap().unwrap();
        assert_eq!(output.len(), 1);
        for item in output {
            body["input"].push(item).unwrap();
        }
        body["input"].push("again").unwrap();
        let (_, reason) = complete(
            cached_options(&cache),
            &body,
            &mut Response::default(),
            &model,
            &mut sink,
            None,
            None,
            None,
            &mut None,
        )
        .unwrap()
        .unwrap();
        assert_eq!(reason, "stop");
        peer.join().unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn socket_loss_after_first_event_preserves_failure_without_replay() {
        let (cache, mut server) = paired_cache();
        let peer = std::thread::spawn(move || {
            server.read().unwrap();
            server
                .send(tungstenite::Message::text(
                    r#"{"type":"response.created","response":{"id":"r1"}}"#,
                ))
                .unwrap();
        });
        let model = object! {provider:"openai-codex",api:"openai-codex-responses",id:"model"};
        let mut response = Response::default();
        let result = complete(
            cached_options(&cache),
            &object! {input:["hello"]},
            &mut response,
            &model,
            &Events::new(false),
            None,
            None,
            None,
            &mut None,
        );
        assert!(result.is_err());
        let mut message = Value::new_object();
        response.apply(&mut message);
        assert_eq!(message["responseId"], "r1");
        let details = &message["diagnostics"][0]["details"];
        assert_eq!(details["phase"], "after_message_stream_start");
        assert!(!details.has_key("fallbackTransport"));
        assert!(cache.lock().unwrap().entries.is_empty());
        assert!(fallback_active_for_test("s"));
        clear_fallback_for_test("s");
        peer.join().unwrap();
    }
}

#[cfg(test)]
mod idle_setting_tests {
    use super::*;

    #[test]
    fn the_websocket_waits_as_long_as_the_idle_setting_says() {
        for (settings, expected) in [
            (object! {}, 300_000),
            (object! {httpIdleTimeoutMs:600000}, 600_000),
            (object! {httpIdleTimeoutMs:0}, 2_147_483_647),
            (object! {httpIdleTimeoutMs:600000, retry:{provider:{timeoutMs:900000}}}, 900_000),
        ] {
            let model = object! {provider:"openai-codex",id:"m",api:"openai-codex-responses",baseUrl:"https://example.invalid"};
            let mut connection = crate::connection::Connection::for_upstream_test(model, "off", None);
            connection.http_timeouts = crate::provider::http_idle::Timeouts::load(&settings).unwrap();
            let options = Options::new(&connection, None, &[], "a").unwrap();
            assert_eq!(options.idle_timeout, Some(Duration::from_millis(expected)), "{}", settings.dump());
        }
    }
}
