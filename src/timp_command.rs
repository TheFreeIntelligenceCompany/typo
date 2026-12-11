//! `typo timp` wallet onboarding, QR-code funding, status, and withdraw CLI.

use crate::{Error, timp};
use json::{JsonValue as Value, object};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{ExitCode, Stdio},
};

const HELP: &str = "Usage:
  typo timp setup                     Create/show wallet, QR code, and Base Sepolia balances
  typo timp fund                      Alias for `typo timp setup`
  typo timp status                    Show wallet address, balances, and local TIMP proxy health
  typo timp withdraw <0xDestination>  Reclaim open channels and transfer USDC to <0xDestination>
  typo timp withdraw <0xDestination> --dry-run

Environment:
  TIMP_PROXY_URL   Local TIMP proxy URL (default: http://127.0.0.1:8787/v1)
  TIMP_API_KEY     Optional bearer token for proxy (default: timp-local)
  TIMP_RPC_URL     Base Sepolia RPC URL (default: https://sepolia.base.org)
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
        "setup" | "fund" => run_setup(),
        "status" => run_status(),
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

fn wallet_dir() -> Result<PathBuf, Error> {
    Ok(home_dir()?.join(".typo").join("timp"))
}

fn wallet_key_path() -> Result<PathBuf, Error> {
    Ok(wallet_dir()?.join("wallet.key"))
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

fn is_valid_eth_address(addr: &str) -> bool {
    let Some(hex) = addr.strip_prefix("0x").or_else(|| addr.strip_prefix("0X")) else {
        return false;
    };
    hex.len() == 40 && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

fn load_or_create_wallet_key() -> Result<(PathBuf, String, bool), Error> {
    let dir = wallet_dir()?;
    let path = dir.join("wallet.key");
    if path.exists() {
        let raw = fs::read_to_string(&path)
            .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
        let key = normalize_private_key(&raw)?;
        return Ok((path, key, false));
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

    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
        writeln!(file, "{key}")?;
    }
    #[cfg(not(unix))]
    {
        fs::write(&path, format!("{key}\n"))
            .map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
    }

    Ok((path, key, true))
}

fn load_existing_wallet_key() -> Result<Option<(PathBuf, String)>, Error> {
    let path = wallet_key_path()?;
    if !path.exists() {
        return Ok(None);
    }
    let raw = fs::read_to_string(&path)
        .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
    Ok(Some((path, normalize_private_key(&raw)?)))
}

fn candidate_pythons() -> Vec<String> {
    let mut candidates = Vec::new();
    if let Ok(py) = std::env::var("TIMP_PYTHON") {
        let py = py.trim().to_owned();
        if !py.is_empty() {
            candidates.push(py);
        }
    }
    if let Ok(dir) = std::env::var("TIMP_DIR") {
        let p = PathBuf::from(dir.trim()).join("protocol/.venv/bin/python3");
        if p.exists() {
            candidates.push(p.to_string_lossy().into_owned());
        }
    }
    for rel in [
        "protocol/.venv/bin/python3",
        ".venv/bin/python3",
    ] {
        let p = Path::new(rel);
        if p.exists() {
            candidates.push(p.to_string_lossy().into_owned());
        }
    }
    if let Ok(home) = home_dir() {
        let p = home.join("develop/tee-inference-marketplace-protocol/protocol/.venv/bin/python3");
        if p.exists() {
            candidates.push(p.to_string_lossy().into_owned());
        }
    }
    candidates.push("python3".to_owned());
    candidates
}

fn run_python_helper(script: &str, stdin_payload: &str) -> Result<String, Error> {
    let mut last_err = String::new();
    for python in candidate_pythons() {
        let mut cmd = crate::process_env::command(&python);
        cmd.args(["-c", script])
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

fn http_json_rpc(rpc_url: &str, method: &str, params: Value) -> Result<Value, Error> {
    let body = object! {
        jsonrpc: "2.0",
        id: 1,
        method: method,
        params: params,
    };
    let mut cmd = crate::process_env::command("curl");
    cmd.args([
        "--disable",
        "--silent",
        "--show-error",
        "--max-time",
        "10",
        "-H",
        "Content-Type: application/json",
        "--data-binary",
        "@-",
        rpc_url,
    ])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(body.dump().as_bytes())?;
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("RPC request failed: {}", stderr.trim()).into());
    }
    let parsed = json::parse(&String::from_utf8_lossy(&output.stdout))?;
    if !parsed["error"].is_null() {
        return Err(format!("RPC error: {}", parsed["error"].dump()).into());
    }
    Ok(parsed["result"].clone())
}

fn parse_hex_u128(hex: &str) -> Result<u128, Error> {
    let s = hex
        .trim()
        .strip_prefix("0x")
        .or_else(|| hex.trim().strip_prefix("0X"))
        .unwrap_or(hex.trim());
    if s.is_empty() {
        return Ok(0);
    }
    let trimmed = s.trim_start_matches('0');
    if trimmed.is_empty() {
        return Ok(0);
    }
    u128::from_str_radix(trimmed, 16)
        .map_err(|e| format!("Invalid hex integer \"{hex}\": {e}").into())
}

fn format_units(amount: u128, decimals: u32, precision: usize) -> String {
    let scale = 10u128.pow(decimals);
    let whole = amount / scale;
    let frac = amount % scale;
    let frac_full = format!("{frac:0width$}", width = decimals as usize);
    let shown = &frac_full[..precision.min(frac_full.len())];
    format!("{whole}.{shown}")
}

struct Balances {
    eth_wei: u128,
    usdc_units: u128,
}

fn fetch_balances(rpc_url: &str, address: &str) -> Result<Balances, Error> {
    let eth_res = http_json_rpc(rpc_url, "eth_getBalance", json::array![address, "latest"])?;
    let eth_wei = parse_hex_u128(eth_res.as_str().unwrap_or("0x0"))?;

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
                to: timp::BASE_SEPOLIA_USDC,
                data: call_data.as_str(),
            },
            "latest"
        ],
    )?;
    let usdc_units = parse_hex_u128(usdc_res.as_str().unwrap_or("0x0"))?;
    Ok(Balances {
        eth_wei,
        usdc_units,
    })
}

fn http_get_json(url: &str, timeout_secs: u32) -> Result<(u16, Value, String), Error> {
    http_get_json_auth(url, None, timeout_secs)
}

fn http_get_json_auth(
    url: &str,
    bearer: Option<&str>,
    timeout_secs: u32,
) -> Result<(u16, Value, String), Error> {
    let timeout = timeout_secs.to_string();
    let mut cmd = crate::process_env::command("curl");
    cmd.args([
        "--disable",
        "--silent",
        "--show-error",
        "--max-time",
        &timeout,
    ]);
    if let Some(token) = bearer.filter(|t| !t.trim().is_empty()) {
        cmd.args(["-H", &format!("Authorization: Bearer {token}")]);
    }
    let output = cmd
        .args(["--write-out", "\n%{http_code}", url])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("{}", stderr.trim()).into());
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let (body, code) = text
        .rsplit_once('\n')
        .ok_or("Missing HTTP status code")?;
    let status = code.trim().parse::<u16>()?;
    let parsed = json::parse(body).unwrap_or(Value::Null);
    Ok((status, parsed, body.trim().to_owned()))
}

