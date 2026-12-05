//! Rust equivalents of `packages/ai/test/openai-completions-tool-choice.test.ts`.
//!
//! Each test mirrors one upstream `it(...)` title. Request tests call the same
//! `openai_request`/`wire_context` path used by `complete`; stream tests feed the
//! upstream mock chunks through `crate::stream::read`.
use super::*;
use crate::{connection::Connection, events::Events, rpc::Input, stream::Stream};
use json::{array, JsonValue as Value};
use std::io::Cursor;

fn builtin(provider: &str, id: &str) -> Value {
    crate::catalog::provider(provider)
        .and_then(|models| models.get(id))
        .cloned()
        .unwrap_or_else(|| panic!("missing bundled model {provider}/{id}"))
}

fn chat_model(provider: &str, id: &str) -> Value {
    let mut model = builtin(provider, id);
    model["api"] = "openai-completions".into();
    model
}

fn without_compat(mut model: Value) -> Value {
    model.remove("compat");
    model
}

fn with_compat(mut model: Value, compat: Value) -> Value {
    model["compat"] = compat;
    model
}

fn local_model() -> Value {
    object! {
        id:"local-model",name:"Local Model",api:"openai-completions",provider:"local-vllm",
        baseUrl:"http://localhost:8000/v1",reasoning:true,input:["text"],
        cost:{input:0,output:0,cacheRead:0,cacheWrite:0},contextWindow:128000,maxTokens:8192
    }
}

fn no_tools() -> Value {
    Value::new_array()
}

fn user(text: &str) -> Value {
    array![object! {role:"user",content:text,timestamp:0}]
}

fn system_user(system: &str) -> Value {
    array![
        object! {role:"system",content:system,timestamp:0},
        object! {role:"user",content:"Hi",timestamp:0}
    ]
}

fn ping_tool() -> Value {
    object! {
        "type":"function",
        function:{
            name:"ping",description:"Ping tool",
            parameters:{type:"object",properties:{ok:{type:"boolean"}},required:["ok"],additionalProperties:false}
        }
    }
}

fn required_optional_tool() -> Value {
    object! {
        "type":"function",
        function:{
            name:"ping",description:"Ping tool",
            parameters:{
                type:"object",
                properties:{required:{type:"string"},optional:{type:"string"}},
                required:["required"],additionalProperties:false
            }
        },
        constrainedSampling:{type:"json_schema",strict:"prefer"}
    }
}

fn request_options(output_limit: u64) -> RequestOptions<'static> {
    RequestOptions {
        message_start: None,
        observer: None,
        output_limit,
        block_images: false,
        cache_retention: None,
        cache_session: None,
        sdk_hooks: None,
        request_metadata: None,
    }
}

fn payload_at_level(
    model: &Value,
    transcript: &Value,
    definitions: &Value,
    thinking: &'static str,
    tool_choice: Option<Value>,
    output_limit: u64,
) -> Value {
    let connection = Connection::for_upstream_test(model.clone(), thinking, tool_choice);
    let (messages, _) = wire_context(transcript, model).unwrap();
    openai_request(
        &connection,
        &messages,
        definitions,
        &request_options(output_limit),
        &Default::default(),
    )
    .unwrap()
}

fn payload(
    model: &Value,
    transcript: &Value,
    definitions: &Value,
    reasoning: Option<&str>,
    tool_choice: Option<Value>,
    output_limit: u64,
) -> Value {
    let thinking = reasoning.map_or("off", |level| crate::thinking::clamp(model, level));
    payload_at_level(
        model,
        transcript,
        definitions,
        thinking,
        tool_choice,
        output_limit,
    )
}

fn sse(chunks: &[Value]) -> String {
    let mut body = String::new();
    for chunk in chunks {
        body.push_str("data: ");
        body.push_str(&chunk.dump());
        body.push_str("\n\n");
    }
    body
}

fn run_stream(model: &Value, chunks: &[Value], thinking: &'static str) -> (Value, Vec<Value>) {
    let mut stream = Stream::default();
    let mut events = Events::new(false);
    let (sender, receiver) = std::sync::mpsc::sync_channel(4096);
    events.channel = Some(sender);
    let result = crate::stream::read(
        &mut stream,
        Cursor::new(sse(chunks)),
        model,
        &events,
        None,
        None,
        false,
        None,
    );
    let assistant_events = receiver
        .try_iter()
        .filter_map(|input| match input {
            Input::Event(mut event) if event["type"] == "message_update" => {
                Some(event["assistantMessageEvent"].take())
            }
            _ => None,
        })
        .collect();
    let mut reply = object! {role:"assistant",content:Value::new_array(),timestamp:0};
    crate::model_call::finish_chat_reply(stream, &mut reply, model, thinking, result, false);
    (reply, assistant_events)
}

fn role<'a>(messages: &'a Value, wanted: &str) -> &'a Value {
    messages
        .members()
        .find(|message| message["role"] == wanted)
        .unwrap_or_else(|| panic!("missing {wanted} message: {}", messages.dump()))
}

#[test]
fn forwards_tool_choice_from_simple_options_to_payload() {
    let model = without_compat(chat_model("openai", "gpt-4o-mini"));
    let tools = array![ping_tool()];
    let params = payload(
        &model,
        &user("Call ping with ok=true"),
        &tools,
        None,
        Some("required".into()),
        4096,
    );
    assert_eq!(params["tool_choice"], "required");
    assert!(params["tools"].is_array());
    assert!(!params["tools"].is_empty());
}

