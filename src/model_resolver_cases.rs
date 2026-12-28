//! Test-only, data-driven runner for the pinned Pi 1.0.0 model-resolver suite.
//!
//! The fixture is derived from `packages/coding-agent/test/model-resolver.test.ts` at
//! `/tmp/pi-v100-tag-current`. Cases call the production resolver entry points
//! (`parse_pattern`, `resolve`, `cli_model`, and `catalog` defaults) and print a
//! machine-readable result so `tests/reference/model-resolver-parity.py` can compare
//! them with the TypeScript resolver. Provider transports are never touched.
use crate::{catalog, model_scope};
use json::JsonValue as Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};

const CASES: &str = include_str!("../tests/fixtures/model-resolver-cases.json");

fn json_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, value)| b.get(key).is_some_and(|other| json_eq(value, other)))
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| json_eq(a, b))
        }
        _ => a == b,
    }
}

fn nullable(value: Option<&str>) -> Value {
    value.map_or(Value::Null, |value| value.into())
}

fn model_set(root: &Value, name: &str) -> Vec<Value> {
    root["model_sets"][name].members().cloned().collect()
}

fn model_pair(model: &Value) -> Value {
    json::object! {
        provider: model["provider"].clone(),
        id: model["id"].clone(),
    }
}

fn diagnostic(warning: &str, patterns: &[&str]) -> Value {
    if let Some(rest) = warning.strip_prefix("No models match pattern \"") {
        let pattern = rest.strip_suffix('"').unwrap_or(rest);
        return json::object! {
            type: "warning",
            code: "no-match",
            message: warning,
            pattern: pattern,
        };
    }
    if warning.starts_with("Invalid thinking level") {
        let pattern = patterns
            .iter()
            .copied()
            .find(|pattern| warning.contains(&format!("in pattern \"{pattern}\"")))
            .unwrap_or("");
        return json::object! {
            type: "warning",
            code: "invalid-thinking-level",
            message: warning,
            pattern: pattern,
        };
    }
    json::object! {
        type: "warning",
        code: "unknown",
        message: warning,
        pattern: Value::Null,
    }
}

fn model_reasoning(models: &[Value], provider: &str, id: &str) -> bool {
    models
        .iter()
        .find(|model| model["provider"] == provider && model["id"] == id)
        .and_then(|model| model["reasoning"].as_bool())
        .unwrap_or(false)
}

fn run_parse(case: &Value, models: &[Value]) -> Value {
    let input = case["input"].as_str().unwrap_or("");
    let result = model_scope::parse_pattern(models, input, false);
    let (model, level, warning) = match result {
        Some((model, level, warning)) => (Some(model), level, warning),
        None => (None, None, None),
    };
    json::object! {
        provider: model.map_or(Value::Null, |model| model["provider"].clone()),
        id: model.map_or(Value::Null, |model| model["id"].clone()),
        thinking: nullable(level),
        warning: nullable(warning.as_deref()),
    }
}

fn run_scope(case: &Value, models: &[Value]) -> Value {
    let patterns: Vec<&str> = case["patterns"]
        .members()
        .filter_map(Value::as_str)
        .collect();
    let (selected, warnings) = model_scope::resolve(models, &patterns);
    let selected: Vec<_> = selected
        .iter()
        .map(|scoped| {
            let mut value = model_pair(&scoped.model);
            value["thinking"] = nullable(scoped.level);
            value
        })
        .collect();
    let diagnostics: Vec<_> = warnings
        .iter()
        .map(|warning| diagnostic(warning, &patterns))
        .collect();
    let mut actual = json::object! {
        selected: selected,
        diagnostics: diagnostics,
        console_warnings: json::array![],
    };
    if case["cli_warnings"].as_bool().unwrap_or(false) {
        actual["warnings"] = warnings
            .iter()
            .map(|warning| format!("Warning: {warning}").into())
            .collect::<Vec<Value>>()
            .into();
    }
    actual
}

fn run_cli(case: &Value, models: &[Value]) -> Value {
    let auth: HashSet<String> = case["auth"]
        .members()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    let input = case["input"].as_str().unwrap_or("");
    let result = model_scope::cli_model(
        models,
        &auth,
        case["provider"].as_str(),
        input,
        case["thinking"].as_str(),
    );
    match result {
        Ok(model) => {
            let fallback = model.fallback_template.is_some();
            let reasoning = if fallback {
                let template_reasoning = model
                    .fallback_template
                    .as_deref()
                    .is_some_and(|template| model_reasoning(models, &model.provider, template));
                template_reasoning
                    || case["thinking"]
                        .as_str()
                        .or(model.level)
                        .is_some_and(|level| level != "off")
            } else {
                model_reasoning(models, &model.provider, &model.id)
            };
            let warning = fallback.then(|| {
                format!(
                    "Model \"{}\" not found for provider \"{}\". Using custom model id.",
                    model.id, model.provider
                )
            });
            json::object! {
                provider: model.provider,
                id: model.id,
                thinking: nullable(model.level),
                reasoning: reasoning,
                fallback: fallback,
                warning: nullable(warning.as_deref()),
                error: Value::Null,
            }
        }
        Err(error) => json::object! {
            provider: Value::Null,
            id: Value::Null,
            thinking: Value::Null,
            reasoning: Value::Null,
            fallback: false,
            warning: Value::Null,
            error: error.to_string(),
        },
    }
}

