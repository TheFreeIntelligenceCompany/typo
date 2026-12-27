//! Triggers: a local HTTP endpoint other apps can call to start a Typo run.
//!
//! `typo trigger serve` listens on the loopback interface. `POST /trigger/<name>` starts a
//! headless run (the same engine as `typo cron`) whose prompt is the trigger's template filled
//! in from the request. Every trigger needs credentials: a bearer token, or a GitHub-style
//! HMAC-SHA256 signature of the body. Both secrets live in the vault (`typo secret`).
use crate::{
    Error,
    automation::{self, RunSpec},
};
use json::{JsonValue as Value, object};
use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    process::ExitCode,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

const HELP: &str = "Usage:
  typo trigger add <name> <prompt> [options]   Define a trigger (use - to read the prompt from stdin)
  typo trigger list                            Triggers and how they authenticate
  typo trigger rm <name>                       Delete one (and the token add generated for it)
  typo trigger fire <name> [--data JSON|-]     Run one now, as a request would (no HTTP, no auth)
  typo trigger serve [--port N] [--bind ADDR]  Listen for requests (default 127.0.0.1:7717)
  typo trigger install | uninstall | status    Keep the listener running: at login, restarted if it stops

A request is `POST /trigger/<name>` with a JSON body and `Authorization: Bearer <token>` (or an
`X-Hub-Signature-256: sha256=<hmac>` header, as GitHub sends). It answers 202 and runs in the
background; add `?wait=1` to wait and get the result. A run that is still going makes the next
request answer 409.

The prompt template can use {{body}} (the whole body), {{body.a.b}} (a field of a JSON body),
{{header.x-name}} and {{query.name}}. Treat the payload as untrusted text: a trigger's runs
default to the read-only permission mode. Re-adding an existing name updates the trigger and
keeps its credentials unless you pass a secret flag.

Options for add:
  --token-secret NAME     Existing vault secret holding the bearer token (default: a new one is generated)
  --hmac-secret NAME      Existing vault secret to verify X-Hub-Signature-256 / X-Typo-Signature with
  --cwd DIR               Working directory (default: the current one)
  --model PROVIDER/MODEL  Model for its runs
  --permission-mode MODE  unrestricted, ask, auto or read-only (default: read-only)
  --tools a,b,c           Limit the built-in tools
  --timeout DURATION      Stop a run after this long (default: 30m)";

const MAX_HEADER: usize = 16 * 1024;
const MAX_BODY: usize = 1024 * 1024;
const MAX_CONNECTIONS: usize = 64;
/// The whole request, headers and body, must arrive within this long.
const REQUEST_DEADLINE: Duration = Duration::from_secs(15);
static CONNECTIONS: AtomicUsize = AtomicUsize::new(0);

/// Counts an open connection and gives the slot back however the handler ends, a panic included.
struct Slot;

impl Slot {
    fn take() -> Option<Self> {
        if CONNECTIONS.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
            CONNECTIONS.fetch_sub(1, Ordering::SeqCst);
            return None;
        }
        Some(Self)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        CONNECTIONS.fetch_sub(1, Ordering::SeqCst);
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Trigger {
    name: String,
    prompt: String,
    token_secret: Option<String>,
    hmac_secret: Option<String>,
    cwd: PathBuf,
    model: Option<String>,
    permission_mode: String,
    tools: Option<String>,
    timeout_secs: u64,
}

impl Trigger {
    fn to_json(&self) -> Value {
        let mut v = object! {
            prompt: self.prompt.as_str(), cwd: self.cwd.to_string_lossy().as_ref(),
            permissionMode: self.permission_mode.as_str(), timeoutSecs: self.timeout_secs,
        };
        for (key, value) in [("tokenSecret", &self.token_secret), ("hmacSecret", &self.hmac_secret), ("model", &self.model), ("tools", &self.tools)] {
            if let Some(value) = value {
                v[key] = value.as_str().into();
            }
        }
        v
    }

    fn from_json(name: &str, v: &Value) -> Option<Self> {
        Some(Self {
            name: name.to_owned(),
            prompt: v["prompt"].as_str()?.to_owned(),
            token_secret: v["tokenSecret"].as_str().map(str::to_owned),
            hmac_secret: v["hmacSecret"].as_str().map(str::to_owned),
            cwd: PathBuf::from(v["cwd"].as_str()?),
            model: v["model"].as_str().map(str::to_owned),
            permission_mode: v["permissionMode"].as_str().unwrap_or("read-only").to_owned(),
            tools: v["tools"].as_str().map(str::to_owned),
            timeout_secs: v["timeoutSecs"].as_u64().unwrap_or(crate::automation::DEFAULT_TIMEOUT_SECS),
        })
    }
}

fn path() -> Result<PathBuf, Error> {
    Ok(crate::resources::agent_dir()?.join("triggers.json"))
}

/// The stored triggers. Anything short of all of them is an error: the next save would erase the rest.
fn load() -> Result<Vec<Trigger>, Error> {
    let file = path()?;
    let text = match fs::read_to_string(&file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("Cannot read {}: {error}", file.display()).into()),
    };
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let document = json::parse(&text).map_err(|e| format!("Cannot read {}: {e}", file.display()))?;
    if !(document.is_object() && (document.is_empty() || document.len() == 1 && document["triggers"].is_object())) {
        return Err(format!("{} is not a list of triggers this version of Typo can read, so it is left alone. Fix or remove it by hand.", file.display()).into());
    }
    let triggers: Vec<Trigger> = document["triggers"].entries().filter_map(|(name, v)| Trigger::from_json(name, v)).collect();
    if triggers.len() != document["triggers"].len() {
        return Err(format!("{} holds entries this version of Typo cannot read, so it is left alone. Fix or remove them by hand.", file.display()).into());
    }
    Ok(triggers)
}

