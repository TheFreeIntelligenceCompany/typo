//! Azure OpenAI Responses deployment and endpoint configuration.
use crate::Error;
use json::JsonValue as Value;

fn setting(name: &str, env: &Value) -> Option<String> {
    env[name]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .or_else(|| std::env::var(name).ok().filter(|s| !s.trim().is_empty()))
}

pub fn deployment(model: &str, env: &Value) -> String {
    setting("AZURE_OPENAI_DEPLOYMENT_NAME_MAP", env)
        .as_deref()
        .into_iter()
        .flat_map(|map| map.split(','))
        .filter_map(|pair| pair.trim().split_once('='))
        .filter(|(key, value)| key.trim() == model && !value.trim().is_empty())
        .map(|(_, value)| value.trim())
        .next_back()
        .unwrap_or(model)
        .to_owned()
}

pub fn endpoint(config: Option<&str>, env: &Value) -> Result<String, Error> {
    let base = if let Some(base) = setting("AZURE_OPENAI_BASE_URL", env) {
        base
    } else if let Some(resource) = setting("AZURE_OPENAI_RESOURCE_NAME", env) {
        if !resource
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err("Invalid Azure OpenAI resource name".into());
        }
        format!("https://{resource}.openai.azure.com/openai/v1")
    } else {
        config.filter(|s| !s.is_empty()).ok_or("Azure OpenAI base URL is required. Set AZURE_OPENAI_BASE_URL or AZURE_OPENAI_RESOURCE_NAME.")?.to_owned()
    };
    response_url(
        &base,
        setting("AZURE_OPENAI_API_VERSION", env)
            .as_deref()
            .unwrap_or("v1"),
    )
}

fn response_url(base: &str, version: &str) -> Result<String, Error> {
    use std::fmt::Write;
    let base = base.trim().split('#').next().unwrap_or("");
    let (location, query) = base.split_once('?').unwrap_or((base, ""));
    let (scheme, rest) = location
        .split_once("://")
        .ok_or("Invalid Azure OpenAI base URL")?;
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    if !matches!(scheme, "https" | "http")
        || authority.is_empty()
        || authority.contains(['@', '\\'])
        || location.chars().any(char::is_whitespace)
    {
        return Err("Invalid Azure OpenAI base URL".into());
    }
    let host = authority
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let azure = [
        ".openai.azure.com",
        ".cognitiveservices.azure.com",
        ".ai.azure.com",
    ]
    .iter()
    .any(|suffix| host.ends_with(suffix));
    let path = path.trim_end_matches('/');
    let normalize = azure && matches!(path, "" | "openai" | "openai/v1/responses");
    let mut url = format!("{scheme}://{authority}");
    if normalize {
        url.push_str("/openai/v1");
    } else if !path.is_empty() {
        url.push('/');
        url.push_str(path);
    }
    url.push_str("/responses?");
    if !normalize {
        for pair in query
            .split('&')
            .filter(|p| !p.is_empty() && p.split('=').next() != Some("api-version"))
        {
            url.push_str(pair);
            url.push('&');
        }
    }
    url.push_str("api-version=");
    for b in version.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            url.push(char::from(b));
        } else {
            write!(url, "%{b:02X}")?;
        }
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn azure_hosts_and_proxy_paths() {
        for path in ["", "/", "/openai", "/openai/v1/responses/?ignored=yes"] {
            assert_eq!(
                response_url(&format!("https://r.openai.azure.com{path}"), "v1").unwrap(),
                "https://r.openai.azure.com/openai/v1/responses?api-version=v1"
            );
        }
        assert_eq!(
            response_url(
                "https://proxy.invalid/gateway/?route=x&api-version=old",
                "preview 2"
            )
            .unwrap(),
            "https://proxy.invalid/gateway/responses?route=x&api-version=preview%202"
        );
        // Loopback fixture bases keep the /responses suffix and version query.
        assert_eq!(
            response_url("http://127.0.0.1:9999", "v1").unwrap(),
            "http://127.0.0.1:9999/responses?api-version=v1"
        );
    }
}
