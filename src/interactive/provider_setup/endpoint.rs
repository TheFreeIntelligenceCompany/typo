//! Safe normalization for endpoint and API-key text pasted into provider setup.
use url::Url;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Endpoint {
    pub id: String,
    pub base: String,
    pub api: &'static str,
}

const OPENAI: &str = "openai-completions";
const RESPONSES: &str = "openai-responses";
const ANTHROPIC: &str = "anthropic-messages";
const GOOGLE: &str = "google-generative-ai";
const BAD_ENDPOINT: &str = "That is not an address or a provider Typo knows. Try https://api.example.com/v1.";
const BAD_KEY: &str = "That is not a key. Paste only the key: it has no spaces inside it.";
const COPY_AGAIN: &str = "That key has a character no key has, such as … from a shortened copy. Copy it again.";
const NAMED_KEY: &str = "Paste the key itself, not the name of a variable.";
const BUILTINS: &[(&str, &str, &str)] = &[
    ("anthropic", "https://api.anthropic.com", ANTHROPIC),
    (
        "boundless",
        "https://api.inference.boundless.network/v1",
        OPENAI,
    ),
    ("fireworks", "https://api.fireworks.ai/inference/v1", OPENAI),
    (
        "google",
        "https://generativelanguage.googleapis.com/v1beta",
        GOOGLE,
    ),
    ("lmstudio", "http://127.0.0.1:1234/v1", OPENAI),
    ("ollama", "http://127.0.0.1:11434/v1", OPENAI),
    ("openai", "https://api.openai.com/v1", OPENAI),
    ("openrouter", "https://openrouter.ai/api/v1", OPENAI),
];

/// Return the canonical endpoint for a recognized hosted or local provider.
pub(super) fn builtin(id: &str) -> Option<Endpoint> {
    let Some(id) = normalize_name(id) else {
        let &(id, _, base, api) = crate::provider_names::stock(id)?;
        return Some(Endpoint { id: id.to_owned(), base: base.to_owned(), api });
    };
    let (id, base, api) = BUILTINS
        .iter()
        .copied()
        .find(|(known, _, _)| *known == id.as_str())?;
    Some(Endpoint {
        id: id.to_owned(),
        base: base.to_owned(),
        api,
    })
}

