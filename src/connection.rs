//! Resolve provider configuration from the agent directory and session defaults.
use crate::Error;
use json::{JsonValue as Value, object};
use std::{
    collections::BTreeMap,
    env,
    io::Read,
    process::{Command, Stdio},
    sync::{LazyLock, Mutex},
    thread,
    time::{Duration, Instant},
};

pub(super) fn user_agent() -> &'static str {
    static AGENT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| {
        let platform = match std::env::consts::OS {
            "macos" => "darwin",
            "windows" => "win32",
            other => other,
        };
        let arch = match std::env::consts::ARCH {
            "x86_64" => "x64",
            "x86" => "ia32",
            "aarch64" => "arm64",
            other => other,
        };
        #[cfg(unix)]
        let release = rustix::system::uname().release().to_string_lossy().into_owned();
        #[cfg(windows)]
        let release = std::env::var_os("SystemRoot")
            .and_then(|dir| std::process::Command::new(std::path::PathBuf::from(dir).join("System32/cmd.exe"))
                .args(["/d", "/c", "ver"]).output().ok())
            .and_then(|output| {
                String::from_utf8_lossy(&output.stdout)
                    .split(|c: char| !c.is_ascii_digit() && c != '.')
                    .find(|part| part.split('.').count() >= 3)
                    .map(|part| part.split('.').take(3).collect::<Vec<_>>().join("."))
            })
            .unwrap_or_default();
        format!("pi ({platform} {release}; {arch})")
    })
}

fn command_value(script: &str, timeout: Duration) -> Result<String, Error> {
    #[cfg(unix)]
    let command = {
        let mut command = crate::process_env::command("/bin/sh");
        command.args(["-c", script]);
        command
    };
    #[cfg(not(unix))]
    let command = {
        let mut command = crate::process_env::command("cmd");
        command.args(["/D", "/C", script]);
        command
    };
    bounded_command(command, timeout)
}

pub(crate) fn bounded_command(mut command: Command, timeout: Duration) -> Result<String, Error> {
    const MAX_BYTES: u64 = 1024 * 1024;
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    // Listed while it runs: a thread that is still waiting for it when Typo exits does not
    // keep it alive, the exit ends its process group.
    let mut child = crate::proc::spawn_listed(command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()))?;
    let stdout = child.stdout.take().expect("piped credential output");
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes)
    });
    let deadline = Instant::now() + timeout;
    loop {
        if reader.is_finished()
            && let Some(status) = crate::proc::try_reap(&mut child)?
        {
            let bytes = reader
                .join()
                .map_err(|_| "Provider credential command failed")??;
            let value = String::from_utf8_lossy(&bytes);
            if !status.success() || bytes.len() > MAX_BYTES as usize || value.trim().is_empty() {
                return Err("Provider credential command failed".into());
            }
            return Ok(value.trim().to_owned());
        }
        if Instant::now() >= deadline {
            #[cfg(unix)]
            {
                use rustix::process::{Pid, Signal, kill_process_group};
                let _ = kill_process_group(Pid::from_child(&child), Signal::KILL);
            }
            let _ = child.kill();
            crate::proc::reap(&mut child)?;
            return Err("Provider credential command timed out".into());
        }
        thread::sleep(Duration::from_millis(5));
    }
}

pub(crate) fn resolve_value(spec: &str, vars: &Value, stored: bool) -> Result<String, Error> {
    if let Some(command) = spec.strip_prefix('!') {
        if !stored {
            return command_value(command, Duration::from_secs(10));
        }
        type CommandResults = BTreeMap<String, Result<String, String>>;
        static RESULTS: LazyLock<Mutex<CommandResults>> = LazyLock::new(Default::default);
        let mut results = RESULTS.lock().expect("credential command cache");
        return results
            .entry(command.to_owned())
            .or_insert_with(|| {
                command_value(command, Duration::from_secs(10)).map_err(|e| e.to_string())
            })
            .clone()
            .map_err(Into::into);
    }
    expand_environment(spec, vars)
}

pub fn configured(spec: &str, vars: &Value) -> bool {
    spec.starts_with('!') || expand_environment(spec, vars).is_ok()
}

pub(crate) fn config_env_names(spec: &str) -> Vec<String> {
    let identifier_start = |b: u8| b.is_ascii_alphabetic() || b == b'_';
    let identifier_char = |b: u8| identifier_start(b) || b.is_ascii_digit();
    let bytes = spec.as_bytes();
    let mut names = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'$' {
            index += 1;
            continue;
        }
        let Some(&next) = bytes.get(index + 1) else {
            break;
        };
        if next == b'$' || next == b'!' {
            index += 2;
            continue;
        }
        if next == b'{' {
            let Some(offset) = spec[index + 2..].find('}') else {
                index += 1;
                continue;
            };
            let end = index + 2 + offset;
            let name = &spec[index + 2..end];
            if name.bytes().next().is_some_and(identifier_start)
                && name.bytes().all(identifier_char)
                && !names.iter().any(|existing| existing == name)
            {
                names.push(name.to_owned());
            }
            index = end + 1;
            continue;
        }
        if identifier_start(next) {
            let start = index + 1;
            let mut end = start;
            while end < bytes.len() && identifier_char(bytes[end]) {
                end += 1;
            }
            let name = &spec[start..end];
            if !names.iter().any(|existing| existing == name) {
                names.push(name.to_owned());
            }
            index = end;
            continue;
        }
        index += 1;
    }
    names
}

pub(crate) const LOOKS_LIKE_A_NAME: &str = " looks like a variable name";

/// A key that is really a variable's name with its `$` forgotten, in words. Only a name
/// that is set, or that ends like one, counts, so no real key is ever repeated.
pub(crate) fn forgotten_dollar(key: &str) -> Option<String> {
    let named = key.starts_with(|c: char| c.is_ascii_uppercase())
        && key.contains('_')
        && key.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
    let known = || {
        ["_KEY", "_TOKEN", "_SECRET"].iter().any(|end| key.ends_with(end))
            || environment_value(&Value::Null, key).is_some()
    };
    (named && known()).then(|| format!("The API key{LOOKS_LIKE_A_NAME}. Did you mean ${key}?"))
}

pub(crate) fn missing_env_names(spec: &str, vars: &Value) -> Vec<String> {
    config_env_names(spec)
        .into_iter()
        .filter(|name| environment_value(vars, name).is_none())
        .collect()
}

pub(crate) fn resolve_described(
    spec: &str,
    vars: &Value,
    stored: bool,
    description: &str,
) -> Result<String, Error> {
    match resolve_value(spec, vars, stored) {
        Ok(value) => Ok(value),
        Err(error) => {
            if let Some(command) = spec.strip_prefix('!') {
                return Err(format!(
                    "Failed to resolve {description} from shell command: {command}"
                )
                .into());
            }
            let missing = missing_env_names(spec, vars);
            if !missing.is_empty() {
                return Err(missing_environment(description, &missing));
            }
            Err(error)
        }
    }
}

pub(crate) fn missing_environment(description: &str, names: &[String]) -> Error {
    let source = if names.len() == 1 { "variable" } else { "variables" };
    format!("Failed to resolve {description} from environment {source}: {}", names.join(", ")).into()
}

/// `env?.[name] || process.env[name]`, including JavaScript string coercion
/// for truthy non-string values in a credential's `env` map.
fn environment_value(vars: &Value, name: &str) -> Option<String> {
    let stored = &vars[name];
    if crate::extensions::oauth::js_truthy(stored) {
        return crate::extensions::oauth::js_access(stored);
    }
    // The environment wins; `typo secret` is the fallback, so `${NAME}` works without exporting it.
    env::var(name)
        .ok()
        .filter(|value| !value.is_empty())
        .or_else(|| crate::secret_command::lookup(name))
}

fn expand_environment(spec: &str, vars: &Value) -> Result<String, Error> {
    expand_environment_by(spec, |name| environment_value(vars, name))
}

