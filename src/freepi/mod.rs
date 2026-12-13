//! FreePi API harness integration for Typo.
//!
//! Powers Typo directly via the FreePi API (`https://api.freepi.ai` or
//! `FREEPI_BASE_URL`), providing:
//! - Guest trial, browser connect, and GitHub device-code authentication
//! - Origin-bound `0600` credential and consent storage
//! - Dynamic model catalog via `GET /client-version`
//! - Credits meter, ad slot fetching & impression reporting, and error notices
//! - Completion telemetry headers & credential protection guards
//! - Server-backed FreePi tools and slash commands

pub mod ads;
pub mod api;
pub mod auth;
pub mod catalog;
pub mod commands;
pub mod credentials;
pub mod credits;
pub mod errors;
pub mod guard;
pub mod header;
pub mod http;
pub mod tools;

use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicU64, Ordering},
};

static UI_REVISION: AtomicU64 = AtomicU64::new(0);

/// Monotonic revision bumped whenever FreePi credits/meter or ad banner state changes.
pub fn ui_revision() -> u64 {
    UI_REVISION.load(Ordering::Acquire)
}

/// Notify the TUI that FreePi meter/ad widgets should be rebuilt.
pub fn bump_ui_revision() {
    UI_REVISION.fetch_add(1, Ordering::Release);
}

/// Primary FreePi provider identifier in the Typo model catalog.
pub const PROVIDER_ID: &str = "free-pi";
/// Opt-in defense model group provider identifier.
pub const DEFENSE_PROVIDER_ID: &str = "free-pi-defense";
/// Default FreePi API origin.
pub const DEFAULT_BASE_URL: &str = "https://api.freepi.ai";
/// Default fallback model when `/client-version` does not advertise a catalog.
pub const DEFAULT_MODEL_ID: &str = "deepseek/deepseek-v4-flash";
/// Current consent version required by the FreePi API.
pub const CONSENT_VERSION: &str = "4";
/// Default output token ceiling for FreePi models.
pub const MAX_OUTPUT_TOKENS: u64 = 32_768;

/// Working rules appended to the system prompt ONLY when running on a FreePi provider
/// (`free-pi` / `free-pi-defense`). Mirrors `packages/cli/src/agent-rules.ts`.
pub const AGENT_RULES: &str = "\
## Working rules
- When you say you will run, check, or change something, make that tool call in the same
  turn. Never end a turn with only a plan or a script printed as text.
- If the same error appears twice, stop retrying variants. Read the relevant source, docs
  or full error output, or try a different approach. Do not re-read a file you already read
  unless it has changed.
- Before saying a task is done, check the result the user will see: run the program, open
  the output, or run the specific test. Say plainly what you checked and what you did not.
- End every turn with a short visible status: done, blocked and why, or the exact step that
  failed. Never an empty reply.
- For questions about free-pi itself (model, credits, limits, commands, restart), call the
  free_pi_docs tool instead of searching files. Credits are free-pi's usage unit, not model tokens.
- Write files longer than about 300 lines in parts, not one huge write.
- Never print whole env, config or credential files. Search for the specific name and never
  echo secret values.
- Ask before irreversible actions outside the project: deleting other tools' config or
  credentials, system or boot settings, bulk permission changes, remote root sessions.
- After finishing a task, suggest one concrete next step.";

/// Client identifier sent in `x-client-name` so `api.freepi.ai` can track
/// Typo's Rust binary release channel independently from npm `free-pi-cli`.
pub const CLIENT_NAME: &str = "typo";

/// FreePi CLI protocol compatibility version sent in `x-client-version`.
pub const PROTOCOL_VERSION: &str = "0.6.28";

/// Running Typo binary version (`Cargo.toml`), sent in `x-typo-version`.
pub fn typo_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Client protocol version sent in `x-client-version` and `/auth/connect/start`.
pub fn client_version() -> &'static str {
    PROTOCOL_VERSION
}

