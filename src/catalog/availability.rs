//! Live authentication checks for extension model discovery.
use super::*;
use crate::provider::Cancellation;
use std::collections::HashSet;

fn check_cancel(cancel: &Cancellation) -> Result<(), Error> {
    if cancel.aborted() {
        Err("Request was aborted".into())
    } else {
        Ok(())
    }
}

fn stored_key(record: &Value, cancel: &Cancellation) -> Result<bool, Error> {
    let Some(spec) = record["key"]
        .as_str()
        .filter(|_| record["type"] == "api_key")
    else {
        return Ok(false);
    };
    let resolved = |spec: &str, env: &Value| {
        crate::connection::resolve_value(spec, env, true).is_ok_and(|value| !value.is_empty())
    };
    if !spec.starts_with('!') {
        return Ok(resolved(spec, &record["env"]));
    }
    // The command cache and its timeout belong to credential storage. The caller
    // may cancel its wait while a bounded command completes for another consumer.
    let (tx, rx) = std::sync::mpsc::channel();
    let spec = spec.to_owned();
    std::thread::spawn(move || {
        let _ = tx.send(resolved(&spec, &Value::Null));
    });
    loop {
        check_cancel(cancel)?;
        match rx.recv_timeout(std::time::Duration::from_millis(20)) {
            Ok(result) => return Ok(result),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(error) => return Err(error.into()),
        }
    }
}

pub(super) fn provider_auth(
    provider: &str,
    cfg: &Value,
    record: &Value,
    virtuals: &Value,
    registry: &ProviderRegistrations,
    cancel: &Cancellation,
) -> Result<bool, Error> {
    if provider == crate::claude_code::PROVIDER {
        return Ok(super::has_credentials(provider, cfg, record, false));
    }
    let runtime = registry.api_key(provider).is_some();
    // A runtime API key replaces the whole stored credential for this provider.
    let record = if runtime { &Value::Null } else { record };
    let kind = crate::connection::stored_kind(record);
    if kind == crate::connection::StoredKind::OAuth {
        return Ok(crate::extensions::oauth::supported(provider, cfg));
    }
    // A truthy record that is not a recognized credential still owns the
    // provider, so ambient environment credentials are not consulted for it.
    if kind == crate::connection::StoredKind::Unusable {
        return Ok(false);
    }
    let builtin =
        chat_group(provider).is_some() || ADDITIONAL.iter().any(|g| g.provider == provider);
    if !builtin && cfg.is_null() {
        return Ok(!virtuals.is_empty());
    }
    let has_api_auth = cfg["apiKey"].is_string()
        || (provider != "openai-codex" && (builtin || !cfg["oauth"].is_object()));
    if !has_api_auth {
        return Ok(false);
    }
    let has_key = runtime || stored_key(record, cancel)?;
    if provider == crate::timp::ID {
        return Ok(has_key || crate::timp::is_configured());
    }
    if provider == crate::llama::ID && cfg["llamaRouter"] == true && !cfg["apiKey"].is_string() {
        return Ok(crate::llama::Client::configured(record).ok().flatten().is_some());
    }
    // Configured providers expose a check method. A stored key takes priority;
    // unexecuted models.json command keys and resolved templates pass that check.
    if cfg.is_object() {
        if has_key {
            return Ok(true);
        }
        if kind == crate::connection::StoredKind::Absent
            && !runtime
            && let Some(spec) = cfg["apiKey"].as_str()
        {
            return Ok(crate::connection::configured(spec, &Value::Null));
        }
    }
    let vars = &record["env"];
    if has_key {
        return Ok(crate::cloudflare::Route::load(provider, vars).is_ok());
    }
    let ambient = if cfg["oauth"] == "radius" {
        Some("RADIUS_API_KEY".into())
    } else {
        env_name(provider)
    };
    let present = |name: &str| {
        env::var_os(name).is_some_and(|value| {
            !value.is_empty() && !crate::connection::is_claude_subscription_token(&value.to_string_lossy())
        })
    };
    if ambient.as_deref().is_some_and(present) {
        return Ok(crate::cloudflare::Route::load(provider, vars).is_ok());
    }
    Ok(match provider {
        "free-pi" | "free-pi-defense" | "free-pi-private" => crate::resources::agent_dir()
            .ok()
            .and_then(|dir| {
                crate::freepi::credentials::load_credential(&dir, &crate::freepi::base_url())
            })
            .is_some(),
        "amazon-bedrock" => {
            vars["AWS_PROFILE"].as_str().is_some_and(|s| !s.is_empty())
                || [
                    "AWS_PROFILE",
                    "AWS_CONTAINER_CREDENTIALS_RELATIVE_URI",
                    "AWS_CONTAINER_CREDENTIALS_FULL_URI",
                    "AWS_WEB_IDENTITY_TOKEN_FILE",
                ]
                .iter()
                .copied()
                .any(present)
                || present("AWS_ACCESS_KEY_ID") && present("AWS_SECRET_ACCESS_KEY")
        }
        "google-vertex" => crate::vertex_auth::Credentials::discover(vars).is_some(),
        "anthropic" => {
            present("ANTHROPIC_AUTH_TOKEN")
                || present("ANTHROPIC_OAUTH_TOKEN")
                || [
                    "ANTHROPIC_FEDERATION_RULE_ID",
                    "ANTHROPIC_ORGANIZATION_ID",
                    "ANTHROPIC_IDENTITY_TOKEN_FILE",
                ]
                .iter()
                .copied()
                .all(present)
        }
        _ => false,
    })
}

