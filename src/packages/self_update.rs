//! Self-update a binary installed by Cargo from its recorded local source.
use crate::Error;
use json::JsonValue;
use node_semver::Version;
use std::{env, fs, path::Path, process::Command};

pub(super) fn run(force: bool) -> Result<(), Error> {
    let executable = env::current_exe()?.canonicalize()?;
    if let Some(managed) = super::managed_update::detect(&executable)? {
        return super::managed_update::run(managed, force);
    }
    // A `cargo build` output is the developer's own checkout: replacing it would lose their build.
    if crate::auto_update::classify(&executable, false) == crate::auto_update::Kind::Development {
        return Err(format!(
            "Updates are skipped for a development build ({}). Rebuild it from your checkout instead.",
            executable.display()
        )
        .into());
    }
    #[cfg(unix)]
    if crate::auto_update::classify(&executable, false) == crate::auto_update::Kind::Standalone {
        return run_standalone(&executable, force);
    }
    run_cargo(executable, force)
}

/// A plain copy of the program: download the verified release and replace the file.
#[cfg(unix)]
fn run_standalone(executable: &Path, force: bool) -> Result<(), Error> {
    let name = env!("CARGO_CRATE_NAME");
    let current = env!("CARGO_PKG_VERSION");
    let latest = super::managed_update::latest_version()?;
    if !force && !super::managed_update::is_newer(&latest, current)? {
        println!("{name} is already up to date (v{current})");
        return Ok(());
    }
    super::managed_update::update_standalone(executable, &latest)?;
    println!("Updated {name} from {current} to {latest}. Run /reload in an open session to switch.");
    Ok(())
}

fn run_cargo(executable: std::path::PathBuf, force: bool) -> Result<(), Error> {
    // Cargo receipts are keyed by package name, which differs from the command name.
    let package = env!("CARGO_PKG_NAME");
    let name = env!("CARGO_CRATE_NAME");
    let current = env!("CARGO_PKG_VERSION");
    let unavailable = || {
        format!(
            "error: {name} cannot self-update this installation.\nUpdate it using its original installer.\n\nLocation of {name} executable: {}",
            executable.display()
        )
    };
    let bin = executable
        .parent()
        .filter(|p| p.ends_with("bin"))
        .ok_or_else(unavailable)?;
    let root = bin.parent().ok_or_else(unavailable)?;
    let receipt = fs::read_to_string(root.join(".crates2.json")).map_err(|_| unavailable())?;
    let receipt = json::parse(&receipt)?;
    let prefix = format!("{package} {current} (path+");
    let filename = executable
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(unavailable)?;
    let (url, config) = receipt["installs"]
        .entries()
        .find_map(|(key, config)| {
            let source = key.strip_prefix(&prefix)?.strip_suffix(')')?;
            config["bins"]
                .members()
                .any(|bin| bin.as_str() == Some(filename))
                .then_some((source, config))
        })
        .ok_or_else(unavailable)?;
    let source = url::Url::parse(url)?
        .to_file_path()
        .map_err(|_| unavailable())?;
    let manifest = source.join("Cargo.toml");
    let metadata = Command::new("cargo")
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--manifest-path",
        ])
        .arg(&manifest)
        .current_dir(&source)
        .output()?;
    if !metadata.status.success() {
        return Err(format!(
            "Could not determine latest {name} version: {}",
            String::from_utf8_lossy(&metadata.stderr).trim()
        )
        .into());
    }
    let metadata = json::parse(std::str::from_utf8(&metadata.stdout)?)?;
    let package = metadata["packages"]
        .members()
        .find(|p| {
            p["name"].as_str() == Some(package)
                && p["manifest_path"]
                    .as_str()
                    .is_some_and(|v| Path::new(v) == manifest)
        })
        .ok_or("Could not identify the installed package in its source directory")?;
    let latest = package["version"]
        .as_str()
        .ok_or("Source package has no version")?;
    if !force && Version::parse(latest)? <= Version::parse(current)? {
        println!("{name} is already up to date (v{current})");
        return Ok(());
    }

    println!("Updating {name} from {}...", source.display());
    let mut cargo = Command::new("cargo");
    cargo
        .current_dir(&source)
        .args(["install", "--path"])
        .arg(&source)
        .arg("--root")
        .arg(root)
        .args(["--bin", name]);
    if source.join("Cargo.lock").exists() {
        cargo.arg("--locked");
    }
    if force {
        cargo.arg("--force");
    }
    for (key, flag) in [("profile", "--profile"), ("target", "--target")] {
        if let Some(value) = config[key].as_str() {
            cargo.args([flag, value]);
        }
    }
    for (key, flag) in [
        ("all_features", "--all-features"),
        ("no_default_features", "--no-default-features"),
    ] {
        if config[key].as_bool() == Some(true) {
            cargo.arg(flag);
        }
    }
    for feature in config["features"].members().filter_map(JsonValue::as_str) {
        cargo.args(["--features", feature]);
    }
    if !cargo.status()?.success() {
        return Err(format!("Cargo could not update {name}").into());
    }
    println!("Updated {name} from {current} to {latest}");
    Ok(())
}
