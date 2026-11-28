//! Faux provider, ported from Pi 1.0.0 `packages/ai/src/providers/faux.ts`.
//!
//! Pi ships `@earendil-works/pi-ai` with a scriptable provider that tests and
//! embedders use instead of a network API: it queues assistant messages,
//! rewrites their `api`/`provider`/`model` fields, estimates usage from the
//! serialized request, simulates prompt caching per session id, and replays
//! queued content as paced `start`/`*_delta`/`*_end`/`done` events.
//!
//! The pinned `packages/ai/test/faux-provider.test.ts` suite is replayed
//! through the real extension hosts by `tests/reference/faux-provider-suite.py`.
//! Its public `registerFauxProvider` lives in `src/extensions/host.cjs` and
//! delegates every observable provider operation to [`HostBridge`], so the
//! suite exercises the same code path as an embedder. Everything here is pure:
//! no network, no clock beyond `timestamp`, and no filesystem access.
//!
//! Scope: this port covers everything the pinned suite exercises. Pi's
//! deferred-response API (`fetchDeferred`/`cancelDeferred`, `options.deferred`)
//! is not part of that suite and is deliberately not ported, and chunk sizes
//! use a fixed PRNG seed instead of `Math.random` (only observable when
//! `tokenSize.min != tokenSize.max`, which the pinned assertions never do).
use json::{JsonValue as Value, array, object};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::{SystemTime, UNIX_EPOCH};

const DEFAULT_API: &str = "faux";
const DEFAULT_PROVIDER: &str = "faux";
const DEFAULT_MODEL_ID: &str = "faux-1";
const DEFAULT_MODEL_NAME: &str = "Faux Model";
const DEFAULT_BASE_URL: &str = "http://localhost:0";
const DEFAULT_MIN_TOKEN_SIZE: u64 = 3;
const DEFAULT_MAX_TOKEN_SIZE: u64 = 5;
const DEFAULT_CONTEXT_WINDOW: u64 = 128_000;
const DEFAULT_MAX_TOKENS: u64 = 16_384;
const ABORTED_MESSAGE: &str = "Request was aborted";
const NO_RESPONSE_MESSAGE: &str = "No more faux responses queued";
const NO_STOP_REASON_MESSAGE: &str = "Faux response ended without a stop reason";

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

/// JavaScript string length in UTF-16 code units, as used by Pi's estimator.
fn js_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `Math.ceil(text.length / 4)` from `estimateTokens`.
fn estimate_tokens(text: &str) -> usize {
    js_len(text).div_ceil(4)
}

