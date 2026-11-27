//! Amazon Bedrock ConverseStream request projection.
pub(crate) mod auth;
pub(crate) mod stream;

use crate::{Error, connection::Connection, provider::RequestOptions};
use base64::{Engine, engine::general_purpose::STANDARD};
use json::{JsonValue as Value, object};

fn content_blocks(content: &Value) -> Result<Vec<Value>, Error> {
    let mut blocks = Vec::new();
    let text_block = |s: &str| (!s.trim().is_empty()).then(|| object! {text:s});
    if let Some(text) = content.as_str() {
        blocks.extend(text_block(text));
    }
    for part in content.members() {
        if let Some(text) = part["text"].as_str() {
            blocks.extend(text_block(text));
        } else if part["type"] == "image_url" {
            let (mime, data) = part["image_url"]["url"]
                .as_str()
                .and_then(|s| s.strip_prefix("data:"))
                .and_then(|s| s.split_once(";base64,"))
                .ok_or("Expected inline image")?;
            let format = match mime {
                "image/jpeg" | "image/jpg" => "jpeg",
                "image/png" => "png",
                "image/webp" => "webp",
                "image/gif" => "gif",
                other => return Err(format!("Unknown image type: {other}").into()),
            };
            blocks.push(object! {image:{format:format,source:{bytes:data}}});
        }
    }
    if blocks.is_empty() {
        blocks.push(object! {text:"<empty>"});
    }
    Ok(blocks)
}

fn sanitize_document(value: &mut Value) {
    if value.is_array() {
        for item in value.members_mut() {
            sanitize_document(item);
        }
    } else if value.is_object() {
        value.remove("");
        for (_, item) in value.entries_mut() {
            sanitize_document(item);
        }
    }
}

fn tool_use(id: &Value, name: &Value, mut args: Value) -> Value {
    sanitize_document(&mut args);
    object! {toolUse:{toolUseId:id.clone(), name:name.clone(), input:args}}
}

fn assistant_blocks(msg: &Value, model: &Value, claude: bool) -> Result<Vec<Value>, Error> {
    let mut blocks = Vec::new();
    let source = &msg["_sourceBlocks"];
    if !source["blocks"].is_array() {
        if let Some(text) = msg["content"].as_str().filter(|s| !s.trim().is_empty()) {
            blocks.push(object! {text:text});
        }
        for call in msg["tool_calls"].members() {
            let f = &call["function"];
            blocks.push(tool_use(
                &call["id"],
                &f["name"],
                json::parse(f["arguments"].as_str().unwrap_or("{}"))?,
            ));
        }
        return Ok(blocks);
    }
    let same = source["api"] == model["api"]
        && source["provider"] == model["provider"]
        && source["model"] == model["id"];
    for block in source["blocks"].members() {
        let signature = block["thinkingSignature"].as_str().unwrap_or("");
        let wire = match block["type"].as_str() {
            Some("text") => {
                let Some(text) = block["text"].as_str().filter(|s| !s.trim().is_empty()) else {
                    continue;
                };
                object! {text:text}
            }
            Some("toolCall") => tool_use(&block["id"], &block["name"], block["arguments"].clone()),
            Some("thinking") if block["redacted"] == true => {
                if !same || signature.is_empty() || STANDARD.decode(signature).is_err() {
                    continue;
                }
                object! {reasoningContent:{redactedContent:signature}}
            }
            Some("thinking") => {
                let Some(text) = block["thinking"].as_str().filter(|s| !s.trim().is_empty()) else {
                    continue;
                };
                if !same || (claude && signature.trim().is_empty()) {
                    object! {text:text}
                } else {
                    let mut reasoning = object! {text:text};
                    if claude {
                        reasoning["signature"] = signature.into();
                    }
                    object! {reasoningContent:{reasoningText:reasoning}}
                }
            }
            _ => continue,
        };
        blocks.push(wire);
    }
    Ok(blocks)
}