fn run_setup() -> Result<ExitCode, Error> {
    let (key_path, key, created) = load_or_create_wallet_key()?;
    let address = derive_eth_address(&key)?;
    let rpc_url = timp::rpc_url();

    println!("TIMP Wallet Setup (Base Sepolia)");
    println!("================================");
    if created {
        println!("Created new wallet key: {}", key_path.display());
    } else {
        println!("Wallet key:             {}", key_path.display());
    }
    println!("Base Sepolia address:   {address}");
    println!();

    match qr_encode_terminal(&address) {
        Ok(qr) => {
            println!("Scan to fund this wallet on Base Sepolia (ETH + USDC):");
            println!("{qr}");
        }
        Err(e) => {
            eprintln!("Warning: could not render QR code: {e}");
        }
    }

    match fetch_balances(&rpc_url, &address) {
        Ok(b) => {
            println!(
                "Live balances ({rpc_url}):\n  ETH:  {} ETH\n  USDC: {} USDC",
                format_units(b.eth_wei, 18, 6),
                format_units(b.usdc_units, 6, 6),
            );
        }
        Err(e) => {
            println!("Live balances ({rpc_url}): unavailable ({e})");
        }
    }

    println!();
    println!("Next steps:");
    println!("  1. Fund {address} with a little Base Sepolia ETH (gas) + USDC:");
    println!("     USDC contract: {}", timp::BASE_SEPOLIA_USDC);
    println!("  2. Start the local TIMP buyer proxy:");
    println!(
        "     TIMP_PROXY_TOKEN={} timp up --private-key-file {}",
        timp::DEFAULT_API_KEY,
        key_path.display()
    );
    println!("  3. Run Typo against TIMP:");
    println!("     typo --provider timp");
    println!("     typo --provider timp --model {}", timp::DEFAULT_MODEL);
    Ok(ExitCode::SUCCESS)
}

