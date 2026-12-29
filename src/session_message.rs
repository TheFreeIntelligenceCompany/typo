//! Convert between provider messages and Pi's provider-independent session transcript.
use crate::Error;
use json::{JsonValue as Value, object};

pub fn blocks(content: &Value) -> Result<Value, Error> {
    if let Some(s) = content.as_str() {
        return Ok(json::array![object! {"type":"text",text:s}]);
    }
    let mut result = Value::new_array();
    for part in content.members() {
        match part["type"].as_str() {
            Some("text") => result.push(part.clone())?,
            Some("image_url") => {
                let url = part["image_url"]["url"]
                    .as_str()
                    .ok_or("Missing image URL")?;
                let (mime, data) = url
                    .strip_prefix("data:")
                    .and_then(|s| s.split_once(";base64,"))
                    .ok_or("Expected inline image")?;
                result.push(object! {"type":"image",mimeType:mime,data:data})?;
            }
            _ => return Err("Unknown content block".into()),
        }
    }
    Ok(result)
}

pub fn encode(
    message: &Value,
    connection: &crate::connection::Connection,
    now: u64,
    tool_name: Option<&str>,
    usage: Option<&Value>,
) -> Result<Value, Error> {
    let mut content = blocks(&message["content"])?;
    Ok(match message["role"].as_str() {
        Some("user") => object! {role:"user",content:content,timestamp:now},
        Some("assistant") => {
            if let Some(thinking) = message["reasoning"].as_str() {
                let mut with_reasoning =
                    json::array![object! {"type":"thinking",thinking:thinking}];
                for block in content.members() {
                    with_reasoning.push(block.clone())?
                }
                content = with_reasoning;
            }
            for call in message["tool_calls"].members() {
                content.push(object!{"type":"toolCall",id:call["id"].clone(),name:call["function"]["name"].clone(),arguments:json::parse(call["function"]["arguments"].as_str().ok_or("Missing tool arguments")?)?})?;
            }
            let stop = if message["tool_calls"].is_empty() {
                "stop"
            } else {
                "toolUse"
            };
            let usage = usage.map_or_else(empty_usage, |reported| {
                normalized_usage(reported, &connection.descriptor)
            });
            let mut assistant = object! {role:"assistant",content:content,api:connection.descriptor["api"].clone(),provider:connection.provider.as_str(),model:connection.model.as_str(),stopReason:stop,timestamp:now,usage:usage};
            if connection.descriptor["api"] == "anthropic-messages"
                && connection.descriptor["compat"]["supportsMidConvoEffort"] == true
            {
                assistant["providerThinkingLevel"] = crate::anthropic::managed_effort(connection);
            }
            assistant
        }
        Some("tool") => {
            object! {role:"toolResult",toolCallId:message["tool_call_id"].clone(),toolName:tool_name.unwrap_or_default(),content:content,isError:message["content"].as_str().is_some_and(|s|s.starts_with("Error: ")),timestamp:now}
        }
        _ => return Err("Unknown message role".into()),
    })
}

