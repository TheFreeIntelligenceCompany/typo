//! Opening the panel from the chat: between turns, when the agent is free, and during a
//! turn, when only shared handles are. A panel that was open when a turn began or ended
//! is kept and opened again on the other side.

use super::{Cost, Outcome, Panel, Section, Source, Tone};
use crate::Error;
use crate::agent::Agent;
use crate::events::{EditorChange, Events};
use crate::interactive::tasks::TaskFilter;
use std::sync::Mutex;

/// What was asked for in the panel, to send as the next message.
static ASKED: Mutex<Option<String>> = Mutex::new(None);

/// A request from the panel waits to be sent.
pub(crate) fn asked() -> bool {
    ASKED.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

pub(crate) fn take_asked() -> Option<String> {
    ASKED.lock().unwrap_or_else(|e| e.into_inner()).take()
}

static KEPT: Mutex<Option<Panel>> = Mutex::new(None);

fn kept_slot() -> std::sync::MutexGuard<'static, Option<Panel>> {
    KEPT.lock().unwrap_or_else(|e| e.into_inner())
}

/// A panel waits to be opened again.
pub(crate) fn kept() -> bool {
    kept_slot().is_some()
}

/// `typo panel [section]`: the session starts with the panel open.
pub(crate) fn open_first(section: &str) -> Result<(), Error> {
    let section = Section::from_arg(section).ok_or_else(|| super::USAGE.replace("/panel", "typo panel"))?;
    *kept_slot() = Some(Panel::new(section, TaskFilter::All));
    Ok(())
}

/// Say something in the panel that waits.
pub(crate) fn tell_kept(text: &str) {
    if let Some(panel) = kept_slot().as_mut() {
        panel.notice = Some((Tone::Warn, text.to_owned()));
    }
}

/// `/panel [section]`, `/tasks [filter]`, `/shells` and `/peers ui`. None when it is not one of them;
/// an error is the usage.
pub(crate) fn parse(line: &str) -> Option<Result<(Section, TaskFilter), &'static str>> {
    let (name, arg) = line.trim().split_once(char::is_whitespace).unwrap_or((line.trim(), ""));
    match name.to_ascii_lowercase().as_str() {
        "/panel" => Some(Section::from_arg(arg).map(|s| (s, TaskFilter::All)).ok_or(super::USAGE)),
        "/tasks" | "/subagents" => {
            Some(TaskFilter::from_arg(arg).map(|f| (Section::Agents, f)).ok_or("Usage: /tasks [all|running|done|peers]"))
        }
        "/usage" if arg.trim().is_empty() => Some(Ok((Section::Usage, TaskFilter::All))),
        "/shells" if matches!(arg.trim(), "" | "list") => Some(Ok((Section::Now, TaskFilter::All))),
        "/peers" if matches!(arg.trim().to_ascii_lowercase().as_str(), "ui" | "open") => Some(Ok((Section::Agents, TaskFilter::Peers))),
        _ => None,
    }
}

/// Put text in front of what is already typed, cursor right after it.
fn in_front(text: &str, before: &str, after: &str) -> EditorChange {
    let rest = format!("{before}{after}");
    // A command replaces an unsent command of the same kind instead of stacking.
    let same = ["/skill:", "/loop "].iter().any(|kind| text.starts_with(kind) && rest.trim_start().starts_with(kind));
    let rest = if same { "" } else { rest.as_str() };
    EditorChange::Restore { text: format!("{text}{rest}"), cursor: text.len() + rest.len() }
}

