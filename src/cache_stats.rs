//! Prompt-cache miss accounting, ported from Pi's `core/cache-stats.ts`.
//!
//! Notices are derived from persisted assistant usage rather than stored as
//! session entries, so replaying a transcript produces the same notices as the
//! live turn that paid for the miss.

use json::JsonValue as Value;
use std::collections::HashMap;

/// Anthropic's default prompt-cache TTL.
pub(crate) const CACHE_TTL_MS: i64 = 5 * 60 * 1000;

/// Per-turn misses at or below this are cache-breakpoint granularity noise.
const NOISE_FLOOR_TOKENS: u64 = 1024;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CacheMiss {
    pub missed_tokens: u64,
    pub missed_cost: f64,
    pub idle_ms: i64,
    pub model_changed: bool,
}

#[derive(Clone)]
struct PreviousRequest {
    prompt_tokens: u64,
    model_key: String,
    timestamp: i64,
    reported_cache: bool,
}

fn number(value: &Value) -> f64 {
    value
        .as_f64()
        .filter(|value| value.is_finite())
        .unwrap_or(0.)
}

fn metric(value: &Value) -> u64 {
    value.as_u64().unwrap_or(0)
}

fn timestamp(value: &Value) -> i64 {
    value
        .as_i64()
        .or_else(|| value.as_u64().and_then(|value| value.try_into().ok()))
        .or_else(|| {
            value
                .as_str()
                .and_then(crate::session::parse_signed_timestamp)
        })
        .unwrap_or(0)
}

fn model_key(provider: &Value, model: &Value) -> String {
    format!(
        "{}/{}",
        provider.as_str().unwrap_or(""),
        model.as_str().unwrap_or("")
    )
}

fn prompt_tokens(usage: &Value) -> u64 {
    metric(&usage["input"])
        .saturating_add(metric(&usage["cacheRead"]))
        .saturating_add(metric(&usage["cacheWrite"]))
}

fn as_previous(message: &Value, reported_cache: bool) -> Option<PreviousRequest> {
    let usage = &message["usage"];
    let prompt_tokens = prompt_tokens(usage);
    if prompt_tokens == 0 {
        return None;
    }
    Some(PreviousRequest {
        prompt_tokens,
        model_key: model_key(&message["provider"], &message["model"]),
        timestamp: timestamp(&message["timestamp"]),
        reported_cache: reported_cache
            || metric(&usage["cacheRead"]) > 0
            || metric(&usage["cacheWrite"]) > 0,
    })
}

fn detect_miss(
    previous: Option<&PreviousRequest>,
    message: &Value,
    price: &impl Fn(&str, &str) -> f64,
) -> Option<CacheMiss> {
    let previous = previous?;
    let usage = &message["usage"];
    let prompt = prompt_tokens(usage);
    let read = metric(&usage["cacheRead"]);
    let written = metric(&usage["cacheWrite"]);
    if prompt == 0 || (read == 0 && written == 0 && !previous.reported_cache) {
        return None;
    }
    let missed_tokens = previous.prompt_tokens.min(prompt).saturating_sub(read);
    if missed_tokens <= NOISE_FLOOR_TOKENS {
        return None;
    }
    let paid_tokens = metric(&usage["input"]).saturating_add(written);
    let paid_per_token = if paid_tokens > 0 {
        (number(&usage["cost"]["input"]) + number(&usage["cost"]["cacheWrite"]))
            / paid_tokens as f64
    } else {
        0.
    };
    let read_per_token = if read > 0 {
        number(&usage["cost"]["cacheRead"]) / read as f64
    } else {
        price(
            message["provider"].as_str().unwrap_or(""),
            message["model"].as_str().unwrap_or(""),
        ) / 1_000_000.
    };
    Some(CacheMiss {
        missed_tokens,
        missed_cost: missed_tokens as f64 * (paid_per_token - read_per_token).max(0.),
        idle_ms: timestamp(&message["timestamp"])
            .saturating_sub(previous.timestamp)
            .max(0),
        model_changed: model_key(&message["provider"], &message["model"]) != previous.model_key,
    })
}

#[derive(Default)]
pub(crate) struct CacheHistory {
    previous: Option<PreviousRequest>,
}