/// Parse either a provider name or a pasted HTTP(S) base/endpoint URL.
pub(super) fn parse(raw: &str) -> Result<Endpoint, String> {
    if raw.chars().any(char::is_control) {
        return Err(BAD_ENDPOINT.to_owned());
    }
    let text = unquote(raw.trim()).ok_or_else(|| BAD_ENDPOINT.to_owned())?;
    if text.is_empty() {
        return Err(BAD_ENDPOINT.to_owned());
    }
    if let Some(endpoint) = builtin(text) {
        return Ok(endpoint);
    }
    if has_controls_or_whitespace(text) {
        return Err(BAD_ENDPOINT.to_owned());
    }
    let lower_text = text.to_ascii_lowercase();
    if text.contains('\\') || lower_text.contains("%2f") || lower_text.contains("%5c") {
        return Err(BAD_ENDPOINT.to_owned());
    }
    if !text.contains(['/', ':']) && is_reserved_id(&slug(text)) {
        return Err("Choose a provider name that is not reserved.".into());
    }

    if let Some(meant) = broken_scheme(text) {
        return Err(format!("Did you mean {meant}? Type it out."));
    }
    let has_scheme = text.contains("://");
    let address_like = has_scheme
        || text.contains('/')
        || text.contains(':')
        || text.contains('.')
        || text.eq_ignore_ascii_case("localhost");
    if !address_like {
        return Err(BAD_ENDPOINT.to_owned());
    }
    if !has_scheme && looks_like_key(text) {
        return Err(BAD_ENDPOINT.to_owned());
    }
    let candidate = if has_scheme {
        text.to_owned()
    } else {
        let authority = text.split('/').next().unwrap_or_default();
        let host =
            if let Some((host, _)) = authority.strip_prefix('[').and_then(|s| s.split_once(']')) {
                host
            } else {
                authority.split(':').next().unwrap_or_default()
            };
        let local = is_local_host(host)
            || host.eq_ignore_ascii_case("ollama")
            || host.eq_ignore_ascii_case("lmstudio");
        format!("{}://{text}", if local { "http" } else { "https" })
    };
    let authority_is_missing = candidate
        .split_once("://")
        .and_then(|(_, rest)| rest.split(['/', '?', '#']).next())
        .is_none_or(str::is_empty);
    if authority_is_missing {
        return Err(BAD_ENDPOINT.to_owned());
    }
    let mut url = Url::parse(&candidate).map_err(|_| BAD_ENDPOINT.to_owned())?;
    let authority_has_userinfo = candidate
        .split_once("://")
        .and_then(|(_, rest)| rest.split('/').next())
        .is_none_or(|authority| authority.contains('@'));
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || authority_has_userinfo
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(BAD_ENDPOINT.to_owned());
    }

    let host = url
        .host_str()
        .ok_or_else(|| BAD_ENDPOINT.to_owned())?
        .trim_matches(['[', ']'])
        .to_ascii_lowercase();
    let port = url.port();
    let (mut id, mut api) = identify_host(&host, port);
    if let Some((_, _, native_api)) = canonical_host(&host) {
        api = native_api;
    }

    let mut path = url.path().trim_end_matches('/').to_owned();
    if host == "api.fireworks.ai" {
        if path == "/v1" {
            path = "/inference/v1".into();
        } else if path.starts_with("/v1/") {
            path = format!("/inference{path}");
        } else if matches!(path.as_str(), "/inference" | "/") {
            path = "/inference/v1".into();
        } else if matches!(
            path.as_str(),
            "/chat/completions" | "/responses" | "/models"
        ) {
            path = format!("/inference/v1{path}");
        }
    }
    url.set_path(&path);
    if path.ends_with("/chat/completions") {
        url.set_path(path.trim_end_matches("/chat/completions"));
        api = OPENAI;
    } else if path.ends_with("/responses") {
        url.set_path(path.trim_end_matches("/responses"));
        api = RESPONSES;
    } else if path.ends_with("/v1/messages") {
        url.set_path(path.trim_end_matches("/v1/messages"));
        api = ANTHROPIC;
    } else if path.ends_with("/messages") {
        url.set_path(path.trim_end_matches("/messages"));
        api = ANTHROPIC;
    } else if path.ends_with("/api/chat")
        || path.ends_with("/api/tags")
        || path.ends_with("/api/generate")
    {
        let prefix = path
            .strip_suffix("/api/chat")
            .or_else(|| path.strip_suffix("/api/tags"))
            .or_else(|| path.strip_suffix("/api/generate"))
            .unwrap_or_default();
        url.set_path(&format!("{prefix}/v1"));
        api = OPENAI;
    } else if path.ends_with("/models") {
        url.set_path(path.trim_end_matches("/models"));
    } else {
        url.set_path(&path);
    }

    if url.path() == "/"
        && let Some((_, canonical_base, _)) = canonical_host(&host)
    {
        let canonical_path = Url::parse(canonical_base)
            .map_err(|_| BAD_ENDPOINT.to_owned())?
            .path()
            .to_owned();
        url.set_path(&canonical_path);
    }
    // Gateways name the format in the path: `/anthropic`, `/api/anthropic`.
    if api == OPENAI && canonical_host(&host).is_none() && url.path().split('/').any(|part| part == "anthropic") {
        api = ANTHROPIC;
    }
    if url.path() == "/" && is_local_host(&host) {
        url.set_path("/v1");
    }

    // The request builders append these suffixes. Keep only the base path.
    if api == ANTHROPIC && url.path().ends_with("/v1") {
        let base = url.path().trim_end_matches("/v1").to_owned();
        url.set_path(&base);
    }
    if url.path().is_empty() {
        url.set_path("/");
    }

    // Canonical native provider hosts have a fixed API and endpoint. Other
    // hosts cannot claim a native ID merely by resembling its name.
    let canonical = canonical_host(&host);
    if let Some((canonical_id, canonical_base, canonical_api)) = canonical {
        let normalized = trim_root_slash(url.as_str());
        let boundless_anthropic = canonical_id == "boundless"
            && api == ANTHROPIC
            && normalized == "https://api.inference.boundless.network";
        let fireworks_anthropic = canonical_id == "fireworks"
            && api == ANTHROPIC
            && normalized == "https://api.fireworks.ai/inference";
        if normalized != canonical_base && !boundless_anthropic && !fireworks_anthropic {
            return Err(BAD_ENDPOINT.to_owned());
        }
        id = canonical_id.to_owned();
        if api == OPENAI {
            api = canonical_api;
        }
    } else if builtin(&id).is_some() && !matches!(id.as_str(), "ollama" | "lmstudio") {
        id.push_str("-custom");
    }
    if is_reserved_id(&id) {
        id.push_str("-custom");
    }

    Ok(Endpoint {
        id,
        base: trim_root_slash(url.as_str()).to_owned(),
        api,
    })
}

