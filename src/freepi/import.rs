//! Explicit, read-only import of selected local coding-agent histories.
use json::{JsonValue as V, object};
use std::{
    collections::VecDeque,
    fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, SystemTime},
};

const MAX_FILES: usize = 100_000;
// The most an OpenCode export may hold. History files are read line by line and have no limit.
const MAX_FILE: u64 = 8 * 1024 * 1024;
const MAX_LINE: usize = 1_000_000;
const MAX_EVENTS: usize = 5_000;
const MAX_TEXT: usize = 4_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Source {
    Claude,
    Codex,
    OpenCode,
}
impl Source {
    pub(crate) fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "claude" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            "opencode" => Some(Self::OpenCode),
            _ => None,
        }
    }
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::OpenCode => "OpenCode",
        }
    }
}
#[derive(Clone, Debug)]
pub(crate) struct SessionRef {
    pub(crate) source: Source,
    pub(crate) path: PathBuf,
    pub(crate) id: String,
    pub(crate) cwd: PathBuf,
    pub(crate) modified: SystemTime,
    /// The first thing the user said (OpenCode: the session's title). Empty when not found.
    pub(crate) first: String,
}
#[derive(Clone, Debug)]
struct Event {
    role: &'static str,
    text: String,
}
/// The newest `MAX_EVENTS` messages of a history, and how many older ones did not fit.
#[derive(Default)]
struct Events {
    kept: VecDeque<Event>,
    left_out: usize,
}
fn err(s: impl Into<String>) -> crate::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidInput, s.into()).into()
}
pub(crate) fn redact(text: &str) -> String {
    static PATTERNS: std::sync::OnceLock<Vec<regex::Regex>> = std::sync::OnceLock::new();
    let patterns =
        PATTERNS.get_or_init(|| {
            [
        r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\sA-Za-z0-9+/=\\]{20,20000}",
        r"\b(?:sk-ant-|sk-or-v1-|sk-)[A-Za-z0-9_-]{20,255}",
        r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{36,255}",
        r"\b(?:AKIA|ASIA)[A-Z0-9]{16}\b",
        r"\bBearer\s+[A-Za-z0-9._~+/=-]{16,512}",
        r#"(?i)(?:api[_-]?key|secret|token|password)\s*[:=]\s*(?:"[^"]+"|'[^']+'|[^\s,;]{8,})"#,
    ].iter().filter_map(|p|regex::Regex::new(p).ok()).collect()
        });
    let mut out = text.to_owned();
    for re in patterns {
        out = re.replace_all(&out, "[REDACTED]").into_owned();
    }
    out
}
fn canonical(p: &Path) -> Option<PathBuf> {
    p.canonicalize().ok()
}
fn safe_file(p: &Path) -> bool {
    fs::symlink_metadata(p)
        .is_ok_and(|m| m.is_file() && !m.file_type().is_symlink())
}
fn home_dir(home: &Path, n: &str) -> PathBuf {
    home.join(n)
}
fn session_cwd(v: &V) -> Option<&str> {
    v["cwd"]
        .as_str()
        .or_else(|| v["payload"]["cwd"].as_str())
        .or_else(|| v["directory"].as_str())
        .or_else(|| v["path"]["cwd"].as_str())
}
fn metadata(source: Source, path: &Path) -> Result<(String, PathBuf), crate::Error> {
    if !safe_file(path) {
        return Err(err("History file is unsafe."));
    }
    // Claude Code transcripts can open with records that have no cwd, or with a
    // pasted image far longer than the records that follow.
    let mut lines = BufReader::new(fs::File::open(path)?.take(MAX_FILE));
    let mut line = Vec::new();
    let (mut id, mut cwd) = (String::new(), String::new());
    let mut first = true;
    while (id.is_empty() || cwd.is_empty()) && next_line(&mut lines, &mut line).unwrap_or(false) {
        let v = std::str::from_utf8(&line).ok().and_then(|line| json::parse(line).ok()).unwrap_or(V::Null);
        if std::mem::take(&mut first) && source == Source::Codex && v["type"] != "session_meta" {
            return Err(err("Not a Codex session metadata record."));
        }
        if id.is_empty() {
            id = v["sessionId"]
                .as_str()
                .or(v["id"].as_str())
                .or(v["payload"]["id"].as_str())
                .unwrap_or("")
                .to_owned();
        }
        if cwd.is_empty() {
            cwd = session_cwd(&v).unwrap_or("").to_owned();
        }
    }
    Ok((id, PathBuf::from(cwd)))
}