#[test]
fn includes_tool_choice_when_no_tools_are_provided() {
    let model = without_compat(chat_model("openai", "gpt-4o-mini"));
    let params = payload(
        &model,
        &user("Summarize the conversation"),
        &no_tools(),
        None,
        Some("none".into()),
        4096,
    );
    assert_eq!(params["tool_choice"], "none");
    assert!(!params.has_key("tools"));
}

#[test]
fn omits_strict_when_compat_disables_strict_mode() {
    let model = with_compat(
        chat_model("openai", "gpt-4o-mini"),
        object! {supportsStrictMode:false},
    );
    let params = payload(
        &model,
        &user("Call ping with ok=true"),
        &array![ping_tool()],
        None,
        None,
        4096,
    );
    let function = &params["tools"][0]["function"];
    assert!(function.is_object());
    assert!(!function.has_key("strict"));
}

#[test]
fn defaults_unknown_openai_compatible_endpoints_to_non_strict_tools() {
    let model = local_model();
    let tool = object! {
        "type":"function",
        function:{
            name:"ping",description:"Ping tool",
            parameters:{
                type:"object",
                properties:{required:{type:"string"},optional:{type:"string"}},
                required:["required"],additionalProperties:false
            }
        },
        constrainedSampling:{type:"json_schema",strict:"prefer"}
    };
    let params = payload(&model, &user("Call ping"), &array![tool], None, None, 4096);
    let function = &params["tools"][0]["function"];
    assert!(!function.has_key("strict"));
    assert_eq!(function["parameters"]["required"], array!["required"]);
}

#[test]
fn preserves_strict_tools_for_capable_builtin_chat_completions_models() {
    let model = builtin("groq", "openai/gpt-oss-20b");
    assert_eq!(model["compat"]["supportsStrictMode"], true);
    let params = payload(
        &model,
        &user("Call ping"),
        &array![required_optional_tool()],
        None,
        None,
        4096,
    );
    let function = &params["tools"][0]["function"];
    assert_eq!(function["strict"], true);
    assert_eq!(
        function["parameters"]["required"],
        array!["required", "optional"]
    );
}

#[test]
fn maps_groq_qwen_reasoning_levels_to_default_reasoning_effort() {
    let model = builtin("groq", "qwen/qwen3.6-27b");
    let params = payload(&model, &user("Hi"), &no_tools(), Some("medium"), None, 4096);
    assert_eq!(params["reasoning_effort"], "default");
}

#[test]
fn keeps_normal_reasoning_effort_for_groq_models_without_compat_mapping() {
    let model = builtin("groq", "openai/gpt-oss-20b");
    let params = payload(&model, &user("Hi"), &no_tools(), Some("medium"), None, 4096);
    assert_eq!(params["reasoning_effort"], "medium");
}

#[test]
fn enables_tool_stream_for_supported_zai_models_with_tools() {
    let model = builtin("zai", "glm-5.2");
    let params = payload(
        &model,
        &user("Call ping with ok=true"),
        &array![ping_tool()],
        None,
        None,
        4096,
    );
    assert_eq!(params["tool_stream"], true);
}

#[test]
fn stores_zai_tool_stream_support_in_model_compat_metadata() {
    for id in ["glm-4.7", "glm-4.7", "glm-5-turbo", "glm-5.2"] {
        assert_eq!(builtin("zai", id)["compat"]["zaiToolStream"], true, "{id}");
    }
}

#[test]
fn stores_zai_effort_metadata() {
    let expected = object! {
        off:"none",minimal:Value::Null,low:Value::Null,medium:Value::Null,
        high:"high",xhigh:Value::Null,max:"max"
    };
    for id in ["glm-5.2", "glm-5.2-highspeed"] {
        let model = builtin("zai", id);
        assert_eq!(model["compat"]["supportsReasoningEffort"], true, "{id}");
        assert_eq!(model["thinkingLevelMap"], expected, "{id}");
    }
    let expected = object! {
        off:Value::Null,minimal:Value::Null,low:"low",medium:Value::Null,
        high:"high",xhigh:Value::Null,max:"max"
    };
    for provider in ["zai", "zai-coding-cn"] {
        let model = builtin(provider, "glm-5.3");
        assert_eq!(
            model["compat"]["supportsReasoningEffort"], true,
            "{provider}"
        );
        assert_eq!(model["thinkingLevelMap"], expected, "{provider}");
    }
}

#[test]
fn maps_zai_glm_5_2_thinking_levels_to_reasoning_effort() {
    let model = builtin("zai", "glm-5.2");
    for (level, effort) in [
        ("low", "high"),
        ("medium", "high"),
        ("high", "high"),
        ("max", "max"),
    ] {
        let params = payload(&model, &user("Hi"), &no_tools(), Some(level), None, 4096);
        assert_eq!(
            params["thinking"],
            object! {"type":"enabled",clear_thinking:false},
            "{level}"
        );
        assert_eq!(params["reasoning_effort"], effort, "{level}");
    }
}

