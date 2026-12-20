//! Blocking HTTP JSON transport for the FreePi API using `curl --config -`.
//!
//! Credentials and sensitive headers are always piped via `curl`'s stdin config
//! so they never appear in `argv` or process listings.

use crate::{Error, provider::config_value};
use json::JsonValue as Value;
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    process::Stdio,
    time::{Duration, Instant},
};

/// Parsed HTTP response from `curl`.
#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub body: String,
}

impl HttpResponse {
    pub fn json(&self) -> Value {
        json::parse(&self.body).unwrap_or(Value::Null)
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }
}

/// Request options for a FreePi API call.
pub struct HttpRequest<'a> {
    pub method: &'a str,
    pub url: &'a str,
    pub bearer: Option<&'a str>,
    pub headers: &'a [(&'a str, &'a str)],
    pub body: Option<&'a str>,
    pub timeout_secs: u64,
    pub follow_redirects: bool,
}

/// Fits a base64-encoded generated image and metadata. MP4 downloads use
/// the separate binary streaming path.
const MAX_JSON_RESPONSE: usize = 16 * 1024 * 1024;

fn bounded_output(reader: impl Read, limit: usize) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader.take((limit + 1) as u64).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "FreePi response too large"));
    }
    Ok(bytes)
}

/// Execute a blocking HTTP request via `curl --config -`.
pub fn send(req: &HttpRequest<'_>) -> Result<HttpResponse, Error> {
    send_cancellable(req, || false)
}

/// Execute a blocking HTTP request via `curl --config -`, polling `cancel`
/// while waiting so interactive flows can abort cleanly.
pub fn send_cancellable(
    req: &HttpRequest<'_>,
    mut cancel: impl FnMut() -> bool,
) -> Result<HttpResponse, Error> {
    let parsed = url::Url::parse(req.url)?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(format!("Unsupported URL scheme for FreePi request: {}", parsed.scheme()).into());
    }

    let mut cfg = String::new();
    cfg.push_str(&format!("url = {}\n", config_value(parsed.as_str())));
    cfg.push_str(&format!("request = {}\n", config_value(req.method)));
    cfg.push_str(&format!("max-time = {}\n", req.timeout_secs.max(1)));
    cfg.push_str("include\n");
    if req.follow_redirects {
        cfg.push_str("location\n");
    }
    cfg.push_str("header = \"Accept: application/json\"\n");

    if let Some(token) = req.bearer {
        if token.contains(['\r', '\n', '\0']) {
            return Err("Invalid FreePi bearer token".into());
        }
        cfg.push_str(&format!(
            "header = {}\n",
            config_value(&format!("Authorization: Bearer {token}"))
        ));
    }

    for &(k, v) in req.headers {
        if k.contains(['\r', '\n', '\0']) || v.contains(['\r', '\n', '\0']) {
            continue;
        }
        cfg.push_str(&format!("header = {}\n", config_value(&format!("{k}: {v}"))));
    }

    if let Some(body) = req.body {
        cfg.push_str("header = \"Content-Type: application/json\"\n");
        cfg.push_str(&format!("data-binary = {}\n", config_value(body)));
    }

    let mut child = crate::process_env::command("curl")
        .args(["--disable", "--silent", "--show-error", "--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to spawn curl: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(cfg.as_bytes());
    }

    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let stdout_thread = std::thread::spawn(move || bounded_output(stdout, MAX_JSON_RESPONSE));
    let stderr_thread = std::thread::spawn(move || bounded_output(stderr, 64 * 1024));

    let deadline = Instant::now() + Duration::from_secs(req.timeout_secs.saturating_add(5));
    let status = loop {
        if cancel() {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Request cancelled".into());
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err("FreePi API request timed out".into());
        }
        std::thread::sleep(Duration::from_millis(25));
    };

    let raw_out = stdout_thread.join().map_err(|_| "FreePi response reader stopped")??;
    let raw_err = stderr_thread.join().map_err(|_| "FreePi error reader stopped")??;

    if !status.success() && raw_out.is_empty() {
        let err_text = String::from_utf8_lossy(&raw_err).trim().to_owned();
        return Err(if err_text.is_empty() {
            format!("curl exited with status {status}").into()
        } else {
            err_text.into()
        });
    }

    parse_raw_http(&raw_out)
}

/// Parse `curl --include` raw output (handles 100-Continue and redirect chains).
pub fn parse_raw_http(raw: &[u8]) -> Result<HttpResponse, Error> {
    let text = String::from_utf8_lossy(raw);
    let mut remaining = text.as_ref();
    let mut last_status = 0u16;
    let mut last_headers = BTreeMap::new();

    loop {
        if !remaining.starts_with("HTTP/") {
            break;
        }
        let split = remaining
            .find("\r\n\r\n")
            .map(|idx| (idx, 4))
            .or_else(|| remaining.find("\n\n").map(|idx| (idx, 2)));
        let Some((head_end, sep_len)) = split else {
            break;
        };
        let head = &remaining[..head_end];
        let after = &remaining[head_end + sep_len..];

        let mut lines = head.lines();
        let status_line = lines.next().unwrap_or("");
        let status = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0);

        let mut headers = BTreeMap::new();
        for line in lines {
            if let Some((name, value)) = line.split_once(':') {
                headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
            }
        }

        last_status = status;
        last_headers = headers;
        remaining = after;

        // Continue past 1xx interim responses or redirect responses if curl followed them.
        if (100..200).contains(&status)
            || ((300..400).contains(&status) && remaining.starts_with("HTTP/"))
        {
            continue;
        }
        break;
    }

    if last_status == 0 {
        return Err("Empty or invalid HTTP response from FreePi API".into());
    }

    Ok(HttpResponse {
        status: last_status,
        headers: last_headers,
        body: remaining.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_limit_never_accepts_a_truncated_body() {
        let body = include_bytes!("../../docs/brand/icon-512.png");
        assert_eq!(bounded_output(&body[..], body.len()).unwrap(), body.as_slice());
        assert!(bounded_output(&body[..], body.len() - 1).is_err());
    }

    #[test]
    fn parse_raw_http_handles_continue_and_headers() {
        let raw = b"HTTP/1.1 100 Continue\r\n\r\nHTTP/2 200\r\nX-FreePi-Notice: switched\r\nContent-Type: application/json\r\n\r\n{\"ok\":true}";
        let resp = parse_raw_http(raw).unwrap();
        assert_eq!(resp.status, 200);
        assert_eq!(resp.header("x-freepi-notice"), Some("switched"));
        assert_eq!(resp.json()["ok"], true);
    }

    #[test]
    fn parse_raw_http_handles_204_empty_body() {
        let raw = b"HTTP/1.1 204 No Content\r\n\r\n";
        let resp = parse_raw_http(raw).unwrap();
        assert_eq!(resp.status, 204);
        assert!(resp.body.is_empty());
    }
}
