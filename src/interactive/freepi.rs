//! Interactive actions that require a real, local FreePi session.
use super::{Agent, Args, Error, Events, emit_notice, strip_ansi_and_controls};
use crate::freepi::{checkpoints, shield, spending};
use crate::freepi::{
    room_policy::{self, RoomTrust},
    rooms::{self, CommandOrigin, Notice},
};
use crate::permissions::PermissionMode;
use json::object;
use crate::session_picker::{select_dialog, select_dialog_with_message};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

fn remote_prompt_pages(text: &str, columns: usize, rows: usize) -> Option<Vec<String>> {
    if columns < 24 || rows < 12 || text.trim().is_empty() || text.chars().count() > 8192 {
        return None;
    }
    let visible = strip_ansi_and_controls(text, true);
    if visible != text {
        return None;
    }
    let width = columns.checked_sub(2)?;
    let rows_per_page = rows.checked_sub(11)?.max(1);
    let mut wrapped = Vec::new();
    for line in text.split('\n') {
        wrapped.extend(wrap_remote_prompt_line(line, width));
    }
    Some(
        wrapped
            .chunks(rows_per_page)
            .map(|page| page.join("\n"))
            .collect(),
    )
}

fn wrap_remote_prompt_line(line: &str, width: usize) -> Vec<String> {
    let mut groups: Vec<(bool, String, usize)> = Vec::new();
    for grapheme in line.graphemes(true) {
        let whitespace = grapheme.chars().next().is_some_and(char::is_whitespace);
        if let Some((last_whitespace, text, used)) = groups.last_mut()
            && *last_whitespace == whitespace
        {
            text.push_str(grapheme);
            *used += grapheme.width();
        } else {
            groups.push((whitespace, grapheme.to_owned(), grapheme.width()));
        }
    }

    let mut lines = Vec::new();
    let mut current = String::new();
    let mut current_width = 0usize;
    for (_whitespace, text, group_width) in groups {
        if current_width > 0 && current_width + group_width > width {
            lines.push(std::mem::take(&mut current));
            current_width = 0;
        }

        for grapheme in text.graphemes(true) {
            let grapheme_width = grapheme.width();
            if current_width > 0 && current_width + grapheme_width > width {
                lines.push(std::mem::take(&mut current));
                current_width = 0;
            }
            current.push_str(grapheme);
            current_width += grapheme_width;
        }
    }
    lines.push(current);
    lines
}

fn remote_prompt_page_options(index: usize, count: usize) -> Vec<&'static str> {
    if count == 0 || index >= count {
        return vec!["Cancel"];
    }
    let mut options = vec!["Cancel"];
    if index > 0 {
        options.push("Previous page");
    }
    options.push(if index + 1 == count {
        "Send"
    } else {
        "Next page"
    });
    options
}

fn confirm_remote_prompt(source: &str, text: &str) -> Result<bool, Error> {
    let mut last_dimensions = crate::interactive::terminal_dimensions();
    let mut index = 0usize;
    loop {
        let dimensions = crate::interactive::terminal_dimensions();
        if dimensions != last_dimensions {
            index = 0;
            last_dimensions = dimensions;
        }
        let Some(pages) = remote_prompt_pages(text, dimensions.0, dimensions.1) else {
            return Ok(false);
        };
        if pages.is_empty() {
            return Ok(false);
        }
        index = index.min(pages.len() - 1);
        let title = format!("Review {source} prompt {}/{}", index + 1, pages.len());
        let options = remote_prompt_page_options(index, pages.len());
        let selected =
            select_dialog_with_message(&title, Some(&pages[index]), &options, None, false)?;
        let after_dialog = crate::interactive::terminal_dimensions();
        if after_dialog != dimensions {
            index = 0;
            last_dimensions = after_dialog;
            continue;
        }
        match selected.as_deref() {
            Some("Next page") => index += 1,
            Some("Previous page") => index = index.saturating_sub(1),
            Some("Send") if index + 1 == pages.len() => return Ok(true),
            _ => return Ok(false),
        }
    }
}

#[cfg(test)]
mod remote_review_tests {
    use super::*;

    #[test]
    fn remote_prompt_review_pages_preserve_all_unicode_words_and_newlines() {
        let prompt = format!("start\n{}\nfinish", "界 token ".repeat(1000));
        let columns = 32;
        let rows = 12;
        let pages = remote_prompt_pages(&prompt, columns, rows).expect("review pages");
        assert!(pages.len() > 1);
        for line in pages.iter().flat_map(|page| page.lines()) {
            assert!(line.width() <= columns - 2);
        }
        let shown = pages.join("\n");
        let expected: Vec<_> = prompt.split_whitespace().collect();
        let actual: Vec<_> = shown.split_whitespace().collect();
        assert_eq!(actual, expected);
        assert!(pages.first().unwrap().contains("start"));
        assert!(pages.last().unwrap().contains("finish"));
    }

