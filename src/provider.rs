pub(crate) mod classifier_http;
pub(crate) mod http_idle;
use crate::Error;
use json::{JsonValue as Value, object};
use std::process::Child;
use std::sync::{Arc, Mutex};
use std::{
    io::{BufRead, Write},
    process::Stdio,
    time::Duration,
};

pub(crate) fn truncate_error_body(body: &str) -> std::borrow::Cow<'_, str> {
    const MAX_BODY_CHARS: usize = 4000;
    let length = body.encode_utf16().count();
    if length <= MAX_BODY_CHARS {
        return body.into();
    }
    let prefix: Vec<_> = body.encode_utf16().take(MAX_BODY_CHARS).collect();
    format!(
        "{}... [truncated {} chars]",
        String::from_utf16_lossy(&prefix),
        length - MAX_BODY_CHARS
    )
    .into()
}

/// A plain body is kept whole, as Pi keeps it, until it is far longer than any error
/// message: then it is a proxy's page, which can run to megabytes, and only its start stays.
pub(crate) fn cut_error_page(body: &str) -> std::borrow::Cow<'_, str> {
    if body.len() <= 16_000 {
        return body.into();
    }
    truncate_error_body(body)
}

fn redact_provider_key<'a>(text: &'a str, key: &str) -> std::borrow::Cow<'a, str> {
    if key.is_empty() {
        return text.into();
    }
    let mut safe = if text.contains(key) {
        text.replace(key, "[redacted]")
    } else {
        text.to_owned()
    };
    if safe.contains("\\u")
        && let Ok(mut value) = json::parse(&safe)
        && redact_provider_key_value(&mut value, key)
    {
        safe = value.dump();
    }
    if safe == text { text.into() } else { safe.into() }
}

fn redact_provider_key_value(value: &mut Value, key: &str) -> bool {
    match value {
        Value::String(text) if text.contains(key) => {
            *text = text.replace(key, "[redacted]");
            true
        }
        Value::Array(_) => {
            let mut changed = false;
            for value in value.members_mut() {
                changed |= redact_provider_key_value(value, key);
            }
            changed
        }
        Value::Object(_) => {
            let mut changed = false;
            for (_, value) in value.entries_mut() {
                changed |= redact_provider_key_value(value, key);
            }
            changed
        }
        _ => false,
    }
}

pub(crate) fn error_value_present(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Boolean(value) => *value,
        Value::Number(_) => value.as_f64().is_some_and(|number| number != 0.0),
        _ => value.as_str().is_none_or(|text| !text.is_empty()),
    }
}

pub(crate) fn sdk_error_payload(value: &Value) -> std::borrow::Cow<'_, str> {
    if !error_value_present(value) {
        return "".into();
    }
    let message = &value["message"];
    if !error_value_present(message) {
        value.dump().into()
    } else if let Some(text) = message.as_str() {
        text.into()
    } else {
        message.dump().into()
    }
}

pub(crate) fn responses_error_message(model: &Value, mut message: String) -> String {
    if model["api"] == "openai-responses"
        && message.contains("subscription_sharing_usage_limit_exceeded")
    {
        message.push_str("\nCheck your ChatGPT usage: https://chatgpt.com/settings/usage");
    }
    message
}

fn sdk_http_message(status: u16, body: &str, payload: Option<&Value>) -> String {
    let text = payload.map_or_else(|| body.into(), sdk_error_payload);
    let text = cut_error_page(&text);
    if text.is_empty() {
        format!("{status} status code (no body)")
    } else {
        format!("{status} {text}")
    }
}

#[cfg(test)]
mod error_body_tests {
    use super::*;

    #[test]
    fn a_huge_error_page_is_cut_for_every_api() {
        let body = format!("<html>{}</html>", "a line of the proxy's error page\n".repeat(40_000));
        for api in ["openai-completions", "openai-responses", "anthropic-messages", "google-generative-ai"] {
            let error = native_http_error(&object! {api:api}, 502, "Bad Gateway", &body).to_string();
            assert!(error.len() < 16_500 && error.contains("502"), "{api}: {}", error.len());
        }
        assert!(crate::codex_responses::http_error(502, "Bad Gateway", &body).to_string().len() < 4100);
        assert_eq!(cut_error_page(&"a".repeat(4001)).len(), 4001);
    }

    #[test]
    fn a_provider_key_echoed_by_an_http_error_is_not_shown() {
        let key = "provider-secret-key-98431";
        let body = format!(r#"{{"error":{{"message":"invalid key {key}"}}}}"#);
        let safe_body = redact_provider_key(&body, key);
        let error = native_http_error(&object! {api:"openai-completions"}, 401, "Unauthorized", &safe_body);
        assert!(!error.to_string().contains(key), "{error}");
        let escaped = r#"{"error":{"message":"invalid key \u0070rovider-secret-key-98431"}}"#;
        let safe_escaped = redact_provider_key(escaped, key);
        assert!(!safe_escaped.contains(key), "{safe_escaped}");
        let error = native_http_error(&object! {api:"openai-completions"}, 401, "Unauthorized", &safe_escaped);
        assert!(!error.to_string().contains(key), "{error}");
    }
}

fn headers_value(headers: &[String]) -> Value {
    let mut object = Value::new_object();
    for header in headers {
        if let Some((name, value)) = header.split_once(':') {
            if value.trim().is_empty() {
                continue;
            }
            object[name.to_ascii_lowercase()] = value.trim().into();
        } else if let Some((name, _)) = header.split_once(';') {
            object[name.to_ascii_lowercase()] = "".into();
        }
    }
    object
}

fn freepi_skill_profile_from_response(
    provider: &str,
    configured_origin: bool,
    native_transport: bool,
    status: u16,
    headers: &Value,
) -> Option<String> {
    if !configured_origin
        || !native_transport
        || !(200..300).contains(&status)
        || !matches!(
            provider,
            crate::freepi::PROVIDER_ID | crate::freepi::DEFENSE_PROVIDER_ID
        )
    {
        return None;
    }
    let profile = headers["x-freepi-skill-profile"].as_str()?;
    crate::freepi::skill_lookup::valid_profile(profile).then(|| profile.to_owned())
}

fn native_http_error(model: &Value, status: u16, reason: &str, body: &str) -> Error {
    let response = json::parse(body).ok();
    if crate::google::uses_api(model) {
        return response
            .filter(|value| value.dump().len() <= 16_000)
            .map_or_else(
                || object! {error:{message:cut_error_page(body).as_ref(),code:status,status:reason}}.dump(),
                |value| value.dump(),
            )
            .into();
    }
    if model["api"] == "anthropic-messages" {
        return sdk_http_message(status, body, response.as_ref()).into();
    }
    let payload = response.as_ref().map(|value| {
        if value["error"].is_null() {
            value
        } else {
            &value["error"]
        }
    });
    let sdk_message = sdk_http_message(status, body, payload);
    let normalized_body = payload
        .filter(|value| value.is_object() && !value.is_empty())
        .map(Value::dump);
    let body = normalized_body.as_deref().map(truncate_error_body);
    let separate = body.as_deref().filter(|body| !sdk_message.contains(*body));
    match model["api"].as_str() {
        Some("openai-responses" | "azure-openai-responses") => {
            let provider = if model["api"] == "azure-openai-responses" {
                "Azure OpenAI"
            } else if model["provider"] == "openai" {
                "OpenAI"
            } else {
                model["provider"].as_str().unwrap_or("")
            };
            let message = separate.unwrap_or(&sdk_message);
            responses_error_message(model, format!("{provider} API error ({status}): {message}"))
                .into()
        }
        _ => {
            let mut message = separate.map_or(sdk_message, |body| format!("{status}: {body}"));
            if let Some(raw) = payload.and_then(|value| value["metadata"]["raw"].as_str())
                && !message.contains(raw)
            {
                message.push('\n');
                message.push_str(&cut_error_page(raw));
            }
            if status == 401
                && model["provider"]
                    .as_str()
                    .is_some_and(crate::freepi::is_freepi_provider)
            {
                message.push_str("\nRun /login to reconnect to FreePi.");
            }
            message.into()
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct RetrySettings {
    max_retries: u32,
    max_delay_ms: u64,
}

impl RetrySettings {
    pub(crate) fn load(settings: &json::JsonValue) -> Self {
        let provider = &settings["retry"]["provider"];
        Self {
            max_retries: provider["maxRetries"].as_u32().unwrap_or_default(),
            max_delay_ms: provider["maxRetryDelayMs"].as_u64().unwrap_or(60_000),
        }
    }

    pub(crate) fn apply(&mut self, options: &json::JsonValue) {
        if let Some(retries) = options["maxRetries"].as_u32() {
            self.max_retries = retries;
        }
        if let Some(delay) = options["maxRetryDelayMs"].as_u64() {
            self.max_delay_ms = delay;
        }
    }
}
#[derive(Default)]
struct ActiveRequest {
    retry_wait: bool,
    aborted: bool,
    children: Vec<Arc<Mutex<Child>>>,
}

pub(crate) struct ActiveTransport<'a> {
    cancel: &'a Cancellation,
    child: Arc<Mutex<Child>>,
}

impl Drop for ActiveTransport<'_> {
    fn drop(&mut self) {
        self.cancel
            .0
            .lock()
            .unwrap()
            .children
            .retain(|child| !Arc::ptr_eq(child, &self.child));
    }
}
#[derive(Default, Clone)]
pub struct Cancellation(
    Arc<Mutex<ActiveRequest>>,
    Arc<std::sync::Condvar>,
    Option<std::time::Instant>,
);
impl Cancellation {
    pub(crate) fn with_timeout(duration: std::time::Duration) -> Self {
        Self(
            Default::default(),
            Default::default(),
            std::time::Instant::now().checked_add(duration),
        )
    }

    pub fn abort(&self) {
        let mut state = self.0.lock().unwrap();
        state.aborted = true;
        self.1.notify_all();
        for child in &state.children {
            let _ = child.lock().unwrap().kill();
        }
    }

    pub(crate) fn track(&self, child: &Arc<Mutex<Child>>) -> Result<ActiveTransport<'_>, Error> {
        let mut state = self.0.lock().unwrap();
        if state.aborted || self.deadline_exceeded() {
            let mut child = child.lock().unwrap();
            let _ = child.kill();
            let _ = child.wait();
            return Err("Request aborted".into());
        }
        state.children.push(child.clone());
        Ok(ActiveTransport {
            cancel: self,
            child: child.clone(),
        })
    }
    pub fn begin_retry(&self) {
        self.0.lock().unwrap().retry_wait = true;
    }
    pub fn abort_retry(&self) {
        self.0.lock().unwrap().retry_wait = false;
        self.1.notify_all();
    }
    /// True while the agent is sleeping in a retry backoff. The live editor
    /// checks this so Escape cancels the backoff without aborting the turn.
    pub(crate) fn retry_pending(&self) -> bool {
        let state = self.0.lock().unwrap();
        state.retry_wait && !state.aborted
    }
    pub fn wait_for_retry(&self, delay: u64) -> bool {
        let state = self.0.lock().unwrap();
        let (mut state, _) = self
            .1
            .wait_timeout_while(state, std::time::Duration::from_millis(delay), |s| {
                s.retry_wait && !s.aborted
            })
            .unwrap();
        let proceed = state.retry_wait && !state.aborted;
        state.retry_wait = false;
        proceed
    }
    pub fn aborted(&self) -> bool {
        self.0.lock().unwrap().aborted || self.deadline_exceeded()
    }

    fn deadline_exceeded(&self) -> bool {
        self.2
            .is_some_and(|deadline| std::time::Instant::now() >= deadline)
    }
}
pub(crate) fn config_value(s: &str) -> String {
    format!(
        "\"{}\"",
        s.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
    )
}

fn is_image_block(part: &json::JsonValue) -> bool {
    matches!(part["type"].as_str(), Some("image_url" | "image"))
}

pub(crate) fn filter_images<'a>(
    content: &'a json::JsonValue,
    vision: bool,
    blocked: bool,
    tool: bool,
) -> std::borrow::Cow<'a, json::JsonValue> {
    if (!blocked && vision) || !content.members().any(is_image_block) {
        return std::borrow::Cow::Borrowed(content);
    }
    let note = if blocked {
        "Image reading is disabled."
    } else if tool {
        "(tool image omitted: model does not support images)"
    } else {
        "(image omitted: model does not support images)"
    };
    let mut parts = Vec::new();
    let mut previous = false;
    for part in content.members() {
        if is_image_block(part) {
            if !previous {
                parts.push(object! {"type":"text",text:note});
            }
            previous = true;
        } else {
            previous = part["text"] == note;
            parts.push(part.clone());
        }
    }
    std::borrow::Cow::Owned(parts.into())
}
fn chat_tools(
    mut tools: json::JsonValue,
    model: &json::JsonValue,
) -> Result<json::JsonValue, Error> {
    for tool in tools.members_mut() {
        if let Some(grammar) = crate::responses::GrammarTool::resolve(model, tool)? {
            *tool = object! {
                "type":"custom", custom:{
                    name:grammar.name,
                    description:tool["function"]["description"].clone(),
                    format:{"type":"grammar",grammar:{syntax:grammar.syntax,definition:grammar.definition}}
                }
            };
            continue;
        }
        let supports_strict = model["compat"]["supportsStrictMode"] == true;
        let (parameters, strict) =
            crate::tools::strict_schema::tool_parameters(tool, supports_strict)?;
        let function = &mut tool["function"];
        function["parameters"] = parameters;
        if supports_strict {
            function["strict"] = strict.into();
        }
        tool.remove("constrainedSampling");
    }
    Ok(tools)
}