/// Held from reading the list to saving it, so two commands cannot drop each other's change.
fn lock_list() -> Result<Option<fs::File>, Error> {
    let file = path()?;
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    crate::fsutil::lock(&file.with_file_name(".triggers.lock"), true)
}

fn save(triggers: &[Trigger]) -> Result<(), Error> {
    let mut map = Value::new_object();
    for trigger in triggers {
        map[trigger.name.as_str()] = trigger.to_json();
    }
    crate::fsutil::write_private(&path()?, object! { triggers: map }.pretty(2).as_bytes())
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Environment first, then the vault: the same order `${NAME}` uses in configuration.
fn secret_value(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty()).or_else(|| crate::secret_command::lookup(name))
}

// ---------------------------------------------------------------------------------------------
// Request handling
// ---------------------------------------------------------------------------------------------

struct Request {
    method: String,
    path: String,
    query: HashMap<String, String>,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

fn authorized(trigger: &Trigger, request: &Request, secret: &dyn Fn(&str) -> Option<String>) -> bool {
    if let Some(name) = &trigger.token_secret {
        let given = request.headers.get("authorization").and_then(|h| h.strip_prefix("Bearer ").or_else(|| h.strip_prefix("bearer "))).unwrap_or("");
        if let Some(expected) = secret(name).filter(|e| !e.is_empty())
            && crate::bus::constant_time_eq(given.trim().as_bytes(), expected.as_bytes())
        {
            return true;
        }
    }
    if let Some(name) = &trigger.hmac_secret {
        let header = request.headers.get("x-hub-signature-256").or_else(|| request.headers.get("x-typo-signature"));
        if let (Some(header), Some(key)) = (header, secret(name).filter(|k| !k.is_empty())) {
            let expected = format!("sha256={}", crate::bus::hex_encode(&crate::bus::hmac_sha256(key.as_bytes(), &request.body)));
            if crate::bus::constant_time_eq(header.trim().as_bytes(), expected.as_bytes()) {
                return true;
            }
        }
    }
    // A trigger with no credentials configured is never open.
    false
}

fn lookup_path<'a>(value: &'a Value, path: &str) -> &'a Value {
    path.split('.').filter(|p| !p.is_empty()).fold(value, |current, part| match part.parse::<usize>() {
        Ok(index) if current.is_array() => &current[index],
        _ => &current[part],
    })
}

fn scalar(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(_) | Value::Short(_) => value.as_str().unwrap_or("").to_owned(),
        other => other.dump(),
    }
}

/// Fill `{{body}}`, `{{body.a.b}}`, `{{header.x}}` and `{{query.x}}` from the request.
/// How deep a JSON text nests, counting brackets inside strings too.
fn depth(json: &str) -> usize {
    let (mut now, mut most) = (0usize, 0);
    for byte in json.bytes() {
        match byte {
            b'[' | b'{' => now += 1,
            b']' | b'}' => now = now.saturating_sub(1),
            _ => {}
        }
        most = most.max(now);
    }
    most
}

fn render(template: &str, request: &Request) -> String {
    let text = String::from_utf8_lossy(&request.body).into_owned();
    let body = json::parse(&text).ok();
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some((before, after)) = rest.split_once("{{") {
        out.push_str(before);
        let Some((expression, next)) = after.split_once("}}") else {
            out.push_str("{{");
            rest = after;
            continue;
        };
        let key = expression.trim();
        let value = if key == "body" {
            // Indentation grows with depth: a deeply nested body goes in as it was sent.
            body.as_ref().filter(|_| text.len().saturating_mul(depth(&text)) <= 4 << 20)
                .map_or_else(|| text.clone(), |b| b.pretty(2))
        } else if let Some(path) = key.strip_prefix("body.") {
            body.as_ref().map(|b| scalar(lookup_path(b, path))).unwrap_or_default()
        } else if let Some(name) = key.strip_prefix("header.") {
            request.headers.get(&name.to_ascii_lowercase()).cloned().unwrap_or_default()
        } else if let Some(name) = key.strip_prefix("query.") {
            request.query.get(name).cloned().unwrap_or_default()
        } else {
            String::new()
        };
        out.push_str(&value);
        rest = next;
    }
    out.push_str(rest);
    out
}

fn spec(trigger: &Trigger, prompt: String) -> RunSpec {
    RunSpec {
        key: format!("trigger-{}", trigger.name),
        prompt,
        cwd: trigger.cwd.clone(),
        model: trigger.model.clone(),
        permission_mode: trigger.permission_mode.clone(),
        tools: trigger.tools.clone(),
        timeout: Duration::from_secs(trigger.timeout_secs),
        env: vec![("TYPO_TRIGGER".into(), trigger.name.clone())],
    }
}

fn tail(path: &std::path::Path, max: usize) -> String {
    let text = fs::read_to_string(path).unwrap_or_default();
    let start = text.len().saturating_sub(max);
    let start = (start..=text.len()).find(|i| text.is_char_boundary(*i)).unwrap_or(text.len());
    text[start..].to_owned()
}

