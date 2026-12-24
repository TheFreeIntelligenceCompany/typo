//! Noninteractive auth checks and credential printing for integrations.
use crate::{
    Error,
    catalog::{self, ProviderRegistrations},
};
use json::{JsonValue as Value, object};
use std::process::ExitCode;

const HELP: &str = "Usage:
  typo auth print-api-key [--provider <provider>] [--model <model>]
  typo auth print-bearer-token [--provider <provider>] [--model <model>] [--min-expiry <duration>]
  typo auth check [--provider <provider>] [--model <model>] [--json] [--credentials] [--no-refresh]

Auth commands require at least one of --provider or --model. Checks refresh expired OAuth credentials by default; --no-refresh prevents this. --credentials emits the credential, or includes it in JSON output.";

#[derive(PartialEq, Eq, Clone, Copy)]
enum Kind {
    Check,
    Key,
    Bearer,
}
struct Options {
    kind: Kind,
    provider: Option<String>,
    model: Option<String>,
    json: bool,
    credentials: bool,
    refresh: bool,
    validity: u64,
}
fn duration(arg: Option<&String>) -> Option<u64> {
    let text = arg?.to_ascii_lowercase();
    let end = text.find(|c: char| !c.is_ascii_digit())?;
    if end == 0 {
        return None;
    }
    let unit = match &text[end..] {
        "ms" => 1,
        "s" => 1000,
        "m" => 60_000,
        "h" => 3_600_000,
        _ => return None,
    };
    // JavaScript's Number() saturates an overflowing duration to Infinity;
    // u64::MAX behaves the same for expiry comparisons.
    Some(
        text[..end]
            .parse::<u64>()
            .map_or(u64::MAX, |amount| amount.checked_mul(unit).unwrap_or(u64::MAX)),
    )
}
#[derive(Debug)]
struct UsageError {
    message: String,
    show_prefix: bool,
}
impl UsageError {
    fn parse(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            show_prefix: true,
        }
    }
}
impl std::fmt::Display for UsageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for UsageError {}
impl Options {
    fn parse(name: &str, args: &[String]) -> Result<Self, Error> {
        let kind = match name {
            "check" => Kind::Check,
            "print-api-key" => Kind::Key,
            "print-bearer-token" => Kind::Bearer,
            _ => return Err(format!("Unknown auth command \"{name}\". Use \"typo auth print-api-key\", \"typo auth print-bearer-token\", or \"typo auth check\".").into()),
        };
        let mut options = Self {
            kind,
            provider: None,
            model: None,
            json: false,
            credentials: false,
            refresh: true,
            validity: if kind == Kind::Bearer {
                1_800_000
            } else {
                300_000
            },
        };
        let mut rest = Vec::new();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--json" | "--credentials" | "--no-refresh" if kind != Kind::Check => {
                    return Err(UsageError::parse(format!(
                        "{arg} is only supported by auth check"
                    ))
                    .into());
                }
                "--json" => options.json = true,
                "--credentials" => options.credentials = true,
                "--no-refresh" => options.refresh = false,
                "--min-expiry" if kind != Kind::Bearer => {
                    return Err(UsageError::parse(
                        "--min-expiry is only supported by print-bearer-token",
                    )
                    .into());
                }
                "--min-expiry" => {
                    options.validity = duration(args.next())
                        .ok_or("--min-expiry must use a duration such as 30m or 1h")?
                }
                _ => rest.push(arg.clone()),
            }
        }
        let parsed = typo::parse_args(rest);
        if let Some(option) = parsed.flag_order.first() {
            let suffix = match kind {
                Kind::Check => " [--json] [--credentials] [--no-refresh]",
                Kind::Key => " [--model <model>]",
                Kind::Bearer => " [--model <model>] [--min-expiry <duration>]",
            };
            return Err(UsageError {
                message: format!("Unknown option --{option} for \"auth {name}\".\nUse \"typo --help\" or \"typo auth {name} --provider <provider>{suffix}\"."),
                show_prefix: false,
            }.into());
        }
        if !parsed.diagnostic_order.is_empty() {
            return Err(parsed
                .diagnostics()
                .map(|(_, message)| message)
                .collect::<Vec<_>>()
                .join("\n")
                .into());
        }
        if parsed.api_key.is_some() || !parsed.messages.is_empty() || !parsed.file_args.is_empty() {
            return Err("Auth commands only accept --provider and --model".into());
        }
        let trimmed = |v: Option<String>| v.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
        options.provider = trimmed(parsed.provider);
        options.model = trimmed(parsed.model);
        if options.provider.is_none() && options.model.is_none() {
            return Err(if kind == Kind::Check {
                "Auth checks require --provider <provider> or --model <model>"
            } else {
                "Credential printing requires --provider <provider> or --model <model>"
            }
            .into());
        }
        Ok(options)
    }
    fn check(&self, registry: &ProviderRegistrations) -> Result<Value, Error> {
        let dir = crate::resources::agent_dir()?;
        let provider = match &self.model {
            Some(model) => {
                let (all, authorized) = catalog::enumerate(false, registry)?;
                crate::model_scope::cli_model(
                    &all,
                    &authorized,
                    self.provider.as_deref(),
                    model,
                    None,
                )?
                .provider
            }
            None => self.provider.clone().expect("validated provider"),
        };
        let (config, _) = registry.config(&dir)?;
        let custom = &config["providers"][&*provider];
        let state =
            |reason: &str| object! {status:"not_ready",provider:provider.as_str(),reason:reason};
        if registry.has_config_error() {
            return Ok(
                object! {status:"invalid",provider:provider.as_str(),reason:"invalid_state"},
            );
        }
        if catalog::env_name(&provider).is_none() && !custom.is_object() {
            return Ok(state("provider_not_found"));
        }
        // `--no-refresh` mirrors the read-only store: it is strict about the
        // file contents instead of treating an empty file as an empty store.
        let mut auth = if self.refresh {
            crate::resources::read_auth_config(&dir, &Default::default())?
        } else {
            crate::resources::config(&dir, "auth.json")?
        };
        crate::resources::drop_retired_logins(&mut auth);
        if !self.refresh && !valid_read_only_auth(&auth) {
            return Ok(
                object! {status:"invalid",provider:provider.as_str(),reason:"invalid_state"},
            );
        }
        let record = &auth[provider.as_str()];
        if self.refresh
            && record["type"] == "api_key"
            && record.has_key("key")
            && !record["key"].is_string()
        {
            return Ok(
                object! {status:"invalid",provider:provider.as_str(),reason:"invalid_state"},
            );
        }
        let has = catalog::has_credentials(&provider, custom, record, self.refresh);
        if !has {
            return Ok(state("credentials_not_configured"));
        }
        let mut output = object! {status:"ready",provider:provider.as_str(),authType:if record["type"]=="oauth" {"oauth"} else {"api_key"}};
        let written = if record["type"] == "api_key" { &record["key"] } else { &custom["apiKey"] };
        if output["authType"] == "api_key"
            && let Some(warning) = written.as_str().and_then(crate::connection::forgotten_dollar)
        {
            output["warning"] = warning.into();
        }
        if self.credentials || self.refresh {
            // Pi's read-only credential store returns command references as written.
            let command = record["key"].as_str().filter(|key| key.starts_with('!'));
            let value: Option<Value> = if !self.refresh
                && record["type"] == "api_key"
                && command.is_some()
            {
                command.map(Value::from)
            } else if self.refresh
                && record["type"] == "oauth"
                && !valid_read_only_oauth(record)
                && !crate::extensions::oauth::expires_soon(record, self.validity)
            {
                crate::extensions::oauth::js_truthy(&record["access"])
                    .then(|| record["access"].clone())
            } else {
                crate::connection::stored_token(
                    &provider,
                    registry,
                    self.refresh
                        .then(|| crate::extensions::oauth::Validity::new(self.validity)),
                    &Default::default(),
                )?
                .map(Value::from)
            };
            if self.credentials {
                if let Some(value) = value {
                    output["credentials"] = value;
                } else {
                    return Ok(state("credential_not_available"));
                }
            }
        }
        Ok(output)
    }

    fn print(&self, registry: &ProviderRegistrations) -> Result<String, Error> {
        let dir = crate::resources::agent_dir()?;
        let (models, authenticated) =
            catalog::enumerate(false, registry).map_err(|_| "Failed to resolve credential")?;
        let (config, _) = registry
            .config(&dir)
            .map_err(|_| "Failed to resolve credential")?;
        let cancel =
            crate::provider::Cancellation::with_timeout(std::time::Duration::from_secs(15));
        let mut records = crate::resources::read_auth_config(&dir, &cancel)
            .map_err(|_| "Failed to resolve credential")?;
        crate::resources::drop_retired_logins(&mut records);
        // Listing credentials reads `.type` from every record; a `null` entry
        // makes the JavaScript store throw before any credential is resolved.
        if records.entries().any(|(_, record)| record.is_null()) {
            return Err("Failed to resolve credential".into());
        }
        let providers = if let Some(provider) = &self.provider {
            if catalog::env_name(provider).is_none()
                && !config["providers"][provider.as_str()].is_object()
            {
                return Err(format!(
                    "Unknown provider \"{provider}\". Use --list-models to see available providers."
                )
                .into());
            }
            if let Some(model) = &self.model {
                crate::model_scope::cli_model(
                    &models,
                    &authenticated,
                    Some(provider),
                    model,
                    None,
                )?;
            }
            vec![provider.clone()]
        } else {
            let input = self.model.as_deref().expect("validated model");
            let mut candidates: Vec<_> = records
                .entries()
                .filter_map(|(provider, record)| {
                    matches!(record["type"].as_str(), Some("api_key" | "oauth")).then_some(provider)
                })
                .filter(|provider| {
                    crate::model_scope::cli_model(
                        &models,
                        &authenticated,
                        Some(provider),
                        input,
                        None,
                    )
                    .is_ok_and(|model| model.fallback_template.is_none())
                })
                .map(str::to_owned)
                .collect();
            candidates.sort();
            if candidates.is_empty() {
                return Err(format!(
                    "Model \"{input}\" not found. Use --list-models to see available models."
                )
                .into());
            }
            candidates
        };
        let mut credentials = Vec::new();
        for p in providers {
            let oauth = records[p.as_str()]["type"] == "oauth";
            if (self.kind == Kind::Bearer) != oauth {
                if self.provider.is_some() {
                    let reason = if oauth {
                        "is configured with OAuth, not an API key"
                    } else {
                        "is not configured with an OAuth bearer token"
                    };
                    return Err(format!("Provider \"{p}\" {reason}").into());
                }
                continue;
            }
            if let Some(value) = crate::connection::stored_token(
                &p,
                registry,
                Some(crate::extensions::oauth::Validity::require(self.validity)),
                &cancel,
            )
            .map_err(|_| "Failed to resolve credential")?
            {
                credentials.push((p, value));
            }
        }
        match credentials.len() {
            1 => Ok(credentials.remove(0).1),
            0 => Err(format!(
                "No usable {} is configured",
                if self.kind == Kind::Key {
                    "API key"
                } else {
                    "OAuth bearer token"
                }
            )
            .into()),
            _ => Err(format!(
                "Multiple configured providers matched ({}). Specify --provider.",
                credentials
                    .iter()
                    .map(|(p, _)| p.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
            .into()),
        }
    }
}

/// Serialize auth output with JavaScript's number spelling. `json::dump`
/// uses plain decimal notation for values such as 1e21 and 1e-7, which Pi
/// writes as `1e+21` and `1e-7`.
fn js_dump(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Boolean(value) => value.to_string(),
        Value::Object(_) => format!(
            "{{{}}}",
            value
                .entries()
                .map(|(key, value)| format!("{}:{}", Value::from(key).dump(), js_dump(value)))
                .collect::<Vec<_>>()
                .join(",")
        ),
        Value::Array(_) => format!(
            "[{}]",
            value
                .members()
                .map(js_dump)
                .collect::<Vec<_>>()
                .join(",")
        ),
        _ => {
            if let Some(text) = value.as_str() {
                return Value::from(text).dump();
            }
            value
                .as_f64()
                .map(crate::extensions::oauth::js_json_number)
                .unwrap_or_else(|| "null".to_owned())
        }
    }
}