fn system_content(message: &Value) -> String {
    message["content"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| {
            message["content"]
                .members()
                .filter(|p| p["type"] == "text")
                .filter_map(|p| p["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        })
}

pub fn system_update(message: &Value) -> String {
    let mut parts = Vec::new();
    let text = system_content(message);
    if !text.is_empty() {
        parts.push(text);
    }
    for (name, value) in message["sections"].entries() {
        let patch = match value.as_str() {
            Some(text) => format!("Updated system prompt section \"{name}\":\n\n{text}"),
            None => format!("Removed system prompt section \"{name}\"."),
        };
        parts.push(patch);
    }
    parts.join("\n\n")
}

pub fn current_system<'a>(messages: impl Iterator<Item = &'a Value>) -> Option<Value> {
    let mut timestamp = None;
    let mut content = Vec::new();
    let mut sections = Value::new_object();
    let mut tools = Value::new_object();
    for m in messages.filter(|m| m["role"] == "system") {
        timestamp = timestamp.or_else(|| m["timestamp"].as_u64());
        let text = system_content(m);
        if !text.is_empty() {
            content.push(text);
        }
        for (k, v) in m["sections"].entries() {
            if v.is_null() {
                sections.remove(k);
            } else {
                sections[k] = v.clone();
            }
        }
        for tool in m["toolsRemoved"].members() {
            if let Some(k) = tool["name"].as_str() {
                tools.remove(k);
            }
        }
        for tool in m["toolsAdded"].members() {
            if let Some(k) = tool["name"].as_str() {
                tools[k] = tool.clone();
            }
        }
    }
    if timestamp.is_none() && content.is_empty() && sections.is_empty() && tools.is_empty() {
        return None;
    }
    let mut system =
        json::object! {role:"system",content:content.join("\n\n"),timestamp:timestamp.unwrap_or(0)};
    if !sections.is_empty() {
        system["sections"] = sections;
    }
    if !tools.is_empty() {
        system["toolsAdded"] = tools
            .entries()
            .map(|(_, v)| v.clone())
            .collect::<Vec<_>>()
            .into();
    }
    Some(system)
}

pub fn router_message(message: &Value) -> Result<Option<Value>, Error> {
    let content = match message["role"].as_str() {
        Some("user" | "assistant" | "system" | "toolResult") => return Ok(Some(message.clone())),
        Some("custom") => match message["content"].as_str() {
            Some(text) => json::array![object! { "type":"text",text:text }],
            None => message["content"].clone(),
        },
        Some("compactionSummary" | "branchSummary" | "bashExecution") => {
            let Some(decoded) = decode(message)? else {
                return Ok(None);
            };
            decoded["content"].clone()
        }
        _ => return Ok(None),
    };
    Ok(Some(
        object! {role:"user",content:content,timestamp:message["timestamp"].clone()},
    ))
}

pub fn decode(message: &Value) -> Result<Option<Value>, Error> {
    if message["role"] == "assistant"
        && matches!(message["stopReason"].as_str(), Some("aborted" | "error"))
    {
        return Ok(None);
    }
    let mut parts = Value::new_array();
    let mut calls = Value::new_array();
    let mut text = String::new();
    if let Some(s) = message["content"].as_str() {
        text.push_str(s)
    }
    let mut reasoning = String::new();
    for block in message["content"].members() {
        match block["type"].as_str(){
            Some("thinking")=>reasoning.push_str(block["thinking"].as_str().unwrap_or("")),
            Some("text")=>{text.push_str(block["text"].as_str().unwrap_or_default()); parts.push(block.clone())?;}
            Some("image")=>{
                parts.push(object!{"type":"image_url",image_url:object!{url:format!("data:{};base64,{}",block["mimeType"],block["data"])}})?;
            }
            Some("toolCall")=>calls.push(object!{"type":"function",id:block["id"].clone(),function:object!{name:block["name"].clone(),arguments:block["arguments"].dump()}})?,
            _=>{}
        }
    }
    Ok(Some(match message["role"].as_str() {
        Some("user" | "custom") if message["content"].is_array() => {
            object! {role:"user",content:parts}
        }
        Some("user") => object! {role:"user",content:text},
        Some("custom") => object! {role:"user",content:[{"type":"text","text":text.as_str()}]},
        Some("branchSummary" | "compactionSummary") => {
            let summary = message["summary"].as_str().unwrap_or("");
            let text = if message["role"] == "branchSummary" {
                format!(
                    "The following is a summary of a branch that this conversation came back from:\n\n<summary>\n{summary}</summary>"
                )
            } else {
                format!(
                    "The conversation history before this point was compacted into the following summary:\n\n<summary>\n{summary}\n</summary>"
                )
            };
            object! {role:"user",content:[{"type":"text","text":text.as_str()}]}
        }
        Some("bashExecution") => {
            if message["excludeFromContext"] == true {
                return Ok(None);
            }
            let mut body = format!("Ran `{}`\n", message["command"]);
            let output = message["output"].as_str().unwrap_or("");
            if output.is_empty() {
                body.push_str("(no output)")
            } else {
                body.push_str(&format!("```\n{output}\n```"))
            }
            if message["cancelled"] == true {
                body.push_str("\n\n(command cancelled)")
            } else if let Some(code) = message["exitCode"].as_i64().filter(|c| *c != 0) {
                body.push_str(&format!("\n\nCommand exited with code {code}"))
            }
            if message["truncated"] == true
                && let Some(path) = message["fullOutputPath"].as_str()
            {
                body.push_str(&format!("\n\n[Output truncated. Full output: {path}]"))
            }
            object! {role:"user",content:[{"type":"text","text":body.as_str()}]}
        }
        Some("system") => {
            let content = system_content(message);
            let prompt = std::iter::once(content.as_str())
                .chain(
                    message["sections"]
                        .entries()
                        .filter_map(|(_, section)| section.as_str()),
                )
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n");
            object! {role:"system",content:prompt}
        }
        Some("assistant") => {
            let mut m = object! {role:"assistant",content:text};
            if !message["endTurn"].is_null() {
                m["endTurn"] = message["endTurn"].clone();
            }
            m["_sourceBlocks"] = object! {api:message["api"].clone(),provider:message["provider"].clone(),model:message["model"].clone(),blocks:message["content"].clone()};
            if message["providerThinkingLevel"].is_string() {
                m["_sourceBlocks"]["providerThinkingLevel"] =
                    message["providerThinkingLevel"].clone();
            }
            if !reasoning.is_empty() {
                m["reasoning"] = reasoning.into()
            }
            if !calls.is_empty() {
                m["tool_calls"] = calls
            }
            m
        }
        Some("toolResult") => {
            object! {role:"tool",is_error:message["isError"].clone(),tool_call_id:message["toolCallId"].clone(),name:message["toolName"].clone(),content:if message["content"].is_array() {parts} else {text.into()}}
        }
        _ => return Ok(None),
    }))
}

pub fn user_text(message: &Value) -> String {
    let content = &message["content"];
    content.as_str().map(str::to_owned).unwrap_or_else(|| {
        content
            .members()
            .filter(|part| part["type"] == "text")
            .filter_map(|part| part["text"].as_str())
            .collect()
    })
}

pub fn fork_messages(entries: &[Value]) -> Vec<(&str, String)> {
    entries
        .iter()
        .filter(|e| e["type"] == "message" && e["message"]["role"] == "user")
        .filter_map(|e| {
            let text = user_text(&e["message"]);
            Some((e["id"].as_str()?, text)).filter(|(_, text)| !text.is_empty())
        })
        .collect()
}

/// Preserve the JSON type of the parent. Imported sessions can have both 42 and "42".
pub fn fork_point(
    entries: &[Value],
    id: impl Into<Value>,
) -> Result<(Option<Value>, String), Error> {
    let id = id.into();
    let entry = entries
        .iter()
        .rfind(|e| e.has_key("id") && e["id"] == id)
        .filter(|e| e["type"] == "message" && e["message"]["role"] == "user")
        .ok_or("Invalid entry ID for forking")?;
    let parent = &entry["parentId"];
    let target =
        (!parent.is_null() && *parent != false && *parent != "" && parent.as_f64() != Some(0.0))
            .then(|| parent.clone());
    Ok((target, user_text(&entry["message"])))
}

pub fn last_assistant_text<'a>(
    mut messages: impl DoubleEndedIterator<Item = &'a Value>,
) -> Option<String> {
    let message = messages.rfind(|m| {
        m["role"] == "assistant" && !(m["stopReason"] == "aborted" && m["content"].is_empty())
    })?;
    let text: String = message["content"]
        .members()
        .filter(|part| part["type"] == "text")
        .filter_map(|part| part["text"].as_str())
        .collect();
    let text = text.trim_matches(typo::ecmascript_whitespace);
    (!text.is_empty()).then(|| text.to_owned())
}

pub fn project(path: Vec<&Value>) -> Result<Vec<Value>, Error> {
    Ok(project_with_sources(path)
        .into_iter()
        .map(|(_, msg)| msg)
        .collect())
}

pub fn context_entries(path: Vec<&Value>) -> Vec<&Value> {
    // A checkpoint replaces earlier context while keeping a suffix of its input.
    if let Some(index) = path.iter().rposition(|e| e["type"] == "compaction") {
        let checkpoint = path[index];
        let first = path[..index]
            .iter()
            .position(|e| e["id"] == checkpoint["firstKeptEntryId"])
            .unwrap_or(index);
        let mut kept = vec![checkpoint];
        kept.extend(
            path[first..index]
                .iter()
                .copied()
                .filter(|e| e["message"]["role"] != "system"),
        );
        kept.extend_from_slice(&path[index + 1..]);
        return kept;
    }
    path
}

fn projection_path<'a>(entries: &'a [Value], leaf: Option<&Value>) -> Vec<&'a Value> {
    if leaf.is_some_and(Value::is_null) {
        return Vec::new();
    }
    let mut branch = crate::session::branch_entries_value(entries, leaf.cloned());
    let mut path: Vec<_> = if let Some(current) = branch.next() {
        std::iter::once(current).chain(branch).collect()
    } else if let Some(last) = entries.last() {
        let mut path = vec![last];
        path.extend(
            crate::session::branch_entries_value(entries, Some(last["parentId"].clone()))
                .take_while(|entry| !std::ptr::eq(*entry, last)),
        );
        path
    } else {
        Vec::new()
    };
    path.reverse();
    path
}

