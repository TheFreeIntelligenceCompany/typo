//! First-class Decision Models (System-1 Classifiers) for Typo.
//!
//! Exposes configured classifier models (`typesafe/jev`, Cloudflare Workers AI
//! System One, local `llama-cpp-classify`, etc.) across three surfaces:
//! 1. `defaultClassifierModel` setting & automatic discovery (`resolve_model`).
//! 2. Native `classify` agent tool (single object or parallel batch).
//! 3. `typo classify` CLI subcommand reading JSONL/plain lines from stdin and
//!    emitting structured JSONL decisions to stdout so scripts in any language
//!    can iterate over large datasets at System-1 speed.

use crate::{Error, catalog::ProviderRegistrations, model_call::Request, provider::Cancellation};
use json::{JsonValue as Value, array, object};
use std::{
    io::{BufRead, Write},
    process::ExitCode,
    sync::atomic::{AtomicUsize, Ordering},
};

pub(crate) fn is_decision_tool(name: &str) -> bool {
    name == "classify"
}

pub(crate) fn tool_definition() -> Value {
    object! {
        "type": "function",
        function: {
            name: "classify",
            description: "Run a fast System-1 decision/classifier model (e.g. TypeSafe `typesafe/jev` or local `llama-cpp`) on a single JSON `state` or a parallel batch of `items`. Ideal for triaging, scoring, routing, or filtering many items without bloating chat context. For huge datasets (>100 items), pipe JSONL or plain lines through `typo classify --questions '<json>'` from a script.",
            parameters: {
                "type": "object",
                properties: {
                    model: {
                        "type": "string",
                        description: "Optional classifier model `provider/id` (defaults to `defaultClassifierModel` or first available classifier)."
                    },
                    state: {
                        "type": "object",
                        description: "Single structured state object to classify (mutually exclusive with `items`)."
                    },
                    items: {
                        "type": "array",
                        description: "Batch of state objects (or strings, auto-wrapped as `{text}`) to classify in parallel.",
                        items: {}
                    },
                    questions: {
                        "type": "object",
                        description: "Map of question_id -> { type: \"bool\"|\"choice\"|\"score\", instructions: \"...\", criteria?: ... }."
                    },
                    concurrency: {
                        "type": "integer",
                        description: "Parallel worker count for batch classification (default: 4, max: 16)."
                    },
                    timeout_ms: {
                        "type": "integer",
                        description: "Optional per-item timeout in milliseconds."
                    }
                },
                required: ["questions"]
            }
        }
    }
}

