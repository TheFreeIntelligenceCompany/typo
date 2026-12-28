//! Filesystem completion for explicit Tab and @ attachments.
use crate::ignore::Rule;
use json::{JsonValue as Value, object};
use std::{
    collections::{HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

pub(super) fn separator(c: char) -> bool {
    c.is_whitespace()
        || matches!(c, '\u{3001}'..='\u{3003}' | '\u{3008}'..='\u{301f}' | '，'|'．'|'：'|'；'|'！'|'？'|'（'|'）'|'［'|'］'|'｛'|'｝'|'“'|'”'|'‘'|'’'|'…'|'—')
}
fn delimiter(c: char) -> bool {
    separator(c) || matches!(c, '"' | '\'' | '=')
}
fn wrapper(c: char) -> Option<char> {
    Some(match c {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '<' => '>',
        '`' => '`',
        _ => return None,
    })
}
pub(super) fn prefix(line: &str) -> &str {
    if line.matches('"').count() % 2 == 1 {
        let quote = line.rfind('"').unwrap();
        let from = line[..quote].strip_suffix('@').map_or(quote, str::len);
        let left = line[..from].trim_end_matches(|c| wrapper(c).is_some());
        if left.is_empty() || left.ends_with(delimiter) {
            return &line[from..];
        }
    }
    let mut token = line.rsplit(delimiter).next().unwrap_or("");
    while let Some(open) = token.chars().next()
        && let Some(close) = wrapper(open)
        && !token[open.len_utf8()..].contains(close)
    {
        token = &token[open.len_utf8()..];
    }
    token
}
fn expanded(cwd: &Path, raw: &str) -> PathBuf {
    if let Some(rest) = raw
        .strip_prefix("~/")
        .or_else(|| (cfg!(windows) && raw.starts_with("~\\")).then(|| &raw[2..]))
        .or_else(|| (raw == "~").then_some(""))
        && let Some(home) = crate::path_input::home_dir()
    {
        return home.join(rest);
    }
    cwd.join(raw)
}
fn item(path: String, name: &str, dir: bool, at: bool, quoted: bool) -> Value {
    let suffix = if dir { "/" } else { "" };
    let quote = if quoted || path.chars().any(separator) {
        "\""
    } else {
        ""
    };
    let symbol = if at { "@" } else { "" };
    let mut item = object! {label:format!("{name}{suffix}"),value:format!("{symbol}{quote}{path}{suffix}{quote}")};
    if at {
        item["description"] = path.into();
    }
    item
}
pub(super) fn list(cwd: &Path, prefix: &str, cancel: &AtomicBool) -> Vec<Value> {
    let at = prefix.starts_with('@');
    let token = prefix.strip_prefix('@').unwrap_or(prefix);
    let quoted = token.starts_with('"');
    let raw = token.strip_prefix('"').unwrap_or(token);
    if at {
        return attachments(cwd, raw, quoted, cancel);
    }
    let (base, needle) = if raw == "~" {
        ("~/", "")
    } else {
        raw.rfind('/').map_or(("", raw), |i| raw.split_at(i + 1))
    };
    let dir = expanded(cwd, base);
    let Ok(entries) = fs::read_dir(dir) else {
        return vec![];
    };
    let needle = needle.to_lowercase();
    let mut rows = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // `.git` is only offered to someone typing it. A name with control characters would
        // run them as terminal commands once inserted.
        if name.chars().any(char::is_control) || name == ".git" && !needle.starts_with(".g") {
            continue;
        }
        if name.to_lowercase().starts_with(&needle) {
            let directory = entry.path().is_dir();
            rows.push((
                !directory,
                name.to_lowercase(),
                item(format!("{base}{name}"), &name, directory, false, quoted),
            ));
        }
    }
    rows.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    rows.into_iter().map(|(_, _, item)| item).collect()
}

fn attachments(cwd: &Path, raw: &str, quoted: bool, cancel: &AtomicBool) -> Vec<Value> {
    let scope = raw
        .rfind('/')
        .map(|i| raw.split_at(i + 1))
        .filter(|(base, _)| expanded(cwd, base).is_dir());
    let (base, query) = scope.unwrap_or(("", raw));
    let root = expanded(cwd, base);
    let query = query.to_lowercase();
    let mut queue = VecDeque::from([(root.clone(), Vec::<std::sync::Arc<Vec<Rule>>>::new())]);
    let mut seen = HashSet::new();
    let mut matches = Vec::new();
    while let Some((dir, mut inherited)) = queue.pop_front() {
        if cancel.load(Ordering::Relaxed) {
            return vec![];
        }
        let Ok(real) = dir.canonicalize() else {
            continue;
        };
        if !seen.insert(real) {
            continue;
        }
        let rules = Rule::load(&dir);
        if !rules.is_empty() {
            inherited.push(std::sync::Arc::new(rules));
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if cancel.load(Ordering::Relaxed) {
                return vec![];
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == ".git"
                || name.chars().any(char::is_control)
                || Rule::ignores_iter(&path, inherited.iter().flat_map(|scope| scope.iter()))
            {
                continue;
            }
            let directory = path.is_dir();
            if directory {
                queue.push_back((path.clone(), inherited.clone()));
            } else if !path.is_file() {
                continue;
            }
            let relative = path
                .strip_prefix(&root)
                .unwrap_or(&path)
                .to_string_lossy()
                .to_string();
            let lower = name.to_lowercase();
            let score = if query.is_empty() {
                1
            } else if lower == query {
                100
            } else if lower.starts_with(&query) {
                80
            } else if lower.contains(&query) {
                50
            } else if query.contains('/') && relative.to_lowercase().contains(&query) {
                30
            } else {
                continue;
            };
            let score = score
                + if directory && !query.is_empty() {
                    10
                } else {
                    0
                };
            matches.push((
                std::cmp::Reverse(score),
                relative.matches('/').count(),
                relative.len(),
                relative.clone(),
                item(format!("{base}{relative}"), &name, directory, true, quoted),
            ));
            if matches.len() >= 200 {
                break;
            }
        }
        if matches.len() >= 200 {
            break;
        }
    }
    matches.sort_by(|a, b| (&a.0, a.1, a.2, &a.3).cmp(&(&b.0, b.1, b.2, &b.3)));
    matches
        .into_iter()
        .take(20)
        .map(|(_, _, _, _, row)| row)
        .collect()
}
