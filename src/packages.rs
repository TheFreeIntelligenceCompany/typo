//! Pi package discovery and lifecycle for user, project and transient scopes.
mod cli;
mod managed_update;
pub(crate) use managed_update::cleanup_on_startup;
#[cfg(unix)]
pub(crate) use managed_update::update_standalone;
pub(crate) use managed_update::{detect as detect_managed, is_newer, latest_version, update_managed};
mod self_update;
#[cfg(unix)]
pub(crate) use self_update::update_npm;
mod source;
mod transport;
pub(crate) use source::relative;
pub(crate) use transport::redact;
#[cfg(test)]
pub(crate) use source::{
    upstream_git_path, upstream_identity, upstream_npm_path, upstream_npm_root, upstream_parse,
};
#[cfg(test)]
pub(crate) use transport::{upstream_git_dependency_args, upstream_package_manager};
pub(crate) fn display_source(source: &str) -> String {
    match Source::parse(source) {
        Ok(Source::Git { path, .. }) => path,
        Ok(Source::Npm { spec, .. }) => spec,
        _ => source.to_owned(),
    }
}
pub(crate) fn is_local_source(value: &str) -> bool {
    matches!(Source::parse(value), Ok(Source::Local(_)))
}
use crate::{Error, resources};
pub(crate) use cli::run;
use json::JsonValue as Value;
use source::{Source, scope_dir};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};
use transport::Npm;

