//! `typo timp` wallet onboarding, QR-code funding, status, and withdraw CLI.

use crate::{
    Error,
    timp::{self, Network},
    timp_proxy::Endpoint,
};
use json::{JsonValue as Value, object};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{ExitCode, Stdio},
};

const NOT_RUNNING: &str = "Typo starts it when you use the TIMP provider.";

const HELP: &str = "Usage:
  typo timp setup                     Install verifier (if needed), create/show wallet, QR code, and balances
  typo timp fund                      Alias for `typo timp setup`
  typo timp status                    Show wallet address, balances, verifier, and local TIMP proxy health
  typo timp reclaim                   Reclaim expired TIMP payment channels back to your wallet
  typo timp withdraw <0xDestination>  Reclaim open channels and transfer USDC to <0xDestination>.
                                      Asks for a confirmation in the terminal
  typo timp withdraw <0xDestination> --dry-run

Environment:
  TIMP_PROXY_URL   Address of a proxy that you run yourself (default: Typo starts one)
  TIMP_API_KEY     Token of your own proxy. Without TIMP_PROXY_URL, Typo looks for it on port 8787
  TIMP_RPC_URL     RPC URL (default: https://base-rpc.publicnode.com for Base, or https://sepolia.base.org for 84532)
  TIMP_EXPECTED_CHAIN_ID
                   8453 (Base, default) or 84532 (Base Sepolia). Else the chain of TIMP_RPC_URL, else 8453
  TIMP_CONTRACT_ADDRESS
                   Payment contract (defaults to Base mainnet MarketChannel)
  TIMP_PYTHON      Optional Python interpreter with `eth_account` / `web3` installed";

pub(crate) fn run(args: Vec<String>) -> Result<ExitCode, Error> {
    let Some(sub) = args.first().map(String::as_str) else {
        println!("{HELP}");
        return Ok(ExitCode::SUCCESS);
    };
    match sub {
        "-h" | "--help" | "help" => {
            println!("{HELP}");
            Ok(ExitCode::SUCCESS)
        }
        // These take no argument. One that is not understood must not start an install or send money.
        "setup" | "fund" | "status" | "reclaim" if args.len() > 1 => {
            if args[1..].iter().any(|arg| matches!(arg.as_str(), "-h" | "--help")) {
                println!("{HELP}");
                return Ok(ExitCode::SUCCESS);
            }
            Err(format!(
                "Unexpected argument \"{}\". `typo timp {sub}` takes none, so nothing was done. Run `typo timp --help` for usage.",
                args[1]
            )
            .into())
        }
        "setup" | "fund" => run_setup(),
        "status" => run_status(),
        "reclaim" => run_reclaim(),
        "withdraw" => run_withdraw(&args[1..]),
        other => Err(format!(
            "Unknown timp subcommand \"{other}\". Run `typo timp --help` for usage."
        )
        .into()),
    }
}

fn home_dir() -> Result<PathBuf, Error> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .ok_or_else(|| "Could not determine home directory ($HOME is not set)".into())
}

pub(crate) fn wallet_dir() -> Result<PathBuf, Error> {
    Ok(home_dir()?.join(".typo").join("timp"))
}

fn wallet_key_path() -> Result<PathBuf, Error> {
    Ok(wallet_dir()?.join("wallet.key"))
}

fn sha256(data: &[u8]) -> [u8; 32] {
    const H_INIT: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];

    let mut h = H_INIT;
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

pub(crate) fn sha256_hex(data: &[u8]) -> String {
    encode_hex(&sha256(data))
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn normalize_private_key(raw: &str) -> Result<String, Error> {
    let trimmed = raw.trim();
    let hex = trimmed.strip_prefix("0x").or_else(|| trimmed.strip_prefix("0X")).unwrap_or(trimmed);
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Invalid wallet private key (expected 64 hex characters)".into());
    }
    Ok(format!("0x{}", hex.to_ascii_lowercase()))
}

fn normalize_private_key_bytes(key_bytes: &[u8]) -> Result<String, Error> {
    let raw = std::str::from_utf8(key_bytes)
        .map_err(|_| "Invalid wallet private key (expected UTF-8 hex characters)")?;
    normalize_private_key(raw)
}

fn is_valid_eth_address(addr: &str) -> bool {
    let Some(hex) = addr.strip_prefix("0x").or_else(|| addr.strip_prefix("0X")) else {
        return false;
    };
    hex.len() == 40 && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

fn load_or_create_wallet_key_bytes() -> Result<(PathBuf, Vec<u8>, bool), Error> {
    let dir = wallet_dir()?;
    let path = dir.join("wallet.key");
    match fs::read(&path) {
        Ok(key_bytes) => {
            let _ = normalize_private_key_bytes(&key_bytes)?;
            return Ok((path, key_bytes, false));
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("Failed to read {}: {e}", path.display()).into()),
    }

    fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create {}: {e}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
    }

    let mut entropy = [0u8; 32];
    getrandom::getrandom(&mut entropy)
        .map_err(|e| format!("Failed to generate random wallet key: {e}"))?;
    let key = format!("0x{}", encode_hex(&entropy));
    let key_bytes = format!("{key}\n").into_bytes();

    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
        file.write_all(&key_bytes)
            .map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
    }
    #[cfg(not(unix))]
    {
        fs::write(&path, &key_bytes)
            .map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
    }

    Ok((path, key_bytes, true))
}

fn load_existing_wallet_key_bytes() -> Result<Option<(PathBuf, Vec<u8>)>, Error> {
    let path = wallet_key_path()?;
    match fs::read(&path) {
        Ok(key_bytes) => Ok(Some((path, key_bytes))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Failed to read {}: {e}", path.display()).into()),
    }
}

/// The address of the wallet. It is derived from the key each time: an address that is saved in a
/// file could be changed there, and money sent to it would be lost.
fn load_existing_wallet_address() -> Result<Option<(PathBuf, String)>, Error> {
    let Some((key_path, key_bytes)) = load_existing_wallet_key_bytes()? else {
        return Ok(None);
    };
    Ok(Some((key_path, derive_address_from_key_bytes(&key_bytes)?)))
}

/// Return the wallet key path, public address, and whether the wallet was newly created.
fn load_or_create_wallet_address() -> Result<(PathBuf, String, bool), Error> {
    let (key_path, key_bytes, created) = load_or_create_wallet_key_bytes()?;
    Ok((key_path, derive_address_from_key_bytes(&key_bytes)?, created))
}

fn candidate_pythons() -> Vec<String> {
    let mut candidates = Vec::new();
    if let Ok(py) = std::env::var("TIMP_PYTHON") {
        let py = py.trim().to_owned();
        if !py.is_empty() && Path::new(&py).is_absolute() {
            candidates.push(py);
        }
    }
    if let Ok(home) = home_dir() {
        let demo_py = if cfg!(windows) {
            home.join(".timp-demo/protocol/.venv/Scripts/python.exe")
        } else {
            home.join(".timp-demo/protocol/.venv/bin/python")
        };
        if demo_py.exists() {
            candidates.push(demo_py.to_string_lossy().into_owned());
        }
        let p = home.join("develop/tee-inference-marketplace-protocol/protocol/.venv/bin/python3");
        if p.exists() {
            candidates.push(p.to_string_lossy().into_owned());
        }
    }
    for sys_py in [
        "/usr/bin/python3",
        "/opt/homebrew/bin/python3",
        "/usr/local/bin/python3",
    ] {
        if Path::new(sys_py).exists() {
            candidates.push(sys_py.to_owned());
        }
    }
    candidates
}

fn run_python_helper(script: &str, stdin_payload: &str) -> Result<String, Error> {
    let mut last_err = String::new();
    for python in candidate_pythons() {
        let mut cmd = crate::process_env::command(&python);
        cmd.args(["-I", "-c", script])
            .current_dir("/")
            .env_remove("PYTHONPATH")
            .env_remove("PYTHONSTARTUP")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let Ok(mut child) = cmd.spawn() else {
            continue;
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(stdin_payload.as_bytes());
        }
        let Ok(output) = child.wait_with_output() else {
            continue;
        };
        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned());
        }
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        if !stderr.is_empty() {
            last_err = format!("{python}: {stderr}");
        }
    }
    Err(format!(
        "Could not run Python helper with `eth_account` installed. Set TIMP_PYTHON to a Python environment containing `eth-account` (e.g. `uv pip install eth-account`).\nDetails: {last_err}"
    )
    .into())
}

fn derive_eth_address(private_key: &str) -> Result<String, Error> {
    const SCRIPT: &str = "import sys\nfrom eth_account import Account\nkey = sys.stdin.read().strip()\nprint(Account.from_key(key).address)\n";
    let addr = run_python_helper(SCRIPT, private_key)?;
    if !is_valid_eth_address(&addr) {
        return Err(format!("Unexpected derived address: {addr}").into());
    }
    Ok(addr)
}

fn derive_address_from_key_bytes(key_bytes: &[u8]) -> Result<String, Error> {
    let key = normalize_private_key_bytes(key_bytes)?;
    derive_eth_address(&key)
}

fn curl_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn redact_in_text(text: &str, rpc_url: &str) -> String {
    if rpc_url.is_empty() {
        return text.to_owned();
    }
    let redacted = timp::redact_rpc_url(rpc_url);
    text.replace(rpc_url, &redacted)
}

fn http_json_rpc(rpc_url: &str, method: &str, params: Value) -> Result<Value, Error> {
    let body = object! {
        jsonrpc: "2.0",
        id: 1,
        method: method,
        params: params,
    };
    let curl_config = format!(
        "url = {}\nheader = \"Content-Type: application/json\"\ndata-raw = {}\n",
        curl_quote(rpc_url),
        curl_quote(&body.dump()),
    );
    let mut cmd = crate::process_env::command("curl");
    cmd.args([
        "--disable",
        "--silent",
        "--show-error",
        "--max-time",
        "10",
        "-K",
        "-",
    ])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(curl_config.as_bytes())?;
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        let stderr = redact_in_text(String::from_utf8_lossy(&output.stderr).trim(), rpc_url);
        return Err(format!("RPC request failed: {stderr}").into());
    }
    let mut parsed = json::parse(&String::from_utf8_lossy(&output.stdout))?;
    clean_remote(&mut parsed);
    if !parsed.is_object() {
        return Err(format!("Malformed RPC response for {method}: expected JSON object").into());
    }
    if !parsed["error"].is_null() {
        return Err(format!("RPC error: {}", parsed["error"].dump()).into());
    }
    if !parsed.has_key("result") || parsed["result"].is_null() {
        return Err(format!("Malformed RPC response for {method}: missing `result`").into());
    }
    Ok(parsed["result"].clone())
}

fn parse_hex_u128(hex: &str) -> Result<u128, Error> {
    let trimmed_raw = hex.trim();
    let s = trimmed_raw
        .strip_prefix("0x")
        .or_else(|| trimmed_raw.strip_prefix("0X"))
        .unwrap_or(trimmed_raw);
    if s.is_empty() {
        return Err(format!("Empty hex integer \"{hex}\"").into());
    }
    if !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("Invalid hex integer \"{hex}\"").into());
    }
    let trimmed = s.trim_start_matches('0');
    if trimmed.is_empty() {
        return Ok(0);
    }
    u128::from_str_radix(trimmed, 16)
        .map_err(|e| format!("Invalid hex integer \"{hex}\": {e}").into())
}

