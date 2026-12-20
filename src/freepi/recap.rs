//! One-time authenticated FreePi yearly recap for the active Typo session.

use crate::{
    freepi::{
        self, credentials,
        http::{self, HttpRequest},
    },
    provider::Cancellation,
};
use json::{JsonValue as Value, object};
use std::{
    path::PathBuf,
    sync::{Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(4);
const REQUEST_TIMEOUT_SECS: u64 = 4;
const QUIT_WINDOW: Duration = Duration::from_secs(60);
const MAX_RESPONSE_BYTES: usize = 48 * 1024;
const MAX_LINES: usize = 7;
const MAX_BODY_LINES: usize = 5;
const MAX_LINE_BYTES: usize = 256;
const MAX_CARD_BYTES: usize = 1_024;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Key {
    base: String,
    user: String,
    session: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Event {
    Shown,
    Dismissed,
    Quit,
    Launch,
}

impl Event {
    fn as_str(self) -> &'static str {
        match self {
            Self::Shown => "shown",
            Self::Dismissed => "dismissed",
            Self::Quit => "quit",
            Self::Launch => "launch",
        }
    }
}

#[derive(Default)]
struct Current {
    key: Option<Key>,
    agent_dir: Option<PathBuf>,
    generation: u64,
    active: bool,
    lines: Vec<String>,
    shown_at: Option<Instant>,
    launched_at: Option<Instant>,
    dismissed: bool,
    cancellation: Option<Cancellation>,
}

static CURRENT: OnceLock<Mutex<Current>> = OnceLock::new();
static REQUEST_GATE: OnceLock<Mutex<()>> = OnceLock::new();

fn current() -> &'static Mutex<Current> {
    CURRENT.get_or_init(|| Mutex::new(Current::default()))
}

fn request_gate() -> &'static Mutex<()> {
    REQUEST_GATE.get_or_init(|| Mutex::new(()))
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
}

fn valid_base(base: &str) -> bool {
    let Ok(url) = url::Url::parse(base) else {
        return false;
    };
    matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
}

fn eligible(online: bool, kind: credentials::TokenKind, subject: Option<&str>, user: &str) -> bool {
    online && kind == credentials::TokenKind::User && valid_id(user) && subject == Some(user)
}

/// Begin at most one background fetch for the verified user and Typo session.
pub(crate) fn start(user_id: &str, session_id: &str) {
    if !valid_id(user_id) || !valid_id(session_id) || !crate::process_env::model_network_enabled() {
        shutdown(false);
        return;
    }
    let base = freepi::base_url();
    let Ok(agent_dir) = crate::resources::agent_dir() else {
        shutdown(false);
        return;
    };
    if !valid_base(&base) {
        shutdown(false);
        return;
    }
    let key = Key {
        base,
        user: user_id.to_owned(),
        session: session_id.to_owned(),
    };
    let (generation, had_lines) = {
        let Ok(mut state) = current().lock() else {
            return;
        };
        if state.active
            && state.key.as_ref() == Some(&key)
            && state.agent_dir.as_deref() == Some(agent_dir.as_path())
        {
            return;
        }
        if let Some(cancel) = state.cancellation.take() {
            cancel.abort();
        }
        let had_lines = !state.lines.is_empty();
        state.generation = state.generation.wrapping_add(1).max(1);
        state.key = Some(key.clone());
        state.agent_dir = Some(agent_dir.clone());
        state.active = true;
        state.lines.clear();
        state.shown_at = None;
        state.launched_at = None;
        state.dismissed = false;
        (state.generation, had_lines)
    };
    if had_lines {
        freepi::bump_ui_revision();
    }
    if thread::Builder::new()
        .name("freepi-year-recap-fetch".into())
        .spawn(move || fetch_recap(key, agent_dir, generation))
        .is_err()
    {
        clear(generation);
    }
}

/// Return the optional, sanitized lines for the active account/session.
pub(crate) fn lines() -> Option<Vec<String>> {
    let state = current().lock().ok()?;
    (state.active && !state.lines.is_empty()).then(|| state.lines.clone())
}

