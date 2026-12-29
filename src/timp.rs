//! Built-in TIMP (TEE Inference Marketplace Protocol) OpenAI-compatible provider.
//!
//! Routes OpenAI Chat Completions (`stream: true`, full tool calling) through the
//! local `timp up` buyer proxy, which handles TEE attestation and on-chain USDC
//! payment channels transparently. `timp_proxy` starts that proxy.

use crate::Error;
use json::{JsonValue as Value, object};
use std::{path::Path, sync::{LazyLock, Mutex}};

pub(crate) const ID: &str = "timp";
pub(crate) const ALIAS: &str = "tee";
pub(crate) const DISPLAY_NAME: &str = "TIMP (TEE Inference)";
pub(crate) const DEFAULT_PROXY_URL: &str = "http://127.0.0.1:8787/v1";
const DEFAULT_MODEL: &str = "Jaython/Qwen4-35B-A3B-FP8-Uncensored";
pub(crate) const DEFAULT_MARKET_ADDRESS: &str = "0x15753349264a3b813348ce38493f13859ab264f4";
pub(crate) const DEFAULT_MAINNET_POLICY: &str = include_str!("timp_mainnet_policy.json");
/// Stands for "the user chose no token", also in `auth.json`. A proxy that Typo starts has a
/// random token instead.
pub(crate) const DEFAULT_API_KEY: &str = "timp-local";
/// Starts every TIMP error that a repetition cannot fix, or that must not be repeated because the
/// request may be paid. `retry` gives up when it sees this.
pub(crate) const FINAL: &str = "TIMP: ";
/// Starts the error of a request that the proxy got and did not finish answering. `retry` always repeats
/// it within its limits, because a repetition with the same `Idempotency-Key` costs nothing more.
pub(crate) const BROKE_OFF: &str = "The TIMP answer broke off and may already be paid: ";

/// A network that Typo knows. Everything that names a network, its USDC, explorer, node or payment
/// contract takes it from here.
#[derive(Debug, PartialEq)]
pub(crate) struct Network {
    pub chain_id: u64,
    pub name: &'static str,
    pub usdc: &'static str,
    pub explorer: &'static str,
    pub rpc_url: &'static str,
    /// The payment contract (`DeliveryChannel`) if `TIMP_CONTRACT_ADDRESS` is not set.
    default_contract: Option<&'static str>,
}

pub(crate) static BASE_SEPOLIA: Network = Network {
    chain_id: 84_532,
    name: "Base Sepolia",
    usdc: "0x036CbD53842c5426634e7929541eC2318f3dCF7e",
    explorer: "https://sepolia.basescan.org",
    rpc_url: "https://sepolia.base.org",
    default_contract: Some("0xA54538446Add7a6cCbb62087eA9a433eA712806e"),
};

pub(crate) static BASE: Network = Network {
    chain_id: 8_453,
    name: "Base",
    usdc: "0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913",
    explorer: "https://basescan.org",
    rpc_url: "https://base-rpc.publicnode.com",
    default_contract: Some("0xb93dd3c9570d60fa8cf316b9cdf8a73430aba7d2"),
};

impl Network {
    pub(crate) fn of(chain_id: u128) -> Option<&'static Network> {
        [&BASE_SEPOLIA, &BASE].into_iter().find(|n| u128::from(n.chain_id) == chain_id)
    }

    pub(crate) fn default_contract(&self) -> Result<&'static str, String> {
        self.default_contract
            .ok_or_else(|| format!("set TIMP_CONTRACT_ADDRESS to the payment contract on {}", self.name))
    }

    /// `TIMP_CONTRACT_ADDRESS` (`set`), else the default of this network. A value that is not an
    /// address gives nothing, so that it never stands for another contract.
    pub(crate) fn contract(&self, set: Option<&str>) -> Result<String, String> {
        match set {
            None => self.default_contract().map(str::to_owned),
            Some(address)
                if address.strip_prefix("0x").is_some_and(|hex| {
                    hex.len() == 40 && hex.bytes().all(|b| b.is_ascii_hexdigit())
                }) =>
            {
                Ok(address.to_owned())
            }
            Some(_) => Err("TIMP_CONTRACT_ADDRESS is not an address (0x and 40 hex characters)".into()),
        }
    }

    /// Refuse when the node is on another network than the one shown to the user.
    pub(crate) fn check_chain(&self, actual: u128, rpc: &str) -> Result<(), String> {
        if actual == u128::from(self.chain_id) {
            return Ok(());
        }
        Err(format!("RPC ({rpc}) returned chain_id {actual}, expected {} ({})", self.chain_id, self.name))
    }
}

