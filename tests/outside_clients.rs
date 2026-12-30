//! How Typo answers programs that drive it (RPC, ACP, MCP): the real binary, real files.
//! Nothing here reaches a provider: every case ends before a request would be made.
#![cfg(unix)]

use json::{JsonValue as Value, object};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

struct Client {
    child: Child,
    out: Receiver<Value>,
    dir: PathBuf,
}

/// A home with one saved conversation, `saved`, that holds a tool call and its result.
fn home(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("typo-outside-{label}-{}", std::process::id()));
    fs::create_dir_all(dir.join("sessions")).unwrap();
    fs::create_dir_all(dir.join("work")).unwrap();
    let dir = fs::canonicalize(dir).unwrap();
    let lines = [
        object! {"type":"session",version:3,id:"saved",timestamp:"2026-01-01T00:00:00.000Z",cwd:dir.join("work").to_str().unwrap()},
        object! {"type":"message",id:"a1",parentId:Value::Null,timestamp:"2026-01-01T00:00:01.000Z",
            message:{role:"user",content:"list the files",timestamp:1}},
        object! {"type":"message",id:"a2",parentId:"a1",timestamp:"2026-01-01T00:00:02.000Z",
            message:{role:"assistant",content:[{"type":"text",text:"Looking."},{"type":"toolCall",id:"call-7",name:"bash",arguments:{command:"ls"}}],
                api:"openai-completions",provider:"openrouter",model:"m",stopReason:"toolUse",timestamp:2}},
        object! {"type":"message",id:"a3",parentId:"a2",timestamp:"2026-01-01T00:00:03.000Z",
            message:{role:"toolResult",toolCallId:"call-7",toolName:"bash",content:[{"type":"text",text:"a.txt"}],isError:false,timestamp:3}},
    ];
    let text: String = lines.iter().map(|line| line.dump() + "\n").collect();
    fs::write(dir.join("sessions/2026-01-01T00-00-00-000Z_saved.jsonl"), text).unwrap();
    dir
}

