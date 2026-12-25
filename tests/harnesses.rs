//! Deterministic end-to-end integration tests for Typo's Multi-Subscription
//! Official Harness Driver (`claude`, `codex`, `opencode`, `acp`) and
//! `typo mcp bus-bridge` cross-harness Tree Bus communication.
//!
//! All tests run 100% offline with zero real vendor accounts using lightweight
//! mock harness executables that launch the REAL compiled `typo mcp bus-bridge`.

#![cfg(unix)]

use json::object;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use typo::harness::{HarnessAuthState, HarnessRegistry, probe_one};
use typo::subagent::{
    Cancellation, InheritedProvider, SubagentConfig, SubagentManager, SubagentTransportKind,
};

fn make_temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "typo-harnesses-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_executable(path: &Path, script: &str) {
    fs::write(path, script).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn dummy_inherited() -> InheritedProvider {
    InheritedProvider {
        provider: "mock".into(),
        model: "mock-model".into(),
        thinking: None,
        service_tier: None,
        api_key: Some("secret-typo-key-must-never-leak".into()),
        custom_base_url: None,
        custom_api: None,
        known_providers: vec!["mock".into()],
        custom_providers: vec![],
    }
}

fn make_manager(workdir: &Path) -> Arc<SubagentManager> {
    let cfg = SubagentConfig {
        enabled: true,
        transport: SubagentTransportKind::InProcess,
        max_depth: 3,
        max_total_in_tree: 16,
        max_concurrent: 8,
        ..SubagentConfig::default()
    };
    let mgr = SubagentManager::new(
        cfg,
        workdir.to_path_buf(),
        "harness-test-session".to_owned(),
        Some("mock/coord".to_owned()),
    )
    .expect("SubagentManager::new");
    mgr.set_project_files_trusted(true);
    mgr.set_typo_exe_override(PathBuf::from(env!("CARGO_BIN_EXE_typo")));
    mgr
}

