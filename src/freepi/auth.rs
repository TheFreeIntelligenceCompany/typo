//! FreePi authentication, consent, version gate, and logout flows.
//!
//! Mirrors the FreePi CLI auth lifecycle:
//! 1. Version gate via `GET /client-version` (`min` / `latest`)
//! 2. Interactive consent (`CONSENT_VERSION = "4"`) with non-TTY guard
//! 3. Guest trial (`POST /auth/guest`) -> Web Connect (`POST /auth/connect/start` + poll)
//!    -> GitHub Device Flow (`POST /auth/github/device` + `/auth/consent` + `/auth/token`)
//! 4. Server-side revocation on logout (`POST /auth/logout-all`) + local cleanup

use crate::{
    Error,
    freepi::{self, api, credentials},
};
use std::{
    io::{self, IsTerminal, Write},
    path::Path,
    time::{Duration, Instant},
};

mod guest;
pub(crate) use guest::{
    GuestLoginResult, first_task_hint, format_guest_bonus_box, guest_near_wall_note,
    guest_startup_note, should_offer_guest_signin,
};

pub const CONSENT_TEXT: &str = "\
free-pi is free. In exchange, we show you ads and may train on your data.
If you want to use free-pi, you accept that. If you don't, don't use it.
You must be at least 13 in the US, 16 in the EEA/UK, or 18 elsewhere.
Terms: https://freepi.ai/terms   Privacy: https://freepi.ai/privacy";

pub const NON_INTERACTIVE_CONSENT_TEXT: &str = "\
free-pi first-run consent needs an interactive terminal (stdin is not a TTY). \
Run `typo` in a terminal once to review and accept; after that, non-interactive runs work.";

pub const REPROMPT_CONSENT_TEXT: &str = "\
free-pi is free. In exchange, we show you ads and may train on your data.
If you want to use free-pi, you accept that. If you don't, don't use it.
You must be at least 13 in the US, 16 in the EEA/UK, or 18 elsewhere.
Terms: https://freepi.ai/terms   Privacy: https://freepi.ai/privacy
If you decline, free-pi exits and asks again next time.";

/// Result of comparing the running CLI version against `/client-version`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VersionGate {
    Ok,
    Notice {
        latest: String,
        message: Option<String>,
    },
    Block {
        min: String,
        latest: Option<String>,
    },
}

/// Compare two dotted semver strings (`major.minor.patch`).
pub fn compare_semver(a: &str, b: &str) -> std::cmp::Ordering {
    let parse = |s: &str| -> (u64, u64, u64) {
        let core = s
            .trim()
            .trim_start_matches('v')
            .split('-')
            .next()
            .unwrap_or("");
        let mut it = core.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
        (
            it.next().unwrap_or(0),
            it.next().unwrap_or(0),
            it.next().unwrap_or(0),
        )
    };
    parse(a).cmp(&parse(b))
}

/// Evaluate `/client-version` against `current`.
pub fn evaluate_version_gate(current: &str, info: &api::ClientVersionResponse) -> VersionGate {
    if let Some(ref min) = info.min
        && compare_semver(current, min).is_lt()
    {
        return VersionGate::Block {
            min: min.clone(),
            latest: info.latest.clone(),
        };
    }
    if let Some(ref latest) = info.latest
        && compare_semver(current, latest).is_lt()
    {
        return VersionGate::Notice {
            latest: latest.clone(),
            message: info.notice.clone(),
        };
    }
    VersionGate::Ok
}

/// Parse a `y`/`yes` consent answer.
pub fn parse_consent_answer(answer: &str) -> bool {
    matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

/// Prompt interactively on stdin/stderr for consent.
pub fn prompt_consent(reprompt: bool) -> Result<bool, Error> {
    if !io::stdin().is_terminal() {
        return Err(NON_INTERACTIVE_CONSENT_TEXT.into());
    }
    let mut stderr = io::stderr();
    writeln!(
        stderr,
        "\n{}\n",
        if reprompt {
            REPROMPT_CONSENT_TEXT
        } else {
            CONSENT_TEXT
        }
    )?;
    write!(stderr, "Accept? [y/N] ")?;
    stderr.flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(parse_consent_answer(&line))
}

/// Best-effort browser opener (never fails if headless/SSH).
pub fn open_browser(url: &str) -> bool {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return false;
    }
    let headless = std::env::var_os("SSH_CONNECTION").is_some()
        || std::env::var_os("SSH_CLIENT").is_some()
        || std::env::var_os("SSH_TTY").is_some()
        || (cfg!(target_os = "linux")
            && std::env::var_os("DISPLAY").is_none()
            && std::env::var_os("WAYLAND_DISPLAY").is_none());
    if headless {
        return false;
    }
    #[cfg(target_os = "macos")]
    let res = crate::process_env::command("open").arg(url).spawn();
    #[cfg(target_os = "linux")]
    let res = crate::process_env::command("xdg-open").arg(url).spawn();
    #[cfg(target_os = "windows")]
    let res = crate::process_env::command("cmd")
        .args(["/C", "start", "", url])
        .spawn();
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    let res: io::Result<std::process::Child> =
        Err(io::Error::new(io::ErrorKind::Other, "unsupported"));
    res.is_ok()
}

