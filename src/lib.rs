//! Typo — fast, lightweight Rust coding-agent harness and embeddable SDK.
//!
//! Typo can be used either as a standalone CLI binary (`typo`) or embedded
//! directly inside Rust applications via the [`sdk`] module (re-exported at
//! the crate root as [`AgentBuilder`], [`AgentSession`], [`CustomTool`], and
//! [`StreamEvent`]).

extern crate self as typo;

mod accounts;
mod account_records;
mod agent;
pub mod aside;
mod audio_card;
mod image_render;
mod media;
mod media_file;
mod ollama;
mod mesh;
mod screenshot_tool;
mod video_card;
mod waveform;
mod agents_mode;
mod anthropic;
mod auth_command;
mod auto_update;
mod automation;
mod clock;
mod secret_command;
mod builtin_files;
mod dream;
pub mod journal;
mod guide;
mod deferred_tools;
mod fsutil;
mod hooks;
mod proc;
mod status_line;
mod trigger;
mod azure;
pub mod background_shells;
mod balance;
mod bedrock;
#[cfg(any(unix, windows))]
mod bug_report;
pub mod bus;
mod cache_stats;
mod idle_compaction;
mod idle_handoff;
mod cache_warmer;
mod canvas;
mod crew;
mod catalog;
mod claude_code;
mod chat_reasoning;
mod chatgpt_oauth;
mod classifier;
mod cli_help;
mod clipboard;
mod clipboard_command;
mod clipboard_image;
#[cfg(target_os = "linux")]
mod clipboard_native_linux;
mod cloudflare;
mod codemode;
mod codex_oauth;
mod codex_responses;
mod compaction;
mod connection;
mod context;
pub mod context_budget;
pub mod coordinator;
pub mod feedback;
mod copilot_oauth;
mod display_rows;
pub mod doc_panel;
mod edit;
#[cfg(any(unix, windows))]
mod editor;
#[cfg(any(unix, windows))]
mod editor_completion;
#[cfg(any(unix, windows))]
mod editor_layout;
#[cfg(any(unix, windows))]
mod editor_viewport;
mod events;
mod export;
mod extension_command;
mod extensions;
mod faux;
mod file_mutation;
mod footer;
pub mod freehand;
pub mod freepi;
mod fuzzy;
mod google;
pub mod decision;
pub mod harness;
pub mod hot_reload;
#[cfg(feature = "self-build")]
pub mod self_build;
pub mod permissions;
pub mod sound;
pub mod tasks_loop;
pub mod workflows;
mod ignore;
mod image;
mod image_generation;
mod input;
mod interactive;
mod keybinding_config;
#[cfg(any(unix, windows))]
mod keybindings;
#[cfg(any(unix, windows))]
mod keyboard_protocol;
mod kimi_oauth;
mod legacy_auth;
mod llama;
mod mcp;
mod meta_oauth;
mod mistral;
mod modal;
mod model_call;
mod model_config;
#[cfg(test)]
mod model_resolver_cases;
mod model_scope;
mod nested_calls;
mod oauth_http;
#[cfg(any(unix, windows))]
mod openrouter_oauth;
mod package_config;
mod package_docs;
mod package_glob;
mod package_resources;
mod package_startup;
mod packages;
mod path_input;
mod pi_messages;
mod plan_usage;
mod process_env;
mod provider;
mod provider_names;
mod radius_catalog;
mod radius_oauth;
mod read_tool;
mod request_line;
#[cfg(test)]
mod resource_loader_cases;
mod resource_paths;
mod resources;
mod responses;
mod retry;
pub mod acp_server;
mod rpc;
pub mod sdk;
mod search;
mod session;
mod session_list;
mod session_message;
#[cfg(any(unix, windows))]
mod session_picker;
mod session_tree;
pub mod shell;
pub mod skills;
mod spend_limit;
mod startup_session;
#[cfg_attr(not(test), allow(dead_code))]
mod stdin_buffer;
#[cfg(all(test, any(unix, windows)))]
mod stdin_buffer_cases;
mod stream;
mod stream_json;
pub mod subagent;
mod system_prompt;
mod system_theme;
mod templates;
#[cfg(any(unix, windows))]
mod terminal;
mod terminal_image;
mod terminal_palette;
mod thinking;
mod timp;
mod timp_proxy;
mod timp_command;
mod tool_arguments;
mod tool_history;
mod tools;
mod tools_manager;
#[cfg(any(unix, windows))]
mod transcript_search;
mod turn_input;
mod unicode;
mod upload;
#[cfg(all(test, any(unix, windows)))]
mod upstream_keys_cases;
#[cfg(test)]
mod upstream_test_adapter;
mod usage;
mod user_bash;
mod vertex_auth;
mod wheel_scroll;
mod width;
#[cfg(windows)]
mod windows_console;
#[cfg(any(unix, windows))]
mod working_indicator;
mod wrap;
mod xai_oauth;

#[cfg(not(any(unix, windows)))]
mod session_picker {
    use std::{
        io::{self, IsTerminal, Write},
        path::Path,
    };

    fn answer(prompt: &str) -> Result<Option<String>, crate::Error> {
        if !io::stdin().is_terminal() {
            return Ok(None);
        }
        eprint!("{prompt}");
        io::stderr().flush()?;
        let mut line = String::new();
        if io::stdin().read_line(&mut line)? == 0 {
            return Ok(None);
        }
        Ok(Some(line.trim().to_owned()))
    }

    pub fn confirm(prompt: &str) -> Result<bool, crate::Error> {
        Ok(answer(&format!("{prompt} [y/N] "))?.is_some_and(|answer| {
            answer.eq_ignore_ascii_case("y") || answer.eq_ignore_ascii_case("yes")
        }))
    }
    pub fn select_trust(cwd: &Path, current: Option<bool>) -> Result<Option<bool>, crate::Error> {
        if !io::stdin().is_terminal() {
            return Ok(None);
        }
        let cwd = cwd.canonicalize()?;
        let dir = crate::resources::agent_dir()?;
        let store = crate::resources::config(&dir, "trust.json")?;
        let saved = crate::resources::saved_trust(&store, &cwd)?;
        eprintln!("Project trust\n{}", cwd.display());
        if let Some((path, trusted)) = saved {
            eprintln!(
                "Saved decision: {} ({})",
                if trusted { "trusted" } else { "untrusted" },
                path.display()
            );
        }
        if let Some(trusted) = current {
            eprintln!(
                "Current session: {}",
                if trusted { "trusted" } else { "untrusted" }
            );
        }
        if current.is_none() {
            eprintln!("Is this a project you created or trust? Trusting it lets Typo run what is in it, and turns on /undo.");
            for (title, lines) in crate::session_picker::trust_sections(&cwd, crate::session_picker::trust_summary_lines(&cwd)) {
                eprintln!("{title}");
                for line in lines {
                    eprintln!("  {line}");
                }
            }
        }
        let options = crate::session_picker::trust_options(&cwd, current);
        for (index, (_, _, label)) in options.iter().enumerate() {
            eprintln!("  {}. {label}", index + 1);
        }
        while let Some(selection) = answer("Choose an option (Enter to cancel): ")? {
            if selection.is_empty() {
                return Ok(None);
            }
            if let Some((path, trusted, _)) = selection
                .parse::<usize>()
                .ok()
                .and_then(|index| index.checked_sub(1))
                .and_then(|index| options.get(index))
            {
                if let Some(path) = path {
                    crate::resources::save_project_trust(&dir, &cwd, path, *trusted)?;
                }
                return Ok(Some(*trusted));
            }
            eprintln!("Enter a number from 1 to {}.", options.len());
        }
        Ok(None)
    }
    fn choose(
        title: &str,
        labels: &[String],
        indices: &[usize],
        current: Option<usize>,
        allow_save: bool,
    ) -> Result<Option<(usize, bool)>, crate::Error> {
        if !io::stdin().is_terminal() || indices.is_empty() {
            return Ok(None);
        }
        eprintln!("{title}");
        for (number, &index) in indices.iter().enumerate() {
            let marker = if Some(index) == current { "*" } else { " " };
            let label: String = labels[index].chars().filter(|c| !c.is_control()).collect();
            eprintln!(" {marker} {}. {label}", number + 1);
        }
        let prompt = if allow_save {
            "Choose a number (append s to save as default, Enter to cancel): "
        } else {
            "Choose a number (Enter to cancel): "
        };
        while let Some(selection) = answer(prompt)? {
            if selection.is_empty() {
                return Ok(None);
            }
            let (number, save) = match selection.strip_suffix('s') {
                Some(number) if allow_save => (number.trim_end(), true),
                _ => (selection.as_str(), false),
            };
            if let Some(&index) = number
                .parse::<usize>()
                .ok()
                .and_then(|index| index.checked_sub(1))
                .and_then(|index| indices.get(index))
            {
                return Ok(Some((index, save)));
            }
            eprintln!("Enter a number from 1 to {}.", indices.len());
        }
        Ok(None)
    }

    pub fn select_fork(messages: &[(&str, String)]) -> Result<Option<usize>, crate::Error> {
        let labels: Vec<_> = messages
            .iter()
            .map(|(_, text)| {
                text.lines()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .take(100)
                    .collect()
            })
            .collect();
        let indices: Vec<_> = (0..labels.len()).rev().collect();
        Ok(
            choose("Fork from a user message", &labels, &indices, None, false)?
                .map(|(index, _)| index),
        )
    }
    pub fn select_thinking(
        labels: &[String],
        current: Option<usize>,
    ) -> Result<Option<(usize, bool)>, crate::Error> {
        let indices: Vec<_> = (0..labels.len()).collect();
        choose("Thinking level", labels, &indices, current, true)
    }
    pub fn select_model(
        labels: &[String],
        scoped: &[bool],
        query: &str,
        current: Option<usize>,
    ) -> Result<Option<(usize, bool)>, crate::Error> {
        let query = query.to_lowercase();
        let words = crate::fuzzy::tokens(&query);
        let mut indices: Vec<_> = labels
            .iter()
            .enumerate()
            .filter_map(|(index, label)| {
                let label = label.to_lowercase();
                let score = crate::fuzzy::score_tokens(&label, &words)?;
                Some((index, score))
            })
            .collect();
        indices
            .sort_by_key(|&(index, score)| (!scoped.get(index).copied().unwrap_or(false), score));
        let indices: Vec<_> = indices.into_iter().map(|(index, _)| index).collect();
        if indices.is_empty() && io::stdin().is_terminal() {
            eprintln!("No matching models.");
        }
        choose("Select model", labels, &indices, current, true)
    }
    pub fn select(
        args: &typo::Args,
        _: Option<&mut crate::agent::Agent>,
    ) -> Result<Option<std::path::PathBuf>, crate::Error> {
        let scope = ["Current folder".into(), "All folders".into()];
        let Some((scope, _)) = choose(
            "Select session folder scope",
            &scope,
            &[0, 1],
            Some(0),
            false,
        )?
        else {
            return Ok(None);
        };
        let items = crate::session_list::scan(args, scope == 1)?;
        if items.is_empty() {
            eprintln!("No matching sessions.");
            return Ok(None);
        }
        let labels: Vec<_> = items
            .iter()
            .map(|item| {
                let title = if !item.name.is_empty() {
                    item.name.as_str()
                } else if !item.first.is_empty() {
                    item.first.as_str()
                } else {
                    "(no messages)"
                };
                format!(
                    "{} · {}",
                    title.chars().take(100).collect::<String>(),
                    item.cwd
                )
            })
            .collect();
        while let Some(query) = answer("Search sessions (Enter to list all): ")? {
            let query = query.to_lowercase();
            let indices: Vec<_> = items
                .iter()
                .enumerate()
                .filter(|(_, item)| {
                    query
                        .split_whitespace()
                        .all(|word| crate::fuzzy::score_word(&item.search, word).is_some())
                })
                .map(|(index, _)| index)
                .collect();
            if !indices.is_empty() {
                return Ok(choose("Select session", &labels, &indices, None, false)?
                    .map(|(index, _)| items[index].path.clone()));
            }
            eprintln!("No matching sessions.");
        }
        Ok(None)
    }
}