fn run_status() -> Result<ExitCode, Error> {
    let rpc_url = timp::rpc_url();
    let proxy_root = timp::proxy_root_url();
    let proxy_v1 = timp::base_url();

    println!("TIMP Status");
    println!("===========");
    match load_existing_wallet_key()? {
        Some((path, key)) => {
            println!("Wallet key:   {}", path.display());
            match derive_eth_address(&key) {
                Ok(address) => {
                    println!("Address:      {address}");
                    match fetch_balances(&rpc_url, &address) {
                        Ok(b) => {
                            println!("RPC:          {rpc_url}");
                            println!("ETH balance:  {} ETH", format_units(b.eth_wei, 18, 6));
                            println!("USDC balance: {} USDC", format_units(b.usdc_units, 6, 6));
                        }
                        Err(e) => {
                            println!("RPC:          {rpc_url} (unreachable: {e})");
                        }
                    }
                }
                Err(e) => {
                    println!("Address:      unavailable ({e})");
                }
            }
        }
        None => {
            println!(
                "Wallet:       not initialized (run `typo timp setup` to create ~/.typo/timp/wallet.key)"
            );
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
                http_get_json_auth(&format!("{proxy_v1}/models"), Some(&timp::api_key()), 3)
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
            println!(
                "  Start it with: TIMP_PROXY_TOKEN={} timp up --private-key-file ~/.typo/timp/wallet.key",
                timp::DEFAULT_API_KEY
            );
        }
    }
    Ok(ExitCode::SUCCESS)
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

    let Some((key_path, key)) = load_existing_wallet_key()? else {
        return Err("No TIMP wallet found at ~/.typo/timp/wallet.key. Run `typo timp setup` first.".into());
    };
    let source = derive_eth_address(&key)?;
    let rpc_url = timp::rpc_url();

    println!("TIMP Withdraw");
    println!("=============");
    println!("From wallet:  {source} ({})", key_path.display());
    println!("Destination:  {destination}");
    println!("RPC:          {rpc_url}");
    if dry_run {
        println!("Mode:         dry-run (no on-chain transaction will be sent)");
    }
    println!();

    // Step 1: Attempt `timp reclaim` via Python module if installed, to pull back any open/expired escrow.
    let reclaim_script = r#"
import os, subprocess, sys
try:
    import timp  # noqa: F401
except Exception:
    print("SKIP:timp package not installed")
    sys.exit(0)
if os.environ.get("TIMP_DRY_RUN") == "1":
    print("DRY_RUN:would run `python -m timp reclaim`")
    sys.exit(0)
proc = subprocess.run([sys.executable, "-m", "timp", "reclaim"], capture_output=True, text=True)
if proc.returncode == 0:
    out = (proc.stdout or "").strip()
    print("OK:" + (out if out else "reclaim checked"))
else:
    err = (proc.stderr or proc.stdout or "").strip()
    print("WARN:" + err)
"#;
    if let Ok(reclaim_out) = run_python_helper_with_env(
        reclaim_script,
        "",
        &[("TIMP_DRY_RUN", if dry_run { "1" } else { "0" })],
    ) {
        if let Some(msg) = reclaim_out.strip_prefix("OK:") {
            println!("Channel reclaim: {msg}");
        } else if let Some(msg) = reclaim_out.strip_prefix("DRY_RUN:") {
            println!("Channel reclaim: {msg}");
        } else if let Some(msg) = reclaim_out.strip_prefix("WARN:") {
            println!("Channel reclaim: skipped/warning ({msg})");
        }
    }

    // Step 2: Check balance and transfer remaining USDC via web3/eth_account.
    let balances = fetch_balances(&rpc_url, &source)?;
    println!(
        "Current balance: {} ETH, {} USDC",
        format_units(balances.eth_wei, 18, 6),
        format_units(balances.usdc_units, 6, 6),
    );
    if balances.usdc_units == 0 {
        println!("Nothing to withdraw (USDC balance is 0).");
        return Ok(ExitCode::SUCCESS);
    }
    if dry_run {
        println!(
            "Dry run complete: would transfer {} USDC from {source} to {destination}.",
            format_units(balances.usdc_units, 6, 6)
        );
        return Ok(ExitCode::SUCCESS);
    }
    if balances.eth_wei == 0 {
        return Err(format!(
            "Cannot send USDC transfer: wallet {source} has 0 Base Sepolia ETH for gas."
        )
        .into());
    }

    let transfer_script = r#"
import os, sys
from web3 import Web3
from eth_account import Account

key = sys.stdin.read().strip()
rpc = os.environ["TIMP_RPC_URL"]
usdc_addr = Web3.to_checksum_address(os.environ["TIMP_USDC_ADDR"])
dest = Web3.to_checksum_address(os.environ["TIMP_DEST"])
amount = int(os.environ["TIMP_AMOUNT"])

w3 = Web3(Web3.HTTPProvider(rpc))
acct = Account.from_key(key)
abi = [{"name":"transfer","type":"function","stateMutability":"nonpayable","inputs":[{"name":"to","type":"address"},{"name":"amount","type":"uint256"}],"outputs":[{"name":"","type":"bool"}]}]
contract = w3.eth.contract(address=usdc_addr, abi=abi)
tx = contract.functions.transfer(dest, amount).build_transaction({
    "from": acct.address,
    "nonce": w3.eth.get_transaction_count(acct.address),
    "chainId": w3.eth.chain_id,
    "gas": 100000,
    "gasPrice": w3.eth.gas_price,
})
signed = acct.sign_transaction(tx)
raw = getattr(signed, "raw_transaction", None) or signed.rawTransaction
tx_hash = w3.eth.send_raw_transaction(raw)
print(tx_hash.hex())
"#;

    let amount_str = balances.usdc_units.to_string();
    let tx_hash = run_python_helper_with_env(
        transfer_script,
        &key,
        &[
            ("TIMP_RPC_URL", &rpc_url),
            ("TIMP_USDC_ADDR", timp::BASE_SEPOLIA_USDC),
            ("TIMP_DEST", &destination),
            ("TIMP_AMOUNT", &amount_str),
        ],
    )?;
    let tx_display = if tx_hash.starts_with("0x") {
        tx_hash
    } else {
        format!("0x{tx_hash}")
    };
    println!(
        "Submitted USDC transfer ({} USDC -> {destination}):",
        format_units(balances.usdc_units, 6, 6)
    );
    println!("  tx: https://sepolia.basescan.org/tx/{tx_display}");
    Ok(ExitCode::SUCCESS)
}

