//! Packaged documentation lookup, mirroring Pi 1.0 `config.ts`.
//!
//! Pi resolves its package directory from `PI_PACKAGE_DIR`, else from the
//! executable location (Bun binary: next to the executable; Node: the package
//! root), then points the model at `README.md`, `docs/`, and `examples/`
//! inside it. This port is a single Rust binary, so the distributable layout
//! is the same idea: the binary may be shipped next to `docs/` and
//! `examples/` (release tarball), or under a `bin/` directory of a package
//! root that holds them. A standalone binary uses its own directory even
//! when the documentation is absent, matching Pi's Bun executable. The
//! prompt text is from Pi 1.0 under the MIT license (Mario Zechner and
//! the Pi contributors); this port is an independent Rust project owned
//! by dennisonbertram.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PackageDocs {
    pub readme: PathBuf,
    pub docs: PathBuf,
    pub examples: PathBuf,
}

fn absolute(path: PathBuf) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| PathBuf::from("."))
}

/// Resolve the package directory from an explicit override and the
/// executable path. The override wins and is trusted as-is (Pi does the
/// same). Otherwise look for the distributed docs beside the binary, or
/// one level up for installations that put executables in `bin/`.
pub(crate) fn package_dir_from(env_dir: Option<PathBuf>, exe_path: &Path) -> PathBuf {
    if let Some(dir) = env_dir.filter(|d| !d.as_os_str().is_empty()) {
        let dir = dir
            .to_str()
            .and_then(crate::path_input::expand_home)
            .unwrap_or(dir);
        return absolute(dir);
    }
    let exe_dir = exe_path.parent().unwrap_or(Path::new("."));
    let bin_parent = exe_dir
        .parent()
        .filter(|_| exe_dir.file_name().is_some_and(|name| name == "bin"));
    std::iter::once(exe_dir)
        .chain(bin_parent)
        .find(|candidate| {
            candidate.join("README.md").is_file()
                && candidate.join("docs").is_dir()
                && candidate.join("examples").is_dir()
        })
        .unwrap_or(exe_dir)
        .to_owned()
}

pub(crate) fn package_dir() -> PathBuf {
    let env_dir = std::env::var_os("PI_PACKAGE_DIR").map(PathBuf::from);
    let exe = std::env::current_exe().unwrap_or_default();
    package_dir_from(env_dir, &exe)
}

pub(crate) fn lookup_from(package_dir: &Path) -> PackageDocs {
    PackageDocs {
        readme: package_dir.join("README.md"),
        docs: package_dir.join("docs"),
        examples: package_dir.join("examples"),
    }
}

fn lookup() -> PackageDocs {
    lookup_from(&package_dir())
}

pub(crate) fn docs_section_body() -> String {
    docs_section_body_for(&lookup())
}

pub(crate) fn docs_section_body_for(found: &PackageDocs) -> String {
    let mut body = String::new();
    // The reference docs ship beside the program in release archives. A plain copy of the
    // binary has none, so do not point the agent at folders that do not exist.
    if found.docs.is_dir() {
        body.push_str(&format!(
            "Reference documentation (Pi-compatible; read only when the user asks about Typo itself, its SDK, extensions, themes, skills, or TUI):\n\
             - Main documentation: {}\n\
             - Additional docs: {}\n\
             - Examples: {} (extensions, custom tools, SDK)\n\
             - Resolve docs/... under Additional docs and examples/... under Examples, not the current working directory\n\
             - For: extensions (docs/extensions.md, examples/extensions/), themes (docs/themes.md), skills (docs/skills.md), prompt templates (docs/prompt-templates.md), TUI components (docs/tui.md), keybindings (docs/keybindings.md), SDK integrations (docs/sdk.md), custom providers (docs/custom-provider.md), adding models (docs/models.md), packages (docs/packages.md), environment variables (docs/environment-variables.md), MCP servers (docs/mcp.md), codemode scripts and non-LLM models such as classifiers and image models (docs/codemode.md)\n\
             - Read the relevant .md files completely and follow links to related docs before implementing\n",
            found.readme.display(),
            found.docs.display(),
            found.examples.display()
        ));
    }
    body.push_str(
        "Typo guide (built in, always matches this version): run `typo guide` for the topics, or `typo guide <topic>` for tools, mcp, skills, secrets, subagents, hooks, schedule, statusline, permissions or automation. Use it when asked how to extend or configure Typo.\n\
         Secrets: never ask the user to paste a password, token or API key into the chat, and never write one into a file, command line or config. Run `typo guide secrets` first: the user pastes it into the vault (`typo secret set NAME`), or you write a script that reads it from the clipboard and sends it straight to where it belongs.",
    );
    body
}

/// Provider login guidance from the same package as the system prompt.
pub(crate) fn login_help() -> String {
    let found = lookup();
    let providers = found.docs.join("providers.md");
    let models = found.docs.join("models.md");
    if providers.exists() && models.exists() {
        format!(
            "Use /login or /provider to log into a provider via OAuth or API key. See:\n  {}\n  {}",
            providers.display(),
            models.display()
        )
    } else {
        "Use /login or /provider (or /setup) to add a provider, API key, or custom model."
            .to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn staging(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "typo-package-docs-{label}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn env_override_wins_and_is_made_absolute() {
        let exe = Path::new("/anywhere/bin/typo");
        let dir = package_dir_from(Some(PathBuf::from("relative/pkg")), exe);
        assert!(dir.is_absolute());
        assert!(dir.ends_with("relative/pkg"));
        // An empty override is ignored, like an unset one.
        assert_eq!(
            package_dir_from(Some(PathBuf::new()), Path::new("/nope/typo")),
            PathBuf::from("/nope")
        );
    }

    #[test]
    fn finds_docs_next_to_the_executable_and_above_bin() {
        let root = staging("layout");
        fs::create_dir_all(root.join("docs")).unwrap();
        fs::create_dir_all(root.join("examples")).unwrap();
        fs::write(root.join("README.md"), "readme").unwrap();
        // Binary shipped next to the docs (official Pi layout).
        assert_eq!(package_dir_from(None, &root.join("typo")), root.clone());
        // Binary under bin/ of the package root (cargo-dist style layout).
        fs::create_dir_all(root.join("bin")).unwrap();
        assert_eq!(
            package_dir_from(None, &root.join("bin/typo")),
            root.clone()
        );
        let found = lookup_from(&root);
        assert_eq!(found.docs, root.join("docs"));
        assert_eq!(found.examples, root.join("examples"));
        assert_eq!(found.readme, root.join("README.md"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_standalone_binary_uses_its_own_directory() {
        let root = staging("empty");
        // A docs directory alone may belong to an unrelated installation.
        fs::create_dir(root.join("docs")).unwrap();
        assert_eq!(package_dir_from(None, &root.join("typo")), root);
        let body = docs_section_body_for(&lookup_from(&root));
        assert!(body.contains(&format!(
            "- Additional docs: {}",
            root.join("docs").display()
        )));
        assert!(body.contains(&format!(
            "- Examples: {} (extensions, custom tools, SDK)",
            root.join("examples").display()
        )));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_missing_docs_folder_is_not_advertised_but_the_guide_always_is() {
        let root = staging("nodocs");
        let body = docs_section_body_for(&lookup_from(&root));
        assert!(!body.contains("Additional docs"), "{body}");
        assert!(body.contains("typo guide"), "{body}");
        assert!(body.contains("never ask the user to paste"), "{body}");
        let _ = fs::remove_dir_all(&root);
    }
}
