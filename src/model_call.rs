//! Resolve guest model references against host metadata and execute a nested request.
use crate::{
    Error, classifier,
    connection::Connection,
    events::Events,
    extensions::{HookError, ModelHooks},
    image_generation,
    provider::{self, Cancellation, classifier_http::server_delay},
};
use json::{JsonValue as Value, object};
use std::{io::Read, time::Duration};

pub struct Request {
    model: Value,
    body: Value,
    classifier: bool,
    temperature: f64,
    retries: u32,
    timeout_ms: Option<u64>,
    max_retry_delay: u64,
    providers: crate::catalog::ProviderRegistrations,
    sdk_options: Option<Value>,
}

pub(crate) fn failed_operation(name: &str, model: &Value, error: &str, aborted: bool) -> Value {
    let mut result = object! {
        api:model["api"].clone(),provider:model["provider"].clone(),model:model["id"].clone(),
        timestamp:crate::session::millis(),stopReason:if aborted {"aborted"} else {"error"},
        errorMessage:error
    };
    if name == "models.classify" {
        result["answers"] = Value::new_object();
    } else {
        result["output"] = Value::new_array();
    }
    result
}

impl Request {
    pub fn prepare(
        name: &str,
        args: &Value,
        providers: &crate::catalog::ProviderRegistrations,
    ) -> Result<Self, Error> {
        let (classifier, kind) = match name {
            "models.classify" => (true, "classifier"),
            "models.generateImages" => (false, "image"),
            _ => return Err(format!("Unknown model operation \"{name}\"").into()),
        };
        let article = if classifier { "a" } else { "an" };
        let hint = format!("List {kind} models with models.getAvailableOfType(\"{kind}\").");
        let (Some(provider), Some(id)) = (args[0]["provider"].as_str(), args[0]["id"].as_str())
        else {
            return Err(format!(
                "{name}() expects {article} {kind} model as its first argument. {hint}"
            )
            .into());
        };
        let model =
            crate::catalog::script_models(kind, Some(provider), Some(id), false, providers)?
                .pop()
                .ok_or_else(|| format!("Unknown {kind} model \"{provider}/{id}\". {hint}"))?;
        Self::from_model(classifier, model, args, providers.clone(), None)
    }

    /// The JS package SDK passes a fully resolved model and authentication.
    /// Code Mode resolves its model reference against the host catalog in prepare().
    pub(crate) fn from_sdk_provider(name: &str, args: &Value) -> Result<Self, Error> {
        let model = &args[0];
        let provider = model["provider"].as_str().ok_or("Missing provider")?;
        let key = args[2]["apiKey"].as_str().unwrap_or_default();
        if key.is_empty() && model["api"] != "llama-cpp-classify" {
            return Err(format!("No API key for provider: {provider}").into());
        }
        Self::from_model(
            name == "models.classify",
            model.clone(),
            args,
            Default::default(),
            Some(args[2].clone()),
        )
    }

    fn from_model(
        classifier: bool,
        model: Value,
        args: &Value,
        providers: crate::catalog::ProviderRegistrations,
        sdk_options: Option<Value>,
    ) -> Result<Self, Error> {
        let body = if classifier {
            classifier::payload(&model, &args[1])?
        } else {
            image_generation::payload(&model, &args[1])?
        };
        Ok(Self {
            model,
            body,
            classifier,
            temperature: args[2]["temperature"].as_f64().unwrap_or(1.),
            timeout_ms: args[2]["timeoutMs"].as_u64(),
            retries: args[2]["maxRetries"]
                .as_u32()
                .unwrap_or(if classifier { 2 } else { 0 }),
            max_retry_delay: args[2]["maxRetryDelayMs"].as_u64().unwrap_or(60000),
            providers,
            sdk_options,
        })
    }

    pub fn reference(&self) -> String {
        format!("{}/{}", self.model["provider"], self.model["id"])
    }

