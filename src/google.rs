//! Gemini Developer API request and stream conversion, based on Pi 1.0 (MIT).
use crate::{Error, connection::Connection, events::Events, provider::RequestOptions};
use json::{JsonValue as Value, object};
use std::sync::atomic::{AtomicU64, Ordering};

pub fn uses_api(model: &Value) -> bool {
    matches!(
        model["api"].as_str(),
        Some("google-generative-ai" | "google-vertex")
    )
}

pub fn vertex_endpoint(
    base: Option<&str>,
    model: &str,
    adc: Option<&crate::vertex_auth::Credentials>,
) -> Result<String, Error> {
    let base = base
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.contains("{location}"));
    let regional;
    let default_url = if let Some(creds) = adc.filter(|_| base.is_none()) {
        if !creds
            .location
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err("Invalid Vertex location".into());
        }
        if creds.location == "global" {
            "https://aiplatform.googleapis.com"
        } else {
            regional = format!("https://{}-aiplatform.googleapis.com", creds.location);
            &regional
        }
    } else {
        "https://aiplatform.googleapis.com"
    };
    let mut url = url::Url::parse(base.unwrap_or(default_url))?;
    if !matches!(url.scheme(), "https" | "http") || url.host().is_none() {
        return Err("Expected an HTTP(S) provider URL".into());
    }
    if model.is_empty() || model.contains("..") || model.contains(['?', '&']) {
        return Err("Invalid Vertex model parameter".into());
    }
    static VERSION: std::sync::LazyLock<regex_lite::Regex> =
        std::sync::LazyLock::new(|| regex_lite::Regex::new(r"^v[0-9]+(?:beta[0-9]*)?$").unwrap());
    let has_version = url
        .path_segments()
        .is_some_and(|mut parts| parts.any(|s| VERSION.is_match(s)));
    let resource = if model.starts_with("publishers/")
        || model.starts_with("projects/")
        || model.starts_with("models/")
    {
        model.to_owned()
    } else if let Some((publisher, name)) = model.split_once('/') {
        format!("publishers/{publisher}/models/{name}")
    } else {
        format!("publishers/google/models/{model}")
    };
    {
        let mut segments = url
            .path_segments_mut()
            .map_err(|_| "Invalid Vertex base URL")?;
        segments.pop_if_empty();
        if !has_version {
            segments.push("v1");
        }
        if let Some(creds) = adc.filter(|_| base.is_none() && !resource.starts_with("projects/")) {
            segments.extend(["projects", &creds.project, "locations", &creds.location]);
        }
        let path = format!("{resource}:streamGenerateContent");
        segments.extend(path.split('/'));
    }
    url.query_pairs_mut().append_pair("alt", "sse");
    Ok(url.into())
}

pub fn endpoint(model: &str) -> String {
    let mut path = String::from("/models/");
    for b in model.strip_prefix("models/").unwrap_or(model).bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            path.push(char::from(b));
        } else {
            use std::fmt::Write;
            write!(path, "%{b:02X}").unwrap();
        }
    }
    path.push_str(":streamGenerateContent?alt=sse");
    path
}

fn gemini_major(id: &str) -> Option<u32> {
    let lower = id.to_ascii_lowercase();
    let version = lower.strip_prefix("gemini-")?;
    let version = version.strip_prefix("live-").unwrap_or(version);
    version[..version
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(version.len())]
        .parse()
        .ok()
}

pub fn requires_id(id: &str) -> bool {
    id.starts_with("claude-")
        || id.starts_with("gpt-oss-")
        || gemini_major(id).is_some_and(|v| v >= 3)
}

fn content_parts(content: &Value) -> Result<Vec<Value>, Error> {
    if let Some(text) = content.as_str() {
        return Ok(vec![object! {text:text}]);
    }
    let mut parts = Vec::new();
    for p in content.members() {
        if p["type"] == "text" {
            parts.push(object! {text:p["text"].clone()});
        } else if p["type"] == "image_url" {
            let (mime, data) = p["image_url"]["url"]
                .as_str()
                .and_then(|s| s.strip_prefix("data:"))
                .and_then(|s| s.split_once(";base64,"))
                .ok_or("Expected inline image")?;
            parts.push(object! {inlineData:object!{mimeType:mime,data:data}});
        }
    }
    Ok(parts)
}

