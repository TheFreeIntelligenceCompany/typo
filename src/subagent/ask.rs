//! A delegated child asks its parent's user before a call that needs approval.
//! The child writes `permission_request` on its RPC stdout and waits for
//! `permission_response` on stdin. Anything but an explicit yes is a denial.

use crate::agent::PermissionPrompter;
use crate::permissions::PromptChoice;
use json::{JsonValue as Value, object};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Set only for a child whose parent has a user to ask.
pub(crate) const ENV_SUBAGENT_ASK: &str = "TYPO_SUBAGENT_ASK";

/// Child side: questions waiting for an answer; `None` once the parent is gone.
static WAITING: Mutex<Option<Vec<(String, Sender<PromptChoice>)>>> = Mutex::new(Some(Vec::new()));

fn waiting() -> std::sync::MutexGuard<'static, Option<Vec<(String, Sender<PromptChoice>)>>> {
    WAITING.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn choice_word(choice: PromptChoice) -> &'static str {
    match choice {
        PromptChoice::AllowOnce => "allow",
        PromptChoice::AllowSession => "session",
        PromptChoice::Deny => "deny",
    }
}

fn parse_choice(word: &Value) -> PromptChoice {
    match word.as_str() {
        Some("allow") => PromptChoice::AllowOnce,
        Some("session") => PromptChoice::AllowSession,
        _ => PromptChoice::Deny,
    }
}

/// Take an answer off stdin. True when the line was one.
pub(crate) fn deliver(line: &str) -> bool {
    if !line.contains("permission_response") {
        return false;
    }
    let Ok(reply) = json::parse(line) else {
        return false;
    };
    if reply["type"] != "permission_response" {
        return false;
    }
    if let Some(list) = waiting().as_mut()
        && let Some(i) = list.iter().position(|(id, _)| reply["id"] == id.as_str())
    {
        let _ = list.remove(i).1.send(parse_choice(&reply["choice"]));
    }
    true
}

/// Stdin closed: nobody can answer, so every question is denied.
pub(crate) fn parent_gone() {
    *waiting() = None;
}

/// This process is an agent that could ask its parent, and the parent is gone.
pub(crate) fn lost_parent() -> bool {
    std::env::var_os(ENV_SUBAGENT_ASK).is_some() && waiting().is_none()
}

/// The child's approval prompt.
pub(crate) fn child_prompter() -> PermissionPrompter {
    Arc::new(|_, tool, arguments, reason, cancel| {
        let id = crate::session::uuid_v4()?;
        let (answer, answered) = channel();
        match waiting().as_mut() {
            Some(list) => list.push((id.clone(), answer)),
            None => return Ok(PromptChoice::Deny),
        }
        let request = object! {
            "type": "permission_request",
            id: id,
            toolName: tool,
            args: arguments.clone(),
            reason: reason,
        };
        if crate::rpc::write(request).is_err() {
            return Ok(PromptChoice::Deny);
        }
        loop {
            match answered.recv_timeout(Duration::from_millis(100)) {
                Ok(choice) => return Ok(choice),
                Err(RecvTimeoutError::Timeout) if !cancel.aborted() => {}
                Err(_) => return Ok(PromptChoice::Deny),
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_explicit_yes_allows_and_a_lost_parent_denies() {
        let (answer, answered) = channel();
        waiting().as_mut().unwrap().push(("q1".into(), answer));
        assert!(!deliver(r#"{"type":"prompt","message":"permission_response"}"#));
        assert!(deliver(r#"{"type":"permission_response","id":"other","choice":"allow"}"#));
        assert!(answered.try_recv().is_err(), "an answer to another question");
        assert!(deliver(r#"{"type":"permission_response","id":"q1","choice":"yes please"}"#));
        assert_eq!(answered.recv().unwrap(), PromptChoice::Deny);

        let ask = child_prompter();
        parent_gone();
        let choice = ask(&json::JsonValue::Null, "bash", &object! {command:"true"}, "ask mode", &Default::default()).unwrap();
        assert_eq!(choice, PromptChoice::Deny);
    }
}