    #[test]
    fn remote_prompt_review_send_is_last_page_only_and_navigation_is_reversible() {
        let pages = remote_prompt_pages(&"界 wide words\n".repeat(100), 32, 12).unwrap();
        assert!(pages.len() > 2);
        assert!(!remote_prompt_page_options(0, pages.len()).contains(&"Send"));
        for index in 1..pages.len() - 1 {
            let options = remote_prompt_page_options(index, pages.len());
            assert!(options.contains(&"Previous page"));
            assert!(options.contains(&"Next page"));
            assert!(!options.contains(&"Send"));
        }
        let last = remote_prompt_page_options(pages.len() - 1, pages.len());
        assert!(last.contains(&"Previous page"));
        assert!(last.contains(&"Send"));
        assert!(!last.contains(&"Next page"));
    }

    #[test]
    fn remote_prompt_review_fails_closed_when_terminal_cannot_fit_dialog() {
        assert!(remote_prompt_pages("Send this", 23, 12).is_none());
        assert!(remote_prompt_pages("Send this", 32, 11).is_none());
    }
}

fn origin(agent: &Agent) -> CommandOrigin {
    if agent.interactive_prompt_available {
        CommandOrigin::Interactive
    } else {
        CommandOrigin::NonInteractive
    }
}

pub(crate) fn byo_enabled() -> bool {
    std::env::var("FREEPI_BYO").is_ok_and(|value| value.trim() == "1")
}

pub(super) fn room_command(
    agent: &Agent,
    name: &str,
    arg: &str,
    offline: bool,
    fullscreen: bool,
) -> Result<(), Error> {
    if !agent.interactive_prompt_available {
        return Err("Use a local interactive terminal to manage this session.".into());
    }
    let starting = arg.trim().is_empty();
    let jwt = if starting {
        if !active(agent) || crate::resources::offline(offline) {
            return Err("Connect to FreePi to share a session.".into());
        }
        if !agent.prompt_resources.trusted
            || agent
                .session
                .as_ref()
                .is_none_or(|s| s.path.as_os_str().is_empty())
        {
            return Err("Use a saved session in a trusted project to share it.".into());
        }
        let token = crate::freepi::tools::active_jwt()?;
        let (title, detail) = if name == "/hive" {
            (
                "Start a Hive room?",
                "Guests can see new prompts, replies and tool activity. You decide who can suggest prompts. Use /hive end to stop sharing.",
            )
        } else {
            (
                "Link this session to Telegram?",
                "Telegram can receive replies and tool status, and send prompt requests. Use /remote off to disconnect.",
            )
        };
        if !confirm_room(title, detail, "Connect")? {
            return Ok(());
        }
        token
    } else {
        String::new()
    };
    let title = agent
        .settings
        .shell
        .cwd
        .file_name()
        .and_then(|v| v.to_str())
        .unwrap_or("Typo");
    let notices = rooms::command(
        name,
        arg,
        origin(agent),
        &crate::freepi::base_url(),
        &jwt,
        id(agent)?,
        &strip_ansi_and_controls(title, false),
    )
    .map_err(|error| error.to_string())?;
    for notice in notices {
        if let Notice::Info(message) = notice {
            emit_notice(fullscreen, strip_ansi_and_controls(&message, false));
        }
    }
    Ok(())
}

fn confirm_room(title: &str, detail: &str, accept: &str) -> Result<bool, Error> {
    Ok(
        select_dialog_with_message(title, Some(detail), &["Cancel", accept], None, false)?
            .as_deref()
            == Some(accept),
    )
}

/// Only the idle, local editor can accept inbound text. Chat and tool output
/// are display-only. Persist provenance before acknowledging a proposal.
pub(super) fn room_activity(
    agent: &mut Agent,
    editor: &mut crate::editor::Editor,
    idle: bool,
) -> Result<(), Error> {
    if !active(agent) || !agent.interactive_prompt_available || !agent.prompt_resources.trusted {
        rooms::stop();
        editor.room_notices.clear();
        return Ok(());
    }
    let session_id = id(agent)?.to_owned();
    for notice in std::mem::take(&mut editor.room_notices) {
        let message = match notice {
            Notice::StopTurn => continue,
            Notice::Info(text) | Notice::Warning(text) => text,
            Notice::Chat { handle, text } => format!("Hive · {handle}: {text}"),
            Notice::Linked(true) => {
                "Telegram connected. Use /remote off to disconnect.".to_string()
            }
            Notice::Linked(false) => "Waiting for a Telegram link.".to_string(),
            Notice::Members(members) => {
                let handles: Vec<_> = members.into_iter().map(|(_, handle)| handle).collect();
                format!(
                    "Hive guests: {}",
                    if handles.is_empty() {
                        "none".into()
                    } else {
                        handles.join(", ")
                    }
                )
            }
            Notice::ControlRequest {
                id,
                revision,
                handle,
                ..
            } => {
                let detail = format!(
                    "{} wants to suggest prompts. You can take control back with /hive take.",
                    strip_ansi_and_controls(&handle, false)
                );
                let grant = editor.room_prompt.is_none()
                    && rooms::bound_to(&session_id)
                    && confirm_room("Allow Hive control?", &detail, "Allow")?;
                if let Err(error) = rooms::decide_control(&id, revision, grant, origin(agent)) {
                    editor.show_status(&error.to_string());
                }
                continue;
            }
            Notice::PromptProposal { id, text, revision } => {
                let (source, trust) = match revision {
                    Some(_) => ("Hive", RoomTrust::Hive),
                    None => ("Telegram", RoomTrust::Remote),
                };
                let approve = idle
                    && editor.room_prompt.is_none()
                    && rooms::bound_to(&session_id)
                    && confirm_remote_prompt(source, &text)?;
                if !approve {
                    let _ = rooms::deny_prompt(&id, &session_id, origin(agent));
                    continue;
                }
                let session = agent.session.as_mut().ok_or("Session ended.")?;
                if let Err(error) = room_policy::mark_tainted(session, trust) {
                    let _ = rooms::deny_prompt(&id, &session_id, origin(agent));
                    return Err(error);
                }
                let prompt = rooms::accept_prompt(&id, &session_id, true, origin(agent))
                    .map_err(|e| e.to_string())?;
                if prompt != text || prompt.trim_start().starts_with(['/', '!', '@']) {
                    rooms::busy(true);
                    return Err("The shared prompt changed. Request a new prompt.".into());
                }
                editor.room_prompt = Some(prompt);
                continue;
            }
        };
        editor.show_status(&strip_ansi_and_controls(&message, false));
    }
    Ok(())
}

