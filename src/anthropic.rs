//! Anthropic Messages request projection and incremental content-block decoder.
pub(crate) mod subscription;
use crate::{
    Error,
    connection::{Connection, SdkThinking},
    events::Events,
    stream_json::StreamingArguments,
};
use json::{JsonValue as Value, object};

fn image_block(part: &Value) -> Result<Value, Error> {
    let (mime, data) = part["image_url"]["url"]
        .as_str()
        .and_then(|s| s.strip_prefix("data:"))
        .and_then(|s| s.split_once(";base64,"))
        .ok_or("Expected inline image")?;
    Ok(object! {type:"image",source:{type:"base64",media_type:mime,data:data}})
}

fn content_blocks(content: &Value) -> Result<Vec<Value>, Error> {
    if let Some(text) = content.as_str() {
        return Ok(if text.is_empty() {
            vec![]
        } else {
            vec![object! {"type":"text",text:text}]
        });
    }
    let mut blocks = Vec::new();
    for part in content.members() {
        match part["type"].as_str() {
            Some("text") if part["text"].as_str().is_some_and(|t| !t.is_empty()) => {
                blocks.push(part.clone())
            }
            Some("image_url") => {
                blocks.push(image_block(part)?);
            }
            _ => {}
        }
    }
    Ok(blocks)
}

fn tool_result_content(content: &Value) -> Result<Value, Error> {
    if content.is_string() {
        return Ok(content.clone());
    }
    if !content.members().any(|part| part["type"] == "image_url") {
        let text: Vec<_> = content
            .members()
            .filter_map(|part| part["text"].as_str())
            .collect();
        return Ok(text.join("\n").into());
    }
    let mut blocks = Vec::new();
    if !content.members().any(|part| part["type"] == "text") {
        blocks.push(object! {type:"text",text:"(see attached image)"});
    }
    for part in content.members() {
        if part["type"] == "text" {
            blocks.push(object! {type:"text",text:part["text"].clone()});
        } else if part["type"] == "image_url" {
            blocks.push(image_block(part)?);
        }
    }
    Ok(blocks.into())
}

fn assistant_blocks(msg: &Value, same: bool, allow_empty: bool) -> Result<Vec<Value>, Error> {
    let original = &msg["_sourceBlocks"];
    let mut blocks = Vec::new();
    if original["blocks"].is_array() {
        for block in original["blocks"].members() {
            let signature = &block["thinkingSignature"];
            let signed = signature.as_str().is_some_and(|s| !s.trim().is_empty());
            let part = match block["type"].as_str() {
                Some("thinking") if block["redacted"] == true => {
                    if !same {
                        continue;
                    }
                    object! { "type": "redacted_thinking", data: signature.clone() }
                }
                Some("thinking") if same && (signed || allow_empty) => object! {
                    "type": "thinking",
                    thinking: block["thinking"].clone(),
                    signature: signature.as_str().unwrap_or("")
                },
                Some("thinking")
                    if block["thinking"]
                        .as_str()
                        .is_some_and(|t| !t.trim().is_empty()) =>
                {
                    object! { "type": "text", text: block["thinking"].clone() }
                }
                Some("toolCall") => object! {
                    "type": "tool_use",
                    id: block["id"].clone(),
                    name: block["name"].clone(),
                    input: block["arguments"].clone()
                },
                Some("text") if block["text"].as_str().is_some_and(|t| !t.trim().is_empty()) => {
                    object! { "type": "text", text: block["text"].clone() }
                }
                _ => continue,
            };
            blocks.push(part);
        }
    } else {
        if let Some(t) = msg["reasoning"].as_str().filter(|s| !s.is_empty()) {
            blocks.push(object! {"type":"text",text:t});
        }
        blocks.extend(content_blocks(&msg["content"])?);
        for c in msg["tool_calls"].members() {
            blocks.push(object!{"type":"tool_use",id:c["id"].clone(),name:c["function"]["name"].clone(),input:json::parse(c["function"]["arguments"].as_str().ok_or("Missing tool arguments")?)?});
        }
    }
    Ok(blocks)
}

pub(super) fn effort(conn: &Connection) -> &str {
    let level = conn.thinking;
    if conn.descriptor["compat"]["forceAdaptiveThinking"] != true || level == "off" {
        return "high";
    }
    conn.descriptor["thinkingLevelMap"][level]
        .as_str()
        .unwrap_or(match level {
            "minimal" | "low" => "low",
            "medium" => "medium",
            _ => "high",
        })
}

pub(super) fn managed_effort(conn: &Connection) -> Value {
    match &conn.sdk_thinking {
        Some(SdkThinking::Managed { effort, .. }) => effort.clone(),
        _ => effort(conn).into(),
    }
}

/// Pi's `mapThinkingLevelToEffort`: native level mappings win, otherwise the
/// five generic levels collapse onto `low`/`medium`/`high`.
pub(super) fn map_thinking_level_to_effort(model: &Value, level: &str) -> Value {
    if let Some(mapped) = model["thinkingLevelMap"][level].as_str() {
        return mapped.into();
    }
    match level {
        "minimal" | "low" => "low",
        "medium" => "medium",
        _ => "high",
    }
    .into()
}

