//! Test-only JSON batch adapter for pinned model-capability suites.
//!
//! `packages/ai/test/supports-xhigh.test.ts` reads static catalog entries with
//! `getModel` and derives the selectable effort levels with
//! `getSupportedThinkingLevels`. This adapter answers those two operations from
//! the production bundled catalog (`provider`) and the production level filter
//! (`crate::thinking::available`), so `tests/reference/vitest-json-suite.py`
//! can replay the original Vitest assertions against Rust in one process.
use super::{provider, Value};

/// `getModel(provider, id)` from the pinned catalog: an entry, or null when the
/// provider or model ID is not bundled.
fn model(provider_id: &Value, id: &Value) -> Value {
    provider_id
        .as_str()
        .zip(id.as_str())
        .and_then(|(provider_id, id)| provider(provider_id).and_then(|models| models.get(id)))
        .cloned()
        .unwrap_or(Value::Null)
}

/// `getSupportedThinkingLevels(model)`: proto-reasoning models only report
/// `off`; `xhigh` and `max` require an explicit non-null mapping.
fn supported_levels(model: &Value) -> Value {
    if model.is_null() {
        // Upstream throws on an undefined model, so no level list exists.
        return Value::Null;
    }
    crate::thinking::available(model).into()
}

#[test]
#[ignore = "driven by tests/reference/vitest-json-suite.py on the pinned Pi checkout"]
fn upstream_suite_adapter() {
    let inputs =
        std::fs::read_to_string(std::env::var_os("PI_UPSTREAM_INPUTS").unwrap()).unwrap();
    let inputs = json::parse(&inputs).unwrap();
    let mut results = Value::new_array();
    for call in inputs.members() {
        let value = match call["op"].as_str().unwrap() {
            "getModel" => model(&call["args"][0], &call["args"][1]),
            "getSupportedThinkingLevels" => supported_levels(&call["args"][0]),
            op => panic!("unsupported upstream operation {op}"),
        };
        results.push(value).unwrap();
    }
    std::fs::write(
        std::env::var_os("PI_UPSTREAM_OUTPUTS").unwrap(),
        results.dump(),
    )
    .unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_levels_follow_the_mapped_effort_metadata() {
        let opus = model(&"anthropic".into(), &"claude-opus-5-5".into());
        assert_eq!(
            supported_levels(&opus),
            json::array!["low", "medium", "high", "xhigh", "max"]
        );
        assert_eq!(
            supported_levels(&model(&"openai".into(), &"gpt-5.5-pro".into())),
            json::array!["medium", "high", "xhigh"]
        );
        // Unknown IDs stay absent instead of being fabricated from a provider template.
        assert_eq!(
            model(&"openai".into(), &"not-a-model".into()),
            Value::Null
        );
        assert_eq!(
            model(&"not-a-provider".into(), &"gpt-5.5".into()),
            Value::Null
        );
    }
}