fn parse_rpc_hex_u128(val: &Value, method: &str) -> Result<u128, Error> {
    let Some(raw) = val.as_str() else {
        return Err(format!("Malformed RPC result for {method}: expected hex string").into());
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("0x") {
        return Err(
            format!("Malformed RPC result for {method}: empty hex value \"{trimmed}\"").into(),
        );
    }
    parse_hex_u128(trimmed)
}

fn format_units(amount: u128, decimals: u32, precision: usize) -> String {
    let scale = 10u128.pow(decimals);
    let whole = amount / scale;
    let frac = amount % scale;
    let frac_full = format!("{frac:0width$}", width = decimals as usize);
    let shown = &frac_full[..precision.min(frac_full.len())];
    format!("{whole}.{shown}")
}

fn rpc_chain_id(rpc_url: &str) -> Result<u128, Error> {
    let res = http_json_rpc(rpc_url, "eth_chainId", json::array![])?;
    parse_rpc_hex_u128(&res, "eth_chainId")
}

/// The network of the settings. Asks the node only when `TIMP_RPC_URL` alone says which it is.
pub(crate) fn network() -> Result<&'static Network, String> {
    let url = timp::setting("TIMP_RPC_URL");
    timp::choose_network(
        timp::setting("TIMP_EXPECTED_CHAIN_ID").as_deref(),
        url.map(|url| move || rpc_chain_id(&url).map_err(|e| e.to_string())),
    )
}

/// The payment contract of `network`.
fn contract(network: &Network) -> Result<String, String> {
    network.contract(timp::setting("TIMP_CONTRACT_ADDRESS").as_deref())
}

fn contract_line(network: &Network) -> String {
    contract(network).unwrap_or_else(|why| format!("not set ({why})"))
}

fn title(text: &str, network: Option<&Network>) -> String {
    network.map_or_else(|| text.to_owned(), |n| format!("{text} ({})", n.name))
}

/// Refuse a node on another chain than `network`. Not asked again when [`network`] just took the
/// chain from this node.
fn check_node(network: &Network, rpc_url: &str) -> Result<(), Error> {
    if timp::setting("TIMP_EXPECTED_CHAIN_ID").is_none() && timp::setting("TIMP_RPC_URL").is_some() {
        return Ok(());
    }
    network.check_chain(rpc_chain_id(rpc_url)?, &timp::redact_rpc_url(rpc_url))?;
    Ok(())
}

/// [`network`] without a request: `None` when only the node could say.
fn network_without_node() -> Option<&'static Network> {
    let node = timp::setting("TIMP_RPC_URL").map(|_| || Err(String::new()));
    timp::choose_network(timp::setting("TIMP_EXPECTED_CHAIN_ID").as_deref(), node).ok()
}

struct Balances {
    eth_wei: u128,
    usdc_units: u128,
}

fn fetch_balances(rpc_url: &str, address: &str, network: &Network) -> Result<Balances, Error> {
    check_node(network, rpc_url)?;
    let eth_res = http_json_rpc(rpc_url, "eth_getBalance", json::array![address, "latest"])?;
    let eth_wei = parse_rpc_hex_u128(&eth_res, "eth_getBalance")?;

    let addr_hex = address
        .strip_prefix("0x")
        .or_else(|| address.strip_prefix("0X"))
        .unwrap_or(address)
        .to_ascii_lowercase();
    let call_data = format!("0x70a08231000000000000000000000000{addr_hex}");
    let usdc_res = http_json_rpc(
        rpc_url,
        "eth_call",
        json::array![
            object! {
                to: network.usdc,
                data: call_data.as_str(),
            },
            "latest"
        ],
    )?;
    let usdc_units = parse_rpc_hex_u128(&usdc_res, "eth_call")?;
    Ok(Balances {
        eth_wei,
        usdc_units,
    })
}

fn http_get_json(url: &str, timeout_secs: u32) -> Result<(u16, Value, String), Error> {
    http_get_json_auth(url, None, timeout_secs)
}

pub(crate) fn http_get_json_auth(
    url: &str,
    bearer: Option<&str>,
    timeout_secs: u32,
) -> Result<(u16, Value, String), Error> {
    let timeout = timeout_secs.to_string();
    let mut curl_config = format!("url = {}\n", curl_quote(url));
    if let Some(token) = bearer.map(str::trim).filter(|t| !t.is_empty()) {
        let clean_token = token.replace(['\r', '\n'], "");
        curl_config.push_str(&format!(
            "header = {}\n",
            curl_quote(&format!("Authorization: Bearer {clean_token}"))
        ));
    }
    let mut cmd = crate::process_env::command("curl");
    cmd.arg("--disable");
    if timp::is_local(url) {
        // Another computer must not see the token on its way to this one.
        cmd.args(["--noproxy", "*"]);
    }
    cmd.args([
        "--silent",
        "--show-error",
        "--max-time",
        &timeout,
        "--max-filesize",
        "1048576",
        "--write-out",
        "\n%{http_code}",
        "-K",
        "-",
    ])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(curl_config.as_bytes())?;
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("{}", stderr.trim()).into());
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let (body, code) = text
        .rsplit_once('\n')
        .ok_or("Missing HTTP status code")?;
    let status = code.trim().parse::<u16>()?;
    let mut parsed = json::parse(body).unwrap_or(Value::Null);
    clean_remote(&mut parsed);
    Ok((status, parsed, remote_text(body.trim())))
}

/// Text of a server for the terminal: without control characters, and not endless.
fn remote_text(text: &str) -> String {
    let clean = crate::interactive::strip_ansi_and_controls(text, false);
    match clean.char_indices().nth(MAX_REMOTE_CHARS) {
        Some((end, _)) => format!("{}...", &clean[..end]),
        None => clean,
    }
}

const MAX_REMOTE_CHARS: usize = 400;
/// The most entries of a list that a status screen shows.
const MAX_REMOTE_ITEMS: usize = 32;

/// [`remote_text`] for every string of an answer.
fn clean_remote(value: &mut Value) {
    match value {
        Value::Short(text) => *value = remote_text(text.as_str()).into(),
        Value::String(text) => *text = remote_text(text),
        Value::Object(entries) => {
            for (_, entry) in entries.iter_mut() {
                clean_remote(entry);
            }
        }
        Value::Array(entries) => entries.iter_mut().for_each(clean_remote),
        _ => {}
    }
}

fn run_setup() -> Result<ExitCode, Error> {
    // Install the verifier venv first so a fresh machine without `eth_account` can derive the wallet address.
    let verifier = crate::timp_proxy::ensure_installed(false);
    let (key_path, address, created) = load_or_create_wallet_address().map_err(|e| match &verifier {
        Ok(_) => e,
        Err(why) => format!("{why}\n\n{e}").into(),
    })?;
    let rpc_url = timp::rpc_url();
    let rpc_display = timp::redact_rpc_url(&rpc_url);

    let network = network();
    let net = network.as_ref().ok().copied();
    let chain = net.map_or_else(String::new, |n| format!(" on {}", n.name));
    let heading = title("TIMP Wallet Setup", net);
    println!("{heading}");
    println!("{}", "=".repeat(heading.len()));
    if created {
        println!("Created new wallet key: {}", key_path.display());
    } else {
        println!("Wallet key:             {}", key_path.display());
    }
    println!("Address:                {address}");
    println!();
    // Without a network nobody can say where to send money.
    if let Err(why) = &network {
        println!("Do not fund this wallet yet, the network is unknown: {why}");
        return Ok(ExitCode::FAILURE);
    }

    match qr_encode_terminal(&address) {
        Ok(qr) => {
            println!("Scan to fund this wallet{chain} (ETH + USDC):");
            println!("{qr}");
        }
        Err(e) => {
            eprintln!("Warning: could not render QR code: {e}");
        }
    }

    let balances = match &network {
        Ok(network) => fetch_balances(&rpc_url, &address, network),
        Err(why) => Err(why.as_str().into()),
    };
    match balances {
        Ok(b) => {
            println!(
                "Live balances ({rpc_display}):\n  ETH:  {} ETH\n  USDC: {} USDC",
                format_units(b.eth_wei, 18, 6),
                format_units(b.usdc_units, 6, 6),
            );
        }
        Err(e) => {
            println!("Live balances ({rpc_display}): unavailable ({e})");
        }
    }

    println!();
    match &verifier {
        Ok(bin) => println!("Verifier:     installed ({})", bin.display()),
        Err(why) => println!("Verifier:     not installed ({why})"),
    }
    println!();
    println!("Next steps:");
    println!("  1. Fund {address} with $1-$5 USDC + ~$0.05 ETH (gas){chain}");
    println!("     (1,000+ short prompts per dollar; unused USDC is reclaimable via `/timp withdraw`)");
    if let Some(network) = net {
        println!("     USDC contract: {}", network.usdc);
        if let Err(why) = contract(network) {
            println!("     To pay for answers, {why}");
        }
    }
    println!("  2. Run Typo with TIMP. It starts and stops the proxy itself:");
    println!("     typo --provider timp");
    println!("     typo --provider timp --model {}", timp::default_model());
    Ok(ExitCode::SUCCESS)
}

fn run_reclaim() -> Result<ExitCode, Error> {
    let report = reclaim_wallet_text()?;
    println!("{report}");
    Ok(ExitCode::SUCCESS)
}

fn reclaim_wallet_text() -> Result<String, Error> {
    let Some((_, key_bytes)) = load_existing_wallet_key_bytes()? else {
        return Err("No TIMP wallet found at ~/.typo/timp/wallet.key. Run `/timp setup` first.".into());
    };
    let key = normalize_private_key_bytes(&key_bytes)?;
    let rpc_url = timp::rpc_url();
    let rpc_display = timp::redact_rpc_url(&rpc_url);
    let network = network().map_err(|why| format!("Refusing to reclaim: {why}."))?;
    let chain_id = rpc_chain_id(&rpc_url)?;
    network
        .check_chain(chain_id, &rpc_display)
        .map_err(|why| format!("Refusing to reclaim: {why}."))?;
    let contract = contract(network)?;
    let expected_chain_str = network.chain_id.to_string();
    let out = run_python_helper_with_env(
        RECLAIM_SCRIPT,
        &key,
        &[
            ("TIMP_RPC_URL", &rpc_url),
            ("TIMP_CONTRACT", &contract),
            ("TIMP_EXPECTED_CHAIN_ID", &expected_chain_str),
        ],
    )?;
    if let Some(msg) = out.strip_prefix("OK:") {
        Ok(format!("TIMP Reclaim ({})\n  {}", network.name, redact_in_text(msg, &rpc_url)))
    } else if let Some(msg) = out.strip_prefix("ERR:") {
        Err(redact_in_text(msg, &rpc_url).into())
    } else {
        Ok(redact_in_text(&out, &rpc_url))
    }
}