pub(crate) fn expand_environment_by(
    spec: &str,
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<String, Error> {
    let identifier_start = |b: u8| b.is_ascii_alphabetic() || b == b'_';
    let identifier_char = |b: u8| identifier_start(b) || b.is_ascii_digit();
    let mut value = String::with_capacity(spec.len());
    let mut rest = spec;
    while let Some((before, after)) = rest.split_once('$') {
        value.push_str(before);
        rest = after;
        let name = match after.as_bytes().first() {
            Some(b'$' | b'!') => {
                value.push(char::from(after.as_bytes()[0]));
                rest = &after[1..];
                continue;
            }
            Some(b'{') if after.contains('}') => {
                let (name, next) = after[1..].split_once('}').unwrap();
                rest = next;
                if !name.bytes().next().is_some_and(identifier_start)
                    || !name.bytes().all(identifier_char)
                {
                    value.push('$');
                    value.push_str(&after[..after.len() - next.len()]);
                    continue;
                }
                name
            }
            Some(&first) if identifier_start(first) => {
                let len = after.bytes().take_while(|&b| identifier_char(b)).count();
                let (name, next) = after.split_at(len);
                rest = next;
                name
            }
            _ => {
                value.push('$');
                continue;
            }
        };
        let resolved = lookup(name)
            .ok_or_else(|| format!("Missing environment variable {name}"))?;
        value.push_str(&resolved);
    }
    value.push_str(rest);
    Ok(value)
}

#[derive(Clone, Copy)]
enum KeySource {
    Literal,
    FreePiAccount,
    Connected,
    BearerHeader,
    HeaderOnly,
    ProviderConfig,
}

/// How a provider's `auth.json` record behaves during credential resolution.
///
/// The name is taken from the JavaScript credential store: a stored value that
/// is truthy owns the provider even when it is not a recognized credential, so
/// ambient environment credentials must not be consulted for it. Falsy JSON
/// values (`null`, `false`, `0`, `""`) behave exactly like no record at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StoredKind {
    Absent,
    ApiKey,
    OAuth,
    Unusable,
}

/// Shown wherever a Claude subscription sign-in or token is asked for or found.
pub(crate) const CLAUDE_SUBSCRIPTION_HELP: &str = "Claude subscriptions work through Claude Code. Install it, run `claude auth login` in a terminal, then choose a Claude Code model with /model. For an Anthropic API key, use /login anthropic.";

/// A Claude subscription access token, which Typo never sends.
pub(crate) fn is_claude_subscription_token(token: &str) -> bool {
    token.contains("sk-ant-oat")
}

fn refuse_claude_subscription(key: &str, headers: &Value) -> Result<(), Error> {
    if is_claude_subscription_token(key)
        || headers.entries().any(|(_, v)| v.as_str().is_some_and(is_claude_subscription_token))
    {
        return Err(CLAUDE_SUBSCRIPTION_HELP.into());
    }
    Ok(())
}

/// A Claude subscription sign-in saved by an earlier Typo or by Pi. It stays on
/// disk for `/logout`, and counts as no credential everywhere else.
pub(crate) fn is_retired_claude_login(record: &Value) -> bool {
    record["type"] == "oauth" && record["access"].as_str().is_some_and(is_claude_subscription_token)
}

pub(crate) fn stored_kind(stored: &Value) -> StoredKind {
    let truthy = match stored {
        Value::Null => false,
        Value::Boolean(value) => *value,
        Value::Short(value) => !value.is_empty(),
        Value::Number(value) => !value.is_zero(),
        Value::String(value) => !value.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    };
    if !truthy || is_retired_claude_login(stored) {
        return StoredKind::Absent;
    }
    if stored.has_key("freepiIssuer")
        && !stored["freepiIssuer"].as_str().is_some_and(crate::freepi::is_freepi_url)
    {
        return StoredKind::Unusable;
    }
    match stored["type"].as_str() {
        Some("api_key") => StoredKind::ApiKey,
        Some("oauth") => StoredKind::OAuth,
        _ => StoredKind::Unusable,
    }
}

/// The extra keys an `api_key` record holds in `moreKeys`, resolved like `key` and with the
/// same `env`. Left out: empty, unresolvable and repeated ones, the main key, and Claude
/// subscription tokens. Records that must use exactly one credential have none. A TIMP
/// record carries no mark of its own, so a caller must not ask for one.
pub(crate) fn extra_keys(stored: &Value) -> Vec<String> {
    if stored_kind(stored) != StoredKind::ApiKey
        || stored["freepiByo"] == true
        || stored.has_key("freepiIssuer")
        || stored["env"].has_key("LLAMA_BASE_URL")
        // Without extra keys there is nothing to compare the main one with: a `!command`
        // key is not run for nothing, as when `/provider` lists the providers.
        || !stored["moreKeys"].members().any(|spec| spec.as_str().is_some_and(|spec| !spec.is_empty()))
    {
        return Vec::new();
    }
    let resolve = |spec: &str| {
        resolve_value(spec, &stored["env"], true)
            .ok()
            .filter(|key| !key.is_empty() && !key.contains(['\r', '\n', '\0']) && !is_claude_subscription_token(key))
    };
    let main = stored["key"].as_str().and_then(resolve);
    let mut keys: Vec<String> = Vec::new();
    for spec in stored["moreKeys"].members().filter_map(Value::as_str).filter(|spec| !spec.is_empty()) {
        if let Some(key) = resolve(spec)
            && main.as_ref() != Some(&key)
            && !keys.contains(&key)
        {
            keys.push(key);
        }
    }
    keys
}

/// How many keys are saved for this provider, whether or not each one resolves right now.
pub(crate) fn key_count(stored: &Value) -> usize {
    if stored["type"] != "api_key" || !stored["key"].is_string() {
        return 0;
    }
    1 + stored["moreKeys"].members().count()
}

/// A replaced main key keeps the extra ones.
pub(crate) fn keep_extra_keys(previous: &Value, next: &mut Value) {
    if previous.has_key("moreKeys") && key_count(previous) > 0 && key_count(next) > 0 && next["freepiByo"] != true {
        next["moreKeys"] = previous["moreKeys"].clone();
    }
}

/// Ambient API keys come from the process environment. A credential's `env`
/// map is only used while resolving that credential's own `key` template.
fn ambient_key(provider: &str, descriptor: &Value) -> String {
    (if descriptor["oauth"] == "radius" {
        Some("RADIUS_API_KEY".into())
    } else {
        crate::catalog::env_name(provider)
    })
    .and_then(|name| env::var(name).ok().filter(|value| !value.is_empty()))
    .unwrap_or_default()
}

// FreePi credentials belong to the configured service. A model override
// or a provider route must not silently change the receiving origin.
fn check_freepi_origin(provider: &str, url: &str) -> Result<(), Error> {
    if crate::freepi::is_freepi_provider(provider) && !crate::freepi::is_freepi_url(url) {
        return Err("The FreePi endpoint must match the configured FreePi origin".into());
    }
    Ok(())
}

/// A key saved with /connect stays with its own native adapter. Provider
/// overrides, extensions and MCP transports otherwise share the auth store.
fn check_connected_origin(provider: &str, api: &str, endpoint: &str, additional: &str) -> Result<(), Error> {
    let (official, adapter_ok) = match provider {
        "openai" => ("https://api.openai.com", api == "openai-responses"),
        "anthropic" => ("https://api.anthropic.com", api == "anthropic-messages"),
        "opencode" | "opencode-go" => (
            "https://opencode.ai",
            matches!(api, "anthropic-messages" | "openai-completions" | "openai-responses")
                || provider == "opencode" && api == "google-generative-ai",
        ),
        "openrouter" => ("https://openrouter.ai", matches!(api, "anthropic-messages" | "openai-completions")),
        _ => return Err("Unsupported provider for a connected key".into()),
    };
    let url = url::Url::parse(endpoint).map_err(|_| "Invalid endpoint for a connected key")?;
    let origin = url.origin().ascii_serialization();
    if !adapter_ok || !url.username().is_empty() || url.password().is_some()
        || !matches!(url.scheme(), "http" | "https")
        || origin != official && !additional.split(',').any(|entry| entry.trim() == origin)
    {
        return Err(format!("The connected {provider} key requires its native adapter and {official}. Check models.json.").into());
    }
    Ok(())
}

