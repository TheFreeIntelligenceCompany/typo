//! Local controller for opt-in FreePi Hive rooms and Telegram Remote sessions.
//!
//! This layer only proposes inbound text. The interactive caller must obtain
//! local consent and enforce its persisted taint policy before injecting it.
use super::{
    credentials::{self, TokenKind},
    relay::{RelayClient, RelayEvent, RelayMode},
};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Mutex, MutexGuard, OnceLock},
};

const PENDING_LIMIT: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandOrigin {
    Interactive,
    NonInteractive,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    Info(String),
    Warning(String),
    Chat {
        handle: String,
        text: String,
    },
    PromptProposal {
        id: String,
        text: String,
        revision: Option<i64>,
    },
    ControlRequest {
        id: String,
        provider_id: String,
        handle: String,
        revision: i64,
    },
    Linked(bool),
    Members(Vec<(String, String)>),
    StopTurn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputKind {
    UserPrompt,
    AssistantText,
    ToolOutcome { failed: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoomError {
    NotInteractive,
    Unauthenticated,
    InvalidCommand,
    AlreadyActive,
    Inactive,
    Stale,
    Busy,
    NotMember,
    NotReady,
    Connect,
}
impl std::fmt::Display for RoomError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::NotInteractive => "Sharing is controlled from this terminal only. Run /hive or /remote here.",
            Self::Unauthenticated => "Sharing needs a FreePi account. Run /login free-pi, then try again.",
            Self::InvalidCommand => "Usage: /hive [take|kick USER|end] or /remote [off].",
            Self::AlreadyActive => "A shared session is already open. Close it with /hive end or /remote off.",
            Self::Inactive => "No shared session is open. Run /hive or /remote to start one.",
            Self::Stale => "That request is no longer waiting. Ask the sender to send it again.",
            Self::Busy => "Typo is still replying. Try again when the reply is finished.",
            Self::NotMember => "That person is not in the room. Use a name shown in the chat with /hive kick.",
            Self::NotReady => "The shared session is still connecting. Try /hive take again in a moment.",
            Self::Connect => "Could not start the shared session. Run /login, then try again.",
        };
        f.write_str(message)
    }
}