fn tui_withdraw_text(rest: &str) -> Result<String, Error> {
    use std::fmt::Write as _;
    let mut destination: Option<String> = None;
    let mut confirmed = false;
    for tok in rest.split_whitespace() {
        match tok {
            "--confirm" => confirmed = true,
            "--dry-run" => confirmed = false,
            value if !value.starts_with('-') && destination.is_none() => destination = Some(value.to_owned()),
            other => {
                return Err(format!(
                    "Unexpected argument \"{other}\". Usage: /timp withdraw <0xDestination> [--confirm]"
                )
                .into());
            }
        }
    }
    let Some(destination) = destination else {
        return Err("Usage: /timp withdraw <0xDestination> [--confirm]".into());
    };
    if !is_valid_eth_address(&destination) {
        return Err(format!(
            "Invalid destination address \"{destination}\" (expected 0x followed by 40 hex characters)"
        )
        .into());
    }
    let Some((key_path, key_bytes)) = load_existing_wallet_key_bytes()? else {
        return Err("No TIMP wallet found. Run `/timp setup` first.".into());
    };
    let key = normalize_private_key_bytes(&key_bytes)?;
    let source = derive_address_from_key_bytes(&key_bytes)?;
    let rpc_url = timp::rpc_url();
    let rpc_display = timp::redact_rpc_url(&rpc_url);
    let network = network().map_err(|why| format!("Refusing to withdraw: {why}."))?;
    let chain_id = rpc_chain_id(&rpc_url)?;
    network
        .check_chain(chain_id, &rpc_display)
        .map_err(|why| format!("Refusing to withdraw: {why}."))?;
    let balances = fetch_balances(&rpc_url, &source, network)?;
    let mut out = String::new();
    let _ = writeln!(out, "{}", crate::canvas::bold_accent(&format!("TIMP Withdraw ({})", network.name)));
    let _ = writeln!(out, "  From:        {source} ({})", key_path.display());
    let _ = writeln!(out, "  Destination: {destination}");
    let _ = writeln!(
        out,
        "  Balances:    {} ETH  |  {} USDC",
        format_units(balances.eth_wei, 18, 6),
        format_units(balances.usdc_units, 6, 6),
    );
    if !confirmed {
        let _ = writeln!(out, "  Mode:        preview (no transaction sent)");
        let _ = writeln!(
            out,
            "  To reclaim expired channels and send {} USDC, run:",
            format_units(balances.usdc_units, 6, 6)
        );
        let _ = writeln!(out, "    /timp withdraw {destination} --confirm");
        return Ok(out.trim_end().to_owned());
    }
    if balances.eth_wei == 0 {
        return Err(format!("Cannot withdraw: wallet {source} has 0 {} ETH for gas.", network.name).into());
    }
    match reclaim_wallet_text() {
        Ok(msg) => {
            let _ = writeln!(out, "  Reclaim:     {}", msg.replace('\n', " "));
        }
        Err(why) => {
            let _ = writeln!(out, "  Reclaim:     {}", crate::canvas::warning(&why.to_string()));
        }
    }
    let balances = fetch_balances(&rpc_url, &source, network)?;
    if balances.usdc_units == 0 {
        let _ = writeln!(out, "  No free USDC to send.");
        return Ok(out.trim_end().to_owned());
    }
    let expected_chain_str = network.chain_id.to_string();
    let amount_str = balances.usdc_units.to_string();
    let res = run_python_helper_with_env(
        TRANSFER_SCRIPT,
        &key,
        &[
            ("TIMP_RPC_URL", &rpc_url),
            ("TIMP_USDC_ADDR", network.usdc),
            ("TIMP_DEST", &destination),
            ("TIMP_AMOUNT", &amount_str),
            ("TIMP_EXPECTED_CHAIN_ID", &expected_chain_str),
        ],
    )
    .map_err(|e| Error::from(redact_in_text(&e.to_string(), &rpc_url)))?;
    for line in transfer_report(&res, network, balances.usdc_units, &destination, &rpc_url)? {
        let _ = writeln!(out, "  {line}");
    }
    Ok(out.trim_end().to_owned())
}

fn run_status() -> Result<ExitCode, Error> {
    let rpc_url = timp::rpc_url();
    let rpc_display = timp::redact_rpc_url(&rpc_url);
    let Endpoint { url: proxy_v1, token } = crate::timp_proxy::current();
    let proxy_root = proxy_v1.strip_suffix("/v1").unwrap_or(&proxy_v1);

    let network = network();
    let heading = title("TIMP Status", network.as_ref().ok().copied());
    println!("{heading}");
    println!("{}", "=".repeat(heading.len()));
    if let Ok(network) = &network {
        println!("Contract:     {}", contract_line(network));
    }
    match load_existing_wallet_address() {
        Ok(Some((path, address))) => {
            println!("Wallet key:   {}", path.display());
            println!("Address:      {address}");
            let balances = match &network {
                Ok(network) => fetch_balances(&rpc_url, &address, network),
                Err(why) => Err(why.as_str().into()),
            };
            match balances {
                Ok(b) => {
                    println!("RPC:          {rpc_display}");
                    println!("ETH balance:  {} ETH", format_units(b.eth_wei, 18, 6));
                    println!("USDC balance: {} USDC", format_units(b.usdc_units, 6, 6));
                }
                Err(e) => {
                    println!("RPC:          {rpc_display} (unavailable: {e})");
                }
            }
        }
        Ok(None) => {
            println!(
                "Wallet:       not initialized (run `typo timp setup` to create ~/.typo/timp/wallet.key)"
            );
        }
        Err(e) => {
            println!("Address:      unavailable ({e})");
        }
    }

    println!();
    let health_url = format!("{proxy_root}/healthz");
    match http_get_json(&health_url, 3) {
        Ok((status, parsed, raw)) if (200..300).contains(&status) => {
            println!("Local proxy:  RUNNING ({proxy_v1})");
            if parsed.is_object() {
                if let Some(st) = parsed["status"].as_str() {
                    println!("  healthz:    {st}");
                }
                if let Some(model) = parsed["model"].as_str() {
                    println!("  model:      {model}");
                }
                if let Some(channel) = parsed["channel_id"].as_str() {
                    println!("  channel:    {channel}");
                }
            } else if !raw.is_empty() {
                println!("  healthz:    {raw}");
            }
            if let Ok((200..=299, models_json, _)) =
                http_get_json_auth(&format!("{proxy_v1}/models"), Some(&token), 3)
                && models_json["data"].is_array()
            {
                let ids: Vec<&str> = models_json["data"]
                    .members()
                    .filter_map(|m| m["id"].as_str())
                    .collect();
                if !ids.is_empty() {
                    println!("  models:     {}", ids.join(", "));
                }
            }
        }
        Ok((status, _, raw)) => {
            println!("Local proxy:  UNHEALTHY ({health_url} returned HTTP {status}: {raw})");
        }
        Err(_) => {
            println!("Local proxy:  NOT RUNNING ({health_url})");
            println!("  {NOT_RUNNING}");
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// The terminal of the user, for a question that no pipe and no tool of the agent may answer.
fn confirmation_terminal() -> Result<(fs::File, fs::File), Error> {
    const REFUSED: &str = "`typo timp withdraw` moves money and needs your confirmation. Run it yourself in a terminal, outside Typo.";
    // Typo sets this for everything it starts.
    if std::env::var_os("PI_CODING_AGENT").is_some() {
        return Err(REFUSED.into());
    }
    let (input, output) = if cfg!(windows) { ("CONIN$", "CONOUT$") } else { ("/dev/tty", "/dev/tty") };
    let open = |path: &str| fs::OpenOptions::new().read(true).write(true).open(path).map_err(|_| REFUSED);
    let terminal = (open(input)?, open(output)?);
    // A background process shares the terminal but does not get what the user types.
    #[cfg(unix)]
    if rustix::termios::tcgetpgrp(&terminal.0).ok() != Some(rustix::process::getpgrp()) {
        return Err(REFUSED.into());
    }
    Ok(terminal)
}

fn confirm_withdraw(
    (input, output): &mut (fs::File, fs::File),
    network: &str,
    amount: &str,
    destination: &str,
    deposits: &str,
) -> Result<(), Error> {
    // Only keys pressed after the question count.
    #[cfg(unix)]
    rustix::termios::tcflush(&*input, rustix::termios::QueueSelector::IFlush)?;
    write!(
        output,
        "\nWithdraw on {network} to {destination}?\nFree USDC now: {amount}. {deposits}\nThis cannot be undone. Type \"withdraw\" to send it: "
    )?;
    output.flush()?;
    let mut line = String::new();
    std::io::BufRead::read_line(&mut std::io::BufReader::new(input), &mut line)?;
    if line.trim() != "withdraw" {
        return Err("Cancelled. Nothing was sent.".into());
    }
    Ok(())
}

fn run_withdraw(args: &[String]) -> Result<ExitCode, Error> {
    let mut destination: Option<String> = None;
    let mut dry_run = false;
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(ExitCode::SUCCESS);
            }
            "--dry-run" => dry_run = true,
            value if !value.starts_with('-') && destination.is_none() => {
                destination = Some(value.to_owned());
            }
            other => {
                return Err(format!(
                    "Unexpected argument \"{other}\". Usage: typo timp withdraw <0xDestination> [--dry-run]"
                )
                .into());
            }
        }
    }
    let Some(destination) = destination else {
        return Err("Usage: typo timp withdraw <0xDestination> [--dry-run]".into());
    };
    if !is_valid_eth_address(&destination) {
        return Err(format!(
            "Invalid Ethereum destination address \"{destination}\" (expected 0x followed by 40 hex characters)"
        )
        .into());
    }

    // Before anything else, so that nothing changes when nobody can confirm.
    let mut terminal = if dry_run { None } else { Some(confirmation_terminal()?) };

    let Some((key_path, key_bytes)) = load_existing_wallet_key_bytes()? else {
        return Err("No TIMP wallet found at ~/.typo/timp/wallet.key. Run `typo timp setup` first.".into());
    };
    let key = normalize_private_key_bytes(&key_bytes)?;
    let source = derive_address_from_key_bytes(&key_bytes)?;
    let rpc_url = timp::rpc_url();
    let rpc_display = timp::redact_rpc_url(&rpc_url);

    // Verify the node is on the network that is shown before reclaiming or signing.
    let network = network().map_err(|why| format!("Refusing to withdraw: {why}."))?;
    let chain_id = rpc_chain_id(&rpc_url)?;
    network
        .check_chain(chain_id, &rpc_display)
        .map_err(|why| format!("Refusing to withdraw: {why}."))?;

    println!("TIMP Withdraw");
    println!("=============");
    println!("From wallet:  {source} ({})", key_path.display());
    println!("Destination:  {destination}");
    println!("RPC:          {rpc_display} (chain_id {chain_id}, {})", network.name);
    if dry_run {
        println!("Mode:         dry-run (no on-chain transaction will be sent)");
    }
    println!();

    // The one question comes before anything is sent, so that "no" means that nothing was.
    let balances = fetch_balances(&rpc_url, &source, network)?;
    let contract = contract(network);
    if let Some(terminal) = &mut terminal {
        if balances.eth_wei == 0 {
            return Err(format!(
                "Cannot withdraw: wallet {source} has 0 {} ETH for gas.",
                network.name
            )
            .into());
        }
        let deposits = match &contract {
            Ok(_) => "Open deposits are closed and their money is sent too.".to_owned(),
            Err(why) => format!("Open deposits are not closed: {why}."),
        };
        confirm_withdraw(
            terminal,
            network.name,
            &format_units(balances.usdc_units, 6, 6),
            &destination,
            &deposits,
        )?;
    }

    // Step 1: Attempt `timp reclaim` via Python module if installed, using the exact single-read key buffer.
    // What the user has to do before the money in open deposits can come out, if it could not now.
    let mut locked: Option<String> = None;
    let expected_chain_str = network.chain_id.to_string();
    let reclaim = match &contract {
        Ok(contract) => run_python_helper_with_env(
            WITHDRAW_RECLAIM_SCRIPT,
            &key,
            &[
                ("TIMP_DRY_RUN", if dry_run { "1" } else { "0" }),
                ("TIMP_RPC_URL", &rpc_url),
                ("TIMP_CONTRACT", contract),
                ("TIMP_EXPECTED_CHAIN_ID", &expected_chain_str),
            ],
        ),
        Err(why) => {
            locked = Some(why.clone());
            Ok(format!("SKIP:{why}"))
        }
    };
    match reclaim {
        Ok(reclaim_out) => {
            if let Some(msg) = reclaim_out.strip_prefix("OK:") {
                println!("Channel reclaim: {}", redact_in_text(msg, &rpc_url));
            } else if let Some(msg) = reclaim_out.strip_prefix("DRY_RUN:") {
                println!("Channel reclaim: {}", redact_in_text(msg, &rpc_url));
            } else if let Some(msg) = reclaim_out.strip_prefix("SKIP:") {
                println!("Channel reclaim: skipped ({msg})");
                locked.get_or_insert_with(|| "install the `timp` package in the Python of TIMP_PYTHON".into());
            } else if let Some(msg) = reclaim_out.strip_prefix("ERR:") {
                eprintln!("Channel reclaim failed: {}", redact_in_text(msg, &rpc_url));
                locked = Some("solve the error above".into());
            } else if !reclaim_out.is_empty() {
                println!("Channel reclaim: {}", redact_in_text(&reclaim_out, &rpc_url));
            }
        }
        Err(e) => {
            eprintln!("Channel reclaim failed: {}", redact_in_text(&e.to_string(), &rpc_url));
            locked = Some("solve the error above".into());
        }
    }
    let done = match &locked {
        None => ExitCode::SUCCESS,
        Some(fix) => {
            eprintln!(
                "Money in open deposits may still be locked. To get it out, {fix}, then run `typo timp withdraw {destination}` again."
            );
            ExitCode::FAILURE
        }
    };

    // Step 2: Check balance and transfer remaining USDC via web3/eth_account.
    let balances = fetch_balances(&rpc_url, &source, network)?;
    println!(
        "Current balance: {} ETH, {} USDC",
        format_units(balances.eth_wei, 18, 6),
        format_units(balances.usdc_units, 6, 6),
    );
    if balances.usdc_units == 0 {
        println!("No free USDC to send.");
        return Ok(done);
    }
    if dry_run {
        println!(
            "Dry run complete: would transfer {} USDC from {source} to {destination}.",
            format_units(balances.usdc_units, 6, 6)
        );
        return Ok(done);
    }

    let amount_str = balances.usdc_units.to_string();
    let result_line = run_python_helper_with_env(
        TRANSFER_SCRIPT,
        &key,
        &[
            ("TIMP_RPC_URL", &rpc_url),
            ("TIMP_USDC_ADDR", network.usdc),
            ("TIMP_DEST", &destination),
            ("TIMP_AMOUNT", &amount_str),
            ("TIMP_EXPECTED_CHAIN_ID", &expected_chain_str),
        ],
    )
    .map_err(|e| Error::from(redact_in_text(&e.to_string(), &rpc_url)))?;

    for line in transfer_report(&result_line, network, balances.usdc_units, &destination, &rpc_url)? {
        println!("{line}");
    }
    Ok(done)
}

