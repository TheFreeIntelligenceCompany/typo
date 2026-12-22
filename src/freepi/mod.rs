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
pub(crate) mod artifacts;
pub mod auth;
pub mod catalog;
pub(crate) mod checkpoints;
pub(crate) mod choice;
pub mod commands;
pub(crate) mod copy_blocks;
pub mod credentials;
pub mod credits;
#[cfg(any(unix, windows))]
pub(crate) mod dream;
pub(crate) mod drive;
pub mod errors;
pub(crate) mod external;
pub(crate) mod fusion;
pub mod guard;
pub mod header;
pub(crate) mod herdr;
pub mod http;
pub(crate) mod images;
pub(crate) mod import;
pub(crate) mod jobs;
pub(crate) mod mobile;
pub(crate) mod private;
pub(crate) mod recap;
pub(crate) mod recovery;
pub(crate) mod relay;
pub(crate) mod room_policy;
pub(crate) mod rooms;
pub(crate) mod shield;
#[cfg(any(unix, windows))]
pub(crate) mod shield_prompt;
pub(crate) mod sites;
pub(crate) mod second_task_hint;
pub(crate) mod skill_lookup;
pub(crate) mod skills;
pub(crate) mod spending;
pub(crate) mod tool_view;
pub mod tools;
pub(crate) mod video;
pub(crate) mod video_links;
pub(crate) mod video_models;
pub(crate) mod video_notify;
pub(crate) mod web;

use std::collections::BTreeMap;
use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

static UI_REVISION: AtomicU64 = AtomicU64::new(0);
/// Set on a subagent child process to the session id it must send.
pub(crate) const ENV_SUBAGENT_SESSION: &str = "TYPO_SUBAGENT_FREEPI_SESSION";
/// In-process subagents: their own session id to the one they send.
static SUBAGENTS: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

/// `<parent>~sub-<n>`: FreePi takes the session slot under the parent id, so
/// parallel children are not refused. It accepts digits only for `n`, so a
/// nested id such as `sa-1.2` becomes `1002`.
pub(crate) fn subagent_session_id(child_id: &str) -> String {
    let root = std::env::var(ENV_SUBAGENT_SESSION)
        .ok()
        .or_else(|| state().lock().ok().map(|st| st.session_id.clone()))
        .unwrap_or_default();
    let root = root.split("~sub-").next().unwrap_or_default();
    let number: Vec<&str> = child_id.trim_start_matches("sa-").split('.').collect();
    format!("{root}~sub-{}", number.join("00"))
}

pub(crate) fn register_subagent(session: &str, child_id: &str) {
    let header = subagent_session_id(child_id);
    if let Ok(mut all) = SUBAGENTS.lock() {
        all.insert(session.to_owned(), header);
    }
}

/// The `x-session-id` of a subagent request, or `None` for the main session.
pub(crate) fn subagent_header_session(request_session: Option<&str>) -> Option<String> {
    std::env::var(ENV_SUBAGENT_SESSION).ok().or_else(|| {
        SUBAGENTS.lock().ok()?.get(request_session?).cloned()
    })
}

/// A `--redeem` code waiting for a sign-in.
static PENDING_REDEEM: Mutex<Option<String>> = Mutex::new(None);

pub(crate) fn redeem_after_sign_in(code: &str) {
    if let Ok(mut pending) = PENDING_REDEEM.lock() {
        *pending = Some(code.to_owned());
    }
}

fn redeem_pending(base: &str, token: &str) {
    let Some(code) = PENDING_REDEEM.lock().ok().and_then(|mut pending| pending.take()) else {
        return;
    };
    let notice = match api::redeem_code(base, token, &code) {
        Ok(reply) => format!(
            "Redeemed code {code}: +{} credits added.",
            reply["credits_added"].as_i64().map_or_else(String::new, credits::format_number)
        ),
        Err(error) => format!("Couldn't redeem code {code}: {error}. Run /redeem {code} to retry."),
    };
    if let Ok(mut st) = state().lock() {
        st.last_notice = Some(ads::sanitize_text(&notice));
    }
    bump_ui_revision();
}

/// Whether the session's selected model is a FreePi one.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Whether a person is at an interactive terminal that can draw ads.
static INTERACTIVE: AtomicBool = AtomicBool::new(false);
/// How long the ad fetched at launch still covers the first prompt.
const LAUNCH_AD_MAX_AGE: std::time::Duration = std::time::Duration::from_secs(60 * 60);

pub(crate) fn set_interactive(interactive: bool) {
    INTERACTIVE.store(interactive, Ordering::Release);
}

/// Off until Typo launches (owner, 2026-12-22): nothing requests, shows or reports an ad.
const ADS_ON: bool = false;