/// Text-only content as one string, where `compat.requiresStringContent` asks for it.
fn plain_text(parts: &[json::JsonValue], model: &json::JsonValue) -> Option<String> {
    if model["compat"]["requiresStringContent"] != true {
        return None;
    }
    let texts = parts
        .iter()
        .map(|part| {
            (part["type"] == "text" && part.entries().count() == 2)
                .then(|| part["text"].as_str())
                .flatten()
        })
        .collect::<Option<Vec<_>>>()?;
    Some(texts.join("\n"))
}

fn wire_messages(
    messages: &json::JsonValue,
    model: &json::JsonValue,
    blocked: bool,
    developer_role: bool,
    grammar_properties: &std::collections::BTreeMap<String, String>,
) -> Result<json::JsonValue, Error> {
    let vision = model["input"].members().any(|v| v == "image");
    let mut out = Vec::new();
    let mut messages = messages.members().peekable();
    while let Some(msg) = messages.next() {
        if msg["role"] != "tool" {
            let mut wire = msg.clone();
            let source = wire.remove("_sourceBlocks");
            wire.remove("_chatGrammarTools");
            if msg["role"] == "assistant" {
                wire.remove("reasoning");
                crate::chat_reasoning::assistant_content(&mut wire, &source, model);
                if wire["content"].is_empty() && wire["tool_calls"].is_empty() {
                    continue;
                }
                if !grammar_properties.is_empty() && wire["tool_calls"].is_array() {
                    for call in wire["tool_calls"].members_mut() {
                        let name = &call["function"]["name"];
                        let Some(property) =
                            name.as_str().and_then(|name| grammar_properties.get(name))
                        else {
                            continue;
                        };
                        let arguments =
                            json::parse(call["function"]["arguments"].as_str().unwrap_or(""))?;
                        // A call made without the grammar (another model, or one
                        // that failed validation) stays a function call.
                        let Some(input) = arguments[property].as_str() else {
                            continue;
                        };
                        *call = object! {id:call["id"].clone(),"type":"custom",custom:{name:name.clone(),input:input}};
                    }
                }
                let deepseek = model["provider"] == "deepseek"
                    || model["baseUrl"]
                        .as_str()
                        .is_some_and(|url| url.to_ascii_lowercase().contains("deepseek.com"));
                if model["reasoning"] == true
                    && model["compat"]["requiresReasoningContentOnAssistantMessages"]
                        .as_bool()
                        .unwrap_or(deepseek)
                    && !wire.has_key("reasoning_content")
                {
                    wire["reasoning_content"] = "".into();
                }
            }
            if msg["role"] == "system" {
                if msg.has_key("tools") {
                    wire["tools"] = chat_tools(wire.remove("tools"), model)?;
                } else if developer_role {
                    wire["role"] = "developer".into();
                }
            }
            if msg["role"] == "user" && msg["content"].is_array() {
                let filtered = filter_images(&msg["content"], vision, blocked, false);
                let parts: Vec<_> = filtered
                    .members()
                    .filter(|part| part["type"] != "text" || part["text"].as_str() != Some(""))
                    .cloned()
                    .collect();
                if parts.is_empty() {
                    continue;
                }
                // Some servers people run themselves fail on a list of parts.
                wire["content"] = match plain_text(&parts, model) {
                    Some(text) => text.into(),
                    None => parts.into(),
                };
            }
            out.push(wire);
            continue;
        }
        let mut tool = msg;
        let mut images = Vec::new();
        loop {
            let content = filter_images(&tool["content"], vision, blocked, true);
            let text = content.as_str().map(str::to_owned).unwrap_or_else(|| {
                content
                    .members()
                    .filter_map(|p| p["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            });
            let has_images = content.members().any(|p| p["type"] == "image_url");
            let text = if !text.is_empty() {
                text
            } else if has_images {
                "(see attached image)".into()
            } else {
                "(no tool output)".into()
            };
            let mut entry =
                object! {role:"tool",tool_call_id:tool["tool_call_id"].clone(),content:text};
            if model["compat"]["requiresToolResultName"] == true && tool["name"].is_string() {
                entry["name"] = tool["name"].clone();
            }
            out.push(entry);
            if vision && !blocked {
                images.extend(
                    content
                        .members()
                        .filter(|p| p["type"] == "image_url")
                        .cloned(),
                );
            }
            if let Some(next) = messages.next_if(|m| m["role"] == "tool") {
                tool = next;
            } else {
                break;
            }
        }
        if model["compat"]["requiresAssistantAfterToolResult"] == true
            && (!images.is_empty() || messages.peek().is_some_and(|m| m["role"] == "user"))
        {
            out.push(object! {role:"assistant",content:"I have processed the tool results."});
        }
        if !images.is_empty() {
            let mut content =
                vec![object! {"type":"text",text:"Attached image(s) from tool result:"}];
            content.append(&mut images);
            out.push(object! {role:"user",content:content});
        }
    }
    Ok(out.into())
}
pub struct MessageStart<'a> {
    initial: &'a json::JsonValue,
    emit: &'a dyn Fn(&json::JsonValue, &crate::events::Events) -> Result<(), Error>,
    emitted: std::cell::Cell<bool>,
}

impl<'a> MessageStart<'a> {
    pub fn new(
        initial: &'a json::JsonValue,
        emit: &'a dyn Fn(&json::JsonValue, &crate::events::Events) -> Result<(), Error>,
    ) -> Self {
        Self {
            initial,
            emit,
            emitted: std::cell::Cell::new(false),
        }
    }

    pub fn emitted(&self) -> bool {
        self.emitted.get()
    }

    pub fn publish(
        &self,
        partial: Option<&json::JsonValue>,
        sink: &crate::events::Events,
    ) -> Result<(), Error> {
        if self.emitted.replace(true) {
            return Ok(());
        }
        if let Some(partial) = partial {
            (self.emit)(partial, sink)
        } else {
            let mut partial = self.initial.clone();
            partial["stopReason"] = "pending".into();
            (self.emit)(&partial, sink)
        }
    }
}
pub struct RequestOptions<'a> {
    pub message_start: Option<&'a MessageStart<'a>>,
    pub observer: Option<&'a crate::extensions::ProviderObserver<'a>>,
    pub output_limit: u64,
    pub block_images: bool,
    /// Cache retention explicitly requested by the caller. Unset falls back to
    /// the legacy PI_CACHE_RETENTION opt-in.
    pub cache_retention: Option<&'a str>,
    /// Session id used for prompt-cache keys and provider affinity headers.
    pub cache_session: Option<&'a str>,
    /// JavaScript provider transport callbacks, when the caller supplied them.
    pub sdk_hooks: Option<&'a crate::extensions::ModelHooks>,
    /// Provider-specific request metadata forwarded to the wire payload.
    pub request_metadata: Option<&'a json::JsonValue>,
}

impl RequestOptions<'_> {
    pub fn cache_retention(&self) -> &str {
        self.cache_retention.unwrap_or_else(|| {
            if std::env::var("PI_CACHE_RETENTION").as_deref() == Ok("long") {
                "long"
            } else {
                "short"
            }
        })
    }

    /// Retention as seen by providers whose backend default applies when unset.
    pub fn optional_cache_retention(&self) -> Option<&str> {
        self.cache_retention.or_else(|| {
            (std::env::var("PI_CACHE_RETENTION").as_deref() == Ok("long")).then_some("long")
        })
    }

    /// Session id after cacheRetention "none" suppresses cache routing.
    pub fn cache_session(&self) -> Option<&str> {
        self.cache_session
            .filter(|_| self.cache_retention() != "none")
    }

    pub fn long_cache(&self, supported: bool) -> bool {
        supported && self.cache_retention() == "long"
    }

    pub fn cache_control(&self, supports_long: bool) -> Option<json::JsonValue> {
        if self.cache_retention() == "none" {
            return None;
        }
        let mut control = object! {"type":"ephemeral"};
        if self.long_cache(supports_long) {
            control["ttl"] = "1h".into();
        }
        Some(control)
    }
}

fn mark_cached_text(message: &mut json::JsonValue, control: &json::JsonValue) -> bool {
    let content = &mut message["content"];
    if let Some(text) = content.as_str() {
        if text.is_empty() {
            return false;
        }
        *content = json::array![object! {"type":"text",text:text,cache_control:control.clone()}];
        return true;
    }
    if let Some(part) = content.members_mut().rfind(|p| p["type"] == "text") {
        part["cache_control"] = control.clone();
        return true;
    }
    false
}

fn mark_cached_prompt(request: &mut json::JsonValue, control: &json::JsonValue) {
    if let Some(system) = request["messages"]
        .members_mut()
        .find(|m| matches!(m["role"].as_str(), Some("system" | "developer")))
    {
        mark_cached_text(system, control);
    }
    for message in request["messages"].members_mut().rev() {
        if matches!(
            message["role"].as_str(),
            Some("assistant" | "user" | "tool")
        ) && mark_cached_text(message, control)
        {
            break;
        }
    }
    if request.has_key("tools")
        && let Some(tool) = request["tools"].members_mut().last()
    {
        tool["cache_control"] = control.clone();
    }
}

fn openai_request(
    connection: &crate::connection::Connection,
    messages: &json::JsonValue,
    definitions: &json::JsonValue,
    options: &RequestOptions,
    grammar_properties: &std::collections::BTreeMap<String, String>,
) -> Result<json::JsonValue, Error> {
    let model = &connection.descriptor;
    let compat = &model["compat"];
    let legacy = matches!(
        connection.provider.as_str(),
        "deepseek"
            | "moonshotai"
            | "moonshotai-cn"
            | "cloudflare-ai-gateway"
            | "together"
            | "nvidia"
            | "ant-ling"
            | "zai"
            | "zai-coding-cn"
    ) || [
        "chutes.ai",
        "api.moonshot.",
        "gateway.ai.cloudflare.com",
        "api.together.ai",
        "api.together.xyz",
        "integrate.api.nvidia.com",
        "api.ant-ling.com",
        "api.z.ai",
        "open.bigmodel.cn",
    ]
    .iter()
    .any(|host| connection.url.contains(host))
        || connection.url.to_ascii_lowercase().contains("deepseek.com");
    let nonstandard = legacy
        || matches!(
            connection.provider.as_str(),
            "xai" | "cerebras" | "opencode" | "cloudflare-workers-ai"
        )
        || [
            "api.x.ai",
            "cerebras.ai",
            "opencode.ai",
            "api.cloudflare.com",
        ]
        .iter()
        .any(|host| connection.url.contains(host));
    let openrouter =
        connection.provider == "openrouter" || connection.url.contains("openrouter.ai");
    let developer_role = model["reasoning"] == true
        && compat["supportsDeveloperRole"]
            .as_bool()
            .unwrap_or(if openrouter {
                connection.model.starts_with("anthropic/")
                    || connection.model.starts_with("openai/")
            } else {
                !nonstandard
            });
    let mut request = object! {model: connection.model.as_str(), messages: wire_messages(messages,model,options.block_images,developer_role,grammar_properties)?, stream:true};
    if compat["supportsUsageInStreaming"] != false {
        request["stream_options"] = object! {include_usage:true};
    }
    if compat["supportsStore"].as_bool().unwrap_or(!nonstandard) {
        request["store"] = false.into();
    }
    let field = match compat["maxTokensField"].as_str() {
        Some("max_tokens") => "max_tokens",
        None if legacy => "max_tokens",
        _ => "max_completion_tokens",
    };
    request[field] = options.output_limit.into();
    if !definitions.is_empty()
        || messages
            .members()
            .any(|m| m["role"] == "tool" || !m["tool_calls"].is_empty())
    {
        request["tools"] = chat_tools(definitions.clone(), model)?;
        if !definitions.is_empty() && compat["zaiToolStream"] == true {
            request["tool_stream"] = true.into();
        }
    }
    if compat["vllmPriority"].is_number() {
        request["priority"] = compat["vllmPriority"].clone();
    }
    if let Some(choice) = &connection.operation_tool_choice
        && (choice.is_object() || choice.as_str().is_some_and(|s| !s.is_empty()))
    {
        request["tool_choice"] = choice.clone();
    }
    let supports_long = compat["supportsLongCacheRetention"]
        .as_bool()
        .unwrap_or_else(|| {
            !matches!(
                connection.provider.as_str(),
                "together"
                    | "cloudflare-workers-ai"
                    | "cloudflare-ai-gateway"
                    | "nvidia"
                    | "ant-ling"
            ) && ![
                "api.together.ai",
                "api.together.xyz",
                "api.cloudflare.com",
                "gateway.ai.cloudflare.com",
                "integrate.api.nvidia.com",
                "api.ant-ling.com",
            ]
            .iter()
            .any(|host| connection.url.contains(host))
        });
    let long_cache = options.long_cache(supports_long);
    if let Some(session) = options.cache_session()
        && (connection.url.contains("api.openai.com") || long_cache)
    {
        request["prompt_cache_key"] = session.chars().take(64).collect::<String>().into();
    }
    if long_cache {
        request["prompt_cache_retention"] = "24h".into();
    }
    let anthropic_cache = compat["cacheControlFormat"].as_str().map_or_else(
        || connection.provider == "openrouter" && connection.model.starts_with("anthropic/"),
        |format| format == "anthropic",
    );
    if anthropic_cache && let Some(control) = options.cache_control(supports_long) {
        mark_cached_prompt(&mut request, &control);
    }
    crate::thinking::configure(
        &mut request,
        &connection.descriptor,
        connection.thinking,
        &connection.thinking_budgets,
    );
    if compat["openRouterRouting"].is_object() {
        request["provider"] = compat["openRouterRouting"].clone();
    }
    let mut gateway = json::JsonValue::new_object();
    for field in ["only", "order"] {
        if compat["vercelGatewayRouting"][field].is_array() {
            gateway[field] = compat["vercelGatewayRouting"][field].clone();
        }
    }
    if !gateway.is_empty() {
        request["providerOptions"] = object! {gateway:gateway};
    }
    for (key, value) in model["samplingParams"].entries() {
        request[key] = value.clone();
    }
    Ok(request)
}
pub(crate) fn transcript_tool(definition: &json::JsonValue) -> json::JsonValue {
    let mut tool = definition["function"].clone();
    if definition.has_key("constrainedSampling") {
        tool["constrainedSampling"] = definition["constrainedSampling"].clone();
    }
    tool
}

pub(crate) fn tool_declaration(tool: &Value) -> Value {
    let mut function = tool.clone();
    let sampling = function.remove("constrainedSampling");
    let mut definition = object! {type:"function",function:function};
    if !sampling.is_null() {
        definition["constrainedSampling"] = sampling;
    }
    definition
}

pub(crate) fn tool_declarations(tools: &Value) -> Value {
    tools
        .members()
        .map(tool_declaration)
        .collect::<Vec<_>>()
        .into()
}

pub fn wire_context(
    transcript: &json::JsonValue,
    model: &json::JsonValue,
) -> Result<(json::JsonValue, json::JsonValue), Error> {
    let system = crate::session_message::current_system(transcript.members());
    let collapse = model["compat"]["supportsMidConvoSystemMessages"] != true;
    let mut names = std::collections::HashSet::new();
    let anchored = !collapse
        && ((model["api"] == "openai-completions"
            && model["compat"]["supportsMidConvoToolAdditions"] == true)
            || (crate::responses::uses_api(model)
                && (model["compat"]["supportsAdditionalTools"] == true
                    || model["compat"]["supportsToolSearch"] == true)))
        && transcript
            .members()
            .filter(|m| m["role"] == "system")
            .all(|m| {
                m["toolsRemoved"].is_empty()
                    && m["toolsAdded"]
                        .members()
                        .all(|tool| names.insert(tool["name"].as_str()))
            });
    let initial = transcript
        .members()
        .next()
        .filter(|m| m["role"] == "system");
    let anthropic_changes = model["api"] == "anthropic-messages"
        && !collapse
        && model["compat"]["supportsMidConvoToolChanges"] == true;
    let mut declared = std::collections::HashMap::new();
    let native_changes = anthropic_changes
        && initial.is_some_and(|m| !m["toolsAdded"].is_empty())
        && transcript
            .members()
            .filter(|m| m["role"] == "system")
            .flat_map(|m| m["toolsAdded"].members())
            .all(|tool| {
                declared
                    .insert(tool["name"].as_str(), tool)
                    .is_none_or(|previous| previous == tool)
            });
    let declarations = if anchored || native_changes {
        initial
    } else {
        system.as_ref()
    }
    .map(|m| tool_declarations(&m["toolsAdded"]))
    .unwrap_or_else(json::JsonValue::new_array);
    let mut output = Vec::new();
    if collapse
        && let Some(system) = system
        && let Some(message) = crate::session_message::decode(&system)?
        && !message["content"].is_empty()
    {
        output.push(message);
    }
    for (index, message) in transcript.members().enumerate() {
        if message["role"] == "system" {
            if collapse {
                continue;
            }
            if index > 0 {
                if anchored
                    && model["api"] == "openai-completions"
                    && !message["toolsAdded"].is_empty()
                {
                    output.push(
                        object! {role:"system",tools:tool_declarations(&message["toolsAdded"])},
                    );
                }
                let text = crate::session_message::system_update(message);
                let responses_tools = anchored
                    && crate::responses::uses_api(model)
                    && !message["toolsAdded"].is_empty();
                if responses_tools
                    || !text.is_empty()
                    || (native_changes
                        && (!message["toolsAdded"].is_empty()
                            || !message["toolsRemoved"].is_empty()))
                {
                    let mut update = object! {role:"system",content:text};
                    if responses_tools {
                        update["_responseTools"] = tool_declarations(&message["toolsAdded"]);
                        update["_systemUpdate"] = true.into();
                    }
                    if matches!(
                        model["api"].as_str(),
                        Some("anthropic-messages" | "openai-codex-responses")
                    ) {
                        update["_systemUpdate"] = true.into();
                        if native_changes {
                            update["toolsAdded"] = message["toolsAdded"].clone();
                            update["toolsRemoved"] = message["toolsRemoved"].clone();
                        }
                    }
                    output.push(update);
                }
                continue;
            }
        }
        if let Some(decoded) = crate::session_message::decode(message)?
            && (decoded["role"] != "system" || !decoded["content"].is_empty())
        {
            output.push(decoded);
        }
    }
    if anthropic_changes && let Some(first) = output.first_mut() {
        first["_nativeToolChanges"] = native_changes.into();
    }
    if model["api"] == "openai-completions"
        && model["compat"]["supportsOpenAIGrammarTools"] == true
        && !collapse
        && let Some(first) = output.first_mut()
    {
        let mut tools = std::collections::BTreeMap::new();
        for message in transcript.members().filter(|m| m["role"] == "system") {
            for tool in message["toolsAdded"].members() {
                tools.insert(tool["name"].as_str(), tool);
            }
        }
        let grammars = tools
            .into_values()
            .filter(|tool| tool["constrainedSampling"]["type"] == "grammar")
            .cloned()
            .collect::<Vec<_>>();
        first["_chatGrammarTools"] = tool_declarations(&grammars.into());
    }
    Ok((output.into(), declarations))
}

fn copilot_headers(options: &mut json::JsonValue, messages: &json::JsonValue) {
    let agent = messages
        .members()
        .last()
        .is_some_and(|m| m["role"] != "user");
    let vision = messages.members().any(|m| {
        matches!(m["role"].as_str(), Some("user" | "tool"))
            && m["content"]
                .members()
                .any(|part| part["type"] == "image_url")
    });
    for (name, value) in [
        ("X-Initiator", if agent { "agent" } else { "user" }),
        ("Openai-Intent", "conversation-edits"),
        ("Copilot-Vision-Request", "true"),
    ] {
        if (name != "Copilot-Vision-Request" || vision)
            && !options.entries().any(|(k, _)| k.eq_ignore_ascii_case(name))
        {
            options[name] = value.into();
        }
    }
}

pub fn complete(
    connection: &crate::connection::Connection,
    messages: &json::JsonValue,
    definitions: &json::JsonValue,
    options: &RequestOptions,
    stream: &mut crate::stream::Stream,
    sink: &crate::events::Events,
) -> Result<(json::JsonValue, String), Error> {
    let result = crate::request_line::send(connection, &sink.cancel, |connection| {
        complete_inner(connection, messages, definitions, options, stream, sink, false)
    });
    sink.print_run.end_request();
    // Some providers say `tool_calls` for a reply that ran into its limit.
    result.map(|(reply, reason)| {
        let whole = matches!(reason.as_str(), "stop" | "end" | "tool_calls" | "function_call");
        let reason = if whole && stream.cut_off_call() { "length".to_owned() } else { reason };
        (reply, reason)
    })
}
pub(crate) fn complete_warm(
    connection: &crate::connection::Connection,
    messages: &json::JsonValue,
    definitions: &json::JsonValue,
    options: &RequestOptions,
    stream: &mut crate::stream::Stream,
    sink: &crate::events::Events,
) -> Result<(json::JsonValue, String), Error> {
    let last = crate::request_line::last_used(connection);
    complete_inner(
        last.as_ref().unwrap_or(connection),
        messages,
        definitions,
        options,
        stream,
        sink,
        true,
    )
}
fn complete_inner(
    connection: &crate::connection::Connection,
    messages: &json::JsonValue,
    definitions: &json::JsonValue,
    options: &RequestOptions,
    stream: &mut crate::stream::Stream,
    sink: &crate::events::Events,
    warming: bool,
) -> Result<(json::JsonValue, String), Error> {
    stream.freepi_skill_profile = None;
    // The proxy may have a new port and token since this connection was made.
    let timp = (connection.provider == crate::timp::ID && connection.stream_host.is_none())
        .then(|| connection.timp_endpoint(&sink.cancel))
        .transpose()?;
    let timp_connection = timp.as_ref().map(|endpoint| connection.with_timp_endpoint(endpoint));
    let connection = timp_connection.as_ref().unwrap_or(connection);
    let model = &connection.descriptor;
    // Before every transport, including custom hosts and pi-messages.
    let messages = &*crate::tool_history::repair(messages, model);
    crate::freepi::private::require_route(
        &connection.provider, &connection.model, model, &connection.url,
    )?;
    if connection.requires_native_transport()
        && (connection.stream_host.is_some() || options.sdk_hooks.is_some_and(|hooks| hooks.has_fetch()))
    {
        return Err("This model requires a built-in transport. Remove the custom fetch adapter.".into());
    }
    let secret_shield =
        crate::freepi::shield::for_provider(&connection.provider, options.cache_session)?;
    stream.set_secret_shield(secret_shield.clone());
    // Also cover warm requests, model routing and RPC model changes during a turn.
    let filtered;
    let definitions = if !crate::freepi::is_freepi_provider(&connection.provider)
        && definitions.members().any(crate::freepi::tools::hosted)
    {
        filtered = Value::from(definitions.members().filter(|d| !crate::freepi::tools::hosted(d)
                || crate::freepi::tools::kept_for_other_providers(d))
            .cloned().collect::<Vec<_>>());
        &filtered
    } else {
        definitions
    };
    if !warming && !sink.print_run.begin_request() {
        return Err("Request aborted".into());
    }
    if crate::google::uses_api(model)
        && options
            .sdk_hooks
            .is_some_and(|hooks| hooks.has_custom_fetch())
    {
        let adapter = if model["api"] == "google-vertex" {
            "Google Vertex"
        } else {
            "Google Generative AI"
        };
        return Err(format!("Custom fetch is not supported by the {adapter} adapter").into());
    }
    let observer = options.observer;
    let (key, mut header_options) =
        connection.prepare_headers(options.cache_session(), &sink.cancel)?;
    let key_hint = crate::connection::forgotten_dollar(&key);
    if crate::freepi::is_freepi_provider(&connection.provider)
        && crate::freepi::is_freepi_url(&connection.url)
    {
        let subagent = crate::freepi::subagent_header_session(options.cache_session);
        for (name, value) in crate::freepi::guard::take_completion_headers(subagent.as_deref()) {
            header_options[name.as_str()] = value.into();
        }
    }
    if let Some(hook) = observer.filter(|h| h.listens("before_provider_headers")) {
        header_options = hook.dispatch(
            &object! {"type":"before_provider_headers",headers:header_options},
            sink,
        )?;
    }
    if let Some(host) = &connection.stream_host {
        let host = host.upgrade().ok_or("Custom provider host exited")?;
        let mut options_json = object! {apiKey:key,timeoutMs:connection.http_timeouts.request_ms(),headers:header_options,maxTokens:options.output_limit,transport:connection.transport.as_str()};
        if model["samplingParams"]["temperature"].is_number() {
            options_json["temperature"] = model["samplingParams"]["temperature"].clone();
        }
        if warming {
            options_json["maxRetries"] = 0.into();
        }
        if connection.thinking != "off" {
            options_json["reasoning"] = connection.thinking.into();
        }
        if !connection.thinking_budgets.is_null() {
            options_json["thinkingBudgets"] = connection.thinking_budgets.clone();
        }
        if let Some(id) = options.cache_session {
            options_json["sessionId"] = id.into();
        }
        if let Some(retention) = options.cache_retention {
            options_json["cacheRetention"] = retention.into();
        }
        let vision = model["input"].members().any(|kind| kind == "image");
        let filtered;
        let messages = if vision && !options.block_images
            || !messages
                .members()
                .any(|message| message["content"].members().any(is_image_block))
        {
            messages
        } else {
            filtered = json::JsonValue::from(
                messages
                    .members()
                    .cloned()
                    .map(|mut message| {
                        let content = filter_images(
                            &message["content"],
                            vision,
                            options.block_images,
                            message["role"] == "toolResult",
                        );
                        if let std::borrow::Cow::Owned(content) = content {
                            message["content"] = content;
                        }
                        message
                    })
                    .collect::<Vec<_>>(),
            );
            &filtered
        };
        let shielded_messages = if let Some(shield) = &secret_shield {
            let mut copy = messages.clone();
            shield
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .scrub_value(&mut copy)?;
            Some(copy)
        } else {
            None
        };
        let messages = shielded_messages.as_ref().unwrap_or(messages);
        if !warming && !sink.print_run.request_ready() {
            return Err("Request aborted".into());
        }
        let (mut reply, reason) = host.stream_provider(
            connection.description(),
            messages,
            options_json,
            options.message_start,
            stream,
            sink,
        )?;
        if let Some(shield) = &secret_shield {
            shield
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .restore_value(&mut reply);
        }
        return Ok((reply, reason));
    }
    let prepared;
    let messages = if model["api"] == "pi-messages" {
        messages
    } else {
        prepared = crate::tool_history::prepare(messages, model);
        &prepared
    };
    if connection.provider == "github-copilot" {
        copilot_headers(&mut header_options, messages);
    }
    let mut request = if model["api"] == "pi-messages" {
        crate::pi_messages::request(connection, messages, options)
    } else if crate::responses::uses_api(model) {
        stream.responses.grammars = crate::responses::GrammarTools::resolve(model, definitions)?;
        if matches!(
            model["api"].as_str(),
            Some("openai-responses" | "openai-codex-responses")
        ) {
            stream.responses.requested_service_tier = connection
                .effective_service_tier()
                .map(str::to_owned);
        }
        for msg in messages
            .members()
            .filter(|m| !m["_responseTools"].is_empty())
        {
            stream
                .responses
                .grammars
                .extend(model, &msg["_responseTools"])?;
        }
        crate::responses::request(
            connection,
            messages,
            definitions,
            options,
            &stream.responses.grammars,
            &key,
        )?
    } else if crate::google::uses_api(model) {
        crate::google::request(connection, messages, definitions, options)?
    } else if model["api"] == "bedrock-converse-stream" {
        crate::bedrock::request(connection, messages, definitions, options)?
    } else if model["api"] == "mistral-conversations" {
        crate::mistral::request(connection, messages, definitions, options)?
    } else if model["api"] == "anthropic-messages" {
        let mut params =
            crate::anthropic::request(connection, messages, definitions, options)?;
        let betas = crate::anthropic::betas(
            model,
            &params,
            &header_options,
            connection.sdk_interleaved,
        );
        if !betas.is_empty() {
            params["betas"] = betas.into();
        }
        params
    } else if model["api"] == crate::claude_code::PROVIDER {
        crate::claude_code::request(connection, messages, definitions, options)?
    } else {
        if model["compat"]["supportsOpenAIGrammarTools"] == true {
            let history = messages[0]["_chatGrammarTools"].members();
            let tools = if messages[0].has_key("_chatGrammarTools") {
                history
            } else {
                definitions.members()
            };
            for tool in tools {
                if let Some(grammar) = crate::responses::GrammarTool::resolve(model, tool)? {
                    stream
                        .chat_grammar_properties
                        .insert(grammar.name.to_owned(), grammar.property.to_owned());
                }
            }
        }
        openai_request(
            connection,
            messages,
            definitions,
            options,
            &stream.chat_grammar_properties,
        )?
    };
    if let Some(shield) = &secret_shield {
        shield
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .scrub_request(&mut request)?;
    }
    if let Some(hook) = observer.filter(|h| h.listens("before_provider_request")) {
        if !warming && !sink.print_run.enter_request_hook() {
            return Err("Request aborted".into());
        }
        request = hook.dispatch(
            &object! {"type":"before_provider_request",payload:request},
            sink,
        )?;
    }
    if let Some(hooks) = options.sdk_hooks.filter(|hooks| hooks.has_payload()) {
        request = crate::model_call::hook_payload(hooks, &request, model, &sink.cancel)?;
    }
    if let Some(shield) = &secret_shield {
        shield
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .scrub_request(&mut request)?;
    }
    if !warming && !sink.print_run.request_ready() {
        return Err("Request aborted".into());
    }
    if model["api"] == "mistral-conversations" {
        crate::mistral::wire(&mut request);
    }
    if crate::google::uses_api(model)
        && (request["contents"].is_null()
            || (request["contents"].is_array() && request["contents"].is_empty()))
    {
        return Err("contents are required".into());
    }
    if model["api"] == crate::claude_code::PROVIDER {
        let host = stream.claude.clone();
        return crate::claude_code::complete(connection, &request, host, options.message_start, stream, sink);
    }
    let response_hook = observer.filter(|h| h.listens("after_provider_response"));
    let stream_hook = observer.filter(|h| h.listens("provider_stream_event"));
    let mut headers =
        connection.finish_headers(&request, options.cache_session(), &key, &header_options)?;
    let paid = timp
        .as_ref()
        .map(|_| crate::timp::PaidRequest::begin(options.cache_session, &request.dump()))
        .transpose()?;
    if let Some(paid) = &paid {
        headers.push(format!("Idempotency-Key: {}", paid.key));
    }
    if model["api"] == "anthropic-messages" {
        request.remove("betas");
        request["stream"] = true.into();
    }
    let cancel = sink.cancel.clone();
    let mistral = model["api"] == "mistral-conversations";
    let bedrock = model["api"] == "bedrock-converse-stream";
    let codex = model["api"] == "openai-codex-responses";
    let pi_messages = model["api"] == "pi-messages";
    let openai_nonstream =
        crate::stream::uses_openai_sdk(model) && !error_value_present(&request["stream"]);
    let include_headers = pi_messages
        || bedrock
        || mistral
        || codex
        || openai_nonstream
        || response_hook.is_some()
        || options.sdk_hooks.is_some_and(|hooks| hooks.has_response())
        || (matches!(
            connection.provider.as_str(),
            crate::freepi::PROVIDER_ID | crate::freepi::DEFENSE_PROVIDER_ID
        ) && crate::freepi::is_freepi_url(&connection.url));
    let url = if bedrock {
        let id = request.remove("modelId");
        crate::bedrock::auth::endpoint(
            model["baseUrl"].as_str(),
            id.as_str().ok_or("Missing Bedrock modelId")?,
            &connection.credential_env,
        )?
    } else {
        connection.inference_url(&key)?
    };
    if codex && connection.transport != "sse" {
        use crate::codex_responses::websocket;
        // A cached connection belongs to one account: its id, and the workspace and user. A
        // token that names no user is told apart by itself, so it is never shared.
        let workspace = crate::codex_responses::account_id(&key)
            .ok_or("Failed to extract accountId from token")?;
        let account = socket_key(&workspace, crate::codex_responses::identity(&key), connection.accounts.get(crate::plan_usage::CODEX), &key);
        let ws = websocket::Options::new(connection, options.cache_session(), &headers, &account)?;
        if let Some(result) = websocket::complete(
            ws,
            &request,
            &mut stream.responses,
            model,
            sink,
            stream_hook,
            options.sdk_hooks,
            options.message_start,
        )? {
            return Ok(result);
        }
    }
    let retry_provider_request = crate::google::uses_api(model)
        || matches!(
            model["api"].as_str(),
            Some(
                "anthropic-messages"
                    | "openai-completions"
                    | "openai-responses"
                    | "azure-openai-responses"
                    | "openai-codex-responses"
            )
        );
    let max_retries = if retry_provider_request && !warming {
        connection.provider_retries.max_retries
    } else {
        0
    };
    // Bedrock and Codex WebSocket transports own request signing or framing.
    let fetch_hooks = options
        .sdk_hooks
        .filter(|hooks| hooks.has_fetch() && !bedrock && (!codex || connection.transport == "sse"));
    let fetch_timeout = Duration::from_millis(connection.http_timeouts.request_ms());
    for attempt in 0..=max_retries {
        stream.freepi_skill_profile = None;
        stream.sent_at = crate::session::millis();
        let mut retry = false;
        let mut server_delay = None;
        let mut saw_http_error = false;
        let mut response_accepted = false;
        let mut may_be_paid = false;
        let mut response_skill_profile = None;
        let mut response;
        {
            let mut read_response = |reader: &mut dyn BufRead,
                                     head: Option<(u16, String, Value)>,
                                     headerless: bool|
             -> Result<(Value, String), Error> {
                let accepted = head
                    .as_ref()
                    .is_some_and(|(status, _, _)| (200..300).contains(status));
                response_accepted |= accepted;
                if let Some((status, reason, headers)) = head {
                    response_skill_profile = freepi_skill_profile_from_response(
                        &connection.provider,
                        crate::freepi::is_freepi_url(&url),
                        fetch_hooks.is_none(),
                        status,
                        &headers,
                    );
                    let response_on_error = mistral
                        || pi_messages
                        || bedrock
                        || (codex && connection.transport == "sse");
                    if (accepted || response_on_error)
                        && !crate::google::uses_api(model)
                        && let Some(hooks) = options.sdk_hooks.filter(|hooks| hooks.has_response())
                    {
                        hooks
                            .on_response(status, &headers, model, &cancel)
                            .map_err(crate::model_call::hook_error)?;
                    }
                    if accepted && timp.is_some() {
                        stream.timp_charge = headers["x-timp-charge"].as_str().and_then(|v| v.parse().ok());
                    }
                    if accepted && openai_nonstream {
                        let body = crate::stream::read_openai_nonstream_response(
                            reader, model, status, &headers,
                        )?;
                        if let Some(hook) = response_hook {
                            hook.dispatch(
                                &object! {"type":"after_provider_response",status:status,headers:headers},
                                sink,
                            )?;
                        }
                        return crate::stream::consume_openai_nonstream_response(
                            body,
                            stream,
                            model,
                            sink,
                            stream_hook,
                            options.message_start,
                        );
                    }
                    if bedrock {
                        stream.bedrock.set_request_id(&headers["x-amzn-requestid"]);
                    }
                    if let Some(hook) = response_hook {
                        hook.dispatch(
                            &object! {"type":"after_provider_response",status:status,headers:headers.clone()},
                            sink,
                        )?;
                    }
                    if !accepted {
                        saw_http_error = true;
                        let mut body = Vec::new();
                        reader.read_to_end(&mut body)?;
                        let body = String::from_utf8_lossy(&body);
                        let body = redact_provider_key(&body, &key);
                        if let Some(paid) = &paid {
                            may_be_paid = headers["x-should-retry"] == "false";
                            if status == 409 {
                                // The key belongs to another request and can never succeed.
                                paid.answered();
                            }
                            if let Some(error) = crate::timp::explain_error(status, &body, may_be_paid) {
                                return Err(error.into());
                            }
                        }
                        if retry_provider_request && attempt < max_retries {
                            retry = if codex {
                                codex_retryable_error(status, &body)
                            } else {
                                match headers["x-should-retry"].as_str() {
                                    Some("true") => true,
                                    Some("false") => false,
                                    _ => matches!(status, 408 | 409 | 429 | 500..),
                                }
                            };
                            if retry {
                                server_delay = classifier_http::server_delay(&headers);
                            }
                        }
                        let error: Error = if pi_messages {
                            stream
                                .pi_messages
                                .http_error(status, &reason, &body, &url, model)
                        } else if codex {
                            crate::codex_responses::http_error(status, &reason, &body)
                        } else if bedrock {
                            stream.bedrock.http_error(status, &reason, &headers, &body)
                        } else if mistral {
                            crate::mistral::http_error(status, &reason, &body).into()
                        } else {
                            native_http_error(model, status, &reason, &body)
                        };
                        return Err(match &key_hint {
                            Some(hint) if matches!(status, 401 | 403) => format!("{error}\n{hint}").into(),
                            _ => error,
                        });
                    }
                }
                if accepted
                    && !bedrock
                    && !pi_messages
                    && let Some(start) = options.message_start
                {
                    start.publish(None, sink)?;
                }
                crate::stream::read(
                    stream,
                    reader,
                    model,
                    sink,
                    stream_hook,
                    options.message_start,
                    headerless,
                    options.sdk_hooks,
                )
            };
            response = if let Some(hooks) = fetch_hooks {
                match hooks.fetch_stream(
                    &url,
                    headers_value(&headers),
                    &crate::unicode::sanitized_dump(&request),
                    &cancel,
                    Some(fetch_timeout),
                ) {
                    Ok(response) => {
                        let head = Some((response.status, response.reason, response.headers));
                        let mut reader = std::io::BufReader::new(response.body);
                        read_response(&mut reader, head, false)
                    }
                    Err(error) => {
                        let timed_out = matches!(error, crate::extensions::HookError::Timeout);
                        let aborted = matches!(error, crate::extensions::HookError::Aborted);
                        if aborted {
                            Err("Request aborted".into())
                        } else if !cancel.aborted() && attempt < max_retries {
                            retry = true;
                            Err(if timed_out {
                                "Request timed out.".into()
                            } else {
                                "Connection error.".into()
                            })
                        } else {
                            Err(if timed_out {
                                "Request timed out.".into()
                            } else {
                                "Connection error.".into()
                            })
                        }
                    }
                }
            } else {
                post_with_headers(
                    connection,
                    &url,
                    &request,
                    headers.clone(),
                    Some(&key),
                    include_headers,
                    &cancel,
                    |mut reader, head| {
                        let headerless = head.is_none();
                        read_response(&mut reader, head, headerless)
                    },
                )
            };
        }
        stream.freepi_skill_profile = response
            .is_ok()
            .then_some(response_skill_profile)
            .flatten();
        if let (Some(endpoint), Some(paid)) = (&timp, &paid) {
            crate::timp_proxy::refresh_balance(endpoint);
            if response.is_ok() {
                stream.timp_unknown += paid.answered();
            } else if stream.ended_with_error() && stream.timp_charge.is_some() {
                // This is the whole answer. A repetition would bring it again, or cost again.
                stream.timp_unknown += paid.answered();
                response = response.map_err(|error| {
                    format!("{}the answer ended with an error and is paid, so Typo did not repeat it. ({error})", crate::timp::FINAL).into()
                });
            } else {
                stream.timp_charge = None;
                stream.timp_failed = true;
                // curl's error 7 means that there was no connection, so the proxy got no request.
                let unsent = response.as_ref().is_err_and(|error| error.to_string().starts_with("curl: (7)"));
                // Also when the proxy ended before it sent any headers: it may have paid first.
                let sent = response_accepted || (!saw_http_error && !unsent);
                if sent || may_be_paid {
                    stream.timp_unknown += paid.cost_unknown();
                }
                if sent {
                    response = response.map_err(|error| format!("{}{error}", crate::timp::BROKE_OFF).into());
                }
            }
        }
        if cancel.aborted() {
            return response.map_err(|_| {
                if codex {
                    "Request was aborted".into()
                } else {
                    "Request aborted".into()
                }
            });
        }
        if response.is_ok() {
            return response;
        }
        if !retry
            && !(codex
                && codex_transport_retry(saw_http_error, response_accepted, attempt, max_retries))
        {
            return response;
        }
        let max_delay = connection.provider_retries.max_delay_ms;
        if let Some(delay) = server_delay
            && max_delay > 0
            && delay > max_delay as f64
        {
            let error = response.unwrap_err();
            let message = if codex {
                format!(
                    "Server requested {}s retry delay (max: {}s)",
                    (delay / 1000.0).ceil(),
                    max_delay.div_ceil(1000)
                )
            } else {
                format!(
                    "Server requested {}s retry delay (max: {}s). {error}",
                    (delay / 1000.0).ceil(),
                    max_delay.div_ceil(1000)
                )
            };
            return Err(message.into());
        }
        let delay = server_delay.unwrap_or_else(|| {
            if codex {
                codex_backoff_delay(attempt) as f64
            } else {
                let mut random = [0u8];
                let _ = getrandom::getrandom(&mut random);
                f64::from(500 << attempt.min(4)) * (1.0 - f64::from(random[0]) / 1020.0)
            }
        }) as u64;
        cancel.begin_retry();
        if !cancel.wait_for_retry(delay) {
            return Err("Request aborted".into());
        }
    }
    unreachable!("the final attempt returns its response")
}

pub(crate) fn post<T>(
    connection: &crate::connection::Connection,
    request: &json::JsonValue,
    cache_session: Option<&str>,
    cancel: &Cancellation,
    read: impl FnOnce(std::io::BufReader<http_idle::Reader>) -> Result<T, Error>,
) -> Result<T, Error> {
    let headers = connection.request_headers(request, cache_session)?;
    post_with_headers(
        connection,
        &connection.url,
        request,
        headers,
        None,
        false,
        cancel,
        |reader, _| read(reader),
    )
}

pub(crate) fn response_headers(
    reader: &mut impl std::io::BufRead,
) -> Result<(u16, String, json::JsonValue), Error> {
    let mut line = Vec::new();
    loop {
        line.clear();
        reader.read_until(b'\n', &mut line)?;
        let status = String::from_utf8_lossy(&line);
        let mut fields = status.split_ascii_whitespace();
        let protocol = fields.next().unwrap_or_default();
        if !protocol.starts_with("HTTP/") {
            return Err("Expected HTTP response status".into());
        }
        let code: u16 = fields
            .next()
            .ok_or("Missing HTTP response status")?
            .parse()?;
        let reason = fields.collect::<Vec<_>>().join(" ");
        let mut headers = json::JsonValue::new_object();
        loop {
            line.clear();
            if reader.read_until(b'\n', &mut line)? == 0 {
                return Err("Incomplete HTTP response headers".into());
            }
            if line == b"\r\n" || line == b"\n" {
                break;
            }
            let header = String::from_utf8_lossy(&line);
            if let Some((name, value)) = header.split_once(':') {
                let name = name.to_ascii_lowercase();
                let value = value.trim();
                headers[&name] = if let Some(previous) = headers[&name].as_str() {
                    format!("{previous}, {value}").into()
                } else {
                    value.into()
                };
            }
        }
        if !(100..200).contains(&code) || code == 101 {
            return Ok((code, reason, headers));
        }
    }
}

pub(crate) fn codex_backoff_delay(attempt: u32) -> u64 {
    (1000.0 * 2f64.powi(attempt as i32)) as u64
}

fn codex_retryable_error(status: u16, body: &str) -> bool {
    let terminal = [
        "gousagelimiterror",
        "freeusagelimiterror",
        "monthly usage limit reached",
        "available balance",
        "insufficient_quota",
        "out of budget",
        "quota exceeded",
        "billing",
    ];
    let lower = body.to_ascii_lowercase();
    if status == 429 && terminal.iter().any(|pattern| lower.contains(pattern)) {
        return false;
    }
    if matches!(status, 429 | 500 | 502 | 503 | 504) {
        return true;
    }
    [
        "rate limit",
        "rate_limit",
        "ratelimit",
        "overloaded",
        "service unavailable",
        "upstream connect",
        "connection refused",
    ]
    .iter()
    .any(|pattern| lower.contains(pattern))
}

struct TempBody(std::path::PathBuf);
impl TempBody {
    fn write(bytes: &[u8]) -> Result<Self, Error> {
        Self::write_as(bytes, "tmp")
    }
    fn write_as(bytes: &[u8], suffix: &str) -> Result<Self, Error> {
        let mut random = [0u8; 16];
        getrandom::getrandom(&mut random).map_err(|e| std::io::Error::other(e.to_string()))?;
        let path = std::env::temp_dir().join(format!(
            "typo-request-body-{:032x}.{suffix}",
            u128::from_ne_bytes(random)
        ));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&path)?;
        let temp = Self(path);
        file.write_all(bytes)?;
        Ok(temp)
    }
}
impl Drop for TempBody {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Whether `url` holds something `ps` must not show: a user and password, or a query
/// other than the ones Typo adds to pick an API.
fn url_is_private(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    authority.contains('@')
        || url.split_once('?').is_some_and(|(_, query)| {
            query.split('&').any(|pair| {
                let name = pair.split('=').next().unwrap_or("");
                !matches!(name, "" | "alt" | "beta" | "api-version")
            })
        })
}

fn curl_request(
    connection: &crate::connection::Connection,
    url: &str,
    request: &Value,
    headers: Vec<String>,
    include_headers: bool,
) -> Result<(std::process::Command, String, Option<TempBody>), Error> {
    let payload = crate::unicode::sanitized_dump(request);
    let mut config = if connection.descriptor["api"] == "bedrock-converse-stream" {
        let bearer = headers
            .iter()
            .any(|h| h.starts_with("Authorization: Bearer "));
        crate::bedrock::auth::transport(&connection.credential_env, url, bearer)?
    } else {
        String::new()
    };
    for h in headers {
        config.push_str(&format!("header = {}\n", config_value(&h)))
    }
    // curl 7.x limits a single --config line. JSON escaping can double its length.
    // Keep larger bodies in a private file until curl finishes reading them.
    // A full disk or a file size limit must not end the run: without the file the body
    // goes inline, uncompressed, which current curl accepts at any size we send.
    let file_body = if connection.descriptor["api"] == "openai-codex-responses" {
        let compressed = zstd::bulk::compress(payload.as_bytes(), 3)?;
        let file = TempBody::write(&compressed).ok();
        if file.is_some() {
            config.push_str("header = \"content-encoding: zstd\"\n");
        }
        file
    } else if payload.len() > 32 * 1024 {
        TempBody::write(payload.as_bytes()).ok()
    } else {
        None
    };
    let body_argument = match &file_body {
        Some(temp) => config_value(&format!("@{}", temp.0.display())),
        None => config_value(&payload),
    };
    config.push_str(&format!("data-binary = {body_argument}\n"));
    let private_url = url_is_private(url);
    if private_url {
        config.push_str(&format!("url = {}\n", config_value(url)));
    }
    let mut command = crate::process_env::command("curl");
    command.arg("--disable");
    if include_headers {
        command.args(["--include", "--suppress-connect-headers"]);
    } else {
        command.args(["--dump-header", "-", "--suppress-connect-headers"]);
    }
    if connection.provider == crate::timp::ID && crate::timp::is_local(url) {
        // Another computer must not see the prompt and the token on their way to this one.
        command.args(["--noproxy", "*"]);
    }
    // Without --globoff, `{a,b}` or `[1-3]` in a base URL sends several requests.
    // The unit test of a reply that stays open reads a pipe through file://.
    let protocols = if cfg!(test) { "=http,https,file" } else { "=http,https" };
    command.args(["--globoff", "--proto", protocols]);
    command.args([
        "--silent", "--show-error", "--no-buffer", "--fail-with-body", "--config", "-",
    ]);
    if !private_url {
        command.arg(url);
    }
    Ok((command, config, file_body))
}

fn post_with_headers<T>(
    connection: &crate::connection::Connection,
    url: &str,
    request: &json::JsonValue,
    headers: Vec<String>,
    account: Option<&str>,
    include_headers: bool,
    cancel: &Cancellation,
    read: impl FnOnce(
        std::io::BufReader<http_idle::Reader>,
        Option<(u16, String, json::JsonValue)>,
    ) -> Result<T, Error>,
) -> Result<T, Error> {
    use crate::freepi::{PRIVATE_PROVIDER_ID, private};
    private::require_route(&connection.provider, &connection.model, &connection.descriptor, url)?;
    let mut private_session = None;
    let (mut command, config, _file_body) = if connection.provider == PRIVATE_PROVIDER_ID {
        let key = account.ok_or("Private FreePi requires the chat transport.")?;
        let (input, session) = private::input(connection, request, key)?;
        // The temporary script contains only published code. Request data and
        // credentials go through stdin, never argv, an env var, or the file.
        let script = TempBody::write_as(private::BRIDGE.as_bytes(), "cjs")?;
        let mut node = crate::media_file::command("node");
        node.args(["--no-addons", "--no-warnings"]).arg(&script.0);
        private_session = Some(session);
        (node, input, Some(script))
    } else {
        curl_request(connection, url, request, headers, include_headers)?
    };
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    // Drain stderr while the transport runs so a chatty failure cannot fill the pipe and stall the
    // request; keep only the first 4 KiB for the error message.
    let stderr = child.stderr.take().map(|mut pipe| {
        std::thread::spawn(move || {
            use std::io::Read;
            let mut kept = Vec::new();
            let _ = (&mut pipe).take(4096).read_to_end(&mut kept);
            let _ = std::io::copy(&mut pipe, &mut std::io::sink());
            kept
        })
    });
    let mut stdin = child.stdin.take().ok_or("Missing transport pipe")?;
    let stdout = child.stdout.take().ok_or("Missing response pipe")?;
    let child = Arc::new(Mutex::new(child));
    let _active = cancel.track(&child)?;
    let http_timeouts = connection.http_timeouts.for_provider(&connection.provider);
    let watch = match http_idle::Watch::new(
        child.clone(),
        http_timeouts,
        connection.descriptor["api"].as_str().unwrap_or(""),
    ) {
        Ok(watch) => watch,
        Err(e) => {
            let mut c = child.lock().unwrap();
            let _ = c.kill();
            let _ = c.wait();
            return Err(e);
        }
    };
    let mut received_bytes = false;
    let response = (|| {
        stdin.write_all(config.as_bytes())?;
        drop(stdin);
        let mut reader = watch.reader(stdout);
        use std::io::BufRead;
        let start = reader.fill_buf()?;
        received_bytes = !start.is_empty();
        let has_headers =
            !start.is_empty() && (start.starts_with(b"HTTP/") || b"HTTP/".starts_with(start));
        let head = if include_headers || has_headers {
            Some(response_headers(&mut reader)?)
        } else {
            None
        };
        watch.headers_received();
        read(reader, head)
    })();
    let mut c = child.lock().unwrap();
    // Release transports that finish at a terminal event while their server keeps the socket open.
    // Other SSE parsers stop at `[DONE]` or a final event, or else read to the end of the
    // transport, where curl's exit status still counts.
    let stopped_early = private_session.is_none()
        && !watch.reached_eof()
        && matches!(
            connection.descriptor["api"].as_str(),
            Some(
                "openai-completions"
                    | "openai-responses"
                    | "azure-openai-responses"
                    | "mistral-conversations"
            )
        );
    let terminal_event_received = (stopped_early
        || matches!(
            connection.descriptor["api"].as_str(),
            Some("openai-codex-responses" | "pi-messages")
        ))
        && response.is_ok();
    if response.is_err() || terminal_event_received {
        let _ = c.kill();
    }
    drop(c);
    // Release the process mutex between polls so abort can interrupt a transport
    // that has closed stdout but has not exited yet.
    let status = loop {
        if let Some(status) = child.lock().unwrap().try_wait()? {
            break status;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    };
    if cancel.aborted() {
        return Err("Request aborted".into());
    }
    if let Some(failure) = watch.failure() {
        if connection.descriptor["api"] == "openai-codex-responses"
            && failure.starts_with("HTTP response headers timed out")
        {
            let ms = connection.http_timeouts.provider.unwrap_or_default();
            return Err(format!("Codex SSE response headers timed out after {ms}ms").into());
        }
        return Err(failure.into());
    }
    if let Some(session) = private_session {
        let kept = stderr.and_then(|thread| thread.join().ok()).unwrap_or_default();
        if !status.success() {
            let reason = match String::from_utf8_lossy(&kept).trim() {
                "E_ATTESTATION" => "The enclave did not pass verification.",
                "E_UNENCRYPTED" => "The enclave returned an unencrypted response.",
                "E_UPSTREAM" => "The gateway rejected the request. Check your login and model access.",
                "E_INCOMPLETE" => "The response ended before completion.",
                "E_E2EE" => "The encrypted response could not be verified.",
                _ => "Check Node.js 24, the pinned model, and your connection.",
            };
            return Err(format!("Private FreePi request failed. {reason} No public fallback was used.").into());
        }
        let value = response?;
        private::record_proof(&connection.descriptor["freepiTimp"], &session, &kept)?;
        return Ok(value);
    }
    // curl failed before the server sent anything (connection refused, DNS, proxy, TLS):
    // report curl's own message instead of the parser's "Stream ended" error. Exit 22 is an
    // HTTP error status, which the adapter reports from the response body.
    // This holds even when the parser accepted the empty stream (no finish_reason required).
    if !received_bytes && matches!(status.code(), Some(c) if c != 0 && c != 22) {
        let kept = stderr.and_then(|t| t.join().ok()).unwrap_or_default();
        let text = redact_url_credentials(String::from_utf8_lossy(&kept).trim());
        return Err(if text.is_empty() {
            format!("Provider request failed ({status})")
        } else {
            text
        }
        .into());
    }
    if !status.success() && response.is_ok() && !terminal_event_received {
        return Err(format!("Provider request failed ({status})").into());
    }
    response
}

#[cfg(test)]
mod curl_url_tests {
    use super::*;

    #[test]
    fn a_url_with_a_password_or_a_key_goes_through_stdin_and_is_not_globbed() {
        let connection = crate::connection::Connection::for_upstream_test(
            object! {provider:"test",id:"m",api:"openai-completions",baseUrl:"http://127.0.0.1/v1"},
            "off",
            None,
        );
        let request = |url: &str| {
            let (command, config, _body) =
                curl_request(&connection, url, &object! {}, vec![], false).unwrap();
            let args: Vec<String> = command
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect();
            (args, config)
        };
        for url in ["http://u:pw@127.0.0.1/v1/{a,b}", "https://a.test/v1?alt=sse&key=pw"] {
            let (args, config) = request(url);
            assert!(!args.iter().any(|arg| arg.contains("pw")), "{args:?}");
            assert!(args.iter().any(|arg| arg == "--globoff"), "{args:?}");
            assert!(config.contains(&format!("url = \"{url}\"\n")), "{config}");
        }
        let plain = "https://a.test/v1/messages?beta=true";
        let (args, config) = request(plain);
        assert_eq!(args.last().map(String::as_str), Some(plain));
        assert!(!config.contains("url = "), "{config}");
    }
}

#[cfg(test)]
mod upstream_tool_choice_tests;

/// Codex retries a request whose response never arrived. Once a response was
/// accepted, its events are already in the reply (and may hold tool calls), so
/// a second attempt would append to them and run those calls twice.
fn codex_transport_retry(
    saw_http_error: bool,
    response_accepted: bool,
    attempt: u32,
    max_retries: u32,
) -> bool {
    !saw_http_error && !response_accepted && attempt < max_retries
}

/// curl names the proxy URL in some errors, with or without a `scheme://` and sometimes in
/// quotes; hide everything before the last `@` of any word, so `user:password@` never shows.
fn redact_url_credentials(text: &str) -> String {
    static USERINFO: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"(^|[\s'"(\[=])((?:[A-Za-z][A-Za-z0-9+.-]*://)?)[^\s'"]*@"#).unwrap()
    });
    USERINFO.replace_all(text, "${1}${2}***@").into_owned()
}

#[cfg(test)]
mod transcript_tests {
    use super::*;
    use json::{JsonValue as Value, array};

    #[test]
    fn freepi_skill_profile_requires_public_origin_native_success_and_valid_header() {
        let profile = "0123456789abcdef01234567";
        let headers = object! {"x-freepi-skill-profile":profile};
        for provider in [crate::freepi::PROVIDER_ID, crate::freepi::DEFENSE_PROVIDER_ID] {
            assert_eq!(
                freepi_skill_profile_from_response(provider, true, true, 200, &headers),
                Some(profile.to_owned())
            );
        }
        for (provider, origin, native, status, headers) in [
            (
                crate::freepi::PRIVATE_PROVIDER_ID,
                true,
                true,
                200,
                headers.clone(),
            ),
            ("openai", true, true, 200, headers.clone()),
            (crate::freepi::PROVIDER_ID, false, true, 200, headers.clone()),
            (crate::freepi::PROVIDER_ID, true, false, 200, headers.clone()),
            (crate::freepi::PROVIDER_ID, true, true, 500, headers.clone()),
            (
                crate::freepi::PROVIDER_ID,
                true,
                true,
                200,
                object! {"x-freepi-skill-profile":"0123456789abcdef0123456G"},
            ),
            (crate::freepi::PROVIDER_ID, true, true, 200, Value::new_object()),
        ] {
            assert_eq!(
                freepi_skill_profile_from_response(provider, origin, native, status, &headers),
                None
            );
        }
    }

    #[test]
    fn chat_omits_empty_text_in_user_image_messages() {
        let model = object! {api:"openai-completions",input:["text","image"]};
        let transcript = array![object! {role:"user",content:[
            {type:"text",text:""},
            {type:"image",mimeType:"image/png",data:"ZmFrZQ=="},
            {type:"text",text:"describe this"}
        ]}];
        let (messages, _) = wire_context(&transcript, &model).unwrap();
        let wire = wire_messages(&messages, &model, false, false, &Default::default()).unwrap();
        assert_eq!(
            wire,
            array![object! {role:"user",content:[
                {type:"image_url",image_url:{url:"data:image/png;base64,ZmFrZQ=="}},
                {type:"text",text:"describe this"}
            ]}]
        );
    }

    #[test]
    fn curl_errors_hide_proxy_credentials() {
        assert_eq!(
            super::redact_url_credentials("curl: (5) Could not resolve proxy: http://bob:s3cret@px:8080/"),
            "curl: (5) Could not resolve proxy: http://***@px:8080/"
        );
        // No scheme, a malformed port, quoted, and a `/` in the password.
        assert_eq!(
            super::redact_url_credentials("curl: (5) Unsupported proxy syntax in 'bob:s3/cret@px:99x'"),
            "curl: (5) Unsupported proxy syntax in '***@px:99x'"
        );
        assert_eq!(super::redact_url_credentials("bob:s3cret@px:1"), "***@px:1");
    }

    #[test]
    fn refused_connection_reports_curl_error_not_stream_end() {
        let port = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let connection = crate::connection::Connection::for_upstream_test(
            object! {provider:"test",id:"m",api:"openai-completions",baseUrl:format!("http://127.0.0.1:{port}")},
            "off",
            None,
        );
        let error = post_with_headers(
            &connection,
            &format!("http://127.0.0.1:{port}/chat/completions"),
            &object! {},
            vec![],
            None,
            false,
            &Cancellation::default(),
            |_, _| -> Result<(), Error> { Err("Stream ended without finish_reason".into()) },
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("curl: (7)"), "{error}");
        assert!(!error.contains("finish_reason"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn cancellation_tracks_each_concurrent_transport_until_it_exits() {
        let cancel = Cancellation::default();
        let spawn = |command: &str, args: &[&str]| {
            Arc::new(Mutex::new(
                std::process::Command::new(command)
                    .args(args)
                    .spawn()
                    .unwrap(),
            ))
        };
        let retired = spawn("/bin/sh", &["-c", "exit 0"]);
        let first = spawn("/bin/sleep", &["5"]);
        let second = spawn("/bin/sleep", &["5"]);
        let retired_transport = cancel.track(&retired).unwrap();
        let _first = cancel.track(&first).unwrap();
        let _second = cancel.track(&second).unwrap();
        assert!(retired.lock().unwrap().wait().unwrap().success());
        drop(retired_transport);
        cancel.abort();
        assert!(!first.lock().unwrap().wait().unwrap().success());
        assert!(!second.lock().unwrap().wait().unwrap().success());
    }

    #[test]
    fn filters_pi_image_blocks_for_text_only_extension_providers() {
        let content = json::array![
            object! {"type":"image",mimeType:"image/png",data:"fixture"},
            object! {"type":"text",text:"kept"}
        ];
        assert_eq!(
            filter_images(&content, false, false, true).into_owned(),
            json::array![
                object! {"type":"text",text:"(tool image omitted: model does not support images)"},
                object! {"type":"text",text:"kept"}
            ]
        );
        assert_eq!(
            filter_images(&content, true, false, true).as_ref(),
            &content
        );
    }

    #[test]
    fn copilot_marks_tool_followups_and_images_and_keeps_overrides() {
        let messages = array![
            object! {role:"user",content:"analyze"},
            object! {role:"tool",content:[{type:"image_url"}]}
        ];
        let mut options = object! {"openai-intent":"custom"};
        copilot_headers(&mut options, &messages);
        assert_eq!(
            options,
            object! {"openai-intent":"custom","X-Initiator":"agent","Copilot-Vision-Request":"true"}
        );
        let mut options = object! {};
        copilot_headers(&mut options, &Value::new_array());
        assert_eq!(
            options,
            object! {"Openai-Intent":"conversation-edits","X-Initiator":"user"}
        );
    }

    #[test]
    fn midconversation_sections_and_tools_follow_model_capabilities() {
        let model = object! {api:"openai-completions",compat:{supportsMidConvoSystemMessages:true,supportsMidConvoToolAdditions:true}};
        let mut transcript = array![
            object! {role:"system",content:"start",timestamp:0,sections:{note:"original"},toolsAdded:array![object!{name:"read"}]},
            object! {role:"user",content:"hello"},
            object! {role:"system",content:"",timestamp:1,sections:{note:Value::Null,another:"replacement"},toolsAdded:array![object!{name:"write"}]}
        ];
        let (messages, tools) = wire_context(&transcript, &model).unwrap();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0]["function"]["name"], "read");
        assert_eq!(messages[2]["role"], "system");
        assert_eq!(messages[2]["tools"][0]["function"]["name"], "write");
        assert_eq!(
            messages[3]["content"],
            "Removed system prompt section \"note\".\n\nUpdated system prompt section \"another\":\n\nreplacement"
        );
        transcript[2]["toolsRemoved"] = array![object! {name:"read"}];
        let (messages, tools) = wire_context(&transcript, &model).unwrap();
        assert_eq!(messages.len(), 3);
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0]["function"]["name"], "write");
        let (messages, tools) = wire_context(&transcript, &Value::Null).unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0]["content"], "start\n\nreplacement");
        assert_eq!(tools[0]["function"]["name"], "write");
    }

    #[test]
    fn temp_body_uses_random_private_file_and_cleans_up() {
        let first = TempBody::write(b"secret-payload-1").unwrap();
        let second = TempBody::write(b"secret-payload-2").unwrap();
        assert_ne!(first.0, second.0);
        let first_path = first.0.clone();
        assert_eq!(std::fs::read(&first_path).unwrap(), b"secret-payload-1");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&first_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        drop(first);
        assert!(!first_path.exists());
    }
}