fn system_text(content: &Value) -> Option<String> {
    if let Some(s) = content.as_str().filter(|s| !s.is_empty()) {
        return Some(s.to_owned());
    }
    let texts: Vec<&str> = content
        .members()
        .filter(|p| p["type"] == "text")
        .filter_map(|p| p["text"].as_str())
        .filter(|s| !s.is_empty())
        .collect();
    (!texts.is_empty()).then(|| texts.join("\n\n"))
}

fn assistant_parts(msg: &Value, same: bool, model_id: &str) -> Result<Vec<Value>, Error> {
    let src = &msg["_sourceBlocks"];
    let mut parts = Vec::new();
    for b in src["blocks"].members() {
        let (mut part, sig) = match b["type"].as_str() {
            Some("thinking") if b["redacted"] != true => {
                let mut p = object! {text:b["thinking"].clone()};
                if same {
                    p["thought"] = true.into();
                }
                (p, &b["thinkingSignature"])
            }
            Some("text") => (object! {text:b["text"].clone()}, &b["textSignature"]),
            Some("toolCall") => {
                let mut call = object! {name:b["name"].clone(),args:b["arguments"].clone()};
                if requires_id(model_id) {
                    call["id"] = b["id"].clone();
                }
                (object! {functionCall:call}, &b["thoughtSignature"])
            }
            _ => continue,
        };
        if same
            && let Some(s) = sig.as_str().filter(|s| {
                let data = s.trim_end_matches('=');
                !data.is_empty()
                    && s.len().is_multiple_of(4)
                    && s.len() - data.len() <= 2
                    && data
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
            })
        {
            part["thoughtSignature"] = s.into();
        }
        if part["text"].as_str().is_some_and(|s| s.trim().is_empty())
            && !part.has_key("thoughtSignature")
        {
            continue;
        }
        parts.push(part);
    }
    if !src["blocks"].is_array() {
        parts = content_parts(&msg["content"])?;
    }
    Ok(parts)
}

fn uses_thinking_level(id: &str) -> bool {
    static LEVEL_MODEL: std::sync::LazyLock<regex_lite::Regex> = std::sync::LazyLock::new(|| {
        regex_lite::Regex::new(r"gemini-3(?:\.[0-9]+)?-(?:pro|flash)|gemma-?4").unwrap()
    });
    let id = id.to_ascii_lowercase();
    matches!(
        id.as_str(),
        "gemini-flash-latest" | "gemini-flash-lite-latest"
    ) || LEVEL_MODEL.is_match(&id)
}

fn thinking(conn: &Connection) -> Result<Value, Error> {
    let id = &conn.model;
    if conn.thinking == "off" {
        return Ok(object! {thinkingBudget:0});
    }
    let level = conn.descriptor["thinkingLevelMap"][conn.thinking]
        .as_str()
        .unwrap_or(conn.thinking)
        .to_ascii_lowercase();
    let level = match level.as_str() {
        "minimal" => "minimal",
        "low" => "low",
        "medium" => "medium",
        "high" => "high",
        other => {
            return Err(format!(
                "Unsupported Google thinking level mapping for {}/{}: {} -> {other}",
                conn.provider, conn.model, conn.thinking
            )
            .into());
        }
    };
    if uses_thinking_level(id) {
        return Ok(object! {includeThoughts:true,thinkingLevel:level.to_ascii_uppercase()});
    }
    let budget = conn.thinking_budgets[level].as_i64().unwrap_or_else(|| {
        if !id.contains("2.5-pro") && !id.contains("2.5-flash") {
            return -1;
        }
        match level {
            "minimal"
                if conn.descriptor["api"] != "google-vertex" && id.contains("2.5-flash-lite") =>
            {
                512
            }
            "minimal" => 128,
            "low" => 2048,
            "medium" => 8192,
            _ if id.contains("2.5-pro") => 32768,
            _ => 24576,
        }
    });
    Ok(object! {includeThoughts:true,thinkingBudget:budget})
}

