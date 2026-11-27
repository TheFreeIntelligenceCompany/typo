//! Direct OpenAI Responses access through Pi's ChatGPT public-client registration flow.
use crate::{Error, provider::Cancellation};
use json::{JsonValue as Value, object};
use url::Url;

const RESOURCE: &str = "https://api.openai.com/v1";
const REDIRECT: &str = "http://127.0.0.1:1455/auth/callback";
const SCOPE: &str = "chatgpt.tokens.use.direct";

fn nonempty<'a>(value: &'a Value, field: &str) -> Result<&'a str, Error> {
    value[field]
        .as_str()
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| format!("OpenAI OAuth token response has invalid {field}").into())
}

fn grant(
    client: &str,
    fields: &[(&str, &str)],
    login: bool,
    cancel: impl FnMut() -> bool,
) -> Result<Value, Error> {
    let mut fields = fields.to_vec();
    fields.extend([("client_id", client), ("resource", RESOURCE)]);
    let (status, token) = crate::oauth_http::request(
        &Url::parse("https://auth.openai.com/api/accounts/oauth/token")?,
        &fields,
        cancel,
        60,
    )?;
    if !(200..300).contains(&status) {
        return Err(format!("OpenAI OAuth token request failed ({status})").into());
    }
    if !token.is_object() {
        return Err("OpenAI OAuth token response must be an object".into());
    }
    if login && nonempty(&token, "id_token").is_err() {
        return Err("OpenAI OAuth token response did not contain an ID token".into());
    }
    let access = nonempty(&token, "access_token")?;
    let refresh = nonempty(&token, "refresh_token")?;
    let scopes: Vec<_> = nonempty(&token, "scope")?.split_whitespace().collect();
    let ttl = token["expires_in"]
        .as_f64()
        .filter(|v| v.is_finite() && *v > 0.)
        .ok_or("OpenAI OAuth token response has invalid expires_in")?;
    if !scopes.contains(&SCOPE) {
        return Err(format!("OpenAI OAuth grant did not include {SCOPE}").into());
    }
    Ok(
        object! {type:"oauth",access:access,refresh:refresh,clientId:client,scopes:scopes,expires:(crate::session::millis() as f64 + ttl*1000. - 180000.)},
    )
}

pub(crate) fn refresh(stored: &Value, cancel: &Cancellation) -> Result<Value, Error> {
    let client=nonempty(stored,"clientId").map_err(|_|"Stored OpenAI OAuth credential does not contain an issued client ID; reconnect ChatGPT")?;
    grant(
        client,
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", nonempty(stored, "refresh")?),
        ],
        false,
        || cancel.aborted(),
    )
}

#[cfg(any(unix, windows))]
fn callback(input: &str, state: &str) -> Result<(String, String), Error> {
    let url =
        Url::parse(input.trim()).map_err(|_| "Paste the full callback URL from the browser")?;
    let redirect = Url::parse(REDIRECT)?;
    if url.origin() != redirect.origin() || url.path() != redirect.path() {
        return Err(format!("The pasted callback URL must start with {REDIRECT}").into());
    }
    let field = |name: &str| {
        url.query_pairs()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.into_owned())
            .filter(|s| !s.is_empty())
    };
    if let Some(error) = field("error") {
        return Err(format!("ChatGPT authorization failed: {error}").into());
    }
    let code = field("code").ok_or("Missing authorization code")?;
    if field("state").ok_or("Missing OAuth state")? != state {
        return Err("OAuth state mismatch".into());
    }
    let client = field("client_id")
        .filter(|v| !v.trim().is_empty())
        .ok_or("OpenAI OAuth registration callback did not contain an issued client ID")?;
    Ok((code, client.trim().into()))
}