pub(super) fn active(agent: &Agent) -> bool {
    agent
        .connection
        .as_ref()
        .is_some_and(|connection| crate::freepi::is_freepi_provider(&connection.provider))
}

pub(super) fn id(agent: &Agent) -> Result<&str, Error> {
    agent
        .session
        .as_ref()
        .and_then(|s| s.header["id"].as_str())
        .ok_or_else(|| "Missing session ID.".into())
}

pub(super) fn shield_command(arg: &str) -> Result<String, Error> {
    let next = match arg.trim() {
        "" | "toggle" => !shield::enabled(),
        "enable" | "on" => true,
        "disable" | "off" => false,
        "status" => {
            let (on, count) = shield::status();
            return Ok(format!(
                "Secret Shield is {} · {count} local placeholders.",
                if on { "on" } else { "off" }
            ));
        }
        "reset" | "clear" => {
            shield::clear_all();
            return Ok("Cleared local Secret Shield placeholders.".into());
        }
        _ => return Err("Usage: /secret-shield [on|off|status|clear]".into()),
    };
    crate::resources::update_global_settings(|config| {
        config["freepiSecretShield"] = next.into();
        Ok(())
    })?;
    shield::set_enabled(next);
    crate::freepi::bump_ui_revision();
    Ok(if next {
        "Secret Shield is on. Typo masks recognized secrets before sending messages to FreePi."
    } else {
        "Secret Shield is off for new messages."
    }
    .into())
}

/// Everything /undo still needs here, said at once, so no fix leads to a second refusal.
/// `place` is what the folder itself lacks.
fn undo_needs(place: Option<String>, trusted: bool, writable: bool) -> Option<String> {
    let needs: Vec<&str> = [
        (trusted, "your trust in this folder (run /trust)"),
        (writable, "write access (run /permissions)"),
    ]
    .into_iter()
    .filter_map(|(met, need)| (!met).then_some(need))
    .collect();
    let needs = (!needs.is_empty()).then(|| format!("Undo needs {}.", needs.join(" and ")));
    match (place, needs) {
        (Some(place), Some(needs)) => Some(format!("{place} {needs}")),
        (place, needs) => place.or(needs),
    }
}

/// The folder `/trust` trusted during this run. It turns undo on at once; what the
/// project would load still waits for a restart.
static TRUSTED_FOR_UNDO: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);

fn trusted_for_undo(agent: &Agent) -> bool {
    agent.prompt_resources.trusted
        || TRUSTED_FOR_UNDO.lock().is_ok_and(|dir| dir.as_ref() == Some(&agent.settings.shell.cwd))
}

/// Records what `/trust` just saved and returns what to say about it.
pub(super) fn trust_saved(agent: &Agent, trusted: bool) -> String {
    let was = trusted_for_undo(agent);
    if let Ok(mut dir) = TRUSTED_FOR_UNDO.lock() {
        *dir = trusted.then(|| agent.settings.shell.cwd.clone());
    }
    let saved = format!("Saved trust decision: {}.", if trusted { "trusted" } else { "untrusted" });
    if !was && trusted && missing_for_undo(agent).is_none() {
        format!("{saved} Undo is on from your next message. Restart typo to load what is in this folder.")
    } else {
        format!("{saved} Restart typo for this to take effect.")
    }
}

fn folder_gone(agent: &Agent) -> Option<String> {
    let cwd = &agent.settings.shell.cwd;
    (!cwd.is_dir()).then(|| format!("This session's folder is gone: {}. It was renamed or deleted.", cwd.display()))
}

fn missing_for_undo(agent: &Agent) -> Option<String> {
    undo_needs(
        checkpoints::unavailable(&agent.settings.shell.cwd),
        trusted_for_undo(agent),
        agent.permissions.mode != PermissionMode::ReadOnly,
    )
}

