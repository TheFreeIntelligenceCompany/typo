//! Command-line mistakes that used to reach the model or damage a file.

use std::{
    path::Path,
    process::{Command, Output, Stdio},
};

fn folder(name: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("typo-fuzz-{name}-{}", std::process::id()));
    std::fs::create_dir_all(root.join("agent/automation")).unwrap();
    root
}

fn typo(root: &Path, args: &[&str]) -> (Output, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_typo"))
        .args(args)
        .current_dir(root)
        .env("HOME", root)
        .env("PI_CODING_AGENT_DIR", root.join("agent"))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    (output, said)
}

#[test]
fn a_subcommand_after_a_flag_is_not_sent_to_the_model() {
    let root = folder("order");
    for words in [["cron", "list"], ["trigger", "add"], ["mcp", "list"], ["secret", "set"], ["auth", "check"]] {
        let (output, said) = typo(&root, &["--offline", words[0], words[1]]);
        assert!(!output.status.success() && said.contains("put it first"), "{words:?} {said}");
    }
    // Words that are not a command stay a prompt, which here fails for lack of a model.
    let (_, said) = typo(&root, &["--offline", "list", "the", "files"]);
    assert!(!said.contains("put it first"), "{said}");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_stored_file_of_another_shape_is_left_alone() {
    let root = folder("shape");
    for (file, args) in [
        ("agent/automation/jobs.json", &["cron", "add", "1h", "hello"][..]),
        ("agent/triggers.json", &["trigger", "add", "one", "hello"][..]),
    ] {
        for content in [r#"["mine"]"#, r#"{"mine":1}"#, r#"{"jobs":"mine","triggers":"mine"}"#, "7"] {
            std::fs::write(root.join(file), content).unwrap();
            let (output, said) = typo(&root, args);
            assert!(!output.status.success() && said.contains("left alone"), "{file} {content} {said}");
            assert_eq!(std::fs::read_to_string(root.join(file)).unwrap(), content);
        }
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_built_in_command_is_refused_in_print_and_json_mode() {
    let root = folder("builtin");
    for mode in [&["-p"][..], &["--mode", "json"][..]] {
        let args: Vec<&str> = [&["--offline", "--no-session"][..], mode, &["/undo"][..]].concat();
        let (output, said) = typo(&root, &args);
        assert_eq!(output.status.code(), Some(1), "{said}");
        assert!(said.contains("/undo works only in the interactive terminal"), "{said}");
    }
    let (_, said) = typo(&root, &["--offline", "--no-session", "-p", "/usr/bin/x is broken, why?"]);
    assert!(!said.contains("interactive terminal"), "{said}");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn broken_inputs_are_named() {
    let root = folder("named");
    let (_, said) = typo(&root, &["--export", "agent"]);
    assert!(said.contains("agent is a folder"), "{said}");
    std::fs::remove_dir_all(root).unwrap();
}
