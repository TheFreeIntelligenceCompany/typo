//! Test-only, data-driven runner for the pinned Pi 1.0.0 `stdin-buffer` suite.
//!
//! `tests/reference/upstream-suites/stdin-buffer-suite.py` records the
//! TypeScript test's operations and emitted events, converts them to the JSON
//! consumed here, and compares the result with [`crate::stdin_buffer`] plus
//! the production key decoder. No terminal or process is started.
use crate::stdin_buffer::{Event, Options, StdinBuffer};
use crate::terminal::{EditKey, Key, Mode, decode_escape_sequence};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use json::JsonValue as Value;

fn decode_base64(value: &str) -> Vec<u8> {
    STANDARD.decode(value).expect("valid base64 fixture")
}

fn strings(values: &[String]) -> Value {
    let mut array = Value::new_array();
    for value in values {
        array.push(value.as_str()).unwrap();
    }
    array
}

fn push_events(steps: &mut Value, events: Vec<Event>) {
    for event in events {
        let (kind, data) = match event {
            Event::Data(data) => ("data", data),
            Event::Paste(data) => ("paste", data),
        };
        steps
            .push(json::object! {
                op: "event",
                kind: kind,
                data: data,
            })
            .unwrap();
    }
}

/// Fire every timer due by `at`, in deadline order, exactly once. Keeping all
/// buffers alive matters because a test can create a second buffer while a
/// timer on the first is still pending.
fn advance_all(buffers: &mut [Option<StdinBuffer>], at: u64, steps: &mut Value) {
    loop {
        let mut chosen = None;
        let mut earliest = u64::MAX;
        for (index, buffer) in buffers.iter().enumerate() {
            if let Some(deadline) = buffer.as_ref().and_then(StdinBuffer::deadline) {
                if deadline <= at && deadline < earliest {
                    earliest = deadline;
                    chosen = Some(index);
                }
            }
        }
        let Some(index) = chosen else {
            break;
        };
        let (flushed, events) = buffers[index]
            .as_mut()
            .expect("chosen buffer")
            .advance_with_flush(at);
        if let Some(sequences) = flushed {
            steps
                .push(json::object! {
                    op: "flush",
                    result: strings(&sequences),
                })
                .unwrap();
        }
        push_events(steps, events);
    }
}

fn options(op: &Value) -> Options {
    Options {
        timeout: op["options"]["timeout"].as_u64(),
        escape_timeout: op["options"]["escapeTimeout"].as_u64(),
    }
}

fn matches_key(data: &[u8], key: &str) -> bool {
    let decoded = decode_escape_sequence(data, Mode::InlineEditor);
    match key {
        // Pi's `matchesKey(sequence, "escape")` for the lone-ESC case.
        "escape" => decoded == Key::Cancel,
        // In the editor, Pi maps ESC+CR to the follow-up/newline action.
        "alt+enter" => decoded == Key::Edit(EditKey::FollowUp),
        other => panic!("unsupported matchesKey id {other:?}"),
    }
}

#[test]
#[ignore = "driven by tests/reference/upstream-suites/stdin-buffer-suite.py"]
fn upstream_suite_adapter() {
    let inputs = std::fs::read_to_string(
        std::env::var_os("PI_UPSTREAM_INPUTS").expect("PI_UPSTREAM_INPUTS"),
    )
    .expect("read inputs");
    let inputs = json::parse(&inputs).expect("parse inputs");
    let mut cases = Value::new_array();

    for case in inputs["cases"].members() {
        let mut buffers: Vec<Option<StdinBuffer>> = Vec::new();
        let mut current = None;
        let mut steps = Value::new_array();

        for op in case["ops"].members() {
            let at = op["at"].as_u64().unwrap_or(0);
            advance_all(&mut buffers, at, &mut steps);
            match op["op"].as_str().expect("op name") {
                "construct" => {
                    buffers.push(Some(StdinBuffer::new(options(op))));
                    current = Some(buffers.len() - 1);
                    steps
                        .push(json::object! {
                            op: "construct",
                            options: op["options"].clone(),
                        })
                        .unwrap();
                }
                "process" => {
                    let index = current.expect("buffer constructed");
                    let buffer = buffers[index].as_mut().expect("live buffer");
                    let (arg, events) = if let Some(b64) = op["data_b64"].as_str() {
                        (
                            json::object! { buffer: b64 },
                            buffer.process_bytes(&decode_base64(b64), at),
                        )
                    } else {
                        let text = op["text"].as_str().expect("process text");
                        (Value::String(text.to_owned()), buffer.process_str(text, at))
                    };
                    let mut args = Value::new_array();
                    args.push(arg).unwrap();
                    steps
                        .push(json::object! {
                            op: "process",
                            args: args,
                        })
                        .unwrap();
                    push_events(&mut steps, events);
                }
                "getBuffer" => {
                    let result = buffers[current.expect("buffer constructed")]
                        .as_ref()
                        .expect("live buffer")
                        .get_buffer()
                        .to_owned();
                    steps
                        .push(json::object! {
                            op: "getBuffer",
                            result: result,
                        })
                        .unwrap();
                }
                "flush" => {
                    let result = buffers[current.expect("buffer constructed")]
                        .as_mut()
                        .expect("live buffer")
                        .flush();
                    steps
                        .push(json::object! {
                            op: "flush",
                            result: strings(&result),
                        })
                        .unwrap();
                }
                "clear" => {
                    buffers[current.expect("buffer constructed")]
                        .as_mut()
                        .expect("live buffer")
                        .clear();
                    steps.push(json::object! { op: "clear" }).unwrap();
                }
                "destroy" => {
                    buffers[current.expect("buffer constructed")]
                        .as_mut()
                        .expect("live buffer")
                        .destroy();
                    steps.push(json::object! { op: "destroy" }).unwrap();
                }
                "wait" => {}
                "matchesKey" => {
                    let data = decode_base64(op["data_b64"].as_str().expect("matches data"));
                    let key = op["key"].as_str().expect("matches key id");
                    steps
                        .push(json::object! {
                            op: "matchesKey",
                            args: op["args"].clone(),
                            result: matches_key(&data, key),
                        })
                        .unwrap();
                }
                other => panic!("unsupported stdin-buffer operation {other:?}"),
            }
        }

        advance_all(
            &mut buffers,
            case["end"].as_u64().expect("case end time"),
            &mut steps,
        );
        cases
            .push(json::object! {
                index: case["index"].clone(),
                title: case["title"].clone(),
                steps: steps,
            })
            .unwrap();
    }

    std::fs::write(
        std::env::var_os("PI_UPSTREAM_OUTPUTS").expect("PI_UPSTREAM_OUTPUTS"),
        json::object! { cases: cases }.dump(),
    )
    .expect("write outputs");
}