static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// After a turn that wrote files where /undo cannot work: say so once, before it is needed.
pub(super) fn tell_no_undo(agent: &Agent, fullscreen: bool) {
    use crate::permissions::UNDO_TOLD;
    let wrote = || {
        agent.session.as_ref().is_some_and(|s| {
            s.branch_entries().any(|e| {
                e["message"]["role"] == "toolResult"
                    && e["message"]["isError"] != true
                    && matches!(e["message"]["toolName"].as_str(), Some("edit" | "write"))
            })
        })
    };
    // The approval's line covers only the folder; trust and access are said here.
    let allowed = trusted_for_undo(agent) && agent.permissions.mode != PermissionMode::ReadOnly;
    if let Some(needs) = missing_for_undo(agent)
        && wrote()
        && !(UNDO_TOLD.swap(true, std::sync::atomic::Ordering::SeqCst) && allowed)
        && !SAID.swap(true, std::sync::atomic::Ordering::SeqCst)
    {
        let later = if checkpoints::unavailable(&agent.settings.shell.cwd).is_none() {
            " Only later changes are saved."
        } else {
            ""
        };
        emit_notice(fullscreen, format!("/undo can't take these changes back. {needs}{later}"));
    }
}

fn checkpoint_session(agent: &Agent) -> Result<&str, Error> {
    if let Some(needs) = missing_for_undo(agent) {
        return Err(format!("Can't undo: earlier changes were not saved. {needs}").into());
    }
    if agent
        .session
        .as_ref()
        .is_none_or(|s| s.path.as_os_str().is_empty())
    {
        return Err("Undo needs a saved session. Start Typo without --no-session.".into());
    }
    id(agent)
}

pub(super) fn capture(agent: &Agent, fullscreen: bool) {
    let Ok(session) = checkpoint_session(agent) else {
        return;
    };
    let cwd = &agent.settings.shell.cwd;
    if let Some(gone) = folder_gone(agent) {
        return tell_skipped(agent, fullscreen, Err(gone));
    }
    checkpoints::begin(cwd, session);
    // An extension may change files before the first tool runs.
    if agent.has_extensions() {
        checkpoints::settle();
    }
}

/// After a turn: say when its checkpoint could not be made.
pub(super) fn tell_checkpoint(agent: &Agent, fullscreen: bool) {
    checkpoints::settle();
    if let Some(ended) = checkpoints::take_ended() {
        tell_skipped(agent, fullscreen, ended);
    }
}

fn tell_skipped(agent: &Agent, fullscreen: bool, result: Result<(), String>) {
    let cwd = &agent.settings.shell.cwd;
    // Say why once, not before every message, as in a project too large to save.
    let Ok(mut skipped) = SKIPPED.lock() else {
        return;
    };
    let Err(e) = result else {
        skipped.clear();
        return;
    };
    let e = strip_ansi_and_controls(&e, false);
    let too_big = e.contains("limit") || e.contains("timed out");
    let said = if too_big && checkpoints::outside_git(cwd) {
        let why = if e.contains("file count") {
            "It has more than 10,000 files.".to_owned()
        } else if e.contains("512 MiB") {
            "Its files add up to more than 512 MiB.".to_owned()
        } else if let Some((_, file)) = e.split_once("size limit: ") {
            format!("{file} is over 256 MiB.")
        } else {
            "Saving it takes more than 2 seconds.".to_owned()
        };
        format!("Undo is not available here: this folder is too big to save. {why}")
    } else {
        format!("Checkpoint skipped. {e}")
    };
    if *skipped != said {
        emit_notice(fullscreen, said.clone());
        #[cfg(feature = "self-build")]
        {
            let digest = agent
                .session
                .as_ref()
                .map(|s| crate::feedback::build_session_digest(s.branch_entries(), 8_000).0)
                .unwrap_or_default();
            agent.self_build.on_failure(
                crate::self_build::IncidentKind::OperationalWarning,
                &said,
                &format!("Checkpoint skipped in `{}`: {e}", cwd.display()),
                &digest,
                agent.aside.clone(),
            );
        }
        *skipped = said;
    }
}

const CUT_OFF: &str = "The last undo in this folder was cut off before its end, so some files are from before it and some from after it.";
const PUT_BACK: &str = "/undo back puts every file back as it was before that undo.";

/// At the start: an undo that a kill or a power loss cut off, and how to put the files back.
pub(super) fn tell_cut_off(agent: &Agent, fullscreen: bool) {
    if checkpoints::cut_off(&agent.settings.shell.cwd) {
        let first = checkpoint_session(agent).err().map_or_else(String::new, |needs| {
            format!("{} Then ", needs.to_string().trim_start_matches("Can't undo: earlier changes were not saved. "))
        });
        emit_notice(fullscreen, format!("{CUT_OFF} {first}{PUT_BACK}"));
    }
}