fn key_spec(
    provider: &str,
    supplied: Option<&str>,
    descriptor: &Value,
    stored: &Value,
) -> Result<(String, KeySource), Error> {
    if let Some(key) = supplied {
        return Ok((key.into(), KeySource::Literal));
    }
    if crate::freepi::is_freepi_provider(provider) {
        if let Some(url) = descriptor["baseUrl"].as_str() {
            check_freepi_origin(provider, url)?;
        }
        if let Ok(dir) = crate::resources::agent_dir() {
            if let Some(cred) =
                crate::freepi::credentials::load_credential(&dir, &crate::freepi::base_url())
            {
                return Ok((cred.token, KeySource::FreePiAccount));
            }
            if crate::freepi::credentials::is_account_mirror(&dir, stored) {
                return Err("The FreePi sign-in does not match this endpoint. Run /login free-pi.".into());
            }
        }
    }
    if provider == crate::timp::ID {
        let key = crate::timp::token_or_local(stored["key"].as_str().map(str::to_owned));
        return Ok((key, KeySource::Literal));
    }
    if provider == crate::llama::ID
        && descriptor["llamaRouter"] == true
        && !descriptor["apiKey"].is_string()
    {
        return Ok((
            crate::llama::Client::with_stored_key(stored)?
                .map(|client| client.inference_key().to_owned())
                .unwrap_or_default(),
            KeySource::Literal,
        ));
    }
    match stored_kind(stored) {
        StoredKind::Unusable => return Ok((String::new(), KeySource::Literal)),
        StoredKind::ApiKey => {
            if stored["freepiByo"] == true {
                // Never evaluate command or environment substitutions for /connect.
                let key = stored["key"].as_str().filter(|s| !s.is_empty() && !s.contains(['\r', '\n', '\0']))
                    .ok_or("Invalid connected API key")?;
                return Ok((key.to_owned(), KeySource::Connected));
            }
            if stored.has_key("key") && !stored["key"].is_string() {
                return Err("Invalid stored API key".into());
            }
            if let Some(key) = stored["key"].as_str().filter(|s| !s.is_empty())
                && let Ok(value) = resolve_value(key, &stored["env"], true)
                && !value.is_empty()
            {
                return Ok((value, KeySource::Literal));
            }
            // A stored credential owns the provider, but its provider api-key
            // resolver still falls back to the provider's ambient environment
            // when the stored key is missing or cannot be resolved. models.json
            // `apiKey` is only consulted when nothing is stored.
            if (provider == "amazon-bedrock" || descriptor["api"] == "bedrock-converse-stream")
                && let Some(token) = crate::bedrock::env_value(&stored["env"], "AWS_BEARER_TOKEN_BEDROCK")
            {
                return Ok((token, KeySource::Literal));
            }
            let ambient = ambient_key(provider, descriptor);
            if !ambient.is_empty() {
                return Ok((ambient, KeySource::Literal));
            }
            if crate::catalog::provider(provider).is_none()
                && descriptor["api"] != "bedrock-converse-stream"
                && descriptor["oauth"] != "radius"
            {
                return Err("Missing stored API key".into());
            }
            return Ok((String::new(), KeySource::Literal));
        }
        _ => {}
    }
    if let Some(key) = descriptor["apiKey"].as_str() {
        return Ok((key.into(), KeySource::ProviderConfig));
    }
    if (provider == "amazon-bedrock" || descriptor["api"] == "bedrock-converse-stream")
        && let Some(token) = crate::bedrock::env_value(&stored["env"], "AWS_BEARER_TOKEN_BEDROCK")
    {
        return Ok((token, KeySource::Literal));
    }
    if provider == "anthropic"
        && let Some(token) = anthropic_bearer(stored)
    {
        return Ok((token, KeySource::BearerHeader));
    }
    Ok((ambient_key(provider, descriptor), KeySource::Literal))
}

pub(crate) fn stored_token(
    provider: &str,
    registry: &crate::catalog::ProviderRegistrations,
    min_validity: Option<crate::extensions::oauth::Validity>,
    cancel: &crate::provider::Cancellation,
) -> Result<Option<String>, Error> {
    if let Some(key) = registry.api_key(provider) {
        return Ok(Some(key.to_owned()));
    }
    let dir = crate::resources::agent_dir()?;
    let auth = crate::resources::auth_config(&dir)?;
    let stored = &auth[provider];
    let (mut descriptor, registered) = registry.describe_provider(&dir, provider)?;
    if stored["freepiByo"] == true {
        return Ok(None);
    }
    if provider == crate::llama::ID && registry.llama && !registered {
        descriptor["llamaRouter"] = true.into();
    }
    match stored_kind(stored) {
        StoredKind::OAuth => {
            if let Some(validity) = min_validity {
                if !crate::extensions::oauth::supported(provider, &descriptor) {
                    return Ok(None);
                }
                return crate::extensions::oauth::token_with_validity(
                    provider, registry, &dir, cancel, validity, None,
                );
            }
            Ok(crate::extensions::oauth::js_access(&stored["access"]))
        }
        StoredKind::Unusable => Ok(None),
        StoredKind::Absent | StoredKind::ApiKey => {
            let (spec, source) = key_spec(provider, None, &descriptor, stored)?;
            let token = source.resolve(&spec, &stored["env"])?;
            Ok((!token.is_empty()).then_some(token))
        }
    }
}

pub(crate) fn anthropic_bearer(stored: &Value) -> Option<String> {
    stored["env"]["ANTHROPIC_AUTH_TOKEN"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| env::var("ANTHROPIC_AUTH_TOKEN").ok())
        .filter(|token| !token.is_empty())
}

fn sdk_auth_header(api: &str, headers: &Value) -> bool {
    if !matches!(
        api,
        "anthropic-messages" | "openai-completions" | "openai-responses"
    ) {
        return false;
    }
    headers.entries().any(|(name, value)| {
        value.as_str().is_some_and(|v| !v.trim().is_empty())
            && (name.eq_ignore_ascii_case("authorization")
                || name.eq_ignore_ascii_case("cf-aig-authorization")
                || (api == "anthropic-messages" && name.eq_ignore_ascii_case("x-api-key")))
    })
}

impl KeySource {
    fn resolve(self, key: &str, _credential_env: &Value) -> Result<String, Error> {
        match self {
            Self::FreePiAccount => {
                if !crate::freepi::credential_current(&crate::freepi::base_url(), key) {
                    return Err("The FreePi account changed. Reconnect the model before sending.".into());
                }
                Ok(key.to_owned())
            }
            Self::Literal | Self::Connected | Self::BearerHeader | Self::HeaderOnly => Ok(key.to_owned()),
            Self::ProviderConfig => resolve_value(key, &Value::Null, false),
        }
    }
}

/// MCP asks for the current credential by provider, independently of the selected model.
pub(crate) fn provider_key(
    provider: &str,
    registrations: &crate::catalog::ProviderRegistrations,
) -> Result<Option<String>, Error> {
    let dir = crate::resources::agent_dir()?;
    let (models, _) = registrations.config(&dir)?;
    let descriptor = &models["providers"][provider];
    if crate::catalog::provider(provider).is_none() && !descriptor.is_object() {
        return Ok(None);
    }
    let auth = crate::resources::auth_config(&dir)?;
    let stored = &auth[provider];
    if stored_kind(stored) == StoredKind::Unusable {
        return Ok(None);
    }
    if stored_kind(stored) == StoredKind::OAuth
        && crate::extensions::oauth::supported(provider, descriptor)
    {
        return Ok(Some(crate::extensions::oauth::token(
            provider,
            registrations,
            &dir,
            &Default::default(),
        )?));
    }
    let (key, source) = key_spec(provider, None, descriptor, stored)?;
    if matches!(source, KeySource::BearerHeader | KeySource::Connected) {
        return Ok(None);
    }
    let resolved = source.resolve(&key, &stored["env"])?;
    Ok((!resolved.is_empty() && !is_claude_subscription_token(&resolved)).then_some(resolved))
}

/// Explicit Anthropic thinking directive derived from SDK stream options.
///
/// The agent loop keeps using `Connection::thinking`; SDK calls record the
/// caller's exact contract here so unspecified and `false` stay distinct.
#[derive(Clone, Debug)]
pub(crate) enum SdkThinking {
    Omitted,
    Disabled,
    Managed { display: Value, effort: Value },
    Adaptive { display: Value, effort: Option<Value> },
    Budget { display: Value, budget_tokens: u64 },
}

#[derive(Clone)]
pub struct Connection {
    pub stream_host: Option<std::sync::Weak<crate::extensions::Host>>,
    registration: Value,
    extension: bool,
    supplied_key: bool,
    pub(crate) sdk_call: bool,
    pub(crate) operation_transport: Option<String>,
    pub(crate) sdk_has_chatgpt_token: Option<bool>,
    pub(crate) fallback_template: Option<String>,
    copilot_oauth: bool,
    copilot_enterprise: Option<String>,
    native: bool,
    oauth: Option<crate::catalog::ProviderRegistrations>,
    pub provider: String,
    pub model: String,
    pub url: String,
    pub descriptor: Value,
    pub thinking: &'static str,
    pub transport: String,
    pub(crate) http_timeouts: crate::provider::http_idle::Timeouts,
    pub(crate) websocket_connect_timeout_ms: Option<u64>,
    #[cfg(test)]
    pub(crate) websocket_cache_idle: Option<std::time::Duration>,
    pub(crate) provider_retries: crate::provider::RetrySettings,
    /// `maxRequests` of the provider: requests one key may have running at once.
    pub(crate) request_cap: Option<usize>,
    pub model_default_thinking: Option<String>,
    /// The level in use before switching to a model without thinking.
    pub(crate) kept_thinking: Option<&'static str>,
    /// The subscription accounts this request's user turn fixed (`accounts::Pins`); empty
    /// outside a turn, where the account in use now is taken.
    pub(crate) accounts: crate::accounts::Pins,
    pub global_thinking: Option<String>,
    pub thinking_budgets: Value,
    pub(crate) sdk_thinking: Option<SdkThinking>,
    pub(crate) sdk_temperature: Option<f64>,
    pub(crate) sdk_interleaved: bool,
    key: String,
    key_source: KeySource,
    auth_header: bool,
    pub(crate) credential_env: Value,
    pub(crate) operation_tool_choice: Option<Value>,
    pub(crate) operation_service_tier: Option<Value>,
    pub(crate) default_service_tier: Option<String>,
    vertex_credentials: Option<crate::vertex_auth::Credentials>,
    headers: Vec<(String, String)>,
    operation_headers: Value,
}
#[derive(Clone, Copy)]
enum ModelSource<'a> {
    Catalog,
    RegistryCall,
    Sdk(&'a Value),
}