fn respond(stream: &mut TcpStream, code: u16, body: &Value) {
    let reason = match code {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        411 => "Length Required",
        413 => "Payload Too Large",
        503 => "Service Unavailable",
        _ => "Error",
    };
    let payload = body.dump();
    let _ = write!(stream, "HTTP/1.1 {code} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}", payload.len());
    let _ = stream.flush();
    // Closing with request bytes still unread makes the operating system reset the connection,
    // and the client then never sees this answer. Say we are done, then let the client finish.
    let _ = stream.shutdown(std::net::Shutdown::Write);
    // One deadline for all of it: a timeout per read lets a byte every second hold a slot for days.
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut drained = 0usize;
    let mut sink = [0u8; 16 * 1024];
    while drained < 4 * MAX_BODY {
        match read_within(stream, &mut sink, deadline) {
            Ok(n) => drained += n,
            Err(_) => break,
        }
    }
}

/// One read, but never past the request's overall deadline: a client sending a byte every few
/// seconds must not be able to hold a connection for hours.
fn read_within(stream: &mut TcpStream, chunk: &mut [u8], deadline: Instant) -> Result<usize, (u16, &'static str)> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err((408, "request took too long"));
    }
    let _ = stream.set_read_timeout(Some(remaining.min(Duration::from_secs(10))));
    match stream.read(chunk) {
        Ok(0) => Err((400, "incomplete request")),
        Ok(n) => Ok(n),
        Err(error) if matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => Err((408, "request took too long")),
        Err(_) => Err((400, "incomplete request")),
    }
}

fn read_request(stream: &mut TcpStream) -> Result<Request, (u16, &'static str)> {
    let deadline = Instant::now() + REQUEST_DEADLINE;
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        if let Some(position) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
            break position;
        }
        if buffer.len() > MAX_HEADER {
            return Err((413, "headers too large"));
        }
        let n = read_within(stream, &mut chunk, deadline)?;
        buffer.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buffer[..header_end]).into_owned();
    let mut lines = head.lines();
    let mut first = lines.next().unwrap_or("").split_whitespace();
    let (Some(method), Some(target)) = (first.next(), first.next()) else {
        return Err((400, "bad request line"));
    };
    let headers: HashMap<String, String> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    if headers.contains_key("transfer-encoding") {
        return Err((411, "send a Content-Length instead of chunked encoding"));
    }
    let length = match headers.get("content-length") {
        Some(raw) => raw.parse::<usize>().map_err(|_| (400, "bad Content-Length"))?,
        None => 0,
    };
    if length > MAX_BODY {
        return Err((413, "body too large"));
    }
    let mut body = buffer[header_end + 4..].to_vec();
    while body.len() < length {
        let n = read_within(stream, &mut chunk, deadline)?;
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(length);
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    Ok(Request {
        method: method.to_owned(),
        path: path.to_owned(),
        query: url::form_urlencoded::parse(query.as_bytes()).into_owned().collect(),
        headers,
        body,
    })
}

fn handle(mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let request = match read_request(&mut stream) {
        Ok(request) => request,
        Err((code, message)) => return respond(&mut stream, code, &object! { error: message }),
    };
    if request.path == "/health" {
        return respond(&mut stream, 200, &object! { status: "ok" });
    }
    let Some(name) = request.path.strip_prefix("/trigger/").filter(|n| valid_name(n)) else {
        return respond(&mut stream, 404, &object! { error: "not found" });
    };
    if request.method != "POST" {
        return respond(&mut stream, 405, &object! { error: "use POST" });
    }
    let found = load().ok().and_then(|all| all.into_iter().find(|t| t.name == name));
    // An unknown trigger and a failed login get the same answer.
    let Some(trigger) = found.filter(|t| authorized(t, &request, &secret_value)) else {
        return respond(&mut stream, 401, &object! { error: "unauthorized" });
    };
    let prompt = render(&trigger.prompt, &request);
    let wait = request.query.get("wait").is_some_and(|v| matches!(v.as_str(), "1" | "true" | "yes"));
    if wait {
        return match automation::execute(&spec(&trigger, prompt)) {
            Ok(record) if record.status.starts_with("skipped") => respond(&mut stream, 409, &object! { error: "the previous run is still going" }),
            Ok(record) => respond(
                &mut stream,
                200,
                &object! { status: record.status.as_str(), exitCode: record.exit_code, durationMs: record.duration_ms, output: tail(&record.log, 8000) },
            ),
            Err(error) => respond(&mut stream, 503, &object! { error: error.to_string() }),
        };
    }
    // Claim the run before answering, so a request that arrives while one is going gets a 409.
    let (sender, receiver) = std::sync::mpsc::channel();
    let runner = trigger.clone();
    thread::spawn(move || {
        let outcome = automation::execute_with_start(&spec(&runner, prompt), |started| {
            let _ = sender.send(started);
        });
        if let Err(error) = outcome {
            eprintln!("trigger {}: {error}", runner.name);
        }
    });
    match receiver.recv_timeout(Duration::from_secs(10)) {
        Ok(Some(log)) => respond(&mut stream, 202, &object! { status: "started", trigger: name, log: log.to_string_lossy().as_ref() }),
        Ok(None) => respond(&mut stream, 409, &object! { error: "the previous run is still going" }),
        Err(_) => respond(&mut stream, 503, &object! { error: "could not start the run" }),
    }
}