#[test]
fn preserves_zai_thinking_when_replaying_reasoning_content() {
    let model = builtin("zai", "glm-5.2");
    let transcript = array![
        object! {role:"user",content:"Read README.md",timestamp:0},
        object! {
            role:"assistant",api:"openai-completions",provider:"zai",model:"glm-5.2",
            content:[
                {type:"thinking",thinking:"prior reasoning",thinkingSignature:"reasoning_content"},
                {type:"toolCall",id:"call_1",name:"read",arguments:{path:"README.md"}}
            ],
            stopReason:"toolUse",timestamp:0
        },
        object! {
            role:"toolResult",toolCallId:"call_1",toolName:"read",
            content:[{type:"text",text:"contents"}],isError:false,timestamp:0
        },
        object! {role:"user",content:"Continue",timestamp:0}
    ];
    let params = payload(&model, &transcript, &no_tools(), Some("high"), None, 4096);
    let replayed = role(&params["messages"], "assistant");
    assert_eq!(replayed["reasoning_content"], "prior reasoning");
    assert_eq!(
        params["thinking"],
        object! {"type":"enabled",clear_thinking:false}
    );
}

#[test]
fn omits_zai_glm_5_2_reasoning_effort_when_thinking_is_off() {
    let model = builtin("zai", "glm-5.2");
    let params = payload(&model, &user("Hi"), &no_tools(), None, None, 4096);
    assert_eq!(params["thinking"], object! {"type":"disabled"});
    assert!(!params.has_key("reasoning_effort"));
}

#[test]
fn respects_explicit_zai_tool_stream_compat_override() {
    let base = builtin("zai", "glm-5.2");
    let mut compat = base["compat"].clone();
    compat["zaiToolStream"] = true.into();
    let model = with_compat(base, compat);
    let params = payload(
        &model,
        &user("Call ping with ok=true"),
        &array![ping_tool()],
        None,
        None,
        4096,
    );
    assert_eq!(params["tool_stream"], true);
}

#[test]
fn omits_tool_stream_when_no_tools_are_provided() {
    let model = builtin("zai", "glm-5.2");
    let params = payload(&model, &user("Hi"), &no_tools(), None, None, 4096);
    assert!(!params.has_key("tool_stream"));
}

#[test]
fn maps_non_standard_provider_finish_reason_values_to_stopreason_error() {
    let model = builtin("zai", "glm-5.2");
    let (reply, _) = run_stream(
        &model,
        &[
            object! {choices:[{delta:{content:"partial"},finish_reason:Value::Null}]},
            object! {
                choices:[{delta:{},finish_reason:"network_error"}],
                usage:{
                    prompt_tokens:1,completion_tokens:1,
                    prompt_tokens_details:{cached_tokens:0},
                    completion_tokens_details:{reasoning_tokens:0}
                }
            },
        ],
        "off",
    );
    assert_eq!(reply["stopReason"], "error");
    assert_eq!(
        reply["errorMessage"],
        "Provider finish_reason: network_error"
    );
}

#[test]
fn ignores_null_stream_chunks_from_openai_compatible_providers() {
    let model = without_compat(chat_model("openai", "gpt-4o-mini"));
    let (reply, _) = run_stream(
        &model,
        &[
            Value::Null,
            object! {
                id:"chatcmpl-test",
                choices:[{delta:{content:"OK"},finish_reason:Value::Null}]
            },
            object! {
                id:"chatcmpl-test",
                choices:[{delta:{},finish_reason:"stop"}],
                usage:{
                    prompt_tokens:3,completion_tokens:1,
                    prompt_tokens_details:{cached_tokens:0},
                    completion_tokens_details:{reasoning_tokens:0}
                }
            },
        ],
        "off",
    );
    assert_eq!(reply["stopReason"], "stop");
    assert!(!reply.has_key("errorMessage"));
    assert_eq!(reply["responseId"], "chatcmpl-test");
    assert_eq!(reply["usage"]["totalTokens"], 4);
    assert_eq!(reply["content"], array![object! {type:"text",text:"OK"}]);
}

#[test]
fn errors_when_a_stream_ends_after_only_null_finish_reason_chunks() {
    let model = without_compat(chat_model("openai", "gpt-4o-mini"));
    let (reply, _) = run_stream(
        &model,
        &[
            object! {
                id:"chatcmpl-truncated",
                choices:[{delta:{content:"partial answer"},finish_reason:Value::Null}]
            },
            object! {
                id:"chatcmpl-truncated",
                choices:[{delta:{content:"partial answer"},finish_reason:Value::Null}]
            },
        ],
        "off",
    );
    assert_eq!(reply["stopReason"], "error");
    assert_eq!(reply["errorMessage"], "Stream ended without finish_reason");
}

#[test]
fn accepts_streams_without_finish_reason_when_compat_disables_it() {
    let model = with_compat(
        chat_model("openai", "gpt-4o-mini"),
        object! {supportsFinishReason:false},
    );
    let (reply, _) = run_stream(
        &model,
        &[object! {
            id:"chatcmpl-no-finish-reason",
            choices:[{delta:{content:"complete answer"},finish_reason:Value::Null}]
        }],
        "off",
    );
    assert_eq!(reply["stopReason"], "stop");
    assert!(!reply.has_key("errorMessage"));
    assert_eq!(
        reply["content"],
        array![object! {type:"text",text:"complete answer"}]
    );
}

#[test]
fn ignores_empty_custom_objects_on_function_tool_call_deltas() {
    let model = without_compat(chat_model("openai", "gpt-4o-mini"));
    let (reply, _) = run_stream(
        &model,
        &[object! {
            id:"chatcmpl-empty-custom",
            choices:[{
                delta:{tool_calls:[{
                    index:0,id:"call_1","type":"function",
                    function:{name:"read",arguments:"{\"path\":\"README.md\"}"},
                    custom:{}
                }]},
                finish_reason:"tool_calls"
            }]
        }],
        "off",
    );
    assert_eq!(
        reply["content"],
        array![object! {
            type:"toolCall",id:"call_1",name:"read",arguments:{path:"README.md"}
        }]
    );
}