/// What Typo adds to the environment of a proxy that it starts, for the payment contract. `set` is
/// `TIMP_CONTRACT_ADDRESS`, `market` whether an open market is set. `network` is asked only if needed.
pub(crate) fn proxy_contract(
    set: Option<&str>,
    market: bool,
    network: impl FnOnce() -> Result<&'static Network, String>,
) -> Result<Vec<(&'static str, String)>, String> {
    let sepolia = |address: &str| {
        BASE_SEPOLIA.default_contract.is_some_and(|known| known.eq_ignore_ascii_case(address))
    };
    match set {
        Some(address) => {
            if sepolia(address) && network()? == &BASE {
                return Err("TIMP_CONTRACT_ADDRESS is the Base Sepolia contract. Set it to the payment contract on Base".into());
            }
            Ok(Vec::new())
        }
        None if market => Ok(Vec::new()),
        None => {
            let network = network()?;
            // The proxy must refuse a node on another chain than the one of this contract.
            Ok(vec![
                ("TIMP_CONTRACT_ADDRESS", network.default_contract()?.to_owned()),
                ("TIMP_EXPECTED_CHAIN_ID", network.chain_id.to_string()),
            ])
        }
    }
}

/// The value of an environment variable, without one that is empty.
pub(crate) fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

/// The network of `TIMP_EXPECTED_CHAIN_ID` (`expected`), else of the chain that the node of
/// `TIMP_RPC_URL` reports (`node`, `None` when that is not set), else Base.
pub(crate) fn choose_network(
    expected: Option<&str>,
    node: Option<impl FnOnce() -> Result<u128, String>>,
) -> Result<&'static Network, String> {
    if let Some(text) = expected {
        return text.parse::<u128>().ok().and_then(Network::of).ok_or_else(|| {
            format!("TIMP_EXPECTED_CHAIN_ID is \"{text}\". Use 8453 (Base) or 84532 (Base Sepolia)")
        });
    }
    let Some(node) = node else { return Ok(&BASE) };
    let chain = node()?;
    Network::of(chain).ok_or_else(|| {
        format!("the node of TIMP_RPC_URL is on chain_id {chain}. TIMP works on 8453 (Base) and 84532 (Base Sepolia)")
    })
}

pub(crate) fn is_timp_provider(provider: &str) -> bool {
    provider.eq_ignore_ascii_case(ID) || provider.eq_ignore_ascii_case(ALIAS)
}

pub(crate) fn normalize_provider_name(provider: &str) -> &str {
    if is_timp_provider(provider) {
        ID
    } else {
        provider
    }
}

/// TIMP is hidden until asked for: `--timp`, `TYPO_TIMP=1`, or a wallet, token or proxy
/// address already set up on this computer. `--provider timp` and `typo timp` always work.
pub(crate) fn enabled() -> bool {
    static ASKED: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        std::env::args_os().any(|arg| arg == "--timp")
            || std::env::var("TYPO_TIMP").is_ok_and(|v| v.trim() == "1")
    });
    *ASKED || is_configured()
}

/// Return true only when TIMP has been explicitly configured in the environment
/// (`TIMP_API_KEY` / `TIMP_PROXY_URL`) or initialized locally via `typo timp setup`
/// (`~/.typo/timp/wallet.key` or `~/.typo/timp/proxy.token`).
pub(crate) fn is_configured() -> bool {
    for var in ["TIMP_API_KEY", "TIMP_PROXY_URL"] {
        if std::env::var(var)
            .ok()
            .is_some_and(|v| !v.trim().is_empty())
        {
            return true;
        }
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let dir = std::path::PathBuf::from(home).join(".typo").join("timp");
        if dir.join("wallet.key").is_file() || dir.join("proxy.token").is_file() {
            return true;
        }
    }
    false
}

