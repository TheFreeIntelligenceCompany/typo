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
        crate::oauth_http::until_sent(|| cancel.aborted()),
    )
}

#[cfg(any(unix, windows))]
fn callback(
    input: &str,
    state: &str,
    redirect: &Url,
    issued_client_id: Option<&str>,
) -> Result<(String, String), Error> {
    let input = crate::interactive::sign_in::normalize(input)?;
    let url = Url::parse(&input).map_err(|_| "Paste the full callback URL from the browser")?;
    if url.origin() != redirect.origin()
        || url.path() != redirect.path()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(format!("The pasted callback URL must start with {redirect}").into());
    }
    let field = |name: &str| -> Result<Option<String>, Error> {
        let values: Vec<_> = url
            .query_pairs()
            .filter(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
            .collect();
        if values.len() > 1 {
            return Err(format!("The callback contains duplicate {name} fields").into());
        }
        Ok(values.into_iter().next())
    };
    if let Some(error) = field("error")? {
        return Err(format!("ChatGPT authorization failed: {error}").into());
    }
    if field("error_description")?.is_some() {
        return Err("ChatGPT authorization did not complete".into());
    }
    let code = field("code")?
        .filter(|value| !value.trim().is_empty() && !value.chars().any(char::is_control))
        .ok_or("Missing or invalid authorization code")?;
    if field("state")?.ok_or("Missing OAuth state")? != state {
        return Err("OAuth state mismatch".into());
    }
    let returned_client = field("client_id")?;
    if returned_client.as_ref().is_some_and(|id| !valid_client_id(id)) {
        return Err("Invalid callback client ID".into());
    }
    let client = match (returned_client, issued_client_id) {
        (Some(returned), Some(issued)) if returned.trim() == issued => issued.to_owned(),
        (Some(_), Some(_)) => {
            return Err("The callback client ID did not match the issued registration".into());
        }
        (Some(returned), None) => returned.trim().to_owned(),
        (None, Some(issued)) if valid_client_id(issued) => issued.to_owned(),
        _ => {
            return Err(
                "OpenAI OAuth registration callback did not contain an issued client ID".into(),
            );
        }
    };
    Ok((code, client))
}

#[cfg(any(unix, windows))]
fn valid_client_id(id: &str) -> bool {
    !id.trim().is_empty() && id.len() <= 512 && !id.chars().any(char::is_control)
}

#[cfg(any(unix, windows))]
struct CallbackSetup {
    listener: Option<std::net::TcpListener>,
    redirect: Url,
    guidance: &'static str,
}

#[cfg(any(unix, windows))]
fn callback_setup(host: &str, preferred_port: u16) -> Result<CallbackSetup, Error> {
    use std::{io, net::TcpListener};

    let redirect_for = |port| {
        let mut redirect = Url::parse(REDIRECT)?;
        redirect
            .set_port(Some(port))
            .map_err(|_| Error::from("Could not set the ChatGPT callback port"))?;
        Ok::<_, Error>(redirect)
    };
    let listener = TcpListener::bind((host, preferred_port))
        .or_else(|err| {
            if err.kind() == io::ErrorKind::AddrInUse {
                TcpListener::bind((host, 0))
            } else {
                Err(err)
            }
        })
        .ok()
        .filter(|socket| socket.set_nonblocking(true).is_ok());
    let (port, guidance) = if let Some(socket) = &listener {
        let port = socket.local_addr()?.port();
        let guidance = if preferred_port != 0 && port != preferred_port {
            "Approve access in your browser to finish. (Usual port busy, using another.)"
        } else {
            "Approve access in your browser to finish."
        };
        (port, guidance)
    } else {
        (
            preferred_port,
            "Approve access in your browser, then paste the link it ends on.",
        )
    };
    Ok(CallbackSetup {
        listener,
        redirect: redirect_for(port)?,
        guidance,
    })
}

