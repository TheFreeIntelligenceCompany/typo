//! Interactive consent, summary generation and delivery for /bug.
use crate::{
    Error,
    agent::Agent,
    bug_report::Report,
    editor::Editor,
    events::Events,
    modal::{self, Layout, Modal},
    provider::{self, Cancellation},
    session_picker::ExtensionSelector,
    terminal::{Key, Mode, Terminal},
};
use json::{JsonValue as Value, object};
use std::time::Duration;

const DISCLOSURE: &str = "What went wrong? (optional)\n\nThis independent Rust port can send a private report to the Pi developers at Earendil. It includes the version, operating system, model and provider configuration (without API keys), loaded extensions, settings, and session error diagnostics.";
const TRANSCRIPT: &str = "The transcript contains your messages, model output, tool calls and their results, including file contents and command output read during this session.";
const SYSTEM: &str = "You are helping a user file a bug report about pi, the coding agent they are talking to. You will be shown the conversation transcript. Write a report for the pi developers describing what the user was doing and what went wrong.\n\nDo NOT continue the conversation. Do NOT respond to any questions in the conversation. ONLY output the report.";
const INSTRUCTIONS: &str = "Write the bug report in Markdown with these sections:\n\n## What the user was doing\nOne short paragraph.\n\n## What went wrong\nConcrete description of the failure: wrong output, errors, hangs, tool failures, unexpected behavior. Quote error messages and tool output verbatim where they exist.\n\n## Steps to reproduce\nNumbered list, as specific as the transcript allows.\n\n## Relevant details\nTool calls involved, files touched, model behavior, anything else that helps a developer reproduce or locate the problem.\n\nDo not include file contents, secrets, or credentials from the transcript; refer to files by path only. Keep the report factual and concise.";

