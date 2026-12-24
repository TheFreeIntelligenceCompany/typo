//! B20 audit invariants: the case reconciliation must account for every
//! indexed upstream test file and keep its unverified list in sync.
//! These tests read only committed docs; they need no upstream tree or binary.

use std::collections::BTreeSet;
use std::path::Path;

fn read(path: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path))
        .unwrap_or_else(|e| panic!("cannot read {path}: {e}"))
}

#[test]
fn reconciliation_covers_every_indexed_package() {
    let doc = read("docs/upstream-case-reconciliation.md");
    for pkg in [
        "packages/coding-agent/test",
        "packages/agent/test",
        "packages/ai/test",
        "packages/tui/test",
    ] {
        assert!(doc.contains(pkg), "reconciliation missing section {pkg}");
    }
    // Compare qualified names so identically named tests in different packages
    // cannot mask a missing file.
    fn indexed_files(markdown: &str) -> BTreeSet<String> {
        let mut files = BTreeSet::new();
        let mut package = "";
        for line in markdown.lines() {
            if line.starts_with("##") {
                let heading = line.trim_start_matches('#').trim().trim_start_matches('`');
                package = heading.split_whitespace().next().unwrap_or("").trim_end_matches('`');
            } else if package.starts_with("packages/") && package.ends_with("/test")
                && let Some(name) = line.strip_prefix("| `").and_then(|row| row.split('`').next())
                && name.ends_with(".test.ts")
            {
                files.insert(format!("{package}/{name}"));
            }
        }
        files
    }
    let walked = indexed_files(&doc);
    assert_eq!(walked.len(), 519, "unexpected number of pinned test files");
    assert_eq!(walked, indexed_files(&read("docs/upstream-compatibility-inventory.md")));
}

#[test]
fn unverified_list_matches_reconciliation_summary() {
    let doc = read("docs/upstream-case-reconciliation.md");
    let list = read("docs/unverified-upstream-cases.txt");
    let listed: BTreeSet<&str> = list.lines().filter(|l| !l.trim().is_empty()).collect();
    // Every listed entry is `packages/.../file.test.ts:LINE :: title`.
    for line in &listed {
        assert!(
            line.contains(".test.ts:"),
            "malformed unverified entry: {line}"
        );
        assert!(line.contains(" :: "), "malformed unverified entry: {line}");
    }
    let summary_line = doc
        .lines()
        .find(|l| l.contains("Auditable unverified list"))
        .expect("summary missing unverified line");
    let claimed: usize = summary_line
        .rsplit('(')
        .next()
        .and_then(|s| s.split_whitespace().next())
        .and_then(|s| s.parse().ok())
        .expect("cannot parse unverified count");
    assert_eq!(
        claimed,
        listed.len(),
        "unverified count drifted; regenerate the reconciliation"
    );
    assert!(
        claimed > 0,
        "unverified list must stay explicit, never silently empty"
    );
}

#[test]
fn reconciliation_evidence_symbols_exist() {
    let doc = read("docs/upstream-case-reconciliation.md");
    let part = |c: char| c.is_ascii_alphanumeric() || "_-./:".contains(c);
    let mut missing = BTreeSet::new();
    for reference in doc.split(|c| !part(c)) {
        let Some((file, name)) = reference.split_once(".rs::") else {
            continue;
        };
        if !file.starts_with("src/") && !file.starts_with("tests/") {
            continue;
        }
        let file = format!("{file}.rs");
        let name = name.trim_end_matches([':', '.']);
        let name = name.rsplit("::").next().unwrap_or(name);
        let name = name.split(['/', '-', '.']).next().unwrap_or(name);
        let found = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(&file))
            .is_ok_and(|source| {
                source
                    .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .any(|word| word == name)
            });
        if !found {
            missing.insert(format!("{file}::{name}"));
        }
    }
    assert!(missing.is_empty(), "stale evidence: {missing:?}");
}