pub type Error = Box<dyn std::error::Error>;

/// What stops part of Typo from working, said once at start: rules that refuse every tool,
/// hooks that are not installed as written, and `mcp.json` files that could not be used.
pub(crate) fn start_problems(agent: &agent::Agent) -> Vec<String> {
    #[cfg(any(unix, windows))]
    let settings = interactive::settings::file_problems(&agent.settings.shell.cwd, agent.prompt_resources.project_files_trusted);
    #[cfg(not(any(unix, windows)))]
    let settings: Vec<String> = Vec::new();
    // The project's file was only read if it is trusted.
    let harnesses = resources::agent_dir().map(|dir| {
        let trusted = agent.prompt_resources.project_files_trusted;
        harness::HarnessRegistry::load(&agent.settings.shell.cwd, &dir, trusted).problems().to_vec()
    });
    agent.permissions.broken.iter().chain(&agent.permissions.warnings).cloned()
        .chain(agent.prompt_resources.hooks.warnings.iter().map(|warning| format!("hooks: {warning}")))
        .chain(mcp_config_errors(agent))
        .chain(settings)
        .chain(agent.prompt_resources.coordinators.warnings())
        .chain(harnesses.unwrap_or_default())
        .collect()
}

/// The `mcp.json` entries that could not be used. The other MCP errors come from extensions,
/// which have already been reported.
pub(crate) fn mcp_config_errors(agent: &agent::Agent) -> impl Iterator<Item = String> + use<> {
    let errors = agent.mcp_view().1.into_iter();
    errors.filter(|error| error.contains("mcp.json")).map(|error| format!("config error: {error}"))
}

/// Wait, within limits, for what must not be cut in half. Every way out of the process comes here.
/// Hold the answer until the process ends.
#[must_use]
pub(crate) fn finish_before_exit() -> impl Drop {
    #[cfg(any(unix, windows))]
    interactive::panel::finish_commit_before_exit();
    oauth_http::finish_renewals()
}

/// `std::process::exit`, after `finish_before_exit`.
pub(crate) fn exit(code: i32) -> ! {
    let _ending = finish_before_exit();
    std::process::exit(code)
}

/// `exit` for a second signal: whatever still runs is killed, but only after what must not be cut
/// in half, which may need one of those commands.
#[cfg(unix)]
pub(crate) fn exit_now(code: i32) -> ! {
    let _ending = finish_before_exit();
    proc::kill_running();
    background_shells::manager().stop_all_reporting();
    std::process::exit(code)
}

/// How long a signalled server waits for a client that takes none of its output.
#[cfg(unix)]
pub(crate) const CLIENT_STALL: std::time::Duration = std::time::Duration::from_secs(3);

/// The signal thread of `--mode rpc`, `typo acp` and `typo mcp serve`. `first` starts the
/// shutdown and returns false once one is already under way: then the process ends at once.
/// `first` must not block, or that second signal is never seen.
#[cfg(unix)]
pub(crate) fn stop_on_signals(
    name: &str,
    kinds: &[i32],
    mut first: impl FnMut(i32) -> bool + Send + 'static,
) -> io::Result<signal_hook::iterator::Handle> {
    oauth_http::signals::handle(kinds);
    let mut signals = signal_hook::iterator::Signals::new(kinds)?;
    let handle = signals.handle();
    std::thread::Builder::new().name(name.into()).spawn(move || {
        for signal in signals.forever() {
            if !first(signal) {
                exit_now(128 + signal);
            }
        }
    })?;
    Ok(handle)
}

/// Run a read that may block on a thread: a signal does not interrupt a blocked read.
#[cfg_attr(not(unix), allow(unused_variables))]
fn unless_signalled<T: Send + 'static>(
    agent: &mut agent::Agent,
    // Said once on stderr if it takes long: a caller that leaves its input open looks like a hang.
    waiting: Option<&str>,
    read: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Error> {
    let (sent, received) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sent.send(read());
    });
    let started = std::time::Instant::now();
    let mut waiting = waiting;
    loop {
        match received.recv_timeout(std::time::Duration::from_millis(50)) {
            Ok(value) => return Ok(value),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(error) => return Err(error.into()),
        }
        if started.elapsed().as_secs() >= 5
            && let Some(text) = waiting.take()
        {
            eprintln!("{text}");
        }
        #[cfg(unix)]
        if terminal::process_signal() != 0 {
            agent.shutdown_mcp();
            background_shells::manager().stop_all_reporting();
            exit(128 + terminal::process_signal());
        }
    }
}

/// Said by name here; creating a session in a file only reports "File exists".
fn session_folder_is_a_folder(flag: Option<&str>) -> Result<(), Error> {
    let named = flag
        .map(|dir| ("--session-dir", dir.to_owned()))
        .into_iter()
        .chain(["TYPO_SESSION_DIR", "PI_CODING_AGENT_SESSION_DIR"].into_iter().filter_map(|name| {
            std::env::var(name).ok().map(|dir| (name, dir))
        }))
        .find(|(_, dir)| !dir.is_empty());
    if let Some((name, dir)) = named
        && std::fs::metadata(path_input::normalize(&dir)?).is_ok_and(|found| !found.is_dir())
    {
        return Err(format!("Error: {name}: {dir} is not a folder. Name a folder.").into());
    }
    Ok(())
}
pub use json::{JsonValue, object};
pub use sdk::{AgentBuilder, AgentSession, CustomTool, PromptResponse, StreamEvent};

use std::collections::BTreeMap;
use std::io::{self, IsTerminal, Read};
use std::process::ExitCode;

/// A subcommand written after a flag would be sent to the model as a prompt. Only these
/// pairs are unmistakably commands; anything else stays a prompt.
fn misplaced_subcommand(words: &[String]) -> Option<&str> {
    let [command, verb, ..] = words else { return None };
    let verbs: &[&str] = match command.as_str() {
        "cron" => &["add", "create", "list", "ls", "show", "run", "pause", "disable", "resume", "enable", "delete", "remove", "rm", "logs"],
        "trigger" => &["add", "list", "ls", "rm", "remove", "delete", "fire", "test", "serve", "install", "uninstall", "status"],
        "mcp" => &["list", "login", "logout", "add", "remove", "bus-bridge"],
        "secret" => &["set", "list", "ls", "rm", "remove", "delete", "get", "run", "path"],
        "extension" | "extensions" => &["new", "list", "check"],
        "auth" => &["check", "print-api-key", "print-bearer-token"],
        _ => return None,
    };
    verbs.contains(&verb.as_str()).then_some(command.as_str())
}

