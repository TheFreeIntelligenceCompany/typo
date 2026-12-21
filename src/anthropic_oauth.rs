//! Claude Pro/Max authorization-code and refresh grants.
use crate::{
    Error,
    provider::{Cancellation, config_value},
};
use json::{JsonValue as Value, object};

const CLIENT: &str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";
const TOKEN: &str = "https://platform.claude.com/v1/oauth/token";

fn grant(mut body: Value, cancel: impl FnMut() -> bool) -> Result<Value, Error> {
    body["client_id"] = CLIENT.into();
    let cfg = format!(
        "url = {}\nmax-time = 30\nheader = \"Content-Type: application/json\"\ndata-binary = {}\n",
        config_value(TOKEN),
        config_value(&body.dump())
    );
    let (status, data) = crate::mcp::post_cancellable(&cfg, cancel)?;
    if !(200..300).contains(&status) {
        return Err(format!("Anthropic token request failed (HTTP {status}): {data}").into());
    }
    let token = json::parse(&data).map_err(|_| "Anthropic token exchange returned invalid JSON")?;
    let field = |name: &str| {
        token[name]
            .as_str()
            .filter(|v| !v.is_empty())
            .ok_or_else(|| format!("Missing {name} in Anthropic token response"))
    };
    let secs = token["expires_in"]
        .as_f64()
        .filter(|v| v.is_finite())
        .ok_or("Invalid Anthropic token expiry")?;
    Ok(
        object! {"type":"oauth",access:field("access_token")?,refresh:field("refresh_token")?,expires:crate::session::millis() as f64 + secs*1000.-300000.},
    )
}
pub(crate) fn refresh(stored: &Value, cancel: &Cancellation) -> Result<Value, Error> {
    let refresh = stored["refresh"]
        .as_str()
        .ok_or("Missing Anthropic refresh token")?;
    grant(
        object! {grant_type:"refresh_token",refresh_token:refresh},
        || cancel.aborted(),
    )
}
#[cfg(any(unix, windows))]
mod interactive {
    use super::*;
    use crate::terminal::{Key, Mode, Terminal};
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use sha2::{Digest, Sha256};
    use std::{net::TcpListener, time::Duration};
    use url::Url;

    const REDIRECT: &str = "http://localhost:53692/callback";
    const COPY: &str = "https://platform.claude.com/oauth/code/callback";
    const SCOPE: &str = "org:create_api_key user:profile user:inference user:sessions:claude_code user:mcp_servers user:file_upload";