pub fn request(
    conn: &Connection,
    history: &Value,
    definitions: &Value,
    options: &RequestOptions,
) -> Result<Value, Error> {
    let mut contents: Vec<Value> = Vec::new();
    let mut system = Vec::new();
    let vision = conn.descriptor["input"].members().any(|v| v == "image");
    // Images of tool results below Gemini 3 go in one turn after the last
    // result: the responses to one reply's calls must share a turn.
    let mut shown: Vec<Value> = Vec::new();
    let flush = |contents: &mut Vec<Value>, shown: &mut Vec<Value>| {
        if !shown.is_empty() {
            let mut parts = vec![object! {text:"Tool result image:"}];
            parts.append(shown);
            contents.push(object! {role:"user",parts:parts});
        }
    };
    for msg in history.members() {
        let role = msg["role"].as_str().unwrap_or("");
        if role != "tool" {
            flush(&mut contents, &mut shown);
        }
        if role == "system" {
            if let Some(s) = system_text(&msg["content"]) {
                system.push(s);
            }
            continue;
        }
        let parts = if role == "assistant" {
            let src = &msg["_sourceBlocks"];
            let same = src["api"] == conn.descriptor["api"]
                && src["provider"] == conn.provider.as_str()
                && src["model"] == conn.model.as_str();
            assistant_parts(msg, same, &conn.model)?
        } else {
            content_parts(&crate::provider::filter_images(
                &msg["content"],
                vision,
                options.block_images,
                role == "tool",
            ))?
        };
        if role == "tool" {
            let mut images: Vec<_> = parts
                .iter()
                .filter(|p| p.has_key("inlineData"))
                .cloned()
                .collect();
            let text = parts
                .iter()
                .filter_map(|p| p["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let text = if text.is_empty() && !images.is_empty() {
                "(see attached image)"
            } else {
                &text
            };
            let mut response = object! {name:msg["name"].clone(),response:if msg["is_error"]==true {object!{error:text}} else {object!{output:text}}};
            if requires_id(&conn.model) {
                response["id"] = msg["tool_call_id"].clone();
            }
            if !images.is_empty() && gemini_major(&conn.model).is_none_or(|v| v >= 3) {
                response["parts"] = std::mem::take(&mut images).into();
            }
            let part = object! {functionResponse:response};
            if let Some(last) = contents.last_mut().filter(|m| {
                m["role"] == "user" && m["parts"].members().any(|p| p.has_key("functionResponse"))
            }) {
                last["parts"].push(part)?;
            } else {
                contents.push(object! {role:"user",parts:vec![part]});
            }
            shown.append(&mut images);
        } else if !parts.is_empty() {
            contents.push(object! {role:if role=="assistant" {"model"} else {"user"},parts:parts});
        }
    }
    flush(&mut contents, &mut shown);
    let mut body =
        object! {contents:contents,generationConfig:object!{maxOutputTokens:options.output_limit}};
    if conn.descriptor["samplingParams"]["temperature"].is_number() {
        body["generationConfig"]["temperature"] =
            conn.descriptor["samplingParams"]["temperature"].clone();
    }
    if !system.is_empty() {
        body["systemInstruction"] =
            object! {role:"user",parts:vec![object!{text:system.join("\n\n")}]};
    }
    if conn.descriptor["reasoning"] == true {
        body["generationConfig"]["thinkingConfig"] = thinking(conn)?;
    }
    if !definitions.is_empty() {
        let supports_strict = gemini_major(&conn.model).is_some_and(|version| version >= 3);
        let mut validated = false;
        let mut tools = Vec::new();
        for definition in definitions.members() {
            let function = &definition["function"];
            let (schema, strict) =
                crate::tools::strict_schema::tool_parameters(definition, supports_strict)?;
            validated |= strict;
            tools.push(object! {
                name:function["name"].clone(),
                description:function["description"].clone(),
                parametersJsonSchema:schema
            });
        }
        let choice = conn
            .operation_tool_choice
            .as_ref()
            .and_then(Value::as_str)
            .filter(|choice| !choice.is_empty());
        let mode = match choice {
            Some("none") => Some("NONE"),
            Some("any") => Some("ANY"),
            _ if validated => Some("VALIDATED"),
            Some(_) => Some("AUTO"),
            None => None,
        };
        if let Some(mode) = mode {
            body["toolConfig"] = object! {functionCallingConfig:object!{mode:mode}};
        }
        body["tools"] = vec![object! {functionDeclarations:tools}].into();
    }
    Ok(body)
}

#[derive(Clone)]
pub struct Response {
    blocks: Vec<Value>,
    active: Option<&'static str>,
    reason: String,
    stop: &'static str,
    error_message: Option<String>,
    id: Value,
    usage: Value,
}
impl Default for Response {
    fn default() -> Self {
        Self {
            blocks: Vec::new(),
            active: None,
            reason: String::new(),
            stop: "pending",
            error_message: None,
            id: Value::Null,
            usage: Value::Null,
        }
    }
}
impl Response {
    fn end_block(&mut self, events: &Events) -> Result<(), Error> {
        if let Some(kind) = self.active.take() {
            let i = self.blocks.len() - 1;
            events.signed_content_end(kind, i, &self.blocks[i])?;
        }
        Ok(())
    }

    pub fn event(&mut self, chunk: &Value, model: &Value, events: &Events) -> Result<(), Error> {
        if !chunk["error"].is_null() {
            return Err(crate::stream::coded_message(chunk, "Google provider error").into());
        }
        if let Some(reason) = chunk["promptFeedback"]["blockReason"].as_str() {
            return Err(format!("Google blocked this prompt ({reason}). Change what you asked, or switch models with /model.").into());
        }
        if self.id.is_null() && !chunk["responseId"].is_empty() {
            self.id = chunk["responseId"].clone();
        }
        let candidate = &chunk["candidates"][0];
        for part in candidate["content"]["parts"].members() {
            if let Some(text) = part["text"].as_str() {
                let kind = if part["thought"] == true {
                    "thinking"
                } else {
                    "text"
                };
                if self.active != Some(kind) {
                    self.end_block(events)?;
                    self.active = Some(kind);
                    let mut block = object! {"type":kind};
                    block[kind] = "".into();
                    self.blocks.push(block);
                    events.update(
                        object! {"type":format!("{kind}_start"),contentIndex:self.blocks.len()-1},
                    )?;
                }
                let i = self.blocks.len() - 1;
                let mut content = self.blocks[i][kind].take_string().unwrap_or_default();
                content.push_str(text);
                self.blocks[i][kind] = content.into();
                if part["thoughtSignature"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty())
                {
                    self.blocks[i][if kind == "text" {
                        "textSignature"
                    } else {
                        "thinkingSignature"
                    }] = part["thoughtSignature"].clone();
                }
                events
                    .update(object! {"type":format!("{kind}_delta"),contentIndex:i,delta:text})?;
            }
            let call = &part["functionCall"];
            if call.is_object() {
                self.end_block(events)?;
                let name = call["name"].as_str().unwrap_or("");
                let id = call["id"]
                    .as_str()
                    .filter(|id| !id.is_empty() && !self.blocks.iter().any(|b| b["id"] == *id))
                    .map(str::to_owned)
                    .unwrap_or_else(|| {
                        static SERIAL: AtomicU64 = AtomicU64::new(1);
                        format!(
                            "{name}_{}_{}",
                            crate::session::millis(),
                            SERIAL.fetch_add(1, Ordering::Relaxed)
                        )
                    });
                let args = if call["args"].is_null() {
                    Value::new_object()
                } else {
                    call["args"].clone()
                };
                let i = self.blocks.len();
                let mut block =
                    object! {"type":"toolCall",id:id.as_str(),name:name,arguments:args.clone()};
                if !part["thoughtSignature"].is_empty() {
                    block["thoughtSignature"] = part["thoughtSignature"].clone();
                }
                self.blocks.push(block.clone());
                events.update(
                    object! {"type":"toolcall_start",contentIndex:i,id:id.as_str(),toolName:name},
                )?;
                events.native_tool_delta(i, &args.dump(), || block.clone())?;
                events.update(object! {"type":"toolcall_end",contentIndex:i,toolCall:block})?;
            }
        }
        if let Some(reason) = candidate["finishReason"]
            .as_str()
            .filter(|reason| !reason.is_empty())
        {
            self.reason = reason.to_owned();
            self.stop = match reason {
                "STOP" if self.blocks.iter().any(|block| block["type"] == "toolCall") => {
                    "tool_calls"
                }
                "STOP" => "stop",
                "MAX_TOKENS" => "length",
                "BLOCKLIST"
                | "PROHIBITED_CONTENT"
                | "SPII"
                | "SAFETY"
                | "IMAGE_SAFETY"
                | "IMAGE_PROHIBITED_CONTENT"
                | "IMAGE_RECITATION"
                | "IMAGE_OTHER"
                | "RECITATION"
                | "FINISH_REASON_UNSPECIFIED"
                | "OTHER"
                | "LANGUAGE"
                | "MALFORMED_FUNCTION_CALL"
                | "UNEXPECTED_TOOL_CALL"
                | "TOO_MANY_TOOL_CALLS"
                | "NO_IMAGE" => "error",
                reason => return Err(format!("Unhandled stop reason: {reason}").into()),
            };
        }
        let usage = &chunk["usageMetadata"];
        if usage.is_object() {
            let count = |field: &str| usage[field].as_f64().unwrap_or(0.);
            let cache = count("cachedContentTokenCount");
            let reasoning = count("thoughtsTokenCount");
            self.usage = object! {input:count("promptTokenCount")-cache,output:count("candidatesTokenCount")+reasoning,cacheRead:cache,cacheWrite:0,reasoning:reasoning,totalTokens:count("totalTokenCount")};
            crate::session_message::price_usage(&mut self.usage, &model["cost"]);
            events.set_usage(self.usage.clone());
        }
        Ok(())
    }
    pub fn apply(self, message: &mut Value) {
        message["content"] = self.blocks.into();
        if !self.id.is_null() {
            message["responseId"] = self.id;
        }
        if !self.reason.is_empty() {
            message["rawStopReason"] = self.reason.into();
        }
        if !self.usage.is_null() {
            message["usage"] = self.usage;
        }
        if let Some(error) = self.error_message {
            message["errorMessage"] = error.into();
        }
    }

    pub(super) fn stop_reason(&self) -> &'static str {
        match self.stop {
            "tool_calls" => "toolUse",
            stop => stop,
        }
    }

    pub fn finish(&mut self, model: &Value, events: &Events) -> Result<(Value, String), Error> {
        self.end_block(events)?;
        let error = match self.stop {
            "pending" => {
                let provider = if model["api"] == "google-vertex" {
                    "Google Vertex"
                } else {
                    "Google"
                };
                Some(format!("{provider} stream ended without a finish reason"))
            }
            "error" => Some(format!("Provider stopped with: {}", self.reason)),
            _ => None,
        };
        if let Some(error) = error {
            self.stop = "error";
            self.error_message = Some(error.clone());
            return Err(error.into());
        }
        let message = object! {role:"assistant",api:model["api"].clone(),provider:model["provider"].clone(),model:model["id"].clone(),content:self.blocks.clone()};
        Ok((
            crate::session_message::decode(&message)?.ok_or("Missing Gemini assistant message")?,
            self.stop.into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::Events;

    const SIG: &str = "AAAAAAAAAAAAAAAAAAAAAA==";

    fn assistant_msg(blocks: Value) -> Value {
        object! {_sourceBlocks:{api:"google-generative-ai",provider:"google",model:"gemini-3-pro-preview",blocks:blocks}}
    }

    #[test]
    fn every_function_response_stays_in_the_turn_after_the_calls() {
        let model = object! {id:"gemini-2.5-pro",api:"google-generative-ai",provider:"google",input:["text","image"]};
        let mut conn = Connection::for_upstream_test(model, "off", None);
        conn.provider = "google".into();
        conn.model = "gemini-2.5-pro".into();
        let call = |id: &str| object! {type:"toolCall",id:id,name:"read",arguments:{}};
        let image = object! {type:"image_url",image_url:{url:"data:image/png;base64,AA=="}};
        let history = json::array![
            object! {role:"user",content:"compare"},
            object! {role:"assistant",_sourceBlocks:{api:"google-generative-ai",provider:"google",model:"gemini-2.5-pro",blocks:[call("1"),call("2")]}},
            object! {role:"tool",tool_call_id:"1",name:"read",content:json::array![image.clone()]},
            object! {role:"tool",tool_call_id:"2",name:"read",content:json::array![image.clone()]}
        ];
        let options = RequestOptions { message_start: None, observer: None, output_limit: 100, block_images: false, cache_retention: None, cache_session: None, sdk_hooks: None, request_metadata: None };
        let body = request(&conn, &history, &json::array![], &options).unwrap();
        let responses = body["contents"][2]["parts"].members().filter(|p| p.has_key("functionResponse")).count();
        assert_eq!(responses, 2, "{}", body["contents"].dump());
        assert_eq!(body["contents"][3]["parts"].members().filter(|p| p.has_key("inlineData")).count(), 2);
    }

    // Upstream packages/ai/test/google-shared-signed-empty-blocks.test.ts (4 cases).
    #[test]
    fn signed_empty_blocks_survive_only_for_same_model() {
        let signed_thinking = assistant_msg(json::array![
            object!{type:"thinking",thinking:"",thinkingSignature:SIG},
            object!{type:"toolCall",id:"call_1",name:"bash",arguments:{command:"ls"}}
        ]);
        let parts = assistant_parts(&signed_thinking, true, "gemini-3-pro-preview").unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0]["thoughtSignature"], SIG);
        assert_eq!(parts[0]["thought"], true);

        let unsigned = assistant_msg(json::array![
            object!{type:"thinking",thinking:""},
            object!{type:"text",text:"   "},
            object!{type:"toolCall",id:"call_1",name:"bash",arguments:{command:"ls"}}
        ]);
        let parts = assistant_parts(&unsigned, true, "gemini-3-pro-preview").unwrap();
        assert_eq!(parts.len(), 1);
        assert!(parts[0].has_key("functionCall"));

        let cross = assistant_parts(&signed_thinking, false, "gemini-3-pro-preview").unwrap();
        assert_eq!(cross.len(), 1);
        assert!(!format!("{cross:?}").contains(SIG));
    }

    #[test]
    fn system_text_accepts_block_arrays() {
        assert_eq!(
            system_text(&json::array![object!{type:"text",text:"a"},object!{type:"text",text:"b"}]),
            Some("a\n\nb".into())
        );
        assert_eq!(system_text(&Value::Null), None);
    }

    // Upstream google-raw-stop-reason.test.ts + google-shared mapStopReason/usage.
    #[test]
    fn finish_reasons_and_usage_match_upstream() {
        let model = object! {id:"gemini-3-pro-preview",api:"google-generative-ai",provider:"google",cost:{}};
        let mut events = Events::new(false);
        let mut r = Response::default();
        r.event(
            &object! {responseId:"r1",candidates:json::array![object!{content:{parts:json::array![object!{functionCall:{name:"bash",args:{command:"ls"}}}]},finishReason:"STOP"}],usageMetadata:{promptTokenCount:10,cachedContentTokenCount:3,candidatesTokenCount:5,thoughtsTokenCount:2,totalTokenCount:17}},
            &model,
            &mut events,
        )
        .unwrap();
        assert_eq!(r.stop_reason(), "toolUse");
        assert_eq!(r.usage["input"].as_f64(), Some(7.));
        assert_eq!(r.usage["output"].as_f64(), Some(7.));
        assert_eq!(r.usage["cacheRead"].as_f64(), Some(3.));
        assert_eq!(r.usage["reasoning"].as_f64(), Some(2.));
        assert_eq!(r.usage["totalTokens"].as_f64(), Some(17.));

        let mut r2 = Response::default();
        r2.event(
            &object! {candidates:json::array![object!{finishReason:"MALFORMED_FUNCTION_CALL"}]},
            &model,
            &mut events,
        )
        .unwrap();
        assert_eq!(
            r2.finish(&model, &events).unwrap_err().to_string(),
            "Provider stopped with: MALFORMED_FUNCTION_CALL"
        );

        let mut r3 = Response::default();
        assert!(
            r3.event(
                &object! {candidates:json::array![object!{finishReason:"BRAND_NEW"}]},
                &model,
                &mut events
            )
            .unwrap_err()
            .to_string()
            .contains("Unhandled stop reason")
        );
    }

    #[test]
    fn google_model_ids_select_the_replay_and_thinking_formats() {
        assert!(requires_id("GEMINI-LIVE-3-flash-preview"));
        assert!(!requires_id("Gemini-2.5-flash"));
        for id in [
            "publishers/google/models/Gemini-3.1-Pro-preview",
            "GEMMA4-31B",
            "Gemini-Flash-Latest",
        ] {
            assert!(uses_thinking_level(id), "{id}");
        }
        for id in [
            "gemini-3-other-pro",
            "gemini-live-3-pro",
            "gemini-2.5-flash",
        ] {
            assert!(!uses_thinking_level(id), "{id}");
        }
    }

    #[test]
    fn vertex_custom_collection_urls_keep_version_and_publisher_scope() {
        for (base, id, path) in [
            (
                "https://example.org/proxy/v1beta1/",
                "partner/example",
                "proxy/v1beta1/publishers/partner/models/example",
            ),
            (
                "https://example.org/proxy",
                "models/example",
                "proxy/v1/models/example",
            ),
            (
                "https://example.org",
                "publishers/partner/models/example",
                "v1/publishers/partner/models/example",
            ),
        ] {
            assert_eq!(
                vertex_endpoint(Some(base), id, None).unwrap(),
                format!("https://example.org/{path}:streamGenerateContent?alt=sse")
            );
        }
        assert!(vertex_endpoint(None, "models/../invalid", None).is_err());
    }
}