/// Pi's `clampMaxTokensToContext`; a non-positive window keeps the caller cap.
fn clamp_max_tokens_to_context(model: &Value, context: &Value, max_tokens: u64) -> u64 {
    let window = model["contextWindow"].as_f64().unwrap_or(0.0);
    if window <= 0.0 {
        return max_tokens.max(1);
    }
    let available = window - crate::context::transcript_tokens(&context["messages"]) as f64 - 4096.;
    (max_tokens as f64).min(available.max(1.)) as u64
}

fn thinking_budget_for_level(level: &str, custom: &Value) -> u64 {
    let level = match level {
        "xhigh" | "max" => "high",
        level => level,
    };
    custom[level].as_u64().unwrap_or(match level {
        "minimal" => 1024,
        "low" => 2048,
        "medium" => 8192,
        _ => 16384,
    })
}

fn adjust_max_tokens_for_thinking(
    base: u64,
    model_max: u64,
    level: &str,
    custom: &Value,
) -> (u64, u64) {
    let mut budget = thinking_budget_for_level(level, custom);
    let max_tokens = base.saturating_add(budget).min(model_max);
    if max_tokens <= budget {
        budget = budget.min(max_tokens.saturating_sub(1024));
    }
    (max_tokens, budget)
}

/// Project `stream`/`streamSimple` options onto the Anthropic contract and
/// return the request's `max_tokens`.
///
/// Unlike the agent loop, raw calls deliberately distinguish an absent
/// `thinkingEnabled` from `false`, ignore `reasoning`, and never inherit the
/// configured thinking level. `streamSimple` derives its own directive first.
pub(crate) fn apply_sdk_options(
    conn: &mut Connection,
    model: &Value,
    context: &Value,
    options: &Value,
    simple: bool,
) -> u64 {
    use crate::extensions::oauth::js_truthy;

    let compat = &model["compat"];
    let managed = compat["supportsMidConvoEffort"] == true;
    let thinking_enabled = if simple {
        js_truthy(&options["reasoning"])
    } else {
        js_truthy(&options["thinkingEnabled"])
    };
    let display = |options: &Value| -> Value {
        if options["thinkingDisplay"].is_null() {
            "summarized".into()
        } else {
            options["thinkingDisplay"].clone()
        }
    };
    let model_max = model["maxTokens"].as_u64().unwrap_or(4096);
    let (max_tokens, legacy_budget) = if !simple {
        (options["maxTokens"].as_u64().unwrap_or(model_max), None)
    } else {
        let base = clamp_max_tokens_to_context(
            model,
            context,
            options["maxTokens"].as_u64().unwrap_or(model_max),
        );
        if thinking_enabled && compat["forceAdaptiveThinking"] != true {
            let (adjusted_max, adjusted_budget) = adjust_max_tokens_for_thinking(
                base,
                model_max,
                options["reasoning"].as_str().unwrap_or(""),
                &options["thinkingBudgets"],
            );
            let max_tokens = clamp_max_tokens_to_context(model, context, adjusted_max);
            let budget = adjusted_budget.min(max_tokens.saturating_sub(1024));
            (max_tokens, Some(budget))
        } else {
            (base, None)
        }
    };
    conn.sdk_thinking = Some(if managed {
        let effort = if simple {
            if thinking_enabled && compat["forceAdaptiveThinking"] == true {
                map_thinking_level_to_effort(model, options["reasoning"].as_str().unwrap_or(""))
            } else {
                "high".into()
            }
        } else if options["effort"].is_null() {
            "high".into()
        } else {
            options["effort"].clone()
        };
        SdkThinking::Managed {
            display: if simple {
                "summarized".into()
            } else {
                display(options)
            },
            effort,
        }
    } else if model["reasoning"] == true {
        if thinking_enabled {
            let display = if simple {
                "summarized".into()
            } else {
                display(options)
            };
            if compat["forceAdaptiveThinking"] == true {
                let effort = if simple {
                    Some(map_thinking_level_to_effort(
                        model,
                        options["reasoning"].as_str().unwrap_or(""),
                    ))
                } else if js_truthy(&options["effort"]) {
                    Some(options["effort"].clone())
                } else {
                    None
                };
                SdkThinking::Adaptive { display, effort }
            } else {
                let budget_tokens = if simple {
                    legacy_budget.unwrap_or(0)
                } else {
                    options["thinkingBudgetTokens"].as_u64().unwrap_or(1024)
                };
                SdkThinking::Budget {
                    display,
                    budget_tokens,
                }
            }
        } else if (simple || options["thinkingEnabled"] == false)
            && !(model["thinkingLevelMap"].has_key("off")
                && model["thinkingLevelMap"]["off"].is_null())
        {
            SdkThinking::Disabled
        } else {
            SdkThinking::Omitted
        }
    } else {
        SdkThinking::Omitted
    });
    conn.sdk_temperature = options["temperature"]
        .as_f64()
        .filter(|_| !thinking_enabled && !managed && compat["supportsTemperature"] != false);
    conn.sdk_interleaved = if simple {
        true
    } else if options["interleavedThinking"].is_null() {
        true
    } else {
        js_truthy(&options["interleavedThinking"])
    };
    max_tokens
}

