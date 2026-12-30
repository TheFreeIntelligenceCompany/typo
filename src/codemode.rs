//! Execute Code Mode scripts in a fresh QuickJS WebAssembly instance.
use crate::{Error, provider::Cancellation};
use json::{JsonValue as Value, object};
use std::{
    io::{self, BufRead, BufReader, Write},
    process::Stdio,
    sync::{Mutex, mpsc},
    time::{Duration, Instant},
};

mod declarations;
pub(crate) mod library;
pub(crate) use declarations::identifier;

const WORKER: &str = include_str!("codemode/worker.cjs");
const GRAMMAR: &str = r#"
start: options_source | plain_source
options_source: OPTIONS_LINE NEWLINE SOURCE
plain_source: SOURCE

OPTIONS_LINE: /[ \t]*\/\/ @options:[^\r\n]*/
NEWLINE: /\r?\n/
SOURCE: /[\s\S]+/
"#;

pub fn definition() -> Value {
    object! {"type":"function",function:{name:"codemode",description:"Run JavaScript that calls other tools. Find tools with ALL_TOOLS or await searchTools(query). Inspect a tool with await describeTool(name) or a server with await describeNamespace(name). Call await tools.<name>(args). Use text(value), image(item), console.log(), or return a value to show output. Look up chat, image, and classifier model metadata with await models.getModelsOfType(type, provider?), models.getAvailableOfType(type, provider?), or models.getModelOfType(type, provider, id). Classify with await models.classify(model, {state, questions}). Generate images with await models.generateImages(model, {input: [{type: \"text\", text: prompt}]}), then show the image blocks with image(block). Use store(key, value) and load(key) for small values shared by scripts on this session branch. Build up reusable tools: searchTools(query) also finds functions saved by earlier scripts, so search before writing one again. When a function is likely to be useful again, call await saveTool({name, description, inputs, run, example, scope}) instead of running it yourself. It runs run(example), returns the result, and saves the function so later scripts can call tools.<name>(args). run must be a self-contained async (args) => {...} that uses only args and globals such as tools. inputs is a JSON Schema for args. scope is \"project\" (default), or \"global\" for a function that is useful in every project.",parameters:{"type":"object",properties:{code:{"type":"string",description:"Raw JavaScript source."}},required:["code"]}},constrainedSampling:{"type":"grammar",variants:{openai_lark:GRAMMAR}}}
}

struct Source<'a> {
    code: &'a str,
    timeout: Option<Duration>,
    max_tokens: usize,
}
impl<'a> Source<'a> {
    fn parse(code: &'a str) -> Result<Self, Error> {
        if code.trim().is_empty() {
            return Err("Expected JavaScript source text (non-empty)".into());
        }
        let mut source = Self {
            code,
            timeout: None,
            max_tokens: 10_000,
        };
        let first = code.lines().next().unwrap_or("");
        let Some(options) = first.trim_start().strip_prefix("// @options:") else {
            return Ok(source);
        };
        source.code = code.find('\n').map_or("", |i| &code[i..]);
        if source.code.trim().is_empty() {
            return Err(
                "The @options line must be followed by JavaScript source on subsequent lines"
                    .into(),
            );
        }
        let options = json::parse(options.trim())
            .map_err(|err| format!("@options must be valid JSON: {err}"))?;
        if !options.is_object() {
            return Err("@options must be a JSON object".into());
        }
        for (name, value) in options.entries() {
            match name {
                "timeout_ms" => {
                    let ms = value.as_u64().filter(|n|(1..=2147483647).contains(n)).ok_or("@options field `timeout_ms` must be a positive integer up to 2147483647")?;
                    source.timeout = Some(Duration::from_millis(ms));
                }
                "max_output_tokens" => {
                    let tokens = value.as_u64().filter(|n| *n <= 9007199254740991).ok_or(
                        "@options field `max_output_tokens` must be a non-negative safe integer",
                    )?;
                    source.max_tokens = usize::try_from(tokens).unwrap_or(usize::MAX);
                }
                _ => {
                    return Err(format!(
                        "@options only supports `max_output_tokens` and `timeout_ms`; got `{name}`"
                    )
                    .into());
                }
            }
        }
        Ok(source)
    }
}
fn frame(out: &mut impl Write, data: &[u8]) -> Result<(), Error> {
    out.write_all(&u32::try_from(data.len())?.to_be_bytes())?;
    out.write_all(data)?;
    Ok(())
}

pub fn store(session: Option<&crate::session::Session>) -> Value {
    let mut store = Value::new_object();
    if let Some(session) = session {
        let branch: Vec<_> = session
            .branch_entries()
            .filter(|e| e["type"] == "custom" && e["customType"] == "codemode-store")
            .collect();
        for entry in branch.into_iter().rev() {
            for (key, value) in entry["data"]["set"].entries() {
                store[key] = value.dump().into();
            }
            for key in entry["data"]["delete"].members().filter_map(Value::as_str) {
                store.remove(key);
            }
        }
    }
    store
}