/// Characters a server-supplied URL or code must not carry to the terminal:
/// controls (escape sequences), whitespace, and Unicode bidi/format marks that
/// can make displayed text differ from what is opened or typed.
fn is_unsafe_char(c: char) -> bool {
    c.is_control()
        || c.is_whitespace()
        || matches!(
            c,
            '\u{061C}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2069}' | '\u{FEFF}'
        )
}

fn sanitized(text: &str) -> String {
    text.chars().filter(|&c| !is_unsafe_char(c)).collect()
}

/// An http(s) URL with a non-empty host, no userinfo (`user@host`) and no
/// unsafe characters. Only such a URL is linked or opened in a browser.
fn is_safe_link(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = if authority.starts_with('[') {
        authority
    } else {
        authority.split(':').next().unwrap_or_default()
    };
    !url.chars().any(is_unsafe_char) && !authority.contains('@') && !host.is_empty()
}

/// Print a sign-in URL and code so they can be selected and copied. The URL
/// is validated once: a safe URL is also an OSC 8 link on a terminal and is
/// opened in the browser; any other URL prints as sanitised plain text with
/// a warning and is never opened. Returns whether the browser was opened.
fn print_sign_in(out: &mut impl Write, heading: &str, url: &str, code: &str) -> io::Result<bool> {
    let safe = is_safe_link(url);
    writeln!(out, "\n{heading}")?;
    if safe && io::stderr().is_terminal() {
        writeln!(
            out,
            "  URL:  {}",
            crate::terminal_image::hyperlink(url, url)
        )?;
    } else {
        writeln!(out, "  URL:  {}", sanitized(url))?;
    }
    if !safe {
        writeln!(
            out,
            "  Warning: the server sent a sign-in URL that is not a plain http(s) link, so Typo will not open it. Check it carefully before visiting."
        )?;
    }
    let code = sanitized(code);
    if !code.is_empty() {
        writeln!(out, "  Code: {code}")?;
    }
    Ok(safe && open_browser(url))
}

/// Run the FreePi browser "Connect this terminal" login flow.
pub fn run_connect_login(
    agent_dir: &Path,
    base_url: &str,
    guest_jwt: Option<&str>,
    mut cancel: impl FnMut() -> bool,
) -> Result<String, Error> {
    let attr = credentials::load_attribution(agent_dir);
    let started = api::start_connect(
        base_url,
        attr.referral_code.as_deref(),
        attr.signup_src.as_deref(),
    )?;

    let mut stderr = io::stderr();
    if print_sign_in(
        &mut stderr,
        "Connect this terminal to FreePi:",
        &started.connect_url,
        &started.confirm_code,
    )? {
        writeln!(stderr, "Opened browser. Waiting for approval...")?;
    } else {
        writeln!(stderr, "Open the URL above in your browser to sign in...")?;
    }
    stderr.flush()?;

    let deadline = Instant::now() + Duration::from_secs(started.expires_in.max(60));
    let mut interval = Duration::from_secs(started.interval.max(1));
    let slow_after = Instant::now() + Duration::from_secs(600);

    loop {
        if cancel() {
            return Err("Login cancelled".into());
        }
        if Instant::now() >= deadline {
            return Err("Sign-in timed out. Run /login to try again.".into());
        }
        if Instant::now() >= slow_after {
            interval = Duration::from_secs(10);
        }
        crate::oauth_http::wait(interval, &mut cancel)?;
        match api::poll_connect(
            base_url,
            &started.session_id,
            &started.poll_secret,
            guest_jwt,
            &mut cancel,
        )? {
            api::PollResult::Token(token) => {
                credentials::save_credential(agent_dir, &token, base_url)?;
                freepi::clear_account_state();
                credentials::save_consent_receipt(agent_dir, freepi::CONSENT_VERSION)?;
                if let Ok(mut st) = freepi::state().lock() {
                    st.consent_current = true;
                    st.is_guest = credentials::token_kind(&token) == credentials::TokenKind::Guest;
                }
                let _ = writeln!(io::stderr(), "  ✓ Connected to FreePi!");
                return Ok(token);
            }
            api::PollResult::Pending { retry_after } => {
                if let Some(secs) = retry_after {
                    interval = Duration::from_secs(secs.max(1));
                }
            }
            api::PollResult::ConsentRequired => {
                return Err("Consent required before completing sign-in.".into());
            }
            api::PollResult::Denied(msg) => return Err(msg.into()),
            api::PollResult::Expired(msg) => return Err(msg.into()),
            api::PollResult::AlreadyUsed(msg) => return Err(msg.into()),
        }
    }
}

