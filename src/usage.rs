//! Session accounting includes all branches, tool usage, and summarization requests.
use json::JsonValue as Value;
use std::collections::HashMap;

fn token(usage: &Value, name: &str) -> u64 {
    usage[name].as_u64().unwrap_or(0)
}
fn cost(usage: &Value, name: &str) -> f64 {
    usage["cost"][name].as_f64().unwrap_or(0.)
}
fn key(message: &Value, routed: bool) -> String {
    let model = if routed {
        message["responseModel"].as_str()
    } else {
        None
    };
    format!(
        "{}/{}",
        message["provider"].as_str().unwrap_or("undefined"),
        model.or(message["model"].as_str()).unwrap_or("undefined")
    )
}

#[derive(Default)]
pub struct ModelUsage {
    pub name: String,
    pub tokens: u64,
    pub cost: f64,
}

#[derive(Default)]
pub struct Report {
    pub models: Vec<ModelUsage>,
    pub missed_tokens: u64,
    pub missed_cost: f64,
    pub misses: usize,
}
impl Report {
    pub fn from_entries(entries: &[Value], cache_read_price: impl Fn(&Value) -> f64) -> Self {
        let mut report = Self::default();
        let mut indices = HashMap::new();
        let mut previous_prompt = 0;
        let mut reported_cache = false;
        for entry in entries {
            let message = &entry["message"];
            let assistant = entry["type"] == "message" && message["role"] == "assistant";
            let (name, usage) = match entry["type"].as_str() {
                Some("message") if assistant => (key(message, true), &message["usage"]),
                Some("message") if message["role"] == "toolResult" => {
                    ("Tools/summaries".into(), &message["usage"])
                }
                Some("compaction" | "branch_summary") => {
                    previous_prompt = 0;
                    reported_cache = false;
                    ("Tools/summaries".into(), &entry["usage"])
                }
                Some("usage") => (key(entry, false), &entry["usage"]),
                _ => continue,
            };
            if !usage.is_object() {
                continue;
            }
            let input = token(usage, "input");
            let read = token(usage, "cacheRead");
            let write = token(usage, "cacheWrite");
            let prompt = input.saturating_add(read).saturating_add(write);
            let index = *indices.entry(name.clone()).or_insert_with(|| {
                let index = report.models.len();
                report.models.push(ModelUsage {
                    name,
                    ..Default::default()
                });
                index
            });
            let row = &mut report.models[index];
            row.tokens = row
                .tokens
                .saturating_add(prompt)
                .saturating_add(token(usage, "output"));
            row.cost += cost(usage, "total");
            if prompt == 0 {
                continue;
            }
            if assistant {
                reported_cache |= read > 0 || write > 0;
                let missed = previous_prompt.min(prompt).saturating_sub(read);
                if reported_cache && missed > 1024 {
                    let paid_rate = (cost(usage, "input") + cost(usage, "cacheWrite"))
                        / input.saturating_add(write).max(1) as f64;
                    let read_rate = if read > 0 {
                        cost(usage, "cacheRead") / read as f64
                    } else {
                        cache_read_price(message) / 1_000_000.
                    };
                    report.misses += 1;
                    report.missed_tokens = report.missed_tokens.saturating_add(missed);
                    report.missed_cost += missed as f64 * (paid_rate - read_rate).max(0.);
                }
                previous_prompt = prompt;
            } else if entry["type"] == "usage" && entry["kind"] == "cache_warm" {
                previous_prompt = prompt;
                reported_cache = true;
            }
        }
        report.models.retain(|r| r.tokens > 0 || r.cost > 0.);
        report.models.sort_by(|a, b| b.cost.total_cmp(&a.cost));
        report
    }
}

pub fn format_count(n: u64) -> String {
    let digits = n.to_string();
    let mut result = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, digit) in digits.bytes().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            result.push(',');
        }
        result.push(char::from(digit));
    }
    result
}

pub fn format_tokens(n: u64) -> String {
    match n {
        0..1000 => n.to_string(),
        1000..10000 => format!("{:.1}k", n as f64 / 1000.),
        10000..1000000 => format!("{}k", (n + 500) / 1000),
        1000000..10000000 => format!("{:.1}M", n as f64 / 1_000_000.),
        _ => format!("{}M", n.saturating_add(500_000) / 1_000_000),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::object;
    fn turn(model: &str, input: u64, read: u64, price: f64) -> Value {
        object! {"type":"message",message:object! {role:"assistant",provider:"local",model:"auto",responseModel:model,usage:object!{input:input,cacheRead:read,cost:object!{input:price,total:price}}}}
    }

    #[test]
    fn separates_routed_models_and_summarization_and_skips_empty_rows() {
        let mut entries = vec![
            turn("b", 2000, 0, 0.2),
            turn("a", 4000, 0, 0.5),
            turn("b", 20, 0, 0.1),
            turn("empty", 0, 0, 0.),
        ];
        entries.push(object! {"type":"compaction",usage:object!{input:3,cost:object!{total:0.1}}});
        entries.push(object!{"type":"message",message:object!{role:"toolResult",usage:object!{cacheWrite:5}}});
        entries.push(object! {"type":"usage",provider:"local",model:"a",usage:object!{output:5}});
        let report = Report::from_entries(&entries, |_| 0.);
        let rows = report
            .models
            .iter()
            .map(|m| (m.name.as_str(), m.tokens))
            .collect::<Vec<_>>();
        assert_eq!(
            rows,
            [("local/a", 4005), ("local/b", 2020), ("Tools/summaries", 8)]
        );
        assert_eq!(report.misses, 0);
    }

    #[test]
    fn cache_misses_follow_activity_across_model_changes_and_reset_at_summaries() {
        let entries = [
            turn("a", 2000, 0, 0.),
            turn("a", 976, 1024, 0.),
            turn("b", 2000, 0, 0.02),
            object! {"type":"compaction"},
            turn("b", 2000, 0, 0.),
            turn("b", 2000, 0, 0.),
            object! {"type":"usage",kind:"cache_warm",usage:object!{cacheWrite:1600}},
            turn("b", 0, 0, 0.),
            turn("b", 2000, 0, 0.02),
        ];
        let r = Report::from_entries(&entries, |_| 2.);
        assert_eq!((r.misses, r.missed_tokens), (2, 3600));
        assert!((r.missed_cost - 3600. * 0.000008).abs() < 1e-12);
    }
}