/// Compact snapshot for the extension session manager. An omitted leaf selects
/// the final entry. An explicit null selects the empty root.
pub fn extension_projection(entries: &[Value], leaf: Option<&Value>, window: Option<u64>) -> Value {
    let path = projection_path(entries, leaf);
    let mut thinking = Value::from("off");
    let mut model = Value::Null;
    for entry in &path {
        match entry["type"].as_str() {
            Some("thinking_level_change") => thinking = entry["thinkingLevel"].clone(),
            Some("model_change") => {
                model =
                    object! {provider:entry["provider"].clone(),modelId:entry["modelId"].clone()}
            }
            Some("message") if entry["message"]["role"] == "assistant" => {
                let message = &entry["message"];
                model = Value::new_object();
                for (key, field) in [("provider", "provider"), ("modelId", "model")] {
                    if message.has_key(field) {
                        model[key] = message[field].clone();
                    }
                }
            }
            _ => {}
        }
    }
    let ids: Vec<_> = context_entries(path.clone())
        .iter()
        .map(|e| e["id"].clone())
        .collect();
    let mut messages = Value::new_object();
    let projected = project_with_sources(path.clone());
    let usage = window
        .filter(|size| *size > 0)
        .map(|size| crate::context::usage_from_projection(&path, &projected, size));
    for (source, message) in projected {
        if let Some(id) = source["id"].as_str() {
            if !messages.has_key(id) {
                messages[id] = Value::new_array();
            }
            messages[id].push(message).expect("source message array");
        }
    }
    object! {ids:ids,messages:messages,thinkingLevel:thinking,model:model,usage:usage}
}

