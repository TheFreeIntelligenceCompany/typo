//! Resolve the public extension registry's provider-scoped AuthResult.
use super::*;
use crate::{connection::resolve_value, provider::Cancellation};

/// A Claude subscription token counts as unset, so a real key next to it is found.
fn ambient(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .filter(|value| !value.is_empty() && !crate::connection::is_claude_subscription_token(value))
}

fn ambient_auth(provider: &str, record: &Value, config: &Value) -> Option<Value> {
    let vars = &record["env"];
    if provider == "amazon-bedrock" {
        let source = if ambient("AWS_BEARER_TOKEN_BEDROCK").is_some() {
            "AWS_BEARER_TOKEN_BEDROCK"
        } else if vars["AWS_PROFILE"].as_str().is_some_and(|s| !s.is_empty()) {
            return Some(object! {auth:object!{},env:vars.clone(),source:"stored credential"});
        } else if ambient("AWS_PROFILE").is_some() {
            "AWS_PROFILE"
        } else if ambient("AWS_ACCESS_KEY_ID").is_some()
            && ambient("AWS_SECRET_ACCESS_KEY").is_some()
        {
            "AWS access keys"
        } else if ambient("AWS_CONTAINER_CREDENTIALS_RELATIVE_URI").is_some()
            || ambient("AWS_CONTAINER_CREDENTIALS_FULL_URI").is_some()
        {
            "ECS task role"
        } else if ambient("AWS_WEB_IDENTITY_TOKEN_FILE").is_some() {
            "web identity token"
        } else {
            return None;
        };
        return Some(object! {auth:object!{},source:source});
    }
    if provider == "anthropic" {
        if let Some(token) = ambient("ANTHROPIC_AUTH_TOKEN") {
            return Some(
                object! {auth:object!{headers:object!{Authorization:format!("Bearer {token}")}},source:"ANTHROPIC_AUTH_TOKEN"},
            );
        }
        if let Some(key) = ambient("ANTHROPIC_OAUTH_TOKEN") {
            return Some(object! {auth:object!{apiKey:key},source:"ANTHROPIC_OAUTH_TOKEN"});
        }
    }
    let name = if config["oauth"] == "radius" {
        "RADIUS_API_KEY".into()
    } else {
        env_name(provider)?
    };
    if let Some(key) = ambient(&name) {
        return Some(object! {auth:object!{apiKey:key},source:name});
    }
    if provider == "google-vertex" && crate::vertex_auth::Credentials::discover(vars).is_some() {
        let mut result = object! {auth:object!{},source:if record.is_object() { "stored credential" } else { "gcloud application default credentials" }};
        if vars.is_object() {
            result["env"] = vars.clone();
        }
        return Some(result);
    }
    if provider == "anthropic" {
        let mut vars = Value::new_object();
        for name in [
            "ANTHROPIC_FEDERATION_RULE_ID",
            "ANTHROPIC_ORGANIZATION_ID",
            "ANTHROPIC_IDENTITY_TOKEN_FILE",
        ] {
            vars[name] = ambient(name)?.into();
        }
        for name in ["ANTHROPIC_SERVICE_ACCOUNT_ID", "ANTHROPIC_WORKSPACE_ID"] {
            if let Some(value) = ambient(name) {
                vars[name] = value.into();
            }
        }
        return Some(object! {auth:object!{},env:vars,source:"workload identity federation"});
    }
    None
}