pub(crate) fn identity(agent: &Path, cwd: &Path, scope: &str, source: &str) -> Option<String> {
    Source::parse(source)
        .ok()?
        .identity(&scope_dir(agent, cwd, scope).ok()?)
        .ok()
}
/// The folder of a configured local package that is no longer there.
pub(crate) fn missing_local(agent: &Path, cwd: &Path, scope: &str, source: &str) -> Option<PathBuf> {
    let parsed = Source::parse(source).ok()?;
    if !matches!(parsed, Source::Local(_)) {
        return None;
    }
    parsed.path(agent, cwd, scope).ok().filter(|path| !path.exists())
}
fn existing(parsed: &Source, agent: &Path, cwd: &Path, scope: &str, npm: &Npm) -> Option<PathBuf> {
    let path = parsed.path(agent, cwd, scope).ok()?;
    if path.exists() {
        return Some(path);
    }
    if let Source::Npm { name, .. } = parsed
        && scope == "user"
    {
        return npm.legacy(cwd, name);
    }
    None
}
pub(crate) fn installed_path(
    agent: &Path,
    cwd: &Path,
    scope: &str,
    source: &str,
) -> Option<PathBuf> {
    let parsed = Source::parse(source).ok()?;
    let path = parsed.path(agent, cwd, scope).ok()?;
    if path.exists() {
        return Some(path);
    }
    if !matches!(parsed, Source::Npm { .. }) || scope != "user" {
        return None;
    }
    let settings = resources::config(agent, "settings.json").ok()?;
    Npm::new(&settings["npmCommand"]).ok()?.legacy(
        cwd,
        match &parsed {
            Source::Npm { name, .. } => name,
            _ => unreachable!(),
        },
    )
}
fn check_managed(base: &Path, target: &Path) -> Result<(), Error> {
    let relative = target.strip_prefix(base)?;
    let mut path = base.to_owned();
    for part in relative.components() {
        path.push(part);
        if path.is_symlink() {
            return Err(
                format!("Managed package path crosses a symlink: {}", path.display()).into(),
            );
        }
    }
    Ok(())
}
fn lock(agent: &Path, cwd: &Path, scope: &str) -> Result<fs::File, Error> {
    let dir = if scope == "temporary" {
        agent.to_owned()
    } else {
        scope_dir(agent, cwd, scope)?
    };
    fs::create_dir_all(&dir)?;
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("packages.lock"))?;
    file.lock()?;
    Ok(file)
}
fn install(agent: &Path, cwd: &Path, scope: &str, source: &Source, npm: &Npm) -> Result<(), Error> {
    let target = source.path(agent, cwd, scope)?;
    let base = if scope == "temporary" {
        let root = agent.join("tmp/extensions");
        check_managed(agent, &root)?;
        fs::create_dir_all(&root)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
        }
        agent.to_owned()
    } else {
        scope_dir(agent, cwd, scope)?
    };
    match source {
        Source::Local(_) => {
            if !target.exists() {
                return Err(format!("Path does not exist: {}", target.display()).into());
            }
            // Saved, a file the extension host cannot load would stop every later start.
            let loads = ["js", "mjs", "cjs", "ts", "mts", "cts", "jsx", "tsx"];
            if target.is_file() && !target.extension().and_then(|e| e.to_str()).is_some_and(|e| loads.contains(&e)) {
                return Err(format!("{} is not an extension. Install a .js or .ts file, or a folder.", target.display()).into());
            }
            if let Some(warning) = manifest_error(&target) {
                eprintln!("Warning: {warning}");
            }
        }
        Source::Npm { spec, .. } => {
            let root = source.npm_root(agent, cwd, scope)?;
            check_managed(&base, &root.join("node_modules"))?;
            npm.install(&root, &[spec])?;
        }
        Source::Git { .. } => {
            check_managed(&base, &target)?;
            let git_root = (scope != "temporary").then(|| base.join("git"));
            if let Some(root) = &git_root {
                transport::git_root(root)?;
            }
            transport::git_install(&target, source, npm, git_root.as_deref())?;
        }
    }
    Ok(())
}
pub(crate) fn ensure_installed(
    agent: &Path,
    cwd: &Path,
    scope: &str,
    source: &str,
    npm_command: &Value,
    offline: bool,
    redirect_output: bool,
) -> Result<Option<PathBuf>, Error> {
    let parsed = Source::parse(source)?;
    if let Source::Local(_) = parsed {
        let p = parsed.path(agent, cwd, scope)?;
        return Ok(p.exists().then_some(p));
    }
    let npm = Npm::new(npm_command)?.with_startup_stdio(redirect_output);
    let offline = resources::offline(offline);
    let usable = || {
        existing(&parsed, agent, cwd, scope, &npm).filter(|p| match &parsed {
            Source::Npm { version, .. } => transport::matches(p, version.as_deref()),
            Source::Git { .. } => !transport::git_install_marker(p).exists(),
            _ => true,
        })
    };
    if let Some(path) = usable() {
        if !offline
            && scope == "temporary"
            && matches!(
                parsed,
                Source::Git {
                    reference: None,
                    ..
                }
            )
        {
            static REFRESHED: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
            if REFRESHED
                .get_or_init(Default::default)
                .lock()
                .unwrap()
                .insert(path.clone())
            {
                let _guard = lock(agent, cwd, scope)?;
                let _ = install(agent, cwd, scope, &parsed, &npm);
            }
        }
        return Ok(Some(path));
    }
    if offline {
        return Ok(None);
    }
    let _guard = lock(agent, cwd, scope)?;
    if let Some(p) = usable() {
        return Ok(Some(p));
    }
    install(agent, cwd, scope, &parsed, &npm)?;
    Ok(existing(&parsed, agent, cwd, scope, &npm))
}
/// Why the `package.json` of a package declares nothing, when it cannot be read.
pub(crate) fn manifest_error(root: &Path) -> Option<String> {
    let path = root.join("package.json");
    let text = fs::read_to_string(&path).ok()?;
    let error = json::parse(text.trim_start_matches('\u{feff}')).err()?;
    Some(format!("{}: {error}. Nothing it declares is loaded until it is valid JSON.", path.display()))
}
fn source_str(entry: &Value) -> Option<&str> {
    entry.as_str().or_else(|| entry["source"].as_str())
}