pub fn project_with_sources(path: Vec<&Value>) -> Vec<(&Value, Value)> {
    let path = context_entries(path);
    let edits: std::collections::HashMap<_, _> = path
        .iter()
        .filter(|e| e["type"] == "context_edit")
        .filter_map(|e| Some((e["targetId"].as_str()?, &e["replacement"])))
        .collect();
    let mut result = Vec::new();
    for (index, entry) in path.into_iter().enumerate() {
        let replacement = entry["id"].as_str().and_then(|id| edits.get(id));
        if replacement.is_some_and(|v| v.is_null()) {
            continue;
        }
        let mut message = match entry["type"].as_str() {
            Some("message") => {
                let mut m = entry["message"].clone();
                if m["content"].is_null() {
                    match m["role"].as_str() {
                        Some("system") => m["content"] = "".into(),
                        Some("user" | "assistant" | "toolResult") => {
                            m["content"] = Value::new_array()
                        }
                        _ => {}
                    }
                }
                m
            }
            Some("custom_message") => {
                let mut m = object! {role:"custom",content: if entry["content"].is_null() { Value::new_array() } else { entry["content"].clone() }};
                for field in ["customType", "display", "details"] {
                    if entry.has_key(field) {
                        m[field] = entry[field].clone();
                    }
                }
                m
            }
            Some("compaction") if index == 0 => {
                if entry["systemMessage"]["role"] == "system" {
                    result.push((entry, entry["systemMessage"].clone()))
                }
                let mut m = object! {role:"compactionSummary",summary:entry["summary"].clone()};
                if entry.has_key("tokensBefore") {
                    m["tokensBefore"] = entry["tokensBefore"].clone();
                }
                m
            }
            Some("branch_summary") if entry["summary"].as_str().is_some_and(|s| !s.is_empty()) => {
                let mut message = object! {role:"branchSummary",summary:entry["summary"].clone()};
                if entry.has_key("fromId") {
                    message["fromId"] = entry["fromId"].clone();
                }
                message
            }
            _ => continue,
        };
        if matches!(entry["type"].as_str(), Some("message" | "custom_message"))
            && matches!(
                message["role"].as_str(),
                Some("user" | "assistant" | "toolResult" | "custom")
            )
            && let Some(edit) = replacement
        {
            let content = &edit["content"];
            message["content"] =
                if matches!(message["role"].as_str(), Some("assistant" | "toolResult"))
                    && content.is_string()
                {
                    json::array![object! {"type":"text",text:content.clone()}]
                } else {
                    content.clone()
                };
        }
        if entry["type"] != "message" {
            message["timestamp"] = entry["timestamp"]
                .as_str()
                .and_then(crate::session::parse_timestamp)
                .into();
        }
        result.push((entry, message));
    }
    result
}