struct Proposal {
    id: String,
    text: String,
    revision: Option<i64>,
    generation: u64,
}
struct Session {
    relay: RelayClient,
    mode: RelayMode,
    session_id: String,
    linked: bool,
    revision: i64,
    driver: String,
    settled: bool,
    remote_turn: bool,
    pending: VecDeque<Proposal>,
    controls: HashMap<String, (String, i64, u64)>,
    members: HashMap<String, String>,
}
#[derive(Default)]
struct Controller {
    session: Option<Session>,
}
static ROOMS: OnceLock<Mutex<Controller>> = OnceLock::new();
fn state() -> MutexGuard<'static, Controller> {
    ROOMS
        .get_or_init(|| Mutex::new(Controller::default()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// Starts or controls a room only for direct local interactive commands.
pub fn command(
    name: &str,
    arg: &str,
    origin: CommandOrigin,
    base_url: &str,
    jwt: &str,
    session_id: &str,
    title: &str,
) -> Result<Vec<Notice>, RoomError> {
    if origin != CommandOrigin::Interactive {
        return Err(RoomError::NotInteractive);
    }
    let name = name.trim_start_matches('/');
    let mut s = state();
    match (name, arg.trim()) {
        ("hive", "") | ("remote", "") => {
            if s.session.is_some() {
                return Err(RoomError::AlreadyActive);
            }
            if credentials::token_kind(jwt) != TokenKind::User {
                return Err(RoomError::Unauthenticated);
            }
            let mode = if name == "hive" {
                RelayMode::Hive
            } else {
                RelayMode::Remote
            };
            let relay = RelayClient::connect(mode, base_url, jwt, session_id, title)
                .map_err(|_| RoomError::Connect)?;
            s.session = Some(Session {
                relay,
                mode,
                session_id: session_id.to_owned(),
                linked: false,
                revision: 0,
                driver: "host".into(),
                settled: true,
                remote_turn: false,
                pending: VecDeque::new(),
                controls: HashMap::new(),
                members: HashMap::new(),
            });
            Ok(vec![Notice::Info(
                if mode == RelayMode::Hive {
                    "Hive is connecting."
                } else {
                    "Remote is connecting."
                }
                .into(),
            )])
        }
        ("remote", "off") | ("hive", "end") => {
            let expected = if name == "hive" {
                RelayMode::Hive
            } else {
                RelayMode::Remote
            };
            if !s.session.as_ref().is_some_and(|x| x.mode == expected) {
                return Err(RoomError::Inactive);
            }
            let Some(mut x) = s.session.take() else {
                return Err(RoomError::Inactive);
            };
            if x.mode == RelayMode::Hive {
                x.relay.end_room();
            }
            x.relay.stop();
            Ok(vec![Notice::Info("Relay session ended.".into())])
        }
        ("hive", "take") => {
            let x = s
                .session
                .as_mut()
                .filter(|x| x.mode == RelayMode::Hive)
                .ok_or(RoomError::Inactive)?;
            if !x.relay.ready() {
                return Err(RoomError::NotReady);
            }
            x.relay.take_control(x.revision);
            Ok(vec![])
        }
        ("hive", a) if a.starts_with("kick ") => {
            let id = a[5..].trim();
            let x = s
                .session
                .as_mut()
                .filter(|x| x.mode == RelayMode::Hive)
                .ok_or(RoomError::Inactive)?;
            let provider = x
                .members
                .get(id)
                .map(String::as_str)
                .or_else(|| {
                    x.members
                        .iter()
                        .find_map(|(p, h)| (h == id).then_some(p.as_str()))
                })
                .ok_or(RoomError::NotMember)?;
            x.relay.kick(provider);
            Ok(vec![])
        }
        _ => Err(RoomError::InvalidCommand),
    }
}

pub fn active() -> bool {
    state().session.is_some()
}

pub(crate) fn connected_trust() -> Option<super::room_policy::RoomTrust> {
    use super::room_policy::RoomTrust;
    state().session.as_ref().map(|session| match session.mode {
        RelayMode::Hive => RoomTrust::Hive,
        RelayMode::Remote => RoomTrust::Remote,
    })
}

/// True only for an accepted Remote turn in the specified live session.
/// Cleared by `busy(true)` or session/disconnect cleanup.
pub fn remote_turn(session_id: &str) -> bool {
    state()
        .session
        .as_ref()
        .is_some_and(|s| s.mode == RelayMode::Remote && s.session_id == session_id && s.remote_turn)
}
pub fn bound_to(session_id: &str) -> bool {
    state()
        .session
        .as_ref()
        .is_some_and(|s| s.session_id == session_id && s.relay.ready())
}
pub fn poll(idle: bool) -> Vec<Notice> {
    let mut s = state();
    let Some(x) = s.session.as_mut() else {
        return vec![];
    };
    let mut out = Vec::new();
    let mut disconnected = false;
    for e in discard_pre_disconnect(x.relay.drain()) {
        match e {
            RelayEvent::Ready { linked, link_url } if x.mode == RelayMode::Remote => {
                x.linked = linked;
                out.push(Notice::Linked(linked));
                if !linked {
                    if let Some(url) = link_url.filter(|u| safe_link(u)) {
                        out.push(Notice::Info(format!("Connect Telegram: {url}")))
                    }
                }
            }
            RelayEvent::Room { url, .. } => {
                if safe_link(&url) {
                    out.push(Notice::Info(format!("Hive room open: {url}")))
                } else {
                    out.push(Notice::Warning(
                        "Hive returned an invalid room link.".into(),
                    ))
                }
            }
            RelayEvent::HiveState {
                driver,
                revision,
                settled,
            } => {
                if revision >= x.revision {
                    x.revision = revision;
                    x.driver = driver;
                    x.settled = settled;
                    x.pending.clear();
                    x.controls.clear();
                }
            }
            RelayEvent::DriverChanged { driver, revision } => {
                if revision > x.revision {
                    x.revision = revision;
                    x.driver = driver;
                    x.pending.clear();
                    x.controls.clear();
                }
            }
            RelayEvent::Members { providers } => {
                x.members = providers.iter().cloned().collect();
                out.push(Notice::Members(providers));
            }
            RelayEvent::Chat { handle, text } if x.mode == RelayMode::Hive => {
                if let Some(text) = safe_text(&text) {
                    out.push(Notice::Chat {
                        handle: safe_handle(&handle),
                        text,
                    })
                }
            }
            RelayEvent::Prompt {
                id,
                handle: _,
                provider_id,
                revision,
                text,
            } => {
                let valid = prompt_allowed(
                    x.mode,
                    idle && x.settled,
                    x.relay.ready(),
                    x.linked,
                    x.pending.len(),
                    x.driver != "host",
                    x.revision,
                    revision,
                    provider_id.is_some(),
                    &text,
                );
                if valid {
                    let text = safe_text(&text).unwrap_or_default();
                    x.pending.push_back(Proposal {
                        id: id.clone(),
                        text: text.clone(),
                        revision,
                        generation: x.relay.generation(),
                    });
                    out.push(Notice::PromptProposal { id, text, revision });
                } else if x.mode == RelayMode::Hive {
                    if let Some(r) = revision {
                        x.relay.prompt_result(&id, r, false, "busy or stale");
                    }
                } else {
                    x.relay
                        .prompt_result(&id, revision.unwrap_or(0), false, "busy or unsafe");
                }
            }
            RelayEvent::ControlRequested {
                id,
                provider_id,
                handle,
                revision,
            } if x.mode == RelayMode::Hive => {
                if revision == x.revision && x.relay.ready() && x.controls.len() < PENDING_LIMIT {
                    x.controls.insert(
                        id.clone(),
                        (provider_id.clone(), revision, x.relay.generation()),
                    );
                    out.push(Notice::ControlRequest {
                        id,
                        provider_id,
                        handle: safe_handle(&handle),
                        revision,
                    });
                }
            }
            RelayEvent::Disconnected => {
                x.pending.clear();
                x.controls.clear();
                x.linked = false;
                x.remote_turn = false;
            }
            RelayEvent::Closed { reason }
                if x.mode == RelayMode::Remote && reason == "shutdown" =>
            {
                x.pending.clear();
                x.controls.clear();
                x.linked = false;
            }
            RelayEvent::Closed { .. } | RelayEvent::Error => {
                x.pending.clear();
                x.controls.clear();
                x.linked = false;
                disconnected = true;
                out.push(Notice::Warning("Relay disconnected.".into()));
            }
            RelayEvent::ServerError { .. } => out.push(Notice::Warning(
                "Relay server could not process the request.".into(),
            )),
            RelayEvent::Stop if x.mode == RelayMode::Remote => out.push(Notice::StopTurn),
            RelayEvent::Stop => {}
            RelayEvent::ApprovalAnswer { .. }
            | RelayEvent::Chat { .. }
            | RelayEvent::ControlRequested { .. }
            | RelayEvent::Ready { .. } => {}
        }
    }
    if x.relay.finished() && !disconnected {
        disconnected = true;
        out.push(Notice::Warning("Relay disconnected.".into()));
    }
    if !x.relay.ready() {
        x.pending.clear();
        x.controls.clear();
        x.linked = false;
        x.remote_turn = false;
    }
    if disconnected {
        s.session.take();
    }
    out
}

/// The caller obtains this text only after showing the exact proposal and
/// applying its session taint/consent checks. This function never injects it.
pub fn accept_prompt(
    id: &str,
    session_id: &str,
    idle: bool,
    origin: CommandOrigin,
) -> Result<String, RoomError> {
    if origin != CommandOrigin::Interactive {
        return Err(RoomError::NotInteractive);
    }
    let mut s = state();
    let x = s.session.as_mut().ok_or(RoomError::Inactive)?;
    if x.session_id != session_id || !x.relay.ready() {
        return Err(RoomError::Stale);
    }
    let pos = x
        .pending
        .iter()
        .position(|p| p.id == id)
        .ok_or(RoomError::Stale)?;
    let p = x.pending.remove(pos).ok_or(RoomError::Stale)?;
    if !idle || !x.settled {
        x.relay
            .prompt_result(id, p.revision.unwrap_or(0), false, "busy");
        return Err(RoomError::Busy);
    }
    if p.generation != x.relay.generation()
        || p.revision.is_some_and(|r| r != x.revision)
        || !safe_for_prompt(&p.text)
    {
        return Err(RoomError::Stale);
    }
    x.relay.prompt_result(id, p.revision.unwrap_or(0), true, "");
    x.settled = false;
    if x.mode == RelayMode::Remote {
        x.remote_turn = true;
    }
    x.relay.set_busy(false);
    Ok(p.text)
}
pub fn deny_prompt(id: &str, session_id: &str, origin: CommandOrigin) -> Result<(), RoomError> {
    if origin != CommandOrigin::Interactive {
        return Err(RoomError::NotInteractive);
    }
    let mut s = state();
    let x = s.session.as_mut().ok_or(RoomError::Inactive)?;
    if x.session_id != session_id || !x.relay.ready() {
        return Err(RoomError::Stale);
    }
    let pos = x
        .pending
        .iter()
        .position(|p| p.id == id)
        .ok_or(RoomError::Stale)?;
    let p = x.pending.remove(pos).ok_or(RoomError::Stale)?;
    x.relay
        .prompt_result(id, p.revision.unwrap_or(0), false, "denied");
    Ok(())
}
pub fn decide_control(
    id: &str,
    revision: i64,
    granted: bool,
    origin: CommandOrigin,
) -> Result<(), RoomError> {
    if origin != CommandOrigin::Interactive {
        return Err(RoomError::NotInteractive);
    }
    let mut s = state();
    let x = s
        .session
        .as_mut()
        .filter(|x| x.mode == RelayMode::Hive)
        .ok_or(RoomError::Inactive)?;
    if !x.relay.ready() || x.revision != revision {
        return Err(RoomError::Stale);
    }
    let (_, r, generation) = x.controls.remove(id).ok_or(RoomError::Stale)?;
    if r != revision || generation != x.relay.generation() {
        return Err(RoomError::Stale);
    }
    x.relay.grant_control(id, revision, granted);
    Ok(())
}
pub fn busy(settled: bool) {
    if let Some(x) = state().session.as_mut() {
        x.settled = settled;
        if settled {
            x.remote_turn = false;
        }
        x.relay.set_busy(settled);
        if settled {
            x.relay.mirror_settled();
        }
    }
}
/// Mirror only explicitly selected live output. Callers must omit injected Remote/Hive prompts; never pass tool arguments, results, or historical transcript text.
pub fn output(kind: OutputKind, text: &str) {
    if let Some(x) = state().session.as_ref() {
        if !x.relay.ready() || (x.mode == RelayMode::Remote && !x.linked) {
            return;
        }
        match kind {
            OutputKind::UserPrompt => {
                if !(x.mode == RelayMode::Remote && x.remote_turn) {
                    if let Some(t) = safe_text(text) {
                        x.relay.mirror_prompt(&t)
                    }
                }
            }
            OutputKind::AssistantText => {
                if let Some(t) = safe_output(text) {
                    x.relay.mirror_assistant(&t)
                }
            }
            OutputKind::ToolOutcome { failed } => {
                if safe_tool_name(text) {
                    x.relay.mirror_tool_outcome(text, failed)
                }
            }
        }
    }
}
pub fn session_changed(session_id: &str) {
    let mut s = state();
    if s.session
        .as_ref()
        .is_some_and(|x| x.session_id != session_id)
    {
        if let Some(mut x) = s.session.take() {
            if x.mode == RelayMode::Hive {
                x.relay.end_room();
            }
            x.relay.stop();
        }
    }
}
pub fn stop() {
    if let Some(mut x) = state().session.take() {
        if x.mode == RelayMode::Hive {
            x.relay.end_room();
        }
        x.relay.stop();
    }
}

fn safe_link(s: &str) -> bool {
    url::Url::parse(s).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str().is_some()
            && u.username().is_empty()
            && u.password().is_none()
    })
}
fn safe_handle(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .take(32)
        .collect()
}
fn safe_text(s: &str) -> Option<String> {
    if s.is_empty() || s.chars().count() > 8192 {
        return None;
    }
    let lower = s.to_ascii_lowercase();
    if ["[paste #", "<attachment", "[attachment", "<image", "!["]
        .iter()
        .any(|m| lower.contains(m))
        || has_secret_markers(&lower)
        || lower.split_whitespace().any(looks_secretish)
    {
        return None;
    }
    let normalized = s.replace("\r\n", "\n").replace('\r', "\n");
    if normalized.chars().any(|c| {
        (c.is_control() && !matches!(c, '\n' | '\t'))
            || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
    }) {
        return None;
    }
    for line in normalized.lines() {
        let trimmed = line.trim_start();
        let lower = trimmed.to_ascii_lowercase();
        if trimmed.starts_with('/')
            || trimmed.starts_with('!')
            || [
                "shell:",
                "bash:",
                "attachment:",
                "skill:",
                "/shell",
                "/attach",
                "/skill",
            ]
            .iter()
            .any(|p| lower.starts_with(p))
        {
            return None;
        }
        if trimmed
            .split_whitespace()
            .any(|word| word.starts_with('@') && word.len() > 1)
        {
            return None;
        }
    }
    Some(normalized)
}
fn looks_secretish(word: &str) -> bool {
    let word = word.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-');
    word.len() >= 32
        && word.bytes().any(|b| b.is_ascii_digit())
        && word.bytes().any(|b| b.is_ascii_alphabetic())
}
fn has_secret_markers(lower: &str) -> bool {
    [
        "bearer ",
        "sk-",
        "ghp_",
        "github_pat_",
        "xoxb-",
        "api_key",
        "api-key",
        "key=",
        "credential",
        "access_token",
        "refresh_token",
        "password",
        "secret=",
        "authorization:",
        "-----begin ",
    ]
    .iter()
    .any(|p| lower.contains(p))
}
fn safe_output(s: &str) -> Option<String> {
    if s.is_empty() || s.chars().count() > 64 * 1024 {
        return None;
    }
    // Strip terminal escapes before scanning so they cannot split a marker.
    let clean = crate::interactive::strip_ansi_and_controls(s, true);
    let lower = clean.to_ascii_lowercase();
    if has_secret_markers(&lower) || lower.split_whitespace().any(looks_secretish) {
        return None;
    }
    (!clean.is_empty()).then_some(clean)
}
fn discard_pre_disconnect(events: Vec<RelayEvent>) -> Vec<RelayEvent> {
    let first = events
        .iter()
        .rposition(|e| matches!(e, RelayEvent::Disconnected))
        .unwrap_or(0);
    events.into_iter().skip(first).collect()
}