#[cfg(any(unix, windows))]
pub(crate) fn login() -> Result<Option<Value>, Error> {
    use crate::terminal::{Key, Mode, Terminal};
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use sha2::{Digest, Sha256};
    use std::{io::Write, net::TcpListener, time::Duration};
    let settings = crate::resources::update_global_settings(|s| {
        if s["deviceId"].is_null() || s["deviceId"].as_str().is_some_and(str::is_empty) {
            s["deviceId"] = crate::session::uuid_v4()?.into();
        }
        Ok(())
    })?;
    let device = settings["deviceId"]
        .as_str()
        .filter(|s| {
            s.len() == 36
                && s.bytes().enumerate().all(|(i, c)| {
                    if [8, 13, 18, 23].contains(&i) {
                        c == b'-'
                    } else {
                        c.is_ascii_hexdigit()
                    }
                })
        })
        .ok_or("Sign in with ChatGPT requires a device ID (UUID) for this installation")?;
    let host_id = format!("urn:uuid:{}", device.to_ascii_lowercase());
    let random = || -> Result<String, Error> {
        let mut buf = [0; 32];
        getrandom::getrandom(&mut buf).map_err(|e| e.to_string())?;
        Ok(URL_SAFE_NO_PAD.encode(buf))
    };
    let verifier = random()?;
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let state = random()?;
    let nonce = random()?;
    let mut auth = Url::parse("https://auth.openai.com/api/accounts/authorize")?;
    auth.query_pairs_mut().extend_pairs([
        ("client_id", "dynamic_agent_client"),
        ("agent_name_hint", "Pi"),
        ("ext_agent_host_id", &host_id),
        ("response_type", "code"),
        ("redirect_uri", REDIRECT),
        ("resource", RESOURCE),
        (
            "scope",
            "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct",
        ),
        ("state", &state),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
        ("nonce", &nonce),
    ]);
    let mut term = Terminal::open(Mode::DialogInput)?;
    let host = std::env::var("PI_OAUTH_CALLBACK_HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let listener = TcpListener::bind((host.as_str(), 1455)).ok();
    if let Some(l) = &listener {
        l.set_nonblocking(true)?;
    } else {
        writeln!(
            term.output,
            "Could not listen on {REDIRECT}; paste the final redirect URL to continue.\r"
        )?;
    }
    writeln!(
        term.output,
        "{auth}\r\nComplete login in your browser, or paste the final redirect URL here:\r"
    )?;
    term.output.flush()?;
    crate::mcp::open_browser(&auth);
    let redirect = Url::parse(REDIRECT)?;
    let mut input = String::new();
    let (code, client) = loop {
        if let Some((mut stream, _)) = listener.as_ref().and_then(|l| l.accept().ok()) {
            stream.set_read_timeout(Some(Duration::from_millis(500)))?;
            if let Ok(Some(url)) =
                crate::mcp::browser_request_validated(&mut stream, &redirect, &state, |url| {
                    callback(url.as_str(), &state).is_ok()
                })
            {
                match callback(url.as_str(), &state) {
                    Ok(result) => break result,
                    Err(err) if url.query_pairs().any(|(k, _)| k == "error") => return Err(err),
                    Err(_) => {}
                }
            }
        }
        match term.wait_key(Duration::from_millis(30))? {
            Some(Key::Cancel | Key::Interrupt | Key::Eof) => return Ok(None),
            Some(Key::Enter) => break callback(&input, &state)?,
            Some(Key::Text(c)) if !c.is_control() => input.push(c),
            Some(Key::Paste) => input.push_str(term.paste()?.trim()),
            Some(Key::Erase) => {
                input.pop();
            }
            Some(Key::Clear) => input.clear(),
            _ => {}
        }
    };
    writeln!(term.output, "Exchanging authorization code for tokens...\r")?;
    term.output.flush()?;
    let mut cancelled = false;
    let result = grant(
        &client,
        &[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("code_verifier", &verifier),
            ("redirect_uri", REDIRECT),
        ],
        true,
        || {
            cancelled = matches!(
                term.poll_key(),
                Ok(Some(Key::Cancel | Key::Interrupt | Key::Eof)) | Err(_)
            );
            cancelled
        },
    );
    if cancelled {
        Ok(None)
    } else {
        result.map(Some)
    }
}

#[cfg(all(test, any(unix, windows)))]
mod tests {
    use super::*;

    #[test]
    fn manual_redirect_requires_origin_path_state_and_issued_client_id() {
        let good = format!("{REDIRECT}?code=abc&state=nonce&client_id=%20client123%20");
        assert_eq!(
            callback(&good, "nonce").unwrap(),
            ("abc".into(), "client123".into())
        );
        for (input, reason) in [
            ("abc", "full callback URL"),
            (
                "http://example.com:1455/auth/callback?code=abc",
                "must start with",
            ),
            ("http://127.0.0.1:1455/other?code=abc", "must start with"),
            (
                "http://127.0.0.1:1455/auth/callback?code=abc",
                "Missing OAuth state",
            ),
            (
                "http://127.0.0.1:1455/auth/callback?code=abc&state=wrong",
                "state mismatch",
            ),
            (
                "http://127.0.0.1:1455/auth/callback?code=abc&state=nonce",
                "issued client ID",
            ),
            (
                "http://127.0.0.1:1455/auth/callback?error=access_denied",
                "access_denied",
            ),
        ] {
            assert!(
                callback(input, "nonce")
                    .unwrap_err()
                    .to_string()
                    .contains(reason)
            );
        }
    }
}
