//! The private child of Typo Chromatic. The phone authorizes this process.
//! The renderer receives a single-use approval URL and a confirmation code.
use serde_json::{Value, json};
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::time::{Duration, Instant};
use typo::freepi::{self, ads, api, auth, catalog};
use typo::{AgentBuilder, AgentSession};

const BASE: &str = freepi::DEFAULT_BASE_URL;
type Outcome<T> = Result<T, &'static str>;

fn accepted(input: &Value) -> bool {
    input["op"] == "connect" && input["consent"] == freepi::CONSENT_VERSION
}

fn can_renew(previous: Option<&str>) -> bool {
    previous.is_none_or(|version| {
        matches!((version.parse::<u32>(), freepi::CONSENT_VERSION.parse::<u32>()),
            (Ok(old), Ok(current)) if old < current)
    })
}

fn confirmed_prompt(input: &Value) -> Option<&str> {
    if input["op"] != "ask" || input["confirmCredits"] != true {
        return None;
    }
    input["text"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 2048)
}

fn session_expired(raw: &str) -> bool {
    // The provider appends this hint to a 401, making the complete string
    // invalid JSON. The catalog API reports errors as HTTP status lines.
    raw.trim_end()
        .ends_with("\nRun /login to reconnect to FreePi.")
        || raw.starts_with("401:")
        || raw.starts_with("HTTP 401")
        || freepi::errors::parse_provider_error(raw).is_some_and(|detail| {
            detail.status == Some(401)
                || matches!(
                    detail.code.as_str(),
                    "unauthorized" | "expired_token" | "consent_required"
                )
        })
}

fn valid_code(code: &str) -> bool {
    code.len() == 9
        && code.bytes().enumerate().all(|(i, b)| {
            if i == 4 {
                b == b'-'
            } else {
                b"23456789ABCDEFGHJKMNPQRSTUVWXYZ".contains(&b)
            }
        })
}

fn valid_link(url: &str, code: &str) -> bool {
    valid_code(code)
        && url
            .strip_prefix("https://freepi.ai/connect#t=")
            .is_some_and(|t| {
                t.len() == 43
                    && t.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            })
}

fn emit(event: Value) -> Outcome<()> {
    let mut out = io::stdout().lock();
    writeln!(out, "{event}")
        .and_then(|_| out.flush())
        .map_err(|_| "Window closed.")
}

fn allowed_access(access: Option<&str>) -> bool {
    access == Some("free_unlimited")
}

fn eligible(model: &api::CatalogModel) -> bool {
    model.free
        && allowed_access(model.access.as_deref())
        && !model.unavailable
        && model.section.as_deref() != Some("defense")
        && !model.id.trim().is_empty()
}

fn free_model(info: &api::ClientVersionResponse) -> Outcome<&str> {
    if matches!(
        auth::evaluate_version_gate(freepi::client_version(), info),
        auth::VersionGate::Block { .. }
    ) || info
        .typo_min
        .as_ref()
        .is_some_and(|min| auth::compare_semver(freepi::typo_version(), min).is_lt())
    {
        return Err("Update Typo before signing in.");
    }
    info.models
        .iter()
        .filter(|m| eligible(m))
        .min_by_key(|m| Some(m.id.as_str()) != info.default_model.as_deref())
        .map(|m| m.id.as_str())
        .ok_or("No unlimited free model available. Try later.")
}

fn connect(input: &Receiver<Value>) -> Outcome<String> {
    let start = api::start_connect(BASE, None, None)
        .map_err(|_| "Cannot reach FreePi sign-in. Try again.")?;
    if !valid_link(&start.connect_url, &start.confirm_code)
        || start.poll_secret.is_empty()
        || start.session_id.is_empty()
        || start.expires_in == 0
    {
        return Err("Invalid sign-in link. Try again.");
    }
    let end = Instant::now() + Duration::from_secs(start.expires_in.min(1800));
    let mut delay = start.interval;
    emit(json!({"type":"qr","url":start.connect_url,"code":start.confirm_code}))?;
    loop {
        let remaining = end.saturating_duration_since(Instant::now());
        // Closing the private pipe or cancelling abandons the pairing session.
        if !matches!(
            input.recv_timeout(Duration::from_secs(delay.max(1)).min(remaining)),
            Err(RecvTimeoutError::Timeout)
        ) {
            return Err("Sign-in cancelled.");
        }
        if Instant::now() >= end {
            return Err("Code expired. Start again.");
        }
        use api::PollResult::*;
        match api::poll_connect(BASE, &start.session_id, &start.poll_secret, None, || {
            !matches!(input.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty))
        })
        .map_err(|_| "Sign-in interrupted. Start again.")?
        {
            Pending { retry_after } => delay = retry_after.unwrap_or(delay).max(start.interval),
            Token(t) if !t.trim().is_empty() && Instant::now() < end => return Ok(t),
            Denied(_) => return Err("Sign-in declined on phone."),
            ConsentRequired => return Err("Review FreePi terms and try again."),
            _ => return Err("Code expired or used. Start again."),
        }
    }
}