fn run_args(mut args: Args) -> Result<(), Error> {
    let diagnostics = args
        .diagnostics()
        .map(|(level, message)| format!("{level}: {message}"));
    if !args.errors.is_empty() {
        return Err(diagnostics.collect::<Vec<_>>().join("\n").into());
    }
    for warning in diagnostics {
        eprintln!("{warning}");
    }
    if let Some(command) = misplaced_subcommand(&args.messages) {
        return Err(format!("`{command}` is a command: put it first, as in `typo {command} {}`. To send these words as a prompt, quote them as one argument.", args.messages[1]).into());
    }
    if args.version {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args.describe {
        println!("{}", describe_cli().dump());
        return Ok(());
    }
    if let Some(input) = &args.export {
        let path = export::file(input, args.messages.first().map(String::as_str), &args)
            .map_err(|error| format!("Error: {error}"))?;
        println!("Exported to: {}", path.display());
        return Ok(());
    }
    if args.mode.as_deref() == Some("rpc") && !args.file_args.is_empty() {
        return Err("Error: @file arguments are not supported in RPC mode".into());
    }
    session::Session::validate(&args).map_err(|error| format!("Error: {error}"))?;
    if let Some(name) = &args.name
        && normalize_session_name(name).is_none()
    {
        return Err("Error: --name requires a non-empty value".into());
    }
    if args.import_source.is_some() && !args.help
        && !args.is_interactive(io::stdin().is_terminal(), io::stdout().is_terminal())
    {
        return Err("Use --import in an interactive terminal to choose a session.".into());
    }
    let migrated_credentials = legacy_auth::migrate();
    session::migrate_agent_root_sessions();
    let interactive = args.is_interactive(io::stdin().is_terminal(), io::stdout().is_terminal());
    let report_migration = |message: &str| println!("{message}");
    resources::migrate_managed_binaries(report_migration);
    keybinding_config::migrate();
    resources::migrate_legacy_prompt_directories(report_migration);
    if args.help {
        resources::initialize_auth_storage();
        let flags = std::env::current_dir()
            .map_err(Error::from)
            .and_then(|cwd| resources::Resources::for_session(&cwd, &args))
            .and_then(|resources| extensions::Extensions::help(&resources, &args));
        let help = include_str!("help.txt");
        if io::stdout().is_terminal() {
            print!("{}", cli_help::render(help, interactive::terminal_width()));
        } else {
            print!("{help}");
        }
        match flags {
            Ok(text) => print!("{text}"),
            Err(error) => eprintln!("Unable to list extension flags: {error}"),
        }
        return Ok(());
    }
    if let Err(error) = std::env::current_dir() {
        return Err(format!(
            "The current folder no longer exists or cannot be read ({error}). Change to another folder and run typo again."
        )
        .into());
    }
    // A missing `--skill` path is a warning, as in Pi; these two are refused.
    for (flag, paths) in [("--prompt-template", &args.prompt_template), ("--theme", &args.theme)] {
        for path in paths {
            if startup_session::is_local_source(path)
                && !path_input::resolve(&std::env::current_dir()?, &path_input::normalize(path)?)?.exists()
            {
                return Err(format!("Error: {flag} path does not exist: {path}").into());
            }
        }
    }
    if let Some(query) = &args.list_models {
        resources::initialize_auth_storage();
        let mut resources = resources::Resources::for_session(&std::env::current_dir()?, &args)?;
        extensions::Extensions::prepare_providers(&mut resources, &args)?;
        return catalog::list(query.as_deref(), &resources.providers());
    }
    let deprecation_warnings = if interactive {
        resources::deprecated_extension_directories()
    } else {
        Vec::new()
    };
    if args.mode.as_deref() == Some("acp") {
        resources::initialize_auth_storage();
        return acp_server::run(args);
    }
    if let Ok(agent_dir) = resources::agent_dir() {
        let _ = freepi::credentials::save_attribution(
            &agent_dir,
            args.referral_code.as_deref(),
            args.signup_src.as_deref(),
        );
        if let Some(ref code) = args.redeem {
            let after_sign_in = || {
                freepi::redeem_after_sign_in(code);
                println!("FreePi code {code} will be redeemed once you sign in with /login.");
            };
            if let Some(cred) = freepi::credentials::load_credential(&agent_dir, &freepi::base_url()) {
                match freepi::api::redeem_code(&freepi::base_url(), &cred.token, code) {
                    Ok(val) => {
                        let added = val["credits_added"]
                            .as_i64()
                            .map(freepi::credits::format_number)
                            .unwrap_or_else(|| "credits".into());
                        println!("Redeemed FreePi code {code}: +{added} credits added.");
                    }
                    Err(e) if e.to_string().contains("(guest_login_required)") => after_sign_in(),
                    Err(e) => eprintln!("Failed to redeem FreePi code {code}: {e}"),
                }
            } else {
                after_sign_in();
            }
        }
    }
    if let Ok(dir) = resources::agent_dir()
        && let Ok(settings) = resources::config(&dir, "settings.json")
    {
        freepi::shield::set_enabled(settings["freepiSecretShield"] == true);
    }
    if !args.no_session && !args.help {
        session_folder_is_a_folder(args.session_dir.as_deref())?;
    }
    let Some(mut agent) = startup_session::open(&mut args)? else {
        return Ok(());
    };
    if let Some(ref sess) = agent.session
        && let Some(id) = sess.header["id"].as_str()
    {
        freepi::set_session_id(id);
    }
    agent.publish_freepi_history();
    // Only an extension that adds resources can add a theme later.
    if let Some(name) = &args.use_theme
        && !agent.has_theme(name)
    {
        agent.shutdown_mcp();
        return Err(format!("Error: No theme \"{name}\". Use a built-in theme such as obsidian, dark or light, or load its file with --theme.").into());
    }
    // The terminal lists these at start; print mode has nowhere else to show them.
    if !interactive && args.mode.as_deref() != Some("rpc") {
        for diagnostic in agent.prompt_resources.skills.diagnostics() {
            if diagnostic.message.starts_with("skill path ") {
                eprintln!("Warning: {}: {}", diagnostic.message, diagnostic.path.display());
            }
        }
    }
    // The terminal shows these in its transcript.
    if !interactive {
        let models = resources::agent_dir().and_then(|dir| resources::config(&dir, "models.json"));
        let models = models.err().map(|error| format!("models.json error: {error}"));
        for problem in start_problems(&agent).into_iter().chain(models) {
            eprintln!("Warning: {problem}");
        }
    }
    let freepi_active = agent.connection.as_ref().is_some_and(|c| freepi::is_freepi_provider(&c.provider));
    freepi::set_active(freepi_active);
    freepi::set_interactive(interactive && args.mode.as_deref() != Some("rpc"));
    if freepi_active {
        freepi::refresh_session_async(args.offline);
    }
    if args.mode.as_deref() == Some("rpc") {
        catalog::refresh_background(&agent.prompt_resources.providers, args.offline);
        return rpc::run(args, agent);
    }
    let json_mode = args.mode.as_deref() == Some("json");
    let mut sink = events::Events::new(json_mode);
    sink.from_client = true;
    // Print mode has no Ctrl+C path of its own, so SIGINT aborts in-flight
    // work and exits 130 exactly like SIGTERM/SIGHUP. Installed before stdin is read:
    // a signal there must still stop the MCP servers that are already running.
    #[cfg(unix)]
    let _signal_handle = if interactive {
        None
    } else {
        Some(terminal::install_signal_handler(
            std::sync::Arc::new(std::sync::Mutex::new(sink.cancel.clone())),
            true,
        )?)
    };
    let mut stdin = Vec::new();
    if !io::stdin().is_terminal() {
        let waiting = "Waiting for the end of the piped input. If there is none, add `< /dev/null` to the command.";
        stdin = unless_signalled(&mut agent, Some(waiting), || {
            let mut bytes = Vec::new();
            io::stdin().read_to_end(&mut bytes).map(|_| bytes)
        })??;
    }
    // An @file may be a pipe that nothing has written to yet.
    let files = args.file_args.clone();
    for file in &files {
        if let Some(why) = agent.permissions.withheld("read", std::path::Path::new(file)) {
            agent.shutdown_mcp();
            return Err(format!("Error: {why} Nothing was sent.").into());
        }
    }
    let (file_text, mut images) = unless_signalled(&mut agent, None, move || {
        input::attachments(&files).map_err(|error| error.to_string())
    })??;
    let prompts = input::prompts(
        String::from_utf8_lossy(&stdin).trim_matches(ecmascript_whitespace),
        &file_text,
        std::mem::take(&mut args.messages),
    );
    if interactive {
        #[cfg(any(unix, windows))]
        if !deprecation_warnings.is_empty() {
            for warning in deprecation_warnings {
                println!("Warning: {warning}");
            }
            println!("\nMove your extensions to the extensions/ directory.");
            println!(
                "Migration guide: https://github.com/earendil-works/pi/blob/main/packages/coding-agent/CHANGELOG.md#extensions-migration"
            );
            println!(
                "Documentation: https://github.com/earendil-works/pi/blob/main/packages/coding-agent/docs/extensions.md"
            );
            println!();
            terminal::Terminal::acknowledge_startup("Press any key to continue...")?;
        }
        return interactive::run(agent, &args, prompts, images, &migrated_credentials);
    }
    // The chat shows this at startup; a script's run says it on stderr. A resumed conversation
    // whose model is gone goes on quietly here, as in Pi.
    if let Some(message) = agent.model_fallback_message.as_ref().filter(|message| message.starts_with("Your default model")) {
        eprintln!("Warning: {message}");
    }
    if json_mode {
        let header = sink.emit(match &agent.session {
            Some(s) => s.header.clone(),
            None => session::memory_header(args.session_id.as_deref())?,
        });
        if sink.reader_gone() {
            return Ok(());
        }
        header?
    }
    let started = agent.session_event(
        json::object! {"type":"session_start",reason:"startup"},
        &sink,
    );
    // A signal that aborts a slow session_start hook still runs shutdown and exits 130.
    if terminal::process_signal() == 0 {
        started?;
    }
    agent.warn_unknown_tools(&args);
    let result = (|| {
        let mut last_assistant_failure: Option<String> = None;
        let mut prompt_result = |result: Result<(), Error>| match result {
            Err(error) if error.is::<agent::AssistantFailure>() => {
                last_assistant_failure = Some(error.to_string());
                Ok(())
            }
            Ok(()) => {
                last_assistant_failure = None;
                Ok(())
            }
            result => result,
        };
        prompt_result(agent.run_triggered_messages(&mut sink))?;
        let asked = !prompts.is_empty();
        // The model would only guess at what `/undo` or `/new` does.
        if let Some(command) = prompts.iter().find_map(|prompt| agent.terminal_only_command(prompt)) {
            return Err(editor_completion::terminal_only(command, false).into());
        }
        for prompt in prompts {
            // After Ctrl+C/SIGTERM, don't start the next prompt (or its submit hooks).
            // Nor after the spending limit stopped one.
            if terminal::process_signal() != 0 || agent.spend_stopped().is_some() {
                break;
            }
            agent.finish_print_followups(&mut sink, false)?;
            prompt_result(
                agent
                    .prompt(prompt, std::mem::take(&mut images), &mut sink)
                    .map(|_| ()),
            )?;
            // The last reply in the history answers something older: print nothing and fail.
            if agent.prompt_blocked {
                return Err("The prompt was not sent to the model.".into());
            }
        }
        if let Some(said) = agent.spend_stopped() {
            // What the model already wrote is printed; then the reason, and its own exit code.
            if !json_mode && let Some(session) = &agent.session {
                let history = session.projected_messages()?;
                let written = history.iter().rev().take_while(|m| m["role"] != "user")
                    .filter(|m| m["role"] == "assistant" && m["stopReason"] != "error")
                    .find(|m| m["content"].members().any(|b| b["type"] == "text"));
                for block in written.iter().flat_map(|m| m["content"].members()).filter(|b| b["type"] == "text") {
                    println!("{}", crate::unicode::replace_lone(block["text"].as_str().unwrap_or_default()));
                }
            }
            return Err(spend_limit::Stopped(said).into());
        }
        // Scripts read the exit code, so a run that ends in an error fails in JSON mode too.
        // Pi exits 0 there. A run that recovered after a retry ends in its answer, and a
        // saved session opened without a question has not failed now.
        if json_mode && !asked && last_assistant_failure.is_none() {
            return Ok(());
        }
        if let Some(session) = &agent.session {
            let history = session.projected_messages()?;
            if let Some(message) = history.last().filter(|m| m["role"] == "assistant") {
                if let Some(reason @ ("error" | "aborted")) = message["stopReason"].as_str() {
                    // Plain text output says what the chat says. JSON keeps the provider's words.
                    let plain = (!json_mode && reason == "error")
                        .then(|| interactive::transcript::print_failure(message, interactive::endpoint(&agent).as_ref()))
                        .flatten()
                        .filter(|s| !s.is_empty());
                    return Err(plain.as_deref().or(message["errorMessage"]
                        .as_str())
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("Request {reason}"))
                        .into());
                }
                let cut_off_at_limit = message["stopReason"] == "length";
                if cut_off_at_limit && !answered(message) {
                    return Err(OUTPUT_LIMIT.into());
                }
                for block in message["content"].members().filter(|b| !json_mode && b["type"] == "text") {
                    println!("{}", crate::unicode::replace_lone(block["text"].as_str().unwrap_or_default()));
                }
                // Printing a cut-off reply alone presents it as the whole answer. Say that it may
                // not be, on stderr so the answer on stdout stays usable as it is. The exit stays
                // 0: `length` is not a failed request in Pi, and tests/events.rs `settled()`
                // holds Typo to that, so only the notice is new.
                if cut_off_at_limit && asked {
                    eprintln!("{OUTPUT_LIMIT_PARTIAL}");
                }
            } else if let Some(cut_off) = history
                .last()
                .is_none_or(|m| m["role"] != "custom")
                .then(|| truncated_attempt_kept_from_the_model(session.branch_entries()))
                .flatten()
            {
                // Recovery hides a cut-off reply from the model before it finds out whether it
                // can compact, and gives up with the reply already hidden when it cannot. The
                // text still belongs to whoever asked, so a run never ends silently: without
                // this, a long reply in a short session prints nothing and reports nothing.
                if !answered(&cut_off) {
                    return Err(OUTPUT_LIMIT.into());
                }
                for block in cut_off["content"].members().filter(|b| !json_mode && b["type"] == "text") {
                    println!("{}", crate::unicode::replace_lone(block["text"].as_str().unwrap_or_default()));
                }
                // Hidden or not, the limit cut this reply short: report it as the branch above does.
                if asked {
                    eprintln!("{OUTPUT_LIMIT_PARTIAL}");
                }
            } else if let Some(err) = last_assistant_failure
                // An extension that answers a failed turn with its own
                // message has the last word, as in Pi.
                && history.last().is_none_or(|m| m["role"] != "custom")
            {
                return Err(err.into());
            }
        } else if let Some(err) = last_assistant_failure {
            return Err(err.into());
        }
        Ok(())
    })();
    let result = result.and(agent.session_event(
        json::object! {"type":"session_shutdown",reason:"quit"},
        &sink,
    ));
    let result = result.and(agent.finish_print_followups(&mut sink, true));
    // Agents end with this run: say which, and keep it for the next time the session is opened.
    for name in agent.subagents.running_names() {
        let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("Stopped background agent {name} because typo is exiting.\n"));
    }
    agent.note_agents_stopped_by_close();
    // Upstream print mode disposes, then exits 129 (SIGHUP) / 130 (SIGINT) /
    // 143 (SIGTERM).
    #[cfg(unix)]
    {
        let signal = terminal::process_signal();
        if signal != 0 {
            background_shells::manager().stop_all_reporting();
            agent.close_claude();
            exit(128 + signal);
        }
    }
    // `--mode json | head -1`: the run stopped because nobody reads it, and it was cleaned up.
    if sink.reader_gone() {
        return Ok(());
    }
    result
}

/// Run the full `typo` CLI using the current process arguments.
pub fn run_cli() -> ExitCode {
    quiet_closed_pipes();
    // `std::env::args()` panics on non-UTF-8 arguments; convert explicitly so
    // a bad byte reports an error instead of exiting 101.
    match utf8_arguments(std::env::args_os().skip(1)) {
        Ok(arguments) => run_cli_with(arguments),
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

/// `println!` panics when the reader has gone (`typo cron list | head -1`). That ends the
/// program quietly with success, as `--list-models` does. Output that cannot be written for
/// another reason, such as a full disk, is an error on one line. Every other panic is unchanged.
fn quiet_closed_pipes() {
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // ponytail: matches the standard library's message and the Unix "Broken pipe" text;
        // another platform's wording keeps the ordinary panic.
        // On a terminal the ordinary panic goes on, which puts the terminal's settings back.
        let unwritten = info.payload().downcast_ref::<String>().and_then(|text| unwritten(text))
            .filter(|cause| cause.contains("Broken pipe") || !io::stdout().is_terminal());
        match unwritten {
            Some(cause) if std::thread::current().name() == Some("main") => {
                background_shells::manager().stop_all();
                if cause.contains("Broken pipe") {
                    exit(0);
                }
                // `eprintln!` would panic again where that is what cannot be written.
                let _ = io::Write::write_fmt(&mut io::stderr(), format_args!("Error: could not write the output: {cause}\n"));
                exit(1);
            }
            Some(cause) if cause.contains("Broken pipe") => {}
            _ => report(info),
        }
    }));
}

