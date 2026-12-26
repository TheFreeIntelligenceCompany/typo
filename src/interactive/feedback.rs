//! Interactive `/feedback` modal UI: runs post-session triage, displays the
//! scrollable Markdown report in Typo's standard [`crate::modal::Modal`], and
//! lets the user copy/share the document or generate a prevention skill.

use super::{Agent, Error, Events, emit_notice, provider_setup, strip_ansi_and_controls};
use crate::{
    feedback::{TriageReport, create_prevention_skill, sanitize_skill_name, triage_session},
    modal::{Layout, Modal},
    session_picker::{position, select_dialog},
    terminal::{Key, Mode, Terminal},
};

pub(super) fn run(
    agent: &mut Agent,
    fullscreen: bool,
    raw_arg: &str,
    _sink: &Events,
) -> Result<(), Error> {
    let trimmed = raw_arg.trim();
    // Preserve `/feedback send <msg>` or FreePi one-line feedback when an explicit
    // message is passed (unless it starts with `triage`).
    let focus = if let Some(rest) = trimmed.strip_prefix("triage").map(str::trim) {
        rest
    } else if !trimmed.is_empty() {
        let free = agent
            .connection
            .as_ref()
            .is_some_and(|c| crate::freepi::is_freepi_provider(&c.provider));
        let msg = trimmed.strip_prefix("send ").unwrap_or(trimmed).trim();
        if free && let Some(output) = crate::freepi::commands::handle_for_mode("feedback", msg, true)? {
            emit_notice(fullscreen, output);
            return Ok(());
        }
        trimmed
    } else {
        ""
    };

    emit_notice(
        fullscreen,
        crate::canvas::muted("Triaging current session with default model..."),
    );
    let report = triage_session(agent, focus)?;

    #[cfg(any(unix, windows))]
    {
        let action = show_report_modal(&report)?;
        match action {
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
            }
            ReportAction::CreateSkill => {
                let Some(skill_name) = provider_setup::prompt_field_with_initial(
                    "Create prevention skill",
                    "Skill name (lowercase kebab-case)",
                    "session-lessons",
                    &report.suggested_skill_name,
                    false,
                    false,
                    |v| {
                        let clean = sanitize_skill_name(v);
                        if clean.is_empty() {
                            Err("Enter a short skill name.".into())
                        } else {
                            Ok(())
                        }
                    },
                )? else {
                    emit_notice(
                        fullscreen,
                        crate::canvas::muted(&format!(
                            "Skill creation cancelled. Triage report saved at {}",
                            report.saved_path.display()
                        )),
                    );
                    return Ok(());
                };
                let Some(scope_choice) = select_dialog(
                    "Where should this skill be saved?",
                    &[
                        "User (~/.typo/agent/skills/) — applies to all projects",
                        "Project (.pi/skills/) — applies only to this repository",
                    ],
                )? else {
                    emit_notice(
                        fullscreen,
                        crate::canvas::muted(&format!(
                            "Skill creation cancelled. Triage report saved at {}",
                            report.saved_path.display()
                        )),
                    );
                    return Ok(());
                };
                let project_scope = scope_choice.starts_with("Project");
                let path = create_prevention_skill(agent, &report, &skill_name, project_scope)?;
                emit_notice(
                    fullscreen,
                    crate::canvas::success(&format!(
                        "Created skill at {} (run /reload to activate). Triage doc: {}",
                        path.display(),
                        report.saved_path.display()
                    )),
                );
            }
            ReportAction::Close => {
                emit_notice(
                    fullscreen,
                    crate::canvas::muted(&format!(
                        "Saved triage report to {}",
                        report.saved_path.display()
                    )),
                );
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
    }
    Ok(())
}

#[cfg(any(unix, windows))]
#[derive(Clone, Copy, PartialEq, Eq)]
enum ReportAction {
    Share,
    CreateSkill,
    Close,
}

#[cfg(any(unix, windows))]
fn show_report_modal(report: &TriageReport) -> Result<ReportAction, Error> {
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
                hint: "↑↓ scroll   c copy doc   s create skill   Esc close".to_owned(),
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
