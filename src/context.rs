//! Estimate the active transcript size using Pi's UTF-16 text heuristic and provider usage.
use json::JsonValue as Value;

#[derive(Default)]
pub struct Estimate {
    tokens: u64,
    latest_timestamp: u64,
}

fn chars(s: &str) -> u64 {
    s.encode_utf16().count() as u64
}

fn tools_tokens(tools: &Value) -> u64 {
    if tools.is_empty() {
        0
    } else {
        chars(&tools.dump()).div_ceil(4)
    }
}

pub fn message_tokens(message: &Value) -> u64 {
    if matches!(
        message["role"].as_str(),
        Some("branchSummary" | "compactionSummary")
    ) {
        return chars(message["summary"].as_str().unwrap_or("")).div_ceil(4);
    }
    if message["role"] == "bashExecution" {
        return (chars(message["command"].as_str().unwrap_or(""))
            + chars(message["output"].as_str().unwrap_or("")))
        .div_ceil(4);
    }
    let content = &message["content"];
    let length = if let Some(s) = content.as_str() {
        chars(s)
    } else {
        content
            .members()
            .map(|part| match part["type"].as_str() {
                Some("image" | "image_url") => 4800,
                Some("thinking") => chars(part["thinking"].as_str().unwrap_or("")),
                Some("toolCall") => {
                    chars(part["name"].as_str().unwrap_or("")) + chars(&part["arguments"].dump())
                }
                _ => chars(part["text"].as_str().unwrap_or("")),
            })
            .sum()
    };
    let length = if message["role"] == "system" {
        let sections: u64 = message["sections"]
            .entries()
            .filter_map(|(_, v)| v.as_str())
            .map(chars)
            .sum();
        let tools = if message["toolsAdded"].is_array() {
            chars(&message["toolsAdded"].dump())
        } else {
            0
        };
        length + sections + tools
    } else {
        length
    };
    length.div_ceil(4)
}

fn usage_tokens(message: &Value) -> u64 {
    let usage = &message["usage"];
    usage["totalTokens"]
        .as_u64()
        .filter(|n| *n != 0)
        .unwrap_or_else(|| {
            ["input", "output", "cacheRead", "cacheWrite"]
                .iter()
                .map(|k| usage[*k].as_u64().unwrap_or(0))
                .fold(0, u64::saturating_add)
        })
}

/// Pi's `calculateContextTokens`, including its JavaScript arithmetic: a
/// truthy total wins, otherwise a missing component makes the sum NaN and the
/// usage is ignored.
fn context_tokens(message: &Value) -> u64 {
    let usage = &message["usage"];
    let total = usage["totalTokens"].as_f64().unwrap_or(0.0);
    let tokens = if total != 0.0 {
        total
    } else {
        let mut sum = 0.0;
        for field in ["input", "output", "cacheRead", "cacheWrite"] {
            match usage[field].as_f64() {
                Some(value) => sum += value,
                None => return 0,
            }
        }
        sum
    };
    if tokens.is_finite() && tokens > 0.0 {
        tokens as u64
    } else {
        0
    }
}

/// Pi's `estimateContextTokens` over a raw transcript.
///
/// The most recent successful assistant usage describes its prefix; only the
/// messages after it are estimated textually. Without usable usage the whole
/// transcript is estimated.
pub fn transcript_tokens(messages: &Value) -> u64 {
    let mut latest_timestamp = f64::NEG_INFINITY;
    let mut usage: Option<(usize, u64)> = None;
    for (index, message) in messages.members().enumerate() {
        let timestamp = message["timestamp"].as_f64().unwrap_or(0.0);
        if message["role"] == "assistant" {
            let tokens = context_tokens(message);
            if timestamp >= latest_timestamp
                && !matches!(message["stopReason"].as_str(), Some("aborted" | "error"))
                && tokens > 0
            {
                usage = Some((index, tokens));
            }
        }
        latest_timestamp = latest_timestamp.max(timestamp);
    }
    if let Some((index, tokens)) = usage {
        messages
            .members()
            .skip(index + 1)
            .fold(tokens, |sum, message| {
                sum.saturating_add(message_tokens(message))
            })
    } else {
        messages
            .members()
            .fold(0, |sum, message| sum.saturating_add(message_tokens(message)))
    }
}

