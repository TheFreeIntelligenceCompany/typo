//! Pi 1.0 tool-call ID conversion and repair for provider request histories.
use json::{JsonValue as Value, object};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
};

fn base36(mut value: u32) -> String {
    let mut digits = Vec::new();
    loop {
        digits.push(char::from_digit(value % 36, 36).unwrap());
        value /= 36;
        if value == 0 {
            return digits.into_iter().rev().collect();
        }
    }
}

// Matches Pi's shortHash, including JavaScript's UTF-16 code units and 32-bit arithmetic.
pub(super) fn short_hash(id: &str) -> String {
    let mut first = 0xdeadbeef_u32;
    let mut second = 0x41c6ce57_u32;
    for unit in id.encode_utf16().map(u32::from) {
        first = (first ^ unit).wrapping_mul(2654435761);
        second = (second ^ unit).wrapping_mul(1597334677);
    }
    let mix = |a: u32, b: u32| {
        (a ^ (a >> 16)).wrapping_mul(2246822507) ^ (b ^ (b >> 13)).wrapping_mul(3266489909)
    };
    first = mix(first, second);
    second = mix(second, first);
    format!("{}{}", base36(second), base36(first))
}

fn safe_chars(id: &str) -> impl Iterator<Item = char> + '_ {
    id.encode_utf16().map(|unit| match u8::try_from(unit) {
        Ok(b) if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-') => char::from(b),
        _ => '_',
    })
}

/// `sent` cut to `limit`, ending in a hash of the whole id when cut, so two
/// ids that only differ at the end stay two ids.
fn fit(sent: String, limit: usize, id: &str) -> String {
    if sent.encode_utf16().count() <= limit {
        return sent;
    }
    let hash: String = short_hash(id).chars().take(8).collect();
    let mut units = sent.encode_utf16().take(limit - hash.len() - 1).collect::<Vec<_>>();
    units.pop_if(|unit| (0xd800..0xdc00).contains(unit));
    format!("{}_{hash}", String::from_utf16_lossy(&units))
}

fn normalize(id: &str, model: &Value, source: &Value) -> String {
    if crate::responses::uses_api(model) {
        let part = |s: &str| {
            fit(safe_chars(s).collect(), 64, s)
                .trim_end_matches('_')
                .to_owned()
        };
        if matches!(
            model["provider"].as_str(),
            Some("openai" | "openai-codex" | "opencode" | "azure-openai-responses")
        ) && let Some((call, item)) = id.split_once('|')
        {
            let item = if source["api"] != model["api"] || source["provider"] != model["provider"] {
                format!("fc_{}", short_hash(item))
            } else if !item.starts_with("fc_") {
                part(&format!("fc_{item}"))
            } else {
                part(item)
            };
            return format!("{}|{item}", part(call));
        }
        return part(id);
    }
    if crate::google::uses_api(model)
        && !crate::google::requires_id(model["id"].as_str().unwrap_or(""))
    {
        return id.to_owned();
    }
    if matches!(
        model["api"].as_str(),
        Some(
            "anthropic-messages"
                | "bedrock-converse-stream"
                | "google-generative-ai"
                | "google-vertex"
        )
    ) {
        return fit(safe_chars(id).collect(), 64, id);
    }
    if let Some((call, item)) = id.split_once('|') {
        let call: String = safe_chars(call).take(41).collect();
        let item: String = safe_chars(item).take(41).collect();
        let combined = if item.is_empty() {
            call.clone()
        } else {
            format!("{call}_{item}")
        };
        if combined.len() <= 40 {
            return combined;
        }
        let hash: String = short_hash(id).chars().take(8).collect();
        return format!("{}_{}", &call[..call.len().min(39 - hash.len())], hash);
    }
    if model["provider"] == "openai" {
        return fit(id.to_owned(), 40, id);
    }
    id.to_owned()
}

fn tool_name(name: &Value, model: &Value) -> String {
    // Google also accepts '.' and ':' in names; the other APIs do not.
    let google = crate::google::uses_api(model);
    let name: String = name
        .as_str()
        .unwrap_or("")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') || google && matches!(c, '.' | ':')
            {
                c
            } else {
                '_'
            }
        })
        .take(if google { 128 } else { 64 })
        .collect();
    if name.is_empty() {
        "invalid_tool".into()
    } else {
        name
    }
}