impl Client {
    fn new(dir: PathBuf, args: &[&str]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_typo"))
            .args(args)
            .env_clear()
            .env("HOME", &dir)
            .env("PI_CODING_AGENT_DIR", &dir)
            .env("TYPO_SESSION_DIR", dir.join("sessions"))
            .env("OPENROUTER_API_KEY", "not-a-key")
            .env("PATH", std::env::var_os("PATH").unwrap())
            .current_dir(dir.join("work"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (send, out) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if send.send(json::parse(&line).unwrap()).is_err() {
                    break;
                }
            }
        });
        Self { child, out, dir }
    }
    fn send(&mut self, frame: Value) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{}", frame.dump()).unwrap();
    }
    /// Every frame up to and including the first that `done` accepts.
    #[track_caller]
    fn until(&self, done: impl Fn(&Value) -> bool) -> Vec<Value> {
        let mut frames: Vec<Value> = Vec::new();
        while !frames.last().is_some_and(&done) {
            match self.out.recv_timeout(Duration::from_secs(30)) {
                Ok(frame) => frames.push(frame),
                Err(error) => panic!("{error}; got {:?}", frames.iter().map(Value::dump).collect::<Vec<_>>()),
            }
        }
        frames
    }
    fn rpc(&mut self, mut command: Value) -> Value {
        command["id"] = "q".into();
        self.send(command);
        self.until(|f| f["type"] == "response" && f["id"] == "q").pop().unwrap()
    }
    /// The response to a JSON-RPC request, with the notifications that came before it.
    fn call(&mut self, method: &str, params: Value) -> (Value, Vec<Value>) {
        self.send(object! {jsonrpc:"2.0",id:7,method:method,params:params});
        let mut frames = self.until(|f| f["id"] == 7);
        (frames.pop().unwrap(), frames)
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn rpc_refuses_terminal_commands_and_bad_fields() {
    let mut c = Client::new(home("rpc"), &["--mode", "rpc", "--no-session"]);
    for kind in ["prompt", "steer", "follow_up"] {
        let answer = c.rpc(object! {"type":kind,message:"/undo"});
        assert_eq!(answer["success"], false, "{}", answer.dump());
        assert_eq!(answer["error"], "/undo works only in the interactive terminal");
    }
    let answer = c.rpc(object! {"type":"prompt",message:"/new"});
    assert_eq!(answer["error"], "/new works only in the interactive terminal; send the new_session command instead");
    let answer = c.rpc(object! {"type":"prompt",message:"hi",images:"x"});
    assert_eq!(answer["error"], "Expected images to be an array");
    let answer = c.rpc(object! {"type":"switch_session",sessionPath:"/dev/null/x/s.jsonl"});
    assert!(answer["error"].as_str().unwrap().starts_with("/dev/null/x/s.jsonl: "), "{}", answer.dump());
}

/// The prompt was accepted and then failed: stdout says why before `agent_settled`.
#[track_caller]
fn failure_of_accepted_prompt(c: &mut Client) -> String {
    assert_eq!(c.rpc(object! {"type":"prompt",message:"hi"})["success"], true);
    let frames = c.until(|f| f["type"] == "agent_settled");
    let failed = frames
        .iter()
        .find(|f| f["type"] == "message_end" && f["message"]["stopReason"] == "error")
        .unwrap_or_else(|| panic!("no error message: {:?}", frames.iter().map(Value::dump).collect::<Vec<_>>()));
    failed["message"]["errorMessage"].as_str().unwrap().to_owned()
}

#[test]
fn rpc_says_why_an_accepted_prompt_could_not_be_saved() {
    let dir = home("save");
    let file = dir.join("sessions/2026-01-01T00-00-00-000Z_saved.jsonl");
    let mut c = Client::new(dir, &["--mode", "rpc", "--session", file.to_str().unwrap()]);
    c.rpc(object! {"type":"get_state"});
    fs::set_permissions(&file, fs::Permissions::from_mode(0o400)).unwrap();
    let said = failure_of_accepted_prompt(&mut c);
    assert!(said.contains("denied"), "{said}");
}

#[test]
fn rpc_says_that_the_extension_host_is_gone() {
    let dir = home("die");
    let extension = dir.join("die.js");
    fs::write(
        &extension,
        "module.exports = pi => { pi.on('before_agent_start', () => {}); pi.registerCommand('die', {description:'die', handler: async () => process.exit(7)}); };",
    )
    .unwrap();
    let mut c = Client::new(
        dir,
        &["--mode", "rpc", "--no-session", "-e", extension.to_str().unwrap()],
    );
    assert_eq!(c.rpc(object! {"type":"prompt",message:"/die"})["success"], false);
    // Refused at once: the extension could have changed what is sent.
    for _ in 0..2 {
        let answer = c.rpc(object! {"type":"prompt",message:"hi"});
        assert_eq!(answer["success"], false, "{}", answer.dump());
        let said = answer["error"].as_str().unwrap();
        assert!(said.contains("the extensions have stopped") && said.contains("restart Typo"), "{said}");
    }
}

#[test]
fn acp_refuses_terminal_commands_and_replays_the_whole_conversation() {
    let mut c = Client::new(home("acp"), &["acp"]);
    let work = c.dir.join("work");
    c.call("initialize", object! {protocolVersion:1});
    // Twice: once from the file, once while the session is already open here.
    for _ in 0..2 {
        let (answer, updates) = c.call("session/load", object! {sessionId:"saved",cwd:work.to_str().unwrap()});
        assert!(answer["error"].is_null(), "{}", answer.dump());
        let seen: Vec<_> = updates
            .iter()
            .map(|f| &f["params"]["update"])
            .filter(|u| !u["sessionUpdate"].is_null())
            .map(|u| (u["sessionUpdate"].as_str().unwrap(), u["toolCallId"].as_str(), u["status"].as_str()))
            .filter(|(kind, ..)| kind.starts_with("user") || kind.starts_with("agent") || kind.starts_with("tool"))
            .collect();
        assert_eq!(
            seen,
            [
                ("user_message_chunk", None, None),
                ("agent_message_chunk", None, None),
                ("tool_call", Some("call-7"), Some("in_progress")),
                ("tool_call_update", Some("call-7"), Some("completed")),
            ]
        );
    }
    let (answer, _) = c.call("session/prompt", object! {sessionId:"saved",prompt:[{"type":"text",text:"/undo"}]});
    assert_eq!(answer["error"]["message"], "/undo works only in the interactive terminal", "{}", answer.dump());
}

#[test]
fn mcp_typo_prompt_refuses_commands_and_unknown_or_unsafe_session_ids() {
    let mut c = Client::new(home("mcp"), &["mcp", "serve"]);
    c.call("initialize", object! {protocolVersion:"2025-06-18",capabilities:{},clientInfo:{name:"t",version:"1"}});
    let mut ask = |arguments: Value| {
        let (answer, _) = c.call("tools/call", object! {name:"typo_prompt",arguments:arguments});
        assert_eq!(answer["result"]["isError"], true, "{}", answer.dump());
        answer["result"]["content"][0]["text"].as_str().unwrap().to_owned()
    };
    let refused = "/undo works only in the interactive terminal";
    assert_eq!(ask(object! {prompt:"/undo"}), refused);
    assert_eq!(ask(object! {prompt:"/undo",goal_max_continuations:2}), refused);
    // Both spellings of the id open the saved conversation.
    assert_eq!(ask(object! {prompt:"/undo",session_id:"saved"}), refused);
    assert_eq!(ask(object! {prompt:"/undo",sessionId:"saved"}), refused);
    let said = ask(object! {prompt:"hi",sessionId:"nope"});
    assert!(said.contains("No saved session has the id `nope`"), "{said}");
    let said = ask(object! {prompt:"hi",session_id:5});
    assert!(said.contains("must be a string"), "{said}");
    let said = ask(object! {prompt:"hi",session_id:"x/../../escaped"});
    assert!(said.starts_with("Session id must be"), "{said}");
    assert!(!c.dir.join("escaped.jsonl").exists());
    let written = fs::read_dir(c.dir.join("sessions")).unwrap().count();
    assert_eq!(written, 1, "a refused call must not create a session");
}