/// `maxRequests` of one provider. A value that cannot be used is an error: ignored, it would
/// leave the provider without the limit its user asked for.
fn request_cap(setting: &Value, provider: &str) -> Result<Option<usize>, Error> {
    let wrong = || format!("Invalid maxRequests in settings.json: {setting}. Write it per provider, such as {{\"{provider}\": 20}}.");
    if setting.is_null() {
        return Ok(None);
    }
    if !setting.is_object() {
        return Err(wrong().into());
    }
    match setting.entries().find(|(name, _)| name.eq_ignore_ascii_case(provider)) {
        None => Ok(None),
        Some((_, most)) => Ok(Some(most.as_usize().filter(|most| *most > 0).ok_or_else(wrong)?)),
    }
}

impl Connection {
    /// Effective speed / service tier (`fast`, `ultrafast`, `priority`, `flex`),
    /// preferring explicit per-operation SDK `serviceTier` over the session default.
    pub(crate) fn effective_service_tier(&self) -> Option<&str> {
        self.operation_service_tier
            .as_ref()
            .and_then(Value::as_str)
            .or(self.default_service_tier.as_deref())
            .filter(|s| !s.is_empty() && !matches!(*s, "off" | "standard" | "auto" | "default"))
    }

    pub fn load(
        provider: &str,
        model: &str,
        fallback_template: Option<&str>,
        extensions: &crate::catalog::ProviderRegistrations,
    ) -> Result<Self, Error> {
        Self::load_entry(
            provider,
            model,
            None,
            fallback_template,
            extensions,
            ModelSource::Catalog,
        )
    }
    pub(crate) fn catalog_model(
        entry: &Value,
        extensions: &crate::catalog::ProviderRegistrations,
    ) -> Result<Self, Error> {
        Self::from_model(entry, extensions, ModelSource::Catalog)
    }
    pub(crate) fn registry_chat_model(
        entry: &Value,
        extensions: &crate::catalog::ProviderRegistrations,
    ) -> Result<Self, Error> {
        Self::from_model(entry, extensions, ModelSource::RegistryCall)
    }
    pub(crate) fn sdk_model(
        entry: &Value,
        providers: &crate::catalog::ProviderRegistrations,
        options: &Value,
    ) -> Result<Self, Error> {
        Self::from_model(entry, providers, ModelSource::Sdk(options))
    }
    fn from_model(
        entry: &Value,
        providers: &crate::catalog::ProviderRegistrations,
        source: ModelSource<'_>,
    ) -> Result<Self, Error> {
        Self::load_entry(
            entry["provider"].as_str().ok_or("Missing provider")?,
            entry["id"].as_str().ok_or("Missing model id")?,
            Some(entry),
            None,
            providers,
            source,
        )
    }
    fn load_entry(
        provider: &str,
        model: &str,
        catalog_entry: Option<&Value>,
        fallback_template: Option<&str>,
        extensions: &crate::catalog::ProviderRegistrations,
        source: ModelSource<'_>,
    ) -> Result<Self, Error> {
        let sdk_options = match source {
            ModelSource::Sdk(options) => Some(options),
            _ => None,
        };
        let (models, registrations, settings, auth) = if sdk_options.is_some() {
            (Value::Null, Value::Null, Value::Null, Value::Null)
        } else {
            let dir = crate::resources::agent_dir()?;
            let (models, registrations) = extensions.config(&dir)?;
            (
                models,
                registrations,
                crate::resources::runtime_settings(&dir),
                crate::resources::usable_auth_config(&dir)?,
            )
        };
        let available = &models["providers"];
        let descriptor = &available[provider];
        let source_id = fallback_template.unwrap_or(model);
        let virtual_model = extensions.virtual_model(provider, source_id);
        let built_in = crate::catalog::provider(provider);
        if built_in.is_none()
            && !descriptor.is_object()
            && (catalog_entry.is_none() || matches!(source, ModelSource::RegistryCall))
            && virtual_model.is_none()
        {
            return Err(match source {
                _ if provider == crate::claude_code::PROVIDER => crate::claude_code::NOT_INSTALLED.to_owned(),
                ModelSource::RegistryCall => format!("Unknown provider: {provider}"),
                _ => format!("Unknown provider {provider}"),
            }
            .into());
        }
        let mut entry = catalog_entry
            .cloned()
            .or(virtual_model)
            .unwrap_or_else(|| crate::catalog::resolve(provider, source_id, descriptor));
        if fallback_template.is_some() {
            entry["id"] = model.into();
            entry["name"] = model.into();
        }
        let api = entry["api"].as_str().unwrap_or("openai-completions");
        let stored = &auth[provider];
        let key = sdk_options
            .and_then(|options| {
                options["apiKey"]
                    .as_str()
                    .filter(|key| !key.trim().is_empty())
                    .or_else(|| {
                        let name = crate::catalog::env_name(provider)?;
                        options["env"][&name].as_str()
                    })
            })
            .or_else(|| extensions.api_key(provider));
        let (key_spec, key_source) = if matches!(api, "pi-virtual" | crate::claude_code::PROVIDER) {
            (String::new(), KeySource::Literal)
        } else if key.is_none()
            && sdk_options.is_some_and(|options| sdk_auth_header(api, &options["headers"]))
        {
            if api == "anthropic-messages" {
                (String::new(), KeySource::HeaderOnly)
            } else {
                // The OpenAI SDK requires a client key even when the request owns the headers.
                ("unused".into(), KeySource::Literal)
            }
        } else {
            key_spec(provider, key, descriptor, stored)?
        };
        let key_source = if key.is_none()
            && provider == "kimi-coding"
            && stored["type"] == "oauth"
            && !extensions.has_extension_oauth(provider)
        {
            KeySource::BearerHeader
        } else {
            key_source
        };
        let vertex_credentials =
            if api == "google-vertex" && key_spec.is_empty() && stored["type"] != "oauth" {
                crate::vertex_auth::Credentials::discover(&stored["env"])
            } else {
                None
            };
        let extension = registrations.has_key(provider);
        let native = registrations[provider]["native"] == true;
        let scripted = registrations[provider]["streamSimple"] == true
            && registrations[provider]["api"] == api;
        let url = if matches!(api, "pi-virtual" | crate::claude_code::PROVIDER) {
            String::new()
        } else if scripted {
            entry["baseUrl"]
                .as_str()
                .ok_or("Provider baseUrl is required")?
                .to_owned()
        } else if api == "bedrock-converse-stream" {
            crate::bedrock::auth::endpoint(entry["baseUrl"].as_str(), model, &stored["env"])?
        } else if api == "openai-codex-responses" {
            crate::codex_responses::endpoint(entry["baseUrl"].as_str())
        } else if api == "azure-openai-responses" {
            entry["baseUrl"].as_str().unwrap_or_default().to_owned()
        } else if api == "google-vertex" {
            crate::google::vertex_endpoint(
                entry["baseUrl"].as_str(),
                model,
                vertex_credentials.as_ref(),
            )?
        } else {
            let endpoint = match api {
                "openai-responses" => "/responses".to_owned(),
                "pi-messages" => "/messages".to_owned(),
                "openrouter-images" if catalog_entry.is_some() => "/chat/completions".to_owned(),
                "llama-cpp-classify" if catalog_entry.is_some() => String::new(),
                "typesafe-system-one" if catalog_entry.is_some() => "/systemone".to_owned(),
                "cloudflare-workers-ai-system-one" if catalog_entry.is_some() => "/run".to_owned(),
                "mistral-conversations" => "/v1/chat/completions".to_owned(),
                "openai-completions" => "/chat/completions".to_owned(),
                "anthropic-messages" => "/v1/messages?beta=true".to_owned(),
                "google-generative-ai" => crate::google::endpoint(model),
                _ => return Err(format!("Unsupported provider API {api}").into()),
            };
            let base = entry["baseUrl"]
                .as_str()
                .ok_or("Provider baseUrl is required")?;
            if !base.starts_with("https://") && !base.starts_with("http://") {
                return Err("Expected an HTTP(S) provider URL".into());
            }
            crate::catalog::join_endpoint(base, &endpoint)
        };
        let url = if let Some(options) = sdk_options {
            let mut url = url;
            if provider == "cloudflare-workers-ai" || provider == "cloudflare-ai-gateway" {
                for key in ["CLOUDFLARE_ACCOUNT_ID", "CLOUDFLARE_GATEWAY_ID"] {
                    if let Some(value) = options["env"][key].as_str() {
                        url = url.replace(&format!("{{{key}}}"), value);
                    }
                }
            }
            url
        } else if api != "pi-virtual"
            && let Some(route) = crate::cloudflare::Route::load(provider, &stored["env"])?
        {
            route.endpoint(&url)
        } else {
            url
        };
        // Fusion itself has no credentials or endpoint. Its physical planner
        // and executor connections must independently pass the origin check.
        if !(api == "pi-virtual" && crate::freepi::fusion::is_model(provider, model)
            && !scripted && !native && !extension && url.is_empty())
        {
            check_freepi_origin(provider, &url)?;
        }
        crate::freepi::private::require_route(provider, model, &entry, &url)?;
        if provider == crate::freepi::PRIVATE_PROVIDER_ID
            && (scripted || native || extension || fallback_template.is_some())
        {
            return Err("Private FreePi requires its built-in transport.".into());
        }
        if matches!(key_source, KeySource::Connected) {
            if scripted || native {
                return Err("Connected API keys require a built-in provider adapter".into());
            }
            check_connected_origin(provider, api, &url, &env::var("FREEPI_BYO_ALLOW_ORIGIN").unwrap_or_default())?;
        }
        let definition = descriptor["models"].members().find(|m| m["id"] == model);
        let mut headers = BTreeMap::new();
        for src in [
            if matches!(source, ModelSource::Catalog) {
                &entry["headers"]
            } else {
                &Value::Null
            },
            &descriptor["headers"],
            &descriptor["modelOverrides"][model]["headers"],
            definition.map_or(&Value::Null, |m| &m["headers"]),
        ] {
            for (name, value) in src.entries() {
                headers.insert(
                    name.to_ascii_lowercase(),
                    (
                        name.to_owned(),
                        value.as_str().ok_or("Expected string header")?.to_owned(),
                    ),
                );
            }
        }
        let model_default_thinking = settings["modelThinkingLevels"]
            [format!("{provider}/{model}").as_str()]
        .as_str()
        .map(str::to_owned);
        let global_thinking = settings["defaultThinkingLevel"].as_str().map(str::to_owned);
        let thinking = crate::thinking::clamp(
            &entry,
            model_default_thinking
                .as_deref()
                .or(global_thinking.as_deref())
                .unwrap_or("medium"),
        );
        let mut connection = Self {
            http_timeouts: crate::provider::http_idle::Timeouts::load(&settings)?,
            websocket_connect_timeout_ms: None,
            #[cfg(test)]
            websocket_cache_idle: None,
            provider_retries: crate::provider::RetrySettings::load(&settings),
            request_cap: request_cap(&settings["maxRequests"], provider)?,
            transport: settings["transport"].as_str().unwrap_or("auto").into(),
            thinking_budgets: settings["thinkingBudgets"].clone(),
            sdk_thinking: None,
            sdk_temperature: None,
            sdk_interleaved: true,
            model_default_thinking,
            kept_thinking: None,
            accounts: Default::default(),
            global_thinking,
            thinking,
            stream_host: scripted.then(|| extensions.host.clone()),
            registration: registrations[provider].clone(),
            extension,
            supplied_key: key.is_some(),
            sdk_call: sdk_options.is_some(),
            operation_transport: None,
            sdk_has_chatgpt_token: sdk_options.map(|options| {
                options["apiKey"].as_str().is_some_and(|key| !key.starts_with("sk-"))
            }),
            fallback_template: fallback_template.map(str::to_owned),
            copilot_oauth: provider == "github-copilot"
                && key.is_none()
                && stored["type"] == "oauth"
                && !extensions.has_extension_oauth(provider),
            copilot_enterprise: stored["enterpriseUrl"].as_str().map(str::to_owned),
            native,
            oauth: (key.is_none()
                && stored["type"] == "oauth"
                && crate::extensions::oauth::supported(provider, descriptor))
            .then(|| extensions.clone()),
            provider: provider.to_owned(),
            model: model.to_owned(),
            url,
            descriptor: entry.clone(),
            vertex_credentials,
            key: key_spec,
            key_source,
            auth_header: descriptor["authHeader"].as_bool().unwrap_or(false),
            credential_env: stored["env"].clone(),
            operation_tool_choice: None,
            operation_service_tier: None,
            default_service_tier: None,
            headers: headers.into_values().collect(),
            operation_headers: Value::Null,
        };
        if !matches!(source, ModelSource::Catalog) {
            // Headers in SDK model objects are already literal, including values
            // beginning with a dollar sign. Configuration-file expansion applies
            // only to configured harness providers.
            for source in [
                &entry["headers"],
                sdk_options.map_or(&Value::Null, |o| &o["headers"]),
            ] {
                for (name, value) in source.entries() {
                    if !value.is_string() && !value.is_null() {
                        return Err("Expected string header".into());
                    }
                    let key = name.to_ascii_lowercase();
                    // OpenRouter's SDK adds its own authorization after merging
                    // the model and per-call headers. System One merges it first.
                    if value.is_null() && api == "openrouter-images" {
                        connection.operation_headers.remove(&key);
                    } else {
                        connection.operation_headers[&key] = value.clone();
                    }
                }
            }
        }
        Ok(connection)
    }
    pub fn refresh_registration(
        &mut self,
        extensions: &crate::catalog::ProviderRegistrations,
    ) -> Result<(), Error> {
        if !extensions.matches(&self.provider, &self.registration)
            || self
                .oauth
                .as_ref()
                .is_some_and(|old| !old.host.ptr_eq(&extensions.host))
            || self
                .stream_host
                .as_ref()
                .is_some_and(|host| !host.ptr_eq(&extensions.host))
        {
            let mut next = Self::load(
                &self.provider,
                &self.model,
                self.fallback_template.as_deref(),
                extensions,
            )?;
            next.thinking = crate::thinking::clamp(&next.descriptor, self.thinking);
            *self = next;
        }
        Ok(())
    }
    pub(crate) fn configured_header_names(&self) -> Vec<&str> {
        let mut names: Vec<_> = self.headers.iter().map(|(name, _)| name.as_str()).collect();
        names.sort();
        names
    }
    pub(crate) fn runtime_key_supplied(&self) -> bool {
        self.supplied_key
    }
    pub(crate) fn native_or_extension_oauth_active(&self) -> bool {
        self.oauth.is_some()
    }