    fn callback_values(query: &str) -> Result<(String, Option<String>), Error> {
        let mut code = None;
        let mut state = None;
        for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
            match key.as_ref() {
                "code" => {
                    if code.replace(value.into_owned()).is_some() {
                        return Err("The callback contains duplicate OAuth fields".into());
                    }
                }
                "state" => {
                    if state.replace(value.into_owned()).is_some() {
                        return Err("The callback contains duplicate OAuth fields".into());
                    }
                }
                _ => {}
            }
        }
        Ok((code.unwrap_or_default(), state))
    }

    fn input_code(input: &str, expected: &str, redirect: &Url) -> Result<String, Error> {
        let input = crate::interactive::sign_in::normalize(input)?;
        let url = Url::parse(&input).ok();
        let (code, state) = if let Some(url) = url.as_ref() {
            if url.origin() != redirect.origin() || url.path() != redirect.path() {
                return Err("Paste the callback URL from this Anthropic login".into());
            }
            callback_values(url.query().unwrap_or_default())?
        } else if input.contains('#') {
            let mut fields = input.split('#');
            (
                fields.next().unwrap_or("").to_owned(),
                fields.next().map(str::to_owned),
            )
        } else if input.contains("code=") {
            callback_values(input.trim_start_matches('?'))?
        } else {
            (input, None)
        };
        if url.is_some() && state.is_none() {
            return Err("The callback URL is missing OAuth state".into());
        }
        if state.as_deref().is_some_and(|value| value != expected) {
            return Err("OAuth state mismatch".into());
        }
        if code.is_empty() {
            return Err("Missing authorization code".into());
        }
        Ok(code)
    }
    pub(crate) fn login() -> Result<Option<Value>, Error> {
        let labels = ["Browser login (default)", "Copy code login (headless)"].map(str::to_owned);
        let Some(method) =
            crate::session_picker::select_provider("Select Anthropic login method:", &labels, "")?
        else {
            return Ok(None);
        };
        let redirect = Url::parse(if method == 0 { REDIRECT } else { COPY })?;
        let listener = if method == 0 {
            let host = std::env::var("PI_OAUTH_CALLBACK_HOST")
                .ok()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "127.0.0.1".into());
            TcpListener::bind((host.as_str(), 53692))
                .ok()
                .and_then(|listener| listener.set_nonblocking(true).ok().map(|()| listener))
        } else {
            None
        };
        let mut entropy = [0u8; 32];
        getrandom::getrandom(&mut entropy).map_err(|e| e.to_string())?;
        let verifier = URL_SAFE_NO_PAD.encode(entropy);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let mut state_entropy = [0u8; 32];
        getrandom::getrandom(&mut state_entropy).map_err(|e| e.to_string())?;
        let state = URL_SAFE_NO_PAD.encode(state_entropy);
        let mut url = Url::parse("https://claude.ai/oauth/authorize")?;
        url.query_pairs_mut().extend_pairs([
            ("code", "true"),
            ("client_id", CLIENT),
            ("response_type", "code"),
            ("redirect_uri", redirect.as_str()),
            ("scope", SCOPE),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("state", &state),
        ]);
        let mut term = Terminal::open(Mode::DialogInput)?;
        let (guidance, manual_hint) = if method == 0 && listener.is_some() {
            (
                "Waiting for your browser.",
                "Paste the code or full callback URL, then press Enter.",
            )
        } else if method == 0 {
            (
                "Automatic callback unavailable. Finish sign-in in your browser.",
                "Paste the code or full callback URL, then press Enter.",
            )
        } else {
            (
                "Complete sign-in in your browser.",
                "Paste the authorization code, then press Enter.",
            )
        };
        term.on_main_screen(|term| {
            let mut prompt = crate::interactive::sign_in::Prompt::new(
                term,
                "Anthropic",
                url.as_str(),
                guidance,
                manual_hint,
            )?;
            crate::mcp::open_browser(&url);
            let code = loop {
                if let Some(listener) = &listener {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            if stream
                                .set_read_timeout(Some(Duration::from_millis(300)))
                                .is_err()
                            {
                                prompt.notice(
                                    term,
                                    "Callback read failed. Paste the code or URL, or retry.",
                                )?;
                            } else {
                                match crate::mcp::browser_request(&mut stream, &redirect, &state) {
                                    Ok(Some(callback)) => {
                                        if let Some((_, error)) = callback
                                            .query_pairs()
                                            .find(|(key, _)| key == "error")
                                        {
                                            let reason = callback
                                                .query_pairs()
                                                .find(|(key, _)| key == "error_description")
                                                .map_or(error, |(_, value)| value);
                                            prompt.notice(
                                                term,
                                                &format!("Authorization failed: {reason}"),
                                            )?;
                                        } else {
                                            match input_code(
                                                callback.as_str(),
                                                &state,
                                                &redirect,
                                            ) {
                                                Ok(code) => break code,
                                                Err(_) => prompt.notice(
                                                    term,
                                                    "Callback rejected. Paste the current URL or retry.",
                                                )?,
                                            }
                                        }
                                    }
                                    Ok(None) => {}
                                    Err(_) => prompt.notice(
                                        term,
                                        "Callback read failed. Paste the code or URL, or retry.",
                                    )?,
                                }
                            }
                        }
                        Err(error)
                            if matches!(
                                error.kind(),
                                std::io::ErrorKind::WouldBlock
                                    | std::io::ErrorKind::Interrupted
                            ) => {}
                        Err(_) => prompt.notice(
                            term,
                            "Callback listener failed. Paste the code or URL.",
                        )?,
                    }
                }
                if let Some(key) = term.wait_key(Duration::from_millis(25))? {
                    match prompt.key(term, key, |input| input_code(input, &state, &redirect))? {
                        crate::interactive::sign_in::Decision::Continue => {}
                        crate::interactive::sign_in::Decision::Accepted(code) => break code,
                        crate::interactive::sign_in::Decision::Cancelled => {
                            return Err("Login cancelled".into());
                        }
                    }
                }
            };
            prompt.finish(term, "Exchanging authorization code for tokens...")?;
            grant(
                object! {grant_type:"authorization_code",code:code,state:state.as_str(),redirect_uri:redirect.as_str(),code_verifier:verifier.as_str()},
                || {
                    matches!(
                        term.poll_key(),
                        Ok(Some(Key::Cancel | Key::Interrupt | Key::Eof)) | Err(_)
                    )
                },
            )
        })
        .and_then(|value| match value {
            Err(error) if error.to_string() == "Login cancelled" => Ok(None),
            result => result.map(Some),
        })
    }
}
#[cfg(any(unix, windows))]
pub(crate) use interactive::login;
