//! `typo extension new|list|check` and the `/extensions` list. Discovery and loading are
//! the session's own, so the list shows what a session loads.
use crate::{Error, extensions::Extensions, interactive::strip_ansi_and_controls, resources::Resources};
use json::{JsonValue as Value, object};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::ExitCode,
};

const USAGE: &str = "Usage:
  typo extension new NAME [--project]
  typo extension list [--json]
  typo extension check NAME|PATH [--json]

new    Write a starter extension you can edit (--project: in .pi/extensions).
list   Show every extension Typo loads in this folder and what it registers.
check  Load one extension and show what it registers or why it fails.

`typo extensions` is the same command, and lists when given nothing.
Extensions run with your user rights. See `typo guide extensions`.

Options:
  -a, --approve      Trust this folder's project extensions for this command
  -na, --no-approve  Leave project extensions out";

const UNTRUSTED: &str = "Project extensions are not loaded: this folder is not trusted.";
const NONE: &str = "No extensions. Make one with: typo extension new NAME";

pub(crate) fn run(arguments: Vec<String>) -> Result<ExitCode, Error> {
    let (mut project, mut as_json, mut trust, mut words) = (false, false, None, Vec::new());
    for argument in arguments {
        match argument.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(ExitCode::SUCCESS);
            }
            "--project" => project = true,
            "--json" => as_json = true,
            "-a" | "--approve" => trust = Some(true),
            "-na" | "--no-approve" => trust = Some(false),
            option if option.starts_with('-') => {
                return Err(format!("Unknown option {option} for \"extension\".\n{USAGE}").into());
            }
            _ => words.push(argument),
        }
    }
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["new", name] => new(name, project),
        [] | ["list"] if !project => list(trust, as_json),
        ["check", target] if !project && !target.is_empty() => check(target, trust, as_json),
        _ => Err(USAGE.into()),
    }
}

fn new(name: &str, project: bool) -> Result<ExitCode, Error> {
    let name = crate::hot_reload::validate_slug(name).map_err(|error| {
        error.replacen("Invalid capability", "Invalid extension", 1).replacen("Capability `name`", "The extension name", 1)
    })?;
    let cwd = std::env::current_dir()?;
    let base = if project { cwd.join(".pi") } else { crate::resources::agent_dir()? }.join("extensions");
    // A repository could link this folder to somewhere else.
    if project && [cwd.join(".pi"), base.clone()].iter().any(|path| path.is_symlink()) {
        return Err(format!("{} is a link. Nothing was changed.", clean(&base)).into());
    }
    let folder = base.join(&name);
    for taken in [folder.clone(), base.join(format!("{name}.ts")), base.join(format!("{name}.js"))] {
        if taken.symlink_metadata().is_ok() {
            return Err(format!("{} already exists. Nothing was changed.", clean(&taken)).into());
        }
    }
    fs::create_dir_all(&base).map_err(|error| format!("Could not create {}: {error}", clean(&base)))?;
    fs::create_dir(&folder).map_err(|error| format!("Could not create {}: {error}", clean(&folder)))?;
    // Model providers limit a tool name to 64 characters.
    let tool: String = name.chars().take(58).collect();
    let source = include_str!("extensions/starter.ts")
        .replace("__TOOL__", &tool)
        .replace("__NAME__", &name);
    let path = folder.join("index.ts");
    fs::File::create_new(&path)?.write_all(source.as_bytes())?;
    // The starter is in place, so trust is asked about a folder that has project files.
    let approve = if project && !Resources::load(&cwd, None)?.trusted { " --approve" } else { "" };
    println!("Created {}\n\nNext:", clean(&path));
    println!("  1. Edit the file.");
    // By path in a project: the same name may exist in the user's own folder.
    let target = if project { format!(".pi/extensions/{name}") } else { name.to_string() };
    println!("  2. typo extension check {target}{approve}");
    println!("  3. Run /reload in Typo, or start typo.");
    if !approve.is_empty() {
        println!("\nThis folder is not trusted, so Typo does not load the extension here yet. Start typo here and run /trust.");
    }
    Ok(ExitCode::SUCCESS)
}

