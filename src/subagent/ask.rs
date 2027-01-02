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
/// A choice, and the coordinator's reason when it refused.
type Answer = (PromptChoice, Option<String>);
type Waiting = Option<Vec<(String, Sender<Answer>)>>;
static WAITING: Mutex<Waiting> = Mutex::new(Some(Vec::new()));

fn waiting() -> std::sync::MutexGuard<'static, Waiting> {
    WAITING.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn choice_word(choice: PromptChoice) -> &'static str {
    match choice {
        PromptChoice::AllowOnce => "allow",
        PromptChoice::AllowSession => "session",
        PromptChoice::AllowAlways => "always",
        PromptChoice::Deny => "deny",
    }
}

thread_local! {
    /// Set by the agent around its prompter call: true only when nothing but the
    /// permission mode asked (no ask rule, hook, room or plan step).
    static MODE_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Set by the agent around its prompter call: true when a yes covers this call only
    /// (an ask rule or a shared session asked), so "allow for the session" is not offered.
    static ONCE_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Why the parent's coordinator refused the last call, for the agent to read.
    /// Set by the agent while it checks a batch of calls that run together, when more
    /// than one of them can change files: each was judged before any of them ran.
    static BATCH_CHANGES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static REFUSAL: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Mark the next question as asked only because of the permission mode.
pub(crate) fn set_mode_only(mode_only: bool) {
    MODE_ONLY.with(|m| m.set(mode_only));
}

/// Mark the next question as one whose answer covers this call only.
pub(crate) fn set_once_only(once_only: bool) {
    ONCE_ONLY.with(|m| m.set(once_only));
}

/// Whether the question being asked offers no answer for the whole session.
pub(crate) fn once_only() -> bool {
    ONCE_ONLY.with(std::cell::Cell::get)
}

/// Mark the questions asked while checking a batch with more than one changing call.
pub(crate) fn set_batch_changes(batch: bool) {
    BATCH_CHANGES.with(|m| m.set(batch));
}

/// The coordinator's reason for the last refusal on this thread, once.
pub(crate) fn take_refusal() -> Option<String> {
    REFUSAL.with(|r| r.borrow_mut().take())
}

fn parse_choice(word: &Value) -> PromptChoice {
    match word.as_str() {
        Some("allow") => PromptChoice::AllowOnce,
        Some("session") => PromptChoice::AllowSession,
        Some("always") => PromptChoice::AllowAlways,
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
        let choice = parse_choice(&reply["choice"]);
        let reason = (choice == PromptChoice::Deny)
            .then(|| reply["reason"].as_str())
            .flatten()
            .map(|r| crate::interactive::strip_ansi_and_controls(r, false).chars().take(300).collect::<String>())
            .filter(|r| !r.trim().is_empty());
        let _ = list.remove(i).1.send((choice, reason));
    }
    true
}

/// Stdin closed: nobody can answer, so every question is denied.
pub(crate) fn parent_gone() {
    *waiting() = None;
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
            // Missing or false: the parent asks its user, never its own model.
            modeOnly: MODE_ONLY.with(|m| m.replace(false)),
            // True: a session answer would count for this call only, so it is not offered.
            onceOnly: once_only(),
            // True: other calls that can change files were sent with this one.
            batchChanges: BATCH_CHANGES.with(|m| m.get()),
        };
        if crate::rpc::write(request).is_err() {
            return Ok(PromptChoice::Deny);
        }
        loop {
            match answered.recv_timeout(Duration::from_millis(100)) {
                Ok((choice, refusal)) => {
                    REFUSAL.with(|r| *r.borrow_mut() = refusal);
                    return Ok(choice);
                }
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
        assert_eq!(answered.recv().unwrap(), (PromptChoice::Deny, None));

        let (answer, answered) = channel();
        waiting().as_mut().unwrap().push(("q2".into(), answer));
        assert!(deliver(r#"{"type":"permission_response","id":"q2","choice":"deny","reason":"Pushing was not part of the task.\u001b[2J"}"#));
        assert_eq!(answered.recv().unwrap(), (PromptChoice::Deny, Some("Pushing was not part of the task.".into())));
        let (answer, answered) = channel();
        waiting().as_mut().unwrap().push(("q3".into(), answer));
        assert!(deliver(r#"{"type":"permission_response","id":"q3","choice":"allow","reason":"ignored"}"#));
        assert_eq!(answered.recv().unwrap(), (PromptChoice::AllowOnce, None), "only a refusal carries a reason");

        let ask = child_prompter();
        parent_gone();
        let choice = ask(&json::JsonValue::Null, "bash", &object! {command:"true"}, "ask mode", &Default::default()).unwrap();
        assert_eq!(choice, PromptChoice::Deny);
    }
}
