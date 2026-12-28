//! An extension that never finishes loading, or ends the host, is named and leaves nothing behind.
#![cfg(unix)]

use std::{
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

fn typo(root: &Path, source: &str) -> Command {
    let extension = root.join("stuck.ts");
    std::fs::write(&extension, source).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_typo"));
    command
        .args(["--offline", "--no-session", "-e"])
        .arg(extension)
        .args(["-p", "hi"])
        .current_dir(root)
        .env("HOME", root)
        .env("PI_CODING_AGENT_DIR", root.join("agent"))
        .stdin(Stdio::null());
    command
}

fn folder(name: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("typo-load-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    root
}

fn alive(pid: &str) -> bool {
    Command::new("kill").args(["-0", pid]).stderr(Stdio::null()).status().unwrap().success()
}

/// An endless loop that first records the host's process id.
const LOOP: &str = r#"import { writeFileSync } from "node:fs";
export default () => { writeFileSync("host.pid", String(process.pid)); for (;;) {} };
"#;

fn host_pid(root: &Path) -> String {
    let started = Instant::now();
    loop {
        if let Some(pid) = std::fs::read_to_string(root.join("host.pid")).ok().filter(|pid| !pid.is_empty()) {
            return pid;
        }
        assert!(started.elapsed() < Duration::from_secs(60), "the extension never loaded");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn gone(pid: &str) {
    let started = Instant::now();
    while alive(pid) {
        assert!(started.elapsed() < Duration::from_secs(10), "node {pid} stayed behind");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn a_typeless_package_json_above_an_extension_is_not_warned_about() {
    let root = folder("typeless");
    std::fs::write(root.join("package.json"), "{}").unwrap();
    let output = typo(&root, "export default () => {};\n").output().unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(!said.contains("MODULE_TYPELESS_PACKAGE_JSON"), "{said}");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn an_extension_that_never_loads_is_named_and_killed() {
    let root = folder("loop");
    let output = typo(&root, LOOP).output().unwrap();
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(!output.status.success(), "{said}");
    assert!(said.contains("stuck.ts") && said.contains("did not finish loading in 30 seconds"), "{said}");
    gone(&host_pid(&root));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_signal_to_typo_during_loading_ends_the_host() {
    for signal in ["-TERM", "-INT", "-HUP"] {
        let root = folder(&format!("signal{signal}"));
        let mut child = typo(&root, LOOP).stderr(Stdio::null()).spawn().unwrap();
        let pid = host_pid(&root);
        assert!(Command::new("kill").args([signal, &child.id().to_string()]).status().unwrap().success());
        child.wait().unwrap();
        gone(&pid);
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn an_extension_that_exits_while_loading_is_named() {
    let root = folder("exit");
    let output = typo(&root, "export default () => { process.exit(3); };\n").output().unwrap();
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(said.contains("Extension host exited while loading") && said.contains("stuck.ts"), "{said}");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_missing_node_is_said_in_words() {
    let root = folder("nonode");
    let output = typo(&root, "export default () => {};\n").env("PATH", &root).output().unwrap();
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(said.contains("Extensions need Node.js"), "{said}");
    std::fs::remove_dir_all(root).unwrap();
}
