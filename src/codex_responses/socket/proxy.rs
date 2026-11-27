use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use percent_encoding::percent_decode_str;
use url::Url;

fn bypass(host: &str, port: u16, rules: &str) -> bool {
    if rules == "*" {
        return true;
    }
    let host = host.to_ascii_lowercase();
    rules
        .split(|c: char| c == ',' || c.is_whitespace())
        .any(|entry| {
            let rule = entry.to_ascii_lowercase();
            let (domain, limit) =
                if let Some((v6, rest)) = rule.strip_prefix('[').and_then(|s| s.split_once(']')) {
                    (
                        v6,
                        rest.strip_prefix(':').and_then(|s| s.parse::<u16>().ok()),
                    )
                } else if let Some((domain, limit)) = rule
                    .split_once(':')
                    .and_then(|(h, p)| p.parse::<u16>().ok().map(|n| (h, n)))
                {
                    (domain, Some(limit))
                } else {
                    (rule.as_str(), None)
                };
            let domain = domain
                .strip_prefix("*.")
                .or_else(|| domain.strip_prefix(['*', '.']))
                .unwrap_or(domain);
            !domain.is_empty()
                && limit.is_none_or(|n| n == 0 || port == n)
                && (host == domain
                    || host
                        .strip_suffix(domain)
                        .is_some_and(|prefix| prefix.ends_with('.')))
        })
}

pub(super) fn resolve(
    host: &str,
    port: u16,
    secure: bool,
    env: impl Fn(&str) -> Option<String>,
) -> Result<Option<Url>, Error> {
    let get = |key: &str| {
        env(key)
            .filter(|s| !s.is_empty())
            .or_else(|| env(&key.to_ascii_uppercase()).filter(|s| !s.is_empty()))
    };
    if get("no_proxy").is_some_and(|rules| bypass(host, port, &rules)) {
        return Ok(None);
    }
    let scheme = if secure { "https" } else { "http" };
    let Some(proxy) = get(&format!("{scheme}_proxy")).or_else(|| get("all_proxy")) else {
        return Ok(None);
    };
    let address = if proxy.contains("://") {
        proxy
    } else {
        format!("{scheme}://{proxy}")
    };
    let proxy = Url::parse(&address).map_err(|_| "Invalid WebSocket proxy URL")?;
    if !matches!(proxy.scheme(), "http" | "https") {
        return Err("Unsupported proxy protocol. Use an HTTP or HTTPS proxy URL.".into());
    }
    Ok(Some(proxy))
}

pub(super) fn tunnel(
    stream: &mut (impl Read + Write),
    proxy: &Url,
    target: &str,
    port: u16,
) -> Result<(), Error> {
    let authority = if target.contains(':') {
        format!("[{target}]:{port}")
    } else {
        format!("{target}:{port}")
    };
    let mut request = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n");
    if !proxy.username().is_empty() || proxy.password().is_some() {
        let mut credentials = percent_decode_str(proxy.username()).collect::<Vec<_>>();
        credentials.push(b':');
        credentials.extend(percent_decode_str(proxy.password().unwrap_or_default()));
        request.push_str(&format!(
            "Proxy-Authorization: Basic {}\r\n",
            STANDARD.encode(credentials)
        ));
    }
    request.push_str("\r\n");
    stream.write_all(request.as_bytes())?;
    stream.flush()?;
    let mut header = Vec::new();
    while !header.ends_with(b"\r\n\r\n") {
        if header.len() >= 16 * 1024 {
            return Err("WebSocket proxy sent oversized response headers".into());
        }
        let mut byte = [0];
        stream.read_exact(&mut byte)?;
        header.push(byte[0]);
    }
    let line = header.split(|b| *b == b'\r').next().unwrap_or_default();
    let mut fields = std::str::from_utf8(line)?.split_ascii_whitespace();
    if !matches!(fields.next(), Some("HTTP/1.1" | "HTTP/1.0")) {
        return Err("Invalid WebSocket proxy response".into());
    }
    let status = fields
        .next()
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or("Invalid WebSocket proxy status")?;
    if !(200..300).contains(&status) {
        return Err(format!("WebSocket proxy CONNECT failed with HTTP {status}").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_matches_protocol_environment_precedence_and_bypass() {
        let config = |key: &str| {
            Some(
                match key {
                    "https_proxy" => "http://secure.lower",
                    "HTTPS_PROXY" => "http://secure.upper",
                    "HTTP_PROXY" => "clear.upper",
                    "ALL_PROXY" => "http://fallback",
                    "NO_PROXY" => "*.example.test:443,private.net  [::1]:80",
                    _ => return None,
                }
                .to_owned(),
            )
        };
        assert!(
            resolve("child.example.test", 443, true, config)
                .unwrap()
                .is_none()
        );
        assert!(
            resolve("example.test", 443, true, config)
                .unwrap()
                .is_none()
        );
        assert!(resolve("private.net", 80, false, config).unwrap().is_none());
        assert!(resolve("::1", 80, false, config).unwrap().is_none());
        assert!(bypass("public.test", 443, "*"));
        for host in ["notexample.test", "public.net"] {
            assert_eq!(
                resolve(host, 443, true, config)
                    .unwrap()
                    .unwrap()
                    .host_str(),
                Some("secure.lower")
            );
        }
        assert_eq!(
            resolve("child.example.test", 80, false, config)
                .unwrap()
                .unwrap()
                .as_str(),
            "http://clear.upper/"
        );
        assert_eq!(
            resolve("public.test", 80, false, |key| (key == "ALL_PROXY")
                .then(|| "https://fallback".into()))
            .unwrap()
            .unwrap()
            .as_str(),
            "https://fallback/"
        );
        assert!(
            resolve("public.test", 443, true, |key| (key == "HTTPS_PROXY")
                .then(|| "socks5://proxy".into()))
            .is_err()
        );
    }

    #[cfg(unix)]
    #[test]
    fn failed_connect_returns_http_status_and_keeps_proxy_credentials_out_of_errors() {
        use std::os::unix::net::UnixStream;
        let (mut client, mut server) = UnixStream::pair().unwrap();
        server
            .write_all(b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n")
            .unwrap();
        let proxy = Url::parse("http://someone:fixture@proxy.test").unwrap();
        let err = tunnel(&mut client, &proxy, "::1", 499).unwrap_err();
        assert_eq!(
            err.to_string(),
            "WebSocket proxy CONNECT failed with HTTP 407"
        );
        drop(client);
        let mut request = String::new();
        server.read_to_string(&mut request).unwrap();
        assert!(request.starts_with("CONNECT [::1]:499 HTTP/1.1\r\nHost: [::1]:499\r\n"));
    }
}
