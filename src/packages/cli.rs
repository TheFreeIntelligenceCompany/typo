use super::*;
use super::transport::redact;
use std::process::ExitCode;

pub(crate) fn run(args: Vec<String>) -> Result<ExitCode, Error> {
    let command = match args[0].as_str() {
        "uninstall" => "remove",
        s => s,
    };
    let usage = match command {
        "install" => "typo install <source> [-l] [--approve|--no-approve]",
        "remove" => "typo remove <source> [-l] [--approve|--no-approve]",
        "update" => {
            "typo update [source|self|pi] [--self|--extensions|--models|--all] [--extension <source>] [--approve|--no-approve] [--force]"
        }
        _ => "typo list [--approve|--no-approve]",
    };
    let usage_error = |message: &str| format!("{message}\nUsage: {usage}");
    if args
        .iter()
        .skip(1)
        .any(|a| matches!(a.as_str(), "-h" | "--help"))
    {
        let detail = match command {
            "install" => {
                "Install a package and save its source. Source examples:\n  npm:@scope/name\n  git:github.com/owner/repo\n  git:git@github.com:owner/repo\n  https://github.com/owner/repo\n  ssh://git@github.com/owner/repo\n  ./local/path"
            }
            "remove" => {
                "Remove a package and its source from settings.\nAlias: typo uninstall <source> [-l]"
            }
            "update" => {
                "Update typo, installed packages, or model catalogs.\n\n  --self                  Update typo only (the default)\n  --extensions            Update installed packages only\n  --models                Refresh model catalogs only\n  --all                   Update typo and installed packages\n  --extension <source>    Update one package only\n  --force                 Reinstall typo even if the current version is latest"
            }
            _ => "List packages configured in user and trusted project settings.",
        };
        println!("Usage:\n  {usage}\n\n{detail}\n");
        if matches!(command, "install" | "remove") {
            println!("  -l, --local       Modify project settings (.pi/settings.json)");
        }
        println!(
            "  -a, --approve     Trust project-local files for this command\n  -na, --no-approve Ignore project-local files for this command"
        );
        return Ok(ExitCode::SUCCESS);
    }
    let mut args = args[1..].iter().peekable();
    let mut source = None;
    let mut extension = None;
    let mut local = false;
    let mut approval = None;
    let mut all = false;
    let mut this = false;
    let mut force = false;
    let mut extensions = false;
    let mut models = false;
    let mut invalid_option = None;
    let mut invalid_argument = None;
    let mut missing_extension = false;
    let mut duplicate_extension = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-l" | "--local" if matches!(command, "install" | "remove") => local = true,
            "-a" | "--approve" => approval = Some(true),
            "-na" | "--no-approve" => approval = Some(false),
            "--self" if command == "update" => this = true,
            "--extensions" if command == "update" => extensions = true,
            "--all" if command == "update" => all = true,
            "--models" if command == "update" => models = true,
            "--force" if command == "update" => force = true,
            "--extension" if command == "update" => {
                if args
                    .peek()
                    .is_none_or(|s| s.is_empty() || s.starts_with('-'))
                {
                    missing_extension = true;
                } else {
                    let value = args.next().expect("peeked extension source");
                    duplicate_extension |= extension.replace(value.as_str()).is_some();
                }
            }
            arg if arg.starts_with('-') => {
                invalid_option.get_or_insert(arg);
            }
            arg => {
                if source.replace(arg).is_some() {
                    invalid_argument.get_or_insert(arg);
                }
            }
        }
    }
    if let Some(arg) = invalid_option {
        return Err(format!(
            "Unknown option {arg} for \"{command}\".\nUse \"typo --help\" or \"{usage}\"."
        )
        .into());
    }
    if missing_extension {
        return Err(usage_error("Missing value for --extension.").into());
    }
    if let Some(arg) = invalid_argument {
        return Err(usage_error(&format!("Unexpected argument {arg}.")).into());
    }
    if matches!(command, "install" | "remove") && source.is_none() {
        return Err(usage_error(&format!("Missing {command} source.")).into());
    }
    let self_source = matches!(source, Some("self" | "pi" | "typo"));
    let conflict = match () {
        _ if duplicate_extension => Some("--extension can only be provided once"),
        _ if all && (this || extensions || models || extension.is_some()) => {
            Some("--all cannot be combined with --self, --extensions, --models, or --extension")
        }
        _ if all && source.is_some() => Some("--all cannot be combined with a positional source"),
        _ if models && (this || extensions || extension.is_some()) => {
            Some("--models cannot be combined with --self, --extensions, --all, or --extension")
        }
        _ if models && source.is_some() => {
            Some("--models cannot be combined with a positional source")
        }
        _ if extension.is_some() && (this || extensions) => {
            Some("--extension cannot be combined with --self, --extensions, or --all")
        }
        _ if extension.is_some() && source.is_some() => {
            Some("--extension cannot be combined with a positional source")
        }
        _ if !self_source && source.is_some() && (this || extensions) => {
            Some("positional update targets cannot be combined with --self, --extensions, or --all")
        }
        _ => None,
    };
    if let Some(message) = conflict {
        return Err(usage_error(message).into());
    }
    let cwd = std::env::current_dir()?;
    if models {
        crate::catalog::update_models(&cwd)?;
        return Ok(ExitCode::SUCCESS);
    }
    let agent = std::path::absolute(resources::agent_dir()?)?;
    if command == "update" && approval.is_none() {
        approval = Some(
            resources::saved_trust(&resources::config(&agent, "trust.json")?, &cwd)?
                .is_some_and(|(_, trusted)| trusted),
        );
    }
    let settings = if command == "update" {
        resources::Resources::load(&cwd, approval)?
    } else {
        resources::Resources::for_package_command(&cwd, approval)?
    };
    let npm = Npm::new(settings.setting("npmCommand"))?.with_inherited_stdio();
    match command {
        "install" | "remove" => {
            let source = source.expect("package source was validated");
            if local && !settings.trusted {
                return Err(
                    "Project is not trusted. Use --approve to modify local package config.".into(),
                );
            }
            let action = if command == "install" {
                "Installing"
            } else {
                "Removing"
            };
            println!("{action} {}...", redact(source));
            let result = mutate(
                &agent,
                &cwd,
                if local { "project" } else { "user" },
                source,
                &npm,
                command == "remove",
            );
            // Pi's top-level handler prefixes thrown install errors with
            // `Error: `; remove's no-match diagnostic is printed bare.
            match (command, result) {
                ("install", Err(e)) if !e.to_string().starts_with("Error: ") => {
                    return Err(format!("Error: {e}").into());
                }
                (_, result) => result?,
            }
            println!(
                "{} {}",
                if command == "install" {
                    "Installed"
                } else {
                    "Removed"
                },
                redact(source)
            );
            // Installing may have made this a folder with project files, which needs trust.
            if local && command == "install" && !resources::Resources::load(&cwd, None)?.trusted {
                println!("This folder is not trusted, so Typo does not load the package here yet. Start typo here and run /trust.");
            }
        }
        "list" => {
            let mut found = false;
            for scope in ["user", "project"] {
                if scope == "project" && !settings.trusted {
                    continue;
                }
                let config = if scope == "user" {
                    &settings.user_settings
                } else {
                    &settings.project_settings
                };
                if let Ok(base) = scope_dir(&agent, &cwd, scope) {
                    warn_not_a_list(config, &base.join("settings.json"));
                }
                let entries = &config["packages"];
                if entries.is_empty() || !entries.is_array() {
                    continue;
                }
                if found {
                    println!();
                }
                found = true;
                println!(
                    "{} packages:",
                    if scope == "user" { "User" } else { "Project" }
                );
                for item in entries.members() {
                    if let Some(s) = source_str(item) {
                        println!("  {s}{}", if item.is_object() { " (filtered)" } else { "" });
                        if let Some(path) = Source::parse(s)
                            .ok()
                            .and_then(|src| existing(&src, &agent, &cwd, scope, &npm))
                        {
                            println!("    {}", path.display());
                        } else if let Some(path) = missing_local(&agent, &cwd, scope, s) {
                            println!("    {} (missing)", path.display());
                        }
                    }
                }
            }
            if !settings.trusted && !resources::runtime_settings(&scope_dir(&agent, &cwd, "project")?)["packages"].is_empty() {
                println!(
                    "{}Project packages are left out: this folder is not trusted. Show them with `typo list --approve`, or run /trust in Typo.",
                    if found { "\n" } else { "" }
                );
            } else if !found {
                println!("No packages installed.");
            }
        }
        "update" => {
            let target = extension.or(source.filter(|_| !self_source));
            if all || extensions || target.is_some() {
                update(&agent, &cwd, settings.trusted, &npm, target)?;
                println!("Updated {}", target.unwrap_or("packages"));
            }
            if all || this || self_source || (!extensions && target.is_none()) {
                if !(this || self_source || all || extensions) {
                    println!(
                        "Extensions are skipped. Run typo update --extensions to update extensions."
                    );
                }
                self_update::run(force)?;
            }
        }
        _ => return Err("Unknown package command".into()),
    }
    Ok(ExitCode::SUCCESS)
}