/// Why the last checkpoint could not be made, empty once one was.
static SKIPPED: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Run a part of `/undo`. The working line says how far it is, and Esc stops it. Keys pressed
/// meanwhile are dropped: they must not answer the question that follows, nor close Typo.
fn watched<T>(label: &str, work: impl FnOnce(checkpoints::Watch) -> T) -> T {
    use crate::terminal::{Key, Mode, Terminal};
    let cancel = crate::provider::Cancellation::default();
    let watch = |what: &str, done: usize, all: usize| {
        if all > 0 {
            crate::working_indicator::swap_message(&progress(what, done, all));
        }
        // A closed terminal stops it like Esc: the files are put back before Typo ends.
        !cancel.aborted() && crate::terminal::process_signal() == 0
    };
    crate::modal::blank_closed();
    let label = format!("{label} · Esc to stop");
    let before = crate::working_indicator::swap_message(&label);
    let result = super::run_extension(&label, &cancel, || work(&watch));
    crate::working_indicator::swap_message(&before);
    if let Ok(mut terminal) = Terminal::open(Mode::InlineEditor) {
        // A press while files were put back says nothing about Typo itself.
        while let Ok(Some((key, _))) = terminal.component_input() {
            if key == Key::Eof {
                break;
            }
        }
    }
    result
}

fn progress(what: &str, done: usize, all: usize) -> String {
    let count = |n: usize| crate::freepi::credits::format_number(n as i64);
    let files = if all == 1 { "file" } else { "files" };
    let stop = match what {
        checkpoints::PUTTING_BACK => "",
        checkpoints::RESTORING => " · Esc stops and puts them back",
        _ => " · Esc to stop",
    };
    format!("{what} {} of {} {files}{stop}", count(done), count(all))
}

pub(super) fn undo(agent: &mut Agent, arg: &str) -> Result<String, Error> {
    match run_undo(agent, arg) {
        Err(error) if error.to_string().starts_with("Undo stopped. ") => Ok(strip_ansi_and_controls(&error.to_string(), false)),
        ended => ended,
    }
}