fn empty_usage() -> Value {
    object! {input:0,output:0,cacheRead:0,cacheWrite:0,totalTokens:0,cost:{input:0,output:0,cacheRead:0,cacheWrite:0,total:0}}
}

pub fn normalized_usage(usage: &Value, model: &Value) -> Value {
    let prompt = usage["prompt_tokens"].as_u64().unwrap_or(0);
    let details = &usage["prompt_tokens_details"];
    let cached = details["cached_tokens"]
        .as_u64()
        .or_else(|| usage["prompt_cache_hit_tokens"].as_u64())
        .or_else(|| usage["cached_tokens"].as_u64())
        .unwrap_or(0);
    let written = details["cache_write_tokens"].as_u64().unwrap_or(0);
    let input = prompt.saturating_sub(cached).saturating_sub(written);
    let output = usage["completion_tokens"].as_u64().unwrap_or(0);
    let counted = input
        .saturating_add(output)
        .saturating_add(cached)
        .saturating_add(written);
    let mut result = object! {input:input,output:output,cacheRead:cached,cacheWrite:written,
    reasoning:usage["completion_tokens_details"]["reasoning_tokens"].as_u64().unwrap_or(0),
    totalTokens:counted};
    price_usage(&mut result, &model["cost"]);
    // OpenRouter says what it charged. Its prices change, and depend on who served the reply.
    // With the user's own provider key it only names its fee, so there the price list is closer.
    if model["provider"] == "openrouter"
        && usage["is_byok"] != true
        && let Some(charged) = usage["cost"].as_f64().filter(|cost| cost.is_finite() && *cost >= 0.)
    {
        // Keep the parts in proportion, so that they still add up.
        let listed = result["cost"]["total"].as_f64().unwrap_or(0.);
        for key in ["input", "output", "cacheRead", "cacheWrite"] {
            let part = result["cost"][key].as_f64().unwrap_or(0.);
            result["cost"][key] = if listed > 0. { part * charged / listed } else { 0. }.into();
        }
        result["cost"]["total"] = charged.into();
    }
    result
}