fn mutate(
    agent: &Path,
    cwd: &Path,
    scope: &str,
    source: &str,
    npm: &Npm,
    remove: bool,
) -> Result<(), Error> {
    let base = scope_dir(agent, cwd, scope)?;
    // An entry written by hand may name no source at all: it can still be taken out, as written.
    if remove && let Err(invalid) = Source::parse(source) {
        let _guard = lock(agent, cwd, scope)?;
        let mut found = false;
        resources::update_json(&base, "settings.json", |doc| {
            let mut packages: Vec<_> = doc["packages"].members().cloned().collect();
            let before = packages.len();
            packages.retain(|entry| source_str(entry) != Some(source));
            found = packages.len() < before;
            if found {
                doc["packages"] = packages.into();
            }
            Ok(())
        })?;
        return if found { Ok(()) } else { Err(invalid) };
    }
    let parsed = Source::parse(source)?;
    let input_key = parsed.identity(cwd)?;
    let normalized = match &parsed {
        Source::Local(path) => relative(&base, &crate::path_input::resolve(cwd, path)?)
            .to_string_lossy()
            .into_owned(),
        _ => source.into(),
    };
    let managed = Source::parse(&normalized)?;
    let _guard = lock(agent, cwd, scope)?;
    let matches = |v: &Value| {
        source_str(v)
            .and_then(|s| identity(agent, cwd, scope, s))
            .as_ref()
            == Some(&input_key)
    };
    let settings = resources::config(&base, "settings.json")?;
    if !settings.is_object() || settings.has_key("packages") && !settings["packages"].is_array() {
        return Err("Expected settings.packages to be an array".into());
    }
    // `typo list` shows entries as stored, which is relative to the settings folder.
    let as_listed = remove && !settings["packages"].members().any(matches);
    let matches = |v: &Value| if as_listed { source_str(v) == Some(source) } else { matches(v) };
    if remove {
        if !settings["packages"].members().any(matches) {
            return Err(format!("No matching package found for {source}").into());
        }
        match &managed {
            Source::Local(_) => {}
            Source::Npm { name, .. } => {
                let root = managed.npm_root(agent, cwd, scope)?;
                check_managed(&base, &root.join("node_modules"))?;
                npm.remove(&root, name)?;
            }
            Source::Git { .. } => {
                let path = managed.path(agent, cwd, scope)?;
                check_managed(&base, &path)?;
                if path.exists() {
                    fs::remove_dir_all(&path)?;
                }
                match fs::remove_file(transport::git_update_marker(&path)) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                    _ => {}
                }
                let mut parent = path.parent();
                while let Some(dir) = parent {
                    if dir == base.join("git") || fs::remove_dir(dir).is_err() {
                        break;
                    }
                    parent = dir.parent();
                }
            }
        }
    } else {
        install(agent, cwd, scope, &managed, npm)?;
    }
    resources::update_json(&base, "settings.json", |doc| {
        if doc.has_key("packages") && !doc["packages"].is_array() {
            return Err("Expected settings.packages to be an array".into());
        }
        let mut packages: Vec<_> = doc["packages"].members().cloned().collect();
        if let Some(i) = packages.iter().position(matches) {
            if remove {
                packages.remove(i);
            } else if packages[i].is_object() {
                packages[i]["source"] = normalized.as_str().into();
            } else {
                packages[i] = normalized.as_str().into();
            }
        } else if !remove {
            packages.push(normalized.as_str().into());
        }
        doc["packages"] = packages.into();
        Ok(())
    })?;
    Ok(())
}

#[cfg(test)]
pub(crate) fn upstream_edit_source_settings(
    agent: &Path,
    cwd: &Path,
    scope: &str,
    source: &str,
    remove: bool,
) -> Result<bool, Error> {
    let base = scope_dir(agent, cwd, scope)?;
    let parsed = Source::parse(source)?;
    let input_key = parsed.identity(cwd)?;
    let normalized = match &parsed {
        Source::Local(path) => relative(&base, &crate::path_input::resolve(cwd, path)?)
            .to_string_lossy()
            .into_owned(),
        _ => source.into(),
    };
    let matches = |v: &Value| {
        source_str(v)
            .and_then(|s| identity(agent, cwd, scope, s))
            .as_ref()
            == Some(&input_key)
    };
    let settings = resources::config(&base, "settings.json")?;
    if !settings.is_object() || settings.has_key("packages") && !settings["packages"].is_array() {
        return Err("Expected settings.packages to be an array".into());
    }
    let before = settings["packages"].dump();
    resources::update_json(&base, "settings.json", |doc| {
        if doc.has_key("packages") && !doc["packages"].is_array() {
            return Err("Expected settings.packages to be an array".into());
        }
        let mut packages: Vec<_> = doc["packages"].members().cloned().collect();
        if let Some(i) = packages.iter().position(matches) {
            if remove {
                packages.remove(i);
            } else if packages[i].is_object() {
                packages[i]["source"] = normalized.as_str().into();
            } else {
                packages[i] = normalized.as_str().into();
            }
        } else if !remove {
            packages.push(normalized.as_str().into());
        }
        doc["packages"] = packages.into();
        Ok(())
    })?;
    let after = resources::config(&base, "settings.json")?;
    Ok(before != after["packages"].dump())
}