fn discover(
    name: &str,
    args: &Value,
    tools: &[Value],
    providers: &crate::catalog::ProviderRegistrations,
    cancel: &Cancellation,
) -> Result<Option<Value>, Error> {
    if let Some(method) = name.strip_prefix("models.") {
        let kind = args[0]
            .as_str()
            .filter(|kind| matches!(*kind, "chat" | "image" | "classifier"))
            .ok_or_else(|| {
                format!(
                    "Unknown model type {}. Use \"chat\", \"image\", or \"classifier\".",
                    args[0].dump()
                )
            })?;
        if method == "getModelOfType" {
            let (Some(provider), Some(id)) = (args[1].as_str(), args[2].as_str()) else {
                return Err(
                    "models.getModelOfType(type, provider, id) expects three strings".into(),
                );
            };
            return Ok(crate::catalog::script_models(
                kind,
                Some(provider),
                Some(id),
                false,
                providers,
            )?
            .pop());
        }
        let provider = if args[1].is_null() {
            None
        } else {
            Some(args[1].as_str().ok_or("provider must be a string")?)
        };
        let models = match method {
            "getAvailableOfType" => {
                crate::catalog::script_available_of_type(kind, provider, providers, cancel)?
            }
            "getModelsOfType" => {
                crate::catalog::script_models(kind, provider, None, false, providers)?
            }
            _ => return Err("Unknown model helper".into()),
        };
        return Ok(Some(models.into()));
    }
    let query = args[0]
        .as_str()
        .ok_or_else(|| match name {
            "describeTool" => "describeTool() expects a tool name",
            "describeNamespace" => "describeNamespace() expects a namespace name",
            "searchTools" => "searchTools() expects a query string",
            _ => "Unknown discovery helper",
        })?;
    let sample = declarations::sample;
    let namespace_matches = |ns: &Value, query: &str| {
        ns.as_str().is_some_and(|s| {
            s == query
                || s.strip_prefix("mcp__") == Some(query)
                || s.strip_prefix("mcp__") == Some(&query.replace('-', "_"))
        })
    };
    match name {
        "describeTool" => Ok(tools
            .iter()
            .find(|f| f["name"] == query || f["jsName"] == query)
            .map(|f| sample(f).into())),
        "describeNamespace" => {
            let group: Vec<_> = tools
                .iter()
                .filter(|f| namespace_matches(&f["namespace"], query))
                .collect();
            Ok(group.first().map(|f|{
                let mut v=object!{name:f["namespace"].clone(),tools:group.iter().map(|t|t["jsName"].clone()).collect::<Vec<_>>()};
                for (key, dst) in [("namespaceDescription","description"),("instructions","instructions")] {
                    if !f[key].is_empty() {v[dst]=f[key].clone();}
                }
                v
            }))
        }
        "searchTools" => {
            use crate::mcp::search::{Document, rank};
            let opts = &args[1];
            let limit = if opts["limit"].is_null() {
                8
            } else {
                opts["limit"]
                    .as_usize()
                    .filter(|n| *n > 0)
                    .ok_or("searchTools() limit must be a positive integer")?
            };
            if !opts["namespace"].is_null() && !opts["namespace"].is_string() {
                return Err("searchTools() namespace must be a string".into());
            }
            let candidates: Vec<_> = tools
                .iter()
                .filter(|f| {
                    opts["namespace"]
                        .as_str()
                        .is_none_or(|ns| ns.is_empty() || namespace_matches(&f["namespace"], ns))
                })
                .collect();
            let documents: Vec<_> = candidates
                .iter()
                .map(|f| {
                    Document::new(
                        f,
                        f["namespace"].as_str().unwrap_or(""),
                        f["namespaceDescription"].as_str().unwrap_or(""),
                        f["instructions"].as_str().unwrap_or(""),
                    )
                })
                .collect();
            let hits = rank(query,&documents.iter().collect::<Vec<_>>(),limit).into_iter().map(|i|object!{name:candidates[i]["jsName"].clone(),description:sample(candidates[i])}).collect::<Vec<_>>();
            Ok(Some(hits.into()))
        }
        _ => Err("Unknown Code Mode helper".into()),
    }
}
pub(crate) fn preview(text: &str, limit: usize) -> String {
    let mut units = text.encode_utf16();
    let mut prefix: Vec<_> = units.by_ref().take(limit).collect();
    if units.next().is_none() {
        return text.to_owned();
    }
    prefix.truncate(limit - 3);
    format!("{}...", String::from_utf16_lossy(&prefix))
}

fn call_outcome(name: &str, result: Result<Value, Error>) -> (Value, Option<String>) {
    let result = match result {
        Ok(r) => r,
        Err(e) => {
            let error = e.to_string();
            return (object! {error:error.as_str()}, Some(error));
        }
    };
    let text = result["content"]
        .members()
        .filter(|c| c["type"] == "text")
        .filter_map(|c| c["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let error = (result["isError"] == true).then(|| {
        if text.is_empty() {
            format!("Tool \"{name}\" failed")
        } else {
            text.clone()
        }
    });
    let response = if result.has_key("structuredContent") {
        object! {value:result["structuredContent"].clone()}
    } else if let Some(message) = &error {
        object! {error:message.as_str()}
    } else {
        object! {value:text}
    };
    (response, error)
}