/// What the line that [`TRANSFER_SCRIPT`] printed says about the money.
fn transfer_report(
    line: &str,
    network: &Network,
    amount: u128,
    destination: &str,
    rpc_url: &str,
) -> Result<Vec<String>, Error> {
    let mut parts = line.splitn(3, '|');
    let (state, tx, detail) = (parts.next().unwrap_or(""), parts.next(), parts.next().unwrap_or(""));
    let Some(tx) = tx.map(normalize_tx_hash) else {
        return Err(format!(
            "The transfer helper gave no result. It may have sent the money: check the wallet on {} before you try again.",
            network.explorer
        )
        .into());
    };
    let amount = format_units(amount, 6, 6);
    let link = format!("{}/tx/{tx}", network.explorer);
    let detail = redact_in_text(&crate::interactive::strip_ansi_and_controls(detail, false), rpc_url);
    let head = match state {
        "CONFIRMED" => format!("Confirmed USDC transfer ({amount} USDC -> {destination}) in block {detail}:"),
        "REVERTED" => {
            return Err(format!("USDC transfer reverted on-chain in block {detail} (tx: {tx}, {link})").into());
        }
        "PENDING" => format!("Submitted USDC transfer ({amount} USDC -> {destination}); receipt pending ({detail}):"),
        _ => {
            return Err(format!(
                "The node did not confirm that it got the transfer of {amount} USDC to {destination} ({detail}). \
                 It may still go through: check {link} before you try again."
            )
            .into());
        }
    };
    Ok(vec![head, format!("  tx hash: {tx}"), format!("  BaseScan: {link}")])
}

fn run_python_helper_with_env(
    script: &str,
    stdin_payload: &str,
    envs: &[(&str, &str)],
) -> Result<String, Error> {
    run_signing_script(&candidate_pythons(), script, stdin_payload, envs)
}

/// What a signing script writes to standard error once its libraries are loaded.
const STARTED: &str = "typo-helper-started";

/// Run `script` with the first Python that has its libraries. A script that got further may have
/// sent a transaction, so no other Python runs it again.
fn run_signing_script(
    pythons: &[String],
    script: &str,
    stdin_payload: &str,
    envs: &[(&str, &str)],
) -> Result<String, Error> {
    let mut last_err = String::new();
    for python in pythons {
        let mut cmd = crate::process_env::command(python);
        cmd.args(["-I", "-c", script])
            .current_dir("/")
            .env_remove("PYTHONPATH")
            .env_remove("PYTHONSTARTUP")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for &(k, v) in envs {
            cmd.env(k, v);
        }
        let Ok(mut child) = cmd.spawn() else {
            continue;
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(stdin_payload.as_bytes());
        }
        let output = child.wait_with_output().map_err(|e| {
            format!("Lost the Python helper ({e}). It may have sent a transaction: check the wallet before you try again.")
        })?;
        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned());
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        let started = stderr.lines().any(|line| line == STARTED);
        let stderr = stderr.lines().filter(|line| *line != STARTED).collect::<Vec<_>>().join("\n");
        let stderr = crate::interactive::strip_ansi_and_controls(stderr.trim(), true);
        if started {
            return Err(format!(
                "The Python helper failed. If it was sending money, check the wallet before you try again.\nDetails: {python}: {stderr}"
            )
            .into());
        }
        if !stderr.is_empty() {
            last_err = format!("{python}: {stderr}");
        }
    }
    Err(format!(
        "Could not run Python withdraw helper (requires `web3` and `eth_account`). Set TIMP_PYTHON to your TIMP virtualenv.\nDetails: {last_err}"
    )
    .into())
}

/// Sends `TIMP_AMOUNT` USDC and prints `STATE|hash|detail`. From the moment the transaction can be
/// on its way, every outcome prints the hash and ends with success.
const TRANSFER_SCRIPT: &str = r#"
import os, sys
from web3 import Web3
from eth_account import Account
print("typo-helper-started", file=sys.stderr, flush=True)

key = sys.stdin.read().strip()
rpc = os.environ["TIMP_RPC_URL"]
usdc_addr = Web3.to_checksum_address(os.environ["TIMP_USDC_ADDR"])
dest = Web3.to_checksum_address(os.environ["TIMP_DEST"])
amount = int(os.environ["TIMP_AMOUNT"])
expected_chain_id = int(os.environ["TIMP_EXPECTED_CHAIN_ID"])

w3 = Web3(Web3.HTTPProvider(rpc))
actual_chain_id = w3.eth.chain_id
if actual_chain_id != expected_chain_id:
    raise RuntimeError(
        f"Refusing to sign: RPC returned chain_id {actual_chain_id}, expected {expected_chain_id}"
    )

acct = Account.from_key(key)
abi = [{"name":"transfer","type":"function","stateMutability":"nonpayable","inputs":[{"name":"to","type":"address"},{"name":"amount","type":"uint256"}],"outputs":[{"name":"","type":"bool"}]}]
contract = w3.eth.contract(address=usdc_addr, abi=abi)
tx = contract.functions.transfer(dest, amount).build_transaction({
    "from": acct.address,
    "nonce": w3.eth.get_transaction_count(acct.address),
    "chainId": expected_chain_id,
    "gas": 100000,
    "gasPrice": w3.eth.gas_price,
})
signed = acct.sign_transaction(tx)
raw = getattr(signed, "raw_transaction", None) or signed.rawTransaction
tx_hex = signed.hash.hex()
if not tx_hex.startswith("0x"):
    tx_hex = "0x" + tx_hex
try:
    w3.eth.send_raw_transaction(raw)
except Exception as e:
    print(f"UNKNOWN|{tx_hex}|{e}")
    sys.exit(0)
try:
    receipt = w3.eth.wait_for_transaction_receipt(signed.hash, timeout=60)
    status = receipt.get("status", None) if isinstance(receipt, dict) else getattr(receipt, "status", None)
    block = receipt.get("blockNumber", "") if isinstance(receipt, dict) else getattr(receipt, "blockNumber", "")
    if status == 1:
        print(f"CONFIRMED|{tx_hex}|{block}")
    else:
        print(f"REVERTED|{tx_hex}|{block}")
except Exception as e:
    print(f"PENDING|{tx_hex}|{e}")
"#;

// `timp reclaim` reads TIMP_RPC_URL itself: the address can hold a key, so it is no argument.
const RECLAIM_SCRIPT: &str = r#"
import os, subprocess, sys
print("typo-helper-started", file=sys.stderr, flush=True)
try:
    import timp  # noqa: F401
except Exception:
    print("ERR:timp package not installed (run /timp setup)")
    sys.exit(0)
key = sys.stdin.read().strip()
env = os.environ.copy()
env["TIMP_BUYER_PRIVATE_KEY"] = key
cmd = [sys.executable, "-I", "-m", "timp", "reclaim", "--contract", os.environ["TIMP_CONTRACT"]]
try:
    proc = subprocess.run(cmd, capture_output=True, text=True, cwd="/", env=env, timeout=300)
except subprocess.TimeoutExpired:
    print("ERR:`timp reclaim` did not finish in 300 seconds and was stopped. It may have sent transactions: check /timp before you try again.")
    sys.exit(0)
out = ((proc.stdout or "") + "\n" + (proc.stderr or "")).strip()
if proc.returncode == 0:
    print("OK:" + (out if out else "no expired channels to reclaim"))
else:
    print("ERR:" + (out if out else f"exit code {proc.returncode}"))
"#;

const WITHDRAW_RECLAIM_SCRIPT: &str = r#"
import os, subprocess, sys
print("typo-helper-started", file=sys.stderr, flush=True)
try:
    import timp  # noqa: F401
except Exception:
    print("SKIP:timp package not installed")
    sys.exit(0)
key = sys.stdin.read().strip()
contract = os.environ["TIMP_CONTRACT"]
if os.environ.get("TIMP_DRY_RUN") == "1":
    print(f"DRY_RUN:would run `python -I -m timp reclaim --contract {contract}` using loaded wallet key")
    sys.exit(0)
env = os.environ.copy()
env["TIMP_BUYER_PRIVATE_KEY"] = key
cmd = [sys.executable, "-I", "-m", "timp", "reclaim", "--contract", contract]
try:
    proc = subprocess.run(cmd, capture_output=True, text=True, cwd="/", env=env, timeout=300)
except subprocess.TimeoutExpired:
    print("ERR:`timp reclaim` did not finish in 300 seconds and was stopped. It may have sent transactions.")
    sys.exit(0)