impl CacheHistory {
    pub(crate) fn observe(&mut self, entry: &Value) {
        match entry["type"].as_str() {
            Some("compaction" | "branch_summary") => self.previous = None,
            Some("usage") if entry["kind"] == "cache_warm" => {
                let prompt = prompt_tokens(&entry["usage"]);
                if prompt > 0 {
                    self.previous = Some(PreviousRequest {
                        prompt_tokens: prompt,
                        model_key: model_key(&entry["provider"], &entry["model"]),
                        timestamp: timestamp(&entry["timestamp"]),
                        reported_cache: true,
                    });
                }
            }
            Some("message") if entry["message"]["role"] == "assistant" => {
                let reported_cache = self.previous.as_ref().is_some_and(|p| p.reported_cache);
                if let Some(next) = as_previous(&entry["message"], reported_cache) {
                    self.previous = Some(next);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn miss(
        &self,
        message: &Value,
        price: &impl Fn(&str, &str) -> f64,
    ) -> Option<CacheMiss> {
        detect_miss(self.previous.as_ref(), message, price)
    }
}

/// Associate notices with the message in the immutable transcript. Entry IDs may
/// repeat in imported history. The addresses are only compared, never dereferenced.
pub(crate) fn collect(
    entries: &[Value],
    price: impl Fn(&str, &str) -> f64,
) -> HashMap<*const Value, CacheMiss> {
    let mut history = CacheHistory::default();
    let mut misses = HashMap::new();
    for entry in entries {
        if entry["type"] == "message"
            && entry["message"]["role"] == "assistant"
            && let Some(miss) = history.miss(&entry["message"], &price)
        {
            misses.insert(std::ptr::from_ref(&entry["message"]), miss);
        }
        history.observe(entry);
    }
    misses
}

/// Detect a miss on a completed message before it is persisted.
pub(crate) fn detect(
    entries: &[Value],
    message: &Value,
    price: impl Fn(&str, &str) -> f64,
) -> Option<CacheMiss> {
    let mut history = CacheHistory::default();
    for entry in entries {
        history.observe(entry);
    }
    history.miss(message, &price)
}

/// Match JavaScript's toFixed(2) for nonnegative costs. Rust rounds exact
/// halves to even. Of the exact binary ties, .125 and .625 round down in Rust.
fn format_cost(value: f64) -> String {
    if value >= 1e21 && value.is_finite() {
        return format!("{value:e}").replace('e', "e+");
    }
    let mut text = format!("{value:.2}");
    if matches!(value.fract(), 0.125 | 0.625) {
        text.pop();
        text.push('3');
    }
    text
}

pub(crate) fn summary_cost(label: &str, usage: &Value) -> Option<String> {
    if !usage.is_object() {
        return None;
    }
    let tokens = ["input", "output", "cacheRead", "cacheWrite"]
        .iter()
        .fold(0_u64, |n, key| n.saturating_add(metric(&usage[*key])));
    let cost = number(&usage["cost"]["total"]);
    let suffix = if cost >= 0.01 {
        format!(" (~${})", format_cost(cost))
    } else {
        String::new()
    };
    Some(format!(
        "{label}: {} tokens billed{suffix}",
        crate::usage::format_tokens(tokens)
    ))
}

pub(crate) fn dropped_thinking_notice<'a>(
    message: &Value,
    mut branch_from_leaf: impl Iterator<Item = &'a Value>,
) -> Option<String> {
    fn count(message: &Value) -> usize {
        message["diagnostics"]
            .members()
            .filter(|diagnostic| diagnostic["type"] == "anthropic_input_transformations")
            .flat_map(|diagnostic| diagnostic["details"]["transformations"].members())
            .filter(|change| change["type"] == "thinking_dropped")
            .count()
    }
    let dropped = count(message);
    if dropped == 0 {
        return None;
    }
    let previous = branch_from_leaf
        .find(|entry| entry["type"] == "message" && entry["message"]["role"] == "assistant");
    if previous.is_some_and(|entry| count(&entry["message"]) >= dropped) {
        return None;
    }
    let noun = if dropped == 1 { "block" } else { "blocks" };
    Some(format!(
        "Anthropic dropped {dropped} thinking {noun} (details in session)"
    ))
}

/// Reference `addCacheMissNotice`: only significant misses, and only state
/// observable causes (model switch or idle past the cache TTL).
pub(crate) fn notice(miss: &CacheMiss) -> Option<String> {
    if miss.missed_tokens < 20_000 && miss.missed_cost < 0.1 {
        return None;
    }
    let cost = if miss.missed_cost >= 0.01 {
        format!(" (~${})", format_cost(miss.missed_cost))
    } else {
        String::new()
    };
    let billed = format!(
        "{} tokens re-billed{}",
        crate::usage::format_tokens(miss.missed_tokens),
        cost
    );
    let label = if miss.model_changed {
        "Cache miss after model switch".to_owned()
    } else if miss.idle_ms >= CACHE_TTL_MS {
        format!(
            "Cache miss after {}m idle",
            (miss.idle_ms as f64 / 60_000.).round()
        )
    } else {
        "Cache miss".to_owned()
    };
    Some(format!("{label}: {billed}"))
}

#[cfg(test)]
mod upstream_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use json::{JsonValue as Value, object};

    fn assistant(id: &str, input: u64, read: u64, write: u64, timestamp: u64) -> Value {
        object! {
            type:"message", id:id,
            message:{
                role:"assistant", provider:"mock", model:"a", timestamp:timestamp,
                usage:{
                    input:input, cacheRead:read, cacheWrite:write, output:1,
                    cost:{input:input as f64 / 1_000_000., cacheRead:read as f64 / 10_000_000.,
                        cacheWrite:write as f64 / 1_000_000., total:0.}
                }
            }
        }
    }

    fn price(_: &str, _: &str) -> f64 {
        0.1
    }

    #[test]
    fn cost_matches_javascript_to_fixed_rounding() {
        assert_eq!(format_cost(0.125), "0.13");
        assert_eq!(format_cost(0.015), "0.01");
        assert_eq!(format_cost(1.625), "1.63");
        assert_eq!(format_cost(20.875), "20.88");
        assert_eq!(format_cost(1e21), "1e+21");
    }

    #[test]
    fn counts_a_total_miss_after_cache_activity() {
        let entries = vec![
            assistant("one", 0, 0, 20_000, 1_000),
            assistant("two", 20_000, 0, 0, 2_000),
        ];
        let misses = collect(&entries, price);
        let miss = &misses[&std::ptr::from_ref(&entries[1]["message"])];
        assert_eq!(miss.missed_tokens, 20_000);
        assert!((miss.missed_cost - 0.018).abs() < 1e-9);
        assert!(!miss.model_changed);
        assert_eq!(
            notice(miss).as_deref(),
            Some("Cache miss: 20k tokens re-billed (~$0.02)")
        );
    }

    #[test]
    fn ignores_first_turn_noise_and_providers_without_cache_activity() {
        assert!(collect(&[assistant("one", 20_000, 0, 0, 1_000)], price).is_empty());
        let entries = vec![
            assistant("one", 10_000, 200, 0, 1_000),
            assistant("two", 10_000, 9_500, 0, 2_000),
        ];
        assert!(collect(&entries, price).is_empty());
        let entries = vec![
            assistant("one", 0, 0, 30_000, 1_000),
            assistant("two", 20_000, 0, 0, 6 * 60_000),
        ];
        let miss = &collect(&entries, price)[&std::ptr::from_ref(&entries[1]["message"])];
        assert!(miss.idle_ms >= CACHE_TTL_MS);
        assert_eq!(
            notice(miss).as_deref(),
            Some("Cache miss after 6m idle: 20k tokens re-billed (~$0.02)")
        );
    }

    #[test]
    fn model_switch_labels_and_resets_are_handled() {
        let mut second = assistant("two", 20_000, 0, 0, 2_000);
        second["message"]["model"] = "b".into();
        let entries = vec![assistant("one", 0, 0, 20_000, 1_000), second];
        let miss = &collect(&entries, price)[&std::ptr::from_ref(&entries[1]["message"])];
        assert!(miss.model_changed);
        assert!(
            notice(miss)
                .unwrap()
                .starts_with("Cache miss after model switch:")
        );
        let entries = vec![
            assistant("one", 0, 0, 20_000, 1_000),
            object! {type:"compaction", id:"c"},
            assistant("two", 20_000, 0, 0, 2_000),
        ];
        assert!(collect(&entries, price).is_empty());
    }

    #[test]
    fn detect_uses_entries_before_the_new_message() {
        let entries = vec![assistant("one", 0, 0, 20_000, 1_000)];
        let entry = assistant("two", 20_000, 0, 0, 2_000);
        assert_eq!(
            notice(&detect(&entries, &entry["message"], price).unwrap()).as_deref(),
            Some("Cache miss: 20k tokens re-billed (~$0.02)")
        );
    }
}