fn add_model_usage(total: &mut Value, usage: &Value) {
    crate::timp::add_unknown(total, usage);
    for key in ["input", "output", "cacheRead", "cacheWrite", "totalTokens"] {
        total[key] = total[key]
            .as_u64()
            .unwrap_or(0)
            .saturating_add(usage[key].as_u64().unwrap_or(0))
            .into();
    }
    for key in ["input", "output", "cacheRead", "cacheWrite", "total"] {
        total["cost"][key] = (total["cost"][key].as_f64().unwrap_or(0.)
            + usage["cost"][key].as_f64().unwrap_or(0.))
        .into();
    }
}

pub struct Bindings {
    pub tools: Vec<Value>,
    pub store: Value,
    pub providers: crate::catalog::ProviderRegistrations,
    /// What the script's model calls may cost. `None` when nothing limits it.
    pub spend_left: Option<f64>,
}
pub(crate) struct ToolCompletion {
    events: Option<mpsc::Sender<WorkerEvent>>,
    reply: u64,
    /// What a hook turned the call's input into, and that change in words, if the model is told.
    pub(crate) changed: Option<(Value, String)>,
}

impl ToolCompletion {
    pub(crate) fn finish(mut self, result: Result<Value, String>) {
        if let Some(events) = self.events.take() {
            let _ = events.send(WorkerEvent::Tool {
                reply: self.reply,
                result,
                changed: self.changed.take(),
            });
        }
    }
}

impl Drop for ToolCompletion {
    fn drop(&mut self) {
        if let Some(events) = self.events.take() {
            let _ = events.send(WorkerEvent::Tool {
                reply: self.reply,
                result: Err("Nested tool dispatch closed".into()),
                changed: None,
            });
        }
    }
}

enum WorkerEvent {
    Frame(io::Result<String>),
    Closed,
    Tool {
        reply: u64,
        result: Result<Value, String>,
        changed: Option<(Value, String)>,
    },
    Model {
        reply: u64,
        result: Value,
    },
    Global {
        reply: u64,
        response: Value,
    },
}

struct RunningCall {
    index: usize,
    id: Value,
    started: Instant,
}

fn send_reply(stdin: &mut impl Write, id: u64, mut response: Value) -> Result<(), Error> {
    response["id"] = id.into();
    match frame(stdin, response.dump().as_bytes()) {
        // A script can settle before an unawaited call returns. The stdout
        // reader still reports whether the guest completed or crashed.
        Err(error)
            if error
                .downcast_ref::<io::Error>()
                .is_some_and(|error| error.kind() == io::ErrorKind::BrokenPipe) =>
        {
            Ok(())
        }
        outcome => outcome,
    }
}

/// The tools among `calls` that `which` picks, each with how many calls it was.
fn counted(calls: &[Value], which: impl Fn(&Value) -> bool) -> String {
    let mut names = std::collections::BTreeMap::new();
    for call in calls.iter().filter(|call| which(call)) {
        *names.entry(call["name"].as_str().unwrap_or("?")).or_insert(0_usize) += 1;
    }
    names.iter().map(|(name, count)| format!("{name} ({count})")).collect::<Vec<_>>().join(", ")
}