/// Run the FreePi GitHub device-code login flow (`--device-login` / `FREEPI_DEVICE_LOGIN=1`).
pub fn run_device_login(
    agent_dir: &Path,
    base_url: &str,
    mut cancel: impl FnMut() -> bool,
) -> Result<String, Error> {
    let attr = credentials::load_attribution(agent_dir);
    let flow = api::start_device_flow(base_url)?;
    api::submit_device_consent(
        base_url,
        &flow.session_id,
        attr.referral_code.as_deref(),
        attr.signup_src.as_deref(),
    )?;

    let browser_url = flow
        .verification_uri_complete
        .as_deref()
        .unwrap_or(&flow.verification_uri);
    let mut stderr = io::stderr();
    if print_sign_in(
        &mut stderr,
        "Sign in to FreePi with GitHub:",
        browser_url,
        &flow.user_code,
    )? {
        writeln!(
            stderr,
            "Opened browser. Waiting for GitHub authorization..."
        )?;
    } else {
        writeln!(
            stderr,
            "Open the URL above and enter the code to sign in..."
        )?;
    }
    stderr.flush()?;

    let deadline = Instant::now() + Duration::from_secs(flow.expires_in.max(60));
    let mut interval = Duration::from_secs(flow.interval.max(5));

    loop {
        if cancel() {
            return Err("Login cancelled".into());
        }
        if Instant::now() >= deadline {
            return Err("Device login timed out. Run /login to try again.".into());
        }
        crate::oauth_http::wait(interval, &mut cancel)?;
        match api::poll_device_token(
            base_url,
            &flow.session_id,
            flow.poll_secret.as_deref(),
            &mut cancel,
        )? {
            api::PollResult::Token(token) => {
                credentials::save_credential(agent_dir, &token, base_url)?;
                freepi::clear_account_state();
                credentials::save_consent_receipt(agent_dir, freepi::CONSENT_VERSION)?;
                if let Ok(mut st) = freepi::state().lock() {
                    st.consent_current = true;
                    st.is_guest = false;
                }
                let _ = writeln!(io::stderr(), "  ✓ Connected to FreePi!");
                return Ok(token);
            }
            api::PollResult::Pending { retry_after } => {
                if let Some(secs) = retry_after {
                    interval = Duration::from_secs(secs.max(1));
                }
            }
            api::PollResult::ConsentRequired => {
                api::submit_device_consent(
                    base_url,
                    &flow.session_id,
                    attr.referral_code.as_deref(),
                    attr.signup_src.as_deref(),
                )?;
            }
            api::PollResult::Denied(msg) => return Err(msg.into()),
            api::PollResult::Expired(msg) => return Err(msg.into()),
            api::PollResult::AlreadyUsed(msg) => return Err(msg.into()),
        }
    }
}