/// The settings a `typo -p` here would use, without installing packages.
fn resources(trust: Option<bool>) -> Result<(Resources, typo::Args), Error> {
    let args = typo::Args {
        print: true,
        offline: true,
        project_trust_override: trust,
        ..Default::default()
    };
    crate::resources::initialize_auth_storage();
    // Finding extensions already starts Node, which fails in its own words when it is too old.
    let found = Resources::for_session(&std::env::current_dir()?, &args)
        .map_err(|error| require_node().err().unwrap_or(error))?;
    Ok((found, args))
}

/// Whether the project has extensions of its own that trust keeps out.
fn skips_project(cwd: &Path, trusted: bool) -> bool {
    let project = cwd.join(".pi");
    !trusted
        && (project.join("extensions").is_dir()
            || crate::resources::config(&project, "settings.json")
                .is_ok_and(|settings| settings.has_key("extensions") || settings.has_key("packages")))
}

/// Folders that look right but are not read, when they hold extensions.
fn wrong_folders(cwd: &Path, agent: &Path) -> Vec<String> {
    let holds_extension = |dir: &Path| {
        std::fs::read_dir(dir).is_ok_and(|files| {
            files.flatten().any(|file| {
                let path = file.path();
                path.extension().is_some_and(|end| end == "ts" || end == "js")
                    || path.join("index.ts").is_file()
                    || path.join("index.js").is_file()
            })
        })
    };
    let project = cwd.join(".pi/extensions");
    let user = agent.join("extensions");
    let mut wrong = vec![(cwd.join(".typo/extensions"), project.clone()), (cwd.join(".pi/extension"), project)];
    if let Some(typo) = agent.parent() {
        wrong.push((typo.join("extensions"), user.clone()));
        if let Some(home) = typo.parent() {
            wrong.push((home.join(".pi/agent/extensions"), user));
        }
    }
    wrong
        .iter()
        .filter(|(dir, right)| dir != right && holds_extension(dir))
        .map(|(dir, right)| format!("Typo does not read {}. Put extensions in {}.", clean(dir), clean(right)))
        .collect()
}

/// With `--json`, an extension that ends or stalls the whole load is reported as JSON too.
fn inspect(resources: &Resources, args: &typo::Args, as_json: bool) -> Result<(Value, Vec<String>), Error> {
    match Extensions::inspect(resources, args) {
        Err(error) if as_json => Ok((object! {extensions:[],errors:[]}, vec![error.to_string()])),
        result => result,
    }
}

fn list(trust: Option<bool>, as_json: bool) -> Result<ExitCode, Error> {
    let (resources, args) = resources(trust)?;
    let paths = crate::extensions::discover(&resources, &args);
    if !paths.is_empty() {
        require_node()?;
    }
    let (report, errors) = inspect(&resources, &args, as_json)?;
    let skipped = skips_project(&resources.cwd, resources.trusted);
    let mut notes: Vec<String> = skipped
        .then(|| format!("{UNTRUSTED} Include them with `typo extension list --approve`, or run /trust in Typo and restart it."))
        .into_iter()
        .collect();
    notes.extend(wrong_folders(&resources.cwd, &resources.agent));
    notes.extend(crate::package_resources::extension_warnings(&resources).iter().map(|warning| {
        strip_ansi_and_controls(&format!("{}: {}", warning["path"], warning["warning"]), false)
    }));
    let note = (!notes.is_empty()).then(|| notes.join("\n"));
    Ok(print(entries(&paths, &report), errors, note, as_json))
}

