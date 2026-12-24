//! Pi's Mistral Conversations adapter uses the native v1/chat/completions wire format.
use crate::{Error, connection::Connection, events::Events, provider::RequestOptions};
use json::{JsonValue as Value, object};
use std::collections::HashMap;

pub(super) fn http_error(status: u16, reason: &str, body: &str) -> String {
    let body = body.trim();
    let detail = if body.is_empty() {
        if reason.is_empty() {
            format!("Request failed with status {status}").into()
        } else {
            reason.into()
        }
    } else {
        crate::provider::truncate_error_body(body)
    };
    format!("Mistral API error ({status}): {detail}")
}

pub(super) fn call_id(id: &str, attempt: usize) -> String {
    let normalized: String = id.chars().filter(char::is_ascii_alphanumeric).collect();
    if attempt == 0 && normalized.len() == 9 {
        return normalized;
    }
    let seed = if normalized.is_empty() {
        id
    } else {
        &normalized
    };
    let hash = if attempt == 0 {
        crate::tool_history::short_hash(seed)
    } else {
        crate::tool_history::short_hash(&format!("{seed}:{attempt}"))
    };
    hash.chars().take(9).collect()
}

fn message(msg: &Value, model: &Value, images: bool) -> Option<Value> {
    let content = &msg["content"];
    let role = msg["role"].as_str()?;
    if role == "system" {
        return content
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|text| object! {role:role,content:text});
    }
    if role == "assistant" {
        let mut parts = Vec::new();
        let source = &msg["_sourceBlocks"];
        let same = source["provider"] == model["provider"]
            && source["api"] == model["api"]
            && source["model"] == model["id"];
        if source["blocks"].is_array() {
            for block in source["blocks"].members() {
                if let Some(text) = block["text"].as_str().filter(|s| !s.trim().is_empty()) {
                    parts.push(object! {type:"text",text:text});
                } else if let Some(thinking) =
                    block["thinking"].as_str().filter(|s| !s.trim().is_empty())
                {
                    if same {
                        parts
                            .push(object! {type:"thinking",thinking:[{type:"text",text:thinking}]});
                    } else if block["redacted"] != true {
                        parts.push(object! {type:"text",text:thinking});
                    }
                }
            }
        } else if let Some(text) = content.as_str().filter(|s| !s.trim().is_empty()) {
            parts.push(object! {type:"text",text:text});
        }
        let mut m = object! {role:role,prefix:false};
        if !parts.is_empty() {
            m["content"] = parts.into();
        }
        if !msg["tool_calls"].is_empty() {
            let mut calls = msg["tool_calls"].clone();
            for call in calls.members_mut() {
                call["index"] = 0.into();
            }
            m["toolCalls"] = calls;
        }
        return (m.has_key("toolCalls") || m.has_key("content")).then_some(m);
    }
    if role == "user" && content.is_string() {
        return Some(object! {role:role,content:content.clone()});
    }
    let mut parts = Vec::new();
    let mut text = Vec::new();
    if let Some(body) = content.as_str() {
        text.push(body);
    }
    let mut had_images = false;
    for item in content.members() {
        if item["type"] == "image_url" {
            had_images = true;
            if images {
                parts.push(object! {type:"image_url",imageUrl:item["image_url"]["url"].clone()});
            }
        } else if let Some(s) = item["text"].as_str() {
            if role == "tool" {
                text.push(s);
            } else {
                parts.push(object! {type:"text",text:s});
            }
        }
    }
    if role == "tool" {
        let joined = text.join("\n");
        let mut body = joined.trim().to_string();
        if body.is_empty() {
            body = match (had_images, images) {
                (true, true) => "(see attached image)",
                (true, false) => "(tool image omitted: model does not support images)",
                _ => "(no tool output)",
            }
            .into();
        } else if had_images && !images {
            body.push_str("\n(tool image omitted: model does not support images)");
        }
        if msg["is_error"] == true {
            body.insert_str(0, "[tool error] ");
        }
        parts.insert(0, object! {type:"text",text:body});
        return Some(
            object! {role:role,toolCallId:msg["tool_call_id"].clone(),name:msg["name"].clone(),content:parts},
        );
    }
    if parts.is_empty() && had_images {
        return Some(object! {role:role,content:"(image omitted: model does not support images)"});
    }
    (!parts.is_empty()).then(|| object! {role:role,content:parts})
}