/// A model can stream a call no provider accepts back (empty name, empty or
/// repeated id, broken arguments), and it stays in the session for good. Every
/// request is repaired here, so such a session keeps working and resumes.
pub fn repair<'a>(history: &'a Value, model: &Value) -> Cow<'a, Value> {
    let mut changed = false;
    let mut seen = HashSet::new();
    // Calls still waiting for a result: (recorded id, sent id, sent name).
    let mut open: Vec<(String, String, String)> = Vec::new();
    let mut output = Vec::with_capacity(history.len());
    for message in history.members() {
        let mut wire = message.clone();
        match message["role"].as_str() {
            Some("assistant") => {
                open.clear();
                for (index, call) in message["tool_calls"].members().enumerate() {
                    let recorded = call["id"].as_str().unwrap_or("");
                    // Responses IDs are "call|item" and only the call half is
                    // sent, so that half must be unique there.
                    let (head, item) = recorded
                        .find('|')
                        .filter(|_| crate::responses::uses_api(model))
                        .map_or((recorded, ""), |at| recorded.split_at(at));
                    let base = if head.is_empty() { "call_repair" } else { head };
                    let mut unique = base.to_owned();
                    let mut copy = 1;
                    while !seen.insert(unique.clone()) {
                        copy += 1;
                        unique = format!("{base}_{copy}");
                    }
                    let id = format!("{unique}{item}");
                    let name = tool_name(&call["function"]["name"], model);
                    let arguments = call["function"]["arguments"].as_str();
                    let object =
                        arguments.is_some_and(|a| json::parse(a).is_ok_and(|v| v.is_object()));
                    if call["id"] != id.as_str() {
                        wire["tool_calls"][index]["id"] = id.as_str().into();
                        changed = true;
                    }
                    if call["function"]["name"] != name.as_str() {
                        wire["tool_calls"][index]["function"]["name"] = name.as_str().into();
                        changed = true;
                    }
                    if !object {
                        wire["tool_calls"][index]["function"]["arguments"] = "{}".into();
                        changed = true;
                    }
                    open.push((recorded.to_owned(), id, name));
                }
                if wire["_sourceBlocks"]["blocks"].is_array() {
                    let mut calls = open.iter();
                    for block in wire["_sourceBlocks"]["blocks"].members_mut() {
                        if block["type"] != "toolCall" {
                            continue;
                        }
                        let Some((_, id, name)) = calls.next() else {
                            break;
                        };
                        if block["id"] != id.as_str() || block["name"] != name.as_str() {
                            block["id"] = id.as_str().into();
                            block["name"] = name.as_str().into();
                            changed = true;
                        }
                        if !block["arguments"].is_object() {
                            block["arguments"] = Value::new_object();
                            changed = true;
                        }
                    }
                }
            }
            Some("tool") => {
                let recorded = message["tool_call_id"].as_str().unwrap_or("");
                let Some(at) = open
                    .iter()
                    .position(|(wanted, ..)| recorded.is_empty() || wanted == recorded)
                else {
                    // A result without its call is rejected by every provider.
                    changed = true;
                    continue;
                };
                let (_, id, name) = open.remove(at);
                if message["tool_call_id"] != id.as_str() {
                    wire["tool_call_id"] = id.into();
                    changed = true;
                }
                if message.has_key("name") && message["name"] != name.as_str() {
                    wire["name"] = name.into();
                    changed = true;
                }
            }
            Some("user") => open.clear(),
            _ => {}
        }
        output.push(wire);
    }
    if changed {
        Cow::Owned(output.into())
    } else {
        Cow::Borrowed(history)
    }
}

#[derive(Default)]
struct Pending<'a> {
    active: bool,
    calls: Vec<(String, &'a Value)>,
    held_system: Vec<Value>,
}

impl Pending<'_> {
    fn close(&mut self, output: &mut Vec<Value>) {
        for (id, name) in self.calls.drain(..) {
            output.push(object! {role:"tool",tool_call_id:id,name:name.clone(),content:"No result provided",is_error:true});
        }
        self.active = false;
        output.append(&mut self.held_system);
    }
}

pub fn prepare<'a>(history: &'a Value, model: &Value) -> Cow<'a, Value> {
    match repair(history, model) {
        Cow::Borrowed(history) => convert(history, model),
        Cow::Owned(history) => Cow::Owned(convert(&history, model).into_owned()),
    }
}