/// Dismiss the visible card and report the event once.
pub(crate) fn dismiss() {
    let (key, dir, generation) = {
        let Ok(mut state) = current().lock() else {
            return;
        };
        if !state.active || state.dismissed || state.shown_at.is_none() {
            return;
        }
        let (Some(key), Some(dir)) = (state.key.clone(), state.agent_dir.clone()) else {
            return;
        };
        state.dismissed = true;
        state.lines.clear();
        (key, dir, state.generation)
    };
    freepi::bump_ui_revision();
    let _ = thread::Builder::new()
        .name("freepi-year-recap-event".into())
        .spawn(move || post_event(key, dir, generation, Event::Dismissed, false));
}

/// Stop on logout/session switch. `quit` is true only for an actual CLI quit.
pub(crate) fn shutdown(quit: bool) {
    let (key, dir, generation, post_quit, had_lines) = {
        let Ok(mut state) = current().lock() else {
            return;
        };
        if !state.active {
            if !quit {
                if let Some(cancel) = state.cancellation.take() {
                    cancel.abort();
                }
                state.generation = state.generation.wrapping_add(1).max(1);
                state.key = None;
                state.agent_dir = None;
            }
            return;
        }
        let Some(key) = state.key.clone() else {
            return;
        };
        let post_quit = quit && quit_event_due(state.shown_at, state.launched_at, Instant::now());
        let had_lines = !state.lines.is_empty();
        state.active = false;
        state.lines.clear();
        state.dismissed = true;
        if let Some(cancel) = state.cancellation.take() {
            cancel.abort();
        }
        let generation = state.generation;
        let dir = state.agent_dir.clone();
        if !post_quit {
            state.key = None;
            state.agent_dir = None;
        }
        (key, dir, generation, post_quit, had_lines)
    };
    if had_lines {
        freepi::bump_ui_revision();
    }
    if let (true, Some(dir)) = (post_quit, dir) {
        if thread::Builder::new()
            .name("freepi-year-recap-quit".into())
            .spawn(move || post_event(key, dir, generation, Event::Quit, true))
            .is_err()
        {
            clear(generation);
        }
    }
}

fn quit_event_due(shown_at: Option<Instant>, launched_at: Option<Instant>, now: Instant) -> bool {
    let since = shown_at.or(launched_at);
    since.is_some_and(|at| {
        now.checked_duration_since(at)
            .is_some_and(|d| d <= QUIT_WINDOW)
    })
}

fn clear(generation: u64) {
    if let Ok(mut state) = current().lock()
        && state.generation == generation
    {
        state.key = None;
        state.agent_dir = None;
        state.active = false;
        state.lines.clear();
        state.cancellation = None;
    }
}

fn matches_current(key: &Key, generation: u64, allow_shutdown: bool) -> bool {
    current().lock().is_ok_and(|state| {
        state.generation == generation
            && state.key.as_ref() == Some(key)
            && (state.active || allow_shutdown)
    })
}

fn token_for_user(agent_dir: &std::path::Path, key: &Key) -> Option<String> {
    if !crate::process_env::model_network_enabled() || !valid_base(&key.base) {
        return None;
    }
    let credential = credentials::load_credential(agent_dir, &key.base)?;
    let kind = credentials::token_kind(&credential.token);
    let subject = credentials::jwt_sub(&credential.token);
    eligible(true, kind, subject.as_deref(), &key.user).then_some(credential.token)
}

