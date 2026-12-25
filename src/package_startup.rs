//! Prepare configured package installations before enumerating their resources.
use crate::{Error, resources::Resources};
use std::collections::HashSet;
use std::io::{self, IsTerminal};

/// The project trust hook loads user and explicitly requested extensions before
/// project settings become visible. Retain prepared sources across both phases.
#[derive(Default)]
pub(super) struct Preparation(HashSet<(&'static str, String)>);
impl Preparation {
    pub(super) fn run(
        &mut self,
        resources: &mut Resources,
        args: &typo::Args,
        // Package commands must work, to repair or remove it, when a source
        // cannot be installed.
        required: bool,
    ) -> Result<(), Error> {
        if resources.user_settings["packages"].is_empty()
            && resources.project_settings["packages"].is_empty()
            && args.extension.is_empty()
        {
            return Ok(());
        }
        let configured = crate::package_resources::configured_sources(resources);
        let redirect =
            args.redirect_startup_output(io::stdin().is_terminal(), io::stdout().is_terminal());
        let sources = configured
            .into_iter()
            .map(|pkg| (pkg.install_scope, pkg.install_source))
            .chain(
                args.extension
                    .iter()
                    .filter(|source| !source.starts_with("builtin:"))
                    .map(|source| ("temporary", source.clone())),
            );
        for (scope, source) in sources {
            if !self.0.insert((scope, source.clone())) {
                continue;
            }
            let installed = crate::packages::ensure_installed(
                &resources.agent,
                &resources.cwd,
                scope,
                &source,
                resources.setting("npmCommand"),
                crate::resources::offline(args.offline),
                redirect,
            );
            let installed = match installed {
                Err(error) if !required => {
                    eprintln!("Warning: Could not install package: {error}");
                    None
                }
                result => result?,
            };
            if installed.is_none() {
                if scope != "temporary"
                    && let Some(path) = crate::packages::missing_local(&resources.agent, &resources.cwd, scope, &source)
                {
                    warn_missing(&path, &source);
                }
                resources
                    .unavailable_packages
                    .entry(scope)
                    .or_default()
                    .insert(source);
            }
        }
        Ok(())
    }
}

/// Say once that a configured package folder is gone: its tools and commands are too.
fn warn_missing(path: &std::path::Path, source: &str) {
    static SAID: std::sync::Mutex<Vec<std::path::PathBuf>> = std::sync::Mutex::new(Vec::new());
    let mut said = SAID.lock().unwrap();
    if !said.iter().any(|told| told == path) {
        said.push(path.to_owned());
        eprintln!(
            "Warning: Package folder not found: {}. Restore it, or run: typo remove {source}",
            path.display()
        );
    }
}
