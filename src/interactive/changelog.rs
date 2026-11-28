//! Display the release notes bundled with this build.
use std::io::{self, Write};

const CHANGELOG: &str = include_str!("../../CHANGELOG.md");

fn version_heading(line: &str) -> bool {
    static VERSION: std::sync::LazyLock<regex_lite::Regex> = std::sync::LazyLock::new(|| {
        regex_lite::Regex::new(r"^##\s+\[?[0-9]+\.[0-9]+\.[0-9]+").unwrap()
    });
    VERSION.is_match(line)
}

fn write_notes(out: &mut impl Write, notes: &str, width: usize) -> io::Result<()> {
    let mut sections = Vec::new();
    let mut active = None;
    for line in notes.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            if let Some(section) = active.take() {
                sections.push(section);
            }
            if version_heading(line) {
                active = Some(vec![heading]);
            }
        } else if let Some(section) = &mut active {
            section.push(line);
        }
    }
    sections.extend(active);
    let border = "─".repeat(width.max(1));
    writeln!(out, "\n{border}\n What's New\n")?;
    if sections.is_empty() {
        writeln!(out, " No changelog entries found.")?;
    }
    for mut section in sections.into_iter().rev() {
        while section.last().is_some_and(|line| line.trim().is_empty()) {
            section.pop();
        }
        for line in section {
            if let Some(item) = line.strip_prefix("- ") {
                writeln!(out, " • {item}")?;
            } else if line.is_empty() {
                writeln!(out)?;
            } else {
                writeln!(out, " {}", line.trim_start_matches("### "))?;
            }
        }
        writeln!(out)?;
    }
    writeln!(out, "{border}")
}

pub(super) fn show() -> io::Result<()> {
    let path = crate::package_docs::package_dir().join("CHANGELOG.md");
    let notes = match std::fs::read_to_string(path) {
        Ok(notes) => notes,
        Err(_) if std::env::var_os("PI_PACKAGE_DIR").is_some_and(|dir| !dir.is_empty()) => {
            String::new()
        }
        Err(_) => CHANGELOG.to_owned(),
    };
    write_notes(&mut io::stdout().lock(), &notes, super::terminal_width())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presents_versioned_sections_in_reverse_file_order() {
        let mut bytes = Vec::new();
        write_notes(
            &mut bytes,
            "# notes\n## Unreleased\nfuture\n## [1.0.0]\n- latest\n## 0.9.0\nprior",
            12,
        )
        .unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.find("prior").unwrap() < text.find("• latest").unwrap());
        assert!(!text.contains("future"));
        let mut empty = Vec::new();
        write_notes(&mut empty, "## Unreleased\nPending", 12).unwrap();
        assert!(
            String::from_utf8(empty)
                .unwrap()
                .contains("No changelog entries found.")
        );
    }
}