/// Whether `typed`, read as `parsed`, says which format the server speaks. A plain address
/// reads as Chat Completions only because nothing else was said.
pub(super) fn names_format(typed: &str, parsed: &Endpoint) -> bool {
    let path = typed.trim().trim_matches(['\'', '"']).trim_end_matches('/').to_ascii_lowercase();
    parsed.api != OPENAI
        || builtin(typed.trim()).is_some()
        || ["/chat/completions", "/api/chat", "/api/tags", "/api/generate"].iter().any(|end| path.ends_with(end))
}

/// `http//host`, `https:/host` or `htp://host`, written out the way it was meant.
pub(super) fn broken_scheme(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let spelled = [
        ("https", "https"), ("http", "http"), ("htttps", "https"), ("htttp", "http"), ("httpss", "https"),
        ("htpps", "https"), ("htpp", "http"), ("htps", "https"), ("htp", "http"), ("ttps", "https"), ("ttp", "http"),
    ];
    let (typed, scheme) = spelled.into_iter().find(|(typed, _)| lower.starts_with(typed))?;
    let rest = &text[typed.len()..];
    let host = rest.trim_start_matches([':', '/', ';', '.']);
    let right = typed == scheme && rest.starts_with("://");
    (host.len() < rest.len() && !host.is_empty() && !right).then(|| format!("{scheme}://{host}"))
}

/// Normalize a provider name or infer a safe provider slug from an endpoint.
pub(super) fn provider_id(raw: &str) -> Result<String, String> {
    if let Some(endpoint) = builtin(raw) {
        return Ok(endpoint.id);
    }
    let text = unquote(raw.trim()).ok_or_else(|| BAD_ENDPOINT.to_owned())?;
    if text.contains("://") || text.contains('/') || text.contains(':') {
        // `../../x` reads as an address with no host, which has no ID to save under.
        return match parse(text) {
            Ok(endpoint) if endpoint.id.is_empty() => Err("Use letters or numbers for the name, such as Acme Server.".into()),
            parsed => parsed.map(|endpoint| endpoint.id),
        };
    }
    let id = slug(text);
    if id.is_empty() || is_reserved_id(&id) {
        return Err("Choose a provider name that is not reserved.".into());
    }
    Ok(id)
}

/// Whether text typed where an address belongs is a key, which must not be shown.
pub(super) fn looks_like_key(text: &str) -> bool {
    let text = text.trim();
    text.starts_with("sk-") || text.len() >= 24 && !text.contains(['.', '/', ':', ' ']) || punctuated_key(text)
}

/// Keys with dots or slashes, which would otherwise read as a host name: `hex.secret`,
/// a JSON web token, Google's `AQ.` keys and base64.
fn punctuated_key(text: &str) -> bool {
    if text.len() < 24 || text.contains([':', ' ', '?', '#', '@']) {
        return false;
    }
    let first = text.split(['.', '/']).next().unwrap_or_default();
    let mixed = |is: fn(&u8) -> bool| text.bytes().any(|b| is(&b));
    first.len() >= 32 && first.bytes().all(|b| b.is_ascii_hexdigit()) && text[first.len()..].starts_with('.')
        || text.starts_with("eyJ") && text.matches('.').count() >= 2
        || text.starts_with("AQ.")
        || !text.contains(['.', '-'])
            && text.contains('/')
            && mixed(u8::is_ascii_uppercase)
            && mixed(u8::is_ascii_lowercase)
            && mixed(u8::is_ascii_digit)
}

/// What went wrong with text typed where an address belongs, when that is recognizable.
pub(super) fn address_problem(text: &str) -> Option<&'static str> {
    let text = text.trim();
    let scheme = text.split_once("://").map(|(scheme, _)| scheme.to_ascii_lowercase());
    if scheme.is_some_and(|scheme| !matches!(scheme.as_str(), "http" | "https")) {
        return Some("Addresses start with https:// or http://. Check the first letters.");
    }
    if text.contains(['?', '#']) && text.contains(['.', '/']) {
        return Some("Leave out the ? or # and everything after it. The key is asked for next.");
    }
    if looks_like_key(text) {
        return Some("That looks like an API key. Paste the address first; the key is asked for next.");
    }
    None
}

/// The same for text typed where a key belongs.
pub(super) fn key_problem(text: &str) -> Option<&'static str> {
    let text = text.trim();
    (text.starts_with("http://") || text.starts_with("https://"))
        .then_some("That is an address, not a key. Paste the API key from the provider's website.")
}