fn conversation(dir: &Path, token: &str) -> Outcome<AgentSession> {
    let account =
        || api::fetch_me(BASE, token).map_err(|_| "Could not confirm account. Sign in again.");
    let mut me = account()?;
    // This follows explicit acceptance of the current version and phone
    // approval. Returning accounts can retain their older consent at login.
    if !me.guest && can_renew(me.consent_version.as_deref()) {
        api::submit_user_consent(BASE, token, freepi::CONSENT_VERSION)
            .map_err(|_| "Cannot update consent. Sign in again.")?;
        me = account()?;
    }
    if me.guest || me.consent_version.as_deref() != Some(freepi::CONSENT_VERSION) {
        return Err("Cannot confirm FreePi consent. Check for updates.");
    }
    let info = catalog::refresh(dir, Some(token)).map_err(|_| "Cannot load models. Try again.")?;
    let model = free_model(&info)?;
    let session = AgentBuilder::new()
        .provider(freepi::PROVIDER_ID).model(model).api_key(token)
        .working_dir(dir).no_tools().no_context_files().extensions(false).approve_project(false).in_memory()
        .thinking("off")
        .system_prompt("You are Typo on Game Boy Color. Answer coding questions in brief plain text. The screen is 18 columns wide. Prefer ASCII, no markdown tables. You have no tools or file access.")
        .build().map_err(|_| "Unable to start Typo.")?;
    if session.provider() != Some(freepi::PROVIDER_ID) || session.model() != Some(model) {
        return Err("Free model unavailable.");
    }
    if let Ok(mut state) = freepi::state().lock() {
        state.consent_current = true;
    }
    Ok(session)
}

fn run() -> Outcome<()> {
    let dir = std::env::current_dir()
        .and_then(|d| d.canonicalize())
        .map_err(|_| "Missing workspace.")?;
    if io::stdout().is_terminal() || io::stdin().is_terminal() || freepi::base_url() != BASE {
        return Err("Open the Typo Chromatic app to sign in.");
    }
    for name in ["TYPO_AGENT_DIR", "HOME", "TMPDIR"] {
        let path = std::env::var_os(name)
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_absolute())
            .and_then(|p| p.canonicalize().ok());
        if path.as_ref() != Some(&dir) {
            return Err("Cannot isolate Typo settings. Reopen the app.");
        }
    }
    if !dir
        .read_dir()
        .is_ok_and(|mut entries| entries.next().is_none())
    {
        return Err("Expected an empty workspace. Reopen the app.");
    }
    let (tx, input) = sync_channel(1);
    std::thread::spawn(move || {
        let stdin = io::stdin();
        let mut reader = stdin.lock();
        loop {
            let mut line = String::new();
            use std::io::Read;
            let Ok(1..=32768) = reader.by_ref().take(32769).read_line(&mut line) else {
                break;
            };
            let Ok(cmd) = serde_json::from_str(&line) else {
                break;
            };
            if tx.send(cmd).is_err() {
                break;
            }
        }
    });
    if !input.recv().is_ok_and(|cmd| accepted(&cmd)) {
        return Err("Review FreePi terms first.");
    }
    let info = api::check_client_version(BASE, None)
        .map_err(|_| "Cannot reach FreePi. Check the network.")?;
    free_model(&info)?;
    let token = connect(&input)?;
    let mut chat = conversation(&dir, &token)?;
    emit(json!({"type":"online"}))?;
    let mut banner = None;
    let mut turn = 0_u64;
    while let Ok(cmd) = input.recv() {
        if cmd["op"] == "shown" {
            if cmd["turn"].as_u64() == Some(turn)
                && let Some(ad) = banner.take()
            {
                let session = freepi::state()
                    .lock()
                    .map_err(|_| "Cannot report the ad.")?
                    .session_id
                    .clone();
                ads::post_impression(BASE, &token, &session, &ad);
            }
            continue;
        }
        let text = confirmed_prompt(&cmd).ok_or("Review the prompt and credit notice first.")?;
        // FreePi can use a paid fallback even for an eligible model. Require
        // a separate confirmation for every prompt and recheck the catalog.
        let info = match api::check_client_version(BASE, Some(&token)) {
            Ok(info) => info,
            Err(e) if session_expired(&e.to_string()) => {
                return Err("Session expired. Please sign in again.");
            }
            Err(_) => {
                emit(
                    json!({"type":"error","text":"Could not check the model. Nothing sent. Try again."}),
                )?;
                continue;
            }
        };
        free_model(&info)?;
        if !info
            .models
            .iter()
            .any(|m| eligible(m) && Some(m.id.as_str()) == chat.model())
        {
            return Err("Free access changed. Sign in for a new model.");
        }
        // The SDK's normal background ad fetch requires a saved credential.
        // Here credentials stay in memory and impressions follow a visible ad.
        turn += 1;
        banner = ads::fetch_ad_next(BASE, &token, "banner", "turn")
            .ok()
            .flatten();
        // The CLI can confirm its ad via a completion header. In WebKit a
        // fetched banner can still be offscreen. Only "shown" may confirm it.
        freepi::state()
            .lock()
            .map_err(|_| "Cannot prepare request.")?
            .active_ad_token = None;
        if let Some(ad) = &banner {
            emit(
                json!({"type":"ad","turn":turn,"text":ads::sanitize_text(&format!("{} {}", ad.title, ad.body))}),
            )?;
        }
        match chat.prompt(text) {
            Ok(response) if !response.text.trim().is_empty() => {
                emit(json!({"type":"answer","text":response.text}))?;
            }
            Ok(_) => emit(json!({"type":"error","text":"Empty reply. Try again."}))?,
            Err(e) if session_expired(&e.to_string()) => {
                return Err("Session expired. Please sign in again.");
            }
            Err(e) => {
                let detail = freepi::errors::parse_provider_error(&e.to_string());
                let code = detail.as_ref().map(|x| x.code.as_str()).unwrap_or("");
                let message = match code {
                    "daily_cap" | "hourly_ceiling" | "rate_limited" => {
                        "Free limit reached. Try later."
                    }
                    "concurrent_session" => "FreePi is busy in another session.",
                    "model_requires_credits" | "premium_allowance" => {
                        "Free model unavailable. Try later."
                    }
                    _ => "No reply from FreePi. Check the network and retry.",
                };
                emit(json!({"type":"error","text":message}))?;
            }
        }
    }
    Ok(())
}

