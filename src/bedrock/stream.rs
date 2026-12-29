//! Amazon Event Stream framing and Bedrock Converse response events.
use crate::{Error, events::Events, extensions::ProviderObserver, stream_json::StreamingArguments};
use base64::{Engine, engine::general_purpose::STANDARD};
use json::{JsonValue as Value, object};
use std::{
    collections::{HashMap, HashSet},
    io::{BufRead, Read},
};

const CRC_TABLE: [u32; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut bit = 0;
        while bit < 8 {
            c = (c >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(c & 1));
            bit += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

fn crc(bytes: &[u8], previous: u32) -> u32 {
    !bytes.iter().fold(!previous, |state, byte| {
        (state >> 8) ^ CRC_TABLE[((state as u8) ^ byte) as usize]
    })
}

fn take<'a>(input: &mut &'a [u8], n: usize) -> Result<&'a [u8], Error> {
    let (prefix, rest) = input
        .split_at_checked(n)
        .ok_or("Truncated Amazon Event Stream header")?;
    *input = rest;
    Ok(prefix)
}

#[derive(Default)]
struct Headers<'a> {
    kind: &'a str,
    event: &'a str,
    exception: &'a str,
    code: &'a str,
    message: &'a str,
}

impl<'a> Headers<'a> {
    fn parse(mut data: &'a [u8]) -> Result<Self, Error> {
        let mut headers = Self::default();
        let mut names = HashSet::new();
        while !data.is_empty() {
            let len = take(&mut data, 1)?[0] as usize;
            let name = std::str::from_utf8(take(&mut data, len)?)?;
            if name.is_empty() || !names.insert(name) {
                return Err("Invalid Amazon Event Stream header name".into());
            }
            let kind = take(&mut data, 1)?[0];
            let len = match kind {
                0 | 1 => 0,
                2 => 1,
                3 => 2,
                4 => 4,
                5 | 8 => 8,
                9 => 16,
                6 | 7 => u16::from_be_bytes(take(&mut data, 2)?.try_into()?) as usize,
                _ => return Err("Unknown Amazon Event Stream header type".into()),
            };
            let raw = take(&mut data, len)?;
            let field = match name {
                ":message-type" => &mut headers.kind,
                ":event-type" => &mut headers.event,
                ":exception-type" => &mut headers.exception,
                ":error-code" => &mut headers.code,
                ":error-message" => &mut headers.message,
                _ => continue,
            };
            if kind != 7 {
                return Err("Expected an Amazon Event Stream string header".into());
            }
            *field = std::str::from_utf8(raw)?;
        }
        Ok(headers)
    }
}

/// A stream cut off mid-frame is a dropped connection; "ended without" is what
/// the retry policy recognizes, as for a cut between frames.
const TRUNCATED: &str = "Bedrock stream ended without a stop reason (truncated frame)";

fn truncated(error: std::io::Error) -> Error {
    if error.kind() == std::io::ErrorKind::UnexpectedEof {
        TRUNCATED.into()
    } else {
        error.into()
    }
}

// Validate both checksums before exposing the event. Read incrementally so an inflated
// length in a truncated frame cannot cause an allocation of the declared length.
fn frame(input: &mut impl BufRead, data: &mut Vec<u8>) -> Result<Option<usize>, Error> {
    if input.fill_buf()?.is_empty() {
        return Ok(None);
    }
    let mut prelude = [0u8; 12];
    input.read_exact(&mut prelude).map_err(truncated)?;
    let number = |i: usize| u32::from_be_bytes(prelude[i..i + 4].try_into().unwrap());
    if crc(&prelude[..8], 0) != number(8) {
        return Err("Invalid Amazon Event Stream prelude CRC".into());
    }
    let len = number(0)
        .checked_sub(16)
        .ok_or("Invalid Amazon Event Stream length")? as usize;
    let headers = number(4) as usize;
    if headers > len {
        return Err("Invalid Amazon Event Stream headers length".into());
    }
    data.clear();
    input.take(len as u64).read_to_end(data)?;
    if data.len() != len {
        return Err(TRUNCATED.into());
    }
    let mut end = [0; 4];
    input.read_exact(&mut end).map_err(truncated)?;
    if crc(data, crc(&prelude, 0)) != u32::from_be_bytes(end) {
        return Err("Invalid Amazon Event Stream message CRC".into());
    }
    Ok(Some(headers))
}