/// Extract a key from common copied header or environment assignment forms.
pub(super) fn api_key(raw: &str) -> Result<String, String> {
    if raw.chars().any(char::is_control) {
        return Err(BAD_KEY.into());
    }
    // Web pages leave zero-width characters in copied text. They are never part of a key.
    let raw: String = raw.chars().filter(|ch| !matches!(ch, '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}')).collect();
    let original = raw.trim();
    if original.is_empty() {
        return Ok(String::new());
    }
    let text = outer_quote_contents(original)
        .ok_or_else(|| BAD_KEY.to_owned())?
        .trim();
    if text.is_empty() {
        return Err(BAD_KEY.into());
    }

    let mut value = text;
    let mut bearer_required = false;
    let mut header_value = false;
    let exported = value.starts_with("export ");
    if let Some((name, rest)) = value.split_once(':') {
        if name.eq_ignore_ascii_case("authorization") {
            value = rest.trim();
            bearer_required = true;
            header_value = true;
        } else if name.eq_ignore_ascii_case("x-api-key") {
            value = rest.trim();
            header_value = true;
        }
    }
    if !header_value {
        if let Some(rest) = value.strip_prefix("export ") {
            value = rest.trim_start();
        }
        if let Some((name, rest)) = value.split_once('=') {
            let name = name.trim();
            if is_env_name(name) && !rest.is_empty() && !rest.trim_start().starts_with('=') {
                value = rest.trim();
            } else if exported
                || is_env_name(name) && (name.eq_ignore_ascii_case("key") || name.ends_with("_KEY"))
            {
                return Err(BAD_KEY.into());
            }
        } else if exported {
            return Err(BAD_KEY.into());
        }
    }
    let has_bearer = value
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("bearer "));
    if (bearer_required && !has_bearer) || value.eq_ignore_ascii_case("bearer") {
        return Err(BAD_KEY.into());
    }
    if has_bearer {
        value = value[7..].trim();
    }
    let value = unquote(value).ok_or_else(|| BAD_KEY.to_owned())?.trim();
    if value.strip_prefix('$').is_some_and(|name| !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"_{}".contains(&b))) {
        return Err(NAMED_KEY.into());
    }
    // A key has other characters than the name of a variable that holds one.
    if ["_KEY", "_TOKEN"].iter().any(|end| value.ends_with(end)) && value.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') {
        return Err(NAMED_KEY.into());
    }
    if value.is_empty()
        || value
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
        || value.contains(['$', '`', '!', ';', '|', '&', '<', '>'])
        || value.contains("://")
    {
        return Err(BAD_KEY.into());
    }
    if !value.is_ascii() {
        return Err(COPY_AGAIN.into());
    }
    Ok(value.to_owned())
}

/// Copy an endpoint while selecting one of the caller's known API types.
pub(super) fn with_api(endpoint: &Endpoint, api: &'static str) -> Endpoint {
    let base = if api == ANTHROPIC {
        endpoint
            .base
            .strip_suffix("/v1")
            .or_else(|| endpoint.base.strip_suffix("/v1beta"))
            .unwrap_or(&endpoint.base)
            .to_owned()
    } else if endpoint.api == ANTHROPIC {
        let suffix = if api == GOOGLE { "/v1beta" } else { "/v1" };
        if endpoint.base.ends_with(suffix) {
            endpoint.base.clone()
        } else {
            format!("{}{suffix}", endpoint.base.trim_end_matches('/'))
        }
    } else {
        endpoint.base.clone()
    };
    Endpoint {
        id: endpoint.id.clone(),
        base,
        api,
    }
}

fn normalize_name(raw: &str) -> Option<String> {
    let value = raw.trim().trim_matches(['\'', '"']).to_ascii_lowercase();
    let alias = match value.as_str() {
        "anthropic" | "claude" => "anthropic",
        "boundless" | "boundless network" => "boundless",
        "fireworks" | "fireworks ai" | "fireworks.ai" | "firework" => "fireworks",
        "google" | "gemini" | "google gemini" => "google",
        "lm studio" | "lmstudio" => "lmstudio",
        "ollama" => "ollama",
        "openai" | "open ai" => "openai",
        "openrouter" | "open router" => "openrouter",
        _ => return None,
    };
    Some(alias.to_owned())
}

fn identify_host(host: &str, port: Option<u16>) -> (String, &'static str) {
    if host == "ollama" {
        return ("ollama".into(), OPENAI);
    }
    if host == "lmstudio" {
        return ("lmstudio".into(), OPENAI);
    }
    // `::` and `0.0.0.0` are what a server bound to every interface prints.
    if matches!(host, "localhost" | "127.0.0.1" | "::1" | "::" | "0.0.0.0") {
        return match port {
            Some(11434) => ("ollama".into(), OPENAI),
            Some(1234) => ("lmstudio".into(), OPENAI),
            Some(port) => (format!("local-{port}"), OPENAI),
            None => ("local".into(), OPENAI),
        };
    }
    let name = host_name(host);
    (if name.is_empty() { "server".into() } else { name }, OPENAI)
}

