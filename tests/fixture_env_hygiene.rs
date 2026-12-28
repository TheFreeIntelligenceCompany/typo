//! A Python helper that builds its child environment from `os.environ` hands the developer's own
//! credentials, `TYPO_AGENT_DIR` and `TYPO_OFFLINE` to the binary under test. That is how 98 tests
//! failed under an exported `TYPO_AGENT_DIR` before #137, #139 and #141, and how 51 of `events`
//! failed for months on a machine with an `ANTHROPIC_API_KEY` set while CI stayed green.
//!
//! Seventy-seven helpers still do it (#140). Fixing them all at once is not verifiable: none is
//! reached by a test that fails today, so nothing would prove the edit correct, and a blanket
//! change across files that drive pseudo-terminals is how the two defects review caught in #139
//! and #141 would have reached `main`. So this does not demand they be fixed. It stops the defect
//! from spreading: a helper not already listed as debt may not start inheriting.
//!
//! Delete a line from `tests/fixture_env_debt.txt` when you fix that file. The list only shrinks.

#![cfg(unix)]

use std::{fs, path::Path};

/// `dict(os.environ, ...)`, `os.environ.copy()` and `**os.environ` all carry the whole environment.
/// Reading one variable — `os.environ["PATH"]` — does not, and most listed helpers only do that.
fn inherits(source: &str) -> bool {
    let compact: String = source.chars().filter(|c| !c.is_whitespace()).collect();
    compact.contains("dict(os.environ") || compact.contains("os.environ.copy()") || compact.contains("**os.environ")
}

#[test]
fn no_new_python_helper_inherits_the_developers_environment() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let debt = fs::read_to_string(root.join("tests/fixture_env_debt.txt")).unwrap();
    let debt: Vec<&str> = debt.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).collect();

    let mut found = Vec::new();
    for dir in ["tests/fixtures", "tests/reference"] {
        let mut entries: Vec<_> = fs::read_dir(root.join(dir))
            .unwrap_or_else(|e| panic!("{dir}: {e}"))
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "py"))
            .collect();
        entries.sort();
        for path in entries {
            if inherits(&fs::read_to_string(&path).unwrap()) {
                found.push(format!("{dir}/{}", path.file_name().unwrap().to_string_lossy()));
            }
        }
    }

    let new: Vec<_> = found.iter().filter(|f| !debt.contains(&f.as_str())).collect();
    assert!(
        new.is_empty(),
        "these Python helpers build the child environment from `os.environ`, so a developer's \
         credentials and `TYPO_AGENT_DIR` reach the binary under test: {new:?}\n\
         Pin `HOME`, `USERPROFILE` and drop `TYPO_AGENT_DIR`, `TYPO_SESSION_DIR` and \
         `TYPO_OFFLINE`, as `tests/fixtures/terminal.py` does. Do not add it to the debt list."
    );

    // The list only shrinks, so a name still on it that no longer inherits has to come off, or the
    // list stops meaning anything and a fixed file could quietly start inheriting again.
    let fixed: Vec<_> = debt.iter().filter(|d| !found.contains(&d.to_string())).collect();
    assert!(
        fixed.is_empty(),
        "these no longer inherit — delete them from tests/fixture_env_debt.txt: {fixed:?}"
    );
}
