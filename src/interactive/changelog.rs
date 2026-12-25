//! Display the release notes bundled with this build.
use std::io::{self, Write};

pub(super) fn installed_entries() -> Vec<Entry> {
    let path = crate::package_docs::package_dir().join("CHANGELOG.md");
    std::fs::read_to_string(path)
        .map(|text| parse(&text))
        .unwrap_or_default()
}
const GITHUB_REPO: &str = "earendil-works/pi";
const CHANGELOG_LINK_BASE_PATH: &str = "packages/coding-agent";
const CURRENT_VERSION: &str = "1.0.0";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    major: u64,
    minor: u64,
    patch: u64,
    content: String,
}

impl Entry {
    pub(super) fn version(&self) -> String {
        format!("{}.{}.{}", self.major, self.minor, self.patch)
    }

    fn tag(&self) -> String {
        normalize_tag(&self.version())
    }
}

fn version_regex() -> &'static regex_lite::Regex {
    static VERSION: std::sync::LazyLock<regex_lite::Regex> = std::sync::LazyLock::new(|| {
        regex_lite::Regex::new(r"^##\s+\[?(\d+)\.(\d+)\.(\d+)\]?").unwrap()
    });
    &VERSION
}

/// Parse versioned `##` sections from a changelog. Non-version headings reset
/// collection, matching upstream's `parseChangelog`.
pub(super) fn parse(notes: &str) -> Vec<Entry> {
    let regex = version_regex();
    let mut entries = Vec::new();
    let mut active: Option<(u64, u64, u64, Vec<String>)> = None;
    for line in notes.lines() {
        if line.starts_with("## ") {
            if let Some((major, minor, patch, lines)) = active.take()
                && !lines.is_empty()
            {
                entries.push(Entry {
                    major,
                    minor,
                    patch,
                    content: lines.join("\n").trim().to_owned(),
                });
            }
            active = regex.captures(line).and_then(|captures| {
                Some((
                    captures.get(1)?.as_str().parse().ok()?,
                    captures.get(2)?.as_str().parse().ok()?,
                    captures.get(3)?.as_str().parse().ok()?,
                    vec![line.to_owned()],
                ))
            });
        } else if let Some((_, _, _, lines)) = &mut active {
            lines.push(line.to_owned());
        }
    }
    if let Some((major, minor, patch, lines)) = active
        && !lines.is_empty()
    {
        entries.push(Entry {
            major,
            minor,
            patch,
            content: lines.join("\n").trim().to_owned(),
        });
    }
    entries
}

fn new_entries(entries: Vec<Entry>, last_version: &str) -> Vec<Entry> {
    let mut parts = last_version
        .split('.')
        .map(|part| part.parse::<u64>().unwrap_or(0));
    let last = (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    );
    entries
        .into_iter()
        .filter(|entry| (entry.major, entry.minor, entry.patch) > last)
        .collect()
}

pub(super) enum Startup {
    UpToDate,
    Record,
    Display { notes: String, latest: String },
}

/// Decide what the first interactive startup should do with release notes.
/// Resumed sessions never touch the bookkeeping, a missing marker records the
/// current build without showing notes, and newer entries are displayed.
pub(super) fn startup_outcome(
    last_version: Option<&str>,
    resumed: bool,
    entries: impl FnOnce() -> Vec<Entry>,
) -> Startup {
    if resumed {
        return Startup::UpToDate;
    }
    let Some(last_version) = last_version.filter(|version| !version.is_empty()) else {
        return Startup::Record;
    };
    let entries = new_entries(entries(), last_version);
    let Some(latest) = entries.first().map(Entry::version) else {
        return Startup::UpToDate;
    };
    let notes = entries
        .iter()
        .map(|entry| normalize_links(&entry.content, &entry.tag()))
        .collect::<Vec<_>>()
        .join("\n\n");
    Startup::Display { notes, latest }
}

pub(super) fn current_version() -> &'static str {
    CURRENT_VERSION
}