#[derive(Clone)]
enum Block {
    Text(String),
    Thinking {
        text: String,
        signature: String,
        redacted: Vec<u8>,
    },
    Tool {
        id: String,
        name: String,
        arguments: StreamingArguments,
    },
}
impl Block {
    fn value(&self) -> Value {
        match self {
            Self::Text(text) => object! {"type":"text",text:text.as_str()},
            Self::Thinking {
                text,
                signature,
                redacted,
            } if redacted.is_empty() => {
                object! {"type":"thinking",thinking:text.as_str(),thinkingSignature:signature.as_str()}
            }
            Self::Thinking { text, redacted, .. } => {
                object! {"type":"thinking",thinking:text.as_str(),thinkingSignature:STANDARD.encode(redacted),redacted:true}
            }
            Self::Tool {
                id,
                name,
                arguments,
            } => {
                object! {"type":"toolCall",id:id.as_str(),name:name.as_str(),arguments:arguments.parsed().clone()}
            }
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct Response {
    blocks: Vec<Block>,
    open: HashMap<u64, usize>,
    /// See `Stream::cut_off_call`.
    pub(crate) cut_off_call: bool,
    reason: Option<String>,
    saw_stop: bool,
    usage: Option<Value>,
    request_id: Option<String>,
    diagnostic: Option<Value>,
}

impl Response {
    pub(crate) fn set_request_id(&mut self, id: &Value) {
        self.request_id = id
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.chars().count() <= 200)
            .map(str::to_owned);
    }
    fn add(&mut self, index: u64, block: Block) -> usize {
        let offset = self.blocks.len();
        self.blocks.push(block);
        self.open.insert(index, offset);
        offset
    }
    fn delta(&mut self, index: u64, delta: &Value, events: &Events) -> Result<(), Error> {
        let present = self.open.get(&index).copied();
        if let Some(text) = delta["text"].as_str() {
            let offset = match present {
                Some(i) => i,
                None => {
                    let i = self.add(index, Block::Text(String::new()));
                    events.update(object! {"type":"text_start",contentIndex:i})?;
                    i
                }
            };
            if let Block::Text(content) = &mut self.blocks[offset] {
                content.push_str(text);
                events.update(object! {"type":"text_delta",contentIndex:offset,delta:text})?;
            }
        } else if delta["toolUse"].is_object() {
            if let Some(offset) = present
                && let Block::Tool { arguments, .. } = &mut self.blocks[offset]
            {
                let part = delta["toolUse"]["input"].as_str().unwrap_or("");
                arguments.append(part);
                events.update(object! {"type":"toolcall_delta",contentIndex:offset,delta:part})?;
            }
        } else if delta["reasoningContent"].is_object() {
            let offset = match present {
                Some(i) => i,
                None => {
                    let i = self.add(
                        index,
                        Block::Thinking {
                            text: String::new(),
                            signature: String::new(),
                            redacted: Vec::new(),
                        },
                    );
                    events.update(object! {"type":"thinking_start",contentIndex:i})?;
                    i
                }
            };
            if let Block::Thinking {
                text,
                signature,
                redacted,
            } = &mut self.blocks[offset]
            {
                let reason = &delta["reasoningContent"];
                if let Some(part) = reason["text"].as_str().filter(|s| !s.is_empty()) {
                    text.push_str(part);
                    events
                        .update(object! {"type":"thinking_delta",contentIndex:offset,delta:part})?;
                }
                if redacted.is_empty()
                    && let Some(part) = reason["signature"].as_str()
                {
                    signature.push_str(part);
                }
                if let Some(encoded) = reason["redactedContent"].as_str().filter(|s| !s.is_empty())
                {
                    let bytes = STANDARD.decode(encoded)?;
                    if redacted.is_empty() {
                        const PLACEHOLDER: &str = "[Reasoning redacted]";
                        text.push_str(PLACEHOLDER);
                        signature.clear();
                        events.update(
                            object! {"type":"thinking_delta",contentIndex:offset,delta:PLACEHOLDER},
                        )?;
                    }
                    redacted.extend(bytes);
                }
            }
        }
        Ok(())
    }

    fn event(
        &mut self,
        name: &str,
        body: &Value,
        model: &Value,
        events: &Events,
    ) -> Result<(), Error> {
        let index = || {
            body["contentBlockIndex"]
                .as_u64()
                .ok_or("Missing Bedrock content block index")
        };
        match name {
            "messageStart" if body["role"] != "assistant" => {
                return Err(
                    "Unexpected assistant message start but got user message start instead".into(),
                );
            }
            "contentBlockStart" if body["start"]["toolUse"].is_object() => {
                let tool = &body["start"]["toolUse"];
                let id = tool["toolUseId"].as_str().unwrap_or("");
                let name = tool["name"].as_str().unwrap_or("");
                let i = self.add(
                    index()?,
                    Block::Tool {
                        id: id.into(),
                        name: name.into(),
                        arguments: StreamingArguments::default(),
                    },
                );
                events
                    .update(object! {"type":"toolcall_start",contentIndex:i,id:id,toolName:name})?;
            }
            "contentBlockDelta" => self.delta(index()?, &body["delta"], events)?,
            "contentBlockStop" => {
                if let Some(i) = self.open.remove(&index()?) {
                    let block = &mut self.blocks[i];
                    events.update(match block {
                        Block::Text(s) => {
                            object! {"type":"text_end",contentIndex:i,content:s.as_str()}
                        }
                        Block::Thinking { .. } => {
                            crate::events::content_end("thinking", i, &block.value())
                        }
                        Block::Tool { arguments, .. } => {
                            self.cut_off_call |= arguments.cut_off();
                            arguments.release_source();
                            object! {"type":"toolcall_end",contentIndex:i,toolCall:block.value()}
                        }
                    })?;
                }
            }
            "messageStop" => {
                self.reason = body["stopReason"].as_str().map(str::to_owned);
                self.saw_stop = true;
            }
            "metadata" if body["usage"].is_object() => {
                let u = &body["usage"];
                let n = |k: &str| u[k].as_u64().unwrap_or(0);
                let default_total = n("inputTokens").saturating_add(n("outputTokens"));
                let mut usage = object! {input:n("inputTokens"),output:n("outputTokens"),cacheRead:n("cacheReadInputTokens"),cacheWrite:n("cacheWriteInputTokens"),totalTokens:u["totalTokens"].as_u64().filter(|n|*n>0).unwrap_or(default_total)};
                if u["cacheDetails"].is_array() {
                    usage["cacheWrite1h"] = u["cacheDetails"]
                        .members()
                        .filter(|v| v["ttl"] == "1h")
                        .filter_map(|v| v["inputTokens"].as_u64())
                        .fold(0u64, u64::saturating_add)
                        .into();
                }
                crate::session_message::price_usage(&mut usage, &model["cost"]);
                events.set_usage(usage.clone());
                self.usage = Some(usage);
            }
            _ => {}
        }
        Ok(())
    }

    fn exception(&mut self, name: &str, message: &str) -> Error {
        let mut code = name.to_owned();
        if let Some(c) = code.get_mut(0..1) {
            c.make_ascii_uppercase();
        }
        if code.ends_with("Exception") && code.len() <= 200 {
            self.diagnostic = Some(
                object! {"type":"bedrock_response_failure",timestamp:crate::session::millis(),details:{errorCode:code.clone()}},
            );
        }
        let prefix = match code.as_str() {
            "InternalServerException" => "Internal server error",
            "ModelStreamErrorException" => "Model stream error",
            "ValidationException" => "Validation error",
            "ThrottlingException" => "Throttling error",
            "ServiceUnavailableException" => "Service unavailable",
            _ => code.as_str(),
        };
        let mut text = if message.is_empty() {
            prefix.to_owned()
        } else {
            format!("{prefix}: {message}")
        };
        if text.to_ascii_lowercase().contains("data retention mode") {
            text.push_str(" See https://docs.aws.amazon.com/bedrock/latest/userguide/data-retention.html for supported data retention modes.");
        }
        text.into()
    }

    pub(crate) fn http_error(
        &mut self,
        status: u16,
        reason: &str,
        headers: &Value,
        body: &str,
    ) -> Error {
        let header = |key: &str| {
            headers
                .entries()
                .find(|(name, _)| name.eq_ignore_ascii_case(key))
                .map(|(_, v)| v)
        };
        if let Some(id) = header("x-amzn-requestid")
            .or_else(|| header("x-amz-request-id"))
            .or_else(|| header("x-amz-requestid"))
        {
            self.set_request_id(id);
        }
        let body = body.trim();
        let parsed = json::parse(body).unwrap_or(Value::Null);
        let raw_code = header("x-amzn-errortype")
            .and_then(Value::as_str)
            .or_else(|| parsed["code"].as_str())
            .or_else(|| parsed["Code"].as_str())
            .or_else(|| parsed["__type"].as_str());
        let code = raw_code
            .and_then(|s| s.split(':').next())
            .and_then(|s| s.rsplit('#').next())
            .filter(|s| !s.is_empty());
        let message = parsed["message"]
            .as_str()
            .or_else(|| parsed["Message"].as_str())
            .or_else(|| header("x-amzn-errormessage").and_then(Value::as_str));
        let detail = match message.filter(|s| !s.is_empty()) {
            Some(msg) => msg.to_owned(),
            None if !body.is_empty() && body != "{}" => {
                // Pi caps raw HTTP bodies using JavaScript string length (UTF-16).
                let units = body.encode_utf16().count();
                let excerpt = if units > 4000 {
                    let prefix: Vec<_> = body.encode_utf16().take(4000).collect();
                    format!(
                        "{}... [truncated {} chars]",
                        String::from_utf16_lossy(&prefix),
                        units - 4000
                    )
                } else {
                    body.to_owned()
                };
                format!("{status}: {excerpt}")
            }
            None if !reason.is_empty() => reason.to_owned(),
            None => "UnknownError".to_owned(),
        };
        let error = self.exception(code.unwrap_or("Unknown"), &detail);
        let diagnostic=self.diagnostic.get_or_insert_with(||object!{"type":"bedrock_response_failure",timestamp:crate::session::millis(),details:{}});
        diagnostic["details"]["status"] = status.into();
        if let Some(id) = &self.request_id {
            diagnostic["details"]["requestId"] = id.as_str().into();
        }
        error
    }
    pub(crate) fn read(
        &mut self,
        input: impl BufRead,
        model: &Value,
        events: &Events,
        observer: Option<&ProviderObserver>,
        start: Option<&crate::provider::MessageStart>,
        sdk_hook: Option<&crate::extensions::ModelHooks>,
    ) -> Result<(Value, String), Error> {
        let result = self.consume(input, model, events, observer, start, sdk_hook);
        if result.is_err()
            && !events.cancel.aborted()
            && let Some(id) = &self.request_id
        {
            let diagnostic=self.diagnostic.get_or_insert_with(||object!{"type":"bedrock_response_failure",timestamp:crate::session::millis(),details:{}});
            diagnostic["details"]["requestId"] = id.as_str().into();
        }
        if let Err(error) = &result {
            self.publish_partial(events, Some(error))?;
        }
        result
    }

    fn consume(
        &mut self,
        mut input: impl BufRead,
        model: &Value,
        events: &Events,
        observer: Option<&ProviderObserver>,
        start: Option<&crate::provider::MessageStart>,
        sdk_hook: Option<&crate::extensions::ModelHooks>,
    ) -> Result<(Value, String), Error> {
        let mut data = Vec::new();
        while let Some(len) = frame(&mut input, &mut data)? {
            let (headers, payload) = data.split_at(len);
            let headers = Headers::parse(headers)?;
            if headers.kind == "error" {
                return Err(self.exception(headers.code, headers.message));
            }
            let name = match headers.kind {
                "event" if !headers.event.is_empty() => headers.event,
                "exception" if !headers.exception.is_empty() => headers.exception,
                _ => return Err("Invalid Bedrock event message type".into()),
            };
            let body = if payload.is_empty() {
                Value::new_object()
            } else {
                json::parse(std::str::from_utf8(payload)?)?
            };
            let mut packet = Value::new_object();
            packet[name] = body;
            if let Some(hook) = sdk_hook.filter(|hook| hook.has_stream_event()) {
                hook.on_stream_event(&mut packet, model, &events.cancel)
                    .map_err(crate::model_call::hook_error)?;
            }
            if let Some(hook) = observer.filter(|h| h.listens("provider_stream_event")) {
                hook.dispatch(&object!{"type":"provider_stream_event",provider:model["provider"].clone(),api:model["api"].clone(),model:model["id"].clone(),data:packet.clone()},events)?;
            }
            let body = &packet[name];
            if headers.kind == "exception" || name.ends_with("Exception") {
                return Err(self.exception(name, body["message"].as_str().unwrap_or("")));
            }
            if name == "messageStart"
                && body["role"] == "assistant"
                && let Some(start) = start
            {
                start.publish(None, events)?;
            }
            let result = self.event(name, body, model, events);
            self.publish_partial(events, None)?;
            result?;
        }
        if events.cancel.aborted() {
            return Err("Request was aborted".into());
        }
        let reason = self.stop()?;
        // A tool block that never ended was not sent whole.
        self.cut_off_call |= self.open.values().any(|i| matches!(self.blocks[*i], Block::Tool { .. }));
        let message = object! {role:"assistant",content:self.blocks.iter().map(Block::value).collect::<Vec<_>>()};
        let reply =
            crate::session_message::decode(&message)?.ok_or("Missing Bedrock assistant message")?;
        Ok((reply, reason.to_owned()))
    }

    fn stop(&self) -> Result<&'static str, String> {
        match self.reason.as_deref() {
            Some("end_turn" | "stop_sequence") => Ok("stop"),
            Some("max_tokens" | "model_context_window_exceeded") => Ok("length"),
            Some("tool_use") => Ok("tool_calls"),
            Some(reason) if !reason.is_empty() => Err(format!("Provider stopped with: {reason}")),
            _ if self.saw_stop => Err("An unknown error occurred".into()),
            _ => Err("Bedrock stream ended without a stop reason".into()),
        }
    }

    fn publish_partial(&self, events: &Events, failure: Option<&Error>) -> Result<(), Error> {
        events.publish_message_updates(|partial| {
            self.apply(partial);
            let result = if let Some(error) = failure {
                Err(error.to_string())
            } else if self.saw_stop {
                self.stop()
            } else {
                return;
            };
            partial["stopReason"] = match result {
                Ok("tool_calls") => "toolUse",
                Ok(reason) => reason,
                Err(error) => {
                    if failure.is_some()
                        || self
                            .reason
                            .as_deref()
                            .is_some_and(|reason| !reason.is_empty())
                    {
                        partial["errorMessage"] = error.into();
                    }
                    if events.cancel.aborted() {
                        "aborted"
                    } else {
                        "error"
                    }
                }
            }
            .into();
        })
    }

    pub(crate) fn apply(&self, msg: &mut Value) {
        msg["content"] = self
            .blocks
            .iter()
            .map(Block::value)
            .collect::<Vec<_>>()
            .into();
        if let Some(reason) = &self.reason {
            msg["rawStopReason"] = reason.as_str().into();
        }
        if let Some(usage) = &self.usage {
            msg["usage"] = usage.clone();
        }
        if let Some(diagnostic) = &self.diagnostic {
            msg["diagnostics"] = vec![diagnostic.clone()].into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufReader, Cursor};

    fn packet(headers: &[(&str, &str)], payload: &Value) -> Vec<u8> {
        let mut fields = Vec::new();
        for (name, value) in headers {
            fields.push(name.len() as u8);
            fields.extend(name.as_bytes());
            fields.push(7);
            fields.extend((value.len() as u16).to_be_bytes());
            fields.extend(value.as_bytes());
        }
        let body = payload.dump();
        let mut out = Vec::new();
        out.extend((16 + fields.len() as u32 + body.len() as u32).to_be_bytes());
        out.extend((fields.len() as u32).to_be_bytes());
        out.extend(crc(&out, 0).to_be_bytes());
        out.extend(fields);
        out.extend(body.as_bytes());
        out.extend(crc(&out, 0).to_be_bytes());
        out
    }
    fn event(name: &str, value: Value) -> Vec<u8> {
        packet(&[(":message-type", "event"), (":event-type", name)], &value)
    }
    fn stream(
        body: &[u8],
        response: &mut Response,
        model: &Value,
        events: &Events,
    ) -> Result<(Value, String), Error> {
        response.read(
            BufReader::with_capacity(3, Cursor::new(body)),
            model,
            events,
            None,
            None,
            None,
        )
    }

    #[test]
    fn a_stream_cut_inside_a_frame_is_retried() {
        let good = event("messageStart", object! {role:"assistant"});
        for len in [5, 12, 20, good.len() - 2] {
            let error = frame(&mut &good[..len], &mut Vec::new())
                .unwrap_err()
                .to_string();
            assert!(
                crate::retry::Retry::load(&Value::Null, crate::resources::EnabledSetting::new("retry", &Value::Null, &Value::Null)).delay(0, &error).is_some(),
                "{len}: {error}"
            );
        }
    }

    #[test]
    fn verifies_crc_and_rejects_partial_or_malformed_frames() {
        assert_eq!(crc(b"123456789", 0), 0xcbf43926);
        let good = event("messageStart", object! {role:"assistant"});
        for index in [0, 8, 19, good.len() - 1] {
            let mut bytes = good.clone();
            bytes[index] ^= 1;
            assert!(
                frame(&mut bytes.as_slice(), &mut Vec::new())
                    .unwrap_err()
                    .to_string()
                    .contains("CRC")
            );
        }
        for len in [1, 11, 12, 17, good.len() - 1] {
            assert!(frame(&mut &good[..len], &mut Vec::new()).is_err());
        }
        let mut invalid = good;
        invalid[4..8].copy_from_slice(&u32::MAX.to_be_bytes());
        let prelude = crc(&invalid[..8], 0);
        invalid[8..12].copy_from_slice(&prelude.to_be_bytes());
        assert!(
            frame(&mut invalid.as_slice(), &mut Vec::new())
                .unwrap_err()
                .to_string()
                .contains("headers length")
        );
        assert!(Headers::parse(&[5, b'a']).is_err());
        assert!(Headers::parse(&[1, b'x', 10]).is_err());
    }

    #[test]
    fn maps_interleaved_blocks_usage_and_tool_results() {
        let data=[
            event("messageStart",object!{role:"assistant"}),
            event("contentBlockDelta",object!{contentBlockIndex:6,delta:{reasoningContent:{text:"why",signature:"s1"}}}),
            event("contentBlockStart",object!{contentBlockIndex:8,start:{toolUse:{toolUseId:"call-1",name:"inspect"}}}),
            event("contentBlockDelta",object!{contentBlockIndex:8,delta:{toolUse:{input:"{\"id\":"}}}),
            event("contentBlockDelta",object!{contentBlockIndex:6,delta:{reasoningContent:{signature:"s2"}}}),
            event("contentBlockStop",object!{contentBlockIndex:6}),
            event("contentBlockDelta",object!{contentBlockIndex:1,delta:{text:"hello"}}),
            event("contentBlockStop",object!{contentBlockIndex:1}),
            event("contentBlockDelta",object!{contentBlockIndex:8,delta:{toolUse:{input:"3}"}}}),
            event("contentBlockStop",object!{contentBlockIndex:8}),
            event("messageStop",object!{stopReason:"tool_use"}),
            event("metadata",object!{usage:{inputTokens:11,outputTokens:2,cacheReadInputTokens:9,cacheWriteInputTokens:5,totalTokens:27,cacheDetails:[{ttl:"1h",inputTokens:3},{ttl:"5m",inputTokens:2}]}}),
        ].concat();
        let mut response = Response::default();
        let mut events = Events::new(false);
        let (tx, rx) = std::sync::mpsc::sync_channel(32);
        events.channel = Some(tx);
        let model = object! {cost:{input:1,output:2,cacheRead:0.5,cacheWrite:1.25}};
        let (reply, reason) = stream(&data, &mut response, &model, &mut events).unwrap();
        assert_eq!(reason, "tool_calls");
        assert_eq!(
            reply["tool_calls"][0]["function"]["arguments"],
            "{\"id\":3}"
        );
        let events = rx
            .try_iter()
            .filter_map(|e| match e {
                crate::rpc::Input::Event(v) => Some(v["assistantMessageEvent"].clone()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(events[0]["type"], "thinking_start");
        assert!(
            events.iter().any(|e| e["type"] == "text_delta"
                && e["contentIndex"] == 2
                && e["delta"] == "hello")
        );
        assert_eq!(events.last().unwrap()["toolCall"]["arguments"]["id"], 3);
        let mut msg = object! {};
        response.apply(&mut msg);
        assert_eq!(msg["content"][0]["thinkingSignature"], "s1s2");
        assert_eq!(msg["content"][1]["type"], "toolCall");
        assert_eq!(msg["content"][2]["text"], "hello");
        assert_eq!(msg["usage"]["cacheWrite1h"], 3);
        assert_eq!(msg["usage"]["totalTokens"], 27);
        assert!(msg["usage"]["cost"]["total"].as_f64().unwrap() > 0.);
        assert_eq!(msg["rawStopReason"], "tool_use");
    }

    #[test]
    fn http_failures_decode_aws_exception_names_and_request_diagnostics() {
        let headers = object! {"X-Amzn-ErrorType":"aws.bedrock#ValidationException:detail","X-Amzn-RequestId":"  trace-a  "};
        let mut response = Response::default();
        let err = response.http_error(
            400,
            "Bad Request",
            &headers,
            r#"{"__type":"ignored","message":"Input is too long"}"#,
        );
        assert_eq!(err.to_string(), "Validation error: Input is too long");
        let mut msg = object! {};
        response.apply(&mut msg);
        assert_eq!(
            msg["diagnostics"][0]["details"],
            object! {errorCode:"ValidationException",status:400,requestId:"trace-a"}
        );
        let mut response = Response::default();
        let error = response.http_error(
            503,
            "",
            &Value::Null,
            r#"{"__type":"ServiceUnavailableException","Message":"busy"}"#,
        );
        assert_eq!(error.to_string(), "Service unavailable: busy");
        let mut response = Response::default();
        let error = response.http_error(403, "Forbidden", &Value::Null, "  denied by gateway  ");
        assert_eq!(error.to_string(), "Unknown: 403: denied by gateway");
        let mut msg = object! {};
        response.apply(&mut msg);
        assert_eq!(msg["diagnostics"][0]["details"], object! {status:403});
    }

    #[test]
    fn distinguishes_output_limits_missing_stops_and_unmodeled_errors() {
        let mut events = Events::new(false);
        for (raw, reason) in [
            ("end_turn", "stop"),
            ("stop_sequence", "stop"),
            ("max_tokens", "length"),
            ("model_context_window_exceeded", "length"),
        ] {
            let data = event("messageStop", object! {stopReason:raw});
            let (_, actual) =
                stream(&data, &mut Response::default(), &Value::Null, &mut events).unwrap();
            assert_eq!(actual, reason);
        }
        for (data, expected) in [
            (
                event("messageStop", object! {stopReason:"guardrail_intervened"}),
                "Provider stopped with: guardrail_intervened",
            ),
            (
                event("messageStart", object! {role:"assistant"}),
                "Bedrock stream ended without a stop reason",
            ),
            (
                packet(
                    &[
                        (":message-type", "error"),
                        (":error-code", "BadStream"),
                        (":error-message", "connection closed"),
                    ],
                    &Value::Null,
                ),
                "BadStream: connection closed",
            ),
        ] {
            let error =
                stream(&data, &mut Response::default(), &Value::Null, &mut events).unwrap_err();
            assert_eq!(error.to_string(), expected);
        }
    }

    #[test]
    fn finalizes_partial_reasoning_on_exception_and_preserves_diagnostics() {
        let data=[
            event("contentBlockDelta",object!{contentBlockIndex:1,delta:{reasoningContent:{redactedContent:"AQI="}}}),
            event("contentBlockDelta",object!{contentBlockIndex:1,delta:{reasoningContent:{redactedContent:"AwQ=",signature:"ignored"}}}),
            packet(&[(":message-type","exception"),(":exception-type","throttlingException")],&object!{message:"busy"}),
        ].concat();
        let mut response = Response::default();
        response.set_request_id(&" req-123 ".into());
        let err = stream(&data, &mut response, &Value::Null, &Events::new(false)).unwrap_err();
        assert_eq!(err.to_string(), "Throttling error: busy");
        let mut msg = object! {};
        response.apply(&mut msg);
        assert_eq!(
            msg["content"][0],
            object! {"type":"thinking",thinking:"[Reasoning redacted]",thinkingSignature:"AQIDBA==",redacted:true}
        );
        assert_eq!(
            msg["diagnostics"][0]["details"],
            object! {errorCode:"ThrottlingException",requestId:"req-123"}
        );
    }
}