/// A provider name people recognize: `api.example.com` is `example`.
fn host_name(host: &str) -> String {
    if host.parse::<std::net::IpAddr>().is_ok() || !host.contains('.') {
        return slug(host);
    }
    let mut parts: Vec<&str> = host.split('.').collect();
    parts.pop();
    if parts.len() > 1 && matches!(parts[0], "api" | "www") {
        parts.remove(0);
    }
    if parts.iter().all(|part| part.len() < 3) {
        // `z.ai` is `z-ai`, not `z`.
        parts.extend(host.rsplit('.').next());
    }
    slug(&parts.join("-"))
}

/// A server on this computer or network, which usually needs no key.
pub(super) fn is_local(ep: &Endpoint) -> bool {
    Url::parse(&ep.base).is_ok_and(|url| {
        url.host_str().is_some_and(|host| is_local_host(host.trim_matches(['[', ']'])))
    })
}

/// Other readings of an address whose model list was not where it should be.
/// Most providers document the address without the `/v1` that clients need.
pub(super) fn alternatives(ep: &Endpoint) -> Vec<Endpoint> {
    if ep.api != OPENAI || canonical_host_of(ep) {
        return Vec::new();
    }
    let versioned = ep.base.rsplit('/').next().is_some_and(|last| {
        last.strip_prefix('v').is_some_and(|v| v.starts_with(|c: char| c.is_ascii_digit()))
    });
    let mut found = Vec::new();
    if !versioned {
        found.push(Endpoint { base: format!("{}/v1", ep.base), ..ep.clone() });
    }
    found.push(with_api(ep, ANTHROPIC));
    found
}

fn canonical_host_of(ep: &Endpoint) -> bool {
    Url::parse(&ep.base).is_ok_and(|url| url.host_str().is_some_and(|h| canonical_host(h).is_some()))
}

fn canonical_host(host: &str) -> Option<(&'static str, &'static str, &'static str)> {
    BUILTINS.iter().copied().find(|(_, base, _)| {
        Url::parse(base)
            .ok()
            .filter(|url| url.scheme() == "https")
            .and_then(|url| url.host_str().map(str::to_owned))
            .is_some_and(|known_host| known_host.eq_ignore_ascii_case(host))
    })
}

pub(crate) fn is_local_host(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost")
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
    {
        return true;
    }
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => {
            ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified()
        }
        Ok(std::net::IpAddr::V6(ip)) => {
            ip.is_loopback()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
                || ip.is_unspecified()
        }
        Err(_) => false,
    }
}

/// Whether requests would cross the internet readable: plain http to an address that is
/// not on this computer, the local network or a private one such as Tailscale.
pub(crate) fn crosses_internet_in_clear(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default().trim_matches(['[', ']']);
    url.scheme() == "http" && !private_host(host) && host.contains(['.', ':'])
}

fn private_host(host: &str) -> bool {
    let shared = host.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| ip.octets()[0] == 100 && ip.octets()[1] & 0xc0 == 64);
    shared || is_local_host(host) || [".lan", ".home", ".home.arpa", ".ts.net"].iter().any(|end| host.ends_with(end))
}

/// An address on this computer, the local network or a private one such as Tailscale.
pub(crate) fn is_private_address(address: &str) -> bool {
    let address = if address.contains("://") { address.to_owned() } else { format!("http://{address}") };
    Url::parse(&address).is_ok_and(|url| url.host_str().is_some_and(|host| private_host(host.trim_matches(['[', ']']))))
}

fn slug(value: &str) -> String {
    let mut result = String::new();
    let mut dash = false;
    for ch in value.chars().flat_map(char::to_lowercase) {
        if ch.is_ascii_alphanumeric() {
            if dash && !result.is_empty() {
                result.push('-');
            }
            result.push(ch);
            dash = false;
        } else {
            dash = true;
        }
    }
    result
}

fn is_reserved_id(id: &str) -> bool {
    crate::freepi::is_freepi_provider(id) || matches!(id, "pi-virtual" | "freepi" | "radius")
}

fn trim_root_slash(url: &str) -> &str {
    url.strip_suffix('/').unwrap_or(url)
}

fn is_env_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .enumerate()
            .all(|(i, b)| b.is_ascii_uppercase() || b == b'_' || (i > 0 && b.is_ascii_digit()))
}

fn unquote(value: &str) -> Option<&str> {
    let bytes = value.as_bytes();
    if bytes.len() >= 2
        && ((bytes[0] == b'\'' && bytes[bytes.len() - 1] == b'\'')
            || (bytes[0] == b'"' && bytes[bytes.len() - 1] == b'"'))
    {
        Some(&value[1..value.len() - 1])
    } else if bytes.iter().any(|b| *b == b'\'' || *b == b'"') {
        None
    } else {
        Some(value)
    }
}

