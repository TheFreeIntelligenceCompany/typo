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
//! Scope: this port covers the pinned suite plus the deferred-response API
//! (`fetchDeferred`/`cancelDeferred`, `options.deferred`). The JavaScript
//! facade owns the public queue and factory callbacks; Rust owns usage and
//! prompt-cache estimates, UTF-16 chunking, pacing and event order. The facade
//! draws chunk sizes with the host's `Math.random` (as Pi does) and passes the
//! resulting UTF-16 chunk lengths down, so a stubbed `Math.random` reproduces
//! Pi's exact partition. A stream without a plan (direct `HostBridge` users)
//! seeds a per-stream PRNG from OS entropy instead of a constant.
use json::{JsonValue as Value, array, object};
use std::collections::HashMap;
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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

/// xorshift64*, used only for streams that arrive without a JS chunk plan.
///
/// Pi calls `Math.random` once per chunk. The facade mirrors that and sends the
/// resulting token sizes, which keeps a stubbed `Math.random` deterministic
/// across hosts. Direct `HostBridge` callers have no JS plan, so each stream
/// seeds this PRNG from OS entropy: fresh random chunks like Pi, never a
/// constant partition.
fn next_random(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    x.wrapping_mul(0x2545_f491_4f6c_dd1d)
}

fn fresh_seed() -> u64 {
    static FALLBACK: AtomicU64 = AtomicU64::new(0);
    let mut bytes = [0u8; 8];
    if getrandom::getrandom(&mut bytes).is_ok() {
        let seed = u64::from_le_bytes(bytes);
        if seed != 0 {
            return seed;
        }
    }
    // Keep same-millisecond fallback streams distinct if entropy is unavailable.
    let counter = FALLBACK.fetch_add(1, Ordering::Relaxed);
    now_ms() ^ counter.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x2545_f491_4f6c_dd1d
}

/// `splitStringByTokenSize`, with the JS character counts injected when the
/// facade supplied them. `plan` holds one UTF-16 length per chunk; a stream
/// that runs past the plan (or has none) draws fresh token sizes from `rng`.
fn split_by_token_size(
    text: &str,
    min_token: usize,
    max_token: usize,
    plan: Option<&[usize]>,
    rng: &mut u64,
) -> Vec<Vec<u16>> {
    // Pi measures and slices JavaScript strings in UTF-16 code units, including
    // lone surrogates. Keep the same unit vectors until an event is encoded.
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.is_empty() {
        // `chunks.length > 0 ? chunks : [""]` in Pi.
        return vec![Vec::new()];
    }
    let span = (max_token - min_token + 1) as u64;
    let mut chunks = Vec::new();
    let mut index: usize = 0;
    let mut step = 0;
    while index < units.len() {
        let char_size = plan
            .and_then(|sizes| sizes.get(step))
            .copied()
            .unwrap_or_else(|| {
                let token_size = min_token + (next_random(rng) % span) as usize;
                // `Math.max(1, tokenSize * 4)`.
                token_size.saturating_mul(4).max(1)
            });
        step += 1;
        let end = index.saturating_add(char_size.max(1)).min(units.len());
        chunks.push(units[index..end].to_vec());
        index = end;
    }
    chunks
}

