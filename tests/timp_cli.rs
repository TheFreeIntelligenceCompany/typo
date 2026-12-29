//! `typo timp` and the TIMP model list, run as the real program in an empty home folder. Every
//! address that could be asked is a closed port, so nothing is downloaded or paid.
#![cfg(unix)]

use std::{path::Path, process::Command};

const CLOSED: &str = "http://127.0.0.1:9";

struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("typo-timp-cli-{label}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn typo(home: &Path, args: &[&str], env: &[(&str, &str)]) -> (bool, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_typo"));
    command
        .args(args)
        .current_dir(home)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", home)
        .env("PI_CODING_AGENT_DIR", home.join("agent"))
        .env("TIMP_RPC_URL", CLOSED)
        .env("TIMP_EXPECTED_CHAIN_ID", "8453");
    for name in ["http_proxy", "https_proxy", "HTTPS_PROXY", "ALL_PROXY"] {
        command.env(name, CLOSED);
    }
    command.envs(env.iter().copied());
    let output = command.output().unwrap();
    let text = [output.stdout, output.stderr].concat();
    (output.status.success(), String::from_utf8_lossy(&text).into_owned())
}

fn write_wallet(home: &Path) {
    std::fs::create_dir_all(home.join(".typo/timp")).unwrap();
    std::fs::write(home.join(".typo/timp/wallet.key"), format!("0x{}\n", "11".repeat(32))).unwrap();
}

#[test]
fn help_and_unknown_arguments_do_nothing() {
    let home = TempDir::new("help");
    for sub in ["setup", "fund", "status", "reclaim"] {
        let (ok, text) = typo(home.path(), &["timp", sub, "--help"], &[]);
        assert!(ok && text.starts_with("Usage:"), "{sub}: {text}");
    }
    let (ok, text) = typo(home.path(), &["timp", "fund", "--no-install"], &[]);
    assert!(!ok && text.contains("nothing was done"), "{text}");
    assert!(!home.path().join(".typo/timp").exists());
    write_wallet(home.path());
    let (ok, text) = typo(home.path(), &["timp", "reclaim", "--dry-run"], &[]);
    assert!(!ok && text.contains("nothing was done"), "{text}");
}

#[test]
fn a_download_that_fails_is_an_install_that_failed() {
    let home = TempDir::new("install");
    let (_, text) = typo(home.path(), &["timp", "setup"], &[]);
    assert!(text.contains("TIMP verifier install failed") && text.contains("curl"), "{text}");
    assert!(!text.contains("installer finished"), "{text}");
}

#[test]
fn the_wallet_address_is_not_taken_from_a_file() {
    let home = TempDir::new("addr");
    write_wallet(home.path());
    let key = std::fs::read(home.path().join(".typo/timp/wallet.key")).unwrap();
    // `sha256sum` of the key, as the old cache file recorded it.
    let hash = Command::new("sha256sum").arg(home.path().join(".typo/timp/wallet.key")).output().unwrap();
    let hash = String::from_utf8(hash.stdout).unwrap();
    let hash = hash.split_whitespace().next().unwrap();
    assert!(!key.is_empty() && hash.len() == 64);
    let other = format!("0x{}", "de".repeat(20));
    std::fs::write(home.path().join(".typo/timp/wallet.addr"), format!("{other} {hash}\n")).unwrap();
    let (_, text) = typo(home.path(), &["timp", "status"], &[]);
    assert!(text.contains("Address") && !text.contains(&other), "{text}");
}

#[test]
fn a_proxy_of_the_user_keeps_its_models() {
    let home = TempDir::new("models");
    std::fs::create_dir_all(home.path().join("agent")).unwrap();
    std::fs::write(
        home.path().join("agent/models-store.json"),
        r#"{"timp": {"models": [{"id": "mistralai/My-Own-Model"}]}}"#,
    )
    .unwrap();
    write_wallet(home.path());
    for setting in ["TIMP_PROXY_URL", "TIMP_REGISTRY_URL", "TIMP_PROVIDERS"] {
        let (_, text) = typo(home.path(), &["--offline", "--list-models", "timp"], &[(setting, CLOSED)]);
        assert!(text.contains("mistralai/My-Own-Model"), "{setting}: {text}");
    }
}
