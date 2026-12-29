//! Runs `timp up` for the TIMP provider: one port and one random token for each start.
//!
//! Every Typo that uses the proxy shares a lock on its users file. The system releases that lock
//! when a Typo ends, however it ends. A small watcher process stops the proxy when nobody holds the
//! lock any more, so the proxy can outlive the Typo that started it.

use crate::{
    Error,
    provider::Cancellation,
    timp::{self, FINAL},
    timp_command::{http_get_json_auth, sha256_hex, wallet_dir},
};
use json::{JsonValue as Value, object};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Stdio},
    sync::{
        Mutex, MutexGuard, TryLockError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

/// The oldest `timp` that has the options and the messages used here.
const NEEDS: &str = "timp-protocol 0.1.0 or later";
/// `timp` loads its libraries and asks the blockchain node before it is ready.
const START_LIMIT: Duration = Duration::from_secs(90);
const POLL: Duration = Duration::from_millis(50);

#[derive(Clone)]
pub(crate) struct Endpoint {
    /// Ends with `/v1`.
    pub url: String,
    pub token: String,
}

struct Own {
    child: Child,
    endpoint: Endpoint,
    /// The shared lock on the users file.
    _users: File,
}

enum State {
    Idle,
    /// Started by this process.
    Own(Own),
    /// Started by another Typo. `_users` is as in [`Own`].
    Shared { endpoint: Endpoint, _users: File },
    /// Started by the user, on the default port and with the user's token.
    External,
}

static STATE: Mutex<State> = Mutex::new(State::Idle);
static PROBLEM: Mutex<Option<String>> = Mutex::new(None);
static BALANCE: Mutex<Option<Balance>> = Mutex::new(None);

/// Money in the wallet and money that is locked in deposits, in micro-USDC.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Balance {
    pub free: u64,
    pub locked: u64,
}

