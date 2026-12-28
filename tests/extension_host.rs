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

#[test]
fn a_context_handler_cannot_empty_the_conversation_by_mistake() {
    // Nothing listens on the port: the hooks run, then the real request fails.
    let mut c = Client::new(
        "context",
        r#"pi.registerProvider("dead", {baseUrl: "http://127.0.0.1:9/v1", apiKey: "x", api: "openai-completions",
            models: [{id: "m", name: "m", reasoning: false, input: ["text"],
                cost: {input: 0, output: 0, cacheRead: 0, cacheWrite: 0}, contextWindow: 9000, maxTokens: 100}]});
        pi.on("context", () => ({messages: ["not a message"]}));
        pi.on("context_with_system", ({messages}) => { messages.push({content: "no role"}); });
        pi.on("context_with_system", ({messages}) => fs.writeFileSync("seen", messages.map(m => m.role).join()));"#,
    );
    let response = c.response(object! {type:"set_model",id:"model",provider:"dead",modelId:"m"});
    assert_eq!(response["success"], true, "{}", response.dump());
    c.send(object! {type:"prompt",id:"prompt",message:"hello"});
    for event in ["context", "context_with_system"] {
        c.until(event, |f| {
            f["type"] == "extension_error" && f["event"] == event
                && f["extensionPath"].as_str().is_some_and(|p| p.ends_with("ext.js"))
        });
    }
    let deadline = Instant::now() + WAIT;
    // The file exists, empty, for a moment before Node writes it.
    let seen = || fs::read_to_string(c.dir.join("seen")).unwrap_or_default();
    while seen().is_empty() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(seen(), "system,user");
}

#[test]
fn a_session_entry_that_cannot_be_saved_is_thrown_to_the_caller() {
    let mut c = Client::new(
        "entry",
        r#"pi.registerCommand("save", {handler: async () => {
            const loop = {}; loop.self = loop;
            const thrown = [1n, loop].map(data => {
                try { pi.appendEntry("bad", data); return "kept"; } catch (error) { return "thrown"; }
            });
            fs.writeFileSync("thrown", thrown.join());
        }});"#,
    );
    assert_eq!(c.command("save")["success"], true);
    assert_eq!(fs::read_to_string(c.dir.join("thrown")).unwrap(), "thrown,thrown");
}

#[test]
fn an_extension_cannot_close_the_protocol_pipe() {
    let mut c = Client::new(
        "close",
        r#"pi.registerCommand("close", {handler: async () => {
            const {pipeline} = await import("node:stream/promises");
            const {Readable} = await import("node:stream");
            await pipeline(Readable.from(["piped"]), process.stdout);
            await new Promise(done => process.stdout.end("last", done));
            process.stdout.destroy();
        }});"#,
    );
    assert_eq!(c.command("close")["success"], true);
    c.ping();
}

#[test]
fn abort_ends_a_command_that_blocks_the_host() {
    let mut c = Client::new(
        "blocked",
        r#"pi.registerCommand("spin", {handler: async () => { fs.writeFileSync("spinning", ""); for (;;) {} }});"#,
    );
    c.send(object! {type:"prompt",id:"spin",message:"/spin"});
    let deadline = Instant::now() + WAIT;
    while !c.dir.join("spinning").exists() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
    c.send(object! {type:"abort",id:"abort"});
    c.until("the ended command", |f| f["id"] == "spin" && f["success"] == false);
    drop(c.child.stdin.take());
    while c.child.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "typo did not exit");
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_line_separator_inside_a_frame_does_not_split_it() {
    let mut c = Client::new(
        "u2028",
        r#"pi.registerCommand("say", {handler: async (args, ctx) => ctx.ui.notify("[" + args + "]")});"#,
    );
    c.send(object! {type:"prompt",id:"say",message:"/say a\u{2028}b\u{2029}c"});
    c.until("echo", |f| f["message"] == "[a\u{2028}b\u{2029}c]");
    c.ping();
}