fn outer_quote_contents(value: &str) -> Option<&str> {
    let bytes = value.as_bytes();
    if value.starts_with('\'') || value.starts_with('"') {
        if bytes.len() < 2 {
            return None;
        }
        let quote = bytes[0];
        (bytes.last() == Some(&quote)).then(|| &value[1..value.len() - 1])
    } else {
        Some(value)
    }
}

fn has_controls_or_whitespace(value: &str) -> bool {
    value
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
}

#[cfg(test)]
mod tests {
    use super::{NAMED_KEY, Endpoint, address_problem, api_key, builtin, key_problem, parse, provider_id, with_api};

    #[test]
    fn the_name_of_a_variable_is_not_taken_for_a_key() {
        for name in ["$GROQ_API_KEY", "GROQ_API_KEY", "HF_TOKEN"] {
            assert_eq!(api_key(name), Err(NAMED_KEY.into()), "{name}");
        }
        assert_eq!(api_key("gsk_API_KEY").as_deref(), Ok("gsk_API_KEY"));
    }

    #[test]
    fn a_mistyped_scheme_is_asked_about_not_turned_into_an_address() {
        for typed in ["http//api.acmecorp.com/v1", "http:/api.acmecorp.com/v1", "http:api.acmecorp.com/v1"] {
            assert_eq!(parse(typed).unwrap_err(), "Did you mean http://api.acmecorp.com/v1? Type it out.", "{typed}");
        }
        assert_eq!(parse("https;//acme.dev/v1").unwrap_err(), "Did you mean https://acme.dev/v1? Type it out.");
        assert_eq!(parse("htp//acme.dev/v1").unwrap_err(), "Did you mean http://acme.dev/v1? Type it out.");
        assert_eq!(parse("htps://acme.dev/v1").unwrap_err(), "Did you mean https://acme.dev/v1? Type it out.");
        assert!(parse("https://acme.dev/v1").is_ok());
        assert_eq!(parse("httpbin.org/v1").unwrap().base, "https://httpbin.org/v1");
        assert!(super::looks_like_key("sk-x") && !super::looks_like_key("localhost:11434"));
    }

    #[test]
    fn normalizes_catalog_providers_and_chat_endpoint_suffixes() {
        let fireworks = parse("fireworks").unwrap();
        assert_eq!(fireworks.id, "fireworks");
        assert_eq!(fireworks.base, "https://api.fireworks.ai/inference/v1");
        assert_eq!(fireworks.api, "openai-completions");
        assert_eq!(parse("Fireworks AI").unwrap(), fireworks);
        assert_eq!(parse("api.fireworks.ai").unwrap(), fireworks);
        assert_eq!(parse("api.fireworks.ai/v1").unwrap(), fireworks);
        assert_eq!(
            parse("https://api.fireworks.ai/v1/chat/completions").unwrap(),
            fireworks
        );
        assert_eq!(
            parse("api.inference.boundless.network").unwrap().id,
            "boundless"
        );
        assert_eq!(parse("LM Studio").unwrap().id, "lmstudio");

        let pasted = parse("'https://api.openai.com/v1/chat/completions'").unwrap();
        assert_eq!(pasted.id, "openai");
        assert_eq!(pasted.base, "https://api.openai.com/v1");
        assert_eq!(pasted.api, "openai-completions");

        let responses = parse("https://api.openai.com/v1/responses").unwrap();
        assert_eq!(responses.base, "https://api.openai.com/v1");
        assert_eq!(responses.api, "openai-responses");
        let models = parse("https://api.openai.com/v1/models").unwrap();
        assert_eq!(models.base, "https://api.openai.com/v1");

        let boundless = builtin("boundless").unwrap();
        assert_eq!(boundless.base, "https://api.inference.boundless.network/v1");
        assert_eq!(
            parse("https://api.inference.boundless.network/v1/chat/completions")
                .unwrap()
                .id,
            "boundless"
        );
        let boundless_messages =
            parse("https://api.inference.boundless.network/v1/messages").unwrap();
        assert_eq!(
            boundless_messages.base,
            "https://api.inference.boundless.network"
        );
        assert_eq!(boundless_messages.api, "anthropic-messages");
    }