    pub fn description(&self) -> Value {
        let mut d = if self.descriptor.is_object() {
            self.descriptor.clone()
        } else {
            Value::new_object()
        };
        d["id"] = self.model.clone().into();
        d["provider"] = self.provider.clone().into();
        if !d.has_key("name") {
            d["name"] = self.model.clone().into()
        }
        d.remove("headers");
        d.remove("apiKey");
        d
    }
    pub fn preflight(&self) -> Result<(), Error> {
        if !self.native
            && self.key.is_empty()
            && !matches!(self.key_source, KeySource::HeaderOnly)
            && self.descriptor["api"] != "pi-virtual"
            && self.descriptor["api"] != crate::claude_code::PROVIDER
            && self.descriptor["api"] != "llama-cpp-classify"
            && self.oauth.is_none()
            && self.vertex_credentials.is_none()
            && !(self.descriptor["api"] == "bedrock-converse-stream"
                && crate::bedrock::auth::configured(&self.credential_env))
        {
            return Err(crate::catalog::missing_api_key(&self.provider).into());
        }
        Ok(())
    }
    pub fn inference_url(&self, key: &str) -> Result<String, Error> {
        if self.descriptor["api"] == "azure-openai-responses" {
            return crate::azure::endpoint(
                self.descriptor["baseUrl"].as_str(),
                &self.credential_env,
            );
        }
        if let Some(authenticated_base) = self.authenticated_base_url(key)
            && let Some(base) = self.descriptor["baseUrl"].as_str()
            && let base = base.trim_end_matches('/')
            // `join_endpoint` leaves a saved /v1 out of these addresses.
            && let base = if self.descriptor["api"] == "anthropic-messages" {
                base.strip_suffix("/v1").unwrap_or(base)
            } else {
                base
            }
            && let Some(endpoint) = self.url.strip_prefix(base)
        {
            return Ok(format!("{authenticated_base}{endpoint}"));
        }
        Ok(self.url.clone())
    }

