//! Test-only bridge for replaying Pi's upstream `package-manager.test.ts` against Rust.
use crate::{Error, package_resources, resource_paths, resources::Resources};
use json::{JsonValue as Value, object};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

fn path(value: &Value) -> Result<PathBuf, Error> {
    value
        .as_str()
        .map(PathBuf::from)
        .ok_or_else(|| "missing path".into())
}

fn resources(call: &Value) -> Result<Resources, Error> {
    let cwd = path(&call["cwd"])?;
    let agent = path(&call["agent"])?;
    Ok(Resources::upstream_new(
        cwd,
        agent,
        call["extensionSources"]
            .members()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        call["userSettings"].clone(),
        call["projectSettings"].clone(),
    ))
}

fn rank(metadata: &Value) -> u8 {
    if metadata["source"] == "builtin" {
        5
    } else if metadata["origin"] == "package" {
        4
    } else {
        (if metadata["scope"] == "project" { 0 } else { 2 })
            + u8::from(metadata["source"] != "local")
    }
}

fn push_resource(
    map: &mut Vec<(PathBuf, Value, bool)>,
    seen: &mut HashSet<PathBuf>,
    path: PathBuf,
    metadata: Value,
    enabled: bool,
) {
    if seen.insert(path.clone()) {
        map.push((path, metadata, enabled));
    }
}

fn package_metadata(entry: &package_resources::PackageResource) -> Value {
    object! {
        source: entry.source.as_str(),
        scope: entry.scope,
        origin: "package",
        baseDir: entry.base.to_string_lossy().as_ref(),
        packageRoot: entry.base.to_string_lossy().as_ref()
    }
}

fn extension_candidates(path: &Path, auto: bool) -> Vec<PathBuf> {
    if path.is_file() {
        return vec![path.to_owned()];
    }
    if !path.is_dir() {
        return Vec::new();
    }
    let mut candidates = if auto {
        Vec::new()
    } else {
        crate::extensions::package(path)
    };
    if candidates.is_empty()
        && let Ok(entries) = fs::read_dir(path)
    {
        let mut entries: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
        entries.sort();
        for entry in entries {
            if entry
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with('.'))
                || entry.file_name().is_some_and(|name| name == "node_modules")
            {
                continue;
            }
            if entry.is_dir() {
                candidates.extend(crate::extensions::package(&entry));
            } else if matches!(
                entry.extension().and_then(|e| e.to_str()),
                Some("js" | "ts")
            ) {
                candidates.push(entry);
            }
        }
    }
    candidates
}

fn candidates(root: &resource_paths::Root<'_>, kind: &str) -> Vec<PathBuf> {
    let mut files = match kind {
        "extensions" => extension_candidates(&root.path, root.source == "auto"),
        "skills" => {
            if root.path.is_dir() {
                crate::skills::discovered_paths(&root.path, root.agents)
            } else if root.path.is_file() {
                vec![root.path.clone()]
            } else {
                Vec::new()
            }
        }
        "prompts" => {
            if root.path.is_file() {
                vec![root.path.clone()]
            } else if root.path.is_dir() {
                crate::templates::upstream_collect_directory(
                    &root.path,
                    root.scope_is_discovered() && root.source == "local",
                    root.scope_is_discovered(),
                )
            } else {
                Vec::new()
            }
        }
        "themes" => {
            if root.path.is_file() {
                vec![root.path.clone()]
            } else if root.path.is_dir() {
                if root.scope_is_discovered() && root.source != "auto" {
                    package_resources::resource_files(&root.path, "themes")
                } else {
                    let mut paths: Vec<_> = fs::read_dir(&root.path)
                        .into_iter()
                        .flatten()
                        .flatten()
                        .map(|entry| entry.path())
                        .filter(|path| {
                            path.is_file()
                                && path.extension().is_some_and(|e| e == "json")
                                && !path
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .starts_with('.')
                        })
                        .collect();
                    paths.sort();
                    paths
                }
            } else {
                Vec::new()
            }
        }
        _ => Vec::new(),
    };
    files.retain(|path| match kind {
        "skills" | "prompts" => path.extension().is_some_and(|e| e == "md"),
        "themes" => path.extension().is_some_and(|e| e == "json"),
        _ => true,
    });
    files
}