#[test]
fn coalesces_tool_call_deltas_by_stable_index_when_provider_mutates_ids_mid_stream() {
    let model = without_compat(chat_model("openai", "gpt-4o-mini"));
    let (reply, events) = run_stream(
        &model,
        &[
            object! {
                id:"chatcmpl-kimi-bad-stream",
                choices:[{
                    delta:{tool_calls:[{
                        index:0,id:"functions.read:0","type":"function",
                        function:{name:"read",arguments:""}
                    }]},
                    finish_reason:Value::Null
                }]
            },
            object! {
                id:"chatcmpl-kimi-bad-stream",
                choices:[{
                    delta:{tool_calls:[{
                        index:0,id:"chatcmpl-tool-a","type":"function",
                        function:{name:Value::Null,arguments:"{\"path\":\"README"}
                    }]},
                    finish_reason:Value::Null
                }]
            },
            object! {
                id:"chatcmpl-kimi-bad-stream",
                choices:[{
                    delta:{tool_calls:[{
                        index:0,id:"chatcmpl-tool-b","type":"function",
                        function:{name:Value::Null,arguments:".md\"}"}
                    }]},
                    finish_reason:"tool_calls"
                }],
                usage:{
                    prompt_tokens:10,completion_tokens:5,
                    prompt_tokens_details:{cached_tokens:0},
                    completion_tokens_details:{reasoning_tokens:0}
                }
            },
        ],
        "off",
    );
    let indexes: Vec<_> = events
        .iter()
        .filter(|event| {
            matches!(
                event["type"].as_str(),
                Some("toolcall_start" | "toolcall_delta" | "toolcall_end")
            )
        })
        .map(|event| event["contentIndex"].as_u64().unwrap())
        .collect();
    assert_eq!(reply["stopReason"], "toolUse");
    assert_eq!(indexes, [0, 0, 0, 0, 0]);
    assert_eq!(reply["content"].len(), 1);
    let call = &reply["content"][0];
    assert_eq!(call["type"], "toolCall");
    assert_eq!(call["id"], "functions.read:0");
    assert_eq!(call["name"], "read");
    assert_eq!(call["arguments"], object! {path:"README.md"});
    assert!(!call.has_key("streamIndex"));
    assert!(!call.has_key("partialArgs"));
}

#[test]
fn accumulates_mixed_content_reasoning_and_parallel_tool_call_deltas_independently() {
    let model = without_compat(chat_model("openai", "gpt-4o-mini"));
    let (reply, events) = run_stream(
        &model,
        &[
            object! {
                id:"chatcmpl-mixed-deltas",
                choices:[{
                    delta:{
                        content:"answer 1",reasoning_content:"think 1",
                        tool_calls:[
                            {index:0,id:"tc_read_initial","type":"function",function:{name:"read",arguments:"{\"path\":\"README"}},
                            {index:1,id:"tc_grep_initial","type":"function",function:{name:"grep",arguments:"{\"pattern\":\"TODO"}},
                            {id:"tc_list_no_index","type":"function",function:{name:"list",arguments:"{\"path\":\"packages"}},
                            {id:"tc_write_no_index","type":"function",function:{name:"write",arguments:"{\"path\":\"out"}}
                        ]
                    },
                    finish_reason:Value::Null
                }]
            },
            object! {
                id:"chatcmpl-mixed-deltas",
                choices:[{
                    delta:{
                        content:" answer 2",
                        tool_calls:[
                            {index:1,id:"tc_grep_changed","type":"function",function:{arguments:"\",\"path\":\"src"}},
                            {id:"tc_write_no_index","type":"function",function:{arguments:".txt\",\"content\":\"ok\"}"}},
                            {id:"tc_list_no_index","type":"function",function:{arguments:"/ai\"}"}}
                        ]
                    },
                    finish_reason:Value::Null
                }]
            },
            object! {
                id:"chatcmpl-mixed-deltas",
                choices:[{
                    delta:{
                        content:"\n",reasoning_content:" think 2",
                        tool_calls:[
                            {index:0,id:"tc_read_changed","type":"function",function:{arguments:".md\"}"}},
                            {index:1,"type":"function",function:{arguments:"\"}"}}
                        ]
                    },
                    finish_reason:"tool_calls"
                }],
                usage:{
                    prompt_tokens:10,completion_tokens:8,
                    prompt_tokens_details:{cached_tokens:0},
                    completion_tokens_details:{reasoning_tokens:2}
                }
            },
        ],
        "off",
    );
    let count = |kind: &str| events.iter().filter(|event| event["type"] == kind).count();
    assert_eq!(reply["stopReason"], "toolUse");
    assert_eq!(count("text_start"), 1);
    assert_eq!(count("text_delta"), 3);
    assert_eq!(count("text_end"), 1);
    assert_eq!(count("thinking_start"), 1);
    assert_eq!(count("thinking_delta"), 2);
    assert_eq!(count("thinking_end"), 1);
    assert_eq!(count("toolcall_start"), 4);
    assert_eq!(count("toolcall_delta"), 9);
    assert_eq!(count("toolcall_end"), 4);
    let mut by_index = std::collections::BTreeMap::<u64, Vec<&str>>::new();
    for event in &events {
        if matches!(
            event["type"].as_str(),
            Some("toolcall_start" | "toolcall_delta" | "toolcall_end")
        ) {
            by_index
                .entry(event["contentIndex"].as_u64().unwrap())
                .or_default()
                .push(event["type"].as_str().unwrap());
        }
    }
    assert_eq!(
        by_index.get(&2),
        Some(&vec![
            "toolcall_start",
            "toolcall_delta",
            "toolcall_delta",
            "toolcall_end"
        ])
    );
    assert_eq!(
        by_index.get(&3),
        Some(&vec![
            "toolcall_start",
            "toolcall_delta",
            "toolcall_delta",
            "toolcall_delta",
            "toolcall_end"
        ])
    );
    assert_eq!(
        by_index.get(&4),
        Some(&vec![
            "toolcall_start",
            "toolcall_delta",
            "toolcall_delta",
            "toolcall_end"
        ])
    );
    assert_eq!(
        by_index.get(&5),
        Some(&vec![
            "toolcall_start",
            "toolcall_delta",
            "toolcall_delta",
            "toolcall_end"
        ])
    );
    assert_eq!(reply["content"].len(), 6);
    assert_eq!(
        reply["content"][0],
        object! {type:"text",text:"answer 1 answer 2\n"}
    );
    assert_eq!(
        reply["content"][1],
        object! {
            type:"thinking",thinking:"think 1 think 2",
            thinkingSignature:"reasoning_content"
        }
    );
    let expected = [
        (2, "tc_read_initial", "read", object! {path:"README.md"}),
        (
            3,
            "tc_grep_initial",
            "grep",
            object! {pattern:"TODO",path:"src"},
        ),
        (4, "tc_list_no_index", "list", object! {path:"packages/ai"}),
        (
            5,
            "tc_write_no_index",
            "write",
            object! {path:"out.txt",content:"ok"},
        ),
    ];
    for (index, id, name, arguments) in expected {
        let call = &reply["content"][index];
        assert_eq!(call["type"], "toolCall", "{name}");
        assert_eq!(call["id"], id, "{name}");
        assert_eq!(call["name"], name, "{name}");
        assert_eq!(call["arguments"], arguments, "{name}");
        assert!(!call.has_key("streamIndex"), "{name}");
        assert!(!call.has_key("partialArgs"), "{name}");
    }
}