fn unsupported_strict_keyword(key: &str, value: &Value) -> bool {
    match key {
        "minimum" | "maximum" | "exclusiveMinimum" | "exclusiveMaximum" | "multipleOf"
        | "maxItems" | "uniqueItems" | "minContains" | "maxContains" | "minProperties"
        | "maxProperties" => true,
        "minItems" => !matches!(value.as_f64(), Some(0.0 | 1.0)),
        "format" => !matches!(
            value.as_str(),
            Some(
                "date-time"
                    | "time"
                    | "date"
                    | "duration"
                    | "email"
                    | "hostname"
                    | "uri"
                    | "ipv4"
                    | "ipv6"
                    | "uuid"
            )
        ),
        _ => false,
    }
}

fn tool_definition(definition: &Value, model: &Value) -> Result<Value, Error> {
    let function = &definition["function"];
    let (mut schema, strict) = crate::tools::strict_schema::tool_parameters_with(
        definition,
        model["compat"]["supportsStrictTools"] == true,
        Some(unsupported_strict_keyword),
    )?;
    let properties = schema.remove("properties");
    let required = schema.remove("required");
    if !strict {
        schema = object! {"type":"object"};
    }
    schema["properties"] = if properties.is_null() {
        Value::new_object()
    } else {
        properties
    };
    schema["required"] = if required.is_null() {
        Value::new_array()
    } else {
        required
    };
    let mut tool = object! {
        name: function["name"].clone(),
        description: function["description"].clone(),
        input_schema: schema
    };
    if strict {
        tool["strict"] = true.into();
    }
    if model["compat"]["supportsEagerToolInputStreaming"] != false {
        tool["eager_input_streaming"] = true.into();
    }
    Ok(tool)
}

pub(super) fn betas(
    model: &Value,
    request: &Value,
    headers: &Value,
    subscription: bool,
    interleaved: bool,
) -> Vec<String> {
    if let Some((_, configured)) = headers
        .entries()
        .rfind(|(k, _)| k.eq_ignore_ascii_case("anthropic-beta"))
    {
        let mut seen = std::collections::HashSet::new();
        return configured
            .as_str()
            .unwrap_or("")
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty() && seen.insert(*s))
            .map(str::to_owned)
            .collect();
    }
    let mut betas = Vec::new();
    if subscription {
        betas.extend(["claude-code-20250219", "oauth-2025-04-20"]);
    }
    if !request["tools"].is_empty() && model["compat"]["supportsEagerToolInputStreaming"] == false {
        betas.push("fine-grained-tool-streaming-2025-05-14");
    }
    if interleaved && request["thinking"]["type"] == "enabled" {
        betas.push("interleaved-thinking-2025-05-14");
    }
    if !request["fallbacks"].is_empty() {
        betas.push("server-side-fallback-2026-07-01");
    }
    if model["compat"]["supportsMidConvoEffort"] == true {
        betas.extend([
            "mid-conversation-output-config-2026-07-01",
            "thinking-binding-controls-2026-08-01",
        ]);
    }
    if request["tools"]
        .members()
        .any(|tool| tool["name"] == "__pi_deferred_placeholder__" && tool["defer_loading"] == true)
    {
        betas.push("mid-conversation-tool-changes-2026-07-01");
    }
    if request["speed"] == "fast" {
        betas.push("fast-mode-2026-02-01");
    }
    betas.into_iter().map(str::to_owned).collect()
}

