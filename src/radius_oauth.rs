//! Native Radius OAuth grants for the default gateway.
use crate::{Error, provider::Cancellation};
use json::{JsonValue as Value, object};

const CLIENT: &str = "pi-gateway";
#[cfg(any(unix, windows))]
const SCOPE: &str = "gateway offline_access";

fn required<'a>(value: &'a Value, key: &str) -> Result<&'a str, Error> {
    value[key]
        .as_str()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| format!("Missing {key} in Radius OAuth response").into())
}

fn request(
    gateway: &str,
    path: &str,
    fields: &[(&str, &str)],
    cancel: impl FnMut() -> bool,
) -> Result<(u16, Value), Error> {
    let gateway_url = if gateway.to_ascii_lowercase().starts_with("https://")
        || gateway.to_ascii_lowercase().starts_with("http://")
    {
        url::Url::parse(gateway)?
    } else {
        url::Url::parse(&format!("https://{gateway}"))?
    };
    let endpoint = gateway_url.join(&format!("/v1/oauth{path}"))?;
    crate::oauth_http::request(&endpoint, fields, cancel, 15)
}

fn checked(response: (u16, Value)) -> Result<Value, Error> {
    let (status, body) = response;
    if !(200..300).contains(&status) {
        let detail = body["error_description"]
            .as_str()
            .or_else(|| body["error"].as_str())
            .unwrap_or_default();
        let detail: String = detail.chars().filter(|c| !c.is_control()).collect();
        return Err(format!("Radius OAuth request failed ({status}) {detail}").into());
    }
    Ok(body)
}

fn credential(response: (u16, Value)) -> Result<Value, Error> {
    let body = checked(response)?;
    // `response.json()` rejects malformed and literal-null bodies before the
    // fields are read; objects (including `{}`) are accepted as-is.
    if body.is_null() {
        return Err("Invalid Radius OAuth response".into());
    }
    // `requestOAuthToken` copies the response fields as-is and computes
    // `Date.now() + Number(expires_in) * 1000 - 60_000`; a missing field is
    // `undefined` (omitted from the stored JSON) and a missing or non-numeric
    // `expires_in` becomes NaN (serialized as null). No field is required.
    let lifetime = if body.has_key("expires_in") {
        crate::extensions::oauth::js_number(&body["expires_in"])
    } else {
        f64::NAN
    };
    let expires = crate::session::millis() as f64 + lifetime * 1000.0 - 60_000.0;
    let mut record = object! { "type":"oauth", expires: expires };
    for field in ["access_token", "refresh_token", "scope"] {
        if body.has_key(field) {
            record[if field == "access_token" {
                "access"
            } else if field == "refresh_token" {
                "refresh"
            } else {
                "scope"
            }] = body[field].clone();
        }
    }
    Ok(record)
}

pub(crate) fn refresh(
    gateway: &str,
    stored: &Value,
    cancel: &Cancellation,
) -> Result<Value, Error> {
    let refresh = if stored.has_key("refresh") {
        crate::extensions::oauth::js_string(&stored["refresh"])
    } else {
        "undefined".to_owned()
    };
    credential(request(
        gateway,
        "/token",
        &[
            ("grant_type", "refresh_token"),
            ("client_id", CLIENT),
            ("refresh_token", &refresh),
        ],
        crate::oauth_http::until_sent(|| cancel.aborted()),
    )?)
}

#[cfg(any(unix, windows))]
mod interactive {
    use super::*;
    use crate::terminal::{Key, Mode, Terminal};
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use sha2::{Digest, Sha256};
    use std::{
        io::Write,
        net::TcpListener,
        thread,
        time::{Duration, Instant},
    };
    use url::Url;

    fn cancelled(term: &mut Terminal) -> bool {
        matches!(
            term.poll_key(),
            Ok(Some(Key::Cancel | Key::Interrupt | Key::Eof)) | Err(_)
        )
    }
    const REDIRECT: &str = "http://127.0.0.1:1456/oauth/callback";

