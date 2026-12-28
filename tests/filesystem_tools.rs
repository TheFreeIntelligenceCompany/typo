//! Executable parity tests for the built-in filesystem tools (assignment B4).
//!
//! Each case mirrors a named upstream case in
//! `packages/coding-agent/test/tools.test.ts` (plus
//! `edit-tool-legacy-input.test.ts`, `file-mutation-queue.test.ts` and
//! `path-utils.test.ts` in the pinned Pi 1.0.0 tree) and drives the real
//! Rust binary end to end through a stubbed provider, asserting the same
//! tool-result text, error flag, details and filesystem outcome Pi's suite
//! asserts. The cross-binary differential harness for the same cases is
//! `tests/reference/filesystem-tools.py`.
#![cfg(unix)]

#[path = "fixtures/chat_sse.rs"]
mod chat_sse;

use json::{JsonValue, object};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Command, Stdio},
};

struct Fixture(PathBuf);

impl Fixture {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "typo-fs-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let script = r#"#!/bin/sh
set -eu
cat >/dev/null
if [ -e sent ]; then
    printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
else
    touch sent
    cat calls
fi
"#;
        let curl = dir.join("curl");
        fs::write(&curl, script).unwrap();
        fs::set_permissions(curl, fs::Permissions::from_mode(0o700)).unwrap();
        // Make the same fd/rg Pi would use available to find/grep.
        let bin = dir.join("bin");
        fs::create_dir(&bin).unwrap();
        for tool in ["fd", "rg"] {
            let candidates = [
                std::env::home_dir().map(|h| h.join(".pi/agent/bin").join(tool)),
                std::env::var_os("PATH").and_then(|paths| {
                    std::env::split_paths(&paths)
                        .map(|d| d.join(tool))
                        .find(|p| p.is_file())
                }),
            ];
            if let Some(source) = candidates.into_iter().flatten().find(|p| p.is_file()) {
                let _ = std::os::unix::fs::symlink(source, bin.join(tool));
            }
        }
        Self(dir)
    }

    fn write(&self, rel: &str, content: impl AsRef<[u8]>) {
        let path = self.0.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn run(&self, calls: Vec<JsonValue>, tools: &str) -> Vec<JsonValue> {
        self.run_command(Command::new(env!("CARGO_BIN_EXE_typo")), calls, tools)
    }

    /// Like `run`, under a small file-size limit so that large writes really fail part way.
    fn run_limited(&self, calls: Vec<JsonValue>, tools: &str) -> Vec<JsonValue> {
        let mut shell = Command::new("sh");
        shell
            .args(["-c", r#"trap '' XFSZ; ulimit -f 8; exec "$0" "$@""#])
            .arg(env!("CARGO_BIN_EXE_typo"));
        self.run_command(shell, calls, tools)
    }

    fn run_command(&self, mut command: Command, calls: Vec<JsonValue>, tools: &str) -> Vec<JsonValue> {
        fs::write(self.0.join("calls"), chat_sse::tool_calls(calls)).unwrap();
        let out = command
            .args([
                "--mode",
                "json",
                "--session-id",
                "fs-test",
                "--no-session",
                "--tools",
                tools,
                "hello",
            ])
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    self.0.display(),
                    std::env::var("PATH").unwrap_or_default()
                ),
            )
            // Hermetic, like `Fixture::command` in tests/events.rs: an inherited provider key makes
            // Typo pick a provider whose wire format this fixture does not speak, and an inherited
            // `TYPO_AGENT_DIR` outranks the `PI_CODING_AGENT_DIR` set below. `PATH` is put back
            // because the binary needs a shell and `curl`; a chain setting its own overrides this.
            .env("HOME", &self.0)
            .env("PI_CODING_AGENT_DIR", &self.0)
            .env("OPENROUTER_API_KEY", "fixture")
            .current_dir(&self.0)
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
        // Restore permissions so read-only fixtures can be removed.
        let _ = Command::new("chmod")
            .args(["-R", "u+rwx"])
            .arg(&self.0)
            .output();
        let _ = fs::remove_dir_all(&self.0);
    }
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
    ends.iter().find(|(got, _, _)| got == id).unwrap()
}

