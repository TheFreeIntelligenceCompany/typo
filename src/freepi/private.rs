//! The private catalog has a dedicated, fail-closed transport. Keep the
//! verifier and wire implementation together in timp/UPSTREAM.js.
use super::{PRIVATE_PROVIDER_ID, api, catalog};
use crate::Error;
use json::{JsonValue as Value, object};
use std::{env, sync::Mutex};

pub(crate) const BRIDGE: &str = concat!(
    "const nacl = (() => { const module = { exports: {} };\n",
    include_str!("../../vendor/tweetnacl/nacl-fast.js"),
    "\nreturn module.exports; })();\n",
    include_str!("timp/UPSTREAM.js"),
    "\n",
    include_str!("timp/bridge.cjs"),
);

fn endpoint(raw: &str) -> Option<String> {
    let url = url::Url::parse(raw).ok()?;
    let domain = url.domain()?.trim_end_matches('.');
    if raw.len() > 2048
        || raw.chars().any(char::is_control)
        || url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !domain.contains('.')
        || [".local", ".internal", ".localhost", ".test"]
            .iter()
            .any(|suffix| domain.ends_with(suffix))
    {
        return None;
    }
    Some(url.as_str().trim_end_matches('/').to_owned())
}

fn measurement(value: &Value, bytes: usize) -> Option<&str> {
    let s = value.as_str()?;
    let hex = s
        .strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
        .unwrap_or(s);
    (hex.len() == bytes * 2 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then_some(hex)
}

const OPTIONAL_PINS: [(&str, &str); 3] = [
    ("expectedRtmr0", "timp_expected_rtmr0"),
    ("expectedRtmr1", "timp_expected_rtmr1"),
    ("expectedRtmr2", "timp_expected_rtmr2"),
];

fn valid_pins(pins: &Value) -> bool {
    pins.is_array()
        && (1..=128).contains(&pins.len())
        && pins.members().all(|pin| measurement(pin, 48).is_some())
}

pub(crate) fn valid_target(target: &Value, id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 256
        && !id.chars().any(char::is_control)
        && target["modelId"] == id
        && target["enclaveUrl"].as_str().and_then(endpoint).is_some()
        && target["streamSupported"].is_boolean()
        && ["expectedMrtd", "expectedRtmr3"]
            .iter()
            .all(|&key| valid_pins(&target[key]))
        && OPTIONAL_PINS
            .iter()
            .all(|&(key, _)| target[key].is_null() || valid_pins(&target[key]))
}

pub(crate) fn catalog_models(base: &str, info: &api::ClientVersionResponse) -> Vec<Value> {
    info.models
        .iter()
        .filter(|m| m.section.as_deref() == Some("private") && !m.unavailable)
        .filter_map(|m| {
            let raw = info.raw["models"].members().find(|raw| {
                raw["id"] == m.id.as_str()
                    && raw["section"] == "private"
                    && raw["unavailable"] != true
            })?;
            let mut target = object! {
                modelId: m.id.as_str(),
                enclaveUrl: endpoint(raw["timp_enclave_url"].as_str()?)?,
                expectedMrtd: raw["timp_expected_mrtd"].clone(),
                expectedRtmr3: raw["timp_expected_rtmr3"].clone(),
                streamSupported: raw["timp_stream_supported"] == true,
            };
            for (key, field) in OPTIONAL_PINS {
                let pins = &raw[field];
                if !(pins.is_null() || pins.is_array() && pins.is_empty()) {
                    target[key] = pins.clone();
                }
            }
            if !valid_target(&target, &m.id) {
                return None;
            }
            let mut entry = catalog::catalog_model_to_json(PRIVATE_PROVIDER_ID, base, m);
            entry["freepiTimp"] = target;
            Some(entry)
        })
        .collect()
}

fn setting(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

pub(crate) fn configured_model(base: &str) -> Option<Value> {
    let list = |key| {
        setting(key)
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let info = api::parse_client_version(object! {
        models: [{
            id: setting("FREEPI_TIMP_MODEL").unwrap_or_else(|| "Jaython/Qwen4-35B-A3B-FP8-Uncensored".into()),
            section: "private",
            timp_enclave_url: setting("FREEPI_TIMP_ENCLAVE_URL")?,
            timp_expected_mrtd: list("FREEPI_TIMP_EXPECTED_MRTD"),
            timp_expected_rtmr0: list("FREEPI_TIMP_EXPECTED_RTMR0"),
            timp_expected_rtmr1: list("FREEPI_TIMP_EXPECTED_RTMR1"),
            timp_expected_rtmr2: list("FREEPI_TIMP_EXPECTED_RTMR2"),
            timp_expected_rtmr3: list("FREEPI_TIMP_EXPECTED_RTMR3"),
            timp_stream_supported: setting("FREEPI_TIMP_STREAM").as_deref() == Some("1"),
        }],
    });
    catalog_models(base, &info).pop()
}

pub(crate) fn require_route(
    provider: &str,
    model: &str,
    descriptor: &Value,
    url: &str,
) -> Result<(), Error> {
    if provider == PRIVATE_PROVIDER_ID {
        let base = super::completions_base_url(&super::base_url());
        if descriptor["api"] != "openai-completions"
            || descriptor["provider"] != PRIVATE_PROVIDER_ID
            || descriptor["id"] != model
            || !valid_target(&descriptor["freepiTimp"], model)
            || endpoint(&base).is_none()
            || url != format!("{base}/chat/completions")
        {
            return Err("Private FreePi requires a pinned model and the configured HTTPS endpoint. Refresh the catalog or select another model.".into());
        }
    } else if !descriptor["freepiTimp"].is_null() {
        return Err("A private FreePi model cannot use a public provider.".into());
    }
    Ok(())
}

fn upstream_token<'a>(
    url: &str,
    explicit: Option<&'a str>,
    account: &'a str,
) -> Result<&'a str, Error> {
    explicit
        .or_else(|| super::is_freepi_url(url).then_some(account))
        .filter(|key| !key.trim().is_empty())
        .ok_or_else(|| "A separate TIMP gateway needs FREEPI_TIMP_UPSTREAM_TOKEN.".into())
}

// Only pass routing identifiers to the proxy. Never forward user-supplied
// HTTP headers, ad data, tool telemetry or credentials from other providers.
pub(crate) fn input(
    connection: &crate::connection::Connection,
    request: &Value,
    account: &str,
) -> Result<(String, String), Error> {
    let target = &connection.descriptor["freepiTimp"];
    if request["model"] != connection.model.as_str() || !valid_target(target, &connection.model) {
        return Err("The private request must use the selected pinned model.".into());
    }
    let url = setting("FREEPI_TIMP_UPSTREAM_BASE_URL")
        .unwrap_or_else(|| super::completions_base_url(&super::base_url()));
    let url = endpoint(&url)
        .filter(|s| s.ends_with("/v1"))
        .ok_or("Expected a TIMP HTTPS base URL ending in /v1.")?;
    let explicit = setting("FREEPI_TIMP_UPSTREAM_TOKEN");
    let token = upstream_token(&url, explicit.as_deref(), account)?;
    let session = super::state()
        .lock()
        .map_err(|_| "FreePi session unavailable")?
        .session_id
        .clone();
    let body = object! {
        url: url, token: token,
        headers: {"x-session-id":session.as_str(), "x-client-version":super::client_version()},
        target: target.clone(), request: request.clone(), includeHeaders: true,
    };
    let input = crate::unicode::sanitized_dump(&body);
    if input.len() > 8 * 1024 * 1024 {
        return Err(
            "Private requests are limited to 8 MiB. Compact the session or start a new one.".into(),
        );
    }
    Ok((input, session))
}

// Keep just the public measurements from the last successful call. A
// session change invalidates the proof even if the model stays the same.
static PROOF: Mutex<Option<(String, String)>> = Mutex::new(None);

pub(crate) fn clear_proof() {
    *PROOF.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub(crate) fn record_proof(target: &Value, session: &str, output: &[u8]) -> Result<(), Error> {
    const ERROR: &str = "The private provider did not return a matching verification record.";
    let text = std::str::from_utf8(output).map_err(|_| ERROR)?.trim();
    let record = json::parse(text.strip_prefix("TIMP_PROOF ").ok_or(ERROR)?).map_err(|_| ERROR)?;
    let model = record["modelId"].as_str().ok_or(ERROR)?;
    let enclave = record["enclaveUrl"]
        .as_str()
        .and_then(endpoint)
        .ok_or(ERROR)?;
    let mrtd = measurement(&record["mrtd"], 48).ok_or(ERROR)?;
    let rtmr3 = measurement(&record["rtmr3"], 48).ok_or(ERROR)?;
    let tls = measurement(&record["tlsSpkiSha256"], 32).ok_or(ERROR)?;
    let pinned = |key: &str, observed: &str| {
        target[key]
            .members()
            .any(|pin| measurement(pin, 48).is_some_and(|p| p.eq_ignore_ascii_case(observed)))
    };
    if !valid_target(target, model)
        || target["enclaveUrl"].as_str().and_then(endpoint).as_deref() != Some(&enclave)
        || !pinned("expectedMrtd", mrtd)
        || !pinned("expectedRtmr3", rtmr3)
    {
        return Err(ERROR.into());
    }
    if let Ok(st) = super::state().lock()
        && st.session_id == session
    {
        let summary = format!(
            "Private model {model}\nEnclave  {enclave}\nMRTD  {mrtd}\nRTMR3  {rtmr3}\nTLS public key SHA-256  {tls}"
        );
        *PROOF.lock().unwrap_or_else(|e| e.into_inner()) = Some((model.into(), summary));
    }
    Ok(())
}

pub(crate) fn proof(model: &str) -> String {
    PROOF
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .filter(|(id, _)| id == model)
        .map(|(_, s)| s.clone())
        .unwrap_or_else(|| {
            "No verified response from this private model in this session yet.".into()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incomplete_private_catalog_entries_are_never_public_fallbacks() {
        let info = api::parse_client_version(object! {
            models: [{id:"private/model",section:"private",timp_enclave_url:"https://api.freepi.ai"}],
            default_model:"private/model",
        });
        assert!(catalog_models(super::super::DEFAULT_BASE_URL, &info).is_empty());
        let (public, _) = catalog::split_catalog_models(super::super::DEFAULT_BASE_URL, &info);
        assert!(public.iter().all(|m| m["id"] != "private/model"));
    }

    // The TIMP wire format and hardware binding, against vectors made by the Python client.
    #[test]
    fn timp_v2_javascript_tests_pass() {
        let output = std::process::Command::new("node")
            .args(["--test", "src/freepi/timp/v2.test.cjs"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .output()
            .expect("Node.js runs");
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn private_routes_reject_incomplete_pins_and_cross_origin_authorization() {
        for url in [
            "http://api.freepi.ai",
            "https://user@api.freepi.ai",
            "https://127.0.0.1",
            "https://localhost",
            "https://api.freepi.ai/?key=value",
        ] {
            assert!(endpoint(url).is_none(), "{url}");
        }
        assert!(upstream_token("https://different.invalid/v1", None, "not-used").is_err());
        assert!(
            require_route(
                PRIVATE_PROVIDER_ID,
                "m",
                &Value::Null,
                "https://api.freepi.ai/v1/chat/completions"
            )
            .is_err()
        );
        assert!(require_route("free-pi", "m", &object! {freepiTimp:{}}, "").is_err());
        assert!(record_proof(&Value::Null, "", b"TIMP_PROOF {}").is_err());
    }
}