fn resolved(
    kind: &str,
    resources: &Resources,
    sources: Option<(&[String], &'static str)>,
) -> Value {
    let mut entries: Vec<(PathBuf, Value, bool)> = Vec::new();
    let mut seen = HashSet::new();
    if let Some((sources, scope)) = sources {
        for entry in package_resources::upstream_sources(resources, kind, sources, scope) {
            let metadata = package_metadata(&entry);
            push_resource(&mut entries, &mut seen, entry.path, metadata, entry.enabled);
        }
    } else {
        for entry in package_resources::list(resources, kind) {
            let metadata = package_metadata(&entry);
            push_resource(&mut entries, &mut seen, entry.path, metadata, entry.enabled);
        }
        for root in resource_paths::top_level_roots(resources, kind, false) {
            for path in candidates(&root, kind) {
                let metadata = root.info(&path);
                let enabled = root.enabled(&path);
                push_resource(&mut entries, &mut seen, path, metadata, enabled);
            }
        }
    }
    entries.sort_by_key(|(_, metadata, _)| rank(metadata));
    let mut canonical = HashSet::new();
    let mut array = Vec::new();
    for (path, metadata, enabled) in entries {
        if !canonical.insert(path.canonicalize().unwrap_or_else(|_| path.clone())) {
            continue;
        }
        array.push(object! {
            path: path.to_string_lossy().as_ref(),
            enabled: enabled,
            metadata: metadata
        });
    }
    Value::Array(array)
}

fn builtin_state(settings: &Value, name: &str) -> Option<bool> {
    let key = format!("builtin:{name}");
    let mut state = None;
    for setting in settings["extensions"].members().filter_map(Value::as_str) {
        if setting == key || setting == format!("+{key}") {
            state = Some(true);
        } else if setting == format!("-{key}") {
            state = Some(false);
        }
    }
    state
}

fn resolve(call: &Value) -> Result<Value, Error> {
    let resources = resources(call)?;
    let mut result = Value::new_object();
    for kind in package_resources::KINDS {
        result[kind] = resolved(kind, &resources, None);
    }
    let mut builtins = Vec::new();
    for name in call["builtinExtensions"]
        .members()
        .filter_map(Value::as_str)
    {
        let project = builtin_state(&call["projectSettings"], name);
        let enabled = project
            .or_else(|| builtin_state(&call["userSettings"], name))
            .unwrap_or(true);
        builtins.push(object! {
            path: format!("builtin:{name}"),
            enabled: enabled,
            metadata: object! {
                source: "builtin",
                scope: if project.is_some() { "project" } else { "user" },
                origin: "top-level"
            }
        });
    }
    if !builtins.is_empty() {
        let mut extensions: Vec<_> = result["extensions"].members().cloned().collect();
        extensions.extend(builtins);
        result["extensions"] = Value::Array(extensions);
    }
    Ok(result)
}

fn resolve_sources(call: &Value) -> Result<Value, Error> {
    let resources = resources(call)?;
    let sources: Vec<_> = call["sources"]
        .members()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    let scope = match call["options"]["temporary"].as_bool() {
        Some(true) => "temporary",
        _ if call["options"]["local"].as_bool() == Some(true) => "project",
        _ => "user",
    };
    let mut result = Value::new_object();
    for kind in package_resources::KINDS {
        if kind == "extensions" {
            let mut entries =
                package_resources::upstream_sources(&resources, kind, &sources, scope);
            let mut array = Vec::new();
            for source in sources
                .iter()
                .filter(|source| source.starts_with("builtin:"))
            {
                array.push(object! {
                    path: source.as_str(), enabled: true,
                    metadata: object! {
                        source: "builtin", scope: scope, origin: "top-level"
                    }
                });
            }
            entries.retain(|entry| !entry.source.starts_with("builtin:"));
            for entry in entries {
                array.push(object! {
                    path: entry.path.to_string_lossy().as_ref(),
                    enabled: entry.enabled,
                    metadata: package_metadata(&entry)
                });
            }
            result[kind] = Value::Array(array);
        } else {
            result[kind] = resolved(kind, &resources, Some((&sources, scope)));
        }
    }
    Ok(result)
}

fn write_settings(dir: &Path, settings: &Value) -> Result<(), Error> {
    fs::create_dir_all(dir)?;
    fs::write(dir.join("settings.json"), settings.dump())?;
    Ok(())
}

fn dispatch(call: &Value) -> Result<Value, Error> {
    let cwd = call["cwd"].as_str().map(Path::new);
    let agent = call["agent"].as_str().map(Path::new);
    match call["op"].as_str().unwrap_or_default() {
        "resolve" => resolve(call),
        "resolveExtensionSources" => resolve_sources(call),
        "parseSource" => {
            crate::packages::upstream_parse(call["source"].as_str().ok_or("missing source")?)
        }
        "packageIdentity" => {
            let source = call["source"].as_str().ok_or("missing source")?;
            Ok(crate::packages::upstream_identity(
                agent.ok_or("missing agent")?,
                cwd.ok_or("missing cwd")?,
                call["scope"].as_str().unwrap_or("user"),
                source,
            )?
            .into())
        }
        "npmRoot" => Ok(crate::packages::upstream_npm_root(
            agent.ok_or("missing agent")?,
            cwd.ok_or("missing cwd")?,
            call["scope"].as_str().unwrap_or("user"),
            call["temporary"].as_bool().unwrap_or(false),
        )?
        .to_string_lossy()
        .as_ref()
        .into()),
        "npmPath" => Ok(crate::packages::upstream_npm_path(
            agent.ok_or("missing agent")?,
            cwd.ok_or("missing cwd")?,
            call["scope"].as_str().unwrap_or("user"),
            call["name"].as_str().ok_or("missing name")?,
            call["temporary"].as_bool().unwrap_or(false),
        )?
        .to_string_lossy()
        .as_ref()
        .into()),
        "gitPath" => Ok(crate::packages::upstream_git_path(
            agent.ok_or("missing agent")?,
            cwd.ok_or("missing cwd")?,
            call["scope"].as_str().unwrap_or("user"),
            call["host"].as_str().ok_or("missing host")?,
            call["path"].as_str().ok_or("missing path")?,
            call["ref"].as_str(),
        )?
        .to_string_lossy()
        .as_ref()
        .into()),
        "editSourceSettings" => {
            let cwd = cwd.ok_or("missing cwd")?;
            let agent = agent.ok_or("missing agent")?;
            let scope = call["scope"].as_str().unwrap_or("user");
            let base = if scope == "project" {
                cwd.join(".pi")
            } else {
                agent.to_owned()
            };
            write_settings(&agent, &call["userSettings"])?;
            write_settings(&cwd.join(".pi"), &call["projectSettings"])?;
            let changed = crate::packages::upstream_edit_source_settings(
                agent,
                cwd,
                scope,
                call["source"].as_str().ok_or("missing source")?,
                call["remove"].as_bool().unwrap_or(false),
            )?;
            let settings = crate::resources::config(&base, "settings.json")?;
            Ok(object! { changed: changed, settings: settings })
        }
        "packageManagerName" => {
            Ok(crate::packages::upstream_package_manager(&call["npmCommand"])?.into())
        }
        "gitDependencyArgs" => {
            let args = crate::packages::upstream_git_dependency_args(&call["npmCommand"])?;
            Ok(Value::Array(args.into_iter().map(Value::from).collect()))
        }
        "listDirectory" => {
            let mut entries: Vec<_> = fs::read_dir(path(&call["path"])?)
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| entry.path().to_string_lossy().into_owned())
                .collect();
            entries.sort();
            Ok(Value::Array(entries.into_iter().map(Value::from).collect()))
        }
        "exists" => Ok(path(&call["path"])?.exists().into()),
        "readText" => Ok(fs::read_to_string(path(&call["path"])?)?.into()),
        other => Err(format!("unknown adapter operation: {other}").into()),
    }
}

pub(crate) fn answer(input: &Value) -> Value {
    let mut output = Vec::new();
    for call in input.members() {
        output.push(match dispatch(call) {
            Ok(value) => object! { ok: value },
            Err(error) => object! { error: error.to_string() },
        });
    }
    Value::Array(output)
}

#[test]
#[ignore = "driven by tests/reference/upstream-suites/package-manager.mjs"]
fn upstream_package_suite_adapter() {
    let input = fs::read_to_string(std::env::var_os("PI_UPSTREAM_PM_INPUT").unwrap()).unwrap();
    let input = json::parse(&input).unwrap();
    fs::write(
        std::env::var_os("PI_UPSTREAM_PM_OUTPUT").unwrap(),
        answer(&input).dump(),
    )
    .unwrap();
}

#[test]
#[ignore = "driven by package-manager-adapter-worker.mjs"]
fn upstream_package_suite_server() {
    use std::io::{BufRead, Write};
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let value = match json::parse(&line) {
            Ok(value) => answer(&value),
            Err(error) => object! { error: error.to_string() },
        };
        if writeln!(stdout, "{}", value.dump()).is_err() {
            break;
        }
        if stdout.flush().is_err() {
            break;
        }
    }
}
