//! Radius and custom gateways which speak Pi's transcript and assistant SSE protocol.
use crate::{Error, connection::Connection, events::Events, provider::RequestOptions};
use json::{JsonValue as Value, object};
use std::collections::{HashMap, HashSet};

pub(crate) fn request(
    connection: &Connection,
    messages: &Value,
    options: &RequestOptions,
) -> Value {
    let mut wire = object! {maxTokens:options.output_limit};
    if let Some(id) = options.cache_session {
        wire["sessionId"] = id.into();
    }
    if connection.thinking != "off" {
        wire["reasoning"] = connection.thinking.into();
    }
    if let Some(retention) = options.optional_cache_retention() {
        wire["cacheRetention"] = retention.into();
    }
    object! {model:connection.model.as_str(),context:{messages:messages.clone()},options:wire}
}

#[derive(Clone)]
pub(crate) struct Response {
    content: Vec<Value>,
    arguments: HashMap<usize, String>,
    open_tool_calls: HashSet<usize>,
    metadata: Value,
    /// See `Stream::cut_off_call`.
    pub(crate) cut_off_call: bool,
}
impl Default for Response {
    fn default() -> Self {
        Self {
            content: Vec::new(),
            arguments: HashMap::new(),
            open_tool_calls: HashSet::new(),
            metadata: Value::Null,
            cut_off_call: false,
        }
    }
}
impl Response {
    /// Whether a `done`/`error` event completed the assistant message.
    pub(crate) fn terminal(&self) -> bool {
        self.metadata.has_key("stopReason")
    }
    pub(crate) fn http_error(
        &mut self,
        status: u16,
        reason: &str,
        body: &str,
        url: &str,
        model: &Value,
    ) -> Error {
        let parsed = json::parse(body).unwrap_or(Value::Null);
        let error = &parsed["error"];
        let code = error["code"].as_str().filter(|c| !c.is_empty());
        let message = format!(
            "{status} {reason}: {}{}",
            crate::provider::cut_error_page(error["message"].as_str().unwrap_or(body)),
            code.map(|s| format!(" ({s})")).unwrap_or_default()
        );
        let now = crate::session::millis();
        let mut details = object! {version:1,provider:model["provider"].clone(),model:model["id"].clone(),url:url,status:status,statusText:reason,timestampMs:now};
        if error.is_object() {
            details["error"] = error.clone();
        } else {
            let mut text: String = body.chars().take(8192).collect();
            if text.len() < body.len() {
                text.push('…');
            }
            details["body"] = text.into();
        }
        let mut diagnostic = object! {"type":"pi_messages_response_failure",timestamp:now,error:{name:"PiMessagesResponseError",message:message.as_str()},details:details};
        if let Some(code) = code {
            diagnostic["error"]["code"] = code.into();
        }
        self.metadata = object! {diagnostics:vec![diagnostic]};
        message.into()
    }
    pub(crate) fn event(
        &mut self,
        packet: &Value,
        events: &Events,
    ) -> Result<Option<(Value, String)>, Error> {
        let kind = packet["type"]
            .as_str()
            .ok_or("Missing pi-messages event type")?;
        match kind {
            "start" => return Ok(None),
            "done" | "error" => {
                self.cut_off_call |= !self.open_tool_calls.is_empty();
                self.metadata = object! {};
                for key in [
                    "usage",
                    "responseId",
                    "providerThinkingLevel",
                    "errorMessage",
                ] {
                    if packet.has_key(key) {
                        self.metadata[key] = packet[key].clone();
                    }
                }
                if packet["rewrite"].is_object() {
                    self.metadata["diagnostics"]=vec![object!{"type":"pi_messages_rewrite",timestamp:crate::session::millis(),details:packet["rewrite"].clone()}].into();
                }
                events.set_usage(packet["usage"].clone());
                self.metadata["stopReason"] = packet["reason"].clone();
                if kind == "error" {
                    return Err(packet["errorMessage"]
                        .as_str()
                        .unwrap_or("Provider request failed")
                        .to_owned()
                        .into());
                }
                let reason = match packet["reason"].as_str() {
                    Some("toolUse") => "tool_calls",
                    Some("stop") => "stop",
                    Some("length") => "length",
                    _ => return Err("Invalid pi-messages terminal reason".into()),
                };
                let msg = object! {role:"assistant",content:self.content.clone()};
                return Ok(Some((
                    crate::session_message::decode(&msg)?.ok_or("Missing assistant message")?,
                    reason.into(),
                )));
            }
            _ => {}
        }
        let index = packet["contentIndex"]
            .as_usize()
            .ok_or("Missing pi-messages contentIndex")?;
        let start = match kind {
            "text_start" => Some(object! {"type":"text",text:Value::String(String::new())}),
            "thinking_start" => {
                Some(object! {"type":"thinking",thinking:Value::String(String::new())})
            }
            "toolcall_start" => Some(
                object! {"type":"toolCall",id:packet["id"].clone(),name:packet["toolName"].clone(),arguments:{}},
            ),
            _ => None,
        };
        if let Some(block) = start {
            if index != self.content.len() {
                return Err("Unexpected pi-messages block index".into());
            }
            self.content.push(block);
            if kind == "toolcall_start" {
                self.open_tool_calls.insert(index);
            }
        } else {
            let block = self
                .content
                .get_mut(index)
                .ok_or("Unknown pi-messages block index")?;
            match kind {
                "text_delta" | "thinking_delta" => {
                    let field = if kind == "text_delta" {
                        "text"
                    } else {
                        "thinking"
                    };
                    let Value::String(text) = &mut block[field] else {
                        return Err("Unexpected pi-messages delta".into());
                    };
                    text.push_str(
                        packet["delta"]
                            .as_str()
                            .ok_or("Missing pi-messages delta")?,
                    );
                }
                "text_end" | "thinking_end" => {
                    let (field, signature) = if kind == "text_end" {
                        ("text", "textSignature")
                    } else {
                        ("thinking", "thinkingSignature")
                    };
                    block[field] = packet["content"].clone();
                    if packet.has_key("contentSignature") {
                        block[signature] = packet["contentSignature"].clone();
                    }
                    if packet.has_key("redacted") {
                        block["redacted"] = packet["redacted"].clone();
                    }
                }
                "toolcall_delta" => {
                    let args = self.arguments.entry(index).or_default();
                    args.push_str(
                        packet["delta"]
                            .as_str()
                            .ok_or("Missing tool argument delta")?,
                    );
                    block["arguments"] = crate::stream_json::parse(args);
                }
                "toolcall_end" => {
                    self.open_tool_calls.remove(&index);
                    for (key, val) in packet["toolCall"].entries() {
                        block[key] = val.clone();
                    }
                    if let Some(arguments) = self.arguments.remove(&index) {
                        self.cut_off_call |= crate::stream_json::cut_off(&arguments);
                    }
                }
                _ => return Err(format!("Unknown pi-messages event {kind}").into()),
            }
        }
        events.update(packet.clone())?;
        Ok(None)
    }
    pub(crate) fn apply(self, message: &mut Value) {
        message["content"] = self.content.into();
        for (key, value) in self.metadata.entries() {
            message[key] = value.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::Events;

    fn model() -> Value {
        object! {id:"m",provider:"local-pi",api:"pi-messages"}
    }

    #[test]
    fn text_stream_finishes_as_stop() {
        let events = Events::new(false);
        let mut response = Response::default();
        assert!(
            response
                .event(&object! {type:"start"}, &events)
                .unwrap()
                .is_none()
        );
        response
            .event(&object! {type:"text_start",contentIndex:0}, &events)
            .unwrap();
        response
            .event(
                &object! {type:"text_delta",contentIndex:0,delta:"lumen-68453"},
                &events,
            )
            .unwrap();
        response
            .event(
                &object! {type:"text_end",contentIndex:0,content:"lumen-68453"},
                &events,
            )
            .unwrap();
        let (message, stop) = response
            .event(
                &object! {type:"done",reason:"stop",usage:{input:5,output:2,totalTokens:7}},
                &events,
            )
            .unwrap()
            .expect("terminal event completes the message");
        assert_eq!(stop, "stop");
        assert_eq!(message["content"].as_str(), Some("lumen-68453"));
        assert_eq!(message["_sourceBlocks"]["blocks"][0]["text"].as_str(), Some("lumen-68453"));
    }

    #[test]
    fn tool_stream_finishes_as_tool_calls() {
        let events = Events::new(false);
        let mut response = Response::default();
        response
            .event(
                &object! {type:"toolcall_start",contentIndex:0,id:"toolu_1",toolName:"read"},
                &events,
            )
            .unwrap();
        response
            .event(
                &object! {type:"toolcall_delta",contentIndex:0,delta:"{\"path\":\"marker.txt\"}"},
                &events,
            )
            .unwrap();
        response.event(&object! {type:"toolcall_end",contentIndex:0,toolCall:{type:"toolCall",id:"toolu_1",name:"read",arguments:{path:"marker.txt"}}}, &events).unwrap();
        let (message, stop) = response
            .event(
                &object! {type:"done",reason:"toolUse",usage:{input:5,output:3,totalTokens:8}},
                &events,
            )
            .unwrap()
            .expect("terminal event completes the message");
        assert_eq!(stop, "tool_calls");
        assert_eq!(message["tool_calls"][0]["function"]["name"].as_str(), Some("read"));
        assert_eq!(message["_sourceBlocks"]["blocks"][0]["name"].as_str(), Some("read"));
    }

    #[test]
    fn a_terminal_event_cannot_run_a_tool_whose_end_never_arrived() {
        let events = Events::new(false);
        let mut response = Response::default();
        response.event(&object! {type:"toolcall_start",contentIndex:0,id:"toolu_1",toolName:"read"}, &events).unwrap();
        response.event(&object! {type:"toolcall_delta",contentIndex:0,delta:"{\"path\":"}, &events).unwrap();
        let (message, reason) = response.event(&object! {type:"done",reason:"toolUse"}, &events).unwrap().expect("terminal event completes the message");
        assert_eq!(reason, "tool_calls");
        assert_eq!(message["tool_calls"][0]["function"]["name"], "read");
        assert!(response.cut_off_call);
    }

    #[test]
    fn error_terminal_and_http_error_carry_diagnostics() {
        let events = Events::new(false);
        let mut response = Response::default();
        let error = response
            .event(
                &object! {type:"error",reason:"stop",errorMessage:"gateway down"},
                &events,
            )
            .unwrap_err();
        assert_eq!(error.to_string(), "gateway down");
        let mut failed = Response::default();
        let error = failed.http_error(
            503,
            "Service Unavailable",
            r#"{"error":{"message":"busy","code":"overloaded"}}"#,
            "http://127.0.0.1/messages",
            &model(),
        );
        assert!(error.to_string().contains("503"));
        assert!(error.to_string().contains("busy"));
        assert_eq!(failed.metadata["diagnostics"][0]["type"].as_str(), Some("pi_messages_response_failure"));
    }
}