#[test]
fn uses_system_messages_for_non_openai_anthropic_openrouter_reasoning_model_instructions() {
    let model = builtin("openrouter", "deepseek/deepseek-v4-pro");
    let params = payload(
        &model,
        &system_user("Follow instructions."),
        &no_tools(),
        None,
        None,
        4096,
    );
    assert_eq!(params["messages"][0]["role"], "system");
}

#[test]
fn keeps_developer_messages_for_openai_and_anthropic_openrouter_batch_instructions() {
    for (provider, id) in [
        ("openrouter", "openai/gpt-5.2-codex"),
        ("openrouter", "anthropic/claude-fable-5.1:batch"),
    ] {
        let model = builtin(provider, id);
        let params = payload(
            &model,
            &system_user("Follow instructions."),
            &no_tools(),
            None,
            None,
            4096,
        );
        assert_eq!(params["messages"][0]["role"], "developer", "{id}");
    }
}

#[test]
fn keeps_developer_messages_for_openai_reasoning_model_instructions() {
    let model = without_compat(chat_model("openai", "gpt-5.5"));
    let params = payload(
        &model,
        &system_user("Follow instructions."),
        &no_tools(),
        None,
        None,
        4096,
    );
    assert_eq!(params["messages"][0]["role"], "developer");
}

#[test]
fn stores_openrouter_kimi_k2_6_reasoning_replay_compat_in_builtin_metadata() {
    let model = builtin("openrouter", "moonshotai/kimi-k2.6");
    assert_eq!(model["compat"]["supportsDeveloperRole"], false);
    assert_eq!(
        model["compat"]["requiresReasoningContentOnAssistantMessages"],
        true
    );
}

#[test]
fn stores_xiaomi_mimo_reasoning_replay_compat_in_builtin_metadata() {
    for provider in [
        "xiaomi",
        "xiaomi-token-plan-cn",
        "xiaomi-token-plan-ams",
        "xiaomi-token-plan-sgp",
    ] {
        let model = builtin(provider, "mimo-v2.5-pro");
        assert_eq!(
            model["compat"]["requiresReasoningContentOnAssistantMessages"], true,
            "{provider}"
        );
        assert_eq!(model["compat"]["thinkingFormat"], "deepseek", "{provider}");
        assert!(!model["compat"].has_key("maxTokensField"), "{provider}");
        assert!(
            !model["compat"].has_key("supportsDeveloperRole"),
            "{provider}"
        );
    }
}

#[test]
fn stores_qwen_token_plan_reasoning_replay_compat_in_builtin_metadata() {
    for provider in [
        "qwen-token-plan",
        "qwen-token-plan-cn",
        "qwen-token-plan-individual",
    ] {
        let model = builtin(provider, "qwen3.7-max");
        assert_eq!(model["compat"]["thinkingFormat"], "qwen", "{provider}");
        assert!(
            !model["compat"].has_key("requiresReasoningContentOnAssistantMessages"),
            "{provider}"
        );
        assert_eq!(
            model["compat"]["supportsDeveloperRole"], false,
            "{provider}"
        );
        assert_eq!(model["compat"]["supportsStore"], false, "{provider}");
    }
}

