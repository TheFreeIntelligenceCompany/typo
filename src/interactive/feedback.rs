//! Interactive `/feedback` modal UI: runs post-session triage, displays the
//! scrollable Markdown report in Typo's standard [`crate::modal::Modal`], and
//! lets the user copy/share the document or preview & save a prevention skill.

use super::{Agent, Error, Events, emit_notice, provider_setup, strip_ansi_and_controls};
use json::JsonValue as Value;
use crate::{
    provider::Cancellation,
    feedback::{
        DraftSkill, TriageReport, draft_prevention_skill, resolve_skill_path, sanitize_skill_name,
        triage_session, write_prevention_skill,
    },
    modal::{Layout, Modal},
    session_picker::{confirm, position, select_dialog},
    terminal::{Key, Mode, Terminal},
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum FeedbackMode<'a> {
    Triage(&'a str),
    FreePiSend(&'a str),
}

fn parse_feedback_arg(trimmed: &str, free_mode: bool) -> Result<FeedbackMode<'_>, Error> {
    if trimmed.is_empty() {
        return Ok(FeedbackMode::Triage(""));
    }
    let (head, rest) = trimmed
        .split_once(char::is_whitespace)
        .map(|(h, r)| (h, r.trim()))
        .unwrap_or((trimmed, ""));
    let low = head.to_ascii_lowercase();
    if low == "send" {
        if !free_mode {
            return Err("Sending FreePi feedback needs FreePi mode. Run /free on.".into());
        }
        if rest.is_empty() {
            return Err("Usage: /feedback send <message>".into());
        }
        return Ok(FeedbackMode::FreePiSend(rest));
    }
    if low == "triage" {
        return Ok(FeedbackMode::Triage(rest));
    }
    if free_mode {
        Ok(FeedbackMode::FreePiSend(trimmed))
    } else {
        Ok(FeedbackMode::Triage(trimmed))
    }
}

pub(super) fn run(
    agent: &mut Agent,
    fullscreen: bool,
    raw_arg: &str,
    sink: &Events,
) -> Result<(), Error> {
    let free = agent
        .connection
        .as_ref()
        .is_some_and(|c| crate::freepi::is_freepi_provider(&c.provider));
    let focus = match parse_feedback_arg(raw_arg.trim(), free)? {
        FeedbackMode::FreePiSend(msg) => {
            if let Some(output) = crate::freepi::commands::handle_for_mode("feedback", msg, true)? {
                emit_notice(fullscreen, output);
            }
            return Ok(());
        }
        FeedbackMode::Triage(focus) => focus,
    };

    let report = request(agent, sink, "Triaging the session · Esc to cancel", |agent, cancel, usage| {
        triage_session(agent, focus, cancel, usage)
    })?;

    #[cfg(any(unix, windows))]
    {
        let mut note = None;
        loop {
            match show_report_modal(&report, note.take().as_deref())? {
                ReportAction::Share => {
                    let copied = crate::clipboard::copy(&report.markdown).is_ok();
                    let copy_note = if copied {
                        "Copied report to clipboard. "
                    } else {
                        ""
                    };
                    emit_notice(
                        fullscreen,
                        crate::canvas::success(&format!(
                            "{copy_note}Saved triage report to {}",
                            report.saved_path.display()
                        )),
                    );
                    return Ok(());
                }
                ReportAction::CreateSkill => {
                    // Esc in any step returns to the report modal instead of discarding the flow.
                    let Some(skill_name) = provider_setup::prompt_field_with_initial(
                        "Create prevention skill",
                        "Skill name (lowercase kebab-case)",
                        "session-lessons",
                        &report.suggested_skill_name,
                        false,
                        false,
                        |v| {
                            if sanitize_skill_name(v).is_empty() {
                                Err("Enter a short skill name.".into())
                            } else {
                                Ok(())
                            }
                        },
                    )? else {
                        continue;
                    };

                    let mut scope_options =
                        vec!["User (~/.typo/agent/skills/) — applies to all projects"];
                    if agent.prompt_resources.trusted {
                        scope_options
                            .push("Project (.pi/skills/) — applies only to this repository");
                    }
                    let Some(scope_choice) =
                        select_dialog("Where should this skill be saved?", &scope_options)?
                    else {
                        continue;
                    };
                    let project_scope = scope_choice.starts_with("Project");
                    // A failure here returns to the report, which is already paid for.
                    let drafted = resolve_skill_path(agent, &skill_name, project_scope).and_then(|dest| {
                        let draft = request(agent, sink, "Drafting the skill · Esc to cancel", |agent, cancel, usage| {
                            draft_prevention_skill(agent, &report, &skill_name, cancel, usage)
                        })?;
                        Ok((dest, draft))
                    });
                    let (dest, draft) = match drafted {
                        Ok(drafted) => drafted,
                        Err(error) => {
                            note = Some(skill_failed(&error));
                            continue;
                        }
                    };

                    if !show_skill_preview_modal(&draft, &dest)? {
                        continue;
                    }
                    let exists = dest.exists();
                    if exists
                        && !confirm(&format!(
                            "Skill already exists at {}. Replace it?",
                            dest.display()
                        ))?
                    {
                        continue;
                    }
                    if let Err(error) = write_prevention_skill(&dest, &draft.content, exists) {
                        note = Some(skill_failed(&error));
                        continue;
                    }
                    emit_notice(
                        fullscreen,
                        crate::canvas::success(&format!(
                            "Created skill at {} (run /reload to activate). Triage doc: {}",
                            dest.display(),
                            report.saved_path.display()
                        )),
                    );
                    return Ok(());
                }
                ReportAction::Close => {
                    emit_notice(
                        fullscreen,
                        crate::canvas::muted(&format!(
                            "Saved triage report to {}",
                            report.saved_path.display()
                        )),
                    );
                    return Ok(());
                }
            }
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        emit_notice(
            fullscreen,
            format!(
                "Saved triage report ({}) to {}",
                report.model_used,
                report.saved_path.display()
            ),
        );
        Ok(())
    }
}

/// One model request: within the spending limit, its cost saved, with the working line shown
/// and Esc or Ctrl+C stopping it.
fn request<T>(
    agent: &mut Agent,
    sink: &Events,
    label: &str,
    work: impl FnOnce(&Agent, &Cancellation, &mut Vec<Value>) -> Result<T, Error>,
) -> Result<T, Error> {
    agent.new_spend_run();
    agent.check_spend_limit(sink)?;
    let mut usage = Vec::new();
    // Its own, so an earlier cancel cannot stop this one.
    let cancel = Cancellation::default();
    let done = waiting(label, &cancel, || work(agent, &cancel, &mut usage));
    if let Some(session) = agent.session.as_mut() {
        for entry in usage {
            session.append_entry(entry)?;
        }
    }
    done
}

fn waiting<T>(label: &str, cancel: &Cancellation, work: impl FnOnce() -> T) -> T {
    #[cfg(any(unix, windows))]
    let before = crate::working_indicator::swap_message(label);
    #[cfg(any(unix, windows))]
    let _ = crate::working_indicator::active(true);
    let done = super::cancellable(cancel, work);
    #[cfg(any(unix, windows))]
    {
        let _ = crate::working_indicator::active(false);
        crate::working_indicator::swap_message(&before);
    }
    #[cfg(not(any(unix, windows)))]
    let _ = label;
    done
}

#[cfg(any(unix, windows))]
fn skill_failed(error: &Error) -> String {
    format!("The skill was not saved: {error} Press s to try again.")
}

#[cfg(any(unix, windows))]
#[derive(Clone, Copy, PartialEq, Eq)]
enum ReportAction {
    Share,
    CreateSkill,
    Close,
}

#[cfg(any(unix, windows))]
fn show_report_modal(report: &TriageReport, note: Option<&str>) -> Result<ReportAction, Error> {
    let mut scroll = 0usize;
    loop {
        let (key, max_scroll, page) = {
            let mut term = Terminal::open(Mode::ConfigSelector)?;
            let layout = Layout::of(&term);
            let inner_w = layout.width;

            let mut all_rows: Vec<String> = Vec::new();
            let meta = strip_ansi_and_controls(
                &format!(
                    "Saved: {} · Model: {}",
                    report.saved_path.display(),
                    report.model_used
                ),
                false,
            );
            for line in crate::wrap::wrap_text_with_ansi(&meta, inner_w) {
                all_rows.push(crate::canvas::muted(&line));
            }
            if let Some(note) = note {
                for line in crate::wrap::wrap_text_with_ansi(&strip_ansi_and_controls(note, false), inner_w) {
                    all_rows.push(crate::canvas::warning(&line));
                }
            }
            all_rows.push(String::new());

            for raw_line in report.markdown.lines() {
                let clean = strip_ansi_and_controls(raw_line, false);
                if clean.trim().is_empty() {
                    all_rows.push(String::new());
                    continue;
                }
                let is_heading = clean.starts_with('#');
                for wrapped in crate::wrap::wrap_text_with_ansi(&clean, inner_w) {
                    if is_heading {
                        all_rows.push(crate::canvas::bold_accent(&wrapped));
                    } else {
                        all_rows.push(wrapped);
                    }
                }
            }

            let visible = layout.rows.max(3);
            let max_s = all_rows.len().saturating_sub(visible);
            scroll = scroll.min(max_s);

            let mut modal = Modal {
                title: format!(
                    "Session feedback · {}",
                    strip_ansi_and_controls(&report.title, false)
                ),
                counter: position(scroll, all_rows.len(), visible),
                min_rows: layout.rows.min(18),
                hint: fit_hint(
                    &["↑↓ scroll", "Enter copy doc", "s create skill", "Esc close"],
                    inner_w,
                ),
                ..Modal::default()
            };
            modal.rows = all_rows.into_iter().skip(scroll).take(visible).collect();
            modal.draw(&mut term)?;
            (term.key()?, max_s, visible.saturating_sub(1).max(1))
        };

        match key {
            Key::Resize => continue,
            Key::Up => scroll = scroll.saturating_sub(1),
            Key::Down => scroll = (scroll + 1).min(max_scroll),
            Key::PageUp => scroll = scroll.saturating_sub(page),
            Key::PageDown => scroll = (scroll + page).min(max_scroll),
            Key::Home => scroll = 0,
            Key::End => scroll = max_scroll,
            Key::Text('c') | Key::Enter => return Ok(ReportAction::Share),
            Key::Text('s') => return Ok(ReportAction::CreateSkill),
            Key::Cancel | Key::Eof | Key::Interrupt | Key::Text('q') => {
                return Ok(ReportAction::Close);
            }
            _ => {}
        }
    }
}

#[cfg(any(unix, windows))]
fn show_skill_preview_modal(draft: &DraftSkill, dest: &std::path::Path) -> Result<bool, Error> {
    let mut scroll = 0usize;
    loop {
        let (key, max_scroll, page) = {
            let mut term = Terminal::open(Mode::ConfigSelector)?;
            let layout = Layout::of(&term);
            let inner_w = layout.width;

            let mut all_rows: Vec<String> = Vec::new();
            let path_line = strip_ansi_and_controls(&format!("Destination: {}", dest.display()), false);
            for line in crate::wrap::wrap_text_with_ansi(&path_line, inner_w) {
                all_rows.push(crate::canvas::muted(&line));
            }
            all_rows.push(String::new());
            for raw_line in draft.content.lines() {
                let clean = strip_ansi_and_controls(raw_line, false);
                if clean.trim().is_empty() {
                    all_rows.push(String::new());
                } else {
                    for wrapped in crate::wrap::wrap_text_with_ansi(&clean, inner_w) {
                        all_rows.push(wrapped);
                    }
                }
            }

            let visible = layout.rows.max(3);
            let max_s = all_rows.len().saturating_sub(visible);
            scroll = scroll.min(max_s);

            let mut modal = Modal {
                title: format!("Review skill · {}", strip_ansi_and_controls(&draft.name, false)),
                counter: position(scroll, all_rows.len(), visible),
                min_rows: layout.rows.min(18),
                hint: fit_hint(&["↑↓ scroll", "Enter save skill", "Esc back"], inner_w),
                ..Modal::default()
            };
            modal.rows = all_rows.into_iter().skip(scroll).take(visible).collect();
            modal.draw(&mut term)?;
            (term.key()?, max_s, visible.saturating_sub(1).max(1))
        };

        match key {
            Key::Resize => continue,
            Key::Up => scroll = scroll.saturating_sub(1),
            Key::Down => scroll = (scroll + 1).min(max_scroll),
            Key::PageUp => scroll = scroll.saturating_sub(page),
            Key::PageDown => scroll = (scroll + page).min(max_scroll),
            Key::Home => scroll = 0,
            Key::End => scroll = max_scroll,
            Key::Enter => return Ok(true),
            Key::Cancel | Key::Eof | Key::Interrupt | Key::Text('q') => return Ok(false),
            _ => {}
        }
    }
}

fn fit_hint(items: &[&str], width: usize) -> String {
    if items.is_empty() {
        return String::new();
    }
    let full = items.join("   ");
    if crate::width::visible_width(&full) <= width {
        return full;
    }
    let last = *items.last().unwrap();
    let mut kept: Vec<&str> = Vec::new();
    for &item in &items[..items.len() - 1] {
        let mut trial = kept.clone();
        trial.push(item);
        trial.push(last);
        if crate::width::visible_width(&trial.join("   ")) <= width {
            kept.push(item);
        }
    }
    kept.push(last);
    kept.join("   ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_feedback_request_shows_the_working_line() {
        let shown = waiting("Triaging", &Cancellation::default(), || {
            crate::working_indicator::current_phase_summary()
        });
        assert!(shown.is_some_and(|line| line.contains("Triaging")));
    }

    #[test]
    fn parses_feedback_routing_cleanly() {
        assert_eq!(parse_feedback_arg("", false).unwrap(), FeedbackMode::Triage(""));
        assert_eq!(
            parse_feedback_arg("triage build errors", true).unwrap(),
            FeedbackMode::Triage("build errors")
        );
        assert_eq!(
            parse_feedback_arg("send great tool", true).unwrap(),
            FeedbackMode::FreePiSend("great tool")
        );
        assert!(parse_feedback_arg("send", true).is_err());
        assert!(parse_feedback_arg("send hi", false).is_err());
        assert_eq!(
            parse_feedback_arg("triaged something", true).unwrap(),
            FeedbackMode::FreePiSend("triaged something")
        );
    }
}