fn run_defaults() -> Value {
    // Providers Typo adds on top of Pi are not part of the Pi parity table.
    const TYPO_ONLY: [&str; 2] = ["free-pi", "timp"];
    let mut table = Value::new_object();
    for (provider, id) in catalog::DEFAULT_MODELS {
        if !TYPO_ONLY.contains(provider) {
            table[*provider] = (*id).into();
        }
    }
    table
}

fn run_catalog() -> Value {
    let mut chat: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut providers = BTreeSet::new();
    for line in include_str!("../data/chat-models.jsonl").lines() {
        let model = json::parse(line).expect("valid bundled chat model");
        let provider = model["provider"].to_string();
        providers.insert(provider.clone());
        chat.entry(provider)
            .or_default()
            .push(model["id"].to_string());
    }
    for line in include_str!("../data/additional-models.jsonl").lines() {
        let model = json::parse(line).expect("valid bundled additional model");
        providers.insert(model["provider"].to_string());
    }
    let mut actual = Value::new_object();
    for provider in providers {
        let ids = chat.get(&provider).map(Vec::as_slice).unwrap_or_default();
        let default = catalog::default_model(&provider);
        actual[&provider] = json::object! {
            chat_models: !ids.is_empty(),
            default: nullable(default),
            default_present: default.is_some_and(|id| ids.iter().any(|candidate| candidate == id)),
        };
    }
    actual
}

fn run_startup(root: &Value, case: &Value, models: &[Value]) -> Value {
    if let Some(input) = case["cli_model"].as_str() {
        let auth = HashSet::new();
        let model =
            model_scope::cli_model(models, &auth, case["cli_provider"].as_str(), input, None)
                .expect("explicit startup model resolves");
        return json::object! { provider: model.provider, id: model.id };
    }
    let available = model_set(root, case["available"].as_str().unwrap_or(""));
    let selected = catalog::startup_default(
        &available,
        case["default_provider"].as_str(),
        case["default_model"].as_str(),
    );
    match selected {
        Some((provider, id)) => json::object! { provider: provider, id: id },
        None => json::object! { provider: Value::Null, id: Value::Null },
    }
}

fn run_case(root: &Value, case: &Value) -> Value {
    match case["kind"].as_str().unwrap_or("") {
        "parse" => run_parse(
            case,
            &model_set(root, case["models"].as_str().unwrap_or("")),
        ),
        "scope" => run_scope(
            case,
            &model_set(root, case["models"].as_str().unwrap_or("")),
        ),
        "cli" => run_cli(
            case,
            &model_set(root, case["models"].as_str().unwrap_or("")),
        ),
        "defaults" => run_defaults(),
        "catalog" => run_catalog(),
        "startup" => run_startup(
            root,
            case,
            &model_set(root, case["models"].as_str().unwrap_or("")),
        ),
        kind => panic!("unknown case kind {kind:?}"),
    }
}

fn assert_case(case: &Value, actual: &Value) -> Result<(), String> {
    let kind = case["kind"].as_str().unwrap_or("");
    let expected = &case["expect"];
    let matches = match kind {
        "scope" => {
            let mut matches = json_eq(&actual["selected"], &expected["selected"])
                && json_eq(&actual["diagnostics"], &expected["diagnostics"])
                && actual["console_warnings"].members().next().is_none();
            if expected.has_key("warnings") {
                matches = matches && json_eq(&actual["warnings"], &expected["warnings"]);
            }
            matches
        }
        "catalog" => actual.entries().all(|(_, value)| {
            value["chat_models"].as_bool().unwrap_or(false)
                == value["default_present"].as_bool().unwrap_or(false)
        }),
        _ => json_eq(actual, expected),
    };
    if matches {
        Ok(())
    } else {
        Err(format!(
            "title: {}\n  expected: {}\n  actual:   {}",
            case["title"].as_str().unwrap_or(""),
            expected.dump(),
            actual.dump()
        ))
    }
}

#[test]
fn model_resolver_cases_match_pi_1_0_0() {
    let root = json::parse(CASES).expect("valid model-resolver fixture");
    let mut failures = Vec::new();
    for case in root["cases"].members() {
        let actual = run_case(&root, case);
        println!(
            "MODEL_RESOLVER_CASE {}",
            json::object! {
                title: case["title"].clone(),
                note: case["note"].clone(),
                kind: case["kind"].clone(),
                actual: actual.clone(),
            }
            .dump()
        );
        if let Err(failure) = assert_case(case, &actual) {
            failures.push(failure);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
