//! Execute Code Mode scripts in a fresh QuickJS WebAssembly instance.
use crate::{Error, provider::Cancellation};
use json::{JsonValue as Value, object};
use std::{
    io::{BufRead, BufReader, Write},
    process::Stdio,
    sync::{Mutex, mpsc},
    time::{Duration, Instant},
};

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
    object! {"type":"function",function:{name:"codemode",description:"Run JavaScript that calls other tools. Find tools with ALL_TOOLS or await searchTools(query). Inspect a tool with await describeTool(name) or a server with await describeNamespace(name). Call await tools.<name>(args). Use text(value), image(item), console.log(), or return a value to show output. Look up chat, image, and classifier model metadata with await models.getModelsOfType(type, provider?), models.getAvailableOfType(type, provider?), or models.getModelOfType(type, provider, id). Classify with await models.classify(model, {state, questions}). Generate images with await models.generateImages(model, {input: [{type: \"text\", text: prompt}]}), then show the image blocks with image(block). Use store(key, value) and load(key) for small values shared by scripts on this session branch.",parameters:{"type":"object",properties:{code:{"type":"string",description:"Raw JavaScript source."}},required:["code"]}},constrainedSampling:{"type":"grammar",variants:{openai_lark:GRAMMAR}}}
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
        .ok_or_else(|| format!("{name}() expects a string"))?;
    let sample = |f: &Value| {
        format!(
            "{}\n{}({})",
            f["description"],
            f["name"],
            f["parameters"].dump()
        )
    };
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
            .find(|f| f["name"] == query)
            .map(|f| sample(f).into())),
        "describeNamespace" => {
            let group: Vec<_> = tools
                .iter()
                .filter(|f| namespace_matches(&f["namespace"], query))
                .collect();
            Ok(group.first().map(|f|{
                let mut v=object!{name:f["namespace"].clone(),tools:group.iter().map(|t|t["name"].clone()).collect::<Vec<_>>()};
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
}
pub fn execute(
    args: Value,
    bindings: Bindings,
    id: &str,
    cancel: &Cancellation,
    mut update: impl FnMut(&[Value]) -> Result<(), Error>,
    mut call: impl FnMut(&Value, &Value, Value, &Cancellation, &[Value]) -> Result<Value, Error>,
) -> Result<(Value, Value), Error> {
    let Bindings {
        tools: available,
        store,
        providers,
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
        .map_err(|e| format!("Could not start Node.js for Code Mode: {e}"))?;
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let child = Mutex::new(child);
    let nested = Cancellation::default();
    let mut items = Vec::new();
    let mut calls = Vec::new();
    let mut writes = Value::Null;
    let mut model_usage = Value::Null;
    let mut generated_images = 0;
    let mut model_calls = 0;
    let mut tool_calls = 0;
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
            frame(
                &mut stdin,
                object! {code:source.code,tools:available.clone(),store:store}
                    .dump()
                    .as_bytes(),
            )?;
            for line in BufReader::new(stdout).lines() {
                let event = json::parse(&line?)?;
                match event["method"].as_str() {
                    Some("text") => items.push(object!{"type":"text",text:event["text"].clone()}),
                    Some("image") => items.push(object!{"type":"image",data:event["data"].clone(),mimeType:event["mimeType"].clone()}),
                    Some("global") if matches!(event["name"].as_str(),Some("models.classify" | "models.generateImages")) => {
                        let name = event["name"].as_str().unwrap();
                        let response = match crate::model_call::Request::prepare(name,&event["args"], &providers) {
                            Err(e) => object!{error:e.to_string()},
                            Ok(request) => {
                                model_calls += 1;
                                let index = calls.len();
                                calls.push(object!{id:format!("{id}/{name}/{model_calls}"), name:name, args:request.reference(), status:"running"});
                                update(&calls)?;
                                let start = Instant::now();
                                let result = request.execute(nested);
                                generated_images += result["output"].members().filter(|b| b["type"]=="image").count();
                                let record = &mut calls[index];
                                record["durationMs"] = (start.elapsed().as_secs_f64()*1000.).into();
                                record["status"] = match result["stopReason"].as_str() {
                                    Some("stop") => "ok", Some("aborted") => "cancelled", _ => "error"
                                }.into();
                                if let Some(e) = result["errorMessage"].as_str() { record["error"]=preview(e,500).into(); }
                                if result["usage"].is_object() {
                                    record["cost"]=result["usage"]["cost"]["total"].clone();
                                    add_model_usage(&mut model_usage,&result["usage"]);
                                }
                                update(&calls)?;
                                object!{value:result}
                            }
                        };
                        frame(&mut stdin,response.dump().as_bytes())?;
                    }
                    Some("global") => {
                        let response = match discover(event["name"].as_str().unwrap_or(""),&event["args"],&available, &providers, nested) {
                            Ok(Some(v)) => object!{value:v}, Ok(None) => Value::new_object(), Err(e) => object!{error:e.to_string()},
                        };
                        frame(&mut stdin,response.dump().as_bytes())?;
                    }
                    Some("done") => { writes = event["writes"].clone(); return Ok(()); },
                    Some("error") => return Err(event["error"].to_string().into()),
                    Some("call") => {
                        let name = event["name"].as_str().unwrap_or("");
                        let args = &event["args"];
                        let index = calls.len();
                        calls.push(object! {id:format!("{id}/?"),name:name,args:preview(&args.dump(),200),status:"running"});
                        let start = Instant::now();
                        tool_calls += 1;
                        let nested_id = Value::from(format!("{id}/{tool_calls}"));
                        let result = if let Some(function)=available.iter().find(|f| f["name"] == name) {
                            call(function,&nested_id, args.clone(), nested, &calls)
                        } else {
                            update(&calls)?;
                            Err(format!("Tool {name} not found").into())
                        };
                        let (response, error) = call_outcome(name, result);
                        let record = &mut calls[index];
                        record["id"] = nested_id;
                        record["durationMs"] = (start.elapsed().as_secs_f64() * 1000.).into();
                        record["status"] = match &error {
                            Some(_) if nested.aborted() => "cancelled",
                            Some(_) => "error",
                            None => "ok",
                        }.into();
                        if let Some(message) = error { record["error"] = preview(&message,500).into(); }
                        update(&calls)?;
                        frame(&mut stdin,response.dump().as_bytes())?;
                    }
                    _ => return Err("Invalid Code Mode worker event".into()),
                }
            }
            Err("Code Mode worker ended before the script completed".into())
        })();
        drop(finished);
        result
    });
    let mut child = child.into_inner().unwrap();
    let _ = child.kill();
    child.wait()?;
    let result = if cancel.aborted() {
        Err("Script aborted: Execution aborted".into())
    } else if nested.aborted() {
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
            },
            "script",
            &Cancellation::default(),
            |_| Ok(()),
            |_, _, _, _, _| panic!("unexpected tool call"),
        )
        .unwrap()
        .0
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
