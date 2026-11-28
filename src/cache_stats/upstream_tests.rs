//! Assertions from Pi 1.0.0 packages/coding-agent/test/cache-stats.test.ts.
use super::*;
use crate::usage::Report;
use json::object;

fn assistant(
    input: u64,
    read: u64,
    write: u64,
    read_cost: f64,
    write_cost: f64,
    time: i64,
) -> Value {
    object! {
        role:"assistant", content:[], api:"anthropic-messages", provider:"test", model:"test-model",
        usage:{input:input,output:10,cacheRead:read,cacheWrite:write,totalTokens:0,
            cost:{input:0,output:0,cacheRead:read_cost,cacheWrite:write_cost,total:0}},
        stopReason:"stop", timestamp:time
    }
}

fn entry(message: Value) -> Value {
    object! {type:"message",id:"x",parentId:null,timestamp:"",message:message}
}

fn first() -> Value {
    assistant(0, 0, 100_000, 0., 0.375, 0)
}
fn healthy() -> Value {
    assistant(0, 100_000, 5_000, 0.03, 0.019, 60_000)
}
fn missed(time: i64) -> Value {
    assistant(0, 0, 110_000, 0., 0.4125, time)
}
fn history() -> Vec<Value> {
    vec![entry(first()), entry(healthy())]
}
fn price(_: &str, _: &str) -> f64 {
    0.3
}

#[test]
fn accumulates_missed_tokens_and_cost() {
    let mut entries = history();
    entries.push(entry(missed(120_000)));
    let report = Report::from_entries(&entries, price);
    assert_eq!(report.missed_tokens, 105_000);
    assert!((report.missed_cost - 0.36225).abs() < 0.000005);
}

#[test]
fn counts_nothing_for_healthy_sessions() {
    let report = Report::from_entries(&history(), price);
    assert_eq!((report.missed_tokens, report.missed_cost), (0, 0.));
}

#[test]
fn skips_turn_after_compaction() {
    let entries = [
        entry(first()),
        object! {type:"compaction",id:"c",parentId:null,timestamp:""},
        entry(assistant(0, 0, 20_000, 0., 0.075, 0)),
    ];
    assert_eq!(Report::from_entries(&entries, price).missed_tokens, 0);
}

#[test]
fn counts_model_switches() {
    let mut other = first();
    other["model"] = "other-model".into();
    let report = Report::from_entries(&[entry(first()), entry(other)], price);
    assert_eq!((report.missed_tokens, report.misses), (100_000, 1));
}

#[test]
fn ignores_providers_without_cache_activity() {
    let entries = [
        entry(assistant(100_000, 0, 0, 0., 0., 0)),
        entry(assistant(110_000, 0, 0, 0., 0., 0)),
    ];
    assert_eq!(Report::from_entries(&entries, price).missed_tokens, 0);
}

#[test]
fn associates_miss_with_its_message() {
    let mut entries = history();
    entries.push(entry(missed(120_000)));
    let misses = collect(&entries, price);
    assert_eq!(misses.len(), 1);
    assert_eq!(
        misses[&std::ptr::from_ref(&entries[2]["message"])].missed_tokens,
        105_000
    );
    assert!(!misses.contains_key(&std::ptr::from_ref(&entries[1]["message"])));
}

#[test]
fn detects_completed_message_with_idle_time() {
    let miss = detect(&history(), &missed(600_000), price).unwrap();
    assert_eq!(miss.missed_tokens, 105_000);
    assert!((miss.missed_cost - 0.36225).abs() < 0.000005);
    assert_eq!(miss.idle_ms, 540_000);
    assert!(!miss.model_changed);
}

#[test]
fn flags_switch_on_live_miss() {
    let mut other = missed(120_000);
    other["model"] = "other-model".into();
    let miss = detect(&history(), &other, price).unwrap();
    assert_eq!(miss.missed_tokens, 105_000);
    assert!(miss.model_changed);
}

#[test]
fn only_cache_warm_usage_refreshes_cache() {
    for (kind, idle) in [("cache_warm", 100_000), ("custom_operation", 600_000)] {
        let usage = object! {type:"usage",kind:kind,id:format!("usage-{kind}"),parentId:null,
        timestamp:"1970-01-01T00:08:20.000Z",provider:"test",model:"test-model",
        usage:{input:0,output:0,cacheRead:100_000,cacheWrite:0,totalTokens:100_000,
            cost:{input:0,output:0,cacheRead:0,cacheWrite:0,total:0}}};
        let miss = detect(&[entry(first()), usage], &missed(600_000), price).unwrap();
        assert_eq!(miss.idle_ms, idle);
    }
}

#[test]
fn healthy_live_turn_has_no_miss() {
    let message = assistant(0, 105_000, 2_000, 0.0315, 0.0075, 120_000);
    assert!(detect(&history(), &message, price).is_none());
}

#[test]
fn first_turn_has_no_miss() {
    assert!(detect(&[], &first(), price).is_none());
}