/// Why `println!` or `eprintln!` failed, from its panic message.
fn unwritten(panic: &str) -> Option<&str> {
    panic.strip_prefix("failed printing to std")?.split_once(": ").map(|(_, cause)| cause)
}

/// The arguments as strings, or an error naming the first bad one by position only: echoing it
/// could print part of an `--api-key` value or pass terminal control characters through.
fn utf8_arguments(arguments: impl IntoIterator<Item = std::ffi::OsString>) -> Result<Vec<String>, String> {
    arguments
        .into_iter()
        .enumerate()
        .map(|(i, argument)| {
            argument
                .into_string()
                .map_err(|_| format!("Error: argument {} is not valid UTF-8", i + 1))
        })
        .collect()
}

/// `typo logout` takes nothing: a mistyped or `--help` argument must not sign anyone out.
fn logout(args: &[String]) -> Result<ExitCode, Error> {
    if asks_help(args) {
        println!("Usage: typo logout\n\nSign out of your FreePi account on this computer and end its sessions.");
        return Ok(ExitCode::SUCCESS);
    }
    takes_at_most(args, 0, "typo logout")?;
    let said = freepi::auth::run_logout(&resources::agent_dir()?)?;
    println!("{said}");
    Ok(ExitCode::SUCCESS)
}

/// Whether a command's arguments ask for its help, so it must not act.
pub(crate) fn asks_help(args: &[String]) -> bool {
    args.iter().any(|a| a == "-h" || a == "--help")
}

/// Refuse a command's extra arguments before it changes anything.
pub(crate) fn takes_at_most(args: &[String], count: usize, command: &str) -> Result<(), Error> {
    match args.get(count) {
        Some(extra) => Err(format!("Unexpected argument \"{extra}\" for `{command}`. Nothing was changed.").into()),
        None => Ok(()),
    }
}

/// Run the full `typo` CLI with an explicit argument list (excluding argv[0]).
pub fn run_cli_with(arguments: impl IntoIterator<Item = String>) -> ExitCode {
    let arguments = arguments.into_iter().collect::<Vec<_>>();
    #[cfg(unix)]
    if let [name, rest @ ..] = arguments.as_slice()
        && name == timp_proxy::WATCHER
    {
        return timp_proxy::run_watcher(rest);
    }
    process_env::configure(&arguments);
    if arguments.first().is_none_or(|arg| arg != "auth") {
        packages::cleanup_on_startup();
    }
    let mut args = arguments.into_iter().peekable();
    let result = if args.peek().is_some_and(|arg| {
        matches!(
            arg.as_str(),
            "install" | "remove" | "uninstall" | "list" | "update"
        )
    }) {
        packages::run(args.collect())
    } else if args.peek().is_some_and(|arg| arg == "extension" || arg == "extensions") {
        args.next();
        extension_command::run(args.collect())
    } else if args.peek().is_some_and(|arg| arg == "mcp") {
        args.next();
        mcp::run(args.collect())
    } else if args.peek().is_some_and(|arg| arg == "preview") {
        args.next();
        media::cli(args.collect()).map(|_| ExitCode::SUCCESS)
    } else if args.peek().is_some_and(|arg| arg == "config") {
        args.next();
        package_config::run(args.collect())
    } else if args.peek().is_some_and(|arg| arg == "auth") {
        args.next();
        auth_command::run(args.collect())
    } else if args.peek().is_some_and(|arg| arg == "timp") {
        args.next();
        timp_command::run(args.collect())
    } else if args.peek().is_some_and(|arg| arg == "secret") {
        args.next();
        secret_command::run(args.collect())
    } else if args.peek().is_some_and(|arg| arg == "trigger") {
        args.next();
        trigger::run(args.collect())
    } else if args.peek().is_some_and(|arg| arg == "cron") {
        args.next();
        automation::run(args.collect())
    } else if args.peek().is_some_and(|arg| arg == "dream") {
        args.next();
        dream::run(args.collect())
    } else if args.peek().is_some_and(|arg| arg == "journal") {
        args.next();
        journal::run(args.collect())
    } else if args.peek().is_some_and(|arg| arg == "guide") {
        args.next();
        guide::run(args.collect())
    } else if args.peek().is_some_and(|arg| arg == "harnesses") {
        args.next();
        harness::run_cli(args.collect())
    } else if args.peek().is_some_and(|arg| arg == "panel") {
        args.next();
        // `typo panel [section] [options]`: a session that starts with the panel open.
        let section = args.next_if(|arg| !arg.starts_with('-')).unwrap_or_default();
        if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
            Err("typo panel needs a terminal.".into())
        } else {
            interactive::panel::open_first(&section)
                .and_then(|()| run_args(parse_args(args)))
                .map(|()| ExitCode::SUCCESS)
        }
    } else if args.peek().is_some_and(|arg| arg == "classify") {
        args.next();
        decision::run_cli(&args.collect::<Vec<_>>())
    } else if args.peek().is_some_and(|arg| arg == "acp") {
        args.next();
        acp_server::run_cli(&args.collect::<Vec<_>>())
    } else if args.peek().is_some_and(|arg| arg == "workflow") {
        args.next();
        workflows::run_cli(args.collect())
    } else if args.peek().is_some_and(|arg| arg == "logout") {
        args.next();
        logout(&args.collect::<Vec<_>>())
    } else {
        run_args(parse_args(args)).map(|()| ExitCode::SUCCESS)
    };
    // Background commands have their own process groups: whatever started them, they
    // end with this process.
    background_shells::manager().stop_all_reporting();
    timp_proxy::stop();
    // Said before anything is held: `eprintln!` ends the process itself when nobody reads it.
    let code = match result {
        Ok(code) => code,
        // Ctrl+C at a first-start question: leave without a message.
        Err(_) if modal::quit_requested() => ExitCode::SUCCESS,
        Err(e) => {
            // An error can quote a provider's answer, which must not drive the terminal.
            eprintln!("{}", interactive::strip_ansi_and_controls(&e.to_string(), true));
            if e.is::<spend_limit::Stopped>() {
                ExitCode::from(spend_limit::EXIT_CODE)
            } else {
                ExitCode::FAILURE
            }
        }
    };
    // Commands still being waited for end too, such as a `!command` key that `/provider` looked
    // up in the background.
    let _ending = finish_before_exit();
    #[cfg(unix)]
    proc::end_running();
    code
}

/// Said when a reply used its whole output limit and holds no answer.
pub(crate) const OUTPUT_LIMIT: &str = "Stopped: the model reached its output limit before it answered. Try a lower thinking level or a smaller task.";
/// The reply carries text but stopped at the output limit, so it may be missing its end. A
/// reply can also finish on the last permitted token, and Bedrock reports an overrun context
/// the same way, so this says "may be" rather than claiming the answer certainly breaks off.
pub(crate) const OUTPUT_LIMIT_PARTIAL: &str = "The model reached its output limit, so the answer above may be incomplete. Try a lower thinking level or a smaller task.";

/// The newest reply that was cut off at its output limit and then hidden from the model, if the
/// run ended with it hidden.
///
/// Recovery hides such a reply before it learns whether it can compact, and returns with the
/// reply already hidden when it cannot: a single long reply in a short conversation leaves
/// nothing to compact, so nothing is retried. The reply is gone from the projected history that
/// print mode reads, which is why the run would otherwise end having said nothing at all. The
/// model is still not shown it; this is only for reporting back to whoever asked.
fn truncated_attempt_kept_from_the_model<'a>(
    entries: impl Iterator<Item = &'a JsonValue>,
) -> Option<JsonValue> {
    let mut hidden: Vec<&JsonValue> = Vec::new();
    // Newest first. Only the attempt the run ended on counts, so the scan stops at the first
    // message of any kind: anything older belongs to an earlier turn, which has had its say.
    for entry in entries {
        if entry["type"] == "context_edit" {
            // Every hidden id, not just the newest: a turn-end extension can hide something of
            // its own after recovery hides the reply, and that must not mask it.
            if entry["replacement"].is_null() {
                hidden.push(&entry["targetId"]);
            }
            continue;
        }
        if entry["message"]["role"].is_null() {
            continue;
        }
        let reply = &entry["message"];
        return (reply["role"] == "assistant"
            && reply["stopReason"] == "length"
            && hidden.iter().any(|id| **id == entry["id"]))
        .then(|| reply.clone());
    }
    None
}

pub(crate) fn answered(message: &JsonValue) -> bool {
    message["content"].members().any(|b| b["type"] == "text" && b["text"].as_str().is_some_and(|t| !t.trim().is_empty()))
}

/// Source-order index of a diagnostic collected while parsing arguments.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticIndex {
    Error(usize),
    Warning(usize),
}

/// Parsed command-line flags, positional messages, and diagnostics.
///
/// This mirrors Pi's `Args` shape for CLI compatibility; it is not the
/// TypeScript SDK's session/configuration object.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Args {
    pub help: bool,
    pub version: bool,
    pub describe: bool,
    pub continue_session: bool,
    /// Empty string opens the history source chooser.
    pub import_source: Option<String>,
    pub resume: bool,
    pub no_session: bool,
    pub no_tools: bool,
    pub no_builtin_tools: bool,
    pub no_extensions: bool,
    pub no_skills: bool,
    pub no_prompt_templates: bool,
    pub no_themes: bool,
    pub no_context_files: bool,
    pub subagents: bool,
    pub no_subagents: bool,
    pub max_subagent_depth: Option<u32>,
    pub coordinator: Option<String>,
    pub peer_bus: bool,
    pub freehand: bool,
    pub agent: Option<String>,
    pub service_tier: Option<String>,
    pub hot_reload_policy: Option<String>,
    /// Declare the `todo` tool although no terminal is attached (`typo mcp serve`).
    pub(crate) todo_tool: bool,
    /// `--spend-limit`: overrides `sessionSpendLimit` for this run.
    pub spend_limit: Option<String>,
    /// `--permission-mode`: overrides `permissionMode` from settings for this run.
    pub permission_mode: Option<String>,
    pub allow_self_exec: bool,
    pub reload_handoff: Option<String>,
    pub raw_args: Vec<String>,
    pub verbose: bool,
    pub offline: bool,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub api_key: Option<String>,
    pub system_prompt: Option<String>,
    pub session: Option<String>,
    pub session_id: Option<String>,
    pub fork: Option<String>,
    pub session_dir: Option<String>,
    pub relative_session_dir: Option<String>,
    pub export: Option<String>,
    pub append_system_prompt: Vec<String>,
    pub extension: Vec<String>,
    pub skill: Vec<String>,
    pub prompt_template: Vec<String>,
    pub theme: Vec<String>,
    pub models: Vec<String>,
    pub tools: Vec<String>,
    pub tool_allowlist: bool,
    pub exclude_tools: Vec<String>,
    pub mode: Option<String>,
    pub tui_mode: Option<String>,
    pub use_theme: Option<String>,
    pub name: Option<String>,
    pub thinking: Option<String>,
    pub print: bool,
    pub device_login: bool,
    pub redeem: Option<String>,
    pub referral_code: Option<String>,
    pub signup_src: Option<String>,
    pub project_trust_override: Option<bool>,
    pub list_models: Option<Option<String>>,
    pub messages: Vec<String>,
    pub file_args: Vec<String>,
    pub unknown_flags: BTreeMap<String, Option<String>>,
    pub flag_order: Vec<String>,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub diagnostic_order: Vec<DiagnosticIndex>,
}
impl Args {
    /// Whether the invocation would open Pi's interactive terminal UI.
    pub fn is_interactive(&self, stdin_tty: bool, stdout_tty: bool) -> bool {
        !self.print
            && !matches!(self.mode.as_deref(), Some("rpc" | "json"))
            && stdin_tty
            && stdout_tty
    }

    /// Whether startup metadata must be written through the redirected path.
    pub fn redirect_startup_output(&self, stdin_tty: bool, stdout_tty: bool) -> bool {
        let plain_metadata =
            !self.print && self.mode.is_none() && (self.help || self.list_models.is_some());
        !plain_metadata && !self.is_interactive(stdin_tty, stdout_tty)
    }