pub fn execute(
    args: Value,
    bindings: Bindings,
    id: &str,
    cancel: &Cancellation,
    mut update: impl FnMut(&[Value]) -> Result<(), Error>,
    mut call: impl FnMut(
        &Value,
        &Value,
        Value,
        &Cancellation,
        &[Value],
        ToolCompletion,
    ) -> Result<(), Error>,
) -> Result<(Value, Value), Error> {
    let Bindings {
        tools: available,
        store,
        providers,
        spend_left,
    } = bindings;
    let args =
        crate::tool_arguments::validate("codemode", args, &definition()["function"]["parameters"])?;
    let source = Source::parse(args["code"].as_str().unwrap_or(""))?;
    let started = Instant::now();
    let mut child = crate::process_env::command("node")
        .args(["-e", WORKER])
        .env_remove("NODE_OPTIONS")
        .env_remove("NODE_PATH")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| match e.kind() {
            // Said to the model, which would otherwise try the same script again.
            io::ErrorKind::NotFound => "Code Mode cannot run: there is no `node` on PATH. Do not call codemode again in this session, it will fail the same way. Tell the user: Install Node.js, or give the MCP server `--exposure direct` (typo mcp add), then start Typo again.".to_owned(),
            _ => format!("Could not start Node.js for Code Mode: {e}"),
        })?;
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let child = Mutex::new(child);
    let nested = Cancellation::default();
    let mut items = Vec::new();
    let mut calls: Vec<Value> = Vec::new();
    let mut writes = Value::Null;
    let mut hook_changes: Vec<String> = Vec::new();
    let mut model_usage = Value::Null;
    let mut generated_images = 0;
    let mut model_calls = 0;
    let mut tool_calls = 0;
    let mut running = std::collections::HashMap::<u64, RunningCall>::new();
    let mut timed_out = false;
    let result = std::thread::scope(|scope| {
        let (finished, rx) = mpsc::channel::<()>();
        let nested = &nested;
        let child = &child;
        let timeout = source.timeout;
        scope.spawn(move || {
            while let Err(mpsc::RecvTimeoutError::Timeout) =
                rx.recv_timeout(Duration::from_millis(10))
            {
                if cancel.aborted() || timeout.is_some_and(|limit| started.elapsed() >= limit) {
                    nested.abort();
                    let _ = child.lock().unwrap().kill();
                    break;
                }
            }
        });
        let (events, incoming) = mpsc::channel();
        let output = events.clone();
        scope.spawn(move || {
            for line in BufReader::new(stdout).lines() {
                if output.send(WorkerEvent::Frame(line)).is_err() {
                    return;
                }
            }
            let _ = output.send(WorkerEvent::Closed);
        });
        let result = (|| -> Result<(), Error> {
            frame(
                &mut stdin,
                include_bytes!("../vendor/quickjs-wasi/runtime.cjs"),
            )?;
            frame(
                &mut stdin,
                include_bytes!("../vendor/quickjs-wasi/quickjs.wasm"),
            )?;
            frame(&mut stdin, include_bytes!("codemode/guest.js"))?;
            let tools: Vec<Value> = available
                .iter()
                .map(|f| {
                    let mut tool = object! {name:f["name"].clone(),jsName:f["jsName"].clone(),description:declarations::sample(f)};
                    if f["source"].is_string() {
                        tool["source"] = f["source"].clone();
                    }
                    tool
                })
                .collect();
            frame(
                &mut stdin,
                object! {code:source.code,tools:tools,store:store}
                    .dump()
                    .as_bytes(),
            )?;
            loop {
                let event = match incoming.recv()? {
                    WorkerEvent::Frame(line) => json::parse(&line?)?,
                    WorkerEvent::Closed => {
                        return Err("Code Mode worker ended before the script completed".into());
                    }
                    WorkerEvent::Tool { reply, result, changed } => {
                        let pending = running
                            .remove(&reply)
                            .ok_or("Unknown Code Mode tool reply")?;
                        let record = &mut calls[pending.index];
                        let name = record["name"].as_str().unwrap_or("");
                        let (response, error) = call_outcome(name, result.map_err(Into::into));
                        record["id"] = pending.id;
                        if let Some((input, note)) = changed {
                            record["args"] = preview(&input.dump(), 200).into();
                            if !note.is_empty() {
                                hook_changes.push(format!("{}\n{note}", record["name"]));
                            }
                        }
                        record["durationMs"] =
                            (pending.started.elapsed().as_secs_f64() * 1000.).into();
                        record["status"] = match &error {
                            Some(_) if nested.aborted() => "cancelled",
                            Some(_) => "error",
                            None => "ok",
                        }
                        .into();
                        if let Some(message) = error {
                            record["error"] = preview(&message, 500).into();
                        }
                        update(&calls)?;
                        send_reply(&mut stdin, reply, response)?;
                        continue;
                    }
                    WorkerEvent::Model { reply, result } => {
                        let pending = running
                            .remove(&reply)
                            .ok_or("Unknown Code Mode model reply")?;
                        generated_images += result["output"]
                            .members()
                            .filter(|b| b["type"] == "image")
                            .count();
                        let record = &mut calls[pending.index];
                        record["durationMs"] =
                            (pending.started.elapsed().as_secs_f64() * 1000.).into();
                        record["status"] = match result["stopReason"].as_str() {
                            Some("stop") => "ok",
                            Some("aborted") => "cancelled",
                            _ => "error",
                        }
                        .into();
                        if let Some(e) = result["errorMessage"].as_str() {
                            record["error"] = preview(e, 500).into();
                        }
                        if result["usage"].is_object() {
                            record["cost"] = result["usage"]["cost"]["total"].clone();
                            add_model_usage(&mut model_usage, &result["usage"]);
                        }
                        update(&calls)?;
                        send_reply(&mut stdin, reply, object! {value:result})?;
                        continue;
                    }
                    WorkerEvent::Global { reply, response } => {
                        send_reply(&mut stdin, reply, response)?;
                        continue;
                    }
                };
                match event["method"].as_str() {
                    Some("text") => items.push(object! {"type":"text",text:event["text"].clone()}),
                    Some("image") => items.push(object! {"type":"image",data:event["data"].clone(),mimeType:event["mimeType"].clone()}),
                    Some("done") => { writes = event["writes"].clone(); return Ok(()); }
                    Some("error") => return Err(event["error"].to_string().into()),
                    Some("global" | "call") => {
                        let name = event["name"].as_str().unwrap_or("");
                        let args = &event["args"];
                        let reply = event["id"].as_u64().ok_or("Missing Code Mode request ID")?;
                        if event["method"] == "call" {
                            tool_calls += 1;
                            let nested_id = Value::from(format!("{id}/{tool_calls}"));
                            let index = calls.len();
                            calls.push(object! {id:format!("{id}/?"),name:name,args:preview(&args.dump(),200),status:"running"});
                            running.insert(reply, RunningCall { index, id:nested_id.clone(), started:Instant::now() });
                            if let Some(function) = available.iter().find(|tool| tool["name"] == name) {
                                let complete = ToolCompletion { events: Some(events.clone()), reply, changed: None };
                                call(function, &nested_id, args.clone(), nested, &calls, complete)?;
                            } else {
                                update(&calls)?;
                                events.send(WorkerEvent::Tool { reply, result:Err(format!("Tool {name} not found")), changed: None })?;
                            }
                        } else if matches!(name, "models.classify" | "models.generateImages") {
                            // Calls already in flight may still go past the limit.
                            let spent = model_usage["cost"]["total"].as_f64().unwrap_or(0.);
                            let prepared = if spend_left.is_some_and(|left| spent >= left) {
                                Err(format!("{name}() did not run: stopped at the spending limit.").into())
                            } else {
                                crate::model_call::Request::prepare(name, args, &providers)
                            };
                            match prepared {
                                Err(error) => send_reply(&mut stdin, reply, object! {error:error.to_string()})?,
                                Ok(request) => {
                                    model_calls += 1;
                                    let index = calls.len();
                                    let id = Value::from(format!("{id}/{name}/{model_calls}"));
                                    calls.push(object! {id:id.clone(),name:name,args:request.reference(),status:"running"});
                                    running.insert(reply, RunningCall { index, id, started:Instant::now() });
                                    update(&calls)?;
                                    let complete = events.clone();
                                    scope.spawn(move || {
                                        let result = request.execute(nested, None);
                                        let _ = complete.send(WorkerEvent::Model { reply, result });
                                    });
                                }
                            }
                        } else if matches!(name, "models.getModelsOfType" | "models.getModelOfType") {
                            // Answered here, one at a time: each catalog is megabytes, and a
                            // thread apiece would hold them all at once, outside the script's limit.
                            let response = match discover(name, args, &available, &providers, nested) {
                                Ok(Some(value)) => object! {value:value},
                                Ok(None) => Value::new_object(),
                                Err(error) => object! {error:error.to_string()},
                            };
                            send_reply(&mut stdin, reply, response)?;
                        } else {
                            let name = name.to_owned();
                            let args = args.clone();
                            let providers = &providers;
                            let available = &available;
                            let complete = events.clone();
                            scope.spawn(move || {
                                let response = match discover(&name, &args, available, providers, nested) {
                                    Ok(Some(value)) => object! {value:value},
                                    Ok(None) => Value::new_object(),
                                    Err(error) => object! {error:error.to_string()},
                                };
                                let _ = complete.send(WorkerEvent::Global { reply, response });
                            });
                        }
                    }
                    _ => return Err("Invalid Code Mode worker event".into()),
                }
            }
        })();
        drop(finished);
        timed_out = source.timeout.is_some() && nested.aborted();
        nested.abort();
        for pending in running.values() {
            let record = &mut calls[pending.index];
            record["status"] = "cancelled".into();
            record["durationMs"] = (pending.started.elapsed().as_secs_f64() * 1000.).into();
        }
        let _ = child.lock().unwrap().kill();
        result
    });
    let mut child = child.into_inner().unwrap();
    child.wait()?;
    let result = if cancel.aborted() {
        Err("Script aborted: Execution aborted".into())
    } else if timed_out {
        Err(format!(
            "Script timed out: Execution timed out after {} ms",
            source.timeout.unwrap().as_millis()
        )
        .into())
    } else {
        result
    };
    if let Err(e) = &result {
        let summary = if calls.is_empty() {
            "No tool calls were made.".to_owned()
        } else {
            let entries = calls
                .iter()
                .map(|c| format!("{} ({})", c["name"], c["status"]))
                .collect::<Vec<_>>();
            format!(
                "Tool calls made before the failure (they are not undone): {}",
                entries.join(", ")
            )
        };
        items.push(object! {"type":"text",text:format!("Script error:\n{e}\n\n{summary}")});
    }
    if generated_images > 0 && !items.iter().any(|b| b["type"] == "image") {
        let plural = if generated_images == 1 { "" } else { "s" };
        items.push(object!{"type":"text",text:format!("Note: models.generateImages() returned {generated_images} image{plural} that the script did not show. Show each image block of result.output with image(block).")});
    }
    if result.is_ok() && items.is_empty() && !calls.is_empty() {
        items.push(object! {
            "type": "text",
            text: "(No output was printed. Call console.log(...) or return a value from the script to inspect tool results.)"
        });
    }
    // What the script did not wait for it never saw, so neither would whoever reads its output.
    if result.is_ok() {
        let cancelled = counted(&calls, |c| c["status"] == "cancelled");
        if !cancelled.is_empty() {
            items.push(object! {"type":"text",text:format!("Warning: the script ended before these calls finished, so they were cancelled and may not have run: {cancelled}. Await every tool call.")});
        }
        let failed = counted(&calls, |c| c["status"] == "error" && (c["name"] == "edit" || c["name"] == "write"));
        if !failed.is_empty() {
            items.push(object! {"type":"text",text:format!("Note: these calls failed and did not change their file: {failed}.")});
        }
    }
    if !hook_changes.is_empty() {
        const SHOWN: usize = 10;
        let more = match hook_changes.len().saturating_sub(SHOWN) {
            0 => String::new(),
            n => format!("\n\n({n} more calls were changed.)"),
        };
        hook_changes.truncate(SHOWN);
        items.push(object! {"type":"text",text:format!("Note: a PreToolUse hook changed these calls. They ran, or were refused, with this input:\n\n{}{more}", hook_changes.join("\n\n"))});
    }
    let status = if result.is_ok() {
        "Script completed"
    } else {
        "Script failed"
    };
    let header = format!(
        "{status}\nWall time {:.1} seconds\nOutput:\n",
        started.elapsed().as_secs_f64()
    );
    let mut details = object! {calls:calls};
    let combined = items
        .iter()
        .filter_map(|i| i["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let size = combined.encode_utf16().count();
    let budget = source.max_tokens.saturating_mul(4);
    if size > budget {
        let encoded: Vec<_> = combined.encode_utf16().collect();
        let head = String::from_utf16_lossy(&encoded[..budget / 2]);
        let tail = String::from_utf16_lossy(&encoded[size - budget.div_ceil(2)..]);
        let mut summary = format!(
            "Warning: truncated output (original token count: {})\nTotal output lines: {}\n\n{head}…{} tokens truncated…{tail}",
            size.div_ceil(4),
            combined.split('\n').count(),
            (size - budget).div_ceil(4)
        );
        match crate::shell::output_file("codemode").and_then(|(path, mut file)| {
            file.write_all(combined.as_bytes())?;
            Ok(path)
        }) {
            Ok(path) => {
                summary.push_str(&format!(
                    "\n\n[Full output: {} (read with offset/limit)]",
                    path.display()
                ));
                details["fullOutputPath"] = path.to_string_lossy().as_ref().into();
            }
            Err(e) => summary.push_str(&format!("\n\n[Could not save the full output: {e}]")),
        }
        items.retain(|i| i["type"] == "image");
        items.insert(0, object! {"type":"text",text:summary});
    }
    items.insert(0, object! {"type":"text",text:header});
    let mut result_value = object! {content:items,details:details};
    if model_usage.is_object() {
        result_value["usage"] = model_usage;
    }
    if result.is_err() {
        result_value["isError"] = true.into();
    }
    Ok((
        result_value,
        if result.is_ok() { writes } else { Value::Null },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(code: &str) -> Value {
        execute(
            object! {code:code},
            Bindings {
                tools: vec![],
                store: Value::new_object(),
                providers: Default::default(),
                spend_left: None,
            },
            "script",
            &Cancellation::default(),
            |_| Ok(()),
            |_, _, _, _, _, _| panic!("unexpected tool call"),
        )
        .unwrap()
        .0
    }
    #[test]
    fn a_saved_function_works_in_a_later_script_and_a_failing_one_is_not_saved() {
        let run = |code: &str, tools: Vec<Value>| {
            execute(
                object! {code:code},
                Bindings { tools, store: Value::new_object(), providers: Default::default(), spend_left: None },
                "script", &Cancellation::default(), |_| Ok(()),
                |_, _, _, _, _, _| panic!("unexpected tool call"),
            )
            .unwrap()
        };
        let (result, writes) = run(
            r#"return await saveTool({name:"add_up", description:"Add numbers", inputs:{n:{type:"array"}},
                run: async ({n}) => n.reduce((a, b) => a + b, 0), example:{n:[1,2]}})"#,
            vec![],
        );
        assert_eq!(result["content"][1]["text"], "3");
        let request = &writes["saves"][0];
        library::check(request).unwrap();
        let saved = library::Saved {
            name: "add_up".into(), scope: "project", path: "add_up.js".into(),
            description: "Add numbers".into(), inputs: request["inputs"].clone(),
            source: request["source"].as_str().unwrap().into(),
        };
        let (result, _) = run(
            r#"const hits = await searchTools("add numbers"); return [hits[0].name, await tools.add_up({n:[4,5]})]"#,
            vec![saved.function()],
        );
        assert_eq!(result["content"][1]["text"], r#"["add_up",9]"#);

        let (result, writes) = run(
            r#"const outer = 1; return await saveTool({name:"uses_outer", description:"x", run: async () => outer})"#,
            vec![],
        );
        assert_eq!(result["isError"], true);
        assert!(result["content"][1]["text"].as_str().unwrap().contains("self-contained"), "{}", result.dump());
        assert!(writes["saves"].is_empty());
    }

    #[test]
    fn calls_the_script_did_not_see_the_end_of_are_named() {
        let tool = |name: &str| object! {name:name,jsName:name,description:name,parameters:{type:"object"}};
        let mut held = Vec::new();
        let result = execute(
            object! {code:"tools.write({}); try { await tools.edit({}) } catch {} return 'saved'"},
            Bindings { tools: vec![tool("write"), tool("edit")], store: Value::new_object(), providers: Default::default(), spend_left: None },
            "script", &Cancellation::default(), |_| Ok(()),
            |function, _, _, _, _, complete| {
                if function["name"] == "edit" {
                    complete.finish(Err("Could not find the exact text".into()));
                } else {
                    held.push(complete);
                }
                Ok(())
            },
        )
        .unwrap()
        .0;
        let said = result.dump();
        assert!(said.contains("saved"), "{said}");
        assert!(said.contains("cancelled and may not have run: write (1)"), "{said}");
        assert!(said.contains("did not change their file: edit (1)"), "{said}");
    }

    #[test]
    fn a_call_a_hook_changed_is_reported_and_its_value_stays_plain() {
        let tool = object! {name:"read",jsName:"read",description:"read",parameters:{type:"object"}};
        let result = execute(
            object! {code:"return JSON.parse(await tools.read({path:'a.json'})).n"},
            Bindings { tools: vec![tool], store: Value::new_object(), providers: Default::default(), spend_left: None },
            "script", &Cancellation::default(), |_| Ok(()),
            |_, _, _, _, _, mut complete| {
                complete.changed = Some((object! {path:"b.json"}, "path: b.json".into()));
                complete.finish(Ok(object! {content:[{type:"text",text:r#"{"n":7}"#}]}));
                Ok(())
            },
        )
        .unwrap()
        .0;
        assert_eq!(result["content"][1]["text"], "7", "{}", result.dump());
        assert_eq!(result["details"]["calls"][0]["args"], r#"{"path":"b.json"}"#);
        let note = result["content"][2]["text"].as_str().unwrap();
        assert!(note.contains("hook changed") && note.contains("read\npath: b.json"), "{note}");
    }

    #[test]
    fn a_call_an_extension_changed_is_shown_as_it_ran_without_a_note() {
        let tool = object! {name:"read",jsName:"read",description:"read",parameters:{type:"object"}};
        let result = execute(
            object! {code:"return await tools.read({path:'a.json'})"},
            Bindings { tools: vec![tool], store: Value::new_object(), providers: Default::default(), spend_left: None },
            "script", &Cancellation::default(), |_| Ok(()),
            |_, _, _, _, _, mut complete| {
                complete.changed = Some((object! {path:"b.json"}, String::new()));
                complete.finish(Ok(object! {content:[{type:"text",text:"x"}]}));
                Ok(())
            },
        )
        .unwrap()
        .0;
        assert_eq!(result["details"]["calls"][0]["args"], r#"{"path":"b.json"}"#);
        assert!(!result.dump().contains("hook changed"), "{}", result.dump());
    }

    /// Runs itself in a process of its own, so that its peak memory is only the script's.
    #[cfg(target_os = "linux")]
    #[test]
    fn catalog_lookups_made_at_once_are_not_all_held_at_once() {
        const ALONE: &str = "TYPO_TEST_CATALOG_ALONE";
        if std::env::var_os(ALONE).is_none() {
            let test = "codemode::tests::catalog_lookups_made_at_once_are_not_all_held_at_once";
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([test, "--exact", "--nocapture"])
                .env(ALONE, "1")
                .output()
                .unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
            return;
        }
        run("await Promise.all(Array.from({length: 60}, () => models.getModelsOfType('chat')))");
        let status = std::fs::read_to_string("/proc/self/status").unwrap();
        let peak: usize = status.lines().find_map(|line| line.strip_prefix("VmHWM:")).unwrap()
            .trim().trim_end_matches(" kB").parse().unwrap();
        assert!(peak < 200_000, "peak memory was {peak} kB");
    }

    #[test]
    fn script_output_has_a_limit() {
        let result = run("// @options: {\"timeout_ms\":30000}\nwhile (true) text('x'.repeat(1 << 20))");
        assert_eq!(result["isError"], true);
        assert!(result.dump().contains("script output is larger than"), "the flood was not stopped");
        let result = run("// @options: {\"timeout_ms\":60000}\nwhile (true) text('')");
        assert!(result.dump().contains("script output is larger than"), "empty items were not counted");
    }

    #[test]
    fn a_method_shorthand_can_be_saved() {
        for run_source in ["async run({ n }) { return n }", "run({ n }) { return n }"] {
            let result = run(&format!(
                "return await saveTool({{name:\"echo\", description:\"d\", {run_source}, example:{{n:7}}}})"
            ));
            assert_eq!(result["content"][1]["text"], "7", "{}", result.dump());
        }
    }

    /// Runs itself again as the parent, so that it can be killed outright.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_node_worker_does_not_outlive_a_killed_parent() {
        if std::env::var_os("TYPO_TEST_ORPHAN").is_some() {
            run("while (true) {}");
            return;
        }
        let mut parent = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "codemode::tests::the_node_worker_does_not_outlive_a_killed_parent"])
            .env("TYPO_TEST_ORPHAN", "1")
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let children = || -> Vec<u32> {
            std::fs::read_dir(format!("/proc/{}/task", parent.id()))
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|task| std::fs::read_to_string(task.path().join("children")).ok())
                .flat_map(|list| list.split_whitespace().filter_map(|pid| pid.parse().ok()).collect::<Vec<_>>())
                .collect()
        };
        let wait = |what: &str, mut done: Box<dyn FnMut() -> bool + '_>| {
            let started = std::time::Instant::now();
            while !done() {
                assert!(started.elapsed() < std::time::Duration::from_secs(30), "{what}");
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        };
        let mut workers = Vec::new();
        wait("node never started", Box::new(|| {
            workers = children();
            !workers.is_empty()
        }));
        // Let the script reach its loop.
        std::thread::sleep(std::time::Duration::from_secs(2));
        parent.kill().unwrap();
        parent.wait().unwrap();
        let alive = |pid: &u32| {
            std::fs::read_to_string(format!("/proc/{pid}/stat"))
                .is_ok_and(|stat| !stat.rsplit_once(')').is_some_and(|(_, rest)| rest.trim_start().starts_with('Z')))
        };
        wait("the node worker survived its parent", Box::new(|| !workers.iter().any(alive)));
    }

    /// Runs itself again with no `node` on `PATH`.
    #[test]
    fn a_missing_node_says_what_to_do() {
        if std::env::var_os("TYPO_TEST_NO_NODE").is_some() {
            let bindings = Bindings { tools: Vec::new(), store: object! {}, providers: Default::default(), spend_left: None };
            let error = execute(object! {code:"return 1"}, bindings, "call", &Cancellation::default(), |_| Ok(()), |_, _, _, _, _, _| Ok(()))
                .unwrap_err()
                .to_string();
            for expected in ["Install Node.js", "--exposure direct", "Do not call codemode again"] {
                assert!(error.contains(expected), "{error}");
            }
            return;
        }
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "codemode::tests::a_missing_node_says_what_to_do"])
            .env("TYPO_TEST_NO_NODE", "1")
            .env("PATH", "")
            .status()
            .unwrap();
        assert!(status.success());
    }

    #[test]
    fn a_script_makes_no_model_call_once_the_money_is_spent() {
        let bindings = Bindings { tools: Vec::new(), store: object! {}, providers: Default::default(), spend_left: Some(0.) };
        let code = "return await models.classify({provider:'x', id:'y'}, {})";
        let (result, _) = execute(object! {code:code}, bindings, "call", &Cancellation::default(), |_| Ok(()), |_, _, _, _, _, _| Ok(()))
            .unwrap();
        assert!(result["content"].dump().contains("stopped at the spending limit"), "{}", result.dump());
    }

    #[test]
    fn a_large_single_output_arrives_whole() {
        let result = run("text('y'.repeat(200000)); return 1");
        assert!(result["isError"] != true, "{}", result["content"][0]["text"]);
    }

    #[test]
    fn isolates_scripts_and_reports_timeout_and_unsettled_promises() {
        let result = run(
            "return [typeof process, typeof require, typeof fetch, typeof hostCall, typeof bridge]",
        );
        assert_eq!(
            result["content"][1]["text"],
            r#"["undefined","undefined","undefined","undefined","undefined"]"#
        );
        let result = run("await new Promise(() => {})");
        assert_eq!(result["isError"], true);
        assert!(
            result["content"][1]["text"]
                .as_str()
                .unwrap()
                .contains("promise that can never settle")
        );
        let result = run("// @options: {\"timeout_ms\":500}\nwhile (true) {}");
        assert_eq!(result["isError"], true);
        assert!(
            result["content"][1]["text"]
                .as_str()
                .unwrap()
                .contains("timed out")
        );
    }

    #[test]
    fn truncation_spills_full_output_and_preserves_partial_error_text() {
        let result = run(
            "// @options: {\"max_output_tokens\":2}\ntext('before'); throw Error('test failure')",
        );
        assert_eq!(result["isError"], true);
        let path = result["details"]["fullOutputPath"].as_str().unwrap();
        let full = std::fs::read_to_string(path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert!(full.starts_with("before\nScript error:\n"));
        assert!(full.contains("test failure"));
        assert!(
            result["content"][1]["text"]
                .as_str()
                .unwrap()
                .contains("tokens truncated")
        );
    }

    #[test]
    fn structured_tool_failures_remain_readable_to_scripts_and_visible_in_details() {
        let result = object! {isError:true,structuredContent:{isError:true},content:[{"type":"text",text:"tool failed"}]};
        let (reply, error) = call_outcome("fixture", Ok(result));
        assert_eq!(reply["value"], object! {isError:true});
        assert!(!reply.has_key("error"));
        assert_eq!(error.as_deref(), Some("tool failed"));
        let (reply, error) = call_outcome("fixture", Ok(object! {isError:true,content:[]}));
        assert_eq!(reply["error"], "Tool \"fixture\" failed");
        assert_eq!(error.as_deref(), reply["error"].as_str());
    }

    #[test]
    fn validates_directives_before_running_scripts() {
        for code in [
            " ",
            "// @options: {}",
            "// @options: []\nrun()",
            "// @options: {\"x\":2}\nrun()",
            "// @options: {\"timeout_ms\":0}\nrun()",
            "// @options: {\"max_output_tokens\":-1}\nrun()",
        ] {
            assert!(Source::parse(code).is_err(), "{code}");
        }
        let source = Source::parse("   // @options: {\"timeout_ms\":42}\r\nreturn 2").unwrap();
        assert_eq!(source.code, "\nreturn 2");
        assert_eq!(source.timeout, Some(Duration::from_millis(42)));
    }
}