fn serve(args: &[String]) -> Result<ExitCode, Error> {
    let mut port = 7717u16;
    let mut bind = "127.0.0.1".to_owned();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--port" => port = iter.next().and_then(|v| v.parse().ok()).ok_or("--port needs a number")?,
            "--bind" => bind = iter.next().cloned().ok_or("--bind needs an address")?,
            other => return Err(format!("Unknown option {other}\n\n{HELP}").into()),
        }
    }
    let triggers = load()?;
    let open: Vec<&str> = triggers.iter().filter(|t| t.token_secret.is_none() && t.hmac_secret.is_none()).map(|t| t.name.as_str()).collect();
    if !open.is_empty() {
        return Err(format!("These triggers have no credentials and would be open: {}. Recreate them with --token-secret or --hmac-secret.", open.join(", ")).into());
    }
    let listener = TcpListener::bind((bind.as_str(), port)).map_err(|e| format!("Cannot listen on {bind}:{port}: {e}"))?;
    let address = listener.local_addr()?;
    println!("listening on {address} ({} trigger{})", triggers.len(), if triggers.len() == 1 { "" } else { "s" });
    if !address.ip().is_loopback() {
        eprintln!("warning: {address} is reachable from other machines. Put TLS in front of it (a reverse proxy or tunnel); tokens travel in cleartext.");
    }
    let _ = std::io::stdout().flush();
    for stream in listener.incoming().flatten() {
        let Some(slot) = Slot::take() else {
            // Too many open connections: say so and drop this one, without waiting on it.
            let mut stream = stream;
            let _ = stream.set_write_timeout(Some(Duration::from_millis(200)));
            let _ = write!(stream, "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            continue;
        };
        thread::spawn(move || {
            let _slot = slot;
            handle(stream);
        });
    }
    Ok(ExitCode::SUCCESS)
}

/// Run `typo trigger serve` as a background service: launchd on macOS, a systemd user unit on Linux.
mod service {
    use super::*;
    use std::process::{Command, Stdio};

    const LABEL: &str = "com.typo.trigger";

