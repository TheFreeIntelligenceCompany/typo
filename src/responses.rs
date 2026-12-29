//! OpenAI Responses request conversion and incremental output items.
use crate::{Error, connection::Connection, events::Events, provider::RequestOptions};
use json::{JsonValue as Value, object};
use std::collections::{BTreeMap, BTreeSet};

pub fn uses_api(model: &Value) -> bool {
    matches!(
        model["api"].as_str(),
        Some("openai-responses" | "openai-codex-responses" | "azure-openai-responses")
    )
}

fn event_field_text(value: Option<&Value>) -> String {
    match value {
        None => "undefined".into(),
        Some(value) if value.is_object() => "[object Object]".into(),
        Some(value) if value.is_array() => value
            .members()
            .map(|entry| {
                if entry.is_null() {
                    String::new()
                } else {
                    event_field_text(Some(entry))
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Some(value) => value.to_string(),
    }
}

fn input_parts(content: &Value) -> Vec<Value> {
    if let Some(text) = content.as_str() {
        return vec![object! {"type":"input_text",text:text}];
    }
    content.members().filter_map(|part| match part["type"].as_str() {
        Some("text") => Some(object!{"type":"input_text",text:part["text"].clone()}),
        Some("image_url") => Some(object!{"type":"input_image",image_url:part["image_url"]["url"].clone(),detail:"auto"}),
        _ => None,
    }).collect()
}

pub(super) struct GrammarTool<'a> {
    pub name: &'a str,
    pub property: &'a str,
    pub syntax: &'static str,
    pub definition: &'a str,
}

impl<'a> GrammarTool<'a> {
    pub(super) fn resolve(model: &Value, tool: &'a Value) -> Result<Option<Self>, Error> {
        let config = &tool["constrainedSampling"];
        if model["compat"]["supportsOpenAIGrammarTools"] != true || config["type"] != "grammar" {
            return Ok(None);
        }
        let function = &tool["function"];
        let name = function["name"]
            .as_str()
            .ok_or("Missing grammar tool name")?;
        let invalid =
            |reason| format!("Tool \"{name}\" cannot use grammar constrained sampling: {reason}.");
        let (syntax, definition) = [("lark", "openai_lark"), ("regex", "openai_regex")]
            .into_iter()
            .find_map(|(syntax, key)| {
                config["variants"][key]
                    .as_str()
                    .filter(|s| !s.trim_matches(typo::ecmascript_whitespace).is_empty())
                    .map(|s| (syntax, s))
            })
            .ok_or_else(|| invalid("no supported grammar variant was provided"))?;
        let schema = &function["parameters"];
        if schema["type"] != "object" {
            return Err(invalid(
                "grammar constrained sampling requires an object parameter schema",
            )
            .into());
        }
        let property = schema["required"][0]
            .as_str()
            .filter(|_| schema["required"].is_array() && schema["required"].len() == 1)
            .ok_or_else(|| {
                invalid(
                    "grammar constrained sampling requires exactly one required string property",
                )
            })?;
        let property_schema = &schema["properties"][property];
        if !crate::provider::error_value_present(property_schema) {
            return Err(invalid(&format!(
                "grammar constrained sampling requires a properties entry for {property}"
            ))
            .into());
        }
        if property_schema["type"] != "string" {
            return Err(invalid(&format!(
                "grammar constrained sampling property {property} must have type string"
            ))
            .into());
        }
        Ok(Some(Self {
            name,
            property,
            syntax,
            definition,
        }))
    }
}

#[derive(Clone, Default)]
pub(super) struct GrammarTools {
    tools: BTreeMap<String, (String, Value)>,
}

impl GrammarTools {
    pub(super) fn resolve(model: &Value, definitions: &Value) -> Result<Self, Error> {
        let mut tools = BTreeMap::new();
        for def in definitions.members() {
            if let Some(GrammarTool {
                name,
                property,
                syntax,
                definition,
            }) = GrammarTool::resolve(model, def)?
            {
                let wire = object! {"type":"custom",name:name,description:def["function"]["description"].clone(),format:{"type":"grammar",syntax:syntax,definition:definition}};
                tools.insert(name.to_owned(), (property.to_owned(), wire));
            }
        }
        Ok(Self { tools })
    }
    pub(super) fn extend(&mut self, model: &Value, definitions: &Value) -> Result<(), Error> {
        self.tools.extend(Self::resolve(model, definitions)?.tools);
        Ok(())
    }
    fn property(&self, name: &Value) -> Option<&str> {
        self.tools.get(name.as_str()?).map(|(p, _)| p.as_str())
    }
}

fn wire_tools(
    model: &Value,
    definitions: &Value,
    grammars: &GrammarTools,
    deferred: bool,
) -> Result<Vec<Value>, Error> {
    let codex = model["api"] == "openai-codex-responses";
    let supports_strict = model["compat"]["supportsStrictMode"]
        .as_bool()
        .unwrap_or(codex || model["api"] == "azure-openai-responses");
    definitions
        .members()
        .map(|definition| {
            let function = &definition["function"];
            let grammar = function["name"]
                .as_str()
                .and_then(|name| grammars.tools.get(name));
            let mut tool = if let Some((_, wire)) = grammar {
                wire.clone()
            } else {
                let (parameters, strict) =
                    crate::tools::strict_schema::tool_parameters(definition, supports_strict)?;
                let mut wire = object! {
                    type: "function",
                    name: function["name"].clone(),
                    description: function["description"].clone(),
                    parameters: parameters
                };
                if supports_strict {
                    wire["strict"] = if codex && !strict {
                        Value::Null
                    } else {
                        strict.into()
                    };
                }
                wire
            };
            if deferred {
                tool["defer_loading"] = true.into();
            }
            Ok(tool)
        })
        .collect()
}

fn replay_text(text: &Value, signature: Option<&str>, index: usize, block_index: usize) -> Value {
    let parsed = signature
        .filter(|value| value.starts_with('{'))
        .and_then(|value| json::parse(value).ok())
        .filter(|value| value["v"] == 1 && value["id"].is_string());
    let id = parsed
        .as_ref()
        .and_then(|value| value["id"].as_str())
        .or(signature);
    let id = match id.filter(|id| !id.is_empty()) {
        Some(id) if id.encode_utf16().count() > 64 => {
            format!("msg_{}", crate::tool_history::short_hash(id))
        }
        Some(id) => id.to_owned(),
        None if block_index == 0 => format!("msg_pi_{index}"),
        None => format!("msg_pi_{index}_{block_index}"),
    };
    let mut item = object! {
        "type":"message", role:"assistant", status:"completed", id:id,
        content:vec![object! {"type":"output_text", text:text.clone(), annotations:Value::new_array()}]
    };
    if let Some(phase @ ("commentary" | "final_answer")) =
        parsed.as_ref().and_then(|value| value["phase"].as_str())
    {
        item["phase"] = phase.into();
    }
    item
}

fn replay_input(
    model: &Value,
    messages: &Value,
    block_images: bool,
    grammars: &GrammarTools,
) -> Result<Vec<Value>, Error> {
    let compat = &model["compat"];
    let vision = model["input"].members().any(|v| v == "image");
    let mut input = Vec::new();
    // Calls to a grammar tool replayed as plain function calls, so that their
    // results are paired the same way.
    let mut plain_calls = std::collections::HashSet::new();
    let leading_system = usize::from(messages[0]["role"] == "system");
    for (source_index, msg) in messages.members().enumerate() {
        let index = source_index.saturating_sub(leading_system);
        let content = &msg["content"];
        match msg["role"].as_str() {
            Some("system")
                if source_index == 0
                    && model["api"] == "openai-codex-responses"
                    && msg["_systemUpdate"] != true =>
            {
                continue;
            }
            Some("system") => {
                let added = &msg["_responseTools"];
                if !added.is_empty() {
                    let additional = compat["supportsAdditionalTools"] == true;
                    let tools = wire_tools(model, added, grammars, !additional)?;
                    if additional {
                        input.push(object! {type:"additional_tools",role:"developer",tools:tools});
                    } else {
                        let names: Vec<_> =
                            tools.iter().filter_map(|t| t["name"].as_str()).collect();
                        let id = format!(
                            "pi_tool_load_{}",
                            crate::tool_history::short_hash(&format!(
                                "system:{index}:{}",
                                names.join(",")
                            ))
                        );
                        input.push(object!{type:"tool_search_call",call_id:id.as_str(),execution:"client",status:"completed",arguments:{query:names.join(" "),limit:names.len()}});
                        input.push(object!{type:"tool_search_output",call_id:id,execution:"client",status:"completed",tools:tools});
                    }
                }
                if content.is_empty() {
                    continue;
                }
                let role = if model["reasoning"] == true && compat["supportsDeveloperRole"] != false
                {
                    "developer"
                } else {
                    "system"
                };
                input.push(object! {role:role,content:content.clone()});
            }
            Some("user" | "tool") => {
                let tool = msg["role"] == "tool";
                let filtered = crate::provider::filter_images(content, vision, block_images, tool);
                let parts = input_parts(&filtered);
                if tool {
                    let id = msg["tool_call_id"]
                        .as_str()
                        .unwrap_or("")
                        .split('|')
                        .next()
                        .unwrap_or("");
                    let output = if parts.iter().any(|p| p["type"] == "input_image") {
                        parts.into()
                    } else {
                        let text = parts
                            .iter()
                            .filter_map(|p| p["text"].as_str())
                            .collect::<Vec<_>>()
                            .join("\n");
                        if text.is_empty() {
                            "(no tool output)".into()
                        } else {
                            Value::from(text)
                        }
                    };
                    let kind = if grammars.property(&msg["name"]).is_some()
                        && !plain_calls.contains(id)
                    {
                        "custom_tool_call_output"
                    } else {
                        "function_call_output"
                    };
                    input.push(object! {"type":kind,call_id:id,output:output});
                } else if !parts.is_empty() {
                    input.push(object! {role:"user",content:parts});
                }
            }
            Some("assistant") => {
                let source = &msg["_sourceBlocks"];
                let same = source["api"] == model["api"]
                    && source["provider"] == model["provider"]
                    && source["model"] == model["id"];
                let mut blocks: Vec<_> = source["blocks"].members().cloned().collect();
                if blocks.is_empty() {
                    if let Some(text) = content.as_str().filter(|s| !s.is_empty()) {
                        blocks.push(object! {"type":"text",text:text});
                    }
                    for call in msg["tool_calls"].members() {
                        blocks.push(object!{"type":"toolCall",id:call["id"].clone(),name:call["function"]["name"].clone(),arguments:json::parse(call["function"]["arguments"].as_str().unwrap_or("{}")).unwrap_or(Value::Null)});
                    }
                }
                let mut text_index = 0;
                for block in blocks {
                    match block["type"].as_str() {
                        Some("thinking") if same => {
                            if let Some(item) = block["thinkingSignature"]
                                .as_str()
                                .and_then(|s| json::parse(s).ok())
                                .filter(|v| v["type"] == "reasoning")
                            {
                                input.push(item);
                            }
                        }
                        Some("text") => {
                            let signature = block["textSignature"].as_str().filter(|_| same);
                            input.push(replay_text(&block["text"], signature, index, text_index));
                            text_index += 1;
                        }
                        Some("thinking") if !same && block["redacted"] != true => {
                            if let Some(text) = block["thinking"].as_str()
                                && !text.trim_matches(typo::ecmascript_whitespace).is_empty()
                            {
                                input.push(replay_text(
                                    &block["thinking"],
                                    None,
                                    index,
                                    text_index,
                                ));
                                text_index += 1;
                            }
                        }
                        Some("toolCall") => {
                            let id = block["id"].as_str().unwrap_or("");
                            let (call, item) = id.split_once('|').unwrap_or((id, ""));
                            let mut value = object! {"type":"function_call",call_id:call,name:block["name"].clone(),arguments:block["arguments"].dump()};
                            // A call made without the grammar (another model, or one
                            // that failed validation) has no raw input to replay.
                            let raw = grammars
                                .property(&block["name"])
                                .and_then(|prop| block["arguments"][prop].as_str());
                            if raw.is_none() && grammars.property(&block["name"]).is_some() {
                                plain_calls.insert(call.to_owned());
                            } else {
                                plain_calls.remove(call);
                            }
                            let prefix = if let Some(raw) = raw {
                                value.remove("arguments");
                                value["type"] = "custom_tool_call".into();
                                value["input"] = raw.into();
                                "ctc_"
                            } else {
                                "fc_"
                            };
                            if same && block["namespace"].is_string() {
                                value["namespace"] = block["namespace"].clone();
                            }
                            if same && item.starts_with(prefix) {
                                value["id"] = item.into();
                            }
                            input.push(value);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    Ok(input)
}

pub(super) fn request(
    conn: &Connection,
    messages: &Value,
    definitions: &Value,
    options: &RequestOptions,
    grammars: &GrammarTools,
    api_key: &str,
) -> Result<Value, Error> {
    let model = &conn.descriptor;
    let direct_chatgpt = conn.provider == "openai"
        && model["baseUrl"] == "https://api.openai.com/v1"
        && conn.sdk_has_chatgpt_token.unwrap_or_else(|| !api_key.starts_with("sk-"));
    let compat = &model["compat"];
    let azure = model["api"] == "azure-openai-responses";
    let codex = model["api"] == "openai-codex-responses";
    let input = replay_input(model, messages, options.block_images, grammars)?;
    let mut body = object! {model:conn.model.as_str(),input:input,stream:true,store:false};
    if azure {
        body["model"] = crate::azure::deployment(&conn.model, &conn.credential_env).into();
    }
    if codex {
        let first = &messages[0];
        let initial = if first["role"] == "system" && first["_systemUpdate"] != true {
            first["content"].as_str()
        } else {
            None
        };
        body["instructions"] = initial
            .filter(|s| !s.is_empty())
            .unwrap_or("You are a helpful assistant.")
            .into();
        body["text"] = object! {verbosity:"low"};
        body["include"] = vec!["reasoning.encrypted_content"].into();
        body["tool_choice"] = conn
            .operation_tool_choice
            .clone()
            .unwrap_or_else(|| "auto".into());
        body["parallel_tool_calls"] = true.into();
    } else if !direct_chatgpt && (azure || compat["supportsMaxOutputTokens"] != false) {
        body["max_output_tokens"] = options.output_limit.max(16).into();
    }
    // Azure uses the session key independently of cache retention.
    let cache_key = if azure {
        options.cache_session
    } else {
        options.cache_session()
    };
    if let Some(session) = cache_key {
        body["prompt_cache_key"] = session.chars().take(64).collect::<String>().into();
    }
    let explicit_cache = compat["supportsExplicitPromptCacheMode"] == true;
    let long_cache = options.long_cache(compat["supportsLongCacheRetention"] != false);
    if !direct_chatgpt && !codex && !azure && explicit_cache {
        if options.cache_retention() == "none" {
            body["prompt_cache_options"] = object! {mode:"explicit"};
        } else if long_cache {
            body["prompt_cache_options"] = object! {ttl:"30m"};
        }
    } else if !direct_chatgpt && !codex && !azure && long_cache {
        body["prompt_cache_retention"] = "24h".into();
    }
    if !definitions.is_empty() {
        body["tools"] = wire_tools(model, definitions, grammars, false)?.into();
    }
    if !codex && let Some(choice) = &conn.operation_tool_choice {
        body["tool_choice"] = choice.clone();
    }
    if matches!(
        model["api"].as_str(),
        Some("openai-responses" | "openai-codex-responses")
    ) {
        if let Some(tier) = &conn.operation_service_tier {
            body["service_tier"] = tier.clone();
        } else if let Some(tier) = conn.effective_service_tier() {
            body["service_tier"] = tier.into();
        }
    }
    if model["reasoning"] == true {
        let map = &model["thinkingLevelMap"];
        if conn.thinking != "off" {
            body["reasoning"] = object! {effort:map[conn.thinking].as_str().unwrap_or(conn.thinking),summary:"auto"};
            body["include"] = vec!["reasoning.encrypted_content"].into();
        } else if conn.provider != "github-copilot" && !(map.has_key("off") && map["off"].is_null())
        {
            body["reasoning"] = object! {effort:map["off"].as_str().unwrap_or("none")};
        }
    }
    if conn.provider == "xai" && model["reasoning"] == true {
        body["include"] = vec!["reasoning.encrypted_content"].into();
    }
    if !direct_chatgpt && let Some(temperature) = conn.sdk_temperature {
        body["temperature"] = temperature.into();
    }
    for (key, value) in model["samplingParams"].entries() {
        body[key] = value.clone();
    }
    Ok(body)
}

#[derive(Clone)]
struct CustomInput {
    property: String,
    raw: String,
    closed: bool,
}

enum TerminalStatus {
    Complete,
    Incomplete,
    Failed,
}

#[derive(Clone, Default)]
pub struct Response {
    diagnostics: Vec<Value>,
    end_turn: Option<bool>,
    pub(super) grammars: GrammarTools,
    pub(super) requested_service_tier: Option<String>,
    custom: BTreeMap<usize, CustomInput>,
    slots: BTreeMap<Option<usize>, usize>,
    unfinished_tools: BTreeSet<usize>,
    reasoning_by_id: BTreeMap<String, usize>,
    blocks: Vec<Value>,
    buffers: Vec<String>,
    /// Argument bytes behind each unfinished call's preview.
    previewed: BTreeMap<usize, usize>,
    /// See `Stream::cut_off_call`.
    pub(crate) cut_off_call: bool,
    final_answer: bool,
    saw_terminal: bool,
    status: Option<Value>,
    incomplete_reason: Option<String>,
    id: Option<Value>,
    usage: Option<Value>,
}

impl Response {
    fn unfinished_tool(block: &Value) -> Error {
        format!(
            "OpenAI Responses stream completed with an unfinished tool call: {} ({})",
            block["name"], block["id"]
        )
        .into()
    }

    fn start(&mut self, index: Option<usize>, item: &Value, events: &Events) -> Result<(), Error> {
        let i = self.blocks.len();
        let mut buffer = String::new();
        let block = match item["type"].as_str() {
            Some("message") => {
                events.update(object! {"type":"text_start",contentIndex:i})?;
                object! {"type":"text",text:""}
            }
            Some("reasoning") => {
                events.update(object! {"type":"thinking_start",contentIndex:i})?;
                object! {"type":"thinking",thinking:""}
            }
            Some("function_call" | "custom_tool_call") => {
                let id = format!("{}|{}", item["call_id"], item["id"]);
                events.update(object!{"type":"toolcall_start",contentIndex:i,id:id.as_str(),toolName:item["name"].clone()})?;
                let mut args = Value::new_object();
                if item["type"] == "custom_tool_call" {
                    let property = self.grammars.property(&item["name"]).unwrap_or("input");
                    let raw = item["input"].as_str().unwrap_or("");
                    args[property] = raw.into();
                    self.custom.insert(
                        i,
                        CustomInput {
                            property: property.into(),
                            raw: raw.into(),
                            closed: false,
                        },
                    );
                } else if let Some(arguments) = item["arguments"].as_str() {
                    buffer.push_str(arguments);
                }
                self.unfinished_tools.insert(i);
                let mut block =
                    object! {"type":"toolCall",id:id,name:item["name"].clone(),arguments:args};
                if item.has_key("namespace") {
                    block["namespace"] = item["namespace"].clone();
                }
                block
            }
            _ => return Ok(()),
        };
        self.blocks.push(block);
        self.buffers.push(buffer);
        self.slots.insert(index, i);
        Ok(())
    }

    fn delta(&mut self, i: usize, text: &str, events: &Events) -> Result<(), Error> {
        self.buffers[i].push_str(text);
        let kind = match self.blocks[i]["type"].as_str() {
            Some("toolCall") => {
                if !self.custom.contains_key(&i)
                    && crate::stream_json::preview_due(
                        self.previewed.entry(i).or_default(),
                        self.buffers[i].len(),
                    )
                {
                    self.blocks[i]["arguments"] = crate::stream_json::parse(&self.buffers[i]);
                    events.record_tool_arguments_replaced(i);
                }
                return events.native_tool_delta(i, text, || self.blocks[i].clone());
            }
            Some("thinking") => "thinking",
            _ => "text",
        };
        events.update(object! {"type":format!("{kind}_delta"),contentIndex:i,delta:text})
    }

    fn custom_delta(
        &mut self,
        i: usize,
        input: &str,
        close: bool,
        events: &Events,
    ) -> Result<(), Error> {
        let Some(custom) = self.custom.get_mut(&i) else {
            return Ok(());
        };
        if custom.closed {
            return if close && input == custom.raw {
                Ok(())
            } else {
                Err(format!(
                    "grammar tool input for property \"{}\" changed after it was closed",
                    custom.property
                )
                .into())
            };
        }
        let start = if self.buffers[i].is_empty() {
            0
        } else {
            custom.raw.len()
        };
        let suffix = if close {
            // The initial item can seed input before any prefix is published.
            let suffix = input.strip_prefix(&custom.raw[..start]).ok_or_else(|| {
                format!(
                    "grammar tool input for property \"{}\" changed non-monotonically",
                    custom.property
                )
            })?;
            custom.raw.truncate(start);
            suffix
        } else {
            input
        };
        custom.raw.push_str(suffix);
        self.blocks[i]["arguments"][custom.property.as_str()] = custom.raw.as_str().into();
        let next = &custom.raw[start..];
        if next.is_empty() && !close {
            return Ok(());
        }
        let mut delta = String::new();
        if self.buffers[i].is_empty() {
            delta.push('{');
            delta.push_str(&Value::from(custom.property.as_str()).dump());
            delta.push_str(":\"");
        }
        let escaped = Value::from(next).dump();
        delta.push_str(&escaped[1..escaped.len() - 1]);
        if close {
            delta.push_str("\"}");
            custom.closed = true;
        }
        self.delta(i, &delta, events)?;
        Ok(())
    }

    fn done(&mut self, index: Option<usize>, item: &Value, events: &Events) -> Result<(), Error> {
        if !self.slots.contains_key(&index) {
            self.start(index, item, events)?;
        }
        let Some(&i) = self.slots.get(&index) else {
            return Ok(());
        };
        if item["type"] == "custom_tool_call"
            && let Some(custom) = self.custom.get(&i)
        {
            let explicit = item["input"].as_str();
            let raw = explicit.unwrap_or(&custom.raw).to_owned();
            self.custom_delta(i, &raw, true, events)?;
            if explicit.is_some() {
                events.record_tool_arguments_replaced(i);
            }
            if item.has_key("namespace") {
                self.blocks[i]["namespace"] = item["namespace"].clone();
            }
            self.slots.remove(&index);
            self.unfinished_tools.remove(&i);
            return events.update(
                object! {"type":"toolcall_end",contentIndex:i,toolCall:self.blocks[i].clone()},
            );
        }
        let kind = match (item["type"].as_str(), self.blocks[i]["type"].as_str()) {
            (Some("reasoning"), Some("thinking")) => {
                self.blocks[i]["thinkingSignature"] = item.dump().into();
                if let Some(id) = item["id"].as_str() {
                    self.reasoning_by_id.insert(id.to_owned(), i);
                }
                for field in ["summary", "content"] {
                    let text = item[field]
                        .members()
                        .filter_map(|p| p["text"].as_str())
                        .collect::<Vec<_>>()
                        .join("\n\n");
                    if !text.is_empty() {
                        self.buffers[i] = text;
                        break;
                    }
                }
                "thinking"
            }
            (Some("message"), Some("text")) => {
                let mut signature = object! {v:1,id:item["id"].clone()};
                if item["phase"].is_string() {
                    signature["phase"] = item["phase"].clone();
                }
                self.blocks[i]["textSignature"] = signature.dump().into();
                self.buffers[i] = item["content"]
                    .members()
                    .filter_map(|part| {
                        let field = if part["type"] == "output_text" {
                            "text"
                        } else {
                            "refusal"
                        };
                        part[field].as_str()
                    })
                    .collect();
                "text"
            }
            (Some("function_call"), Some("toolCall")) if !self.custom.contains_key(&i) => {
                let arguments = item["arguments"]
                    .as_str()
                    .filter(|arguments| !arguments.is_empty())
                    .unwrap_or(&self.buffers[i]);
                self.cut_off_call |= crate::stream_json::cut_off(arguments);
                self.blocks[i]["arguments"] = crate::stream_json::parse(arguments);
                events.record_tool_arguments_replaced(i);
                if item.has_key("namespace") {
                    self.blocks[i]["namespace"] = item["namespace"].clone();
                }
                self.slots.remove(&index);
                self.unfinished_tools.remove(&i);
                return events.update(
                    object! {"type":"toolcall_end",contentIndex:i,toolCall:self.blocks[i].clone()},
                );
            }
            _ => return Ok(()),
        };
        self.slots.remove(&index);
        self.blocks[i][kind] = self.buffers[i].as_str().into();
        events.signed_content_end(kind, i, &self.blocks[i])
    }

    pub fn event(&mut self, event: &Value, model: &Value, events: &Events) -> Result<(), Error> {
        let index = event["output_index"].as_usize();
        let response = &event["response"];
        let kind = event["type"].as_str();
        let codex = model["api"] == "openai-codex-responses";
        if kind == Some("response.created") {
            self.id = response.has_key("id").then(|| response["id"].clone());
        }
        if matches!(
            kind,
            Some("response.output_item.added" | "response.output_item.done")
        ) && event["item"]["type"] == "message"
            && event["item"]["phase"] == "final_answer"
        {
            self.final_answer = true;
        }
        match kind {
            Some("response.output_item.added") => self.start(index, &event["item"], events)?,
            Some(
                "response.output_text.delta"
                | "response.refusal.delta"
                | "response.reasoning_text.delta"
                | "response.reasoning_summary_text.delta"
                | "response.function_call_arguments.delta",
            ) => {
                let block_type = match kind {
                    Some("response.function_call_arguments.delta") => "toolCall",
                    Some(
                        "response.reasoning_text.delta" | "response.reasoning_summary_text.delta",
                    ) => "thinking",
                    _ => "text",
                };
                if let Some(&i) = self.slots.get(&index)
                    && self.blocks[i]["type"] == block_type
                    && !self.custom.contains_key(&i)
                {
                    self.delta(i, event["delta"].as_str().unwrap_or(""), events)?;
                }
            }
            Some("response.function_call_arguments.done") => {
                if let Some(&i) = self.slots.get(&index)
                    && self.blocks[i]["type"] == "toolCall"
                    && !self.custom.contains_key(&i)
                    && let Some(arguments) = event["arguments"].as_str()
                {
                    if let Some(suffix) = arguments
                        .strip_prefix(&self.buffers[i])
                        .filter(|suffix| !suffix.is_empty())
                    {
                        self.delta(i, suffix, events)?;
                    } else {
                        self.buffers[i] = arguments.into();
                    }
                    self.blocks[i]["arguments"] = crate::stream_json::parse(&self.buffers[i]);
                    events.record_tool_arguments_replaced(i);
                }
            }
            Some(
                "response.custom_tool_call_input.delta" | "response.custom_tool_call_input.done",
            ) => {
                if let Some(&i) = self.slots.get(&index)
                    && self.custom.contains_key(&i)
                {
                    let close = event["type"] == "response.custom_tool_call_input.done";
                    let field = if close { "input" } else { "delta" };
                    if let Some(input) = event[field].as_str() {
                        self.custom_delta(i, input, close, events)?;
                        if close {
                            events.record_tool_arguments_replaced(i);
                        }
                    }
                }
            }
            Some("response.reasoning_summary_part.done") => {
                if let Some(&i) = self.slots.get(&index)
                    && self.blocks[i]["type"] == "thinking"
                {
                    self.delta(i, "\n\n", events)?;
                }
            }
            Some("response.output_item.done") => self.done(index, &event["item"], events)?,
            Some("response.completed" | "response.incomplete" | "response.done")
                if kind != Some("response.done") || codex =>
            {
                self.saw_terminal = true;
                if response.is_null() {
                    let value = if event.has_key("response") {
                        "null"
                    } else {
                        "undefined"
                    };
                    return Err(
                        format!("{value} is not an object (evaluating 'response.output')").into(),
                    );
                }
                if codex {
                    self.end_turn = response["end_turn"].as_bool();
                }
                if crate::provider::error_value_present(&response["id"]) {
                    self.id = Some(response["id"].clone());
                }
                let status = &response["status"];
                self.status = response
                    .has_key("status")
                    .then_some(status)
                    .filter(|status| {
                        !codex
                            || matches!(
                                status.as_str(),
                                Some(
                                    "completed"
                                        | "incomplete"
                                        | "failed"
                                        | "cancelled"
                                        | "in_progress"
                                        | "queued"
                                )
                            )
                    })
                    .cloned();
                self.incomplete_reason = response["incomplete_details"]["reason"]
                    .as_str()
                    .filter(|reason| !reason.is_empty())
                    .map(str::to_owned);
                for item in response["output"].members() {
                    if item["type"] == "reasoning"
                        && crate::provider::error_value_present(&item["encrypted_content"])
                        && let Some(&i) = item["id"]
                            .as_str()
                            .and_then(|id| self.reasoning_by_id.get(id))
                        && let Some(mut signature) = self.blocks[i]["thinkingSignature"]
                            .as_str()
                            .and_then(|s| json::parse(s).ok())
                        && !crate::provider::error_value_present(&signature["encrypted_content"])
                    {
                        signature["encrypted_content"] = item["encrypted_content"].clone();
                        self.blocks[i]["thinkingSignature"] = signature.dump().into();
                    }
                }
                let u = &response["usage"];
                if u.is_object() {
                    let cache = u["input_tokens_details"]["cached_tokens"]
                        .as_u64()
                        .unwrap_or(0);
                    let written = u["input_tokens_details"]["cache_write_tokens"]
                        .as_u64()
                        .unwrap_or(0);
                    let reasoning = u["output_tokens_details"]["reasoning_tokens"]
                        .as_u64()
                        .unwrap_or(0);
                    let mut usage = object! {input:u["input_tokens"].as_u64().unwrap_or(0).saturating_sub(cache).saturating_sub(written),output:u["output_tokens"].as_u64().unwrap_or(0),cacheRead:cache,cacheWrite:written,reasoning:reasoning,totalTokens:u["total_tokens"].as_u64().unwrap_or(0)};
                    crate::session_message::price_usage(&mut usage, &model["cost"]);
                    let openai = model["api"] == "openai-responses";
                    if openai || codex {
                        let requested = self.requested_service_tier.as_deref();
                        let tier = match response["service_tier"].as_str() {
                            Some("default")
                                if codex && matches!(requested, Some("flex" | "priority")) =>
                            {
                                requested
                            }
                            tier => tier.or(requested),
                        };
                        let multiplier = match tier {
                            Some("flex") => 0.5,
                            Some("fast") if !openai => 1.0,
                            Some("ultrafast") => 2.5,
                            Some("priority" | "fast") if model["id"] == "gpt-5.5" => 2.5,
                            Some("priority" | "fast") => 2.0,
                            _ => 1.0,
                        };
                        if multiplier != 1.0 {
                            for (_, v) in usage["cost"].entries_mut() {
                                *v = (v.as_f64().unwrap_or(0.0) * multiplier).into();
                            }
                        }
                    }
                    events.set_usage(usage.clone());
                    self.usage = Some(usage);
                }
                self.terminal_status(model)?;
            }
            Some("error") if codex => {
                return Err(crate::codex_responses::event_error(event));
            }
            Some("response.failed") if codex => {
                return Err(crate::codex_responses::failed_error(response));
            }
            Some("error") => {
                let code = event_field_text(event.has_key("code").then(|| &event["code"]));
                let message = event_field_text(event.has_key("message").then(|| &event["message"]));
                return Err(crate::provider::responses_error_message(
                    model,
                    format!("Error Code {code}: {message}"),
                )
                .into());
            }
            Some("response.failed") => {
                self.status = response
                    .has_key("status")
                    .then(|| response["status"].clone());
                self.incomplete_reason = None;
                let error = &response["error"];
                let details = &response["incomplete_details"]["reason"];
                let message = if crate::provider::error_value_present(error) {
                    let field = |key, fallback: &str| {
                        let value = &error[key];
                        if crate::provider::error_value_present(value) {
                            event_field_text(Some(value))
                        } else {
                            fallback.to_owned()
                        }
                    };
                    let code = field("code", "unknown");
                    let message = field("message", "no message");
                    format!("{code}: {message}")
                } else if crate::provider::error_value_present(details) {
                    format!("incomplete: {}", event_field_text(Some(details)))
                } else {
                    "Unknown error (no error details in response)".into()
                };
                return Err(crate::provider::responses_error_message(model, message).into());
            }
            _ => {}
        }
        Ok(())
    }

    fn terminal_status(&self, model: &Value) -> Result<TerminalStatus, Error> {
        let status = self
            .status
            .as_ref()
            .filter(|status| crate::provider::error_value_present(status));
        match status.and_then(Value::as_str) {
            Some("completed" | "in_progress" | "queued") => Ok(TerminalStatus::Complete),
            None if status.is_none() => Ok(TerminalStatus::Complete),
            Some("incomplete") => Ok(TerminalStatus::Incomplete),
            Some("failed" | "cancelled") => Ok(TerminalStatus::Failed),
            _ => Err(crate::provider::responses_error_message(
                model,
                format!("Unhandled stop reason: {}", event_field_text(status)),
            )
            .into()),
        }
    }

    fn terminal_stop(&self, model: &Value) -> Result<Option<&'static str>, Error> {
        let reason = match self.terminal_status(model)? {
            TerminalStatus::Complete => {
                if self.blocks.iter().any(|block| block["type"] == "toolCall") {
                    "tool_calls"
                } else {
                    "stop"
                }
            }
            TerminalStatus::Incomplete => match self.incomplete_reason.as_deref() {
                Some("max_output_tokens") => "length",
                Some(reason) => {
                    return Err(crate::provider::responses_error_message(
                        model,
                        format!("Response incomplete: {reason}"),
                    )
                    .into());
                }
                None => return Err("Response incomplete without a provider reason".into()),
            },
            // The SDK sets the error state now and supplies the fallback message at EOF.
            TerminalStatus::Failed => return Ok(None),
        };
        Ok(Some(reason))
    }

    pub fn finish(&self, model: &Value) -> Result<(Value, String), Error> {
        if !self.saw_terminal {
            return Err("OpenAI Responses stream ended before a terminal response event".into());
        }
        let reason = self
            .terminal_stop(model)?
            .ok_or("An unknown error occurred")?;
        if reason == "tool_calls"
            && let Some(&slot) = self.unfinished_tools.first()
        {
            return Err(Self::unfinished_tool(&self.blocks[slot]));
        }
        let mut blocks = self.blocks.clone();
        for &i in &self.unfinished_tools {
            if !self.custom.contains_key(&i) {
                blocks[i]["arguments"] = crate::stream_json::parse(&self.buffers[i]);
            }
        }
        for (block, buffer) in blocks.iter_mut().zip(&self.buffers) {
            if let Some(field @ ("text" | "thinking")) = block["type"].as_str()
                && block[field] != buffer.as_str()
            {
                let field = if field == "text" { "text" } else { "thinking" };
                block[field] = buffer.as_str().into();
            }
        }
        let mut msg = object! {role:"assistant",api:model["api"].clone(),provider:model["provider"].clone(),model:model["id"].clone(),content:blocks};
        if let Some(end) = self.end_turn {
            msg["endTurn"] = end.into();
        }
        Ok((
            crate::session_message::decode(&msg)?.ok_or("Missing assistant message")?,
            reason.into(),
        ))
    }

    pub fn replay_completed(
        &self,
        model: &Value,
        reply: &Value,
    ) -> Result<Option<(String, Vec<Value>)>, Error> {
        self.id
            .as_ref()
            .and_then(Value::as_str)
            .map(|id| {
                let input =
                    replay_input(model, &vec![reply.clone()].into(), false, &self.grammars)?;
                Ok((id.to_owned(), input))
            })
            .transpose()
    }

    pub fn transport_failure(
        &mut self,
        transport: &str,
        message: &str,
        started: bool,
        bytes: usize,
    ) {
        let phase = if started {
            "after_message_stream_start"
        } else {
            "before_message_stream_start"
        };
        let mut details = object! {configuredTransport:transport, eventsEmitted:started, phase:phase, requestBytes:bytes};
        if !started {
            details["fallbackTransport"] = "sse".into();
        }
        self.diagnostics.push(object! {type:"provider_transport_failure",timestamp:crate::session::millis(),error:{name:"Error",message:message},details:details});
    }

    /// Parse the whole arguments of calls that never finished; their previews may lag.
    pub(super) fn complete_arguments(&mut self) {
        for &i in &self.unfinished_tools {
            if !self.custom.contains_key(&i) {
                self.blocks[i]["arguments"] = crate::stream_json::parse(&self.buffers[i]);
            }
        }
    }

    pub(super) fn apply_partial(mut self, message: &mut Value, model: &Value, failure: Option<&Error>) {
        if failure.is_some() {
            self.complete_arguments();
        }
        let result = if let Some(error) = failure {
            Some(Err(error.to_string()))
        } else if self.saw_terminal {
            Some(self.terminal_stop(model).map_err(|error| error.to_string()))
        } else if self.final_answer {
            Some(Ok(Some("stop")))
        } else {
            None
        };
        if let Some(result) = result {
            message["stopReason"] = match result {
                Ok(Some("tool_calls")) => "toolUse",
                Ok(Some(reason)) => reason,
                Ok(None) => "error",
                Err(error) => {
                    message["errorMessage"] = error.into();
                    "error"
                }
            }
            .into();
        }
        self.apply(message);
    }

    pub fn apply(mut self, message: &mut Value) {
        if !self.diagnostics.is_empty() {
            message["diagnostics"] = self.diagnostics.into();
        }
        if let Some(end) = self.end_turn {
            message["endTurn"] = end.into();
        }
        for (block, buffer) in self.blocks.iter_mut().zip(self.buffers) {
            match block["type"].as_str() {
                Some("text") => block["text"] = buffer.into(),
                Some("thinking") => block["thinking"] = buffer.into(),
                _ => {}
            }
        }
        for (i, custom) in self.custom {
            self.blocks[i]["arguments"][&*custom.property] = custom.raw.into();
        }
        message["content"] = self.blocks.into();
        if let Some(reason) = self.incomplete_reason {
            let status = event_field_text(self.status.as_ref());
            message["rawStopReason"] = format!("{status}.{reason}").into();
        } else if let Some(status) = self.status {
            message["rawStopReason"] = status;
        }
        if let Some(id) = self.id {
            message["responseId"] = id;
        }
        if let Some(usage) = self.usage {
            message["usage"] = usage;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_without_the_grammar_argument_replays_as_a_function_call() {
        let model = object! {api:"openai-responses",provider:"openai",id:"fixture",compat:{supportsOpenAIGrammarTools:true}};
        let definitions = json::array![object! {type:"function",function:{name:"codemode",parameters:{type:"object",required:["code"],properties:{code:{type:"string"}}}},constrainedSampling:{type:"grammar",variants:{openai_lark:"start: /.+/"}}}];
        let grammars = GrammarTools::resolve(&model, &definitions).unwrap();
        assert!(grammars.property(&Value::from("codemode")).is_some());
        let messages = json::array![
            object! {role:"assistant",content:Value::Null,tool_calls:[{id:"call_1",type:"function",function:{name:"codemode",arguments:r#"{"script":"1"}"#}}]},
            object! {role:"tool",name:"codemode",tool_call_id:"call_1",content:"Validation failed"}
        ];
        let input = replay_input(&model, &messages, false, &grammars).unwrap();
        assert_eq!(input[0]["type"], "function_call");
        assert_eq!(input[0]["arguments"], r#"{"script":"1"}"#);
        assert_eq!(input[1]["type"], "function_call_output");
    }

    #[test]
    fn empty_tool_results_keep_a_provider_compatible_placeholder() {
        let model = object! {api:"openai-responses",provider:"openai",id:"fixture"};
        let messages = json::array![
            object! {role:"tool",name:"bash",tool_call_id:"call_1",content:""},
            object! {role:"tool",name:"bash",tool_call_id:"call_2",content:"output"}
        ];
        let input = replay_input(&model, &messages, false, &GrammarTools::default()).unwrap();
        assert_eq!(
            input[0],
            object! {type:"function_call_output",call_id:"call_1",output:"(no tool output)"}
        );
        assert_eq!(
            input[1],
            object! {type:"function_call_output",call_id:"call_2",output:"output"}
        );
    }
    #[test]
    fn deferred_tool_search_replays_at_the_position_it_was_discovered() {
        let model = object! {api:"openai-responses",compat:{supportsToolSearch:true}};
        let history = object! {role:"system",content:"",_responseTools:[{function:{name:"lookup",description:"Find a record",parameters:{type:"object"}}}]};
        let messages = Value::from(vec![object! {role:"user",content:"find"}, history]);
        let wire = replay_input(&model, &messages, false, &GrammarTools::default()).unwrap();
        assert_eq!(wire.len(), 3);
        assert_eq!(wire[1]["type"], "tool_search_call");
        assert_eq!(wire[1]["arguments"], object! {query:"lookup",limit:1});
        assert_eq!(wire[2]["type"], "tool_search_output");
        assert_eq!(wire[1]["call_id"], wire[2]["call_id"]);
        assert_eq!(wire[2]["tools"][0]["defer_loading"], true);
    }

    #[test]
    fn raw_script_input_streams_as_json_arguments_and_survives_replay() {
        let model = object! {api:"openai-responses",provider:"local",id:"test",compat:{supportsOpenAIGrammarTools:true}};
        let tool = object! {"type":"function",function:{name:"codemode",description:"Run script",parameters:{"type":"object",properties:{code:{"type":"string"}},required:["code"]}},constrainedSampling:{"type":"grammar",variants:{openai_lark:"start: SOURCE",openai_regex:".+"}}};
        let tools = Value::from(vec![tool]);
        let grammars = GrammarTools::resolve(&model, &tools).unwrap();
        let wire = &grammars.tools["codemode"].1;
        assert_eq!(wire["type"], "custom");
        assert_eq!(wire["format"]["syntax"], "lark");
        assert!(
            GrammarTools::resolve(&Value::Null, &tools)
                .unwrap()
                .tools
                .is_empty()
        );
        let mut response = Response {
            grammars,
            ..Response::default()
        };
        let mut events = Events::new(false);
        let mut item = object! {"type":"custom_tool_call",id:"ctc_12",call_id:"call_1",name:"codemode",input:"",namespace:"example"};
        response
            .event(
                &object! {"type":"response.output_item.added",item:item.clone()},
                &model,
                &mut events,
            )
            .unwrap();
        let script = "text(\"hello 👋\")\nreturn 3";
        for delta in ["text(\"", "hello 👋", "\")\n"] {
            response
                .event(
                    &object! {"type":"response.custom_tool_call_input.delta",delta:delta},
                    &model,
                    &mut events,
                )
                .unwrap();
        }
        response
            .event(
                &object! {"type":"response.custom_tool_call_input.done",input:script},
                &model,
                &mut events,
            )
            .unwrap();
        assert_eq!(
            json::parse(&response.buffers[0]).unwrap(),
            object! {code:script}
        );
        item["input"] = script.into();
        response
            .event(
                &object! {"type":"response.output_item.done",item:item},
                &model,
                &mut events,
            )
            .unwrap();
        response
            .event(
                &object! {"type":"response.completed",response:{status:"completed"}},
                &model,
                &mut events,
            )
            .unwrap();
        let (message, reason) = response.finish(&model).unwrap();
        assert_eq!(reason, "tool_calls");
        let call = &message["tool_calls"][0];
        assert_eq!(call["id"], "call_1|ctc_12");
        assert_eq!(
            json::parse(call["function"]["arguments"].as_str().unwrap()).unwrap()["code"],
            script
        );
        assert_eq!(
            message["_sourceBlocks"]["blocks"][0]["namespace"],
            "example"
        );
        let history = Value::from(vec![
            message,
            object! {role:"tool",name:"codemode",tool_call_id:"call_1|ctc_12",content:"done"},
        ]);
        let replay = replay_input(&model, &history, false, &response.grammars).unwrap();
        assert_eq!(
            replay[0],
            object! {"type":"custom_tool_call",call_id:"call_1",name:"codemode",input:script,id:"ctc_12",namespace:"example"}
        );
        assert_eq!(
            replay[1],
            object! {"type":"custom_tool_call_output",call_id:"call_1",output:"done"}
        );
        let fallback = replay_input(&model, &history, false, &GrammarTools::default()).unwrap();
        assert_eq!(fallback[0]["type"], "function_call");
        assert!(!fallback[0].has_key("id"));
        assert_eq!(fallback[1]["type"], "function_call_output");
    }

    #[test]
    fn many_small_argument_deltas_are_not_each_parsed_and_the_end_is_exact() {
        let model = object! {api:"openai-responses",provider:"local",id:"test"};
        let events = Events::new(false);
        let mut response = Response::default();
        let item = object! {type:"function_call",name:"write",call_id:"call",id:"fc",arguments:""};
        response
            .event(
                &object! {type:"response.output_item.added",output_index:0,item:item},
                &model,
                &events,
            )
            .unwrap();
        crate::stream_json::PARSE_CALLS.set(0);
        let mut send = |delta: &str| {
            response
                .event(
                    &object! {type:"response.function_call_arguments.delta",output_index:0,delta:delta},
                    &model,
                    &events,
                )
                .unwrap();
        };
        send(r#"{"content":""#);
        for _ in 0..20_000 {
            send("0123456789");
        }
        send(r#"tail"}"#);
        let parses = crate::stream_json::PARSE_CALLS.get();
        assert!(parses < 1_000, "{parses} parses");
        let expected = format!("{}tail", "0123456789".repeat(20_000));
        // A reply cut off here still carries every byte.
        let mut cut = response.clone();
        cut.complete_arguments();
        assert_eq!(cut.blocks[0]["arguments"]["content"], expected.as_str());
        let done = object! {type:"function_call",name:"write",call_id:"call",id:"fc",arguments:""};
        response
            .event(
                &object! {type:"response.output_item.done",output_index:0,item:done},
                &model,
                &events,
            )
            .unwrap();
        assert_eq!(response.blocks[0]["arguments"]["content"], expected.as_str());
    }

    #[test]
    fn explicit_custom_close_can_replace_input_before_the_first_delta() {
        let model = object! {api:"openai-responses",provider:"local",id:"test"};
        let events = Events::new(false);
        for separate_input_done in [false, true] {
            for final_input in ["replacement", ""] {
                let mut response = Response::default();
                let mut item = object! {type:"custom_tool_call",name:"raw",call_id:"call",id:"ctc",input:"seed"};
                response
                    .event(
                        &object! {type:"response.output_item.added",output_index:0,item:item.clone()},
                        &model,
                        &events,
                    )
                    .unwrap();
                if separate_input_done {
                    response
                        .event(
                            &object! {type:"response.custom_tool_call_input.done",output_index:0,input:final_input},
                            &model,
                            &events,
                        )
                        .unwrap();
                }
                item["input"] = final_input.into();
                response
                    .event(
                        &object! {type:"response.output_item.done",output_index:0,item:item},
                        &model,
                        &events,
                    )
                    .unwrap();
                assert_eq!(
                    json::parse(&response.buffers[0]).unwrap(),
                    object! {input:final_input},
                );
                assert_eq!(response.blocks[0]["arguments"]["input"], final_input);
                assert!(response.unfinished_tools.is_empty());
            }
        }
    }

    #[test]
    fn custom_input_rejects_rewrites_and_keeps_partial_arguments_on_abort() {
        let mut response = Response::default();
        let events = Events::new(false);
        response
            .start(
                Some(2),
                &object! {"type":"custom_tool_call",name:"raw",call_id:"c",id:"ctc",input:"first"},
                &events,
            )
            .unwrap();
        response.custom_delta(0, " line", false, &events).unwrap();
        assert_eq!(
            response
                .custom_delta(0, "different", true, &events)
                .unwrap_err()
                .to_string(),
            "grammar tool input for property \"input\" changed non-monotonically"
        );
        response
            .custom_delta(0, "first line", true, &events)
            .unwrap();
        response
            .custom_delta(0, "first line", true, &events)
            .unwrap();
        assert_eq!(
            response
                .custom_delta(0, "late", false, &events)
                .unwrap_err()
                .to_string(),
            "grammar tool input for property \"input\" changed after it was closed"
        );
        let mut message = Value::new_object();
        response.apply(&mut message);
        assert_eq!(
            message["content"][0]["arguments"],
            object! {input:"first line"}
        );
    }
    #[test]
    fn azure_final_response_backfills_encrypted_reasoning_for_replay() {
        let model =
            object! {api:"azure-openai-responses",provider:"azure-openai-responses",id:"gpt-5.4"};
        let mut events = Events::new(false);
        let mut response = Response::default();
        let item = object! {"type":"reasoning",id:"rs_1",summary:vec![object!{"type":"summary_text",text:"summary"}]};
        response
            .event(
                &object! {"type":"response.output_item.done",output_index:0,item:item},
                &model,
                &mut events,
            )
            .unwrap();
        let final_item = object! {"type":"reasoning",id:"rs_1",encrypted_content:"opaque"};
        response.event(&object!{"type":"response.completed",response:object!{status:"completed",output:vec![final_item]}}, &model, &mut events).unwrap();
        let mut message = Value::new_object();
        response.apply(&mut message);
        let sig =
            json::parse(message["content"][0]["thinkingSignature"].as_str().unwrap()).unwrap();
        assert_eq!(sig["encrypted_content"], "opaque");
        assert_eq!(sig["summary"][0]["text"], "summary");
    }
    #[test]
    fn closed_output_indices_can_be_reused_without_reopening_previous_content() {
        let model = object! {api:"openai-responses",id:"test",provider:"local"};
        let mut events = Events::new(false);
        let mut response = Response::default();
        let frames = [
            object! {"type":"response.output_item.done",output_index:0,item:{"type":"message",id:"first",content:[{"type":"output_text",text:"first"}]}},
            object! {"type":"response.output_text.delta",output_index:0,delta:"late"},
            object! {"type":"response.output_item.added",output_index:0,item:{"type":"reasoning",id:"second"}},
            object! {"type":"response.output_text.delta",output_index:0,delta:"wrong type"},
            object! {"type":"response.reasoning_text.delta",output_index:0,delta:"second"},
            object! {"type":"response.output_item.done",output_index:0,item:{"type":"reasoning",id:"second"}},
            object! {"type":"response.output_item.done",output_index:0,item:{"type":"message",id:"third",content:[{"type":"output_text",text:"third"}]}},
            object! {"type":"response.completed",response:{status:"completed"}},
        ];
        for frame in &frames {
            response.event(frame, &model, &mut events).unwrap();
        }
        assert_eq!(response.finish(&model).unwrap().1, "stop");
        let mut message = Value::new_object();
        response.apply(&mut message);
        let blocks = &message["content"];
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[0]["text"], "first");
        assert_eq!(blocks[1]["thinking"], "second");
        assert_eq!(blocks[2]["text"], "third");
    }

    #[test]
    fn terminal_status_keeps_provider_metadata_separate_from_the_stop_decision() {
        let model = object! {api:"openai-responses",id:"test",provider:"local"};
        let mut events = Events::new(false);
        let cases = [
            (object! {id:""}, None, Ok("stop")),
            (object! {status:Value::Null}, Some(Value::Null), Ok("stop")),
            (
                object! {status:"completed",incomplete_details:{reason:"content_filter"}},
                Some("completed.content_filter".into()),
                Ok("stop"),
            ),
            (
                object! {status:"incomplete",incomplete_details:{reason:"max_output_tokens"}},
                Some("incomplete.max_output_tokens".into()),
                Ok("length"),
            ),
            (
                object! {status:"cancelled"},
                Some("cancelled".into()),
                Err("An unknown error occurred"),
            ),
            (
                object! {status:"future"},
                Some("future".into()),
                Err("Unhandled stop reason: future"),
            ),
        ];
        for (payload, raw_reason, stop) in cases {
            let mut response = Response::default();
            response
                .event(
                    &object! {"type":"response.created",response:{id:"original"}},
                    &model,
                    &mut events,
                )
                .unwrap();
            let rejects_packet = payload["status"] == "future";
            let cancelled = payload["status"] == "cancelled";
            let terminal = response.event(
                &object! {"type":"response.completed",response:payload},
                &model,
                &mut events,
            );
            assert_eq!(terminal.is_err(), rejects_packet);
            let result = terminal
                .and_then(|()| response.finish(&model))
                .map(|(_, reason)| reason)
                .map_err(|error| error.to_string());
            assert_eq!(result.as_deref().map_err(String::as_str), stop);
            let mut partial = Value::new_object();
            response.clone().apply_partial(&mut partial, &model, None);
            assert_eq!(partial["stopReason"], stop.unwrap_or("error"));
            if cancelled {
                assert!(!partial.has_key("errorMessage"));
            }
            let mut message = Value::new_object();
            response.apply(&mut message);
            assert_eq!(message["responseId"], "original");
            assert_eq!(message.has_key("rawStopReason"), raw_reason.is_some());
            assert_eq!(message["rawStopReason"], raw_reason.unwrap_or(Value::Null));
        }
    }

    #[test]
    fn terminal_snapshot_preserves_streamed_partial_text_and_distinguishes_truncation_from_failure()
    {
        let model = object! {api:"openai-responses",id:"test",provider:"local"};
        let mut events = Events::new(false);
        let mut response = Response::default();
        let mut item = object! {"type":"message",id:"msg_1"};
        response
            .event(
                &object! {"type":"response.output_item.added",output_index:0,item:item.clone()},
                &model,
                &mut events,
            )
            .unwrap();
        response
            .event(
                &object! {"type":"response.output_text.delta",output_index:0,delta:"part"},
                &model,
                &mut events,
            )
            .unwrap();
        assert!(response.finish(&model).is_err());
        item["content"] = vec![object! {"type":"output_text",text:"partial answer"}].into();
        response.event(&object!{"type":"response.incomplete",response:object!{status:"incomplete",incomplete_details:object!{reason:"max_output_tokens"},output:vec![item]}},&model,&mut events).unwrap();
        let (msg, reason) = response.finish(&model).unwrap();
        assert_eq!(reason, "length");
        assert_eq!(msg["content"], "part");
        let err=response.event(&object!{"type":"response.failed",response:object!{error:object!{message:"provider failure"}}},&model,&mut events).unwrap_err();
        assert_eq!(err.to_string(), "unknown: provider failure");
    }

    #[test]
    fn a_codex_usage_limit_is_known_by_its_code_on_a_stream() {
        // The shapes Codex sends on SSE: `response.failed` and `error`, each with its own words.
        let model = object! {api:"openai-codex-responses",id:"gpt-5",provider:"openai-codex"};
        let mut events = Events::new(false);
        let failed = object! {"type":"response.failed",response:{error:{code:"usage_limit_reached",message:"The usage limit has been reached",plan_type:"plus"}}};
        let error = Response::default().event(&failed, &model, &mut events).unwrap_err().to_string();
        assert!(crate::account_records::codex_limit(&error), "{error}");
        let event = object! {"type":"error",error:{"type":"usage_limit_reached",message:"Limit reached",plan_type:"pro",resets_at:0}};
        let error = Response::default().event(&event, &model, &mut events).unwrap_err().to_string();
        assert!(crate::account_records::codex_limit(&error), "{error}");
        // Another failure keeps its own words and is no limit.
        let other = object! {"type":"response.failed",response:{error:{code:"server_error",message:"provider failure"}}};
        let error = Response::default().event(&other, &model, &mut events).unwrap_err().to_string();
        assert_eq!(error, "provider failure");
        // The same body over HTTP, and a WebSocket's `error` message, read alike.
        let http = crate::codex_responses::limit_message(&failed["response"]["error"], Some(400)).unwrap();
        assert!(crate::account_records::codex_limit(&http));
        let ws = object! {"type":"error",status:429,code:"usage_limit_reached",message:"slow down"};
        assert!(crate::account_records::codex_limit(&crate::codex_responses::limit_message(&ws, None).unwrap()));
    }

    #[test]
    fn codex_and_openai_default_service_tiers_serialize_fast_and_ultrafast() {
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
        for (api, provider, model_id, tier) in [
            ("openai-codex-responses", "openai-codex", "gpt-6.1-sol", "ultrafast"),
            ("openai-codex-responses", "openai-codex", "gpt-5.3-codex-spark", "fast"),
            ("openai-responses", "openai", "gpt-5.5", "priority"),
            ("openai-responses", "openai", "gpt-5.5", "flex"),
        ] {
            let mut conn = Connection::for_upstream_test(
                object! {api: api, provider: provider, id: model_id},
                "off",
                None,
            );
            conn.default_service_tier = Some(tier.into());
            let body =
                request(&conn, &history, &defs, &opts, &GrammarTools::default(), "test-key")
                    .unwrap();
            assert_eq!(body["service_tier"], tier);
        }
    }
}
