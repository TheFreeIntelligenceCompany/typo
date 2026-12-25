//! `/shells start` and `/shells stop`. Looking at them is the panel's Now section.

use crate::{Error, agent::Agent, background_shells};

/// Handle `/shells [start <cmd> | stop <id> | list]` or list them (bare `/shells` opens the panel).
pub(super) fn run(agent: &Agent, arg: &str, fullscreen: bool) -> Result<(), Error> {
    let trimmed = arg.trim();
    let mgr = background_shells::manager();

    if let Some(cmd) = trimmed
        .strip_prefix("start ")
        .or_else(|| trimmed.strip_prefix("run "))
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let snap = mgr.spawn(false, &agent.settings.shell, cmd, None)?;
        super::emit_notice(
            fullscreen,
            format!(
                "Started background command {}: {}. /shells shows or stops it.",
                background_shells::number(&snap.id),
                super::strip_ansi_and_controls(&snap.label, false)
            ),
        );
        return Ok(());
    }

    if let Some(id) = trimmed
        .strip_prefix("stop ")
        .or_else(|| trimmed.strip_prefix("kill "))
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if id.eq_ignore_ascii_case("all") {
            mgr.stop_all();
            super::emit_notice(fullscreen, "Stopped all background commands.");
            return Ok(());
        }
        // `1` as the lines say it, or the `sh-1` the model knows.
        let n = background_shells::number(id);
        if mgr.stop(&format!("sh-{n}"))? {
            super::emit_notice(fullscreen, format!("Stopped background command {n}."));
        } else {
            super::emit_notice(
                fullscreen,
                format!("No background command {n} is running."),
            );
        }
        return Ok(());
    }

    let initial = mgr.list();
    if initial.is_empty() {
        super::emit_notice(
            fullscreen,
            "No background commands yet. Start one with /shells start <command>.",
        );
        return Ok(());
    }

    let summary = initial
        .iter()
        .map(|s| {
            format!(
                "{}  [{}]  {}  {}  ({})",
                background_shells::number(&s.id),
                s.status.label(),
                background_shells::format_runtime(s.elapsed()),
                super::strip_ansi_and_controls(&s.label, false),
                line_count(s.total_lines)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    super::emit_notice(fullscreen, summary);
    Ok(())
}

fn line_count(lines: usize) -> String {
    format!("{lines} line{}", if lines == 1 { "" } else { "s" })
}

#[cfg(test)]
mod line_count_tests {
    #[test]
    fn one_line_is_singular() {
        assert_eq!(super::line_count(1), "1 line");
        assert_eq!(super::line_count(0), "0 lines");
    }
}