    /// The extra arguments to `serve`, validated here so a bad value fails now, not at login.
    fn serve_arguments(args: &[String]) -> Result<Vec<String>, Error> {
        let mut out = Vec::new();
        let mut iter = args.iter();
        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "--port" => {
                    let port = iter.next().filter(|p| p.parse::<u16>().is_ok_and(|n| n > 0)).ok_or("--port needs a number from 1 to 65535")?;
                    out.extend(["--port".to_owned(), port.clone()]);
                }
                "--bind" => out.extend(["--bind".to_owned(), iter.next().cloned().ok_or("--bind needs an address")?]),
                other => return Err(format!("Unknown option {other}\n\n{HELP}").into()),
            }
        }
        Ok(out)
    }

    fn environment() -> Vec<(String, String)> {
        ["PATH", "TYPO_AGENT_DIR", "PI_CODING_AGENT_DIR", "HOME"].iter().filter_map(|n| std::env::var(n).ok().map(|v| (n.to_string(), v))).collect()
    }

    fn log() -> Result<PathBuf, Error> {
        let path = automation::dir()?.join("trigger.log");
        // launchd and systemd append to this file themselves, so create it owner-only first
        // rather than letting them leave a world-readable file.
        automation::private_log(&path)?;
        Ok(path)
    }

    #[cfg(target_os = "macos")]
    fn plist_path() -> Result<PathBuf, Error> {
        let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
        Ok(PathBuf::from(home).join("Library/LaunchAgents").join(format!("{LABEL}.plist")))
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    fn unit_path() -> Result<PathBuf, Error> {
        let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"))).ok_or("HOME is not set")?;
        Ok(config.join("systemd/user/typo-trigger.service"))
    }

    /// Quote one word for a systemd unit: double quotes and backslashes are escaped, and `%` and `$`,
    /// which systemd would otherwise expand as specifiers and variables, are doubled.
    #[cfg(any(test, all(unix, not(target_os = "macos"))))]
    fn systemd_quote(text: &str) -> String {
        let escaped = text.replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%").replace('$', "$$");
        format!("\"{escaped}\"")
    }

    #[cfg(test)]
    mod tests {
        use super::systemd_quote;

        #[test]
        fn systemd_words_are_quoted_and_do_not_expand() {
            assert_eq!(systemd_quote("/usr/bin/typo"), "\"/usr/bin/typo\"");
            assert_eq!(systemd_quote("a b\"c\\d"), "\"a b\\\"c\\\\d\"");
            assert_eq!(systemd_quote("/home/100%/$HOME"), "\"/home/100%%/$$HOME\"");
        }
    }

    pub(super) fn install(args: &[String]) -> Result<ExitCode, Error> {
        let extra = serve_arguments(args)?;
        let program = automation::scheduled_program()?;
        if load()?.iter().any(|t| t.token_secret.is_none() && t.hmac_secret.is_none()) {
            return Err("Some triggers have no credentials, so the listener would refuse to start. Fix them first (see `typo trigger list`).".into());
        }
        #[cfg(target_os = "macos")]
        {
            let arguments: String = ["trigger", "serve"].iter().map(|s| s.to_string()).chain(extra).map(|a| format!("<string>{}</string>", automation::xml(&a))).collect();
            let environment: String = environment().iter().map(|(k, v)| format!("<key>{k}</key><string>{}</string>", automation::xml(v))).collect();
            let log = automation::xml(&log()?.to_string_lossy());
            let text = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\n<key>Label</key><string>{LABEL}</string>\n<key>ProgramArguments</key><array><string>{}</string>{arguments}</array>\n<key>RunAtLoad</key><true/>\n<key>KeepAlive</key><true/>\n<key>StandardOutPath</key><string>{log}</string>\n<key>StandardErrorPath</key><string>{log}</string>\n<key>EnvironmentVariables</key><dict>{environment}</dict>\n</dict></plist>\n",
                automation::xml(&program.to_string_lossy())
            );
            let path = plist_path()?;
            fs::create_dir_all(path.parent().ok_or("No LaunchAgents folder")?)?;
            fs::write(&path, text)?;
            let target = format!("gui/{}", rustix::process::getuid().as_raw());
            let _ = Command::new("launchctl").args(["bootout", &format!("{target}/{LABEL}")]).stderr(Stdio::null()).status();
            if !Command::new("launchctl").args(["bootstrap", &target]).arg(&path).status().map_err(|e| format!("launchctl failed: {e}"))?.success() {
                return Err(format!("launchctl could not load the service. The file is at {}", path.display()).into());
            }
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let quote = systemd_quote;
            let command = [program.to_string_lossy().into_owned(), "trigger".into(), "serve".into()].into_iter().chain(extra).map(|a| quote(&a)).collect::<Vec<_>>().join(" ");
            let environment: String = environment().iter().map(|(k, v)| format!("Environment={}\n", quote(&format!("{k}={v}")))).collect();
            let text = format!("[Unit]\nDescription=Typo trigger listener\n\n[Service]\nExecStart={command}\n{environment}Restart=always\nRestartSec=3\nStandardOutput=append:{0}\nStandardError=append:{0}\n\n[Install]\nWantedBy=default.target\n", log()?.display());
            let path = unit_path()?;
            fs::create_dir_all(path.parent().ok_or("No systemd user folder")?)?;
            fs::write(&path, text)?;
            for args in [&["--user", "daemon-reload"][..], &["--user", "enable", "--now", "typo-trigger.service"]] {
                if !Command::new("systemctl").args(args).status().map_err(|e| format!("systemctl failed: {e}"))?.success() {
                    return Err(format!("systemctl {} failed. The unit is at {}", args.join(" "), path.display()).into());
                }
            }
        }
        #[cfg(not(unix))]
        {
            let _ = (&extra, &program);
            return Err("`typo trigger install` supports macOS and Linux.".into());
        }
        #[cfg(unix)]
        {
            println!("Installed. The listener starts at login and restarts if it stops; its output goes to {}.\nRemove it with: typo trigger uninstall", log()?.display());
            println!("Scheduled and triggered runs do not see your shell's environment: keep API keys in /login or the vault.");
            Ok(ExitCode::SUCCESS)
        }
    }

    pub(super) fn uninstall() -> Result<ExitCode, Error> {
        #[cfg(target_os = "macos")]
        {
            let _ = Command::new("launchctl").args(["bootout", &format!("gui/{}/{LABEL}", rustix::process::getuid().as_raw())]).stderr(Stdio::null()).status();
            println!("{}", if fs::remove_file(plist_path()?).is_ok() { "Uninstalled." } else { "It was not installed." });
            return Ok(ExitCode::SUCCESS);
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let _ = Command::new("systemctl").args(["--user", "disable", "--now", "typo-trigger.service"]).stderr(Stdio::null()).status();
            let existed = fs::remove_file(unit_path()?).is_ok();
            let _ = Command::new("systemctl").args(["--user", "daemon-reload"]).stderr(Stdio::null()).status();
            println!("{}", if existed { "Uninstalled." } else { "It was not installed." });
            return Ok(ExitCode::SUCCESS);
        }
        #[allow(unreachable_code)]
        Err("Nothing to uninstall on this platform.".into())
    }

    pub(super) fn status() -> Result<ExitCode, Error> {
        #[cfg(target_os = "macos")]
        let installed = plist_path().is_ok_and(|p| p.is_file());
        #[cfg(all(unix, not(target_os = "macos")))]
        let installed = unit_path().is_ok_and(|p| p.is_file());
        #[cfg(not(unix))]
        let installed = false;
        println!("service     {}", if installed { "installed (starts at login, restarted if it stops)" } else { "not installed: run `typo trigger install`" });
        println!("log         {}", log()?.display());
        Ok(ExitCode::SUCCESS)
    }
}

// ---------------------------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------------------------

/// The vault name `add` gives the bearer token it generates for `name`.
fn generated_secret_name(name: &str) -> String {
    format!("TYPO_TRIGGER_{}_TOKEN", name.to_ascii_uppercase().replace('-', "_"))
}

/// A vault name for a new token that no trigger, secret or environment variable already has:
/// `a-b`, `a_b` and `A-B` would otherwise all write the same one.
fn free_secret_name(name: &str, triggers: &[Trigger]) -> String {
    let base = generated_secret_name(name);
    let taken = |candidate: &str| {
        secret_value(candidate).is_some()
            || triggers.iter().any(|t| [&t.token_secret, &t.hmac_secret].into_iter().any(|s| s.as_deref() == Some(candidate)))
    };
    std::iter::once(base.clone()).chain((2..).map(|n| format!("{base}_{n}"))).find(|candidate| !taken(candidate)).unwrap_or(base)
}

