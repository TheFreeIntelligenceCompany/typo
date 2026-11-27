//! Model lifecycle events from the router's SSE subscription.
use super::Client;
use crate::Error;
use json::JsonValue as Value;
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Stdio},
    sync::mpsc::{self, Receiver},
};

pub(crate) struct Watcher {
    child: Child,
    events: Receiver<Value>,
}
impl Watcher {
    pub(crate) fn poll(&self) -> Option<Value> {
        self.events.try_recv().ok()
    }
}
impl Drop for Watcher {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub(crate) fn open(client: &Client) -> Result<Watcher, Error> {
    let mut config = String::from("header = \"Accept: text/event-stream\"\n");
    if let Some(key) = &client.key {
        if key.chars().any(char::is_control) {
            return Err("Invalid llama.cpp API key".into());
        }
        config.push_str(&format!(
            "header = {}\n",
            crate::provider::config_value(&format!("Authorization: Bearer {key}"))
        ));
    }
    let child = crate::process_env::command("curl")
        .args([
            "--disable",
            "--silent",
            "--fail",
            "--globoff",
            "--no-buffer",
            "--connect-timeout",
            "15",
            "--config",
            "-",
            "--url",
        ])
        .arg(format!("{}/models/sse", client.url))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let (tx, events) = mpsc::sync_channel(128);
    let mut watcher = Watcher { child, events };
    watcher
        .child
        .stdin
        .take()
        .ok_or("Missing SSE input")?
        .write_all(config.as_bytes())?;
    let reader = BufReader::new(watcher.child.stdout.take().ok_or("Missing SSE output")?);
    std::thread::Builder::new()
        .name("llama-router-events".into())
        .spawn(move || {
            let mut data = String::new();
            for line in reader.lines().map_while(Result::ok) {
                if line.is_empty() {
                    if let Ok(event) = json::parse(&data)
                        && event["event"].is_string()
                        && tx.send(event).is_err()
                    {
                        break;
                    }
                    data.clear();
                } else if let Some(field) = line.strip_prefix("data:") {
                    if !data.is_empty() {
                        data.push('\n');
                    }
                    data.push_str(field.trim_start());
                }
            }
        })?;
    Ok(watcher)
}
