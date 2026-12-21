//! OpenAI Codex browser/device authorization and refresh grants.
use crate::{
    Error,
    provider::{Cancellation, config_value},
};
#[cfg(any(unix, windows))]
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use json::{JsonValue as Value, object};

const CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";
const TOKEN: &str = "https://auth.openai.com/oauth/token";

fn required<'a>(value: &'a Value, key: &str) -> Result<&'a str, Error> {
    value[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Missing {key} in OpenAI Codex OAuth response").into())
}

fn post(
    url: &str,
    content_type: &str,
    data: &str,
    cancelled: impl FnMut() -> bool,
) -> Result<(u16, Value), Error> {
    let config = format!(
        "url = {}\nheader = {}\ndata-binary = {}\n",
        config_value(url),
        config_value(&format!("Content-Type: {content_type}")),
        config_value(data)
    );
    let (status, body) = crate::mcp::post_cancellable(&config, cancelled)?;
    Ok((status, json::parse(&body).unwrap_or(Value::Null)))
}

fn token(fields: &[(&str, &str)], cancelled: impl FnMut() -> bool) -> Result<Value, Error> {
    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(fields.iter().copied().chain([("client_id", CLIENT_ID)]))
        .finish();
    let (status, res) = post(TOKEN, "application/x-www-form-urlencoded", &body, cancelled)?;
    if !(200..300).contains(&status) {
        return Err(format!("OpenAI Codex token request failed ({status})").into());
    }
    let access = required(&res, "access_token")?;
    let refresh = required(&res, "refresh_token")?;
    let expires = res["expires_in"]
        .as_f64()
        .filter(|v| v.is_finite() && *v >= 0.)
        .ok_or("Missing expires_in in OpenAI Codex token response")?;
    let account = crate::codex_responses::account_id(access)
        .ok_or("Failed to extract accountId from token")?;
    Ok(
        object! {"type":"oauth",access:access,refresh:refresh,expires:crate::session::millis().saturating_add((expires*1000.) as u64),accountId:account},
    )
}

pub(crate) fn refresh(stored: &Value, cancel: &Cancellation) -> Result<Value, Error> {
    token(
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", required(stored, "refresh")?),
        ],
        || cancel.aborted(),
    )
}

#[cfg(any(unix, windows))]
mod interactive {
    use super::*;
    use crate::terminal::{Key, Mode, Terminal};
    use sha2::{Digest, Sha256};
    use std::{
        io::Write,
        net::TcpListener,
        time::{Duration, Instant},
    };
    use url::Url;

    const REDIRECT: &str = "http://localhost:1455/auth/callback";
    const DEVICE_REDIRECT: &str = "https://auth.openai.com/deviceauth/callback";
    const DEVICE_URL: &str = "https://auth.openai.com/codex/device";

