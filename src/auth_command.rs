//! Noninteractive auth checks and credential printing for integrations.
use crate::{
    Error,
    catalog::{self, ProviderRegistrations},
};
use json::{JsonValue as Value, object};
use std::process::ExitCode;

const HELP: &str = "Usage:
  pi-port auth print-api-key [--provider <provider>] [--model <model>]
  pi-port auth print-bearer-token [--provider <provider>] [--model <model>] [--min-expiry <duration>]
  pi-port auth check [--provider <provider>] [--model <model>] [--json] [--credentials] [--no-refresh]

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
    let unit = match &text[end..] {
        "ms" => 1,
        "s" => 1000,
        "m" => 60_000,
        "h" => 3_600_000,
        _ => return None,
    };
    text[..end].parse::<u64>().ok()?.checked_mul(unit)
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
            _ => return Err(format!("Unknown auth command \"{name}\". Use \"pi-port auth print-api-key\", \"pi-port auth print-bearer-token\", or \"pi-port auth check\".").into()),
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
        let parsed = pi_port::parse_args(rest);
        if let Some(option) = parsed.flag_order.first() {
            let suffix = match kind {
                Kind::Check => " [--json] [--credentials] [--no-refresh]",
                Kind::Key => " [--model <model>]",
                Kind::Bearer => " [--model <model>] [--min-expiry <duration>]",
            };
            return Err(UsageError {
                message: format!("Unknown option --{option} for \"auth {name}\".\nUse \"pi-port --help\" or \"pi-port auth {name} --provider <provider>{suffix}\"."),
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
        let auth = crate::resources::config(&dir, "auth.json")?;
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
        if !catalog::has_credentials(&provider, custom, record) {
            return Ok(state("credentials_not_configured"));
        }
        let mut output = object! {status:"ready",provider:provider.as_str(),authType:if record["type"]=="oauth" {"oauth"} else {"api_key"}};
        if self.credentials || self.refresh {
            // Pi's read-only credential store returns command references as written.
            let command = record["key"].as_str().filter(|key| key.starts_with('!'));
            let value = if !self.refresh && record["type"] == "api_key" && command.is_some() {
                command.map(str::to_owned)
            } else if self.refresh
                && record["type"] == "oauth"
                && record["access"].is_string()
                && !valid_read_only_oauth(record)
                && oauth_expiry_is_not_due(record, self.validity)
            {
                record["access"].as_str().map(str::to_owned)
            } else {
                crate::connection::stored_token(
                    &provider,
                    registry,
                    self.refresh.then_some(self.validity),
                    &Default::default(),
                )?
            };
            if self.credentials {
                if let Some(value) = value {
                    output["credentials"] = value.into();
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
        let records = crate::resources::config(&dir, "auth.json")
            .map_err(|_| "Failed to resolve credential")?;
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
        let cancel =
            crate::provider::Cancellation::with_timeout(std::time::Duration::from_secs(15));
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
            if let Some(value) =
                crate::connection::stored_token(&p, registry, Some(self.validity), &cancel)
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

fn valid_read_only_oauth(record: &Value) -> bool {
    record["access"].is_string()
        && record["refresh"].is_string()
        && record["expires"].as_f64().is_some_and(f64::is_finite)
}

// JavaScript's comparison converts malformed stored expiry values to numbers.
// Non-numeric values become NaN, which does not trigger a refresh.
fn js_array_element(value: &Value) -> String {
    if value.is_null() {
        String::new()
    } else if value.is_array() {
        value
            .members()
            .map(js_array_element)
            .collect::<Vec<_>>()
            .join(",")
    } else if value.is_object() {
        "[object Object]".to_owned()
    } else if let Some(text) = value.as_str() {
        text.to_owned()
    } else {
        value.to_string()
    }
}

fn js_number_text(text: &str) -> f64 {
    let text = text.trim_matches(pi_port::ecmascript_whitespace);
    if text.is_empty() {
        return 0.0;
    }
    for (prefix, radix) in [
        ("0x", 16),
        ("0X", 16),
        ("0b", 2),
        ("0B", 2),
        ("0o", 8),
        ("0O", 8),
    ] {
        if let Some(digits) = text.strip_prefix(prefix) {
            return u64::from_str_radix(digits, radix).map_or(f64::NAN, |value| value as f64);
        }
    }
    text.parse().unwrap_or(f64::NAN)
}

fn oauth_expiry_is_not_due(record: &Value, minimum_validity: u64) -> bool {
    let expiry = &record["expires"];
    let number = if !record.has_key("expires") || expiry.is_object() {
        f64::NAN
    } else if expiry.is_array() {
        js_number_text(&js_array_element(expiry))
    } else if expiry.is_null() || expiry == false {
        0.0
    } else if expiry == true {
        1.0
    } else if let Some(text) = expiry.as_str() {
        js_number_text(text)
    } else {
        expiry.as_f64().unwrap_or(f64::NAN)
    };
    number.is_nan()
        || number > crate::session::millis().saturating_add(minimum_validity.max(300_000)) as f64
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
        println!("{}", result.dump());
    } else {
        println!(
            "{}",
            result["credentials"]
                .as_str()
                .unwrap_or_else(|| result["status"].as_str().unwrap())
        );
    }
    Ok(ExitCode::from(match result["status"].as_str() {
        Some("ready") => 0,
        Some("not_ready") => 1,
        _ => 2,
    }))
}