/// Start and save a FreePi guest trial for the explicit `/login guest` action.
/// The caller owns the TTY and consent prompts; this function refuses to run
/// without a current receipt and never replaces an existing FreePi credential.
pub(crate) fn run_guest_login(agent_dir: &Path) -> Result<GuestLoginResult, Error> {
    if !credentials::has_current_consent_receipt(agent_dir) {
        return Err("Accept the FreePi terms before starting a guest trial.".into());
    }
    let base_url = freepi::base_url();
    if credentials::guest_credential_conflict(agent_dir)? {
        return Err(
            "A FreePi credential is already stored. Guest sign-in left it unchanged.".into(),
        );
    }

    let attribution = credentials::load_attribution(agent_dir);
    let guest = match api::start_guest(
        &base_url,
        attribution.referral_code.as_deref(),
        attribution.signup_src.as_deref(),
    )? {
        Ok(guest) => guest,
        Err((_, code, _)) if code == "region_unavailable" => {
            return Err("FreePi guest access is unavailable in this region.".into());
        }
        Err(_) => return Err("FreePi guest access is currently unavailable.".into()),
    };
    if credentials::token_kind(&guest.token) != credentials::TokenKind::Guest {
        return Err("FreePi returned an invalid guest credential.".into());
    }

    credentials::save_guest_credential_if_missing(agent_dir, &guest.token, &base_url)?;
    freepi::clear_account_state();
    if let Ok(mut state) = freepi::state().lock() {
        state.is_guest = true;
        state.started_guest_this_run = true;
        state.consent_current = true;
    }
    Ok(GuestLoginResult {
        token: guest.token,
        claim_code: guest.claim_code,
        github_bonus_credits: guest.github_bonus_credits,
        first_task_treatment: guest.first_task_treatment,
    })
}

/// Interactive login entrypoint choosing device-code or web connect flow.
pub fn run_login(
    agent_dir: &Path,
    device_login: bool,
    cancel: impl FnMut() -> bool,
) -> Result<String, Error> {
    let base_url = freepi::base_url();
    if !credentials::has_current_consent_receipt(agent_dir) {
        if !prompt_consent(false)? {
            return Err("FreePi consent declined.".into());
        }
        credentials::save_consent_receipt(agent_dir, freepi::CONSENT_VERSION)?;
    }
    let guest_jwt = credentials::load_credential(agent_dir, &base_url)
        .filter(|c| credentials::token_kind(&c.token) == credentials::TokenKind::Guest)
        .map(|c| c.token);
    if device_login || freepi::force_device_login() {
        run_device_login(agent_dir, &base_url, cancel)
    } else {
        run_connect_login(agent_dir, &base_url, guest_jwt.as_deref(), cancel)
    }
}

/// Ensure a valid FreePi token exists on startup (reusing stored credential,
/// starting a guest trial if allowed, or prompting interactive login).
pub fn ensure_authenticated(agent_dir: &Path, device_login: bool) -> Result<String, Error> {
    let base_url = freepi::base_url();
    if let Some(cred) = credentials::load_credential(agent_dir, &base_url) {
        let is_guest = credentials::token_kind(&cred.token) == credentials::TokenKind::Guest;
        if let Ok(mut st) = freepi::state().lock() {
            st.is_guest = is_guest;
            st.consent_current = credentials::has_current_consent_receipt(agent_dir);
        }
        if let Ok(me) = api::fetch_me(&base_url, &cred.token) {
            if me.consent_version.as_deref() != Some(freepi::CONSENT_VERSION) && !me.guest {
                if !prompt_consent(true)? {
                    return Err("FreePi consent declined.".into());
                }
                let _ = api::submit_user_consent(&base_url, &cred.token, freepi::CONSENT_VERSION);
                let _ = credentials::save_consent_receipt(agent_dir, freepi::CONSENT_VERSION);
            }
            if let Ok(mut st) = freepi::state().lock() {
                st.consent_current = true;
                st.is_guest = me.guest;
                st.latest_me = Some(me);
            }
            return Ok(cred.token);
        }
    }

    // No valid credential yet: require consent first.
    if !credentials::has_current_consent_receipt(agent_dir) {
        if !prompt_consent(false)? {
            return Err("FreePi consent declined.".into());
        }
        credentials::save_consent_receipt(agent_dir, freepi::CONSENT_VERSION)?;
    }

    // Try guest trial first unless user explicitly requested device login.
    if !device_login && !freepi::force_device_login() {
        let attr = credentials::load_attribution(agent_dir);
        match api::start_guest(
            &base_url,
            attr.referral_code.as_deref(),
            attr.signup_src.as_deref(),
        )? {
            Ok(guest) => {
                credentials::save_credential(agent_dir, &guest.token, &base_url)?;
                if let Ok(mut st) = freepi::state().lock() {
                    st.is_guest = true;
                    st.consent_current = true;
                }
                return Ok(guest.token);
            }
            Err((_, code, msg)) if code == "region_unavailable" => {
                return Err(format!("FreePi is not available in your region: {msg}").into());
            }
            Err(_) => {
                // Fall back to interactive browser/device login when guest mode is off.
            }
        }
    }

    run_login(agent_dir, device_login, || false)
}

