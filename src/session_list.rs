//! Read and sort session summaries for the terminal session selectors.
use crate::{Error, session::Session};
use typo::Args;
use std::{
    fs::{self, File},
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

pub(crate) struct Item {
    pub(crate) path: PathBuf,
    pub(crate) id: String,
    pub(crate) parent: Option<PathBuf>,
    pub(crate) cwd: String,
    pub(crate) name: String,
    pub(crate) first: String,
    pub(crate) search: String,
    pub(crate) modified: u64,
    pub(crate) file_modified: u64,
    /// Every message entry, tool results included, as Pi counts them.
    pub(crate) message_count: usize,
}
pub(crate) fn clean(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}
fn text_of(content: &json::JsonValue) -> String {
    content.as_str().map(str::to_owned).unwrap_or_else(|| {
        content.members().filter_map(|v| v["text"].as_str()).collect::<Vec<_>>().join(" ")
    })
}
/// A first message as a session's title.
pub(crate) fn first_words(content: &json::JsonValue) -> String {
    let text = text_of(content);
    let (asked, file) = without_files(&text);
    if let Some(name) = file.filter(|_| asked.is_empty()) {
        return clean(file_name(name));
    }
    clean(&crate::builtin_files::typed_plan(asked).unwrap_or_else(|| asked.to_owned()))
}
/// The message after the files attached before it, and the first of their paths.
fn without_files(message: &str) -> (&str, Option<&str>) {
    let (mut asked, mut file) = (message, None);
    while let Some((name, rest)) = asked.strip_prefix("<file name=\"").and_then(|rest| rest.split_once("\">")) {
        let Some((_, after)) = rest.split_once("</file>") else { break };
        file = file.or(Some(name));
        asked = after.trim_start();
    }
    (asked, file)
}
fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}
/// One clean line of at most a few words: only the start of a long text is looked at.
pub(crate) fn one_line(text: &str) -> Option<String> {
    let start: String = text.trim_start().chars().take(400).collect();
    let line = crate::interactive::strip_ansi_and_controls(&start, false).split_whitespace().collect::<Vec<_>>().join(" ");
    Some(line).filter(|line| !line.is_empty())
}

/// What a user's message asks for, on one line: what was typed for `/plan`, `/goal` or a skill,
/// without the files attached before it. A message of files alone is called by the first one.
pub(crate) fn headline(message: &str) -> Option<String> {
    let (asked, file) = without_files(message);
    if let Some(name) = file.filter(|_| asked.is_empty()) {
        return one_line(file_name(name));
    }
    let label = crate::tasks_loop::goal_label(asked);
    let asked = label.as_deref().unwrap_or(asked);
    let asked = asked.strip_prefix("◆ ").unwrap_or(asked);
    one_line(asked.strip_prefix("/plan ").unwrap_or(asked))
}