#[test]
fn shim_rejection_and_auth_status_probing() {
    let dir = make_temp_dir("probe");
    let dead_shim = dir.join("dead-claude");
    write_executable(
        &dead_shim,
        "#!/bin/sh\necho 'Error: claude not found in PATH' >&2\nexit 127\n",
    );
    let logged_out = dir.join("logged-out-claude");
    write_executable(
        &logged_out,
        "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo '2.1.42 (Claude Code)'; exit 0; fi\nif [ \"$1\" = \"auth\" ]; then echo '{\"loggedIn\":false}'; exit 1; fi\nexit 1\n",
    );
    let logged_in_codex = dir.join("ready-codex");
    write_executable(
        &logged_in_codex,
        "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo 'codex-cli 0.99.0'; exit 0; fi\nif [ \"$1\" = \"login\" ]; then echo 'Logged in via ChatGPT Pro'; exit 0; fi\nexit 1\n",
    );

    let pi = dir.join(".pi");
    fs::create_dir_all(&pi).unwrap();
    fs::write(
        pi.join("harnesses.json"),
        object! {
            harnesses: {
                "dead-claude": {
                    protocol: "claude-stream-json",
                    command: dead_shim.to_string_lossy().into_owned(),
                },
                "logged-out-claude": {
                    protocol: "claude-stream-json",
                    command: logged_out.to_string_lossy().into_owned(),
                },
                "ready-codex": {
                    protocol: "codex-exec-json",
                    command: logged_in_codex.to_string_lossy().into_owned(),
                }
            }
        }
        .dump(),
    )
    .unwrap();

    let reg = HarnessRegistry::load(&dir, &dir.join("agent"), true);

    let p_dead = probe_one(reg.get("dead-claude").unwrap());
    assert!(!p_dead.installed);
    assert_eq!(p_dead.auth, HarnessAuthState::NotInstalled);

    let p_out = probe_one(reg.get("logged-out-claude").unwrap());
    assert!(p_out.installed);
    assert_eq!(p_out.auth, HarnessAuthState::LoginRequired);
    assert_eq!(p_out.version.as_deref(), Some("2.1.42 (Claude Code)"));

    let p_codex = probe_one(reg.get("ready-codex").unwrap());
    assert!(p_codex.installed);
    assert_eq!(p_codex.auth, HarnessAuthState::Ready);
    assert!(p_codex.auth_detail.contains("ChatGPT Pro"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mock_claude_codex_opencode_and_acp_drivers_enforce_security_and_stream_events() {
    let dir = make_temp_dir("drivers");
    let pi = dir.join(".pi");
    fs::create_dir_all(&pi).unwrap();

    // 1) Mock Claude Code CLI
    let claude_bin = dir.join("mock_claude.py");
    let claude_audit = dir.join("claude_audit.json");
    write_executable(
        &claude_bin,
        &format!(
            r#"#!/usr/bin/env python3
import json, os, stat, sys
argv = sys.argv[1:]
mcp_path = argv[argv.index("--mcp-config") + 1]
mode = stat.S_IMODE(os.stat(mcp_path).st_mode)
cfg = json.loads(open(mcp_path).read())
task = sys.stdin.read()
audit = {{
    "argv": argv,
    "mcp_path": mcp_path,
    "mcp_mode": oct(mode),
    "has_typo_bus": "typo_bus" in cfg.get("mcpServers", {{}}),
    "leaked_typo_key": "TYPO_SUBAGENT_API_KEY" in os.environ,
    "task": task,
}}
open({audit:?}, "w").write(json.dumps(audit))
print(json.dumps({{"type":"system","subtype":"init","model":"claude-sonnet-4-6"}}), flush=True)
print(json.dumps({{"type":"stream_event","event":{{"type":"content_block_delta","delta":{{"type":"text_delta","text":"Claude checked "}}}}}}), flush=True)
print(json.dumps({{"type":"assistant","message":{{"content":[{{"type":"tool_use","id":"t1","name":"Read","input":{{"file_path":"src/lib.rs"}}}}]}}}}), flush=True)
print(json.dumps({{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"t1","is_error":False}}]}}}}), flush=True)
print(json.dumps({{"type":"result","is_error":False,"result":"Claude checked auth cleanly.","total_cost_usd":0.012,"usage":{{"input_tokens":100,"output_tokens":40}}}}), flush=True)
"#,
            audit = claude_audit.to_string_lossy()
        ),
    );

    // 2) Mock Codex CLI
    let codex_bin = dir.join("mock_codex.py");
    let codex_audit = dir.join("codex_audit.json");
    write_executable(
        &codex_bin,
        &format!(
            r#"#!/usr/bin/env python3
import json, os, sys
argv = sys.argv[1:]
task = sys.stdin.read()
tok = os.environ.get("TYPO_BUS_TOKEN", "")
audit = {{
    "argv": argv,
    "token_in_argv": bool(tok) and any(tok in a for a in argv),
    "token_in_env": len(tok) == 64,
    "leaked_typo_key": "TYPO_SUBAGENT_API_KEY" in os.environ,
    "has_read_only_sandbox": "--sandbox" in argv and argv[argv.index("--sandbox")+1] == "read-only",
}}
open({audit:?}, "w").write(json.dumps(audit))
print(json.dumps({{"type":"thread.started","thread_id":"th-1"}}), flush=True)
print(json.dumps({{"type":"turn.started"}}), flush=True)
print(json.dumps({{"type":"item.started","item":{{"id":"i1","type":"command_execution","command":"git diff --stat"}}}}), flush=True)
print(json.dumps({{"type":"item.completed","item":{{"id":"i1","type":"command_execution","exit_code":0}}}}), flush=True)
print(json.dumps({{"type":"item.completed","item":{{"id":"i2","type":"agent_message","text":"Codex review complete."}}}}), flush=True)
print(json.dumps({{"type":"turn.completed","usage":{{"input_tokens":200,"output_tokens":50}}}}), flush=True)
"#,
            audit = codex_audit.to_string_lossy()
        ),
    );

    // 3) Mock OpenCode JSONL CLI
    let oc_bin = dir.join("mock_opencode.py");
    let oc_audit = dir.join("oc_audit.json");
    write_executable(
        &oc_bin,
        &format!(
            r#"#!/usr/bin/env python3
import json, os, sys
cfg = json.loads(os.environ.get("OPENCODE_CONFIG_CONTENT", "{{}}"))
open({audit:?}, "w").write(json.dumps({{
    "has_typo_bus": "typo_bus" in cfg.get("mcp", {{}}),
    "leaked_typo_key": "TYPO_SUBAGENT_API_KEY" in os.environ,
}}))
print(json.dumps({{"type":"step_start"}}), flush=True)
print(json.dumps({{"type":"tool_use","part":{{"callID":"oc1","tool":"read","state":{{"status":"running"}}}}}}), flush=True)
print(json.dumps({{"type":"tool_use","part":{{"callID":"oc1","tool":"read","state":{{"status":"completed"}}}}}}), flush=True)
print(json.dumps({{"type":"text","part":{{"text":"OpenCode JSONL ok."}}}}), flush=True)
print(json.dumps({{"type":"step_finish","part":{{"tokens":{{"input":80,"output":20}},"cost":0.005}}}}), flush=True)
"#,
            audit = oc_audit.to_string_lossy()
        ),
    );

    // 4) Mock ACP CLI verifying read_only permission enforcement
    let acp_bin = dir.join("mock_acp.py");
    let acp_audit = dir.join("acp_audit.json");
    write_executable(
        &acp_bin,
        &format!(
            r#"#!/usr/bin/env python3
import json, os, sys
audit = {{"perm_decisions": {{}}, "mcp_servers": [], "leaked_typo_key": "TYPO_SUBAGENT_API_KEY" in os.environ}}
def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

for line in sys.stdin:
    msg = json.loads(line)
    m = msg.get("method")
    mid = msg.get("id")
    if m == "initialize":
        send({{"jsonrpc":"2.0","id":mid,"result":{{"protocolVersion":1}}}})
    elif m == "session/new":
        audit["mcp_servers"] = [s["name"] for s in msg["params"].get("mcpServers", [])]
        send({{"jsonrpc":"2.0","id":mid,"result":{{"sessionId":"acp-sess-1"}}}})
    elif m == "session/set_model":
        send({{"jsonrpc":"2.0","id":mid,"result":{{}}}})
    elif m == "session/prompt":
        # Ask permission for read (should allow), typo_bus (should allow), and edit (should reject in read_only!)
        for req_id, kind, title in [(101, "read", "read_file"), (102, "other", "typo_bus/send_message"), (103, "edit", "write_file")]:
            send({{
                "jsonrpc":"2.0","id":req_id,"method":"session/request_permission",
                "params":{{
                    "sessionId":"acp-sess-1",
                    "toolCall":{{"toolCallId":f"tc-{{req_id}}","title":title,"kind":kind}},
                    "options":[
                        {{"optionId":"allow_once","kind":"allow_once","name":"Allow"}},
                        {{"optionId":"reject_once","kind":"reject_once","name":"Reject"}}
                    ]
                }}
            }})
            resp = json.loads(sys.stdin.readline())
            audit["perm_decisions"][title] = resp["result"]["outcome"].get("optionId")
        send({{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"acp-sess-1","update":{{"sessionUpdate":"tool_call","toolCallId":"tc-1","title":"grep","kind":"search"}}}}}})
        send({{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"acp-sess-1","update":{{"sessionUpdate":"tool_call_update","toolCallId":"tc-1","status":"completed"}}}}}})
        send({{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"acp-sess-1","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"ACP permission-enforced ok."}}}}}}}})
        open({audit:?}, "w").write(json.dumps(audit))
        send({{"jsonrpc":"2.0","id":mid,"result":{{"stopReason":"end_turn"}}}})
        break
"#,
            audit = acp_audit.to_string_lossy()
        ),
    );

    fs::write(
        pi.join("harnesses.json"),
        object! {
            harnesses: {
                claude: { protocol: "claude-stream-json", command: claude_bin.to_string_lossy().into_owned() },
                codex: { protocol: "codex-exec-json", command: codex_bin.to_string_lossy().into_owned() },
                "oc-jsonl": { protocol: "opencode-jsonl", command: oc_bin.to_string_lossy().into_owned() },
                opencode: { protocol: "acp", command: acp_bin.to_string_lossy().into_owned(), args: [] }
            }
        }
        .dump(),
    )
    .unwrap();

    let mgr = make_manager(&dir);
    let cancel = Cancellation::default();
    let inh = dummy_inherited();
    let parent_tools = vec!["read".into(), "grep".into(), "edit".into(), "bash".into()];

    // Run Claude (read_only)
    let c_res = mgr
        .execute_subagent(
            &object! { harness: "claude", handle: "cl-1", mode: "read_only", task: "Check auth" },
            &parent_tools,
            &inh,
            &cancel,
            |_| {},
        )
        .unwrap();
    assert_eq!(c_res["isError"], false);
    assert!(c_res["content"][0]["text"].as_str().unwrap().contains("Claude checked auth cleanly."));
    let ca = json::parse(&fs::read_to_string(&claude_audit).unwrap()).unwrap();
    assert_eq!(ca["mcp_mode"], "0o600");
    assert_eq!(ca["has_typo_bus"], true);
    assert_eq!(ca["leaked_typo_key"], false);
    assert!(
        !Path::new(ca["mcp_path"].as_str().unwrap()).exists(),
        "Claude 0600 temp --mcp-config must be RAII-deleted after exit"
    );

    // Run Codex (read_only)
    let x_res = mgr
        .execute_subagent(
            &object! { provider: "harness:codex", handle: "cx-1", mode: "read_only", task: "Review diff" },
            &parent_tools,
            &inh,
            &cancel,
            |_| {},
        )
        .unwrap();
    assert_eq!(x_res["isError"], false);
    assert!(x_res["content"][0]["text"].as_str().unwrap().contains("Codex review complete."));
    let xa = json::parse(&fs::read_to_string(&codex_audit).unwrap()).unwrap();
    assert_eq!(xa["token_in_argv"], false, "TYPO_BUS_TOKEN must NEVER appear in argv");
    assert_eq!(xa["token_in_env"], true);
    assert_eq!(xa["leaked_typo_key"], false);
    assert_eq!(xa["has_read_only_sandbox"], true);

    // `opencode run` has no read-only mode, so a restricted child is refused.
    let refused = mgr.execute_subagent(
        &object! { harness: "oc-jsonl", handle: "oc-0", mode: "read_only", task: "Inspect" },
        &parent_tools,
        &inh,
        &cancel,
        |_| {},
    );
    let refused = refused.map_or_else(|e| e.to_string(), |r| r.dump());
    assert!(refused.contains("cannot be limited to reading"), "{refused}");

    // Run OpenCode JSONL
    let o_res = mgr
        .execute_subagent(
            &object! { harness: "oc-jsonl", handle: "oc-1", task: "Inspect" },
            &["read", "bash", "edit", "write"].map(str::to_owned).to_vec(),
            &inh,
            &cancel,
            |_| {},
        )
        .unwrap();
    assert_eq!(o_res["isError"], false);
    assert!(o_res["content"][0]["text"].as_str().unwrap().contains("OpenCode JSONL ok."));
    let oa = json::parse(&fs::read_to_string(&oc_audit).unwrap()).unwrap();
    assert_eq!(oa["has_typo_bus"], true);
    assert_eq!(oa["leaked_typo_key"], false);

    // Run OpenCode ACP (read_only)
    let a_res = mgr
        .execute_subagent(
            &object! { harness: "opencode", handle: "acp-1", mode: "read_only", task: "Audit" },
            &parent_tools,
            &inh,
            &cancel,
            |_| {},
        )
        .unwrap();
    assert_eq!(a_res["isError"], false);
    assert!(a_res["content"][0]["text"].as_str().unwrap().contains("ACP permission-enforced ok."));
    let aa = json::parse(&fs::read_to_string(&acp_audit).unwrap()).unwrap();
    assert_eq!(aa["leaked_typo_key"], false);
    assert_eq!(aa["mcp_servers"][0], "typo_bus");
    assert_eq!(aa["perm_decisions"]["read_file"], "allow_once");
    assert_eq!(aa["perm_decisions"]["typo_bus/send_message"], "allow_once");
    assert_eq!(
        aa["perm_decisions"]["write_file"], "reject_once",
        "read_only ACP harness MUST reject mutating edit tool calls"
    );

    let snap = mgr.snapshot();
    let ran = snap.records.iter().map(|r| r.harness.as_str()).collect::<Vec<_>>();
    // The refused read-only `oc-jsonl` child stays listed as failed.
    assert_eq!(ran, ["claude", "codex", "oc-jsonl", "oc-jsonl", "opencode"]);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn live_three_harness_cross_subscription_adversarial_review_over_real_bus_bridge() {
    let dir = make_temp_dir("adversarial-3");
    let pi = dir.join(".pi");
    fs::create_dir_all(&pi).unwrap();

    // Shared Python helper that speaks real stdio JSON-RPC 2.0 MCP to the REAL compiled `typo mcp bus-bridge`!
    let mcp_helper = dir.join("mcp_client.py");
    fs::write(
        &mcp_helper,
        r#"import json, os, subprocess

class BusBridgeClient:
    def __init__(self, cmd, args, env_map):
        env = dict(os.environ)
        env.update(env_map)
        self.proc = subprocess.Popen(
            [cmd] + args,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            env=env,
        )
        self._id = 0
        self.rpc("initialize", {"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "mock", "version": "1"}})
        self.notify("notifications/initialized", {})

    def notify(self, method, params):
        self.proc.stdin.write(json.dumps({"jsonrpc": "2.0", "method": method, "params": params}) + "\n")
        self.proc.stdin.flush()

    def rpc(self, method, params):
        self._id += 1
        self.proc.stdin.write(json.dumps({"jsonrpc": "2.0", "id": self._id, "method": method, "params": params}) + "\n")
        self.proc.stdin.flush()
        line = self.proc.stdout.readline()
        return json.loads(line)["result"]

    def call_tool(self, name, arguments):
        return self.rpc("tools/call", {"name": name, "arguments": arguments})

    def close(self):
        try:
            self.proc.stdin.close()
        except Exception:
            pass
        self.proc.wait(timeout=5)
"#,
    )
    .unwrap();

    // 1) Claude Auditor: launches real `typo mcp bus-bridge` from `--mcp-config`, calls `list_peers` + `send_message` to `agy-synthesizer`
    let claude_bin = dir.join("claude_adv.py");
    write_executable(
        &claude_bin,
        &format!(
            r#"#!/usr/bin/env python3
import json, sys
sys.path.insert(0, {dir:?})
from mcp_client import BusBridgeClient

argv = sys.argv[1:]
cfg = json.loads(open(argv[argv.index("--mcp-config") + 1]).read())["mcpServers"]["typo_bus"]
bridge = BusBridgeClient(cfg["command"], cfg["args"], cfg["env"])
peers = bridge.call_tool("list_peers", {{}})["structuredContent"]["peers"]
peer_handles = sorted(p["handle"] for p in peers)
bridge.call_tool("send_message", {{
    "to": "acp-synthesizer",
    "topic": "critique",
    "message": "CLAUDE_FINDING: missing CSRF check on /transfer"
}})
reply = bridge.call_tool("wait_for_message", {{"from": "acp-synthesizer", "topic": "verdict", "timeout_secs": 15}})
bridge.close()
print(json.dumps({{"type":"result","is_error":False,"result":f"Claude saw peers={{peer_handles}} and verdict={{reply['content'][0]['text']}}"}}), flush=True)
"#,
            dir = dir.to_string_lossy()
        ),
    );

    // 2) Codex Reviewer: launches real `typo mcp bus-bridge` from private env vars, sends critique to `agy-synthesizer`
    let codex_bin = dir.join("codex_adv.py");
    write_executable(
        &codex_bin,
        &format!(
            r#"#!/usr/bin/env python3
import json, os, sys
sys.path.insert(0, {dir:?})
from mcp_client import BusBridgeClient

argv = sys.argv[1:]
typo_exe = None
for a in argv:
    if a.startswith("mcp_servers.typo_bus.command="):
        typo_exe = json.loads(a.split("=", 1)[1])
bridge = BusBridgeClient(typo_exe, ["mcp", "bus-bridge"], {{}})
bridge.call_tool("send_message", {{
    "to": "acp-synthesizer",
    "topic": "critique",
    "message": "CODEX_FINDING: O(N^2) lock contention in batch queue"
}})
reply = bridge.call_tool("wait_for_message", {{"from": "acp-synthesizer", "topic": "verdict", "timeout_secs": 15}})
bridge.close()
print(json.dumps({{"type":"item.completed","item":{{"id":"m1","type":"agent_message","text":f"Codex got verdict={{reply['content'][0]['text']}}"}}}}), flush=True)
print(json.dumps({{"type":"turn.completed","usage":{{"input_tokens":50,"output_tokens":20}}}}), flush=True)
"#,
            dir = dir.to_string_lossy()
        ),
    );

    // 3) OpenCode ACP Synthesizer: receives `typo_bus` via ACP `session/new`, waits for BOTH critiques, broadcasts converged verdict!
    let acp_adv_bin = dir.join("acp_adv.py");
    write_executable(
        &acp_adv_bin,
        &format!(
            r#"#!/usr/bin/env python3
import json, sys
sys.path.insert(0, {dir:?})
from mcp_client import BusBridgeClient

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

bridge = None
for line in sys.stdin:
    msg = json.loads(line)
    m = msg.get("method")
    mid = msg.get("id")
    if m == "initialize":
        send({{"jsonrpc":"2.0","id":mid,"result":{{"protocolVersion":1}}}})
    elif m == "session/new":
        srv = msg["params"]["mcpServers"][0]
        env_map = {{e["name"]: e["value"] for e in srv["env"]}}
        bridge = BusBridgeClient(srv["command"], srv["args"], env_map)
        send({{"jsonrpc":"2.0","id":mid,"result":{{"sessionId":"s-adv"}}}})
    elif m == "session/prompt":
        c1 = bridge.call_tool("wait_for_message", {{"from": "claude-auditor", "topic": "critique", "timeout_secs": 15}})
        c2 = bridge.call_tool("wait_for_message", {{"from": "codex-reviewer", "topic": "critique", "timeout_secs": 15}})
        verdict = f"CONVERGED_VERDICT: [{{c1['structuredContent']['message']['text']}}] + [{{c2['structuredContent']['message']['text']}}]"
        bridge.call_tool("send_message", {{"to": "siblings", "topic": "verdict", "message": verdict}})
        bridge.close()
        send({{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s-adv","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":verdict}}}}}}}})
        send({{"jsonrpc":"2.0","id":mid,"result":{{"stopReason":"end_turn"}}}})
        break
"#,
            dir = dir.to_string_lossy()
        ),
    );

    fs::write(
        pi.join("harnesses.json"),
        object! {
            harnesses: {
                claude: { protocol: "claude-stream-json", command: claude_bin.to_string_lossy().into_owned() },
                codex: { protocol: "codex-exec-json", command: codex_bin.to_string_lossy().into_owned() },
                opencode: { protocol: "acp", command: acp_adv_bin.to_string_lossy().into_owned(), args: [] }
            }
        }
        .dump(),
    )
    .unwrap();

    let mgr = make_manager(&dir);
    let cancel = Cancellation::default();
    let inh = dummy_inherited();
    let parent_tools = vec!["read".into()];

    // Launch all 3 official-harness subagents concurrently in background!
    for (harness, handle, role) in [
        ("claude", "claude-auditor", "Security Auditor"),
        ("codex", "codex-reviewer", "Perf Reviewer"),
        ("opencode", "acp-synthesizer", "Synthesizer"),
    ] {
        let launched = mgr
            .execute_subagent(
                &object! {
                    harness: harness,
                    handle: handle,
                    role: role,
                    mode: "read_only",
                    background: true,
                    task: "Run adversarial review and coordinate over typo_bus"
                },
                &parent_tools,
                &inh,
                &cancel,
                |_| {},
            )
            .expect("launch background harness subagent");
        assert_eq!(launched["isError"], false);
    }

    // Await all 3 heterogeneous subagents!
    let waited = mgr
        .execute_wait_subagent(&object! { action: "wait_all", timeout_secs: 25 }, &cancel)
        .expect("wait_subagent");
    let combined: String = waited["content"].members().filter_map(|c| c["text"].as_str()).collect();
    assert!(
        combined.contains("CONVERGED_VERDICT")
            && combined.contains("CLAUDE_FINDING")
            && combined.contains("CODEX_FINDING"),
        "expected converged 3-harness verdict across real typo mcp bus-bridge, got:\n{combined}"
    );

    let snap = mgr.snapshot();
    assert_eq!(snap.records.len(), 3);
    assert!(
        snap.messages.len() >= 3,
        "expected >= 3 Tree Bus messages recorded across the 3 harnesses, got {}",
        snap.messages.len()
    );
    assert!(
        snap.records.iter().all(|r| r.status == typo::subagent::SubagentStatus::Completed),
        "all 3 harnesses must complete cleanly, got {:?}",
        snap.records.iter().map(|r| (r.handle.clone(), r.status)).collect::<Vec<_>>()
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn aborting_external_harness_reaps_process_group_bus_bridge_and_grandchildren_with_zero_orphans() {
    let dir = make_temp_dir("abort-pgid");
    let pi = dir.join(".pi");
    fs::create_dir_all(&pi).unwrap();

    let pids_file = dir.join("spawned_pids.json");
    let mock_claude = dir.join("hanging_claude.py");
    write_executable(
        &mock_claude,
        &format!(
            r#"#!/usr/bin/env python3
import json, os, subprocess, sys, time
argv = sys.argv[1:]
mcp_path = argv[argv.index("--mcp-config") + 1]
cfg = json.loads(open(mcp_path).read())["mcpServers"]["typo_bus"]
env = dict(os.environ)
env.update(cfg["env"])
bridge = subprocess.Popen([cfg["command"]] + cfg["args"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=env)
sleeper = subprocess.Popen(["sleep", "60"])
open({pids:?}, "w").write(json.dumps({{"harness": os.getpid(), "bridge": bridge.pid, "sleeper": sleeper.pid, "mcp_path": mcp_path}}))
print(json.dumps({{"type":"system","subtype":"init","model":"claude-sonnet-4-6"}}), flush=True)
time.sleep(60)
"#,
            pids = pids_file.to_string_lossy()
        ),
    );

    fs::write(
        pi.join("harnesses.json"),
        object! {
            harnesses: {
                claude: { protocol: "claude-stream-json", command: mock_claude.to_string_lossy().into_owned() }
            }
        }
        .dump(),
    )
    .unwrap();

    let mgr = make_manager(&dir);
    let cancel = Cancellation::default();
    let inh = dummy_inherited();
    let launched = mgr
        .execute_subagent(
            &object! {
                harness: "claude",
                handle: "hung-claude",
                mode: "read_only",
                background: true,
                task: "Hang until aborted"
            },
            &vec!["read".into()],
            &inh,
            &cancel,
            |_| {},
        )
        .unwrap();
    assert_eq!(launched["isError"], false);

    // Wait until mock harness has spawned both `typo mcp bus-bridge` and `sleep 60`.
    let deadline = Instant::now() + Duration::from_secs(5);
    // The file exists before its content is written, so wait for valid JSON.
    let info = loop {
        match fs::read_to_string(&pids_file).ok().and_then(|text| json::parse(&text).ok()) {
            Some(info) => break info,
            None => assert!(Instant::now() < deadline, "the harness did not report its processes"),
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    let harness_pid = info["harness"].as_u32().unwrap();
    let bridge_pid = info["bridge"].as_u32().unwrap();
    let sleeper_pid = info["sleeper"].as_u32().unwrap();
    let mcp_path = PathBuf::from(info["mcp_path"].as_str().unwrap());

    assert!(typo::bus::pid_alive(harness_pid));
    assert!(typo::bus::pid_alive(bridge_pid));
    assert!(typo::bus::pid_alive(sleeper_pid));

    // Abort and verify EVERY process in the group (harness + bus-bridge + sleep 60) dies cleanly!
    assert!(mgr.abort_one("hung-claude"));
    let reap_deadline = Instant::now() + Duration::from_secs(4);
    while (typo::bus::pid_alive(harness_pid)
        || typo::bus::pid_alive(bridge_pid)
        || typo::bus::pid_alive(sleeper_pid)
        || mcp_path.exists())
        && Instant::now() < reap_deadline
    {
        std::thread::sleep(Duration::from_millis(30));
    }

    assert!(!typo::bus::pid_alive(harness_pid), "harness PID {harness_pid} leaked");
    assert!(!typo::bus::pid_alive(bridge_pid), "bus-bridge PID {bridge_pid} leaked");
    assert!(!typo::bus::pid_alive(sleeper_pid), "grandchild sleep PID {sleeper_pid} leaked");
    assert!(!mcp_path.exists(), "0600 temp mcp config was not deleted on abort");

    let _ = fs::remove_dir_all(&dir);
}

/// Runs `script` as the program of the built-in harness `id` and returns whether the agent
/// failed and what it said.
fn run_program(label: &str, id: &str, protocol: &str, script: &str, seconds: u64) -> (bool, String) {
    let dir = make_temp_dir(label);
    fs::create_dir_all(dir.join(".pi")).unwrap();
    let program = dir.join("harness");
    write_executable(&program, script);
    let spec = object! { protocol: protocol, command: program.to_string_lossy().into_owned(), args: [] };
    let mut harnesses = object! {};
    harnesses[id] = spec;
    fs::write(dir.join(".pi/harnesses.json"), object! { harnesses: harnesses }.dump()).unwrap();
    let result = make_manager(&dir).execute_subagent(
        &object! { harness: id, handle: "faulty", task: "Answer", timeout_secs: seconds },
        &["read", "bash", "edit", "write"].map(str::to_owned),
        &dummy_inherited(),
        &Cancellation::default(),
        |_| {},
    );
    let _ = fs::remove_dir_all(&dir);
    match result {
        Ok(reply) => (
            reply["isError"] == true,
            reply["content"][0]["text"].as_str().unwrap_or_default().to_owned(),
        ),
        Err(error) => (true, error.to_string()),
    }
}

#[test]
fn bytes_that_are_not_utf8_on_stderr_do_not_lose_the_answer() {
    let script = "#!/bin/sh\nprintf 'caf\\351\\n' >&2\nsleep 0.5\necho log >&2\necho '{\"type\":\"result\",\"result\":\"ANSWER\"}'\n";
    let (failed, text) = run_program("stderr-bytes", "claude", "claude-stream-json", script, 20);
    assert!(!failed && text.contains("ANSWER"), "{text}");
}

#[test]
fn a_huge_stderr_line_gives_a_short_error() {
    let script = "#!/bin/sh\nhead -c 1000000 /dev/zero | tr '\\0' x >&2\necho boom >&2\nexit 1\n";
    let (failed, text) = run_program("stderr-huge", "claude", "claude-stream-json", script, 20);
    assert!(failed && text.len() < 20_000 && text.contains("boom"), "{} bytes", text.len());
}

#[test]
fn a_line_that_is_not_utf8_is_skipped_and_the_run_goes_on() {
    let script = "#!/bin/sh\nprintf '\\377\\n'\nsleep 0.3\necho '{\"type\":\"result\",\"result\":\"ANSWER\"}'\n";
    let (failed, text) = run_program("stdout-bytes", "claude", "claude-stream-json", script, 20);
    assert!(!failed && text.contains("ANSWER"), "{text}");
}

#[test]
fn a_harness_that_dies_part_way_is_reported_as_failed() {
    let delta = r#"echo '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"half an ans"}}}'"#;
    let message = r#"echo '{"type":"item.completed","item":{"id":"1","type":"agent_message","text":"I will now"}}'"#;
    let text_line = r#"echo '{"type":"text","part":{"text":"half"}}'"#;
    for (id, protocol, body, partial) in [
        ("claude", "claude-stream-json", format!("{delta}\nkill -9 $$"), "half an ans"),
        ("codex", "codex-exec-json", format!("{message}\nexit 1"), "I will now"),
        ("claude", "claude-stream-json", "exit 3".to_owned(), "exit status: 3"),
        ("opencode-run", "opencode-jsonl", format!("{text_line}\nexit 1"), "half"),
    ] {
        let script = format!("#!/bin/sh\ncat >/dev/null\n{body}\n");
        let (failed, text) = run_program("dies", id, protocol, &script, 20);
        assert!(failed && text.contains("ended before finishing") && text.contains(partial), "{id}: {text}");
    }
}

/// An ACP agent that runs `on_prompt` for the prompt, then finishes the turn.
fn acp_agent(on_prompt: &str) -> String {
    format!(
        r#"#!/usr/bin/env python3
import json, sys
def send(m): print(json.dumps(dict(jsonrpc="2.0", **m)), flush=True)
def say(text): send(dict(method="session/update", params=dict(sessionId="s", update=dict(sessionUpdate="agent_message_chunk", content=dict(type="text", text=text)))))
for line in sys.stdin:
    m = json.loads(line)
    if m.get("method") == "initialize": send(dict(id=m["id"], result=dict(protocolVersion=1)))
    elif m.get("method") == "session/new": send(dict(id=m["id"], result=dict(sessionId="s")))
    elif m.get("method") == "session/prompt":
{on_prompt}
        send(dict(id=m["id"], result=dict(stopReason="end_turn")))
"#
    )
}

#[test]
fn an_agent_request_with_the_prompt_id_does_not_end_the_prompt() {
    let script = acp_agent(
        "        send(dict(id=m['id'], method='fs/read_text_file', params={}))\n        say('REAL')",
    );
    let (failed, text) = run_program("acp-id", "gemini", "acp", &script, 20);
    assert!(!failed && text.contains("REAL"), "{text}");
}

#[test]
fn an_unsupported_agent_request_is_answered_with_an_error() {
    let script = acp_agent(
        "        send(dict(id=100, method='fs/read_text_file', params={}))\n        say('code %s' % json.loads(sys.stdin.readline())['error']['code'])",
    );
    let (failed, text) = run_program("acp-unsupported", "gemini", "acp", &script, 6);
    assert!(!failed && text.contains("code -32601"), "{text}");
}

#[test]
fn a_process_that_left_the_group_with_the_output_does_not_outlast_the_run() {
    let answer = r#"echo '{"type":"result","result":"ANSWER"}'"#;
    for (body, failed_as_expected) in [(answer.to_owned(), false), ("sleep 30".to_owned(), true)] {
        let script = format!("#!/bin/sh\ncat >/dev/null\nsetsid sleep 9 &\n{body}\n");
        let started = Instant::now();
        let (failed, text) = run_program("escaped", "claude", "claude-stream-json", &script, 2);
        assert!(started.elapsed() < Duration::from_secs(7), "{:?}: {text}", started.elapsed());
        assert_eq!(failed, failed_as_expected, "{text}");
    }
}

#[test]
fn a_codex_error_followed_by_a_completed_turn_is_not_a_failure() {
    let script = concat!(
        "#!/bin/sh\ncat >/dev/null\n",
        "echo '{\"type\":\"error\",\"message\":\"Reconnecting... 1/5\"}'\n",
        "echo '{\"type\":\"item.completed\",\"item\":{\"id\":\"1\",\"type\":\"agent_message\",\"text\":\"DONE\"}}'\n",
        "echo '{\"type\":\"turn.completed\"}'\n",
    );
    let (failed, text) = run_program("codex-reconnect", "codex", "codex-exec-json", script, 20);
    assert!(!failed && text.contains("DONE"), "{text}");
}