/// Normalize ergonomic LLM/CLI question definitions into strict Pi System-1
/// classifier schema (`bool` / `choice` / `score` with required `criteria`).
pub fn normalize_questions(raw: &Value) -> Result<Value, Error> {
    if !raw.is_object() || raw.is_empty() {
        return Err(
            "`questions` must be a non-empty JSON object mapping question IDs to definitions"
                .into(),
        );
    }
    let mut normalized = Value::new_object();
    for (id, q) in raw.entries() {
        if !q.is_object() {
            return Err(format!("questions.{id} must be an object").into());
        }
        let instructions = q["instructions"]
            .as_str()
            .or_else(|| q["question"].as_str())
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| format!("questions.{id}.instructions must be a non-empty string"))?;
        let raw_type = q["type"]
            .as_str()
            .unwrap_or("bool")
            .trim()
            .to_ascii_lowercase();
        let kind = match raw_type.as_str() {
            "bool" | "boolean" | "noul" => "bool",
            "choice" | "enum" | "category" => "choice",
            "score" | "rating" => "score",
            other => {
                return Err(format!(
                    "questions.{id}.type `{other}` must be \"bool\", \"choice\", or \"score\""
                )
                .into());
            }
        };
        let criteria = match kind {
            "bool" => {
                if q["criteria"].is_object()
                    && q["criteria"]["true"].is_string()
                    && q["criteria"]["false"].is_string()
                {
                    q["criteria"].clone()
                } else {
                    object! { "true": "Yes, true", "false": "No, false" }
                }
            }
            "choice" => {
                let mut map = Value::new_object();
                if q["criteria"].is_object() {
                    for (k, v) in q["criteria"].entries() {
                        let k = k.trim();
                        if !k.is_empty()
                            && let Some(desc) = v.as_str().map(str::trim).filter(|s| !s.is_empty())
                        {
                            map[k] = desc.into();
                        }
                    }
                } else if q["criteria"].is_array() {
                    for item in q["criteria"].members() {
                        if let Some(label) = item.as_str().map(str::trim).filter(|s| !s.is_empty())
                        {
                            map[label] = label.into();
                        }
                    }
                } else if q["choices"].is_array() {
                    for item in q["choices"].members() {
                        if let Some(label) = item.as_str().map(str::trim).filter(|s| !s.is_empty())
                        {
                            map[label] = label.into();
                        }
                    }
                }
                if map.is_empty() {
                    return Err(format!(
                        "questions.{id} (choice) requires a non-empty `criteria` object or `choices` string array"
                    )
                    .into());
                }
                map
            }
            "score" => {
                if q["criteria"].is_array() {
                    let mut labels = array![];
                    for item in q["criteria"].members() {
                        if let Some(s) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                            let _ = labels.push(s);
                        }
                    }
                    if labels.is_empty() {
                        return Err(format!(
                            "questions.{id} (score) `criteria` array must contain non-empty string labels"
                        )
                        .into());
                    }
                    labels
                } else if q["criteria"].is_null() {
                    array!["Low", "Medium", "High"]
                } else {
                    return Err(format!(
                        "questions.{id} (score) `criteria` must be an array of string labels"
                    )
                    .into());
                }
            }
            _ => unreachable!(),
        };
        normalized[id] = object! {
            "type": kind,
            instructions: instructions,
            criteria: criteria,
        };
    }
    Ok(normalized)
}

/// Parse `"provider/id"` into `(provider, id)`.
pub fn parse_model_ref(raw: &str) -> Option<(&str, &str)> {
    let trimmed = raw.trim();
    let (provider, id) = trimmed.split_once('/')?;
    if provider.is_empty() || id.is_empty() {
        return None;
    }
    Some((provider, id))
}

/// Resolve the classifier model descriptor from an explicit ref, configured
/// `defaultClassifierModel`, or the first available authenticated classifier.
pub(crate) fn resolve_classifier_model(
    explicit: Option<&str>,
    default_setting: Option<&str>,
    providers: &ProviderRegistrations,
) -> Result<Value, Error> {
    let target = explicit
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| default_setting.map(str::trim).filter(|s| !s.is_empty()));

    if let Some(spec) = target {
        if let Some((prov, id)) = parse_model_ref(spec) {
            if let Some(model) =
                crate::catalog::script_models("classifier", Some(prov), Some(id), false, providers)?
                    .pop()
            {
                return Ok(model);
            }
            return Err(format!(
                "Classifier model `{spec}` not found. Run `typo classify --list` to inspect available classifiers."
            )
            .into());
        }
        // Match by bare model ID across available classifiers
        let all = crate::catalog::script_models("classifier", None, Some(spec), false, providers)?;
        if let Some(model) = all.into_iter().next() {
            return Ok(model);
        }
        return Err(format!(
            "Classifier model `{spec}` not found. Use `provider/id` format (e.g. `typesafe/jev`)."
        )
        .into());
    }

    let available = crate::catalog::script_models("classifier", None, None, true, providers)?;
    if let Some(model) = available.into_iter().next() {
        return Ok(model);
    }
    Err("No classifier/decision model is currently authenticated. Configure `TYPESAFE_API_KEY` (TypeSafe `typesafe/jev`), `CLOUDFLARE_API_KEY`, or a local `llama-cpp` classifier, or set `defaultClassifierModel` in settings.json.".into())
}

pub(crate) fn list_classifiers(
    authenticated_only: bool,
    providers: &ProviderRegistrations,
) -> Result<Vec<Value>, Error> {
    crate::catalog::script_models("classifier", None, None, authenticated_only, providers)
}