#[cfg(test)]
mod codex_retry_tests {
    use super::codex_transport_retry;

    #[test]
    fn a_reply_that_started_streaming_is_not_requested_again() {
        assert!(codex_transport_retry(false, false, 0, 1));
        assert!(!codex_transport_retry(false, true, 0, 1));
        assert!(!codex_transport_retry(true, false, 0, 1));
        assert!(!codex_transport_retry(false, false, 1, 1));
    }
}

#[cfg(test)]
mod grammar_replay_tests {
    #[test]
    fn a_call_without_the_grammar_argument_stays_a_function_call() {
        let messages = json::array![json::object! {role:"assistant",tool_calls:[{id:"call_1",type:"function",function:{name:"codemode",arguments:"{}"}}]}];
        let properties = [("codemode".to_owned(), "code".to_owned())].into();
        let model = json::object! {api:"openai-completions",id:"fixture"};
        let wire = super::wire_messages(&messages, &model, false, false, &properties).unwrap();
        assert_eq!(wire[0]["tool_calls"][0]["type"], "function");
    }
}

#[cfg(all(test, unix))]
mod open_response_tests {
    use std::io::{BufRead, Write};

    #[test]
    fn a_completed_reply_does_not_wait_for_the_response_to_close() {
        let dir = std::env::temp_dir().join(format!("typo-open-response-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let fifo = dir.join("response");
        assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
        let writer_path = fifo.clone();
        let (release, held) = std::sync::mpsc::channel::<()>();
        // curl reads a real pipe that stays open after the last event.
        let writer = std::thread::spawn(move || {
            let mut pipe = std::fs::OpenOptions::new().write(true).open(writer_path).unwrap();
            pipe.write_all(b"data: [DONE]\n\n").unwrap();
            let _ = held.recv_timeout(std::time::Duration::from_secs(8));
        });
        let connection = crate::connection::Connection::for_upstream_test(
            json::object! {api:"openai-completions",provider:"test",id:"fixture"},
            "off",
            None,
        );
        let started = std::time::Instant::now();
        let result = super::post_with_headers(
            &connection,
            &format!("file://{}", fifo.display()),
            &json::JsonValue::new_object(),
            Vec::new(),
            None,
            false,
            &Default::default(),
            |reader, _| {
                for line in reader.lines() {
                    if line? == "data: [DONE]" {
                        return Ok(());
                    }
                }
                Err("Stream ended".into())
            },
        );
        let elapsed = started.elapsed();
        let _ = release.send(());
        writer.join().unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        result.unwrap();
        assert!(elapsed < std::time::Duration::from_secs(5), "{elapsed:?}");
    }
}

/// The key of a cached Codex connection: the account's id, then its workspace and user, or
/// for a token without a user a digest of that token, so that two people never share one.
fn socket_key(workspace: &str, identity: Option<(String, String)>, account: Option<&str>, token: &str) -> String {
    use sha2::{Digest, Sha256};
    let who = match identity {
        Some((workspace, user)) => format!("{workspace}/{user}"),
        None => format!("{workspace}/token:{}", Sha256::digest(token.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect::<String>()),
    };
    format!("{}#{who}", account.unwrap_or("-"))
}

#[cfg(test)]
mod socket_key_tests {
    #[test]
    fn two_accounts_never_share_a_cached_connection() {
        let key = |identity: Option<(&str, &str)>, account, token| super::socket_key("w", identity.map(|(w, u)| (w.into(), u.into())), account, token);
        // Two people of one workspace whose tokens name no user: apart, by account and by token.
        assert_ne!(key(None, Some("ca"), "made-up-a"), key(None, Some("cb"), "made-up-b"));
        assert_ne!(key(None, None, "made-up-a"), key(None, None, "made-up-b"));
        assert_ne!(key(Some(("w", "u1")), Some("ca"), "t"), key(Some(("w", "u1")), Some("cb"), "t"));
        assert_eq!(key(Some(("w", "u1")), Some("ca"), "t1"), key(Some(("w", "u1")), Some("ca"), "t2"), "the same account reuses it");
    }
}