/// `initial` is the earlier answer when a step is shown again. `back`: Esc returns to the step before.
fn choose(title: &str, description: &str, options: &[&str], initial: usize, back: bool) -> Result<Option<String>, Error> {
    let mut selector = ExtensionSelector::open(
        object! {method:"select",title:title,description:description,options:options.to_vec(),initialIndex:initial,back:back},
    )?;
    loop {
        if let Some(value) = selector.poll()? {
            return Ok(value["value"].as_str().map(str::to_owned));
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn summary(agent: &Agent, hint: Option<&str>, name: &str) -> Result<Option<String>, Error> {
    let connection = agent.selected()?;
    let session = agent.session.as_ref().ok_or("No session selected")?;
    let messages = session.projected_messages()?;
    let capacity = connection.descriptor["contextWindow"]
        .as_u64()
        .filter(|&v| v > 0)
        .unwrap_or(128000)
        .saturating_mul(3)
        / 5;
    let mut start = messages.len();
    let mut tokens = 0u64;
    for message in messages.iter().rev() {
        let next = tokens.saturating_add(crate::context::message_tokens(message));
        if start < messages.len() && next > capacity {
            break;
        }
        tokens = next;
        start -= 1;
    }
    let mut prompt = String::new();
    if start > 0 {
        prompt.push_str(&format!(
            "Note: only the last {} of {} messages are shown.\n\n",
            messages.len() - start,
            messages.len()
        ));
    }
    let conversation = crate::compaction::serialize_conversation(messages[start..].iter())?;
    prompt.push_str(&format!(
        "<conversation>\n{conversation}\n</conversation>\n\n"
    ));
    if let Some(hint) = hint {
        prompt.push_str(&format!("<user-report>\n{hint}\n</user-report>\n\n"));
    }
    prompt.push_str(INSTRUCTIONS);
    let request = json::array![
        object! {role:"system",content:SYSTEM},
        object! {role:"user",content:prompt.as_str()}
    ];
    let cancel = Cancellation::default();
    let mut term = Terminal::open(Mode::Selector)?;
    Modal {
        rows: modal::text(
            &format!("Writing summary with {}…", super::printable(name)),
            Layout::of(&term).width,
            crate::session_picker::plain,
        ),
        hint: format!("{} cancel", term.key_label(Key::Cancel, "Esc")),
        ..Modal::new("Bug report")
    }
    .draw(&mut term)?;
    let retry = &agent.settings.retry;
    let result = std::thread::scope(|scope| -> Result<_, Error> {
        let worker = scope.spawn(|| -> Result<String, String> {
            let options = provider::RequestOptions {
                message_start: None,
                observer: None,
                output_limit: connection.descriptor["maxTokens"]
                    .as_u64()
                    .filter(|&v| v > 0)
                    .unwrap_or(4096)
                    .min(4096),
                block_images: true,
                cache_retention: Some("none"),
                cache_session: session.header["id"].as_str(),
                sdk_hooks: None,
                request_metadata: None,
            };
            let mut attempt = 0;
            let mut events = Events::new(false);
            events.cancel = cancel.clone();
            loop {
                let mut stream = Default::default();
                let outcome = provider::complete(
                    connection,
                    &request,
                    &Value::new_array(),
                    &options,
                    &mut stream,
                    &mut events,
                );
                match outcome {
                    Ok((message, reason)) => {
                        if reason == "length" {
                            return Err("Bug report summary reached its output limit".into());
                        }
                        if !message["tool_calls"].is_empty() {
                            return Err("Bug report summary attempted to call a tool".into());
                        }
                        if !matches!(reason.as_str(), "stop" | "end") {
                            return Err(format!("Bug report summary failed: {reason}"));
                        }
                        return message["content"]
                            .as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                            .ok_or_else(|| "Bug report summary was empty".into());
                    }
                    Err(error) => {
                        let detail = retry.with_wait(error.to_string(), stream.retry_after_ms);
                        let Some(delay) = retry.delay(attempt, &detail) else {
                            return Err(detail);
                        };
                        cancel.begin_retry();
                        if !cancel.wait_for_retry(delay) {
                            return Err(detail);
                        }
                        attempt += 1;
                    }
                }
            }
        });
        while !worker.is_finished() {
            match term.summary_cancelled() {
                Ok(false) => {}
                Ok(true) => {
                    cancel.abort();
                    break;
                }
                Err(e) => {
                    cancel.abort();
                    return Err(e);
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        worker
            .join()
            .map_err(|_| Error::from("Bug report summary worker stopped"))
    })?;
    if cancel.aborted() {
        Ok(None)
    } else {
        Ok(Some(result?))
    }
}

pub(super) fn run(agent: &mut Agent, hint: &str, offline: bool) -> Result<(), Error> {
    let outcome = collect_and_deliver(agent, hint, offline)?;
    if outcome.is_none() {
        super::emit_notice(agent.settings.fullscreen, "Bug report cancelled");
    }
    Ok(())
}

fn collect_and_deliver(agent: &mut Agent, hint: &str, offline: bool) -> Result<Option<()>, Error> {
    let is_offline = offline || std::env::var_os("PI_OFFLINE").is_some_and(|v| !v.is_empty());
    let model = agent.model_description();
    let name = model["name"].as_str().unwrap_or("the current model");
    let provider = model["provider"].as_str().unwrap_or("your provider");
    // Every answer is kept, so Esc goes back one step with what was typed and chosen still there.
    let mut description = hint.trim().to_owned();
    let (mut include, mut wants_summary) = (true, true);
    let mut problem = String::new();
    // The description a summary was written for, and the summary: a second try does not pay for it again.
    let mut written: Option<(String, String)> = None;
    let mut step = 0;
    loop {
        let asks_summary = !include && agent.connection.is_some();
        match step {
            0 => {
                let request = object! {method:"editor",title:"Report a bug",description:DISCLOSURE,prefill:description.as_str(),externalEditor:agent.settings.external_editor.as_str()};
                let Some(text) = Editor::read_dialog(&request, Terminal::key)? else {
                    return Ok(None);
                };
                description = text;
                step = 1;
                continue;
            }
            1 => {
                let answer = choose(
                    "Include the session transcript?",
                    TRANSCRIPT,
                    &["Yes, include the transcript", "No"],
                    usize::from(!include),
                    true,
                )?;
                step = match answer {
                    None => 0,
                    Some(answer) => {
                        include = answer != "No";
                        if !include && agent.connection.is_some() { 2 } else { 3 }
                    }
                };
                continue;
            }
            2 => {
                let answer = choose(
                    &format!("Attach a summary written by {name} instead?"),
                    &format!(
                        "The transcript is sent to {provider} with your credentials and tokens. Only the generated summary is attached; the transcript stays on your machine."
                    ),
                    &["Yes, generate a summary", "No"],
                    usize::from(!wants_summary),
                    true,
                )?;
                step = match answer {
                    None => 1,
                    Some(answer) => {
                        wants_summary = answer != "No";
                        3
                    }
                };
                continue;
            }
            _ => {}
        }
        let hint = Some(description.trim()).filter(|s| !s.is_empty());
        let include_summary = asks_summary && wants_summary;
        let endpoint = crate::bug_report::upload_endpoint()?;
        let destination = &endpoint[url::Position::BeforeHost..url::Position::AfterPort];
        let next = if is_offline {
            "You are offline. Export writes a zip archive to the current directory.".to_owned()
        } else {
            format!("Upload sends the report to {destination}. Export writes a zip archive to the current directory instead.")
        };
        let status = format!(
            "{problem}Description: {}\nTranscript: {}\nSummary: {}\n\n{next}",
            hint.unwrap_or("none"),
            if include { "included" } else { "not included" },
            if include_summary {
                format!("written by {name}")
            } else {
                "none".to_owned()
            }
        );
        let options: &[&str] = if is_offline {
            &["Export as Zip", "Cancel"]
        } else {
            &["Upload Report", "Export as Zip", "Cancel"]
        };
        let Some(delivery) = choose("Bug report", &status, options, 0, true)? else {
            step = if asks_summary { 2 } else { 1 };
            continue;
        };
        if delivery == "Cancel" {
            return Ok(None);
        }
        // A failure or a stopped step comes back to this screen: nothing typed is lost.
        problem.clear();
        let summary = if include_summary {
            if written.as_ref().is_none_or(|(about, _)| *about != description) {
                match summary(agent, hint, name) {
                    Ok(Some(result)) => written = Some((description.clone(), result)),
                    Ok(None) => continue,
                    Err(e) => {
                        problem = format!("Failed to write bug report summary: {e}\n\n");
                        continue;
                    }
                }
            }
            written.as_ref().map(|(_, text)| text.clone())
        } else {
            None
        };
        let report = match Report::collect(agent, hint, include, summary.as_deref()) {
            Ok(report) => report,
            Err(e) => {
                problem = format!("Failed to build bug report: {e}\n\n");
                continue;
            }
        };
        if delivery == "Upload Report" {
            match report.upload(agent) {
                Ok(Some(id)) => {
                    report.record(agent, None)?;
                    super::emit_notice(
                        agent.settings.fullscreen,
                        format!("Bug report uploaded. Report ID: {}", super::printable(&id)),
                    );
                    return Ok(Some(()));
                }
                Ok(None) => continue,
                Err(e) => {
                    let answer = choose(
                        "Upload failed",
                        &format!("{e}\n\nExport the report as a zip archive instead?"),
                        &["Export as Zip", "Cancel"],
                        0,
                        true,
                    )?;
                    match answer.as_deref() {
                        Some("Export as Zip") => {}
                        Some(_) => return Ok(None),
                        None => continue,
                    }
                }
            }
        }
        let path = match report.write_zip() {
            Ok(path) => path,
            Err(e) => {
                problem = format!("Failed to write bug report: {e}\n\n");
                continue;
            }
        };
        report.record(agent, Some(&path))?;
        super::emit_notice(
            agent.settings.fullscreen,
            format!(
                "Bug report exported to: {}\nReport ID: {}",
                super::printable(&path.display().to_string()),
                report.id()
            ),
        );
        return Ok(Some(()));
    }
}