// Upstream: tools.test.ts "read tool" cases.
#[test]
fn read_cases_match_upstream() {
    let f = Fixture::new("read");
    f.write("test.txt", "Hello, world!\nLine 2\nLine 3");
    f.write(
        "offset.txt",
        (1..=100)
            .map(|i| format!("Line {i}"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    f.write(
        "large.txt",
        (1..=2500)
            .map(|i| format!("Line {i}"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    let events = f.run(
        vec![
            call("basic", "read", object! {path:"test.txt"}),
            call("offset", "read", object! {path:"offset.txt",offset:51}),
            call("limit", "read", object! {path:"offset.txt",limit:10}),
            call(
                "both",
                "read",
                object! {path:"offset.txt",offset:41,limit:20},
            ),
            call("beyond", "read", object! {path:"test.txt",offset:100}),
            call("missing", "read", object! {path:"nonexistent.txt"}),
            call("truncated", "read", object! {path:"large.txt"}),
        ],
        "read",
    );
    let ends = tool_ends(&events);
    assert_eq!(
        text(&result(&ends, "basic").2),
        "Hello, world!\nLine 2\nLine 3"
    );
    assert!(!result(&ends, "basic").2.has_key("details"));
    let offset = text(&result(&ends, "offset").2);
    assert!(offset.starts_with("Line 51") && offset.ends_with("Line 100"));
    assert_eq!(
        text(&result(&ends, "limit").2),
        (1..=10)
            .map(|i| format!("Line {i}"))
            .collect::<Vec<_>>()
            .join("\n")
            + "\n\n[90 more lines in file. Use offset=11 to continue.]"
    );
    assert!(
        text(&result(&ends, "both").2)
            .ends_with("[40 more lines in file. Use offset=61 to continue.]")
    );
    assert!(result(&ends, "beyond").1);
    assert!(
        text(&result(&ends, "beyond").2)
            .contains("Offset 100 is beyond end of file (3 lines total)")
    );
    assert!(result(&ends, "missing").1);
    assert!(text(&result(&ends, "missing").2).contains("ENOENT"));
    let truncated = result(&ends, "truncated");
    assert!(
        text(&truncated.2)
            .ends_with("[Showing lines 1-2000 of 2500. Use offset=2001 to continue.]")
    );
    assert_eq!(truncated.2["details"]["truncation"]["truncatedBy"], "lines");
    assert_eq!(truncated.2["details"]["truncation"]["totalLines"], 2500);
    assert_eq!(truncated.2["details"]["truncation"]["outputLines"], 2000);
}

// Upstream: tools.test.ts "write tool" cases.
#[test]
fn write_cases_match_upstream() {
    let f = Fixture::new("write");
    f.write("existing.txt", "old content that is quite long\n");
    fs::create_dir(f.0.join("folder")).unwrap();
    let events = f.run(
        vec![
            call(
                "basic",
                "write",
                object! {path:"new.txt",content:"Test content"},
            ),
            call(
                "nested",
                "write",
                object! {path:"nested/dir/test.txt",content:"Nested content"},
            ),
            call(
                "overwrite",
                "write",
                object! {path:"existing.txt",content:"short"},
            ),
            call("dir", "write", object! {path:"folder",content:"x"}),
        ],
        "write",
    );
    let ends = tool_ends(&events);
    assert_eq!(
        text(&result(&ends, "basic").2),
        "Successfully wrote to new.txt"
    );
    assert_eq!(
        fs::read_to_string(f.0.join("new.txt")).unwrap(),
        "Test content"
    );
    assert_eq!(
        fs::read_to_string(f.0.join("nested/dir/test.txt")).unwrap(),
        "Nested content"
    );
    assert_eq!(
        fs::read_to_string(f.0.join("existing.txt")).unwrap(),
        "short"
    );
    assert!(result(&ends, "dir").1);
    assert!(text(&result(&ends, "dir").2).contains("EISDIR"));
}

// Upstream: tools.test.ts "edit tool" cases.
#[test]
fn edit_cases_match_upstream() {
    let f = Fixture::new("edit");
    f.write("edit.txt", "Hello, world!");
    f.write("multi.txt", "alpha\nbeta\ngamma\ndelta\n");
    f.write("readonly.txt", "hello\n");
    fs::set_permissions(f.0.join("readonly.txt"), fs::Permissions::from_mode(0o444)).unwrap();
    let events = f.run(
        vec![
            call("basic", "edit", object! {path:"edit.txt",edits:json::array![object!{oldText:"world",newText:"testing"}]}),
            call("multi", "edit", object! {path:"multi.txt",edits:json::array![object!{oldText:"alpha\n",newText:"ALPHA\n"},object!{oldText:"gamma\n",newText:"GAMMA\n"}]}),
            call("missing", "edit", object! {path:"missing.txt",edits:json::array![object!{oldText:"hello",newText:"world"}]}),
            call("readonly", "edit", object! {path:"readonly.txt",edits:json::array![object!{oldText:"hello",newText:"world"}]}),
        ],
        "edit",
    );
    let ends = tool_ends(&events);
    let basic = result(&ends, "basic");
    assert!(text(&basic.2).contains("Successfully replaced 1 block(s) in edit.txt."));
    assert!(
        basic.2["details"]["diff"]
            .as_str()
            .unwrap()
            .contains("testing")
    );
    assert!(
        basic.2["details"]["patch"]
            .as_str()
            .unwrap()
            .contains("-Hello, world!")
    );
    assert!(
        basic.2["details"]["patch"]
            .as_str()
            .unwrap()
            .contains("+Hello, testing!")
    );
    assert_eq!(
        fs::read_to_string(f.0.join("multi.txt")).unwrap(),
        "ALPHA\nbeta\nGAMMA\ndelta\n"
    );
    assert!(text(&result(&ends, "multi").2).contains("Successfully replaced 2 block(s)"));
    // Upstream echoes the path argument as given (relative stays relative).
    assert_eq!(
        text(&result(&ends, "missing").2),
        "Could not edit file: missing.txt. Error code: ENOENT."
    );
    assert!(result(&ends, "readonly").1);
    assert!(text(&result(&ends, "readonly").2).contains("Error code: EACCES."));
}

// Upstream: tools.test.ts fuzzy-matching and CRLF suites, plus
// edit-tool-legacy-input.test.ts prepareArguments cases.
#[test]
fn edit_fuzzy_crlf_and_legacy_cases_match_upstream() {
    let f = Fixture::new("edit-fuzzy");
    f.write("fuzzy.txt", "line one   \nline two  \nline three\n");
    f.write("quotes.txt", "console.log(\u{2018}hello\u{2019});\n");
    f.write("crlf.txt", "line one\r\nline two\r\nline three\r\n");
    f.write("bom.txt", "\u{feff}first\r\nsecond\r\nthird\r\n");
    f.write("legacy.txt", "before\n");
    f.write("partial.txt", "alpha\nbeta\ngamma\n");
    let events = f.run(
        vec![
            call("ws", "edit", object! {path:"fuzzy.txt",edits:json::array![object!{oldText:"line one\nline two\n",newText:"replaced\n"}]}),
            call("quotes", "edit", object! {path:"quotes.txt",edits:json::array![object!{oldText:"console.log('hello');",newText:"console.log('world');"}]}),
            call("crlf", "edit", object! {path:"crlf.txt",edits:json::array![object!{oldText:"line two\n",newText:"replaced line\n"}]}),
            call("bom", "edit", object! {path:"bom.txt",edits:json::array![object!{oldText:"second\n",newText:"REPLACED\n"}]}),
            call("legacy", "edit", object! {path:"legacy.txt",oldText:"before",newText:"after"}),
            call("overlap", "edit", object! {path:"partial.txt",edits:json::array![object!{oldText:"alpha\nbeta\n",newText:"x\n"},object!{oldText:"beta\ngamma\n",newText:"y\n"}]}),
            call("nopartial", "edit", object! {path:"partial.txt",edits:json::array![object!{oldText:"alpha\n",newText:"ALPHA\n"},object!{oldText:"missing\n",newText:"M\n"}]}),
        ],
        "edit",
    );
    let ends = tool_ends(&events);
    for id in ["ws", "quotes", "crlf", "bom", "legacy"] {
        assert!(
            !result(&ends, id).1,
            "{id} failed: {}",
            text(&result(&ends, id).2)
        );
    }
    assert_eq!(
        fs::read_to_string(f.0.join("fuzzy.txt")).unwrap(),
        "replaced\nline three\n"
    );
    assert!(
        fs::read_to_string(f.0.join("quotes.txt"))
            .unwrap()
            .contains("world")
    );
    assert_eq!(
        fs::read_to_string(f.0.join("crlf.txt")).unwrap(),
        "line one\r\nreplaced line\r\nline three\r\n"
    );
    assert_eq!(
        fs::read_to_string(f.0.join("bom.txt")).unwrap(),
        "\u{feff}first\r\nREPLACED\r\nthird\r\n"
    );
    assert_eq!(
        fs::read_to_string(f.0.join("legacy.txt")).unwrap(),
        "after\n"
    );
    assert!(result(&ends, "overlap").1);
    assert!(text(&result(&ends, "overlap").2).contains("overlap"));
    assert!(result(&ends, "nopartial").1);
    assert_eq!(
        fs::read_to_string(f.0.join("partial.txt")).unwrap(),
        "alpha\nbeta\ngamma\n"
    );
}

// Upstream: tools.test.ts "ls tool", "find tool" and "grep tool" cases.
#[test]
fn ls_find_grep_cases_match_upstream() {
    let f = Fixture::new("search");
    f.write(".hidden-file", "secret");
    fs::create_dir(f.0.join(".hidden-dir")).unwrap();
    f.write(".secret/hidden.txt", "hidden");
    f.write("visible.txt", "visible");
    f.write(".gitignore", "ignored.txt\n");
    f.write("ignored.txt", "ignored");
    f.write("kept.txt", "kept");
    f.write("example.txt", "first line\nmatch line\nlast line");
    f.write(
        "context.txt",
        "before\nmatch one\nafter\nmiddle\nmatch two\nafter two",
    );
    f.write("long.txt", format!("match {}\n", "y".repeat(600)));
    f.write("subdocs/a.txt", "hello\n");
    let events = f.run(
        vec![
            call("ls", "ls", object! {path:"."}),
            call("lsmissing", "ls", object! {path:"absent"}),
            call("find", "find", object! {pattern:"**/*.txt",path:"."}),
            call("findnomatch", "find", object! {pattern:"*.zzz"}),
            call("finderror", "find", object! {pattern:"["}),
            call(
                "grepfile",
                "grep",
                object! {pattern:"match",path:"example.txt"},
            ),
            call(
                "grepctx",
                "grep",
                object! {pattern:"match",path:"context.txt",limit:1,context:1},
            ),
            call(
                "greplong",
                "grep",
                object! {pattern:"match",path:"long.txt"},
            ),
            call(
                "grepnone",
                "grep",
                object! {pattern:"zzzznotfound",path:"subdocs"},
            ),
            call(
                "grepmissing",
                "grep",
                object! {pattern:"match",path:"absent"},
            ),
        ],
        "ls,find,grep",
    );
    let ends = tool_ends(&events);
    let ls = text(&result(&ends, "ls").2);
    assert!(
        ls.contains(".hidden-file") && ls.contains(".hidden-dir/"),
        "ls: {ls}"
    );
    assert!(text(&result(&ends, "lsmissing").2).contains("Path not found:"));
    let find = text(&result(&ends, "find").2);
    assert!(
        find.contains("visible.txt") && find.contains(".secret/hidden.txt"),
        "find: {find}"
    );
    assert!(
        find.contains("kept.txt") && !find.contains("ignored.txt"),
        "find: {find}"
    );
    assert_eq!(
        text(&result(&ends, "findnomatch").2),
        "No files found matching pattern"
    );
    assert!(
        result(&ends, "finderror").1,
        "find error: {}",
        text(&result(&ends, "finderror").2)
    );
    assert!(text(&result(&ends, "grepfile").2).contains("example.txt:2: match line"));
    let ctx = text(&result(&ends, "grepctx").2);
    assert!(ctx.contains("context.txt-1- before"), "ctx: {ctx}");
    assert!(ctx.contains("context.txt:2: match one"), "ctx: {ctx}");
    assert!(
        ctx.contains("[1 matches limit reached. Use limit=2 for more, or refine pattern]"),
        "ctx: {ctx}"
    );
    assert!(!ctx.contains("match two"), "ctx: {ctx}");
    assert!(text(&result(&ends, "greplong").2).contains("... [truncated]"));
    assert_eq!(text(&result(&ends, "grepnone").2), "No matches found");
    assert!(text(&result(&ends, "grepmissing").2).contains("Path not found:"));
}

// Symlink behaviour across the tools (Pi resolves reads/writes through
// links; broken links report ENOENT; loops report ELOOP like Node).
#[test]
fn symlink_cases_match_upstream() {
    let f = Fixture::new("symlink");
    f.write("real.txt", "symlink target\n");
    std::os::unix::fs::symlink("real.txt", f.0.join("link.txt")).unwrap();
    std::os::unix::fs::symlink("absent-target.txt", f.0.join("broken.txt")).unwrap();
    std::os::unix::fs::symlink("loop.txt", f.0.join("loop.txt")).unwrap();
    fs::create_dir(f.0.join("realdir")).unwrap();
    f.write("realdir/inner.txt", "inner");
    std::os::unix::fs::symlink("realdir", f.0.join("dirlink")).unwrap();
    let events = f.run(
        vec![
            call("readlink", "read", object! {path:"link.txt"}),
            call("readbroken", "read", object! {path:"broken.txt"}),
            call("readloop", "read", object! {path:"loop.txt"}),
            call("lslink", "ls", object! {path:"dirlink"}),
        ],
        "read,ls",
    );
    let ends = tool_ends(&events);
    assert_eq!(text(&result(&ends, "readlink").2), "symlink target\n");
    assert!(result(&ends, "readbroken").1);
    assert!(
        text(&result(&ends, "readbroken").2).contains("ENOENT"),
        "broken: {}",
        text(&result(&ends, "readbroken").2)
    );
    assert!(result(&ends, "readloop").1);
    assert!(
        text(&result(&ends, "readloop").2).contains("ELOOP"),
        "loop: {}",
        text(&result(&ends, "readloop").2)
    );
    assert!(text(&result(&ends, "lslink").2).contains("inner.txt"));

    // Writing through a link modifies the target and keeps the link.
    let g = Fixture::new("symlink-write");
    g.write("real.txt", "symlink target\n");
    std::os::unix::fs::symlink("real.txt", g.0.join("link.txt")).unwrap();
    let events = g.run(
        vec![call(
            "writelink",
            "write",
            object! {path:"link.txt",content:"via link\n"},
        )],
        "write",
    );
    let write_ends = tool_ends(&events);
    assert!(!result(&write_ends, "writelink").1);
    assert_eq!(
        fs::read_to_string(g.0.join("real.txt")).unwrap(),
        "via link\n"
    );
    assert!(
        g.0.join("link.txt")
            .symlink_metadata()
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

// Large-output limits: ls entry cap, grep match cap, read byte cap.
#[test]
fn large_output_limits_match_upstream() {
    let f = Fixture::new("large");
    for i in 0..600 {
        f.write(&format!("many/f{i:03}.txt"), "x");
    }
    f.write(
        "matches.txt",
        (1..=150)
            .map(|i| format!("match {i}"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    f.write(
        "bytes.txt",
        (1..=500)
            .map(|i| format!("Line {i}: {}", "x".repeat(200)))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    let events = f.run(
        vec![
            call("ls", "ls", object! {path:"many"}),
            call("grep", "grep", object! {pattern:"match",path:"matches.txt"}),
            call("read", "read", object! {path:"bytes.txt"}),
        ],
        "ls,grep,read",
    );
    let ends = tool_ends(&events);
    let ls = result(&ends, "ls");
    assert!(
        text(&ls.2).contains("[500 entries limit reached. Use limit=1000 for more]"),
        "ls: {}",
        text(&ls.2)
    );
    assert_eq!(ls.2["details"]["entryLimitReached"], 500);
    let grep = result(&ends, "grep");
    assert!(
        text(&grep.2)
            .contains("[100 matches limit reached. Use limit=200 for more, or refine pattern]"),
        "grep: {}",
        text(&grep.2)
    );
    assert_eq!(grep.2["details"]["matchLimitReached"], 100);
    let read = result(&ends, "read");
    assert!(
        text(&read.2).contains("(50.0KB limit)"),
        "read: {}",
        text(&read.2)
    );
    assert_eq!(read.2["details"]["truncation"]["truncatedBy"], "bytes");
}

// A write that fails part way (here: the real file-size limit of the process) must not leave a
// mix of old and new content.
#[test]
fn failed_overwrite_leaves_the_file_unchanged() {
    let f = Fixture::new("fsize");
    let small = "a".repeat(3000);
    let large = "c".repeat(12000);
    f.write("grow-edit.txt", format!("{small}\nend\n"));
    f.write("grow-write.txt", &small);
    f.write("over-write.txt", &large);
    f.write("over-edit.txt", format!("head\n{large}\n"));
    let events = f.run_limited(
        vec![
            call("grow-edit", "edit", object! {path:"grow-edit.txt",edits:json::array![object!{oldText:"end",newText:"b".repeat(20000)}]}),
            call("grow-write", "write", object! {path:"grow-write.txt",content:"b".repeat(20000)}),
            // These stay within the old length, so space can be reserved and the write itself fails.
            call("over-write", "write", object! {path:"over-write.txt",content:"b".repeat(11000)}),
            call("over-edit", "edit", object! {path:"over-edit.txt",edits:json::array![object!{oldText:"head",newText:"HEAD"}]}),
        ],
        "edit,write",
    );
    let ends = tool_ends(&events);
    for id in ["grow-edit", "grow-write", "over-write", "over-edit"] {
        assert!(result(&ends, id).1, "{id} should fail: {}", text(&result(&ends, id).2));
    }
    let now = |name: &str| fs::read_to_string(f.0.join(name)).unwrap();
    assert!(now("grow-edit.txt") == format!("{small}\nend\n"), "grow-edit");
    assert!(now("grow-write.txt") == small, "grow-write");
    assert!(now("over-write.txt") == large, "over-write");
    assert!(now("over-edit.txt") == format!("head\n{large}\n"), "over-edit");
}