/// Whether `add` could have made `secret` for the trigger `name`.
fn is_generated_for(name: &str, secret: &str) -> bool {
    secret
        .strip_prefix(&generated_secret_name(name))
        .is_some_and(|rest| rest.is_empty() || rest.strip_prefix('_').is_some_and(|n| n.parse::<u32>().is_ok()))
}

fn random_token() -> String {
    let mut bytes = [0u8; 24];
    let _ = getrandom::getrandom(&mut bytes);
    crate::bus::hex_encode(&bytes)
}

fn add(args: &[String]) -> Result<ExitCode, Error> {
    let mut positional = Vec::new();
    let (mut token_secret, mut hmac_secret, mut cwd, mut model, mut tools) = (None, None, None, None, None);
    let mut mode = "read-only".to_owned();
    let mut timeout = crate::automation::DEFAULT_TIMEOUT_SECS;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = |flag: &str| iter.next().cloned().ok_or_else(|| format!("{flag} needs a value"));
        match arg.as_str() {
            "--token-secret" => token_secret = Some(value("--token-secret")?),
            "--hmac-secret" => hmac_secret = Some(value("--hmac-secret")?),
            "--cwd" => cwd = Some(PathBuf::from(value("--cwd")?)),
            "--model" => model = Some(value("--model")?),
            "--tools" => tools = Some(value("--tools")?),
            "--permission-mode" => mode = value("--permission-mode")?,
            "--timeout" => {
                let raw = value("--timeout")?;
                timeout = crate::automation::parse_duration(&raw).ok_or_else(|| format!("Invalid --timeout `{raw}` (try 90s, 30m, 2h)"))?;
            }
            "-" => positional.push("-".to_owned()),
            flag if flag.starts_with("--") => return Err(format!("Unknown option {flag}\n\n{HELP}").into()),
            other => positional.push(other.to_owned()),
        }
    }
    let [name, prompt_parts @ ..] = positional.as_slice() else {
        return Err(format!("Give a name and a prompt\n\n{HELP}").into());
    };
    if !valid_name(name) {
        return Err("A trigger name is letters, digits, `-` and `_` (at most 64).".into());
    }
    let mut prompt = prompt_parts.join(" ");
    if prompt == "-" {
        prompt = std::io::read_to_string(std::io::stdin())?;
    }
    let prompt = prompt.trim().to_owned();
    if prompt.is_empty() {
        return Err("The prompt is empty.".into());
    }
    if crate::permissions::PermissionMode::parse(&mode).is_none() {
        return Err(format!("Invalid --permission-mode `{mode}` (unrestricted, ask, auto or read-only)").into());
    }
    for secret in [&token_secret, &hmac_secret].into_iter().flatten() {
        if !crate::secret_command::valid_name(secret) {
            return Err(format!("`{secret}` is not a secret name (letters, digits and underscores)").into());
        }
        // A trigger whose secret is unset rejects every request; say so now, not at the first call.
        if secret_value(secret).is_none() {
            return Err(format!("No secret named {secret} in the vault or the environment. Create it first with: typo secret set {secret}").into());
        }
    }
    let _lock = lock_list()?;
    let mut all = load()?;
    let prior = all.iter().find(|t| t.name == *name).map(|t| (t.token_secret.clone(), t.hmac_secret.clone()));
    let mut generated = None;
    let mut kept = false;
    if token_secret.is_none() && hmac_secret.is_none() {
        match prior.clone() {
            // Re-adding a trigger without secret flags keeps its credentials: rotating the
            // token would start failing its callers' requests with no warning.
            Some((token, hmac)) if token.is_some() || hmac.is_some() => {
                token_secret = token;
                hmac_secret = hmac;
                kept = true;
            }
            _ => {
                let secret = free_secret_name(name, &all);
                let token = random_token();
                crate::secret_command::store(&secret, &token)?;
                token_secret = Some(secret.clone());
                generated = Some((secret, token));
            }
        }
    }
    let cwd = std::path::absolute(cwd.map_or_else(std::env::current_dir, Ok)?)?;
    if !cwd.is_dir() {
        return Err(format!("{} is not a directory", cwd.display()).into());
    }
    let trigger = Trigger { name: name.clone(), prompt, token_secret, hmac_secret, cwd, model, permission_mode: mode, tools, timeout_secs: timeout };
    all.retain(|t| t.name != trigger.name);
    all.push(trigger);
    all.sort_by(|a, b| a.name.cmp(&b.name));
    save(&all)?;
    match (prior.is_some(), kept) {
        (true, true) => println!("Updated trigger `{name}`: POST /trigger/{name} (kept its existing credentials)"),
        (true, false) => println!("Updated trigger `{name}`: POST /trigger/{name}"),
        (false, _) => println!("Added trigger `{name}`: POST /trigger/{name}"),
    }
    if let Some((secret, token)) = generated {
        use std::io::IsTerminal;
        if std::io::stdout().is_terminal() {
            println!("Bearer token (shown once, kept in the vault as {secret}):\n  {token}");
        } else {
            println!("A bearer token was generated and stored in the vault as {secret}. Show it yourself with: typo secret get {secret} --show");
        }
    }
    println!("Start the listener with: typo trigger serve");
    Ok(ExitCode::SUCCESS)
}