/// Normalize a user-supplied proxy URL so it always ends with `/v1`.
pub(crate) fn normalize_base_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return DEFAULT_PROXY_URL.to_owned();
    }
    if trimmed.ends_with("/v1") {
        trimmed.to_owned()
    } else {
        format!("{trimmed}/v1")
    }
}

/// OpenAI-compatible `/v1` base URL for the local TIMP proxy.
pub(crate) fn base_url() -> String {
    match std::env::var("TIMP_PROXY_URL") {
        Ok(raw) if !raw.trim().is_empty() => normalize_base_url(&raw),
        _ => DEFAULT_PROXY_URL.to_owned(),
    }
}

/// Does Typo run the proxy at `url` itself? Not when the user names an address, in
/// `TIMP_PROXY_URL` or as `baseUrl` in `models.json`.
pub(crate) fn manages(url: &str) -> bool {
    url.trim_end_matches('/') == DEFAULT_PROXY_URL
        && !std::env::var("TIMP_PROXY_URL").is_ok_and(|v| !v.trim().is_empty())
}

/// Bearer token sent to the local TIMP proxy:
/// `TIMP_API_KEY` env var if set, else `~/.typo/timp/proxy.token` if present, else `"timp-local"`.
pub(crate) fn api_key() -> String {
    if let Ok(raw) = std::env::var("TIMP_API_KEY") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let token_path = std::path::PathBuf::from(home)
            .join(".typo")
            .join("timp")
            .join("proxy.token");
        if let Ok(raw) = std::fs::read_to_string(&token_path) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                return trimmed.to_owned();
            }
        }
    }
    DEFAULT_API_KEY.to_owned()
}

/// A token saved by `/login`, or the proxy's current one when the prompt was left blank.
pub(crate) fn token_or_local(saved: Option<String>) -> String {
    saved
        .filter(|key| !key.is_empty() && key != DEFAULT_API_KEY)
        .unwrap_or_else(api_key)
}

/// JSON-RPC URL: `TIMP_RPC_URL`, else the public node of `TIMP_EXPECTED_CHAIN_ID`, else of Base.
pub(crate) fn rpc_url() -> String {
    setting("TIMP_RPC_URL").unwrap_or_else(|| {
        setting("TIMP_EXPECTED_CHAIN_ID")
            .and_then(|id| id.parse::<u128>().ok())
            .and_then(Network::of)
            .unwrap_or(&BASE)
            .rpc_url
            .to_owned()
    })
}

/// Write the bundled Base mainnet market policy to `dir/market-policy-8453.json` when missing or changed.
pub(crate) fn ensure_default_policy(dir: &Path) -> Result<std::path::PathBuf, Error> {
    let path = dir.join("market-policy-8453.json");
    if std::fs::read_to_string(&path).ok().as_deref() != Some(DEFAULT_MAINNET_POLICY) {
        std::fs::create_dir_all(dir)?;
        std::fs::write(&path, DEFAULT_MAINNET_POLICY)?;
    }
    Ok(path)
}

/// Redact embedded API keys, credentials, query strings, and paths from an RPC URL,
/// returning only `scheme://host` (preserving port if present).
pub(crate) fn redact_rpc_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some((scheme, rest)) = trimmed.split_once("://") {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        let host = authority
            .rsplit_once('@')
            .map(|(_, h)| h)
            .unwrap_or(authority);
        if !scheme.is_empty() && !host.is_empty() {
            return format!("{scheme}://{host}");
        }
    }
    "<redacted-rpc-url>".to_owned()
}

/// Is `url` on this computer?
pub(crate) fn is_local(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|url| match url.host() {
        Some(url::Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    })
}