pub(crate) fn balance() -> Option<Balance> {
    *BALANCE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Why the proxy could not start last time.
pub(crate) fn problem() -> Option<String> {
    PROBLEM.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The proxy to ask about status and proofs, without starting one.
pub(crate) fn current() -> Endpoint {
    if let Ok(state) = STATE.try_lock()
        && let State::Own(Own { endpoint, .. }) | State::Shared { endpoint, .. } = &*state
    {
        return endpoint.clone();
    }
    if timp::manages(&timp::base_url())
        && let Ok(dir) = wallet_dir()
        && let Some(endpoint) = recorded(&dir, &settings(&dir))
    {
        return endpoint;
    }
    Endpoint { url: timp::base_url(), token: timp::api_key() }
}

/// Return a proxy that runs and accepts the returned token. Start one if there is none.
pub(crate) fn ensure(token: &str, cancel: &Cancellation) -> Result<Endpoint, Error> {
    let mut state = loop {
        match STATE.try_lock() {
            Ok(state) => break state,
            Err(TryLockError::Poisoned(state)) => break state.into_inner(),
            Err(TryLockError::WouldBlock) => pause(cancel)?,
        }
    };
    let result = ensure_locked(&mut state, token, cancel);
    if !cancel.aborted() {
        *PROBLEM.lock().unwrap_or_else(|e| e.into_inner()) = result.as_ref().err().map(ToString::to_string);
    }
    result
}

fn pause(cancel: &Cancellation) -> Result<(), Error> {
    if cancel.aborted() {
        return Err("Request aborted".into());
    }
    std::thread::sleep(POLL);
    Ok(())
}

fn ensure_locked(
    state: &mut MutexGuard<'_, State>,
    token: &str,
    cancel: &Cancellation,
) -> Result<Endpoint, Error> {
    match &mut **state {
        State::Own(own) => {
            if matches!(own.child.try_wait(), Ok(None)) {
                return Ok(own.endpoint.clone());
            }
        }
        // Its process number alone proves nothing: a crashed proxy keeps it until its Typo looks.
        State::Shared { endpoint, .. } if accepts(&endpoint.url, &endpoint.token) => return Ok(endpoint.clone()),
        _ => {}
    }
    if token != timp::DEFAULT_API_KEY {
        if accepts(timp::DEFAULT_PROXY_URL, token) {
            **state = State::External;
            return Ok(Endpoint { url: timp::DEFAULT_PROXY_URL.into(), token: token.into() });
        }
        // It may use another wallet file, which alone knows what is already paid.
        if matches!(**state, State::External) {
            return Err(format!("{FINAL}the proxy that you started at {} does not answer any more. Start it again.", timp::DEFAULT_PROXY_URL).into());
        }
    }
    **state = State::Idle;
    let dir = wallet_dir()?;
    let key = dir.join("wallet.key");
    let has_key = key.is_file();
    if !has_key && !is_set("TIMP_BUYER_PRIVATE_KEY") {
        return Err(format!("{FINAL}there is no wallet yet. Create one with `typo timp setup` or /timp fund, then add USDC and a little ETH.").into());
    }
    std::fs::create_dir_all(&dir)?;
    // Two Typos that start together share one proxy.
    let _lock = loop {
        if let Some(lock) = crate::fsutil::lock(&dir.join("timp-proxy.lock"), false)? {
            break lock;
        }
        pause(cancel)?;
    };
    let settings = settings(&dir);
    // Hold the lock before asking the proxy, so that it cannot stop between the answer and its use.
    // While a watcher stops a proxy, this waits.
    let users_path = dir.join(format!("timp-proxy-{}.users", &settings[..16]));
    let users = loop {
        if let Some(users) = crate::fsutil::lock_shared(&users_path)? {
            break users;
        }
        pause(cancel)?;
    };
    if let Some(endpoint) = recorded(&dir, &settings)
        && accepts(&endpoint.url, &endpoint.token)
    {
        **state = State::Shared { endpoint: endpoint.clone(), _users: users };
        return Ok(endpoint);
    }
    let own = start(&dir, has_key.then_some(key.as_path()), &settings, users, &users_path, cancel)?;
    let endpoint = own.endpoint.clone();
    **state = State::Own(own);
    Ok(endpoint)
}

/// Stop using the proxy. Its watcher stops it if nobody else uses it.
pub(crate) fn stop() {
    // A start in progress holds the mutex. The end of Typo releases its lock.
    let Ok(mut state) = STATE.try_lock() else { return };
    let last = std::mem::replace(&mut *state, State::Idle);
    if cfg!(not(unix))
        && let State::Own(own) = last
    {
        own.stop();
    }
}

impl Own {
    /// Stop a proxy that nobody uses.
    fn stop(mut self) {
        #[cfg(unix)]
        if let Some(pid) = i32::try_from(self.child.id()).ok().and_then(rustix::process::Pid::from_raw)
            && matches!(self.child.try_wait(), Ok(None))
        {
            // If it does not end by itself, the watcher ends it.
            let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::TERM);
        }
        #[cfg(not(unix))]
        {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn is_set(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|value| !value.is_empty())
}

#[cfg(unix)]
fn alive(pid: u32) -> bool {
    // A process of another user does not count.
    i32::try_from(pid).ok().and_then(rustix::process::Pid::from_raw)
        .is_some_and(|pid| rustix::process::test_kill_process(pid).is_ok())
}

#[cfg(not(unix))]
fn alive(_pid: u32) -> bool {
    true
}

/// A fingerprint of the wallet and of every setting of `timp`. A proxy with another wallet, limit
/// or provider must not get the requests of this Typo.
fn settings(dir: &Path) -> String {
    let mut all: Vec<_> = std::env::vars_os()
        .map(|(name, value)| (name.to_string_lossy().into_owned(), value))
        .filter(|(name, _)| name.starts_with("TIMP_"))
        .filter(|(name, _)| !matches!(name.as_str(), "TIMP_API_KEY" | "TIMP_PROXY_TOKEN" | "TIMP_PROXY_ALLOW_ORIGIN" | "TIMP_PYTHON"))
        .map(|(name, value)| {
            // `policy.json` is another file in another folder.
            let path = std::env::current_dir().unwrap_or_default().join(&value);
            let value = if !value.is_empty() && path.exists() { path.into_os_string() } else { value };
            (name, value)
        })
        .collect();
    all.sort();
    let key = std::fs::read(dir.join("wallet.key")).unwrap_or_default();
    sha256_hex(format!("{all:?}{key:?}").as_bytes())
}

/// The proxy that a Typo on this computer started last, if it has these settings and still runs.
fn recorded(dir: &Path, settings: &str) -> Option<Endpoint> {
    let record = json::parse(&std::fs::read_to_string(dir.join("timp-proxy.json")).ok()?).ok()?;
    record["pid"].as_u32().filter(|pid| alive(*pid) && record["settings"] == settings)?;
    let port = record["port"].as_u16()?;
    let token = record["token"].as_str()?.to_owned();
    Some(Endpoint { url: format!("http://127.0.0.1:{port}/v1"), token })
}

/// Is this a TIMP proxy that accepts `token`? It must also refuse a wrong token, so that a
/// program that accepts everything does not get prompts. Neither question costs anything.
fn accepts(url: &str, token: &str) -> bool {
    let status = |token: &str| {
        http_get_json_auth(&format!("{url}/token-check"), Some(token), 3).map(|(status, _, _)| status).ok()
    };
    random_token().is_ok_and(|wrong| status(&wrong) == Some(401)) && status(token) == Some(404)
}

fn random_token() -> Result<String, Error> {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes).map_err(|e| format!("Failed to generate a random token: {e}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// `timp` next to `TIMP_PYTHON`, on the `PATH`, or where the TIMP setup script puts it.
pub(crate) fn find_timp() -> Option<PathBuf> {
    let name = if cfg!(windows) { "timp.exe" } else { "timp" };
    let beside_python = std::env::var_os("TIMP_PYTHON").map(|python| PathBuf::from(python).with_file_name(name));
    let on_path = std::env::var_os("PATH").into_iter()
        .flat_map(|path| std::env::split_paths(&path).map(|dir| dir.join(name)).collect::<Vec<_>>());
    let venv = if cfg!(windows) { ".venv/Scripts" } else { ".venv/bin" };
    let installed = crate::path_input::home_dir()
        .map(|home| home.join(".timp-demo/protocol").join(venv).join(name));
    beside_python.into_iter().chain(on_path).chain(installed)
        .find(|path| path.is_absolute() && path.is_file())
}

const INSTALL_SCRIPT_URL: &str =
    "https://raw.githubusercontent.com/TheFreeIntelligenceCompany/tee-inference-marketplace-protocol/master/install.sh";

fn has_nvattest(timp_path: &Path) -> bool {
    let bin = if cfg!(windows) { "nvattest.exe" } else { "nvattest" };
    if timp_path.parent().is_some_and(|dir| dir.join(bin).is_file()) {
        return true;
    }
    if crate::path_input::home_dir().is_some_and(|home| home.join(".local/bin").join(bin).is_file()) {
        return true;
    }
    std::env::var_os("PATH").into_iter().any(|path| {
        std::env::split_paths(&path).any(|dir| dir.join(bin).is_file())
    })
}

/// Ensure the local `timp` verifier (and `nvattest`) is installed, running the one-line
/// installer automatically on macOS/Linux when missing.
/// `bounded` is for the TUI, where no key stops it: the installer is then killed after
/// [`INSTALL_LIMIT`]. In a terminal it stays in the process group of Typo, so that Ctrl+C ends it.
pub(crate) fn ensure_installed(bounded: bool) -> Result<PathBuf, Error> {
    if let Some(found) = find_timp()
        && has_nvattest(&found)
    {
        return Ok(found);
    }
    if std::env::var("TIMP_NO_AUTO_INSTALL").is_ok_and(|v| v.trim() == "1") {
        return Err("TIMP verifier is not installed (auto-install disabled via TIMP_NO_AUTO_INSTALL=1).".into());
    }
    #[cfg(not(unix))]
    {
        return Err(
            "Automatic TIMP verifier install is supported on macOS and Linux (or WSL on Windows).".into(),
        );
    }
    #[cfg(unix)]
    {
        // Without `pipefail` a download that fails leaves bash with nothing to do, and success.
        let script = format!(
            "set -o pipefail; curl -fsSL --show-error --connect-timeout 20 --max-time 120 {INSTALL_SCRIPT_URL} | bash"
        );
        let mut command = crate::process_env::command("bash");
        command.args(["-c", &script]);
        let (success, stdout, stderr) = run_installer(command, bounded.then_some(INSTALL_LIMIT))?;
        if !success {
            let detail = stderr.trim();
            let detail = if detail.is_empty() { stdout.trim() } else { detail };
            let tail = detail.lines().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" | ");
            let tail = crate::interactive::strip_ansi_and_controls(&tail, false);
            return Err(format!("TIMP verifier install failed: {tail}. Check the network, then run setup again.").into());
        }
        let timp = find_timp().ok_or(
            "TIMP installer finished, but `timp` was not found in ~/.timp-demo/protocol/.venv/bin. Run setup again.",
        )?;
        if !has_nvattest(&timp) {
            return Err("TIMP installer finished, but `nvattest` (GPU attestation) is still missing. Run setup again.".into());
        }
        Ok(timp)
    }
}

/// How long the installer may take where nothing else can stop it.
#[cfg(unix)]
const INSTALL_LIMIT: Duration = Duration::from_secs(20 * 60);

/// Success, standard output and standard error of the installer.
#[cfg(unix)]
fn run_installer(
    mut command: std::process::Command,
    limit: Option<Duration>,
) -> Result<(bool, String, String), Error> {
    let failed = |e: String| -> Error { format!("TIMP verifier install failed: {e}. Run setup again.").into() };
    let Some(limit) = limit else {
        let output = command.stdin(Stdio::null()).output().map_err(|e| failed(e.to_string()))?;
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        return Ok((output.status.success(), text(&output.stdout), text(&output.stderr)));
    };
    // The limit ends the whole group: the installer starts programs of its own.
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let got = crate::proc::capture(command, "", limit, 8 << 20).map_err(failed)?;
    Ok((got.code == Some(0), got.stdout, got.stderr))
}

/// Refuse the bundled market for another network than Base.
fn require_mainnet(
    network: impl FnOnce() -> Result<&'static timp::Network, String>,
) -> Result<(), String> {
    if network()? == &timp::BASE {
        return Ok(());
    }
    Err("no provider is set for Base Sepolia. Set TIMP_MARKET_ADDRESS and TIMP_MARKET_POLICY for the open market, or TIMP_REGISTRY_URL or TIMP_PROVIDERS.".into())
}

fn child_path_with_program_dir(program: &Path) -> Option<std::ffi::OsString> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(parent) = program.parent() {
        dirs.push(parent.to_path_buf());
    }
    if let Some(home) = crate::path_input::home_dir() {
        let local_bin = home.join(".local/bin");
        if local_bin.is_dir() && !dirs.contains(&local_bin) {
            dirs.push(local_bin);
        }
    }
    if let Some(existing) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&existing) {
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }
    std::env::join_paths(dirs).ok()
}

fn start(
    dir: &Path,
    key: Option<&Path>,
    settings: &str,
    users: File,
    users_path: &Path,
    cancel: &Cancellation,
) -> Result<Own, Error> {
    let program = find_timp().ok_or_else(|| format!(
        "{FINAL}the `timp` program is not installed. Run `/timp setup` inside Typo (or install {NEEDS} from https://github.com/TheFreeIntelligenceCompany/tee-inference-marketplace-protocol), or set TIMP_PYTHON."
    ))?;
    let default_mainnet_policy = if !timp::has_own_provider() {
        // The bundled market is on Base mainnet. A node on another chain cannot use it.
        require_mainnet(crate::timp_command::network).map_err(|why| format!("{FINAL}{why}"))?;
        Some(timp::ensure_default_policy(dir)?)
    } else {
        None
    };
    let token = random_token()?;
    let token_file = dir.join("timp-proxy.token");
    crate::fsutil::write_private(&token_file, token.as_bytes())?;
    // The proxy can live longer than this Typo, so it writes to a file and not to a pipe.
    let log_path = dir.join(format!("timp-proxy-{}.log", std::process::id()));
    crate::fsutil::write_private(&log_path, b"")?;
    let log = std::fs::OpenOptions::new().append(true).open(&log_path)?;
    let mut output = File::open(&log_path)?;
    let _ = std::fs::remove_file(&log_path);
    let mut command = crate::process_env::command(&program);
    if let Some(path) = child_path_with_program_dir(&program) {
        command.env("PATH", path);
    }
    // Port 0 lets the system choose a free port.
    command.args(["up", "--host", "127.0.0.1", "--port", "0", "--bearer-token-file"]).arg(&token_file);
    if let Some(key) = key {
        command.arg("--private-key-file").arg(key);
    }
    // Secrets stay out of the arguments, and the address of the blockchain node can hold one.
    if !is_set("TIMP_RPC_URL") {
        command.env("TIMP_RPC_URL", timp::rpc_url());
    }
    if let Some(policy_path) = &default_mainnet_policy {
        command.env("TIMP_MARKET_ADDRESS", timp::DEFAULT_MARKET_ADDRESS);
        if !is_set("TIMP_MARKET_POLICY") {
            command.env("TIMP_MARKET_POLICY", policy_path);
        }
    }
    let contract = timp::proxy_contract(
        timp::setting("TIMP_CONTRACT_ADDRESS").as_deref(),
        is_set("TIMP_MARKET_ADDRESS") || default_mainnet_policy.is_some(),
        crate::timp_command::network,
    )
    .map_err(|why| format!("{FINAL}{why}."))?;
    command.envs(contract);
    command
        .env_remove("PYTHONPATH")
        .env_remove("PYTHONSTARTUP")
        .env_remove("TIMP_PROXY_TOKEN")
        // No web page may use a proxy that Typo starts.
        .env_remove("TIMP_PROXY_ALLOW_ORIGIN")
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    // Ctrl+C in the terminal must not end the proxy before the answer that it pays for.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let child = command.spawn().map_err(|e| format!("{FINAL}could not start {}: {e}", program.display()))?;
    // The process number of the group that the watcher stops.
    let pid = child.id();
    let mut own = Own { child, endpoint: Endpoint { url: String::new(), token }, _users: users };
    #[cfg(unix)]
    if let Err(error) = watch(pid, users_path) {
        own.stop();
        return Err(error);
    }
    #[cfg(not(unix))]
    let _ = (pid, users_path);
    let mut text = Vec::new();
    let deadline = Instant::now() + START_LIMIT;
    let failed = loop {
        let ended = own.child.try_wait()?;
        output.read_to_end(&mut text)?;
        let line = String::from_utf8_lossy(&text);
        // Only a complete line has the complete address.
        let url = line.split_inclusive('\n').filter(|line| line.ends_with('\n'))
            .find_map(|line| line.trim().strip_prefix("export OPENAI_BASE_URL="));
        if let Some(url) = url {
            own.endpoint.url = url.to_owned();
            break None;
        }
        if ended.is_some() {
            break ended;
        }
        if cancel.aborted() || Instant::now() >= deadline {
            own.stop();
            return Err(if cancel.aborted() {
                "Request aborted".into()
            } else {
                format!("{FINAL}`timp up` was not ready after {} seconds.", START_LIMIT.as_secs()).into()
            });
        }
        std::thread::sleep(POLL);
    };
    if let Some(status) = failed {
        return Err(format!("{FINAL}{}", start_error(&String::from_utf8_lossy(&text), status.code())).into());
    }
    let port = own.endpoint.url.strip_suffix("/v1").and_then(|url| url.rsplit(':').next())
        .and_then(|port| port.parse::<u16>().ok()).filter(|port| *port != 0);
    let Some(port) = port else {
        own.stop();
        return Err(format!("{FINAL}{} did not name its port. Typo needs {NEEDS}.", program.display()).into());
    };
    own.endpoint.url = format!("http://127.0.0.1:{port}/v1");
    let record = object! {pid: own.child.id(), port: port, token: own.endpoint.token.as_str(), settings: settings};
    crate::fsutil::write_private(&dir.join("timp-proxy.json"), record.dump().as_bytes())?;
    Ok(own)
}

fn start_error(stderr: &str, code: Option<i32>) -> String {
    let last = stderr.lines().rev().map(str::trim).find(|line| !line.is_empty()).unwrap_or("it gave no reason");
    let last = timp::redact_node(last);
    // argparse ends with 2 when it does not know a command or an option.
    if code == Some(2) {
        return format!("the installed `timp` is too old. Typo needs {NEEDS}. ({last})");
    }
    format!("`timp up` did not start: {}", last.strip_prefix("error: ").unwrap_or(&last))
}

/// First argument of the process that [`watch`] starts.
#[cfg(unix)]
pub(crate) const WATCHER: &str = "__timp-proxy-watcher";

/// Start the process that stops the proxy `pid` when nobody uses it any more.
#[cfg(unix)]
fn watch(pid: u32, users: &Path) -> Result<(), Error> {
    let mut command = crate::process_env::command(std::env::current_exe()?);
    command.arg(WATCHER).arg(pid.to_string()).arg(users)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut watcher = command.spawn()?;
    // Collect it when it ends before this Typo, which happens after a crash of the proxy.
    let _ = std::thread::Builder::new().name("timp-watcher".into()).spawn(move || watcher.wait());
    Ok(())
}

/// Wait until nobody holds the users file, then stop the proxy. Ends earlier if the proxy ends.
#[cfg(unix)]
pub(crate) fn run_watcher(args: &[String]) -> std::process::ExitCode {
    use rustix::process::{Pid, Signal, kill_process_group, test_kill_process_group};
    let [pid, users] = args else { return std::process::ExitCode::FAILURE };
    let Some(pid) = pid.parse().ok().filter(|pid| *pid > 1).and_then(Pid::from_raw) else {
        return std::process::ExitCode::FAILURE;
    };
    let runs = || test_kill_process_group(pid).is_ok();
    // Kept until the proxy is gone, so that a new Typo does not begin to use it.
    let _lock = loop {
        if !runs() {
            return std::process::ExitCode::SUCCESS;
        }
        match crate::fsutil::lock(Path::new(users), false) {
            Ok(Some(lock)) => break Some(lock),
            Ok(None) => std::thread::sleep(Duration::from_millis(500)),
            // Without the file nobody can tell who uses the proxy.
            Err(_) => break None,
        }
    };
    let _ = kill_process_group(pid, Signal::TERM);
    let deadline = Instant::now() + Duration::from_secs(10);
    while runs() && Instant::now() < deadline {
        std::thread::sleep(POLL);
    }
    if runs() {
        let _ = kill_process_group(pid, Signal::KILL);
    }
    std::process::ExitCode::SUCCESS
}

/// Read the balance in the background. The footer shows it when it arrives.
pub(crate) fn refresh_balance(endpoint: &Endpoint) {
    static LATEST: AtomicU64 = AtomicU64::new(0);
    let sequence = LATEST.fetch_add(1, Ordering::AcqRel) + 1;
    let endpoint = endpoint.clone();
    let _ = std::thread::Builder::new().name("timp-balance".into()).spawn(move || {
        let root = endpoint.url.strip_suffix("/v1").unwrap_or(&endpoint.url);
        let answer = http_get_json_auth(&format!("{root}/healthz"), Some(&endpoint.token), 30);
        let balance = answer.ok().and_then(|(_, health, _)| parse_balance(&health));
        // A slow answer must not replace a newer one.
        if LATEST.load(Ordering::Acquire) == sequence {
            *BALANCE.lock().unwrap_or_else(|e| e.into_inner()) = balance;
        }
    });
}

fn parse_balance(health: &Value) -> Option<Balance> {
    let wallet = &health["wallet"];
    Some(Balance {
        free: wallet["usdc_balance_micro"].as_u64()?,
        locked: wallet["total_remaining_micro_usdc"].as_u64().unwrap_or(0),
    })
}

/// Start the proxy in the background when TIMP is chosen, so that the first answer does not wait
/// for it and the footer shows the balance.
pub(crate) fn warm(connection: &crate::connection::Connection) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let connection = connection.clone();
    let _ = std::thread::Builder::new().name("timp-start".into()).spawn(move || {
        if let Ok(endpoint) = connection.timp_endpoint(&Cancellation::default()) {
            refresh_balance(&endpoint);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_errors_say_what_is_missing() {
        let old = start_error("usage: timp [-h]\ntimp: error: unrecognized arguments: --host 127.0.0.1\n", Some(2));
        assert!(old.contains("too old") && old.contains(NEEDS), "{old}");
        let node = start_error("Traceback\nerror: cannot reach https://user:pw@node.example/v2/SECRET\n", Some(1));
        assert_eq!(node, "`timp up` did not start: cannot reach https://node.example");
    }

    #[test]
    fn the_bundled_market_is_only_for_base() {
        assert!(require_mainnet(|| Ok(&timp::BASE)).is_ok());
        let error = require_mainnet(|| Ok(&timp::BASE_SEPOLIA)).unwrap_err();
        assert!(error.contains("TIMP_MARKET_ADDRESS"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn an_installer_that_hangs_is_stopped() {
        let mut command = std::process::Command::new("sh");
        command.args(["-c", "sleep 30"]);
        let started = Instant::now();
        let error = run_installer(command, Some(Duration::from_millis(200))).unwrap_err().to_string();
        assert!(error.contains("timed out"), "{error}");
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn balance_needs_an_accepted_token() {
        let health = object! {status: "ok", wallet: {usdc_balance_micro: 4_980_000, total_remaining_micro_usdc: 20_000}};
        assert_eq!(parse_balance(&health), Some(Balance { free: 4_980_000, locked: 20_000 }));
        assert_eq!(parse_balance(&object! {status: "ok"}), None);
    }
}
