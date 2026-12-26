//! Refresh pi.dev's public model catalogs without sending provider credentials.
use crate::{Error, provider::Cancellation, resources};
use json::{JsonValue as Value, object};
use std::{io::Write, path::Path, process::Stdio};

const REFRESH_INTERVAL_MS: u64 = 4 * 60 * 60 * 1000;

pub(super) fn is_fresh(entry: &Value, now: u64) -> bool {
    entry["lastModified"].as_u64().is_some_and(|lm| lm > 0)
        && entry["checkedAt"]
            .as_u64()
            .is_some_and(|at| now.saturating_sub(at) < REFRESH_INTERVAL_MS)
}

fn cached_validator(entry: &Value) -> Option<&str> {
    if !entry["models"].is_array() || entry["models"].is_empty() {
        return None;
    }
    entry["etag"]
        .as_str()
        .filter(|value| !value.is_empty() && !value.contains(['\r', '\n', '\0']))
}

pub(super) fn refresh(
    directory: &Path,
    provider: &str,
    force: bool,
    cancel: &Cancellation,
) -> Result<(), Error> {
    let started = crate::session::millis();
    let stored = resources::config(directory, "models-store.json")?.remove(provider);
    if cancel.aborted() || !force && is_fresh(&stored, started) {
        return Ok(());
    }
    let validator = cached_validator(&stored);
    let mut url = url::Url::parse("https://pi.dev/api/models/providers/")?;
    url.path_segments_mut()
        .map_err(|_| "Invalid model catalog URL")?
        .pop_if_empty()
        .push(provider);
    url.query_pairs_mut()
        .append_pair("types", "chat,image,classifier");
    let (status, headers, body) = transfer(url.as_str(), validator, cancel)?;
    let checked_at = crate::session::millis();
    let entry = updated_entry(
        provider,
        stored.clone(),
        status,
        &headers,
        &body,
        checked_at,
    )?;
    resources::update_json_if(
        directory,
        "models-store.json",
        || resources::config(directory, "models-store.json"),
        |store| {
            if cancel.aborted() {
                return Ok(false);
            }
            if !store.is_object() {
                return Err("Expected models-store.json to contain an object".into());
            }
            if store[provider] != stored {
                return Ok(false);
            }
            store[provider] = entry;
            Ok(true)
        },
    )?;
    if !(200..300).contains(&status) && !matches!(status, 304 | 404 | 501) {
        return Err(format!("Model catalog request failed for {provider}: {status}").into());
    }
    Ok(())
}

pub(super) fn transfer(
    url: &str,
    validator: Option<&str>,
    cancel: &Cancellation,
) -> Result<(u16, Value, Vec<u8>), Error> {
    for attempt in 0..3 {
        if cancel.aborted() {
            break;
        }
        let response = request(url, validator, cancel);
        let retry = match &response {
            Ok((status, _, _)) => matches!(status, 408 | 425 | 429 | 500 | 502 | 503 | 504),
            Err(_) => true,
        };
        if !retry || attempt == 2 {
            return response;
        }
    }
    Err("Request was aborted".into())
}

fn request(
    url: &str,
    validator: Option<&str>,
    cancel: &Cancellation,
) -> Result<(u16, Value, Vec<u8>), Error> {
    let mut curl = crate::process_env::command("curl");
    curl.args([
        "--disable",
        "--silent",
        "--show-error",
        "--include",
        "--suppress-connect-headers",
        "--location",
        "--max-redirs",
        "20",
        "--proto-redir",
        "=https",
        "--max-time",
        // The price list is 7 MB.
        if url.ends_with("/api.json") { "30" } else { "4" },
        "--user-agent",
        concat!("typo/", env!("CARGO_PKG_VERSION")),
        "--header",
        "Accept: application/json",
        "--config",
        "-",
        url,
    ]);
    let mut child = curl
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut input = child
        .stdin
        .take()
        .ok_or("Missing model catalog transport input")?;
    let written = validator.map_or(Ok(()), |etag| {
        writeln!(
            input,
            "header = {}",
            crate::provider::config_value(&format!("If-None-Match: {etag}"))
        )
    });
    drop(input);
    let response = super::refresh_output(child, Some(cancel))?;
    written?;
    if !response.status.success() {
        return Err("Model catalog transport failed".into());
    }
    let mut body = response.stdout.as_slice();
    loop {
        let (status, _, headers) = crate::provider::response_headers(&mut body)?;
        if matches!(status, 301 | 302 | 303 | 307 | 308)
            && headers["location"].is_string()
            && body.starts_with(b"HTTP/")
        {
            continue;
        }
        return Ok((status, headers, body.to_vec()));
    }
}