fn check(target: &str, trust: Option<bool>, as_json: bool) -> Result<ExitCode, Error> {
    // A plain word is only ever a name: a folder called that here must not run.
    let is_path = target.contains(['/', '\\', '.']) && Path::new(target).exists();
    // One file needs no trust decision, which would load the user's extensions to ask them.
    let (mut resources, mut args) = resources(if is_path { trust.or(Some(false)) } else { trust })?;
    let found: Vec<Value> = crate::extensions::discover(&resources, &args)
        .into_iter()
        .filter(|info| name_of(info["path"].as_str().unwrap_or_default()) == target)
        .collect();
    let path = match found.as_slice() {
        [info] => PathBuf::from(info["path"].as_str().unwrap_or_default()),
        [] if is_path => std::path::absolute(target)?,
        [] => {
            let project = resources.cwd.join(".pi/extensions");
            let own = [target.to_owned(), format!("{target}.ts"), format!("{target}.js")]
                .iter()
                .any(|name| project.join(name).exists());
            return Err(if own && !resources.trusted {
                format!("{target} is a project extension and this folder is not trusted. Run: typo extension check {target} --approve")
            } else {
                format!("No extension named {target}. `typo extension list` shows them.")
            }
            .into());
        }
        several => {
            let paths: Vec<_> = several.iter().filter_map(|info| info["path"].as_str()).collect();
            return Err(format!(
                "Several extensions are named {target}. Give one path:\n  {}",
                strip_ansi_and_controls(&paths.join("\n  "), true)
            )
            .into());
        }
    };
    // Only this one, loaded the way `-e PATH` loads it.
    let known = crate::extensions::discover(&resources, &args);
    resources.extension_sources = vec![path.to_string_lossy().into_owned()];
    resources.bootstrap_host = None;
    args.no_extensions = true;
    args.extension = resources.extension_sources.clone();
    let mut paths = crate::extensions::discover(&resources, &args);
    for info in &mut paths {
        if let Some(original) = known.iter().find(|known| known["path"] == info["path"]) {
            *info = original.clone();
        }
    }
    if !paths.is_empty() {
        require_node()?;
    }
    let (report, mut errors) = inspect(&resources, &args, as_json)?;
    if paths.is_empty() && errors.is_empty() {
        errors.push(format!("No extension file at {}", path.display()));
    }
    Ok(print(entries(&paths, &report), errors, None, as_json))
}

/// The list for `/extensions`: what this session loaded.
pub(crate) fn session_list(agent: &crate::agent::Agent) -> Result<String, Error> {
    let (paths, report) = agent.extension_commands().loaded_extensions()?;
    let extensions = entries(&paths, &report);
    let mut text = if extensions.is_empty() {
        "No extensions are loaded. Make one with: typo extension new NAME".to_owned()
    } else {
        extensions.iter().map(describe).collect::<Vec<_>>().join("\n")
    };
    if skips_project(&agent.settings.shell.cwd, agent.prompt_resources.project_files_trusted) {
        text.push_str(&format!("\n{UNTRUSTED} Run /trust, then restart Typo."));
    }
    Ok(text)
}

fn require_node() -> Result<(), Error> {
    const NEEDS: &str = "Extensions need Node.js 24 or newer";
    let output = crate::process_env::command("node").arg("--version").output().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            format!("{NEEDS}, and `node` was not found on PATH.")
        } else {
            format!("{NEEDS}, and `node` could not be run: {error}")
        }
    })?;
    let version = String::from_utf8_lossy(&output.stdout);
    let version = version.trim();
    let major = version.trim_start_matches('v').split('.').next().and_then(|n| n.parse::<u32>().ok());
    match major {
        Some(major) if major < 24 => {
            Err(format!("{NEEDS}; `node` on PATH is {}.", strip_ansi_and_controls(version, false)).into())
        }
        _ => Ok(()),
    }
}

fn clean(path: &Path) -> String {
    strip_ansi_and_controls(&path.to_string_lossy(), false)
}

/// The folder of an `index` file, otherwise the file's name without its ending.
fn name_of(path: &str) -> String {
    let path = Path::new(path);
    let mut name = path.file_stem();
    if name.is_some_and(|stem| stem == "index") {
        name = path.parent().and_then(Path::file_name);
    }
    name.unwrap_or_default().to_string_lossy().into_owned()
}