pub fn price_usage(usage: &mut Value, cost: &Value) {
    let count = |key: &str| usage[key].as_f64().unwrap_or(0.);
    let prompt = count("input") + count("cacheRead") + count("cacheWrite");
    let mut rates = cost;
    let mut matched_threshold = -1.;
    for tier in cost["tiers"].members() {
        if let Some(threshold) = tier["inputTokensAbove"].as_f64()
            && prompt > threshold
            && threshold > matched_threshold
        {
            matched_threshold = threshold;
            rates = tier;
        }
    }
    let rate = |key: &str| rates[key].as_f64().unwrap_or(0.);
    let mut result = Value::new_object();
    let mut total = 0.;
    for key in ["input", "output", "cacheRead", "cacheWrite"] {
        let amount = if key == "cacheWrite" {
            let long = count("cacheWrite1h");
            (rate(key) * (count(key) - long) + rate("input") * 2. * long) / 1_000_000.
        } else {
            (rate(key) / 1_000_000.) * count(key)
        };
        result[key] = amount.into();
        total += amount;
    }
    result["total"] = total.into();
    usage["cost"] = result;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fork_keeps_a_numeric_parent_distinct_from_its_text_namesake() {
        let entries = [
            object! {type:"message",id:42,parentId:Value::Null,message:{role:"user",content:"original"}},
            object! {type:"message",id:"42",parentId:Value::Null,message:{role:"user",content:"other"}},
            object! {type:"message",id:"last",parentId:42,message:{role:"user",content:"draft"}},
        ];
        let (parent, draft) = fork_point(&entries, "last").unwrap();
        assert_eq!(draft, "draft");
        let branch = crate::session::Session::branch_from_value(
            std::path::Path::new("."),
            &entries,
            None,
            parent,
            None,
        )
        .unwrap();
        assert_eq!(branch.history.len(), 1);
        assert_eq!(branch.history[0]["content"], "original");
    }

    #[test]
    fn injected_user_messages_keep_text_blocks_in_both_projections() {
        for raw in [
            r#"{"role":"custom","content":"notice"}"#,
            r#"{"role":"custom","content":[{"type":"text","text":"one"},{"type":"text","text":"two"}]}"#,
            r#"{"role":"compactionSummary","summary":"prior context"}"#,
            r#"{"role":"branchSummary","summary":"other branch"}"#,
            r#"{"role":"bashExecution","command":"pwd","output":"/work","exitCode":0}"#,
        ] {
            let msg = json::parse(raw).unwrap();
            let wire = decode(&msg).unwrap().unwrap();
            let routed = router_message(&msg).unwrap().unwrap();
            assert_eq!(wire["role"], "user");
            assert!(wire["content"].is_array());
            assert_eq!(wire["content"][0]["type"], "text");
            assert_eq!(wire["content"], routed["content"]);
            if msg["content"].is_array() {
                assert_eq!(wire["content"], msg["content"]);
            }
        }
    }

    #[test]
    fn explicit_null_leaf_keeps_the_context_empty() {
        let entries = [object! {type:"message", id:"first", message:{role:"user",content:"hello"}}];
        let rooted = extension_projection(&entries, Some(&Value::Null), None);
        assert_eq!(rooted["ids"].len(), 0);
        assert_eq!(
            extension_projection(&entries, None, None)["ids"][0],
            "first"
        );
        assert_eq!(
            extension_projection(&entries, Some(&Value::from("missing")), None)["ids"][0],
            "first"
        );
    }

    #[test]
    #[ignore = "run by the pinned build-context Vitest suite"]
    fn upstream_context_adapter() {
        let input = std::env::var_os("PI_UPSTREAM_INPUTS").unwrap();
        let output = std::env::var_os("PI_UPSTREAM_OUTPUTS").unwrap();
        let calls = json::parse(&std::fs::read_to_string(input).unwrap()).unwrap();
        let results: Vec<Value> = calls.members().map(|call| {
            let args = &call["args"];
            let entries = args[0].members().cloned().collect::<Vec<_>>();
            let leaf = args.members().nth(1);
            match call["op"].as_str().unwrap() {
                "buildContextEntries" => Value::Array(
                    context_entries(projection_path(&entries, leaf)).into_iter().cloned().collect()
                ),
                "buildSessionContext" => {
                    let projection = extension_projection(&entries, leaf, None);
                    let messages = projection["ids"].members()
                        .flat_map(|id| projection["messages"][id.as_str().unwrap()].members().cloned())
                        .collect::<Vec<_>>();
                    object! {messages:messages, thinkingLevel:projection["thinkingLevel"].clone(), model:projection["model"].clone()}
                }
                op => panic!("unexpected projection operation {op}"),
            }
        }).collect();
        std::fs::write(output, Value::Array(results).dump()).unwrap();
    }

    #[test]
    fn replay_preserves_user_text_blocks_and_legacy_strings() {
        for content in [
            Value::from("legacy"),
            json::array![
                object! {"type":"text",text:"first"},
                object! {"type":"text",text:"second"},
            ],
        ] {
            let user = object! {role:"user", content:content.clone()};
            assert_eq!(decode(&user).unwrap().unwrap()["content"], content);
        }
    }

    #[test]
    fn prices_signed_usage_with_the_first_matching_duplicate_tier() {
        let mut usage = object! {input:-3,output:2,cacheRead:14,cacheWrite:3,cacheWrite1h:8};
        let cost = object! {tiers:json::array![
            object! {inputTokensAbove:10,input:2,output:5,cacheRead:1,cacheWrite:0.1},
            object! {inputTokensAbove:10,input:4,output:10,cacheRead:2,cacheWrite:0.2}
        ]};
        price_usage(&mut usage, &cost);
        for (key, expected) in [("input", -0.000006), ("cacheWrite", 0.0000315)] {
            assert!((usage["cost"][key].as_f64().unwrap() - expected).abs() < 1e-15);
        }
    }

    #[test]
    fn clipboard_text_uses_only_the_latest_assistant_text_blocks() {
        let mut messages = vec![
            object! {role:"assistant",content:json::array![object!{"type":"text",text:"old"}]},
            object! {role:"assistant",content:json::array![
                object!{"type":"thinking",thinking:"private"},
                object!{"type":"text",text:" first"},
                object!{"type":"text",text:" and second  "}
            ]},
            object! {role:"assistant",stopReason:"aborted",content:Value::new_array()},
            object! {role:"user",content:"next"},
        ];
        assert_eq!(
            last_assistant_text(messages.iter()).as_deref(),
            Some("first and second")
        );
        messages.push(
            object! {role:"assistant",content:json::array![object!{"type":"toolCall",name:"read"}]},
        );
        assert!(last_assistant_text(messages.iter()).is_none());
    }

    #[test]
    fn separates_cache_hits_writes_and_reasoning_and_prices_each_token_once() {
        let model = object! {cost:object!{input:2,output:8,cacheRead:0.5,cacheWrite:4}};
        let usage = object! {prompt_tokens:100,completion_tokens:25,prompt_tokens_details:object!{cached_tokens:40,cache_write_tokens:10},completion_tokens_details:object!{reasoning_tokens:20},total_tokens:999};
        let result = normalized_usage(&usage, &model);
        assert_eq!(result["input"], 50);
        assert_eq!(result["reasoning"], 20);
        assert_eq!(result["totalTokens"], 125);
        assert!((result["cost"]["total"].as_f64().unwrap() - 0.00036).abs() < 1e-12);
        // The usage of a real OpenRouter reply, which cost far more than the old price list said.
        let usage = object! {prompt_tokens:9014,completion_tokens:4,cost:0.001128475,prompt_tokens_details:{cached_tokens:0,cache_write_tokens:9003}};
        let mut routed = model.clone();
        routed["provider"] = "openrouter".into();
        let cost = normalized_usage(&usage, &routed)["cost"].take();
        assert_eq!(cost["total"], 0.001128475);
        let parts: f64 = ["input", "output", "cacheRead", "cacheWrite"].iter().filter_map(|key| cost[*key].as_f64()).sum();
        assert!((parts - 0.001128475).abs() < 1e-12);
        assert_ne!(normalized_usage(&usage, &model)["cost"]["total"], 0.001128475);
        for key in ["cached_tokens", "prompt_cache_hit_tokens"] {
            let mut usage = object! {prompt_tokens:60};
            usage[key] = 20.into();
            assert_eq!(normalized_usage(&usage, &model)["input"], 40);
        }
    }
}
