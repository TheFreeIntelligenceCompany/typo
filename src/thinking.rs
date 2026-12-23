//! Pi model capabilities and OpenAI-compatible reasoning request formats.
use json::{JsonValue as Value, object};

pub const LEVELS: [&str; 7] = ["off", "minimal", "low", "medium", "high", "xhigh", "max"];

pub fn description(level: &str) -> &'static str {
    match level {
        "off" => "No reasoning: fastest, cheapest",
        "minimal" => "Very brief reasoning (~1k tokens)",
        "low" => "Light reasoning (~2k tokens)",
        "medium" => "Moderate reasoning (~8k tokens)",
        "high" => "Deep (~16k tokens): slower, costs more",
        "xhigh" => "Extra deep (~32k tokens): slower still",
        "max" => "Deepest: slowest, costs most",
        _ => "",
    }
}

pub fn available(model: &Value) -> Vec<&'static str> {
    if model.is_null() {
        return LEVELS.to_vec();
    }
    if model["reasoning"] != true {
        return vec!["off"];
    }
    let map = &model["thinkingLevelMap"];
    LEVELS
        .into_iter()
        .filter(|level| {
            if map.has_key(level) {
                !map[*level].is_null()
            } else {
                !matches!(*level, "xhigh" | "max")
            }
        })
        .collect()
}

pub fn next(model: &Value, current: &str) -> Option<&'static str> {
    if model["reasoning"] != true {
        return None;
    }
    let levels = available(model);
    let index = levels.iter().position(|&level| level == current);
    if levels.is_empty() {
        None
    } else {
        Some(levels[index.map_or(0, |i| (i + 1) % levels.len())])
    }
}

pub fn clamp(model: &Value, requested: &str) -> &'static str {
    let supported = available(model);
    let start = LEVELS
        .iter()
        .position(|&level| level == requested)
        .unwrap_or(0);
    LEVELS[start..]
        .iter()
        .chain(LEVELS[..start].iter().rev())
        .find(|level| supported.contains(level))
        .copied()
        .unwrap_or("off")
}

