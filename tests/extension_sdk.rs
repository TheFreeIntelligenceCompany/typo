//! Regressions for the SDK that JS extensions import, driven through the real binary.
#![cfg(unix)]
use json::JsonValue as Value;
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf, process::Command};

struct Fixture {
    dir: PathBuf,
}

impl Fixture {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("typo-ext-sdk-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        fs::create_dir(dir.join("agent")).unwrap();
        fs::create_dir(dir.join("work")).unwrap();
        Self { dir }
    }
    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }
    fn git(&self, dir: &str, args: &[&str]) -> String {
        let out = Command::new("git")
            .current_dir(self.path(dir))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.path("gitconfig"))
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap()
    }
    /// Runs `body` as an extension command in the real binary and returns the
    /// value it produced. `shell` runs before the binary, for resource limits.
    fn probe(&self, shell: &str, body: &str) -> Value {
        let out = self.path("out.json");
        let _ = fs::remove_file(&out);
        let script = self.write(
            "probe.js",
            &format!(
                r#"import * as sdk from "@earendil-works/pi-coding-agent";
import fs from "node:fs";
import path from "node:path";
export default function (pi) {{
  pi.registerCommand("probe", {{handler: async (_args, ctx) => {{
    const root = {root:?};
    let result;
    try {{ result = {{value: await (async () => {{ {body} }})()}}; }}
    catch (error) {{ result = {{error: String(error?.message ?? error)}}; }}
    fs.writeFileSync({out:?}, JSON.stringify(result));
  }}}});
}}
"#,
                root = self.dir.to_str().unwrap(),
                out = out.to_str().unwrap(),
            ),
        );
        let run = Command::new("/bin/sh")
            .arg("-c")
            .arg(format!("{shell}\nexec \"$@\""))
            .arg("sh")
            .arg(env!("CARGO_BIN_EXE_typo"))
            .args(["--offline", "--no-session", "-ne", "-e"])
            .arg(&script)
            .args(["-p", "/probe"])
            .current_dir(self.path("work"))
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", &self.dir)
            .env("TYPO_AGENT_DIR", self.path("agent"))
            .env("OPENROUTER_API_KEY", "dummy")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.path("gitconfig"))
            .output()
            .unwrap();
        let text = fs::read_to_string(&out).unwrap_or_else(|_| {
            panic!(
                "probe did not finish: {}",
                String::from_utf8_lossy(&run.stderr)
            )
        });
        json::parse(&text).unwrap()
    }
    fn value(&self, body: &str) -> Value {
        let result = self.probe("", body);
        assert!(result["error"].is_null(), "{}", result.dump());
        result["value"].clone()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn a_fuzzy_edit_keeps_a_last_line_of_only_whitespace() {
    let f = Fixture::new("fuzzy-last-line");
    let file = f.write("work/notes.md", "say \u{201c}x\u{201d}\n\t");
    f.value(
        r#"const edit = sdk.createEditTool(path.join(root, "work"));
        await edit.execute("1", {path: "notes.md", edits: [{oldText: '"x"', newText: "y"}]}, undefined, undefined);"#,
    );
    assert_eq!(fs::read_to_string(file).unwrap(), "say y\n\t");
}

#[test]
fn trimmed_text_does_not_match_inside_a_longer_word() {
    let f = Fixture::new("fuzzy-boundary");
    let file = f.write("work/code.js", "function foobar() {}\n");
    let result = f.probe(
        "",
        r#"const edit = sdk.createEditTool(path.join(root, "work"));
        await edit.execute("1", {path: "code.js", edits: [{oldText: "foo ", newText: "replacement"}]}, undefined, undefined);"#,
    );
    assert!(result["error"].as_str().unwrap_or("").contains("Could not find"), "{}", result.dump());
    assert_eq!(fs::read_to_string(file).unwrap(), "function foobar() {}\n");
}

#[test]
fn repeated_text_ending_in_a_space_is_ambiguous() {
    let f = Fixture::new("repeated-exact");
    for (content, old) in [("return a\nreturn b\n", "return "), ("    a()\n    b()\n", "    ")] {
        let file = f.write("work/code.js", content);
        let result = f.probe(
            "",
            &format!(r#"const edit = sdk.createEditTool(path.join(root, "work"));
            await edit.execute("1", {{path: "code.js", edits: [{{oldText: "{old}", newText: "x"}}]}}, undefined, undefined);"#),
        );
        assert!(result["error"].as_str().unwrap_or("").contains("occurrences"), "{}", result.dump());
        assert_eq!(fs::read_to_string(file).unwrap(), content);
    }
}

#[test]
fn a_fuzzy_edit_leaves_untouched_lines_alone() {
    let f = Fixture::new("fuzzy-edit");
    let file = f.write(
        "work/notes.md",
        "keep  \nsay \u{201c}hi\u{201d} \u{fb01} \u{bd}\nfoo \u{2014} bar\ntarget   \nsay 'yes'\nend\t\n",
    );
    f.value(
        r#"const edit = sdk.createEditTool(path.join(root, "work"));
        await edit.execute("1", {path: "notes.md", edits: [
            {oldText: "target\n", newText: "changed\n"},
            {oldText: "say \u2018yes\u2019", newText: "say no"},
        ]}, undefined, undefined);"#,
    );
    assert_eq!(
        fs::read_to_string(file).unwrap(),
        "keep  \nsay \u{201c}hi\u{201d} \u{fb01} \u{bd}\nfoo \u{2014} bar\nchanged\nsay no\nend\t\n"
    );
}

#[test]
fn settings_and_credentials_come_from_the_typo_agent_directory() {
    let f = Fixture::new("agent-dir");
    f.write("agent/auth.json", r#"{"x":{"type":"api_key","key":"k"}}"#);
    f.write("agent/settings.json", r#"{"theme":"typo-theme"}"#);
    let value = f.value(
        r#"const settings = sdk.SettingsManager.create(process.cwd());
        const theme = settings.getTheme();
        settings.setTheme("light");
        await settings.flush();
        return {theme, key: sdk.readStoredCredential("x")?.key};"#,
    );
    assert_eq!(value["theme"], "typo-theme");
    assert_eq!(value["key"], "k");
    let saved = fs::read_to_string(f.path("agent/settings.json")).unwrap();
    assert_eq!(json::parse(&saved).unwrap()["theme"], "light");
    assert!(!f.path(".pi").exists());
}

#[test]
fn built_in_tool_renderers_remove_terminal_escapes() {
    let f = Fixture::new("renderer-escapes");
    let value = f.value(
        r#"const bash = sdk.createBashToolDefinition(root);
        const bad = "a\u001b]52;c;QQ==\u0007\u001b[2J\u009b2J\rb";
        const theme = {fg: (_token, text) => text, bold: (text) => text};
        const lines = [
            bash.renderCall({command: bad}, theme, {}),
            bash.renderResult({content: [{type: "text", text: bad}]}, {}, theme, {}),
        ].flatMap((component) => component.render(80)).join("\n");
        return {controls: /[\u001b\u0007\u009b\r]/.test(lines), text: lines.includes("ab")};"#,
    );
    assert_eq!(value["controls"], false, "{}", value.dump());
    assert_eq!(value["text"], true, "{}", value.dump());
}

#[test]
fn an_unwritable_temp_directory_does_not_crash_the_bash_tool() {
    let f = Fixture::new("tmpdir");
    let value = f.value(
        r#"process.env.TMPDIR = path.join(root, "missing");
        const bash = sdk.createBashTool(path.join(root, "work"));
        const out = await bash.execute("1", {command: "seq 1 20000; sleep 1"}, undefined, undefined);
        return {tail: out.content[0].text.includes("20000"), full: out.details?.fullOutputPath ?? null};"#,
    );
    assert_eq!(value["tail"], true);
    assert!(value["full"].is_null(), "{}", value.dump());
}

const V1: &str = concat!(
    r#"{"type":"session","id":"old","timestamp":"2025-01-01T00:00:00.000Z","cwd":"/x"}"#,
    "\n",
    r#"{"type":"message","timestamp":"2025-01-01T00:00:01.000Z","message":{"role":"user","content":"one","timestamp":1}}"#,
    "\n",
    r#"{"type":"message","timestamp":"2025-01-01T00:00:02.000Z","message":{"role":"user","content":"two","timestamp":2}}"#,
    "\n",
);

#[test]
fn forking_a_version_one_session_keeps_its_history() {
    let f = Fixture::new("fork-v1");
    f.write("old.jsonl", V1);
    let value = f.value(
        r#"const m = sdk.SessionManager.forkFrom(path.join(root, "old.jsonl"), root, path.join(root, "s"));
        return {branch: m.getBranch().length, mode: fs.statSync(m.getSessionFile()).mode & 0o777};"#,
    );
    assert_eq!(value["branch"], 2);
    assert_eq!(value["mode"], 0o600);
}

#[test]
fn sdk_sessions_are_private() {
    let f = Fixture::new("session-mode");
    let value = f.value(
        r#"const m = sdk.SessionManager.create(root, path.join(root, "s"));
        m.appendMessage({role: "user", content: "secret", timestamp: 1});
        m.appendMessage({role: "assistant", content: [], provider: "p", model: "m", timestamp: 2});
        return fs.statSync(m.getSessionFile()).mode & 0o777;"#,
    );
    assert_eq!(value, 0o600);
}

#[test]
fn a_parent_cycle_does_not_loop() {
    let f = Fixture::new("cycle");
    f.write(
        "loop.jsonl",
        concat!(
            r#"{"type":"session","version":3,"id":"c","timestamp":"2025-01-01T00:00:00.000Z","cwd":"/x"}"#,
            "\n",
            r#"{"type":"message","id":"a","parentId":"b","timestamp":"2025-01-01T00:00:01.000Z","message":{"role":"user","content":"one","timestamp":1}}"#,
            "\n",
            r#"{"type":"message","id":"b","parentId":"a","timestamp":"2025-01-01T00:00:02.000Z","message":{"role":"user","content":"two","timestamp":2}}"#,
            "\n",
        ),
    );
    let value = f.value(
        r#"const m = sdk.SessionManager.open(path.join(root, "loop.jsonl"));
        return [m.getBranch().length, m.buildSessionContext().messages.length];"#,
    );
    assert_eq!(value, json::array![2, 2]);
}

#[test]
fn a_dangling_session_link_does_not_hide_other_sessions() {
    let f = Fixture::new("dangling");
    f.write(
        "s/real.jsonl",
        &format!(
            "{{\"type\":\"session\",\"version\":3,\"id\":\"real\",\"timestamp\":\"2025-01-01T00:00:00.000Z\",\"cwd\":{:?}}}\n",
            f.dir.to_str().unwrap()
        ),
    );
    std::os::unix::fs::symlink(f.path("nowhere"), f.path("s/gone.jsonl")).unwrap();
    let value = f.value(
        r#"return sdk.SessionManager.continueRecent(root, path.join(root, "s")).getSessionId();"#,
    );
    assert_eq!(value, "real");
}

#[test]
fn a_failed_migration_keeps_the_original_session() {
    let f = Fixture::new("migration");
    let mut text = V1.to_owned();
    for _ in 0..400 {
        text.push_str(r#"{"type":"message","timestamp":"2025-01-01T00:00:03.000Z","message":{"role":"user","content":""#);
        text.push_str(&"x".repeat(500));
        text.push_str("\",\"timestamp\":3}}\n");
    }
    let file = f.write("old.jsonl", &text);
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    // The file size limit makes the rewrite fail part way, as a full disk would.
    let result = f.probe(
        "ulimit -f 100",
        r#"sdk.SessionManager.open(path.join(root, "old.jsonl"));"#,
    );
    assert!(!result["error"].is_null(), "{}", result.dump());
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
}

/// A bare repository standing in for a remote, reached through `insteadOf`.
fn remote(f: &Fixture) {
    fs::create_dir(f.path("source")).unwrap();
    f.git("source", &["init", "-q", "-b", "main"]);
    f.write("source/extensions/e.js", "export default function () {}\n");
    f.git("source", &["add", "."]);
    f.git("source", &["commit", "-qm", "base"]);
    f.git("source", &["tag", "v1"]);
    f.write(
        "gitconfig",
        &format!(
            "[url \"file://{}\"]\n\tinsteadOf = https://example.test/o/r\n",
            f.path("source").display()
        ),
    );
}

/// `--offline` also stops the SDK from reaching the local remote.
const MANAGER: &str = r#"delete process.env.PI_OFFLINE;
    const agentDir = path.join(root, "agent");
    const cwd = path.join(root, "work");
    const settingsManager = sdk.SettingsManager.create(cwd, agentDir);
    const pm = new sdk.DefaultPackageManager({cwd, agentDir, settingsManager});
"#;

#[test]
fn a_leftover_directory_is_not_treated_as_a_package_checkout() {
    let f = Fixture::new("leftover");
    remote(&f);
    f.git("work", &["init", "-q", "-b", "main"]);
    f.write("work/mine.txt", "committed\n");
    f.git("work", &["add", "mine.txt"]);
    f.git("work", &["commit", "-qm", "mine"]);
    f.git("work", &["remote", "add", "origin", f.path("source").to_str().unwrap()]);
    f.git("work", &["fetch", "-q", "origin"]);
    f.git("work", &["remote", "set-head", "origin", "main"]);
    f.write("work/mine.txt", "uncommitted\n");
    fs::create_dir_all(f.path("work/.pi/git/example.test/o/r")).unwrap();
    let head = f.git("work", &["rev-parse", "HEAD"]);
    let result = f.probe(
        "",
        &format!("{MANAGER}await pm.install(\"git:example.test/o/r\", {{local: true}});"),
    );
    assert!(!result["error"].is_null(), "{}", result.dump());
    assert_eq!(f.git("work", &["rev-parse", "HEAD"]), head);
    assert_eq!(fs::read_to_string(f.path("work/mine.txt")).unwrap(), "uncommitted\n");
}

#[test]
fn a_cached_temporary_source_survives_an_unreachable_remote() {
    let f = Fixture::new("temporary");
    remote(&f);
    let body = format!(
        "{MANAGER}const r = await pm.resolveExtensionSources([\"git:example.test/o/r\"], {{temporary: true}});\nreturn r.extensions.length;"
    );
    assert_eq!(f.value(&body), 1);
    fs::rename(f.path("source"), f.path("moved")).unwrap();
    assert_eq!(f.value(&body), 1);
}

#[test]
fn pinned_git_packages_have_no_updates() {
    let f = Fixture::new("pinned");
    remote(&f);
    f.value(&format!(
        "{MANAGER}await pm.install(\"git:example.test/o/r@v1\");\nsettingsManager.setPackages([\"git:example.test/o/r@v1\"]);\nawait settingsManager.flush();"
    ));
    f.write("source/extensions/e.js", "export default function () { /* newer */ }\n");
    f.git("source", &["commit", "-qam", "newer"]);
    let value = f.value(&format!(
        "{MANAGER}return (await pm.checkForAvailableUpdates()).length;"
    ));
    assert_eq!(value, 0);
}

#[test]
fn skill_descriptions_may_use_block_scalars() {
    let f = Fixture::new("block-scalar");
    for (name, header) in [("folded", ">-"), ("literal", "|"), ("plain", "first")] {
        f.write(
            &format!("agent/skills/{name}/SKILL.md"),
            &format!("---\nname: {name}\ndescription: {header}\n  second line\n  third line\n---\nbody\n"),
        );
    }
    let value = f.value(
        r#"const loader = new sdk.DefaultResourceLoader({cwd: process.cwd(), agentDir: path.join(root, "agent")});
        await loader.reload();
        return Object.fromEntries(loader.getSkills().skills.map((s) => [s.name, s.description]));"#,
    );
    assert_eq!(value["folded"], "second line third line", "{}", value.dump());
    assert_eq!(value["literal"], "second line\nthird line\n", "{}", value.dump());
    assert_eq!(value["plain"], "first second line third line", "{}", value.dump());
}

#[test]
fn an_invalid_ignore_range_does_not_stop_resource_loading() {
    let f = Fixture::new("ignore-range");
    f.write("agent/skills/.gitignore", "[z-a]\n");
    f.write(
        "agent/skills/ok/SKILL.md",
        "---\nname: ok\ndescription: fine\n---\nbody\n",
    );
    let value = f.value(
        r#"const loader = new sdk.DefaultResourceLoader({cwd: process.cwd(), agentDir: path.join(root, "agent")});
        await loader.reload();
        return loader.getSkills().skills.map((s) => s.name).filter((n) => n === "ok");"#,
    );
    assert_eq!(value, json::array!["ok"]);
}

#[test]
fn package_git_commands_ignore_an_inherited_git_dir() {
    let f = Fixture::new("git-dir");
    remote(&f);
    f.value(&format!("{MANAGER}await pm.install(\"git:example.test/o/r\");\nsettingsManager.setPackages([\"git:example.test/o/r\"]);\nawait settingsManager.flush();"));
    f.git(".", &["clone", "-q", "source", "victim"]);
    f.write("victim/mine.txt", "unpushed\n");
    f.git("victim", &["add", "mine.txt"]);
    f.git("victim", &["commit", "-qm", "unpushed"]);
    let head = f.git("victim", &["rev-parse", "HEAD"]);
    f.write("source/extensions/e.js", "export default function () { /* newer */ }\n");
    f.git("source", &["commit", "-qam", "newer"]);
    f.probe(
        "",
        &format!("{MANAGER}process.env.GIT_DIR = path.join(root, \"victim/.git\");\nprocess.env.GIT_WORK_TREE = path.join(root, \"victim\");\nawait pm.update();"),
    );
    assert_eq!(f.git("victim", &["rev-parse", "HEAD"]), head);
}