fn prompt_allowed(
    mode: RelayMode,
    idle: bool,
    ready: bool,
    linked: bool,
    pending: usize,
    guest_driver: bool,
    current_revision: i64,
    frame_revision: Option<i64>,
    has_provider: bool,
    text: &str,
) -> bool {
    idle && ready
        && pending < PENDING_LIMIT
        && safe_text(text).is_some()
        && match mode {
            RelayMode::Hive => {
                guest_driver && has_provider && frame_revision == Some(current_revision)
            }
            RelayMode::Remote => linked,
        }
}
fn safe_for_prompt(s: &str) -> bool {
    safe_text(s).is_some()
}
fn safe_tool_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    #[test]
    fn room_errors_are_sentences_that_name_a_command() {
        use super::RoomError::*;
        for error in [NotInteractive, Unauthenticated, InvalidCommand, AlreadyActive, Inactive, NotMember, NotReady, Connect] {
            let text = error.to_string();
            assert!(text.starts_with(char::is_uppercase) && text.ends_with('.') && text.contains(" /"), "{text}");
        }
    }

    use super::*;
    #[test]
    fn remote_input_cannot_create_or_control_rooms() {
        let remote = CommandOrigin::NonInteractive;
        assert_eq!(
            command("/hive", "", remote, "", "", "", ""),
            Err(RoomError::NotInteractive)
        );
        assert_eq!(
            accept_prompt("", "", true, remote),
            Err(RoomError::NotInteractive)
        );
        assert_eq!(
            decide_control("", 0, true, remote),
            Err(RoomError::NotInteractive)
        );
    }

    #[test]
    fn blocks_control_text() {
        assert!(safe_text("/new").is_none());
        assert!(safe_text("!shell echo hi").is_none());
        assert!(safe_text("attachment: secret.png").is_none());
        assert!(safe_text("skill: deploy").is_none());
        assert!(safe_text("hello\u{7} world").is_none());
        assert_eq!(safe_text("hello world").as_deref(), Some("hello world"));
    }
    #[test]
    fn ingress_keeps_multiline_text_but_rejects_local_editor_controls() {
        assert_eq!(
            safe_text("first line\nsecond line").as_deref(),
            Some("first line\nsecond line")
        );
        assert!(safe_text("email a@example.com").is_some());
        assert!(safe_text("open @secret.txt").is_none());
        assert!(safe_text("line one\n/skill: hidden").is_none());
        assert!(safe_text("[paste #4 +40 lines]").is_none());
        assert!(safe_text("hello\u{1b}[31m").is_none());
    }
    #[test]
    fn outbound_content_redacts_secret_like_messages_and_terminal_controls() {
        assert!(safe_output("token Bearer abcdef").is_none());
        assert!(safe_output("key=secret-value").is_none());
        assert!(safe_output("key=\u{1b}[31msecret-value").is_none());
        assert!(safe_output("token aB4DzK8mN2pQ7rT9vX1cF5hJ3kL6wY0z").is_none());
        assert_eq!(
            safe_output("hello\u{1b}[31m\nworld").as_deref(),
            Some("hello\nworld")
        );
    }
    #[test]
    fn room_errors_have_safe_user_messages() {
        assert_eq!(
            RoomError::Stale.to_string(),
            "That request is no longer waiting. Ask the sender to send it again."
        );
        assert!(!RoomError::Unauthenticated.to_string().contains("token"));
    }
    #[test]
    fn reconnect_discards_queued_events_from_the_old_socket() {
        let events = vec![
            RelayEvent::Prompt {
                id: "old".into(),
                handle: "h".into(),
                provider_id: None,
                revision: None,
                text: "old draft".into(),
            },
            RelayEvent::Disconnected,
            RelayEvent::Ready {
                linked: true,
                link_url: None,
            },
        ];
        assert!(matches!(
            discard_pre_disconnect(events).as_slice(),
            [
                RelayEvent::Disconnected,
                RelayEvent::Ready { linked: true, .. }
            ]
        ));
    }
    #[test]
    fn stale_or_unlinked_proposals_are_rejected() {
        assert!(!prompt_allowed(
            RelayMode::Hive,
            true,
            true,
            false,
            0,
            true,
            3,
            Some(2),
            true,
            "draft"
        ));
        assert!(!prompt_allowed(
            RelayMode::Remote,
            true,
            true,
            false,
            0,
            false,
            0,
            None,
            false,
            "draft"
        ));
        assert!(!prompt_allowed(
            RelayMode::Remote,
            false,
            true,
            true,
            0,
            false,
            0,
            None,
            false,
            "draft"
        ));
        assert!(!prompt_allowed(
            RelayMode::Remote,
            true,
            false,
            true,
            0,
            false,
            0,
            None,
            false,
            "draft"
        ));
        assert!(prompt_allowed(
            RelayMode::Remote,
            true,
            true,
            true,
            0,
            false,
            0,
            None,
            false,
            "draft"
        ));
    }
    #[test]
    fn tool_outcomes_only_allow_names() {
        assert!(safe_tool_name("bash"));
        assert!(!safe_tool_name("bash echo secret"));
        assert!(!safe_tool_name("mcp__tool\nargs"));
    }
}