if proc.returncode == 0:
    out = (proc.stdout or "").strip()
    print("OK:" + (out if out else "reclaim checked"))
else:
    err = (proc.stderr or proc.stdout or f"exit code {proc.returncode}").strip()
    print("ERR:" + err)
"#;

// ---------------------------------------------------------------------------
// Compact pure-Rust ISO/IEC 18004 QR Code encoder (Byte mode, EC Level L,
// Versions 2–4: handles up to 78 bytes, ideal for 42-char Ethereum addresses).
// ---------------------------------------------------------------------------

struct QrSpec {
    version: usize,
    size: usize,
    data_codewords: usize,
    ec_codewords: usize,
    alignment: usize,
}

const QR_SPECS: &[QrSpec] = &[
    QrSpec {
        version: 2,
        size: 25,
        data_codewords: 34,
        ec_codewords: 10,
        alignment: 18,
    },
    QrSpec {
        version: 3,
        size: 29,
        data_codewords: 55,
        ec_codewords: 15,
        alignment: 22,
    },
    QrSpec {
        version: 4,
        size: 33,
        data_codewords: 80,
        ec_codewords: 20,
        alignment: 26,
    },
];

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut res = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            res ^= a;
        }
        let hi = a & 0x80;
        a <<= 1;
        if hi != 0 {
            a ^= 0x1d; // x^8 + x^4 + x^3 + x^2 + 1 (0x11d)
        }
        b >>= 1;
    }
    res
}

fn rs_remainder(data: &[u8], ec_len: usize) -> Vec<u8> {
    // Build generator polynomial: prod_{i=0..ec_len} (x - alpha^i)
    let mut poly = vec![0u8; ec_len];
    poly[ec_len - 1] = 1;
    let mut root = 1u8;
    for _ in 0..ec_len {
        for j in 0..ec_len {
            poly[j] = gf_mul(poly[j], root);
            if j + 1 < ec_len {
                poly[j] ^= poly[j + 1];
            }
        }
        root = gf_mul(root, 2);
    }

    let mut rem = vec![0u8; ec_len];
    for &byte in data {
        let factor = byte ^ rem[0];
        rem.copy_within(1.., 0);
        rem[ec_len - 1] = 0;
        for j in 0..ec_len {
            rem[j] ^= gf_mul(poly[j], factor);
        }
    }
    rem
}

fn build_codewords(payload: &[u8], spec: &QrSpec) -> Vec<u8> {
    let mut bits = Vec::with_capacity(spec.data_codewords * 8);
    let push_bits = |bits: &mut Vec<bool>, val: u32, count: usize| {
        for i in (0..count).rev() {
            bits.push(((val >> i) & 1) != 0);
        }
    };
    // Byte mode indicator (0100) + 8-bit character count + payload bytes.
    push_bits(&mut bits, 0b0100, 4);
    push_bits(&mut bits, payload.len() as u32, 8);
    for &b in payload {
        push_bits(&mut bits, u32::from(b), 8);
    }
    let max_bits = spec.data_codewords * 8;
    // Terminator (up to 4 zero bits) + pad to byte boundary.
    let term = 4.min(max_bits - bits.len());
    push_bits(&mut bits, 0, term);
    while bits.len() % 8 != 0 {
        bits.push(false);
    }
    let mut data = Vec::with_capacity(spec.data_codewords + spec.ec_codewords);
    for chunk in bits.chunks(8) {
        let mut byte = 0u8;
        for &bit in chunk {
            byte = (byte << 1) | u8::from(bit);
        }
        data.push(byte);
    }
    let mut pad_toggle = false;
    while data.len() < spec.data_codewords {
        data.push(if pad_toggle { 0x11 } else { 0xec });
        pad_toggle = !pad_toggle;
    }
    let ec = rs_remainder(&data, spec.ec_codewords);
    data.extend_from_slice(&ec);
    data
}

struct QrGrid {
    size: usize,
    modules: Vec<bool>,
    is_function: Vec<bool>,
}

impl QrGrid {
    fn new(size: usize) -> Self {
        Self {
            size,
            modules: vec![false; size * size],
            is_function: vec![false; size * size],
        }
    }

    fn get(&self, x: usize, y: usize) -> bool {
        self.modules[y * self.size + x]
    }

    fn set_func(&mut self, x: usize, y: usize, dark: bool) {
        let idx = y * self.size + x;
        self.modules[idx] = dark;
        self.is_function[idx] = true;
    }

    fn draw_finder(&mut self, cx: isize, cy: isize) {
        let s = self.size as isize;
        for dy in -4..=4 {
            for dx in -4..=4 {
                let x = cx + dx;
                let y = cy + dy;
                if x < 0 || y < 0 || x >= s || y >= s {
                    continue;
                }
                let dist = dx.abs().max(dy.abs());
                let dark = dist != 2 && dist != 4;
                self.set_func(x as usize, y as usize, dark);
            }
        }
    }

    fn draw_alignment(&mut self, cx: usize, cy: usize) {
        for dy in -2isize..=2 {
            for dx in -2isize..=2 {
                let dist = dx.abs().max(dy.abs());
                let dark = dist != 1;
                self.set_func((cx as isize + dx) as usize, (cy as isize + dy) as usize, dark);
            }
        }
    }

    fn draw_format_bits(&mut self, mask: u32) {
        // EC Level L = 0b01
        let data = (0b01u32 << 3) | (mask & 0x7);
        let mut rem = data;
        for _ in 0..10 {
            rem = (rem << 1) ^ (((rem >> 9) & 1) * 0x537);
        }
        let bits = ((data << 10) | rem) ^ 0x5412;

        let s = self.size;
        // Copy 1: around top-left finder (bits 14..0).
        let bit = |k: u32| ((bits >> k) & 1) != 0;
        for i in 0..6 {
            self.set_func(i, 8, bit(14 - i as u32));
        }
        self.set_func(7, 8, bit(8));
        self.set_func(8, 8, bit(7));
        self.set_func(8, 7, bit(6));
        for i in 0..6 {
            self.set_func(8, 5 - i, bit(5 - i as u32));
        }

        // Copy 2: bottom-left & top-right.
        for i in 0..7 {
            self.set_func(8, s - 1 - i, bit(14 - i as u32));
        }
        for i in 0..8 {
            self.set_func(s - 8 + i, 8, bit(7 - i as u32));
        }
    }

    fn place_codewords(&mut self, codewords: &[u8]) {
        let mut bit_idx = 0usize;
        let total_bits = codewords.len() * 8;
        let mut col = self.size as isize - 1;
        let mut upward = true;
        while col >= 1 {
            if col == 6 {
                col -= 1;
            }
            for step in 0..self.size {
                let y = if upward { self.size - 1 - step } else { step };
                for dx in 0..2isize {
                    let x = (col - dx) as usize;
                    let idx = y * self.size + x;
                    if !self.is_function[idx] {
                        let dark = if bit_idx < total_bits {
                            let byte = codewords[bit_idx >> 3];
                            ((byte >> (7 - (bit_idx & 7))) & 1) != 0
                        } else {
                            false
                        };
                        self.modules[idx] = dark;
                        bit_idx += 1;
                    }
                }
            }
            upward = !upward;
            col -= 2;
        }
    }

    fn apply_mask(&mut self, mask: u32) {
        for y in 0..self.size {
            for x in 0..self.size {
                let idx = y * self.size + x;
                if self.is_function[idx] {
                    continue;
                }
                let invert = match mask {
                    0 => (x + y) % 2 == 0,
                    1 => y % 2 == 0,
                    2 => x % 3 == 0,
                    3 => (x + y) % 3 == 0,
                    4 => (x / 3 + y / 2) % 2 == 0,
                    5 => (x * y) % 2 + (x * y) % 3 == 0,
                    6 => ((x * y) % 2 + (x * y) % 3) % 2 == 0,
                    7 => ((x + y) % 2 + (x * y) % 3) % 2 == 0,
                    _ => false,
                };
                if invert {
                    self.modules[idx] = !self.modules[idx];
                }
            }
        }
    }

    fn penalty_score(&self) -> u32 {
        let mut penalty = 0u32;
        let s = self.size;
        // Rule 1: adjacent runs of 5+ same-color modules in rows and columns.
        for y in 0..s {
            let mut run_color = self.get(0, y);
            let mut run_len = 1u32;
            for x in 1..s {
                let c = self.get(x, y);
                if c == run_color {
                    run_len += 1;
                    if run_len == 5 {
                        penalty += 3;
                    } else if run_len > 5 {
                        penalty += 1;
                    }
                } else {
                    run_color = c;
                    run_len = 1;
                }
            }
        }
        for x in 0..s {
            let mut run_color = self.get(x, 0);
            let mut run_len = 1u32;
            for y in 1..s {
                let c = self.get(x, y);
                if c == run_color {
                    run_len += 1;
                    if run_len == 5 {
                        penalty += 3;
                    } else if run_len > 5 {
                        penalty += 1;
                    }
                } else {
                    run_color = c;
                    run_len = 1;
                }
            }
        }
        // Rule 2: 2x2 blocks of same color.
        for y in 0..s - 1 {
            for x in 0..s - 1 {
                let c = self.get(x, y);
                if c == self.get(x + 1, y)
                    && c == self.get(x, y + 1)
                    && c == self.get(x + 1, y + 1)
                {
                    penalty += 3;
                }
            }
        }
        // Rule 4: balance of dark modules.
        let dark = self.modules.iter().filter(|&&m| m).count();
        let total = s * s;
        let k = (dark * 20).abs_diff(total * 10) / total;
        penalty += (k as u32) * 10;
        penalty
    }
}

fn qr_encode_matrix(text: &str) -> Result<QrGrid, Error> {
    let payload = text.as_bytes();
    let spec = QR_SPECS
        .iter()
        .find(|s| payload.len() + 2 <= s.data_codewords)
        .ok_or("Input too long for built-in QR encoder")?;

    let codewords = build_codewords(payload, spec);
    let mut base = QrGrid::new(spec.size);

    // Timing patterns.
    for i in 0..spec.size {
        base.set_func(6, i, i % 2 == 0);
        base.set_func(i, 6, i % 2 == 0);
    }
    // Finder patterns + separators.
    let s = spec.size as isize;
    base.draw_finder(3, 3);
    base.draw_finder(s - 4, 3);
    base.draw_finder(3, s - 4);
    // Alignment pattern.
    base.draw_alignment(spec.alignment, spec.alignment);
    // Dark module.
    base.set_func(8, 4 * spec.version + 9, true);
    // Reserve format bits before placing codewords.
    base.draw_format_bits(0);
    base.place_codewords(&codewords);

    let mut best_mask = 0u32;
    let mut best_score = u32::MAX;
    for mask in 0..8u32 {
        let mut candidate = QrGrid {
            size: base.size,
            modules: base.modules.clone(),
            is_function: base.is_function.clone(),
        };
        candidate.apply_mask(mask);
        candidate.draw_format_bits(mask);
        let score = candidate.penalty_score();
        if score < best_score {
            best_score = score;
            best_mask = mask;
        }
    }
    base.apply_mask(best_mask);
    base.draw_format_bits(best_mask);
    Ok(base)
}