pub(super) fn request(
    conn: &Connection,
    history: &Value,
    definitions: &Value,
    opts: &RequestOptions,
) -> Result<Value, Error> {
    let model = &conn.descriptor;
    let id = conn.model.to_lowercase();
    let name = model["name"].as_str().unwrap_or("").to_lowercase();
    let claude = id.contains("anthropic.claude")
        || id.contains("anthropic/claude")
        || name.contains("claude");
    let normalized = format!("{id} {name}").replace([' ', '.', ':', '_'], "-");
    let has = |patterns: &[&str]| patterns.iter().any(|p| normalized.contains(p));
    let cache_supported = if normalized.contains("claude") {
        has(&[
            "fable-5",
            "opus-5",
            "sonnet-5",
            "-4-",
            "claude-3-7-sonnet",
            "claude-3-5-haiku",
        ])
    } else {
        env_value(&conn.credential_env, "AWS_BEDROCK_FORCE_CACHE").as_deref() == Some("1")
    };
    let cache = (opts.cache_retention() != "none" && cache_supported).then(|| {
        let mut point = object! {type:"default"};
        if opts.long_cache(true) {
            point["ttl"] = "1h".into();
        }
        object! {cachePoint:point}
    });
    let vision = model["input"].members().any(|m| m == "image");
    let mut system = Vec::new();
    let mut messages: Vec<Value> = Vec::new();
    for (i, msg) in history.members().enumerate() {
        let role = msg["role"].as_str().unwrap_or("");
        let content = match role {
            "system" => {
                if let Some(s) = msg["content"].as_str().filter(|s| !s.is_empty()) {
                    system.push(object! {text:s});
                }
                continue;
            }
            "assistant" => assistant_blocks(msg, model, claude)?,
            "user" | "tool" => {
                let content = crate::provider::filter_images(
                    &msg["content"],
                    vision,
                    opts.block_images,
                    role == "tool",
                );
                let blocks = content_blocks(&content)?;
                if role == "user" {
                    blocks
                } else {
                    let result = object! {toolResult:{toolUseId:msg["tool_call_id"].clone(),content:blocks,status:if msg["is_error"]==true {"error"} else {"success"}}};
                    if i > 0
                        && history[i - 1]["role"] == "tool"
                        && let Some(last) = messages.last_mut()
                    {
                        last["content"].push(result)?;
                        continue;
                    }
                    vec![result]
                }
            }
            _ => continue,
        };
        if !content.is_empty() {
            messages.push(object! {role:if role=="tool" {"user"} else {role},content:content});
        }
    }
    if let Some(point) = cache {
        if let Some(last) = messages.last_mut().filter(|m| m["role"] == "user") {
            last["content"].push(point.clone())?;
        }
        if !system.is_empty() {
            system.push(point);
        }
    }
    let mut body = object! {modelId:conn.model.as_str(),messages:messages,inferenceConfig:{maxTokens:opts.output_limit}};
    if !system.is_empty() {
        body["system"] = system.into();
    }
    let choice = conn.operation_tool_choice.as_ref().unwrap_or(&Value::Null);
    if choice != "none" && !definitions.is_empty() {
        let mut tools = Vec::new();
        let supports_strict = model["compat"]["supportsStrictMode"] == true;
        for d in definitions.members() {
            let f = &d["function"];
            let (parameters, strict) =
                crate::tools::strict_schema::tool_parameters(d, supports_strict)?;
            let mut spec = object! {name:f["name"].clone(),description:f["description"].clone(),inputSchema:{json:parameters}};
            if strict {
                spec["strict"] = true.into();
            }
            tools.push(object! {toolSpec:spec});
        }
        let mut config = object! {tools:tools};
        match choice.as_str() {
            Some("auto") => config["toolChoice"] = object! {auto:{}},
            Some("any") => config["toolChoice"] = object! {any:{}},
            _ if choice["type"] == "tool" && choice["name"].is_string() => {
                config["toolChoice"] = object! {tool:{name:choice["name"].clone()}};
            }
            _ => {}
        }
        body["toolConfig"] = config;
    }
    if let Some(metadata) = opts.request_metadata {
        body["requestMetadata"] = metadata.clone();
    }
    if claude && model["reasoning"] == true && conn.thinking != "off" {
        let level = conn.thinking;
        let native_xhigh = has(&["opus-4-7", "opus-4-8", "opus-5", "sonnet-5", "fable-5"]);
        let mut fields = if native_xhigh || has(&["opus-4-6", "sonnet-4-6"]) {
            let effort = if native_xhigh && level == "xhigh" {
                level
            } else {
                model["thinkingLevelMap"][level]
                    .as_str()
                    .unwrap_or(match level {
                        "minimal" | "low" => "low",
                        "medium" => "medium",
                        _ => "high",
                    })
            };
            object! {thinking:{type:"adaptive"},output_config:{effort:effort}}
        } else {
            let level = if matches!(level, "xhigh" | "max") {
                "high"
            } else {
                level
            };
            let budget = conn.thinking_budgets[level]
                .as_u64()
                .unwrap_or(match level {
                    "minimal" => 1024,
                    "low" => 2048,
                    "medium" => 8192,
                    _ => 16384,
                })
                .min(opts.output_limit.saturating_sub(1024));
            object! {thinking:{type:"enabled",budget_tokens:budget},anthropic_beta:["interleaved-thinking-2025-05-14"]}
        };
        let gov = id.starts_with("us-gov.")
            || id.starts_with("arn:aws-us-gov:")
            || env_value(&conn.credential_env, "AWS_REGION")
                .or_else(|| env_value(&conn.credential_env, "AWS_DEFAULT_REGION"))
                .is_some_and(|s| s.starts_with("us-gov-"));
        if !gov {
            fields["thinking"]["display"] = "summarized".into();
        }
        body["additionalModelRequestFields"] = fields;
    }
    Ok(body)
}

pub(super) fn env_value(env: &Value, key: &str) -> Option<String> {
    env[key]
        .as_str()
        .map(str::to_owned)
        .or_else(|| std::env::var(key).ok())
        .filter(|s| !s.is_empty())
}