fn run_opencode(args: &[&str], limit: u64) -> Result<Vec<u8>, crate::Error> {
    let Some(bin) = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|p| p.join("opencode"))
        .find(|p| p.is_file())
    else {
        return Err(err("OpenCode CLI is not installed."));
    };
    let mut c = crate::media_file::command(bin);
    c.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = c.spawn()?;
    let out = child
        .stdout
        .take()
        .ok_or_else(|| err("OpenCode output unavailable."))?;
    let (tx, rx) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        use std::io::Read;
        let mut b = Vec::new();
        let result = out.take(limit + 1).read_to_end(&mut b);
        let _ = tx.send((result, b));
    });
    let start = std::time::Instant::now();
    loop {
        if start.elapsed() > Duration::from_secs(30) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            return Err(err("OpenCode export timed out."));
        }
        if let Some(status) = child.try_wait()? {
            let _ = reader.join();
            let (_, bytes) = rx.recv().unwrap_or((Ok(0), Vec::new()));
            if !status.success() || bytes.len() as u64 > limit {
                return Err(err("OpenCode could not export the selected local session."));
            }
            return Ok(bytes);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// When an OpenCode session was last used: milliseconds since 1970 in its listing.
fn opencode_time(v: &V) -> SystemTime {
    v["updated"]
        .as_u64()
        .or_else(|| v["time"]["updated"].as_u64())
        .map_or(SystemTime::UNIX_EPOCH, |ms| SystemTime::UNIX_EPOCH + Duration::from_millis(ms))
}

fn first_message(source: Source, path: &Path) -> String {
    // ponytail: only the start of the file, so a huge history does not slow the list.
    let asked = |limit: u64| {
        let file = fs::File::open(path).ok()?;
        let events = json_events(source, BufReader::new(file.take(limit))).ok()?;
        // Text in angle brackets is what the other tool added, not the user.
        events.kept.into_iter().find(|e| e.role == "user" && !e.text.trim_start().starts_with('<')).map(|e| e.text)
    };
    // The rest is read only when the start holds no message, as after a pasted image.
    asked(256 * 1024).or_else(|| asked(MAX_FILE)).unwrap_or_default()
}

/// Enumerate sessions only from the explicitly selected source and current project.
pub(crate) fn list(
    source: Source,
    cwd: &Path,
    home: &Path,
) -> Result<Vec<SessionRef>, crate::Error> {
    let wanted = canonical(cwd).ok_or_else(|| err("Project folder is unavailable."))?;
    let mut refs = Vec::new();
    if source == Source::OpenCode {
        let data = run_opencode(
            &["session", "list", "--format", "json", "--max-count", "100"],
            MAX_FILE,
        )?;
        let parsed = json::parse(std::str::from_utf8(&data)?)?;
        let items = if parsed.is_array() {
            parsed.members().collect::<Vec<_>>()
        } else {
            parsed["items"].members().collect()
        };
        for v in items {
            let id = v["id"].as_str().unwrap_or("");
            let dir = session_cwd(v).unwrap_or("");
            if id.is_empty()
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                || canonical(Path::new(dir)).as_ref() != Some(&wanted)
            {
                continue;
            }
            refs.push(SessionRef {
                source,
                path: PathBuf::from(format!("opencode:{id}")),
                id: id.into(),
                cwd: wanted.clone(),
                modified: opencode_time(v),
                first: redact(v["title"].as_str().unwrap_or("")),
            });
        }
        return Ok(refs);
    }
    let root = match source {
        Source::Claude => home_dir(home, ".claude/projects").join(
            wanted
                .to_string_lossy()
                .replace(|c: char| !c.is_ascii_alphanumeric(), "-"),
        ),
        Source::Codex => home_dir(home, ".codex/sessions"),
        Source::OpenCode => unreachable!(),
    };
    let root = canonical(&root).ok_or_else(|| {
        err(format!(
            "No {} histories found for this project.",
            source.label()
        ))
    })?;
    let mut stack = vec![(root.clone(), 0usize)];
    let mut files = Vec::new();
    let mut scanned = 0;
    while let Some((dir, depth)) = stack.pop() {
        if depth > 4 || scanned >= MAX_FILES {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for ent in entries.flatten() {
            scanned += 1;
            if scanned > MAX_FILES {
                break;
            }
            let p = ent.path();
            let Ok(meta) = fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                stack.push((p, depth + 1));
            } else if p.extension().is_some_and(|x| x == "jsonl") && safe_file(&p) {
                files.push((p, meta.modified().unwrap_or(SystemTime::UNIX_EPOCH)));
            }
        }
    }
    files.sort_by_key(|(_, modified)| std::cmp::Reverse(*modified));
    for (path, modified) in files {
        if refs.len() == 100 {
            break;
        }
        let Ok((id, recorded)) = metadata(source, &path) else {
            continue;
        };
        if id.is_empty() || canonical(&recorded).as_ref() != Some(&wanted) {
            continue;
        }
        let first = first_message(source, &path);
        refs.push(SessionRef {
            source,
            path,
            id,
            cwd: wanted.clone(),
            modified,
            first,
        });
    }
    Ok(refs)
}

fn content_text(v: &V) -> String {
    if let Some(s) = v.as_str() {
        return s.to_owned();
    }
    v.members()
        .filter_map(|b| b["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}
fn add_event(events: &mut Events, role: &'static str, text: String) {
    if !text.trim().is_empty() {
        if events.kept.len() == MAX_EVENTS {
            events.kept.pop_front();
            events.left_out += 1;
        }
        events.kept.push_back(Event {
            role,
            text: redact(&text).chars().take(MAX_TEXT).collect(),
        });
    }
}
/// The next line of a history into `line`; `false` at the end.
/// A line longer than `MAX_LINE` is skipped without being held.
fn next_line(history: &mut impl BufRead, line: &mut Vec<u8>) -> std::io::Result<bool> {
    loop {
        line.clear();
        if (&mut *history).take(MAX_LINE as u64 + 1).read_until(b'\n', line)? == 0 {
            return Ok(false);
        }
        if line.len() <= MAX_LINE || line.ends_with(b"\n") {
            return Ok(true);
        }
        history.skip_until(b'\n')?;
    }
}
fn json_events(source: Source, mut history: impl BufRead) -> std::io::Result<Events> {
    let mut out = Events::default();
    let mut line = Vec::new();
    while next_line(&mut history, &mut line)? {
        let Some(v) = std::str::from_utf8(&line).ok().and_then(|line| json::parse(line).ok()) else {
            continue;
        };
        match source {
            Source::Claude => {
                if v["isSidechain"] == true || v["isMeta"] == true {
                    continue;
                }
                let role = v["type"].as_str();
                if !matches!(role, Some("user" | "assistant")) {
                    continue;
                }
                let msg = &v["message"]["content"];
                if let Some(s) = msg.as_str() {
                    add_event(
                        &mut out,
                        if role == Some("user") {
                            "user"
                        } else {
                            "assistant"
                        },
                        s.into(),
                    );
                } else {
                    for b in msg.members() {
                        if b["type"] == "text" {
                            if let Some(s) = b["text"].as_str() {
                                add_event(
                                    &mut out,
                                    if role == Some("user") {
                                        "user"
                                    } else {
                                        "assistant"
                                    },
                                    s.into(),
                                );
                            }
                        }
                    }
                }
            }
            Source::Codex => {
                let p = &v["payload"];
                if v["type"] != "response_item" || p["type"] != "message" {
                    continue;
                }
                let role = match p["role"].as_str() {
                    Some("user") => "user",
                    Some("assistant") => "assistant",
                    _ => continue,
                };
                let text = content_text(&p["content"]);
                if role == "user" && text.trim_start().starts_with("# AGENTS.md instructions") {
                    continue;
                }
                add_event(&mut out, role, text);
            }
            Source::OpenCode => (),
        }
    }
    Ok(out)
}
fn opencode_events(raw: &str) -> Events {
    let Ok(v) = json::parse(raw) else {
        return Events::default();
    };
    let msgs = if v["messages"].is_array() {
        &v["messages"]
    } else {
        &v["data"]["messages"]
    };
    let mut out = Events::default();
    for m in msgs.members() {
        let r = m["info"]["role"].as_str().or(m["role"].as_str());
        let role = match r {
            Some("user") => "user",
            Some("assistant") => "assistant",
            _ => continue,
        };
        let text = if m["parts"].is_array() {
            m["parts"]
                .members()
                .filter(|p| p["type"] == "text" || p["type"] == "text-delta")
                .filter_map(|p| p["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            content_text(&m["content"])
        };
        add_event(&mut out, role, text);
    }
    out
}

/// Import one exact picker selection into a brand new native Typo session. Also returns how many
/// of its oldest messages were left out.
pub(crate) fn import(
    reference: &SessionRef,
    cwd: &Path,
    directory: &Path,
) -> Result<(crate::session::Session, usize), crate::Error> {
    let root = canonical(cwd).ok_or_else(|| err("Project folder is unavailable."))?;
    if root != reference.cwd {
        return Err(err("Selected history belongs to a different project."));
    }
    let events = if reference.source == Source::OpenCode {
        if !reference
            .id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return Err(err("Invalid OpenCode session id."));
        }
        let raw = run_opencode(&["export", &reference.id, "--sanitize"], MAX_FILE)?;
        let exported = json::parse(std::str::from_utf8(&raw)?)?;
        let recorded = session_cwd(&exported["info"]).or_else(|| session_cwd(&exported));
        if recorded.and_then(|p| canonical(Path::new(p))).as_ref() != Some(&root) {
            return Err(err(
                "OpenCode export does not belong to the selected project.",
            ));
        }
        opencode_events(std::str::from_utf8(&raw)?)
    } else {
        let (id, recorded) = metadata(reference.source, &reference.path)?;
        if id != reference.id || canonical(&recorded).as_ref() != Some(&root) {
            return Err(err(
                "Selected history changed or belongs to a different project.",
            ));
        }
        json_events(reference.source, BufReader::new(fs::File::open(&reference.path)?))?
    };
    if events.kept.is_empty() {
        return Err(err(
            "Selected history contains no readable user or assistant messages.",
        ));
    }
    let mut session = crate::session::Session::fresh(None, &root, Some(directory), None)?;
    session.append_entry(object!{"type":"session_info","name":format!("Imported {} session {}",reference.source.label(),reference.id)})?;
    for e in events.kept {
        session.record(&object! {role:e.role,content:e.text})?;
    }
    Ok((session, events.left_out))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_names_are_explicit() {
        assert_eq!(Source::parse("claude"), Some(Source::Claude));
        assert_eq!(Source::parse("codex"), Some(Source::Codex));
        assert_eq!(Source::parse("opencode"), Some(Source::OpenCode));
        assert_eq!(Source::parse("all"), None);
        assert_eq!(Source::Claude.label(), "Claude Code");
    }
    #[test]
    fn parses_real_claude_jsonl_message_shape() {
        let raw = r#"{"type":"user","sessionId":"abc","cwd":"/project","message":{"content":[{"type":"text","text":"你好 — keep Unicode"}]}}"#;
        let events = json_events(Source::Claude, raw.as_bytes()).unwrap().kept;
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].text, "你好 — keep Unicode");
    }
    #[test]
    fn parses_real_codex_response_item_shape() {
        let raw = r#"{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"done"}]}}"#;
        let events = json_events(Source::Codex, raw.as_bytes()).unwrap().kept;
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].role, "assistant");
    }
    #[test]
    fn a_history_that_opens_with_a_large_record_is_still_listed() {
        let dir = std::env::temp_dir().join(format!("typo-import-large-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("big.jsonl");
        let record = |text: &str| format!("{{\"type\":\"user\",\"sessionId\":\"abc\",\"cwd\":\"/project\",\"message\":{{\"content\":\"{text}\"}}}}\n");
        fs::write(&path, record(&"x".repeat(400_000)) + &record("hello")).unwrap();
        assert_eq!(metadata(Source::Claude, &path).unwrap(), ("abc".to_owned(), PathBuf::from("/project")));
        assert!(first_message(Source::Claude, &path).starts_with("xxx"));
        fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn redacts_common_credentials_before_truncating_text() {
        let text = format!("api_key= sk-ant-{}", "A".repeat(32));
        let got = redact(&text);
        assert!(!got.contains("sk-ant-"));
        assert!(got.contains("[REDACTED]"));
    }
    #[test]
    fn imports_a_real_claude_transcript_into_a_native_session() {
        let base = std::env::temp_dir().join(format!(
            "typo-history-import-{}-{}",
            std::process::id(),
            crate::session::millis()
        ));
        let project = base.join("project");
        let sessions = base.join("sessions");
        fs::create_dir_all(&project).unwrap();
        let root = project.canonicalize().unwrap();
        let history = base.join("history.jsonl");
        let one = object! {type:"user",sessionId:"source-id",cwd:root.to_string_lossy().as_ref(),message:{content:"你好"}};
        let two = object! {type:"assistant",sessionId:"source-id",cwd:root.to_string_lossy().as_ref(),message:{content:[object!{type:"text",text:"世界"}]}};
        fs::write(&history, format!("{}\n{}\n", one.dump(), two.dump())).unwrap();
        let reference = SessionRef {
            source: Source::Claude,
            path: history,
            id: "source-id".into(),
            cwd: root.clone(),
            modified: SystemTime::now(),
            first: String::new(),
        };
        let (session, left_out) = import(&reference, &root, &sessions).unwrap();
        assert_eq!(left_out, 0);
        assert!(session.path.exists());
        let loaded = crate::session::Session::read_export(session.path.clone()).unwrap();
        let messages: Vec<_> = loaded
            .branch_entries()
            .filter(|e| e["type"] == "message")
            .collect();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0]["message"]["content"], "世界");
        assert_eq!(messages[1]["message"]["content"], "你好");
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_long_history_keeps_its_newest_messages_and_counts_the_rest() {
        let raw: String = (0..MAX_EVENTS + 3)
            .map(|n| format!("{}\n", object! {type:"user",message:{content:format!("question {n}")}}.dump()))
            .collect();
        let events = json_events(Source::Claude, raw.as_bytes()).unwrap();
        assert_eq!((events.kept.len(), events.left_out), (MAX_EVENTS, 3));
        assert_eq!(events.kept[0].text, "question 3");
        assert_eq!(events.kept[MAX_EVENTS - 1].text, format!("question {}", MAX_EVENTS + 2));
    }

    #[test]
    fn a_history_over_8_mb_is_listed_and_imported_to_its_end() {
        let (base, home, project) = history_home("large");
        let dir = home.join(".claude/projects").join(
            project
                .to_string_lossy()
                .replace(|c: char| !c.is_ascii_alphanumeric(), "-"),
        );
        fs::create_dir_all(&dir).unwrap();
        let entry = |kind: &str, text: &str| {
            format!("{}\n", object! {type:kind,sessionId:"big",cwd:project.to_string_lossy().as_ref(),message:{content:text}}.dump())
        };
        let mut raw = entry("user", "first");
        // Nine lines under the line limit, then one over it.
        for _ in 0..9 {
            raw.push_str(&entry("progress", &"x".repeat(MAX_LINE - 1_000)));
        }
        raw.push_str(&entry("user", &"y".repeat(MAX_LINE)));
        raw.push_str(&entry("assistant", "last"));
        fs::write(dir.join("big.jsonl"), raw).unwrap();
        let found = list(Source::Claude, &project, &home).unwrap();
        assert_eq!(found.len(), 1);
        let (session, _) = import(&found[0], &project, &base.join("sessions")).unwrap();
        let loaded = crate::session::Session::read_export(session.path.clone()).unwrap();
        let messages: Vec<_> = loaded.branch_entries().filter(|e| e["type"] == "message").collect();
        assert_eq!(messages.len(), 2);
        assert!(messages[0]["message"].dump().contains("last"));
        fs::remove_dir_all(base).unwrap();
    }

    fn history_home(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!(
            "typo-history-list-{name}-{}-{}",
            std::process::id(),
            crate::session::millis()
        ));
        fs::create_dir_all(base.join("project")).unwrap();
        let project = base.join("project").canonicalize().unwrap();
        (base.clone(), base.join("home"), project)
    }

    #[test]
    fn lists_a_claude_transcript_whose_first_line_has_no_cwd() {
        let (base, home, project) = history_home("claude");
        let dir = home.join(".claude/projects").join(
            project
                .to_string_lossy()
                .replace(|c: char| !c.is_ascii_alphanumeric(), "-"),
        );
        fs::create_dir_all(&dir).unwrap();
        let first = object! {type:"last-prompt",sessionId:"source-id"};
        let second = object! {type:"user",sessionId:"source-id",cwd:project.to_string_lossy().as_ref(),message:{content:"hi"}};
        fs::write(dir.join("source-id.jsonl"), format!("{}\n{}\n", first.dump(), second.dump())).unwrap();
        let found = list(Source::Claude, &project, &home).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "source-id");
        assert_eq!(found[0].first, "hi");
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn lists_a_codex_session_behind_hundreds_from_other_projects() {
        let (base, home, project) = history_home("codex");
        let root = home.join(".codex/sessions");
        let day = root.join("2026/12/23");
        fs::create_dir_all(&day).unwrap();
        let meta = |id: &str, cwd: &str| {
            format!("{}\n", object! {type:"session_meta",payload:{id:id,cwd:cwd}}.dump())
        };
        for n in 0..501 {
            fs::write(root.join(format!("rollout-{n}.jsonl")), meta("other", "/elsewhere")).unwrap();
        }
        fs::write(day.join("rollout-mine.jsonl"), meta("mine", &project.to_string_lossy())).unwrap();
        let found = list(Source::Codex, &project, &home).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "mine");
        fs::remove_dir_all(base).unwrap();
    }
}