    #[test]
    fn keeps_proxy_paths_and_maps_local_service_routes() {
        let proxy = parse("gateway.example/team-a/v1/chat/completions").unwrap();
        assert_eq!(proxy.base, "https://gateway.example/team-a/v1");
        assert_eq!(proxy.api, "openai-completions");

        let ollama = parse("localhost:11434/api/chat").unwrap();
        assert_eq!(ollama.id, "ollama");
        assert_eq!(ollama.base, "http://localhost:11434/v1");
        assert_eq!(ollama.api, "openai-completions");

        assert_eq!(
            parse("localhost:11434").unwrap().base,
            "http://localhost:11434/v1"
        );
        assert_eq!(
            parse("localhost:1234").unwrap().base,
            "http://localhost:1234/v1"
        );
        assert_eq!(
            parse("http://127.0.0.1:8000").unwrap().base,
            "http://127.0.0.1:8000/v1"
        );
        assert_eq!(
            parse("http://127.0.0.1:8000/custom").unwrap().base,
            "http://127.0.0.1:8000/custom"
        );
        assert_eq!(
            parse("http://host:8000/v1").unwrap().base,
            "http://host:8000/v1"
        );

        let studio = parse("http://[::1]:1234/v1/models").unwrap();
        assert_eq!(studio.id, "lmstudio");
        assert_eq!(studio.base, "http://[::1]:1234/v1");

        let gemini = parse("generativelanguage.googleapis.com/v1beta").unwrap();
        assert_eq!(gemini.id, "google");
        assert_eq!(
            gemini.base,
            "https://generativelanguage.googleapis.com/v1beta"
        );
        assert_eq!(gemini.api, "google-generative-ai");

        let anthropic = parse("https://api.anthropic.com/v1/messages").unwrap();
        assert_eq!(anthropic.base, "https://api.anthropic.com");
        assert_eq!(anthropic.api, "anthropic-messages");
    }

    #[test]
    fn rejects_ambiguous_or_credential_bearing_endpoint_text_without_echoing_it() {
        for input in [
            "https://user:private-value@example.test/v1",
            "https://example.test/v1?key=private-value",
            "https://example.test/v1#private-value",
            "https://two words.test/v1",
            "https://example.test/v1\nother",
            "https://api.openai.com/custom/v1",
            "https:////api.openai.com/v1",
            "https://example.test\\@evil.test/v1",
            "api.openai.com\\@evil.test/v1",
            "unknown service",
            "!!!",
        ] {
            let error = parse(input).unwrap_err();
            assert!(!error.contains("private-value"));
            assert!(!error.contains("two words"));
        }
        let local_http = parse("http://my-llm.local:8000/v1/chat/completions").unwrap();
        assert_eq!(local_http.base, "http://my-llm.local:8000/v1");
        for input in ["pi-virtual", "free-pi", "radius"] {
            assert!(provider_id(input).is_err());
            assert!(parse(input).is_err());
        }
        assert!(provider_id("freepi").is_err());
        assert!(parse("freepi").is_err());
        assert!(provider_id("!!!").is_err());
        for name in ["../../x", "./x", "/", "a/../.."] {
            assert!(provider_id(name).map_or(true, |id| !id.is_empty()), "{name}");
        }
        assert_eq!(parse("Firework").unwrap(), builtin("fireworks").unwrap());
        assert_eq!(provider_id("unknown").unwrap(), "unknown");
    }

    #[test]
    fn extracts_plain_and_wrapped_api_keys_and_rejects_shell_text() {
        for (input, expected) in [
            ("sk-example", "sk-example"),
            ("  'sk-example'  ", "sk-example"),
            ("Bearer sk-example", "sk-example"),
            ("Authorization: Bearer sk-example", "sk-example"),
            ("Authorization: Bearer 'sk-example'", "sk-example"),
            ("Authorization: Bearer YWJjZA==", "YWJjZA=="),
            ("x-api-key: sk-example", "sk-example"),
            ("OPENAI_API_KEY=sk-example", "sk-example"),
            ("OPENAI_API_KEY = sk-example", "sk-example"),
            ("export OPENAI_API_KEY=sk-example", "sk-example"),
            ("OPENAI_API_KEY='sk-example'", "sk-example"),
            ("opaque=key", "opaque=key"),
            ("YWJjZA==", "YWJjZA=="),
            ("   ", ""),
        ] {
            assert_eq!(api_key(input).unwrap(), expected);
        }
        for input in [
            "$(cat secret-file)",
            "`cat secret-file`",
            "!secret",
            "Bearer",
            "Authorization: Bearer",
            "https://example.test/v1",
            "key with spaces",
            "key'with-quote",
            "OPENAI_API_KEY=",
            "'",
            "\"",
            "key\nsecond-line",
            "key\u{1b}[31m",
        ] {
            let error = api_key(input).unwrap_err();
            assert!(!error.contains(input.trim()));
        }
    }