/// Ads are requested and reported only for an interactive FreePi terminal:
/// never for -p, JSON, RPC, ACP, SDK or subagent runs.
pub(crate) fn ads_live() -> bool {
    ADS_ON && active_now() && INTERACTIVE.load(Ordering::Acquire)
}

/// Whether the launch ad, fetched with `token`, still covers this first prompt.
pub(crate) fn take_launch_ad(token: Option<&str>) -> bool {
    state().lock().is_ok_and(|mut st| {
        st.launch_ad.take().is_some_and(|(owner, at)| {
            Some(owner.as_str()) == token && at.elapsed() < LAUNCH_AD_MAX_AGE
        })
    })
}

/// Record the selected provider. Background FreePi work stops once it is false.
pub(crate) fn set_active(active: bool) {
    ACTIVE.store(active, Ordering::Release);
}

pub(crate) fn active_now() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

fn explicit_provider(name: &str) -> bool {
    is_freepi_provider(&crate::timp::normalize_provider_name(name.trim()).to_ascii_lowercase())
}

/// Whether a model reference such as `free-pi/model` or `harness:x/free-pi/model` names FreePi.
fn names_freepi(model: &str) -> bool {
    let model = model.strip_prefix("harness:").and_then(|m| m.split_once('/')).map_or(model, |m| m.1);
    model.split_once('/').is_some_and(|(provider, _)| explicit_provider(provider))
}

/// A subagent request must not move a parent's work to FreePi. Checks what the
/// call named and the provider it resolved to.
pub(crate) fn subagent_would_leak(
    parent: &str,
    child: &str,
    provider: Option<&str>,
    model: Option<&str>,
) -> bool {
    !is_freepi_provider(parent)
        && (explicit_provider(child)
            || provider.is_some_and(explicit_provider)
            || model.is_some_and(names_freepi))
}

/// FreePi session tokens are HS256 JWTs.
fn freepi_token_shape(key: &str) -> bool {
    use base64::Engine as _;
    let mut parts = key.split('.');
    let (Some(head), Some(_), Some(_), None) = (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(head)
        .ok()
        .and_then(|bytes| json::parse(std::str::from_utf8(&bytes).ok()?).ok())
        .is_some_and(|header| header["alg"] == "HS256")
}

/// Whether `--api-key` may be bound to a FreePi provider: only when FreePi was
/// named on the command line, or the key is a FreePi token.
pub(crate) fn accepts_runtime_key(
    provider: Option<&str>,
    model: Option<&str>,
    scope: &[String],
    key: &str,
) -> bool {
    provider.is_some_and(explicit_provider)
        || model.is_some_and(names_freepi)
        || scope.iter().any(|pattern| names_freepi(pattern))
        || freepi_token_shape(key)
}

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
pub const PRIVATE_PROVIDER_ID: &str = "free-pi-private";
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
- Show exported OBJ and STL files with preview_3d_model. Use preview_media for local
  images, audio, and video. Use capture_screenshot for a local page, screen or file.
- After submitting a video, use resume_video with its job ID, never another create_video.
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
pub const PROTOCOL_VERSION: &str = "0.6.43";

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
    let mut origin = format!(
        "{}://{}",
        parsed.scheme().to_ascii_lowercase(),
        host.to_ascii_lowercase()
    );
    if let Some(port) = parsed.port() {
        origin.push(':');
        origin.push_str(&port.to_string());
    }
    Some(origin)
}

