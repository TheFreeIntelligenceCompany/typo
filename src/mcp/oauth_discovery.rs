//! Protected-resource and issuer discovery for MCP OAuth grants.
//! Ported from Pi's discovery flow, adapted from the MCP TypeScript SDK.
//! Copyright (c) 2024 Anthropic, PBC. MIT license (see the project LICENSE).
use crate::Error;
use json::JsonValue as Value;
use url::Url;

fn fetch(url: &Url) -> Result<(u16, Vec<u8>), Error> {
    let mut current = url.clone();
    for _ in 0..=20 {
        if !super::http::secure_endpoint(&current)
            || !matches!(current.scheme(), "https" | "http")
            || !current.username().is_empty()
            || current.password().is_some()
        {
            return Err("Invalid OAuth metadata endpoint".into());
        }
        let (status, body, redirect) = fetch_once(&current)?;
        if matches!(status, 301 | 302 | 303 | 307 | 308) && !redirect.is_empty() {
            current = current.join(&redirect)?;
        } else {
            return Ok((status, body));
        }
    }
    Err("Too many OAuth metadata redirects".into())
}

fn fetch_once(url: &Url) -> Result<(u16, Vec<u8>, String), Error> {
    let output = crate::process_env::command("curl")
        .args([
            "--disable",
            "--silent",
            "--globoff",
            "--max-time",
            "15",
            "--max-filesize",
            "1048576",
            "--header",
            "Accept: application/json",
            "--header",
            "MCP-Protocol-Version: 2025-11-25",
            "--write-out",
            "\n%{http_code} %{redirect_url}",
            "--url",
            url.as_str(),
        ])
        .output()?;
    if !output.status.success() {
        return Err("Could not fetch OAuth metadata".into());
    }
    let mut bytes = output.stdout;
    let offset = bytes
        .iter()
        .rposition(|&b| b == b'\n')
        .ok_or("Missing OAuth metadata HTTP status")?;
    let (status, redirect) = std::str::from_utf8(&bytes[offset + 1..])?
        .split_once(' ')
        .ok_or("Invalid OAuth metadata HTTP status")?;
    let status = status.parse()?;
    let redirect = redirect.to_owned();
    bytes.truncate(offset);
    Ok((status, bytes, redirect))
}

fn discovery_miss(code: u16) -> bool {
    (400..500).contains(&code) || code == 502
}

fn strings(value: &Value) -> bool {
    value.is_array() && value.members().all(Value::is_string)
}
fn valid_url(value: &Value) -> bool {
    value
        .as_str()
        .and_then(|s| Url::parse(s).ok())
        .is_some_and(|url| !matches!(url.scheme(), "javascript" | "vbscript" | "data"))
}
fn resource_metadata(server: &Url, hint: Option<&Url>) -> Result<Option<Value>, Error> {
    let path = server.path().strip_suffix('/').unwrap_or(server.path());
    let fallback = server.join("/.well-known/oauth-protected-resource")?;
    let named = server.join(&format!("/.well-known/oauth-protected-resource{path}"))?;
    let (mut status, mut body) = fetch(hint.unwrap_or(&named))?;
    if hint.is_none() && !path.is_empty() && discovery_miss(status) {
        (status, body) = fetch(&fallback)?;
    }
    if !(200..300).contains(&status) {
        return Ok(None);
    }
    let Some(doc) = std::str::from_utf8(&body)
        .ok()
        .and_then(|s| json::parse(s).ok())
    else {
        return Ok(None);
    };
    let servers = &doc["authorization_servers"];
    let scopes = &doc["scopes_supported"];
    Ok((valid_url(&doc["resource"])
        && (servers.is_null() || (strings(servers) && servers.members().all(valid_url)))
        && (scopes.is_null() || strings(scopes)))
    .then_some(doc))
}

fn issuer_metadata(bytes: &[u8]) -> Result<Value, Error> {
    let doc = json::parse(std::str::from_utf8(bytes)?)?;
    for name in ["issuer", "token_endpoint", "authorization_endpoint"] {
        if !valid_url(&doc[name]) {
            return Err(format!("Invalid OAuth metadata {name}").into());
        }
    }
    if !strings(&doc["response_types_supported"]) {
        return Err("Invalid response_types_supported".into());
    }
    if !doc["registration_endpoint"].is_null()
        && doc["registration_endpoint"].as_str() != Some("")
        && !valid_url(&doc["registration_endpoint"])
    {
        return Err("Invalid OAuth metadata registration_endpoint".into());
    }
    for name in [
        "scopes_supported",
        "grant_types_supported",
        "token_endpoint_auth_methods_supported",
        "code_challenge_methods_supported",
    ] {
        if !doc[name].is_null() && !strings(&doc[name]) {
            return Err(format!("Invalid OAuth metadata {name}").into());
        }
    }
    Ok(doc)
}

pub(super) fn discover(
    server: &str,
    cached: &Value,
    configured: Option<&str>,
    hint: Option<&Url>,
) -> Result<Value, Error> {
    let server = Url::parse(server)?;
    let mut result = if configured.is_none() && cached["authorizationServerUrl"].is_string() {
        if !cached["authorizationServerMetadata"].is_null() {
            return Ok(cached.clone());
        }
        cached.clone()
    } else {
        let mut result = Value::new_object();
        if let Some(resource) = resource_metadata(&server, hint)? {
            result["resourceMetadata"] = resource;
        }
        if let Some(url) = hint {
            result["resourceMetadataUrl"] = url.as_str().into();
        }
        if let Some(configured) = configured {
            let (status, body) = fetch(&Url::parse(configured)?)?;
            if !(200..300).contains(&status) {
                return Err(
                    format!("HTTP {status} loading OAuth authorization server metadata").into(),
                );
            }
            let metadata = issuer_metadata(&body)?;
            result["authorizationServerUrl"] = metadata["issuer"].clone();
            result["authorizationServerMetadata"] = metadata;
            return Ok(result);
        }
        let default = server.join("/")?;
        result["authorizationServerUrl"] = result["resourceMetadata"]["authorization_servers"][0]
            .as_str()
            .unwrap_or(default.as_str())
            .into();
        result
    };
    let expected = result["authorizationServerUrl"]
        .as_str()
        .ok_or("Missing OAuth issuer")?;
    let issuer = Url::parse(expected)?;
    let path = issuer.path().strip_suffix('/').unwrap_or(issuer.path());
    let mut paths = vec![
        format!("/.well-known/oauth-authorization-server{path}"),
        format!("/.well-known/openid-configuration{path}"),
    ];
    if !path.is_empty() {
        paths.push(format!("{path}/.well-known/openid-configuration"));
    }
    for path in paths {
        let (status, body) = fetch(&issuer.join(&path)?)?;
        if discovery_miss(status) {
            continue;
        }
        if !(200..300).contains(&status) {
            return Err(
                format!("HTTP {status} loading OAuth authorization server metadata").into(),
            );
        }
        let metadata = issuer_metadata(&body)?;
        let actual = metadata["issuer"].as_str().unwrap();
        if actual.strip_suffix('/').unwrap_or(actual)
            != expected.strip_suffix('/').unwrap_or(expected)
        {
            return Err("OAuth authorization server issuer mismatch".into());
        }
        result["authorizationServerMetadata"] = metadata;
        break;
    }
    Ok(result)
}
