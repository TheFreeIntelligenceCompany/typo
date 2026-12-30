//! Incremental decoder for OpenAI-compatible chat completion streams.
use crate::{Error, events::Events};
use json::{JsonValue as Value, object};
use std::{
    collections::{BTreeMap, HashMap},
    io::{self, BufRead},
    sync::{Arc, Mutex},
};

#[derive(Clone, Default)]
struct Tool {
    stream_index: Option<u64>,
    id: String,
    name: String,
    arguments: String,
    content_index: usize,
    input_property: Option<String>,
    input_started: bool,
    /// The last parsed preview of `arguments`, and the bytes behind it.
    preview: Option<Value>,
    previewed: usize,
}

impl Tool {
    fn block(&self, arguments: Value) -> Value {
        object! {"type":"toolCall",id:self.id.as_str(),name:self.name.as_str(),arguments:arguments}
    }

    fn publish_delta(&mut self, delta: &str, events: &Events) -> Result<(), Error> {
        events.native_tool_delta(self.content_index, delta, || {
            let arguments = self.preview_arguments();
            self.block(arguments)
        })
    }

    fn preview_arguments(&mut self) -> Value {
        if self.input_property.is_some() {
            return self.parsed_arguments();
        }
        if crate::stream_json::preview_due(&mut self.previewed, self.arguments.len()) {
            self.preview = None;
        }
        self.preview
            .get_or_insert_with(|| crate::stream_json::parse(&self.arguments))
            .clone()
    }

    fn parsed_arguments(&self) -> Value {
        if let Some(property) = &self.input_property {
            let mut arguments = Value::new_object();
            arguments[property] = self.arguments.as_str().into();
            return arguments;
        }
        crate::stream_json::parse(&self.arguments)
    }

    fn argument_delta(&mut self, input: &str) -> String {
        let Some(property) = &self.input_property else {
            return input.to_owned();
        };
        let escaped = Value::from(input).dump();
        let fragment = &escaped[1..escaped.len() - 1];
        if self.input_started {
            return fragment.to_owned();
        }
        self.input_started = true;
        format!("{{{}:\"{fragment}", Value::from(property.as_str()).dump())
    }
}
#[derive(Clone, Default)]
pub struct Stream {
    /// Validated FreePi skill profile from the latest successful native response.
    /// This is intentionally transient and is not serialized with the stream.
    pub(crate) freepi_skill_profile: Option<String>,
    /// The `Retry-After` of a refused request, in milliseconds.
    pub(crate) retry_after_ms: Option<f64>,
    pub(super) pi_messages: crate::pi_messages::Response,
    pub scripted: Option<Value>,
    pub(super) responses: crate::responses::Response,
    pub(crate) anthropic: crate::anthropic::Response,
    /// The session's Claude Code, for the replies of the session itself.
    pub(crate) claude: Option<crate::claude_code::Shared>,
    pub(super) bedrock: crate::bedrock::stream::Response,
    mistral: crate::mistral::Response,
    google: crate::google::Response,
    response_id: Option<String>,
    response_model: Option<String>,
    thinking: String,
    reasoning_details: Vec<Value>,
    thinking_index: Option<usize>,
    thinking_signature: Option<&'static str>,
    text: String,
    text_index: Option<usize>,
    next_index: usize,
    tools: Vec<Tool>,
    tool_indices: BTreeMap<u64, usize>,
    tool_ids: BTreeMap<String, usize>,
    pub(super) chat_grammar_properties: BTreeMap<String, String>,
    usage: Option<Value>,
    /// What TIMP charged for this answer, in micro-USDC.
    pub(crate) timp_charge: Option<u64>,
    /// TIMP brought no complete answer. A repetition brings the charge, if there is one.
    pub(crate) timp_failed: bool,
    /// Written to the message as `usage.timpUnknown`, see [`crate::timp::unknown`].
    pub(crate) timp_unknown: i64,
    /// Seconds from a FreePi reply's own cache report; 0 means it could not give an expiry.
    cache_seconds: Option<u64>,
    /// When the attempt now being read was sent. A retry sends again later than the message's own
    /// timestamp, and the cache lifetime counts from the attempt that was served.
    pub(super) sent_at: u64,
    raw_stop_reason: Option<String>,
    last_finish_error: Option<String>,
    secret_shield: Option<Arc<Mutex<crate::freepi::shield::SecretShield>>>,
    shield_restorers: HashMap<String, crate::freepi::shield::StreamRestorer>,
}
type Completion = (Value, String);
const MAX_SHIELD_RESTORERS: usize = 256;
fn restore_message(
    shield: Option<&Arc<Mutex<crate::freepi::shield::SecretShield>>>,
    message: &mut Value,
) {
    if let Some(shield) = shield {
        shield
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .restore_value(&mut message["content"]);
    }
}

#[cfg(test)]
mod secret_shield_tests {
    use super::*;

    fn parsed_packet(content: &str, arguments: &str) -> Value {
        let content = Value::from(content).dump();
        let arguments = Value::from(arguments).dump();
        json::parse(&format!(
            r#"{{"choices":[{{"delta":{{"content":{content},"tool_calls":[{{"function":{{"arguments":{arguments}}}}}]}}}}]}}"#
        ))
        .unwrap()
    }