fn convert<'a>(history: &'a Value, model: &Value) -> Cow<'a, Value> {
    if !history.members().any(|m| !m["tool_calls"].is_empty()) {
        return Cow::Borrowed(history);
    }

    let mut mapped = HashMap::new();
    let mut mistral_ids = HashMap::new();
    let mut pending = Pending::default();
    let mut output = Vec::with_capacity(history.len());
    for message in history.members() {
        let mut wire = message.clone();
        match message["role"].as_str() {
            Some("assistant") => {
                pending.close(&mut output);
                pending.active = !message["tool_calls"].is_empty();
                let source = &message["_sourceBlocks"];
                let same = source["provider"] == model["provider"]
                    && source["model"] == model["id"]
                    && source["api"] == model["api"];
                for (index, call) in message["tool_calls"].members().enumerate() {
                    let Some(id) = call["id"].as_str() else {
                        continue;
                    };
                    let new_id = if same {
                        id.to_owned()
                    } else if model["api"] == "mistral-conversations" {
                        let mut attempt = 0;
                        loop {
                            let candidate = crate::mistral::call_id(id, attempt);
                            if mistral_ids.get(&candidate).is_none_or(|owner| *owner == id) {
                                mistral_ids.insert(candidate.clone(), id);
                                break candidate;
                            }
                            attempt += 1;
                        }
                    } else {
                        normalize(id, model, source)
                    };
                    if new_id != id {
                        wire["tool_calls"][index]["id"] = new_id.clone().into();
                        mapped.insert(id, new_id.clone());
                    }
                    pending.calls.push((new_id, &call["function"]["name"]));
                }
                if wire["_sourceBlocks"]["blocks"].is_array() && !same {
                    for block in wire["_sourceBlocks"]["blocks"].members_mut() {
                        if block["type"] == "toolCall"
                            && let Some(id) = block["id"].as_str().and_then(|s| mapped.get(s))
                        {
                            block["id"] = id.clone().into();
                        }
                    }
                }
            }
            Some("tool") => {
                if let Some(id) = wire["tool_call_id"].as_str().and_then(|s| mapped.get(s)) {
                    wire["tool_call_id"] = id.clone().into();
                }
                pending
                    .calls
                    .retain(|(id, _)| wire["tool_call_id"] != id.as_str());
            }
            Some("system") if pending.active => {
                pending.held_system.push(wire);
                continue;
            }
            Some("user") => pending.close(&mut output),
            _ => {}
        }
        output.push(wire);
    }
    pending.close(&mut output);
    Cow::Owned(output.into())
}