#[test]
fn replays_xiaomi_mimo_assistant_tool_calls_with_empty_reasoning_content_when_thinking_is_missing()
{
    let model = builtin("xiaomi", "mimo-v2.5-pro");
    let transcript = array![
        object! {role:"user",content:"Read README.md",timestamp:0},
        object! {
            role:"assistant",api:"openai-completions",provider:"xiaomi",model:"mimo-v2.5-pro",
            content:[{type:"toolCall",id:"call_1",name:"read",arguments:{path:"README.md"}}],
            stopReason:"toolUse",timestamp:0
        },
        object! {
            role:"toolResult",toolCallId:"call_1",toolName:"read",
            content:[{type:"text",text:"contents"}],isError:false,timestamp:0
        }
    ];
    let params = payload(&model, &transcript, &no_tools(), Some("high"), None, 4096);
    let replayed = role(&params["messages"], "assistant");
    assert_eq!(replayed["role"], "assistant");
    assert_eq!(replayed["reasoning_content"], "");
    assert_eq!(params["thinking"], object! {"type":"enabled"});
    assert_eq!(params["reasoning_effort"], "high");
}

#[test]
fn normalizes_opencode_go_reasoning_deltas_to_reasoning_content_for_replay() {
    let model = chat_model("opencode-go", "kimi-k3");
    let (reply, _) = run_stream(
        &model,
        &[object! {
            id:"chatcmpl-opencode-go-reasoning",
            choices:[{delta:{reasoning:"think"},finish_reason:"stop"}]
        }],
        "off",
    );
    assert_eq!(
        reply["content"],
        array![object! {
            type:"thinking",thinking:"think",thinkingSignature:"reasoning_content"
        }]
    );
}

#[test]
fn keeps_non_opencode_go_reasoning_deltas_on_the_original_reasoning_field() {
    let model = without_compat(chat_model("openai", "gpt-4o-mini"));
    let (reply, _) = run_stream(
        &model,
        &[object! {
            id:"chatcmpl-reasoning",
            choices:[{delta:{reasoning:"think"},finish_reason:"stop"}]
        }],
        "off",
    );
    assert_eq!(
        reply["content"],
        array![object! {
            type:"thinking",thinking:"think",thinkingSignature:"reasoning"
        }]
    );
}

#[test]
fn replays_opencode_go_reasoning_thinking_blocks_as_reasoning_content() {
    let model = chat_model("opencode-go", "kimi-k3");
    let transcript = array![object! {
        role:"assistant",api:"openai-completions",provider:"opencode-go",model:"kimi-k3",
        content:[
            {type:"thinking",thinking:"think",thinkingSignature:"reasoning"},
            {type:"toolCall",id:"call_1",name:"read",arguments:{path:"README.md"}}
        ],
        stopReason:"stop",timestamp:0
    }];
    let (messages, _) = wire_context(&transcript, &model).unwrap();
    let wire = wire_messages(&messages, &model, false, false, &Default::default()).unwrap();
    assert_eq!(wire[0]["role"], "assistant");
    assert_eq!(wire[0]["reasoning_content"], "think");
    assert!(!wire[0].has_key("reasoning"));
}

#[test]
fn sends_thinking_disabled_for_opencode_kimi_k2_6_when_thinking_is_off() {
    let model = builtin("opencode", "kimi-k2.6");
    let params = payload(&model, &user("Hi"), &no_tools(), None, None, 4096);
    assert_eq!(params["thinking"], object! {"type":"disabled"});
    assert!(!params.has_key("reasoning_effort"));
}

#[test]
fn sends_thinking_enabled_for_opencode_kimi_k2_6_when_thinking_is_enabled() {
    let model = builtin("opencode", "kimi-k2.6");
    let params = payload(&model, &user("Hi"), &no_tools(), Some("high"), None, 4096);
    assert_eq!(params["thinking"], object! {"type":"enabled"});
    assert!(!params.has_key("reasoning_effort"));
}

#[test]
fn omits_disabled_thinking_for_moonshot_kimi_k2_7_code_models() {
    for provider in ["moonshotai", "moonshotai-cn"] {
        let model = builtin(provider, "kimi-k2.7-code");
        let params = payload(&model, &user("Hi"), &no_tools(), None, None, 4096);
        assert!(!params.has_key("thinking"), "{provider}");
        assert!(!params.has_key("reasoning_effort"), "{provider}");
    }
}

#[test]
fn keeps_disabled_thinking_for_moonshot_kimi_k2_6_when_thinking_is_off() {
    let model = builtin("moonshotai-cn", "kimi-k2.6");
    let params = payload(&model, &user("Hi"), &no_tools(), None, None, 4096);
    assert_eq!(params["thinking"], object! {"type":"disabled"});
    assert!(!params.has_key("reasoning_effort"));
}

#[test]
fn sends_max_tokens_for_opencode_completions_models() {
    for (provider, id) in [("opencode-go", "kimi-k3"), ("opencode", "kimi-k2.6")] {
        let model = builtin(provider, id);
        assert_eq!(model["compat"]["maxTokensField"], "max_tokens", "{id}");
        let params = payload(&model, &user("Hi"), &no_tools(), None, None, 123);
        assert_eq!(params["max_tokens"], 123, "{id}");
        assert!(!params.has_key("max_completion_tokens"), "{id}");
    }
}

