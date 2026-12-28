use std::process::Command;

#[test]
fn config_help_and_errors_follow_the_subcommand_parser() {
    let bin = env!("CARGO_BIN_EXE_typo");
    for (args, ok, message) in [
        (vec!["config", "--unknown", "-h"], true, "Press Tab"),
        (
            vec!["config", "--unknown"],
            false,
            "Unknown option --unknown for \"config\".",
        ),
        (vec!["config", "extra"], false, "Unexpected argument extra."),
        (
            vec!["config", "-l", "--approve", "-na"],
            false,
            "Project is not trusted.",
        ),
    ] {
        let output = Command::new(bin)
            .args(&args)
            .output()
            .unwrap_or_else(|error| panic!("args={args:?}: failed to run {bin}: {error}"));
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            output.status.success(),
            ok,
            "args={args:?} status={} stdout={stdout:?} stderr={stderr:?}",
            output.status
        );
        let actual = if ok { &stdout } else { &stderr };
        assert!(
            actual.contains(message),
            "args={args:?} expected {message:?} in {} status={} stdout={stdout:?} stderr={stderr:?} HOME={:?} USERPROFILE={:?} PI_CODING_AGENT_DIR={:?}",
            if ok { "stdout" } else { "stderr" },
            output.status,
            std::env::var_os("HOME"),
            std::env::var_os("USERPROFILE"),
            std::env::var_os("PI_CODING_AGENT_DIR")
        );
    }
}

#[test]
#[cfg(unix)]
fn config_switches_off_a_package_that_is_one_file() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/config_file_package.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
#[cfg(unix)]
fn config_toggles_package_and_discovered_resources_across_scopes() {
    let status = Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/package_config.py"),
            env!("CARGO_BIN_EXE_typo"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}
