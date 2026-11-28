mod agent;
mod anthropic;
mod anthropic_oauth;
mod auth_command;
mod azure;
mod bedrock;
#[cfg(any(unix, windows))]
mod bug_report;
mod cache_stats;
mod cache_warmer;
mod catalog;
mod chat_reasoning;
mod chatgpt_oauth;
mod classifier;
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
mod copilot_oauth;
mod edit;
mod events;
mod export;
mod extensions;
mod faux;
mod file_mutation;
mod footer;
mod fuzzy;
mod google;
mod ignore;
mod image;
mod image_generation;
mod input;
mod interactive;
mod kimi_oauth;
mod llama;
mod mcp;
mod meta_oauth;
mod mistral;
mod model_call;
mod model_config;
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
mod process_env;
mod provider;
mod provider_names;
mod radius_catalog;
mod radius_oauth;
mod read_tool;
mod resource_paths;
mod resources;
mod responses;
mod retry;
mod rpc;
mod search;
mod session;
mod session_list;
mod session_message;
#[cfg(any(unix, windows))]
mod session_picker;
mod session_tree;
mod startup_session;
mod system_theme;
mod terminal_palette;
#[cfg(any(unix, windows))]
mod transcript_search;
mod turn_input;
mod unicode;
#[cfg(test)]
mod upstream_test_adapter;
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
        eprintln!("Trust allows pi-port to load project settings and execute project extensions.");
        let mut options = vec![(Some(cwd.as_path()), true, "Trust".to_owned())];
        if let Some(parent) = cwd.parent() {
            options.push((
                Some(parent),
                true,
                format!("Trust parent folder ({})", parent.display()),
            ));
        }
        if current.is_none() {
            options.push((None, true, "Trust (this session only)".to_owned()));
        }
        options.push((Some(cwd.as_path()), false, "Do not trust".to_owned()));
        if current.is_none() {
            options.push((None, false, "Do not trust (this session only)".to_owned()));
        }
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
        choose("Thinking Level", labels, &indices, current, true)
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
        args: &pi_port::Args,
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
mod display_rows;
#[cfg(any(unix, windows))]
mod editor;
#[cfg(any(unix, windows))]
mod editor_completion;
#[cfg(any(unix, windows))]
mod editor_layout;
#[cfg(any(unix, windows))]
mod editor_viewport;
mod keybinding_config;
#[cfg(any(unix, windows))]
mod keybindings;
#[cfg(any(unix, windows))]
mod keyboard_protocol;
mod legacy_auth;
#[cfg(test)]
mod model_resolver_cases;
#[cfg(test)]
mod resource_loader_cases;
mod shell;
mod skills;
#[cfg_attr(not(test), allow(dead_code))]
mod stdin_buffer;
#[cfg(all(test, any(unix, windows)))]
mod stdin_buffer_cases;
mod stream;
mod stream_json;
mod system_prompt;
mod templates;
#[cfg(any(unix, windows))]
mod terminal;
mod terminal_image;
mod thinking;
mod tool_arguments;
mod tool_history;
mod tools;
mod tools_manager;
mod upload;
#[cfg(all(test, any(unix, windows)))]
mod upstream_keys_cases;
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
use pi_port::{Args, parse_args};
use std::io::{self, IsTerminal, Read};
use std::process::ExitCode;

type Error = Box<dyn std::error::Error>;

fn run(mut args: Args) -> Result<(), Error> {
    let diagnostics = args
        .diagnostics()
        .map(|(level, message)| format!("{level}: {message}"));
    if !args.errors.is_empty() {
        return Err(diagnostics.collect::<Vec<_>>().join("\n").into());
    }
    for warning in diagnostics {
        eprintln!("{warning}");
    }
    if args.version {
        println!("{}", env!("CARGO_PKG_VERSION"));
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
        && pi_port::normalize_session_name(name).is_none()
    {
        return Err("Error: --name requires a non-empty value".into());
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
        print!("{}", include_str!("help.txt"));
        match flags {
            Ok(text) => print!("{text}"),
            Err(error) => eprintln!("Unable to list extension flags: {error}"),
        }
        return Ok(());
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
    let Some(mut agent) = startup_session::open(&mut args)? else {
        return Ok(());
    };
    if args.mode.as_deref() == Some("rpc") {
        catalog::refresh_background(&agent.prompt_resources.providers, args.offline);
        return rpc::run(args, agent);
    }
    let json_mode = args.mode.as_deref() == Some("json");
    let mut sink = events::Events::new(json_mode);
    let mut stdin = Vec::new();
    if !io::stdin().is_terminal() {
        io::stdin().read_to_end(&mut stdin)?;
    }
    let (file_text, mut images) = input::attachments(&args.file_args)?;
    let prompts = input::prompts(
        String::from_utf8_lossy(&stdin).trim_matches(pi_port::ecmascript_whitespace),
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
    #[cfg(unix)]
    let _signal_handle = terminal::install_signal_handler(std::sync::Arc::new(
        std::sync::Mutex::new(sink.cancel.clone()),
    ))?;
    if json_mode {
        sink.emit(match &agent.session {
            Some(s) => s.header.clone(),
            None => session::memory_header(args.session_id.as_deref())?,
        })?
    }
    agent.session_event(
        json::object! {"type":"session_start",reason:"startup"},
        &sink,
    )?;
    let result = (|| {
        let prompt_result = |result: Result<(), Error>| match result {
            Err(error) if error.is::<agent::AssistantFailure>() => Ok(()),
            result => result,
        };
        prompt_result(agent.run_triggered_messages(&mut sink))?;
        for prompt in prompts {
            agent.finish_print_followups(&mut sink, false)?;
            prompt_result(
                agent
                    .prompt(prompt, std::mem::take(&mut images), &mut sink)
                    .map(|_| ()),
            )?;
        }
        if !json_mode && let Some(session) = &agent.session {
            let history = session.projected_messages()?;
            if let Some(message) = history.last().filter(|m| m["role"] == "assistant") {
                if let Some(reason @ ("error" | "aborted")) = message["stopReason"].as_str() {
                    return Err(message["errorMessage"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("Request {reason}"))
                        .into());
                }
                for block in message["content"].members().filter(|b| b["type"] == "text") {
                    println!(
                        "{}",
                        crate::unicode::replace_lone(block["text"].as_str().unwrap_or_default())
                    );
                }
            }
        }
        Ok(())
    })();
    let result = result.and(agent.session_event(
        json::object! {"type":"session_shutdown",reason:"quit"},
        &sink,
    ));
    let result = result.and(agent.finish_print_followups(&mut sink, true));
    // Upstream print mode disposes, then exits 129 (SIGHUP) / 143 (SIGTERM).
    #[cfg(unix)]
    {
        let signal = terminal::process_signal();
        if signal != 0 {
            std::process::exit(128 + signal);
        }
    }
    result
}
fn main() -> ExitCode {
    let arguments = std::env::args().skip(1).collect::<Vec<_>>();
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
    } else if args.peek().is_some_and(|arg| arg == "mcp") {
        args.next();
        mcp::run(args.collect())
    } else if args.peek().is_some_and(|arg| arg == "config") {
        args.next();
        package_config::run(args.collect())
    } else if args.peek().is_some_and(|arg| arg == "auth") {
        args.next();
        auth_command::run(args.collect())
    } else {
        run(parse_args(args)).map(|()| ExitCode::SUCCESS)
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
