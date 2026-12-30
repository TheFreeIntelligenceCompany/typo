//! Refresh a previously discovered MCP grant using its registered client.
use crate::{Error, provider::config_value};
use base64::{Engine, engine::general_purpose::STANDARD};
use json::JsonValue as Value;
use std::{io::Write, process::Stdio};

pub(super) enum Exchange {
    Renewed {
        tokens: Value,
        discovery: Option<Value>,
    },
    InvalidGrant,
    InvalidClient,
}
pub(super) fn exchange(
    server: &str,
    state: &Value,
    settings: &Value,
    hint: Option<&url::Url>,
) -> Result<Option<Exchange>, Error> {
    if state["serverUrl"].as_str() != Some(server) {
        return Ok(None);
    }
    let configured_metadata = settings["authServerMetadataUrl"].as_str();
    let discovery =
        super::oauth_discovery::discover(server, &state["discovery"], configured_metadata, hint)?;
    let refresh = state["tokens"]["refresh_token"]
        .as_str()
        .ok_or("Missing refresh token")?;
    let mut form = url::form_urlencoded::Serializer::new(String::new());
    form.append_pair("grant_type", "refresh_token")
        .append_pair("refresh_token", refresh);
    token_request(server, state, settings, discovery, form, post)
}

pub(super) fn token_request(
    server: &str,
    state: &Value,
    settings: &Value,
    discovery: Value,
    mut form: url::form_urlencoded::Serializer<'_, String>,
    post: impl FnOnce(&str) -> Result<(u16, String), Error>,
) -> Result<Option<Exchange>, Error> {
    let metadata = &discovery["authorizationServerMetadata"];
    let endpoint = if let Some(endpoint) = metadata["token_endpoint"].as_str() {
        super::http::server_url(endpoint)?
    } else {
        let issuer = super::http::server_url(
            discovery["authorizationServerUrl"]
                .as_str()
                .ok_or("Missing OAuth issuer")?,
        )?;
        issuer.join("/token")?
    };
    if !super::http::secure_endpoint(&endpoint) {
        return Err("Insecure OAuth token endpoint".into());
    }
    let stored = &state["clientInformation"];
    let configured = settings["clientId"].as_str().filter(|s| !s.is_empty());
    let Some(client) = configured.or_else(|| stored["client_id"].as_str()) else {
        return Ok(None);
    };
    let secret = if configured.is_some() {
        settings["clientSecret"].as_str().map(str::to_owned)
    } else {
        stored["client_secret"].as_str().map(str::to_owned)
    };
    let supported = &metadata["token_endpoint_auth_methods_supported"];
    let supports = |name| supported.members().any(|v| v.as_str() == Some(name));
    let hinted = stored["token_endpoint_auth_method"]
        .as_str()
        .filter(|_| configured.is_none())
        .filter(|v| {
            matches!(*v, "none" | "client_secret_basic" | "client_secret_post")
                && (supported.is_empty() || supports(v))
        });
    let method = hinted.unwrap_or_else(|| {
        if secret.is_some() && (supported.is_empty() || supports("client_secret_basic")) {
            "client_secret_basic"
        } else if secret.is_some() && (supports("client_secret_post") || !supports("none")) {
            "client_secret_post"
        } else {
            "none"
        }
    });
    if let Some(resource) = resource(server, &discovery)? {
        form.append_pair("resource", resource);
    }
    let mut config = format!("url = {}\n", config_value(endpoint.as_str()));
    if method == "client_secret_basic" {
        let secret = secret.as_deref().ok_or("Missing OAuth client secret")?;
        let basic = STANDARD.encode(format!("{client}:{secret}"));
        config.push_str(&format!("header = \"Authorization: Basic {basic}\"\n"));
    } else {
        form.append_pair("client_id", client);
        if method == "client_secret_post"
            && let Some(secret) = secret
        {
            form.append_pair("client_secret", &secret);
        }
    }
    config.push_str(&format!("data-binary = {}\n", config_value(&form.finish())));
    let (status, parsed) = post(&config)?;
    let parsed = json::parse(&parsed);
    // Some issuers return OAuth errors with a success status.
    if let Ok(value) = &parsed
        && let Some(code) = value["error"].as_str()
    {
        return match code {
            "invalid_grant" => Ok(Some(Exchange::InvalidGrant)),
            "invalid_client" | "unauthorized_client" => Ok(Some(Exchange::InvalidClient)),
            _ => Err("OAuth token refresh failed".into()),
        };
    }
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status} refreshing OAuth token").into());
    }
    Ok(Some(Exchange::Renewed {
        tokens: parse_tokens(&parsed?, &state["tokens"])?,
        discovery: (!settings.has_key("authServerMetadataUrl")).then_some(discovery),
    }))
}