/// Revoke server-side sessions (`POST /auth/logout-all`) and clear local credentials.
pub fn run_logout(agent_dir: &Path) -> Result<String, Error> {
    let base_url = freepi::base_url();
    let mut revoked = false;
    if let Some(cred) = credentials::load_credential(agent_dir, &base_url)
        && credentials::token_kind(&cred.token) != credentials::TokenKind::Guest
    {
        if api::logout_all(&base_url, &cred.token).is_ok() {
            revoked = true;
        }
    }
    credentials::clear_credentials(agent_dir)?;
    freepi::clear_account_state();
    freepi::video_models::clear();
    freepi::shield::clear_all();
    freepi::spending::reset_saved_credit_consent();
    freepi::rooms::stop();
    if let Ok(mut st) = freepi::state().lock() {
        st.latest_me = None;
        st.is_guest = false;
    }
    if revoked {
        Ok("Signed out of FreePi (server sessions revoked and local credentials cleared).".into())
    } else {
        Ok("Signed out of FreePi (local credentials cleared).".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_http_urls_become_links() {
        assert!(is_safe_link("https://freepi.ai/connect#t=abc"));
        assert!(is_safe_link("http://localhost:8080/device?x=1"));
        assert!(is_safe_link("https://[::1]:8443/device"));
        assert!(!is_safe_link("javascript:alert(1)"));
        assert!(!is_safe_link("file:///etc/passwd"));
        assert!(!is_safe_link(
            "https://evil.example/\x1b]8;;https://x\x1b\\"
        ));
        assert!(!is_safe_link("https://freepi.ai/\x07"));
        assert!(!is_safe_link("https://freepi.ai/a b"));
        assert!(!is_safe_link("https://freepi.ai/\u{202E}gpj.exe"));
        assert!(!is_safe_link("https://freepi.ai\u{2066}/x"));
        assert!(!is_safe_link("https://freepi.ai/\u{200F}"));
        assert!(!is_safe_link("https://freepi.ai/\u{061C}"));
        assert!(!is_safe_link("https://freepi.ai@evil.example/connect"));
        assert!(!is_safe_link("https://user:pw@freepi.ai/"));
        assert!(!is_safe_link("https:///path"));
        assert!(!is_safe_link("https://:443/path"));
    }

    #[test]
    fn unsafe_sign_in_urls_and_codes_print_as_plain_sanitised_text() {
        let mut out = Vec::new();
        let opened = print_sign_in(
            &mut out,
            "Sign in:",
            "https://freepi.ai@evil.example/\x1b[31m\u{202E}x",
            "AB\x1b[2J\u{202E}C D",
        )
        .unwrap();
        assert!(!opened);
        let out = String::from_utf8(out).unwrap();
        assert!(
            out.contains("  URL:  https://freepi.ai@evil.example/[31mx\n"),
            "{out:?}"
        );
        assert!(out.contains("Warning:"), "{out:?}");
        assert!(out.contains("  Code: AB[2JCD\n"), "{out:?}");
        assert!(
            !out.contains('\x1b') && !out.contains('\u{202E}'),
            "{out:?}"
        );
    }

    #[test]
    fn semver_comparison_and_version_gate() {
        let info = api::ClientVersionResponse {
            min: Some("0.5.0".into()),
            latest: Some("0.6.28".into()),
            notice: Some("New models available".into()),
            ..Default::default()
        };
        assert_eq!(
            evaluate_version_gate("0.4.9", &info),
            VersionGate::Block {
                min: "0.5.0".into(),
                latest: Some("0.6.28".into())
            }
        );
        assert_eq!(
            evaluate_version_gate("0.5.1", &info),
            VersionGate::Notice {
                latest: "0.6.28".into(),
                message: Some("New models available".into())
            }
        );
        assert_eq!(evaluate_version_gate("0.6.28", &info), VersionGate::Ok);
    }

    #[test]
    fn consent_answer_parsing() {
        assert!(parse_consent_answer("y"));
        assert!(parse_consent_answer("YES\n"));
        assert!(!parse_consent_answer("n"));
        assert!(!parse_consent_answer(""));
    }
}