/// Active FreePi API base URL (`FREEPI_BASE_URL` or `https://api.freepi.ai`),
/// trimmed of trailing slashes.
pub fn base_url() -> String {
    let raw = std::env::var("FREEPI_BASE_URL")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_BASE_URL.to_owned());
    raw.trim_end_matches('/').to_owned()
}

/// OpenAI-compatible completions base URL (`<base_url>/v1`).
pub fn completions_base_url(base: &str) -> String {
    let trimmed = base.trim_end_matches('/');
    if trimmed.ends_with("/v1") {
        trimmed.to_owned()
    } else {
        format!("{trimmed}/v1")
    }
}

/// Normalize a URL to its `scheme://host[:port]` origin for credential binding.
pub fn normalize_origin(raw: &str) -> Option<String> {
    let parsed = url::Url::parse(raw.trim()).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host = parsed.host_str()?;
    let mut origin = format!("{}://{}", parsed.scheme().to_ascii_lowercase(), host.to_ascii_lowercase());
    if let Some(port) = parsed.port() {
        origin.push(':');
        origin.push_str(&port.to_string());
    }
    Some(origin)
}

/// Returns `true` if the provider ID belongs to FreePi.
pub fn is_freepi_provider(provider: &str) -> bool {
    matches!(provider, PROVIDER_ID | DEFENSE_PROVIDER_ID)
}

/// Returns `true` if `url` shares the same origin as the configured FreePi API.
pub fn is_freepi_url(url: &str) -> bool {
    let Some(target) = normalize_origin(url) else {
        return false;
    };
    let Some(expected) = normalize_origin(&base_url()) else {
        return false;
    };
    target == expected
}

/// Whether `FREEPI_KEEP_ENV_PROVIDERS` is enabled (unlocks non-FreePi env providers).
pub fn keep_env_providers() -> bool {
    std::env::var("FREEPI_KEEP_ENV_PROVIDERS")
        .ok()
        .map(|v| {
            let v = v.trim().to_ascii_lowercase();
            !v.is_empty() && !matches!(v.as_str(), "0" | "false" | "no" | "off")
        })
        .unwrap_or(false)
}

/// Whether `FREEPI_NO_GRAVITY_PIXEL=1` or ad-context opt-out is active.
pub fn ad_context_opted_out() -> bool {
    std::env::var("FREEPI_NO_GRAVITY_PIXEL")
        .ok()
        .is_some_and(|v| v.trim() == "1")
}

/// Whether `FREEPI_DEVICE_LOGIN=1|true` is set.
pub fn force_device_login() -> bool {
    std::env::var("FREEPI_DEVICE_LOGIN")
        .ok()
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true"))
}

/// Generate a random UUIDv4 string using `getrandom` (no external uuid crate needed).
pub fn new_uuid() -> String {
    let mut bytes = [0u8; 16];
    let _ = getrandom::getrandom(&mut bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15]
    )
}

/// Process-wide FreePi runtime state shared between provider headers, tools,
/// footer credits meter, ads, and slash commands.
#[derive(Default)]
pub struct RuntimeState {
    pub session_id: String,
    pub turn_id: String,
    pub cost_experiment_arm: Option<String>,
    pub latest_me: Option<api::MeResponse>,
    pub latest_banner_ad: Option<ads::AdCreative>,
    pub latest_inline_ad: Option<ads::AdCreative>,
    pub active_ad_token: Option<String>,
    pub last_user_text: Option<String>,
    pub last_assistant_text: Option<String>,
    pub consent_current: bool,
    pub is_guest: bool,
    pub turn_count: u64,
    pub pending_tool_errors: Vec<String>,
    pub pending_tool_meta: Vec<guard::ToolMetaEntry>,
    pub pending_compacted: Option<usize>,
    pub last_notice: Option<String>,
    pub latest_client_version: Option<api::ClientVersionResponse>,
    pub previous_non_freepi_model: Option<(String, String)>,
    pub last_freepi_model: Option<(String, String)>,
}