fn inspect(path: PathBuf, prefix: Option<&str>) -> Option<Item> {
    let file = File::open(&path).ok()?;
    let modified = file
        .metadata()
        .ok()?
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_millis() as u64;
    let mut reader = BufReader::new(file);
    let h = crate::session::read_header(&mut reader)?;
    let id = h["id"].as_str().unwrap_or("");
    if prefix.is_some_and(|prefix| !id.starts_with(prefix)) {
        return None;
    }
    let mut item = Item {
        path,
        id: id.into(),
        parent: h["parentSession"].as_str().map(PathBuf::from),
        cwd: h["cwd"].as_str().unwrap_or("").into(),
        name: String::new(),
        first: String::new(),
        search: String::new(),
        modified: h["timestamp"]
            .as_str()
            .and_then(crate::session::parse_timestamp)
            .unwrap_or(modified),
        file_modified: modified,
        message_count: 0,
    };
    let mut shell = String::new();
    let mut activity = 0;
    for line in reader.split(b'\n') {
        let Ok(entry) = json::parse(&String::from_utf8_lossy(&line.ok()?)) else {
            continue;
        };
        if entry["type"] == "session_info" {
            item.name = entry["name"].as_str().unwrap_or("").trim().into();
        }
        if entry["type"] != "message" {
            continue;
        }
        // Typo's snapshot of the system prompt is not a conversation message;
        // Pi sessions have no such entry, so counting it read "3 msgs" for one prompt.
        if entry["message"]["role"] == "system" {
            continue;
        }
        item.message_count += 1;
        let m = &entry["message"];
        if shell.is_empty() && m["role"] == "bashExecution" {
            shell = first_words(&format!("!{}", m["command"].as_str().unwrap_or_default()).into());
        }
        if !matches!(m["role"].as_str(), Some("user" | "assistant")) || !m.has_key("content") {
            continue;
        }
        activity = activity.max(
            m["timestamp"]
                .as_u64()
                .or_else(|| {
                    entry["timestamp"]
                        .as_str()
                        .and_then(crate::session::parse_timestamp)
                })
                .unwrap_or(0),
        );
        let content = &m["content"];
        let text = text_of(content);
        // What Typo put around a typed `/plan`, `/goal` or skill is not part of the
        // conversation: it would match words nobody wrote.
        let typed = (m["role"] == "user").then(|| crate::tasks_loop::goal_label(&text)).flatten();
        if item.first.is_empty() && m["role"] == "user" {
            // Raw text: MCP and ACP return it. The picker formats goal prompts.
            item.first = first_words(content)
        }
        let text = typed.unwrap_or(text);
        item.search.push(' ');
        item.search.push_str(&text);
    }
    // A conversation of `!` commands alone is called by the first one.
    if item.first.is_empty() {
        item.first = shell;
    }
    if activity > 0 {
        item.modified = activity;
    }
    item.search = format!("{} {} {} {}", item.id, item.name, item.search, item.cwd).to_lowercase();
    Some(item)
}

pub(crate) fn scan(args: &Args, all: bool) -> Result<Vec<Item>, Error> {
    let cwd = std::env::current_dir()?;
    let mut items = scan_in(args, &cwd, all, None)?;
    items.sort_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then_with(|| a.path.cmp(&b.path))
    });
    Ok(items)
}

pub(crate) fn custom_directory(args: &Args) -> bool {
    args.session_dir.as_deref().is_some_and(|d| !d.is_empty())
        || std::env::var_os("TYPO_SESSION_DIR").is_some_and(|d| !d.is_empty())
        || std::env::var_os("PI_CODING_AGENT_SESSION_DIR").is_some_and(|d| !d.is_empty())
}

pub(crate) fn matches_cwd(stored: &str, cwd: &Path) -> bool {
    !stored.is_empty()
        && (Path::new(stored) == cwd
            || crate::path_input::normalize(stored)
                .and_then(|path| crate::path_input::resolve(cwd, &path))
                .is_ok_and(|path| path == cwd))
}

pub(crate) fn lookup(
    args: &Args,
    cwd: &Path,
    all: bool,
    query: &str,
) -> Result<Option<Item>, Error> {
    let use_mtime_tie_break = all && !custom_directory(args);
    Ok(scan_in(args, cwd, all, Some(query))?
        .into_iter()
        .max_by(|a, b| {
            (a.id == query)
                .cmp(&(b.id == query))
                .then_with(|| a.modified.cmp(&b.modified))
                .then_with(|| {
                    if use_mtime_tie_break {
                        a.file_modified.cmp(&b.file_modified)
                    } else {
                        std::cmp::Ordering::Equal
                    }
                })
                .then_with(|| a.path.file_name().cmp(&b.path.file_name()))
        }))
}

fn scan_in(args: &Args, cwd: &Path, all: bool, prefix: Option<&str>) -> Result<Vec<Item>, Error> {
    let (local, cwd_filter) = Session::discovery_directory(args, cwd)?;
    let custom = custom_directory(args);
    let dirs = if all && !custom {
        let root = local.parent().ok_or("Missing sessions directory")?;
        if !root.exists() {
            return Ok(Vec::new());
        }
        fs::read_dir(root)?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect()
    } else {
        vec![local]
    };
    let mut items = Vec::new();
    for dir in dirs {
        if !dir.exists() {
            continue;
        }
        for file in fs::read_dir(dir)?.flatten() {
            let path = file.path();
            if path.extension().is_some_and(|s| s == "jsonl")
                && path.is_file()
                && let Some(item) = inspect(path, prefix)
                && (all
                    || cwd_filter.is_none()
                    || matches_cwd(&item.cwd, cwd)
                    || fs::canonicalize(&item.cwd).ok().as_deref() == Some(cwd))
            {
                items.push(item);
            }
        }
    }
    Ok(items)
}