pub fn request(
    conn: &Connection,
    history: &Value,
    definitions: &Value,
    options: &crate::provider::RequestOptions,
    subscription: bool,
) -> Result<Value, Error> {
    let model = &conn.descriptor;
    let vision = model["input"].members().any(|v| v == "image");
    let mut system = Vec::new();
    let mut messages: Vec<Value> = Vec::new();
    let mut pending_system = Vec::new();
    let native_changes = model["compat"]["supportsMidConvoSystemMessages"] == true
        && model["compat"]["supportsMidConvoToolChanges"] == true
        && !definitions.is_empty()
        && history[0]["_nativeToolChanges"] != false;
    let mut declared: std::collections::HashSet<_> = definitions
        .members()
        .filter_map(|d| d["function"]["name"].as_str())
        .collect();
    let mut deferred = Vec::new();
    let managed = model["compat"]["supportsMidConvoEffort"] == true;
    for (index, msg) in history.members().enumerate() {
        let role = msg["role"].as_str().unwrap_or("");
        if role == "user"
            && let Some(text) = msg["content"].as_str()
        {
            if !text.trim_matches(typo::ecmascript_whitespace).is_empty() {
                messages.push(object! {role:"user",content:text});
            }
            continue;
        }
        let mut blocks = match role {
            "system" => {
                let mut content = content_blocks(&msg["content"])?;
                if native_changes && msg["_systemUpdate"] == true {
                    for (field, kind) in [
                        ("toolsRemoved", "tool_removal"),
                        ("toolsAdded", "tool_addition"),
                    ] {
                        for tool in msg[field].members() {
                            let Some(name) = tool["name"].as_str() else {
                                continue;
                            };
                            content
                                .push(object! {type:kind,tool:{type:"tool_reference",name:name}});
                            if field == "toolsAdded" && declared.insert(name) {
                                let mut definition = tool_definition(
                                    &crate::provider::tool_declaration(tool),
                                    model,
                                )?;
                                definition["defer_loading"] = true.into();
                                deferred.push(definition);
                            }
                        }
                    }
                }
                if index == 0 && msg["_systemUpdate"] != true {
                    system.extend(content);
                } else if !content.is_empty() {
                    pending_system.push(object! {role:"system",content:content});
                }
                continue;
            }
            "assistant" => {
                messages.append(&mut pending_system);
                let source0 = &msg["_sourceBlocks"];
                let same = source0["api"] == model["api"]
                    && source0["provider"] == conn.provider.as_str()
                    && source0["model"] == conn.model.as_str();
                let blocks =
                    assistant_blocks(msg, same, model["compat"]["allowEmptySignature"] == true)?;
                let source = &msg["_sourceBlocks"];
                if managed
                    && !blocks.is_empty()
                    && source["api"] == model["api"]
                    && source["provider"] == model["provider"]
                    && matches!(
                        source["providerThinkingLevel"].as_str(),
                        Some("low" | "medium" | "high" | "xhigh" | "max")
                    )
                {
                    messages.push(object! {role:"system",content:[],output_config:{effort:source["providerThinkingLevel"].clone()}});
                }
                blocks
            }
            "user" | "tool" => {
                let c = crate::provider::filter_images(
                    &msg["content"],
                    vision,
                    options.block_images,
                    role == "tool",
                );
                if role == "tool" {
                    let content = tool_result_content(&c)?;
                    vec![
                        object! {"type":"tool_result",tool_use_id:msg["tool_call_id"].clone(),content:content,is_error:msg["is_error"].as_bool().unwrap_or(false)},
                    ]
                } else {
                    let mut parts = content_blocks(&c)?;
                    parts.retain(|block| {
                        block["type"] != "text"
                            || block["text"].as_str().is_some_and(|text| {
                                !text.trim_matches(typo::ecmascript_whitespace).is_empty()
                            })
                    });
                    parts
                }
            }
            _ => continue,
        };
        if blocks.is_empty() {
            continue;
        }
        let consecutive_results =
            role == "tool" && index > 0 && history[index - 1]["role"] == "tool";
        let role = if role == "tool" { "user" } else { role };
        if let Some(prev) = messages.last_mut().filter(|_| consecutive_results) {
            for part in blocks.drain(..) {
                prev["content"].push(part)?;
            }
        } else {
            messages.push(object! {role:role,content:blocks});
        }
    }
    messages.append(&mut pending_system);
    let cache = options.cache_control(model["compat"]["supportsLongCacheRetention"] != false);
    if let Some(cache) = &cache {
        if let Some(b) = system.last_mut() {
            b["cache_control"] = cache.clone();
        }
        if let Some(m) = messages
            .last_mut()
            .filter(|m| m["role"] == "user" || m["role"] == "system")
        {
            if let Some(text) = m["content"].as_str() {
                m["content"] =
                    json::array![object! {type:"text",text:text,cache_control:cache.clone()}];
            } else if let Some(block) = m["content"].members_mut().last() {
                block["cache_control"] = cache.clone();
            }
        }
    }
    if managed {
        let level = managed_effort(conn);
        messages.push(object! {role:"system",content:[],output_config:{effort:level}});
    }
    let limit = options.output_limit;
    let mut body =
        object! {model:conn.model.as_str(),messages:messages,max_tokens:limit,stream:true};
    if matches!(
        conn.effective_service_tier(),
        Some("fast" | "ultrafast" | "priority")
    ) {
        body["speed"] = "fast".into();
    }
    if !system.is_empty() {
        body["system"] = system.into();
    }
    let mut tools: Vec<_> = definitions
        .members()
        .map(|definition| tool_definition(definition, model))
        .collect::<Result<_, Error>>()?;
    if let Some(last) = tools.last_mut() {
        if let Some(cache) = cache
            && model["compat"]["supportsCacheControlOnTools"] != false
        {
            last["cache_control"] = cache;
        }
        if native_changes {
            tools.push(object! {name:"__pi_deferred_placeholder__",description:"Reserved placeholder. Never available. Never call this.",input_schema:{type:"object",properties:{},required:[]},defer_loading:true});
            tools.extend(deferred);
        }
        body["tools"] = tools.into();
    }
    if let Some(sdk) = &conn.sdk_thinking {
        match sdk {
            SdkThinking::Omitted => {}
            SdkThinking::Disabled => body["thinking"] = object! {"type":"disabled"},
            SdkThinking::Managed { display, .. } => {
                body["thinking"] = object! {"type":"adaptive",display:display.clone(),block_binding:object!{prefix_mismatch_behavior:"drop_block"}};
                body["output_config"] = object! {effort:"high"};
            }
            SdkThinking::Adaptive { display, effort } => {
                body["thinking"] = object! {"type":"adaptive",display:display.clone()};
                if let Some(effort) = effort {
                    body["output_config"] = object! {effort:effort.clone()};
                }
            }
            SdkThinking::Budget {
                display,
                budget_tokens,
            } => {
                body["thinking"] = object! {
                    "type":"enabled",
                    budget_tokens:if *budget_tokens == 0 { 1024 } else { *budget_tokens },
                    display:display.clone()
                };
            }
        }
    } else if model["compat"]["supportsMidConvoEffort"] == true {
        body["thinking"] = object! {"type":"adaptive",display:"summarized",block_binding:object!{prefix_mismatch_behavior:"drop_block"}};
        body["output_config"] = object! {effort:"high"};
    } else if model["reasoning"] == true && conn.thinking != "off" {
        let level = conn.thinking;
        if model["compat"]["forceAdaptiveThinking"] == true {
            body["thinking"] = object! {"type":"adaptive",display:"summarized"};
            body["output_config"] = object! {effort:effort(conn)};
        } else {
            let budget_level = if matches!(level, "xhigh" | "max") {
                "high"
            } else {
                level
            };
            let budget = conn.thinking_budgets[budget_level]
                .as_u64()
                .unwrap_or(match budget_level {
                    "minimal" => 1024,
                    "low" => 2048,
                    "medium" => 8192,
                    _ => 16384,
                })
                .min(limit.saturating_sub(1024));
            body["thinking"] = object! {"type":"enabled",budget_tokens:if budget == 0 { 1024 } else { budget },display:"summarized"};
        }
    } else if model["reasoning"] == true
        && conn.thinking == "off"
        && !(model["thinkingLevelMap"].has_key("off") && model["thinkingLevelMap"]["off"].is_null())
    {
        body["thinking"] = object! {"type":"disabled"};
    }
    if conn.sdk_thinking.is_some() {
        if let Some(temperature) = conn.sdk_temperature {
            body["temperature"] = temperature.into();
        }
    } else if model["compat"]["supportsTemperature"] != false
        && !managed
        && !matches!(
            body["thinking"]["type"].as_str(),
            Some("enabled" | "adaptive")
        )
        && model["samplingParams"]["temperature"].is_number()
    {
        body["temperature"] = model["samplingParams"]["temperature"].clone();
    }
    if let Some(choice) = &conn.operation_tool_choice
        && crate::extensions::oauth::js_truthy(choice)
    {
        if let Some(kind) = choice.as_str() {
            body["tool_choice"] = object! {type:kind};
        } else if choice.is_object() {
            body["tool_choice"] = choice.clone();
        }
    }
    let fallbacks: Vec<_> = model["compat"]["allowedFallbackModels"]
        .members()
        .map(|f| object! {model:f["model"].clone()})
        .collect();
    if !fallbacks.is_empty() {
        body["fallbacks"] = fallbacks.into();
    }
    if subscription {
        subscription::project(
            &mut body,
            options.cache_control(model["compat"]["supportsLongCacheRetention"] != false),
        );
    }
    Ok(body)
}