/// Anything but a list configures no package, which would otherwise look like success.
fn warn_not_a_list(settings: &Value, file: &Path) {
    if settings.has_key("packages") && !settings["packages"].is_array() {
        eprintln!("Warning: \"packages\" in {} is not a list, so no package is loaded from it.", file.display());
    }
}

fn update(
    agent: &Path,
    cwd: &Path,
    trusted: bool,
    npm: &Npm,
    target: Option<&str>,
) -> Result<(), Error> {
    let identity = target
        .map(|s| Source::parse(s)?.identity(cwd))
        .transpose()?;
    let mut found = false;
    let mut suggestion = None;
    for scope in ["user", "project"] {
        if scope == "project" && !trusted {
            continue;
        }
        let base = scope_dir(agent, cwd, scope)?;
        let mut cfg = resources::runtime_settings(&base);
        warn_not_a_list(&cfg, &base.join("settings.json"));
        if cfg["packages"].is_empty() {
            continue;
        }
        let offline = resources::offline(false);
        // Hold the scope lock across version checks and installs so concurrent removes stay removed.
        let _guard = if offline {
            None
        } else {
            let guard = lock(agent, cwd, scope)?;
            cfg = resources::runtime_settings(&base);
            Some(guard)
        };
        let mut npm_checks = Vec::new();
        let mut git_sources = Vec::new();
        for item in cfg["packages"].members() {
            let Some(name) = source_str(item) else {
                continue;
            };
            let parsed = match Source::parse(name) {
                Ok(parsed) => parsed,
                // One bad entry must not stop the others from updating.
                Err(error) => {
                    eprintln!(
                        "Warning: skipped \"{}\" in {}: {error}. Remove it with typo remove.",
                        redact(name),
                        base.join("settings.json").display()
                    );
                    continue;
                }
            };
            if identity
                .as_ref()
                .is_some_and(|k| parsed.identity(&base).ok().as_ref() != Some(k))
            {
                if let Some(target) = target
                    && suggestion.is_none()
                {
                    let matches = match &parsed {
                        Source::Npm { name, spec, .. } => target == name || target == spec,
                        Source::Git {
                            host,
                            path,
                            reference,
                            ..
                        } => {
                            let shorthand = format!("{host}/{path}");
                            target == shorthand
                                || reference
                                    .as_ref()
                                    .is_some_and(|r| target == format!("{shorthand}@{r}"))
                        }
                        _ => false,
                    };
                    if matches {
                        suggestion = Some(name.to_owned());
                    }
                }
                continue;
            }
            found = true;
            if offline {
                continue;
            }
            match &parsed {
                Source::Npm { spec, version, .. }
                    if !version.as_deref().is_some_and(transport::exact) =>
                {
                    npm_checks.push((
                        spec.clone(),
                        version.clone(),
                        parsed.path(agent, cwd, scope)?,
                    ));
                }
                Source::Git { .. } => git_sources.push((name, parsed)),
                _ => {}
            }
        }
        let checks = parallel(&npm_checks, |(spec, version, path)| {
            Ok(npm.needs_update(cwd, spec, version.as_deref(), path))
        })?;
        let npm_targets: Vec<_> = npm_checks
            .into_iter()
            .zip(checks)
            .filter_map(|((spec, version, _), needed)| needed.then_some((spec, version)))
            .collect();
        // An explicitly repeated or nested checkout must finish before the next one mutates it.
        let paths = git_sources
            .iter()
            .map(|(_, s)| s.path(agent, cwd, scope))
            .collect::<Result<Vec<_>, _>>()?;
        if paths.iter().enumerate().any(|(i, p)| {
            paths[..i]
                .iter()
                .any(|q| p.starts_with(q) || q.starts_with(p))
        }) {
            for (label, src) in &git_sources {
                println!("Updating {label}...");
                install(agent, cwd, scope, src, npm)?;
            }
        } else {
            parallel(&git_sources, |(label, src)| {
                println!("Updating {label}...");
                install(agent, cwd, scope, src, npm).map_err(|e| e.to_string())
            })?;
        }
        if !npm_targets.is_empty() {
            if let [(spec, _)] = npm_targets.as_slice() {
                println!("Updating npm:{spec}...");
            } else {
                println!("Updating {scope} npm packages...");
            }
            let npm_specs: Vec<_> = npm_targets
                .into_iter()
                .map(|(spec, version)| {
                    if version.is_some() {
                        spec
                    } else {
                        format!("{spec}@latest")
                    }
                })
                .collect();
            let root = base.join("npm");
            check_managed(&base, &root.join("node_modules"))?;
            npm.install(
                &root,
                &npm_specs.iter().map(String::as_str).collect::<Vec<_>>(),
            )?;
        }
    }
    if let Some(target) = target
        && !found
    {
        let hint = suggestion
            .map(|s| format!(". Did you mean {s}?"))
            .unwrap_or_default();
        return Err(format!("Error: No matching package found for {target}{hint}").into());
    }
    Ok(())
}

// Pi limits both registry checks and Git updates to four concurrent jobs.
fn parallel<T: Sync, R: Send>(
    jobs: &[T],
    process: impl Fn(&T) -> Result<R, String> + Sync,
) -> Result<Vec<R>, Error> {
    let mut results = Vec::with_capacity(jobs.len());
    for batch in jobs.chunks(4) {
        std::thread::scope(|scope| -> Result<(), Error> {
            let workers: Vec<_> = batch
                .iter()
                .map(|job| scope.spawn(|| process(job)))
                .collect();
            for worker in workers {
                results.push(
                    worker
                        .join()
                        .map_err(|_| "Package update worker exited")??,
                );
            }
            Ok(())
        })?;
    }
    Ok(results)
}