#[cfg(test)]
mod count_tests {
    #[test]
    fn a_headline_is_what_was_asked_not_what_was_put_around_it() {
        let headline = |text: &str| super::headline(text).unwrap_or_default();
        let file = "<file name=\"/tmp/a dir/notes.txt\">\nsecret notes\n</file>\n";
        assert_eq!(headline(&format!("{file}{file}Explain this\n code.")), "Explain this code.");
        assert_eq!(headline(file), "notes.txt");
        assert_eq!(headline("<file name=\"x\"> is how it starts"), "<file name=\"x\"> is how it starts");
        assert_eq!(headline("/plan fix login"), "fix login");
        assert_eq!(headline(&crate::tasks_loop::GoalState::new("fix login".into(), 1).initial_prompt()), "Goal: fix login");
        assert_eq!(headline(" \n"), "");
        assert!(headline(&"long words ".repeat(1_000_000)).len() <= 400);
    }

    #[test]
    fn a_plan_is_listed_and_searched_as_it_was_typed() {
        let dir = std::env::temp_dir().join(format!("typo-plan-list-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let body = include_str!("builtin_prompts/plan.md").splitn(3, "---").nth(2).unwrap().trim();
        let message = json::object! {"type":"message",id:"1",message:{role:"user",content:body.replace("$ARGUMENTS", "a todo app")}};
        std::fs::write(&path, format!("{}\n{message}\n", r#"{"type":"session","version":3,"id":"abc","cwd":"/w"}"#)).unwrap();
        let item = super::inspect(path, None).unwrap();
        assert_eq!(item.first, "/plan a todo app");
        assert_eq!(item.search, "abc   /plan a todo app /w");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_title_is_what_was_asked_not_the_attached_file() {
        let attached = "<file name=\"/w/huge.txt\">\nwords\n</file>\n";
        assert_eq!(super::first_words(&format!("{attached}say ok").into()), "say ok");
        assert_eq!(super::first_words(&attached.into()), "huge.txt");
    }

    #[test]
    fn a_conversation_of_shell_commands_is_named_by_the_first() {
        let dir = std::env::temp_dir().join(format!("typo-shell-list-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let message = json::object! {"type":"message",id:"1",message:{role:"bashExecution",command:"ls -la"}};
        std::fs::write(&path, format!("{}\n{message}\n", r#"{"type":"session","version":3,"id":"abc","cwd":"/w"}"#)).unwrap();
        assert_eq!(super::inspect(path, None).unwrap().first, "!ls -la");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn message_count_includes_tool_results_like_pi() {
        let dir = std::env::temp_dir().join(format!("typo-count-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        std::fs::write(
            &path,
            concat!(
                r#"{"type":"session","version":3,"id":"abc","timestamp":"2026-01-01T00:00:00.000Z","cwd":"/w"}"#, "\n",
                r#"{"type":"message","id":"0","parentId":null,"timestamp":"2026-01-01T00:00:00.500Z","message":{"role":"system","content":"","timestamp":0}}"#, "\n",
                r#"{"type":"message","id":"1","parentId":"0","timestamp":"2026-01-01T00:00:01.000Z","message":{"role":"user","content":"hi","timestamp":1}}"#, "\n",
                r#"{"type":"message","id":"2","parentId":"1","timestamp":"2026-01-01T00:00:02.000Z","message":{"role":"assistant","content":[{"type":"text","text":"yo"}],"timestamp":2}}"#, "\n",
                r#"{"type":"message","id":"3","parentId":"2","timestamp":"2026-01-01T00:00:03.000Z","message":{"role":"toolResult","toolCallId":"t","toolName":"ls","content":[{"type":"text","text":"a"}],"timestamp":3}}"#, "\n",
            ),
        )
        .unwrap();
        let item = super::inspect(path, None).unwrap();
        assert_eq!(item.message_count, 3);
        assert_eq!(item.first, "hi");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