    fn output<'a>(packet: &'a Value, key: &str) -> &'a str {
        if key == "content" {
            packet["choices"][0]["delta"]["content"].as_str().unwrap()
        } else {
            packet["choices"][0]["delta"]["tool_calls"][0]["function"]["arguments"]
                .as_str()
                .unwrap()
        }
    }

    fn stream_with_real_placeholder() -> (
        Arc<Mutex<crate::freepi::shield::SecretShield>>,
        String,
        String,
    ) {
        let shield = Arc::new(Mutex::new(
            crate::freepi::shield::SecretShield::new(true).unwrap(),
        ));
        let secret = format!("sk-ant-{}", "Q".repeat(32));
        let placeholder = shield.lock().unwrap().scrub(&secret);
        (shield, secret, placeholder)
    }

    #[test]
    fn streaming_content_and_tool_arguments_restore_only_for_attached_freepi_session() {
        let shield = Arc::new(Mutex::new(
            crate::freepi::shield::SecretShield::new(true).unwrap(),
        ));
        let secret = format!("sk-ant-{}", "Q".repeat(32));
        let placeholder = shield.lock().unwrap().scrub(&secret);
        let mut stream = Stream::default();
        stream.set_secret_shield(Some(Arc::clone(&shield)));
        let mut packet = json::parse(&format!(r#"{{"choices":[{{"delta":{{"content":"{placeholder}","tool_calls":[{{"function":{{"arguments":"{placeholder}"}}}}]}}}}]}}"#)).unwrap();
        stream.restore_secret_packet(&mut packet, true);
        assert_eq!(packet["choices"][0]["delta"]["content"], secret);
        assert_eq!(
            packet["choices"][0]["delta"]["tool_calls"][0]["function"]["arguments"],
            secret
        );
        let mut nonstream = Stream::default();
        nonstream.set_secret_shield(Some(Arc::clone(&shield)));
        let mut packet = json::parse(&format!(
            r#"{{"choices":[{{"message":{{"content":"{placeholder}","tool_calls":[{{"function":{{"arguments":"{placeholder}"}}}}]}}}}],"metadata":"{placeholder}"}}"#
        ))
        .unwrap();
        nonstream.restore_secret_packet(&mut packet, false);
        assert_eq!(packet["choices"][0]["message"]["content"], secret);
        assert_eq!(
            packet["choices"][0]["message"]["tool_calls"][0]["function"]["arguments"],
            secret
        );
        assert_eq!(packet["metadata"], placeholder);
        let mut other = Stream::default();
        other.set_secret_shield(None);
        let original = json::parse(&format!(
            r#"{{"choices":[{{"delta":{{"content":"{placeholder}"}}}}]}}"#
        ))
        .unwrap();
        let mut untouched = original.clone();
        other.restore_secret_packet(&mut untouched, true);
        assert_eq!(untouched, original);
    }

    fn assert_streamed_boundary(splits: &[usize]) {
        let (shield, secret, placeholder) = stream_with_real_placeholder();
        let mut pieces = Vec::new();
        let mut start = 0;
        for end in splits
            .iter()
            .copied()
            .chain(std::iter::once(placeholder.len()))
        {
            pieces.push(&placeholder[start..end]);
            start = end;
        }
        let mut stream = Stream::default();
        stream.set_secret_shield(Some(shield));
        let mut streamed_text = String::new();
        let mut streamed_arguments = String::new();
        for (index, piece) in pieces.iter().enumerate() {
            let content = if index == 0 {
                format!("visible {piece}")
            } else if index + 1 == pieces.len() {
                format!("{piece} end")
            } else {
                (*piece).to_owned()
            };
            let arguments = if index == 0 {
                format!("{{\"secret\":\"{piece}")
            } else if index + 1 == pieces.len() {
                format!("{piece}\"}}")
            } else {
                (*piece).to_owned()
            };
            let mut packet = parsed_packet(&content, &arguments);
            let short = index > 0;
            assert_eq!(
                matches!(packet["choices"][0]["delta"]["content"], Value::Short(_)),
                short
            );
            assert_eq!(
                matches!(
                    packet["choices"][0]["delta"]["tool_calls"][0]["function"]["arguments"],
                    Value::Short(_)
                ),
                short
            );
            stream.restore_secret_packet(&mut packet, true);
            streamed_text.push_str(output(&packet, "content"));
            streamed_arguments.push_str(output(&packet, "arguments"));
        }
        assert_eq!(streamed_text, format!("visible {secret} end"));
        assert_eq!(streamed_arguments, format!("{{\"secret\":\"{secret}\"}}"));
    }

    #[test]
    fn streaming_restores_long_to_short_and_short_to_short_boundaries() {
        let (shield, _, placeholder) = stream_with_real_placeholder();
        drop(shield);
        assert_streamed_boundary(&[placeholder.len() - 4]);
        assert_streamed_boundary(&[placeholder.len() - 4, placeholder.len() - 2]);
    }

    #[test]
    fn shield_preserves_json_escaping_in_function_arguments() {
        let shield = Arc::new(Mutex::new(
            crate::freepi::shield::SecretShield::new(true).unwrap(),
        ));
        let secret = r#"password="test-value\path""#;
        let placeholder = shield.lock().unwrap().scrub(secret);
        assert_ne!(placeholder, secret);
        for streaming in [false, true] {
            let mut stream = Stream::default();
            stream.set_secret_shield(Some(Arc::clone(&shield)));
            let mut packet =
                parsed_packet(&placeholder, &object! {value:placeholder.as_str()}.dump());
            stream.restore_secret_packet(&mut packet, streaming);
            assert_eq!(output(&packet, "content"), secret);
            let args = json::parse(output(&packet, "arguments")).expect("valid restored JSON");
            assert_eq!(args["value"], secret);
        }
    }

    #[test]
    fn shield_handles_arbitrary_prefix_splits_and_a_final_literal_bracket() {
        let (shield, secret, token) = stream_with_real_placeholder();
        let mut stream = Stream::default();
        stream.set_secret_shield(Some(shield));
        let events = Events::new(false);
        let mut text = String::new();
        for byte in token.as_bytes().chunks(1) {
            let mut packet = parsed_packet(std::str::from_utf8(byte).unwrap(), "");
            packet["choices"][0]["delta"].remove("tool_calls");
            stream.restore_secret_packet(&mut packet, true);
            text.push_str(output(&packet, "content"));
            stream.delta(&packet, &Value::Null, &events).unwrap();
        }
        assert_eq!(text, secret);
        let mut tail = parsed_packet(" array[", "");
        tail["choices"][0]["delta"].remove("tool_calls");
        stream.restore_secret_packet(&mut tail, true);
        stream.delta(&tail, &Value::Null, &events).unwrap();
        let (reply, _) = stream.finish(&events, false).unwrap();
        assert_eq!(reply["content"], format!("{secret} array["));
    }

    #[test]
    fn interleaved_function_calls_keep_separate_secret_fragments() {
        let (shield, secret, token) = stream_with_real_placeholder();
        let mut stream = Stream::default();
        stream.set_secret_shield(Some(shield));
        let (head, tail) = token.split_at(token.len() - 2);
        let mut arguments = [String::new(), String::new()];
        for (index, part) in [(0usize, head), (1, head), (0, tail), (1, tail)] {
            let mut packet = parsed_packet("", part);
            packet["choices"][0]["delta"]["tool_calls"][0]["index"] = index.into();
            stream.restore_secret_packet(&mut packet, true);
            arguments[index].push_str(output(&packet, "arguments"));
        }
        assert_eq!(arguments, [secret.clone(), secret]);
    }
}

impl Stream {
    pub(crate) fn set_secret_shield(
        &mut self,
        shield: Option<Arc<Mutex<crate::freepi::shield::SecretShield>>>,
    ) {
        self.secret_shield = shield;
        self.shield_restorers.clear();
    }

    fn restore_secret_packet(&mut self, packet: &mut Value, streaming: bool) {
        let Some(shield) = self.secret_shield.as_ref().map(Arc::clone) else {
            return;
        };
        fn walk(
            value: &mut Value,
            path: &str,
            shield: &Arc<Mutex<crate::freepi::shield::SecretShield>>,
            restorers: &mut HashMap<String, crate::freepi::shield::StreamRestorer>,
            streaming: bool,
            data: bool,
        ) {
            match value {
                Value::String(_) | Value::Short(_) => {
                    let text = value.as_str().unwrap_or_default();
                    // Function arguments are JSON *inside* a JSON string. Only
                    // values restored into that string need the second escape.
                    let encoded = path.ends_with(".function.arguments")
                        || path.ends_with(".function_call.arguments");
                    let restored = if streaming
                        && (restorers.len() < MAX_SHIELD_RESTORERS || restorers.contains_key(path))
                    {
                        restorers
                            .entry(path.to_owned())
                            .or_insert_with(|| {
                                crate::freepi::shield::StreamRestorer::new(Arc::clone(shield))
                            })
                            .push_fragment(text, encoded)
                    } else {
                        shield
                            .lock()
                            .unwrap_or_else(|error| error.into_inner())
                            .restore_fragment(text, encoded)
                    };
                    *value = restored.into();
                }
                Value::Array(items) => {
                    for (position, item) in items.iter_mut().enumerate() {
                        // A delta may contain only a subset of parallel calls.
                        // Use the provider's call index across packets.
                        let index = if path.ends_with(".tool_calls") {
                            item["index"].as_u64().unwrap_or(position as u64)
                        } else {
                            position as u64
                        };
                        walk(
                            item,
                            &format!("{path}[{index}]"),
                            shield,
                            restorers,
                            streaming,
                            data,
                        );
                    }
                }
                Value::Object(fields) => {
                    if fields["type"] == "image" || fields["type"] == "image_url" {
                        return;
                    }
                    for (key, child) in fields.iter_mut() {
                        if data || crate::freepi::shield::content_key(key) {
                            walk(
                                child,
                                &format!("{path}.{key}"),
                                shield,
                                restorers,
                                streaming,
                                data || matches!(key, "arguments" | "input"),
                            );
                        }
                    }
                }
                _ => {}
            }
        }
        walk(
            packet,
            "$",
            &shield,
            &mut self.shield_restorers,
            streaming,
            false,
        );
    }

    /// Did the answer end with a reason that is an error?
    pub(crate) fn ended_with_error(&self) -> bool {
        self.last_finish_error.is_some()
    }

    fn delta(&mut self, chunk: &Value, model: &Value, events: &Events) -> Result<(), Error> {
        if self.response_id.is_none() {
            self.response_id = chunk["id"]
                .as_str()
                .filter(|id| !id.is_empty())
                .map(str::to_owned);
        }
        if self.response_model.is_none() {
            self.response_model = chunk["model"]
                .as_str()
                .filter(|id| !id.is_empty() && model["id"] != *id)
                .map(str::to_owned);
        }
        let choice = &chunk["choices"][0];
        let usage = if chunk["usage"].is_null() {
            &choice["usage"]
        } else {
            &chunk["usage"]
        };
        if usage.is_object() {
            self.usage = Some(usage.clone());
            events.set_usage(crate::session_message::normalized_usage(usage, model));
        }
        // `timp up` names the charge in a header only if it knows it before the first byte.
        if model["provider"] == crate::timp::ID
            && let Some(charge) = chunk["timp"]["actual_charge"].as_u64()
        {
            self.timp_charge = Some(charge);
        }
        if chunk.has_key("freepi_cache")
            && model["provider"]
                .as_str()
                .is_some_and(crate::freepi::is_freepi_provider)
        {
            self.cache_seconds = Some(crate::freepi::api::effective_cache_seconds(
                &chunk["freepi_cache"],
            ));
        }
        if model["api"] != "openai-completions" && !chunk["error"].is_null() {
            return Err(chunk["error"]["message"]
                .as_str()
                .unwrap_or("Provider stream error")
                .to_owned()
                .into());
        }
        if let Some(reason) = choice["finish_reason"].as_str().filter(|s| !s.is_empty()) {
            self.raw_stop_reason = Some(reason.to_owned());
            if !matches!(
                reason,
                "stop" | "end" | "length" | "function_call" | "tool_calls"
            ) {
                self.last_finish_error = Some(reason.to_owned());
            }
        }
        let delta = &choice["delta"];
        if let Some(text) = delta["content"].as_str().filter(|s| !s.is_empty()) {
            self.text_delta(text, events)?;
        }
        if let Some((field, thinking)) = ["reasoning_content", "reasoning", "reasoning_text"]
            .into_iter()
            .filter_map(|field| Some((field, delta[field].as_str()?)))
            .find(|(_, s)| !s.is_empty())
        {
            let signature = crate::chat_reasoning::reasoning_field(model, field);
            self.thinking_delta(signature, thinking, events)?;
        }
        for part in delta["tool_calls"].members() {
            self.tool_delta(part, events)?;
        }
        for detail in delta["reasoning_details"]
            .members()
            .filter(|d| crate::chat_reasoning::valid_detail(d))
        {
            self.start_thinking("", events)?;
            crate::chat_reasoning::append(&mut self.reasoning_details, detail);
        }
        Ok(())
    }

    fn text_delta(&mut self, text: &str, events: &Events) -> Result<(), Error> {
        let index = match self.text_index {
            Some(i) => i,
            None => {
                let i = self.next_index;
                self.next_index += 1;
                self.text_index = Some(i);
                events.update(object! {"type":"text_start",contentIndex:i})?;
                i
            }
        };
        crate::unicode::push_joined(&mut self.text, text);
        events.update(object! {"type":"text_delta",contentIndex:index,delta:text})?;
        Ok(())
    }

    fn thinking_delta(
        &mut self,
        signature: &'static str,
        thinking: &str,
        events: &Events,
    ) -> Result<(), Error> {
        let index = self.start_thinking(signature, events)?;
        crate::unicode::push_joined(&mut self.thinking, thinking);
        events.update(object! {"type":"thinking_delta",contentIndex:index,delta:thinking})?;
        Ok(())
    }

    fn tool_delta(&mut self, part: &Value, events: &Events) -> Result<(), Error> {
        let index = part["index"].as_u64();
        let id = part["id"].as_str().filter(|id| !id.is_empty());
        let function = &part["function"];
        let custom = &part["custom"];
        let name = function["name"]
            .as_str()
            .or_else(|| custom["name"].as_str());
        let position = index
            .and_then(|index| self.tool_indices.get(&index).copied())
            .or_else(|| id.and_then(|id| self.tool_ids.get(id).copied()))
            .unwrap_or(self.tools.len());
        let is_new = position == self.tools.len();
        if is_new {
            self.tools.push(Tool {
                content_index: self.next_index,
                ..Tool::default()
            });
            self.next_index += 1;
        }
        let tool = &mut self.tools[position];
        if let Some(index) = index
            && tool.stream_index.is_none()
        {
            self.tool_indices.insert(index, position);
            tool.stream_index = Some(index);
        }
        if let Some(id) = id {
            if tool.id.is_empty() {
                tool.id.push_str(id);
            }
            self.tool_ids.insert(id.to_owned(), position);
        }
        if let Some(name) = name
            && tool.name.is_empty()
        {
            tool.name.push_str(name);
        }
        if function.is_null() && custom.is_object() && tool.input_property.is_none() {
            tool.arguments.clear();
            tool.input_property = Some(
                self.chat_grammar_properties
                    .get(&tool.name)
                    .cloned()
                    .unwrap_or_else(|| "input".into()),
            );
        }
        let i = tool.content_index;
        if is_new {
            events.update(object! {"type":"toolcall_start",contentIndex:i,id:tool.id.as_str(),toolName:tool.name.as_str()})?;
        }
        let delta = if let Some(args) = function["arguments"]
            .as_str()
            .filter(|args| !args.is_empty())
        {
            crate::unicode::push_joined(&mut tool.arguments, args);
            args.to_owned()
        } else if let Some(args) = custom["input"].as_str().filter(|args| !args.is_empty())
            && tool.input_property.is_some()
        {
            crate::unicode::push_joined(&mut tool.arguments, args);
            tool.argument_delta(args)
        } else {
            String::new()
        };
        tool.publish_delta(&delta, events)
    }

    fn start_thinking(&mut self, field: &'static str, events: &Events) -> Result<usize, Error> {
        if let Some(index) = self.thinking_index {
            return Ok(index);
        }
        let index = self.next_index;
        self.next_index += 1;
        self.thinking_index = Some(index);
        self.thinking_signature = Some(field);
        events.update(object! {"type":"thinking_start",contentIndex:index})?;
        Ok(index)
    }

    /// Pi's pi-messages adapter reports transport failures as a fresh error
    /// message. Only a terminal `done`/`error` event keeps streamed blocks.
    /// Whether the arguments of a tool call in this reply break off, so none of its calls may run.
    pub(crate) fn cut_off_call(&self) -> bool {
        self.tools.iter().any(|tool| tool.input_property.is_none() && crate::stream_json::cut_off(&tool.arguments))
            || self.mistral.cut_off_call()
            || self.responses.cut_off_call
            || self.anthropic.cut_off_call
            || self.bedrock.cut_off_call
            || self.pi_messages.cut_off_call
    }

    pub fn discards_partial_on_failure(&self, model: &Value) -> bool {
        model["api"] == "pi-messages" && !self.pi_messages.terminal()
    }

    /// Build the transcript in the same block order clients saw while streaming.
    pub fn finish_message(mut self, message: &mut Value, model: &Value) {
        self.responses.complete_arguments();
        self.mistral.complete_arguments();
        self.snapshot_message(message, model);
    }

    /// `finish_message` for a reply still streaming: previews of arguments may lag.
    fn snapshot_message(self, message: &mut Value, model: &Value) {
        let shield = self.secret_shield.as_ref().map(Arc::clone);
        if let Some(scripted) = self.scripted {
            for (key, value) in scripted.entries() {
                message[key] = value.clone();
            }
            restore_message(shield.as_ref(), message);
            return;
        }
        if model["api"] == "pi-messages" {
            self.pi_messages.apply(message);
            restore_message(shield.as_ref(), message);
            return;
        }
        if crate::responses::uses_api(model) {
            self.responses.apply(message);
            restore_message(shield.as_ref(), message);
            return;
        }
        if crate::google::uses_api(model) {
            self.google.apply(message);
            restore_message(shield.as_ref(), message);
            return;
        }
        if model["api"] == "bedrock-converse-stream" {
            self.bedrock.apply(message);
            restore_message(shield.as_ref(), message);
            return;
        }
        if model["api"] == "mistral-conversations" {
            self.mistral.apply(message);
            restore_message(shield.as_ref(), message);
            return;
        }
        if matches!(model["api"].as_str(), Some("anthropic-messages" | crate::claude_code::PROVIDER)) {
            self.anthropic.apply(message, model);
            restore_message(shield.as_ref(), message);
            return;
        }
        let mut blocks = vec![Value::Null; self.next_index];
        if let Some(i) = self.text_index {
            blocks[i] = object! {"type":"text",text:self.text};
        }
        if let Some(i) = self.thinking_index {
            let signature = if self.reasoning_details.is_empty() {
                self.thinking_signature.unwrap_or_default().to_owned()
            } else {
                Value::from(self.reasoning_details).dump()
            };
            blocks[i] =
                object! {"type":"thinking",thinking:self.thinking,thinkingSignature:signature};
        }
        for tool in &self.tools {
            blocks[tool.content_index] = tool.block(tool.parsed_arguments());
        }
        message["content"] = blocks.into();
        if let Some(reason) = self.raw_stop_reason {
            message["rawStopReason"] = reason.into();
        }
        if let Some(reason) = self.last_finish_error {
            message["errorMessage"] = format!("Provider finish_reason: {reason}").into();
        }
        if let Some(id) = self.response_id {
            message["responseId"] = id.into();
        }
        if let Some(id) = self.response_model {
            message["responseModel"] = id.into();
        }
        if let Some(usage) = &self.usage {
            message["usage"] = crate::session_message::normalized_usage(usage, model);
        }
        if let Some(charge) = self.timp_charge {
            // The price list only allows an estimate. This is what the wallet paid.
            message["usage"]["cost"]["total"] = (charge as f64 / 1e6).into();
            message["usage"]["timpCharge"] = charge.into();
        } else if self.timp_failed && message["usage"].is_object() {
            message["usage"]["cost"]["total"] = 0.into();
        }
        if self.timp_unknown != 0 && message["usage"].is_object() {
            message["usage"]["timpUnknown"] = self.timp_unknown.into();
        }
        restore_message(shield.as_ref(), message);
        if let Some(seconds) = self.cache_seconds {
            message["cacheSeconds"] = seconds.into();
            message["cacheSentAt"] = self.sent_at.into();
        }
    }

    pub(crate) fn publish_updates(
        &self,
        model: &Value,
        events: &Events,
        failure: Option<&Error>,
    ) -> Result<(), Error> {
        events.publish_message_updates(|partial| {
            if crate::responses::uses_api(model) {
                self.responses
                    .clone()
                    .apply_partial(partial, model, failure);
                return;
            }
            if matches!(model["api"].as_str(), Some("anthropic-messages" | crate::claude_code::PROVIDER)) {
                self.anthropic.apply_partial(partial, model);
                return;
            }
            self.clone().snapshot_message(partial, model);
            if crate::google::uses_api(model) {
                partial["stopReason"] = self.google.stop_reason().into();
                return;
            }
            if model["api"] == "mistral-conversations" {
                partial["stopReason"] = self.mistral.stop_reason().into();
                return;
            }
            let reason = match partial["rawStopReason"].as_str() {
                Some(reason)
                    if model["api"] == "openai-completions"
                        && self.last_finish_error.as_deref() == Some(reason) =>
                {
                    "error"
                }
                Some("stop" | "end" | "end_turn" | "stop_sequence" | "pause_turn" | "STOP") => {
                    "stop"
                }
                Some(
                    "length"
                    | "max_tokens"
                    | "model_length"
                    | "model_context_window_exceeded"
                    | "MAX_TOKENS",
                ) => "length",
                Some("tool_calls" | "function_call" | "tool_use") => "toolUse",
                _ => return,
            };
            partial["stopReason"] = reason.into();
        })
    }

    // A trailing "[" or another partial prefix can be ordinary text. Flush it
    // through the same event path before emitting the final content blocks.
    fn flush_secret_tails(&mut self, events: &Events) -> Result<(), Error> {
        if self.shield_restorers.is_empty() {
            return Ok(());
        }
        let mut restorers = std::mem::take(&mut self.shield_restorers);
        for field in [
            "content",
            "reasoning_content",
            "reasoning",
            "reasoning_text",
        ] {
            let Some(restorer) = restorers.get_mut(&format!("$.choices[0].delta.{field}")) else {
                continue;
            };
            let tail = restorer.flush();
            if tail.is_empty() {
                continue;
            }
            if field == "content" {
                self.text_delta(&tail, events)?;
            } else {
                self.thinking_delta(field, &tail, events)?;
            }
        }
        for (&index, &slot) in &self.tool_indices {
            let path = format!("$.choices[0].delta.tool_calls[{index}].function.arguments");
            if let Some(restorer) = restorers.get_mut(&path) {
                let tail = restorer.flush();
                if !tail.is_empty() {
                    let tool = &mut self.tools[slot];
                    tool.arguments.push_str(&tail);
                    tool.publish_delta(&tail, events)?;
                }
            }
        }
        Ok(())
    }

    fn finish(&mut self, events: &Events, require_reason: bool) -> Result<Completion, Error> {
        self.flush_secret_tails(events)?;
        let mut ends = Vec::new();
        if let Some(i) = self.text_index {
            ends.push((
                i,
                object! {"type":"text_end",contentIndex:i,content:self.text.as_str()},
                None,
            ));
        }
        if let Some(i) = self.thinking_index {
            ends.push((
                i,
                object! {"type":"thinking_end",contentIndex:i,content:self.thinking.as_str()},
                None,
            ));
        }
        let mut calls = Value::new_array();
        for tool in &self.tools {
            let i = tool.content_index;
            let parsed = tool.parsed_arguments();
            let args = parsed.dump();
            let close = tool.input_property.as_ref().map(|_| {
                let delta = if tool.input_started {
                    "\"}".into()
                } else {
                    args.clone()
                };
                (tool.clone(), delta)
            });
            ends.push((
                i,
                object! {"type":"toolcall_end",contentIndex:i,toolCall:tool.block(parsed)},
                close,
            ));
            calls.push(object!{"type":"function",id:tool.id.as_str(),function:object!{name:tool.name.as_str(),arguments:args}})?;
        }
        ends.sort_unstable_by_key(|(i, _, _)| *i);
        events.begin_chat_content_sweep();
        for (_, event, close) in ends {
            if let Some((mut tool, delta)) = close {
                tool.publish_delta(&delta, events)?;
            }
            events.update(event)?;
        }
        let mut reply = object! {role:"assistant",content:if self.text_index.is_none() && !calls.is_empty(){Value::Null}else{self.text.as_str().into()}};
        if !self.thinking.is_empty() {
            reply["reasoning"] = self.thinking.as_str().into();
        }
        if !calls.is_empty() {
            reply["tool_calls"] = calls
        }
        let reason = match self.raw_stop_reason.as_deref() {
            Some(reason) if self.last_finish_error.as_deref() == Some(reason) => {
                return Err(format!("Provider finish_reason: {reason}").into());
            }
            Some(reason) => reason,
            None if require_reason => return Err("Stream ended without finish_reason".into()),
            None if self.tools.is_empty() => "stop",
            None => "tool_calls",
        };
        Ok((reply, reason.to_owned()))
    }
}

/// A CR terminates a line immediately. Consume an optional LF on the next read
/// so an open stream can dispatch a CR-delimited event before more bytes arrive.
fn event_line(
    input: &mut impl BufRead,
    line: &mut Vec<u8>,
    after_cr: &mut bool,
) -> io::Result<bool> {
    line.clear();
    if std::mem::take(after_cr) && input.fill_buf()?.first() == Some(&b'\n') {
        input.consume(1);
    }
    loop {
        let bytes = input.fill_buf()?;
        if bytes.is_empty() {
            return Ok(!line.is_empty());
        }
        if let Some(end) = bytes.iter().position(|b| matches!(b, b'\r' | b'\n')) {
            line.extend_from_slice(&bytes[..end]);
            *after_cr = bytes[end] == b'\r';
            input.consume(end + 1);
            return Ok(true);
        }
        let count = bytes.len();
        line.extend_from_slice(bytes);
        input.consume(count);
    }
}

pub(crate) fn uses_openai_sdk(model: &Value) -> bool {
    matches!(
        model["api"].as_str(),
        Some("openai-completions" | "openai-responses" | "azure-openai-responses")
    )
}

pub(crate) fn read_openai_nonstream_response(
    mut input: impl BufRead,
    model: &Value,
    status: u16,
    headers: &Value,
) -> Result<Option<Value>, Error> {
    let content_type = headers["content-type"].as_str().unwrap_or_default();
    let (media_type, _) = content_type.split_once(';').unwrap_or((content_type, ""));
    let media_type = media_type.trim().to_ascii_lowercase();
    let json_body = media_type.contains("application/json") || media_type.ends_with("+json");
    let body = if status == 204 {
        Some(Value::Null)
    } else if json_body && headers["content-length"] == "0" {
        None
    } else {
        let mut bytes = Vec::new();
        input.read_to_end(&mut bytes)?;
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
        let text = String::from_utf8_lossy(bytes);
        if json_body {
            if text.is_empty() {
                None
            } else {
                Some(json::parse(&text).map_err(|error| match error {
                    json::Error::UnexpectedEndOfJson => "JSON Parse error: Unexpected EOF".into(),
                    _ => {
                        let identifier: String = text
                            .trim_start()
                            .chars()
                            .take_while(|c| c.is_ascii_alphabetic() || *c == '_')
                            .collect();
                        if identifier.is_empty()
                            || ["null", "true", "false"]
                                .iter()
                                .any(|token| identifier.starts_with(token))
                        {
                            "JSON Parse error: Unable to parse JSON string".into()
                        } else {
                            format!("JSON Parse error: Unexpected identifier \"{identifier}\"")
                        }
                    }
                })?)
            }
        } else {
            Some(Value::from(text.as_ref()))
        }
    };
    if crate::responses::uses_api(model) {
        let Some(value) = body
            .as_ref()
            .filter(|value| value.is_array() || value.is_object())
        else {
            return Err("rsp is not an Object. (evaluating '\"object\" in rsp')".into());
        };
        // The Responses SDK reads output_text before invoking the response hook.
        if value["object"] == "response" && value["output"].is_null() {
            let output = if value.has_key("output") {
                "null"
            } else {
                "undefined"
            };
            return Err(format!("{output} is not an object (evaluating 'rsp.output')").into());
        }
    }
    Ok(body)
}

pub(crate) fn consume_openai_nonstream_response(
    body: Option<Value>,
    stream: &mut Stream,
    model: &Value,
    events: &Events,
    observer: Option<&crate::extensions::ProviderObserver>,
    start: Option<&crate::provider::MessageStart>,
) -> Result<Completion, Error> {
    let responses = crate::responses::uses_api(model);
    let observe = |data: &Value, events: &Events| -> Result<(), Error> {
        if let Some(observer) = observer {
            observer.dispatch(&object! {"type":"provider_stream_event",provider:model["provider"].clone(),api:model["api"].clone(),model:model["id"].clone(),data:data.clone()},events)?;
        }
        Ok(())
    };
    match body {
        None => return Err("undefined is not an object (evaluating 'openaiStream')".into()),
        Some(Value::Null) => return Err("null is not an object (evaluating 'openaiStream')".into()),
        Some(Value::Array(packets)) => {
            if start.is_some() {
                events.buffer_updates();
            }
            for mut packet in packets {
                stream.restore_secret_packet(&mut packet, false);
                observe(&packet, events)?;
                if responses {
                    if packet.is_null() {
                        return Err("null is not an object (evaluating 'event.type')".into());
                    }
                    stream.responses.event(&packet, model, events)?;
                } else {
                    stream.delta(&packet, model, events)?;
                }
            }
        }
        Some(text) if text.is_string() => {
            let text = text.as_str().unwrap_or_default();
            if text.chars().nth(1).is_some()
                && let Some(start) = start
            {
                start.publish(None, events)?;
            }
            if observer.is_some() {
                for character in text.chars() {
                    observe(&Value::from(character.to_string()), events)?;
                }
            }
        }
        Some(_) => {
            let item = if responses { "event" } else { "chunk" };
            return Err(format!(
                "undefined is not a function (near '...{item} of openaiStream...')"
            )
            .into());
        }
    }
    if responses {
        stream.responses.finish(model)
    } else {
        stream.finish(events, true)
    }
}

/// The message of `body["error"]`, led by its numeric code: that tells whether trying again can help.
pub(crate) fn coded_message(body: &Value, fallback: &str) -> String {
    let said = body["error"]["message"].as_str().filter(|text| !text.is_empty()).unwrap_or(fallback);
    match body["error"]["code"].as_u32() {
        Some(code) if !said.contains(&code.to_string()) => format!("{code}: {said}"),
        _ => said.to_owned(),
    }
}

/// The message of a JSON error sent with a success status instead of a stream.
fn error_instead_of_stream(body: &str) -> Option<String> {
    let body = json::parse(body).ok()?;
    let said = [&body["error"]["message"], &body["error"], &body["message"]]
        .into_iter()
        .find_map(|value| value.as_str().filter(|text| !text.is_empty()))?;
    // A numeric code tells whether trying again can help.
    let code = [&body["error"]["code"], &body["error"]["status"], &body["code"], &body["status"]].into_iter().find_map(Value::as_u32);
    let said = crate::provider::truncate_error_body(said);
    (!body["error"].is_null()).then(|| match code {
        Some(code) if !said.contains(&code.to_string()) => format!("{code}: {said}"),
        _ => said.into_owned(),
    })
}

#[allow(clippy::too_many_arguments)]
pub fn read(
    stream: &mut Stream,
    mut input: impl BufRead,
    model: &Value,
    events: &Events,
    observer: Option<&crate::extensions::ProviderObserver>,
    start: Option<&crate::provider::MessageStart>,
    headerless: bool,
    sdk_hook: Option<&crate::extensions::ModelHooks>,
) -> Result<Completion, Error> {
    if model["api"] == "bedrock-converse-stream" {
        return stream
            .bedrock
            .read(input, model, events, observer, start, sdk_hook);
    }
    let mut data = String::new();
    let mut saw_data = false;
    let mut line = Vec::new();
    let mut after_cr = false;
    let mut first = true;
    let anthropic = model["api"] == "anthropic-messages";
    let responses = crate::responses::uses_api(model);
    let google = crate::google::uses_api(model);
    let sdk_openai = uses_openai_sdk(model);
    let mut event_name = String::new();
    // What a server says in place of a stream, kept until the first data line.
    let mut unframed = Some(String::new());
    loop {
        let eof = !event_line(&mut input, &mut line, &mut after_cr)?;
        // A stray byte costs one replacement character, not the whole reply.
        let value = String::from_utf8_lossy(&line);
        let value: &str = &value;
        let value = if std::mem::take(&mut first) {
            value.strip_prefix('\u{feff}').unwrap_or(value)
        } else {
            value
        };
        if google && value.trim_start().starts_with('{') && !saw_data {
            let mut document = value.to_owned();
            document.push('\n');
            input.read_to_string(&mut document)?;
            let mut body = json::parse(&document)?;
            if !body["error"].is_null() {
                return Err(coded_message(&body, "Provider error").into());
            }
            if headerless && let Some(start) = start {
                start.publish(None, events)?;
            }
            if let Some(hook) = sdk_hook.filter(|hook| hook.has_stream_event()) {
                hook.on_stream_event(&mut body, model, &events.cancel)
                    .map_err(crate::model_call::hook_error)?;
            }
            let result = stream.google.event(&body, model, events);
            stream.publish_updates(model, events, None)?;
            result?;
            let result = stream.google.finish(model, events);
            stream.publish_updates(model, events, None)?;
            return result;
        }
        if value.is_empty() {
            let event = std::mem::take(&mut event_name);
            let has_data = std::mem::take(&mut saw_data);
            if anthropic {
                match event.as_str() {
                    "error" => return Err(data.into()),
                    "completion"
                    | "message"
                    | "message_start"
                    | "message_delta"
                    | "message_stop"
                    | "content_block_start"
                    | "content_block_delta"
                    | "content_block_stop" => {}
                    _ => data.clear(),
                }
            }
            if !data.is_empty() || (sdk_openai && (has_data || !event.is_empty())) {
                if data.trim() == "[DONE]" {
                    if model["api"] == "pi-messages" && !eof {
                        data.clear();
                        continue;
                    }
                    break;
                }
                // Nothing follows an event that broke off, and this error is tried again.
                if eof && json::parse(&data).is_err() {
                    return Err("The connection closed in the middle of an event: the stream ended without the rest.".into());
                }
                let mut packet = if anthropic {
                    crate::stream_json::parse_repaired(&data)?
                } else if sdk_openai {
                    json::parse(&data)
                        .map_err(|_| "Error reading response: malformed server-sent event JSON.")?
                } else {
                    json::parse(&data)?
                };
                stream.restore_secret_packet(&mut packet, true);
                if sdk_openai && event.starts_with("thread.") {
                    packet = object! {event:event,data:packet};
                } else if sdk_openai {
                    let nested = &packet["error"];
                    if event == "error" || crate::provider::error_value_present(nested) {
                        let payload = if nested.is_null() { &packet } else { nested };
                        let message = crate::provider::sdk_error_payload(payload).into_owned();
                        let mut message = if message.is_empty() {
                            "(no status code or body)".to_owned()
                        } else {
                            message
                        };
                        if model["api"] == "openai-completions"
                            && let Some(raw) = payload["metadata"]["raw"]
                                .as_str()
                                .filter(|raw| !raw.is_empty())
                            && !message.contains(raw)
                        {
                            message.push('\n');
                            message.push_str(raw);
                        }
                        return Err(crate::provider::responses_error_message(model, message).into());
                    }
                }
                if model["api"] == "mistral-conversations" && !packet["choices"].is_array() {
                    if packet["error"].is_object() {
                        return Err(coded_message(&packet, "Mistral stream error").into());
                    }
                    if packet["object"] == "error" && let Some(said) = packet["message"].as_str() {
                        return Err(said.into());
                    }
                    return Err("Invalid Mistral streaming event".into());
                }
                if headerless
                    && model["api"] != "pi-messages"
                    && packet["error"].is_null()
                    && !matches!(packet["type"].as_str(), Some("error" | "response.failed"))
                    && let Some(start) = start
                {
                    start.publish(None, events)?;
                }
                if let Some(hook) = sdk_hook.filter(|hook| hook.has_stream_event()) {
                    hook.on_stream_event(&mut packet, model, &events.cancel)
                        .map_err(crate::model_call::hook_error)?;
                }
                if let Some(observer) = observer {
                    observer.dispatch(&object! {"type":"provider_stream_event",provider:model["provider"].clone(),api:model["api"].clone(),model:model["id"].clone(),data:packet.clone()},events)?;
                }
                let result = if model["api"] == "pi-messages" {
                    if packet["type"] == "start"
                        && let Some(start) = start
                    {
                        start.publish(None, events)?;
                    }
                    stream.pi_messages.event(&packet, events)
                } else if responses {
                    stream
                        .responses
                        .event(&packet, model, events)
                        .map(|()| None)
                } else if google {
                    stream.google.event(&packet, model, events).map(|()| None)
                } else if model["api"] == "mistral-conversations" {
                    stream.mistral.event(&packet, model, events).map(|()| None)
                } else if anthropic {
                    stream
                        .anthropic
                        .event(&packet, model, events)
                        .map(|()| None)
                } else {
                    stream.delta(&packet, model, events).map(|()| None)
                };
                stream.publish_updates(model, events, result.as_ref().err())?;
                if let Some(result) = result? {
                    return Ok(result);
                }
                if model["api"] == "openai-codex-responses"
                    && matches!(
                        packet["type"].as_str(),
                        Some("response.done" | "response.completed" | "response.incomplete")
                    )
                {
                    break;
                }
                data.clear();
            }
            if eof {
                break;
            }
        } else if let Some(field) = value.strip_prefix("data:") {
            unframed = None;
            if saw_data {
                data.push('\n')
            }
            saw_data = true;
            data.push_str(field.strip_prefix(' ').unwrap_or(field));
        } else if (anthropic || sdk_openai)
            && let Some(field) = value.strip_prefix("event:")
        {
            event_name = field.strip_prefix(' ').unwrap_or(field).into();
        } else if let Some(text) = &mut unframed
            && text.len() < 8192
            && !value.starts_with(':')
        {
            text.push_str(value);
            text.push('\n');
        }
    }
    if let Some(said) = unframed.as_deref().and_then(error_instead_of_stream) {
        return Err(said.into());
    }
    // A wrong address or a sign-in page: trying again or another model will not help.
    if unframed.as_deref().is_some_and(|body| body.trim_start().starts_with('<')) {
        let id = model["provider"].as_str().unwrap_or("");
        return Err(if crate::freepi::is_freepi_provider(id) {
            "FreePi returned a web page instead of a reply. Check your connection, then try again.".into()
        } else {
            format!("{} returned a web page instead of a reply. Check its address in /provider.", crate::provider_names::shown_name(id)).into()
        });
    }
    if model["api"] == "pi-messages" {
        return Err(format!(
            "{} stream ended without a terminal event",
            model["provider"]
        )
        .into());
    }
    if events.cancel.aborted() && (google || model["api"] == "mistral-conversations") {
        // Official Pi surfaces these transports' abort diagnostics as an
        // error event without first closing the text block.  Keep the partial
        // text in the stream state so finish_message still preserves it.
        return Err("The operation was aborted.".into());
    }
    let result = if responses {
        stream.responses.finish(model)
    } else if google {
        stream.google.finish(model, events)
    } else if model["api"] == "mistral-conversations" {
        stream.mistral.finish(model, events)
    } else if anthropic {
        stream.anthropic.finish_stream(model)
    } else {
        stream.finish(events, model["compat"]["supportsFinishReason"] != false)
    };
    stream.publish_updates(model, events, result.as_ref().err())?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_web_page_in_place_of_a_reply_says_so_and_is_not_retried() {
        let error = run("openai-completions", b"\n<!DOCTYPE html>\n<html>Sign in to the network</html>\n").unwrap_err();
        assert!(error.contains("returned a web page") && error.contains("/provider"), "{error}");
        assert!(!crate::retry::retryable(&error), "{error}");
    }

    fn run(api: &str, body: &[u8]) -> Result<(), String> {
        let model = json::object! {provider:"p", id:"m", api:api};
        let mut stream = Stream::default();
        let input = std::io::BufReader::with_capacity(1, body);
        read(&mut stream, input, &model, &Events::new(false), None, None, false, None)
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    #[test]
    fn a_google_stream_error_keeps_its_code() {
        let error = run("google-generative-ai", b"data: {\"error\":{\"code\":503,\"message\":\"The service is currently unavailable.\"}}\n\n").unwrap_err();
        assert!(crate::retry::retryable(&error), "{error}");
        let whole = run("google-generative-ai", b"{\"error\":{\"code\":503,\"message\":\"The service is currently unavailable.\"}}").unwrap_err();
        assert_eq!(whole, error);
    }

    #[test]
    fn a_blocked_google_prompt_says_so_and_is_not_repeated() {
        let error = run("google-generative-ai", b"data: {\"promptFeedback\":{\"blockReason\":\"PROHIBITED_CONTENT\"}}\n\n").unwrap_err();
        assert!(error.contains("PROHIBITED_CONTENT") && !crate::retry::retryable(&error), "{error}");
    }

    #[test]
    fn a_mistral_stream_error_keeps_its_message() {
        for body in [
            &b"data: {\"error\":{\"message\":\"Rate limit exceeded\"}}\n\n"[..],
            b"data: {\"object\":\"error\",\"message\":\"Rate limit exceeded\"}\n\n",
        ] {
            assert_eq!(run("mistral-conversations", body), Err("Rate limit exceeded".into()));
        }
    }

    #[test]
    fn a_stray_byte_does_not_lose_the_reply() {
        let body = b": ping \xc3\ndata: {\"choices\":[{\"delta\":{\"content\":\"a\xffb\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
        assert_eq!(run("openai-completions", body), Ok(()));
    }

    #[test]
    fn a_json_error_sent_as_success_is_reported() {
        let body = br#"{"error":{"message":"Invalid model: qwen9"}}"#;
        for api in ["openai-completions", "openai-responses", "anthropic-messages"] {
            assert_eq!(run(api, body), Err("Invalid model: qwen9".into()), "{api}");
        }
        let busy = run("openai-completions", br#"{"error":{"message":"Upstream busy","code":503}}"#).unwrap_err();
        assert!(busy == "503: Upstream busy" && crate::retry::retryable(&busy), "{busy}");
        assert_eq!(run("openai-completions", b": keep-alive\n\n"), Err("Stream ended without finish_reason".into()));
    }

    #[test]
    fn a_freepi_cache_report_is_kept_with_the_message_and_ignored_elsewhere() {
        let seconds = |provider: &str, report: &str| {
            let model = json::object! {provider:provider, id:"m", api:"openai-completions"};
            let chunk = json::parse(&format!(
                r#"{{"id":"g",{report}"choices":[],"usage":{{"prompt_tokens":9,"completion_tokens":1}}}}"#
            ))
            .unwrap();
            let mut stream = Stream {
                sent_at: 7,
                ..Stream::default()
            };
            stream.delta(&chunk, &model, &Events::new(false)).unwrap();
            let mut message = json::object! {};
            stream.finish_message(&mut message, &model);
            let reported = message["cacheSeconds"].as_u64();
            assert_eq!(message["cacheSentAt"].as_u64(), reported.map(|_| 7));
            reported
        };
        let dated = r#""freepi_cache":{"ttl_seconds":300,"expires_at":"2026-12-13T00:05:00.000Z","expiry_estimated":true,"refreshes_on_hit":true},"#;
        let undated = r#""freepi_cache":{"ttl_seconds":300,"expires_at":null},"#;
        assert_eq!(seconds("free-pi", dated), Some(300));
        assert_eq!(seconds("free-pi-defense", dated), Some(300));
        assert_eq!(seconds("free-pi", undated), Some(0));
        assert_eq!(seconds("free-pi", r#""freepi_cache":"soon","#), Some(0));
        assert_eq!(seconds("free-pi", ""), None);
        assert_eq!(seconds("openai", dated), None);
    }
}