fn list() -> Result<ExitCode, Error> {
    let all = load()?;
    if all.is_empty() {
        println!("No triggers. Add one with: typo trigger add deploy 'A deploy finished: {{{{body}}}}'");
    }
    for t in all {
        let auth = match (&t.token_secret, &t.hmac_secret) {
            (Some(a), Some(b)) => format!("token {a} or signature {b}"),
            (Some(a), None) => format!("token {a}"),
            (None, Some(b)) => format!("signature {b}"),
            (None, None) => "NO CREDENTIALS (will not be served)".to_owned(),
        };
        println!("{}  POST /trigger/{}  ·  {auth}  ·  {}  ·  {}", t.name, t.name, t.permission_mode, t.cwd.display());
    }
    Ok(ExitCode::SUCCESS)
}

/// The trigger's name and `--data` value, read in order so that the value is never taken for the name.
fn fire_arguments(args: &[String]) -> Result<(&String, Option<&str>), Error> {
    const USAGE: &str = "Usage: typo trigger fire <name> [--data <text|->]";
    let (mut name, mut data) = (None, None);
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        if arg == "--data" && data.is_none() {
            data = Some(rest.next().ok_or(USAGE)?.as_str());
        } else if !arg.starts_with('-') && name.is_none() {
            name = Some(arg);
        } else {
            return Err(format!("Unexpected `{arg}`. {USAGE}").into());
        }
    }
    Ok((name.ok_or("Give a trigger name")?, data))
}