    fn error(&mut self, message: String) {
        self.diagnostic_order
            .push(DiagnosticIndex::Error(self.errors.len()));
        self.errors.push(message);
    }
    fn warn(&mut self, message: String) {
        self.diagnostic_order
            .push(DiagnosticIndex::Warning(self.warnings.len()));
        self.warnings.push(message);
    }
    /// Iterate errors and warnings in their original argument order.
    pub fn diagnostics(&self) -> impl Iterator<Item = (&'static str, &str)> {
        self.diagnostic_order.iter().map(|index| match *index {
            DiagnosticIndex::Error(i) => ("Error", self.errors[i].as_str()),
            DiagnosticIndex::Warning(i) => ("Warning", self.warnings[i].as_str()),
        })
    }
    fn positional(&mut self, arg: String) {
        if let Some(path) = arg.strip_prefix('@') {
            self.file_args.push(path.to_owned())
        } else {
            self.messages.push(arg)
        }
    }
}
/// Trim ECMAScript whitespace and return `None` for an empty session name.
pub fn normalize_session_name(name: &str) -> Option<&str> {
    let name = name.trim_matches(ecmascript_whitespace);
    (!name.is_empty()).then_some(name)
}

/// Pi's JavaScript-compatible whitespace test (`String.prototype.trim` rules).
pub fn ecmascript_whitespace(c: char) -> bool {
    c == '\u{feff}' || (c != '\u{85}' && c.is_whitespace())
}
/// Parse a JavaScript numeric string, including prefixed binary, octal and hex literals.
pub fn js_number_text(text: &str) -> f64 {
    let text = text.trim_matches(ecmascript_whitespace);
    if text.is_empty() {
        return 0.0;
    }
    for (prefix, radix) in [
        ("0x", 16),
        ("0X", 16),
        ("0b", 2),
        ("0B", 2),
        ("0o", 8),
        ("0O", 8),
    ] {
        if let Some(digits) = text.strip_prefix(prefix) {
            return u64::from_str_radix(digits, radix).map_or(f64::NAN, |value| value as f64);
        }
    }
    // Rust accepts "inf" and "-inf" while JavaScript only recognizes the
    // exact spellings "Infinity" and "-Infinity".
    if text == "Infinity" || text == "+Infinity" {
        return f64::INFINITY;
    }
    if text == "-Infinity" {
        return f64::NEG_INFINITY;
    }
    if text
        .chars()
        .any(|c| c.is_ascii_alphabetic() && c != 'e' && c != 'E')
    {
        return f64::NAN;
    }
    text.parse().unwrap_or(f64::NAN)
}

/// Built-in flags that consume the next argument as a required value. A bare
/// trailing occurrence reports a missing value rather than falling through to
/// the unknown-option arms. Flags with an optional value (`-p/--print`,
/// `--list-models`) and flags that validate their own values (`--name`,
/// `--mode`, `--tui-mode`, `--use-theme`, `--service-tier`,
/// `--max-subagent-depth`, `--hot-reload-policy`, `--permission-mode`,
/// `--reload-handoff`) are not listed here.
const REQUIRED_VALUE_FLAGS: &[&str] = &[
    "--api-key",
    "--append-system-prompt",
    "--exclude-tools",
    "-xt",
    "--export",
    "--extension",
    "-e",
    "--fork",
    "--model",
    "--models",
    "--prompt-template",
    "--provider",
    "--redeem",
    "--ref",
    "--session",
    "--session-dir",
    "--session-id",
    "--skill",
    "--src",
    "--system-prompt",
    "--theme",
    "--thinking",
    "--tools",
    "-t",
];

/// Is `flag` one of Typo's own that takes the next argument as its value?
pub(crate) fn takes_a_value(flag: &str) -> bool {
    REQUIRED_VALUE_FLAGS.contains(&flag)
        || [
            "--agent", "--hot-reload-policy", "--max-subagent-depth", "--mode", "--name",
            "--permission-mode", "--reload-handoff", "--service-tier", "--spend-limit",
            "--tui-mode", "--use-theme",
        ]
        .contains(&flag)
}

/// Parse command-line arguments, collecting errors instead of exiting.
pub fn parse_args(args: impl IntoIterator<Item = String>) -> Args {
    let raw_vec: Vec<String> = args.into_iter().collect();
    let mut it = raw_vec.clone().into_iter().peekable();
    let mut out = Args::default();
    let mut fresh = false;
    out.raw_args = raw_vec;
    while let Some(arg) = it.next() {
        let next = it.peek().map(String::as_str);
        match arg.as_str() {
            "--help" | "-h" => out.help = true,
            "--version" | "-v" => out.version = true,
            "--describe" => out.describe = true,
            "--continue" | "-c" => out.continue_session = true,
            "--new" => fresh = true,
            "--import" => {
                out.import_source = Some(if next.and_then(freepi::import::Source::parse).is_some() {
                    it.next().unwrap()
                } else {
                    String::new()
                });
            }
            s if s.starts_with("--import=") => {
                let source = &s["--import=".len()..];
                if freepi::import::Source::parse(source).is_none() {
                    out.error("Use --import with claude, codex or opencode.".to_owned());
                } else {
                    out.import_source = Some(source.to_owned());
                }
            }
            "--resume" | "-r" => out.resume = true,
            "--no-session" => out.no_session = true,
            "--no-tools" | "-nt" => out.no_tools = true,
            "--no-builtin-tools" | "-nbt" => out.no_builtin_tools = true,
            "--no-extensions" | "-ne" => out.no_extensions = true,
            "--no-skills" | "-ns" => out.no_skills = true,
            "--no-prompt-templates" | "-np" => out.no_prompt_templates = true,
            "--no-themes" => out.no_themes = true,
            "--no-context-files" | "-nc" => out.no_context_files = true,
            "--subagents" => out.subagents = true,
            "--no-subagents" => out.no_subagents = true,
            "--peer-bus" => out.peer_bus = true,
            "--freehand" => out.freehand = true,
            "--tutorial" => {
                out.agent = Some("tutorial".to_owned());
                if !out.no_subagents {
                    out.subagents = true;
                }
            }
            "--agent" if next.is_some_and(|s| !s.starts_with('-')) => {
                out.agent = it.next().filter(|s| !s.is_empty());
                if out
                    .agent
                    .as_deref()
                    .is_some_and(|n| {
                        n.eq_ignore_ascii_case("coordinator")
                            || n.eq_ignore_ascii_case("tutorial")
                    })
                    && !out.no_subagents
                {
                    out.subagents = true;
                }
            }
            "--agent" => {
                out.error("--agent requires an agent name (e.g. coordinator)".to_owned());
            }
            "--fast" => out.service_tier = Some("fast".into()),
            "--service-tier" if next.is_some_and(|s| !s.starts_with('-')) => {
                let raw = it.next().unwrap();
                let norm = raw.trim().to_ascii_lowercase();
                match norm.as_str() {
                    "off" | "standard" | "auto" | "default" => {
                        out.service_tier = Some("off".into());
                    }
                    "fast" | "ultrafast" | "priority" | "flex" => {
                        out.service_tier = Some(norm);
                    }
                    _ => out.error(format!(
                        "Invalid --service-tier \"{raw}\" (expected off, fast, ultrafast, priority, or flex)"
                    )),
                }
            }
            "--service-tier" => {
                out.error("--service-tier requires off, fast, ultrafast, priority, or flex".to_owned());
            }
            "--max-subagent-depth" if next.is_some_and(|s| !s.starts_with('-')) => {
                let raw = it.next().unwrap();
                match raw.parse::<u32>() {
                    Ok(depth) => out.max_subagent_depth = Some(depth),
                    Err(_) => out.error(format!(
                        "Invalid --max-subagent-depth \"{raw}\" (expected non-negative integer)"
                    )),
                }
            }
            "--max-subagent-depth" => {
                out.error("--max-subagent-depth requires a non-negative integer".to_owned());
            }
            "--coordinator" if next.is_some_and(|s| !s.starts_with('-')) => {
                let raw = it.next().unwrap();
                out.coordinator = Some(raw);
                out.subagents = true;
            }
            "--coordinator" => {
                out.error("--coordinator requires a profile name".to_owned());
            }
            "--auto-hot-reload" => out.hot_reload_policy = Some("auto".into()),
            "--allow-self-exec" => out.allow_self_exec = true,
            "--hot-reload-policy" if next.is_some_and(|s| !s.starts_with('-')) => {
                let raw = it.next().unwrap();
                match crate::hot_reload::HotReloadPolicy::parse(&raw) {
                    Some(policy) => out.hot_reload_policy = Some(policy.as_str().to_owned()),
                    None => out.error(format!(
                        "Invalid --hot-reload-policy \"{raw}\" (expected ask, auto, or deny)"
                    )),
                }
            }
            "--hot-reload-policy" => {
                out.error("--hot-reload-policy requires ask, auto, or deny".to_owned());
            }
            "--spend-limit" if next.is_some_and(|s| !s.starts_with('-') || s.parse::<f64>().is_ok()) => {
                let raw = it.next().unwrap();
                match spend_limit::parse(&raw) {
                    Ok(_) => out.spend_limit = Some(raw),
                    Err(why) => out.error(format!("--spend-limit: {why}")),
                }
            }
            "--spend-limit" => out.error("--spend-limit requires an amount in dollars, or off".to_owned()),
            "--permission-mode" if next.is_some_and(|s| !s.starts_with('-')) => {
                let raw = it.next().unwrap();
                match crate::permissions::PermissionMode::parse(&raw) {
                    Some(_) => out.permission_mode = Some(raw),
                    None => out.error(format!(
                        "Invalid --permission-mode \"{raw}\" (expected unrestricted, ask, auto, or read-only)"
                    )),
                }
            }
            "--permission-mode" => {
                out.error("--permission-mode requires unrestricted, ask, auto, or read-only".to_owned());
            }
            "--reload-handoff" if next.is_some_and(|s| !s.starts_with('-')) => {
                out.reload_handoff = it.next();
            }
            "--reload-handoff" => {
                out.error("--reload-handoff requires a file path".to_owned());
            }
            "--verbose" => out.verbose = true,
            "--offline" => out.offline = true,
            "--timp" => {} // Read by `timp::enabled`.
            "--provider" if next.is_some() => out.provider = it.next().filter(|s| !s.is_empty()),
            "--model" if next.is_some() => out.model = it.next().filter(|s| !s.is_empty()),
            "--api-key" if next == Some("") => {
                it.next();
                out.error("--api-key requires a value".to_owned());
            }
            "--api-key" if next.is_some() => out.api_key = it.next(),
            "--system-prompt" if next.is_some() => out.system_prompt = it.next(),
            "--session" if next.is_some() => out.session = it.next(),
            "--session-id" if next.is_some() => out.session_id = it.next(),
            "--fork" if next.is_some() => out.fork = it.next(),
            "--session-dir" if next.is_some() => out.session_dir = it.next(),
            "--export" if next.is_some() => out.export = it.next(),
            "--append-system-prompt" if next.is_some() => {
                out.append_system_prompt.push(it.next().unwrap())
            }
            "--extension" | "-e" if next.is_some() => out.extension.push(it.next().unwrap()),
            "--skill" if next.is_some() => out.skill.push(it.next().unwrap()),
            "--prompt-template" if next.is_some() => out.prompt_template.push(it.next().unwrap()),
            "--theme" if next.is_some() => out.theme.push(it.next().unwrap()),
            "--models" if next.is_some() => {
                out.models = it
                    .next()
                    .unwrap()
                    .split(',')
                    .map(|value| value.trim_matches(ecmascript_whitespace))
                    .map(str::to_owned)
                    .collect()
            }
            "--tools" | "-t" if next.is_some() => {
                out.tool_allowlist = true;
                out.tools = it
                    .next()
                    .unwrap()
                    .split(',')
                    .map(|value| value.trim_matches(ecmascript_whitespace))
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect()
            }
            "--exclude-tools" | "-xt" if next.is_some() => {
                out.exclude_tools = it
                    .next()
                    .unwrap()
                    .split(',')
                    .map(|value| value.trim_matches(ecmascript_whitespace))
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect()
            }
            "--" => {
                for value in it {
                    out.positional(value)
                }
                break;
            }
            "--approve" | "-a" => out.project_trust_override = Some(true),
            "--no-approve" | "-na" => out.project_trust_override = Some(false),
            "--name" | "-n" => match it.next() {
                Some(v) => out.name = Some(v),
                None => out.error("--name requires a value".into()),
            },
            "--print" | "-p" => {
                out.print = true;
                if next.is_some_and(|s| {
                    !s.starts_with('@') && (!s.starts_with('-') || s.starts_with("---"))
                }) {
                    out.messages.push(it.next().unwrap())
                }
            }
            "--list-models" => {
                out.list_models = Some(if next.is_some_and(|s| !s.starts_with(['@', '-'])) {
                    it.next()
                } else {
                    None
                })
            }
            "--device-login" => out.device_login = true,
            "--redeem" if next.is_some() => out.redeem = it.next(),
            "--ref" if next.is_some() => out.referral_code = it.next(),
            "--src" if next.is_some() => out.signup_src = it.next(),
            "--thinking" if next.is_some() => {
                let v = it.next().unwrap();
                if matches!(
                    v.as_str(),
                    "off" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max"
                ) {
                    out.thinking = Some(v)
                } else {
                    out.warn(format!("Invalid thinking level \"{v}\". Valid values: off, minimal, low, medium, high, xhigh, max"))
                }
            }
            "--mode" | "--tui-mode" | "--use-theme" => {
                let (choices, desc, label, slot): (&[&str], _, _, _) = match arg.as_str() {
                    "--mode" => (
                        &["text", "json", "rpc"],
                        "text, json, or rpc",
                        "mode",
                        &mut out.mode,
                    ),
                    "--tui-mode" => (
                        &["regular", "fullscreen"],
                        "regular or fullscreen",
                        "TUI mode",
                        &mut out.tui_mode,
                    ),
                    _ => (&[], "a theme name", "theme", &mut out.use_theme),
                };
                if next.is_none_or(|s| s.starts_with('-')) {
                    out.error(format!("{arg} requires {desc}"))
                } else {
                    let v = it.next().unwrap();
                    if choices.is_empty()
                        || choices.contains(&v.as_str())
                        || (arg == "--mode" && v == "acp")
                    {
                        *slot = Some(v)
                    } else {
                        out.error(format!(
                            "Invalid {label} \"{v}\". Valid values: {}",
                            choices.join(", ")
                        ))
                    }
                }
            }
            s if REQUIRED_VALUE_FLAGS.contains(&s) => {
                out.error(format!("Option {s} requires a value"))
            }
            s if s.starts_with("--") => {
                let raw = &s[2..];
                let (name, value) = if let Some((k, v)) = raw.split_once('=') {
                    (k, Some(v.to_owned()))
                } else {
                    (
                        raw,
                        if next.is_some_and(|v| !v.starts_with(['-', '@'])) {
                            it.next()
                        } else {
                            None
                        },
                    )
                };
                if out.unknown_flags.insert(name.to_owned(), value).is_none() {
                    out.flag_order.push(name.to_owned());
                }
            }
            s if s.starts_with('-') => out.error(format!("Unknown option: {s}")),
            _ => out.positional(arg),
        }
    }
    let opening = out.continue_session || out.resume || out.session.is_some()
        || out.session_id.is_some() || out.fork.is_some();
    if fresh && (opening || out.import_source.is_some()) {
        out.error("--new cannot be combined with a session selection.".to_owned());
    }
    if out.import_source.is_some() && (opening || out.no_session
        || !out.messages.is_empty() || !out.file_args.is_empty())
    {
        out.error("Choose a history with --import before sending messages or selecting another session.".to_owned());
    }
    out
}

