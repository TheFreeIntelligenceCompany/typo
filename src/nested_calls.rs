//! Records the tool calls a tool makes while it runs (`ctx.executeTool()`), so the
//! model-issued call's tool result can carry `nestedCalls` and the summed usage.
//!
//! Ported from Pi v1.0.0 `packages/coding-agent/src/core/nested-tool-calls.ts`.
use json::{JsonValue as Value, object};
use std::collections::HashMap;
use std::time::Instant;

/// Arguments over the per-call or total size are omitted, calls beyond the count are
/// dropped, and the record is marked incomplete when either happens.
const MAX_CALLS: usize = 256;
const MAX_ARGUMENT_BYTES_PER_CALL: usize = 8 * 1024;
const MAX_ARGUMENT_BYTES_TOTAL: usize = 32 * 1024;
const MAX_ERROR_CHARS: usize = 500;

/// Collects the nested calls of one model-issued tool call, including calls made by
/// nested tools.
#[derive(Default)]
struct NestedCallRecorder {
    calls: Vec<Value>,
    started: Vec<Option<Instant>>,
    complete: bool,
    argument_bytes: usize,
    usage: Option<Value>,
}

impl NestedCallRecorder {
    fn new() -> Self {
        Self {
            complete: true,
            ..Self::default()
        }
    }

    /// Record a call as it starts. Returns its index, or `None` when it is dropped.
    fn start(&mut self, id: &str, name: &str, arguments: &Value) -> Option<usize> {
        if self.calls.len() >= MAX_CALLS {
            self.complete = false;
            return None;
        }
        let mut record = object! {id:id,name:name,status:"unfinished"};
        let arguments = if arguments.is_null() {
            Value::new_object()
        } else {
            arguments.clone()
        };
        let bytes = arguments.dump().len();
        if bytes > MAX_ARGUMENT_BYTES_PER_CALL
            || self.argument_bytes + bytes > MAX_ARGUMENT_BYTES_TOTAL
        {
            record["argumentsBytes"] = bytes.into();
            self.complete = false;
        } else {
            record["arguments"] = arguments;
            self.argument_bytes += bytes;
        }
        self.calls.push(record);
        self.started.push(Some(Instant::now()));
        Some(self.calls.len() - 1)
    }

    fn finish(&mut self, index: Option<usize>, is_error: bool, error_text: &str) {
        let Some(index) = index.filter(|index| *index < self.calls.len()) else {
            return;
        };
        let record = &mut self.calls[index];
        record["status"] = if is_error { "error" } else { "ok" }.into();
        let elapsed = self.started[index]
            .take()
            .map_or(0., |started| started.elapsed().as_secs_f64() * 1000.);
        record["durationMs"] = (elapsed.round() as u64).into();
        if is_error && !error_text.is_empty() {
            record["error"] = error_text.chars().take(MAX_ERROR_CHARS).collect::<String>().into();
        }
    }

    fn add_usage(&mut self, usage: &Value) {
        self.usage = Some(self
            .usage
            .as_ref()
            .map_or_else(|| usage.clone(), |first| combine_usage(first, usage)));
    }

    /// Copy of the record so far, or `None` when no nested call was made.
    fn snapshot(&self) -> Option<Value> {
        if self.calls.is_empty() && self.complete {
            return None;
        }
        let mut calls = Value::new_array();
        for call in &self.calls {
            let _ = calls.push(call.clone());
        }
        let complete = self.complete
            && self
                .calls
                .iter()
                .all(|call| call["status"].as_str() != Some("unfinished"));
        Some(object! {calls:calls,complete:complete})
    }
}

/// The nested calls of one model-issued tool call, keyed by the id of the call that made
/// them. Calls made by a nested call share the recorder of the model-issued call.
#[derive(Default)]
pub(crate) struct NestedCalls {
    recorders: HashMap<String, NestedCallRecorder>,
    roots: HashMap<String, String>,
    next: HashMap<String, u64>,
}

impl NestedCalls {
    /// Allocate the id `<caller>/<n>` of a nested call and record it as started.
    pub(crate) fn start(&mut self, caller: &str, name: &str, arguments: &Value) -> (String, Option<usize>) {
        let next = self.next.entry(caller.to_owned()).or_insert(1);
        let id = format!("{caller}/{next}");
        *next += 1;
        let record = self.record(caller, &id, name, arguments);
        (id, record)
    }

    /// Record a nested call whose id the caller already assigned (Code Mode scripts).
    pub(crate) fn record(
        &mut self,
        caller: &str,
        id: &str,
        name: &str,
        arguments: &Value,
    ) -> Option<usize> {
        let root = self
            .roots
            .get(caller)
            .cloned()
            .unwrap_or_else(|| caller.to_owned());
        let record = self
            .recorders
            .entry(root.clone())
            .or_insert_with(NestedCallRecorder::new)
            .start(id, name, arguments);
        self.roots.insert(id.to_owned(), root);
        record
    }

