//! OpenRouter's browser PKCE grant issues a permanent user-managed key.
use crate::{
    Error,
    provider::config_value,
    terminal::{Key, Mode, Terminal},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use json::{JsonValue as Value, object};
use sha2::{Digest, Sha256};
use std::{
    io::Write,
    net::TcpListener,
    time::{Duration, Instant},
};
use url::Url;

fn authorization(host: &str, port: u16) -> Result<(Url, Url, String), Error> {
    let mut redirect = Url::parse("http://127.0.0.1")?;
    let hostname = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.into()
    };
    redirect.set_host(Some(&hostname))?;
    redirect
        .set_port(Some(port))
        .map_err(|_| "Invalid OpenRouter callback port")?;
    redirect.set_path(&format!("/oauth/callback/{}", crate::session::uuid()?));
    let mut entropy = [0u8; 32];
    getrandom::getrandom(&mut entropy).map_err(|e| e.to_string())?;
    let verifier = URL_SAFE_NO_PAD.encode(entropy);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let mut url = Url::parse("https://openrouter.ai/auth")?;
    url.query_pairs_mut().extend_pairs([
        ("callback_url", redirect.as_str()),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
    ]);
    Ok((url, redirect, verifier))
}

fn code(input: &str, redirect: &Url) -> Result<String, Error> {
    let input = crate::interactive::sign_in::normalize(input)?;
    let parsed = Url::parse(&input).ok();
    if let Some(url) = parsed.as_ref() {
        if url.origin() != redirect.origin() || url.path() != redirect.path() {
            return Err("Paste the callback URL from this OpenRouter login".into());
        }
    }
    let query = parsed
        .as_ref()
        .map(|u| u.query().unwrap_or(""))
        .or_else(|| {
            input
                .contains("code=")
                .then_some(input.trim_start_matches('?'))
        });
    let value = match query {
        Some(q) => url::form_urlencoded::parse(q.as_bytes())
            .find(|(k, _)| k == "code")
            .map(|(_, v)| v.into_owned())
            .unwrap_or_default(),
        None => input,
    };
    if value.is_empty() {
        return Err("Missing authorization code".into());
    }
    Ok(value)
}
fn exchange(
    code: &str,
    verifier: &str,
    send: impl FnOnce(&str) -> Result<(u16, String), Error>,
) -> Result<Value, Error> {
    let body = object! {code:code,code_verifier:verifier,code_challenge_method:"S256"};
    let cfg = format!(
        "url = \"https://openrouter.ai/api/v1/auth/keys\"\nmax-time = 31\nheader = \"Content-Type: application/json\"\ndata-binary = {}\n",
        config_value(&body.dump())
    );
    let (status, body) = send(&cfg)?;
    let response = json::parse(&body);
    if !(200..300).contains(&status) {
        let v = response.unwrap_or(Value::Null);
        let detail = v["error_description"]
            .as_str()
            .or(v["message"].as_str())
            .or(v["error"].as_str())
            .or(v["error"]["message"].as_str());
        return Err(format!(
            "OpenRouter OAuth key exchange failed (HTTP {status}){}",
            detail.map(|s| format!(": {s}")).unwrap_or_default()
        )
        .into());
    }
    let response = response.map_err(|_| "OpenRouter OAuth returned invalid JSON")?;
    let key = response["key"]
        .as_str()
        .filter(|v| !v.is_empty())
        .ok_or("OpenRouter OAuth response carries no \"key\"")?;
    Ok(object! {"type":"oauth",access:key,refresh:"",expires:9007199254740991u64})
}