/// `ctx.ui.setToolsExpanded` reaches Typo only from the terminal.
#[test]
fn set_tools_expanded_without_a_boolean_leaves_the_extensions_running() {
    const SCRIPT: &str = r##"
import os, pathlib, pty, re, select, subprocess, sys, tempfile, time
with tempfile.TemporaryDirectory() as temp:
    root = pathlib.Path(temp)
    (root / "e.js").write_text('''export default pi => {
  pi.registerCommand("expand", {handler: async (_a, ctx) => { ctx.ui.setToolsExpanded(); ctx.ui.notify("expanded-done"); }});
  pi.registerCommand("second", {handler: async (_a, ctx) => ctx.ui.notify("still-" + "running")});
};''')
    env = {"PATH": os.environ["PATH"], "HOME": temp, "TYPO_AGENT_DIR": temp, "TYPO_SKIP_ONBOARDING": "1", "PI_OFFLINE": "1", "TERM": "xterm-256color"}
    m, s = pty.openpty()
    p = subprocess.Popen([sys.argv[1], "--no-session", "-ne", "-e", "e.js"], stdin=s, stdout=s, stderr=s, env=env, cwd=temp, preexec_fn=os.setsid)
    os.close(s)
    buf = bytearray()
    def wait(needle):
        end = time.monotonic() + 20
        while needle not in re.sub(r"\x1b(\[[0-9;?<>=]*[A-Za-z]|\][^\x07\x1b]*(\x07|\x1b\\))", "", buf.decode("utf8", "replace")):
            assert time.monotonic() < end, buf[-3000:]
            if select.select([m], [], [], 0.05)[0]: buf.extend(os.read(m, 65536))
    try:
        wait("/help commands")
        os.write(m, b"/expand\r")
        wait("expanded-done")
        os.write(m, b"/second\r")
        wait("still-running")
    finally:
        p.kill(); p.wait(); os.close(m)
"##;
    let output = Command::new("python3").args(["-I", "-c", SCRIPT, env!("CARGO_BIN_EXE_typo")]).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn a_session_shutdown_handler_that_never_returns_does_not_keep_typo_running() {
    let mut c = Client::new(
        "shutdown-hang",
        r#"pi.on("session_shutdown", () => new Promise(() => {}));"#,
    );
    c.ping();
    drop(c.child.stdin.take());
    c.until("the error naming the extension", |f| {
        f["type"] == "extension_error"
            && f["extensionPath"].as_str().is_some_and(|path| path.ends_with("ext.js"))
            && f["error"].as_str().is_some_and(|error| error.contains("did not finish"))
    });
    let deadline = Instant::now() + WAIT;
    while c.child.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "Typo did not exit");
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn an_ended_host_tells_an_rpc_client_what_it_can_do() {
    let mut c = Client::new("exited", r#"pi.registerCommand("die", {handler: async () => process.exit(3)});"#);
    assert_eq!(c.command("die")["success"], false);
    let again = c.command("ping");
    assert!(again["error"].as_str().is_some_and(|error| error.contains("over RPC or ACP, restart Typo")), "{}", again.dump());
}

#[test]
fn a_program_started_with_pi_exec_ends_with_typo() {
    let mut c = Client::new(
        "exec",
        r#"pi.registerCommand("run", {handler: async () => { await pi.exec("sh", ["-c", "echo $$ > pid; exec sleep 30"]); }});"#,
    );
    c.send(object! {type:"prompt",id:"run",message:"/run"});
    let file = c.dir.join("pid");
    let deadline = Instant::now() + WAIT;
    let pid = loop {
        if let Some(pid) = fs::read_to_string(&file).ok().and_then(|text| text.trim().parse::<i32>().ok()) {
            break pid;
        }
        assert!(Instant::now() < deadline, "the program did not start");
        thread::sleep(Duration::from_millis(20));
    };
    drop(c.child.stdin.take());
    while c.child.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "Typo did not exit");
        thread::sleep(Duration::from_millis(20));
    }
    // Gone, or ended and not yet collected by its new parent.
    let running = || fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| !stat.contains(") Z "));
    while cfg!(target_os = "linux") && running() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
    let left = cfg!(target_os = "linux") && running();
    if left {
        // It is the `sleep` this test started.
        let _ = Command::new("kill").arg(pid.to_string()).status();
    }
    assert!(!left, "{pid} is still running");
}