/// The hidden note the next message carries when Typo closed, or crashed, before tool calls finished.
/// The request itself only gets "No result provided" for them, which a model reads as done.
pub(crate) fn unrun_note<'a>(newest_first: impl Iterator<Item = &'a Value>) -> Option<Value> {
    let mut answered = Vec::new();
    // As in `Session::cut_off_note`: `!cmd`, /undo or an extension's message is not a new request.
    for entry in newest_first.filter(|entry| match entry["type"].as_str() {
        Some("message") => matches!(entry["message"]["role"].as_str(), Some("user" | "assistant" | "toolResult")),
        Some("custom_message") => entry["customType"] == "unrun-calls",
        _ => false,
    }) {
        let message = &entry["message"];
        match message["role"].as_str() {
            Some("toolResult") => answered.push(&message["toolCallId"]),
            Some("assistant") if message["stopReason"] == "toolUse" => {
                let unrun: Vec<_> = message["content"]
                    .members()
                    .filter(|part| part["type"] == "toolCall" && !answered.contains(&&part["id"]))
                    .map(|call| {
                        let arguments = &call["arguments"];
                        let what = arguments["path"].as_str().or_else(|| arguments["command"].as_str()).unwrap_or("");
                        format!("{} {what}", call["name"].as_str().unwrap_or("tool"))
                    })
                    .collect();
                return (!unrun.is_empty()).then(|| {
                    let content = format!(
                        "Note from Typo, not written by the user: Typo closed before these tool calls finished, so there is no result for them. Each may have run, fully or part way: {}. Check what happened before running any of them again.",
                        unrun.join("; ")
                    );
                    object! {customType:"unrun-calls",display:false,content:content}
                });
            }
            _ => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_ids_stay_distinct_after_switching_model() {
        let name = "mcp__atlassian_cloud_server__getJiraIssueRemoteIssueLinks";
        let ids = [format!("{name}_1766000000000_1"), format!("{name}_1766000000000_2")];
        let call = |id: &str| object! {id:id,"type":"function",function:{name:name,arguments:"{}"}};
        let history = json::array![
            object! {role:"assistant",_sourceBlocks:{api:"google-generative-ai",provider:"google",model:"gemini-2.5-pro"},tool_calls:[call(&ids[0]), call(&ids[1])]},
            object! {role:"tool",tool_call_id:ids[0].as_str(),content:"a"},
            object! {role:"tool",tool_call_id:ids[1].as_str(),content:"b"}
        ];
        for (api, provider) in [("anthropic-messages","anthropic"),("bedrock-converse-stream","amazon-bedrock"),("openai-responses","github-copilot"),("openai-completions","openai")] {
            let out = prepare(&history, &object! {id:"m",api:api,provider:provider});
            assert_ne!(out[0]["tool_calls"][0]["id"], out[0]["tool_calls"][1]["id"], "{api}");
            assert_eq!(out[1]["tool_call_id"], out[0]["tool_calls"][0]["id"], "{api}");
            assert_eq!(out[2]["tool_call_id"], out[0]["tool_calls"][1]["id"], "{api}");
        }
    }

    #[test]
    fn malformed_calls_are_never_replayed_in_a_rejectable_form() {
        let model = object! {id:"m",api:"openai-completions",provider:"openrouter"};
        let call = |id: &str, name: &str, args: &str| object! {id:id,"type":"function",function:object!{name:name,arguments:args}};
        let result = |id: &str| object! {role:"tool",tool_call_id:id,name:"",content:"r"};
        // Empty name, empty id, duplicate id, broken arguments, orphan result, aborted call.
        let history = json::array![
            object! {role:"user",content:"go"},
            result("nobody"),
            object! {role:"assistant",content:"",_sourceBlocks:{api:"openai-completions",provider:"openrouter",model:"m",blocks:json::array![
                object!{"type":"toolCall",id:"a",name:"",arguments:"oops"}]},
                tool_calls:json::array![call("a","","{not json")]},
            result("a"),
            object! {role:"assistant",content:"",tool_calls:json::array![call("a","read","{}"),call("","bash","[1]")]},
            result("a"),
            result(""),
            object! {role:"assistant",content:"",tool_calls:json::array![call("z","ls","{}")]},
            object! {role:"user",content:"continue"},
        ];
        let out = prepare(&history, &model);
        let mut ids = std::collections::HashSet::new();
        let mut open = Vec::new();
        for message in out.members() {
            if message["role"] == "tool" {
                let id = message["tool_call_id"].as_str().unwrap().to_owned();
                let at = open.iter().position(|c| *c == id).expect("result without its call");
                open.remove(at);
                assert_ne!(message["name"], "");
                continue;
            }
            assert!(open.is_empty(), "call without result: {open:?}");
            for call in message["tool_calls"].members() {
                let id = call["id"].as_str().unwrap();
                assert!(!id.is_empty() && ids.insert(id.to_owned()), "bad id {id:?}");
                assert!(!call["function"]["name"].as_str().unwrap().is_empty());
                assert!(json::parse(call["function"]["arguments"].as_str().unwrap()).unwrap().is_object());
                open.push(id.to_owned());
            }
            for block in message["_sourceBlocks"]["blocks"].members() {
                assert!(!block["name"].as_str().unwrap().is_empty());
                assert!(block["arguments"].is_object());
                assert_eq!(block["id"], message["tool_calls"][0]["id"]);
            }
        }
        assert!(open.is_empty());
    }

    #[test]
    fn same_model_ids_survive_and_system_updates_follow_all_results() {
        let model = object! {id:"m",api:"anthropic-messages",provider:"test"};
        let source = object! {model:"m",api:"anthropic-messages",provider:"test"};
        let id = "some/😀|call";
        let history = json::array![
            object! {role:"assistant",_sourceBlocks:source.clone(),tool_calls:json::array![object!{
            id:id,function:object!{name:"read"}}]},
            object! {role:"system",content:"updated instructions"},
            object! {role:"tool",tool_call_id:id,content:"answer"},
            object! {role:"user",content:"continue"}
        ];
        let same = prepare(&history, &model);
        assert_eq!(same[0]["tool_calls"][0]["id"], id);
        assert_eq!(same[1]["tool_call_id"], id);
        assert_eq!(same[2]["content"], "updated instructions");
        assert_eq!(same.len(), history.len());
        let mut other = model;
        other["id"] = "other".into();
        let cross = prepare(&history, &other);
        assert_eq!(cross[0]["tool_calls"][0]["id"], "some____call");
        assert_eq!(cross[1]["tool_call_id"], "some____call");
        assert_eq!(cross.len(), history.len());
    }

    #[test]
    fn the_next_message_says_which_calls_never_ran() {
        let call = |id: &str, path: &str| object! {type:"toolCall",id:id,name:"write",arguments:{path:path}};
        let reply = object! {type:"message",message:{role:"assistant",stopReason:"toolUse",content:[call("1", "a.txt"), call("2", "b.txt")]}};
        let result = object! {type:"message",message:{role:"toolResult",toolCallId:"1",isError:false}};
        let said = super::unrun_note([&result, &reply].into_iter()).unwrap()["content"].to_string();
        assert!(said.contains("write b.txt") && !said.contains("a.txt"), "{said}");
        let shell = object! {type:"message",message:{role:"bashExecution",command:"ls"}};
        let other = object! {type:"custom_message",customType:"extension",content:"x"};
        assert!(super::unrun_note([&other, &shell, &result, &reply].into_iter()).is_some());
        let given = object! {type:"custom_message",customType:"unrun-calls",content:"x"};
        assert!(super::unrun_note([&shell, &given, &result, &reply].into_iter()).is_none());
        let user = object! {type:"message",message:{role:"user",content:"hi"}};
        assert!(super::unrun_note([&user, &reply].into_iter()).is_none());
    }
}