    fn aborted(term: &mut Terminal) -> bool {
        matches!(
            term.poll_key(),
            Ok(Some(Key::Cancel | Key::Interrupt | Key::Eof)) | Err(_)
        )
    }
    fn exchange(
        code: &str,
        verifier: &str,
        redirect: &str,
        term: &mut Terminal,
    ) -> Result<Value, Error> {
        token(
            &[
                ("grant_type", "authorization_code"),
                ("code", code),
                ("code_verifier", verifier),
                ("redirect_uri", redirect),
            ],
            || aborted(term),
        )
    }
    fn manual(input: &str, state: &str, redirect: &Url) -> Result<String, Error> {
        let input = crate::interactive::sign_in::normalize(input)?;
        let parsed = Url::parse(&input).ok();
        let (code, returned) = if let Some(url) = parsed.as_ref() {
            if url.origin() != redirect.origin() || url.path() != redirect.path() {
                return Err("Paste the complete callback URL from this Codex login".into());
            }
            let fields: std::collections::HashMap<_, _> =
                url::form_urlencoded::parse(url.query().unwrap_or_default().as_bytes())
                    .into_owned()
                    .collect();
            (
                fields.get("code").cloned().unwrap_or_default(),
                fields.get("state").cloned(),
            )
        } else if input.contains("code=") {
            let fields: std::collections::HashMap<_, _> =
                url::form_urlencoded::parse(input.as_bytes())
                    .into_owned()
                    .collect();
            (
                fields.get("code").cloned().unwrap_or_default(),
                fields.get("state").cloned(),
            )
        } else if let Some((code, state)) = input.split_once('#') {
            (code.to_owned(), Some(state.to_owned()))
        } else {
            (input, None)
        };
        if parsed.is_some() && returned.is_none() {
            return Err("The callback URL is missing OAuth state".into());
        }
        if returned.is_some_and(|s| s != state) {
            return Err("State mismatch".into());
        }
        if code.is_empty() {
            return Err("Missing authorization code".into());
        }
        Ok(code)
    }
    fn browser(term: &mut Terminal) -> Result<Value, Error> {
        let mut bytes = [0u8; 32];
        getrandom::getrandom(&mut bytes).map_err(|e| e.to_string())?;
        let verifier = URL_SAFE_NO_PAD.encode(bytes);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        getrandom::getrandom(&mut bytes[..16]).map_err(|e| e.to_string())?;
        let state = bytes[..16]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        let mut url = Url::parse("https://auth.openai.com/oauth/authorize")?;
        url.query_pairs_mut().extend_pairs([
            ("response_type", "code"),
            ("client_id", CLIENT_ID),
            ("redirect_uri", REDIRECT),
            ("scope", "openid profile email offline_access"),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("state", &state),
            ("id_token_add_organizations", "true"),
            ("codex_cli_simplified_flow", "true"),
            ("originator", "pi"),
        ]);
        let host = std::env::var("PI_OAUTH_CALLBACK_HOST").unwrap_or_else(|_| "127.0.0.1".into());
        let listener = TcpListener::bind((host.as_str(), 1455))
            .ok()
            .filter(|listener| listener.set_nonblocking(true).is_ok());
        let redirect = Url::parse(REDIRECT)?;
        let guidance = if listener.is_some() {
            "Waiting for your browser."
        } else {
            "Automatic callback unavailable. Finish sign-in in your browser."
        };
        term.on_main_screen(|term| {
            let mut prompt = crate::interactive::sign_in::Prompt::new(
                term,
                "OpenAI Codex",
                url.as_str(),
                guidance,
                "Paste the code or full callback URL, then press Enter.",
            )?;
            crate::mcp::open_browser(&url);
            let code = loop {
                if let Some(listener) = &listener {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            if stream
                                .set_read_timeout(Some(Duration::from_millis(500)))
                                .is_err()
                            {
                                prompt.notice(term, "Callback read failed. Paste code or URL.")?;
                            } else {
                                match crate::mcp::browser_request(&mut stream, &redirect, &state) {
                                    Ok(Some(callback)) => {
                                        match manual(callback.as_str(), &state, &redirect) {
                                            Ok(code) => break code,
                                            Err(_) => prompt.notice(
                                                term,
                                                "Callback rejected. Paste current URL.",
                                            )?,
                                        }
                                    }
                                    Ok(None) => {}
                                    Err(_) => prompt
                                        .notice(term, "Callback read failed. Paste code or URL.")?,
                                }
                            }
                        }
                        Err(error)
                            if matches!(
                                error.kind(),
                                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
                            ) => {}
                        Err(_) => prompt.notice(term, "Listener failed. Paste code or URL.")?,
                    }
                }
                if let Some(key) = term.wait_key(Duration::from_millis(20))? {
                    match prompt.key(term, key, |input| manual(input, &state, &redirect))? {
                        crate::interactive::sign_in::Decision::Continue => {}
                        crate::interactive::sign_in::Decision::Accepted(code) => break code,
                        crate::interactive::sign_in::Decision::Cancelled => {
                            return Err("Login cancelled".into());
                        }
                    }
                }
            };
            prompt.finish(term, "Exchanging authorization code for tokens...")?;
            exchange(&code, &verifier, redirect.as_str(), term)
        })?
    }
    fn device(term: &mut Terminal) -> Result<Value, Error> {
        term.on_main_screen(|term| {
            let (status, device) = post(
                "https://auth.openai.com/api/accounts/deviceauth/usercode",
                "application/json",
                &object! {client_id:CLIENT_ID}.dump(),
                || aborted(term),
            )?;
            if !(200..300).contains(&status) {
                return Err(format!("OpenAI Codex device code request failed ({status})").into());
            }
            let id = required(&device, "device_auth_id")?;
            let code = required(&device, "user_code")?;
            let seconds = device["interval"]
                .as_f64()
                .or_else(|| device["interval"].as_str()?.trim().parse().ok())
                .filter(|v| v.is_finite() && *v >= 0.)
                .ok_or("Invalid OpenAI Codex device polling interval")?;
            let mut interval = Duration::from_secs_f64(seconds.clamp(1., 900.));
            let expires = Instant::now() + Duration::from_secs(900);
            let visible_code: String = code
                .chars()
                .filter(|ch| !ch.is_control())
                .take(128)
                .collect();
            if visible_code.is_empty() {
                return Err("OpenAI Codex returned an invalid device code".into());
            }
            writeln!(
                term.output,
                "\r\n{DEVICE_URL}\r\nDevice code: {visible_code}\r\nEnter this code in your browser.\r\nTab copies the URL · Esc cancels\r\nStatus: ready\r"
            )?;
            term.output.flush()?;
            crate::mcp::open_browser(&Url::parse(DEVICE_URL)?);
            let body = object! {device_auth_id:id,user_code:code}.dump();
            // Honor the server's interval before the first poll, too. Keep
            // clipboard and cancellation available immediately.
            let mut next = (Instant::now() + interval).min(expires);
            loop {
                while Instant::now() < next {
                    match term.wait_key(Duration::from_millis(40))? {
                        Some(Key::Cancel | Key::Interrupt | Key::Eof) => {
                            return Err("Login cancelled".into());
                        }
                        Some(Key::Scope) => {
                            let copied = crate::clipboard::copy(DEVICE_URL).is_ok();
                            let message = if copied {
                                "Copy requested. Paste URL in browser."
                            } else {
                                "Select URL above to copy it."
                            };
                            let available = term.width.saturating_sub(9).max(1);
                            let message: String = message.chars().take(available).collect();
                            write!(term.output, "\r\x1b[2KStatus: {message}\r")?;
                            term.output.flush()?;
                        }
                        _ => {}
                    }
                }
                if Instant::now() >= expires {
                    return Err("OpenAI Codex device code expired".into());
                }
                let (status, reply) = post(
                    "https://auth.openai.com/api/accounts/deviceauth/token",
                    "application/json",
                    &body,
                    || aborted(term),
                )?;
                if (200..300).contains(&status) {
                    writeln!(term.output, "\r\nDevice approved. Exchanging tokens...\r")?;
                    term.output.flush()?;
                    return exchange(
                        required(&reply, "authorization_code")?,
                        required(&reply, "code_verifier")?,
                        DEVICE_REDIRECT,
                        term,
                    );
                }
                if !matches!(status, 403 | 404) {
                    match reply["error"]
                        .as_str()
                        .or_else(|| reply["error"]["code"].as_str())
                    {
                        Some("deviceauth_authorization_pending") => {}
                        Some("slow_down") => interval += Duration::from_secs(5),
                        _ => {
                            return Err(
                                format!("OpenAI Codex device auth failed ({status})").into(),
                            );
                        }
                    }
                }
                next = (Instant::now() + interval).min(expires);
            }
        })?
    }
    pub(crate) fn login() -> Result<Option<Value>, Error> {
        let labels = ["Browser login (default)", "Device code login (headless)"].map(str::to_owned);
        let Some(method) = crate::session_picker::select_provider(
            "Select OpenAI Codex login method:",
            &labels,
            "",
        )?
        else {
            return Ok(None);
        };
        let mut term = Terminal::open(Mode::DialogInput)?;
        let result = if method == 0 {
            browser(&mut term)
        } else {
            device(&mut term)
        };
        match result {
            Err(err) if err.to_string() == "Login cancelled" => Ok(None),
            other => other.map(Some),
        }
    }
}
#[cfg(any(unix, windows))]
pub(crate) use interactive::login;
