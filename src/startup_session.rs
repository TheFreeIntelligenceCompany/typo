//! Session selection must finish before loading project settings, resources and providers.
use crate::{
    Args, Error, agent::Agent, interactive, path_input, resources, session::Session, session_picker,
};
use std::{
    io::{self, IsTerminal},
    path::{Component, Path, PathBuf},
};

fn relative_rpc_directory(path: &Path) -> PathBuf {
    let mut directory = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir
                if matches!(
                    directory.components().next_back(),
                    Some(Component::Normal(_))
                ) =>
            {
                directory.pop();
            }
            _ => directory.push(component),
        }
    }
    directory
}

/// The project's `sessionDir` decides where transcripts are written. The session is chosen
/// before the trust prompt, so until trust is decided only a folder inside the project counts;
/// a distrusted project chooses nothing.
pub(crate) fn project_session_dir(
    trust_override: Option<bool>,
    launch_cwd: &Path,
    agent: &Path,
    global: &json::JsonValue,
) -> Result<Option<String>, Error> {
    if trust_override == Some(false) {
        return Ok(None);
    }
    let cwd = launch_cwd.canonicalize()?;
    let local = resources::runtime_settings(&cwd.join(".pi"));
    let Some(directory) = local["sessionDir"].as_str() else {
        return Ok(None);
    };
    let trusted = match trust_override {
        Some(decision) => Some(decision),
        None => {
            let store = resources::config(agent, "trust.json")?;
            resources::saved_trust(&store, &cwd)?
                .map(|(_, decision)| decision)
                .or((global["defaultProjectTrust"] == "always").then_some(true))
        }
    };
    let allowed = trusted.unwrap_or_else(|| stays_inside(&cwd, directory));
    Ok(allowed.then(|| directory.to_owned()))
}

/// Is `directory` a plain path below `cwd`, with no `..`, `~` or symlink leading elsewhere?
fn stays_inside(cwd: &Path, directory: &str) -> bool {
    let Ok(path) = path_input::normalize(directory) else { return false };
    let mut reached = cwd.to_path_buf();
    !directory.starts_with('~')
        && path.components().all(|part| match part {
            std::path::Component::CurDir => true,
            std::path::Component::Normal(name) => {
                reached.push(name);
                !reached.is_symlink()
            }
            _ => false,
        })
}

fn resolve_launch_paths(args: &mut Args, launch_cwd: &Path) -> Result<(), Error> {
    if !args.no_session {
        let configured = if let Some(dir) = args.session_dir.as_ref().filter(|dir| !dir.is_empty())
        {
            Some(dir.clone())
        } else if let Some(dir) = std::env::var("TYPO_SESSION_DIR")
            .ok()
            .filter(|dir| !dir.is_empty())
            .or_else(|| {
                std::env::var("PI_CODING_AGENT_SESSION_DIR")
                    .ok()
                    .filter(|dir| !dir.is_empty())
            })
        {
            Some(dir)
        } else {
            let agent = resources::agent_dir()?;
            let global = resources::runtime_settings(&agent);
            project_session_dir(args.project_trust_override, launch_cwd, &agent, &global)?
                .as_deref()
                .or_else(|| global["sessionDir"].as_str())
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        if let Some(dir) = configured {
            let directory = path_input::normalize(&dir)?;
            if args.mode.as_deref() == Some("rpc") && directory.is_relative() {
                args.relative_session_dir = Some(
                    relative_rpc_directory(&directory)
                        .to_string_lossy()
                        .into_owned(),
                );
            }
            args.session_dir = Some(
                path_input::resolve(launch_cwd, &directory)?
                    .to_string_lossy()
                    .into_owned(),
            );
        }
    }
    for source in args
        .extension
        .iter_mut()
        .chain(&mut args.skill)
        .chain(&mut args.prompt_template)
        .chain(&mut args.theme)
    {
        if is_local_source(source) {
            *source = path_input::resolve(launch_cwd, &path_input::normalize(source)?)?
                .to_string_lossy()
                .into_owned();
        }
    }
    for path in &mut args.file_args {
        *path = crate::tools::read_path(launch_cwd, path)?
            .to_string_lossy()
            .into_owned();
    }
    Ok(())
}
/// A resource flag's value that names a file or folder here, not a package.
pub(crate) fn is_local_source(source: &str) -> bool {
    !["npm:", "git:", "github:", "http:", "https:", "ssh:", "builtin:"]
        .iter()
        .any(|prefix| source.trim().starts_with(prefix))
}
fn select(args: &mut Args, launch_cwd: &Path) -> Result<bool, Error> {
    Session::validate(args)?;
    let pick_session = args.resume && !args.no_session && args.session.is_none();
    if pick_session {
        let Some(path) = session_picker::select(args, None)? else {
            println!("No session selected");
            return Ok(false);
        };
        args.session = Some(std::path::absolute(path)?.to_string_lossy().into_owned());
        args.resume = false;
    }
    if !args.no_session
        && let Some(query) = args
            .fork
            .as_deref()
            .or(args.session.as_deref())
            .filter(|p| !p.contains(['/', '\\']) && !p.ends_with(".jsonl"))
        && let Some((path, other)) = Session::resolve_selector(args, launch_cwd, query)?
    {
        if let Some(other) = other
            && args.fork.is_none()
        {
            use std::io::Write;
            // A script's piped input is its prompt, never the answer. RPC keeps Pi's exchange.
            if args.mode.as_deref() != Some("rpc") && !io::stdin().is_terminal() {
                return Err(format!(
                    "Session found in different project: {other}\nTypo cannot ask whether to fork it, because the input is not a terminal. To copy it into this folder, use --fork {query} instead of --session."
                )
                .into());
            }
            println!("Session found in different project: {other}");
            eprint!("Fork this session into current directory? [y/N] ");
            io::stderr().flush()?;
            let mut answer = String::new();
            io::stdin().read_line(&mut answer)?;
            if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
                println!("Aborted.");
                return Ok(false);
            }
            args.session = None;
            args.fork = Some(path.to_string_lossy().into_owned());
        } else if args.fork.is_some() {
            args.fork = Some(path.to_string_lossy().into_owned());
        } else {
            args.session = Some(path.to_string_lossy().into_owned());
        }
    }
    Ok(true)
}

