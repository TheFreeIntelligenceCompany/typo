//! HTTP status handling for llama.cpp classifier requests, following Pi 1.0's provider retry policy.
use super::{Cancellation, post_with_headers};
use crate::{Error, connection::Connection};
use json::JsonValue as Value;
use std::io::Read;

pub(crate) fn date_delay(value: &str, now: u64) -> Option<f64> {
    let parts: Vec<_> = value.split_ascii_whitespace().collect();
    let [_, day, month, year, clock, "GMT"] = parts.as_slice() else {
        return None;
    };
    let month = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .position(|m| m == month)?
        + 1;
    let timestamp = crate::session::parse_timestamp(&format!("{year}-{month:02}-{day}T{clock}Z"))?;
    Some(timestamp.saturating_sub(now) as f64)
}

pub(crate) fn server_delay_at(headers: &Value, now: u64) -> Option<f64> {
    let number = |v: &str| v.parse::<f64>().ok().filter(|n| n.is_finite());
    if let Some(ms) = headers["retry-after-ms"].as_str().and_then(number) {
        return Some(ms);
    }
    let value = headers["retry-after"].as_str()?;
    number(value)
        .and_then(|seconds| {
            let milliseconds = seconds * 1000.;
            milliseconds.is_finite().then_some(milliseconds)
        })
        .or_else(|| date_delay(value, now))
}

pub(crate) fn server_delay(headers: &Value) -> Option<f64> {
    server_delay_at(headers, crate::session::millis())
}

pub(crate) fn post(
    connection: &Connection,
    url: &str,
    body: &Value,
    cancel: &Cancellation,
    retries: u32,
    max_delay: u64,
) -> Result<Value, Error> {
    let headers = connection.request_headers(body, None)?;
    for attempt in 0..=retries {
        let mut retry = false;
        let mut delay = None;
        let mut status = 0;
        let response = post_with_headers(
            connection,
            url,
            body,
            headers.clone(),
            None,
            true,
            cancel,
            |mut reader, head| {
                let (code, _, headers) = head.ok_or("Missing HTTP response headers")?;
                let mut raw = String::new();
                reader.read_to_string(&mut raw)?;
                if (200..300).contains(&code) {
                    return Ok(json::parse(&raw)?);
                }
                status = code;
                retry = match headers["x-should-retry"].as_str() {
                    Some("true") => true,
                    Some("false") => false,
                    _ => matches!(code, 408 | 409 | 429 | 500..),
                };
                delay = server_delay(&headers);
                let message = if raw.trim().is_empty() {
                    format!("llama.cpp returned {code}")
                } else {
                    raw.trim().to_owned()
                };
                Err(format!("llama.cpp error ({code}): {message}").into())
            },
        );
        if response.is_ok() || !retry || attempt == retries || cancel.aborted() {
            return response;
        }
        if let Some(ms) = delay
            && max_delay > 0
            && ms > max_delay as f64
        {
            return Err(format!(
                "Server requested {}s retry delay (max: {}s). llama.cpp returned {status}",
                (ms / 1000.).ceil(),
                max_delay.div_ceil(1000)
            )
            .into());
        }
        let delay = delay.unwrap_or_else(|| {
            let mut random = [0u8];
            let _ = getrandom::getrandom(&mut random);
            f64::from(500 << attempt.min(4)) * (1. - f64::from(random[0]) / 1020.)
        }) as u64;
        cancel.begin_retry();
        if !cancel.wait_for_retry(delay) {
            return Err("Request aborted".into());
        }
    }
    unreachable!("the final attempt returns its response")
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::object;

    #[test]
    fn honors_fractional_delays_milliseconds_precedence_and_http_dates() {
        assert_eq!(server_delay(&object! {"retry-after":"1.5"}), Some(1500.));
        assert_eq!(
            server_delay(&object! {"retry-after-ms":"20","retry-after":"10"}),
            Some(20.)
        );
        assert_eq!(
            server_delay(&object! {"retry-after-ms":"bad","retry-after":"0"}),
            Some(0.)
        );
        assert_eq!(server_delay(&object! {"retry-after":"bad"}), None);
        assert_eq!(server_delay_at(&object! {"retry-after":"1e308"}, 0), None);
        let target = crate::session::parse_timestamp("2026-11-25T16:00:00Z").unwrap();
        assert_eq!(
            date_delay("Wed, 25 Nov 2026 16:00:00 GMT", target - 2000),
            Some(2000.)
        );
        assert_eq!(
            date_delay("Wed, 25 Nov 2026 16:00:00 GMT", target + 2000),
            Some(0.)
        );
    }
}
