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
    if crate::auto_update::classify(&executable, false) == crate::auto_update::Kind::Npm {
        return run_npm(&executable, force);
    }
    run_cargo(executable, force)
}

fn run_npm(executable: &Path, force: bool) -> Result<(), Error> {
    let name = env!("CARGO_CRATE_NAME");
    let current = env!("CARGO_PKG_VERSION");
    let latest = super::managed_update::latest_version()?;
    if !force && !super::managed_update::is_newer(&latest, current)? {
        println!("{name} is already up to date (v{current})");
        return Ok(());
    }
    update_npm(executable, &latest)?;
    println!("Updated {name} from {current} to {latest}. Run /reload in an open session to switch.");
    Ok(())
}

/// The folder npm installed into with `-g`: `<prefix>/lib/node_modules/free-typo-code/native/bin/typo`.
/// Nothing for a project's own `node_modules`, npx, pnpm, yarn and bun, which lay it out differently.
fn npm_prefix(executable: &Path) -> Option<&Path> {
    let modules = executable.ancestors().nth(4)?;
    (executable.ends_with("node_modules/free-typo-code/native/bin/typo") && modules.ends_with("lib/node_modules"))
        .then(|| modules.parent()?.parent())
        .flatten()
}

/// Install the release with the npm that installed this copy.
pub(crate) fn update_npm(executable: &Path, latest: &str) -> Result<(), Error> {
    let Some(prefix) = npm_prefix(executable) else {
        return Err("Typo cannot replace this copy itself. Update it the way you installed it, for example with: npm i -g free-typo-code@latest".into());
    };
    // `npm` starts the `node` beside it, also where neither is on the PATH.
    let bin = prefix.join("bin");
    let path = env::var_os("PATH").unwrap_or_default();
    let path = env::join_paths(std::iter::once(bin).chain(env::split_paths(&path)))?;
    // With the folder: another Node version's npm would update another copy.
    let by_hand = format!("npm i -g --prefix '{}' free-typo-code@latest", prefix.display());
    let output = Command::new("npm")
        .args(["install", "--global", "--no-audit", "--no-fund", "--loglevel=error", "--prefix"])
        .arg(prefix)
        // npm 12 skips install scripts that are not allowed by name; older ones ignore this.
        .arg("--allow-scripts=free-typo-code")
        .arg(format!("free-typo-code@{latest}"))
        .env("PATH", path)
        // The package's install script then fails when its download does, and npm restores this version.
        .env("TYPO_SELF_UPDATE", "1")
        // Not the project's folder: its .npmrc is not ours to follow.
        .current_dir(prefix)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|error| format!("npm was not found ({error}). It comes with Node.js; then run: {by_hand}"))?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        let hint = if said.contains("EACCES") {
            format!("npm may not write to {}. Run: sudo {by_hand}", prefix.display())
        } else {
            let lines: Vec<&str> = said.lines().filter(|line| !line.trim().is_empty()).take(4).collect();
            format!("npm could not install it. Run: {by_hand}\n{}", lines.join("\n"))
        };
        return Err(hint.into());
    }
    if !executable.exists() {
        return Err(format!("npm finished, but Typo could not be downloaded. Run: {by_hand}").into());
    }
    Ok(())
}

#[test]
fn only_a_global_npm_install_has_a_prefix() {
    let prefix = |path: &str| npm_prefix(Path::new(path)).map(|p| p.display().to_string());
    let tail = "node_modules/free-typo-code/native/bin/typo";
    assert_eq!(prefix(&format!("/home/me/.nvm/v24/lib/{tail}")).as_deref(), Some("/home/me/.nvm/v24"));
    assert_eq!(prefix(&format!("/work/app/{tail}")), None);
    assert_eq!(prefix(&format!("/home/me/.npm/_npx/1a2b/{tail}")), None);
    assert_eq!(prefix(&format!("/home/me/.bun/install/global/{tail}")), None);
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