fn fetch_recap(key: Key, agent_dir: PathBuf, generation: u64) {
    let Some(response) = request(
        &key,
        &agent_dir,
        generation,
        "GET",
        "/me/year-recap",
        None,
        false,
    ) else {
        return;
    };
    if !(200..300).contains(&response.status) || response.body.len() > MAX_RESPONSE_BYTES {
        return;
    }
    let Some(parsed) = parse_response(&response.body) else {
        return;
    };
    if !matches_current(&key, generation, false) || token_for_user(&agent_dir, &key).is_none() {
        return;
    }
    let event = if parsed.variant == Some(Variant::Control) {
        let Ok(mut state) = current().lock() else {
            return;
        };
        if !state.active || state.generation != generation || state.launched_at.is_some() {
            return;
        }
        state.launched_at = Some(Instant::now());
        Some(Event::Launch)
    } else if parsed.show && !parsed.lines.is_empty() {
        let Ok(mut state) = current().lock() else {
            return;
        };
        if !state.active || state.generation != generation || state.dismissed {
            return;
        }
        state.shown_at = Some(Instant::now());
        state.lines = parsed.lines;
        Some(Event::Shown)
    } else {
        None
    };
    if let Some(event) = event {
        if event == Event::Shown {
            freepi::bump_ui_revision();
        }
        post_event(key, agent_dir, generation, event, false);
    }
}

fn post_event(key: Key, agent_dir: PathBuf, generation: u64, event: Event, allow_shutdown: bool) {
    let _ = request(
        &key,
        &agent_dir,
        generation,
        "POST",
        "/me/year-recap/event",
        Some(&event_body(event, &key.session)),
        allow_shutdown,
    );
    if allow_shutdown {
        clear(generation);
    }
}

fn request(
    key: &Key,
    agent_dir: &std::path::Path,
    generation: u64,
    method: &'static str,
    path: &'static str,
    body: Option<&str>,
    allow_shutdown: bool,
) -> Option<http::HttpResponse> {
    let _gate = request_gate().lock().ok()?;
    if !matches_current(key, generation, allow_shutdown) {
        return None;
    }
    let token = token_for_user(agent_dir, key)?;
    if !matches_current(key, generation, allow_shutdown) {
        return None;
    }
    let cancellation = Cancellation::with_timeout(REQUEST_TIMEOUT);
    {
        let mut state = current().lock().ok()?;
        if state.generation != generation
            || state.key.as_ref() != Some(key)
            || (!state.active && !allow_shutdown)
        {
            return None;
        }
        state.cancellation = Some(cancellation.clone());
    }
    let url = format!("{}{}", key.base.trim_end_matches('/'), path);
    let headers = [("x-client-name", freepi::CLIENT_NAME)];
    let request = HttpRequest {
        method,
        url: &url,
        bearer: Some(&token),
        headers: &headers,
        body,
        timeout_secs: REQUEST_TIMEOUT_SECS,
        follow_redirects: false,
    };
    let response = http::send_cancellable(&request, || cancellation.aborted()).ok();
    drop(token);
    if let Ok(mut state) = current().lock()
        && state.generation == generation
    {
        state.cancellation = None;
    }
    response
}

fn parse_response(body: &str) -> Option<ParsedResponse> {
    if body.len() > MAX_RESPONSE_BYTES {
        return None;
    }
    let response = json::parse(body).ok()?;
    let show = response["show"].as_bool()?;
    let variant = match response["variant"].as_str() {
        Some("control") => Some(Variant::Control),
        Some("treatment") => Some(Variant::Treatment),
        Some(_) => return None,
        None => None,
    };
    let lines = if show && response["card"].is_object() {
        card_lines(&response["card"])
    } else {
        Vec::new()
    };
    Some(ParsedResponse {
        show,
        variant,
        lines,
    })
}

