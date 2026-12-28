//! End-to-end coverage for managed fd/rg provisioning (dogfood defect 6).
//!
//! The fake `curl` performs three jobs: it serves deterministic model SSE for
//! the provider, answers the GitHub `/releases/latest` redirect, and copies a
//! local tar archive for `/releases/download/...`. This keeps every test off
//! the network while exercising the real download, retry, extraction and PATH
//! precedence code in `src/tools_manager.rs`.
#![cfg(unix)]

#[path = "fixtures/chat_sse.rs"]
mod chat_sse;

use json::{JsonValue, object};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const RG_SCRIPT: &str = r#"#!/bin/sh
path=
pattern=
prev=
for arg in "$@"; do
    pattern=$prev
    prev=$arg
    path=$arg
done
/usr/bin/grep -n -- "$pattern" "$path" | while IFS= read -r match; do
    n=${match%%:*}
    line=${match#*:}
    printf '{"type":"match","data":{"path":{"text":"%s"},"line_number":%s,"lines":{"text":"%s\\n"}}}\n' "$path" "$n" "$line"
done
"#;

const FD_SCRIPT: &str = r#"#!/bin/sh
path=
pattern=
prev=
for arg in "$@"; do
    pattern=$prev
    prev=$arg
    path=$arg
done
/usr/bin/find "$path" -type f -name "$pattern" 2>/dev/null
"#;

const CURL_SCRIPT: &str = r#"#!/bin/sh
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
out=
url=
prev=
for arg in "$@"; do
    if [ "$prev" = "--output" ]; then out=$arg; fi
    case "$arg" in
        */releases/latest) url=$arg ;;
        */releases/download/*) url=$arg ;;
    esac
    prev=$arg
done
if [ -n "$url" ]; then
    case "$url" in
        */releases/latest)
            printf 'HTTP/1.1 302 Found\r\nLocation: http://fixture/sharkdp/fd/releases/tag/v9.9.9\r\n\r\n'
            printf '302'
            ;;
        */releases/download/*)
            case "$url" in
                *ripgrep*) tool=rg ;;
                *) tool=fd ;;
            esac
            count=0
            if [ -f "$root/$tool.attempts" ]; then count=$(cat "$root/$tool.attempts"); fi
            count=$((count + 1))
            printf '%s' "$count" > "$root/$tool.attempts"
            fail=0
            if [ -f "$root/fail" ]; then fail=$(cat "$root/fail"); fi
            status=200
            if [ -f "$root/failure" ]; then status=$(cat "$root/failure"); fi
            if [ "$count" -le "$fail" ]; then
                printf '%s' "$status"
                exit 0
            fi
            cp "$root/archives/$tool.tar.gz" "$out"
            printf '200'
            ;;
    esac
    exit 0
fi
cat >/dev/null
if [ -e "$root/sent" ]; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
    touch "$root/sent"
    cat "$root/calls"
fi
"#;

const EXTENSION: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/extension_managed_search.mjs"
);

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "typo-tools-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(root.join("agent")).unwrap();
        fs::create_dir_all(root.join("project")).unwrap();
        fs::create_dir_all(root.join("home")).unwrap();
        fs::create_dir_all(root.join("archives")).unwrap();
        for program in ["cat", "cp", "dirname", "gzip", "tar", "touch"] {
            let source = ["/usr/bin", "/bin"]
                .iter()
                .map(|p| Path::new(p).join(program))
                .find(|p| p.is_file())
                .unwrap();
            std::os::unix::fs::symlink(source, root.join(program)).unwrap();
        }
        write_executable(&root.join("curl"), CURL_SCRIPT);
        make_archive(&root, "rg.tar.gz", "rg", RG_SCRIPT);
        make_archive(&root, "fd.tar.gz", "fd", FD_SCRIPT);
        Self { root }
    }

    fn write(&self, rel: &str, content: impl AsRef<[u8]>) {
        let path = self.root.join("project").join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn agent_bin(&self) -> PathBuf {
        self.root.join("agent").join("bin")
    }

    fn install_agent_tool(&self, name: &str, script: &str) {
        let bin = self.agent_bin();
        fs::create_dir_all(&bin).unwrap();
        write_executable(&bin.join(name), script);
    }

    fn path_dir(&self) -> PathBuf {
        let dir = self.root.join("path-bin");
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn install_path_tool(&self, name: &str, script: &str) {
        write_executable(&self.path_dir().join(name), script);
    }

    fn set_download_failure(&self, status: u16, fail_first: usize) {
        fs::write(self.root.join("failure"), status.to_string()).unwrap();
        fs::write(self.root.join("fail"), fail_first.to_string()).unwrap();
    }

    fn download_attempts(&self) -> usize {
        ["rg", "fd"]
            .into_iter()
            .filter_map(|tool| {
                fs::read_to_string(self.root.join(format!("{tool}.attempts")))
                    .ok()
                    .and_then(|value| value.trim().parse::<usize>().ok())
            })
            .sum()
    }

    fn run(&self, calls: Vec<JsonValue>, tools: &str) -> Vec<JsonValue> {
        self.run_with_path(&[], calls, tools)
    }

    fn run_with_path(&self, extra: &[&Path], calls: Vec<JsonValue>, tools: &str) -> Vec<JsonValue> {
        self.run_scenario(extra, calls, tools, None, false)
    }

    /// Runs an extension-created tool pair. `node` must be reachable through
    /// `extra` because the host also drops the parent PATH.
    fn run_extension(
        &self,
        extra: &[&Path],
        calls: Vec<JsonValue>,
        tools: &str,
        offline: bool,
    ) -> Vec<JsonValue> {
        self.run_scenario(extra, calls, tools, Some(EXTENSION), offline)
    }

    fn run_scenario(
        &self,
        extra: &[&Path],
        calls: Vec<JsonValue>,
        tools: &str,
        extension: Option<&str>,
        offline: bool,
    ) -> Vec<JsonValue> {
        fs::write(self.root.join("calls"), chat_sse::tool_calls(calls)).unwrap();
        let mut directories = vec![self.root.to_string_lossy().into_owned()];
        directories.extend(
            extra
                .iter()
                .map(|directory| directory.to_string_lossy().into_owned()),
        );
        let path = directories.join(":");
        let mut command = Command::new(env!("CARGO_BIN_EXE_typo"));
        if offline {
            command.arg("--offline");
        }
        command.args([
            "--mode",
            "json",
            "--session-id",
            "tools-test",
            "--no-session",
            "--tools",
            tools,
        ]);
        if let Some(extension) = extension {
            command.args(["-e", extension]);
        }
        let out = command
            .arg("hello")
            // Hermetic, like `Fixture::command` in tests/events.rs: an inherited provider key makes
            // Typo pick a provider whose wire format this fixture does not speak, and an inherited
            // `TYPO_AGENT_DIR` outranks the `PI_CODING_AGENT_DIR` set below. `PATH` is put back
            // because the binary needs a shell and `curl`; a chain setting its own overrides this.
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env_remove("PI_OFFLINE")
            .env("PI_SKIP_VERSION_CHECK", "1")
            .env("PATH", &path)
            .env("HOME", self.root.join("home"))
            .env("PI_CODING_AGENT_DIR", self.root.join("agent"))
            .env("OPENROUTER_API_KEY", "fixture")
            .current_dir(self.root.join("project"))
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "binary failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .map(|line| json::parse(line).unwrap())
            .collect()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn write_executable(path: &Path, content: &str) {
    fs::write(path, content).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn make_archive(root: &Path, file: &str, binary: &str, script: &str) {
    let build = root.join("archive-build").join(binary);
    let stem = format!("{binary}-stub");
    let contents = build.join(&stem);
    fs::create_dir_all(&contents).unwrap();
    write_executable(&contents.join(binary), script);
    let status = Command::new("tar")
        .args(["czf"])
        .arg(root.join("archives").join(file))
        .arg("-C")
        .arg(&build)
        .arg(&stem)
        .status()
        .unwrap();
    assert!(status.success());
    fs::remove_dir_all(build).unwrap();
}

fn call(id: &str, name: &str, args: JsonValue) -> JsonValue {
    object! {id:id,"type":"function",function:object!{name:name,arguments:args.dump()}}
}

fn tool_ends(events: &[JsonValue]) -> Vec<(String, bool, JsonValue)> {
    events
        .iter()
        .filter(|e| e["type"] == "tool_execution_end")
        .map(|e| {
            (
                e["toolCallId"].as_str().unwrap().to_owned(),
                e["isError"].as_bool().unwrap_or(false),
                e["result"].clone(),
            )
        })
        .collect()
}

fn text(result: &JsonValue) -> String {
    result["content"]
        .members()
        .filter(|b| b["type"] == "text")
        .filter_map(|b| b["text"].as_str().map(str::to_owned))
        .collect::<Vec<_>>()
        .join("\n")
}

fn result<'a>(ends: &'a [(String, bool, JsonValue)], id: &str) -> &'a (String, bool, JsonValue) {
    let found = ends.iter().find(|(got, _, _)| got == id);
    assert!(found.is_some(), "no result for {id} in {ends:?}");
    found.unwrap()
}

fn search_calls() -> Vec<JsonValue> {
    vec![
        call("grep", "grep", object! {pattern:"def ",path:"x.py"}),
        call("find", "find", object! {pattern:"*.py",path:"."}),
    ]
}

fn extension_search_calls() -> Vec<JsonValue> {
    vec![
        call("jsgrep", "jsgrep", object! {pattern:"def ",path:"x.py"}),
        call("jsfind", "jsfind", object! {pattern:"*.py",path:"."}),
    ]
}

/// The extension host runs under `node`, which the probe PATH does not carry.
fn node_dir(root: &Path) -> PathBuf {
    let node = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|dir| dir.join("node"))
        .find(|path| path.is_file())
        .expect("node on PATH");
    let dir = root.join("node-bin");
    fs::create_dir_all(&dir).unwrap();
    let link = dir.join("node");
    if !link.exists() {
        std::os::unix::fs::symlink(node, link).unwrap();
    }
    dir
}

#[test]
fn downloads_missing_tools_then_runs_a_real_search() {
    let fixture = Fixture::new("download");
    fixture.write("x.py", "def findme():\n    return 1\n");
    fixture.write("nested/other.py", "def other():\n    pass\n");
    let ends = tool_ends(&fixture.run(search_calls(), "grep,find"));
    let grep = result(&ends, "grep");
    assert!(!grep.1, "grep failed: {}", text(&grep.2));
    assert_eq!(text(&grep.2), "x.py:1: def findme():");
    let find = result(&ends, "find");
    assert!(!find.1, "find failed: {}", text(&find.2));
    assert!(text(&find.2).contains("x.py"));
    assert!(text(&find.2).contains("nested/other.py"));
    assert!(fixture.agent_bin().join("rg").is_file());
    assert!(fixture.agent_bin().join("fd").is_file());
    assert_eq!(fixture.download_attempts(), 2);
}

#[test]
fn preinstalled_agent_bin_wins_over_path_and_skips_downloads() {
    let fixture = Fixture::new("agent-bin");
    fixture.write("x.py", "def findme():\n    return 1\n");
    fixture.install_agent_tool("rg", RG_SCRIPT);
    fixture.install_agent_tool("fd", FD_SCRIPT);
    let path_bin = fixture.path_dir();
    write_executable(
        &path_bin.join("rg"),
        "#!/bin/sh\ntouch path-rg-used\nexit 1\n",
    );
    write_executable(
        &path_bin.join("fd"),
        "#!/bin/sh\ntouch path-fd-used\nexit 1\n",
    );
    let ends = tool_ends(&fixture.run_with_path(&[&path_bin], search_calls(), "grep,find"));
    assert!(!result(&ends, "grep").1);
    assert!(!result(&ends, "find").1);
    assert_eq!(text(&result(&ends, "grep").2), "x.py:1: def findme():");
    assert!(!fixture.root.join("path-rg-used").exists());
    assert!(!fixture.root.join("path-fd-used").exists());
    assert_eq!(fixture.download_attempts(), 0);
}

#[test]
fn tools_already_on_path_are_used_without_downloading() {
    let fixture = Fixture::new("path");
    fixture.write("x.py", "def findme():\n    return 1\n");
    fixture.install_path_tool("rg", RG_SCRIPT);
    fixture.install_path_tool("fd", FD_SCRIPT);
    let path_bin = fixture.path_dir();
    let ends = tool_ends(&fixture.run_with_path(&[&path_bin], search_calls(), "grep,find"));
    assert!(!result(&ends, "grep").1);
    assert!(!result(&ends, "find").1);
    assert_eq!(text(&result(&ends, "grep").2), "x.py:1: def findme():");
    assert!(!fixture.agent_bin().join("rg").exists());
    assert!(!fixture.agent_bin().join("fd").exists());
    assert_eq!(fixture.download_attempts(), 0);
}

#[test]
fn download_failure_reports_the_reference_tool_error() {
    let fixture = Fixture::new("failure");
    fixture.write("x.py", "def findme():\n    return 1\n");
    fixture.set_download_failure(404, 999);
    let ends = tool_ends(&fixture.run(
        vec![call("grep", "grep", object! {pattern:"def ",path:"x.py"})],
        "grep",
    ));
    let grep = result(&ends, "grep");
    assert!(grep.1, "grep unexpectedly succeeded: {}", text(&grep.2));
    assert_eq!(
        text(&grep.2),
        "ripgrep (rg) is not available and could not be downloaded"
    );
    assert!(!fixture.agent_bin().join("rg").exists());
    assert_eq!(fixture.download_attempts(), 1, "404 must not be retried");
}

#[test]
fn missing_fd_reports_the_reference_tool_error() {
    let fixture = Fixture::new("missing-fd");
    fixture.write("x.py", "def findme():\n    return 1\n");
    fixture.set_download_failure(404, 999);
    let ends = tool_ends(&fixture.run(
        vec![call("find", "find", object! {pattern:"*.py",path:"."})],
        "find",
    ));
    let found = result(&ends, "find");
    assert!(found.1);
    assert_eq!(
        text(&found.2),
        "fd is not available and could not be downloaded"
    );
    assert_eq!(fixture.download_attempts(), 1);
}

#[test]
fn retryable_download_failures_are_retried_twice() {
    let fixture = Fixture::new("retry");
    fixture.write("x.py", "def findme():\n    return 1\n");
    fixture.set_download_failure(503, 2);
    let ends = tool_ends(&fixture.run(
        vec![call("grep", "grep", object! {pattern:"def ",path:"x.py"})],
        "grep",
    ));
    let grep = result(&ends, "grep");
    assert!(!grep.1, "grep failed: {}", text(&grep.2));
    assert_eq!(text(&grep.2), "x.py:1: def findme():");
    assert_eq!(fixture.download_attempts(), 3);
    assert!(fixture.agent_bin().join("rg").is_file());
}

#[test]
fn interactive_startup_fetches_both_tools_before_input() {
    let status = Command::new("python3")
        .args([
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/tool_bootstrap.py"
            ),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn extension_search_tools_share_the_native_download_cache() {
    let fixture = Fixture::new("extension-download");
    fixture.write("x.py", "def findme():\n    return 1\n");
    fixture.write("nested/other.py", "def other():\n    pass\n");
    let nodes = node_dir(&fixture.root);
    let ends = tool_ends(&fixture.run_extension(
        &[&nodes],
        extension_search_calls(),
        "jsgrep,jsfind",
        false,
    ));
    let grep = result(&ends, "jsgrep");
    assert!(!grep.1, "jsgrep failed: {}", text(&grep.2));
    assert_eq!(text(&grep.2), "x.py:1: def findme():");
    let find = result(&ends, "jsfind");
    assert!(!find.1, "jsfind failed: {}", text(&find.2));
    assert!(text(&find.2).contains("x.py"));
    assert!(text(&find.2).contains("nested/other.py"));
    // Same agent `bin/`, same executable mode and one download per tool as the
    // native tools: the extension never installs its own copy.
    for tool in ["rg", "fd"] {
        let path = fixture.agent_bin().join(tool);
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o755, "{} has mode {mode:o}", path.display());
        assert_eq!(
            fs::read_to_string(fixture.root.join(format!("{tool}.attempts")))
                .unwrap()
                .trim(),
            "1",
            "{tool} was downloaded more than once"
        );
    }
    // A second, offline run reuses the cached pair without touching the network.
    fs::remove_file(fixture.root.join("sent")).unwrap();
    let ends = tool_ends(&fixture.run_extension(
        &[&nodes],
        vec![call(
            "jsgrep",
            "jsgrep",
            object! {pattern:"def ",path:"x.py"},
        )],
        "jsgrep",
        true,
    ));
    let grep = result(&ends, "jsgrep");
    assert!(!grep.1, "cached jsgrep failed: {}", text(&grep.2));
    assert_eq!(text(&grep.2), "x.py:1: def findme():");
    assert_eq!(fixture.download_attempts(), 2);
}

#[test]
fn extension_search_tools_report_the_native_offline_failure() {
    let fixture = Fixture::new("extension-offline");
    fixture.write("x.py", "def findme():\n    return 1\n");
    let nodes = node_dir(&fixture.root);
    let ends = tool_ends(&fixture.run_extension(
        &[&nodes],
        extension_search_calls(),
        "jsgrep,jsfind",
        true,
    ));
    let grep = result(&ends, "jsgrep");
    assert!(grep.1, "jsgrep unexpectedly succeeded: {}", text(&grep.2));
    assert_eq!(
        text(&grep.2),
        "ripgrep (rg) is not available and could not be downloaded"
    );
    let find = result(&ends, "jsfind");
    assert!(find.1, "jsfind unexpectedly succeeded: {}", text(&find.2));
    assert_eq!(
        text(&find.2),
        "fd is not available and could not be downloaded"
    );
    assert!(!fixture.agent_bin().exists());
    assert_eq!(fixture.download_attempts(), 0);
}