pub(crate) fn provider_auth_result(
    id: &str,
    registry: &ProviderRegistrations,
    cancel: &Cancellation,
    host_env: &Value,
) -> Result<Option<Value>, Error> {
    if cancel.aborted() {
        return Err("Request was aborted".into());
    }
    let dir = resources::agent_dir()?;
    let (cfg, registered) = registry.describe_provider(&dir, id)?;
    let builtin = chat_group(id).is_some() || ADDITIONAL.iter().any(|group| group.provider == id);
    let llama = id == crate::llama::ID && registry.llama && !registered;
    let timp = id == crate::timp::ID && !registered;
    if cfg.is_null() && !builtin && !llama && !timp {
        return Ok((!registry.virtuals.read().unwrap()[id].is_empty())
            .then(|| object! {auth:object!{},source:"virtual"}));
    }
    let credentials = resources::usable_auth_config(&dir)?;
    let runtime = registry.api_key(id);
    let record = if runtime.is_some() {
        &Value::Null
    } else {
        &credentials[id]
    };
    let vars = &record["env"];
    let kind = crate::connection::stored_kind(record);
    let mut result = if kind == crate::connection::StoredKind::OAuth {
        if !crate::extensions::oauth::supported(id, &cfg) {
            return Ok(None);
        }
        let key = crate::extensions::oauth::token(id, registry, &dir, cancel)?;
        let auth = match id {
            "kimi-coding" if !registry.has_extension_oauth(id) => {
                object! {headers:object!{Authorization:format!("Bearer {key}")}}
            }
            "github-copilot" if !registry.has_extension_oauth(id) => {
                object! {apiKey:key.as_str(),baseUrl:crate::copilot_oauth::base_url(&key,record["enterpriseUrl"].as_str())}
            }
            _ => object! {apiKey:key.as_str()},
        };
        object! {auth:auth,source:"OAuth"}
    } else {
        if kind == crate::connection::StoredKind::Unusable {
            return Ok(None);
        }
        if !cfg["apiKey"].is_string()
            && (id == "openai-codex" || (!builtin && cfg["oauth"].is_object()))
        {
            return Ok(None);
        }
        if kind == crate::connection::StoredKind::ApiKey
            && record.has_key("key")
            && !record["key"].is_string()
        {
            return Err("Invalid stored API key".into());
        }
        let stored_key = record["key"].as_str().filter(|key| {
            !key.is_empty() && kind == crate::connection::StoredKind::ApiKey
        });
        let configured = cfg["apiKey"]
            .as_str()
            .filter(|_| kind == crate::connection::StoredKind::Absent && runtime.is_none());
        let stored = stored_key
            .and_then(|spec| resolve_value(spec, vars, true).ok())
            .filter(|key| !key.is_empty());
        let key = match (runtime, stored, configured) {
            (Some(key), _, _) => Some(key.to_owned()),
            (_, Some(key), _) => Some(key),
            (_, _, Some(spec)) => Some(if host_env.is_object() && !spec.starts_with('!') {
                let lookup = |name: &str| {
                    host_env[name].as_str().filter(|value| !value.is_empty()).map(str::to_owned)
                };
                if registered {
                    let missing: Vec<_> = crate::connection::config_env_names(spec)
                        .into_iter().filter(|name| lookup(name).is_none()).collect();
                    if !missing.is_empty() {
                        return Err(crate::connection::missing_environment(
                            &format!("API key for provider \"{id}\""), &missing,
                        ));
                    }
                }
                crate::connection::expand_environment_by(spec, lookup)?
            } else if registered {
                crate::connection::resolve_described(
                    spec,
                    &Value::Null,
                    false,
                    &format!("API key for provider \"{id}\""),
                )?
            } else {
                resolve_value(spec, &Value::Null, false)?
            }),
            _ => None,
        };
        if timp {
            let api_key = crate::timp::token_or_local(key);
            let base_url = cfg["baseUrl"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(crate::timp::base_url);
            let running = (api_key == crate::timp::DEFAULT_API_KEY && crate::timp::manages(&base_url))
                .then(crate::timp_proxy::current);
            let (api_key, base_url) = running.map_or((api_key, base_url), |proxy| (proxy.token, proxy.url));
            object! {auth:object!{apiKey:api_key,baseUrl:base_url},source:"timp"}
        } else if llama {
            let mut credential = record.clone();
            if let Some(key) = key {
                credential["key"] = key.into();
            }
            let Some(client) = crate::llama::Client::configured(&credential)? else {
                return Ok(None);
            };
            let mut result_env = vars.clone();
            result_env["LLAMA_BASE_URL"] = client.url.as_str().into();
            object! {auth:object!{apiKey:client.inference_key(),baseUrl:format!("{}/v1",client.url)},env:result_env,source:if credential.is_object() {"stored credential"} else {"LLAMA_BASE_URL"}}
        } else if let Some(key) = key.filter(|key| !key.is_empty()) {
            let inherited_api_key = (builtin && id != "openai-codex") || cfg["oauth"] == "radius";
            let source = if configured.is_some() && !inherited_api_key {
                "configured API key"
            } else {
                "stored credential"
            };
            let mut result = object! {auth:object!{apiKey:key},source:source};
            if vars.is_object() && id != "google-vertex" {
                result["env"] = vars.clone();
            }
            result
        } else if let Some(result) = ambient_auth(id, record, &cfg) {
            result
        } else {
            return Ok(None);
        }
    };
    if matches!(id, "cloudflare-ai-gateway" | "cloudflare-workers-ai") {
        let mut resolved = Value::new_object();
        for name in ["CLOUDFLARE_ACCOUNT_ID", "CLOUDFLARE_GATEWAY_ID"] {
            if name == "CLOUDFLARE_GATEWAY_ID" && id != "cloudflare-ai-gateway" {
                continue;
            }
            let Some(value) = vars[name]
                .as_str()
                .map(str::to_owned)
                .or_else(|| ambient(name))
                .filter(|value| !value.is_empty())
            else {
                return Ok(None);
            };
            resolved[name] = value.into();
        }
        if id == "cloudflare-ai-gateway" {
            let key = result["auth"]["apiKey"]
                .as_str()
                .ok_or("Missing Cloudflare API key")?;
            result["auth"] = object! {headers:object!{"cf-aig-authorization":format!("Bearer {key}"),Authorization:Value::Null,"x-api-key":Value::Null}};
        }
        result["env"] = resolved;
    }
    let mut header_env = vars.clone();
    for (name, value) in result["env"].entries() {
        header_env[name] = value.clone();
    }
    for (name, value) in cfg["headers"].entries() {
        if let Some(spec) = value.as_str() {
            result["auth"]["headers"][name] = if registered {
                crate::connection::resolve_described(
                    spec,
                    &header_env,
                    false,
                    &format!("provider \"{id}\" header \"{name}\""),
                )?
            } else {
                resolve_value(spec, &header_env, false)?
            }
            .into();
        }
    }
    if cfg["authHeader"] == true {
        let key = result["auth"]["apiKey"]
            .as_str()
            .ok_or("authHeader requires a resolved API key")?;
        result["auth"]["headers"]["Authorization"] = format!("Bearer {key}").into();
    }
    if cancel.aborted() {
        return Err("Request was aborted".into());
    }
    Ok(Some(result))
}