fn main() {
    if let Err(text) = run() {
        let _ = emit(json!({"type":"offline","text":text}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_pairing_urls_and_deceptive_confirmation_codes() {
        assert!(!valid_link("https://freepi.ai/sign-in", "ABCD-EFGH"));
        assert!(!valid_link("http://freepi.ai/connect#t=", "ABCD-EFGH"));
        assert!(!valid_link("https://freepi.ai/connect#t=", "ABCD-EFGH"));
        assert!(!valid_code("ABCD-EFG\n"));
        assert!(!valid_code("ABCD-EF0I"));
        assert!(valid_code("2345-ABCD"));
    }

    #[test]
    fn free_model_selection_fails_closed() {
        assert!(allowed_access(Some("free_unlimited")));
        assert!(!allowed_access(Some("premium_only")));
        assert!(!allowed_access(Some("")));
        assert!(!allowed_access(Some("free_trial")));
        assert!(!allowed_access(None));
    }

    #[test]
    #[ignore = "Reads the current public FreePi catalog over HTTPS"]
    fn current_freepi_catalog_allows_this_build() {
        let info = api::check_client_version(BASE, None).expect("anonymous client-version request");
        let model = free_model(&info).expect("compatible client and unlimited free model");
        assert!(!model.trim().is_empty());
        for m in &info.models {
            if m.id == model {
                assert_eq!(m.access.as_deref(), Some("free_unlimited"));
                assert!(m.free && !m.unavailable);
                assert_ne!(m.section.as_deref(), Some("defense"));
            } else if !m.free || m.access.as_deref() != Some("free_unlimited") {
                assert!(!eligible(m));
            }
        }
        println!("Eligible public FreePi model: {model}");
    }

    #[test]
    fn only_explicit_current_consent_can_open_a_session() {
        assert!(!accepted(&Value::Null));
        assert!(!accepted(&json!({"op":"connect"})));
        assert!(!accepted(&json!({"op":"ask","consent":"4"})));
        assert!(accepted(
            &json!({"op":"connect","consent":freepi::CONSENT_VERSION})
        ));
    }

    #[test]
    fn sends_require_explicit_credit_confirmation_on_each_prompt() {
        let mut cmd = json!({"op":"ask","text":"  Help  "});
        assert_eq!(confirmed_prompt(&cmd), None);
        cmd["confirmCredits"] = json!("true");
        assert_eq!(confirmed_prompt(&cmd), None);
        cmd["confirmCredits"] = json!(true);
        assert_eq!(confirmed_prompt(&cmd), Some("Help"));
        cmd["text"] = json!(" ");
        assert_eq!(confirmed_prompt(&cmd), None);
        cmd["text"] = json!("a".repeat(2049));
        assert_eq!(confirmed_prompt(&cmd), None);
    }

    #[test]
    fn only_missing_or_older_consent_can_be_renewed() {
        assert!(can_renew(None));
        assert!(can_renew(Some("3")));
        assert!(!can_renew(Some(freepi::CONSENT_VERSION)));
        assert!(!can_renew(Some("999")));
        assert!(!can_renew(Some("unknown")));
    }

    #[test]
    fn reauthenticate_on_provider_and_catalog_401_but_keep_transient_failures() {
        assert!(session_expired(
            "401: Unauthorized\nRun /login to reconnect to FreePi."
        ));
        assert!(session_expired("HTTP 401 (unauthorized)"));
        assert!(!session_expired("HTTP 503"));
        assert!(!session_expired("Operation timed out"));
    }
}