static STATE: OnceLock<Mutex<RuntimeState>> = OnceLock::new();

pub fn state() -> &'static Mutex<RuntimeState> {
    STATE.get_or_init(|| {
        Mutex::new(RuntimeState {
            session_id: new_uuid(),
            turn_id: new_uuid(),
            ..RuntimeState::default()
        })
    })
}

/// Start a new user turn (rotates `turn_id` and increments turn counter).
pub fn begin_turn(user_text: Option<&str>) -> String {
    let turn = new_uuid();
    if let Ok(mut guard) = state().lock() {
        guard.turn_id = turn.clone();
        guard.turn_count = guard.turn_count.saturating_add(1);
        if let Some(text) = user_text {
            guard.last_user_text = Some(text.to_owned());
        }
    }
    turn
}

/// Record assistant reply text for ad-context generation (redacted before sending).
pub fn record_assistant_text(text: &str) {
    if let Ok(mut guard) = state().lock() {
        guard.last_assistant_text = Some(text.to_owned());
    }
}

/// Update logical session ID to match the active Typo session.
pub fn set_session_id(session_id: &str) {
    if session_id.trim().is_empty() {
        return;
    }
    if let Ok(mut guard) = state().lock()
        && guard.session_id != session_id
    {
        guard.session_id = session_id.to_owned();
        guard.turn_id = new_uuid();
        guard.turn_count = 0;
        guard.last_user_text = None;
        guard.last_assistant_text = None;
        guard.pending_tool_meta.clear();
        guard.pending_tool_errors.clear();
        guard.pending_compacted = None;
        guard.active_ad_token = None;
    }
}

/// Trigger a non-blocking background refresh of `/me`, banner ad, and `/client-version`
/// when entering FreePi Mode.
pub fn refresh_session_async(offline: bool) {
    if crate::resources::offline(offline) {
        return;
    }
    catalog::refresh_background(offline);
    let Ok(agent_dir) = crate::resources::agent_dir() else {
        return;
    };
    let Some(cred) = credentials::load_credential(&agent_dir, &base_url()) else {
        return;
    };
    let token = cred.token;
    let base = base_url();
    let _ = std::thread::Builder::new()
        .name("freepi-mode-refresh".into())
        .spawn(move || {
            if let Ok(me) = api::fetch_me(&base, &token)
                && let Ok(mut st) = state().lock()
            {
                st.is_guest = me.guest;
                st.consent_current = me.consent_version.as_deref() == Some(CONSENT_VERSION);
                st.latest_me = Some(me);
                bump_ui_revision();
            }
            ads::refresh_banner_background(token);
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_origin_lowercases_and_strips_path() {
        assert_eq!(
            normalize_origin("https://API.FreePi.ai/v1/chat/completions").as_deref(),
            Some("https://api.freepi.ai")
        );
        assert_eq!(
            normalize_origin("http://127.0.0.1:8787/auth/guest").as_deref(),
            Some("http://127.0.0.1:8787")
        );
        assert_eq!(normalize_origin("ftp://example.com"), None);
    }

    #[test]
    fn completions_base_url_appends_v1_once() {
        assert_eq!(
            completions_base_url("https://api.freepi.ai"),
            "https://api.freepi.ai/v1"
        );
        assert_eq!(
            completions_base_url("https://api.freepi.ai/"),
            "https://api.freepi.ai/v1"
        );
        assert_eq!(
            completions_base_url("https://api.freepi.ai/v1"),
            "https://api.freepi.ai/v1"
        );
    }

    #[test]
    fn uuid_has_v4_shape() {
        let id = new_uuid();
        assert_eq!(id.len(), 36);
        let parts: Vec<_> = id.split('-').collect();
        assert_eq!(parts.len(), 5);
        assert!(parts[2].starts_with('4'));
    }
}