#[cfg(any(unix, windows))]
fn authorization_url(
    host_id: &str,
    redirect: &Url,
    client_id: &str,
    fresh_registration: bool,
    state: &str,
    challenge: &str,
    nonce: &str,
) -> Result<Url, Error> {
    let mut auth = Url::parse("https://auth.openai.com/api/accounts/authorize")?;
    let mut query = auth.query_pairs_mut();
    query
        .append_pair("client_id", client_id)
        .append_pair("ext_agent_host_id", host_id)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", redirect.as_str())
        .append_pair("resource", RESOURCE)
        .append_pair(
            "scope",
            "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct",
        )
        .append_pair("state", state)
        .append_pair("code_challenge", challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("nonce", nonce);
    if fresh_registration {
        query.append_pair("agent_name_hint", "Typo");
    }
    drop(query);
    Ok(auth)
}

#[cfg(any(unix, windows))]
pub(crate) fn login(existing_client_id: Option<&str>) -> Result<Option<Value>, Error> {
    use crate::{
        interactive::sign_in,
        terminal::{Key, Mode, Terminal},
    };
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use sha2::{Digest, Sha256};
    use std::time::Duration;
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
    let existing_client_id = existing_client_id.filter(|id| valid_client_id(id)).map(str::trim);
    let client_id = existing_client_id.unwrap_or("dynamic_agent_client");
    let host = std::env::var("PI_OAUTH_CALLBACK_HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let setup = callback_setup(&host, 1455)?;
    let auth = authorization_url(
        &host_id,
        &setup.redirect,
        client_id,
        existing_client_id.is_none(),
        &state,
        &challenge,
        &nonce,
    )?;
    let mut term = Terminal::open(Mode::DialogInput)?;
    term.with_text_selection(|term| {
        let mut prompt = sign_in::Prompt::new(
            term,
            "ChatGPT",
            auth.as_str(),
            setup.guidance,
            "Or paste the link your browser ended on",
        )?;
        crate::mcp::open_browser(&auth);
        let (code, client) = loop {
            if let Some(listener) = &setup.listener {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        if crate::oauth_http::prepare_callback(&stream).is_err() {
                            prompt.notice(
                                term,
                                "Could not read callback. Paste the final URL or retry.",
                            )?;
                        } else {
                            match crate::mcp::browser_request_validated(
                                &mut stream,
                                &setup.redirect,
                                &state,
                                |url| {
                                    callback(
                                        url.as_str(),
                                        &state,
                                        &setup.redirect,
                                        existing_client_id,
                                    )
                                    .is_ok()
                                },
                            ) {
                                Ok(Some(url)) if sign_in::declined(url.as_str(), &state, &setup.redirect) => {
                                    return Err(sign_in::DECLINED.into());
                                }
                                Ok(Some(url)) => match callback(
                                    url.as_str(),
                                    &state,
                                    &setup.redirect,
                                    existing_client_id,
                                ) {
                                    Ok(result) => break result,
                                    Err(_) => prompt.notice(
                                        term,
                                        "Callback rejected. Use the current browser URL or retry.",
                                    )?,
                                },
                                Ok(None) => {}
                                Err(_) => prompt.notice(
                                    term,
                                    "Callback read failed. Paste the final URL or retry.",
                                )?,
                            }
                        }
                    }
                    Err(error)
                        if matches!(
                            error.kind(),
                            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
                        ) => {}
                    Err(_) => {
                        prompt.notice(
                            term,
                            "Callback listener failed. Paste the final URL from the browser.",
                        )?;
                        std::thread::sleep(Duration::from_millis(25));
                    }
                }
            }
            prompt.tick(term)?;
            if let Some(key) = term.wait_key(Duration::from_millis(30))? {
                match prompt.key(term, key, |input| {
                    if sign_in::declined(input, &state, &setup.redirect) {
                        return Err(sign_in::DECLINED.into());
                    }
                    callback(input, &state, &setup.redirect, existing_client_id)
                })? {
                    sign_in::Decision::Continue => {}
                    sign_in::Decision::Accepted(result) => break result,
                    sign_in::Decision::Cancelled => return Ok(None),
                }
            }
        };
        prompt.finish(term, "Exchanging authorization code for tokens...")?;
        let mut cancelled = false;
        let result = grant(
            &client,
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("code_verifier", &verifier),
                ("redirect_uri", setup.redirect.as_str()),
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
    })?
}

#[cfg(all(test, any(unix, windows)))]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn manual_redirect_requires_origin_path_state_and_issued_client_id() {
        let redirect = Url::parse(REDIRECT).unwrap();
        let good = format!("{REDIRECT}?code=abc&state=nonce&client_id=%20client123%20");
        assert_eq!(
            callback(&good, "nonce", &redirect, None).unwrap(),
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
                "http://user@127.0.0.1:1455/auth/callback?code=abc",
                "must start with",
            ),
            (
                "http://127.0.0.1:1455/auth/callback?code=abc&state=nonce&state=other",
                "duplicate state",
            ),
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
                callback(input, "nonce", &redirect, None)
                    .unwrap_err()
                    .to_string()
                    .contains(reason)
            );
        }
    }

    #[test]
    fn chatgpt_rejects_ambiguous_sign_in_responses_before_exchange() {
        let redirect = Url::parse(REDIRECT).unwrap();
        for fields in [
            "code=a&error=access_denied",
            "code=a&error_description=declined",
            "code=a&code=b",
            "code=%20",
            "code=%00",
            "code=a&client_id=duplicate",
        ] {
            let raw = format!("{REDIRECT}?state=current&client_id=issued&{fields}");
            assert!(callback(&raw, "current", &redirect, None).is_err(), "{fields}");
        }
        for id in ["%20", "registration%0a", &"x".repeat(513)] {
            let raw = format!("{REDIRECT}?state=current&client_id={id}&code=a");
            assert!(callback(&raw, "current", &redirect, None).is_err());
        }
    }

    #[test]
    fn copied_bracketed_redirect_is_accepted_without_weakening_callback_checks() {
        let redirect = Url::parse(REDIRECT).unwrap();
        let good = format!("{REDIRECT}?code=abc&state=nonce&client_id=issued");
        let copied = format!(" \t<{good}>\r\n");
        assert_eq!(
            callback(&copied, "nonce", &redirect, None).unwrap(),
            ("abc".into(), "issued".into())
        );

        for invalid in [
            "<http://example.com:1455/auth/callback?code=abc&state=nonce&client_id=issued>"
                .to_owned(),
            format!("<{REDIRECT}?code=abc&state=wrong&client_id=issued>"),
        ] {
            assert!(callback(&invalid, "nonce", &redirect, None).is_err());
        }
    }

    #[test]
    fn occupied_preferred_port_uses_an_ephemeral_callback_redirect() {
        let occupied = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let preferred_port = occupied.local_addr().unwrap().port();
        let setup = callback_setup("127.0.0.1", preferred_port).unwrap();
        let listener = setup.listener.expect("fallback listener should be active");
        let actual_port = listener.local_addr().unwrap().port();
        assert_ne!(actual_port, preferred_port);
        assert_eq!(setup.redirect.port(), Some(actual_port));
        assert_eq!(setup.redirect.path(), "/auth/callback");
        assert!(setup.guidance.contains("busy"));
    }

    #[test]
    fn existing_registration_uses_its_client_id_and_can_omit_callback_id() {
        let redirect = Url::parse(REDIRECT).unwrap();
        let auth = authorization_url(
            "urn:uuid:device",
            &redirect,
            "issued-client",
            false,
            "state",
            "challenge",
            "nonce",
        )
        .unwrap();
        let fields: std::collections::HashMap<_, _> = auth.query_pairs().into_owned().collect();
        assert_eq!(fields["client_id"], "issued-client");
        assert_eq!(fields["redirect_uri"], REDIRECT);
        assert!(!fields.contains_key("agent_name_hint"));

        let callback_url = format!("{REDIRECT}?code=abc&state=nonce");
        assert_eq!(
            callback(&callback_url, "nonce", &redirect, Some("issued-client")).unwrap(),
            ("abc".into(), "issued-client".into())
        );
        let mismatch = format!("{REDIRECT}?code=abc&state=nonce&client_id=other");
        assert!(callback(&mismatch, "nonce", &redirect, Some("issued-client")).is_err());
    }

    #[test]
    fn fresh_registration_uses_typo_hint_and_requires_the_issued_callback_id() {
        let redirect = Url::parse(REDIRECT).unwrap();
        let auth = authorization_url(
            "urn:uuid:device",
            &redirect,
            "dynamic_agent_client",
            true,
            "state",
            "challenge",
            "nonce",
        )
        .unwrap();
        let fields: std::collections::HashMap<_, _> = auth.query_pairs().into_owned().collect();
        assert_eq!(fields["agent_name_hint"], "Typo");
        let missing = format!("{REDIRECT}?code=abc&state=nonce");
        assert!(callback(&missing, "nonce", &redirect, None).is_err());
    }
}
