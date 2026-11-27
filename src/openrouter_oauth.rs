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
    io::{BufRead, BufReader, Read, Write},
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

fn code(input: &str) -> Result<String, Error> {
    let input = input.trim();
    let parsed = Url::parse(input).ok();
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
        None => input.into(),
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
    let Some(url) = target.filter(|u| u.path() == redirect.path()) else {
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
            return Err("OpenRouter OAuth token exchange timed out".into());
        }
        r
    })
}
pub(crate) fn login() -> Result<Option<Value>, Error> {
    let host = std::env::var("PI_OAUTH_CALLBACK_HOST")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "127.0.0.1".into());
    let listener = TcpListener::bind((host.as_str(), 0))?;
    listener.set_nonblocking(true)?;
    let (url, redirect, verifier) = authorization(&host, listener.local_addr()?.port())?;
    let mut term = Terminal::open(Mode::DialogInput)?;
    writeln!(
        term.output,
        "\x1b[H\x1b[2JListening for OpenRouter OAuth callback on {redirect}\r\n{url}\r\nComplete sign-in in your browser, or paste the authorization code / redirect URL here:\r"
    )?;
    term.output.flush()?;
    crate::mcp::open_browser(&url);
    let start = Instant::now();
    let mut input = String::new();
    loop {
        if start.elapsed() >= Duration::from_secs(300) {
            return Err("OpenRouter sign-in timed out".into());
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                stream.set_nonblocking(false)?;
                stream.set_read_timeout(Some(Duration::from_millis(250)))?;
                if let Some(line) = callback_request(&stream) {
                    let (status, result) =
                        callback(&line, &redirect, |code| redeem(code, &verifier, &mut term));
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
                    if let Some(r) = result {
                        return completed(r);
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e.into()),
        }
        match term.wait_key(Duration::from_millis(25))? {
            Some(Key::Cancel | Key::Interrupt | Key::Eof) => return Ok(None),
            Some(Key::Enter) => {
                let code = code(&input)?;
                writeln!(
                    term.output,
                    "\r\nExchanging authorization code for an API key...\r"
                )?;
                term.output.flush()?;
                return completed(redeem(&code, &verifier, &mut term));
            }
            Some(Key::Text(c)) if !c.is_control() => input.push(c),
            Some(Key::Erase) => {
                input.pop();
            }
            Some(Key::Clear) => input.clear(),
            Some(Key::Paste) => input.push_str(term.paste()?.trim()),
            _ => {}
        }
    }
}

fn callback_request(stream: impl Read) -> Option<String> {
    let mut request = BufReader::new(stream.take(8192));
    let mut line = String::new();
    request.read_line(&mut line).ok()?;
    let mut header = Vec::new();
    loop {
        header.clear();
        if request.read_until(b'\n', &mut header).ok()? == 0 {
            return None;
        }
        if header == b"\r\n" || header == b"\n" {
            return Some(line);
        }
    }
}
fn completed(result: Result<Value, Error>) -> Result<Option<Value>, Error> {
    match result {
        Err(e) if e.to_string() == "Login cancelled" => Ok(None),
        r => r.map(Some),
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
        for form in [
            "grant+abc",
            "code=grant%2Babc",
            "https://localhost/path?code=grant%2Babc",
        ] {
            assert_eq!(code(form).unwrap(), "grant+abc")
        }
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
    }
    #[test]
    fn invalid_grants_and_responses_report_the_reason() {
        assert!(code("https://local/").is_err());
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