/// Encode a JavaScript string as JSON. A slice can end in the middle of a
/// surrogate pair; the `json` crate only accepts valid UTF-8, so carry those
/// code units in a marker the host expands back with `String.fromCharCode`.
fn utf16_value(units: &[u16]) -> Value {
    match String::from_utf16(units) {
        Ok(text) => text.into(),
        Err(_) => object! {
            "$piFauxUtf16": Value::Array(units.iter().map(|unit| (*unit as u64).into()).collect()),
        },
    }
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

fn deferred_message(model: &Value, handle: &Value) -> Value {
    object! {
        "role": "assistant",
        "content": array![],
        "api": model["api"].as_str().unwrap_or(DEFAULT_API),
        "provider": model["provider"].as_str().unwrap_or(DEFAULT_PROVIDER),
        "model": model["id"].as_str().unwrap_or(DEFAULT_MODEL_ID),
        "usage": default_usage(),
        "stopReason": "deferred",
        "deferred": handle.clone(),
        "timestamp": now_ms(),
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
        let min_token =
            usize::try_from(requested_min.min(requested_max).max(1)).unwrap_or(usize::MAX);
        let max_token = usize::try_from(requested_max)
            .unwrap_or(usize::MAX)
            .max(min_token);
        Self {
            api,
            provider,
            models,
            min_token,
            max_token,
            tokens_per_second: options["tokensPerSecond"].as_f64(),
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

#[derive(Default)]
pub(crate) struct FauxRegistry {
    providers: HashMap<String, FauxProvider>,
}

impl FauxRegistry {
    /// `registerFauxProvider`: the caller supplies the registration identity
    /// and api id (Pi derives the latter from `Date.now()` + `Math.random()`).
    /// Provider state is keyed by registration identity, not api, so a newer
    /// registration that replaces the same api does not share or destroy the
    /// older registration's captured state.
    pub(crate) fn register(&mut self, registration: &str, options: &Value, api: String) -> Value {
        let provider = FauxProvider::from_options(options, api.clone());
        let models = Value::Array(provider.models.clone());
        let provider_name = provider.provider.clone();
        self.providers.insert(registration.to_owned(), provider);
        object! {
            "api": api,
            "provider": provider_name,
            "models": models,
        }
    }

    pub(crate) fn unregister(&mut self, registration: &str) -> bool {
        self.providers.remove(registration).is_some()
    }

    /// Start a stream from a step already reserved synchronously by the
    /// JavaScript facade. The facade owns queue order, factory callbacks and
    /// `state.callCount`; this method owns provider resolution and streaming.
    pub(crate) fn start(
        &mut self,
        registration: &str,
        request: &Value,
    ) -> Result<FauxStream, String> {
        let provider = self.providers.get_mut(registration).ok_or_else(|| {
            format!("No API provider registered for registration: {registration}")
        })?;
        let model = &request["model"];
        let model_id = model["id"].as_str().unwrap_or(DEFAULT_MODEL_ID).to_owned();
        match request["kind"].as_str().unwrap_or_default() {
            "message" => {
                let message = request["message"].clone();
                if request["estimate"].as_bool().unwrap_or(true) {
                    Ok(provider.resolve(
                        &message,
                        &request["context"],
                        &request["options"],
                        &model_id,
                    ))
                } else {
                    // A deferred response is finalized exactly once on its
                    // first fetch; later fetches replay that finalized message.
                    Ok(FauxStream::new(
                        message,
                        provider.min_token,
                        provider.max_token,
                        provider.tokens_per_second,
                    ))
                }
            }
            "exhausted" => {
                let message = error_message(
                    NO_RESPONSE_MESSAGE,
                    &provider.api,
                    &provider.provider,
                    &model_id,
                );
                let message = with_usage_estimate(
                    message,
                    &request["context"],
                    &request["options"],
                    &mut provider.prompt_cache,
                );
                // Pi reports an exhausted queue with a lone terminal error, not
                // a `start` followed by an error.
                Ok(FauxStream::immediate_error(message))
            }
            // A factory that throws synchronously before the initial stream is
            // started also produces a lone terminal error, without a usage
            // estimate.
            "factory_error" => Ok(FauxStream::immediate_error(error_message(
                request["messageText"].as_str().unwrap_or_default(),
                &provider.api,
                &provider.provider,
                &model_id,
            ))),
            // A deferred factory resolves inside `fetchDeferred`, where Pi
            // streams the resulting error message (start, then error).
            "factory_error_stream" => Ok(FauxStream::new(
                error_message(
                    request["messageText"].as_str().unwrap_or_default(),
                    &provider.api,
                    &provider.provider,
                    &model_id,
                ),
                provider.min_token,
                provider.max_token,
                provider.tokens_per_second,
            )),
            "deferred" => Ok(FauxStream::new(
                deferred_message(model, &request["handle"]),
                provider.min_token,
                provider.max_token,
                provider.tokens_per_second,
            )),
            other => Err(format!("unknown faux start kind: {other}")),
        }
    }
}

/// Abort signal plus a condition variable, so a paced worker wakes immediately
/// when the host aborts instead of sleeping out the current token delay.
#[derive(Default)]
pub(crate) struct StreamControl {
    aborted: AtomicBool,
    gate: Mutex<()>,
    wake: Condvar,
}

impl StreamControl {
    fn abort(&self) {
        let _guard = self.gate.lock().unwrap();
        self.aborted.store(true, Ordering::Release);
        self.wake.notify_all();
    }

    fn is_aborted(&self) -> bool {
        self.aborted.load(Ordering::Acquire)
    }

    fn wait(&self, duration: Duration) {
        if self.is_aborted() {
            return;
        }
        let guard = self.gate.lock().unwrap();
        if self.is_aborted() {
            return;
        }
        let _ = self.wake.wait_timeout(guard, duration);
    }
}

/// Production bridge used by the extension host's `registerFauxProvider`.
///
/// The JavaScript facade owns the public registration object, the response
/// queue and factory callbacks. Rust owns the observable provider behavior:
/// prompt cache, usage estimates, UTF-16 chunking, pacing and event order. The
/// host processes `next` directly for unpaced streams and through one worker
/// per paced stream, so a token delay never blocks abort or other traffic.
#[derive(Default)]
pub(crate) struct HostBridge {
    registry: Mutex<FauxRegistry>,
    streams: Mutex<HashMap<u64, Arc<Mutex<FauxStream>>>>,
    aborts: Mutex<HashMap<u64, Arc<StreamControl>>>,
    next_stream: AtomicU64,
}

impl HostBridge {
    pub(crate) fn dispatch(&self, request: &Value) -> Value {
        let registration = request["registration"].as_str().unwrap_or_default();
        match request["op"].as_str().unwrap_or_default() {
            "register" => {
                let api = request["api"].as_str().unwrap_or(DEFAULT_API);
                let mut registry = self.registry.lock().unwrap();
                registry.register(registration, &request["options"], api.to_owned())
            }
            "unregister" => {
                let removed = self.registry.lock().unwrap().unregister(registration);
                // In-flight streams keep their own provider state and remain
                // readable after unregister, matching Pi's stream objects.
                object! { "removed": removed }
            }
            "start" => {
                let result = self.registry.lock().unwrap().start(registration, request);
                match result {
                    Ok(stream) => {
                        let seq = self.next_stream.fetch_add(1, Ordering::Relaxed);
                        let message = stream.message().clone();
                        let paced = stream.is_paced();
                        let control = stream.abort_handle();
                        self.streams
                            .lock()
                            .unwrap()
                            .insert(seq, Arc::new(Mutex::new(stream)));
                        self.aborts.lock().unwrap().insert(seq, control);
                        object! {
                            "seq": seq,
                            "message": message,
                            "paced": paced,
                        }
                    }
                    Err(message) => object! { "error": message },
                }
            }
            "next" => {
                let seq = request["seq"].as_u64().unwrap_or(0);
                let stream = self.streams.lock().unwrap().get(&seq).cloned();
                match stream {
                    Some(stream) => {
                        let sizes: Vec<_> = request["chunks"]
                            .members()
                            .filter_map(|size| usize::try_from(size.as_u64()?).ok())
                            .collect();
                        match stream.lock().unwrap().next_event(&sizes) {
                            Some(event) => object! { "event": event },
                            None => object! { "done": true },
                        }
                    }
                    None => object! { "error": format!("unknown stream seq: {seq}") },
                }
            }
            "abort" => {
                let seq = request["seq"].as_u64().unwrap_or(0);
                if let Some(control) = self.aborts.lock().unwrap().get(&seq) {
                    control.abort();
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
    block_headers: Vec<Value>,
    block_units: Vec<Vec<u16>>,
    min_token: usize,
    max_token: usize,
    tokens_per_second: Option<f64>,
    rng: u64,
    control: Arc<StreamControl>,
    started: bool,
    index: usize,
    block_started: bool,
    chunks: Vec<Vec<u16>>,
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
            block_headers: Vec::new(),
            block_units: Vec::new(),
            min_token,
            max_token,
            tokens_per_second,
            rng: fresh_seed(),
            control: Arc::new(StreamControl::default()),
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
    /// queue and pre-start factory error paths, which never push `start`).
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

    pub(crate) fn is_paced(&self) -> bool {
        self.tokens_per_second.is_some_and(|rate| rate > 0.0) && !self.blocks.is_empty()
    }

    /// Signal accepted while another thread is pacing this stream.
    pub(crate) fn abort_handle(&self) -> Arc<StreamControl> {
        Arc::clone(&self.control)
    }

    fn is_aborted(&self) -> bool {
        self.control.is_aborted()
    }

    fn block_type(&self) -> String {
        self.blocks
            .get(self.index)
            .and_then(|block| block["type"].as_str())
            .unwrap_or_default()
            .to_owned()
    }

    fn partial_value(&self) -> Value {
        let mut content = Vec::new();
        for (index, header) in self.block_headers.iter().enumerate() {
            let mut block = header.clone();
            match block["type"].as_str() {
                Some("thinking") => {
                    block["thinking"] = utf16_value(&self.block_units[index]);
                }
                Some("text") => {
                    block["text"] = utf16_value(&self.block_units[index]);
                }
                _ => {}
            }
            content.push(block);
        }
        let mut partial = self.partial.clone();
        partial["content"] = Value::Array(content);
        partial
    }

    fn start_block(&mut self) {
        self.block_started = true;
        let block = self.blocks[self.index].clone();
        let header = match block["type"].as_str() {
            Some("thinking") => object! { "type": "thinking", "thinking": "" },
            Some("toolCall") => object! {
                "type": "toolCall", "id": block["id"].clone(),
                "name": block["name"].clone(), "arguments": Value::new_object(),
            },
            _ => object! { "type": "text", "text": "" },
        };
        self.block_headers.push(header);
        self.block_units.push(Vec::new());
    }

    fn prepare_chunks(&mut self, sizes: &[usize]) {
        let block = &self.blocks[self.index];
        let arguments;
        let text = match block["type"].as_str() {
            Some("thinking") => block["thinking"].as_str().unwrap_or_default(),
            Some("toolCall") => {
                arguments = block["arguments"].dump();
                &arguments
            }
            _ => block["text"].as_str().unwrap_or_default(),
        };
        self.chunks = split_by_token_size(
            text,
            self.min_token,
            self.max_token,
            Some(sizes),
            &mut self.rng,
        );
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
            "partial": self.partial_value(),
        }
    }

    fn delta_event(&mut self, chunk: &[u16]) -> Value {
        let kind = self.block_type();
        if kind != "toolCall" {
            self.block_units[self.index].extend_from_slice(chunk);
        }
        object! {
            "type": format!("{}_delta", self.event_kind()),
            "contentIndex": self.index,
            "delta": utf16_value(chunk),
            "partial": self.partial_value(),
        }
    }

    fn end_block(&mut self) -> Value {
        let block = self.blocks[self.index].clone();
        let kind = self.event_kind();
        match kind {
            "toolcall" => {
                let arguments = block["arguments"].clone();
                self.block_headers[self.index]["arguments"] = arguments;
                object! {
                    "type": "toolcall_end",
                    "contentIndex": self.index,
                    "toolCall": block,
                    "partial": self.partial_value(),
                }
            }
            "thinking" => object! {
                "type": "thinking_end",
                "contentIndex": self.index,
                "content": block["thinking"].as_str().unwrap_or_default(),
                "partial": self.partial_value(),
            },
            _ => object! {
                "type": "text_end",
                "contentIndex": self.index,
                "content": block["text"].as_str().unwrap_or_default(),
                "partial": self.partial_value(),
            },
        }
    }

    fn finish_abort(&mut self) -> Value {
        self.finished = true;
        object! {
            "type": "error",
            "reason": "aborted",
            "cancelledBySignal": true,
            "error": aborted_message(&self.partial_value()),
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
    pub(crate) fn next_event(&mut self, sizes: &[usize]) -> Option<Value> {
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
                "partial": self.partial_value(),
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
        if self.chunks.is_empty() {
            self.prepare_chunks(sizes);
        }
        if self.chunk_index < self.chunks.len() {
            let chunk = self.chunks[self.chunk_index].clone();
            if let Some(tokens_per_second) = self.tokens_per_second.filter(|rate| *rate > 0.0) {
                let tokens = chunk.len().div_ceil(4);
                let delay_ms = tokens as f64 / tokens_per_second * 1000.0;
                if delay_ms > 0.0 {
                    self.control
                        .wait(Duration::from_secs_f64(delay_ms / 1000.0));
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

    #[test]
    fn token_chunks_use_javascript_utf16_units() {
        let mut rng = 1;
        let chunks = split_by_token_size("abcdefg\u{1F600}hijklmnop", 1, 1, None, &mut rng);
        assert_eq!(chunks.len(), 5);
        assert_eq!(chunks[0], "abcd".encode_utf16().collect::<Vec<_>>());
        let mut expected = "efg".encode_utf16().collect::<Vec<_>>();
        expected.push(0xd83d);
        assert_eq!(chunks[1], expected);
        let mut expected = vec![0xde00];
        expected.extend("hij".encode_utf16());
        assert_eq!(chunks[2], expected);
        assert_eq!(chunks[4], "op".encode_utf16().collect::<Vec<_>>());
        assert!(utf16_value(&chunks[1])["$piFauxUtf16"].is_array());
    }

    #[test]
    fn injected_chunk_plan_controls_javascript_slicing_and_bounds() {
        // JS draws token sizes and converts them to UTF-16 chunk lengths; the
        // facade sends those lengths so Rust slices exactly the same units.
        let lengths = |chunks: &[Vec<u16>]| chunks.iter().map(Vec::len).collect::<Vec<_>>();
        let plan = [4usize, 4, 12, 4, 8];
        let mut rng = 1;
        let sizes = lengths(&split_by_token_size(
            &"a".repeat(61),
            1,
            3,
            Some(&plan),
            &mut rng,
        ));
        assert_eq!(sizes[..5], [4, 4, 12, 4, 8]);
        assert_eq!(sizes.iter().sum::<usize>(), 61);
        // Once the plan runs out, fresh token draws stay within min..=max; only
        // the final chunk can be shorter than four units.
        assert!(
            sizes[5..sizes.len() - 1]
                .iter()
                .all(|len| (4..=12).contains(len))
        );
        assert!((1..=12).contains(sizes.last().unwrap()));
        let sizes = lengths(&split_by_token_size(
            &"a".repeat(40),
            1,
            2,
            Some(&plan),
            &mut rng,
        ));
        assert_eq!(sizes[..5], [4, 4, 12, 4, 8]);
        assert_eq!(sizes.iter().sum::<usize>(), 40);
        assert!(
            sizes[5..sizes.len() - 1]
                .iter()
                .all(|len| (4..=8).contains(len))
        );
        assert!((1..=8).contains(sizes.last().unwrap()));
    }

    #[test]
    fn empty_text_still_emits_one_empty_chunk() {
        let mut rng = 1;
        let chunks = split_by_token_size("", 1, 3, Some(&[]), &mut rng);
        assert_eq!(chunks, vec![Vec::<u16>::new()]);
    }

    #[test]
    fn unplanned_streams_seed_fresh_random_chunks() {
        // Two streams with no injected plan must not share a constant seed.
        let mut chunks = Vec::new();
        for _ in 0..8 {
            let mut stream = FauxStream::new(
                object! {
                    "role": "assistant",
                    "content": array![object! { "type": "text", "text": "a".repeat(240) }],
                    "stopReason": "stop",
                },
                1,
                5,
                None,
            );
            stream.start_block();
            stream.prepare_chunks(&[]);
            chunks.push(stream.chunks.iter().map(Vec::len).collect::<Vec<_>>());
        }
        assert!(
            chunks
                .iter()
                .all(|sizes| sizes.iter().sum::<usize>() == 240)
        );
        assert!(
            chunks
                .iter()
                .all(|sizes| sizes.iter().all(|size| (1..=20).contains(size)))
        );
        assert!(chunks.windows(2).any(|pair| pair[0] != pair[1]));
    }

    #[test]
    fn concurrent_streams_keep_independent_plans_and_state() {
        let plans = [vec![4, 4, 4, 4], vec![8, 8]];
        let mut streams: Vec<FauxStream> = plans
            .iter()
            .map(|_| {
                FauxStream::new(
                    object! {
                        "role": "assistant",
                        "content": array![object! { "type": "text", "text": "abcdefghijklmnop" }],
                        "stopReason": "stop",
                    },
                    1,
                    3,
                    None,
                )
            })
            .collect();
        // Interleave reads across both streams; each keeps its own partition.
        let mut first = Vec::new();
        let mut second = Vec::new();
        loop {
            let left = streams[0].next_event(&plans[0]);
            let right = streams[1].next_event(&plans[1]);
            if let Some(event) = &left {
                if event["type"].as_str() == Some("text_delta") {
                    first.push(js_len(event["delta"].as_str().unwrap_or_default()));
                }
            }
            if let Some(event) = &right {
                if event["type"].as_str() == Some("text_delta") {
                    second.push(js_len(event["delta"].as_str().unwrap_or_default()));
                }
            }
            if left.is_none() && right.is_none() {
                break;
            }
        }
        assert_eq!(first, [4, 4, 4, 4]);
        assert_eq!(second, [8, 8]);
    }

    #[test]
    fn released_streams_leave_no_records() {
        let bridge = HostBridge::default();
        bridge.dispatch(&object! {
            "op": "register",
            "registration": "reg-1",
            "api": "faux-test",
            "options": object! { "tokensPerSecond": 0 },
        });
        let started = bridge.dispatch(&object! {
            "op": "start",
            "registration": "reg-1",
            "kind": "message",
            "model": object! { "id": "faux-1", "api": "faux-test", "provider": "faux" },
            "context": object! { "messages": array![] },
            "options": object! {},
            "message": object! {
                "role": "assistant",
                "content": array![object! { "type": "text", "text": "x" }],
                "stopReason": "stop",
            },
        });
        let seq = started["seq"].as_u64().unwrap();
        assert_eq!(bridge.streams.lock().unwrap().len(), 1);
        assert_eq!(bridge.aborts.lock().unwrap().len(), 1);
        bridge.dispatch(&object! { "op": "release", "seq": seq });
        assert!(bridge.streams.lock().unwrap().is_empty());
        assert!(bridge.aborts.lock().unwrap().is_empty());
    }

    #[test]
    fn registrations_are_keyed_by_identity_not_api() {
        let bridge = HostBridge::default();
        for registration in ["reg-old", "reg-new"] {
            bridge.dispatch(&object! {
                "op": "register",
                "registration": registration,
                "api": "faux-shared",
                "options": object! { "tokensPerSecond": 0 },
            });
        }
        let unregistered = bridge.dispatch(&object! {
            "op": "unregister",
            "registration": "reg-old",
        });
        assert_eq!(unregistered["removed"].as_bool(), Some(true));
        let start = |registration: &str| {
            bridge.dispatch(&object! {
                "op": "start",
                "registration": registration,
                "kind": "message",
                "model": object! { "id": "faux-1", "api": "faux-shared", "provider": "faux" },
                "context": object! { "messages": array![] },
                "options": object! {},
                "message": object! {
                    "role": "assistant",
                    "content": array![object! { "type": "text", "text": "x" }],
                    "stopReason": "stop",
                },
            })
        };
        assert!(start("reg-new").has_key("seq"));
        assert!(start("reg-old").has_key("error"));
    }
}