    /// Where a request goes now, for naming the host in an error.
    pub(crate) fn asked_url(&self) -> String {
        self.inference_url(&self.key).unwrap_or_else(|_| self.url.clone())
    }

    fn authenticated_base_url(&self, key: &str) -> Option<String> {
        self.copilot_oauth
            .then(|| crate::copilot_oauth::base_url(key, self.copilot_enterprise.as_deref()))
    }
    /// What tells the keys of a provider apart; accounts are one key, as their tokens change.
    pub(crate) fn line_key(&self) -> &str {
        if self.oauth.is_some() || self.vertex_credentials.is_some() { "account" } else { &self.key }
    }

    /// The provider's other saved keys, when this connection uses the first one.
    pub(crate) fn more_keys(&self) -> Vec<String> {
        if self.oauth.is_some() || self.stream_host.is_some() || !matches!(self.key_source, KeySource::Literal) {
            return Vec::new();
        }
        let Ok(auth) = crate::resources::agent_dir().and_then(|dir| crate::resources::auth_config(&dir)) else {
            return Vec::new();
        };
        let stored = &auth[self.provider.as_str()];
        if stored["moreKeys"].is_empty()
            || !stored["key"].as_str().is_some_and(|key| resolve_value(key, &stored["env"], true).is_ok_and(|key| key == self.key))
        {
            return Vec::new();
        }
        extra_keys(stored)
    }

    pub(crate) fn with_key(&self, key: String) -> Self {
        Self { key, ..self.clone() }
    }

    pub fn request_headers(
        &self,
        request: &Value,
        session: Option<&str>,
    ) -> Result<Vec<String>, Error> {
        let (key, options) = self.prepare_headers(session, &Default::default())?;
        self.finish_headers(request, session, &key, &options)
    }

    /// Where TIMP requests go: the proxy that Typo runs, or the address that the user set.
    pub(crate) fn timp_endpoint(
        &self,
        cancel: &crate::provider::Cancellation,
    ) -> Result<crate::timp_proxy::Endpoint, Error> {
        let url = self.descriptor["baseUrl"].as_str().unwrap_or(crate::timp::DEFAULT_PROXY_URL);
        if crate::timp::manages(url) {
            return crate::timp_proxy::ensure(&self.key, cancel);
        }
        Ok(crate::timp_proxy::Endpoint { url: url.trim_end_matches('/').to_owned(), token: self.key.clone() })
    }

    pub(crate) fn with_timp_endpoint(&self, endpoint: &crate::timp_proxy::Endpoint) -> Self {
        let mut connection = self.clone();
        if let Some(base) = self.descriptor["baseUrl"].as_str()
            && let Some(path) = self.url.strip_prefix(base.trim_end_matches('/'))
        {
            connection.url = format!("{}{path}", endpoint.url);
        }
        connection.descriptor["baseUrl"] = endpoint.url.as_str().into();
        connection.key = endpoint.token.clone();
        connection
    }

    pub fn prepare_headers(
        &self,
        session: Option<&str>,
        cancel: &crate::provider::Cancellation,
    ) -> Result<(String, Value), Error> {
        self.preflight()?;
        self.resolve_request_auth(session, cancel)
    }

    pub(crate) fn requires_native_transport(&self) -> bool {
        self.provider == crate::freepi::PRIVATE_PROVIDER_ID || matches!(self.key_source, KeySource::Connected)
    }

    pub(crate) fn operation_auth(
        &self,
        cancel: &crate::provider::Cancellation,
    ) -> Result<Value, Error> {
        if self.requires_native_transport() {
            return Err("These credentials are only available for built-in model requests.".into());
        }
        let (key, headers) = self.resolve_request_auth(None, cancel)?;
        refuse_claude_subscription(&key, &headers)?;
        if key.is_empty() && self.auth_header {
            return Err(format!("No API key found for \"{}\"", self.provider).into());
        }
        let mut result = object! {ok:true,headers:headers};
        if let Some(base_url) = self.authenticated_base_url(&key) {
            result["baseUrl"] = base_url.into();
        }
        if self.provider == "cloudflare-ai-gateway" {
            result["headers"]["cf-aig-authorization"] = format!("Bearer {key}").into();
            result["headers"]["Authorization"] = Value::Null;
            result["headers"]["x-api-key"] = Value::Null;
            result.remove("apiKey");
        } else if !key.is_empty() {
            result["apiKey"] = key.into();
        }
        if matches!(self.provider.as_str(), "cloudflare-ai-gateway" | "cloudflare-workers-ai") {
            let mut resolved = Value::new_object();
            for name in ["CLOUDFLARE_ACCOUNT_ID", "CLOUDFLARE_GATEWAY_ID"] {
                if name == "CLOUDFLARE_GATEWAY_ID" && self.provider != "cloudflare-ai-gateway" {
                    continue;
                }
                if let Some(value) = environment_value(&self.credential_env, name) {
                    resolved[name] = value.into();
                }
            }
            result["env"] = resolved;
        } else if self.credential_env.is_object() {
            result["env"] = self.credential_env.clone();
        }
        Ok(result)
    }