fn fire(args: &[String]) -> Result<ExitCode, Error> {
    let (name, data) = fire_arguments(args)?;
    let data = match data {
        Some("-") => std::io::read_to_string(std::io::stdin())?,
        Some(d) => d.to_owned(),
        None => String::new(),
    };
    let trigger = load()?.into_iter().find(|t| &t.name == name).ok_or_else(|| format!("No trigger `{name}`"))?;
    let request = Request { method: "POST".into(), path: format!("/trigger/{name}"), query: HashMap::new(), headers: HashMap::new(), body: data.into_bytes() };
    let record = automation::execute(&spec(&trigger, render(&trigger.prompt, &request)))?;
    print!("{}", fs::read_to_string(&record.log).unwrap_or_default());
    println!("\n{} · {:.1}s · {}", record.status, record.duration_ms as f64 / 1000.0, record.log.display());
    Ok(if record.status == "ok" { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

/// Delete a trigger. The bearer token `add` generated for it goes too, since nothing else can use
/// it; a secret the user named with --token-secret or --hmac-secret stays in the vault.
fn remove(args: &[String]) -> Result<ExitCode, Error> {
    let name = args.first().ok_or("Give a trigger name")?;
    let _lock = lock_list()?;
    let mut all = load()?;
    let Some(index) = all.iter().position(|t| &t.name == name) else {
        return Err(format!("No trigger `{name}`").into());
    };
    let removed = all.remove(index);
    save(&all)?;
    // Another trigger may name it with --token-secret, so keep it while one still does.
    let generated = removed.token_secret.filter(|secret| {
        is_generated_for(name, secret) && !all.iter().any(|t| t.token_secret.as_deref() == Some(secret.as_str()))
    });
    match generated {
        Some(secret) if crate::secret_command::forget(&secret)? => println!("Removed trigger `{name}` and its generated token {secret}."),
        _ => println!("Removed trigger `{name}`."),
    }
    Ok(ExitCode::SUCCESS)
}

pub(crate) fn run(args: Vec<String>) -> Result<ExitCode, Error> {
    let Some((command, rest)) = args.split_first() else {
        println!("{HELP}");
        return Ok(ExitCode::SUCCESS);
    };
    match command.as_str() {
        "-h" | "--help" | "help" => {
            println!("{HELP}");
            Ok(ExitCode::SUCCESS)
        }
        "add" => add(rest),
        "list" | "ls" => list(),
        "rm" | "remove" | "delete" => remove(rest),
        "fire" | "test" => fire(rest),
        "serve" => serve(rest),
        "install" => service::install(rest),
        "uninstall" => service::uninstall(),
        "status" => service::status(),
        other => Err(format!("Unknown trigger command `{other}`\n\n{HELP}").into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(body: &str) -> Request {
        Request {
            method: "POST".into(),
            path: "/trigger/x".into(),
            query: HashMap::from([("env".to_owned(), "prod".to_owned())]),
            headers: HashMap::from([("x-github-event".to_owned(), "push".to_owned())]),
            body: body.as_bytes().to_vec(),
        }
    }

    #[test]
    fn a_fired_triggers_data_is_not_its_name_and_a_nested_body_stays_small() {
        let args = |list: &[&str]| list.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>();
        let given = args(&["--data", "hi", "deploy"]);
        let (name, data) = fire_arguments(&given).unwrap();
        assert_eq!((name.as_str(), data), ("deploy", Some("hi")));
        for wrong in [&["deploy", "--data"][..], &["deploy", "--dat", "x"], &["deploy", "extra"]] {
            assert!(fire_arguments(&args(wrong)).is_err(), "{wrong:?}");
        }
        let body = format!("{}{}{}", "[".repeat(500), "1,".repeat(20_000) + "1", "]".repeat(500));
        let request = Request { method: "POST".into(), path: String::new(), query: HashMap::new(), headers: HashMap::new(), body: body.clone().into_bytes() };
        assert_eq!(render("{{body}}", &request), body);
    }

    #[test]
    fn hmac_matches_the_published_test_vectors() {
        // RFC 4231, test cases 1 and 2.
        assert_eq!(crate::bus::hex_encode(&crate::bus::hmac_sha256(&[0x0b; 20], b"Hi There")), "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7");
        assert_eq!(crate::bus::hex_encode(&crate::bus::hmac_sha256(b"Jefe", b"what do ya want for nothing?")), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
        // A key longer than the block size is hashed first (RFC 4231, test case 6).
        assert_eq!(
            crate::bus::hex_encode(&crate::bus::hmac_sha256(&[0xaa; 131], b"Test Using Larger Than Block-Size Key - Hash Key First")),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    #[test]
    fn templates_fill_from_the_body_headers_and_query() {
        let r = request(r#"{"service":"api","result":{"ok":false,"items":[{"id":7}]},"n":3}"#);
        let out = render("{{body.service}} ok={{ body.result.ok }} id={{body.result.items.0.id}} n={{body.n}} ev={{header.X-GitHub-Event}} env={{query.env}} gone=[{{body.nope}}]", &r);
        assert_eq!(out, "api ok=false id=7 n=3 ev=push env=prod gone=[]");
        assert!(render("all: {{body}}", &r).contains("\"service\": \"api\""));
        assert_eq!(render("raw: {{body}}", &request("plain text")), "raw: plain text");
        assert_eq!(render("open {{ never closed", &r), "open {{ never closed");
    }

    /// `add` reads and writes the trigger list and the vault, both located through the agent
    /// directory's environment, so this runs in a child process with a private agent dir.
    #[test]
    fn re_adding_a_trigger_keeps_its_credentials() {
        const CHILD: &str = "TYPO_TEST_TRIGGER_READD_CHILD";
        if std::env::var_os(CHILD).is_some() {
            add(&["t1".to_owned(), "hi".to_owned()]).unwrap();
            let first = load().unwrap().into_iter().find(|t| t.name == "t1").unwrap();
            let secret = first.token_secret.clone().unwrap();
            let token = secret_value(&secret).unwrap();
            add(&["t1".to_owned(), "other".to_owned()]).unwrap();
            let all = load().unwrap();
            assert_eq!(all.len(), 1, "re-adding replaces the trigger, not adds a second");
            let updated = &all[0];
            assert_eq!(updated.prompt, "other");
            assert_eq!(updated.token_secret.as_deref(), Some(secret.as_str()), "the secret name is kept");
            assert_eq!(secret_value(&secret).as_deref(), Some(token.as_str()), "the stored token is not rotated");
            // Explicit secret flags still take effect on a re-add.
            crate::secret_command::store("MY_OWN_TOKEN", "synthetic-test-token").unwrap();
            add(&["t1".to_owned(), "third".to_owned(), "--token-secret".to_owned(), "MY_OWN_TOKEN".to_owned()]).unwrap();
            assert_eq!(load().unwrap()[0].token_secret.as_deref(), Some("MY_OWN_TOKEN"));
            return;
        }
        let dir = std::env::temp_dir().join(format!("typo-trigger-readd-{}", std::process::id()));
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "trigger::tests::re_adding_a_trigger_keeps_its_credentials"])
            .env(CHILD, "1")
            .env("TYPO_AGENT_DIR", &dir)
            .output()
            .unwrap();
        assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"), "{}", String::from_utf8_lossy(&output.stdout));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn credentials_are_checked_and_a_trigger_without_any_is_never_open() {
        let vault = |name: &str| (name == "SECRET").then(|| "s3cret".to_owned());
        let trigger = |token: Option<&str>, hmac: Option<&str>| Trigger {
            name: "x".into(), prompt: "p".into(), token_secret: token.map(str::to_owned), hmac_secret: hmac.map(str::to_owned),
            cwd: "/".into(), model: None, permission_mode: "read-only".into(), tools: None, timeout_secs: 1,
        };
        let mut r = request("{}");
        assert!(!authorized(&trigger(Some("SECRET"), None), &r, &vault), "no header");
        r.headers.insert("authorization".into(), "Bearer wrong".into());
        assert!(!authorized(&trigger(Some("SECRET"), None), &r, &vault));
        r.headers.insert("authorization".into(), "Bearer s3cret".into());
        assert!(authorized(&trigger(Some("SECRET"), None), &r, &vault));
        assert!(!authorized(&trigger(Some("MISSING"), None), &r, &vault), "an unset secret never matches");
        assert!(!authorized(&trigger(None, None), &r, &vault), "no credentials configured");
        let mut signed = request("{\"a\":1}");
        signed.headers.insert("x-hub-signature-256".into(), format!("sha256={}", crate::bus::hex_encode(&crate::bus::hmac_sha256(b"s3cret", b"{\"a\":1}"))));
        assert!(authorized(&trigger(None, Some("SECRET")), &signed, &vault));
        signed.body = b"{\"a\":2}".to_vec();
        assert!(!authorized(&trigger(None, Some("SECRET")), &signed, &vault), "body changed after signing");
    }

    #[test]
    fn names_and_constant_time_comparison() {
        assert!(valid_name("deploy-1_x") && !valid_name("a/b") && !valid_name("") && !valid_name(&"a".repeat(65)));
        assert!(crate::bus::constant_time_eq(b"abc", b"abc") && !crate::bus::constant_time_eq(b"abc", b"abd") && !crate::bus::constant_time_eq(b"abc", b"abcd"));
    }
}