/// Shorten every address in `text` to scheme and host, because the rest can hold a key.
pub(crate) fn redact_node(text: &str) -> String {
    text.split(' ')
        .map(|word| match word.find("://") {
            Some(at) => {
                let from = word[..at].trim_end_matches(|c: char| c.is_ascii_alphanumeric()).len();
                format!("{}{}", &word[..from], redact_rpc_url(&word[from..]))
            }
            None => word.to_owned(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// What an error answer of the proxy means for the user. `None` for errors that may pass.
pub(crate) fn explain_error(status: u16, body: &str, may_be_paid: bool) -> Option<String> {
    let error = &json::parse(body).unwrap_or(Value::Null)["error"];
    let detail = redact_node(error["message"].as_str().unwrap_or("no reason given"));
    let meaning = match error["type"].as_str().unwrap_or("") {
        _ if may_be_paid => "this request may already be paid, so Typo did not repeat it",
        "insufficient_balance" => "the wallet is empty or holds too little. Add USDC and a little ETH: /timp fund",
        "insufficient_budget" => "the spending limit is reached. TIMP_BUDGET_USD limits deposits and TIMP_DAILY_USD limits a day",
        "model_not_found" => "no provider found for this model",
        "idempotency_conflict" => "the provider or its rules changed after this request was sent. It may already be paid",
        _ if status == 401 => "the proxy does not accept the token. Check TIMP_API_KEY or /login",
        _ => return None,
    };
    Some(format!("{FINAL}{meaning}. ({detail})"))
}

/// May this failed request be paid? Then nothing may send it again in a changed form, because that
/// would be a new request with its own price.
pub(crate) fn keep_request(error: &str) -> bool {
    error.starts_with(FINAL) || error.starts_with(BROKE_OFF)
}

/// A request that may cost money. It keeps its `Idempotency-Key` until it is answered, so that
/// every repetition of the same request, by whatever part of Typo, is paid at most once.
pub(crate) struct PaidRequest {
    pub key: String,
}

struct Unanswered {
    request: u64,
    key: String,
    /// Two equal requests at the same time are two requests.
    running: bool,
    /// A message says that the cost of this request is unknown.
    unknown: bool,
}

static UNANSWERED: Mutex<Vec<Unanswered>> = Mutex::new(Vec::new());
const MAX_UNANSWERED: usize = 256;

impl PaidRequest {
    pub(crate) fn begin(session: Option<&str>, body: &str) -> Result<Self, Error> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        (session, body).hash(&mut hasher);
        let request = hasher.finish();
        let mut list = UNANSWERED.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(known) = list.iter_mut().find(|r| r.request == request && !r.running) {
            known.running = true;
            return Ok(Self { key: known.key.clone() });
        }
        let mut random = [0u8; 16];
        getrandom::getrandom(&mut random).map_err(|e| format!("Failed to generate a request key: {e}"))?;
        // Every program with this wallet shares its keys, hence the prefix.
        let key = format!("typo-{:032x}", u128::from_be_bytes(random));
        if list.len() >= MAX_UNANSWERED
            && let Some(oldest) = list.iter().position(|r| !r.running)
        {
            list.remove(oldest);
        }
        list.push(Unanswered { request, key: key.clone(), running: true, unknown: false });
        Ok(Self { key })
    }

    /// The answer is here, so an equal request from now on is a new one. Returns the change of the
    /// number of unknown costs: an earlier failure of this request is no longer one.
    pub(crate) fn answered(&self) -> i64 {
        let mut list = UNANSWERED.lock().unwrap_or_else(|e| e.into_inner());
        let known = list.iter().position(|r| r.key == self.key).map(|at| list.remove(at));
        -i64::from(known.is_some_and(|r| r.unknown))
    }

    /// The request may be paid, but nothing says what it cost. Returns the change of the number of
    /// unknown costs: all failures of one request count once.
    pub(crate) fn cost_unknown(&self) -> i64 {
        let mut list = UNANSWERED.lock().unwrap_or_else(|e| e.into_inner());
        let first = list.iter_mut().find(|r| r.key == self.key && !r.unknown);
        first.map_or(0, |r| { r.unknown = true; 1 })
    }
}

impl Drop for PaidRequest {
    fn drop(&mut self) {
        let mut list = UNANSWERED.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(known) = list.iter_mut().find(|r| r.key == self.key) {
            known.running = false;
        }
    }
}

/// How many answers in `usage` have an unknown cost. An answer that settles an earlier unknown cost
/// counts as -1, so that sums are right. Sessions of older versions do not have the field.
pub(crate) fn unknown(usage: &Value) -> i64 {
    usage["timpUnknown"].as_f64().unwrap_or(0.) as i64
}

pub(crate) fn add_unknown(total: &mut Value, usage: &Value) {
    let sum = unknown(total) + unknown(usage);
    if sum != 0 || total.has_key("timpUnknown") {
        total["timpUnknown"] = sum.into();
    }
}

/// `0.000412` for 412 micro-USDC. Two decimals at least.
pub(crate) fn format_usdc(micro: u64) -> String {
    let text = format!("{}.{:06}", micro / 1_000_000, micro % 1_000_000);
    let keep = text.trim_end_matches('0').len().max(text.len() - 4);
    text[..keep].to_owned()
}

/// The models that a market policy approves. Nobody can sell this buyer another one.
fn policy_models(policy: &str) -> Vec<String> {
    json::parse(policy).map_or(Vec::new(), |p| p["models"].entries().map(|(id, _)| id.to_owned()).collect())
}

/// Do the settings name sellers? Without them a proxy that Typo starts uses the bundled market.
pub(crate) fn has_own_provider() -> bool {
    ["TIMP_PROVIDERS", "TIMP_REGISTRY_PATH", "TIMP_REGISTRY_URL", "TIMP_MARKET_ADDRESS"]
        .into_iter()
        .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
}

/// The models of the file in `TIMP_MARKET_POLICY`, else the bundled Base mainnet policy. None
/// when the user names the sellers or runs the proxy: the bundled policy says nothing about those.
fn approved_models() -> &'static [String] {
    static MODELS: LazyLock<Vec<String>> = LazyLock::new(|| {
        match setting("TIMP_MARKET_POLICY") {
            Some(path) => std::fs::read_to_string(path).map_or(Vec::new(), |text| policy_models(&text)),
            None if has_own_provider() || !manages(&base_url()) => Vec::new(),
            None => policy_models(DEFAULT_MAINNET_POLICY),
        }
    });
    &MODELS
}

pub(crate) fn default_model() -> &'static str {
    approved_models().first().map_or(DEFAULT_MODEL, String::as_str)
}

/// Build a catalog model entry for the TIMP OpenAI-compatible proxy.
pub(crate) fn model_entry(base_url: &str, id: &str) -> Value {
    object! {
        id: id,
        name: id,
        api: "openai-completions",
        provider: ID,
        baseUrl: base_url,
        reasoning: true,
        input: ["text"],
        cost: {
            input: 0.30,
            output: 1.20,
            cacheRead: 0.06,
            cacheWrite: 0.0,
        },
        contextWindow: 131_072,
        maxTokens: 2_048,
        compat: {
            supportsStore: false,
            supportsDeveloperRole: false,
            supportsUsageInStreaming: true,
            supportsStrictMode: false,
            maxTokensField: "max_tokens",
        },
    }
}

/// The remembered models that the market sells, and an entry for each that is not remembered yet.
/// Without a market (`approved` is empty), all remembered models and the built-in default.
fn offered<'a>(remembered: impl Iterator<Item = &'a Value>, approved: &[String], base_url: &str) -> Vec<Value> {
    let sold = |m: &Value| approved.is_empty() || approved.iter().any(|id| m["id"] == id.as_str());
    let mut models: Vec<Value> = remembered.filter(|m| m["id"].is_string() && sold(m)).cloned().collect();
    let built_in = [DEFAULT_MODEL.to_owned()];
    let wanted = if approved.is_empty() { &built_in[..] } else { approved };
    for id in wanted.iter().rev() {
        if !models.iter().any(|m| m["id"] == id.as_str()) {
            models.insert(0, model_entry(base_url, id));
        }
    }
    models
}