/// Machine-readable self-description of the `typo` CLI, modes, flags, native
/// subagent/bus tool schemas, RPC protocol, environment variables, and exit codes
/// (`typo --describe`) so AI agents and tooling can invoke `typo` accurately
/// without scraping prose help text.
pub fn describe_cli() -> JsonValue {
    let mut subagent_tools = JsonValue::new_array();
    for def in subagent::tool_definitions(true, true) {
        let _ = subagent_tools.push(def);
    }

    let opt = |short: Option<&str>,
               long: &str,
               value: Option<&str>,
               repeatable: bool,
               description: &str| {
        let mut item = object! {
            "long": long,
            "repeatable": repeatable,
            "description": description,
        };
        if let Some(s) = short {
            item["short"] = s.into();
        }
        if let Some(v) = value {
            item["value"] = v.into();
        }
        item
    };

    let options = json::array![
        opt(Some("-h"), "--help", None, false, "Show human-readable CLI help"),
        opt(Some("-v"), "--version", None, false, "Print typo version"),
        opt(None, "--describe", None, false, "Print machine-readable JSON CLI/tool/RPC schema and exit"),
        opt(Some("-p"), "--print", Some("[message]"), false, "Run non-interactively, print final assistant reply, and exit"),
        opt(None, "--mode", Some("text|json|rpc"), false, "Output mode: text, json (JSONL event stream), or rpc (duplex JSONL)"),
        opt(None, "--tui-mode", Some("fullscreen|regular"), false, "Interactive terminal mode (default: fullscreen)"),
        opt(None, "--verbose", None, false, "Show expanded startup details"),
        opt(None, "--offline", None, false, "Skip startup network checks"),
        opt(None, "--provider", Some("NAME"), false, "Select model provider"),
        opt(None, "--model", Some("ID"), false, "Select model by ID or provider/model"),
        opt(None, "--models", Some("PATTERNS"), false, "Comma-separated model patterns for selection and cycling"),
        opt(None, "--list-models", Some("[QUERY]"), false, "List available models, optionally filtered by query"),
        opt(None, "--thinking", Some("off|minimal|low|medium|high|xhigh|max"), false, "Set reasoning/thinking level"),
        opt(None, "--fast", None, false, "Shorthand for --service-tier fast"),
        opt(None, "--service-tier", Some("off|fast|ultrafast|priority|flex"), false, "Set provider speed/service tier"),
        opt(None, "--api-key", Some("KEY"), false, "Override provider API key for this run (prefer env vars)"),
        opt(None, "--device-login", None, false, "Sign in to FreePi using GitHub device-code flow"),
        opt(None, "--redeem", Some("CODE"), false, "Redeem a FreePi credit or promo code on startup"),
        opt(None, "--ref", Some("CODE"), false, "Record a FreePi referral code for first-touch attribution"),
        opt(None, "--src", Some("CHANNEL"), false, "Record a FreePi signup source for attribution"),
        opt(Some("-c"), "--continue", None, false, "Continue latest session for current directory"),
        opt(Some("-r"), "--resume", None, false, "Open interactive session picker"),
        opt(None, "--new", None, false, "Start a fresh session"),
        opt(None, "--import", Some("[claude|codex|opencode]"), false, "Choose a project history to import into a new Typo session"),
        opt(None, "--session", Some("PATH|ID"), false, "Open session by path or ID prefix"),
        opt(None, "--session-id", Some("ID"), false, "Create or reopen session with this ID"),
        opt(None, "--session-dir", Some("DIR"), false, "Override session storage directory"),
        opt(None, "--fork", Some("PATH|ID"), false, "Fork a new session from an existing transcript"),
        opt(Some("-n"), "--name", Some("NAME"), false, "Set session name"),
        opt(None, "--no-session", None, false, "Keep conversation in memory without writing a session file"),
        opt(None, "--export", Some("FILE"), false, "Export a saved session JSONL to self-contained HTML"),
        opt(None, "--use-theme", Some("NAME"), false, "Select initial terminal or HTML export theme"),
        opt(None, "--subagents", None, false, "Enable native streaming subagent & bus tools (required in -p/json/rpc unless --max-subagent-depth is set)"),
        opt(None, "--no-subagents", None, false, "Disable native subagent & bus tools"),
        opt(None, "--max-subagent-depth", Some("N"), false, "Maximum subagent recursion depth (default: 3; also enables subagents)"),
        opt(None, "--peer-bus", None, false, "Enable authenticated HMAC-SHA256 same-folder peer session bus"),
        opt(None, "--freehand", None, false, "Start in minimal Freehand mode (single shell tool, ~160-word runtime prompt, self-managed editable transcript.json)"),
        opt(None, "--tutorial", None, false, "Start the interactive Typo Tutorial Coach (alias for --agent tutorial; auto-enables --subagents)"),
        opt(None, "--agent", Some("NAME"), false, "Start with an active agent mode (e.g. built-in `coordinator`, `tutorial`, or a persona from agents/*.md)"),
        opt(Some("-t"), "--tools", Some("NAMES"), false, "Allowlist comma-separated built-in tools (default: read,bash,edit,write)"),
        opt(Some("-xt"), "--exclude-tools", Some("NAMES"), false, "Exclude comma-separated tools"),
        opt(Some("-nt"), "--no-tools", None, false, "Disable default tool set"),
        opt(Some("-nbt"), "--no-builtin-tools", None, false, "Disable every built-in tool"),
        opt(None, "--system-prompt", Some("VALUE"), false, "Replace system prompt with text or file path"),
        opt(None, "--append-system-prompt", Some("VALUE"), true, "Append text or file path to system prompt"),
        opt(Some("-nc"), "--no-context-files", None, false, "Skip project instruction files (AGENTS.md / CLAUDE.md)"),
        opt(Some("-e"), "--extension", Some("PATH"), true, "Load a local JS/TS extension"),
        opt(Some("-ne"), "--no-extensions", None, false, "Disable automatic extension discovery"),
        opt(None, "--skill", Some("PATH"), true, "Load a skill file or directory"),
        opt(Some("-ns"), "--no-skills", None, false, "Disable skill discovery and hosted guide lookup"),
        opt(None, "--prompt-template", Some("PATH"), true, "Load prompt templates from a path"),
        opt(Some("-np"), "--no-prompt-templates", None, false, "Disable automatic prompt template discovery"),
        opt(None, "--theme", Some("PATH"), true, "Load a theme file or directory"),
        opt(None, "--no-themes", None, false, "Disable automatic theme discovery"),
        opt(Some("-a"), "--approve", None, false, "Trust project resources for this run"),
        opt(Some("-na"), "--no-approve", None, false, "Skip resources requiring project trust"),
        opt(None, "--hot-reload-policy", Some("ask|auto|deny"), false, "Approval policy for reload_harness and save_capability (default: ask)"),
        opt(None, "--spend-limit", Some("DOLLARS|off"), false, "Pause once the session has spent this much (models billed per token)"),
        opt(None, "--permission-mode", Some("unrestricted|ask|auto|read-only"), false, "Override permissionMode for this run (unattended runs: use unrestricted, auto or read-only)"),
        opt(None, "--auto-hot-reload", None, false, "Shorthand for --hot-reload-policy auto (with 5m circuit breaker)"),
        opt(None, "--allow-self-exec", None, false, "Allow reload_harness(mode=\"exec\") binary replacement under auto policy")
    ];

    let mut harness_tools = json::JsonValue::new_array();
    for def in hot_reload::harness_tool_definitions() {
        let _ = harness_tools.push(def["function"].clone());
    }

    object! {
        "schemaVersion": 1,
        "name": "typo",
        "version": env!("CARGO_PKG_VERSION"),
        "description": "Fast, standalone Rust coding-agent harness with native streaming subagents, authenticated inter-agent & same-folder peer messaging, and Pi 1.0 parity.",
        "usage": [
            "typo [options] [@file ...] [message ...]",
            "typo --describe",
            "typo preview [--open|--play|--left|--right|--up|--down] FILE [IMAGE ...]",
            "typo --export session.jsonl [output.html]",
            "typo auth --help",
            "typo mcp --help",
            "typo harnesses [list|check] [--json]",
            "typo extension [new|list|check] [--json]",
            "typo acp [options]",
            "typo logout",
            "typo secret --help",
            "typo guide [topic]",
            "typo panel [now|agents|changes|schedule|mcp|skills|permissions]",
            "typo dream [--since 24h|7d|all] [--dir SESSIONS] [--limit N]",
            "typo journal [--since 15m|1h|24h|7d|all] [--model P/M] [--html [FILE]]",
            "typo cron --help",
            "typo trigger --help",
            "typo workflow --help",
            "typo classify --help",
            "typo install|remove|uninstall|list|update --help",
            "typo config [-l] [--approve|--no-approve]"
        ],
        "modes": {
            "interactive": {
                "description": "Fullscreen or regular terminal UI when stdin/stdout are TTYs without -p/--mode.",
                "subagentsEnabledByDefault": true,
                "example": "typo --peer-bus"
            },
            "print": {
                "flags": ["-p", "--print"],
                "description": "Non-interactive run that prints the final assistant text and exits.",
                "subagentsEnabledByDefault": false,
                "example": "typo -p --no-session 'Summarize this repo'"
            },
            "json": {
                "flags": ["--mode", "json"],
                "description": "Non-interactive run streaming newline-delimited JSON events to stdout. Exits 1 when the run ends in an error, after writing every event.",
                "subagentsEnabledByDefault": false,
                "example": "typo --mode json --no-session --subagents 'Run two subagents in parallel'"
            },
            "rpc": {
                "flags": ["--mode", "rpc"],
                "description": "Bidirectional JSONL protocol over stdin (commands) and stdout (responses + streaming events).",
                "subagentsEnabledByDefault": false,
                "note": "@file positional arguments are rejected in rpc mode.",
                "example": "typo --mode rpc --no-session --subagents --peer-bus"
            },
            "acp": {
                "flags": ["acp", "--mode", "acp"],
                "description": "Inbound Agent Client Protocol (ACP, JSON-RPC 2.0 over stdio) server for editors (Zed, JetBrains, Neovim) and orchestrators. Sessions start in the ask permission mode unless the user configured one.",
                "subagentsEnabledByDefault": false,
                "example": "typo acp --provider openrouter --model openai/gpt-4o-mini"
            }
        },
        "subcommands": [
            { "name": "acp", "usage": "typo acp [options]", "help": "typo acp --help" },
            { "name": "preview", "usage": "typo preview [--open|--play|--left|--right|--up|--down] FILE [IMAGE ...]", "help": "typo preview --help" },
            { "name": "auth", "usage": "typo auth check|print-api-key|print-bearer-token [--provider P] [--model M] [--json]", "help": "typo auth --help" },
            { "name": "logout", "usage": "typo logout", "help": "Revoke FreePi server sessions and clear local FreePi credentials" },
            { "name": "secret", "usage": "typo secret set|list|rm|get|run|path [NAME] [--clipboard|--stdin]", "help": "typo secret --help" },
            { "name": "trigger", "usage": "typo trigger add|list|rm|fire|serve|install|uninstall|status", "help": "typo trigger --help" },
            { "name": "cron", "usage": "typo cron add|list|show|run|pause|resume|rm|logs|next|tick|install|uninstall|status", "help": "typo cron --help" },
            { "name": "guide", "usage": "typo guide [topic]", "help": "typo guide" },
            { "name": "panel", "usage": "typo panel [now|agents|changes|schedule|mcp|skills|permissions]", "help": "Start a session with the control panel open" },
            { "name": "dream", "usage": "typo dream [--since 24h|7d|all] [--dir SESSIONS] [--limit N]", "help": "typo dream --help" },
            { "name": "journal", "usage": "typo journal [--since 15m|1h|24h|7d|all] [--model P/M] [--html [FILE]] [--json]", "help": "typo journal --help" },
            { "name": "mcp", "usage": "typo mcp list|add|remove|login|logout|serve|bus-bridge [--json]", "help": "typo mcp --help" },
            { "name": "harnesses", "usage": "typo harnesses [list|check] [--json]", "help": "typo harnesses --help" },
            { "name": "extension", "aliases": ["extensions"], "usage": "typo extension new NAME [--project] | list [--json] | check NAME|PATH [--json]", "help": "typo extension --help" },
            { "name": "workflow", "usage": "typo workflow list|show|runs|status|delete [args]", "help": "typo workflow --help" },
            { "name": "classify", "usage": "typo classify --list|--questions <json> [--model P/M] [--concurrency N]", "help": "typo classify --help" },
            { "name": "install", "usage": "typo install <source> [-l]", "help": "typo install --help" },
            { "name": "remove", "aliases": ["uninstall"], "usage": "typo remove <source> [-l]", "help": "typo remove --help" },
            { "name": "list", "usage": "typo list", "help": "typo list --help" },
            { "name": "update", "usage": "typo update [source]", "help": "typo update --help" },
            { "name": "config", "usage": "typo config [-l] [--approve|--no-approve]", "help": "typo config --help" }
        ],
        "options": options,
        "providerSetup": {
            "interactive": ["/provider", "/setup", "/provider custom", "/provider key [id]", "/provider models [id]", "/provider remove [id]", "/provider model"],
            "accountShortcuts": ["/login codex", "/login chatgpt"],
            "apiFormats": ["openai-completions", "openai-responses", "anthropic-messages", "google-generative-ai"],
            "modelSearch": "active provider tab",
            "keyStorage": "auth.json"
        },
        "builtinTools": {
            "default": ["read", "bash", "edit", "write"],
            "all": ["read", "bash", "edit", "write", "grep", "find", "ls", "powershell"]
        },
        "subagentTools": subagent_tools,
        "harnessTools": harness_tools,
        "freepiTools": JsonValue::Array(freepi::tools::definitions().into_iter()
            .map(|d| d["function"].clone()).collect()),
        "claudeCodeModels": {
            "provider": "claude-code",
            "example": "claude-code/opus",
            "requires": "Claude Code installed, with any sign-in it accepts (`claude auth login`, an API key or a cloud account)",
            "startsWhen": "a claude-code model was chosen and a message is sent; never picked automatically"
        },
        "harnesses": {
            "builtins": [
                { "id": "claude", "displayName": "Claude Code", "protocol": "claude-stream-json", "command": "claude" },
                { "id": "codex", "displayName": "OpenAI Codex", "protocol": "codex-exec-json", "command": "codex" },
                { "id": "opencode", "displayName": "OpenCode (ACP)", "protocol": "acp", "command": "opencode" },
                { "id": "gemini", "displayName": "Gemini CLI (ACP · API key)", "protocol": "acp", "command": "gemini" }
            ],
            "busBridge": "typo mcp bus-bridge",
            "configPaths": ["~/.typo/agent/harnesses.json", ".pi/harnesses.json (trusted projects only)"]
        },
        "coordinator": {
            "slashCommand": "/coordinator [profile|off|check|new]",
            "cliFlag": "--coordinator <profile>",
            "configPaths": ["~/.typo/agent/coordinators.json", ".pi/coordinators.json (trusted projects only)"]
        },
        "rpc": {
            "framing": "One JSON object per line (JSONL) on stdin and stdout.",
            "correlation": "Any stdin command may include optional string field `id`, echoed back on its matching `{\"type\":\"response\",\"id\":...}` frame.",
            "stdinCommands": [
                { "type": "prompt", "fields": { "message": "string (required)", "images": "array (optional)", "id": "string (optional)" } },
                { "type": "steer", "fields": { "message": "string (required)", "id": "string (optional)" } },
                { "type": "follow_up", "fields": { "message": "string (required)", "id": "string (optional)" } },
                { "type": "abort", "fields": { "id": "string (optional)" }, "description": "Abort active turn and all running subagents." },
                { "type": "abort_subagent", "fields": { "handle": "string (preferred)", "subagentId": "string (preferred)", "target": "string (alias)", "id": "string (optional RPC correlation id)" }, "description": "Abort a specific subagent (direct child or grandchild)." },
                { "type": "list_subagents", "fields": { "id": "string (optional)" } },
                { "type": "list_peers", "fields": { "id": "string (optional)" } },
                { "type": "send_bus_message", "fields": { "to": "string (required)", "message": "string (required)", "topic": "string (optional)", "id": "string (optional)" } },
                { "type": "poll_bus_inbox", "fields": { "id": "string (optional)" } },
                { "type": "get_state", "fields": { "id": "string (optional)" } },
                { "type": "get_messages", "fields": { "id": "string (optional)" } },
                { "type": "get_last_assistant_text", "fields": { "id": "string (optional)" } },
                { "type": "get_session_stats", "fields": { "id": "string (optional)" } },
                { "type": "get_available_models", "fields": { "id": "string (optional)" } },
                { "type": "set_model", "fields": { "provider": "string (required)", "modelId": "string (required)", "id": "string (optional)" } },
                { "type": "set_thinking_level", "fields": { "level": "off|minimal|low|medium|high|xhigh|max", "id": "string (optional)" } },
                { "type": "compact", "fields": { "customInstructions": "string (optional)", "id": "string (optional)" } },
                { "type": "new_session", "fields": { "id": "string (optional)" } },
                { "type": "switch_session", "fields": { "sessionPath": "string (required)", "id": "string (optional)" } },
                { "type": "fork", "fields": { "entryId": "string (required)", "id": "string (optional)" } },
                { "type": "clone", "fields": { "id": "string (optional)" } },
                { "type": "export_html", "fields": { "outputPath": "string (optional)", "id": "string (optional)" } },
                { "type": "bash", "fields": { "command": "string (required)", "id": "string (optional)" } },
                { "type": "abort_bash", "fields": { "id": "string (optional)" } },
                { "type": "get_entries", "fields": { "since": "string (optional entry id)", "id": "string (optional)" } },
                { "type": "get_tree", "fields": { "id": "string (optional)" } },
                { "type": "get_commands", "fields": { "id": "string (optional)" } },
                { "type": "get_fork_messages", "fields": { "id": "string (optional)" } },
                { "type": "get_available_thinking_levels", "fields": { "id": "string (optional)" } },
                { "type": "cycle_thinking_level", "fields": { "id": "string (optional)" } },
                { "type": "cycle_model", "fields": { "id": "string (optional)" } },
                { "type": "set_session_name", "fields": { "name": "string (required)", "id": "string (optional)" } },
                { "type": "set_steering_mode", "fields": { "mode": "all|one-at-a-time (required)", "id": "string (optional)" } },
                { "type": "set_follow_up_mode", "fields": { "mode": "all|one-at-a-time (required)", "id": "string (optional)" } },
                { "type": "clear_queue", "fields": { "id": "string (optional)" } },
                { "type": "set_auto_compaction", "fields": { "enabled": "boolean (required)", "id": "string (optional)" } },
                { "type": "set_auto_retry", "fields": { "enabled": "boolean (required)", "id": "string (optional)" } },
                { "type": "abort_retry", "fields": { "id": "string (optional)" } },
                { "type": "extension_ui_response", "fields": { "id": "string (required, the dialog request id)", "value": "string (answer to input, select or editor)", "confirmed": "boolean (answer to confirm)", "cancelled": "boolean (dismiss)" }, "description": "Answer a dialog raised by an extension." }
            ],
            "stdoutEvents": [
                "response",
                "agent_start",
                "turn_start",
                "message_start",
                "message_update",
                "message_end",
                "tool_execution_start",
                "tool_execution_update",
                "tool_execution_end",
                "subagent_update",
                "agent_message",
                "turn_end",
                "agent_end",
                "agent_settled",
                "compaction_start",
                "compaction_end"
            ]
        },
        "environment": {
            "FREEPI_BASE_URL": "Override FreePi API base URL (default: https://api.freepi.ai)",
            "FREEPI_API_KEY": "FreePi inference key when no account is signed in. Account tools require /login.",
            "TYPO_CHROME_PATH": "Absolute browser executable path for local URL screenshots",
            "FREEPI_NO_TIPS": "Set to 1 to hide FreePi session review tips",
            "FREEPI_NO_INTRO": "Set to 1 or true to hide the first FreePi follow-up suggestion",
            "FREEPI_DEVICE_LOGIN": "Set to 1 to force GitHub device-code sign-in",
            "FREEPI_NO_GRAVITY_PIXEL": "Set to 1 to disable ad context (sends x-ad-context: none)",
            "FREEPI_REF": "Default FreePi referral code",
            "FREEPI_SRC": "Default FreePi signup source",
            "FREEPI_BYO": "Set to 1 to enable /connect and /disconnect for personal provider keys",
            "FREEPI_MAX_AUTONOMOUS_TURNS": "Pause after this many FreePi turns without user input (default 40)",
            "FREEPI_MAX_AUTONOMOUS_COMPACTIONS": "Pause after this many automatic FreePi compactions (default 3)",
            "FREEPI_NO_LOOP_GUARD": "Set to 1 to disable the automatic FreePi turn and compaction pauses",
            "FREEPI_TIMP_ENCLAVE_URL": "HTTPS enclave endpoint for a pinned private model",
            "FREEPI_TIMP_MODEL": "Private model ID for the configured enclave",
            "FREEPI_TIMP_EXPECTED_MRTD": "Comma-separated allowed 48-byte MRTD measurements in hex",
            "FREEPI_TIMP_EXPECTED_RTMR0": "Optional comma-separated allowed 48-byte RTMR0 measurements in hex",
            "FREEPI_TIMP_EXPECTED_RTMR1": "Optional comma-separated allowed 48-byte RTMR1 measurements in hex",
            "FREEPI_TIMP_EXPECTED_RTMR2": "Optional comma-separated allowed 48-byte RTMR2 measurements in hex",
            "FREEPI_TIMP_EXPECTED_RTMR3": "Comma-separated allowed 48-byte RTMR3 measurements in hex",
            "FREEPI_TIMP_STREAM": "Set to 1 if the configured enclave supports encrypted streaming",
            "FREEPI_TIMP_UPSTREAM_BASE_URL": "Optional HTTPS private gateway base URL ending in /v1",
            "FREEPI_TIMP_UPSTREAM_TOKEN": "Separate private gateway credential, required for another origin",
            "OPENROUTER_API_KEY": "OpenRouter API key",
            "OPENAI_API_KEY": "OpenAI API key",
            "ANTHROPIC_API_KEY": "Anthropic API key",
            "GEMINI_API_KEY": "Google Gemini API key",
            "TYPO_AGENT_DIR": "Config & auth directory (default: ~/.typo/agent; fallback: PI_CODING_AGENT_DIR)",
            "TYPO_SESSION_DIR": "Session storage directory (fallback: PI_CODING_AGENT_SESSION_DIR)",
            "TYPO_OFFLINE": "Set to 1 to skip startup network checks (fallback: PI_OFFLINE)"
        },
        "exitCodes": {
            "0": "Success",
            "1": "Error or aborted request",
            "3": "Spending limit reached (-p and --mode json)",
            "129": "Terminated by SIGHUP",
            "130": "Terminated by SIGINT",
            "143": "Terminated by SIGTERM"
        }
    }
}