    #[test]
    fn provider_aliases_and_api_override_are_normalized_without_internal_ids() {
        assert_eq!(provider_id("OpenAI"), Ok("openai".into()));
        assert_eq!(provider_id("Ollama"), Ok("ollama".into()));
        assert_eq!(provider_id("LM Studio"), Ok("lmstudio".into()));

        let endpoint = parse("https://example.test/proxy/v1/models").unwrap();
        let anthropic = with_api(&endpoint, "anthropic-messages");
        assert_eq!(anthropic.id, endpoint.id);
        assert_eq!(anthropic.base, "https://example.test/proxy");
        assert_eq!(anthropic.api, "anthropic-messages");
        let openai = with_api(&anthropic, "openai-completions");
        assert_eq!(openai.base, "https://example.test/proxy/v1");
    }

    #[test]
    fn things_pasted_in_the_wrong_place_are_named() {
        for text in ["htps://api.example.com", "https://api.example.com/v1?key=x", "sk-bad"] {
            assert!(parse(text).is_err() && address_problem(text).is_some(), "{text}");
        }
        for text in ["https://api.example.com/v1", "localhost:1234", "groq"] {
            assert_eq!(address_problem(text), None, "{text}");
        }
        assert!(key_problem("https://api.example.com").is_some());
        assert_eq!(key_problem("sk-good"), None);
    }

    #[test]
    fn a_key_with_dots_or_slashes_is_not_taken_for_a_host_name() {
        for key in [
            "0123456789abcdef0123456789abcdef.AbCdEfGhIjKlMnOp",
            "AQ.Ab8RN6Kx9fQ2mZpLq7TtUv3W",
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2lnbmF0dXJl",
            "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
        ] {
            assert!(super::looks_like_key(key), "{key}");
            assert!(parse(key).is_err(), "{key}");
            assert!(super::address_problem(key).is_some_and(|note| note.contains("API key")), "{key}");
        }
        for address in ["box.local:8000", "my-server:8000", "api.example.com/v1", "meta-llama/Llama-3.1-8B-Instruct"] {
            assert!(!super::looks_like_key(address), "{address}");
            assert!(parse(address).is_ok() || address.starts_with("meta"), "{address}");
        }
    }

    #[test]
    fn every_address_gets_a_provider_name() {
        assert_eq!(parse("http://[::]:8000/v1").unwrap().id, "local-8000");
        assert_eq!(parse("http://0.0.0.0:11434/v1").unwrap().id, "ollama");
        assert!(!parse("http://[::ffff:0:0]/v1").unwrap().id.is_empty());
    }

    #[test]
    fn invisible_and_non_ascii_characters_do_not_end_up_in_a_saved_key() {
        assert_eq!(api_key("\u{feff}sk-or-v1-abc\u{200b}def").as_deref(), Ok("sk-or-v1-abcdef"));
        for key in ["sk-or-v1-abc\u{2026}def", "sk-abc\u{202e}def", "sk-ключ"] {
            assert!(api_key(key).is_err(), "{key}");
        }
    }

    #[test]
    fn documented_addresses_become_working_ones() {
        let gateway = parse("https://api.example.com/anthropic").unwrap();
        assert_eq!((gateway.id.as_str(), gateway.api), ("example", "anthropic-messages"));
        assert_eq!(parse("https://api.example.com/anthropic/v1/messages").unwrap(), gateway);
        let bare = parse("https://api.example.com/openai").unwrap();
        let tried: Vec<_> = super::alternatives(&bare).into_iter().map(|e| (e.base, e.api)).collect();
        assert_eq!(tried[0], ("https://api.example.com/openai/v1".into(), "openai-completions"));
        assert_eq!(tried[1], ("https://api.example.com/openai".into(), "anthropic-messages"));
        assert_eq!(super::alternatives(&parse("https://api.example.com/v1").unwrap()).len(), 1);
        assert!(super::alternatives(&builtin("openai").unwrap()).is_empty());
        assert!(super::is_local(&parse("localhost:8080").unwrap()) && !super::is_local(&bare));
        for (url, clear) in [
            ("http://203.0.113.7:8000/v1", true), ("http://api.example.com/v1", true), ("http://[2001:db8::1]/v1", true),
            ("https://api.example.com/v1", false), ("http://localhost:1234", false), ("http://192.168.1.5:11434", false),
            ("http://100.64.0.1:8000", false), ("http://gpu-box:8000", false), ("http://nas.lan", false), ("http://[::1]:80", false),
        ] {
            assert_eq!(super::crosses_internet_in_clear(&url::Url::parse(url).unwrap()), clear, "{url}");
        }
    }

    #[test]
    fn endpoint_contract_has_plain_owned_fields() {
        let endpoint: Endpoint = parse("http://127.0.0.1:8000/v1").unwrap();
        assert_eq!(endpoint.base, "http://127.0.0.1:8000/v1");
    }
}