pub fn model_window<'a>(
    selected: &Value,
    branch: impl Iterator<Item = &'a Value>,
    providers: &crate::catalog::ProviderRegistrations,
) -> Option<u64> {
    model_window_from_messages(selected, branch.map(|entry| &entry["message"]), providers)
}

pub fn model_window_from_messages<'a>(
    selected: &Value,
    newest_first: impl Iterator<Item = &'a Value>,
    providers: &crate::catalog::ProviderRegistrations,
) -> Option<u64> {
    routed_model_from_messages(selected, newest_first, providers)
        .as_ref()
        .unwrap_or(selected)["contextWindow"]
        .as_u64()
}

pub fn routed_model<'a>(
    selected: &Value,
    branch: impl Iterator<Item = &'a Value>,
    providers: &crate::catalog::ProviderRegistrations,
) -> Option<Value> {
    routed_model_from_messages(selected, branch.map(|entry| &entry["message"]), providers)
}

fn routed_model_from_messages<'a>(
    selected: &Value,
    mut newest_first: impl Iterator<Item = &'a Value>,
    providers: &crate::catalog::ProviderRegistrations,
) -> Option<Value> {
    if selected["api"] != "pi-virtual" {
        return None;
    }
    let response = newest_first.find(|message| {
        message["role"] == "assistant"
            && message["api"] != "pi-virtual"
            && message["stopReason"] != "error"
            && message["stopReason"] != "aborted"
    })?;
    crate::catalog::physical_model(
        response["provider"].as_str()?,
        response["model"].as_str()?,
        providers,
    )
    .ok()
    .flatten()
}

pub fn session_usage(entries: &[Value], window: u64) -> Value {
    let mut branch: Vec<_> =
        crate::session::branch_entries(entries, entries.last().and_then(|e| e["id"].as_str()))
            .collect();
    branch.reverse();
    let projected = crate::session_message::project_with_sources(branch.clone());
    usage_from_projection(&branch, &projected, window)
}

pub fn usage_from_projection(
    branch: &[&Value],
    projected: &[(&Value, Value)],
    window: u64,
) -> Value {
    let estimate = projected_usage(branch, projected);
    let mut result = json::object! {contextWindow:window,tokens:Value::Null,percent:Value::Null};
    if estimate.awaiting_usage {
        return result;
    }
    result["tokens"] = estimate.tokens.into();
    result["percent"] = (estimate.tokens as f64 / window as f64 * 100.).into();
    result
}

pub struct ProjectedUsage {
    pub tokens: u64,
    awaiting_usage: bool,
    pub retained_stale_usage: bool,
}

pub fn projected_usage(branch: &[&Value], projected: &[(&Value, Value)]) -> ProjectedUsage {
    let invalidation = branch
        .iter()
        .rposition(|e| matches!(e["type"].as_str(), Some("compaction" | "context_edit")));
    let compaction = branch.iter().rposition(|e| e["type"] == "compaction");
    let latest = projected.iter().rposition(|(_, m)| {
        m["role"] == "assistant"
            && !matches!(m["stopReason"].as_str(), Some("aborted" | "error"))
            && usage_tokens(m) > 0
    });
    let source = latest.and_then(|n| branch.iter().position(|e| std::ptr::eq(*e, projected[n].0)));
    let tokens = if let Some(n) = latest
        && source > invalidation
    {
        projected[n + 1..]
            .iter()
            .fold(usage_tokens(&projected[n].1), |sum, (_, m)| {
                sum.saturating_add(message_tokens(m))
            })
    } else {
        projected
            .iter()
            .filter(|(_, m)| m["role"] != "system")
            .fold(
                crate::session_message::current_system(projected.iter().map(|(_, m)| m))
                    .as_ref()
                    .map_or(0, message_tokens),
                |sum, (_, m)| sum.saturating_add(message_tokens(m)),
            )
    };
    ProjectedUsage {
        tokens,
        awaiting_usage: compaction.is_some() && source <= compaction,
        retained_stale_usage: source.is_some() && source <= compaction,
    }
}