fn callback(
    line: &str,
    redirect: &Url,
    complete: impl FnOnce(&str) -> Result<Value, Error>,
) -> (&'static str, Option<Result<Value, Error>>) {
    let mut parts = line.split_ascii_whitespace();
    let target = parts
        .next()
        .filter(|m| *m == "GET")
        .and_then(|_| parts.next())
        .and_then(|s| redirect.join(s).ok());
    let Some(url) =
        target.filter(|u| u.origin() == redirect.origin() && u.path() == redirect.path())
    else {
        return ("404 Not Found", None);
    };
    let field = |k: &str| {
        url.query_pairs()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.into_owned())
    };
    if let Some(error) = field("error").filter(|e| !e.is_empty()) {
        return (
            "400 Bad Request",
            Some(Err(format!(
                "OpenRouter authorization failed: {}",
                field("error_description").unwrap_or(error)
            )
            .into())),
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
fn redeem(code: &str, verifier: &str, term: &mut Terminal) -> Result<Value, Error> {
    let start = Instant::now();
    exchange(code, verifier, |cfg| {
        let mut timed_out = false;
        let r = crate::mcp::post_cancellable(cfg, || {
            timed_out = start.elapsed() >= Duration::from_secs(30);
            timed_out
                || matches!(
                    term.poll_key(),
                    Ok(Some(Key::Cancel | Key::Interrupt | Key::Eof)) | Err(_)
                )
        });
        if timed_out {
            return Err(crate::oauth_http::timed_out("OpenRouter", "/login").into());
        }
        r
    })
}
pub(crate) fn login() -> Result<Option<Value>, Error> {
    let host = std::env::var("PI_OAUTH_CALLBACK_HOST")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "127.0.0.1".into());
    let listener = TcpListener::bind((host.as_str(), 0)).map_err(|_| {
        Error::from(
            "Could not start the OpenRouter callback listener. Check PI_OAUTH_CALLBACK_HOST or retry sign-in.",
        )
    })?;
    listener.set_nonblocking(true).map_err(|_| {
        Error::from("Could not start the OpenRouter callback listener. Retry sign-in.")
    })?;
    let (url, redirect, verifier) = authorization(&host, listener.local_addr()?.port())?;
    let mut term = Terminal::open(Mode::DialogInput)?;
    let started = Instant::now();
    let result = term.with_text_selection(|term| {
        let mut prompt = crate::interactive::sign_in::Prompt::new(
            term,
            "OpenRouter",
            url.as_str(),
            "Approve access in your browser to finish.",
            "Or paste the code or link from your browser",
        )?;
        crate::mcp::open_browser(&url);
        loop {
            if started.elapsed() >= Duration::from_secs(300) {
                return Err(crate::oauth_http::timed_out("OpenRouter", "/login").into());
            }
            match listener.accept() {
                Ok((mut stream, _)) => {
                    if stream.set_nonblocking(false).is_err()
                        || stream
                            .set_read_timeout(Some(Duration::from_millis(250)))
                            .is_err()
                    {
                        prompt.notice(
                            term,
                            "Callback read failed. Paste the code or URL, or retry.",
                        )?;
                    } else if let Some(line) = crate::oauth_http::callback_request(&stream) {
                        let (status, result) = callback(&line, &redirect, |code| {
                            prompt.finish(term, "Exchanging code for an API key...")?;
                            redeem(code, &verifier, term)
                        });
                        let text = match status {
                            "200 OK" => "Signed in to OpenRouter. You may now close this page.",
                            "404 Not Found" => "Callback route not found.",
                            "400 Bad Request" if result.is_none() => "Missing authorization code.",
                            _ => "OpenRouter sign-in failed. See your terminal for details.",
                        };
                        let _ = write!(
                            stream,
                            "HTTP/1.1 {status}\r\nCache-Control: no-store\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                            text.len()
                        );
                        if let Some(result) = result {
                            return result.map(Some);
                        }
                    }
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
                    ) => {}
                Err(_) => prompt.notice(
                    term,
                    "Callback listener failed. Paste the code or URL, or retry.",
                )?,
            }
            prompt.tick(term)?;
            if let Some(key) = term.wait_key(Duration::from_millis(25))? {
                match prompt.key(term, key, |input| code(input, &redirect))? {
                    crate::interactive::sign_in::Decision::Continue => {}
                    crate::interactive::sign_in::Decision::Accepted(code) => {
                        prompt.finish(term, "Exchanging code for an API key...")?;
                        return redeem(&code, &verifier, term).map(Some);
                    }
                    crate::interactive::sign_in::Decision::Cancelled => return Ok(None),
                }
            }
        }
    })?;
    completed(result)
}

fn completed(result: Result<Option<Value>, Error>) -> Result<Option<Value>, Error> {
    match result {
        Err(e) if e.to_string() == "Login cancelled" => Ok(None),
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browser_and_manual_grants_use_the_original_pkce_verifier() {
        let (auth, redirect, verifier) = authorization("::1", 14323).unwrap();
        assert_eq!(redirect.host_str(), Some("[::1]"));
        assert_eq!(redirect.port(), Some(14323));
        let fields: std::collections::HashMap<_, _> = auth.query_pairs().into_owned().collect();
        assert_eq!(fields["callback_url"], redirect.as_str());
        assert_eq!(
            fields["code_challenge"],
            URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
        );
        assert_eq!(fields.len(), 3);
        let line = format!("GET {}?code=grant%2Babc HTTP/1.1", redirect.path());
        let (status, result) = callback(&line, &redirect, |c| {
            exchange(c, &verifier, |cfg| {
                let body: Value = json::parse(
                    json::parse(
                        cfg.lines()
                            .last()
                            .unwrap()
                            .strip_prefix("data-binary = ")
                            .unwrap(),
                    )?
                    .as_str()
                    .unwrap(),
                )?;
                assert_eq!(
                    body,
                    object! {code:"grant+abc",code_verifier:verifier.as_str(),code_challenge_method:"S256"}
                );
                Ok((200, r#"{"key":"issued-fixture-key"}"#.into()))
            })
        });
        assert_eq!(status, "200 OK");
        assert_eq!(
            result.unwrap().unwrap(),
            object! {"type":"oauth",access:"issued-fixture-key",refresh:"",expires:9007199254740991u64}
        );
        for form in ["grant+abc", "code=grant%2Babc"] {
            assert_eq!(code(form, &redirect).unwrap(), "grant+abc")
        }
        assert_eq!(
            code(&format!("{redirect}?code=grant%2Babc"), &redirect).unwrap(),
            "grant+abc"
        );
        assert!(code("https://localhost/path?code=grant%2Babc", &redirect).is_err());
        assert_eq!(
            callback("GET /other?code=z HTTP/1.1", &redirect, |_| unreachable!()).0,
            "404 Not Found"
        );
        assert_eq!(
            callback(
                &format!("GET {} HTTP/1.1", redirect.path()),
                &redirect,
                |_| unreachable!()
            )
            .0,
            "400 Bad Request"
        );
        assert_eq!(
            callback(&line, &redirect, |_| Err("rejected".into())).0,
            "502 Bad Gateway"
        );
        assert_eq!(
            callback(
                &format!("GET http://localhost{}?code=x HTTP/1.1", redirect.path()),
                &redirect,
                |_| unreachable!()
            )
            .0,
            "404 Not Found"
        );
    }
    #[test]
    fn invalid_grants_and_responses_report_the_reason() {
        let redirect = authorization("127.0.0.1", 14323).unwrap().1;
        assert!(code("https://local/", &redirect).is_err());
        for (status, body, detail) in [
            (400, r#"{"error":{"message":"denied"}}"#, "denied"),
            (200, "oops", "invalid JSON"),
            (200, "{}", "no \"key\""),
        ] {
            assert!(
                exchange("code", "verifier", |_| Ok((status, body.into())))
                    .unwrap_err()
                    .to_string()
                    .contains(detail)
            );
        }
    }
}