/// Register the built-in `timp` provider and default/cached models into the catalog config.
pub(crate) fn restore(_dir: &Path, store: &Value, config: &mut Value) -> Result<(), Error> {
    let url = base_url();
    let cfg = &mut config["providers"][ID];
    if !cfg["baseUrl"].is_string() {
        cfg["baseUrl"] = url.as_str().into();
    }
    if !cfg["api"].is_string() {
        cfg["api"] = "openai-completions".into();
    }
    if !cfg["name"].is_string() {
        cfg["name"] = DISPLAY_NAME.into();
    }
    let active_base = cfg["baseUrl"].as_str().unwrap_or(&url).to_owned();

    // A proxy that `models.json` names sells what it sells.
    let approved = if setting("TIMP_MARKET_POLICY").is_none() && !manages(&active_base) {
        &[]
    } else {
        approved_models()
    };
    let mut models = offered(store[ID]["models"].members(), approved, &active_base);
    models.retain(|m| !cfg["models"].members().any(|d| d["id"] == m["id"]));
    for m in &mut models {
        crate::catalog::literal_remote_headers(m);
        m["provider"] = ID.into();
        m["baseUrl"] = active_base.as_str().into();
        if !m["api"].is_string() {
            m["api"] = "openai-completions".into();
        }
    }
    models.extend(cfg["models"].members().cloned());
    cfg["models"] = models.into();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_market_policy_names_the_models() {
        assert_eq!(policy_models(r#"{"models": {"A/One": {}, "B/Two": {}}}"#), ["A/One", "B/Two"]);
        for text in ["", "{}", r#"{"models": []}"#, "no json"] {
            assert!(policy_models(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn a_model_that_the_market_does_not_sell_is_forgotten() {
        let remembered = [model_entry("http://x", DEFAULT_MODEL), model_entry("http://x", "B/Two")];
        let ids = |approved: &[String]| -> Vec<String> {
            offered(remembered.iter(), approved, "http://x").iter().map(|m| m["id"].to_string()).collect()
        };
        assert_eq!(ids(&["A/One".into(), "B/Two".into()]), ["A/One", "B/Two"]);
        assert_eq!(ids(&[]), [DEFAULT_MODEL, "B/Two"]);
    }

    #[test]
    fn a_request_keeps_its_key_until_it_is_answered() {
        let begin = |body: &str| PaidRequest::begin(Some("key-test"), body).unwrap();
        let first = begin("a");
        let key = first.key.clone();
        assert_ne!(begin("a").key, key, "two equal requests at the same time are two requests");
        assert_ne!(begin("b").key, key);
        drop(first);
        let retry = begin("a");
        assert_eq!(retry.key, key, "a failed request is repeated with its key");
        assert_eq!((retry.cost_unknown(), retry.cost_unknown()), (1, 0), "one request has one unknown cost");
        assert_eq!(retry.answered(), -1, "the answer names the cost");
        drop(retry);
        assert_ne!(begin("a").key, key, "an answered request is over");
    }

    #[test]
    fn proxy_errors_say_what_is_missing() {
        let body = |kind: &str| object! {error: {message: "node https://n.example/v2/SECRET", "type": kind}}.dump();
        for (status, kind, text) in [
            (402, "insufficient_balance", "wallet is empty"),
            (402, "insufficient_budget", "spending limit"),
            (404, "model_not_found", "no provider found"),
            (401, "authentication_error", "does not accept the token"),
        ] {
            let error = explain_error(status, &body(kind), false).unwrap();
            assert!(error.starts_with(FINAL) && error.contains(text) && !error.contains("SECRET"), "{error}");
        }
        assert_eq!(explain_error(502, &body("upstream_error"), false), None);
        assert!(explain_error(502, &body("upstream_error"), true).unwrap().contains("may already be paid"));
    }

    #[test]
    fn an_address_after_other_letters_is_shortened() {
        for before in ["\u{201c}", "\u{8bf7}\u{770b}", "h\u{208}"] {
            let text = format!("see {before}https://user:pw@rpc.example/v2/SECRET");
            let short = redact_node(&text);
            assert!(short.starts_with("see ") && short.ends_with("https://rpc.example"), "{short}");
        }
    }

    #[test]
    fn the_network_is_the_expected_one_else_the_one_of_the_node() {
        let choose = |expected: Option<&str>, node: Option<u128>| choose_network(expected, node.map(|chain| move || Ok(chain)));
        assert_eq!(choose(None, None), Ok(&BASE));
        assert_eq!(choose(None, Some(8453)), Ok(&BASE));
        assert_eq!(choose(None, Some(84532)), Ok(&BASE_SEPOLIA));
        assert_eq!(choose(Some("8453"), None), Ok(&BASE));
        assert_eq!(choose(Some("84532"), Some(8453)), Ok(&BASE_SEPOLIA), "the setting counts");
        for bad in ["1", "base", "0x2105"] {
            assert!(choose(Some(bad), Some(8453)).unwrap_err().contains("TIMP_EXPECTED_CHAIN_ID"));
        }
        assert!(choose(None, Some(1)).unwrap_err().contains("chain_id 1"));
        let down = choose_network(None, Some(|| Err("down".to_owned())));
        assert_eq!(down, Err("down".to_owned()));
    }

    #[test]
    fn another_chain_is_refused() {
        assert!(BASE.check_chain(8453, "node").is_ok());
        let error = BASE.check_chain(84532, "node").unwrap_err();
        assert!(error.contains("84532") && error.contains("expected 8453 (Base)"), "{error}");
        assert!(BASE_SEPOLIA.check_chain(8453, "node").is_err());
    }

    #[test]
    fn base_has_default_contract() {
        assert_eq!(BASE.default_contract().unwrap(), "0xb93dd3c9570d60fa8cf316b9cdf8a73430aba7d2");
        assert_eq!(BASE.contract(None).unwrap(), "0xb93dd3c9570d60fa8cf316b9cdf8a73430aba7d2");
        let set = format!("0x{}", "ab".repeat(20));
        assert_eq!(BASE.contract(Some(&set)), Ok(set.clone()));
        assert_eq!(BASE_SEPOLIA.contract(Some(&set)), Ok(set));
        assert!(BASE_SEPOLIA.contract(Some("junk")).is_err());
        assert!(BASE_SEPOLIA.contract(None).unwrap().starts_with("0xA545"));
    }

    #[test]
    fn a_proxy_gets_the_contract_and_the_chain_of_its_network() {
        let sepolia = "0xA54538446Add7a6cCbb62087eA9a433eA712806e";
        let base = "0xb93dd3c9570d60fa8cf316b9cdf8a73430aba7d2";
        assert_eq!(
            proxy_contract(None, false, || Ok(&BASE_SEPOLIA)),
            Ok(vec![("TIMP_CONTRACT_ADDRESS", sepolia.to_owned()), ("TIMP_EXPECTED_CHAIN_ID", "84532".to_owned())])
        );
        assert_eq!(
            proxy_contract(None, false, || Ok(&BASE)),
            Ok(vec![("TIMP_CONTRACT_ADDRESS", base.to_owned()), ("TIMP_EXPECTED_CHAIN_ID", "8453".to_owned())])
        );
        assert!(proxy_contract(Some(sepolia), false, || Ok(&BASE)).unwrap_err().contains("Base Sepolia contract"));
        assert!(proxy_contract(Some(&sepolia.to_lowercase()), true, || Ok(&BASE)).is_err());
        assert_eq!(proxy_contract(Some(sepolia), false, || Ok(&BASE_SEPOLIA)), Ok(Vec::new()));
        assert_eq!(proxy_contract(Some("0x1"), false, || Err("not asked".to_owned())), Ok(Vec::new()));
        assert_eq!(proxy_contract(None, true, || Err("not asked".to_owned())), Ok(Vec::new()));
    }

    #[test]
    fn small_amounts_are_not_rounded_away() {
        for (micro, text) in [(0, "0.00"), (412, "0.000412"), (4_980_000, "4.98"), (1_500_000, "1.50"), (12_000_001, "12.000001")] {
            assert_eq!(format_usdc(micro), text);
        }
    }
}