fn function_tool(definition: &Value) -> Result<Value, Error> {
    let function = &definition["function"];
    let (parameters, strict) = crate::tools::strict_schema::tool_parameters(definition, true)?;
    Ok(object! {"type":"function",function:{
        name:function["name"].clone(),description:function["description"].clone(),
        parameters:parameters,strict:strict
    }})
}

pub(super) fn request(
    conn: &Connection,
    msgs: &Value,
    definitions: &Value,
    opts: &RequestOptions,
) -> Result<Value, Error> {
    let model = &conn.descriptor;
    let images = !opts.block_images && model["input"].members().any(|v| v == "image");
    let messages = msgs
        .members()
        .filter_map(|m| message(m, model, images))
        .collect::<Vec<_>>();
    let mut body = object! {model:conn.model.as_str(),stream:true,messages:messages,maxTokens:opts.output_limit};
    if !definitions.is_empty() {
        body["tools"] = definitions
            .members()
            .map(function_tool)
            .collect::<Result<Vec<_>, _>>()?
            .into();
    }
    if let Some(session) = opts.cache_session().filter(|s| !s.is_empty()) {
        body["promptCacheKey"] = session.into();
    }
    if model["reasoning"] == true {
        let levels = &model["thinkingLevelMap"];
        if levels.is_object() {
            if let Some(level) = levels[conn.thinking]
                .as_str()
                .or((conn.thinking != "off").then_some("high"))
            {
                body["reasoningEffort"] = level.into();
            }
        } else if conn.thinking != "off" {
            body["promptMode"] = "reasoning".into();
        }
    }
    for (k, v) in model["samplingParams"].entries() {
        body[k] = v.clone();
    }
    if let Some(choice) = &conn.operation_tool_choice {
        match choice.as_str() {
            Some(value @ ("auto" | "none" | "any" | "required")) => {
                body["toolChoice"] = value.into();
            }
            _ if choice["type"] == "function" => {
                if let Some(name) = choice["function"]["name"].as_str() {
                    body["toolChoice"] = object! {"type":"function",function:{name:name}};
                }
            }
            _ => {}
        }
    }
    Ok(body)
}