fn run_undo(agent: &mut Agent, arg: &str) -> Result<String, Error> {
    checkpoints::settle();
    // One message, not two: the note after a change stays quiet once /undo has answered.
    if missing_for_undo(agent).is_some() {
        SAID.store(true, std::sync::atomic::Ordering::SeqCst);
        // Nothing has been said or done yet, and only trust is missing: no earlier change was lost.
        let new = agent.session.as_ref().is_some_and(|s| !s.branch_entries().any(|e| e["type"] == "message"));
        if new
            && !trusted_for_undo(agent)
            && agent.permissions.mode != PermissionMode::ReadOnly
            && checkpoints::unavailable(&agent.settings.shell.cwd).is_none()
        {
            return Ok("Nothing to undo yet. Run /trust so later changes can be undone.".into());
        }
    }
    let session = checkpoint_session(agent)?;
    if let Some(gone) = folder_gone(agent) {
        return Ok(gone);
    }
    let cwd = &agent.settings.shell.cwd;
    let cut_off = checkpoints::cut_off(cwd);
    let entries = checkpoints::list(cwd, session)?;
    let mut earlier = checkpoints::recoveries(cwd, session)?;
    // A recovery point is something to go back to, also where no message was sent yet.
    if entries.is_empty() && earlier.is_empty() {
        if let Ok(skipped) = SKIPPED.lock()
            && !skipped.is_empty()
        {
            return Ok(skipped.clone());
        }
        return Ok("Nothing to undo yet. Typo saves a checkpoint before each message you send.".into());
    }
    let time = |entry: &checkpoints::Checkpoint| {
        crate::session::local_datetime((entry.created_at.max(0) as u64).saturating_mul(1000))
    };
    // Newest first, with what the last undo replaced above them and what earlier ones did below.
    let mut shown: Vec<_> = entries.iter().rev().cloned().collect();
    if !earlier.is_empty() {
        shown.insert(0, earlier.remove(0));
    }
    shown.append(&mut earlier);
    let submodules = checkpoints::submodules(cwd);
    // Only the list shows them, and counting takes time.
    let labels = || -> Result<Vec<String>, Error> {
        let counts = watched("Counting changed files", |watch| checkpoints::change_counts(cwd, &shown, watch))?;
        Ok(shown
            .iter()
            .zip(counts)
            .map(|(entry, count)| {
                let changes = match count {
                    Some(0) if !submodules.is_empty() => "  no changes outside submodules".to_owned(),
                    Some(0) => "  no changes".to_owned(),
                    Some(1) => "  1 file".to_owned(),
                    Some(n) => format!("  {n} files"),
                    None => String::new(),
                };
                match entry.seq {
                    checkpoints::BEFORE_LAST_UNDO if cut_off => format!("Before the undo that was cut off  {}{changes}", time(entry)),
                    checkpoints::BEFORE_LAST_UNDO => format!("Before the last undo  {}{changes}", time(entry)),
                    seq if seq > checkpoints::BEFORE_LAST_UNDO => {
                        format!("Before undo (back {})  {}{changes}", seq - checkpoints::BEFORE_LAST_UNDO + 1, time(entry))
                    }
                    seq => match sent_after(agent, entry.created_at) {
                        Some(message) => format!("#{seq}  {}{changes}  before \"{message}\"", time(entry)),
                        None => format!("#{seq}  {}{changes}", time(entry)),
                    },
                }
            })
            .collect())
    };
    let uncovered = (!submodules.is_empty()).then(|| {
        let names: Vec<_> = submodules.iter().map(|name| strip_ansi_and_controls(name, false)).collect();
        format!("Not covered by undo (submodules): {}", names.join(", "))
    });
    let told = cut_off.then(|| format!("{CUT_OFF} {PUT_BACK}\n")).unwrap_or_default();
    let back = arg.trim().strip_prefix("back").and_then(|rest| match rest.trim() {
        "" => Some(1),
        n => n.parse::<u32>().ok().filter(|&n| n > 0),
    });
    let seq = match arg.trim() {
        "list" => {
            return Ok(format!(
                "{told}File checkpoints\n{}\n{}Use /undo N to review a restore, /undo back to take the last one back.",
                labels()?.join("\n"),
                uncovered.map(|line| format!("{line}\n")).unwrap_or_default()
            ));
        }
        "" => {
            let labels = labels()?;
            let choices: Vec<_> = labels.iter().map(String::as_str).collect();
            let selected = {
                // Said here once; the next screen calls it a checkpoint.
                let mut about = format!("{told}A checkpoint is how your files were before a message.");
                if let Some(line) = &uncovered {
                    about = format!("{about}\n{line}");
                }
                select_dialog_with_message("Go back to a checkpoint", Some(&about), &choices, None, false)?
            };
            let Some(selected) = selected else {
                return Ok("Undo cancelled.".into());
            };
            let index = labels
                .iter()
                .position(|l| l == &selected)
                .ok_or("Unknown checkpoint.")?;
            shown[index].seq
        }
        _ if back.is_some() => {
            let seq = checkpoints::BEFORE_LAST_UNDO.saturating_add(back.unwrap_or(1) - 1);
            if !shown.iter().any(|entry| entry.seq == seq) {
                return Ok("There is no undo to take back. /undo lists the checkpoints.".into());
            }
            seq
        }
        n => n
            .parse::<u32>()
            .ok()
            .filter(|&n| n < checkpoints::BEFORE_LAST_UNDO)
            .ok_or("Usage: /undo [list|back [N]|N]")?,
    };
    let chosen = shown.iter().find(|entry| entry.seq == seq).ok_or("Checkpoint not found.")?;
    let Some(confirmation) = watched("Comparing files", |watch| checkpoints::preview(cwd, chosen, watch))? else {
        let names: Vec<_> = submodules.iter().map(|name| strip_ansi_and_controls(name, false)).collect();
        return Ok(match names.is_empty() {
            true => "Project files already match that checkpoint.".into(),
            false => format!("Project files already match that checkpoint. Not covered by undo, left as they are: {}", names.join(", ")),
        });
    };
    // Nothing can be put back: a restore would only save a needless step for /undo back.
    if confirmation.files.is_empty() {
        const KEEP: &str = "Keep the files as they are now";
        if cut_off && seq == checkpoints::BEFORE_LAST_UNDO {
            let choices = ["Decide later", KEEP];
            let about = strip_ansi_and_controls(&confirmation.summary, true);
            if select_dialog_with_message("Some files cannot be put back", Some(&about), &choices, None, false)?.as_deref() == Some(KEEP) {
                checkpoints::keep_files(cwd, &confirmation.checkpoint.reference)?;
                return Ok("The files stay as they are now.".into());
            }
        }
        return Ok(format!("Nothing was restored. {}", strip_ansi_and_controls(&confirmation.summary, true)));
    }
    let back = seq == checkpoints::BEFORE_LAST_UNDO;
    let message = format!(
        "{}{}\nThis also replaces your own edits to these files. /undo back brings them back.",
        if back { "" } else { &told },
        strip_ansi_and_controls(&confirmation.summary, true)
    );
    // With a few files, one can be put back alone, so an edit of the user's own survives.
    let names: Vec<String> = confirmation.files.iter().map(|path| strip_ansi_and_controls(path, false)).collect();
    let mut choices = vec!["Cancel".to_owned(), "Restore files".to_owned()];
    if (2..=6).contains(&names.len()) {
        choices.extend(names.iter().zip(&confirmation.files).map(|(name, path)| {
            let what = if confirmation.removals.contains(path) { "Remove" } else { "Restore" };
            format!("{what} only {name}")
        }));
    }
    if cut_off && back {
        choices.push("Keep the files as they are now".to_owned());
    }
    let choices: Vec<&str> = choices.iter().map(String::as_str).collect();
    let chosen = select_dialog_with_message(
        &match confirmation.checkpoint.seq {
            checkpoints::BEFORE_LAST_UNDO if cut_off => "Put the files back as they were before the undo that was cut off?".to_owned(),
            checkpoints::BEFORE_LAST_UNDO => "Take back the last undo?".to_owned(),
            seq if seq > checkpoints::BEFORE_LAST_UNDO => "Take back an earlier undo?".to_owned(),
            seq => format!("Restore project files to checkpoint #{seq}?"),
        },
        Some(&message),
        &choices,
        None,
        false,
    )?;
    let only = match chosen.and_then(|chosen| choices.iter().position(|choice| *choice == chosen)) {
        None | Some(0) => return Ok("Undo cancelled.".into()),
        Some(1) => None,
        Some(index) if index == choices.len() - 1 && cut_off && back => {
            checkpoints::keep_files(cwd, &confirmation.checkpoint.reference)?;
            return Ok("The files stay as they are now.".into());
        }
        Some(index) => Some(confirmation.files[index - 2].as_str()),
    };
    let result = watched("Checking files", |watch| {
        checkpoints::restore(cwd, session, &confirmation.checkpoint, &confirmation.current_tree_sha, only, watch)
    })?;
    let only_removes = only.is_some_and(|path| confirmation.removals.contains(path));
    let only = only.map(|path| strip_ansi_and_controls(path, false));
    let missing: Vec<_> = result.missing.iter().map(|path| strip_ansi_and_controls(path, false)).collect();
    // Until it is settled, /undo back goes on meaning the undo that was cut off.
    let then = match result.settled || !cut_off {
        true => "/undo back brings back what this replaced.",
        false => "/undo back still goes back to before the undo that was cut off.",
    };
    let done = if cut_off && !missing.is_empty() && only.is_none() && seq == checkpoints::BEFORE_LAST_UNDO {
        format!(
            "The undo that was cut off is only partly taken back. Not put back: {}. Move what is in the way, then type /undo back again.",
            checkpoints::named(&missing)
        )
    } else if let Some(only) = only.as_ref().filter(|_| only_removes) {
        format!("Removed {only}. {}", if result.settled || !cut_off { "/undo back brings it back." } else { then })
    } else if let Some(only) = only {
        let also = match result.removed.len() {
            0 => String::new(),
            1 => " Removed 1 file that was in the way.".to_owned(),
            n => format!(" Removed {n} files that were in the way."),
        };
        format!("Restored only {only}.{also} {then}")
    } else { format!(
        "{}{}{} {then}",
        match result.restored.seq {
            checkpoints::BEFORE_LAST_UNDO if cut_off => "The files are as they were before the undo that was cut off.".to_owned(),
            checkpoints::BEFORE_LAST_UNDO => "Took back the last undo.".to_owned(),
            seq if seq > checkpoints::BEFORE_LAST_UNDO => "Took back an earlier undo.".to_owned(),
            seq => format!("Restored checkpoint #{seq}."),
        },
        match result.removed.len() {
            0 => String::new(),
            1 => " Removed 1 added file.".to_owned(),
            n => format!(" Removed {n} added files."),
        },
        if missing.is_empty() { String::new() } else { format!(" Not restored: {}.", checkpoints::named(&missing)) },
    ) };
    let left: Vec<_> = result.left.iter().map(|path| strip_ansi_and_controls(path, false)).collect();
    let done = done + &checkpoints::told_left(&left);
    // Without this the model goes on believing its changes are still on disk.
    let note = object! {customType: "undo", display: false, content: undo_note(seq >= checkpoints::BEFORE_LAST_UNDO, &result.written, &result.removed), details: object! {said: done.as_str()}};
    Ok(match agent.receive_custom_message(note, &object! {}, false) {
        Ok(_) => done,
        Err(error) => format!("{done} The model was not told: {error}"),
    })
}