#[cfg(all(test, unix))]
mod argument_tests {
    #[test]
    fn invalid_utf8_argument_is_reported_by_position_without_its_bytes() {
        use std::os::unix::ffi::OsStringExt;
        let bad = std::ffi::OsString::from_vec(b"--api-key=SYNTH\x1b]0;x\x07\xff".to_vec());
        let error = super::utf8_arguments(["-p".into(), bad]).unwrap_err();
        assert_eq!(error, "Error: argument 2 is not valid UTF-8");
        assert_eq!(super::utf8_arguments(["a".into(), "b".into()]).unwrap(), ["a", "b"]);
    }

    #[test]
    fn a_failed_print_is_told_from_other_panics() {
        assert_eq!(
            super::unwritten("failed printing to stdout: No space left on device (os error 28)"),
            Some("No space left on device (os error 28)")
        );
        assert_eq!(super::unwritten("index out of bounds: the len is 0"), None);
    }
}

#[cfg(test)]
mod documentation_tests {
    use super::describe_cli;

    const HELP: &str = include_str!("help.txt");

    #[test]
    fn describe_lists_every_rpc_command() {
        let described = describe_cli();
        let listed: Vec<&str> = described["rpc"]["stdinCommands"]
            .members()
            .filter_map(|command| command["type"].as_str())
            .collect();
        let mut handled = Vec::new();
        for line in include_str!("rpc.rs").lines() {
            let trimmed = line.trim_start();
            let arm = line.len() - trimmed.len() == 12
                && trimmed.starts_with('"')
                && trimmed.contains("=>");
            if arm || (trimmed.starts_with("Some(\"") && trimmed.contains("\" | \"")) {
                let patterns = trimmed.split("=>").next().unwrap_or("");
                // Dialog methods, not commands.
                if !patterns.contains("\"input\"") {
                    handled.extend(patterns.split('"').skip(1).step_by(2));
                }
            } else if let Some((_, rest)) = line.split_once("cmd[\"type\"] == \"") {
                handled.extend(rest.split('"').next());
            }
        }
        assert!(handled.len() > 30, "{handled:?}");
        for command in handled {
            assert!(listed.contains(&command), "--describe lacks RPC command {command}");
        }
    }

