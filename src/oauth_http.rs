//! OAuth form transport keeps credentials in curl's stdin.
use crate::{Error, provider::config_value};
use json::JsonValue as Value;
use std::io::{BufRead, BufReader, Read};

pub(crate) fn request(
    url: &url::Url,
    fields: &[(&str, &str)],
    cancel: impl FnMut() -> bool,
    timeout: u16,
) -> Result<(u16, Value), Error> {
    let (status, body) = form_response(url, fields, cancel, timeout)?;
    Ok((status, json::parse(&body).unwrap_or(Value::Null)))
}

pub(crate) fn form_response(
    url: &url::Url,
    fields: &[(&str, &str)],
    cancel: impl FnMut() -> bool,
    timeout: u16,
) -> Result<(u16, String), Error> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Invalid OAuth endpoint scheme".into());
    }
    let mut config = format!(
        "url = {}\nmax-time = {timeout}\n",
        config_value(url.as_str())
    );
    if !fields.is_empty() {
        let data = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(fields.iter().copied())
            .finish();
        config.push_str(&format!(
            "header = \"Content-Type: application/x-www-form-urlencoded\"\ndata-binary = {}\n",
            config_value(&data)
        ));
    }
    crate::mcp::post_cancellable(&config, cancel)
}

pub(crate) fn wait(
    duration: std::time::Duration,
    mut cancel: impl FnMut() -> bool,
) -> Result<(), Error> {
    let start = std::time::Instant::now();
    while start.elapsed() < duration {
        if cancel() {
            return Err("Login cancelled".into());
        }
        std::thread::sleep(
            std::time::Duration::from_millis(40).min(duration.saturating_sub(start.elapsed())),
        );
    }
    Ok(())
}

#[cfg(any(unix, windows))]
pub(crate) fn device_timeout(slowed: bool) -> Error {
    if slowed {
        "Device flow timed out after one or more slow_down responses. This is often caused by clock drift in WSL or VM environments. Please sync or restart the VM clock and try again.".into()
    } else {
        "Device flow timed out".into()
    }
}

pub(crate) fn callback_request(stream: impl Read) -> Option<String> {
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