fn rename(value: &mut Value, from: &str, to: &str) {
    if value.has_key(from) {
        value[to] = value.remove(from);
    }
}
pub(super) fn wire(body: &mut Value) {
    for (from, to) in [
        ("topP", "top_p"),
        ("maxTokens", "max_tokens"),
        ("randomSeed", "random_seed"),
        ("responseFormat", "response_format"),
        ("toolChoice", "tool_choice"),
        ("presencePenalty", "presence_penalty"),
        ("frequencyPenalty", "frequency_penalty"),
        ("parallelToolCalls", "parallel_tool_calls"),
        ("reasoningEffort", "reasoning_effort"),
        ("promptMode", "prompt_mode"),
        ("promptCacheKey", "prompt_cache_key"),
        ("safePrompt", "safe_prompt"),
    ] {
        rename(body, from, to);
    }
    for m in body["messages"].members_mut() {
        rename(m, "toolCalls", "tool_calls");
        rename(m, "toolCallId", "tool_call_id");
        if !m["content"].is_array() {
            continue;
        }
        for part in m["content"].members_mut() {
            for (from, to) in [
                ("imageUrl", "image_url"),
                ("documentUrl", "document_url"),
                ("documentName", "document_name"),
                ("fileId", "file_id"),
                ("referenceIds", "reference_ids"),
                ("inputAudio", "input_audio"),
            ] {
                rename(part, from, to);
            }
        }
    }
    if body["response_format"].is_object() {
        let format = &mut body["response_format"];
        rename(format, "jsonSchema", "json_schema");
        if format["json_schema"].is_object() {
            rename(&mut format["json_schema"], "schemaDefinition", "schema");
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct Response {
    blocks: Vec<Value>,
    open: Option<usize>,
    calls: HashMap<String, usize>,
    arguments: HashMap<usize, String>,
    /// Argument bytes behind each call's preview.
    previewed: HashMap<usize, usize>,
    id: Option<String>,
    usage: Option<Value>,
    reason: String,
    error_message: Option<String>,
}
impl Response {
    fn close(&mut self, events: &Events) -> Result<(), Error> {
        if let Some(i) = self.open.take() {
            let kind = self.blocks[i]["type"].as_str().unwrap();
            let key = if kind == "thinking" {
                "thinking"
            } else {
                "text"
            };
            events.update(object!{type:format!("{kind}_end"),contentIndex:i,content:self.blocks[i][key].clone()})?;
        }
        Ok(())
    }
    fn append(&mut self, kind: &str, delta: &str, events: &Events) -> Result<(), Error> {
        if delta.is_empty() {
            return Ok(());
        }
        if self.open.is_none_or(|i| self.blocks[i]["type"] != kind) {
            self.close(events)?;
            let i = self.blocks.len();
            self.open = Some(i);
            self.blocks.push(object! {type:kind});
            self.blocks[i][kind] = "".into();
            events.update(object! {type:format!("{kind}_start"),contentIndex:i})?;
        }
        let i = self.open.unwrap();
        let value = &mut self.blocks[i][kind];
        if let Value::String(s) = value {
            s.push_str(delta);
        } else {
            *value = format!("{}{delta}", value.as_str().unwrap_or("")).into();
        }
        events.update(object! {type:format!("{kind}_delta"),contentIndex:i,delta:delta})
    }
    pub(super) fn event(
        &mut self,
        chunk: &Value,
        model: &Value,
        events: &Events,
    ) -> Result<(), Error> {
        if self.id.is_none() {
            self.id = chunk["id"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
        }
        if chunk["error"].is_object() {
            return Err(chunk["error"]["message"]
                .as_str()
                .unwrap_or("Mistral stream error")
                .to_owned()
                .into());
        }
        if chunk["usage"].is_object() {
            let usage = &chunk["usage"];
            let max = usage["prompt_tokens"].as_u64().unwrap_or(0);
            let cached = [
                ("promptTokensDetails", "cachedTokens"),
                ("prompt_tokens_details", "cached_tokens"),
                ("promptTokenDetails", "cachedTokens"),
                ("prompt_token_details", "cached_tokens"),
            ]
            .iter()
            .find_map(|(k, sub)| usage[*k][*sub].as_u64())
            .or_else(|| usage["numCachedTokens"].as_u64())
            .or_else(|| usage["num_cached_tokens"].as_u64())
            .unwrap_or(0)
            .min(max);
            let counts = object! {prompt_tokens:max, completion_tokens:usage["completion_tokens"].clone(), prompt_tokens_details:{cached_tokens:cached}};
            let mut usage = crate::session_message::normalized_usage(&counts, model);
            usage.remove("reasoning");
            if let Some(total) = chunk["usage"]["total_tokens"].as_u64().filter(|n| *n > 0) {
                usage["totalTokens"] = total.into();
            }
            events.set_usage(usage.clone());
            self.usage = Some(usage);
        }
        let choice = &chunk["choices"][0];
        if let Some(reason) = choice["finish_reason"].as_str().filter(|s| !s.is_empty()) {
            self.reason = reason.into();
            if self.stop_reason() == "error" {
                self.error_message = Some(format!("Provider stopped with: {reason}"));
            }
        }
        let delta = &choice["delta"];
        if let Some(text) = delta["content"].as_str() {
            self.append("text", text, events)?;
        }
        for item in delta["content"].members() {
            if item["type"] == "thinking" {
                let s: String = item["thinking"]
                    .members()
                    .filter_map(|p| p["text"].as_str())
                    .collect();
                self.append("thinking", &s, events)?;
            } else if let Some(s) = item.as_str().or_else(|| {
                (item["type"] == "text")
                    .then(|| item["text"].as_str())
                    .flatten()
            }) {
                self.append("text", s, events)?;
            }
        }
        for call in delta["tool_calls"].members() {
            self.close(events)?;
            let index = call["index"].as_u64();
            let id = call["id"]
                .as_str()
                .filter(|s| !s.is_empty() && *s != "null")
                .map(str::to_owned)
                .unwrap_or_else(|| call_id(&format!("toolcall:{}", index.unwrap_or(0)), 0));
            let key = index
                .map(|i| format!("index:{i}"))
                .unwrap_or_else(|| format!("id:{id}"));
            let i = if let Some(i) = self.calls.get(&key) {
                *i
            } else {
                let i = self.blocks.len();
                let name = call["function"]["name"].as_str().unwrap_or("");
                self.calls.insert(key, i);
                self.blocks
                    .push(object! {type:"toolCall",id:id.as_str(),name:name,arguments:{}});
                events
                    .update(object! {type:"toolcall_start",contentIndex:i,id:id,toolName:name})?;
                i
            };
            let args = &call["function"]["arguments"];
            let fragment = if let Some(s) = args.as_str() {
                s.to_owned()
            } else if args.is_null() {
                "{}".into()
            } else {
                args.dump()
            };
            let buffer = self.arguments.entry(i).or_default();
            buffer.push_str(&fragment);
            if crate::stream_json::preview_due(self.previewed.entry(i).or_default(), buffer.len()) {
                self.blocks[i]["arguments"] = crate::stream_json::parse(buffer);
            }
            events.update(object! {type:"toolcall_delta",contentIndex:i,delta:fragment})?;
        }
        Ok(())
    }
    pub(super) fn finish(
        &mut self,
        model: &Value,
        events: &Events,
    ) -> Result<(Value, String), Error> {
        self.close(events)?;
        self.complete_arguments();
        for (i, b) in self
            .blocks
            .iter()
            .enumerate()
            .filter(|(_, b)| b["type"] == "toolCall")
        {
            events.update(object! {type:"toolcall_end",contentIndex:i,toolCall:b.clone()})?;
        }
        let stop = match self.stop_reason() {
            "pending" => {
                let error = "Mistral stream ended without a finish reason";
                self.error_message = Some(error.into());
                return Err(error.into());
            }
            "error" => {
                return Err(self
                    .error_message
                    .as_deref()
                    .unwrap_or("An unknown error occurred")
                    .to_owned()
                    .into());
            }
            "toolUse" => "tool_calls",
            stop => stop,
        };
        let msg = object! {role:"assistant",api:"mistral-conversations",model:model["id"].clone(),provider:model["provider"].clone(),content:self.blocks.clone()};
        Ok((
            crate::session_message::decode(&msg)?.ok_or("Missing Mistral message")?,
            stop.into(),
        ))
    }
    /// Parse every call's whole arguments; the previews may lag.
    pub(super) fn complete_arguments(&mut self) {
        for (&i, buffer) in &self.arguments {
            self.blocks[i]["arguments"] = crate::stream_json::parse(buffer);
        }
    }
    pub(super) fn cut_off_call(&self) -> bool {
        self.arguments.values().any(|arguments| crate::stream_json::cut_off(arguments))
    }
    pub(super) fn stop_reason(&self) -> &'static str {
        match self.reason.as_str() {
            "" if self.error_message.is_none() => "pending",
            "stop" => "stop",
            "length" | "model_length" => "length",
            "tool_calls" => "toolUse",
            _ => "error",
        }
    }

    pub(super) fn apply(self, msg: &mut Value) {
        msg["content"] = self.blocks.into();
        if let Some(id) = self.id {
            msg["responseId"] = id.into();
        }
        if let Some(usage) = self.usage {
            msg["usage"] = usage;
        }
        if !self.reason.is_empty() {
            msg["rawStopReason"] = self.reason.into();
        }
        if let Some(error) = self.error_message {
            msg["errorMessage"] = error.into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::Events;

    fn model() -> Value {
        object! {id:"m",provider:"local-mistral",api:"mistral-conversations",cost:{}}
    }

    #[test]
    fn wire_renames_camel_case_fields_to_mistral_snake_case() {
        let mut body = object! {model:"m",stream:true,maxTokens:128,toolChoice:"auto",messages:[
            {role:"assistant",toolCalls:[{id:"call12345",type:"function",function:{name:"read",arguments:"{}"}}]},
            {role:"tool",toolCallId:"call12345",content:[{type:"text",text:"hi",imageUrl:"u"}]}
        ]};
        wire(&mut body);
        assert_eq!(body["max_tokens"].as_u64(), Some(128));
        assert_eq!(body["tool_choice"].as_str(), Some("auto"));
        assert!(body["messages"][0]["tool_calls"].is_array());
        assert_eq!(body["messages"][1]["tool_call_id"].as_str(), Some("call12345"));
        assert_eq!(body["messages"][1]["content"][0]["image_url"].as_str(), Some("u"));
    }

    #[test]
    fn tool_result_image_fallback_matches_pi_text() {
        // Pi downgrades a tool-result image to the tool placeholder text before
        // the Mistral converter runs, so the converter sees plain text and emits
        // it verbatim.  The port converts first, so it has to produce the same
        // string itself: parens and the "tool" qualifier, with or without
        // accompanying text.
        let text_only = object! {input:["text"]};
        let image = object! {type:"image_url",image_url:{url:"data:image/png;base64,AA"}};
        let only_image = object! {role:"tool",tool_call_id:"c1",name:"get_circle",content:[image.clone()]};
        let converted = message(&only_image, &text_only, false).expect("tool message");
        assert_eq!(
            converted["content"][0]["text"].as_str(),
            Some("(tool image omitted: model does not support images)")
        );

        let with_text = object! {role:"tool",tool_call_id:"c1",name:"get_circle",content:[
            {type:"text",text:"diameter of 100 pixels"}, image
        ]};
        let converted = message(&with_text, &text_only, false).expect("tool message");
        assert_eq!(
            converted["content"][0]["text"].as_str(),
            Some("diameter of 100 pixels\n(tool image omitted: model does not support images)")
        );
    }

    #[test]
    fn call_id_normalizes_to_nine_alphanumerics() {
        assert_eq!(call_id("call12345", 0), "call12345");
        let generated = call_id("toolcall:0", 0);
        assert_eq!(generated.len(), 9);
        assert!(generated.bytes().all(|b| b.is_ascii_alphanumeric()));
        assert_ne!(call_id("toolcall:0", 0), call_id("toolcall:0", 1));
    }

    #[test]
    fn stream_text_and_usage_finish_as_stop() {
        let events = Events::new(false);
        let mut response = Response::default();
        response
            .event(
                &object! {id:"c1",choices:[{delta:{content:"hel"}}]},
                &model(),
                &events,
            )
            .unwrap();
        response.event(&object! {id:"c1",choices:[{delta:{content:"lo"},finish_reason:"stop"}],usage:{prompt_tokens:5,completion_tokens:2,total_tokens:7}}, &model(), &events).unwrap();
        let (message, stop) = response.finish(&model(), &events).unwrap();
        assert_eq!(stop, "stop");
        assert_eq!(message["content"].as_str(), Some("hello"));
        assert_eq!(message["_sourceBlocks"]["blocks"][0]["text"].as_str(), Some("hello"));
    }

    #[test]
    fn stream_tool_call_finishes_as_tool_calls() {
        let events = Events::new(false);
        let mut response = Response::default();
        response.event(&object! {id:"c1",choices:[{delta:{tool_calls:[{index:0,id:"call12345",function:{name:"read",arguments:"{\"path\":"}}]}}]}, &model(), &events).unwrap();
        response.event(&object! {id:"c1",choices:[{delta:{tool_calls:[{index:0,function:{arguments:"\"marker.txt\"}"}}]},finish_reason:"tool_calls"}]}, &model(), &events).unwrap();
        let (message, stop) = response.finish(&model(), &events).unwrap();
        assert_eq!(stop, "tool_calls");
        assert_eq!(message["tool_calls"][0]["function"]["name"].as_str(), Some("read"));
        assert_eq!(json::parse(message["tool_calls"][0]["function"]["arguments"].as_str().unwrap()).unwrap()["path"].as_str(), Some("marker.txt"));
        assert_eq!(message["_sourceBlocks"]["blocks"][0]["name"].as_str(), Some("read"));
    }

    #[test]
    fn stream_error_and_missing_finish_reason_are_errors() {
        let events = Events::new(false);
        let mut response = Response::default();
        assert!(
            response
                .event(&object! {error:{message:"boom"}}, &model(), &events)
                .is_err()
        );
        let mut unfinished = Response::default();
        assert!(unfinished.finish(&model(), &events).is_err());
        assert_eq!(
            http_error(503, "Service Unavailable", "slow down"),
            "Mistral API error (503): slow down"
        );
    }
}