#[derive(Clone)]
pub struct Response {
    pub(crate) subscription_tools: Vec<String>,
    blocks: Vec<Value>,
    open: std::collections::HashMap<usize, (usize, Option<StreamingArguments>)>,
    transformations: Value,
    diagnostic: Option<Value>,
    error_message: Option<String>,
    usage: Value,
    id: Value,
    model: Value,
    reason: String,
    stop: &'static str,
    saw_start: bool,
    saw_stop: bool,
}

impl Default for Response {
    fn default() -> Self {
        Self {
            subscription_tools: Vec::new(),
            blocks: Vec::new(),
            open: Default::default(),
            transformations: Value::Null,
            diagnostic: None,
            error_message: None,
            usage: Value::new_object(),
            id: Value::Null,
            model: Value::Null,
            reason: String::new(),
            stop: "pending",
            saw_start: false,
            saw_stop: false,
        }
    }
}
impl Response {
    fn pi_usage(&self, model: &Value) -> Value {
        let u = &self.usage;
        let read = u["cache_read_input_tokens"].as_u64().unwrap_or(0);
        let write = u["cache_creation_input_tokens"].as_u64().unwrap_or(0);
        let input = u["input_tokens"].as_u64().unwrap_or(0);
        let output = u["output_tokens"].as_u64().unwrap_or(0);
        let mut usage = object! {input:input,output:output,cacheRead:read,cacheWrite:write,
        totalTokens:input.saturating_add(output).saturating_add(read).saturating_add(write)};
        let cache_write_1h = u["cache_creation"]["ephemeral_1h_input_tokens"].as_u64();
        if self.saw_start || cache_write_1h.is_some() {
            usage["cacheWrite1h"] = cache_write_1h.unwrap_or_default().into();
        }
        if let Some(thinking) = u["output_tokens_details"]["thinking_tokens"].as_u64() {
            usage["reasoning"] = thinking.into();
        }
        let rates = model["compat"]["allowedFallbackModels"]
            .members()
            .find(|f| {
                self.model != model["id"]
                    && f["provider"] == model["provider"]
                    && f["model"] == self.model
            })
            .map_or(&model["cost"], |f| &f["cost"]);
        crate::session_message::price_usage(&mut usage, rates);
        usage
    }
    fn apply_metadata(&self, msg: &mut Value, model: &Value) {
        msg["usage"] = self.pi_usage(model);
        if let Some(diagnostic) = &self.diagnostic {
            msg["diagnostics"] = vec![diagnostic.clone()].into();
        }
        if self.id.is_string() {
            msg["responseId"] = self.id.clone();
        }
        if self.model.is_string() && self.model != model["id"] {
            msg["responseModel"] = self.model.clone();
        }
        if !self.reason.is_empty() {
            msg["rawStopReason"] = self.reason.as_str().into();
        }
        if let Some(error) = &self.error_message {
            msg["errorMessage"] = error.as_str().into();
        }
    }