    #[test]
    fn help_and_describe_name_every_subcommand() {
        let described = describe_cli();
        let names = |line: &str| -> Vec<String> {
            let words = line.trim().strip_prefix("typo ").unwrap_or("");
            let first = words.split(' ').next().unwrap_or("");
            first.split('|').map(str::to_owned).collect()
        };
        let help: Vec<String> = HELP.lines().flat_map(names).collect();
        let usage: Vec<String> = described["usage"]
            .members()
            .filter_map(|line| line.as_str())
            .flat_map(names)
            .collect();
        for command in described["subcommands"].members() {
            let name = command["name"].as_str().unwrap().to_owned();
            assert!(help.contains(&name), "--help lacks typo {name}");
            assert!(usage.contains(&name), "--describe usage lacks typo {name}");
        }
    }

    #[test]
    fn describe_lists_the_spend_limit_exit_code() {
        assert!(describe_cli()["exitCodes"]["3"].is_string());
    }

    #[test]
    fn describe_gives_clone_no_entry_id() {
        let described = describe_cli();
        let clone = described["rpc"]["stdinCommands"]
            .members()
            .find(|command| command["type"] == "clone")
            .unwrap();
        assert!(!clone["fields"].has_key("entryId"));
    }

    #[test]
    fn help_names_shells_and_the_offline_variable() {
        assert!(HELP.contains("  /shells "));
        assert!(HELP.contains("TYPO_OFFLINE"));
        assert!(describe_cli()["environment"].has_key("TYPO_OFFLINE"));
    }

    #[test]
    fn getting_started_names_every_builtin_theme() {
        let guide = include_str!("../docs/GETTING_STARTED.md");
        let accepted = include_str!("canvas.rs")
            .split_once("fn is_builtin_theme")
            .and_then(|(_, rest)| rest.split_once("\n}"))
            .unwrap()
            .0;
        for theme in accepted.split('"').skip(1).step_by(2) {
            assert!(guide.contains(&format!("`/theme {theme}`")), "{theme}");
        }
    }

    #[test]
    fn install_instructions_name_the_shipping_package() {
        for page in [
            include_str!("../site/docs/index.md"),
            include_str!("../site/pages/index.md"),
        ] {
            for line in page.lines().filter(|line| {
                ["brew install", "npm i", "cargo install"]
                    .iter()
                    .any(|command| line.contains(command))
            }) {
                assert!(line.contains("free-typo-code") || line.contains("--path ."), "{line}");
            }
        }
        assert!(!include_str!("../docs/distribution.md").contains("pi-port"));
    }
}

#[cfg(test)]
mod truncated_attempt_tests {
    use super::*;
    use json::object;

    /// The shape recovery leaves behind: `Session::omit_last_attempt` appends a `context_edit`
    /// with a null replacement aimed at the reply, which `projected_messages` then drops.
    fn entries(stop: &str, text: &str, hidden: bool) -> Vec<JsonValue> {
        let reply = object! {id:"a1",message:object!{role:"assistant",stopReason:stop,
            content:[object!{"type":"text",text:text}]}};
        // Newest first, as `branch_entries` yields them.
        let mut out = Vec::new();
        if hidden {
            out.push(object! {"type":"context_edit",targetId:"a1",replacement:JsonValue::Null});
        }
        out.push(reply);
        out.push(object! {id:"u1",message:object!{role:"user",content:"go"}});
        out
    }

    /// A reply the limit severed is reported, not passed off as a finished answer: the run
    /// printed 5,616 of 9,000 requested numbers and said nothing (verified against a live
    /// endpoint whose model limit Typo had to guess).
    #[test]
    fn a_partial_answer_is_not_reported_as_a_whole_one() {
        let severed = object! {
            role: "assistant", stopReason: "length",
            content: vec![object! {"type":"text", text:"1\n2\n3"}],
        };
        assert!(answered(&severed), "the reply carries text, so the no-text path does not apply");
        // The constant the partial path returns has to say the answer breaks off; the older one
        // claims the model stopped "before it answered", which is wrong once text exists.
        assert!(
            OUTPUT_LIMIT_PARTIAL.contains("may be incomplete"),
            "a severed answer needs its own wording, not OUTPUT_LIMIT's"
        );
        assert!(OUTPUT_LIMIT.contains("before it answered"));
        assert_ne!(OUTPUT_LIMIT, OUTPUT_LIMIT_PARTIAL);
    }

    /// Review findings on the first version of this scan: a later edit hid the reply from the
    /// scan, and the scan wandered into earlier turns.
    #[test]
    fn a_later_edit_does_not_mask_the_reply_and_older_turns_are_left_alone() {
        // A turn-end extension hides something of its own after recovery hid the reply.
        // Recovery's edit is the newer of the two, so a scan that keeps only the newest id it
        // sees ends up holding the extension's and never matches the reply.
        let mut later = vec![
            object! {"type":"context_edit",targetId:"a1",replacement:JsonValue::Null},
            object! {"type":"context_edit",targetId:"x9",replacement:JsonValue::Null},
        ];
        later.extend(entries("length", "half an answer", false));
        assert!(
            truncated_attempt_kept_from_the_model(later.iter()).is_some(),
            "a newer unrelated edit masked the reply"
        );
        // A newer request came after the hidden reply: that older turn has had its say.
        let mut older = vec![object! {id:"u2",message:object!{role:"user",content:"next"}}];
        older.extend(entries("length", "half an answer", true));
        assert!(
            truncated_attempt_kept_from_the_model(older.iter()).is_none(),
            "the scan crossed into an earlier turn"
        );
    }

    #[test]
    fn a_reply_cut_off_and_hidden_is_still_reported_to_whoever_asked() {
        // Hidden and cut off with nothing to show: the run must say so, not end silently.
        let empty = entries("length", "", true);
        let found = truncated_attempt_kept_from_the_model(empty.iter()).expect("should be found");
        assert!(!answered(&found));
        // Hidden and cut off mid-answer: the text is the caller's, so it is printed.
        let partial = entries("length", "half an answer", true);
        let found = truncated_attempt_kept_from_the_model(partial.iter()).expect("should be found");
        assert!(answered(&found));
        // Still visible to the model: the projected history reports it, as before.
        assert!(truncated_attempt_kept_from_the_model(entries("length", "x", false).iter()).is_none());
        // Hidden for another reason, not an output limit: not this path's business.
        assert!(truncated_attempt_kept_from_the_model(entries("error", "x", true).iter()).is_none());
    }
}

#[cfg(test)]
mod logout_tests {
    #[test]
    fn a_stray_argument_is_refused_before_anything_is_done() {
        let extra = ["--bogus".to_owned()];
        assert!(super::takes_at_most(&extra, 0, "typo logout").unwrap_err().to_string().contains("--bogus"));
        assert!(super::takes_at_most(&[], 0, "typo logout").is_ok());
        assert!(super::asks_help(&["--help".to_owned()]));
    }
}