/// Between turns. `run` performs a slash command and returns what it said.
pub(crate) fn idle(
    agent: &mut Agent,
    sink: &Events,
    section: Section,
    filter: TaskFilter,
    mut run: impl FnMut(&mut Agent, &str) -> Result<String, Error>,
) -> Result<(), Error> {
    let mut panel = kept_slot().take().unwrap_or_else(|| Panel::new(section, filter));
    let draft = sink.editor_context();
    let part = |key: &str| draft[key].as_str().unwrap_or_default().to_owned();
    let drafting = !(part("before") + &part("after")).is_empty();
    loop {
        // An agent asked something while a command ran: never cover its question.
        while crate::working_indicator::open_dialogs() > 0 && !sink.shutdown_requested() {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        agent.sync_delegation_policy();
        let mut fresh = || {
            agent.settle_mcp(sink).ok()?;
            let mut src = Source { drafting, ..Source::from_agent(agent) };
            if let Some(session) = &agent.session {
                src.cost = Cost::of(session, |provider, model| agent.model_cache_read_price(provider, model));
            }
            Some(src)
        };
        let src = fresh().ok_or("The panel could not read the session.")?;
        match panel.run(src, &mut fresh)? {
            Outcome::Close => return Ok(()),
            Outcome::Leave => {
                *kept_slot() = Some(panel);
                return Ok(());
            }
            Outcome::Draft(text) => {
                sink.edit_draft(in_front(&text, &part("before"), &part("after")));
                return Ok(());
            }
            Outcome::Ask(text) => {
                *ASKED.lock().unwrap_or_else(|e| e.into_inner()) = Some(text);
                return Ok(());
            }
            Outcome::Command(command) => {
                panel.notice = Some(match run(agent, &command) {
                    Ok(said) => (Tone::Good, said),
                    Err(e) => (Tone::Bad, e.to_string()),
                })
                .filter(|(_, text)| !text.trim().is_empty());
            }
        }
    }
}

/// During a turn. Commands that need the agent are added to `commands`, which run when
/// the turn ends. Returns changes to the draft.
pub(crate) fn live(
    src: &Source,
    cost: Cost,
    asked: Option<(Section, TaskFilter)>,
    draft: (&str, &str),
    commands: &mut Vec<String>,
) -> Vec<EditorChange> {
    let kept = kept_slot().take();
    let Some(mut panel) = kept.or_else(|| asked.map(|(section, filter)| Panel::new(section, filter))) else {
        return Vec::new();
    };
    let src = Source { cost, ..src.clone() };
    let _ = crate::working_indicator::dialog(true);
    let outcome = panel.run(src, &mut || None);
    let _ = crate::working_indicator::dialog(false);
    // A request made here is answered in the chat, so the panel does not come back over it.
    let asked = panel.queued.iter().any(|c| !c.starts_with('/'));
    commands.append(&mut panel.queued);
    match outcome {
        Ok(Outcome::Leave) if !asked => *kept_slot() = Some(panel),
        Ok(Outcome::Draft(text)) => return vec![in_front(&text, draft.0, draft.1)],
        _ => {}
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_open_the_section_they_name() {
        let open = |line| parse(line).map(|r| r.map(|(s, f)| (s.name(), f)));
        assert_eq!(open("/panel"), Some(Ok(("Now", TaskFilter::All))));
        assert_eq!(open("/panel MCP"), Some(Ok(("MCP", TaskFilter::All))));
        assert_eq!(open("/tasks done"), Some(Ok(("Agents", TaskFilter::Done))));
        assert_eq!(open("/peers ui"), Some(Ok(("Agents", TaskFilter::Peers))));
        assert_eq!(open("/shells"), Some(Ok(("Now", TaskFilter::All))));
        assert_eq!(open("/usage"), Some(Ok(("Usage", TaskFilter::All))));
        assert!(open("/shells start ls").is_none() && open("/shells stop all").is_none());
        assert!(open("/panel nope").unwrap().is_err());
        assert!(open("/peers on").is_none() && open("/panels").is_none());
    }

    #[test]
    fn a_skill_goes_in_front_of_the_draft() {
        let text = |c| match c {
            EditorChange::Restore { text, cursor } => (text, cursor),
            _ => unreachable!(),
        };
        assert_eq!(text(in_front("/skill:a ", "fix ", "it")), ("/skill:a fix it".to_owned(), 15));
        assert_eq!(text(in_front("/skill:a ", "/skill:b ", "")).0, "/skill:a ");
        assert_eq!(text(in_front("/skill:a ", "/tmp/x is broken", "")).0, "/skill:a /tmp/x is broken");
    }
}
