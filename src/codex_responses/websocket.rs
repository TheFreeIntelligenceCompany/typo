//! Connection reuse and request continuation for Codex Responses.
use super::socket::Socket;
use crate::{
    Error, events::Events, extensions::ProviderObserver, provider::Cancellation,
    responses::Response,
};
use json::{JsonValue as Value, object};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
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
}
impl Entry {
    fn reusable(&self) -> bool {
        self.opened.elapsed() < MAX_AGE && self.last_used.elapsed() < IDLE
    }
}
#[derive(Default)]
pub(crate) struct Cache {
    entries: HashMap<String, Entry>,
    busy: bool,
    fallback: Option<String>,
}
pub(crate) type SharedCache = Arc<Mutex<Cache>>;

struct Lease {
    cache: Option<SharedCache>,
    entry: Option<Entry>,
    keep: bool,
}
impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(cache) = &self.cache {
            {
                let mut c = cache.lock().unwrap();
                c.busy = false;
                if self.keep
                    && let Some(mut entry) = self.entry.take()
                {
                    entry.last_used = Instant::now();
                    c.entries.insert(entry.account.clone(), entry);
                }
            }
        }
    }
}
impl Lease {
    fn acquire(options: &Options<'_>, cancel: &Cancellation) -> Result<Self, Error> {
        let mut lease = Self {
            cache: None,
            entry: None,
            keep: false,
        };
        if let Some(session) = options.session {
            let mut state = options.cache.lock().unwrap();
            if !state.busy {
                state.busy = true;
                lease.cache = Some(options.cache.clone());
                lease.entry = state.entries.remove(options.account).filter(|e| {
                    e.reusable() && e.session == session
                });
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
            });
        }
        Ok(lease)
    }
}

pub(crate) struct Options<'a> {
    pub cache: SharedCache,
    pub transport: &'a str,
    pub session: Option<&'a str>,
    pub account: &'a str,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub connect_timeout: Duration,
    pub idle_timeout: Option<Duration>,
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
        let idle_timeout = connection.http_timeouts.provider.map(Duration::from_millis);
        Ok(Self {
            cache: shared_cache(&connection.provider, session),
            transport: &connection.transport,
            session,
            account,
            url,
            headers: ws_headers,
            connect_timeout,
            idle_timeout,
        })
    }
}

fn shared_cache(provider: &str, session: Option<&str>) -> SharedCache {
    let Some(session) = session.filter(|session| !session.is_empty()) else {
        return Arc::new(Mutex::new(Cache::default()));
    };
    static CACHES: OnceLock<Mutex<HashMap<String, SharedCache>>> = OnceLock::new();
    let mut caches = CACHES.get_or_init(Mutex::default).lock().unwrap();
    let key = format!("{provider}\0{session}");
    caches.retain(|_, cache| {
        let mut state = cache.lock().unwrap();
        if !state.busy {
            state.entries.retain(|_, entry| entry.reusable());
        }
        state.busy || !state.entries.is_empty()
    });
    if let Some(cache) = caches.get(&key) {
        return cache.clone();
    }
    let cache = Arc::new(Mutex::new(Cache::default()));
    caches.insert(key, cache.clone());
    cache
}

#[cfg(test)]
pub(crate) fn age_session_cache_for_test(
    provider: &str,
    account: &str,
    session: &str,
    age: Duration,
) {
    let cache = shared_cache(provider, Some(session));
    if let Some(entry) = cache.lock().unwrap().entries.get_mut(account) {
        entry.opened -= age;
    }
}

enum Failure {
    Transport(Error),
    Provider(Error),
    Retry(String, Error),
}
type Completion = (Value, String);

pub(crate) fn complete(
    options: Options<'_>,
    body: &Value,
    response: &mut Response,
    model: &Value,
    sink: &Events,
    observer: Option<&ProviderObserver>,
    sdk_hook: Option<&crate::extensions::ModelHooks>,
    start: Option<&crate::provider::MessageStart>,
) -> Result<Option<Completion>, Error> {
    if let Some(id) = options.session
        && options.cache.lock().unwrap().fallback.as_deref() == Some(id)
    {
        return Ok(None);
    }
    let mut retry_limit = true;
    let mut retry_missing = true;
    loop {
        let mut started = false;
        let attempt = (|| {
            let mut lease = Lease::acquire(&options, &sink.cancel).map_err(Failure::Transport)?;
            let cache_context =
                lease.cache.is_some() && matches!(options.transport, "auto" | "websocket-cached");
            let entry = lease.entry.as_mut().unwrap();
            let mut frame = if cache_context {
                entry.previous.as_ref().and_then(|c| c.request(body))
            } else {
                None
            }
            .unwrap_or_else(|| body.clone());
            frame["type"] = "response.create".into();
            entry
                .socket
                .send_text(&frame.dump(), &sink.cancel)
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
                let event = json::parse(&text).map_err(|err| {
                    Failure::Provider(format!("Invalid Codex WebSocket JSON: {err}").into())
                })?;
                if let Some(hook) = sdk_hook.filter(|hook| hook.has_stream_event()) {
                    hook.on_stream_event(&event, model, &sink.cancel)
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
                        detail["message"]
                            .as_str()
                            .unwrap_or("Codex response failed")
                            .to_owned()
                            .into()
                    };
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
                response.transport_failure(
                    options.transport,
                    &e.to_string(),
                    started,
                    body.dump().len(),
                );
                if let Some(id) = options.session {
                    options.cache.lock().unwrap().fallback = Some(id.to_owned());
                }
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
            session: Some("s"),
            account: "acct",
            url: "ws://127.0.0.1:0".into(),
            headers: Vec::new(),
            connect_timeout: Duration::from_secs(15),
            idle_timeout: None,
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
        );
        assert!(result.is_err());
        let mut message = Value::new_object();
        response.apply(&mut message);
        assert_eq!(message["responseId"], "r1");
        let details = &message["diagnostics"][0]["details"];
        assert_eq!(details["phase"], "after_message_stream_start");
        assert!(!details.has_key("fallbackTransport"));
        assert!(cache.lock().unwrap().entries.is_empty());
        assert_eq!(cache.lock().unwrap().fallback.as_deref(), Some("s"));
        peer.join().unwrap();
    }
}