/// The provider to connect first (empty: let the user pick), set by the first-run choice.
pub(crate) static FIRST_RUN: std::sync::OnceLock<&str> = std::sync::OnceLock::new();

// Ask before creating a connection or starting provider background work.
// This preference never grants account consent or changes an existing session.
#[cfg(any(unix, windows))]
fn choose_startup_mode(args: &Args) -> Result<bool, Error> {
    if args.model.is_some() || args.provider.is_some() || !args.models.is_empty()
        || args.session.is_some() || args.session_id.is_some() || args.no_session
        || args.continue_session || args.resume || args.fork.is_some() || args.session_dir.is_some()
        || args.offline || args.agent.is_some() || !args.extension.is_empty()
        || !args.messages.is_empty() || !args.file_args.is_empty()
        || std::env::var_os("TYPO_SKIP_ONBOARDING").is_some()
        || std::env::var_os("PI_CODING_AGENT_DIR").is_some()
    {
        return Ok(true);
    }
    let Ok(settings) = resources::config(&resources::agent_dir()?, "settings.json") else {
        // A malformed file is reported by the loader. Never overwrite it.
        return Ok(true);
    };
    if !settings.is_object() || settings["freeModeAtStartup"].as_bool().is_some()
        || settings["defaultProvider"].is_string() || !settings["enabledModels"].is_empty()
    {
        return Ok(true);
    }
    const FREE: &str = "Free models with FreePi";
    crate::interactive::markdown::Markdown::startup(args.use_theme.as_deref().or(settings["theme"].as_str()));
    let _esc = crate::modal::esc_says("skip");
    let Some(choice) = session_picker::select_dialog_with_message(
        "How should Typo start?",
        Some("FreePi is free: it may use conversations for training. With your own account nothing goes to FreePi. Change it later in /settings: Free Mode at startup."),
        &[FREE, "My own account or API key"],
        None,
        false,
    )? else {
        // Not decided yet: open Typo anyway and ask again next time. Ctrl+C leaves.
        return Ok(!crate::modal::quit_requested());
    };
    let _ = FIRST_RUN.set(if choice == FREE { "free-pi" } else { "" });
    resources::update_global_settings(|global| {
        global["freeModeAtStartup"] = (choice == FREE).into();
        Ok(())
    })?;
    Ok(true)
}

pub(crate) fn open(args: &mut Args) -> Result<Option<Agent>, Error> {
    let launch_cwd = std::env::current_dir()?;
    // Before anything is saved: only now can a brand new install be told apart.
    if args.is_interactive(io::stdin().is_terminal(), io::stdout().is_terminal())
        && std::env::var_os("TYPO_SKIP_ONBOARDING").is_none()
        && std::env::var_os("PI_CODING_AGENT_DIR").is_none()
    {
        // Best effort: an agent folder that cannot be written is reported when it is read.
        let _ = resources::agent_dir().map(|dir| crate::permissions::mark_new_install(&dir));
    }
    resolve_launch_paths(args, &launch_cwd)?;
    if !select(args, &launch_cwd)? {
        return Ok(None);
    }
    let mut session = Session::open(args).map_err(|error| {
        // Pi's explicit session/fork openers report failures with an Error prefix,
        // unlike selector misses and existing-id conflicts, which are printed bare.
        let message = error.to_string();
        if (args.session.is_some() || args.fork.is_some())
            && !message.starts_with("No session found matching")
            && !message.starts_with("Session already exists with id")
            && !message.starts_with("Error:")
        {
            format!("Error: {message}").into()
        } else {
            error
        }
    })?;
    let tui = args.is_interactive(io::stdin().is_terminal(), io::stdout().is_terminal());
    let runtime_cwd = match &session {
        Some(_) if args.continue_session && args.session.is_none() => launch_cwd,
        Some(selected) if tui => {
            if interactive::enter_session_directory(selected, false)?.is_none() {
                return Ok(None);
            }
            std::env::current_dir()?
        }
        Some(selected) => selected.workspace()?,
        None => launch_cwd,
    };
    if let Some(name) = &args.name {
        if session.is_none() {
            session = Some(Session::memory(args.session_id.as_deref())?);
        }
        session
            .as_mut()
            .expect("initialized session")
            .rename(typo::normalize_session_name(name).ok_or("Empty session name")?)?;
    }
    #[cfg(any(unix, windows))]
    if tui && session.as_ref().is_some_and(|s| s.history.is_empty()) && !choose_startup_mode(args)? {
        return Ok(None);
    }
    resources::initialize_auth_storage();
    Agent::load_in(args, session, &runtime_cwd).map(Some)
}
