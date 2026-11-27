use json::{JsonValue, object};

pub fn tool_calls(mut calls: Vec<JsonValue>) -> String {
    for (index, call) in calls.iter_mut().enumerate() {
        call["index"] = index.into();
    }
    let delta = object! {tool_calls:calls};
    let choice = object! {delta:delta,finish_reason:"tool_calls"};
    let packet = object! {choices:vec![choice]};
    format!("data: {}\n\n", packet.dump())
}