    pub fn apply(mut self, msg: &mut Value, model: &Value) {
        self.retain_open_arguments();
        self.apply_metadata(msg, model);
        msg["content"] = self.blocks.into();
    }

    pub(super) fn apply_partial(&self, msg: &mut Value, model: &Value) {
        self.apply_metadata(msg, model);
        let mut blocks = self.blocks.clone();
        for (index, args) in self.open.values() {
            if let Some(args) = args {
                blocks[*index]["arguments"] = args.parsed().clone();
            }
        }
        msg["content"] = blocks.into();
        msg["stopReason"] = self.stop.into();
    }

    fn stop_delta(&mut self, delta: &Value) -> Result<(), Error> {
        let Some(reason) = delta["stop_reason"]
            .as_str()
            .filter(|reason| !reason.is_empty())
        else {
            return Ok(());
        };
        self.reason = reason.to_owned();
        self.stop = match reason {
            "end_turn" | "pause_turn" | "stop_sequence" => "stop",
            "max_tokens" => "length",
            "tool_use" => "toolUse",
            "refusal" => {
                self.error_message = Some(
                    delta["stop_details"]["explanation"]
                        .as_str()
                        .filter(|explanation| !explanation.is_empty())
                        .unwrap_or("The model refused to complete the request")
                        .to_owned(),
                );
                "error"
            }
            "sensitive" => {
                self.error_message = Some("Provider stopped with: sensitive".into());
                "error"
            }
            other => {
                let error = format!("Unhandled stop reason: {other}");
                self.stop = "error";
                self.error_message = Some(error.clone());
                return Err(error.into());
            }
        };
        Ok(())
    }

    pub fn event(&mut self, event: &Value, model: &Value, events: &Events) -> Result<(), Error> {
        let index = event["index"].as_usize();
        match event["type"].as_str() {
            Some("message_start") => {
                self.saw_start = true;
                let msg = &event["message"];
                self.transformations = msg["input_transformations"].clone();
                self.id = msg["id"].clone();
                self.model = msg["model"].clone();
                let thinking = self.usage["output_tokens_details"]["thinking_tokens"].clone();
                self.usage = msg["usage"].clone();
                if self.usage["output_tokens_details"].is_object() {
                    self.usage["output_tokens_details"].remove("thinking_tokens");
                }
                if !thinking.is_null() {
                    self.usage["output_tokens_details"]["thinking_tokens"] = thinking;
                }
                events.set_usage(self.pi_usage(model));
            }
            Some("content_block_start") => {
                let b = &event["content_block"];
                let i = self.blocks.len();
                if b["type"] == "fallback" {
                    if !self.blocks.is_empty() {
                        return Err(
                            "Anthropic performed an unsupported mid-output model fallback".into(),
                        );
                    }
                    return Ok(());
                }
                let Some(index) = index else { return Ok(()) };
                let (block, kind) = match b["type"].as_str() {
                    Some("text") => (
                        object! {"type":"text",text:b["text"].as_str().unwrap_or("")},
                        "text_start",
                    ),
                    Some("thinking") => (
                        object! {"type":"thinking",thinking:b["thinking"].as_str().unwrap_or(""),thinkingSignature:b["signature"].as_str().unwrap_or("")},
                        "thinking_start",
                    ),
                    Some("redacted_thinking") => (
                        object! {"type":"thinking",thinking:"[Reasoning redacted]",thinkingSignature:b["data"].clone(),redacted:true},
                        "thinking_start",
                    ),
                    Some("tool_use") => (
                        object! {"type":"toolCall",id:b["id"].clone(),name:self.subscription_tools.iter().find(|s| b["name"].as_str().is_some_and(|n| s.eq_ignore_ascii_case(n))).map(|s| Value::from(s.as_str())).unwrap_or_else(||b["name"].clone()),arguments:if b["input"].is_null() { Value::new_object() } else { b["input"].clone() }},
                        "toolcall_start",
                    ),
                    _ => return Ok(()),
                };
                let mut start = object! {"type":kind,contentIndex:i};
                if kind == "toolcall_start" {
                    start["id"] = block["id"].clone();
                    start["toolName"] = block["name"].clone();
                }
                self.blocks.push(block);
                self.open.insert(index, (i, None));
                events.update(start)?;
            }
            Some("content_block_delta" | "content_block_stop") => {
                let Some(index) = index else { return Ok(()) };
                let Some((i, args)) = self.open.get_mut(&index) else {
                    return Ok(());
                };
                let b = &mut self.blocks[*i];
                let kind = b["type"].as_str().unwrap_or("").to_owned();
                if event["type"] == "content_block_stop" {
                    let end = if kind == "toolCall" {
                        b["arguments"] = args
                            .take()
                            .map_or_else(Value::new_object, StreamingArguments::into_parsed);
                        object! {"type":"toolcall_end",contentIndex:*i,toolCall:b.clone()}
                    } else {
                        let field = if kind == "thinking" {
                            "thinking"
                        } else {
                            "text"
                        };
                        object! {"type":format!("{field}_end"),contentIndex:*i,content:b[field].clone()}
                    };
                    events.update(end)?;
                    self.open.remove(&index);
                } else {
                    let d = &event["delta"];
                    let (field, delta, update) = match d["type"].as_str() {
                        Some("signature_delta") if kind == "thinking" => {
                            ("thinkingSignature", d["signature"].as_str(), None)
                        }
                        Some("thinking_delta") if kind == "thinking" => {
                            ("thinking", d["thinking"].as_str(), Some("thinking_delta"))
                        }
                        Some("text_delta") if kind == "text" => {
                            ("text", d["text"].as_str(), Some("text_delta"))
                        }
                        Some("input_json_delta") if kind == "toolCall" => (
                            "arguments",
                            d["partial_json"].as_str(),
                            Some("toolcall_delta"),
                        ),
                        _ => return Ok(()),
                    };
                    let delta = delta.unwrap_or("");
                    if field == "arguments" {
                        args.get_or_insert_with(Default::default).append(delta);
                    } else {
                        let mut text = b[field].take_string().unwrap_or_default();
                        text.push_str(delta);
                        crate::unicode::combine_markers(&mut text);
                        b[field] = text.into();
                    }
                    if let Some(kind) = update {
                        events.update(object! {"type":kind,contentIndex:*i,delta:delta})?;
                    }
                }
            }
            Some("message_delta") => {
                if event["input_transformations"].is_array() {
                    self.transformations = event["input_transformations"].clone();
                }
                self.stop_delta(&event["delta"])?;
                let usage = &event["usage"];
                for field in [
                    "input_tokens",
                    "output_tokens",
                    "cache_read_input_tokens",
                    "cache_creation_input_tokens",
                ] {
                    if let Some(tokens) = usage[field].as_u64() {
                        self.usage[field] = tokens.into();
                    }
                }
                for (group, field) in [
                    ("cache_creation", "ephemeral_1h_input_tokens"),
                    ("output_tokens_details", "thinking_tokens"),
                ] {
                    if let Some(tokens) = usage[group][field].as_u64() {
                        self.usage[group][field] = tokens.into();
                    }
                }
                events.set_usage(self.pi_usage(model));
            }
            Some("message_stop") => self.saw_stop = true,
            _ => {}
        }
        Ok(())
    }
    fn retain_open_arguments(&mut self) {
        for (_, (i, args)) in self.open.drain() {
            if let Some(args) = args {
                self.blocks[i]["arguments"] = args.into_parsed();
            }
        }
    }