fn run_python_helper_with_env(
    script: &str,
    stdin_payload: &str,
    envs: &[(&str, &str)],
) -> Result<String, Error> {
    let mut last_err = String::new();
    for python in candidate_pythons() {
        let mut cmd = crate::process_env::command(&python);
        cmd.args(["-c", script])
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
        "Could not run Python withdraw helper (requires `web3` and `eth_account`). Set TIMP_PYTHON to your TIMP virtualenv.\nDetails: {last_err}"
    )
    .into())
}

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

fn format_usdc_value(obj: &Value, micro_key: &str, usdc_key: &str, plain_key: &str) -> String {
    if let Some(micro) = json_u128(&obj[micro_key]) {
        return format!("{} USDC", format_units(micro, 6, 6));
    }
    if !obj[usdc_key].is_null() {
        if let Some(s) = obj[usdc_key].as_str() {
            return format!("{s} USDC");
        }
        if let Some(f) = obj[usdc_key].as_f64() {
            return format!("{f:.6} USDC");
        }
    }
    if !obj[plain_key].is_null() {
        if let Some(s) = obj[plain_key].as_str() {
            return format!("{s} USDC");
        }
        if let Some(micro) = json_u128(&obj[plain_key]) {
            return format!("{} USDC", format_units(micro, 6, 6));
        }
        if let Some(f) = obj[plain_key].as_f64() {
            return format!("{f:.6} USDC");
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

/// Interactive TUI handler for `/timp [status|fund|qr]`.
pub(crate) fn render_tui_timp(arg: &str) -> String {
    use std::fmt::Write as _;
    let sub = arg.trim().to_ascii_lowercase();
    match sub.as_str() {
        "" | "status" => {
            let rpc_url = timp::rpc_url();
            let proxy_root = timp::proxy_root_url();
            let proxy_v1 = timp::base_url();
            let token = timp::api_key();

            let mut out = String::new();
            let _ = writeln!(out, "{}", crate::canvas::bold_accent("TIMP Status (Base Sepolia)"));
            match load_existing_wallet_key() {
                Ok(Some((path, key))) => {
                    let _ = writeln!(out, "  Wallet key:   {}", path.display());
                    match derive_eth_address(&key) {
                        Ok(address) => {
                            let _ = writeln!(out, "  Address:      {}", crate::canvas::accent(&address));
                            match fetch_balances(&rpc_url, &address) {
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
                        Err(e) => {
                            let _ = writeln!(
                                out,
                                "  Address:      {}",
                                crate::canvas::warning(&format!("unavailable ({e})"))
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
                    let _ = writeln!(
                        out,
                        "  Start proxy:  {}",
                        crate::canvas::muted(&format!(
                            "TIMP_PROXY_TOKEN={} timp up --private-key-file ~/.typo/timp/wallet.key",
                            timp::DEFAULT_API_KEY
                        ))
                    );
                }
            }
            out.trim_end().to_owned()
        }
        "fund" | "qr" => {
            let mut out = String::new();
            let _ = writeln!(out, "{}", crate::canvas::bold_accent("TIMP Wallet Funding (Base Sepolia)"));
            let (key_path, key, created) = match load_or_create_wallet_key() {
                Ok(v) => v,
                Err(e) => {
                    let _ = writeln!(out, "  {}", crate::canvas::error(&format!("Failed to load wallet: {e}")));
                    return out.trim_end().to_owned();
                }
            };
            let address = match derive_eth_address(&key) {
                Ok(a) => a,
                Err(e) => {
                    let _ = writeln!(
                        out,
                        "  {}",
                        crate::canvas::error(&format!("Failed to derive address: {e}"))
                    );
                    return out.trim_end().to_owned();
                }
            };
            if created {
                let _ = writeln!(out, "  Created key:  {}", key_path.display());
            } else {
                let _ = writeln!(out, "  Wallet key:   {}", key_path.display());
            }
            let _ = writeln!(out, "  Address:      {}", crate::canvas::accent(&address));
            let _ = writeln!(out, "  BaseScan:     https://sepolia.basescan.org/address/{address}");
            let _ = writeln!(out, "  USDC (84532): {}", timp::BASE_SEPOLIA_USDC);
            let _ = writeln!(out);
            match qr_encode_terminal(&address) {
                Ok(qr) => {
                    for line in qr.lines() {
                        let _ = writeln!(out, "  {line}");
                    }
                }
                Err(e) => {
                    let _ = writeln!(
                        out,
                        "  {}",
                        crate::canvas::warning(&format!("Could not render QR code: {e}"))
                    );
                }
            }
            let rpc_url = timp::rpc_url();
            if let Ok(b) = fetch_balances(&rpc_url, &address) {
                let _ = writeln!(
                    out,
                    "  Balances:     {} ETH  |  {} USDC",
                    format_units(b.eth_wei, 18, 6),
                    format_units(b.usdc_units, 6, 6),
                );
            }
            out.trim_end().to_owned()
        }
        other => format!(
            "{}\n  Usage: {} (or {}, {}, {})",
            crate::canvas::warning(&format!("Unknown /timp subcommand \"{other}\".")),
            crate::canvas::accent("/timp"),
            crate::canvas::accent("/timp status"),
            crate::canvas::accent("/timp fund"),
            crate::canvas::accent("/timp qr"),
        ),
    }
}

/// Interactive TUI handler for `/proof`.
pub(crate) fn render_tui_proof() -> String {
    use std::fmt::Write as _;
    let proxy_root = timp::proxy_root_url();
    let proof_url = format!("{proxy_root}/timp/proof");
    let token = timp::api_key();

    let (status, parsed, raw) = match http_get_json_auth(&proof_url, Some(&token), 4) {
        Ok(res) => res,
        Err(e) => {
            return format!(
                "{}\n  Could not reach TIMP proxy at {proof_url}: {e}\n  Start it with: {}",
                crate::canvas::warning("TIMP Proof unavailable (proxy not running)"),
                crate::canvas::muted(&format!(
                    "TIMP_PROXY_TOKEN={} timp up --private-key-file ~/.typo/timp/wallet.key",
                    timp::DEFAULT_API_KEY
                ))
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
            "{}\n  The proxy rejected the bearer token (HTTP {status}).\n  Check that `TIMP_API_KEY` matches the proxy's `TIMP_PROXY_TOKEN` (default: `{}`).",
            crate::canvas::error("TIMP Proof authentication failed"),
            timp::DEFAULT_API_KEY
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
    let chain_id = parsed["chain_id"]
        .as_u64()
        .unwrap_or(timp::BASE_SEPOLIA_CHAIN_ID);
    let chain_label = if chain_id == timp::BASE_SEPOLIA_CHAIN_ID {
        format!("{chain_id} (Base Sepolia)")
    } else {
        chain_id.to_string()
    };
    let contract = json_str_or(
        if !parsed["contract_address"].is_null() {
            &parsed["contract_address"]
        } else if !parsed["delivery_channel"].is_null() {
            &parsed["delivery_channel"]
        } else {
            &parsed["contract"]
        },
        timp::BASE_SEPOLIA_DELIVERY_CHANNEL,
    );

    let _ = writeln!(out, "  Buyer:           {}", crate::canvas::accent(buyer));
    let _ = writeln!(out, "  Chain ID:        {chain_label}");
    let _ = writeln!(out, "  DeliveryChannel: {contract}");
    let _ = writeln!(
        out,
        "  BaseScan:        https://sepolia.basescan.org/address/{contract}"
    );

    // Pinned TEE provider(s)
    let mut providers: Vec<&Value> = Vec::new();
    if parsed["providers"].is_array() {
        providers.extend(parsed["providers"].members());
    } else if parsed["pinned_providers"].is_array() {
        providers.extend(parsed["pinned_providers"].members());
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
        channels.extend(parsed["channels"].members());
    } else if parsed["active_channels"].is_array() {
        channels.extend(parsed["active_channels"].members());
    } else if parsed["channel"].is_object() {
        channels.push(&parsed["channel"]);
    }

    let _ = writeln!(out, "\n{}", crate::canvas::bold_accent("Active Channel(s)"));
    if channels.is_empty() {
        let _ = writeln!(out, "  {}", crate::canvas::muted("(no active channels)"));
    } else {
        for ch in channels {
            let cid = json_str_or(&ch["channel_id"], "n/a");
            let deposited = format_usdc_value(ch, "deposited_micro_usdc", "deposited_usdc", "deposited");
            let spent = format_usdc_value(ch, "spent_micro_usdc", "spent_usdc", "spent");
            let remaining = format_usdc_value(ch, "remaining_micro_usdc", "remaining_usdc", "remaining");
            let _ = writeln!(out, "  Channel ID:      {cid}");
            let _ = writeln!(
                out,
                "  Balance:         deposited {deposited}  |  spent {spent}  |  remaining {remaining}"
            );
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

/// Interactive TUI handler for `/keeper`.
pub(crate) fn render_tui_keeper() -> String {
    use std::fmt::Write as _;
    let events_url = format!(
        "https://sepolia.basescan.org/address/{}#events",
        timp::BASE_SEPOLIA_DELIVERY_CHANNEL
    );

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
                    let contract = json_str_or(
                        &parsed["contract_address"],
                        timp::BASE_SEPOLIA_DELIVERY_CHANNEL,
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
                            let _ = writeln!(
                                out,
                                "  https://sepolia.basescan.org/tx/{tx_norm}{suffix}"
                            );
                        }
                    } else {
                        let _ = writeln!(out, "  BaseScan Events: {events_url}");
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
                    let _ = writeln!(out, "  BaseScan Events: {events_url}");
                }
                Err(e) => {
                    let _ = writeln!(
                        out,
                        "  {}",
                        crate::canvas::warning(&format!("Could not reach keeper: {e}"))
                    );
                    let _ = writeln!(out, "  BaseScan Events: {events_url}");
                }
            }
            return out.trim_end().to_owned();
        }
    }

    // Fallback when TIMP_KEEPER_STATUS_URL is not configured: query Base Sepolia RPC.
    let rpc_url = timp::rpc_url();
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{}",
        crate::canvas::bold_accent("TIMP Settlement Keeper (Base Sepolia)")
    );
    let _ = writeln!(
        out,
        "  DeliveryChannel: {}",
        timp::BASE_SEPOLIA_DELIVERY_CHANNEL
    );
    let _ = writeln!(out, "  RPC:             {rpc_url}");

    match http_json_rpc(&rpc_url, "eth_blockNumber", json::array![]) {
        Ok(res) => {
            if let Ok(block_num) = parse_hex_u128(res.as_str().unwrap_or("0x0")) {
                let _ = writeln!(out, "  Latest block:    {block_num}");
                let code_ok = http_json_rpc(
                    &rpc_url,
                    "eth_getCode",
                    json::array![timp::BASE_SEPOLIA_DELIVERY_CHANNEL, "latest"],
                )
                .ok()
                .and_then(|v| v.as_str().map(|s| s.len() > 2))
                .unwrap_or(false);
                if code_ok {
                    let _ = writeln!(
                        out,
                        "  Contract status: {}",
                        crate::canvas::success("deployed & active on Base Sepolia")
                    );
                }
                let from_block = block_num.saturating_sub(2_000);
                let filter = object! {
                    address: timp::BASE_SEPOLIA_DELIVERY_CHANNEL,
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
                            let _ = writeln!(out, "    https://sepolia.basescan.org/tx/{tx}");
                        }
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

    let _ = writeln!(out, "  BaseScan Events: {events_url}");
    let _ = writeln!(
        out,
        "  {}",
        crate::canvas::muted(
            "Hint: set TIMP_KEEPER_STATUS_URL=https://<keeper-host> for live keeper telemetry."
        )
    );
    out.trim_end().to_owned()
}