fn valid_read_only_oauth(record: &Value) -> bool {
    record["access"].is_string()
        && record["refresh"].is_string()
        && record["expires"].as_f64().is_some_and(f64::is_finite)
}

fn valid_read_only_auth(auth: &Value) -> bool {
    auth.is_object()
        && auth
            .entries()
            .all(|(_, record)| match record["type"].as_str() {
                Some("api_key") => {
                    (!record.has_key("key") || record["key"].is_string())
                        && (!record.has_key("env")
                            || (record["env"].is_object()
                                && record["env"].entries().all(|(_, value)| value.is_string())))
                }
                Some("oauth") => {
                    record["access"].is_string()
                        && record["refresh"].is_string()
                        && record["expires"].as_f64().is_some_and(f64::is_finite)
                }
                _ => false,
            })
}

pub(crate) fn run(args: Vec<String>) -> Result<ExitCode, Error> {
    if args.is_empty()
        || args[0] == "help"
        || args.iter().any(|a| matches!(a.as_str(), "--help" | "-h"))
    {
        println!("{HELP}");
        return Ok(ExitCode::SUCCESS);
    }
    let options = match Options::parse(&args[0], &args[1..]) {
        Ok(opts) => opts,
        Err(e) => {
            if e.downcast_ref::<UsageError>()
                .is_some_and(|error| !error.show_prefix)
            {
                eprintln!("{e}");
            } else {
                eprintln!("Error: {e}");
            }
            return Ok(ExitCode::from(
                if args[0] == "check" && !e.is::<UsageError>() {
                    2
                } else {
                    1
                },
            ));
        }
    };
    if options.kind != Kind::Check || options.refresh {
        crate::resources::initialize_auth_storage();
    }
    let registry = ProviderRegistrations::default();
    if options.kind != Kind::Check {
        match options.print(&registry) {
            Ok(value) => println!("{value}"),
            Err(e) => {
                eprintln!("Error: {e}");
                return Ok(ExitCode::FAILURE);
            }
        }
        return Ok(ExitCode::SUCCESS);
    }
    let result = options.check(&registry).unwrap_or_else(|_| {
        let requested = options
            .provider
            .as_deref()
            .or(options.model.as_deref())
            .expect("validated auth selector");
        object! {status:"invalid", provider:requested, reason:"invalid_state"}
    });
    if options.json {
        println!("{}", js_dump(&result));
    } else {
        println!(
            "{}",
            result["credentials"]
                .as_str()
                .unwrap_or_else(|| result["status"].as_str().unwrap())
        );
        if let Some(warning) = result["warning"].as_str() {
            eprintln!("Warning: {warning}");
        }
    }
    Ok(ExitCode::from(match result["status"].as_str() {
        Some("ready") => 0,
        Some("not_ready") => 1,
        _ => 2,
    }))
}