/// One entry per file: what was found, what it registered and what went wrong.
/// Every string comes from an extension or a folder, so each is cleaned here.
fn entries(paths: &[Value], report: &Value) -> Vec<Value> {
    let text = |value: &Value| strip_ansi_and_controls(value.as_str().unwrap_or_default(), false);
    let mut paths = paths.to_vec();
    for failed in report["errors"].members() {
        if !paths.iter().any(|info| info["path"] == failed["path"]) {
            paths.push(object! {path:failed["path"].clone()});
        }
    }
    paths
        .iter()
        .map(|info| {
            let path = info["path"].as_str().unwrap_or_default();
            let registered = report["extensions"].members().find(|e| e["path"] == path);
            let names = |key: &str| {
                let mut names: Vec<String> = Vec::new();
                for name in registered.into_iter().flat_map(|r| r[key].members()) {
                    let name = text(name);
                    if !names.contains(&name) {
                        names.push(name);
                    }
                }
                names
            };
            let said: Vec<String> = report["errors"]
                .members()
                .filter(|e| e["path"] == path)
                .map(|e| {
                    // The entry already names the file.
                    let error = e["error"].as_str().unwrap_or_default();
                    let error = error.strip_prefix(&format!("Failed to load extension \"{path}\": ")).unwrap_or(error);
                    let error = error.strip_prefix("Failed to load extension: ").unwrap_or(error);
                    let line = e["line"].as_u32().map_or_else(String::new, |line| format!("line {line}: "));
                    line + &strip_ansi_and_controls(error, true)
                })
                .collect();
            let scope = if info["origin"] == "package" { "package".into() } else { text(&info["scope"]) };
            let mut entry = object! {
                name: strip_ansi_and_controls(&name_of(path), false),
                scope: scope,
                path: strip_ansi_and_controls(path, false),
                tools: names("tools"),
                commands: names("commands"),
                shortcuts: names("shortcuts"),
                flags: names("flags"),
                events: names("handlers"),
                warnings: Value::new_array(),
                error: Value::Null
            };
            let hidden: Vec<_> = entry["commands"]
                .members()
                .filter_map(Value::as_str)
                .filter(|name| *name != "help" && crate::editor_completion::is_builtin(name))
                .map(|name| format!("/{name} is one of Typo's own commands, so this one never runs. Give it another name."))
                .collect();
            // A file the host did not register failed to load; otherwise it loaded and complained.
            if registered.is_some() {
                entry["warnings"] = said.into_iter().chain(hidden).collect::<Vec<_>>().into();
            } else if !said.is_empty() {
                entry["error"] = said.join("\n").into();
            }
            entry
        })
        .collect()
}

fn describe(entry: &Value) -> String {
    let mut text = entry["name"].to_string();
    if !entry["scope"].is_empty() {
        text.push_str(&format!(" ({})", entry["scope"]));
    }
    text.push_str(&format!("\n  {}", entry["path"]));
    for (key, prefix) in [("tools", ""), ("commands", "/"), ("shortcuts", ""), ("flags", "--"), ("events", "")] {
        let names: Vec<_> = entry[key].members().map(|name| format!("{prefix}{name}")).collect();
        if !names.is_empty() {
            text.push_str(&format!("\n  {key}: {}", names.join(", ")));
        }
    }
    for warning in entry["warnings"].members() {
        text.push_str(&format!("\n  warning: {}", warning.to_string().replace('\n', "\n    ")));
    }
    if let Some(error) = entry["error"].as_str() {
        text.push_str(&format!("\n  error: {}", error.replace('\n', "\n    ")));
    }
    text
}

fn print(extensions: Vec<Value>, errors: Vec<String>, note: Option<String>, as_json: bool) -> ExitCode {
    let failed = !errors.is_empty() || extensions.iter().any(|e| !e["error"].is_null());
    // Errors that belong to no listed file, such as a path that does not exist.
    let errors: Vec<String> = errors
        .iter()
        .map(|error| strip_ansi_and_controls(error, true))
        .filter(|error| !extensions.iter().any(|e| !e["error"].is_null() && error.contains(&e["path"].to_string())))
        .collect();
    if as_json {
        let mut out = object! {extensions:extensions, errors:errors};
        if let Some(note) = note {
            out["note"] = note.into();
        }
        println!("{}", out.pretty(2));
    } else {
        let mut parts: Vec<String> = extensions.iter().map(describe).collect();
        parts.extend(errors.iter().map(|error| format!("error: {error}")));
        if parts.is_empty() {
            parts.push(NONE.into());
        }
        parts.extend(note);
        println!("{}", parts.join("\n\n"));
    }
    if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}
