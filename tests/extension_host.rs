//! Regressions for the Node extension host, driven over RPC with real extensions.
#![cfg(unix)]
use json::{JsonValue as Value, object};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(20);

struct Client {
    child: Child,
    output: Receiver<Value>,
    dir: PathBuf,
}

impl Client {
    /// `body` is the body of the extension factory. A `/ping` command is added.
    fn new(label: &str, body: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("typo-ext-host-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        fs::write(
            dir.join("ext.js"),
            format!(
                "import fs from \"node:fs\";\nimport {{execSync}} from \"node:child_process\";\n\
                 export default function (pi) {{\n\
                 pi.registerCommand(\"ping\", {{handler: async (_a, ctx) => ctx.ui.notify(\"pong\")}});\n{body}\n}}\n"
            ),
        )
        .unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_typo"))
            .args(["--mode", "rpc", "--offline", "--no-session", "-ne", "-e", "ext.js"])
            .current_dir(&dir)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", &dir)
            .env("PI_CODING_AGENT_DIR", &dir)
            .env("OPENROUTER_API_KEY", "dummy")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, output) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(json::parse(&line).unwrap()).is_err() {
                    break;
                }
            }
        });
        Self { child, output, dir }
    }
    fn send(&mut self, value: Value) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{}", value.dump()).unwrap();
    }
    #[track_caller]
    fn until(&self, what: &str, accept: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.output.recv_timeout(left) {
                Ok(frame) if accept(&frame) => return frame,
                Ok(_) => {}
                Err(error) => panic!("{error} waiting for {what}"),
            }
        }
    }
    #[track_caller]
    fn response(&mut self, request: Value) -> Value {
        let id = request["id"].clone();
        self.send(request);
        self.until("response", |f| f["type"] == "response" && f["id"] == id)
    }
    #[track_caller]
    fn command(&mut self, name: &str) -> Value {
        self.response(object! {type:"prompt",id:name,message:format!("/{name}")})
    }
    #[track_caller]
    fn ping(&mut self) {
        self.send(object! {type:"prompt",id:"ping",message:"/ping"});
        self.until("pong", |f| {
            assert!(
                !(f["id"] == "ping" && f["success"] == false),
                "{}",
                f.dump()
            );
            f["method"] == "notify" && f["message"] == "pong"
        });
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn a_session_action_followed_by_many_updates_does_not_deadlock() {
    let mut c = Client::new(
        "deadlock",
        r#"pi.on("session_info_changed", () => {});
        pi.registerCommand("flood", {handler: async (_a, ctx) => {
            pi.setSessionName("abc");
            for (let i = 0; i < 60; i++) ctx.ui.notify("n" + i);
        }});"#,
    );
    assert_eq!(c.command("flood")["success"], true);
}

#[test]
fn aborting_a_slow_handler_keeps_the_other_extensions_running() {
    let mut c = Client::new(
        "abort",
        r#"pi.on("user_bash", async () => { await new Promise((r) => setTimeout(r, 4000)); });"#,
    );
    c.send(object! {type:"bash",id:"bash",command:"true"});
    thread::sleep(Duration::from_millis(500));
    c.send(object! {type:"abort_bash",id:"abort"});
    c.until("bash response", |f| f["id"] == "bash");
    c.ping();
}

#[test]
fn a_message_from_a_timer_does_not_end_the_host() {
    let mut c = Client::new(
        "timer",
        r#"pi.registerCommand("later", {handler: async () => {
            setTimeout(() => pi.sendMessage({customType: "x", content: "late", display: true}), 100);
        }});"#,
    );
    assert_eq!(c.command("later")["success"], true);
    thread::sleep(Duration::from_millis(500));
    c.ping();
}

#[test]
fn a_hook_registered_after_load_still_runs() {
    let mut c = Client::new(
        "late-hook",
        r#"pi.registerCommand("watch", {handler: async () => {
            pi.on("session_info_changed", (event) => fs.writeFileSync("named", event.name));
        }});"#,
    );
    assert_eq!(c.command("watch")["success"], true);
    let response = c.response(object! {type:"set_session_name",id:"name",name:"new name"});
    assert_eq!(response["success"], true, "{}", response.dump());
    c.ping();
    assert_eq!(
        fs::read_to_string(c.dir.join("named")).unwrap_or_default(),
        "new name"
    );
}

#[test]
fn a_handler_that_throws_nothing_does_not_end_the_host() {
    let mut c = Client::new("throw-null", r#"pi.on("user_bash", () => { throw null; });"#);
    let response = c.response(object! {type:"bash",id:"bash",command:"true"});
    assert_eq!(response["success"], false, "{}", response.dump());
    c.ping();
}

#[test]
fn output_written_past_the_console_does_not_end_the_host() {
    let mut c = Client::new(
        "stdout",
        r#"pi.registerCommand("noisy", {handler: async () => {
            execSync("echo line; printf partial", {stdio: "inherit"});
            fs.writeSync(1, "raw");
        }});"#,
    );
    assert_eq!(c.command("noisy")["success"], true);
    c.ping();
}

#[test]
fn a_value_nested_too_deeply_fails_only_its_own_request() {
    let mut c = Client::new(
        "depth",
        r#"pi.registerCommand("deep", {handler: async () => {
            let value = {};
            for (let i = 0; i < 600; i++) value = {value};
            pi.appendEntry("tree", value);
        }});"#,
    );
    c.send(object! {type:"prompt",id:"deep",message:"/deep"});
    c.until("the failed request", |f| {
        f["type"] == "extension_error" || (f["id"] == "deep" && f["success"] == false)
    });
    c.ping();
}

#[test]
fn killing_typo_does_not_orphan_the_host() {
    let mut c = Client::new(
        "orphan",
        r#"pi.registerCommand("linger", {handler: async () => {
            setInterval(() => {}, 1000);
            fs.writeFileSync("node.pid", String(process.pid));
        }});"#,
    );
    assert_eq!(c.command("linger")["success"], true);
    let pid = fs::read_to_string(c.dir.join("node.pid")).unwrap();
    let running = || {
        fs::read_to_string(format!("/proc/{pid}/stat"))
            .is_ok_and(|stat| !stat.rsplit_once(')').unwrap().1.starts_with(" Z"))
    };
    if !PathBuf::from("/proc/self/stat").exists() {
        return;
    }
    assert!(running());
    c.child.kill().unwrap();
    c.child.wait().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while running() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
    let orphaned = running();
    if orphaned {
        let _ = Command::new("kill").args(["-9", &pid]).status();
    }
    assert!(!orphaned, "node {pid} outlived typo");
}