/// Render a scannable Unicode half-block QR code (inverted for dark terminals:
/// `█` = light/quiet zone, ` ` = dark module, `▀`/`▄` = mixed vertical pair).
pub(crate) fn qr_encode_terminal(text: &str) -> Result<String, Error> {
    let grid = qr_encode_matrix(text)?;
    let border = 2isize;
    let total = grid.size as isize + border * 2;
    let is_dark = |x: isize, y: isize| -> bool {
        let gx = x - border;
        let gy = y - border;
        if gx < 0 || gy < 0 || gx >= grid.size as isize || gy >= grid.size as isize {
            false
        } else {
            grid.get(gx as usize, gy as usize)
        }
    };

    let mut out = String::new();
    let mut y = 0isize;
    while y < total {
        for x in 0..total {
            let top_dark = is_dark(x, y);
            let bot_dark = if y + 1 < total { is_dark(x, y + 1) } else { false };
            let ch = match (top_dark, bot_dark) {
                (false, false) => '█',
                (false, true) => '▀',
                (true, false) => '▄',
                (true, true) => ' ',
            };
            out.push(ch);
        }
        out.push('\n');
        y += 2;
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Interactive TUI slash commands: `/timp`, `/proof`, `/keeper`
// ---------------------------------------------------------------------------

fn format_duration_secs(secs: u64) -> String {
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3_600;
    let mins = (secs % 3_600) / 60;
    let rem = secs % 60;
    if days > 0 {
        format!("{days}d {hours}h {mins}m")
    } else if hours > 0 {
        format!("{hours}h {mins}m {rem}s")
    } else if mins > 0 {
        format!("{mins}m {rem}s")
    } else {
        format!("{rem}s")
    }
}

fn json_u128(val: &Value) -> Option<u128> {
    if let Some(u) = val.as_u64() {
        return Some(u128::from(u));
    }
    if let Some(i) = val.as_i64().filter(|&v| v >= 0) {
        return Some(i as u128);
    }
    if let Some(s) = val.as_str() {
        let trimmed = s.trim();
        if let Some(hex) = trimmed.strip_prefix("0x").or_else(|| trimmed.strip_prefix("0X")) {
            return parse_hex_u128(hex).ok();
        }
        if let Ok(parsed) = trimmed.parse::<u128>() {
            return Some(parsed);
        }
    }
    None
}

fn format_micro_usdc(micro: u128) -> String {
    format!("${} USDC", format_units(micro, 6, 6))
}

fn format_usdc_keys(
    obj: &Value,
    micro_keys: &[&str],
    usdc_keys: &[&str],
    plain_keys: &[&str],
) -> String {
    for &k in micro_keys {
        if let Some(micro) = json_u128(&obj[k]) {
            return format!("{} USDC", format_units(micro, 6, 6));
        }
    }
    for &k in usdc_keys {
        if !obj[k].is_null() {
            if let Some(s) = obj[k].as_str() {
                return format!("{s} USDC");
            }
            if let Some(f) = obj[k].as_f64() {
                return format!("{f:.6} USDC");
            }
        }
    }
    for &k in plain_keys {
        if !obj[k].is_null() {
            if let Some(s) = obj[k].as_str() {
                return format!("{s} USDC");
            }
            if let Some(micro) = json_u128(&obj[k]) {
                return format!("{} USDC", format_units(micro, 6, 6));
            }
            if let Some(f) = obj[k].as_f64() {
                return format!("{f:.6} USDC");
            }
        }
    }
    "n/a".to_owned()
}

fn json_str_or<'a>(val: &'a Value, fallback: &'a str) -> &'a str {
    val.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
}

fn normalize_tx_hash(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with("0x") || trimmed.starts_with("0X") {
        trimmed.to_owned()
    } else {
        format!("0x{trimmed}")
    }
}

/// `/timp fund`: without a network only the address and the reason, nothing to send money to.
fn funding_text(network: Result<&Network, &str>, key: &str, address: &str) -> String {
    use std::fmt::Write as _;
    let mut out = funding_head(network.ok(), address);
    let _ = writeln!(out, "{key}");
    if let Err(why) = network {
        let why = format!("Do not fund this wallet yet, the network is unknown: {why}");
        let _ = writeln!(out, "  {}", crate::canvas::warning(&why));
        return out;
    }
    let _ = writeln!(out);
    match qr_encode_terminal(address) {
        Ok(qr) => {
            for line in qr.lines() {
                let _ = writeln!(out, "  {line}");
            }
        }
        Err(e) => {
            let _ = writeln!(out, "  {}", crate::canvas::warning(&format!("Could not render QR code: {e}")));
        }
    }
    out
}

/// The first lines of `/timp fund`.
fn funding_head(network: Option<&Network>, address: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let _ = writeln!(out, "{}", crate::canvas::bold_accent(&title("TIMP Wallet Funding", network)));
    let _ = writeln!(out, "  Address:      {}", crate::canvas::accent(address));
    if let Some(network) = network {
        let _ = writeln!(out, "  BaseScan:     {}/address/{address}", network.explorer);
        let _ = writeln!(out, "  USDC ({}): {}", network.chain_id, network.usdc);
    }
    out
}

/// Interactive TUI handler for `/timp [setup|status|fund|reclaim|withdraw|qr]`.
pub(crate) fn render_tui_timp(arg: &str) -> String {
    use std::fmt::Write as _;
    let trimmed = arg.trim();
    let (cmd, rest) = match trimmed.split_once(char::is_whitespace) {
        Some((head, tail)) => (head.to_ascii_lowercase(), tail.trim()),
        None => (trimmed.to_ascii_lowercase(), ""),
    };
    match cmd.as_str() {
        "status" | "setup" | "fund" | "qr" | "reclaim" if !rest.is_empty() => format!(
            "{}\n  Unexpected argument \"{}\". `/timp {cmd}` takes none, so nothing was done.",
            crate::canvas::warning("Nothing was done."),
            crate::interactive::strip_ansi_and_controls(rest, false),
        ),
        "" | "status" => {
            let rpc_url = timp::rpc_url();
            let Endpoint { url: proxy_v1, token } = crate::timp_proxy::current();
            let proxy_root = proxy_v1.strip_suffix("/v1").unwrap_or(&proxy_v1);

            let mut out = String::new();
            let network = network();
            let heading = title("TIMP Status", network.as_ref().ok().copied());
            let _ = writeln!(out, "{}", crate::canvas::bold_accent(&heading));
            if let Ok(network) = &network {
                let _ = writeln!(out, "  Contract:     {}", contract_line(network));
            }
            match crate::timp_proxy::find_timp() {
                Some(bin) => {
                    let _ = writeln!(out, "  Verifier:     installed ({})", bin.display());
                }
                None => {
                    let _ = writeln!(
                        out,
                        "  Verifier:     {}",
                        crate::canvas::warning("not installed (run `/timp setup` to install automatically)")
                    );
                }
            }
            match load_existing_wallet_address() {
                Ok(Some((path, address))) => {
                    let _ = writeln!(out, "  Wallet key:   {}", path.display());
                    let _ = writeln!(out, "  Address:      {}", crate::canvas::accent(&address));
                    let balances = match &network {
                        Ok(network) => fetch_balances(&rpc_url, &address, network),
                        Err(why) => Err(why.as_str().into()),
                    };
                    match balances {
                        Ok(b) => {
                            let _ = writeln!(
                                out,
                                "  Balances:     {} ETH  |  {} USDC",
                                format_units(b.eth_wei, 18, 6),
                                format_units(b.usdc_units, 6, 6),
                            );
                        }
                        Err(e) => {
                            let _ = writeln!(
                                out,
                                "  Balances:     {}",
                                crate::canvas::warning(&format!("RPC unavailable ({e})"))
                            );
                        }
                    }
                }
                Ok(None) => {
                    let _ = writeln!(
                        out,
                        "  Wallet:       {}",
                        crate::canvas::warning(
                            "not initialized (run `/timp fund` or `typo timp setup`)"
                        )
                    );
                }
                Err(e) => {
                    let _ = writeln!(
                        out,
                        "  Wallet:       {}",
                        crate::canvas::error(&format!("error reading wallet ({e})"))
                    );
                }
            }

            let _ = writeln!(out, "  Proxy URL:    {proxy_v1}");
            let health_url = format!("{proxy_root}/healthz");
            match http_get_json_auth(&health_url, Some(&token), 3) {
                Ok((status, parsed, raw)) if (200..300).contains(&status) => {
                    let health = parsed["status"].as_str().unwrap_or("ok");
                    let _ = writeln!(
                        out,
                        "  Proxy health: {} ({health})",
                        crate::canvas::success("RUNNING")
                    );
                    if let Some(model) = parsed["model"].as_str() {
                        let _ = writeln!(out, "  Model:        {model}");
                    }
                    if let Some(channel) = parsed["channel_id"].as_str() {
                        let _ = writeln!(out, "  Channel:      {channel}");
                    }
                    if !parsed.is_object() && !raw.is_empty() {
                        let _ = writeln!(out, "  Response:     {raw}");
                    }
                    if let Ok((200..=299, models_json, _)) =
                        http_get_json_auth(&format!("{proxy_v1}/models"), Some(&token), 3)
                        && models_json["data"].is_array()
                    {
                        let ids: Vec<&str> = models_json["data"]
                            .members()
                            .filter_map(|m| m["id"].as_str())
                            .collect();
                        if !ids.is_empty() {
                            let _ = writeln!(out, "  Models:       {}", ids.join(", "));
                        }
                    }
                }
                Ok((status, _, raw)) => {
                    let _ = writeln!(
                        out,
                        "  Proxy health: {}",
                        crate::canvas::warning(&format!(
                            "UNHEALTHY ({health_url} returned HTTP {status}: {raw})"
                        ))
                    );
                }
                Err(_) => {
                    let _ = writeln!(
                        out,
                        "  Proxy health: {}",
                        crate::canvas::warning(&format!("NOT RUNNING ({health_url})"))
                    );
                    let reason = crate::timp_proxy::problem().unwrap_or_else(|| NOT_RUNNING.to_owned());
                    let _ = writeln!(out, "  {}", crate::canvas::muted(&reason));
                }
            }
            out.trim_end().to_owned()
        }
        "setup" | "fund" | "qr" => {
            let mut out = String::new();
            // On `/timp setup`, install the verifier venv first so a brand-new machine without
            // `eth_account` can derive the wallet address and display the QR code immediately.
            let verifier = if cmd == "setup" {
                Some(crate::timp_proxy::ensure_installed(true))
            } else {
                None
            };
            let network = network();
            let (key_path, address, created) = match load_or_create_wallet_address() {
                Ok(v) => v,
                Err(e) => {
                    let _ = writeln!(out, "{}", crate::canvas::bold_accent("TIMP Wallet Setup"));
                    if let Some(Err(why)) = &verifier {
                        let _ = writeln!(
                            out,
                            "  Verifier:     {}",
                            crate::canvas::warning(&format!("install failed ({why})"))
                        );
                    }
                    let _ = writeln!(out, "  {}", crate::canvas::error(&format!("Failed to load wallet: {e}")));
                    return out.trim_end().to_owned();
                }
            };
            let key = if created { "  Created key: " } else { "  Wallet key:  " };
            let key = format!("{key} {}", key_path.display());
            let network = match network {
                Ok(network) => network,
                Err(why) => return funding_text(Err(&why), &key, &address).trim_end().to_owned(),
            };
            out.push_str(&funding_text(Ok(network), &key, &address));
            let rpc_url = timp::rpc_url();
            match fetch_balances(&rpc_url, &address, network) {
                Err(why) => {
                    let why = format!("unavailable ({why})");
                    let _ = writeln!(out, "  Balances:     {}", crate::canvas::warning(&why));
                }
                Ok(b) => {
                    let _ = writeln!(
                        out,
                        "  Balances:     {} ETH  |  {} USDC",
                        format_units(b.eth_wei, 18, 6),
                        format_units(b.usdc_units, 6, 6),
                    );
                }
            }
            if let Some(res) = verifier {
                match res {
                    Ok(bin) => {
                        let _ = writeln!(out, "  Verifier:     installed ({})", bin.display());
                    }
                    Err(why) => {
                        let _ = writeln!(
                            out,
                            "  Verifier:     {}",
                            crate::canvas::warning(&format!("not installed ({why})"))
                        );
                    }
                }
            }
            let _ = writeln!(
                out,
                "  Suggested:    $1-$5 USDC + ~$0.05 {} ETH for gas, then switch models with {}",
                network.name,
                crate::canvas::accent("/model")
            );
            out.trim_end().to_owned()
        }
        "reclaim" => match reclaim_wallet_text() {
            Ok(text) => text,
            Err(why) => format!(
                "{}\n  {}",
                crate::canvas::bold_accent("TIMP Reclaim"),
                crate::canvas::error(&why.to_string())
            ),
        },
        "withdraw" => match tui_withdraw_text(rest) {
            Ok(text) => text,
            Err(why) => format!(
                "{}\n  {}",
                crate::canvas::bold_accent("TIMP Withdraw"),
                crate::canvas::error(&why.to_string())
            ),
        },
        other => format!(
            "{}\n  Usage: {} (or {}, {}, {}, {}, {}, {})",
            crate::canvas::warning(&format!("Unknown /timp subcommand \"{other}\".")),
            crate::canvas::accent("/timp"),
            crate::canvas::accent("/timp setup"),
            crate::canvas::accent("/timp status"),
            crate::canvas::accent("/timp fund"),
            crate::canvas::accent("/timp reclaim"),
            crate::canvas::accent("/timp withdraw <0xDest>"),
            crate::canvas::accent("/timp qr"),
        ),
    }
}

/// Interactive TUI handler for `/proof`.
pub(crate) fn render_tui_proof() -> String {
    use std::fmt::Write as _;
    let Endpoint { url: proxy_v1, token } = crate::timp_proxy::current();
    let proxy_root = proxy_v1.strip_suffix("/v1").unwrap_or(&proxy_v1);
    let proof_url = format!("{proxy_root}/timp/proof");

    let (status, parsed, raw) = match http_get_json_auth(&proof_url, Some(&token), 4) {
        Ok(res) => res,
        Err(e) => {
            return format!(
                "{}\n  Could not reach TIMP proxy at {proof_url}: {e}\n  {}",
                crate::canvas::warning("TIMP Proof unavailable (proxy not running)"),
                crate::canvas::muted(NOT_RUNNING)
            );
        }
    };

    if status == 404 {
        return format!(
            "{}\n  The proxy at {proxy_root} returned HTTP 404 for `/timp/proof`.\n  Ensure you are running a TIMP proxy version with the `/timp/proof` endpoint enabled.",
            crate::canvas::warning("TIMP Proof endpoint not found")
        );
    }
    if status == 401 || status == 403 {
        return format!(
            "{}\n  The proxy rejected the bearer token (HTTP {status}).\n  Check that `TIMP_API_KEY` matches the proxy's `TIMP_PROXY_TOKEN`.",
            crate::canvas::error("TIMP Proof authentication failed")
        );
    }
    if !(200..300).contains(&status) || !parsed.is_object() {
        return format!(
            "{}\n  {proof_url} returned HTTP {status}: {}",
            crate::canvas::error("TIMP Proof request failed"),
            if raw.is_empty() { "(empty body)" } else { raw.as_str() }
        );
    }

    let mut out = String::new();
    let _ = writeln!(out, "{}", crate::canvas::bold_accent("TIMP Cryptographic Proof"));

    let buyer = json_str_or(
        if !parsed["buyer_address"].is_null() {
            &parsed["buyer_address"]
        } else {
            &parsed["buyer"]
        },
        "n/a",
    );
    let network = match parsed["chain_id"].as_u64() {
        Some(id) => Network::of(u128::from(id)),
        None => network().ok(),
    };
    let chain_label = match (parsed["chain_id"].as_u64(), network) {
        (_, Some(network)) => format!("{} ({})", network.chain_id, network.name),
        (Some(id), None) => id.to_string(),
        (None, None) => "n/a".to_owned(),
    };
    let configured = network.and_then(|n| contract(n).ok()).unwrap_or_else(|| "n/a".to_owned());
    let contract = json_str_or(
        if !parsed["contract_address"].is_null() {
            &parsed["contract_address"]
        } else if !parsed["delivery_channel"].is_null() {
            &parsed["delivery_channel"]
        } else {
            &parsed["contract"]
        },
        &configured,
    );

    let _ = writeln!(out, "  Buyer:           {}", crate::canvas::accent(buyer));
    let _ = writeln!(out, "  Chain ID:        {chain_label}");
    let _ = writeln!(out, "  DeliveryChannel: {contract}");
    if let Some(network) = network
        && contract != "n/a"
    {
        let _ = writeln!(out, "  BaseScan:        {}/address/{contract}", network.explorer);
    }

    // Pinned TEE provider(s)
    let mut providers: Vec<&Value> = Vec::new();
    if parsed["providers"].is_array() {
        providers.extend(parsed["providers"].members().take(MAX_REMOTE_ITEMS));
    } else if parsed["pinned_providers"].is_array() {
        providers.extend(parsed["pinned_providers"].members().take(MAX_REMOTE_ITEMS));
    } else if parsed["provider"].is_object() {
        providers.push(&parsed["provider"]);
    }

    let _ = writeln!(out, "\n{}", crate::canvas::bold_accent("Pinned TEE Provider(s)"));
    if providers.is_empty() {
        let _ = writeln!(out, "  {}", crate::canvas::muted("(none reported)"));
    } else {
        for (idx, p) in providers.iter().enumerate() {
            if idx > 0 {
                let _ = writeln!(out);
            }
            let pid = json_str_or(&p["provider_id"], "unknown");
            let trust = json_str_or(&p["trust_level"], "n/a");
            let url = json_str_or(&p["url"], "n/a");
            let mrtd = json_str_or(&p["expected_mrtd"], "n/a");
            let rtmr3 = json_str_or(&p["expected_rtmr3"], "n/a");
            let meter = json_str_or(&p["expected_meter_address"], "n/a");
            let tls_pin = json_str_or(
                if !p["tls_pubkey_sha256"].is_null() {
                    &p["tls_pubkey_sha256"]
                } else {
                    &p["expected_tls_pubkey_sha256"]
                },
                "n/a",
            );
            let _ = writeln!(
                out,
                "  Provider:        {}  {}",
                crate::canvas::accent(pid),
                crate::canvas::muted(&format!("[trust: {trust}]"))
            );
            let _ = writeln!(out, "  URL:             {url}");
            let _ = writeln!(out, "  MRTD:            {mrtd}");
            let _ = writeln!(out, "  RTMR3:           {rtmr3}");
            let _ = writeln!(out, "  Meter address:   {meter}");
            let _ = writeln!(out, "  TLS pubkey pin:  {tls_pin}");
        }
    }

    // Active channel(s)
    let mut channels: Vec<&Value> = Vec::new();
    if parsed["channels"].is_array() {
        channels.extend(parsed["channels"].members().take(MAX_REMOTE_ITEMS));
    } else if parsed["active_channels"].is_array() {
        channels.extend(parsed["active_channels"].members().take(MAX_REMOTE_ITEMS));
    } else if parsed["channel"].is_object() {
        channels.push(&parsed["channel"]);
    }

    let _ = writeln!(out, "\n{}", crate::canvas::bold_accent("Active Channel(s)"));
    if channels.is_empty() {
        let _ = writeln!(out, "  {}", crate::canvas::muted("(no active channels)"));
    } else {
        for ch in channels {
            let cid = json_str_or(&ch["channel_id"], "n/a");
            let deposit = format_usdc_keys(
                ch,
                &["deposit_micro_usdc", "deposited_micro_usdc"],
                &["deposit_usdc", "deposited_usdc"],
                &["deposit", "deposited"],
            );
            let reserved = format_usdc_keys(
                ch,
                &["reserved_micro_usdc"],
                &["reserved_usdc"],
                &["reserved"],
            );
            let spent = format_usdc_keys(
                ch,
                &["spent_micro_usdc"],
                &["spent_usdc"],
                &["spent"],
            );
            let remaining = format_usdc_keys(
                ch,
                &["remaining_micro_usdc"],
                &["remaining_usdc"],
                &["remaining"],
            );
            let _ = writeln!(out, "  Channel ID:      {cid}");
            if remaining == "n/a" {
                let _ = writeln!(
                    out,
                    "  Balance:         deposit {deposit}  |  reserved {reserved}  |  spent {spent}"
                );
            } else {
                let _ = writeln!(
                    out,
                    "  Balance:         deposit {deposit}  |  reserved {reserved}  |  spent {spent}  |  remaining {remaining}"
                );
            }
        }
    }

    // Latest verified receipt
    let _ = writeln!(out, "\n{}", crate::canvas::bold_accent("Latest Verified Receipt"));
    let receipt = &parsed["last_receipt"];
    if receipt.is_object() {
        let job_id = json_str_or(&receipt["job_id"], "n/a");
        let model = json_str_or(&receipt["model"], "n/a");
        let charge_str = match json_u128(&receipt["actual_charge_micro_usdc"]) {
            Some(micro) => format!("{micro} micro-USDC (${})", format_units(micro, 6, 6)),
            None => "n/a".to_owned(),
        };
        let witness_sig = json_str_or(&receipt["witness_sig"], "n/a");
        let _ = writeln!(out, "  Job ID:          {job_id}");
        let _ = writeln!(out, "  Model:           {model}");
        let _ = writeln!(out, "  Actual charge:   {charge_str}");
        let _ = writeln!(out, "  Witness sig:     {witness_sig}");
    } else {
        let _ = writeln!(
            out,
            "  {}",
            crate::canvas::muted("(no verified receipt yet — run an inference prompt first)")
        );
    }

    out.trim_end().to_owned()
}

fn events_line(network: Option<&Network>) -> Option<String> {
    let network = network?;
    let contract = contract(network).ok()?;
    Some(format!("  BaseScan Events: {}/address/{contract}#events", network.explorer))
}

/// Interactive TUI handler for `/keeper`.
pub(crate) fn render_tui_keeper() -> String {
    use std::fmt::Write as _;
    if let Ok(raw_url) = std::env::var("TIMP_KEEPER_STATUS_URL") {
        let trimmed = raw_url.trim().trim_end_matches('/');
        if !trimmed.is_empty() {
            let status_url = if trimmed.ends_with("/api/status") {
                trimmed.to_owned()
            } else {
                format!("{trimmed}/api/status")
            };
            let mut out = String::new();
            let _ = writeln!(out, "{}", crate::canvas::bold_accent("TIMP Settlement Keeper"));
            let _ = writeln!(out, "  Endpoint:        {status_url}");
            match http_get_json(&status_url, 5) {
                Ok((code, parsed, _)) if (200..300).contains(&code) && parsed.is_object() => {
                    let status = json_str_or(&parsed["status"], "unknown");
                    let styled_status = if status.eq_ignore_ascii_case("ok") {
                        crate::canvas::success(status)
                    } else {
                        crate::canvas::warning(status)
                    };
                    let _ = writeln!(out, "  Status:          {styled_status}");
                    if let Some(uptime) = parsed["uptime_seconds"].as_u64() {
                        let _ = writeln!(out, "  Uptime:          {}", format_duration_secs(uptime));
                    }
                    if let Some(keeper_addr) = parsed["keeper_address"].as_str() {
                        let _ = writeln!(out, "  Keeper address:  {keeper_addr}");
                    }
                    // A keeper that answers must not cost a request to the node.
                    let net = parsed["chain_id"]
                        .as_u64()
                        .and_then(|id| Network::of(u128::from(id)))
                        .or_else(network_without_node);
                    let configured = net.and_then(|n| contract(n).ok());
                    let contract = json_str_or(
                        &parsed["contract_address"],
                        configured.as_deref().unwrap_or("n/a"),
                    );
                    let _ = writeln!(out, "  Contract:        {contract}");

                    let metrics = if parsed["metrics"].is_object() {
                        &parsed["metrics"]
                    } else {
                        &parsed
                    };
                    let batches = json_u128(&metrics["batches_settled"]).unwrap_or(0);
                    let jobs = json_u128(&metrics["jobs_settled"]).unwrap_or(0);
                    let total_micro = json_u128(&metrics["total_charge_micro_usdc"]).unwrap_or(0);
                    let avg_gas = json_u128(&metrics["avg_gas_per_job"])
                        .map(|g| format!("{g} gas/job"))
                        .unwrap_or_else(|| "n/a".to_owned());

                    let _ = writeln!(out, "  Batches settled: {batches}");
                    let _ = writeln!(out, "  Jobs settled:    {jobs}");
                    let _ = writeln!(out, "  Total settled:   {}", format_micro_usdc(total_micro));
                    let _ = writeln!(out, "  Avg gas/job:     {avg_gas}");
                    if let Some(err) = metrics["last_error"].as_str().filter(|s| !s.is_empty()) {
                        let _ = writeln!(
                            out,
                            "  Last error:      {}",
                            crate::canvas::warning(err)
                        );
                    }

                    let settlements = &parsed["recent_settlements"];
                    if settlements.is_array() && !settlements.is_empty() {
                        let _ = writeln!(out, "\n{}", crate::canvas::bold_accent("Recent Settlements"));
                        for entry in settlements.members().take(5) {
                            let tx = json_str_or(&entry["tx_hash"], "");
                            if tx.is_empty() {
                                continue;
                            }
                            let tx_norm = normalize_tx_hash(tx);
                            let mut meta = Vec::new();
                            if let Some(n) = entry["jobs_in_cycle"].as_u64() {
                                meta.push(format!("{n} jobs"));
                            }
                            if let Some(gas) = entry["gas_used"].as_u64() {
                                meta.push(format!("{gas} gas"));
                            }
                            if let Some(block) = entry["block_number"].as_u64() {
                                meta.push(format!("block {block}"));
                            }
                            let suffix = if meta.is_empty() {
                                String::new()
                            } else {
                                format!(" ({})", meta.join(", "))
                            };
                            let link = net.map_or_else(
                                || tx_norm.clone(),
                                |n| format!("{}/tx/{tx_norm}", n.explorer),
                            );
                            let _ = writeln!(out, "  {link}{suffix}");
                        }
                    } else if let Some(events) = events_line(net) {
                        let _ = writeln!(out, "{events}");
                    }
                }
                Ok((code, _, raw)) => {
                    let _ = writeln!(
                        out,
                        "  {}",
                        crate::canvas::warning(&format!(
                            "Keeper returned HTTP {code}: {}",
                            if raw.is_empty() { "(empty body)" } else { raw.as_str() }
                        ))
                    );
                    if let Some(events) = events_line(network().ok()) {
                        let _ = writeln!(out, "{events}");
                    }
                }
                Err(e) => {
                    let _ = writeln!(
                        out,
                        "  {}",
                        crate::canvas::warning(&format!("Could not reach keeper: {e}"))
                    );
                    if let Some(events) = events_line(network().ok()) {
                        let _ = writeln!(out, "{events}");
                    }
                }
            }
            return out.trim_end().to_owned();
        }
    }

    // Fallback when TIMP_KEEPER_STATUS_URL is not configured: query the node.
    let rpc_url = timp::rpc_url();
    let rpc_display = timp::redact_rpc_url(&rpc_url);
    let network = network().and_then(|network| {
        check_node(network, &rpc_url).map_err(|e| e.to_string())?;
        Ok(network)
    });
    let mut out = String::new();
    let heading = title("TIMP Settlement Keeper", network.as_ref().ok().copied());
    let _ = writeln!(out, "{}", crate::canvas::bold_accent(&heading));
    let _ = writeln!(out, "  RPC:             {rpc_display}");
    let network = match network {
        Ok(network) => network,
        Err(why) => {
            let _ = writeln!(out, "  {}", crate::canvas::warning(&why));
            return out.trim_end().to_owned();
        }
    };
    let _ = writeln!(out, "  DeliveryChannel: {}", contract_line(network));
    let events = events_line(Some(network));
    let Ok(contract) = contract(network) else {
        return out.trim_end().to_owned();
    };

    match http_json_rpc(&rpc_url, "eth_blockNumber", json::array![])
        .and_then(|res| parse_rpc_hex_u128(&res, "eth_blockNumber"))
    {
        Ok(block_num) => {
            let _ = writeln!(out, "  Latest block:    {block_num}");
            let code_ok = http_json_rpc(
                &rpc_url,
                "eth_getCode",
                json::array![contract.as_str(), "latest"],
            )
            .ok()
            .and_then(|v| v.as_str().map(|s| s.len() > 2))
            .unwrap_or(false);
            if code_ok {
                let _ = writeln!(
                    out,
                    "  Contract status: {}",
                    crate::canvas::success(&format!("deployed & active on {}", network.name))
                );
            }
            let from_block = block_num.saturating_sub(2_000);
            let filter = object! {
                address: contract.as_str(),
                fromBlock: format!("0x{from_block:x}"),
                toBlock: "latest",
            };
            if let Ok(logs) = http_json_rpc(&rpc_url, "eth_getLogs", json::array![filter])
                && logs.is_array()
            {
                let mut seen_txs: Vec<String> = Vec::new();
                for log in logs.members().rev() {
                    if let Some(tx) = log["transactionHash"].as_str() {
                        let tx_norm = normalize_tx_hash(tx);
                        if !seen_txs.contains(&tx_norm) {
                            seen_txs.push(tx_norm);
                            if seen_txs.len() >= 3 {
                                break;
                            }
                        }
                    }
                }
                if !seen_txs.is_empty() {
                    let _ = writeln!(out, "  Recent contract txs (last ~2000 blocks):");
                    for tx in seen_txs {
                        let _ = writeln!(out, "    {}/tx/{tx}", network.explorer);
                    }
                }
            }
        }
        Err(e) => {
            let _ = writeln!(
                out,
                "  RPC status:      {}",
                crate::canvas::warning(&format!("unavailable ({e})"))
            );
        }
    }

    if let Some(events) = &events {
        let _ = writeln!(out, "{events}");
    }
    let _ = writeln!(
        out,
        "  {}",
        crate::canvas::muted(
            "Hint: set TIMP_KEEPER_STATUS_URL=https://<keeper-host> for live keeper telemetry."
        )
    );
    out.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn test_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("typo-timp-{label}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn base_screens_use_the_usdc_and_explorer_of_base() {
        let text = funding_head(Some(&timp::BASE), "0xabc");
        for part in [
            "TIMP Wallet Funding (Base)",
            "https://basescan.org/address/0xabc",
            "0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913",
            "8453",
        ] {
            assert!(text.contains(part), "{text}");
        }
        assert!(!text.contains("sepolia") && !text.contains("0x036CbD53842c5426634e7929541eC2318f3dCF7e"), "{text}");
    }

    #[test]
    fn a_transfer_that_may_be_on_its_way_names_its_hash() {
        let report = |line: &str| transfer_report(line, &timp::BASE, 1_500_000, "0xdest", "https://n.example/v2/KEY");
        let pending = report("PENDING|ab12|timed out").unwrap().join("\n");
        assert!(pending.contains("receipt pending") && pending.contains("/tx/0xab12"), "{pending}");
        for line in ["UNKNOWN|0xab12|https://n.example/v2/KEY \x1b[2J down", "REVERTED|0xab12|7"] {
            let error = report(line).unwrap_err().to_string();
            assert!(error.contains("/tx/0xab12") && !error.contains("KEY") && !error.contains('\x1b'), "{error}");
        }
        assert!(report("").unwrap_err().to_string().contains("check the wallet"));
    }

    #[cfg(unix)]
    #[test]
    fn a_signing_script_that_started_is_not_run_again() {
        let dir = test_dir("runs");
        let runs = dir.join("runs");
        let script = r#"
import os, sys
print("typo-helper-started", file=sys.stderr, flush=True)
open(os.environ["RUNS"], "a").write("x")
raise RuntimeError("the node went away")
"#;
        let pythons = vec!["python3".to_owned(), "python3".to_owned()];
        let envs = [("RUNS", runs.to_str().unwrap())];
        let error = run_signing_script(&pythons, script, "", &envs).unwrap_err().to_string();
        assert_eq!(std::fs::read_to_string(&runs).unwrap(), "x", "{error}");
        assert!(error.contains("check the wallet") && error.contains("the node went away"), "{error}");
        // A Python without the libraries makes room for the next one.
        let missing = "import os\nopen(os.environ['RUNS'], 'a').write('y')\nimport no_such_library\n";
        run_signing_script(&pythons, missing, "", &envs).unwrap_err();
        assert_eq!(std::fs::read_to_string(&runs).unwrap(), "xyy");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_signing_scripts_are_python_and_keep_the_node_out_of_the_arguments() {
        for script in [TRANSFER_SCRIPT, RECLAIM_SCRIPT, WITHDRAW_RECLAIM_SCRIPT] {
            let status = std::process::Command::new("python3")
                .args(["-I", "-c", "import sys; compile(sys.argv[1], 'script', 'exec')", script])
                .status()
                .unwrap();
            assert!(status.success() && script.contains(STARTED) && !script.contains("--rpc-url"));
        }
    }

    #[cfg(unix)]
    #[test]
    fn what_a_server_says_cannot_drive_the_terminal() {
        let dir = test_dir("status");
        let file = dir.join("status.json");
        let long = "a".repeat(5_000);
        std::fs::write(&file, format!(r#"{{"status": "\u001b]52;c;aGk=\u0007ok", "list": ["\u009b2J{long}"]}}"#)).unwrap();
        let url = url::Url::from_file_path(&file).unwrap();
        let (_, parsed, raw) = http_get_json_auth(url.as_str(), None, 5).unwrap();
        assert_eq!(parsed["status"].as_str(), Some("ok"));
        assert_eq!(parsed["list"][0].as_str().map(str::len), Some(MAX_REMOTE_CHARS + 3));
        assert!(!raw.chars().any(char::is_control) && raw.len() < 500, "{raw}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_unknown_network_offers_nothing_to_fund() {
        let address = "0x1111111111111111111111111111111111111111";
        let text = funding_text(Err("node is down"), "key", address);
        assert!(text.contains(address) && text.contains("node is down"), "{text}");
        assert!(text.lines().count() < 6 && !text.contains("USDC"), "{text}");
        assert!(funding_text(Ok(&timp::BASE), "key", address).lines().count() > 15);
    }
}