fn zero_cost() -> Value {
    object! { "input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0, "total": 0 }
}

/// `Model.cost` carries the per-token prices without the `total` rollup.
fn zero_model_cost() -> Value {
    object! { "input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0 }
}

pub(crate) fn default_usage() -> Value {
    object! {
        "input": 0,
        "output": 0,
        "cacheRead": 0,
        "cacheWrite": 0,
        "totalTokens": 0,
        "cost": zero_cost(),
    }
}

/// `contentText(content)` with a `\n` separator; text blocks only.
fn text_content_text(content: &Value) -> String {
    if let Some(text) = content.as_str() {
        return text.to_owned();
    }
    content
        .members()
        .filter(|block| block["type"].as_str() == Some("text"))
        .map(|block| block["text"].as_str().unwrap_or_default().to_owned())
        .collect::<Vec<_>>()
        .join("\n")
}

/// `contentText` from `packages/ai/src/utils/transcript.ts`.
fn content_text(content: &Value) -> String {
    if let Some(text) = content.as_str() {
        return text.to_owned();
    }
    content
        .members()
        .map(|block| {
            if block["type"].as_str() == Some("text") {
                block["text"].as_str().unwrap_or_default().to_owned()
            } else {
                let mime = block["mimeType"].as_str().unwrap_or_default();
                let length = block["data"].as_str().map(js_len).unwrap_or(0);
                format!("[image:{mime}:{length}]")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn assistant_content_to_text(content: &Value) -> String {
    if let Some(text) = content.as_str() {
        return text.to_owned();
    }
    content
        .members()
        .map(|block| match block["type"].as_str() {
            Some("text") => block["text"].as_str().unwrap_or_default().to_owned(),
            Some("thinking") => block["thinking"].as_str().unwrap_or_default().to_owned(),
            _ => format!(
                "{}:{}",
                block["name"].as_str().unwrap_or_default(),
                block["arguments"].dump()
            ),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `getSystemMessageText`: prompt content followed by prompt sections.
fn system_message_text(message: &Value) -> String {
    let mut parts = vec![text_content_text(&message["content"])];
    if let Value::Object(sections) = &message["sections"] {
        for (_, text) in sections.iter() {
            if let Some(text) = text.as_str() {
                parts.push(text.to_owned());
            }
        }
    }
    parts
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn message_to_text(message: &Value) -> String {
    match message["role"].as_str() {
        Some("system") => {
            let mut parts = vec![system_message_text(message)];
            for tool in message["toolsRemoved"].members() {
                parts.push(format!("tool-:{}", tool.dump()));
            }
            for tool in message["toolsAdded"].members() {
                parts.push(format!("tool+:{}", tool.dump()));
            }
            parts
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
        }
        Some("user") => content_text(&message["content"]),
        Some("assistant") => assistant_content_to_text(&message["content"]),
        Some("toolResult") => format!(
            "{}\n{}",
            message["toolName"].as_str().unwrap_or_default(),
            content_text(&message["content"])
        ),
        _ => String::new(),
    }
}

/// `serializeContext` from the pinned transcript utility.
pub(crate) fn serialize_context(context: &Value) -> String {
    context["messages"]
        .members()
        .map(|message| {
            format!(
                "{}:{}",
                message["role"].as_str().unwrap_or_default(),
                message_to_text(message)
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// `commonPrefixLength` from `utils/prompt-cache.ts`, measured in UTF-16 code
/// units so the cache accounting matches JavaScript's `slice` indexes.
fn common_prefix_units(left: &str, right: &str) -> usize {
    let left: Vec<u16> = left.encode_utf16().collect();
    let right: Vec<u16> = right.encode_utf16().collect();
    left.iter()
        .zip(right.iter())
        .take_while(|(a, b)| a == b)
        .count()
}

fn with_usage_estimate(
    message: Value,
    context: &Value,
    options: &Value,
    prompt_cache: &mut HashMap<String, String>,
) -> Value {
    let prompt_text = serialize_context(context);
    let prompt_tokens = estimate_tokens(&prompt_text);
    let output_tokens = estimate_tokens(&assistant_content_to_text(&message["content"]));
    let mut input = prompt_tokens;
    let mut cache_read = 0;
    let mut cache_write = 0;
    let session_id = options["sessionId"].as_str().filter(|id| !id.is_empty());
    if let Some(session_id) =
        session_id.filter(|_| options["cacheRetention"].as_str() != Some("none"))
    {
        match prompt_cache.get(session_id) {
            Some(previous) => {
                let cached_units = common_prefix_units(previous, &prompt_text);
                // `estimateTokens(previous.slice(0, cachedUnits))`.
                cache_read = cached_units.div_ceil(4);
                cache_write = (js_len(&prompt_text) - cached_units).div_ceil(4);
                input = prompt_tokens.saturating_sub(cache_read);
            }
            None => cache_write = prompt_tokens,
        }
        prompt_cache.insert(session_id.to_owned(), prompt_text);
    }
    let mut message = message;
    message["usage"] = object! {
        "input": input,
        "output": output_tokens,
        "cacheRead": cache_read,
        "cacheWrite": cache_write,
        "totalTokens": input + output_tokens + cache_read + cache_write,
        "cost": zero_cost(),
    };
    message
}

/// xorshift64*, deterministic stand-in for `Math.random`.
///
/// Pi only makes chunk sizes observable when `tokenSize.min` equals
/// `tokenSize.max`, in which case the random draw is multiplied by zero, so a
/// fixed seed keeps runs reproducible without changing any asserted behavior.
fn next_random(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    x.wrapping_mul(0x2545_f491_4f6c_dd1d)
}

fn split_by_token_size(
    text: &str,
    min_token: usize,
    max_token: usize,
    rng: &mut u64,
) -> Vec<String> {
    let characters: Vec<char> = text.chars().collect();
    let span = (max_token - min_token + 1) as u64;
    let mut chunks = Vec::new();
    let mut index = 0;
    while index < characters.len() {
        let token_size = min_token + (next_random(rng) % span) as usize;
        let char_size = token_size.saturating_mul(4).max(1);
        let end = (index + char_size).min(characters.len());
        chunks.push(characters[index..end].iter().collect());
        index = end;
    }
    if chunks.is_empty() {
        chunks.push(String::new());
    }
    chunks
}

fn clone_message(message: &Value, api: &str, provider: &str, model_id: &str) -> Value {
    let mut cloned = message.clone();
    if !cloned.is_object() {
        cloned = Value::new_object();
    }
    cloned["api"] = api.into();
    cloned["provider"] = provider.into();
    cloned["model"] = model_id.into();
    if cloned["timestamp"].is_null() {
        cloned["timestamp"] = now_ms().into();
    }
    if cloned["usage"].is_null() {
        cloned["usage"] = default_usage();
    }
    cloned
}

fn error_message(text: &str, api: &str, provider: &str, model_id: &str) -> Value {
    object! {
        "role": "assistant",
        "content": array![],
        "api": api,
        "provider": provider,
        "model": model_id,
        "usage": default_usage(),
        "stopReason": "error",
        "errorMessage": text,
        "timestamp": now_ms(),
    }
}

fn aborted_message(partial: &Value) -> Value {
    let mut message = partial.clone();
    if !message.is_object() {
        message = Value::new_object();
    }
    message["stopReason"] = "aborted".into();
    message["errorMessage"] = ABORTED_MESSAGE.into();
    message["timestamp"] = now_ms().into();
    message
}

#[derive(Clone, Debug)]
pub(crate) enum FauxStep {
    Message(Value),
    Factory(String),
}

impl FauxStep {
    fn from_json(step: &Value) -> Option<Self> {
        match step["type"].as_str() {
            Some("message") => Some(Self::Message(step["message"].clone())),
            Some("factory") => Some(Self::Factory(step["id"].as_str()?.to_owned())),
            _ => None,
        }
    }
}

fn default_model_definition() -> Value {
    object! {
        "id": DEFAULT_MODEL_ID,
        "name": DEFAULT_MODEL_NAME,
        "reasoning": false,
        "input": array!["text", "image"],
    }
}

fn model_from_definition(definition: &Value, api: &str, provider: &str) -> Value {
    let id = definition["id"].as_str().unwrap_or(DEFAULT_MODEL_ID);
    let name = definition["name"].as_str().unwrap_or(id);
    let input = if definition["input"].is_array() {
        definition["input"].clone()
    } else {
        array!["text", "image"]
    };
    let cost = if definition["cost"].is_object() {
        definition["cost"].clone()
    } else {
        zero_model_cost()
    };
    let mut model = object! {
        "id": id,
        "name": name,
        "api": api,
        "provider": provider,
        "baseUrl": DEFAULT_BASE_URL,
        "reasoning": definition["reasoning"].as_bool().unwrap_or(false),
        "input": input,
        "cost": cost,
        "contextWindow": definition["contextWindow"].as_u64().unwrap_or(DEFAULT_CONTEXT_WINDOW),
        "maxTokens": definition["maxTokens"].as_u64().unwrap_or(DEFAULT_MAX_TOKENS),
    };
    if definition["inputLimits"].is_object() {
        let limits = definition["inputLimits"].clone();
        model.insert("inputLimits", limits).ok();
    }
    model
}

pub(crate) struct FauxProvider {
    pub(crate) api: String,
    pub(crate) provider: String,
    pub(crate) models: Vec<Value>,
    min_token: usize,
    max_token: usize,
    tokens_per_second: Option<f64>,
    pending: VecDeque<FauxStep>,
    call_count: u64,
    prompt_cache: HashMap<String, String>,
}

impl FauxProvider {
    fn from_options(options: &Value, api: String) -> Self {
        let provider = options["provider"]
            .as_str()
            .unwrap_or(DEFAULT_PROVIDER)
            .to_owned();
        let definitions: Vec<Value> = if options["models"].is_array() {
            options["models"].members().cloned().collect()
        } else {
            vec![default_model_definition()]
        };
        let definitions = if definitions.is_empty() {
            vec![default_model_definition()]
        } else {
            definitions
        };
        let models = definitions
            .iter()
            .map(|definition| model_from_definition(definition, &api, &provider))
            .collect();
        let requested_min = options["tokenSize"]["min"]
            .as_u64()
            .unwrap_or(DEFAULT_MIN_TOKEN_SIZE);
        let requested_max = options["tokenSize"]["max"]
            .as_u64()
            .unwrap_or(DEFAULT_MAX_TOKEN_SIZE);
        let min_token = requested_min.min(requested_max).max(1) as usize;
        let max_token = requested_max.max(min_token as u64) as usize;
        Self {
            api,
            provider,
            models,
            min_token,
            max_token,
            tokens_per_second: options["tokensPerSecond"].as_f64(),
            pending: VecDeque::new(),
            call_count: 0,
            prompt_cache: HashMap::new(),
        }
    }

    fn resolve(
        &mut self,
        message: &Value,
        context: &Value,
        options: &Value,
        model_id: &str,
    ) -> FauxStream {
        let cloned = clone_message(message, &self.api, &self.provider, model_id);
        let message = with_usage_estimate(cloned, context, options, &mut self.prompt_cache);
        FauxStream::new(
            message,
            self.min_token,
            self.max_token,
            self.tokens_per_second,
        )
    }
}

struct Awaiting {
    api: String,
    context: Value,
    options: Value,
}

pub(crate) enum Begin {
    /// Pi holds a queued factory; the caller runs it and calls
    /// [`FauxRegistry::resolve_factory`].
    Factory {
        seq: u64,
        call_count: u64,
        factory_id: String,
    },
    Stream {
        stream: FauxStream,
        call_count: u64,
    },
}

pub(crate) enum FactoryResponse {
    Message(Value),
    Error(String),
}

#[derive(Default)]
pub(crate) struct FauxRegistry {
    providers: BTreeMap<String, FauxProvider>,
    awaiting: HashMap<u64, Awaiting>,
    next_seq: u64,
}

impl FauxRegistry {
    /// `registerFauxProvider`: the caller supplies the api id (Pi derives one
    /// from `Date.now()` + `Math.random()`), the registry derives the model
    /// catalog from it exactly like Pi does.
    pub(crate) fn register(&mut self, options: &Value, api: String) -> Value {
        let provider = FauxProvider::from_options(options, api.clone());
        let models = Value::Array(provider.models.clone());
        let provider_name = provider.provider.clone();
        self.providers.insert(api.clone(), provider);
        object! {
            "api": api,
            "provider": provider_name,
            "models": models,
            "callCount": 0,
        }
    }

    pub(crate) fn unregister(&mut self, api: &str) -> bool {
        self.providers.remove(api).is_some()
    }

    pub(crate) fn pending_count(&self, api: &str) -> Option<usize> {
        self.providers
            .get(api)
            .map(|provider| provider.pending.len())
    }

    pub(crate) fn set_responses(&mut self, api: &str, steps: Vec<FauxStep>) -> Option<usize> {
        let provider = self.providers.get_mut(api)?;
        provider.pending = steps.into();
        Some(provider.pending.len())
    }

    pub(crate) fn append_responses(&mut self, api: &str, steps: Vec<FauxStep>) -> Option<usize> {
        let provider = self.providers.get_mut(api)?;
        provider.pending.extend(steps);
        Some(provider.pending.len())
    }

    /// `fauxProvider.stream`: pop one queued step, bump the call counter, and
    /// either resolve the message immediately or hand a factory back.
    pub(crate) fn begin(
        &mut self,
        api: &str,
        model: &Value,
        context: &Value,
        options: &Value,
    ) -> Result<Begin, String> {
        let model_id = model["id"].as_str().unwrap_or(DEFAULT_MODEL_ID).to_owned();
        let provider = self
            .providers
            .get_mut(api)
            .ok_or_else(|| format!("No API provider registered for api: {api}"))?;
        let step = provider.pending.pop_front();
        provider.call_count += 1;
        let call_count = provider.call_count;
        match step {
            None => {
                let message = error_message(
                    NO_RESPONSE_MESSAGE,
                    &provider.api,
                    &provider.provider,
                    &model_id,
                );
                let message =
                    with_usage_estimate(message, context, options, &mut provider.prompt_cache);
                // Pi reports an exhausted queue with a lone terminal error, not
                // a `start` followed by an error.
                Ok(Begin::Stream {
                    stream: FauxStream::immediate_error(message),
                    call_count,
                })
            }
            Some(FauxStep::Message(message)) => {
                let stream = provider.resolve(&message, context, options, &model_id);
                Ok(Begin::Stream { stream, call_count })
            }
            Some(FauxStep::Factory(factory_id)) => {
                let seq = self.next_seq;
                self.next_seq += 1;
                self.awaiting.insert(
                    seq,
                    Awaiting {
                        api: api.to_owned(),
                        context: context.clone(),
                        options: options.clone(),
                    },
                );
                Ok(Begin::Factory {
                    seq,
                    call_count,
                    factory_id,
                })
            }
        }
    }

    /// `resolveResponse` for a factory step: a thrown factory becomes an
    /// assistant error message with the thrown text.
    pub(crate) fn resolve_factory(
        &mut self,
        seq: u64,
        response: FactoryResponse,
        model_id: &str,
    ) -> Option<FauxStream> {
        let awaiting = self.awaiting.remove(&seq)?;
        let provider = self.providers.get_mut(&awaiting.api)?;
        match response {
            FactoryResponse::Message(message) => {
                Some(provider.resolve(&message, &awaiting.context, &awaiting.options, model_id))
            }
            // Pi catches a throwing factory before `streamWithDeltas`, so the
            // stream carries a lone terminal error and no usage estimate.
            FactoryResponse::Error(text) => Some(FauxStream::immediate_error(error_message(
                &text,
                &provider.api,
                &provider.provider,
                model_id,
            ))),
        }
    }
}

/// Production bridge used by the extension host's `registerFauxProvider`.
///
/// The JavaScript facade owns the public registration object and the callback
/// queue (factories are JavaScript functions). Rust owns the observable
/// provider behavior: the registry error, call counts, prompt cache, usage
/// estimates, chunking, pacing and event order. A request is processed by
/// [`HostBridge::dispatch`]; the host serializes `next` through a worker so a
/// paced stream never blocks registry or abort traffic.
#[derive(Default)]
pub(crate) struct HostBridge {
    registry: Mutex<FauxRegistry>,
    streams: Mutex<HashMap<u64, Arc<Mutex<FauxStream>>>>,
    aborts: Mutex<HashMap<u64, Arc<AtomicBool>>>,
    next_stream: AtomicU64,
}

impl HostBridge {
    pub(crate) fn dispatch(&self, request: &Value) -> Value {
        let api = request["api"].as_str().unwrap_or_default();
        match request["op"].as_str().unwrap_or_default() {
            "register" => {
                let mut registry = self.registry.lock().unwrap();
                registry.register(&request["options"], api.to_owned())
            }
            "unregister" => {
                let removed = self.registry.lock().unwrap().unregister(api);
                if removed {
                    self.streams
                        .lock()
                        .unwrap()
                        .retain(|_, stream| stream.lock().unwrap().message()["api"] != api);
                }
                object! { "removed": removed }
            }
            "pending" => object! {
                "count": self.registry.lock().unwrap().pending_count(api).unwrap_or(0),
            },
            "set_responses" | "append_responses" => {
                let steps: Vec<FauxStep> = request["steps"]
                    .members()
                    .filter_map(FauxStep::from_json)
                    .collect();
                let appended = request["op"].as_str() == Some("append_responses");
                let count = if appended {
                    self.registry.lock().unwrap().append_responses(api, steps)
                } else {
                    self.registry.lock().unwrap().set_responses(api, steps)
                };
                match count {
                    Some(count) => object! { "count": count },
                    None => object! { "error": format!("unknown api: {api}") },
                }
            }
            "begin" => {
                let result = self.registry.lock().unwrap().begin(
                    api,
                    &request["model"],
                    &request["context"],
                    &request["options"],
                );
                match result {
                    Ok(Begin::Factory {
                        seq,
                        call_count,
                        factory_id,
                    }) => object! {
                        "kind": "factory",
                        "seq": seq,
                        "callCount": call_count,
                        "factoryId": factory_id,
                        "pending": self.registry.lock().unwrap().pending_count(api).unwrap_or(0),
                    },
                    Ok(Begin::Stream { stream, call_count }) => {
                        let seq = self.next_stream.fetch_add(1, Ordering::Relaxed);
                        let message = stream.message().clone();
                        let abort = stream.abort_handle();
                        self.streams
                            .lock()
                            .unwrap()
                            .insert(seq, Arc::new(Mutex::new(stream)));
                        self.aborts.lock().unwrap().insert(seq, abort);
                        object! {
                            "kind": "stream",
                            "seq": seq,
                            "callCount": call_count,
                            "pending": self.registry.lock().unwrap().pending_count(api).unwrap_or(0),
                            "message": message,
                        }
                    }
                    Err(message) => object! { "error": message },
                }
            }
            "resolve" => {
                let seq = request["seq"].as_u64().unwrap_or(0);
                let model_id = request["modelId"]
                    .as_str()
                    .unwrap_or(DEFAULT_MODEL_ID)
                    .to_owned();
                let response = if request["kind"].as_str() == Some("error") {
                    FactoryResponse::Error(
                        request["messageText"]
                            .as_str()
                            .unwrap_or_default()
                            .to_owned(),
                    )
                } else {
                    FactoryResponse::Message(request["message"].clone())
                };
                let stream = self
                    .registry
                    .lock()
                    .unwrap()
                    .resolve_factory(seq, response, &model_id);
                match stream {
                    Some(stream) => {
                        let seq = self.next_stream.fetch_add(1, Ordering::Relaxed);
                        let message = stream.message().clone();
                        let abort = stream.abort_handle();
                        self.streams
                            .lock()
                            .unwrap()
                            .insert(seq, Arc::new(Mutex::new(stream)));
                        self.aborts.lock().unwrap().insert(seq, abort);
                        object! { "seq": seq, "message": message }
                    }
                    None => object! { "error": format!("unknown factory seq: {seq}") },
                }
            }
            "next" => {
                let seq = request["seq"].as_u64().unwrap_or(0);
                let stream = self.streams.lock().unwrap().get(&seq).cloned();
                match stream {
                    Some(stream) => match stream.lock().unwrap().next_event() {
                        Some(event) => object! { "event": event },
                        None => object! { "done": true },
                    },
                    None => object! { "error": format!("unknown stream seq: {seq}") },
                }
            }
            "abort" => {
                let seq = request["seq"].as_u64().unwrap_or(0);
                if let Some(abort) = self.aborts.lock().unwrap().get(&seq) {
                    abort.store(true, Ordering::Release);
                }
                object! { "ok": true }
            }
            "release" => {
                let seq = request["seq"].as_u64().unwrap_or(0);
                self.streams.lock().unwrap().remove(&seq);
                self.aborts.lock().unwrap().remove(&seq);
                object! { "ok": true }
            }
            other => object! { "error": format!("unknown op: {other}") },
        }
    }
}

pub(crate) struct FauxStream {
    message: Value,
    partial: Value,
    blocks: Vec<Value>,
    min_token: usize,
    max_token: usize,
    tokens_per_second: Option<f64>,
    rng: u64,
    aborted: Arc<AtomicBool>,
    started: bool,
    index: usize,
    block_started: bool,
    chunks: Vec<String>,
    chunk_index: usize,
    pending_error: Option<Value>,
    finished: bool,
}

impl FauxStream {
    fn new(
        message: Value,
        min_token: usize,
        max_token: usize,
        tokens_per_second: Option<f64>,
    ) -> Self {
        let blocks = message["content"].members().cloned().collect();
        let mut partial = message.clone();
        if !partial.is_object() {
            partial = Value::new_object();
        }
        partial["content"] = array![];
        partial["stopReason"] = "pending".into();
        Self {
            message,
            partial,
            blocks,
            min_token,
            max_token,
            tokens_per_second,
            rng: 0x9e37_79b9_7f4a_7c15,
            aborted: Arc::new(AtomicBool::new(false)),
            started: false,
            index: 0,
            block_started: false,
            chunks: Vec::new(),
            chunk_index: 0,
            pending_error: None,
            finished: false,
        }
    }

    /// A stream that yields exactly one terminal error event (Pi's exhausted
    /// queue path, which never pushes `start`).
    fn immediate_error(message: Value) -> Self {
        let event = object! {
            "type": "error",
            "reason": "error",
            "error": message.clone(),
        };
        let mut stream = Self::new(message, 0, 0, None);
        stream.blocks.clear();
        stream.pending_error = Some(event);
        stream
    }

    pub(crate) fn message(&self) -> &Value {
        &self.message
    }

    /// Signal accepted while another thread is pacing this stream.
    pub(crate) fn abort_handle(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.aborted)
    }

    fn is_aborted(&self) -> bool {
        self.aborted.load(Ordering::Acquire)
    }

    fn block_type(&self) -> String {
        self.blocks
            .get(self.index)
            .and_then(|block| block["type"].as_str())
            .unwrap_or_default()
            .to_owned()
    }

    fn start_block(&mut self) {
        self.block_started = true;
        let block = self.blocks[self.index].clone();
        match block["type"].as_str() {
            Some("thinking") => {
                self.partial["content"]
                    .push(object! { "type": "thinking", "thinking": "" })
                    .ok();
                self.chunks = split_by_token_size(
                    block["thinking"].as_str().unwrap_or_default(),
                    self.min_token,
                    self.max_token,
                    &mut self.rng,
                );
            }
            Some("toolCall") => {
                self.partial["content"]
                    .push(object! {
                        "type": "toolCall",
                        "id": block["id"].as_str().unwrap_or_default(),
                        "name": block["name"].as_str().unwrap_or_default(),
                        "arguments": Value::new_object(),
                    })
                    .ok();
                self.chunks = split_by_token_size(
                    &block["arguments"].dump(),
                    self.min_token,
                    self.max_token,
                    &mut self.rng,
                );
            }
            _ => {
                self.partial["content"]
                    .push(object! { "type": "text", "text": "" })
                    .ok();
                self.chunks = split_by_token_size(
                    block["text"].as_str().unwrap_or_default(),
                    self.min_token,
                    self.max_token,
                    &mut self.rng,
                );
            }
        }
        self.chunk_index = 0;
    }

    /// Pi names tool-call events `toolcall_*`, not `toolCall_*`.
    fn event_kind(&self) -> &'static str {
        match self.block_type().as_str() {
            "thinking" => "thinking",
            "toolCall" => "toolcall",
            _ => "text",
        }
    }

    fn start_event(&self) -> Value {
        object! {
            "type": format!("{}_start", self.event_kind()),
            "contentIndex": self.index,
            "partial": self.partial.clone(),
        }
    }

    fn delta_event(&mut self, chunk: &str) -> Value {
        let kind = self.block_type();
        if kind != "toolCall" {
            let field = if kind == "thinking" {
                "thinking"
            } else {
                "text"
            };
            let accumulated = self.partial["content"][self.index][field]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            self.partial["content"][self.index][field] = (accumulated + chunk).into();
        }
        object! {
            "type": format!("{}_delta", self.event_kind()),
            "contentIndex": self.index,
            "delta": chunk,
            "partial": self.partial.clone(),
        }
    }

    fn end_block(&mut self) -> Value {
        let block = self.blocks[self.index].clone();
        let kind = self.event_kind();
        match kind {
            "toolcall" => {
                let arguments = block["arguments"].clone();
                self.partial["content"][self.index]["arguments"] = arguments;
                object! {
                    "type": "toolcall_end",
                    "contentIndex": self.index,
                    "toolCall": block,
                    "partial": self.partial.clone(),
                }
            }
            "thinking" => object! {
                "type": "thinking_end",
                "contentIndex": self.index,
                "content": block["thinking"].as_str().unwrap_or_default(),
                "partial": self.partial.clone(),
            },
            _ => object! {
                "type": "text_end",
                "contentIndex": self.index,
                "content": block["text"].as_str().unwrap_or_default(),
                "partial": self.partial.clone(),
            },
        }
    }

    fn finish_abort(&mut self) -> Value {
        self.finished = true;
        object! {
            "type": "error",
            "reason": "aborted",
            "error": aborted_message(&self.partial),
        }
    }

    fn finish_end(&mut self) -> Value {
        self.finished = true;
        match self.message["stopReason"].as_str() {
            Some("pending") | None => object! {
                "type": "error",
                "reason": "error",
                "error": error_message(
                    NO_STOP_REASON_MESSAGE,
                    self.message["api"].as_str().unwrap_or(DEFAULT_API),
                    self.message["provider"].as_str().unwrap_or(DEFAULT_PROVIDER),
                    self.message["model"].as_str().unwrap_or(DEFAULT_MODEL_ID),
                ),
            },
            Some(reason @ ("error" | "aborted")) => object! {
                "type": "error",
                "reason": reason,
                "error": self.message.clone(),
            },
            Some(reason) => object! {
                "type": "done",
                "reason": reason,
                "message": self.message.clone(),
            },
        }
    }

    /// One step of `streamWithDeltas`, mirroring Pi's generator exactly:
    /// `start`, then per content block `*_start`, one `*_delta` per chunk, and
    /// `*_end`, then `done` (or a terminal `error`).
    pub(crate) fn next_event(&mut self) -> Option<Value> {
        if self.finished {
            return None;
        }
        if let Some(event) = self.pending_error.take() {
            self.finished = true;
            return Some(event);
        }
        if !self.started {
            self.started = true;
            if self.is_aborted() {
                return Some(self.finish_abort());
            }
            return Some(object! {
                "type": "start",
                "partial": self.partial.clone(),
            });
        }
        if self.index >= self.blocks.len() {
            return Some(self.finish_end());
        }
        if !self.block_started {
            if self.is_aborted() {
                return Some(self.finish_abort());
            }
            self.start_block();
            return Some(self.start_event());
        }
        if self.chunk_index < self.chunks.len() {
            let chunk = self.chunks[self.chunk_index].clone();
            if let Some(tokens_per_second) = self.tokens_per_second.filter(|rate| *rate > 0.0) {
                let delay_ms = estimate_tokens(&chunk) as f64 / tokens_per_second * 1000.0;
                if delay_ms > 0.0 {
                    std::thread::sleep(std::time::Duration::from_secs_f64(delay_ms / 1000.0));
                }
            }
            if self.is_aborted() {
                return Some(self.finish_abort());
            }
            self.chunk_index += 1;
            return Some(self.delta_event(&chunk));
        }
        let event = self.end_block();
        self.index += 1;
        self.block_started = false;
        self.chunks.clear();
        self.chunk_index = 0;
        Some(event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serialize_context_matches_pinned_layout() {
        let context = object! {
            "messages": array![
                object! { "role": "system", "content": "sys", "toolsAdded": array![object! { "name": "read" }] },
                object! { "role": "user", "content": "hello" },
                object! {
                    "role": "assistant",
                    "content": array![
                        object! { "type": "thinking", "thinking": "hmm" },
                        object! { "type": "toolCall", "id": "t", "name": "read", "arguments": object! { "path": "a" } },
                    ],
                },
                object! { "role": "toolResult", "toolName": "read", "content": array![object! { "type": "text", "text": "ok" }] },
            ],
        };
        assert_eq!(
            serialize_context(&context),
            "system:sys\ntool+:{\"name\":\"read\"}\n\nuser:hello\n\nassistant:hmm\nread:{\"path\":\"a\"}\n\ntoolResult:read\nok"
        );
    }

    #[test]
    fn usage_estimate_matches_ceil_four() {
        let context = object! { "messages": array![object! { "role": "user", "content": "1234" }] };
        let message = object! { "role": "assistant", "content": array![object! { "type": "text", "text": "12345" }] };
        let usage =
            with_usage_estimate(message, &context, &Value::new_object(), &mut HashMap::new());
        assert_eq!(usage["usage"]["input"].as_u64(), Some(3));
        assert_eq!(usage["usage"]["output"].as_u64(), Some(2));
        assert_eq!(usage["usage"]["totalTokens"].as_u64(), Some(5));
    }
}