    fn callback(
        request_line: &str,
        state: &str,
        complete: impl FnOnce(&str) -> Result<Value, Error>,
    ) -> (&'static str, Option<Result<Value, Error>>) {
        let mut parts = request_line.split_ascii_whitespace();
        let target = parts
            .next()
            .filter(|v| *v == "GET")
            .and_then(|_| parts.next())
            .and_then(|path| Url::parse(REDIRECT).ok()?.join(path).ok());
        let Some(target) = target.filter(|url| url.as_str().split('?').next() == Some(REDIRECT))
        else {
            return ("404 Not Found", None);
        };
        let field = |name: &str| {
            target
                .query_pairs()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value)
        };
        if field("state").as_deref() != Some(state) {
            return ("400 Bad Request", None);
        }
        if let Some(reason) = field("error") {
            let reason = field("error_description")
                .unwrap_or(reason)
                .chars()
                .filter(|c| !c.is_control())
                .collect::<String>();
            return (
                "400 Bad Request",
                Some(Err(format!("Radius authorization failed: {reason}").into())),
            );
        }
        let Some(code) = field("code").filter(|s| !s.is_empty()) else {
            return ("400 Bad Request", None);
        };
        let result = complete(&code);
        (
            if result.is_ok() {
                "200 OK"
            } else {
                "502 Bad Gateway"
            },
            Some(result),
        )
    }

    fn authorization_url(endpoint: &str) -> Result<(Url, String, String), Error> {
        let mut authorize = Url::parse(endpoint)?;
        if !matches!(authorize.scheme(), "https" | "http") {
            return Err("Invalid Radius authorization endpoint".into());
        }
        let mut entropy = [0u8; 32];
        getrandom::getrandom(&mut entropy).map_err(|e| e.to_string())?;
        let verifier = URL_SAFE_NO_PAD.encode(entropy);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let state = crate::session::uuid()?;
        authorize.query_pairs_mut().clear().extend_pairs([
            ("response_type", "code"),
            ("client_id", CLIENT),
            ("redirect_uri", REDIRECT),
            ("scope", SCOPE),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("handoff", "url"),
            ("state", &state),
        ]);
        Ok((authorize, verifier, state))
    }

    /// The browser returns to one fixed port, so a busy one needs the other way in.
    fn listener_failed(kind: std::io::ErrorKind) -> Error {
        if kind == std::io::ErrorKind::AddrInUse {
            "Radius sign-in needs port 1456, which another program is using. Run /login and choose the code option.".into()
        } else {
            "Could not start the Radius callback listener. Run /login to try again.".into()
        }
    }

    #[cfg(test)]
    #[test]
    fn a_busy_callback_port_is_said_in_words() {
        let message = listener_failed(std::io::ErrorKind::AddrInUse).to_string();
        assert!(message.contains("port 1456") && message.contains("/login") && !message.contains("os error"));
    }

    fn browser(gateway: &str, term: &mut Terminal) -> Result<Value, Error> {
        let discovery = checked(request(gateway, "", &[], || cancelled(term))?)?;
        let (authorize, verifier, state) =
            authorization_url(required(&discovery, "authorizationEndpoint")?)?;
        let listener = TcpListener::bind(("127.0.0.1", 1456)).map_err(|error| {
            listener_failed(error.kind())
        })?;
        listener.set_nonblocking(true)?;
        let mut prompt = crate::interactive::sign_in::Prompt::link(
            "Radius",
            authorize.as_str(),
            "",
            "Approve access in your browser to finish.",
        );
        prompt.tick(term)?;
        crate::mcp::open_browser(&authorize);
        loop {
            if prompt.cancelled(term) {
                return Err("Login cancelled".into());
            }
            match listener.accept() {
                Ok((mut stream, _)) => {
                    stream.set_nonblocking(false)?;
                    stream.set_read_timeout(Some(Duration::from_millis(500)))?;
                    let Some(line) = crate::oauth_http::callback_request(&stream) else {
                        continue;
                    };
                    let (status, result) = callback(&line, &state, |code| {
                        credential(request(
                            gateway,
                            "/token",
                            &[
                                ("grant_type", "authorization_code"),
                                ("client_id", CLIENT),
                                ("redirect_uri", REDIRECT),
                                ("code", code),
                                ("code_verifier", &verifier),
                            ],
                            || cancelled(term),
                        )?)
                    });
                    let page = if status == "200 OK" {
                        "Signed in to Radius. You may now close this page."
                    } else {
                        "Radius sign-in failed. See your terminal for details."
                    };
                    let _ = write!(
                        stream,
                        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{page}",
                        page.len()
                    );
                    if let Some(result) = result {
                        return result;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(30))
                }
                Err(e) => return Err(e.into()),
            }
        }
    }

    #[cfg(test)]
    #[test]
    fn radius_browser_url_encodes_complete_challenge_and_fresh_state() {
        let (url, verifier, state) =
            authorization_url("https://accounts.invalid/login?obsolete=yes").unwrap();
        let fields: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(fields.len(), 8);
        assert_eq!(fields["state"], state);
        assert_eq!(fields["response_type"], "code");
        assert_eq!(fields["code_challenge_method"], "S256");
        assert_eq!(
            fields["code_challenge"],
            URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
        );
        assert_eq!(fields["handoff"], "url");
        assert_eq!(fields["client_id"], CLIENT);
        assert_eq!(fields["scope"], SCOPE);
        assert_eq!(fields["redirect_uri"], REDIRECT);
        let (_, next_verifier, next_state) =
            authorization_url("https://accounts.invalid/login").unwrap();
        assert_ne!(verifier, next_verifier);
        assert_ne!(state, next_state);
    }

    #[cfg(test)]
    #[test]
    fn radius_callback_checks_state_route_and_exchange_before_reporting_success() {
        let complete = |code: &str| {
            assert_eq!(code, "gr+ant");
            Ok(Value::from("stored"))
        };
        for request in [
            "GET /other?state=ok&code=gr%2Bant HTTP/1.1",
            "GET /oauth/callback?state=bad&code=gr%2Bant HTTP/1.1",
            "GET /oauth/callback?state=ok HTTP/1.1",
            "POST /oauth/callback?state=ok HTTP/1.1",
        ] {
            assert!(
                callback(request, "ok", |_| panic!("invalid callback exchanged"))
                    .1
                    .is_none()
            );
        }
        let valid = "GET /oauth/callback?state=ok&code=gr%2Bant HTTP/1.1";
        let (status, value) = callback(valid, "ok", complete);
        assert_eq!(status, "200 OK");
        assert_eq!(value.unwrap().unwrap(), "stored");
        assert_eq!(
            callback(valid, "ok", |_| Err("exchange denied".into())).0,
            "502 Bad Gateway"
        );
        assert!(
            callback(
                "GET /oauth/callback?state=ok&error=access_denied HTTP/1.1",
                "ok",
                complete
            )
            .1
            .unwrap()
            .is_err()
        );
    }

    /// The address the system opens for a device sign-in. A gateway must not
    /// be able to launch a local file or another application's handler.
    fn verification_url(raw: &str) -> Result<Url, Error> {
        Url::parse(raw)
            .ok()
            .filter(|url| matches!(url.scheme(), "https" | "http"))
            .ok_or_else(|| "Untrusted verification URI in Radius OAuth response".into())
    }

    #[cfg(test)]
    #[test]
    fn radius_device_sign_in_only_opens_web_addresses() {
        assert!(verification_url("https://accounts.invalid/device").is_ok());
        for raw in ["file:///tmp/x", "vscode://command/run", "javascript:alert(1)"] {
            assert!(verification_url(raw).is_err(), "{raw}");
        }
    }

    fn device(gateway: &str, term: &mut Terminal) -> Result<Value, Error> {
        let device = checked(request(
            gateway,
            "/device",
            &[("client_id", CLIENT), ("scope", SCOPE)],
            || cancelled(term),
        )?)?;
        let id = required(&device, "device_code")?;
        let code = required(&device, "user_code")?
            .chars()
            .filter(|c| !c.is_control())
            .collect::<String>();
        let url = verification_url(required(&device, "verification_uri")?)?;
        let expires = device["expires_in"]
            .as_u64()
            .filter(|n| *n > 0)
            .ok_or("Invalid Radius device expiry")?;
        let start = Instant::now();
        let lifetime = Duration::from_secs(expires);
        let mut interval = Duration::from_secs(device["interval"].as_u64().unwrap_or(5).max(1));
        let mut slowed = false;
        let mut prompt = crate::interactive::sign_in::Prompt::device(term, "Radius", &url, &code)?;
        while start.elapsed() < lifetime {
            let (status, reply) = request(
                gateway,
                "/token",
                &[
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                    ("client_id", CLIENT),
                    ("device_code", id),
                ],
                || prompt.cancelled(term),
            )?;
            if (200..300).contains(&status) {
                return credential((status, reply));
            }
            match reply["error"].as_str() {
                Some("authorization_pending") => {}
                Some("slow_down") => {
                    interval = interval.saturating_add(Duration::from_secs(5));
                    slowed = true;
                }
                Some("expired_token") => return Err(crate::oauth_http::device_timeout("Radius", slowed)),
                Some("access_denied") => return Err("Device authorization was denied.".into()),
                _ => return credential((status, reply)),
            }
            crate::oauth_http::wait(
                interval.min(lifetime.saturating_sub(start.elapsed())),
                || prompt.cancelled(term),
            )?;
        }
        Err(crate::oauth_http::device_timeout("Radius", slowed))
    }

    pub(crate) fn login(name: &str, gateway: &str) -> Result<Option<Value>, Error> {
        let labels = [
            "In this computer's browser",
            "On another device, with a code",
        ]
        .map(str::to_owned);
        let Some(method) =
            crate::session_picker::select_provider(&format!("Sign in to {name}"), &labels, "")?
        else {
            return Ok(None);
        };
        let mut term = Terminal::open(Mode::DialogInput)?;
        let result = if method == 0 {
            browser(gateway, &mut term)
        } else {
            device(gateway, &mut term)
        };
        match result {
            Err(e) if e.to_string() == "Login cancelled" => Ok(None),
            other => other.map(Some),
        }
    }
}
#[cfg(any(unix, windows))]
pub(crate) use interactive::login;