#[test]
fn sends_max_tokens_for_builtin_and_custom_deepseek_api_models() {
    let native = [
        builtin("deepseek", "deepseek-flash"),
        builtin("deepseek", "deepseek-v4-pro"),
    ];
    for model in &native {
        assert_eq!(model["compat"]["maxTokensField"], "max_tokens");
    }
    let mut custom = local_model();
    custom["id"] = "custom-deepseek-model".into();
    custom["name"] = "Custom DeepSeek Model".into();
    custom["provider"] = "custom-deepseek".into();
    custom["baseUrl"] = "https://api.deepseek.com".into();
    let mut uppercase = custom.clone();
    uppercase["id"] = "custom-uppercase-deepseek-model".into();
    uppercase["name"] = "Custom Uppercase DeepSeek Model".into();
    uppercase["baseUrl"] = "https://API.DeepSeek.COM".into();
    for model in native.iter().chain([&custom, &uppercase]) {
        let params = payload(model, &user("Hi"), &no_tools(), None, None, 123);
        assert_eq!(params["max_tokens"], 123, "{}", model["id"]);
        assert!(!params.has_key("max_completion_tokens"), "{}", model["id"]);
    }
}

#[test]
fn sends_max_tokens_for_zai_completions_models() {
    for id in ["glm-5-turbo", "glm-5.2"] {
        let model = builtin("zai", id);
        assert_eq!(model["compat"]["maxTokensField"], "max_tokens", "{id}");
        let params = payload(&model, &user("Hi"), &no_tools(), None, None, 123);
        assert_eq!(params["max_tokens"], 123, "{id}");
        assert!(!params.has_key("max_completion_tokens"), "{id}");
    }
}

#[test]
fn omits_reasoning_effort_for_opencode_grok_build() {
    let model = builtin("opencode", "grok-build-0.1");
    let connection = Connection::for_upstream_test(model.clone(), "high", None);
    let (messages, _) = wire_context(&user("Hi"), &model).unwrap();
    let grammars = crate::responses::GrammarTools::resolve(&model, &no_tools()).unwrap();
    let params = crate::responses::request(
        &connection,
        &messages,
        &no_tools(),
        &request_options(4096),
        &grammars,
        "test",
    )
    .unwrap();
    assert!(!params.has_key("reasoning_effort"));
}

#[test]
fn does_not_double_count_reasoning_tokens_in_completion_usage() {
    let model = without_compat(chat_model("openai", "gpt-4o-mini"));
    let (reply, _) = run_stream(
        &model,
        &[object! {
            id:"chatcmpl-reasoning-usage",
            choices:[{delta:{},finish_reason:"stop"}],
            usage:{
                prompt_tokens:10,completion_tokens:33,
                prompt_tokens_details:{cached_tokens:0},
                completion_tokens_details:{reasoning_tokens:21}
            }
        }],
        "off",
    );
    assert_eq!(reply["usage"]["input"], 10);
    assert_eq!(reply["usage"]["output"], 33);
    assert_eq!(reply["usage"]["totalTokens"], 43);
}

#[test]
fn preserves_prompt_tokens_details_cache_read_write_fields_from_chunk_usage() {
    let model = without_compat(chat_model("openai", "gpt-4o-mini"));
    let (reply, _) = run_stream(
        &model,
        &[
            object! {
                id:"chatcmpl-cache-write",
                choices:[{delta:{content:"OK"},finish_reason:Value::Null}]
            },
            object! {
                id:"chatcmpl-cache-write",
                choices:[{delta:{},finish_reason:"stop"}],
                usage:{
                    prompt_tokens:100,completion_tokens:5,
                    prompt_tokens_details:{cached_tokens:50,cache_write_tokens:30},
                    completion_tokens_details:{reasoning_tokens:0}
                }
            },
        ],
        "off",
    );
    assert_eq!(reply["usage"]["input"], 20);
    assert_eq!(reply["usage"]["cacheRead"], 50);
    assert_eq!(reply["usage"]["cacheWrite"], 30);
    assert_eq!(reply["usage"]["totalTokens"], 105);
}

#[test]
fn preserves_prompt_tokens_details_cache_read_write_fields_from_choice_usage_fallback() {
    let model = without_compat(chat_model("openai", "gpt-4o-mini"));
    let (reply, _) = run_stream(
        &model,
        &[
            object! {
                id:"chatcmpl-cache-write-choice",
                choices:[{delta:{content:"OK"},finish_reason:Value::Null}]
            },
            object! {
                id:"chatcmpl-cache-write-choice",
                choices:[{
                    delta:{},finish_reason:"stop",
                    usage:{
                        prompt_tokens:100,completion_tokens:5,
                        prompt_tokens_details:{cached_tokens:50,cache_write_tokens:30},
                        completion_tokens_details:{reasoning_tokens:0}
                    }
                }]
            },
        ],
        "off",
    );
    assert_eq!(reply["usage"]["input"], 20);
    assert_eq!(reply["usage"]["cacheRead"], 50);
    assert_eq!(reply["usage"]["cacheWrite"], 30);
    assert_eq!(reply["usage"]["totalTokens"], 105);
}

#[test]
fn uses_openrouter_reasoning_object_instead_of_reasoning_effort() {
    let model = builtin("openrouter", "deepseek/deepseek-r1");
    let params = payload(&model, &user("Hi"), &no_tools(), Some("high"), None, 4096);
    assert_eq!(params["reasoning"], object! {effort:"high"});
    assert!(!params.has_key("reasoning_effort"));
}

