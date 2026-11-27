//! Meta Muse device authorization and daily Model API key minting.
use crate::{Error, provider::Cancellation};
use json::{JsonValue as Value, object};
use url::Url;

#[cfg(any(unix, windows))]
const CLIENT: &str = "1031625952748946";
#[cfg(any(unix, windows))]
const AUTH: &str = "https://auth.meta.com/oidc/device/authorization/";
#[cfg(any(unix, windows))]
const TOKEN: &str = "https://auth.meta.com/oidc/device/token/";
const MINT: &str = "https://api.meta.ai/muse-code/key";

fn detail(body: &Value) -> String {
    ["error_description", "detail", "message", "error"]
        .iter()
        .find_map(|k| body[*k].as_str().map(str::trim).filter(|s| !s.is_empty()))
        .map(|s| format!(": {}", crate::interactive::printable(s)))
        .unwrap_or_default()
}
fn web_url(value: &Value) -> Option<Url> {
    Url::parse(value.as_str()?)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https"))
}
fn field<'a>(body: &'a Value, key: &str) -> Option<&'a str> {
    body[key].as_str().filter(|s| !s.is_empty())
}
fn mint(identity: &str, cancel: impl FnMut() -> bool) -> Result<Value, Error> {
    if identity.chars().any(char::is_control) {
        return Err("Invalid Meta identity token".into());
    }
    let header = crate::provider::config_value(&format!("Authorization: Bearer {identity}"));
    let config = format!(
        "url = \"{MINT}\"\nmax-time = 30\nheader = {header}\nheader = \"Content-Type: application/json\"\nheader = \"x-api-version: 1.0.0\"\ndata-binary = \"{{}}\"\n"
    );
    let (status, text) = crate::mcp::post_cancellable(&config, cancel)?;
    let body = json::parse(&text).unwrap_or(Value::Null);
    if matches!(status, 401 | 403) {
        return Err(format!(
            "Meta session expired (status {status}). Run `/login meta` to sign in again.{}",
            detail(&body)
        )
        .into());
    }
    if !(200..300).contains(&status) {
        return Err(format!(
            "Meta API key mint failed with status {status}{}",
            detail(&body)
        )
        .into());
    }
    let access = field(&body, "api_key").ok_or_else(|| {
        let next = web_url(&body["action_url"])
            .map(|u| format!(" Complete setup at {u}"))
            .unwrap_or_default();
        format!("Meta did not issue an API key.{next}")
    })?;
    Ok(
        object! {"type":"oauth",access:access,refresh:identity,expires:crate::session::millis().saturating_add(86_400_000)},
    )
}
pub(crate) fn refresh(stored: &Value, cancel: &Cancellation) -> Result<Value, Error> {
    mint(
        field(stored, "refresh").ok_or("Missing Meta identity token")?,
        || cancel.aborted(),
    )
}
#[cfg(any(unix, windows))]
pub(crate) fn login() -> Result<Option<Value>, Error> {
    use crate::{
        oauth_http,
        terminal::{Key, Mode, Terminal},
    };
    use std::{
        io::Write,
        time::{Duration, Instant},
    };
    let mut term = Terminal::open(Mode::DialogInput)?;
    let cancelled = |term: &mut Terminal| {
        matches!(
            term.poll_key(),
            Ok(Some(Key::Cancel | Key::Interrupt | Key::Eof)) | Err(_)
        )
    };
    let result = (|| -> Result<Value, Error> {
        let (status, device) = oauth_http::request(
            &Url::parse(AUTH)?,
            &[("client_id", CLIENT)],
            || cancelled(&mut term),
            30,
        )?;
        if !(200..300).contains(&status) {
            return Err(format!(
                "Meta device authorization failed with status {status}{}",
                detail(&device)
            )
            .into());
        }
        let invalid = "Invalid Meta device authorization response";
        let code = field(&device, "device_code").ok_or(invalid)?;
        let user = crate::interactive::printable(field(&device, "user_code").ok_or(invalid)?);
        let uri = web_url(&device["verification_uri_complete"])
            .or_else(|| web_url(&device["verification_uri"]))
            .ok_or(invalid)?;
        writeln!(
            term.output,
            "\r\nOpen {uri} and enter code {user}\r\nEsc to cancel\r"
        )?;
        term.output.flush()?;
        let seconds = |v: &Value| {
            v.as_f64()
                .filter(|n| n.is_finite() && *n > 0.)
                .map(|s| Duration::from_millis((s * 1000.) as u64))
        };
        let ttl = seconds(&device["expires_in"]).unwrap_or(Duration::MAX);
        let mut interval = seconds(&device["interval"])
            .unwrap_or(Duration::from_secs(5))
            .max(Duration::from_secs(1));
        let start = Instant::now();
        let mut slowed = false;
        let identity = loop {
            oauth_http::wait(interval.min(ttl.saturating_sub(start.elapsed())), || {
                cancelled(&mut term)
            })?;
            if start.elapsed() >= ttl {
                return Err(oauth_http::device_timeout(slowed));
            }
            let (status, body) = oauth_http::request(
                &Url::parse(TOKEN)?,
                &[
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                    ("device_code", code),
                    ("client_id", CLIENT),
                ],
                || cancelled(&mut term),
                30,
            )?;
            if (200..300).contains(&status)
                && let Some(token) = field(&body, "access_token")
            {
                break token.to_owned();
            }
            match body["error"].as_str() {
                Some("authorization_pending") => {}
                Some("slow_down") => {
                    slowed = true;
                    interval = seconds(&body["interval"])
                        .unwrap_or_else(|| interval.saturating_add(Duration::from_secs(5)))
                        .max(Duration::from_secs(1));
                }
                Some("access_denied") => return Err("Meta login was denied.".into()),
                Some("expired_token") => {
                    return Err("Meta device authorization expired. Please restart login.".into());
                }
                _ => {
                    return Err(format!(
                        "Meta device token request failed with status {status}{}",
                        detail(&body)
                    )
                    .into());
                }
            }
        };
        writeln!(term.output, "Enabling Meta Model API access...\r")?;
        term.output.flush()?;
        mint(&identity, || cancelled(&mut term))
    })();
    match result {
        Err(e) if e.to_string() == "Login cancelled" => Ok(None),
        other => other.map(Some),
    }
}