struct ParsedResponse {
    show: bool,
    variant: Option<Variant>,
    lines: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Variant {
    Control,
    Treatment,
}

fn card_lines(card: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    let mut bytes = 0;
    let mut add = |raw: &str| {
        if lines.len() == MAX_LINES || bytes == MAX_CARD_BYTES {
            return;
        }
        let clean = freepi::ads::redact_secrets(raw);
        let clean = crate::interactive::strip_ansi_and_controls(&clean, false);
        let line = clean
            .chars()
            .scan(0usize, |count, ch| {
                let next = count.saturating_add(ch.len_utf8());
                if next > MAX_LINE_BYTES.min(MAX_CARD_BYTES.saturating_sub(bytes)) {
                    return None;
                }
                *count = next;
                Some(ch)
            })
            .collect::<String>()
            .trim()
            .to_owned();
        if !line.is_empty() {
            bytes += line.len();
            lines.push(line);
        }
    };
    if let Some(title) = card["title"].as_str() {
        add(title);
    }
    for line in card["lines"].members().take(MAX_BODY_LINES) {
        if let Some(text) = line.as_str() {
            add(text);
        }
    }
    if let Some(hint) = card["dismiss_hint"].as_str() {
        add(hint);
    }
    drop(add);
    lines
}

fn event_body(event: Event, session_id: &str) -> String {
    object! { event: event.as_str(), session_id: session_id }.dump()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_lines_are_sanitized_bounded_and_exclude_unrelated_metadata() {
        let card = json::parse(
            r#"{
                "title":"Your year in Freepi\u001b[31m",
                "lines":["3 active days", "api_key=sk12345678901234567890", "third", "fourth", "fifth", "sixth", "seventh"],
                "share_text":"private share copy",
                "share_url":"https://example.invalid/private",
                "dismiss_hint":"press /d to dismiss\n"
            }"#,
        )
        .unwrap();
        let lines = card_lines(&card);
        assert_eq!(lines.len(), MAX_LINES);
        assert_eq!(lines[0], "Your year in Freepi");
        assert!(!lines.join(" ").contains("sk12345678901234567890"));
        assert!(!lines.join(" ").contains("private share copy"));
        assert!(!lines.join(" ").contains("https://example.invalid/private"));
        assert!(lines.iter().all(|line| line.len() <= MAX_LINE_BYTES));
        assert!(lines.iter().all(|line| !line.chars().any(char::is_control)));
    }

    #[test]
    fn recap_requires_a_matching_signed_in_online_user() {
        use credentials::TokenKind::{Guest, Unknown, User};
        assert!(eligible(true, User, Some("user-1"), "user-1"));
        assert!(!eligible(false, User, Some("user-1"), "user-1"));
        assert!(!eligible(true, Guest, Some("user-1"), "user-1"));
        assert!(!eligible(true, Unknown, Some("user-1"), "user-1"));
        assert!(!eligible(true, User, Some("user-2"), "user-1"));
        assert!(!eligible(true, User, None, "user-1"));
    }

    #[test]
    fn parses_control_and_treatment_response_shapes_and_rejects_oversize_bodies() {
        let control = parse_response(r#"{"show":false,"variant":"control"}"#).unwrap();
        assert!(!control.show);
        assert_eq!(control.variant, Some(Variant::Control));
        let treatment = parse_response(
            r#"{"show":true,"variant":"treatment","card":{"title":"Year","lines":["Active"],"dismiss_hint":"/d"}}"#,
        )
        .unwrap();
        assert!(treatment.show);
        assert_eq!(
            treatment.lines,
            vec!["Year".to_owned(), "Active".to_owned(), "/d".to_owned()]
        );
        assert!(parse_response(&" ".repeat(MAX_RESPONSE_BYTES + 1)).is_none());
    }

    #[test]
    fn quit_event_matches_the_reference_window_and_survives_dismissal() {
        let now = Instant::now();
        assert!(quit_event_due(Some(now - QUIT_WINDOW), None, now));
        assert!(!quit_event_due(
            Some(now - QUIT_WINDOW - Duration::from_millis(1)),
            None,
            now
        ));
        assert!(quit_event_due(
            None,
            Some(now - Duration::from_secs(59)),
            now
        ));
        assert!(!quit_event_due(
            None,
            Some(now - QUIT_WINDOW - Duration::from_secs(1)),
            now
        ));
        assert!(quit_event_due(
            Some(now - Duration::from_secs(10)),
            Some(now),
            now
        ));
        assert!(!quit_event_due(None, None, now));
    }

    #[test]
    fn event_body_contains_only_event_and_the_bound_session_id() {
        let body = json::parse(&event_body(Event::Dismissed, "session-1")).unwrap();
        assert_eq!(body["event"], "dismissed");
        assert_eq!(body["session_id"], "session-1");
        assert!(body["user_id"].is_null());
        assert!(body["token"].is_null());
    }
}