fn updated_entry(
    provider: &str,
    mut stored: Value,
    status: u16,
    headers: &Value,
    body: &[u8],
    checked_at: u64,
) -> Result<Value, Error> {
    if status == 304 && cached_validator(&stored).is_none() {
        return Err(format!(
            "Model catalog returned 304 without a cached validator for {provider}"
        )
        .into());
    }
    if !stored.is_object() {
        stored = object! {models:[]};
    }
    stored["checkedAt"] = checked_at.into();
    if status == 404 || status == 501 {
        // Record lastModified = 0 (not treated as fresh by `is_fresh`) while
        // preserving any previously cached `models` array.
        stored["lastModified"] = 0.into();
        stored.remove("etag");
    } else if (200..300).contains(&status) {
        let parsed = json::parse(std::str::from_utf8(body)?)?;
        let models: Box<dyn Iterator<Item = &Value>> = if parsed.is_array() {
            Box::new(parsed.members())
        } else if parsed["models"].is_array() {
            Box::new(parsed["models"].members())
        } else if parsed.is_object() {
            Box::new(parsed.entries().map(|(_, model)| model))
        } else {
            return Err(format!("Invalid model catalog for provider \"{provider}\"").into());
        };
        stored = object! {checkedAt:checked_at,models:models.filter_map(|model| {
            if !model["id"].is_string()
                || (model.has_key("type") && !matches!(model["type"].as_str(), Some("chat" | "image" | "classifier")))
            {
                return None;
            }
            let mut model = model.clone();
            model["provider"] = provider.into();
            Some(model)
        }).collect::<Vec<_>>()};
        stored["lastModified"] = headers["last-modified"]
            .as_str()
            .and_then(|value| crate::provider::classifier_http::date_delay(value, 0))
            .map_or(0, |value| value as u64)
            .into();
        if let Some(etag) = headers["etag"].as_str() {
            stored["etag"] = etag.into();
        }
    }
    Ok(stored)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_responses_filter_types_and_preserve_the_cache_on_revalidation() {
        let headers = object! {
            etag:"revision",
            "last-modified":"Thu, 01 Oct 2026 20:00:00 GMT",
        };
        let refreshed = updated_entry(
            "groq",
            Value::Null,
            200,
            &headers,
            br#"{"models":[{"id":"chat","provider":"ignored"},{"id":"image","type":"image"},{"id":"future","type":"future"}]}"#,
            10,
        )
        .unwrap();
        assert_eq!(refreshed["models"].len(), 2);
        assert_eq!(refreshed["models"][0]["provider"], "groq");
        assert_eq!(refreshed["models"][1]["type"], "image");
        assert_eq!(refreshed["etag"], "revision");
        assert!(is_fresh(&refreshed, 10 + REFRESH_INTERVAL_MS - 1));
        assert!(!is_fresh(&refreshed, 10 + REFRESH_INTERVAL_MS));
        assert!(!is_fresh(&object! {checkedAt:10}, 10));
        assert_eq!(
            refreshed["lastModified"].as_u64(),
            crate::session::parse_timestamp("2026-10-01T20:00:00Z")
        );
        for status in [304, 503] {
            let updated =
                updated_entry("groq", refreshed.clone(), status, &Value::Null, b"", 20).unwrap();
            assert_eq!(updated["checkedAt"], 20);
            assert_eq!(updated["models"], refreshed["models"]);
            assert_eq!(updated["etag"], refreshed["etag"]);
        }
        let unsupported = updated_entry("groq", refreshed, 404, &Value::Null, b"", 30).unwrap();
        assert_eq!(unsupported["lastModified"], 0);
        assert!(!unsupported.has_key("etag"));
        assert!(!is_fresh(&unsupported, 30));
        assert!(
            updated_entry(
                "groq",
                object! {models:[],etag:"stale"},
                304,
                &Value::Null,
                b"",
                40
            )
            .is_err()
        );
        assert!(
            updated_entry(
                "groq",
                object! {models:{id:"bad"},etag:"stale"},
                304,
                &Value::Null,
                b"",
                40
            )
            .is_err()
        );
    }
}