    pub fn finish_stream(&mut self, model: &Value) -> Result<(Value, String), Error> {
        if self.saw_start && !self.saw_stop {
            return Err("Anthropic stream ended before message_stop".into());
        }
        self.finish(model)
    }

    pub fn finish(&mut self, model: &Value) -> Result<(Value, String), Error> {
        self.retain_open_arguments();
        let reason = match self.stop {
            "pending" => return Err("Anthropic stream ended without a stop reason".into()),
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
        if self.transformations.is_array() && !self.transformations.is_empty() {
            let changes: Vec<_> = self
                .transformations
                .members()
                .map(|item| {
                    let mut change = Value::new_object();
                    for key in ["type", "path", "reason"] {
                        if !item[key].is_null() {
                            change[key] = item[key].clone();
                        }
                    }
                    change
                })
                .collect();
            self.diagnostic = Some(
                object! {type:"anthropic_input_transformations",timestamp:crate::session::millis(),details:{transformations:changes}},
            );
        }
        let message = object! {role:"assistant",api:"anthropic-messages",provider:model["provider"].clone(),model:model["id"].clone(),content:self.blocks.clone()};
        Ok((
            crate::session_message::decode(&message)?.ok_or("Invalid assistant message")?,
            reason.into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_streaming_compatibility_matches_anthropic_request_headers() {
        let definition = object! {function:{name:"lookup",description:"Look up a value",parameters:{
            "type":"object",properties:{value:{"type":"string"}}
        }}};
        let eager_model = object! {};
        let legacy_model = object! {compat:{supportsEagerToolInputStreaming:false}};
        let eager_tool = tool_definition(&definition, &eager_model).unwrap();
        let legacy_tool = tool_definition(&definition, &legacy_model).unwrap();
        assert_eq!(eager_tool["eager_input_streaming"], true);
        assert!(!legacy_tool.has_key("eager_input_streaming"));

        let eager_request = object! {tools:json::array![eager_tool]};
        let legacy_request = object! {tools:json::array![legacy_tool]};
        let empty_request = object! {};
        assert!(betas(&eager_model, &eager_request, &object! {}, false, true).is_empty());
        assert_eq!(
            betas(&legacy_model, &legacy_request, &object! {}, false, true),
            ["fine-grained-tool-streaming-2025-05-14"]
        );
        assert!(betas(&legacy_model, &empty_request, &object! {}, false, true).is_empty());
    }

    // Upstream: packages/ai/test/google-shared-signed-empty-blocks.test.ts analogue for
    // Anthropic convertMessages whitespace rules, and anthropic-sse-parsing stop/usage cases.
    #[test]
    fn whitespace_blocks_drop_and_signed_empty_thinking_survives() {
        let msg = object! {_sourceBlocks:{api:"anthropic-messages",provider:"p",model:"m",blocks:json::array![
            object!{type:"text",text:"   "},
            object!{type:"thinking",thinking:"  ",thinkingSignature:""},
            object!{type:"thinking",thinking:"",thinkingSignature:"sig"},
            object!{type:"text",text:"hi"}
        ]}};
        let blocks = assistant_blocks(&msg, true, false).unwrap();
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0]["type"], "thinking");
        assert_eq!(blocks[1]["text"], "hi");
        // Cross-model: signed empty thinking is dropped, unsigned non-empty becomes text.
        let cross = assistant_blocks(&msg, false, false).unwrap();
        assert_eq!(cross.len(), 1);
        assert_eq!(cross[0]["text"], "hi");
    }

    #[test]
    fn stop_reasons_and_usage_delta_noop_match_upstream() {
        let model = object! {id:"m",provider:"p"};
        let mut events = Events::new(false);
        let mut r = Response::default();
        r.event(
            &object! {"type":"message_start",message:{id:"x",model:"m",usage:{input_tokens:12,output_tokens:1}}},
            &model,
            &mut events,
        )
        .unwrap();
        // message_delta without usage is a no-op for usage (anthropic-sse-parsing.test.ts).
        r.event(
            &object! {"type":"message_delta",delta:{stop_reason:"refusal",stop_details:{explanation:"nope"}}},
            &model,
            &mut events,
        )
        .unwrap();
        assert_eq!(r.stop, "error");
        assert_eq!(r.error_message.as_deref(), Some("nope"));
        assert_eq!(r.usage["input_tokens"], 12);
        let mut r2 = Response::default();
        assert!(
            r2.event(
                &object! {"type":"message_delta",delta:{stop_reason:"brand_new"}},
                &model,
                &mut events
            )
            .is_err()
        );
    }

    #[test]
    fn fallback_usage_applies_tier_prices_and_long_cache_writes() {
        let model = object! {id:"requested",provider:"local",compat:object!{
            allowedFallbackModels:json::array![object!{provider:"local",model:"served",cost:object!{
                input:1,tiers:json::array![object!{inputTokensAbove:20,input:5,output:10,cacheRead:1,cacheWrite:6}]
            }}]
        }};
        let mut response = Response::default();
        let mut events = Events::new(false);
        let frames = [
            object! {"type":"message_start",message:{id:"reply",model:"served",usage:{
                input_tokens:10,cache_read_input_tokens:10,cache_creation_input_tokens:10,output_tokens:5,
                output_tokens_details:{thinking_tokens:9},
                cache_creation:{ephemeral_1h_input_tokens:3}
            }}},
            object! {"type":"content_block_start",index:0,content_block:{"type":"redacted_thinking",data:"opaque"}},
            object! {"type":"content_block_stop",index:0},
            object! {"type":"message_delta",delta:{stop_reason:"end_turn"},usage:{output_tokens_details:{thinking_tokens:2}}},
            object! {"type":"message_stop"},
        ];
        response.event(&frames[0], &model, &mut events).unwrap();
        assert!(!response.pi_usage(&model).has_key("reasoning"));
        for frame in &frames[1..] {
            response.event(frame, &model, &mut events).unwrap();
        }
        response.finish_stream(&model).unwrap();
        let mut msg = Value::new_object();
        response.apply(&mut msg, &model);
        assert_eq!(msg["usage"]["reasoning"], 2);
        assert_eq!(msg["usage"]["cacheWrite1h"], 3);
        assert_eq!(msg["usage"]["totalTokens"], 35);
        assert!((msg["usage"]["cost"]["total"].as_f64().unwrap() - 0.000182).abs() < 1e-12);
        assert_eq!(msg["content"][0]["thinkingSignature"], "opaque");
        assert_eq!(msg["responseModel"], "served");
    }

    #[test]
    fn anthropic_fast_mode_sets_speed_and_beta_header() {
        let model = object! {api:"anthropic-messages",provider:"anthropic",id:"claude-opus-4-6",input:["text"]};
        let history = json::array![object! {role: "user", content: "hi"}];
        let defs = Value::new_array();
        let opts = crate::provider::RequestOptions {
            message_start: None,
            observer: None,
            output_limit: 4096,
            block_images: false,
            cache_retention: None,
            cache_session: None,
            sdk_hooks: None,
            request_metadata: None,
        };

        let mut conn = Connection::for_upstream_test(model.clone(), "off", None);
        let std_body = request(&conn, &history, &defs, &opts, false).unwrap();
        assert!(!std_body.has_key("speed"));
        assert!(
            !betas(&model, &std_body, &Value::Null, false, false)
                .iter()
                .any(|b| b == "fast-mode-2026-02-01")
        );

        conn.default_service_tier = Some("fast".into());
        let fast_body = request(&conn, &history, &defs, &opts, false).unwrap();
        assert_eq!(fast_body["speed"], "fast");
        assert!(
            betas(&model, &fast_body, &Value::Null, false, false)
                .iter()
                .any(|b| b == "fast-mode-2026-02-01")
        );
    }
}