    pub fn execute(&self, cancel: &Cancellation, hooks: Option<&ModelHooks>) -> Value {
        let mut result = object! {api:self.model["api"].clone(),provider:self.model["provider"].clone(),model:self.model["id"].clone(),timestamp:crate::session::millis(),stopReason:"stop"};
        if self.classifier {
            result["answers"] = Value::new_object()
        } else {
            result["output"] = Value::new_array()
        }
        let connection = match &self.sdk_options {
            Some(options) => Connection::sdk_model(&self.model, &self.providers, options),
            None => Connection::catalog_model(&self.model, &self.providers),
        };
        let outcome = connection.and_then(|mut connection| {
            if let Some(ms) = self.timeout_ms {
                connection.http_timeouts.provider = Some(ms);
            }
            let hooks = hooks.filter(|hooks| hooks.has_any());
            if self.model["api"] == "llama-cpp-classify" {
                let base = connection.url.trim_end_matches('/');
                let root = base.strip_suffix("/v1").unwrap_or(base).to_owned();
                result["answers"] = classifier::llama::classify(
                    &root,
                    &connection.model,
                    &self.body,
                    self.temperature,
                    |path, payload, observe| {
                        if let Some(hooks) = hooks {
                            hook_post_json(
                                hooks,
                                &connection,
                                &format!("{root}/{path}"),
                                &self.model,
                                payload,
                                HookApi::Llama,
                                cancel,
                                self.retries,
                                self.max_retry_delay,
                                self.timeout_ms,
                                observe,
                                observe,
                            )
                        } else {
                            provider::classifier_http::post(
                                &connection,
                                &format!("{root}/{path}"),
                                payload,
                                cancel,
                                self.retries,
                                self.max_retry_delay,
                            )
                        }
                    },
                )?;
                return Ok(());
            }
            if let Some(hooks) = hooks {
                let api = if self.classifier {
                    if self.model["api"] == "cloudflare-workers-ai-system-one" {
                        HookApi::Cloudflare
                    } else {
                        HookApi::SystemOne
                    }
                } else {
                    HookApi::Image
                };
                if self.classifier && hooks.has_payload() {
                    // System One and Cloudflare call onPayload once before the
                    // retry loop. llama.cpp does it per completion request.
                    let payload = hook_payload(hooks, &self.body, &self.model, cancel)?;
                    let response = hook_post_json(
                        hooks,
                        &connection,
                        &connection.url,
                        &self.model,
                        &payload,
                        api,
                        cancel,
                        self.retries,
                        self.max_retry_delay,
                        self.timeout_ms,
                        false,
                        true,
                    )?;
                    return classifier::unpack(&mut result, &self.model, &self.body, &response);
                }
                if self.classifier {
                    let response = hook_post_json(
                        hooks,
                        &connection,
                        &connection.url,
                        &self.model,
                        &self.body,
                        api,
                        cancel,
                        self.retries,
                        self.max_retry_delay,
                        self.timeout_ms,
                        false,
                        true,
                    )?;
                    return classifier::unpack(&mut result, &self.model, &self.body, &response);
                }
                let payload = if hooks.has_payload() {
                    hook_payload(hooks, &self.body, &self.model, cancel)?
                } else {
                    self.body.clone()
                };
                let response = hook_post_json(
                    hooks,
                    &connection,
                    &connection.url,
                    &self.model,
                    &payload,
                    api,
                    cancel,
                    self.retries,
                    self.max_retry_delay,
                    self.timeout_ms,
                    false,
                    true,
                )?;
                return image_generation::unpack(&mut result, &self.model, &response);
            }
            let response = post(&connection, &self.body, cancel)?;
            if self.classifier {
                classifier::unpack(&mut result, &self.model, &self.body, &response)
            } else {
                image_generation::unpack(&mut result, &self.model, &response)
            }
        });
        if let Err(error) = outcome {
            result["stopReason"] = if cancel.aborted() { "aborted" } else { "error" }.into();
            result["errorMessage"] = error.to_string().into();
        }
        result
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HookApi {
    Image,
    SystemOne,
    Cloudflare,
    Llama,
}

impl HookApi {
    fn label(self) -> &'static str {
        match self {
            Self::Image => "Image API",
            Self::SystemOne => "System One API",
            Self::Cloudflare => "Cloudflare Workers AI",
            Self::Llama => "llama.cpp",
        }
    }

    fn timeout_message(self, timeout_ms: u64) -> String {
        match self {
            Self::Image => "Request timed out.".into(),
            _ => format!("Request timed out after {timeout_ms}ms"),
        }
    }

    fn retry_message(self, status: u16, body: &str) -> String {
        if matches!(self, Self::Image) {
            return image_raw_error(status, body);
        }
        format!("{} returned {status}", self.label())
    }

    fn final_message(self, status: u16, body: &str) -> String {
        if matches!(self, Self::Image) {
            return image_error(status, body);
        }
        let body = body.trim();
        if body.is_empty() {
            format!(
                "{} error ({status}): {} returned {status}",
                self.label(),
                self.label()
            )
        } else {
            format!("{} error ({status}): {body}", self.label())
        }
    }
}

fn image_error(status: u16, body: &str) -> String {
    if let Ok(parsed) = json::parse(body)
        && parsed["error"].is_object()
        && !parsed["error"].is_empty()
    {
        return format!("{status}: {}", parsed["error"].dump());
    }
    format!("{status} status code (no body)")
}

fn image_raw_error(status: u16, body: &str) -> String {
    if let Ok(parsed) = json::parse(body)
        && parsed["error"].is_object()
        && !parsed["error"].is_empty()
    {
        return match parsed["error"]["message"].as_str() {
            Some(message) => format!("{status} {message}"),
            None => format!("{status} {}", parsed["error"].dump()),
        };
    }
    format!("{status} status code (no body)")
}

pub(crate) fn hook_error(error: HookError) -> Error {
    match error {
        HookError::Aborted => "Request aborted".into(),
        HookError::Timeout => "Request timed out".into(),
        HookError::Callback(message) | HookError::Host(message) => message.into(),
    }
}

pub(crate) fn hook_payload(
    hooks: &ModelHooks,
    payload: &Value,
    model: &Value,
    cancel: &Cancellation,
) -> Result<Value, Error> {
    hooks.on_payload(payload, model, cancel).map_err(hook_error)
}

fn fetch_headers(connection: &Connection, body: &Value) -> Result<Value, Error> {
    let mut headers = Value::new_object();
    for header in connection.request_headers(body, None)? {
        if let Some((name, value)) = header.split_once(':') {
            if value.is_empty() {
                continue;
            }
            headers[name.to_ascii_lowercase()] = value.trim().into();
        } else if let Some((name, _)) = header.split_once(';') {
            headers[name.to_ascii_lowercase()] = "".into();
        }
    }
    Ok(headers)
}

#[allow(clippy::too_many_arguments)]
fn hook_post_json(
    hooks: &ModelHooks,
    connection: &Connection,
    url: &str,
    model: &Value,
    request: &Value,
    api: HookApi,
    cancel: &Cancellation,
    retries: u32,
    max_retry_delay: u64,
    timeout_ms: Option<u64>,
    transform_payload: bool,
    observe: bool,
) -> Result<Value, Error> {
    let request = if transform_payload {
        hook_payload(hooks, request, model, cancel)?
    } else {
        request.clone()
    };
    let headers = fetch_headers(connection, &request)?;
    let timeout = timeout_ms.map(Duration::from_millis);
    for attempt in 0..=retries {
        let timeout_message = timeout_ms
            .map(|ms| api.timeout_message(ms))
            .unwrap_or_else(|| "Request timed out".into());
        match hooks.fetch(
            url,
            headers.clone(),
            &request.dump(),
            cancel,
            timeout,
            api == HookApi::Image || timeout.is_some() || hooks.has_signal(),
        ) {
            Ok(response) => {
                if (200..300).contains(&response.status) {
                    let parsed = json::parse(&response.body)?;
                    if observe && hooks.has_response() {
                        hooks
                            .on_response(response.status, &response.headers, model, cancel)
                            .map_err(hook_error)?;
                    }
                    return Ok(parsed);
                }
                let retry = match response.headers["x-should-retry"].as_str() {
                    Some("true") => true,
                    Some("false") => false,
                    _ => matches!(response.status, 408 | 409 | 429 | 500..),
                };
                let delay = server_delay(&response.headers);
                let retry_message = api.retry_message(response.status, &response.body);
                if retry && attempt < retries && !cancel.aborted() {
                    if let Some(ms) = delay
                        && max_retry_delay > 0
                        && ms > max_retry_delay as f64
                    {
                        return Err(format!(
                            "Server requested {}s retry delay (max: {}s). {retry_message}",
                            (ms / 1000.).ceil(),
                            max_retry_delay.div_ceil(1000)
                        )
                        .into());
                    }
                    let delay = delay.unwrap_or_else(|| default_retry_delay(attempt)) as u64;
                    cancel.begin_retry();
                    if !cancel.wait_for_retry(delay) {
                        return Err("Request aborted".into());
                    }
                    continue;
                }
                if cancel.aborted() {
                    return Err("Request aborted".into());
                }
                return Err(api.final_message(response.status, &response.body).into());
            }
            Err(HookError::Timeout) if attempt < retries && !cancel.aborted() => {
                let delay = default_retry_delay(attempt) as u64;
                cancel.begin_retry();
                if !cancel.wait_for_retry(delay) {
                    return Err("Request aborted".into());
                }
            }
            Err(HookError::Timeout) => return Err(timeout_message.into()),
            Err(HookError::Callback(_)) if api == HookApi::Image => {
                return Err("Connection error.".into());
            }
            Err(error) => return Err(hook_error(error)),
        }
    }
    unreachable!("the final attempt returns its response")
}

fn default_retry_delay(attempt: u32) -> f64 {
    let mut random = [0u8];
    let _ = getrandom::getrandom(&mut random);
    f64::from(500 << attempt.min(4)) * (1. - f64::from(random[0]) / 1020.)
}

fn post(connection: &Connection, body: &Value, cancel: &Cancellation) -> Result<Value, Error> {
    provider::post(connection, body, None, cancel, |mut stdout| {
        let mut bytes = String::new();
        stdout.read_to_string(&mut bytes)?;
        let response = json::parse(&bytes)?;
        if let Some(error) = response["error"]["message"].as_str() {
            return Err(error.to_owned().into());
        }
        Ok(response)
    })
}

pub(crate) fn chat(
    operation: &Value,
    providers: &crate::catalog::ProviderRegistrations,
    events: &mut crate::events::Events,
    hooks: Option<&ModelHooks>,
) -> Result<Value, Error> {
    let args = &operation["args"];
    let model = &args[0];
    let context = &args[1];
    let options = &args[2];
    let provider = model["provider"].as_str().ok_or("Missing model provider")?;
    let mut connection = if operation["sdkProvider"] == true {
        Connection::sdk_model(model, &Default::default(), options)?
    } else {
        let mut registry = providers.clone();
        if let Some(key) = options["apiKey"].as_str().filter(|key| !key.is_empty()) {
            registry.runtime_key = Some(std::sync::Arc::new((provider.to_owned(), key.to_owned())));
        }
        Connection::registry_chat_model(model, &registry)?
    };
    connection.apply_operation_options(options)?;
    let simple = operation["name"] == "models.streamSimple";
    let anthropic_sdk = model["api"] == "anthropic-messages"
        && connection.stream_host.is_none()
        && matches!(operation["name"].as_str(), Some("models.stream" | "models.streamSimple"));
    let cap = model["maxTokens"].as_u64().unwrap_or(4096).max(1);
    let output_limit = if anthropic_sdk {
        crate::anthropic::apply_sdk_options(&mut connection, model, context, options, simple)
    } else {
        options["maxTokens"].as_u64().unwrap_or(cap).min(cap)
    };
    let accepts_sampling_params = connection.stream_host.is_none()
        && matches!(
            model["api"].as_str(),
            Some("openai-completions" | "openai-responses" | "azure-openai-responses")
        );
    if accepts_sampling_params && model["api"] == "openai-responses" {
        // A ChatGPT sign-in request omits the top-level temperature. Explicit
        // samplingParams are merged after credential-specific defaults.
        connection.sdk_temperature = options["temperature"].as_f64();
    } else if options["temperature"].is_number()
        && (!accepts_sampling_params || !model["samplingParams"].has_key("temperature"))
    {
        connection.descriptor["samplingParams"]["temperature"] = options["temperature"].clone();
    }
    if accepts_sampling_params {
        for (field, value) in options["samplingParams"].entries() {
            connection.descriptor["samplingParams"][field] = value.clone();
        }
    }
    if connection.stream_host.is_none() && model["api"] == "mistral-conversations" {
        for field in ["promptMode", "reasoningEffort"] {
            if let Some(value) = options[field].as_str().filter(|value| !value.is_empty()) {
                connection.descriptor["samplingParams"][field] = value.into();
            }
        }
    }
    if anthropic_sdk && !simple {
        // Raw Anthropic calls ignore `reasoning`; only `thinkingEnabled` and
        // the explicit thinking controls reach the wire.
    } else if let Some(level) = options["reasoning"].as_str() {
        connection.thinking = if model["api"] == "bedrock-converse-stream" {
            // The Bedrock SDK maps the caller's effort using the physical model.
            crate::thinking::LEVELS
                .into_iter()
                .find(|&value| value == level)
                .unwrap_or("off")
        } else {
            crate::thinking::clamp(model, level)
        };
    } else if simple
        && model["api"] == "anthropic-messages"
        && connection.stream_host.is_none()
    {
        // The Anthropic simple API explicitly disables thinking when reasoning is omitted.
        connection.thinking = "off";
    }
    if let Some(transport) = options["transport"].as_str() {
        connection.transport = transport.into();
    }
    if let Some(timeout) = options["timeoutMs"].as_u64() {
        connection.http_timeouts.provider = Some(timeout);
    } else if connection.stream_host.is_none() && model["api"] == "mistral-conversations" {
        connection.http_timeouts.provider = Some(60_000);
    }
    let transcript = &context["messages"];
    if !transcript.is_array() {
        return Err("Expected transcript messages".into());
    }
    let (messages, tools) = provider::wire_context(transcript, model)?;
    let messages = if connection.stream_host.is_some() || model["api"] == "pi-messages" {
        transcript
    } else {
        &messages
    };
    let mut reply = crate::session_message::encode(
        &object! {role:"assistant",content:Value::Null},
        &connection,
        crate::session::millis(),
        None,
        None,
    )?;
    let mut stream = crate::stream::Stream::default();
    let publish_start = |message: &Value, sink: &Events| {
        sink.update(object! {"type":"start",partial:message.clone()})
    };
    let start = provider::MessageStart::new(&reply, &publish_start);
    let result = provider::complete(
        &connection,
        messages,
        &tools,
        &provider::RequestOptions {
            observer: None,
            message_start: Some(&start),
            output_limit,
            block_images: false,
            cache_retention: options["cacheRetention"]
                .as_str()
                .filter(|value| !value.is_empty()),
            cache_session: options["sessionId"].as_str(),
            sdk_hooks: hooks,
            request_metadata: options["requestMetadata"]
                .is_object()
                .then_some(&options["requestMetadata"]),
        },
        &mut stream,
        events,
    );
    finish_chat_reply(
        stream,
        &mut reply,
        model,
        connection.thinking,
        result,
        events.cancel.aborted(),
    );
    Ok(reply)
}

/// Finalize the assistant message returned by SDK chat operations.
pub(crate) fn finish_chat_reply(
    stream: crate::stream::Stream,
    reply: &mut Value,
    descriptor: &Value,
    thinking: &str,
    result: Result<(Value, String), Error>,
    aborted: bool,
) {
    let discard_partial = stream.discards_partial_on_failure(descriptor);
    stream.finish_message(reply, descriptor);
    // `start` is published as soon as response headers arrive, which can race
    // with a pre-aborted signal.  Treat the presence of streamed content or
    // response metadata as the reliable signal that a request actually ran.
    let produced_output = !reply["content"].is_empty()
        || !reply["responseId"].is_null()
        || !reply["usage"].is_null()
        || !reply["rawStopReason"].is_null();
    match result {
        Ok((_, reason)) => {
            reply["stopReason"] = match reason.as_str() {
                "stop" | "end" => "stop",
                "length" => "length",
                "function_call" | "tool_calls" => "toolUse",
                _ => "error",
            }
            .into();
        }
        Err(error) => {
            reply["stopReason"] = if aborted { "aborted" } else { "error" }.into();
            reply["errorMessage"] = if aborted {
                aborted_error_message(&descriptor["api"], produced_output).into()
            } else {
                error.to_string().into()
            };
        }
    }
    if discard_partial && matches!(reply["stopReason"].as_str(), Some("aborted" | "error")) {
        reply["content"] = Value::new_array();
    }
    reply["thinkingLevel"] = thinking.into();
}

/// Match the abort diagnostics official Pi exposes for each streaming transport.
fn aborted_error_message(api: &Value, produced_output: bool) -> &'static str {
    match api.as_str() {
        // Codex reports the same message whether the request was rejected
        // before connecting or the WebSocket/SSE stream was interrupted.
        Some("openai-codex-responses") => "Request was aborted",
        // Mistral's SDK produces the DOMException wording even for a
        // pre-aborted signal.
        Some("mistral-conversations") => "The operation was aborted.",
        _ if !produced_output => "Request aborted",
        Some("google-generative-ai" | "google-vertex" | "anthropic-messages") => {
            "The operation was aborted."
        }
        Some("openai-responses" | "azure-openai-responses") => {
            "OpenAI Responses stream ended before a terminal response event"
        }
        _ => "Request was aborted",
    }
}