/// Returns `true` if the provider ID belongs to FreePi.
pub fn is_freepi_provider(provider: &str) -> bool {
    matches!(
        provider,
        PROVIDER_ID | DEFENSE_PROVIDER_ID | PRIVATE_PROVIDER_ID
    )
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

/// Whether ads are off, or `FREEPI_NO_GRAVITY_PIXEL=1` is set. Also keeps sponsored
/// results out of web search.
pub fn ad_context_opted_out() -> bool {
    !ADS_ON || user_opted_out_of_ad_context()
}

pub(crate) fn user_opted_out_of_ad_context() -> bool {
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
    /// Click token of the ad on screen, attached to the next completion once.
    pub active_ad_token: Option<String>,
    /// The ad whose impression was already reported.
    pub rendered_ad: Option<String>,
    /// Numbers banner requests so a late reply cannot replace a newer one.
    pub ad_seq: u64,
    /// Token and time of the launch ad request, unused by a prompt so far.
    pub launch_ad: Option<(String, std::time::Instant)>,
    pub last_user_text: Option<String>,
    pub last_assistant_text: Option<String>,
    /// The newest user/assistant pair includes another provider's messages.
    pub latest_pair_private: bool,
    pub consent_current: bool,
    pub is_guest: bool,
    pub started_guest_this_run: bool,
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
    begin_message(user_text, true)
}

/// `begin_turn`, or with `rotate` false, the first message on the turn whose launch ad covers it:
/// FreePi matches a completion to its ad request by turn ID.
pub(crate) fn begin_message(user_text: Option<&str>, rotate: bool) -> String {
    let mut turn = new_uuid();
    if let Ok(mut guard) = state().lock() {
        if rotate {
            guard.turn_id = turn.clone();
        } else {
            turn = guard.turn_id.clone();
        }
        guard.turn_count = guard.turn_count.saturating_add(1);
        guard.last_user_text = user_text.map(str::to_owned);
        if user_text.is_none() {
            guard.last_assistant_text = None;
        }
    }
    turn
}

/// Record assistant reply text for ad-context generation (redacted before sending).
pub fn record_assistant_text(text: Option<&str>) {
    if let Ok(mut guard) = state().lock() {
        guard.last_assistant_text = text.map(str::to_owned);
    }
}

/// Update logical session ID to match the active Typo session.
pub fn set_session_id(session_id: &str) {
    if session_id.trim().is_empty() {
        return;
    }
    rooms::session_changed(session_id);
    if let Ok(mut guard) = state().lock()
        && guard.session_id != session_id
    {
        shield::clear_session(&guard.session_id);
        private::clear_proof();
        recap::shutdown(false);
        spending::reset_saved_credit_consent();
        guard.session_id = session_id.to_owned();
        guard.turn_id = new_uuid();
        guard.turn_count = 0;
        guard.last_user_text = None;
        guard.last_assistant_text = None;
        guard.pending_tool_meta.clear();
        guard.pending_tool_errors.clear();
        guard.pending_compacted = None;
        guard.active_ad_token = None;
        guard.launch_ad = None; // it was requested for the previous session
        drop(guard);
        // Joining a review worker can require the FreePi state lock.
        #[cfg(any(unix, windows))]
        dream::stop();
    }
}

/// Drop all account-scoped state on sign-in, guest conversion and logout.
/// Only the active Typo session, public catalog and local model choices survive.
pub(crate) fn clear_account_state() {
    #[cfg(any(unix, windows))]
    dream::stop();
    video_notify::stop();
    video_models::clear();
    rooms::stop();
    recap::shutdown(false);
    private::clear_proof();
    shield::clear_all();
    spending::reset_account();
    if let Ok(mut old) = state().lock() {
        *old = RuntimeState {
            session_id: old.session_id.clone(),
            turn_id: new_uuid(),
            latest_client_version: old.latest_client_version.take(),
            previous_non_freepi_model: old.previous_non_freepi_model.take(),
            last_freepi_model: old.last_freepi_model.take(),
            ..Default::default()
        };
    }
    bump_ui_revision();
}

pub(super) fn credential_current(base: &str, token: &str) -> bool {
    base == base_url()
        && crate::resources::agent_dir()
            .ok()
            .and_then(|dir| credentials::load_credential(&dir, base))
            .is_some_and(|current| current.token == token)
}

/// A response from a previous sign-in must never repopulate the new meter or
/// enable an owner-only action. Check the issuer-bound credential at publication.
pub(crate) fn publish_account(base: &str, token: &str, me: api::MeResponse) -> bool {
    let Ok(mut st) = state().lock() else {
        return false;
    };
    if !credential_current(base, token) {
        return false;
    }
    st.is_guest = me.guest;
    st.consent_current = me.consent_version.as_deref() == Some(CONSENT_VERSION);
    st.latest_me = Some(me);
    bump_ui_revision();
    true
}

/// Refresh `/me` once per model reply, as the FreePi CLI does. This keeps the credit
/// display current, and FreePi limits accounts that send requests but never check in.
/// Print, RPC and subagent runs can exit right after the reply, so they refresh as the
/// request goes out instead.
pub(crate) fn refresh_account(after_reply: bool, offline: bool) {
    if !active_now()
        || after_reply != INTERACTIVE.load(Ordering::Acquire)
        || crate::resources::offline(offline)
    {
        return;
    }
    // A slow response must not replace the balance from a later refresh.
    static LATEST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let sequence = LATEST.fetch_add(1, Ordering::AcqRel) + 1;
    let _ = std::thread::Builder::new().name("freepi-account".into()).spawn(move || {
        let base = base_url();
        let credential = crate::resources::agent_dir()
            .ok()
            .and_then(|dir| credentials::load_credential(&dir, &base));
        if let Some(cred) = credential
            && let Ok(me) = api::fetch_me(&base, &cred.token)
            && LATEST.load(Ordering::Acquire) == sequence
        {
            publish_account(&base, &cred.token, me);
        }
    });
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
    // The launch ad belongs to the session's first message. After that (a model switch, say)
    // the next message asks for its own.
    let launch_turn = state().lock().ok().filter(|st| ads_live() && st.turn_count == 0).map(|mut st| {
        st.launch_ad = Some((token.clone(), std::time::Instant::now()));
        st.turn_id.clone()
    });
    let _ = std::thread::Builder::new()
        .name("freepi-mode-refresh".into())
        .spawn(move || {
            if !active_now() {
                return;
            }
            if let Ok(me) = api::fetch_me(&base, &token) {
                let guest = me.guest;
                if !publish_account(&base, &token, me) {
                    return;
                }
                if !guest && active_now() {
                    redeem_pending(&base, &token);
                }
            } else if !credential_current(&base, &token) {
                return;
            }
            if !active_now() {
                return;
            }
            // A private message sent in the meantime started its own turn, without an ad.
            if launch_turn.is_some_and(|turn| state().lock().is_ok_and(|st| st.turn_id == turn)) {
                ads::refresh_banner_background(token.clone(), "launch");
            }
            if active_now() {
                let _ = video_models::refresh(&base, &token);
            }
        });
}

/// Isolate the real account store, settings and prompt directories from both
/// the developer's home and other tests. Never mutate process-wide env vars.
#[cfg(test)]
pub(crate) fn isolated_test_home(test: &str) -> Option<std::path::PathBuf> {
    use std::{env, fs, process::Command};
    const CHILD: &str = "TYPO_FREEPI_TEST_HOME";
    if let Some(home) = env::var_os(CHILD) {
        let root = env::current_dir().unwrap().canonicalize().unwrap();
        assert_eq!(root, std::path::PathBuf::from(home).canonicalize().unwrap());
        assert_eq!(root, crate::resources::agent_dir().unwrap().canonicalize().unwrap());
        return Some(root);
    }
    let root = env::temp_dir().join(crate::session::uuid_v4().unwrap());
    fs::create_dir(&root).unwrap();
    let result = Command::new(env::current_exe().unwrap())
        .current_dir(&root)
        .env_clear()
        .env("HOME", &root)
        .env("PATH", env::var_os("PATH").unwrap_or_default())
        .env("TYPO_AGENT_DIR", &root)
        .env(CHILD, &root)
        .args(["--exact", test])
        .output().unwrap();
    fs::remove_dir_all(root).unwrap();
    let output = String::from_utf8_lossy(&result.stdout);
    assert!(result.status.success() && output.contains("1 passed"), "{output}\n{}", String::from_utf8_lossy(&result.stderr));
    None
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
    fn a_subagent_cannot_move_work_to_freepi() {
        for (child, provider, model) in [
            ("free-pi", Some("Free-Pi"), None),
            ("free-pi", None, Some("free-pi/deepseek-v4-flash")),
            ("free-pi-defense", None, None),
            ("anthropic", None, Some("harness:pi/free-pi/x")),
            ("harness:pi", Some("free-pi-private"), None),
        ] {
            assert!(subagent_would_leak("anthropic", child, provider, model), "{child} {model:?}");
            assert!(!subagent_would_leak("free-pi", child, provider, model));
        }
        assert!(!subagent_would_leak("openrouter", "openrouter", None, Some("deepseek/deepseek-chat")));
    }

    #[test]
    fn a_bare_api_key_is_not_sent_to_freepi() {
        // Header `{"alg":"HS256","kid":"a"}` against an RS256 one and a vendor key.
        let freepi = "eyJhbGciOiJIUzI1NiIsImtpZCI6ImEifQ.e30.sig";
        assert!(accepts_runtime_key(None, None, &[], freepi));
        assert!(!accepts_runtime_key(None, None, &[], "eyJhbGciOiJSUzI1NiJ9.e30.sig"));
        assert!(!accepts_runtime_key(None, Some("deepseek-v4-flash"), &[], "sk-ant-abc"));
        assert!(accepts_runtime_key(Some("free-pi"), None, &[], "key"));
        assert!(accepts_runtime_key(None, Some("free-pi/x"), &[], "key"));
        assert!(accepts_runtime_key(None, None, &["free-pi/*".into()], "key"));
    }

    #[test]
    fn a_subagent_session_hangs_off_the_parent_with_a_numeric_suffix() {
        set_session_id("0199-parent");
        for (child, suffix) in [("sa-3", "~sub-3"), ("sa-1.2", "~sub-1002")] {
            let id = subagent_session_id(child);
            assert!(id.ends_with(suffix) && id.matches("~sub-").count() == 1, "{id}");
        }
        register_subagent("child-session", "sa-7");
        assert!(subagent_header_session(Some("child-session")).unwrap().ends_with("~sub-7"));
        assert_eq!(subagent_header_session(Some("0199-parent")), None);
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