    fn resolve_request_auth(
        &self,
        session: Option<&str>,
        cancel: &crate::provider::Cancellation,
    ) -> Result<(String, Value), Error> {
        check_freepi_origin(&self.provider, &self.url)?;
        if matches!(self.key_source, KeySource::Connected) {
            check_connected_origin(
                &self.provider, self.descriptor["api"].as_str().unwrap_or_default(), &self.url,
                &env::var("FREEPI_BYO_ALLOW_ORIGIN").unwrap_or_default(),
            )?;
        }
        let mut options = Value::new_object();
        let key = match &self.vertex_credentials {
            Some(credentials) => {
                let token = credentials.token()?;
                if let Some(project) = token.quota_project {
                    options["x-goog-user-project"] = project.into();
                }
                token.value
            }
            None if self.oauth.is_some() => crate::extensions::oauth::token_for(
                &self.provider,
                self.oauth.as_ref().unwrap(),
                &crate::resources::agent_dir()?,
                cancel,
                self.accounts.pin(&self.provider),
            )?,
            None => match self.key_source {
                KeySource::ProviderConfig => resolve_described(
                    &self.key,
                    &Value::Null,
                    false,
                    &format!("API key for provider \"{}\"", self.provider),
                )?,
                _ => self.key_source.resolve(&self.key, &self.credential_env)?,
            },
        };
        if matches!(self.provider.as_str(), "opencode" | "opencode-go")
            && let Some(id) = session.filter(|s| !s.is_empty())
        {
            options["x-opencode-session"] = id.into();
        }
        for (name, spec) in &self.headers {
            options[name.as_str()] = if self.extension {
                resolve_described(
                    spec,
                    &self.credential_env,
                    false,
                    &format!("provider \"{}\" header \"{}\"", self.provider, name),
                )?
            } else {
                resolve_value(spec, &self.credential_env, false)?
            }
            .into();
        }
        if matches!(self.key_source, KeySource::BearerHeader)
            && !options
                .entries()
                .any(|(name, _)| name.eq_ignore_ascii_case("Authorization"))
        {
            options["Authorization"] = format!("Bearer {key}").into();
        }
        if self.auth_header && !self.native {
            if self.provider == "cloudflare-ai-gateway" {
                return Err("authHeader requires a resolved API key".into());
            }
            options["Authorization"] = format!("Bearer {key}").into();
        }
        for (name, value) in self.operation_headers.entries() {
            let existing = options
                .entries()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(key, _)| key.to_owned());
            if let Some(existing) = existing {
                options.remove(&existing);
            }
            options[name] = value.clone();
        }
        Ok((key, options))
    }

    pub(crate) fn apply_operation_options(&mut self, options: &Value) -> Result<(), Error> {
        let allows_header_removal = self.stream_host.is_none()
            && matches!(
                self.descriptor["api"].as_str(),
                Some("mistral-conversations" | "anthropic-messages" | "openai-completions" | "openai-responses")
            );
        for (_, value) in options["headers"].entries() {
            if !(value.is_string() || (allows_header_removal && value.is_null())) {
                return Err("Expected string header".into());
            }
        }
        for (name, value) in options["headers"].entries() {
            let existing = self
                .operation_headers
                .entries()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(key, _)| key.to_owned());
            if let Some(existing) = existing {
                self.operation_headers.remove(&existing);
            }
            self.operation_headers[name] = value.clone();
        }
        self.operation_tool_choice = options
            .has_key("toolChoice")
            .then(|| options["toolChoice"].clone());
        self.operation_service_tier = options
            .has_key("serviceTier")
            .then(|| options["serviceTier"].clone());
        self.operation_transport = options["transport"].as_str().map(str::to_owned);
        self.provider_retries.apply(options);
        if let Some(timeout) = options["websocketConnectTimeoutMs"].as_u64() {
            self.websocket_connect_timeout_ms = Some(timeout);
        }
        for (key, value) in options["env"].entries() {
            self.credential_env[key] = value.clone();
        }
        Ok(())
    }

    pub fn finish_headers(
        &self,
        request: &Value,
        session: Option<&str>,
        key: &str,
        options: &Value,
    ) -> Result<Vec<String>, Error> {
        let bedrock = self.descriptor["api"] == "bedrock-converse-stream";
        refuse_claude_subscription(key, options)?;
        let mut headers = if bedrock {
            let mut h = vec!["Accept: application/vnd.amazon.eventstream".into()];
            if !key.is_empty()
                && crate::bedrock::env_value(&self.credential_env, "AWS_BEDROCK_SKIP_AUTH")
                    .as_deref()
                    != Some("1")
            {
                h.push(format!("Authorization: Bearer {key}"));
            }
            h
        } else if matches!(self.key_source, KeySource::BearerHeader | KeySource::HeaderOnly)
            || self.descriptor["api"] == "llama-cpp-classify" && key.is_empty()
        {
            Vec::new()
        } else if self.provider == "cloudflare-ai-gateway" && !self.sdk_call {
            vec![format!("cf-aig-authorization: Bearer {key}")]
        } else if self.descriptor["api"] == "azure-openai-responses" {
            vec![format!("api-key: {key}")]
        } else if self.vertex_credentials.is_some()
            || self.provider == "github-copilot"
        {
            vec![format!("Authorization: Bearer {key}")]
        } else if crate::google::uses_api(&self.descriptor) {
            vec![format!("x-goog-api-key: {key}")]
        } else if self.descriptor["api"] == "anthropic-messages" {
            vec![format!("x-api-key: {key}")]
        } else {
            vec![format!("Authorization: Bearer {key}")]
        };
        if self.descriptor["api"] == "pi-messages" {
            headers.push("Accept: text/event-stream".into());
        }
        if self.descriptor["api"] == "azure-openai-responses" {
            headers.push(format!("User-Agent: {}", user_agent()));
        }
        if self.descriptor["api"] == "mistral-conversations" {
            headers.push("Accept: text/event-stream".into());
            headers.push(format!("User-Agent: {}", user_agent()));
            if let Some(id) = session.filter(|s| !s.is_empty()) {
                headers.push(format!("x-affinity: {id}"));
            }
        }
        if self.descriptor["api"] == "anthropic-messages" {
            headers.push("anthropic-version: 2023-06-01".into());
            headers.push("accept: application/json".into());
            headers.push("anthropic-dangerous-direct-browser-access: true".into());
        }
        let compat = &self.descriptor["compat"];
        let openrouter = self.provider == "openrouter" || self.url.contains("openrouter.ai");
        if let Some(id) = session.filter(|id| !id.is_empty())
            && compat["sendSessionAffinityHeaders"]
                .as_bool()
                .unwrap_or(openrouter || self.descriptor["api"] == "openai-responses")
        {
            let anthropic = self.descriptor["api"] == "anthropic-messages";
            let format = compat["sessionAffinityFormat"]
                .as_str()
                .unwrap_or(if openrouter {
                    "openrouter"
                } else if anthropic {
                    ""
                } else {
                    "openai"
                });
            if format == "openrouter" {
                headers.push(format!("x-session-id: {id}"));
            } else {
                if !anthropic {
                    if format == "openai" {
                        headers.push(format!("session_id: {id}"));
                    }
                    headers.push(format!("x-client-request-id: {id}"));
                }
                if self.descriptor["api"] != "openai-responses" {
                    headers.push(format!("x-session-affinity: {id}"));
                }
            }
        }
        headers.push("Content-Type: application/json".into());
        for (name, value) in options.entries() {
            if bedrock
                && (matches!(name.to_ascii_lowercase().as_str(), "host" | "authorization")
                    || name.to_ascii_lowercase().starts_with("x-amz-"))
            {
                continue;
            }
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
            {
                return Err("Invalid provider header name".into());
            }
            headers.retain(|header| {
                !header
                    .split_once([':', ';'])
                    .is_some_and(|(k, _)| k.eq_ignore_ascii_case(name))
            });
            if value.is_null() {
                headers.push(format!("{name}:"));
            } else {
                let value = value.as_str().ok_or("Invalid provider header value")?;
                if value.is_empty() {
                    headers.push(format!("{name};"));
                } else {
                    headers.push(format!("{name}: {value}"));
                }
            }
        }
        // The SDK normalizes explicit `anthropic-beta` values and lets the
        // derived feature list replace the caller's raw header.
        if self.descriptor["api"] == "anthropic-messages"
            && request["betas"].is_array()
            && !request["betas"].is_empty()
        {
            let values: Vec<_> = request["betas"]
                .members()
                .filter_map(Value::as_str)
                .collect();
            headers.retain(|header| {
                !header
                    .split_once([':', ';'])
                    .is_some_and(|(k, _)| k.eq_ignore_ascii_case("anthropic-beta"))
            });
            headers.push(format!("anthropic-beta: {}", values.join(",")));
        }
        if self.descriptor["api"] == "openai-codex-responses" {
            crate::codex_responses::apply_headers(&mut headers, key, session)?;
        }
        if headers.iter().any(|v| v.chars().any(char::is_control)) {
            return Err("Invalid provider header value".into());
        }
        Ok(headers)
    }
}

#[cfg(test)]
impl Connection {
    /// A credential- and configuration-free connection for provider tests that
    /// exercise request construction without touching a real endpoint.
    pub(crate) fn for_upstream_test(
        entry: Value,
        thinking: &'static str,
        operation_tool_choice: Option<Value>,
    ) -> Self {
        let provider = entry["provider"].as_str().unwrap_or("test").to_owned();
        let model = entry["id"].as_str().unwrap_or("test").to_owned();
        let base = entry["baseUrl"]
            .as_str()
            .unwrap_or("https://example.invalid/v1")
            .trim_end_matches('/');
        Self {
            stream_host: None,
            registration: Value::Null,
            extension: false,
            supplied_key: true,
            sdk_call: false,
            operation_transport: None,
            sdk_has_chatgpt_token: None,
            fallback_template: None,
            copilot_oauth: false,
            copilot_enterprise: None,
            native: false,
            oauth: None,
            provider,
            model,
            url: format!("{base}/chat/completions"),
            descriptor: entry,
            thinking,
            transport: "auto".into(),
            http_timeouts: crate::provider::http_idle::Timeouts::load(&Value::Null).unwrap(),
            websocket_connect_timeout_ms: None,
            #[cfg(test)]
            websocket_cache_idle: None,
            provider_retries: crate::provider::RetrySettings::load(&Value::Null),
            request_cap: None,
            model_default_thinking: None,
            kept_thinking: None,
            accounts: Default::default(),
            global_thinking: None,
            thinking_budgets: Value::Null,
            sdk_thinking: None,
            sdk_temperature: None,
            sdk_interleaved: true,
            key: "test".into(),
            key_source: KeySource::Literal,
            auth_header: false,
            credential_env: Value::Null,
            operation_tool_choice,
            operation_service_tier: None,
            default_service_tier: None,
            vertex_credentials: None,
            headers: Vec::new(),
            operation_headers: Value::Null,
        }
    }

