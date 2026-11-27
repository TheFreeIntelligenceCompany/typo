//! Native xAI subscription device authorization.
use crate::{Error, oauth_http, provider::Cancellation};
use json::{JsonValue as Value, object};
use url::Url;

const CLIENT: &str = "b1a00492-073a-47ea-816f-4c329264a828";
const TOKEN: &str = "https://auth.x.ai/oauth2/token";

fn request(
    url: &str,
    fields: &[(&str, &str)],
    cancel: impl FnMut() -> bool,
) -> Result<(u16, Value), Error> {
    let mut form = fields.to_vec();
    form.push(("client_id", CLIENT));
    let (status, raw) = oauth_http::form_response(&Url::parse(url)?, &form, cancel, 30)?;
    let body = json::parse(&raw)
        .map_err(|_| format!("xAI OAuth returned invalid JSON (HTTP {status})"))?;
    Ok((status, body))
}

fn failure(action: &str, status: u16, body: &Value) -> Error {
    let detail = ["error", "error_description"]
        .into_iter()
        .filter_map(|key| body[key].as_str())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(": ");
    let mut message = format!("xAI OAuth {action} failed (HTTP {status})");
    if !detail.is_empty() {
        message.push_str(": ");
        message.push_str(&detail);
    }
    message.into()
}
fn field<'a>(body: &'a Value, key: &str) -> Result<&'a str, Error> {
    body[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Invalid xAI OAuth response field: {key}").into())
}
fn seconds(body: &Value, key: &str) -> Result<f64, Error> {
    body[key]
        .as_f64()
        .filter(|v| v.is_finite() && *v > 0.0)
        .ok_or_else(|| format!("Invalid xAI OAuth response field: {key}").into())
}
fn credential(body: &Value, previous: Option<&str>) -> Result<Value, Error> {
    let access = field(body, "access_token")?;
    let refresh = if !body.has_key("refresh_token")
        && let Some(previous) = previous
    {
        previous
    } else {
        field(body, "refresh_token")?
    };
    let seconds = if body.has_key("expires_in") {
        seconds(body, "expires_in")?
    } else {
        3600.0
    };
    let expires = crate::session::millis()
        .saturating_add((seconds * 1000.0) as u64)
        .saturating_sub(300_000);
    Ok(object! {"type":"oauth",access:access,refresh:refresh,expires:expires})
}
pub(crate) fn refresh(stored: &Value, cancel: &Cancellation) -> Result<Value, Error> {
    let refresh = field(stored, "refresh")?;
    let (status, body) = request(
        TOKEN,
        &[("grant_type", "refresh_token"), ("refresh_token", refresh)],
        || cancel.aborted(),
    )?;
    if !(200..300).contains(&status) {
        return Err(failure("token refresh", status, &body));
    }
    credential(&body, Some(refresh))
}

#[cfg(any(unix, windows))]
pub(crate) fn login() -> Result<Option<Value>, Error> {
    use crate::terminal::{Key, Mode, Terminal};
    use std::{
        io::Write,
        time::{Duration, Instant},
    };
    fn verification(raw: &str) -> Result<Url, Error> {
        Url::parse(raw)
            .ok()
            .filter(|u| u.scheme() == "https")
            .ok_or_else(|| "Untrusted verification URI in xAI OAuth response".into())
    }
    fn cancelled(term: &mut Terminal) -> bool {
        matches!(
            term.poll_key(),
            Ok(Some(Key::Cancel | Key::Interrupt | Key::Eof)) | Err(_)
        )
    }
    let mut term = Terminal::open(Mode::DialogInput)?;
    let mut flow = || -> Result<Value, Error> {
        let (status, device) = request(
            "https://auth.x.ai/oauth2/device/code",
            &[
                (
                    "scope",
                    "openid profile email offline_access grok-cli:access api:access",
                ),
                ("referrer", "pi"),
            ],
            || cancelled(&mut term),
        )?;
        if !(200..300).contains(&status) {
            return Err(failure("device authorization", status, &device));
        }
        let id = field(&device, "device_code")?;
        let code = field(&device, "user_code")?
            .chars()
            .filter(|c| !c.is_control())
            .collect::<String>();
        let mut uri = verification(field(&device, "verification_uri")?)?;
        if let Some(full) = device["verification_uri_complete"]
            .as_str()
            .filter(|s| !s.is_empty())
        {
            uri = verification(full)?;
        }
        let lifetime = Duration::from_millis((seconds(&device, "expires_in")? * 1000.0) as u64);
        let interval_of = |body: &Value| {
            seconds(body, "interval")
                .ok()
                .map(|n| Duration::from_millis(((n * 1000.0) as u64).max(1000)))
        };
        let mut interval = interval_of(&device).unwrap_or(Duration::from_secs(5));
        let mut slowed = false;
        let start = Instant::now();
        let modifier = if cfg!(target_os = "macos") {
            "Cmd"
        } else {
            "Ctrl"
        };
        writeln!(
            term.output,
            "\r\n\x1b]8;;{uri}\x07{uri}\x1b]8;;\x07\r\n{modifier}+click to open\r\nEnter code: {code}\r\nWaiting for authentication...\r\nEsc to cancel\r"
        )?;
        term.output.flush()?;
        loop {
            oauth_http::wait(
                interval.min(lifetime.saturating_sub(start.elapsed())),
                || cancelled(&mut term),
            )?;
            if start.elapsed() >= lifetime {
                return Err(oauth_http::device_timeout(slowed));
            }
            let (status, body) = request(
                TOKEN,
                &[
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                    ("device_code", id),
                ],
                || cancelled(&mut term),
            )?;
            if (200..300).contains(&status) {
                return credential(&body, None);
            }
            match body["error"].as_str() {
                Some("authorization_pending") => {}
                Some("slow_down") => {
                    slowed = true;
                    interval = interval_of(&body)
                        .unwrap_or_else(|| interval.saturating_add(Duration::from_secs(5)));
                }
                Some("authorization_denied" | "access_denied") => {
                    return Err("xAI device authorization was denied".into());
                }
                Some("expired_token") => return Err("xAI device code expired".into()),
                _ => return Err(failure("device token polling", status, &body)),
            }
        }
    };
    match flow() {
        Err(e) if e.to_string() == "Login cancelled" => Ok(None),
        result => result.map(Some),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refresh_token_rotation_and_malformed_expiry() {
        let mut reply = object! {access_token:"new-access",refresh_token:"rotated",expires_in:3600};
        let token = credential(&reply, Some("previous")).unwrap();
        assert_eq!(token["refresh"], "rotated");
        reply.remove("refresh_token");
        assert_eq!(
            credential(&reply, Some("previous")).unwrap()["refresh"],
            "previous"
        );
        assert!(credential(&reply, None).is_err());
        reply["refresh_token"] = Value::Null;
        assert!(credential(&reply, Some("previous")).is_err());
        reply["refresh_token"] = "rotated".into();
        reply["expires_in"] = 0.into();
        assert_eq!(
            credential(&reply, None).unwrap_err().to_string(),
            "Invalid xAI OAuth response field: expires_in"
        );
    }
}
