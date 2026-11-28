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
    use std::{io::Write, net::TcpListener, time::Duration};
    use url::Url;

    const REDIRECT: &str = "http://localhost:53692/callback";
    const COPY: &str = "https://platform.claude.com/oauth/code/callback";
    const SCOPE: &str = "org:create_api_key user:profile user:inference user:sessions:claude_code user:mcp_servers user:file_upload";

    fn input_code(input: &str, expected: &str) -> Result<String, Error> {
        let input = input.trim();
        let url = Url::parse(input).ok();
        let (code, state) = if url.is_none() && input.contains('#') {
            let mut fields = input.split('#');
            (
                fields.next().unwrap_or("").to_owned(),
                fields.next().map(str::to_owned),
            )
        } else if url.is_some() || input.contains("code=") {
            let query = url
                .as_ref()
                .map(|u| u.query().unwrap_or(""))
                .unwrap_or(input.trim_start_matches('?'));
            let get = |name: &str| {
                url::form_urlencoded::parse(query.as_bytes())
                    .find(|(k, _)| k == name)
                    .map(|(_, v)| v.into_owned())
            };
            (get("code").unwrap_or_default(), get("state"))
        } else {
            (input.to_owned(), None)
        };
        if state
            .as_deref()
            .is_some_and(|v| !v.is_empty() && v != expected)
        {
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
            TcpListener::bind((host.as_str(), 53692)).ok()
        } else {
            None
        };
        if let Some(l) = &listener {
            l.set_nonblocking(true)?
        }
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
        let prompt = if method == 0 {
            "Complete login in your browser, or paste the authorization code / redirect URL here:"
        } else {
            "Paste the code Anthropic shows after you sign in:"
        };
        writeln!(term.output, "\x1b[H\x1b[2J{url}\r\n{prompt}\r")?;
        term.output.flush()?;
        crate::mcp::open_browser(&url);
        let mut input = String::new();
        let code = loop {
            if let Some((mut stream, _)) = listener.as_ref().and_then(|l| l.accept().ok()) {
                stream.set_read_timeout(Some(Duration::from_millis(300)))?;
                if let Ok(Some(callback)) =
                    crate::mcp::browser_request(&mut stream, &redirect, &state)
                {
                    if let Some((_, error)) = callback.query_pairs().find(|(k, _)| k == "error") {
                        let reason = callback
                            .query_pairs()
                            .find(|(k, _)| k == "error_description")
                            .map_or(error, |(_, v)| v);
                        return Err(format!("Anthropic authorization failed: {reason}").into());
                    }
                    if let Ok(code) = input_code(callback.as_str(), &state) {
                        break code;
                    }
                }
            }
            match term.wait_key(Duration::from_millis(25))? {
                Some(Key::Cancel | Key::Interrupt | Key::Eof) => return Ok(None),
                Some(Key::Enter) => break input_code(&input, &state)?,
                Some(Key::Text(c)) if !c.is_control() => input.push(c),
                Some(Key::Paste) => input.push_str(term.paste()?.trim()),
                Some(Key::Erase) => {
                    input.pop();
                }
                Some(Key::Clear) => input.clear(),
                _ => {}
            }
        };
        writeln!(
            term.output,
            "\r\nExchanging authorization code for tokens...\r"
        )?;
        term.output.flush()?;
        let value = grant(
            object! {grant_type:"authorization_code",code:code,state:state.as_str(),redirect_uri:redirect.as_str(),code_verifier:verifier.as_str()},
            || {
                matches!(
                    term.poll_key(),
                    Ok(Some(Key::Cancel | Key::Interrupt | Key::Eof)) | Err(_)
                )
            },
        );
        match value {
            Err(e) if e.to_string() == "Login cancelled" => Ok(None),
            r => r.map(Some),
        }
    }
}
#[cfg(any(unix, windows))]
pub(crate) use interactive::login;