pub(crate) fn available_of_type(
    kind: &str,
    provider: Option<&str>,
    snapshot: &Value,
    registry: &ProviderRegistrations,
    cancel: &Cancellation,
) -> Result<Vec<Value>, Error> {
    check_cancel(cancel)?;
    let dir = resources::agent_dir()?;
    let mut configs = registry.disk_config(&dir);
    let registrations = registry.entries.read().unwrap().clone();
    if registry.llama && !registrations.has_key(crate::llama::ID) {
        crate::llama::restore(&dir, &cached_catalogs(&dir), &mut configs)?;
    }
    for (id, registration) in registrations.entries() {
        overlay(&mut configs["providers"][id], registration);
    }
    let auth = resources::usable_auth_config(&dir)?;
    let virtuals = registry.virtuals.read().unwrap().clone();
    let mut available = HashSet::new();
    for (id, _) in snapshot["providers"].entries() {
        if provider.is_some_and(|p| p != id) {
            continue;
        }
        check_cancel(cancel)?;
        if provider_auth(
            id,
            &configs["providers"][id],
            &auth[id],
            &virtuals[id],
            registry,
            cancel,
        )? {
            available.insert(id);
        }
    }
    let allowed = copilot_models(
        "github-copilot",
        &auth["github-copilot"],
        registry.api_key("github-copilot").is_some(),
    );
    check_cancel(cancel)?;
    let mut models = snapshot_models_of_type(snapshot, kind, |p| available.contains(p));
    if kind == "chat"
        && let Some(ids) = allowed
    {
        models.retain(|model| {
            model["provider"] != "github-copilot"
                || model["api"] == "pi-virtual"
                || model["id"].as_str().is_some_and(|id| ids.contains(id))
        });
    }
    check_cancel(cancel)?;
    Ok(models)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn availability_uses_the_provider_auth_method_and_the_resolved_stored_key() {
        let registry = ProviderRegistrations::default();
        let cancel = Cancellation::default();
        let check = |provider, cfg: &Value, auth: &Value| {
            provider_auth(provider, cfg, auth, &Value::Null, &registry, &cancel).unwrap()
        };
        let failed_key = object! {"type":"api_key",key:"!exit 47"};
        let custom = object! {apiKey:"!exit 46"};
        assert!(check("fixture", &custom, &Value::Null));
        assert!(configured_provider(
            "fixture",
            &custom,
            &failed_key,
            &Value::Null,
            &registry
        ));
        assert!(!check("fixture", &custom, &failed_key));
        let command_key = if cfg!(windows) {
            "!echo provider-key"
        } else {
            "!printf provider-key"
        };
        assert!(check(
            "fixture",
            &custom,
            &object! {"type":"api_key",key:command_key}
        ));
        assert!(!check("fixture", &custom, &object! {"type":"oauth"}));
        assert!(check(
            "fixture",
            &object! {oauth:object!{}},
            &object! {"type":"oauth"}
        ));
        assert!(!check(
            "openai-codex",
            &Value::Null,
            &object! {"type":"api_key",key:"stored"}
        ));
        assert!(check(
            "openai-codex",
            &Value::Null,
            &object! {"type":"oauth"}
        ));
        assert!(
            provider_auth(
                "router",
                &Value::Null,
                &Value::Null,
                &object! {auto:object!{}},
                &registry,
                &cancel
            )
            .unwrap()
        );
    }

    #[test]
    fn an_invalid_llama_url_does_not_fail_the_listing_of_every_provider() {
        let registry = ProviderRegistrations::default();
        let router = object! {llamaRouter: true};
        let record = object! {type:"api_key", env:{LLAMA_BASE_URL:"localhost:8080"}};
        let available = provider_auth(
            crate::llama::ID,
            &router,
            &record,
            &Value::Null,
            &registry,
            &Cancellation::default(),
        )
        .unwrap();
        assert!(!available);
    }

    #[test]
    fn cancelled_lookup_exits_before_reading_credentials() {
        let cancel = Cancellation::default();
        cancel.abort();
        assert!(
            available_of_type(
                "image",
                None,
                &Value::Null,
                &ProviderRegistrations::default(),
                &cancel
            )
            .unwrap_err()
            .to_string()
            .contains("aborted")
        );
    }
}
