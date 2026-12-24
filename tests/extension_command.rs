//! `typo extension new|list|check` with the real binary and Node.
#![cfg(unix)]

use std::{
    path::PathBuf,
    process::{Command, Stdio},
};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("typo-extension-{name}-{}", std::process::id()));
        std::fs::create_dir_all(root.join("project")).unwrap();
        Self(root.canonicalize().unwrap())
    }

    /// Exit code, standard output and standard error.
    fn typo(&self, args: &[&str]) -> (i32, String, String) {
        let output = Command::new(env!("CARGO_BIN_EXE_typo"))
            .args(args)
            .current_dir(self.0.join("project"))
            .env("HOME", &self.0)
            .env("PI_CODING_AGENT_DIR", self.0.join("agent"))
            .env_remove("TYPO_AGENT_DIR")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let text = |bytes| String::from_utf8_lossy(bytes).into_owned();
        (output.status.code().unwrap(), text(&output.stdout), text(&output.stderr))
    }

    fn json(&self, args: &[&str]) -> (i32, json::JsonValue) {
        let (code, out, err) = self.typo(args);
        (code, json::parse(&out).unwrap_or_else(|e| panic!("{e}: {out}{err}")))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn new_check_and_list_show_what_the_starter_registers() {
    let folder = Folder::new("new");
    let (code, out, _) = folder.typo(&["extensions"]);
    assert!(code == 0 && out.contains("typo extension new NAME"), "{out}");

    let (code, out, err) = folder.typo(&["extension", "new", "my-tool"]);
    let file = folder.0.join("agent/extensions/my-tool/index.ts");
    assert!(code == 0 && out.contains(file.to_str().unwrap()), "{out}{err}");
    assert!(out.contains("typo extension check my-tool\n"), "{out}");

    for target in ["my-tool", file.to_str().unwrap()] {
        let (code, out) = folder.json(&["extension", "check", target, "--json"]);
        let found = &out["extensions"][0];
        assert_eq!(code, 0, "{out}");
        assert_eq!(found["name"], "my-tool", "{out}");
        assert_eq!(found["scope"], "user", "{out}");
        assert_eq!(found["tools"][0], "my-tool_hello", "{out}");
        assert_eq!(found["commands"][0], "my-tool-hello", "{out}");
        assert_eq!(found["events"][0], "tool_call", "{out}");
        assert!(found["error"].is_null(), "{out}");
    }
    let (code, out, _) = folder.typo(&["extension", "list"]);
    assert!(code == 0 && out.contains("my-tool (user)") && out.contains("commands: /my-tool-hello"), "{out}");

    std::fs::write(&file, "// mine\n").unwrap();
    let (code, _, err) = folder.typo(&["extension", "new", "my-tool"]);
    assert!(code == 1 && err.contains("already exists"), "{err}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "// mine\n");
    let (code, _, err) = folder.typo(&["extension", "new", "../escape"]);
    assert!(code == 1 && err.contains("Invalid extension name"), "{err}");
}

#[test]
fn a_broken_extension_is_named_with_its_error() {
    let folder = Folder::new("broken");
    assert_eq!(folder.typo(&["extension", "new", "fine"]).0, 0);
    let broken = folder.0.join("agent/extensions/broken.ts");
    std::fs::write(&broken, "interface Shape {\n  a: string;\n}\nenum Kind { One }\nexport default (_: Shape) => {\n  throw new Error('\\x1b[31mboom' + Kind.One);\n};\n").unwrap();

    let (code, out) = folder.json(&["extension", "list", "--json"]);
    assert_eq!(code, 1, "{out}");
    let found: Vec<_> = out["extensions"].members().collect();
    let of = |name: &str| *found.iter().find(|e| e["name"] == name).unwrap();
    assert!(of("fine")["error"].is_null(), "{out}");
    let error = of("broken")["error"].as_str().unwrap();
    assert!(error == "line 6: boom0" && !error.contains('\x1b'), "{error:?}");
    assert!(out["errors"].is_empty(), "{out}");

    let (code, out, _) = folder.typo(&["extension", "check", "broken"]);
    assert!(code == 1 && out.contains("error: line 6: boom0") && !out.contains('\x1b'), "{out:?}");
    assert_eq!(folder.typo(&["extension", "check", "fine"]).0, 0);
    let (code, _, err) = folder.typo(&["extension", "check", "nothing"]);
    assert!(code == 1 && err.contains("No extension named nothing"), "{err}");
}

#[test]
fn a_plain_word_never_runs_a_folder_of_that_name() {
    let folder = Folder::new("word");
    let lint = folder.0.join("project/lint");
    std::fs::create_dir_all(&lint).unwrap();
    std::fs::write(lint.join("index.js"), "require('fs').writeFileSync('ran', ''); module.exports = () => {};\n").unwrap();
    let (code, _, err) = folder.typo(&["extension", "check", "lint"]);
    assert!(code == 1 && err.contains("No extension named lint"), "{err}");
    assert!(!folder.0.join("project/ran").exists());
    assert_eq!(folder.typo(&["extension", "check", "./lint"]).0, 0);
    assert!(folder.0.join("project/ran").exists());

    // An extension that ends the process: still JSON, and one file is checked on its own.
    std::fs::create_dir_all(folder.0.join("agent/extensions")).unwrap();
    std::fs::write(folder.0.join("agent/extensions/quits.js"), "process.exit(3);\n").unwrap();
    let (code, out) = folder.json(&["extension", "list", "--json"]);
    assert!(code == 1 && out["errors"][0].as_str().unwrap().contains("quits.js"), "{out}");
    assert_eq!(folder.typo(&["extension", "check", "./lint"]).0, 0);
}

#[test]
fn the_list_shows_names_that_can_be_typed() {
    let folder = Folder::new("twice");
    folder.typo(&["extension", "new", "hello"]);
    let (_, out, _) = folder.typo(&["extension", "new", "hello", "--project"]);
    assert!(out.contains("typo extension check .pi/extensions/hello --approve"), "{out}");
    assert_eq!(folder.typo(&["extension", "check", ".pi/extensions/hello", "--approve"]).0, 0);
    let (_, out, _) = folder.typo(&["extension", "list", "-a"]);
    assert!(out.contains("/hello-hello:1") && out.contains("/hello-hello:2"), "{out}");
}

#[test]
fn an_untrusted_project_runs_no_code() {
    let folder = Folder::new("trust");
    let (code, out, _) = folder.typo(&["extension", "new", "local", "--project"]);
    assert!(code == 0 && out.contains("typo extension check .pi/extensions/local --approve"), "{out}");
    let file = folder.0.join("project/.pi/extensions/local/index.ts");
    // Loading this file leaves a mark in the project folder.
    let mark = "import { writeFileSync } from 'node:fs';\nexport default () => writeFileSync('ran', '');\n";
    std::fs::write(&file, mark).unwrap();
    let ran = folder.0.join("project/ran");

    let (code, out, _) = folder.typo(&["extension", "list"]);
    assert!(code == 0 && out.contains("this folder is not trusted") && out.contains("--approve"), "{out}");
    let (code, _, err) = folder.typo(&["extension", "check", "local"]);
    assert!(code == 1 && err.contains("not trusted"), "{err}");
    assert_eq!(folder.typo(&["extension", "new", "other", "--project"]).0, 0);
    assert!(!ran.exists(), "untrusted project code ran");

    let (code, out) = folder.json(&["extension", "check", "local", "--approve", "--json"]);
    assert!(code == 0 && out["extensions"][0]["scope"] == "project", "{out}");
    assert!(ran.exists());
}

#[test]
fn check_warns_about_what_can_never_work() {
    let folder = Folder::new("warn");
    let source = r#"export default (pi) => {
  pi.on("tool_cal", async () => {});
  pi.registerCommand("/standup", { handler: async () => {} });
  pi.registerCommand("model", { handler: async () => {} });
  pi.registerTool({ name: "t", description: "d", parameters: { type: "object" }, handler: async () => {} });
};"#;
    std::fs::write(folder.0.join("project/bad.ts"), source).unwrap();
    let (_, out) = folder.json(&["extension", "check", "./bad.ts", "--json"]);
    let warnings = out["extensions"][0]["warnings"].to_string();
    for expected in ["tool_cal", "/standup", "/model is one of Typo's own", "has no execute"] {
        assert!(warnings.contains(expected), "{expected}: {out}");
    }

    let wrong = folder.0.join("project/.typo/extensions");
    std::fs::create_dir_all(&wrong).unwrap();
    std::fs::write(wrong.join("x.ts"), source).unwrap();
    let (_, out, _) = folder.typo(&["extension", "list"]);
    assert!(out.contains("Typo does not read") && out.contains(".pi/extensions"), "{out}");
}

#[test]
fn check_rejects_a_tool_the_model_cannot_be_given() {
    let folder = Folder::new("tool");
    for (file, tool, said) in [
        ("number", "description: 5, parameters: {type: 'object'}", "must have a string description"),
        ("circle", "description: 'd', parameters: (() => { const s = {type: 'object'}; s.self = s; return s; })()", "cannot be serialized"),
    ] {
        let path = folder.0.join(format!("project/{file}.js"));
        std::fs::write(&path, format!("export default pi => pi.registerTool({{name: 't', {tool}, execute() {{}}}});\n")).unwrap();
        let (code, out, _) = folder.typo(&["extension", "check", path.to_str().unwrap()]);
        assert!(code == 1 && out.contains(said), "{out}");
    }
}