/// Classify a single `state` object using `model` and normalized `questions`.
pub(crate) fn classify_one(
    model: &Value,
    state: &Value,
    questions: &Value,
    timeout_ms: Option<u64>,
    providers: &ProviderRegistrations,
    cancel: &Cancellation,
) -> Result<Value, Error> {
    let state_obj = if state.is_object() {
        state.clone()
    } else {
        object! { text: state.clone() }
    };
    let mut opts = Value::new_object();
    if let Some(ms) = timeout_ms {
        opts["timeoutMs"] = ms.into();
    }
    let mut ctx = Value::new_object();
    ctx["state"] = state_obj;
    ctx["questions"] = questions.clone();
    let args = array![
        object! {
            provider: model["provider"].clone(),
            id: model["id"].clone()
        },
        ctx,
        opts
    ];
    let req = Request::prepare("models.classify", &args, providers)?;
    Ok(req.execute(cancel, None))
}

/// Execute parallel batch classification across `items`, preserving input order.
pub(crate) fn classify_batch(
    model: &Value,
    items: &[Value],
    questions: &Value,
    concurrency: usize,
    timeout_ms: Option<u64>,
    providers: &ProviderRegistrations,
    cancel: &Cancellation,
) -> Result<Vec<Value>, Error> {
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let workers = concurrency.clamp(1, 16).min(items.len());
    let next_idx = AtomicUsize::new(0);
    let results: Vec<std::sync::Mutex<Option<Value>>> = (0..items.len())
        .map(|_| std::sync::Mutex::new(None))
        .collect();

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    if cancel.aborted() {
                        break;
                    }
                    let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                    if idx >= items.len() {
                        break;
                    }
                    let res = match classify_one(
                        model,
                        &items[idx],
                        questions,
                        timeout_ms,
                        providers,
                        cancel,
                    ) {
                        Ok(v) => v,
                        Err(e) => object! {
                            stopReason: "error",
                            errorMessage: e.to_string(),
                            answers: {}
                        },
                    };
                    *results[idx].lock().unwrap() = Some(res);
                }
            });
        }
    });

    Ok(results
        .into_iter()
        .map(|slot| {
            slot.into_inner().unwrap().unwrap_or_else(|| {
                object! {
                    stopReason: "aborted",
                    errorMessage: "Classification aborted",
                    answers: {}
                }
            })
        })
        .collect())
}

/// Execute the native `classify` agent tool.
pub(crate) fn execute_tool(
    arguments: &Value,
    default_classifier: Option<&str>,
    providers: &ProviderRegistrations,
    cancel: &Cancellation,
) -> Result<Value, Error> {
    let questions = normalize_questions(&arguments["questions"])?;
    let model =
        resolve_classifier_model(arguments["model"].as_str(), default_classifier, providers)?;
    let timeout_ms = arguments["timeout_ms"].as_u64();
    let concurrency = arguments["concurrency"].as_usize().unwrap_or(4);
    let model_label = format!("{}/{}", model["provider"], model["id"]);

    if arguments["items"].is_array() {
        let items: Vec<Value> = arguments["items"].members().cloned().collect();
        if items.len() > 500 {
            return Err(format!(
                "Batch size {} exceeds inline tool limit (500). Pipe JSONL through `typo classify` from a script for larger datasets.",
                items.len()
            )
            .into());
        }
        let outcomes = classify_batch(
            &model,
            &items,
            &questions,
            concurrency,
            timeout_ms,
            providers,
            cancel,
        )?;
        let mut out_items = array![];
        let mut ok_count = 0usize;
        let mut err_count = 0usize;
        for (idx, res) in outcomes.into_iter().enumerate() {
            if res["stopReason"] == "stop" {
                ok_count += 1;
            } else {
                err_count += 1;
            }
            let _ = out_items.push(object! {
                index: idx,
                stopReason: res["stopReason"].clone(),
                answers: res["answers"].clone(),
                errorMessage: res["errorMessage"].clone(),
            });
        }
        let payload = object! {
            model: model_label.as_str(),
            count: items.len(),
            succeeded: ok_count,
            failed: err_count,
            results: out_items,
        };
        return Ok(object! {
            isError: ok_count == 0 && err_count > 0,
            content: [{ "type": "text", text: payload.dump() }],
            details: payload,
        });
    }

    if arguments["state"].is_null() {
        return Err("classify requires either `state` (object) or `items` (array)".into());
    }
    let res = classify_one(
        &model,
        &arguments["state"],
        &questions,
        timeout_ms,
        providers,
        cancel,
    )?;
    let is_err = res["stopReason"] != "stop";
    let payload = object! {
        model: model_label.as_str(),
        stopReason: res["stopReason"].clone(),
        answers: res["answers"].clone(),
        usage: res["usage"].clone(),
        errorMessage: res["errorMessage"].clone(),
    };
    Ok(object! {
        isError: is_err,
        content: [{ "type": "text", text: payload.dump() }],
        details: payload,
    })
}