pub fn configure(request: &mut Value, model: &Value, level: &str, budgets: &Value) {
    if model["reasoning"] != true {
        return;
    }
    let compat = &model["compat"];
    let provider = model["provider"].as_str().unwrap_or("");
    let enabled = level != "off";
    let map = &model["thinkingLevelMap"];
    let budget_level = match level {
        "xhigh" | "max" => "high",
        l => l,
    };
    let default_budget = match budget_level {
        "minimal" => 1024,
        "low" => 2048,
        "medium" => 8192,
        "high" => 16384,
        _ => 0,
    };
    let ceiling = request["max_tokens"]
        .as_u64()
        .or(request["max_completion_tokens"].as_u64())
        .or(model["maxTokens"].as_u64())
        .unwrap_or(0);
    let budget = budgets[budget_level]
        .as_u64()
        .unwrap_or(default_budget)
        .min(ceiling.saturating_sub(1024));
    let budget = (enabled && budget > 0).then_some(budget);
    let budget_field = compat["thinkingTokenBudgetField"].as_str().or_else(|| {
        (compat["supportsThinkingTokenBudget"] == true).then_some("thinking_token_budget")
    });
    if let (Some(field), Some(amount)) = (budget_field, budget) {
        request[field] = amount.into();
    }
    let mapped = map[level].as_str();
    let effort = mapped.unwrap_or(level);
    let supports_effort = compat["supportsReasoningEffort"]
        .as_bool()
        .unwrap_or(!matches!(
            provider,
            "moonshotai" | "moonshotai-cn" | "nvidia" | "together" | "zai" | "xai"
        ));
    let format = compat["thinkingFormat"].as_str().unwrap_or(provider);
    let send_effort = match format {
        "openrouter" | "string-thinking" => {
            if enabled || !map.has_key("off") || mapped.is_some() {
                let value = if enabled {
                    effort
                } else {
                    mapped.unwrap_or("none")
                };
                if format == "openrouter" {
                    request["reasoning"] = object! {effort:value};
                } else {
                    request["thinking"] = value.into();
                }
            }
            false
        }
        "deepseek" | "zai" => {
            if enabled || format == "zai" || !map.has_key("off") || mapped.is_some() {
                request["thinking"] = object! {"type":if enabled {"enabled"} else {"disabled"}};
                if enabled && format == "zai" {
                    request["thinking"]["clear_thinking"] = false.into();
                }
            }
            enabled
        }
        "qwen" => {
            request["enable_thinking"] = enabled.into();
            enabled
        }
        "qwen-chat-template" => {
            request["chat_template_kwargs"] =
                object! {enable_thinking:enabled,preserve_thinking:true};
            false
        }
        "together" => {
            request["reasoning"] = object! {enabled:enabled};
            enabled
        }
        "ant-ling" => {
            if enabled && let Some(value) = mapped {
                request["reasoning"] = object! {effort:value};
            }
            false
        }
        "baseten" | "chat-template" => {
            let (source, target) = if format == "baseten" {
                ("chatTemplateArgs", "chat_template_args")
            } else {
                ("chatTemplateKwargs", "chat_template_kwargs")
            };
            for (k, v) in compat[source].entries() {
                let value = if !v.is_object() {
                    v.clone()
                } else if !enabled && v["omitWhenOff"] == true {
                    continue;
                } else {
                    match v["$var"].as_str() {
                        Some("thinking.enabled") => enabled.into(),
                        Some("thinking.budget") if budget.is_some() => budget.into(),
                        Some("thinking.effort") if enabled || mapped.is_some() => effort.into(),
                        _ => continue,
                    }
                };
                request[target][k] = value;
            }
            format == "baseten" && (enabled || mapped.is_some())
        }
        _ => enabled || mapped.is_some(),
    };
    if supports_effort && send_effort {
        request["reasoning_effort"] = effort.into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_null_disables_a_level_and_clamping_prefers_the_next_higher_level() {
        let model = object! {reasoning:true,thinkingLevelMap:object!{off:Value::Null,medium:Value::Null,max:"maximum"}};
        assert_eq!(available(&model), ["minimal", "low", "high", "max"]);
        for (requested, expected) in [
            ("off", "minimal"),
            ("medium", "high"),
            ("xhigh", "max"),
            ("max", "max"),
            ("invalid", "minimal"),
        ] {
            assert_eq!(clamp(&model, requested), expected);
        }
        assert_eq!(clamp(&object! {reasoning:true}, "max"), "high");
        assert_eq!(available(&object! {reasoning:false}), ["off"]);
    }

    #[test]
    fn reasoning_formats_use_their_provider_wire_fields() {
        let cases = [
            (
                "openrouter",
                object! {reasoning:object!{effort:"strong"}},
                object! {reasoning:object!{effort:"none"}},
            ),
            (
                "deepseek",
                object! {thinking:object!{"type":"enabled"}, reasoning_effort:"strong"},
                object! {thinking:object!{"type":"disabled"}},
            ),
            (
                "together",
                object! {reasoning:object!{enabled:true},reasoning_effort:"strong"},
                object! {reasoning:object!{enabled:false}},
            ),
            (
                "qwen",
                object! {enable_thinking:true,reasoning_effort:"strong"},
                object! {enable_thinking:false},
            ),
            (
                "qwen-chat-template",
                object! {chat_template_kwargs:object!{enable_thinking:true,preserve_thinking:true}},
                object! {chat_template_kwargs:object!{enable_thinking:false,preserve_thinking:true}},
            ),
            (
                "zai",
                object! {thinking:object!{"type":"enabled",clear_thinking:false},reasoning_effort:"strong"},
                object! {thinking:object!{"type":"disabled"}},
            ),
            (
                "openai",
                object! {reasoning_effort:"strong"},
                Value::new_object(),
            ),
            (
                "string-thinking",
                object! {thinking:"strong"},
                object! {thinking:"none"},
            ),
            (
                "ant-ling",
                object! {reasoning:object!{effort:"strong"}},
                Value::new_object(),
            ),
        ];
        for (format, on, off) in cases {
            let model = object! {reasoning:true,thinkingLevelMap:object!{high:"strong"},compat:object!{thinkingFormat:format,supportsReasoningEffort:true}};
            for (level, expected) in [("high", on), ("off", off)] {
                let mut request = Value::new_object();
                configure(&mut request, &model, level, &Value::Null);
                assert_eq!(request, expected, "{format}, {level}");
            }
        }
    }

    #[test]
    fn template_budgets_reserve_room_for_the_answer() {
        let mut model = object! {reasoning:true,maxTokens:8192,compat:object!{thinkingFormat:"baseten",supportsThinkingTokenBudget:true,chatTemplateArgs:object!{budget:object!{"$var":"thinking.budget",omitWhenOff:true},reasoning:object!{"$var":"thinking.enabled"}}}};
        let mut request = object! {max_completion_tokens:2048};
        configure(&mut request, &model, "high", &object! {high:4096});
        assert_eq!(request["thinking_token_budget"], 1024);
        assert_eq!(request["chat_template_args"]["budget"], 1024);
        model["compat"]["thinkingTokenBudgetField"] = "budget".into();
        let mut request = Value::new_object();
        configure(&mut request, &model, "xhigh", &object! {high:512});
        assert_eq!(request["budget"], 512);
        let mut request = Value::new_object();
        configure(&mut request, &model, "off", &Value::Null);
        assert_eq!(
            request,
            object! {chat_template_args:object!{reasoning:false}}
        );
    }
}
