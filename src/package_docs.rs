//! Packaged documentation lookup, mirroring Pi 1.0 `config.ts`.
//!
//! Pi resolves its package directory from `PI_PACKAGE_DIR`, else from the
//! executable location (Bun binary: next to the executable; Node: the package
//! root), then points the model at `README.md`, `docs/`, and `examples/`
//! inside it. This port is a single Rust binary, so the distributable layout
//! is the same idea: the binary may be shipped next to `docs/` and
//! `examples/` (release tarball), or under a `bin/` directory of a package
//! root that holds them. When no local docs are installed (for example a
//! plain `cargo install`), callers fall back to the pinned online docs so
//! the prompt never points at paths that do not exist. The local-path
//! prompt text is from Pi 1.0 under the MIT license (Mario Zechner and
//! the Pi contributors); this port is an independent Rust project owned
//! by dennisonbertram.

use std::path::{Path, PathBuf};

pub(crate) const ONLINE_DOCS: &str =
    "https://github.com/earendil-works/pi/tree/v1.0.0/packages/coding-agent/docs";
const ONLINE_PROVIDERS: &str =
    "https://github.com/earendil-works/pi/blob/v1.0.0/packages/coding-agent/docs/providers.md";
const ONLINE_MODELS: &str =
    "https://github.com/earendil-works/pi/blob/v1.0.0/packages/coding-agent/docs/models.md";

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
pub(crate) fn package_dir_from(env_dir: Option<PathBuf>, exe_path: &Path) -> Option<PathBuf> {
    if let Some(dir) = env_dir.filter(|d| !d.as_os_str().is_empty()) {
        let dir = dir
            .to_str()
            .and_then(crate::path_input::expand_home)
            .unwrap_or(dir);
        return Some(absolute(dir));
    }
    let exe_dir = exe_path.parent()?;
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
        .map(Path::to_path_buf)
}

pub(crate) fn package_dir() -> Option<PathBuf> {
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

pub(crate) fn lookup() -> Option<PackageDocs> {
    package_dir().map(|dir| lookup_from(&dir))
}

/// The `docs` system-prompt section body. With packaged docs this is Pi
/// 1.0's text verbatim (local absolute paths); without them it falls back
/// to the pinned online documentation.
pub(crate) fn docs_section_body() -> String {
    match lookup() {
        Some(found) => docs_section_body_for(&found),
        None => format!(
            "Pi documentation (read only when the user asks about pi itself, its SDK, extensions, themes, skills, or TUI):\n{ONLINE_DOCS}"
        ),
    }
}

pub(crate) fn docs_section_body_for(found: &PackageDocs) -> String {
    format!(
        "Pi documentation (read only when the user asks about pi itself, its SDK, extensions, themes, skills, or TUI):\n\
         - Main documentation: {}\n\
         - Additional docs: {}\n\
         - Examples: {} (extensions, custom tools, SDK)\n\
         - When reading pi docs or examples, resolve docs/... under Additional docs and examples/... under Examples, not the current working directory\n\
         - When asked about: extensions (docs/extensions.md, examples/extensions/), themes (docs/themes.md), skills (docs/skills.md), prompt templates (docs/prompt-templates.md), TUI components (docs/tui.md), keybindings (docs/keybindings.md), SDK integrations (docs/sdk.md), custom providers (docs/custom-provider.md), adding models (docs/models.md), pi packages (docs/packages.md), environment variables (docs/environment-variables.md), MCP servers (docs/mcp.md), codemode scripts and non-LLM models such as classifiers and image models (docs/codemode.md)\n\
         - When working on pi topics, read the docs and examples, and follow .md cross-references before implementing\n\
         - Always read pi .md files completely and follow links to related docs (e.g., tui.md for TUI API details)",
        found.readme.display(),
        found.docs.display(),
        found.examples.display()
    )
}

/// Provider login guidance (`auth-guidance.ts`): local doc paths when
/// packaged, the pinned online docs otherwise.
pub(crate) fn login_help() -> String {
    match lookup() {
        Some(found) => format!(
            "Use /login to log into a provider via OAuth or API key. See:\n  {}\n  {}",
            found.docs.join("providers.md").display(),
            found.docs.join("models.md").display()
        ),
        None => format!(
            "Use /login to log into a provider via OAuth or API key. See:\n  {ONLINE_PROVIDERS}\n  {ONLINE_MODELS}"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn staging(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pi-port-package-docs-{label}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn env_override_wins_and_is_made_absolute() {
        let exe = Path::new("/anywhere/bin/pi-port");
        let dir = package_dir_from(Some(PathBuf::from("relative/pkg")), exe).unwrap();
        assert!(dir.is_absolute());
        assert!(dir.ends_with("relative/pkg"));
        // An empty override is ignored, like an unset one.
        assert_eq!(
            package_dir_from(Some(PathBuf::new()), Path::new("/nope/pi-port")),
            None
        );
    }

    #[test]
    fn finds_docs_next_to_the_executable_and_above_bin() {
        let root = staging("layout");
        fs::create_dir_all(root.join("docs")).unwrap();
        fs::create_dir_all(root.join("examples")).unwrap();
        fs::write(root.join("README.md"), "readme").unwrap();
        // Binary shipped next to the docs (official Pi layout).
        assert_eq!(
            package_dir_from(None, &root.join("pi-port")),
            Some(root.clone())
        );
        // Binary under bin/ of the package root (cargo-dist style layout).
        fs::create_dir_all(root.join("bin")).unwrap();
        assert_eq!(
            package_dir_from(None, &root.join("bin/pi-port")),
            Some(root.clone())
        );
        let found = lookup_from(&root);
        assert_eq!(found.docs, root.join("docs"));
        assert_eq!(found.examples, root.join("examples"));
        assert_eq!(found.readme, root.join("README.md"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn no_local_docs_means_no_package_dir_and_online_fallback() {
        let root = staging("empty");
        // A docs directory alone may belong to an unrelated installation.
        fs::create_dir(root.join("docs")).unwrap();
        assert_eq!(package_dir_from(None, &root.join("pi-port")), None);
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
}
