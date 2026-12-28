//! FreePi compact startup header and `Update Available` banner.
//!
//! Mirrors `packages/cli/src/header.ts`:
//! ```text
//!  ›π free-pi v0.6.28 · 🔥 Particle-1 · Free Unlimited: limited time
//!  ~/develop/typo (freepi)
//!
//!  ────────────────────────────────────────────────────────────────────────
//!  Update Available
//!  New version 0.6.29 is available. Run /update
//!  ────────────────────────────────────────────────────────────────────────
//! ```

use crate::freepi::{self, auth};
use std::path::Path;

pub const FREE_LABEL: &str = "Free Unlimited: limited time";
const UPDATE_MAX_WIDTH: usize = 100;

/// Render the amber-bordered `Update Available` banner matching `packages/cli/src/header.ts`.
pub fn update_banner_lines(latest: &str, width: usize) -> Vec<String> {
    let inner = width.saturating_sub(1).min(UPDATE_MAX_WIDTH);
    if inner == 0 {
        return Vec::new();
    }
    let no_color = std::env::var_os("NO_COLOR").is_some();
    let warn = if no_color { String::new() } else { crate::canvas::fg_color([217, 164, 65]) };
    let bold = if no_color { "" } else { "\x1b[1m" };
    let dim = if no_color { "" } else { "\x1b[2m" };
    let reset = if no_color { "" } else { "\x1b[0m" };

    let border = format!("{warn}{}{reset}", "─".repeat(inner));
    let headline = format!("{warn}{bold}Update Available{reset}");
    let detail = format!("{dim}New version {latest} is available. Run /update{reset}");

    vec![String::new(), border.clone(), headline, detail, border]
}

/// Return the formatted amber `Update Available` banner block ONLY when
/// `/client-version` advertises a newer **Typo** release (`typo.latest` / `typo.min`)
/// than `env!("CARGO_PKG_VERSION")`. Never nags Typo users about npm `free-pi-cli` versions.
pub fn update_banner_if_available(width: usize) -> Option<String> {
    let current = freepi::typo_version();
    let latest = freepi::state()
        .lock()
        .ok()
        .and_then(|st| st.latest_client_version.clone())
        .and_then(|info| {
            let candidate = info.typo_latest.as_deref().or(info.typo_min.as_deref())?;
            auth::compare_semver(current, candidate)
                .is_lt()
                .then(|| candidate.to_owned())
        })?;
    let lines = update_banner_lines(&latest, width);
    if lines.is_empty() {
        return None;
    }
    Some(
        lines
            .into_iter()
            .map(|l| if l.is_empty() { l } else { format!(" {l}") })
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

/// Read the checked-out git branch for `cwd` directly from `.git/HEAD` (no git subprocess).
pub fn git_branch(cwd: &Path) -> Option<String> {
    let mut dir = cwd.to_path_buf();
    loop {
        let dot_git = dir.join(".git");
        if let Ok(meta) = std::fs::symlink_metadata(&dot_git) {
            let head_path = if meta.is_dir() {
                dot_git.join("HEAD")
            } else if meta.is_file() {
                let text = std::fs::read_to_string(&dot_git).ok()?;
                let ptr = text.lines().next()?.strip_prefix("gitdir:")?.trim();
                let resolved = if Path::new(ptr).is_absolute() {
                    std::path::PathBuf::from(ptr)
                } else {
                    dir.join(ptr)
                };
                resolved.join("HEAD")
            } else {
                return None;
            };
            let head = std::fs::read_to_string(head_path).ok()?;
            let branch = head.trim().strip_prefix("ref: refs/heads/")?.trim();
            if branch.is_empty() || branch == ".invalid" {
                return None;
            }
            return Some(branch.to_owned());
        }
        if !dir.pop() {
            return None;
        }
    }
}

/// Render the FreePi startup header (and `Update Available` banner if a newer
/// version is advertised by `/client-version`).
pub fn render_header(
    model_name: &str,
    is_free_unlimited: bool,
    cwd: &Path,
    width: usize,
) -> String {
    let no_color = std::env::var_os("NO_COLOR").is_some();
    let accent = if no_color { String::new() } else { crate::canvas::fg_color([167, 152, 226]) };
    let warn = if no_color { String::new() } else { crate::canvas::fg_color([217, 164, 65]) };
    let dim = if no_color { "" } else { "\x1b[2m" };
    let reset = if no_color { "" } else { "\x1b[0m" };

    let version = freepi::client_version();
    let title = if is_free_unlimited {
        format!(
            "{accent}›π{reset} Freepi v{version} · 🔥 {model_name} · {warn}{FREE_LABEL}{reset}"
        )
    } else {
        format!("{accent}›π{reset} Freepi v{version} · {model_name}")
    };

    let home = crate::path_input::home_dir();
    let mut place = crate::footer::format_cwd(cwd, home.as_deref());
    if let Some(branch) = git_branch(cwd) {
        place.push_str(&format!(" ({branch})"));
    }

    let mut lines = vec![title, format!("{dim}{place}{reset}")];

    let update_latest = freepi::state()
        .lock()
        .ok()
        .and_then(|st| st.latest_client_version.clone())
        .and_then(|info| match auth::evaluate_version_gate(version, &info) {
            auth::VersionGate::Notice { latest, .. } => Some(latest),
            auth::VersionGate::Block { latest, min } => Some(latest.unwrap_or(min)),
            auth::VersionGate::Ok => None,
        });

    if let Some(latest) = update_latest {
        lines.extend(update_banner_lines(&latest, width));
    }

    lines
        .into_iter()
        .map(|l| if l.is_empty() { l } else { format!(" {l}") })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_banner_includes_version_and_command() {
        let lines = update_banner_lines("0.6.29", 80);
        assert_eq!(lines.len(), 5);
        assert!(lines[2].contains("Update Available"));
        assert!(lines[3].contains("New version 0.6.29 is available. Run /update"));
    }
}
