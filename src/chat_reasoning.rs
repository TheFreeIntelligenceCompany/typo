//! OpenAI-compatible Chat Completions reasoning replay, following Pi 1.0.
use json::{JsonValue as Value, object};

pub fn reasoning_field<'a>(model: &Value, field: &'a str) -> &'a str {
    if field == "reasoning" && model["provider"] == "opencode-go" {
        "reasoning_content"
    } else {
        field
    }
}

pub fn valid_detail(detail: &Value) -> bool {
    if (!detail["id"].is_null() && !detail["id"].is_string())
        || (detail.has_key("format") && !detail["format"].is_string())
        || (detail.has_key("index") && !detail["index"].is_number())
    {
        return false;
    }
    match detail["type"].as_str() {
        Some("reasoning.summary") => detail["summary"].is_string(),
        Some("reasoning.encrypted") => detail["data"].is_string(),
        Some("reasoning.text") => {
            detail["text"].is_string()
                && (detail["signature"].is_null() || detail["signature"].is_string())
        }
        _ => false,
    }
}

pub fn append(details: &mut Vec<Value>, detail: &Value) {
    if let Some(last) = details.last_mut()
        && last["type"] == detail["type"]
        && let Some(field) = match detail["type"].as_str() {
            Some("reasoning.summary") => Some("summary"),
            Some("reasoning.text") => Some("text"),
            _ => None,
        }
    {
        let mut text = last[field].take_string().unwrap_or_default();
        text.push_str(detail[field].as_str().unwrap_or_default());
        last[field] = text.into();
        for key in ["id", "index", "format", "signature"] {
            let missing = match key {
                "format" | "signature" => last[key].as_str().is_none_or(str::is_empty),
                _ => last[key].is_null(),
            };
            if missing && detail.has_key(key) && (key != "signature" || field == "text") {
                last[key] = detail[key].clone();
            }
        }
    } else {
        details.push(detail.clone());
    }
}

pub fn assistant_content(wire: &mut Value, source: &Value, model: &Value) {
    let blocks = &source["blocks"];
    let same = source["provider"] == model["provider"]
        && source["api"] == model["api"]
        && source["model"] == model["id"];
    let mut text = Vec::new();
    let mut thoughts = Vec::new();
    let mut signature = None;
    let mut details = None;
    let mut legacy = Vec::new();
    for block in blocks.members() {
        match block["type"].as_str() {
            Some("text") => {
                if let Some(s) = block["text"].as_str().filter(|s| !s.trim().is_empty()) {
                    text.push(s);
                }
            }
            Some("thinking") => {
                if same && details.is_none() {
                    details = block["thinkingSignature"]
                        .as_str()
                        .and_then(|s| json::parse(s).ok())
                        .filter(|v| v.is_array() && !v.is_empty() && v.members().all(valid_detail));
                }
                if let Some(s) = block["thinking"].as_str().filter(|s| !s.trim().is_empty()) {
                    if same {
                        if thoughts.is_empty() {
                            signature = block["thinkingSignature"].as_str();
                        }
                        thoughts.push(s);
                    } else if block["redacted"] != true {
                        text.push(s);
                    }
                }
            }
            Some("toolCall") if same => {
                if let Some(d) = block["thoughtSignature"]
                    .as_str()
                    .and_then(|s| json::parse(s).ok())
                    && valid_detail(&d)
                    && d["type"] == "reasoning.encrypted"
                    && !d["data"].is_empty()
                    && d["id"].as_str().is_some_and(|s| !s.is_empty())
                {
                    legacy.push(d);
                }
            }
            _ => {}
        }
    }
    if let Some(s) = blocks.as_str().filter(|s| !s.trim().is_empty()) {
        text.push(s);
    }
    let details = details.or_else(|| (!legacy.is_empty()).then(|| legacy.into()));
    wire["content"] =
        if text.is_empty() && model["compat"]["requiresAssistantAfterToolResult"] != true {
            Value::Null
        } else {
            text.concat().into()
        };
    if !thoughts.is_empty() {
        if model["compat"]["requiresThinkingAsText"] == true {
            let mut parts = vec![object! {"type":"text",text:thoughts.join("\n\n")}];
            parts.extend(text.into_iter().map(|s| object! {"type":"text",text:s}));
            wire["content"] = parts.into();
        } else if details.is_none()
            && let Some(field @ ("reasoning" | "reasoning_text" | "reasoning_content")) = signature
        {
            wire[reasoning_field(model, field)] = thoughts.join("\n").into();
        }
    }
    if let Some(details) = details {
        wire["reasoning_details"] = details;
    }
}