    #[cfg(test)]
    pub(crate) fn set_test_key(&mut self, key: &str) {
        self.key = key.to_owned();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn freepi_fusion_loads_without_a_physical_endpoint() {
        let descriptor = crate::freepi::fusion::virtual_model(crate::freepi::DEFAULT_MODEL_ID);
        let connection = Connection::catalog_model(&descriptor, &Default::default()).unwrap();
        assert_eq!(connection.provider, crate::freepi::PROVIDER_ID);
        assert_eq!(connection.model, crate::freepi::fusion::ID);
        assert!(connection.url.is_empty());
        assert!(connection.key.is_empty());
        assert!(check_freepi_origin(crate::freepi::PROVIDER_ID, "").is_err());
    }

    #[test]
    fn issuer_bound_account_records_do_not_become_generic_keys() {
        let other = if crate::freepi::is_freepi_url("https://example.com") {
            "https://example.org"
        } else {
            "https://example.com"
        };
        let record = object! {type:"api_key",freepiIssuer:other};
        assert_eq!(stored_kind(&record), StoredKind::Unusable);
        assert_eq!(stored_kind(&object! {type:"api_key"}), StoredKind::ApiKey);
    }

    #[test]
    fn connected_keys_require_the_provider_origin_and_its_native_adapter() {
        let check = |provider, api, url| check_connected_origin(provider, api, url, "").is_ok();
        assert!(check("openai", "openai-responses", "https://api.openai.com/v1/responses"));
        assert!(check("anthropic", "anthropic-messages", "https://api.anthropic.com/v1/messages"));
        assert!(check("opencode", "google-generative-ai", "https://opencode.ai/zen/v1"));
        assert!(check("opencode-go", "openai-completions", "https://opencode.ai/zen/go/v1"));
        assert!(check("openrouter", "openai-completions", "https://openrouter.ai/api/v1"));
        for url in [
            "http://api.openai.com/v1",
            "https://api.openai.com.example.org/v1",
            "https://api.openai.com:8443/v1",
            "https://user@api.openai.com/v1",
            "https://api.anthropic.com/v1",
        ] {
            assert!(!check("openai", "openai-responses", url));
        }
        assert!(!check("openai", "azure-openai-responses", "https://api.openai.com/v1"));
        assert!(!check("opencode-go", "google-generative-ai", "https://opencode.ai/zen/go/v1"));
    }

    #[test]
    fn freepi_session_stays_on_the_configured_origin() {
        let url = crate::freepi::completions_base_url(&crate::freepi::base_url());
        assert!(check_freepi_origin("free-pi", &url).is_ok());
        assert!(check_freepi_origin("free-pi-defense", &url).is_ok());
        assert!(check_freepi_origin("free-pi", "https://different.invalid/v1").is_err());
        assert!(check_freepi_origin("openai", "https://api.openai.com/v1").is_ok());
    }

    #[test]
    fn credential_commands_require_nonempty_successful_output_before_deadline() {
        let timeout = Duration::from_secs(2);
        assert_eq!(
            command_value("printf ' value '; echo noise >&2", timeout).unwrap(),
            "value"
        );
        for command in ["printf '  '", "printf invalid; exit 2"] {
            assert!(command_value(command, timeout).is_err());
        }
        assert_eq!(
            command_value("sleep 2", Duration::from_millis(25))
                .unwrap_err()
                .to_string(),
            "Provider credential command timed out"
        );
    }

    #[test]
    fn extra_keys_resolve_like_the_main_key_and_leave_out_what_cannot_be_used() {
        let record = object! {
            type: "api_key", key: "$MAIN", env: {MAIN: "made-up-main", OTHER: "made-up-two"},
            moreKeys: ["$OTHER", "made-up-main", "made-up-two", "", "$TYPO_TEST_UNSET_KEY", "sk-ant-oat01-made-up", 7, "made-up-three"]
        };
        assert_eq!(extra_keys(&record), ["made-up-two", "made-up-three"]);
        for change in [("freepiByo", Value::from(true)), ("freepiIssuer", crate::freepi::DEFAULT_BASE_URL.into()), ("type", "oauth".into())] {
            let mut other = record.clone();
            other[change.0] = change.1;
            assert!(extra_keys(&other).is_empty(), "{}", change.0);
        }
        let llama = object! {type: "api_key", env: {LLAMA_BASE_URL: "localhost:8080"}, moreKeys: ["made-up"]};
        assert!(extra_keys(&llama).is_empty());
        assert!(extra_keys(&Value::Null).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_bounded_command_is_listed_while_it_runs_so_leaving_typo_ends_it() {
        let pid_file = std::env::temp_dir().join(format!("typo-bounded-{}-pid", std::process::id()));
        let _ = std::fs::remove_file(&pid_file);
        let mut command = std::process::Command::new("sh");
        command.arg("-c").arg("echo $$ > \"$1\"; sleep 5").arg("sh").arg(&pid_file);
        let run = std::thread::spawn(move || bounded_command(command, Duration::from_millis(1500)).is_err());
        let started = std::time::Instant::now();
        let pid = loop {
            if let Some(pid) = std::fs::read_to_string(&pid_file).ok().and_then(|s| s.trim().parse::<u32>().ok()) {
                break pid;
            }
            assert!(started.elapsed() < Duration::from_secs(5), "the command did not start");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(crate::proc::is_listed(pid), "a running command must be listed");
        assert!(run.join().unwrap());
        assert!(!crate::proc::is_listed(pid), "a reaped command must be unlisted");
        let _ = std::fs::remove_file(&pid_file);
    }

    #[test]
    fn a_command_key_is_not_run_when_there_are_no_extra_keys() {
        let ran = std::env::temp_dir().join(format!("typo-extra-keys-{}", std::process::id()));
        let _ = std::fs::remove_file(&ran);
        let command = format!("!touch '{}' && echo made-up", ran.display());
        for more in [Value::Null, json::array![], json::array![""]] {
            let mut record = object! {type: "api_key", key: command.as_str()};
            if !more.is_null() {
                record["moreKeys"] = more;
            }
            assert!(extra_keys(&record).is_empty());
        }
        assert!(!ran.exists(), "the key's command ran");
    }

    #[test]
    fn a_replaced_main_key_keeps_the_extra_keys() {
        let previous = object! {type: "api_key", key: "made-up-old", moreKeys: ["made-up-two"]};
        let mut next = object! {type: "api_key", key: "made-up-new"};
        keep_extra_keys(&previous, &mut next);
        assert_eq!(next["moreKeys"], previous["moreKeys"]);
        for mut other in [object! {type: "oauth", access: "a"}, object! {type: "api_key", key: "k", freepiByo: true}, object! {type: "api_key"}] {
            keep_extra_keys(&previous, &mut other);
            assert!(!other.has_key("moreKeys"));
        }
    }

    #[test]
    fn claude_subscription_sign_in_and_tokens_are_never_used() {
        let login = object! {"type":"oauth",access:"sk-ant-oat01-x",refresh:"sk-ant-ort01-x",expires:0};
        assert_eq!(stored_kind(&login), StoredKind::Absent);
        assert_eq!(stored_kind(&object! {"type":"oauth",access:"other"}), StoredKind::OAuth);
        assert!(!crate::extensions::oauth::supported("anthropic", &Value::Null));

        let model = object! {provider:"anthropic",id:"claude-x",api:"anthropic-messages",baseUrl:"https://api.anthropic.com",input:["text"]};
        let headers = |key: &str| {
            Connection::sdk_model(&model, &Default::default(), &object! {apiKey:key})
                .unwrap()
                .finish_headers(&object! {}, None, key, &Value::new_object())
        };
        assert_eq!(headers("sk-ant-oat01-x").unwrap_err().to_string(), CLAUDE_SUBSCRIPTION_HELP);
        let sent = headers("sk-ant-api03-x").unwrap();
        assert!(sent.iter().any(|h| h == "x-api-key: sk-ant-api03-x"));
        assert!(!sent.iter().any(|h| h.to_ascii_lowercase().contains("claude")));
    }

    #[test]
    fn a_saved_claude_sign_in_is_hidden_from_listings_but_stays_on_disk() {
        let dir = std::env::temp_dir().join(format!("typo-claude-login-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("auth.json"), r#"{"anthropic":{"type":"oauth","access":"sk-ant-oat01-x"}}"#).unwrap();
        assert!(!crate::resources::usable_auth_config(&dir).unwrap().has_key("anthropic"));
        crate::resources::update_json(&dir, "auth.json", |doc| {
            doc["openai"] = object! {"type":"api_key",key:"k"};
            Ok(())
        })
        .unwrap();
        assert!(crate::resources::auth_config(&dir).unwrap().has_key("anthropic"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod request_cap_tests {
    #[test]
    fn a_request_limit_that_cannot_be_used_is_an_error() {
        let cap = |text: &str| super::request_cap(&json::parse(text).unwrap(), "openrouter").map_err(|e| e.to_string());
        assert_eq!((cap("null"), cap(r#"{"groq":2}"#), cap(r#"{"OpenRouter":2}"#)), (Ok(None), Ok(None), Ok(Some(2))));
        for wrong in ["1", r#"{"openrouter":"1"}"#, r#"{"openrouter":0}"#] {
            assert!(cap(wrong).unwrap_err().contains(r#"{"openrouter": 20}"#), "{wrong}");
        }
    }
}
