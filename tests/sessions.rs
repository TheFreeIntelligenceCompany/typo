#![cfg(unix)]
use json::JsonValue;
use std::{
    fs::{self, FileTimes},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{Duration, UNIX_EPOCH},
};

struct Project(PathBuf);
impl Project {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("typo-{label}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let curl = dir.join("curl");
        fs::write(&curl,r#"#!/bin/sh
set -eu
cat > request
printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"response"},"finish_reason":"stop"}],"usage":{"prompt_tokens":12,"completion_tokens":4,"total_tokens":16,"prompt_tokens_details":{"cached_tokens":5}}}'
"#).unwrap();
        fs::set_permissions(curl, fs::Permissions::from_mode(0o700)).unwrap();
        Self(dir)
    }
    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_typo"));
        command
            .arg("-p")
            .env("PATH", format!("{}:/bin:/usr/bin", self.0.display()))
            .env("PI_CODING_AGENT_SESSION_DIR", self.0.join("sessions"))
            .env("HOME", &self.0)
            .env("PI_CODING_AGENT_DIR", self.0.join("agent"))
            .env("OPENROUTER_API_KEY", "fake")
            .current_dir(&self.0);
        command
    }
    fn run(&self, args: &[&str]) -> Output {
        self.command().args(args).output().unwrap()
    }
    fn ok(&self, args: &[&str]) {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    fn request(&self) -> JsonValue {
        let config = fs::read_to_string(self.0.join("request")).unwrap();
        let line = config
            .lines()
            .find_map(|s| s.strip_prefix("data-binary = "))
            .unwrap();
        json::parse(json::parse(line).unwrap().as_str().unwrap()).unwrap()
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn transcript(path: &Path) -> Vec<JsonValue> {
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(|l| json::parse(l).unwrap())
        .collect()
}

#[test]
fn startup_moves_legacy_agent_root_sessions_into_their_project() {
    let p = Project::new("legacy-root-sessions");
    let cwd = p.0.canonicalize().unwrap();
    let agent = p.0.join("agent");
    let destination = agent.join("sessions").join(format!(
        "--{}--",
        cwd.to_str()
            .unwrap()
            .trim_start_matches('/')
            .replace('/', "-")
    ));
    fs::create_dir_all(&destination).unwrap();
    let session = |id: &str| {
        let header = json::object! {"type":"session",version:3,id:id,cwd:cwd.to_str().unwrap()};
        let message = json::object! {"type":"message",id:"u",parentId:JsonValue::Null,
        message:{role:"user",content:id,timestamp:100}};
        format!("{header}\n{message}\n")
    };
    let legacy = session("legacy-session");
    fs::write(agent.join("legacy.jsonl"), &legacy).unwrap();
    fs::write(agent.join("collision.jsonl"), session("source")).unwrap();
    fs::write(destination.join("collision.jsonl"), session("destination")).unwrap();
    fs::write(agent.join("unrelated.jsonl"), "{\"type\":\"record\"}\n").unwrap();
    let malformed = format!("invalid first line\n{legacy}");
    fs::write(agent.join("malformed.jsonl"), &malformed).unwrap();
    for (prompt, message_count) in [("continue", 3), ("resume again", 5)] {
        let output = p
            .command()
            .env_remove("PI_CODING_AGENT_SESSION_DIR")
            .args(["--session-id", "legacy-session", prompt])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let request = p.request();
        assert_eq!(request["messages"].len(), message_count);
        assert_eq!(request["messages"][1]["content"], "legacy-session");
    }
    assert!(!agent.join("legacy.jsonl").exists());
    assert!(
        fs::read_to_string(destination.join("legacy.jsonl"))
            .unwrap()
            .starts_with(&legacy)
    );
    assert_eq!(
        fs::read_to_string(agent.join("collision.jsonl")).unwrap(),
        session("source")
    );
    assert_eq!(
        fs::read_to_string(destination.join("collision.jsonl")).unwrap(),
        session("destination")
    );
    assert!(agent.join("unrelated.jsonl").exists());
    assert_eq!(
        fs::read_to_string(agent.join("malformed.jsonl")).unwrap(),
        malformed
    );
}

#[test]
fn continue_uses_directory_scope_and_keeps_the_launch_workspace() {
    let p = Project::new("continue-scope");
    let seeded = p
        .command()
        .env_remove("PI_CODING_AGENT_SESSION_DIR")
        .args(["--session-id", "seed", "seed message"])
        .output()
        .unwrap();
    assert!(seeded.status.success(), "{:?}", seeded.stderr);
    let default_dir = fs::read_dir(p.0.join("agent/sessions"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let seed = fs::read_dir(&default_dir)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let write_session = |path: &Path, id: &str, cwd: &str, mtime| {
        let header = json::object! {"type":"session",version:3,id:id,cwd:cwd};
        let entry = json::object! {"type":"message",id:"u",parentId:JsonValue::Null,
        message:{role:"user",content:id,timestamp:100}};
        fs::write(path, format!("{header}\n{entry}\n")).unwrap();
        set_modified(path, mtime);
    };
    set_modified(&seed, 100);
    write_session(
        &default_dir.join("moved.jsonl"),
        "moved-default",
        "project-was-moved",
        200,
    );
    let broken = default_dir.join("unreadable-header.jsonl");
    fs::write(&broken, "{missing header}").unwrap();
    set_modified(&broken, 300);
    for options in [vec![], vec!["--session-dir", default_dir.to_str().unwrap()]] {
        let result = p
            .command()
            .env_remove("PI_CODING_AGENT_SESSION_DIR")
            .args(options)
            .args(["--continue", "next"])
            .output()
            .unwrap();
        assert!(result.status.success(), "{:?}", result.stderr);
        assert_eq!(p.request()["messages"][1]["content"], "moved-default");
    }
    assert_eq!(
        transcript(&default_dir.join("moved.jsonl"))[0]["cwd"],
        "project-was-moved"
    );

    let shared = p.0.join("sessions");
    fs::create_dir(&shared).unwrap();
    write_session(&shared.join("other.jsonl"), "other", "another-project", 300);
    write_session(&shared.join("here.jsonl"), "here", "discarded/..", 200);
    p.ok(&["--continue", "next"]);
    assert_eq!(p.request()["messages"][1]["content"], "here");
    assert_eq!(transcript(&shared.join("other.jsonl")).len(), 2);
}

#[test]
fn resume_prefix_prefers_message_activity_over_file_mtime() {
    // Upstream session-info-modified: SessionInfo.modified is the last
    // user/assistant message timestamp, not the file mtime. Prefix lookup
    // (session_list::lookup) ranks by that activity; --continue keeps Pi's
    // mtime-based findMostRecentSession and is not used here.
    let p = Project::new("continue-activity");
    let dir = p.0.join("sessions");
    fs::create_dir(&dir).unwrap();
    let cwd = fs::canonicalize(&p.0).unwrap();
    let write = |name: &str, id: &str, message_ts: u64, mtime: u64| {
        let path = dir.join(name);
        let header = json::object! {"type":"session",version:3,id:id,cwd:cwd.to_str().unwrap()};
        let entry = json::object! {"type":"message",id:"u",parentId:JsonValue::Null,
        message:{role:"user",content:id,timestamp:message_ts}};
        fs::write(&path, format!("{header}\n{entry}\n")).unwrap();
        set_modified(&path, mtime);
    };
    // Recent activity in an old file beats stale activity in a new file.
    write("active.jsonl", "sess-active", 100_000, 100);
    write("stale.jsonl", "sess-stale", 10, 90_000);
    p.ok(&["--session", "sess-", "next"]);
    let texts: Vec<String> = p.request()["messages"]
        .members()
        .map(|m| {
            m["content"].as_str().map(str::to_owned).unwrap_or_else(|| {
                m["content"]
                    .members()
                    .filter_map(|b| b["text"].as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
        })
        .collect();
    assert!(texts.iter().any(|t| t == "sess-active"), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "sess-stale"), "{texts:?}");
}

fn set_modified(path: &Path, seconds: u64) {
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_times(FileTimes::new().set_modified(UNIX_EPOCH + Duration::from_secs(seconds)))
        .unwrap();
}
#[test]
fn resumes_by_exact_id_prefix_and_recency() {
    let p = Project::new("resume");
    fs::create_dir(p.0.join("agent")).unwrap();
    fs::write(
        p.0.join("agent/models.json"),
        r#"{"providers":{"openrouter":{"models":[{"id":"example/model","reasoning":true}]}}}"#,
    )
    .unwrap();
    p.ok(&[
        "--session-id",
        "session-a",
        "--name",
        " Example ",
        "--model",
        "example/model",
        "--provider",
        "openrouter",
        "one",
    ]);
    let file = fs::read_dir(p.0.join("sessions"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let entries = transcript(&file);
    assert_eq!(entries[0]["version"], 3);
    assert_eq!(entries[0]["id"], "session-a");
    assert_eq!(entries[1]["name"], "Example");
    assert!(entries[1]["parentId"].is_null());
    assert_eq!(entries[2]["parentId"], entries[1]["id"]);
    assert_eq!(entries[2]["type"], "model_change");
    assert_eq!(entries[3]["thinkingLevel"], "medium");
    assert_eq!(entries[4]["message"]["role"], "system");
    assert_eq!(entries[5]["message"]["role"], "user");
    assert_eq!(entries[6]["message"]["usage"]["input"], 7);
    assert_eq!(entries[6]["message"]["usage"]["cacheRead"], 5);
    for (args, count) in [
        (&["--session-id", "session-a", "two"][..], 4),
        (&["--session", "session-", "three"], 6),
        (&["-c", "four"], 8),
    ] {
        p.ok(args);
        let request = p.request();
        assert_eq!(request["messages"].len(), count);
        assert_eq!(request["messages"][1]["content"][0]["text"], "one");
        assert_eq!(request["messages"][2]["content"], "response");
        assert_eq!(request["model"], "example/model");
    }
    assert_eq!(fs::read_dir(p.0.join("sessions")).unwrap().count(), 1);
    assert_eq!(transcript(&file).len(), 13);
}
#[test]
fn saves_first_user_message_before_provider_starts() {
    let project = Project::new("first-user-persistence");
    let path = project.0.join("curl");
    let script = fs::read_to_string(&path).unwrap().replace(
        "cat > request",
        "cp sessions/*.jsonl before-provider.jsonl\ncat > request",
    );
    fs::write(path, script).unwrap();
    project.ok(&["--session-id", "first-turn", "keep this question"]);
    let entries = transcript(&project.0.join("before-provider.jsonl"));
    assert_eq!(entries[0]["id"], "first-turn");
    let messages: Vec<_> = entries.iter().filter(|e| e["type"] == "message").collect();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0]["message"]["role"], "system");
    assert_eq!(messages[1]["message"]["role"], "user");
    assert_eq!(
        messages[1]["message"]["content"][0]["text"],
        "keep this question"
    );
}
#[test]
fn ephemeral_session_creates_no_file() {
    let p = Project::new("ephemeral");
    p.ok(&["--no-session", "--session-id", "temporary", "prompt"]);
    assert!(!p.0.join("sessions").exists());
}

#[test]
fn cross_project_session_confirmation_routes_the_question_to_stderr() {
    let project = Project::new("cross-project-confirmation");
    project.ok(&[
        "--offline",
        "--session-id",
        "source-session",
        "save history",
    ]);
    let session_dir = project.0.join("sessions");
    let source = fs::read_dir(&session_dir)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let header = &transcript(&source)[0];
    let destination = project.0.join("destination");
    fs::create_dir(&destination).unwrap();
    let input_path = project.0.join("input");
    fs::write(&input_path, "{\"id\":\"probe\",\"type\":\"get_state\"}\n").unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(["--offline", "--mode", "rpc", "--session", "source-session"])
        .env("PI_CODING_AGENT_DIR", project.0.join("agent"))
        .env("PI_CODING_AGENT_SESSION_DIR", &session_dir)
        .current_dir(destination)
        .stdin(fs::File::open(input_path).unwrap())
        .output()
        .unwrap();

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!(
            "Session found in different project: {}\nAborted.\n",
            header["cwd"].as_str().unwrap()
        )
    );
    assert_eq!(
        output.stderr,
        b"Fork this session into current directory? [y/N] "
    );
    assert_eq!(fs::read_dir(session_dir).unwrap().count(), 1);
}
#[test]
fn refuses_invalid_session_id_before_contacting_provider() {
    let p = Project::new("invalid-id");
    for args in [
        &["--session-id", "../escape", "prompt"][..],
        &["--session-id", "x", "-c", "prompt"],
    ] {
        assert!(!p.run(args).status.success());
    }
    assert!(!p.0.join("request").exists());
}
#[test]
fn follows_leaf_ancestry_when_resuming_pi_file() {
    let p = Project::new("session-tree");
    let header =
        json::object! {"type":"session",version:3,cwd:p.0.to_string_lossy().as_ref(),id:"tree"};
    let history = r#"{"type":"message","id":"a","parentId":null,"message":{"role":"user","content":"root"}}
{"type":"message","id":"b","parentId":"a","message":{"role":"assistant","content":[{"type":"text","text":"discarded branch"}]}}
{"type":"message","id":"c","parentId":"a","message":{"role":"assistant","content":[{"type":"text","text":"active branch"}]}}
"#;
    fs::write(p.0.join("tree.jsonl"), format!("{header}\n{history}")).unwrap();
    p.ok(&["--session", "tree.jsonl", "next"]);
    let req = p.request();
    assert_eq!(req["messages"].len(), 4);
    assert_eq!(req["messages"][2]["content"], "active branch");
    assert_eq!(transcript(&p.0.join("tree.jsonl"))[4]["parentId"], "c");
}

#[test]
fn fork_inherits_history_and_preserves_source() {
    let p = Project::new("fork");
    p.ok(&["--session-id", "original", "one"]);
    let source = fs::read_dir(p.0.join("sessions"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let before = fs::read(&source).unwrap();
    p.ok(&["--fork", "orig", "--session-id", "new-session", "follow-up"]);
    assert_eq!(p.request()["messages"][1]["content"][0]["text"], "one");
    assert_eq!(fs::read(&source).unwrap(), before);
    let target = fs::read_dir(p.0.join("sessions"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p != &source)
        .unwrap();
    let entries = transcript(&target);
    assert_eq!(entries[0]["id"], "new-session");
    assert_eq!(entries[0]["parentSession"].as_str(), source.to_str());
    assert_eq!(entries[1], transcript(&source)[1]);
    let mut relocated = entries;
    relocated[0]["cwd"] = "./worktree/..".into();
    fs::write(
        &target,
        relocated
            .iter()
            .map(|entry| format!("{}\n", entry.dump()))
            .collect::<String>(),
    )
    .unwrap();
    let duplicate = p.run(&["--fork", "orig", "--session-id", "new-session", "again"]);
    assert!(!duplicate.status.success());
    assert!(
        String::from_utf8_lossy(&duplicate.stderr)
            .contains("Session already exists with id 'new-session'")
    );
    assert_eq!(fs::read_dir(p.0.join("sessions")).unwrap().count(), 2);

    let alias = p.0.join("alias.jsonl");
    std::os::unix::fs::symlink(&source, &alias).unwrap();
    p.ok(&[
        "--fork",
        "alias.jsonl",
        "--session-id",
        "from-link",
        "continue",
    ]);
    let from_link = fs::read_dir(p.0.join("sessions"))
        .unwrap()
        .map(|item| item.unwrap().path())
        .find(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .ends_with("_from-link.jsonl")
        })
        .unwrap();
    let runtime_cwd = transcript(&source)[0]["cwd"].as_str().unwrap().to_owned();
    assert_eq!(
        transcript(&from_link)[0]["parentSession"].as_str(),
        Path::new(&runtime_cwd).join("alias.jsonl").to_str()
    );
    assert_eq!(fs::read(&source).unwrap(), before);

    fs::write(p.0.join("invalid.jsonl"), "broken transcript").unwrap();
    for path in ["missing.jsonl", "invalid.jsonl"] {
        let out = p.run(&["--fork", path, "continue"]);
        assert!(!out.status.success());
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(
            error.contains("Cannot fork: source session file is empty or invalid: ")
                && error.contains(path),
            "{error}"
        );
    }
    let unknown = p.run(&["--fork", "unknown", "continue"]);
    assert!(!unknown.status.success());
    assert!(
        String::from_utf8_lossy(&unknown.stderr).contains("No session found matching 'unknown'")
    );
    assert_eq!(fs::read_dir(p.0.join("sessions")).unwrap().count(), 3);
    assert!(
        !p.run(&["--fork", "orig", "--no-session", "again"])
            .status
            .success()
    );
}

#[test]
fn compaction_uses_summary_kept_messages_and_latest_context_edits() {
    let p = Project::new("session-compaction");
    fs::write(p.0.join("compact.jsonl"),r#"{"type":"session","version":3,"id":"test"}
{"type":"message","id":"a","parentId":null,"message":{"role":"user","content":"obsolete"}}
{"type":"message","id":"b","parentId":"a","message":{"role":"user","content":"before edit"}}
{"type":"compaction","id":"c","parentId":"b","summary":"checkpoint","firstKeptEntryId":"b","systemMessage":{"role":"system","content":"new system"}}
{"type":"context_edit","id":"d","parentId":"c","targetId":"b","replacement":{"content":"after edit"}}
"#).unwrap();
    p.ok(&["--session", "compact.jsonl", "continue"]);
    let req = p.request();
    let messages = &req["messages"];
    assert_eq!(messages.len(), 4);
    assert_eq!(messages[0]["role"], "system");
    assert!(
        messages[0]["content"]
            .as_str()
            .unwrap()
            .starts_with("new system\n\n")
    );
    assert!(
        messages[1]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("<summary>\ncheckpoint\n</summary>")
    );
    assert_eq!(messages[2]["content"], "after edit");
}

#[test]
fn migrates_legacy_session_and_preserves_compaction_boundary() {
    let p = Project::new("session-legacy");
    let file = p.0.join("old.jsonl");
    fs::write(
        &file,
        r#"{"type":"session","id":"legacy"}
{"type":"message","message":{"role":"user","content":"old prompt"}}
{"type":"message","message":{"role":"hookMessage","content":"hook context"}}
{"type":"compaction","summary":"history","firstKeptEntryIndex":2}
"#,
    )
    .unwrap();
    p.ok(&["--session", "old.jsonl", "next"]);
    let entries = transcript(&file);
    // Pi 1.0 migration.test.ts checks that v1 entries gain eight-character linked IDs.
    assert!(entries[1]["parentId"].is_null());
    for entry in &entries[1..=3] {
        let id = entry["id"].as_str().unwrap();
        assert_eq!(id.len(), 8);
        assert!(id.bytes().all(|c| c.is_ascii_hexdigit()));
    }
    assert_eq!(entries[2]["parentId"], entries[1]["id"]);
    assert_eq!(entries[0]["version"], 3);
    assert_eq!(entries[2]["message"]["role"], "custom");
    assert_eq!(entries[3]["firstKeptEntryId"], entries[2]["id"]);
    assert_eq!(entries[4]["parentId"], entries[3]["id"]);
    assert_eq!(p.request()["messages"][2]["content"], json::array![json::object! {type:"text",text:"hook context"}]);
    p.ok(&["--session", "old.jsonl", "another"]);
    assert_eq!(transcript(&file)[2]["id"], entries[2]["id"]);
}

#[test]
fn migrates_v2_session_preserving_ids_and_renaming_hook_messages() {
    // Upstream: session-manager/migration.test.ts "should be idempotent (skip already migrated)".
    let p = Project::new("session-legacy-v2");
    let file = p.0.join("old2.jsonl");
    fs::write(
        &file,
        concat!(
            "{\"type\":\"session\",\"version\":2,\"id\":\"sess-1\",\"timestamp\":\"2025-01-01T00:00:00Z\",\"cwd\":\"/tmp\"}\n",
            "{\"type\":\"message\",\"id\":\"abc12345\",\"parentId\":null,\"timestamp\":\"2025-01-01T00:00:01Z\",\"message\":{\"role\":\"user\",\"content\":\"hi\",\"timestamp\":1}}\n",
            "{\"type\":\"message\",\"id\":\"def67890\",\"parentId\":\"abc12345\",\"timestamp\":\"2025-01-01T00:00:02Z\",\"message\":{\"role\":\"hookMessage\",\"content\":\"hook\",\"timestamp\":2}}\n",
        ),
    )
    .unwrap();
    p.ok(&["--session", "old2.jsonl", "next"]);
    let entries = transcript(&file);
    assert_eq!(entries[0]["version"], 3);
    assert_eq!(entries[1]["id"], "abc12345");
    assert_eq!(entries[2]["id"], "def67890");
    assert_eq!(entries[2]["parentId"], "abc12345");
    assert_eq!(entries[2]["message"]["role"], "custom");
    // Reopening the migrated file must not mint new entry IDs.
    p.ok(&["--session", "old2.jsonl", "again"]);
    let reopened = transcript(&file);
    assert_eq!(reopened[1]["id"], "abc12345");
    assert_eq!(reopened[2]["id"], "def67890");
}

#[test]
fn upgrading_an_old_session_through_a_link_keeps_the_link() {
    let p = Project::new("session-linked");
    let file = p.0.join("real.jsonl");
    fs::write(&file, "{\"type\":\"session\",\"version\":2,\"id\":\"linked\",\"cwd\":\"/tmp\"}\n").unwrap();
    let link = p.0.join("link.jsonl");
    std::os::unix::fs::symlink(&file, &link).unwrap();
    let out = p.command().args(["--mode", "rpc", "--offline", "--session", "link.jsonl"]).stdin(std::process::Stdio::null()).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    assert_eq!(transcript(&file)[0]["version"], 3);
}

#[test]
fn forks_at_the_first_message_after_a_damaged_line() {
    let p = Project::new("session-fork-damaged");
    let header = json::object! {type:"session",version:3,id:"cut",cwd:p.0.to_str().unwrap()};
    fs::write(
        p.0.join("cut.jsonl"),
        format!(
            "{}\n{}\n{}\n",
            header.dump(),
            "{\"type\":\"message\",\"id\":\"a1\",\"parentId\":null,\"mess",
            "{\"type\":\"message\",\"id\":\"u2\",\"parentId\":\"a1\",\"message\":{\"role\":\"user\",\"content\":\"again\"}}",
        ),
    )
    .unwrap();
    let mut child = p.command().args(["--mode", "rpc", "--offline", "--session", "cut.jsonl"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap();
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), b"{\"type\":\"fork\",\"entryId\":\"u2\"}\n").unwrap();
    let out = child.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(said.lines().any(|line| line.contains("\"command\":\"fork\"") && line.contains("\"success\":true") && line.contains("again")), "{said}");
}

#[test]
fn invalid_explicit_session_file_reports_upstream_error_and_preserves_bytes() {
    // Upstream: session-manager/file-operations.test.ts
    // "throws and preserves non-empty file without valid header" and
    // "throws and preserves non-session JSONL files" (SessionManager.open).
    let p = Project::new("invalid-explicit");
    let file = p.0.join("selected.jsonl");
    for invalid in [
        "{\"type\":\"message\",\"id\":\"abc\",\"parentId\":\"orphaned\",\"message\":{\"role\":\"assistant\",\"content\":\"test\"}}\n",
        "{\"type\":\"event\",\"data\":\"not a session\"}\n",
    ] {
        fs::write(&file, invalid).unwrap();
        let out = p.run(&["--session", "selected.jsonl"]);
        assert!(!out.status.success());
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(&format!(
                "Session file is not a valid pi session: {}",
                file.canonicalize().unwrap().display()
            )),
            "{stderr}"
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), invalid);
    }
}

#[test]
fn unterminated_session_file_gains_newline_before_replay_appends() {
    // Upstream: session-manager/file-operations.test.ts loadEntriesFromFile
    // "adds a newline after an unterminated valid record".
    let p = Project::new("unterminated-session");
    let file = p.0.join("open.jsonl");
    let header = json::object! {"type":"session",version:3,id:"open",cwd:p.0.to_string_lossy().as_ref()};
    let user = json::object! {"type":"message",id:"u",parentId:JsonValue::Null,message:json::object!{role:"user",content:"original question"}};
    let answer = json::object! {"type":"message",id:"a",parentId:"u",message:json::object!{role:"assistant",content:[{"type":"text",text:"original answer"}],stopReason:"stop"}};
    let raw = format!("{}\n{}\n{}", header.dump(), user.dump(), answer.dump());
    fs::write(&file, &raw).unwrap();
    let replay = p.run(&["--session", "open.jsonl"]);
    assert!(
        replay.status.success(),
        "{}",
        String::from_utf8_lossy(&replay.stderr)
    );
    assert_eq!(replay.stdout, b"original answer\n");
    let repaired = fs::read_to_string(&file).unwrap();
    assert!(
        repaired.starts_with(&format!("{raw}\n")),
        "unterminated record must be terminated before any append: {repaired:?}"
    );
}

#[test]
fn restores_reasoning_and_uses_per_model_defaults_for_new_sessions() {
    let p = Project::new("thinking");
    fs::create_dir(p.0.join("agent")).unwrap();
    fs::write(p.0.join("agent/settings.json"), r#"{"defaultThinkingLevel":"minimal","modelThinkingLevels":{"openrouter/amazon/nova-2-lite-v1":"high"}}"#).unwrap();
    let model = "amazon/nova-2-lite-v1";
    p.ok(&["--session-id", "thinking", "--model", model, "first"]);
    assert_eq!(p.request()["reasoning"]["effort"], "high");
    p.ok(&["-c", "--thinking", "off", "second"]);
    assert_eq!(p.request()["reasoning"]["effort"], "none");
    p.ok(&["-c", "third"]);
    assert_eq!(p.request()["reasoning"]["effort"], "none");
    p.ok(&[
        "--no-session",
        "--model",
        model,
        "--thinking",
        "max",
        "fourth",
    ]);
    assert_eq!(p.request()["reasoning"]["effort"], "high");
}

#[test]
fn resumed_request_uses_reported_usage_to_limit_output_and_reasoning() {
    let p = Project::new("output-ceiling");
    fs::create_dir(p.0.join("agent")).unwrap();
    fs::write(p.0.join("agent/models.json"),r#"{"providers":{"local":{"baseUrl":"https://example.invalid","apiKey":"dummy","models":[{"id":"small","contextWindow":6100,"maxTokens":3000,"reasoning":true,"compat":{"maxTokensField":"max_tokens","supportsUsageInStreaming":false,"supportsThinkingTokenBudget":true}}]}}}"#).unwrap();
    fs::write(p.0.join("prior.jsonl"),r#"{"type":"session","version":3,"id":"prior"}
{"type":"message","id":"a","parentId":null,"message":{"role":"assistant","model":"small","provider":"local","content":[],"timestamp":100,"usage":{"totalTokens":501}}}
"#).unwrap();
    p.ok(&["--session", "prior.jsonl", "--thinking", "high", "next"]);
    let request = p.request();
    assert_eq!(request["max_tokens"], 6100 - 4096 - 501 - 1);
    assert_eq!(request["thinking_token_budget"], 478);
    assert!(!request.has_key("max_completion_tokens"));
    assert!(!request.has_key("stream_options"));
}

#[test]
fn resuming_cross_provider_calls_pairs_results_and_repairs_an_interrupted_turn() {
    let p = Project::new("cross-provider-calls");
    let first = format!("call/+|item😀{}", "x".repeat(48));
    let second = format!("call/+|item😀{}y", "x".repeat(47));
    let calls = [&first, &second].map(|id| json::object!{"type":"toolCall",id:id.as_str(),name:"read",arguments:json::object!{path:"example"}});
    let entries = [
        json::object! {"type":"session",version:3,id:"replay"},
        json::object! {"type":"message",id:"a",parentId:JsonValue::Null,message:json::object!{role:"assistant",api:"openai-responses",provider:"openai",model:"source",content:calls.to_vec()}},
        json::object! {"type":"message",id:"b",parentId:"a",message:json::object!{role:"toolResult",toolCallId:second.as_str(),toolName:"read",content:"real output"}},
    ];
    let path = p.0.join("source.jsonl");
    fs::write(
        &path,
        entries
            .iter()
            .map(JsonValue::dump)
            .collect::<Vec<_>>()
            .join("\n")
            + "\n",
    )
    .unwrap();
    p.ok(&[
        "--session",
        "source.jsonl",
        "--provider",
        "openrouter",
        "--model",
        "openai/gpt-4o-mini",
        "continue",
    ]);
    let wire = p.request();
    let messages = &wire["messages"];
    let calls = &messages[1]["tool_calls"];
    assert_eq!(calls[0]["id"], "call___u530ye13");
    assert_eq!(calls[1]["id"], "call___1301con1");
    assert_eq!(messages[2]["tool_call_id"], calls[1]["id"]);
    assert_eq!(messages[2]["content"], "real output");
    assert_eq!(messages[3]["tool_call_id"], calls[0]["id"]);
    assert_eq!(messages[3]["content"], "No result provided");
    assert_eq!(messages[4]["content"][0]["text"], "continue");
    assert!(!wire.dump().contains("_toolSource"));
    let saved = fs::read_to_string(path).unwrap();
    assert!(saved.contains(first.as_str()) && saved.contains(second.as_str()));
    assert!(!saved.contains("No result provided"));
}

#[test]
fn configured_chat_providers_receive_compatible_roles_and_routing() {
    let p = Project::new("provider-wire-options");
    fs::create_dir(p.0.join("agent")).unwrap();
    let dir = p.0.join("agent/models.json");
    let mut model = json::object! {
        id:"chat", reasoning:true,
        compat:json::object! {
            openRouterRouting:json::object!{allow_fallbacks:false},
            vercelGatewayRouting:json::object!{only:json::array!["a"],order:json::array!["a","b"],ignored:true},
            requiresAssistantAfterToolResult:true
        },
        samplingParams:json::object!{temperature:0.125,max_completion_tokens:123}
    };
    let config = |model: JsonValue| {
        json::object! {providers:json::object! {local:json::object! {
            baseUrl:"https://example.invalid",apiKey:"dummy",models:json::array![model]
        }}}
        .dump()
    };
    fs::write(&dir, config(model.clone())).unwrap();
    let history = r#"{"type":"session","version":3,"id":"prior"}
{"type":"message","id":"a","parentId":null,"message":{"role":"assistant","provider":"local","api":"openai-completions","model":"chat","content":[{"type":"thinking","thinking":"read first","thinkingSignature":"reasoning_text"},{"type":"toolCall","id":"c","name":"read","arguments":{}}]}}
{"type":"message","id":"b","parentId":"a","message":{"role":"toolResult","toolCallId":"c","toolName":"read","content":[{"type":"text","text":"done"}]}}
"#;
    fs::write(p.0.join("prior.jsonl"), history).unwrap();
    p.ok(&[
        "--session",
        "prior.jsonl",
        "--provider",
        "local",
        "--model",
        "chat",
        "--no-tools",
        "next",
    ]);
    let request = p.request();
    assert_eq!(request["store"], false);
    assert_eq!(request["messages"][0]["role"], "developer");
    assert_eq!(request["messages"][1]["reasoning_text"], "read first");
    assert!(!request["messages"][1].has_key("_reasoningField"));
    assert_eq!(
        request["messages"][3]["content"],
        "I have processed the tool results."
    );
    assert_eq!(request["messages"][4]["content"][0]["text"], "next");
    assert_eq!(request["tools"], JsonValue::new_array());
    assert_eq!(request["provider"], model["compat"]["openRouterRouting"]);
    assert_eq!(
        request["providerOptions"]["gateway"],
        json::object! {only:json::array!["a"],order:json::array!["a","b"]}
    );
    assert_eq!(request["temperature"], 0.125);
    assert_eq!(request["max_completion_tokens"], 123);
    model["compat"]["supportsDeveloperRole"] = false.into();
    model["compat"]["supportsStore"] = false.into();
    fs::write(dir, config(model)).unwrap();
    p.ok(&[
        "--no-session",
        "--provider",
        "local",
        "--model",
        "chat",
        "--no-tools",
        "fresh",
    ]);
    let request = p.request();
    assert_eq!(request["messages"][0]["role"], "system");
    assert!(!request.has_key("store"));
    assert!(!request.has_key("tools"));
}

#[test]
fn standalone_html_export_preserves_branches_and_needs_no_agent_configuration() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let p = Project::new("export-tree");
    fs::create_dir(p.0.join("agent")).unwrap();
    fs::write(p.0.join("agent/settings.json"), "invalid").unwrap();
    let raw = r#"{"type":"session","version":3,"id":"tree","cwd":"/tmp"}
{"type":"message","id":"a","parentId":null,"message":{"role":"user","content":"start"}}
{"type":"message","id":"b","parentId":"a","message":{"role":"user","content":"other branch"}}
{"type":"message","id":"c","parentId":"a","message":{"role":"user","content":"Unicode 🪶 </script> sentinel"}}
"#;
    fs::write(p.0.join("tree.jsonl"), raw).unwrap();
    let output = p.run(&["--export", "tree.jsonl"]);
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim(),
        "Exported to: pi-session-tree.html"
    );
    let html = fs::read_to_string(p.0.join("pi-session-tree.html")).unwrap();
    let data = html
        .split_once(r#"<script id="session-data" type="application/json">"#)
        .unwrap()
        .1
        .split_once("</script>")
        .unwrap()
        .0;
    let decoded = json::parse(&String::from_utf8(STANDARD.decode(data).unwrap()).unwrap()).unwrap();
    assert_eq!(decoded["leafId"], "c");
    assert_eq!(decoded["entries"].len(), 3);
    assert_eq!(
        decoded["entries"][2]["message"]["content"],
        "Unicode 🪶 </script> sentinel"
    );
    assert!(!decoded.has_key("systemPrompt"));
    assert!(!html.contains("</script> sentinel"));
    assert!(!html.contains("{{SESSION_DATA}}"));
    assert!(
        !p.run(&["--export", "tree.jsonl", "tree.jsonl"])
            .status
            .success()
    );
    assert_eq!(fs::read_to_string(p.0.join("tree.jsonl")).unwrap(), raw);
}

#[test]
fn read_image_survives_resume_and_is_filtered_for_the_current_model() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let p = Project::new("read-image");
    let image = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGNgYGD4DwABBAEAX+XDSwAAAABJRU5ErkJggg==";
    fs::write(p.0.join("image.txt"), STANDARD.decode(image).unwrap()).unwrap();
    fs::write(p.0.join("curl"),r#"#!/bin/sh
set -eu
cat > request
if [ ! -f called ]; then
    touch called
    printf 'data: %s\n\n' '{"choices":[{"finish_reason":"tool_calls","delta":{"tool_calls":[{"id":"one","type":"function","function":{"name":"read","arguments":"{\"path\":\"image.txt\"}"},"index":0}]}}]}'
else
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
fi
"#).unwrap();
    p.ok(&[
        "--model",
        "openai/gpt-4o-mini",
        "--session-id",
        "image-run",
        "read it",
    ]);
    let request = p.request();
    assert_eq!(request["messages"][3]["role"], "tool");
    assert_eq!(
        request["messages"][3]["content"],
        "Read image file [image/png]"
    );
    assert_eq!(request["messages"][4]["role"], "user");
    let url = format!("data:image/png;base64,{image}");
    assert_eq!(
        request["messages"][4]["content"][1]["image_url"]["url"],
        url.as_str()
    );
    let path = fs::read_dir(p.0.join("sessions"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let entries = transcript(&path);
    let m = entries
        .iter()
        .find(|e| e["message"]["role"] == "toolResult")
        .unwrap();
    assert_eq!(m["message"]["content"][1]["data"], image);
    fs::remove_file(p.0.join("image.txt")).unwrap();
    p.ok(&["-c", "look again"]);
    assert_eq!(
        p.request()["messages"][4]["content"][1]["image_url"]["url"],
        url.as_str()
    );
    p.ok(&["-c", "--model", "deepseek/deepseek-chat", "explain"]);
    let request = p.request();
    assert!(
        request["messages"][3]["content"]
            .as_str()
            .unwrap()
            .contains("(tool image omitted: model does not support images)")
    );
    assert!(!request.dump().contains(image));
    fs::create_dir_all(p.0.join("agent")).unwrap();
    fs::write(
        p.0.join("agent/settings.json"),
        r#"{"images":{"blockImages":true}}"#,
    )
    .unwrap();
    p.ok(&["-c", "--model", "openai/gpt-4o-mini", "again"]);
    let request = p.request();
    assert!(
        request["messages"][3]["content"]
            .as_str()
            .unwrap()
            .contains("Image reading is disabled.")
    );
    assert!(!request.dump().contains(image));
}

#[test]
fn empty_print_and_json_replay_the_saved_state_without_contacting_the_provider() {
    let p = Project::new("empty-print");
    let fresh = p.run(&["--no-session"]);
    assert!(fresh.status.success());
    assert!(fresh.stdout.is_empty());
    let header = p.run(&["--no-session", "--mode", "json"]);
    assert!(header.status.success());
    let header = json::parse(std::str::from_utf8(&header.stdout).unwrap()).unwrap();
    assert_eq!(header["type"], "session");

    let path = p.0.join("saved.jsonl");
    let header = json::object! {"type":"session",version:3,id:"saved",cwd:p.0.to_str().unwrap()};
    let text = |s: &str| json::object! {"type":"text",text:s};
    let content = json::array![
        text("first"),
        json::object! {"type":"thinking",thinking:"hidden"},
        text("second")
    ];
    let mut assistant = json::object! {"type":"message",id:"a",parentId:JsonValue::Null,message:json::object!{role:"assistant",stopReason:"stop",content:content}};
    let write = |entries: &[&JsonValue]| {
        let mut data = header.dump();
        for entry in entries {
            data.push('\n');
            data.push_str(&entry.dump());
        }
        data.push('\n');
        fs::write(&path, data).unwrap();
    };
    write(&[&assistant]);
    let read = || p.run(&["--session", "saved.jsonl"]);
    let result = read();
    assert!(result.status.success());
    assert_eq!(result.stdout, b"first\nsecond\n");

    let mut legacy = assistant.clone();
    legacy["message"]["content"] = "legacy assistant text".into();
    write(&[&legacy]);
    let result = read();
    assert!(result.status.success());
    assert!(result.stdout.is_empty());

    let edit = json::object! {"type":"context_edit",id:"b",parentId:"a",targetId:"a",replacement:json::object!{content:vec![text("revised")]}};
    write(&[&assistant, &edit]);
    assert_eq!(read().stdout, b"revised\n");
    let mut plain_edit = edit.clone();
    plain_edit["replacement"]["content"] = "plain replacement".into();
    write(&[&assistant, &plain_edit]);
    assert_eq!(read().stdout, b"plain replacement\n");
    let question = json::object! {"type":"message",id:"c",parentId:"b",message:json::object!{role:"user",content:"pending"}};
    write(&[&assistant, &edit, &question]);
    assert!(read().stdout.is_empty());
    assistant["message"]["stopReason"] = "error".into();
    assistant["message"]["errorMessage"] = "saved provider failure".into();
    write(&[&assistant]);
    let failed = read();
    assert!(!failed.status.success());
    assert_eq!(failed.stderr, b"saved provider failure\n");
    assert!(failed.stdout.is_empty());
    let result = p.run(&["--mode", "json", "--session", "saved.jsonl"]);
    assert!(result.status.success());
    assert_eq!(
        json::parse(std::str::from_utf8(&result.stdout).unwrap()).unwrap()["id"],
        "saved"
    );
    assert!(!p.0.join("request").exists());
}

#[test]
fn json_mode_keeps_stdout_empty_when_an_attachment_cannot_be_loaded() {
    let p = Project::new("json-invalid-attachment");
    let output = p.run(&["--mode", "json", "@absent", "Summarize"]);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("File not found"));
    assert!(!p.0.join("request").exists());
}

#[test]
fn damaged_jsonl_can_be_discovered_exported_forked_and_continued() {
    let p = Project::new("recover-jsonl");
    let dir = p.0.join("sessions");
    fs::create_dir(&dir).unwrap();
    let path = dir.join("recover.jsonl");
    let header = json::object! {"type":"session",version:3,id:"recover",cwd:p.0.canonicalize().unwrap().to_str().unwrap()};
    let user = json::object! {"type":"message",id:"u",parentId:JsonValue::Null,message:json::object!{role:"user",content:"original question"}};
    let answer = json::object! {"type":"message",id:"a",parentId:"u",message:json::object!{role:"assistant",content:[{"type":"text",text:"original answer"}],stopReason:"stop"}};
    let mut raw = format!("\nnot JSON\n{}\n{}\n", header.dump(), user.dump()).into_bytes();
    raw.extend_from_slice(b"\xff\n");
    raw.extend_from_slice(answer.dump().as_bytes());
    raw.extend_from_slice(b"\n{\"id\":");
    fs::write(&path, &raw).unwrap();

    p.ok(&["--export", path.to_str().unwrap(), "recovered.html"]);
    assert!(p.0.join("recovered.html").is_file());
    p.ok(&["--fork", "recover", "--session-id", "copy", "continue fork"]);
    let request = p.request();
    assert_eq!(request["messages"][1]["content"], "original question");
    assert_eq!(request["messages"][2]["content"], "original answer");
    assert_eq!(fs::read(&path).unwrap(), raw);
    let copy = fs::read_dir(&dir)
        .unwrap()
        .map(|ent| ent.unwrap().path())
        .find(|file| file != &path)
        .unwrap();
    let copied = transcript(&copy);
    assert_eq!(copied[0]["id"], "copy");
    assert_eq!(copied[1]["id"], "u");

    let replay = p.run(&["--session-id", "recover"]);
    assert!(
        replay.status.success(),
        "{}",
        String::from_utf8_lossy(&replay.stderr)
    );
    assert_eq!(replay.stdout, b"original answer\n");
    raw.push(b'\n');
    let repaired = fs::read(&path).unwrap();
    let extra = repaired
        .strip_prefix(raw.as_slice())
        .expect("original bytes followed by a line boundary");
    for line in std::str::from_utf8(extra).unwrap().lines() {
        assert_eq!(json::parse(line).unwrap()["type"], "thinking_level_change");
    }
    p.ok(&["--session", "recover", "continue original"]);
    assert_eq!(p.request()["messages"][2]["content"], "original answer");
    let appended = fs::read(&path).unwrap();
    let suffix = appended.strip_prefix(raw.as_slice()).unwrap();
    let entries: Vec<_> = std::str::from_utf8(suffix)
        .unwrap()
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect();
    let question = entries
        .iter()
        .find(|e| e["message"]["role"] == "user")
        .unwrap();
    assert!(entries.iter().any(|e| e["parentId"] == "a"));
    assert_eq!(
        question["message"]["content"][0]["text"],
        "continue original"
    );
}

#[test]
fn explicitly_opening_empty_file_initializes_it_but_rejects_an_invalid_header() {
    let p = Project::new("empty-session-file");
    let file = p.0.join("selected.jsonl");
    fs::write(&file, []).unwrap();
    p.ok(&["--session", "selected.jsonl"]);
    let entries = transcript(&file);
    assert_eq!(entries[0]["version"], 3);
    let id = entries[0]["id"].as_str().unwrap().to_owned();
    p.ok(&["--session", "selected.jsonl", "start"]);
    assert_eq!(transcript(&file)[0]["id"], id.as_str());
    for invalid in [
        "not json",
        "{\"type\":\"session\",\"version\":3}",
        "{}\n{\"type\":\"session\",\"id\":\"later\"}\n",
    ] {
        fs::write(&file, invalid).unwrap();
        assert!(!p.run(&["--session", "selected.jsonl"]).status.success());
        assert_eq!(fs::read_to_string(&file).unwrap(), invalid);
    }
}

#[test]
fn startup_ignores_saved_model_metadata_until_a_session_has_messages() {
    let p = Project::new("metadata-only-model");
    fs::create_dir(p.0.join("agent")).unwrap();
    fs::write(p.0.join("agent/settings.json"), r#"{"defaultProvider":"openrouter","defaultModel":"preferred","modelThinkingLevels":{"openrouter/preferred":"low"}}"#).unwrap();
    fs::write(p.0.join("agent/models.json"), r#"{"providers":{"openrouter":{"models":[{"id":"previous","reasoning":true},{"id":"preferred","reasoning":true}]}}}"#).unwrap();
    let file = p.0.join("metadata.jsonl");
    fs::write(&file, concat!(
        "{\"type\":\"session\",\"version\":3,\"id\":\"metadata\",\"cwd\":\".\"}\n",
        "{\"type\":\"model_change\",\"id\":\"a\",\"parentId\":null,\"provider\":\"openrouter\",\"modelId\":\"previous\"}\n",
        "{\"type\":\"thinking_level_change\",\"id\":\"b\",\"parentId\":\"a\",\"thinkingLevel\":\"high\"}\n",
    )).unwrap();
    p.ok(&["--session", "metadata.jsonl", "first prompt"]);
    assert_eq!(p.request()["model"], "preferred");
    let entries = transcript(&file);
    assert!(
        entries
            .iter()
            .any(|e| e["type"] == "thinking_level_change" && e["thinkingLevel"] == "low")
    );
}

#[test]
fn resumes_conversation_with_authenticated_default_when_original_model_is_removed() {
    let p = Project::new("removed-model");
    p.ok(&[
        "--session-id",
        "removed-model",
        "--provider",
        "openrouter",
        "--model",
        "custom/removed",
        "first prompt",
    ]);
    let result = p.run(&["-c", "second prompt"]);
    assert!(result.status.success());
    assert!(!String::from_utf8_lossy(&result.stderr).contains("Could not restore model"));
    let wire = p.request();
    assert_eq!(wire["model"], "moonshotai/kimi-k2.6");
    assert_eq!(wire["messages"][1]["content"][0]["text"], "first prompt");
}

#[test]
fn failed_virtual_model_response_does_not_replace_the_saved_physical_selection() {
    let p = Project::new("failed-virtual-model");
    let file = p.0.join("routed.jsonl");
    fs::write(&file, concat!(
        "{\"type\":\"session\",\"version\":3,\"id\":\"routed\",\"cwd\":\".\"}\n",
        "{\"type\":\"message\",\"id\":\"a\",\"parentId\":null,\"message\":{\"role\":\"user\",\"content\":\"first prompt\"}}\n",
        "{\"type\":\"message\",\"id\":\"b\",\"parentId\":\"a\",\"message\":{\"role\":\"assistant\",\"provider\":\"openrouter\",\"api\":\"openai-completions\",\"model\":\"openai/gpt-4o-mini\",\"stopReason\":\"stop\",\"content\":[{\"type\":\"text\",\"text\":\"first answer\"}]}}\n",
        "{\"type\":\"message\",\"id\":\"c\",\"parentId\":\"b\",\"message\":{\"role\":\"assistant\",\"provider\":\"router\",\"api\":\"pi-virtual\",\"model\":\"auto\",\"stopReason\":\"error\",\"errorMessage\":\"No route\",\"content\":[]}}\n",
    )).unwrap();
    p.ok(&["--session", "routed.jsonl", "continue"]);
    assert_eq!(p.request()["model"], "openai/gpt-4o-mini");
}

#[test]
fn structured_reasoning_survives_resume_and_is_removed_from_cross_model_requests() {
    let p = Project::new("reasoning-replay");
    fs::write(p.0.join("curl"), r#"#!/bin/sh
set -eu
cat > request
if test -f sent; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
    touch sent
    cat <<'SSE'
data: {"choices":[{"delta":{"reasoning":"consider","reasoning_details":[{"type":"reasoning.summary","summary":"first "},{"type":"reasoning.summary","summary":"half","index":2},{"type":"reasoning.encrypted","id":"abc","data":"opaque"},{"type":"reasoning.encrypted","id":"def","data":"opaque2"},{"type":"reasoning.text","text":"ignore","index":"invalid"}]}}]}

data: {"choices":[{"delta":{"content":"answer"},"finish_reason":"stop"}]}

SSE
fi
"#).unwrap();
    let model = "openai/gpt-4o-mini";
    p.ok(&[
        "--session",
        "replay.jsonl",
        "--provider",
        "openrouter",
        "--model",
        model,
        "one",
    ]);
    let saved = transcript(&p.0.join("replay.jsonl"));
    let block = &saved.last().unwrap()["message"]["content"][0];
    assert_eq!(block["thinking"], "consider");
    let details = json::parse(block["thinkingSignature"].as_str().unwrap()).unwrap();
    assert_eq!(details.len(), 3);
    assert_eq!(details[0]["summary"], "first half");
    assert_eq!(details[0]["index"], 2);
    p.ok(&[
        "--session",
        "replay.jsonl",
        "--provider",
        "openrouter",
        "--model",
        model,
        "two",
    ]);
    let req = p.request();
    let msg = &req["messages"][2];
    assert_eq!(msg["reasoning_details"], details);
    assert_eq!(msg["content"], "answer");
    assert!(!msg.has_key("reasoning"));
    p.ok(&[
        "--session",
        "replay.jsonl",
        "--provider",
        "openrouter",
        "--model",
        "example/new-model",
        "three",
    ]);
    let req = p.request();
    let msg = &req["messages"][2];
    assert_eq!(msg["content"], "consideranswer");
    assert!(!msg.has_key("reasoning_details"));
    assert!(!req.dump().contains("opaque"));
}

#[test]
fn list_models_matches_reordered_tokens_and_swapped_numeric_suffixes() {
    let p = Project::new("catalog-search");
    fs::create_dir(p.0.join("agent")).unwrap();
    fs::write(p.0.join("agent/models.json"), r#"{"providers":{"fixture":{"apiKey":"fixture","models":[{"id":"x-123beta"},{"id":"unrelated"}]},"fixture-missing":{"apiKey":"${PI_PORT_MISSING_LIST_CREDENTIAL_125}","models":[{"id":"x-123beta"}]}}}"#).unwrap();
    for query in [
        "beta123 / FIXTURE",
        "123beta fixture",
        "/ FiXtUrE / beta123 /",
        "beta123/FIXTURE",
    ] {
        let result = p.run(&["--list-models", query]);
        assert!(result.status.success());
        let table = String::from_utf8(result.stdout).unwrap();
        assert_eq!(table.lines().count(), 2, "{table}");
        assert_eq!(
            table
                .lines()
                .nth(1)
                .unwrap()
                .split_whitespace()
                .take(2)
                .collect::<Vec<_>>(),
            ["fixture", "x-123beta"]
        );
    }
}

#[test]
fn list_models_shows_loose_matches_only_when_nothing_holds_the_text() {
    let p = Project::new("catalog-order");
    fs::create_dir(p.0.join("agent")).unwrap();
    fs::write(p.0.join("agent/models.json"), r#"{"providers":{"alpha":{"apiKey":"k","models":[{"id":"p-a-r-t-i-c-l-e"},{"id":"particle-copy"}]},"particle":{"apiKey":"k","models":[{"id":"one"}]}}}"#).unwrap();
    let ids = |query: &str| {
        let out = p.run(&["--list-models", query]);
        String::from_utf8(out.stdout).unwrap().lines().skip(1)
            .map(|line| line.split_whitespace().nth(1).unwrap().to_owned()).collect::<Vec<_>>()
    };
    assert_eq!(ids("particle"), ["one", "particle-copy"]);
    assert_eq!(ids("prtcl copy"), ["particle-copy"]);
}

#[test]
fn exported_html_uses_terminal_appearance_and_explicit_palettes() {
    let p = Project::new("export-appearance");
    fs::write(
        p.0.join("session.jsonl"),
        r#"{"type":"session","version":3,"id":"theme","cwd":"/tmp"}
{"type":"message","id":"u","parentId":null,"message":{"role":"user","content":"Example"}}
"#,
    )
    .unwrap();
    for (background, theme, accent, page) in [
        ("0;15", None, "#800080", "rgb(245, 245, 245)"),
        ("15;8", Some("system"), "#800080", "rgb(0, 0, 0)"),
        ("0;255", None, "#800080", "rgb(0, 0, 0)"),
        ("0;7", Some("light/dark"), "#7256b3", "#efeeee"),
        ("15;0", Some("light"), "#7256b3", "#efeeee"),
    ] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_typo"));
        cmd.current_dir(&p.0).env("COLORFGBG", background).args([
            "--export",
            "session.jsonl",
            "test.html",
        ]);
        if let Some(name) = theme {
            cmd.args(["--use-theme", name]);
        }
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let html = fs::read_to_string(p.0.join("test.html")).unwrap();
        assert!(
            html.contains(&format!("--accent: {accent};")),
            "{background} {theme:?}"
        );
        assert!(html.contains(&format!("--body-bg: {page};")));
        assert!(
            html.contains(&format!("--exportPageBg: {page};")),
            "{background} {theme:?}"
        );
    }
}

#[test]
fn export_accepts_file_urls_and_rejects_malformed_escapes() {
    let p = Project::new("export-file-url");
    let input = p.0.join("chat #1.jsonl");
    fs::write(
        &input,
        r#"{"type":"session","version":3,"id":"sample","cwd":"/tmp"}"#,
    )
    .unwrap();
    let input_url = url::Url::from_file_path(&input).unwrap();
    let output = p.0.join("chat #1.html");
    let output_url = url::Url::from_file_path(&output).unwrap();
    p.ok(&["--export", input_url.as_str(), output_url.as_str()]);
    assert!(
        fs::read_to_string(&output)
            .unwrap()
            .contains("session-data")
    );
    for invalid in ["%2f", "%FF", "%zz", "%"] {
        let path = format!("{}{invalid}", output_url.as_str());
        assert!(
            !p.run(&["--export", input_url.as_str(), &path])
                .status
                .success(),
            "{path}"
        );
    }
}

#[test]
fn session_paths_expand_home_and_resolve_file_urls_before_opening() {
    let p = Project::new("session-path-input");
    p.ok(&["--session", "~/chat #1.jsonl", "first"]);
    let file = p.0.join("chat #1.jsonl");
    let source = url::Url::from_file_path(&file).unwrap();
    p.ok(&["--session", source.as_str(), "second"]);
    let entries = transcript(&file);
    assert_eq!(
        entries
            .iter()
            .filter(|e| e["message"]["role"] == "user")
            .count(),
        2
    );
    p.ok(&[
        "--session-dir",
        "~/forks",
        "--fork",
        source.as_str(),
        "third",
    ]);
    assert_eq!(fs::read_dir(p.0.join("forks")).unwrap().count(), 1);
}

#[test]
fn html_exports_resolve_named_custom_theme_files_and_nested_colors() {
    let p = Project::new("custom-theme");
    let themes = p.0.join("agent/themes");
    fs::create_dir_all(&themes).unwrap();
    fs::write(
        p.0.join("sample.jsonl"),
        r#"{"type":"session","version":3,"id":"theme","cwd":"/tmp"}"#,
    )
    .unwrap();
    let mut colors = JsonValue::new_object();
    for key in include_str!("../assets/export/dark.css")
        .lines()
        .filter_map(|s| s.strip_prefix("--")?.split_once(':').map(|(k, _)| k))
    {
        if !key.starts_with("export") {
            colors[key] = "#aaa".into();
        }
    }
    colors.remove("thinkingMax");
    colors["accent"] = "brand".into();
    colors["thinkingXhigh"] = 196.into();
    colors["text"] = "".into();
    colors["userMessageBg"] = "#abc".into();
    colors["toolErrorBg"] = "oklch(70% 0.3 150)".into();
    let mut theme = json::object! {
        name:"studio", appearance:"light", colors:colors,
        vars:json::object!{brand:"blue", blue:"okhsl(210deg 80% 55%)"},
        export:json::object!{infoBg:"brand"}
    };
    let path = themes.join("studio.json");
    fs::write(&path, theme.dump()).unwrap();
    let args = [
        "--export",
        "sample.jsonl",
        "sample.html",
        "--use-theme",
        "studio",
    ];
    p.ok(&args);
    let html = fs::read_to_string(p.0.join("sample.html")).unwrap();
    for declaration in [
        "--accent: #2993a3;",
        "--toolErrorBg: #00be58;",
        "--thinkingMax: #ff0000;",
        "--text: #000000;",
        "--userMessageBg: #aabbcc;",
        "--exportPageBg: rgb(119, 131, 143);",
        "--exportInfoBg: #2993a3;",
    ] {
        assert!(html.contains(declaration), "{declaration}");
    }
    theme["vars"]["blue"] = "brand".into();
    fs::write(path, theme.dump()).unwrap();
    let failure = p.run(&args);
    assert!(!failure.status.success());
    assert!(String::from_utf8_lossy(&failure.stderr).contains("Circular variable reference"));
    assert_eq!(fs::read_to_string(p.0.join("sample.html")).unwrap(), html);
}

#[test]
fn an_untrusted_project_cannot_choose_where_sessions_are_written() {
    let p = Project::new("untrusted-session-dir");
    let root = p.0.canonicalize().unwrap();
    let (project, agent) = (root.join("project"), root.join("agent"));
    fs::create_dir_all(project.join(".pi")).unwrap();
    fs::create_dir_all(&agent).unwrap();
    let outside = root.join("chosen-by-project");
    let choose = |directory: &str| {
        fs::write(project.join(".pi/settings.json"), json::object! {sessionDir: directory}.dump()).unwrap();
    };
    choose(outside.to_str().unwrap());
    let session_file = |flags: &[&str]| {
        use std::io::Write;
        let mut child = Command::new(env!("CARGO_BIN_EXE_typo"))
            .args(["--mode", "rpc"])
            .args(flags)
            .env("HOME", &root)
            .env("TYPO_AGENT_DIR", &agent)
            .env("TYPO_OFFLINE", "1")
            .env_remove("TYPO_SESSION_DIR")
            .env_remove("PI_CODING_AGENT_SESSION_DIR")
            .current_dir(&project)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(b"{\"type\":\"get_state\",\"id\":\"s\"}\n").unwrap();
        let out = child.wait_with_output().unwrap();
        String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .filter_map(|line| json::parse(line).ok())
            .find(|line| line["id"] == "s")
            .and_then(|line| line["data"]["sessionFile"].as_str().map(str::to_owned))
            .expect("get_state reply")
    };
    let honoured = |file: String| file.contains("chosen-by-project");
    assert!(!honoured(session_file(&["--no-approve"])), "--no-approve");
    assert!(!honoured(session_file(&[])), "undecided trust");
    assert!(honoured(session_file(&["--approve"])), "--approve");

    fs::write(agent.join("settings.json"), r#"{"defaultProjectTrust":"always"}"#).unwrap();
    assert!(honoured(session_file(&[])), "defaultProjectTrust always");
    assert!(!honoured(session_file(&["--no-approve"])), "--no-approve over always");

    let saved = |trusted: bool| {
        let mut store = JsonValue::new_object();
        store[project.to_str().unwrap()] = trusted.into();
        fs::write(agent.join("trust.json"), store.dump()).unwrap();
    };
    saved(false);
    assert!(!honoured(session_file(&[])), "saved refusal over always");
    fs::remove_file(agent.join("settings.json")).unwrap();
    saved(true);
    assert!(honoured(session_file(&[])), "saved trust");

    // Before trust is decided, only a folder inside the project counts.
    fs::remove_file(agent.join("trust.json")).unwrap();
    choose("../chosen-by-project");
    assert!(!honoured(session_file(&[])), "undecided, climbing out");
    choose("chosen-by-project");
    assert!(honoured(session_file(&[])), "undecided, inside");
    assert!(!honoured(session_file(&["--no-approve"])), "refused, inside");
}