pub(super) fn render_startup(notes: &str, latest: &str, collapse: bool, width: usize) -> String {
    let mut out = Vec::new();
    write_startup(&mut out, notes, latest, collapse, width).unwrap();
    String::from_utf8(out).unwrap()
}

fn write_startup(
    out: &mut impl Write,
    notes: &str,
    latest: &str,
    collapse: bool,
    width: usize,
) -> io::Result<()> {
    let border = "─".repeat(width.max(1));
    if collapse {
        writeln!(
            out,
            "\n{border}\n Updated to v{latest}. Use /changelog to view full changelog.\n{border}"
        )?;
        return Ok(());
    }
    write_sections(out, parse(notes), false, width)
}

fn write_sections(
    out: &mut impl Write,
    entries: Vec<Entry>,
    reverse: bool,
    width: usize,
) -> io::Result<()> {
    let border = "─".repeat(width.max(1));
    writeln!(out, "\n{border}\n What's New\n")?;
    if entries.is_empty() {
        writeln!(out, " No changelog entries found.")?;
    }
    let entries: Box<dyn Iterator<Item = Entry>> = if reverse {
        Box::new(entries.into_iter().rev())
    } else {
        Box::new(entries.into_iter())
    };
    for entry in entries {
        let content = normalize_links(&entry.content, &entry.tag());
        for line in content.lines() {
            if let Some(heading) = line.strip_prefix("## ") {
                writeln!(out, " {heading}")?;
            } else if let Some(item) = line.strip_prefix("- ") {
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

/// The `/changelog` text, for the transcript: written straight to the screen, full screen
/// would paint over it at the next key.
pub(super) fn show() -> String {
    // Two cells narrower than the terminal: a notice is indented.
    let width = super::terminal_width().saturating_sub(2);
    let mut out = Vec::new();
    let _ = write_sections(&mut out, installed_entries(), true, width);
    String::from_utf8_lossy(&out).trim_matches('\n').to_owned()
}

fn normalize_tag(version: &str) -> String {
    if version.starts_with('v') {
        version.to_owned()
    } else {
        format!("v{version}")
    }
}

fn replace_legacy_repo(target: &str) -> String {
    for prefix in [
        "https://github.com/badlogic/pi-mono",
        "https://github.com/earendil-works/pi-mono",
    ] {
        if let Some(rest) = target.strip_prefix(prefix)
            && (rest.is_empty() || rest.starts_with('/'))
        {
            return format!("https://github.com/{GITHUB_REPO}{rest}");
        }
    }
    target.to_owned()
}

fn split_local_target(target: &str) -> (&str, &str, &str) {
    let (before_hash, fragment) = target.split_once('#').map_or((target, ""), |(before, _)| {
        (before, &target[before.len()..])
    });
    let (path_part, query) = before_hash
        .split_once('?')
        .map_or((before_hash, ""), |(before, _)| {
            (before, &before_hash[before.len()..])
        });
    (path_part, query, fragment)
}

fn posix_normalize(value: &str) -> String {
    let absolute = value.starts_with('/');
    let trailing_slash = value.len() > 1
        && (value.ends_with('/') || value.ends_with("/.") || value.ends_with("/.."));
    let mut segments: Vec<&str> = Vec::new();
    for segment in value.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                if segments.last().is_some_and(|last| *last != "..") {
                    segments.pop();
                } else if !absolute {
                    segments.push("..");
                }
            }
            segment => segments.push(segment),
        }
    }
    let mut normalized = segments.join("/");
    if absolute {
        normalized.insert(0, '/');
    }
    if normalized.is_empty() {
        normalized.push('.');
    } else if trailing_slash && normalized != "/" {
        normalized.push('/');
    }
    normalized
}

fn resolve_repository_path(target_path: &str) -> Option<String> {
    let normalized_target = target_path.replace('\\', "/");
    let joined = if let Some(rooted) = normalized_target.strip_prefix('/') {
        posix_normalize(rooted.trim_start_matches('/'))
    } else {
        posix_normalize(&format!("{CHANGELOG_LINK_BASE_PATH}/{normalized_target}"))
    };
    if joined == "." || joined == ".." || joined.starts_with("../") {
        return None;
    }
    Some(joined)
}

fn is_directory_target(original_path: &str, repository_path: &str) -> bool {
    if original_path.ends_with('/') {
        return true;
    }
    let basename = repository_path
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("");
    !basename.contains('.')
}

fn encode_uri(value: &str) -> String {
    const ALLOWED: &[u8] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789;,/?:@&=+$-_.!~*'()";
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if ALLOWED.contains(&byte) {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

fn normalize_target(target: &str, tag: &str) -> String {
    let repo_url = format!("https://github.com/{GITHUB_REPO}");
    let mut canonical = replace_legacy_repo(target);
    for route in ["blob", "tree"] {
        for branch in ["main", "master"] {
            let prefix = format!("{repo_url}/{route}/{branch}/");
            if let Some(rest) = canonical.strip_prefix(&prefix) {
                canonical = format!("{repo_url}/{route}/{tag}/{rest}");
            }
        }
    }
    if canonical.starts_with('#')
        || canonical.starts_with("//")
        || canonical.split_once(':').is_some_and(|(scheme, _)| {
            !scheme.is_empty()
                && scheme.bytes().enumerate().all(|(index, byte)| {
                    byte.is_ascii_alphabetic()
                        || (index > 0
                            && (byte.is_ascii_digit() || matches!(byte, b'+' | b'.' | b'-')))
                })
        })
    {
        return canonical;
    }
    let (path_part, query, fragment) = split_local_target(&canonical);
    if path_part.is_empty() {
        return canonical;
    }
    let Some(repository_path) = resolve_repository_path(path_part) else {
        return canonical;
    };
    let route = if is_directory_target(path_part, &repository_path) {
        "tree"
    } else {
        "blob"
    };
    format!(
        "{repo_url}/{route}/{tag}/{}{query}{fragment}",
        encode_uri(&repository_path)
    )
}

/// Rewrite changelog links to tag-pinned GitHub URLs. Absolute URLs, schemes,
/// local anchors, and paths escaping the repository are left untouched.
pub(super) fn normalize_links(markdown: &str, version: &str) -> String {
    static LINK: std::sync::LazyLock<regex_lite::Regex> = std::sync::LazyLock::new(|| {
        regex_lite::Regex::new(r"(!?\[[^\]\n]+\]\()([^\s)]+)((?:\s+[^)]*)?\))").unwrap()
    });
    let tag = normalize_tag(version);
    let mut out = String::with_capacity(markdown.len());
    let mut last = 0;
    for captures in LINK.captures_iter(markdown) {
        let Some(whole) = captures.get(0) else {
            continue;
        };
        out.push_str(&markdown[last..whole.start()]);
        out.push_str(captures.get(1).map_or("", |m| m.as_str()));
        let target = captures.get(2).map_or("", |m| m.as_str());
        out.push_str(&normalize_target(target, &tag));
        out.push_str(captures.get(3).map_or("", |m| m.as_str()));
        last = whole.end();
    }
    out.push_str(&markdown[last..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presents_versioned_sections_in_reverse_file_order() {
        let entries =
            parse("# notes\n## Unreleased\nfuture\n## [1.0.0]\n- latest\n## 0.9.0\nprior");
        assert_eq!(
            entries.iter().map(Entry::version).collect::<Vec<_>>(),
            ["1.0.0", "0.9.0"]
        );
        let mut bytes = Vec::new();
        write_sections(&mut bytes, entries, true, 12).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.find("prior").unwrap() < text.find("• latest").unwrap());
        assert!(!text.contains("future"));
        let mut empty = Vec::new();
        write_sections(&mut empty, Vec::new(), true, 12).unwrap();
        assert!(
            String::from_utf8(empty)
                .unwrap()
                .contains("No changelog entries found.")
        );
    }

    #[test]
    fn startup_records_fresh_installs_and_skips_resumed_sessions() {
        let entries = || parse("## 1.0.0\n- Release");
        assert!(matches!(
            startup_outcome(None, false, entries),
            Startup::Record
        ));
        assert!(matches!(
            startup_outcome(Some("9.9.9"), true, entries),
            Startup::UpToDate
        ));
        assert!(matches!(
            startup_outcome(Some("9.9.9"), false, entries),
            Startup::UpToDate
        ));
        match startup_outcome(Some("0.0.0"), false, entries) {
            Startup::Display { latest, notes } => {
                assert_eq!(latest, CURRENT_VERSION);
                assert!(!notes.is_empty());
            }
            _ => panic!("expected changelog display"),
        }
    }

    #[test]
    fn collapse_renders_the_condensed_update_notice() {
        let text = render_startup("## 1.1.0\n- note", "1.1.0", true, 12);
        assert_eq!(
            text,
            "\n────────────\n Updated to v1.1.0. Use /changelog to view full changelog.\n────────────\n"
        );
    }

    #[test]
    fn posix_normalization_matches_directory_and_parent_targets() {
        assert_eq!(posix_normalize("a//b/../c/"), "a/c/");
        assert_eq!(posix_normalize("../a"), "../a");
        assert_eq!(
            resolve_repository_path("examples/extensions/").as_deref(),
            Some("packages/coding-agent/examples/extensions/")
        );
        assert_eq!(
            resolve_repository_path("/README.md").as_deref(),
            Some("README.md")
        );
        assert_eq!(
            resolve_repository_path("../../README.md").as_deref(),
            Some("README.md")
        );
        assert_eq!(resolve_repository_path("../../../README.md"), None);
    }
}

#[cfg(test)]
mod upstream_tests {
    use super::*;

    #[test]
    fn rewrites_package_relative_links_to_tag_pinned_github_source_links() {
        let markdown = [
            "[Project Trust](README.md#project-trust)",
            "[Extensions](docs/extensions.md#project_trust)",
            "[Examples](examples/extensions/)",
            "[Root README](../../README.md#supply-chain-hardening)",
        ]
        .join("\n");
        assert_eq!(
            normalize_links(&markdown, "0.79.0"),
            [
                "[Project Trust](https://github.com/earendil-works/pi/blob/v0.79.0/packages/coding-agent/README.md#project-trust)",
                "[Extensions](https://github.com/earendil-works/pi/blob/v0.79.0/packages/coding-agent/docs/extensions.md#project_trust)",
                "[Examples](https://github.com/earendil-works/pi/tree/v0.79.0/packages/coding-agent/examples/extensions/)",
                "[Root README](https://github.com/earendil-works/pi/blob/v0.79.0/README.md#supply-chain-hardening)",
            ]
            .join("\n")
        );
    }

    #[test]
    fn canonicalizes_old_repository_urls_without_changing_external_links() {
        let markdown = [
            "[#5167](https://github.com/earendil-works/pi-mono/pull/5167)",
            "[#4163](https://github.com/badlogic/pi-mono/issues/4163)",
            "[Agent README](https://github.com/badlogic/pi-mono/blob/main/packages/agent/README.md)",
            "[External](https://example.com/docs)",
            "[Local anchor](#settings)",
        ]
        .join("\n");
        assert_eq!(
            normalize_links(&markdown, "0.79.0"),
            [
                "[#5167](https://github.com/earendil-works/pi/pull/5167)",
                "[#4163](https://github.com/earendil-works/pi/issues/4163)",
                "[Agent README](https://github.com/earendil-works/pi/blob/v0.79.0/packages/agent/README.md)",
                "[External](https://example.com/docs)",
                "[Local anchor](#settings)",
            ]
            .join("\n")
        );
    }
}
