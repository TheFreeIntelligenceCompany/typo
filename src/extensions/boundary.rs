//! Session drafts and projected context for Pi's pre-settlement extension boundary.
use crate::{Error, context, events::Events, session::Session, session_message};
use json::{JsonValue as Value, object};

pub(crate) fn append(session: &mut Session, draft: &Value) -> Result<(), Error> {
    let mut entry = object! {"type":draft["type"].clone()};
    let fields: &[&str] = match draft["type"].as_str() {
        Some("custom") => &["customType", "data"],
        Some("custom_message") => &["customType", "content", "display", "details"],
        Some("context_edit") => {
            let mut replacement = draft["replacement"].clone();
            if !draft.has_key("replacement")
                || (!replacement.is_null()
                    && !replacement["content"].is_string()
                    && !replacement["content"].is_array())
            {
                return Err(
                    "Context edit replacement must be null or contain string/array content".into(),
                );
            }
            let target = &draft["targetId"];
            let target_entry = session
                .branch_entries()
                .find(|entry| entry["id"] == *target)
                .ok_or_else(|| {
                    let id = if draft.has_key("targetId") {
                        super::oauth::js_string(target)
                    } else {
                        "undefined".to_owned()
                    };
                    if session
                        .transcript
                        .iter()
                        .any(|entry| entry["id"] == *target)
                    {
                        format!("Entry {id} is not on the active branch")
                    } else {
                        format!("Entry {id} not found")
                    }
                })?;
            if target_entry["type"] != "custom_message"
                && !(target_entry["type"] == "message"
                    && matches!(
                        target_entry["message"]["role"].as_str(),
                        Some("user" | "assistant" | "toolResult")
                    ))
            {
                return Err(
                    format!("Entry {target} does not contribute editable model content").into(),
                );
            }
            if matches!(
                target_entry["message"]["role"].as_str(),
                Some("assistant" | "toolResult")
            ) && replacement["content"].is_string()
            {
                replacement = object! {content:session_message::blocks(&replacement["content"])?};
            }
            entry["replacement"] = replacement;
            &["targetId"]
        }
        Some("compaction") => {
            let mut branch: Vec<_> = session.branch_entries().collect();
            branch.reverse();
            let projection = session_message::project_with_sources(branch.clone());
            entry["tokensBefore"] = context::projected_usage(&branch, &projection).tokens.into();
            entry["fromHook"] = true.into();
            if let Some(system) = session_message::current_system(projection.iter().map(|(_, m)| m))
            {
                entry["systemMessage"] = system;
            }
            &["summary", "firstKeptEntryId", "details", "usage"]
        }
        _ => return Ok(()),
    };
    for field in fields {
        if draft.has_key(field) {
            entry[*field] = draft[*field].clone();
        }
    }
    session.append_entry(entry)
}

fn llm_message(message: &Value) -> Result<Option<Value>, Error> {
    if matches!(
        message["role"].as_str(),
        Some("user" | "assistant" | "system" | "toolResult")
    ) {
        return Ok(Some(message.clone()));
    }
    let content = if message["role"] == "custom" && message["content"].is_array() {
        message["content"].clone()
    } else if let Some(decoded) = session_message::decode(message)? {
        session_message::blocks(&decoded["content"])?
    } else {
        return Ok(None);
    };
    Ok(Some(
        object! {role:"user",content:content,timestamp:message["timestamp"].clone()},
    ))
}

pub(crate) fn preview(
    session: &Session,
    drafts: &Value,
    sink: &Events,
    event: &str,
) -> Result<Value, Error> {
    if !drafts.is_array() {
        return Err("Expected an array of boundary entries".into());
    }
    let mut manager = session.boundary_preview();
    for draft in drafts.members() {
        append(&mut manager, draft)?;
    }
    let path = manager.transcript.iter().collect::<Vec<_>>();
    let mut projected = session_message::project_with_sources(path.clone())
        .into_iter()
        .peekable();
    let mut entries = Vec::new();
    let mut messages = Vec::new();
    let mut llm = Vec::new();
    for source in session_message::context_entries(path) {
        let mut group = Vec::new();
        while projected
            .peek()
            .is_some_and(|(e, _)| std::ptr::eq(*e, source))
        {
            let (_, m) = projected.next().unwrap();
            let wire = llm_message(&m)?;
            if let Some(wire) = wire {
                llm.push(wire);
            }
            group.push(m.clone());
            messages.push(m);
        }
        entries.push(object! {sourceEntry:source.clone(),messages:group});
    }
    let pending = if let Some(queue) = &sink.queue {
        queue.lock().unwrap().pending_messages()?
    } else {
        Vec::new()
    };
    let has_context = llm.iter().any(|m| m["role"] != "system");
    let assistant_last = llm.last().is_some_and(|m| m["role"] == "assistant");
    Ok(
        object! {contextEntries:entries, contextMessages:messages, llmMessages:llm,
        canContinue:(has_context && !assistant_last || (assistant_last || event == "turn_end") && !pending.is_empty()),pendingMessages:pending},
    )
}

pub(crate) fn report(
    sink: &Events,
    event: &str,
    path: &Value,
    message: String,
) -> Result<(), Error> {
    if sink.mode() == "rpc" {
        sink.emit(
            object! {"type":"extension_error",event:event,extensionPath:path.clone(),error:message},
        )
    } else {
        eprintln!("Extension error ({path}): {}", crate::interactive::strip_ansi_and_controls(&message, true));
        Ok(())
    }
}
