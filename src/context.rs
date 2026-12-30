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
        // `!!` output is never sent.
        if message["excludeFromContext"] == true {
            return 0;
        }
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

/// Project large text tool results for a model request without editing the session.
/// Tool schemas, conversation text and non-text blocks retain their normal token
/// estimate. For tool text (which may be code, logs or opaque data), budget one
/// UTF-8 byte per available token instead of assuming four characters per token.
#[cfg(test)]
fn fit_tool_results(messages: &Value, tools: &Value, model: &Value) -> Option<(Value, u64)> {
    let window = model["contextWindow"].as_u64().filter(|n| *n > 0)?;
    let mut spans = Vec::new();
    let mut total = 0usize;
    let mut add = |message, part, text: &str| {
        total = total.saturating_add(text.len());
        spans.push((text.len(), message, part));
    };
    for (i, message) in messages
        .members()
        .enumerate()
        .filter(|(_, m)| m["role"] == "tool")
    {
        let content = &message["content"];
        if let Some(text) = content.as_str() {
            add(i, None, text);
        } else {
            for (j, block) in content.members().enumerate() {
                if block["type"] == "text"
                    && let Some(text) = block["text"].as_str()
                {
                    add(i, Some(j), text);
                }
            }
        }
    }
    if total == 0 {
        return None;
    }

    let mut fixed = tools_tokens(tools);
    for message in messages.members() {
        // Allow for chat markers and tool-call IDs. Wire-format assistant calls
        // live outside content and are absent from message_tokens().
        fixed += 8;
        if message["role"] == "tool" {
            fixed += 1200
                * message["content"]
                    .members()
                    .filter(|b| matches!(b["type"].as_str(), Some("image_url" | "image")))
                    .count() as u64;
        } else {
            fixed += message_tokens(message);
            fixed += tools_tokens(&message["tool_calls"]);
            fixed += chars(message["reasoning"].as_str().unwrap_or("")).div_ceil(4);
        }
    }
    let available = window
        .saturating_sub(fixed)
        .saturating_sub((window / 16).min(1024));
    if available < 2 {
        // Non-tool input alone exhausts the window. Leave this to compaction.
        return None;
    }
    let output = model["maxTokens"]
        .as_u64()
        .unwrap_or(16384)
        .min(window / 4)
        .min(available / 2)
        .max(1);
    let mut budget = usize::try_from(available.saturating_sub(output)).unwrap_or(usize::MAX);
    if total <= budget {
        return None;
    }

    // Keep short results intact and share the remaining bytes among larger
    // blocks. Parallel tools keep all of their call IDs and non-text blocks.
    spans.sort_unstable();
    let mut projected = messages.clone();
    let count = spans.len();
    for (n, (size, i, j)) in spans.into_iter().enumerate() {
        let share = budget / (count - n);
        if size <= share {
            budget -= size;
            continue;
        }
        let content = &mut projected[i]["content"];
        let field = match j {
            Some(j) => &mut content[j]["text"],
            None => content,
        };
        let text = field.as_str().unwrap();
        const NOTICE: &str =
            "\n[Tool output shortened for context. Request a smaller range for omitted content.]\n";
        let notice = if share >= NOTICE.len() {
            NOTICE
        } else if share >= 5 {
            "[...]"
        } else {
            ""
        };
        let keep = (share - notice.len()) / 2;
        let mut head = keep;
        let mut tail = size - keep;
        while !text.is_char_boundary(head) {
            head -= 1;
        }
        while !text.is_char_boundary(tail) {
            tail += 1;
        }
        let preview = format!("{}{}{}", &text[..head], notice, &text[tail..]);
        budget = budget.saturating_sub(preview.len());
        *field = preview.into();
    }
    Some((projected, output))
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
    /// Model-aware request projection using a resolved `context_budget::ResolvedPolicy`.
    pub(crate) fn request_with_policy<'a>(
        &self,
        messages: &'a Value,
        tools: &Value,
        model: &Value,
        policy: &crate::context_budget::ResolvedPolicy,
        providers: Option<&crate::catalog::ProviderRegistrations>,
    ) -> (std::borrow::Cow<'a, Value>, u64, crate::context_budget::FitReport) {
        let (projected, limit, mut report) =
            crate::context_budget::fit_outbound_request(messages, tools, policy, providers);
        match projected {
            Some(preview) => (std::borrow::Cow::Owned(preview), limit, report),
            None => {
                // One agreed input estimate. `fit_outbound_request` sizes input with
                // `bytes_per_tool_token`; `output_limit` sizes it at roughly four characters per
                // token. They disagree on the same request, and recomputing here ignored the
                // fitter's figure, so input plus output could exceed the window the fitter
                // believed it was planning within. A server that validates the sum, as vLLM does,
                // rejects that outright instead of truncating.
                //
                // The bound is the window minus the fitter's own input estimate, NOT the fitter's
                // `output_limit`. That figure is a tool-preview reservation capped at a quarter of
                // the window (`context_budget.rs`), which has nothing to do with how long a reply
                // may safely be: clamping to it would cut a 16,384-token reply to 8,192 on a
                // 32,768-token model that asked for no tool results at all.
                let mut effective_limit = if report.mandatory_overflow {
                    limit
                } else {
                    let ceiling = if let Some(explicit) = policy.output_headroom_tokens {
                        self.output_limit(model).min(explicit.max(1))
                    } else {
                        self.output_limit(model)
                    };
                    // Mirrors `fit_outbound_request`: margin is a fraction of the window, capped.
                    let margin = ((policy.context_window as f64) * policy.safety_margin_fraction)
                        .round()
                        .min(1024.0) as u64;
                    let room = policy
                        .context_window
                        .saturating_sub(report.estimated_total_tokens)
                        .saturating_sub(margin);
                    // An unknown window (0) tells us nothing, so it must not clamp to nothing.
                    if policy.context_window == 0 { ceiling } else { ceiling.min(room.max(1)) }
                };
                if effective_limit == 0 {
                    effective_limit = 1;
                }
                // The report is emitted beside this call, so it has to describe what was sent.
                report.output_limit = effective_limit;
                (std::borrow::Cow::Borrowed(messages), effective_limit, report)
            }
        }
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

    /// `request_with_policy` sized the reply from `Estimate::output_limit`, which knows only the
    /// running `self.tokens`, while `fit_outbound_request` measures the actual outbound payload.
    /// When the measured input is the larger of the two, the reply limit has to come down with it,
    /// or input plus output exceeds the window and a server that validates the sum - vLLM does -
    /// rejects the request outright instead of truncating it.
    /// `request_with_policy` sized the reply from `Estimate::output_limit`, which knows only the
    /// estimate's running token count, while `fit_outbound_request` measures the actual outbound
    /// payload. When the measured input is the larger of the two the reply limit has to come down
    /// with it, or input plus output exceeds the window and a server that validates the sum -
    /// vLLM does - rejects the request outright instead of truncating it.
    ///
    /// Asserts the limit RETURNED to the caller, which is what reaches the provider. Asserting
    /// `report.output_limit` instead would be circular: this change sets that field.
    #[test]
    fn a_large_measured_input_brings_the_reply_limit_down_with_it() {
        let bulky = "the quick brown fox jumps over the lazy dog. ".repeat(1_500);
        // Small enough that the fitter shortens nothing, large enough that leaving its tokens out
        // of the input figure would change the answer (14853 instead of 12453).
        let toolish = "x".repeat(2_400);
        let messages = array![
            object! {role:"user",content:bulky.as_str()},
            object! {role:"tool",tool_call_id:"t1",content:toolish.as_str()}
        ];
        let tools = array![];
        let model = object! {contextWindow:32768,maxTokens:16384};
        let policy = crate::context_budget::resolve(&object! {}, &object! {}, "probe", &model)
            .expect("policy resolves");
        let estimate = Estimate::system("short system prompt", &tools);
        let (projected, limit, report) =
            estimate.request_with_policy(&messages, &tools, &model, &policy, None);

        // Preconditions, or the case proves nothing about this branch.
        assert!(matches!(projected, std::borrow::Cow::Borrowed(_)), "must not be shortened");
        assert!(!report.mandatory_overflow, "must not be in mandatory overflow");
        assert!(report.estimated_fixed_tokens > 16_000, "fixture must be bulky");
        assert!(report.estimated_total_tokens > report.estimated_fixed_tokens,
            "the tool result must contribute, or this cannot pin the input figure");

        // window 32768 - measured input 19291 - margin 1024. Before this change the caller got
        // 16384, and 19291 + 16384 overruns the window by 2907 tokens.
        assert_eq!(limit, 12_453, "reply must fit the window beside the measured input");
        assert!(report.estimated_total_tokens + limit <= 32_768, "input plus output must fit");
        assert_eq!(report.output_limit, limit, "telemetry must describe what was sent");
    }

    /// The companion guard, and the reason the bound is the window and not the fitter's own
    /// `output_limit`: that figure is a tool-preview reservation capped at a quarter of the window,
    /// so clamping a reply to it would cut this model's 16,384-token reply to 8,192 on a request
    /// that asked for no tool results at all. Typo uses every output token a model offers.
    ///
    /// Against `origin/main` this fails on the telemetry assertion - the report said 8192 while
    /// the request carried 16384, the invisible mismatch #113 describes - and it failed the first
    /// version of this fix on the limit itself, which clamped the reply to that 8192 reservation.
    #[test]
    fn a_small_request_keeps_the_models_whole_output_allowance() {
        let messages = array![object! {role:"user",content:"hello"}];
        let tools = array![];
        let model = object! {contextWindow:32768,maxTokens:16384};
        let policy = crate::context_budget::resolve(&object! {}, &object! {}, "probe", &model)
            .expect("policy resolves");
        let estimate = Estimate::system("short system prompt", &tools);
        let (_, limit, report) =
            estimate.request_with_policy(&messages, &tools, &model, &policy, None);

        let (_, fitter_reservation, _) =
            crate::context_budget::fit_outbound_request(&messages, &tools, &policy, None);
        assert_eq!(fitter_reservation, 8_192, "fixture assumes the quarter-window reservation");
        assert_eq!(limit, 16_384, "a tiny request keeps the whole allowance, not the reservation");
        assert_eq!(report.output_limit, limit, "telemetry must describe what was sent");
    }

    #[test]
    fn a_command_kept_out_of_context_takes_no_room_in_it() {
        let mut message = object! {role:"bashExecution",command:"cat big",output:"a".repeat(4000)};
        assert!(message_tokens(&message) > 500);
        message["excludeFromContext"] = true.into();
        assert_eq!(message_tokens(&message), 0);
    }

    #[test]
    fn tool_context_budget_preserves_call_ids_images_and_short_results() {
        let large = "表".repeat(16_000);
        let messages = array![
            object! {role:"user",content:"inspect"},
            object! {role:"tool",tool_call_id:"small",content:"ok"},
            object! {role:"tool",tool_call_id:"one",content:large.as_str()},
            object! {role:"tool",tool_call_id:"two",content:[
                {"type":"text","text":large.as_str()},
                {"type":"image_url","image_url":{"url":"data:image/png;base64,AAAA"}}
            ]}
        ];
        let tools = array![];
        let model = object! {contextWindow:16384,maxTokens:2048};
        let (preview, output) = fit_tool_results(&messages, &tools, &model).unwrap();
        assert_eq!(preview[0], messages[0]);
        assert_eq!(preview[1], messages[1]);
        assert_eq!(preview[2]["tool_call_id"], "one");
        assert_eq!(preview[3]["tool_call_id"], "two");
        assert_eq!(preview[3]["content"][1], messages[3]["content"][1]);
        for text in [&preview[2]["content"], &preview[3]["content"][0]["text"]] {
            let text = text.as_str().unwrap();
            assert!(text.starts_with('表') && text.ends_with('表'));
            assert!(text.contains("shortened for context"));
            assert!(text.len() < 6500);
        }
        assert_eq!(output, 2048);
        let low_output = object! {contextWindow:16384,maxTokens:32};
        assert_eq!(
            fit_tool_results(&messages, &tools, &low_output).unwrap().1,
            32
        );
        let big_model = object! {contextWindow:200000,maxTokens:2048};
        assert!(fit_tool_results(&messages, &tools, &big_model).is_none());
        assert!(fit_tool_results(&messages, &tools, &Value::Null).is_none());
    }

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