impl Estimate {
    pub fn system(text: &str, tools: &Value) -> Self {
        Self {
            tokens: chars(text).div_ceil(4) + tools_tokens(tools),
            latest_timestamp: 0,
        }
    }
    pub fn replace_system(&mut self, old: &str, old_tools: &Value, new: &str, new_tools: &Value) {
        let previous = Self::system(old, old_tools).tokens;
        let next = Self::system(new, new_tools).tokens;
        self.tokens = self
            .tokens
            .saturating_add(next.saturating_sub(previous))
            .saturating_sub(previous.saturating_sub(next));
    }
    pub fn observe(&mut self, message: &Value, timestamp: u64) {
        let total = usage_tokens(message);
        if total > 0
            && message["role"] == "assistant"
            && timestamp >= self.latest_timestamp
            && !matches!(message["stopReason"].as_str(), Some("aborted" | "error"))
        {
            self.tokens = total;
        } else {
            self.tokens = self.tokens.saturating_add(message_tokens(message));
        }
        self.latest_timestamp = self.latest_timestamp.max(timestamp);
    }
    pub fn output_limit(&self, model: &Value) -> u64 {
        let max = model["maxTokens"].as_u64().unwrap_or(16384).max(1);
        match model["contextWindow"].as_u64() {
            Some(window) if window > 0 => max.min(
                window
                    .saturating_sub(self.tokens)
                    .saturating_sub(4096)
                    .max(1),
            ),
            _ => max,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::{array, object};

    #[test]
    fn context_usage_reestimates_edited_history_and_only_counts_the_selected_branch() {
        let mut entries = vec![
            object! {"type":"message",id:"s",message:object!{role:"system",content:"",sections:object!{base:"oversized old section",other:"abcd"}}},
            object! {"type":"message",id:"s2",parentId:"s",message:object!{role:"system",content:"",sections:object!{base:"new!",other:Value::Null}}},
            object! {"type":"message",id:"u",parentId:"s2",message:object!{role:"user",content:"first prompt"}},
            object! {"type":"message",id:"a",parentId:"u",message:object!{role:"assistant",content:array![object!{"type":"text",text:"done"}],usage:object!{totalTokens:40}}},
            object! {"type":"message",id:"sibling",parentId:"u",message:object!{role:"assistant",usage:object!{totalTokens:90}}},
            object! {"type":"message",id:"more",parentId:"a",message:object!{role:"user",content:"five!"}},
        ];
        assert_eq!(session_usage(&entries, 100)["tokens"], 42);
        entries.push(object!{"type":"context_edit",id:"edit",parentId:"more",targetId:"u",replacement:object!{content:"x"}});
        assert_eq!(session_usage(&entries, 100)["tokens"], 5);
        entries.push(
            object! {"type":"compaction",id:"c",parentId:"edit",firstKeptEntryId:"a",summary:"sum"},
        );
        assert!(session_usage(&entries, 100)["tokens"].is_null());
        entries.push(object!{"type":"message",id:"err",parentId:"c",message:object!{role:"assistant",stopReason:"error",usage:object!{totalTokens:9}}});
        assert!(session_usage(&entries, 100)["tokens"].is_null());
        entries.push(object!{"type":"message",id:"ok",parentId:"err",message:object!{role:"assistant",stopReason:"stop",usage:object!{input:8,output:2}}});
        assert_eq!(
            session_usage(&entries, 100),
            object! {tokens:10,contextWindow:100,percent:10}
        );
    }

    fn projected_tokens(entries: &[Value]) -> u64 {
        let mut branch: Vec<_> =
            crate::session::branch_entries(entries, entries.last().and_then(|e| e["id"].as_str()))
                .collect();
        branch.reverse();
        let projected = crate::session_message::project_with_sources(branch.clone());
        projected_usage(&branch, &projected).tokens
    }

    // Upstream: packages/ai/test/context-estimate.test.ts.
    #[test]
    fn stale_usage_after_inserted_summary_is_ignored_until_next_response() {
        let mut size = Estimate::system("system", &Value::Null);
        size.observe(&object! {role:"user",content:"summary"}, 200);
        size.observe(
            &object! {role:"assistant",content:json::array![object!{"type":"text",text:"kept"}],usage:object!{totalTokens:9500}},
            100,
        );
        size.observe(&object! {role:"user",content:"x".repeat(4000)}, 300);
        assert_eq!(size.tokens, 1005);
        let mut size = Estimate::default();
        size.observe(&object! {role:"user",content:"summary"}, 200);
        size.observe(
            &object! {role:"assistant",content:json::array![object!{"type":"text",text:"kept"}],usage:object!{totalTokens:9500}},
            100,
        );
        size.observe(&object! {role:"user",content:"new prompt"}, 300);
        size.observe(
            &object! {role:"assistant",content:json::array![object!{"type":"text",text:"kept"}],usage:object!{totalTokens:2000}},
            400,
        );
        size.observe(&object! {role:"user",content:"tail"}, 500);
        assert_eq!(size.tokens, 2001);
    }

    // Upstream: session-context-edit.test.ts projected estimate cases.
    #[test]
    fn projected_usage_respects_latest_context_edit_and_compaction() {
        let large = "discarded input ".repeat(2000);
        let entries = vec![
            object! {"type":"message",id:"u",parentId:Value::Null,message:object!{role:"user",content:large.as_str()}},
            object! {"type":"message",id:"a",parentId:"u",message:object!{role:"assistant",content:"small answer",stopReason:"stop",usage:object!{totalTokens:10001}}},
            object! {"type":"context_edit",id:"e",parentId:"a",targetId:"u",replacement:Value::Null},
        ];
        assert_eq!(projected_tokens(&entries), 3);

        let entries = vec![
            object! {"type":"message",id:"u",parentId:Value::Null,message:object!{role:"user",content:"original"}},
            object! {"type":"context_edit",id:"e",parentId:"u",targetId:"u",replacement:object!{content:"edited"}},
            object! {"type":"message",id:"a",parentId:"e",message:object!{role:"assistant",content:"answer",stopReason:"stop",usage:object!{input:4000,output:100,totalTokens:4100}}},
            object! {"type":"message",id:"n",parentId:"a",message:object!{role:"user",content:"next"}},
        ];
        assert_eq!(projected_tokens(&entries), 4101);

        let entries = vec![
            object! {"type":"message",id:"u",parentId:Value::Null,message:object!{role:"user",content:"small input"}},
            object! {"type":"context_edit",id:"e",parentId:"u",targetId:"u",replacement:object!{content:"edited input"}},
            object! {"type":"message",id:"a",parentId:"e",message:object!{role:"assistant",content:"answer",stopReason:"stop",usage:object!{totalTokens:50001}}},
            object! {"type":"compaction",id:"c",parentId:"a",firstKeptEntryId:"u",summary:"small summary"},
        ];
        assert_eq!(projected_tokens(&entries), 9);
    }

    #[test]
    fn counts_utf16_images_thinking_and_tool_arguments() {
        let mut size = Estimate::system("😀😀a", &Value::Null);
        assert_eq!(size.tokens, 2);
        size.observe(&object!{role:"user",content:array![object!{"type":"image"},object!{"type":"text",text:"a"}]},1);
        assert_eq!(size.tokens, 1203);
        size.observe(&object!{role:"assistant",content:array![object!{"type":"thinking",thinking:"abc"},object!{"type":"toolCall",name:"test",arguments:object!{}}]},2);
        assert_eq!(size.tokens, 1206);
    }

    #[test]
    fn skips_stale_aborted_and_errored_usage_after_a_summary() {
        let mut size = Estimate::default();
        size.observe(&object! {role:"user",content:"summary"}, 10);
        let mut message =
            object! {role:"assistant",content:"answer",usage:object!{totalTokens:999}};
        size.observe(&message, 9);
        for reason in ["aborted", "error"] {
            message["stopReason"] = reason.into();
            size.observe(&message, 12);
        }
        assert_eq!(size.tokens, 8);
        message["stopReason"] = "stop".into();
        message["usage"] = object! {input:10,cacheRead:5,cacheWrite:3,output:2};
        size.observe(&message, 13);
        size.observe(&object! {role:"user",content:"😀😀"}, 14);
        assert_eq!(size.tokens, 21);
        for (window, expected) in [(0, 100), (4110, 1), (4120, 3), (5000, 100)] {
            assert_eq!(
                size.output_limit(&object! {contextWindow:window,maxTokens:100}),
                expected
            );
        }
    }
}