#[test]
fn uses_configurable_chat_template_boolean_thinking_kwargs() {
    let model = object! {
        id:"deepseek-ai/DeepSeek-V3.1",name:"DeepSeek V3.1 via vLLM",
        api:"openai-completions",provider:"local-vllm",baseUrl:"http://localhost:8000/v1",
        reasoning:true,input:["text"],cost:{input:0,output:0,cacheRead:0,cacheWrite:0},
        contextWindow:128000,maxTokens:8192,
        compat:{
            thinkingFormat:"chat-template",supportsReasoningEffort:false,
            chatTemplateKwargs:{thinking:{"$var":"thinking.enabled"}}
        }
    };
    for (reasoning, expected) in [(Some("high"), true), (None, false)] {
        let params = payload(&model, &user("Hi"), &no_tools(), reasoning, None, 4096);
        assert_eq!(params["chat_template_kwargs"], object! {thinking:expected});
        assert!(!params.has_key("thinking"));
        assert!(!params.has_key("reasoning_effort"));
    }
}

#[test]
fn uses_qwen_chat_template_thinking_kwargs() {
    let model = object! {
        id:"Qwen/Qwen3-Coder",name:"Qwen3 Coder via vLLM",
        api:"openai-completions",provider:"local-vllm",baseUrl:"http://localhost:8000/v1",
        reasoning:true,input:["text"],cost:{input:0,output:0,cacheRead:0,cacheWrite:0},
        contextWindow:128000,maxTokens:8192,
        compat:{thinkingFormat:"qwen-chat-template",supportsReasoningEffort:false}
    };
    for (reasoning, expected) in [(Some("high"), true), (None, false)] {
        let params = payload(&model, &user("Hi"), &no_tools(), reasoning, None, 4096);
        assert_eq!(
            params["chat_template_kwargs"],
            object! {enable_thinking:expected,preserve_thinking:true}
        );
        assert!(!params.has_key("reasoning_effort"));
    }
}

#[test]
fn uses_configurable_chat_template_effort_kwargs_with_static_kwargs() {
    let model = object! {
        id:"unsloth/gpt-oss-120b-GGUF",name:"GPT OSS via vLLM",
        api:"openai-completions",provider:"local-vllm",baseUrl:"http://localhost:8000/v1",
        reasoning:true,input:["text"],cost:{input:0,output:0,cacheRead:0,cacheWrite:0},
        contextWindow:128000,maxTokens:8192,
        thinkingLevelMap:{xhigh:"max"},
        compat:{
            thinkingFormat:"chat-template",supportsReasoningEffort:false,
            chatTemplateKwargs:{
                preserve_thinking:true,
                reasoning_effort:{"$var":"thinking.effort",omitWhenOff:true}
            }
        }
    };
    let params = payload(&model, &user("Hi"), &no_tools(), Some("xhigh"), None, 4096);
    assert_eq!(
        params["chat_template_kwargs"],
        object! {preserve_thinking:true,reasoning_effort:"max"}
    );
    assert!(!params.has_key("reasoning_effort"));
}

#[test]
fn uses_ant_ling_compatibility_metadata() {
    let model = builtin("ant-ling", "Ring-2.6-1T");
    assert_eq!(model["compat"]["supportsStore"], false);
    assert_eq!(model["compat"]["supportsDeveloperRole"], false);
    assert_eq!(model["compat"]["supportsReasoningEffort"], false);
    assert_eq!(model["compat"]["maxTokensField"], "max_tokens");
    assert_eq!(model["compat"]["thinkingFormat"], "ant-ling");
    assert_eq!(model["compat"]["supportsLongCacheRetention"], false);
    assert_eq!(model["compat"]["supportsStrictMode"], true);
    assert!(!model["compat"].has_key("requiresReasoningContentOnAssistantMessages"));

    let connection = Connection::for_upstream_test(model.clone(), "high", None);
    let (messages, _) = wire_context(&system_user("Follow instructions."), &model).unwrap();
    let params = openai_request(
        &connection,
        &messages,
        &no_tools(),
        &RequestOptions {
            message_start: None,
            observer: None,
            output_limit: 123,
            block_images: false,
            cache_retention: Some("long"),
            cache_session: Some("ant-ling-session"),
            sdk_hooks: None,
            request_metadata: None,
        },
        &Default::default(),
    )
    .unwrap();
    assert_eq!(params["max_tokens"], 123);
    assert!(!params.has_key("max_completion_tokens"));
    assert_eq!(params["messages"][0]["role"], "system");
    assert_eq!(params["reasoning"], object! {effort:"high"});
    assert!(!params.has_key("reasoning_effort"));
    assert!(!params.has_key("store"));
    assert!(!params.has_key("prompt_cache_key"));
    assert!(!params.has_key("prompt_cache_retention"));
}

#[test]
fn omits_ant_ling_reasoning_for_unmapped_direct_reasoning_efforts_and_non_reasoning_models() {
    let ring = builtin("ant-ling", "Ring-2.6-1T");
    let params = payload_at_level(&ring, &user("Hi"), &no_tools(), "medium", None, 4096);
    assert!(!params.has_key("reasoning"));

    let ling = builtin("ant-ling", "Ling-2.6-flash");
    let params = payload(&ling, &user("Hi"), &no_tools(), Some("high"), None, 4096);
    assert!(!params.has_key("reasoning"));
}