fn undo_note(back: bool, written: &[String], removed: &[String]) -> String {
    const SHOWN: usize = 20;
    let did = if back { "/undo back, which took back an earlier /undo: the files it names are again as they were before that undo" } else { "/undo, which changed files on disk" };
    let mut note = format!("The user ran {did}. What you read or wrote in them earlier may no longer be there: read them again before relying on it.");
    for (what, paths) in [("Restored", written), ("Removed", removed)] {
        if paths.is_empty() {
            continue;
        }
        let named: Vec<_> = paths.iter().take(SHOWN).map(|path| strip_ansi_and_controls(path, false)).collect();
        note.push_str(&format!("\n{what}: {}", named.join(", ")));
        if paths.len() > SHOWN {
            note.push_str(&format!(", and {} more", paths.len() - SHOWN));
        }
    }
    note
}

/// The start of the first message sent at or after `seconds`, which names a checkpoint
/// better than its hash.
fn sent_after(agent: &Agent, seconds: i64) -> Option<String> {
    let mut sent: Vec<_> = agent
        .session
        .as_ref()?
        .branch_entries()
        .map(|e| &e["message"])
        .filter(|m| m["role"] == "user" && m["timestamp"].as_i64().is_some_and(|ms| ms / 1000 >= seconds))
        .collect();
    sent.sort_by_key(|m| m["timestamp"].as_i64());
    let content = &sent.first()?["content"];
    let text = content.as_str().or_else(|| content.members().find_map(|part| part["text"].as_str()))?;
    let line = strip_ansi_and_controls(&first_typed_line(text)?, false);
    // The row's marker, number, time and quotes take about 36 columns of the dialog.
    let room = crate::modal::Layout::text_width(super::terminal_width()).saturating_sub(36).max(20);
    Some(crate::session_picker::clipped_ellipsis(line.trim(), room))
}