    /// Record the end of a nested call started with [`Self::start`] or [`Self::record`].
    pub(crate) fn finish(
        &mut self,
        id: &str,
        record: Option<usize>,
        is_error: bool,
        error_text: &str,
        usage: Option<&Value>,
    ) {
        let root = self.roots.get(id).cloned().unwrap_or_else(|| id.to_owned());
        if let Some(recorder) = self.recorders.get_mut(&root) {
            recorder.finish(record, is_error, error_text);
            if let Some(usage) = usage.filter(|usage| usage.is_object()) {
                recorder.add_usage(usage);
            }
        }
        if id != root {
            self.roots.remove(id);
            self.next.remove(id);
        }
    }

    /// Remove and return the record of the nested calls a model-issued call made.
    pub(crate) fn take(&mut self, tool_call_id: &str) -> Option<(Option<Value>, Option<Value>)> {
        self.roots.remove(tool_call_id);
        self.next.remove(tool_call_id);
        let recorder = self.recorders.remove(tool_call_id)?;
        Some((recorder.snapshot(), recorder.usage.clone()))
    }

    pub(crate) fn clear(&mut self) {
        self.recorders.clear();
        self.roots.clear();
        self.next.clear();
    }
}

/// Sum two usage reports, including their nested `cost` breakdown.
pub(crate) fn combine_usage(first: &Value, second: &Value) -> Value {
    let mut total = first.clone();
    if !total.is_object() {
        total = Value::new_object();
    }
    sum_into(&mut total, second);
    total
}

fn sum_into(total: &mut Value, other: &Value) {
    for (key, value) in other.entries() {
        if value.is_number() {
            let local = &total[key];
            if local.is_null() || local.is_number() {
                total[key] = add(local, value);
            }
        } else if value.is_object() {
            if !total[key].is_object() {
                total[key] = Value::new_object();
            }
            sum_into(&mut total[key], value);
        } else if total[key].is_null() {
            total[key] = value.clone();
        }
    }
}

fn add(first: &Value, second: &Value) -> Value {
    let sum = first.as_f64().unwrap_or(0.) + second.as_f64().unwrap_or(0.);
    if sum.fract() == 0. && sum.abs() < 9e15 {
        (sum as i64).into()
    } else {
        sum.into()
    }
}

/// Text of a nested tool result, as recorded for a failed call.
pub(crate) fn result_text(result: &Value) -> String {
    result["content"]
        .members()
        .filter(|block| block["type"] == "text")
        .filter_map(|block| block["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_calls_and_shares_the_recorder_with_nested_tools() {
        let mut calls = NestedCalls::default();
        let (id, record) = calls.start("script", "read", &object! {path:"a"});
        assert_eq!(id, "script/1");
        let (nested, nested_record) = calls.start(&id, "bash", &object! {command:"ls"});
        assert_eq!(nested, "script/1/1");
        calls.finish(&nested, nested_record, false, "", Some(&object! {input:3,totalTokens:3,cost:{total:1.5}}));
        calls.finish(&id, record, true, "failed", None);
        let (snapshot, usage) = calls.take("script").unwrap();
        let snapshot = snapshot.unwrap();
        assert_eq!(snapshot["complete"], true);
        assert_eq!(snapshot["calls"][0]["id"], "script/1");
        assert_eq!(snapshot["calls"][0]["status"], "error");
        assert_eq!(snapshot["calls"][0]["error"], "failed");
        assert_eq!(snapshot["calls"][0]["arguments"]["path"], "a");
        assert_eq!(snapshot["calls"][1]["status"], "ok");
        assert_eq!(usage.unwrap()["totalTokens"], 3);
        assert!(calls.take("script").is_none());
    }

    #[test]
    fn drops_the_arguments_of_oversized_calls_and_marks_the_record_incomplete() {
        let mut calls = NestedCalls::default();
        let (id, record) = calls.start("script", "write", &object! {content:"x".repeat(9000)});
        calls.finish(&id, record, false, "", None);
        let (snapshot, _) = calls.take("script").unwrap();
        let snapshot = snapshot.unwrap();
        assert_eq!(snapshot["complete"], false);
        assert!(!snapshot["calls"][0].has_key("arguments"));
        assert!(snapshot["calls"][0]["argumentsBytes"].as_u64().unwrap() > 8192);
    }

    #[test]
    fn a_record_without_a_finished_call_is_incomplete() {
        let mut calls = NestedCalls::default();
        calls.start("script", "read", &Value::new_object());
        let (snapshot, usage) = calls.take("script").unwrap();
        assert_eq!(snapshot.unwrap()["complete"], false);
        assert!(usage.is_none());
    }
}