/// Entry point for `typo classify [...]` CLI subcommand.
pub fn run_cli(args: &[String]) -> Result<ExitCode, Error> {
    let mut list_only = false;
    let mut json_mode = false;
    let mut model_arg: Option<String> = None;
    let mut questions_raw: Option<String> = None;
    let mut questions_file: Option<String> = None;
    let mut concurrency: usize = 4;
    let mut timeout_ms: Option<u64> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                println!(
                    "Usage:\n  typo classify --list [--json]\n  cat items.jsonl | typo classify --questions '<json>' [--model provider/id] [--concurrency N] [--timeout-ms MS]\n  cat items.jsonl | typo classify --questions-file rubric.json [--model provider/id]\n\nReads JSON objects (or plain text lines, wrapped as {{\"text\": line}}) from stdin\nand writes one JSONL classification result per line to stdout."
                );
                return Ok(ExitCode::SUCCESS);
            }
            "--list" => list_only = true,
            "--json" => json_mode = true,
            "--model" | "-m" => {
                i += 1;
                model_arg = Some(
                    args.get(i)
                        .ok_or("--model requires a `provider/id` value")?
                        .clone(),
                );
            }
            "--questions" | "-q" => {
                i += 1;
                questions_raw = Some(
                    args.get(i)
                        .ok_or("--questions requires a JSON object")?
                        .clone(),
                );
            }
            "--questions-file" | "-f" => {
                i += 1;
                questions_file = Some(
                    args.get(i)
                        .ok_or("--questions-file requires a path")?
                        .clone(),
                );
            }
            "--concurrency" | "-c" => {
                i += 1;
                concurrency = args
                    .get(i)
                    .ok_or("--concurrency requires an integer")?
                    .parse::<usize>()
                    .map_err(|_| "--concurrency must be a positive integer")?;
            }
            "--timeout-ms" => {
                i += 1;
                timeout_ms = Some(
                    args.get(i)
                        .ok_or("--timeout-ms requires an integer")?
                        .parse::<u64>()
                        .map_err(|_| "--timeout-ms must be an integer")?,
                );
            }
            other => {
                return Err(format!(
                    "Unknown argument `{other}` for `typo classify`. Run `typo classify --help`."
                )
                .into());
            }
        }
        i += 1;
    }

    let cwd = std::env::current_dir()?;
    let resources = crate::resources::Resources::load(&cwd, None)?;
    let providers = resources.providers();
    let default_classifier = resources
        .setting("defaultClassifierModel")
        .as_str()
        .map(str::to_owned);

    if list_only {
        let all = list_classifiers(false, &providers)?;
        let authed = list_classifiers(true, &providers)?;
        let authed_keys: std::collections::HashSet<String> = authed
            .iter()
            .map(|m| format!("{}/{}", m["provider"], m["id"]))
            .collect();
        if json_mode {
            let mut arr = array![];
            for m in &all {
                let key = format!("{}/{}", m["provider"], m["id"]);
                let _ = arr.push(object! {
                    provider: m["provider"].clone(),
                    id: m["id"].clone(),
                    api: m["api"].clone(),
                    available: authed_keys.contains(&key),
                    isDefault: default_classifier.as_deref() == Some(key.as_str()),
                });
            }
            println!(
                "{}",
                object! {
                    defaultClassifierModel: default_classifier.as_deref(),
                    classifiers: arr
                }
                .dump()
            );
        } else if all.is_empty() {
            println!("No classifier models found in catalog.");
        } else {
            for m in &all {
                let key = format!("{}/{}", m["provider"], m["id"]);
                let avail = if authed_keys.contains(&key) {
                    "ready"
                } else {
                    "needs auth"
                };
                let def = if default_classifier.as_deref() == Some(key.as_str()) {
                    " (default)"
                } else {
                    ""
                };
                println!("{key}  [{avail}]{def}");
            }
        }
        return Ok(ExitCode::SUCCESS);
    }

    let q_str = if let Some(path) = questions_file {
        std::fs::read_to_string(&path)
            .map_err(|e| format!("Failed to read questions file `{path}`: {e}"))?
    } else if let Some(raw) = questions_raw {
        raw
    } else {
        return Err(
            "`typo classify` requires `--questions '<json>'`, `--questions-file <path>`, or `--list`."
                .into(),
        );
    };
    let parsed_q = json::parse(&q_str).map_err(|e| format!("Invalid JSON in questions: {e}"))?;
    let questions = normalize_questions(&parsed_q)?;
    let model = resolve_classifier_model(
        model_arg.as_deref(),
        default_classifier.as_deref(),
        &providers,
    )?;

    let stdin = std::io::stdin();
    let mut items = Vec::new();
    for line in stdin.lock().lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let val = match json::parse(trimmed) {
            Ok(v) if v.is_object() => v,
            _ => object! { text: trimmed },
        };
        items.push(val);
    }

    let cancel = Cancellation::default();
    let outcomes = classify_batch(
        &model,
        &items,
        &questions,
        concurrency,
        timeout_ms,
        &providers,
        &cancel,
    )?;
    let mut stdout = std::io::stdout().lock();
    let mut any_error = false;
    for (idx, (input, res)) in items.into_iter().zip(outcomes).enumerate() {
        if res["stopReason"] != "stop" {
            any_error = true;
        }
        let row = object! {
            index: idx,
            model: format!("{}/{}", model["provider"], model["id"]),
            stopReason: res["stopReason"].clone(),
            answers: res["answers"].clone(),
            input: input,
            errorMessage: res["errorMessage"].clone(),
        };
        writeln!(stdout, "{}", row.dump())?;
    }
    stdout.flush()?;
    Ok(if any_error {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_questions_accepts_shorthand_and_strict_system_one_shapes() {
        let raw = object! {
            urgent: {
                "type": "boolean",
                instructions: "Is this urgent?"
            },
            bucket: {
                "type": "choice",
                instructions: "Pick category",
                choices: ["bug", "feature", "docs"]
            },
            quality: {
                "type": "score",
                instructions: "Rate clarity"
            }
        };
        let norm = normalize_questions(&raw).unwrap();
        assert_eq!(norm["urgent"]["type"], "bool");
        assert!(norm["urgent"]["criteria"]["true"].is_string());
        assert!(norm["urgent"]["criteria"]["false"].is_string());
        assert_eq!(norm["bucket"]["type"], "choice");
        assert_eq!(norm["bucket"]["criteria"]["bug"], "bug");
        assert_eq!(norm["bucket"]["criteria"]["docs"], "docs");
        assert_eq!(norm["quality"]["type"], "score");
        assert!(norm["quality"]["criteria"].is_array());
    }

    #[test]
    fn normalize_questions_rejects_empty_or_invalid_specs() {
        assert!(normalize_questions(&object! {}).is_err());
        assert!(
            normalize_questions(&object! {
                bad: { "type": "choice", instructions: "Pick one" }
            })
            .is_err()
        );
        assert!(
            normalize_questions(&object! {
                bad: { "type": "unknown", instructions: "Hello" }
            })
            .is_err()
        );
    }

    #[test]
    fn parse_model_ref_splits_provider_and_id() {
        assert_eq!(parse_model_ref("typesafe/jev"), Some(("typesafe", "jev")));
        assert_eq!(parse_model_ref("bare"), None);
        assert_eq!(parse_model_ref("/id"), None);
        assert_eq!(parse_model_ref("prov/"), None);
    }
}