/// The first line of what the user typed: a `/plan` or skill message is saved expanded.
fn first_typed_line(message: &str) -> Option<String> {
    let typed = crate::tasks_loop::goal_label(message);
    let typed = typed.as_deref().unwrap_or(message);
    typed.lines().find(|line| !line.trim().is_empty()).map(str::to_owned)
}

/// Leave a declined prompt in the editor. Never send it after a failed
/// confirmation, compaction or session switch.
pub(super) fn before_send(
    agent: &mut Agent,
    args: &Args,
    line: Option<&mut String>,
    sink: &Events,
    fullscreen: bool,
    decisions: &mut super::TrustDecisions,
) -> Result<bool, Error> {
    if !active(agent) {
        // Checkpoints are local Git refs, so /undo works with every provider.
        capture(agent, fullscreen);
        return Ok(true);
    }
    let action = if crate::resources::offline(args.offline) {
        spending::Action::Send
    } else {
        spending::check(agent, line.ok_or("The prepared FreePi prompt is missing.")?, sink)?
    };
    match action {
        spending::Action::Send => {}
        spending::Action::SendWithNotice(message) => emit_notice(fullscreen, message),
        spending::Action::Edit => return Ok(false),
        spending::Action::Fresh => {
            super::command("/new", agent, args, decisions, fullscreen, sink)?;
            return Ok(false);
        }
        spending::Action::Compact => {
            let current = agent.selected()?;
            let models = crate::freepi::state()
                .lock()
                .ok()
                .and_then(|s| s.latest_client_version.as_ref().map(|v| v.models.clone()))
                .unwrap_or_default();
            let (provider, name) = spending::compact_free_model(&models, &current.model)
                .ok_or("No free model is available to compact this session.")?;
            let descriptor = crate::catalog::available(&agent.prompt_resources.providers)?
                .into_iter()
                .find(|m| m["provider"] == provider && m["id"] == name)
                .ok_or("The free compaction model is no longer available.")?;
            let connection = crate::connection::Connection::catalog_model(
                &descriptor,
                &agent.prompt_resources.providers,
            )?;
            let original = agent.connection.replace(connection);
            let result = agent.compact(None, sink);
            agent.connection = original;
            let result = result?;
            agent.show_compaction_cost(&result, sink)?;
            emit_notice(
                fullscreen,
                format!("Compacted with {name}. Review your prompt before sending."),
            );
            return Ok(false);
        }
    }
    capture(agent, fullscreen);
    Ok(true)
}

#[cfg(test)]
mod undo_needs_tests {
    #[test]
    fn every_missing_thing_is_named_at_once() {
        assert_eq!(super::undo_needs(None, true, true), None);
        assert_eq!(
            super::undo_needs(None, false, false).unwrap(),
            "Undo needs your trust in this folder (run /trust) and write access (run /permissions)."
        );
        assert_eq!(
            super::undo_needs(Some("Undo is off.".into()), false, true).unwrap(),
            "Undo is off. Undo needs your trust in this folder (run /trust)."
        );
    }

    #[test]
    fn the_working_line_counts_files_and_promises_only_what_esc_does() {
        use crate::freepi::checkpoints::{PUTTING_BACK, RESTORING};
        assert_eq!(super::progress(RESTORING, 1200, 3000), "Restoring 1,200 of 3,000 files · Esc stops and puts them back");
        assert_eq!(super::progress("Reading", 0, 1), "Reading 0 of 1 file · Esc to stop");
        assert_eq!(super::progress(PUTTING_BACK, 3, 40), "Putting back 3 of 40 files");
    }

    #[test]
    fn the_note_for_the_model_is_capped() {
        let many: Vec<String> = (0..25).map(|n| format!("f{n}")).collect();
        let note = super::undo_note(false, &many, &[]);
        assert!(super::undo_note(true, &many, &[]).contains("/undo back") && !note.contains("/undo back"));
        assert!(note.ends_with("f19, and 5 more"), "{note}");
        assert!(!note.contains("Removed"));
    }
}

#[cfg(test)]
mod typed_label_tests {
    #[test]
    fn a_checkpoint_is_named_by_what_was_typed() {
        let skill = "<skill name=\"deploy\" location=\"/a/SKILL.md\">\nBody\n</skill>\n\nto prod";
        assert_eq!(super::first_typed_line(skill).as_deref(), Some("/skill:deploy to prod"));
        let template = include_str!("../builtin_prompts/plan.md");
        let plan = template.splitn(3, "---").nth(2).unwrap().trim().replace("$ARGUMENTS", "a todo app");
        assert_eq!(super::first_typed_line(&plan).as_deref(), Some("/plan a todo app"));
        assert_eq!(super::first_typed_line("\nfix it\nplease").as_deref(), Some("fix it"));
    }
}