pub(super) fn resource<'a>(server: &str, discovery: &'a Value) -> Result<Option<&'a str>, Error> {
    if let Some(resource) = discovery["resourceMetadata"]["resource"].as_str() {
        let requested = url::Url::parse(server)?;
        let audience = url::Url::parse(resource)?;
        if requested.origin() != audience.origin()
            || !format!("{}/", requested.path().trim_end_matches('/'))
                .starts_with(&format!("{}/", audience.path().trim_end_matches('/')))
        {
            return Err("OAuth resource does not match MCP server".into());
        }
        return Ok(Some(resource));
    }
    Ok(None)
}

pub(super) fn post(config: &str) -> Result<(u16, String), Error> {
    post_cancellable(config, || false)
}

pub(crate) fn post_cancellable(
    config: &str,
    mut cancelled: impl FnMut() -> bool,
) -> Result<(u16, String), Error> {
    use std::{io::Read, thread, time::Duration};
    if cancelled() {
        return Err("Login cancelled".into());
    }
    let mut command = crate::process_env::command("curl");
    // Closing the terminal, or Ctrl+C there, ends everything in Typo's own group: an answer with
    // a new token must still arrive. It ends by its time limit.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command
        .args([
            "--disable",
            "--silent",
            "--globoff",
            "--write-out",
            "\n%{http_code}",
            "--max-time",
            "15",
            "--max-filesize",
            "1048576",
            "--header",
            "Accept: application/json",
            "--config",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let sent = child
        .stdin
        .take()
        .expect("piped token request")
        .write_all(config.as_bytes());
    let mut stdout = child.stdout.take().expect("piped OAuth response");
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.read_to_end(&mut bytes)?;
        Ok::<_, std::io::Error>(bytes)
    });
    let status = loop {
        if cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            return Err("Login cancelled".into());
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
        thread::sleep(Duration::from_millis(20));
    };
    let stdout = reader
        .join()
        .map_err(|_| "OAuth response reader failed")??;
    sent?;
    if !status.success() {
        // Every sign-in posts through here too, so do not call this a token refresh.
        return Err("Could not reach the sign-in server. Check your connection and try again.".into());
    }
    let (body, status) = std::str::from_utf8(&stdout)?
        .rsplit_once('\n')
        .ok_or("Missing OAuth token endpoint status")?;
    let status = status.parse::<u16>()?;
    Ok((status, body.to_owned()))
}

fn parse_tokens(response: &Value, previous: &Value) -> Result<Value, Error> {
    if response.has_key("error") {
        return Err("OAuth token refresh failed".into());
    }
    let mut tokens = Value::new_object();
    for name in ["access_token", "token_type"] {
        tokens[name] = response[name]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("Invalid {name} in OAuth response"))?
            .into();
    }
    for name in ["scope", "refresh_token", "id_token"] {
        let value = &response[name];
        if value.is_null() || value.as_str() == Some("") {
            if name != "id_token" && previous.has_key(name) {
                tokens[name] = previous[name].clone();
            }
        } else {
            tokens[name] = value
                .as_str()
                .ok_or_else(|| format!("Invalid {name} in OAuth response"))?
                .into();
        }
    }
    let expiry = &response["expires_in"];
    if !expiry.is_null() && expiry.as_str() != Some("") {
        let seconds = expiry
            .as_f64()
            .or_else(|| expiry.as_str()?.trim().parse().ok())
            .filter(|v| v.is_finite())
            .ok_or("Invalid expires_in in OAuth response")?;
        tokens["expires_in"] = seconds.into();
    }
    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn token_response_validates_before_rotating_credentials() {
        let previous = json::object! {refresh_token:"old", scope:"read", id_token:"expired-id"};
        let mut reply = json::object! {access_token:"new", token_type:"Bearer", expires_in:"60", refresh_token:null, scope:""};
        let expected = json::object! {access_token:"new",token_type:"Bearer",expires_in:60,refresh_token:"old",scope:"read"};
        assert_eq!(parse_tokens(&reply, &previous).unwrap(), expected);
        for (name, value) in [
            ("scope", 42.into()),
            ("expires_in", "bad".into()),
            ("token_type", Value::Null),
        ] {
            let original = reply[name].clone();
            reply[name] = value;
            assert!(parse_tokens(&reply, &previous).is_err());
            reply[name] = original;
        }
    }
}
