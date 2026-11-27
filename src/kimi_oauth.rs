//! Kimi Code subscription OAuth.
use crate::{Error, oauth_http, provider::Cancellation};
use json::{JsonValue as Value, object};
use std::time::Duration;
use url::Url;

const CLIENT: &str = "17e5f671-d194-4dfb-9706-5516cb48c098";

fn request(
    path: &str,
    fields: &[(&str, &str)],
    cancel: impl FnMut() -> bool,
) -> Result<(u16, Value), Error> {
    let host = ["KIMI_CODE_OAUTH_HOST", "KIMI_OAUTH_HOST"]
        .into_iter()
        .find_map(|key| std::env::var(key).ok().filter(|v| !v.is_empty()))
        .unwrap_or_else(|| "https://auth.kimi.com".into());
    let endpoint = Url::parse(&format!("{}/api/oauth/{path}", host.trim_end_matches('/')))?;
    let mut form = fields.to_vec();
    form.push(("client_id", CLIENT));
    oauth_http::request(&endpoint, &form, cancel, 30)
}
fn token(body: &Value) -> Result<Value, Error> {
    let field = |key: &str| {
        body[key]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("Missing Kimi Code token field")
    };
    let expires = body["expires_in"]
        .as_f64()
        .filter(|v| v.is_finite() && *v > 0.)
        .ok_or("Invalid Kimi Code token expiry")?;
    Ok(
        object! {"type":"oauth",access:field("access_token")?,refresh:field("refresh_token")?,expires:crate::session::millis().saturating_add((expires*1000.) as u64)},
    )
}
pub(crate) fn refresh(stored: &Value, cancel: &Cancellation) -> Result<Value, Error> {
    let refresh = stored["refresh"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("Missing Kimi Code refresh token")?;
    for attempt in 0..4 {
        if attempt > 0 {
            oauth_http::wait(Duration::from_secs(1 << (attempt - 1)), || cancel.aborted())?;
        }
        let reply = request(
            "token",
            &[("grant_type", "refresh_token"), ("refresh_token", refresh)],
            || cancel.aborted(),
        );
        let (status, body) = match reply {
            Err(_) if attempt < 3 && !cancel.aborted() => continue,
            res => res?,
        };
        if (200..300).contains(&status) {
            return token(&body);
        }
        if matches!(status, 401 | 403) || body["error"] == "invalid_grant" {
            return Err(format!("Kimi Code token refresh unauthorized (status {status})").into());
        }
        if attempt == 3 || !(status == 429 || status >= 500) {
            return Err(format!("Kimi Code token refresh failed with status {status}").into());
        }
    }
    unreachable!()
}

#[cfg(any(unix, windows))]
pub(crate) fn login() -> Result<Option<Value>, Error> {
    use crate::terminal::{Key, Mode, Terminal};
    use std::{io::Write, time::Instant};
    let mut term = Terminal::open(Mode::DialogInput)?;
    let cancelled = |term: &mut Terminal| {
        matches!(
            term.poll_key(),
            Ok(Some(Key::Cancel | Key::Interrupt | Key::Eof)) | Err(_)
        )
    };
    let mut flow = || -> Result<Value, Error> {
        let (status, device) = request("device_authorization", &[], || cancelled(&mut term))?;
        if !(200..300).contains(&status) {
            return Err(
                format!("Kimi Code device authorization failed with status {status}").into(),
            );
        }
        let field = |key: &str| {
            device[key]
                .as_str()
                .filter(|v| !v.is_empty())
                .ok_or("Invalid Kimi Code device authorization response")
        };
        let device_code = field("device_code")?;
        let user_code: String = field("user_code")?
            .chars()
            .filter(|c| !c.is_control())
            .collect();
        let trusted = |v: &str| {
            Url::parse(v)
                .ok()
                .filter(|u| matches!(u.scheme(), "https" | "http"))
                .ok_or("Invalid Kimi Code verification URL")
        };
        trusted(field("verification_uri")?)?;
        let uri = trusted(field("verification_uri_complete")?)?;
        let seconds = |key: &str, default: f64| {
            Duration::try_from_secs_f64(
                device[key]
                    .as_f64()
                    .filter(|n| n.is_finite() && *n > 0.)
                    .unwrap_or(default),
            )
            .unwrap_or(Duration::MAX)
        };
        let lifetime = seconds("expires_in", 900.);
        let mut interval = seconds("interval", 5.).max(Duration::from_secs(1));
        let start = Instant::now();
        writeln!(
            term.output,
            "\r\nOpen {uri} and enter code {user_code}\r\nEsc to cancel\r"
        )?;
        term.output.flush()?;
        let mut slowed = false;
        loop {
            oauth_http::wait(
                interval.min(lifetime.saturating_sub(start.elapsed())),
                || cancelled(&mut term),
            )?;
            if start.elapsed() >= lifetime {
                return Err(crate::oauth_http::device_timeout(slowed));
            }
            let (status, body) = request(
                "token",
                &[
                    ("device_code", device_code),
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ],
                || cancelled(&mut term),
            )?;
            if (200..300).contains(&status) && body["access_token"].is_string() {
                return token(&body);
            }
            if status < 500 {
                match body["error"].as_str() {
                    Some("authorization_pending") => continue,
                    Some("slow_down") => {
                        slowed = true;
                        interval = body["interval"]
                            .as_f64()
                            .filter(|v| *v > 0.)
                            .and_then(|v| Duration::try_from_secs_f64(v).ok())
                            .map(|v| v.max(Duration::from_secs(1)))
                            .unwrap_or_else(|| interval.saturating_add(Duration::from_secs(5)));
                        continue;
                    }
                    Some("expired_token") => {
                        return Err(
                            "Kimi Code device authorization expired. Please restart login.".into(),
                        );
                    }
                    Some("access_denied") => return Err("Kimi Code login was denied.".into()),
                    _ => {}
                }
            }
            return Err(
                format!("Kimi Code device token request failed with status {status}").into(),
            );
        }
    };
    match (flow)() {
        Err(e) if e.to_string() == "Login cancelled" => Ok(None),
        other => other.map(Some),
    }
}
