//! `typo dream`: a compact digest of where agents struggled or spent effort in recorded sessions.
//!
//! Session traces are large, so the counting happens here and the `/dream` prompt template asks the
//! agent to read this digest, not the raw files: reading raw traces would itself be the token waste
//! it is looking for. Everything printed is shortened and passed through the vault redaction.
use crate::Error;
use json::JsonValue as Value;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

const HELP: &str = "typo dream [--since 24h|7d|all] [--dir SESSIONS] [--limit N]

Print a digest of recorded sessions: tools that fail, commands and files the agent keeps repeating,
the largest tool outputs, how sessions start, and where you had to correct the agent. Defaults to
the last 14 days of your own sessions and 8 items per section. The `/dream` command uses it to
suggest better prompts, skills and scripts.
";

const DAY_MS: u64 = 86_400_000;

/// Words that open a message in which the user is correcting the agent.
const CORRECTION_OPENERS: [&str; 12] = [
    "no",
    "don't",
    "dont",
    "stop",
    "wrong",
    "that's not",
    "thats not",
    "not what",
    "undo",
    "revert",
    "i said",
    "i asked",
];

#[derive(Default)]
struct ToolStat {
    calls: usize,
    errors: usize,
    result_chars: usize,
}

#[derive(Default)]
struct Digest {
    sessions: usize,
    turns: usize,
    calls: usize,
    errors: usize,
    input_tokens: u64,
    output_tokens: u64,
    bad_stops: usize,
    tools: HashMap<String, ToolStat>,
    /// (tool, normalized message) -> (count, first session it happened in)
    failures: HashMap<(String, String), (usize, String)>,
    retries: HashMap<String, usize>,
    commands: HashMap<String, usize>,
    exact: HashMap<String, usize>,
    rereads: Vec<(usize, String, String)>,
    big: Vec<(usize, String, String, String)>,
    openings: HashMap<String, usize>,
    corrections: Vec<(String, String)>,
    noisy_sessions: Vec<(usize, usize, String)>,
}

pub(crate) fn run(args: Vec<String>) -> Result<ExitCode, Error> {
    let mut since = Some(14 * DAY_MS);
    let mut dir = None;
    let mut limit = 8usize;
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                print!("{HELP}");
                return Ok(ExitCode::SUCCESS);
            }
            "--since" => {
                since = parse_since(
                    &iter
                        .next()
                        .ok_or("--since needs a value such as 7d, 24h or all")?,
                )?
            }
            "--dir" => dir = Some(PathBuf::from(iter.next().ok_or("--dir needs a folder")?)),
            "--limit" => {
                limit = iter
                    .next()
                    .and_then(|n| n.parse().ok())
                    .filter(|n| *n > 0)
                    .ok_or("--limit needs a positive number")?;
            }
            other => return Err(format!("Unknown option {other}\n\n{HELP}").into()),
        }
    }
    let dir = match dir {
        Some(dir) => dir,
        None => sessions_dir()?,
    };
    let cutoff = since.map(|window| crate::bus::now_ms().saturating_sub(window));
    let mut digest = Digest::default();
    for file in session_files(&dir) {
        if let Ok(text) = fs::read_to_string(&file) {
            let name = file
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            analyze(&name, &text, cutoff, &mut digest);
        }
    }
    print!("{}", render(&digest, &dir, limit));
    Ok(ExitCode::SUCCESS)
}

/// A time window in milliseconds, or `None` for everything.
fn parse_since(text: &str) -> Result<Option<u64>, Error> {
    if text == "all" {
        return Ok(None);
    }
    let (number, unit) = text.split_at(text.len().saturating_sub(1));
    let number: u64 =
        number.parse().ok().filter(|n| *n > 0).ok_or_else(|| {
            format!("Cannot read --since {text}: use a number and h or d, or all")
        })?;
    match unit {
        "h" => Ok(Some(number * 3_600_000)),
        "d" => Ok(Some(number * DAY_MS)),
        _ => Err(format!("Cannot read --since {text}: use a number and h or d, or all").into()),
    }
}

fn sessions_dir() -> Result<PathBuf, Error> {
    for name in ["TYPO_SESSION_DIR", "PI_CODING_AGENT_SESSION_DIR"] {
        if let Some(dir) = std::env::var_os(name).filter(|d| !d.is_empty()) {
            return Ok(PathBuf::from(dir));
        }
    }
    Ok(crate::resources::agent_dir()?.join("sessions"))
}

/// Every `.jsonl` file in the folder and one level below it (one folder per working directory).
fn session_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return files;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            files.extend(
                fs::read_dir(&path)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|e| e.path()),
            );
        } else {
            files.push(path);
        }
    }
    files.retain(|path| path.extension().is_some_and(|e| e == "jsonl"));
    files.sort();
    files
}

fn analyze(name: &str, text: &str, cutoff: Option<u64>, digest: &mut Digest) {
    let mut pending: HashMap<String, (String, String)> = HashMap::new();
    let mut reads: HashMap<(String, String), usize> = HashMap::new();
    let mut tools_in_order: Vec<String> = Vec::new();
    let (mut calls, mut errors, mut users) = (0usize, 0usize, 0usize);
    let mut last_failed_tool: Option<String> = None;
    let mut counted = false;
    for line in text.lines() {
        let Ok(entry) = json::parse(line) else {
            continue;
        };
        if entry["type"] == "session" {
            let started = entry["timestamp"]
                .as_str()
                .and_then(crate::session::parse_timestamp);
            if cutoff.is_some_and(|cutoff| started.is_some_and(|s| s < cutoff)) {
                return;
            }
            digest.sessions += 1;
            counted = true;
            continue;
        }
        if !counted || entry["type"] != "message" {
            continue;
        }
        let message = &entry["message"];
        match message["role"].as_str() {
            Some("assistant") => {
                digest.turns += 1;
                digest.input_tokens += message["usage"]["input"].as_u64().unwrap_or(0);
                digest.output_tokens += message["usage"]["output"].as_u64().unwrap_or(0);
                if matches!(message["stopReason"].as_str(), Some("error" | "aborted")) {
                    digest.bad_stops += 1;
                }
                for block in message["content"]
                    .members()
                    .filter(|b| b["type"] == "toolCall")
                {
                    let tool = block["name"].as_str().unwrap_or("?").to_owned();
                    let label = call_label(&tool, &block["arguments"]);
                    calls += 1;
                    digest.calls += 1;
                    digest.tools.entry(tool.clone()).or_default().calls += 1;
                    if last_failed_tool.as_deref() == Some(tool.as_str()) {
                        *digest.retries.entry(tool.clone()).or_default() += 1;
                    }
                    if tool == "read" {
                        // The same file at a different offset is a different read.
                        let range = format!(
                            "{}+{}",
                            block["arguments"]["offset"], block["arguments"]["limit"]
                        );
                        *reads.entry((label.clone(), range)).or_default() += 1;
                    } else if tool == "bash" {
                        for part in
                            command_parts(block["arguments"]["command"].as_str().unwrap_or(""))
                        {
                            *digest.commands.entry(part).or_default() += 1;
                        }
                        *digest.exact.entry(label.clone()).or_default() += 1;
                    }
                    tools_in_order.push(tool.clone());
                    if let Some(id) = block["id"].as_str() {
                        pending.insert(id.to_owned(), (tool, label));
                    }
                }
                last_failed_tool = None;
            }
            Some("toolResult") => {
                let (tool, label) = message["toolCallId"]
                    .as_str()
                    .and_then(|id| pending.remove(id))
                    .unwrap_or_else(|| {
                        (
                            message["toolName"].as_str().unwrap_or("?").to_owned(),
                            String::new(),
                        )
                    });
                let output = message["content"]
                    .members()
                    .filter_map(|b| b["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                let stat = digest.tools.entry(tool.clone()).or_default();
                stat.result_chars += output.len();
                digest
                    .big
                    .push((output.len(), tool.clone(), label, name.to_owned()));
                if message["isError"].as_bool() == Some(true) {
                    stat.errors += 1;
                    errors += 1;
                    digest.errors += 1;
                    let key = (tool.clone(), failure_key(&output));
                    digest.failures.entry(key).or_insert((0, name.to_owned())).0 += 1;
                    last_failed_tool = Some(tool);
                }
            }
            Some("user") => {
                users += 1;
                let text = message_text(&message["content"]);
                if users > 1 && is_correction(&text) {
                    digest
                        .corrections
                        .push((name.to_owned(), shorten(&text, 140)));
                }
            }
            _ => {}
        }
    }
    if calls >= 3 {
        *digest
            .openings
            .entry(
                tools_in_order
                    .iter()
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" → "),
            )
            .or_default() += 1;
    }
    digest.rereads.extend(
        reads
            .into_iter()
            .filter(|(_, n)| *n >= 3)
            .map(|((path, _), n)| (n, path, name.to_owned())),
    );
    if errors > 0 {
        digest.noisy_sessions.push((errors, calls, name.to_owned()));
    }
}

fn message_text(content: &Value) -> String {
    match content.as_str() {
        Some(text) => text.to_owned(),
        None => content
            .members()
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join(" "),
    }
}

/// What a call looked like, in a few words: the command for `bash`, the path for file tools.
fn call_label(tool: &str, arguments: &Value) -> String {
    let key = match tool {
        "bash" | "powershell" => "command",
        "read" | "write" | "edit" => "path",
        _ => "",
    };
    let text = arguments[key].as_str().map(str::to_owned).or_else(|| {
        arguments
            .entries()
            .find_map(|(_, v)| v.as_str().map(str::to_owned))
    });
    text.unwrap_or_default()
}

/// The commands in a shell line (`a && b | c` is three), each reduced to its program and, for the
/// programs that take a subcommand, that subcommand: `git status`, `cargo test`.
fn command_parts(command: &str) -> Vec<String> {
    const WITH_SUBCOMMAND: [&str; 9] = [
        "git", "cargo", "npm", "docker", "typo", "gh", "brew", "pnpm", "yarn",
    ];
    // Nothing after a heredoc marker is a command.
    let command = command.split("<<").next().unwrap_or(command);
    command
        .split(['\n', ';', '|', '&'])
        .filter_map(|part| {
            let mut words = part
                .split_whitespace()
                .filter(|w| !w.contains('=') && *w != "sudo");
            let program = words.next().filter(|word| *word != "cd")?;
            let program = program.rsplit('/').next().unwrap_or(program);
            let plausible = !program.is_empty()
                && program
                    .chars()
                    .all(|c| c.is_alphanumeric() || "._+-".contains(c));
            if !plausible || program.starts_with('#') {
                return None;
            }
            if WITH_SUBCOMMAND.contains(&program) {
                let sub = words.find(|w| !w.starts_with('-'));
                Some(sub.map_or_else(|| program.to_owned(), |sub| format!("{program} {sub}")))
            } else {
                Some(program.to_owned())
            }
        })
        .collect()
}

/// An error message reduced so the same failure groups together, with numbers masked. A shell result
/// ends with a status line (`Command exited with code 1`); the line above it is what went wrong.
fn failure_key(output: &str) -> String {
    let lines: Vec<&str> = output
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let text = match lines.as_slice() {
        [.., last]
            if last.starts_with("Command exited") || last.starts_with("Command timed out") =>
        {
            match lines.len() {
                1 => (*last).to_owned(),
                n => format!("{} ({last})", lines[n - 2]),
            }
        }
        [first, ..] => (*first).to_owned(),
        [] => String::new(),
    };
    let mut out = String::new();
    let mut in_digits = false;
    for ch in text.chars().take(130) {
        if ch.is_ascii_digit() {
            if !in_digits {
                out.push('N');
            }
            in_digits = true;
        } else {
            in_digits = false;
            out.push(ch);
        }
    }
    out
}

fn is_correction(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    CORRECTION_OPENERS.iter().any(|opener| {
        lower.strip_prefix(opener).is_some_and(|rest| {
            rest.chars()
                .next()
                .is_none_or(|c| !c.is_alphanumeric() && c != '\'')
        })
    })
}

/// One line of at most `max` characters, with any vault value replaced by its name.
fn shorten(text: &str, max: usize) -> String {
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let clipped: String = if one_line.chars().count() > max {
        one_line.chars().take(max).collect::<String>() + "…"
    } else {
        one_line
    };
    crate::secret_command::redact(&clipped).unwrap_or(clipped)
}

fn top<K: Clone, V: Ord + Copy>(map: &HashMap<K, V>, limit: usize, min: V) -> Vec<(K, V)> {
    let mut items: Vec<(K, V)> = map
        .iter()
        .map(|(k, v)| (k.clone(), *v))
        .filter(|(_, v)| *v >= min)
        .collect();
    items.sort_by(|a, b| b.1.cmp(&a.1));
    items.truncate(limit);
    items
}

fn render(d: &Digest, dir: &Path, limit: usize) -> String {
    if d.sessions == 0 {
        return format!(
            "No sessions found in {} for that period. Try --since all or --dir.\n",
            dir.display()
        );
    }
    let mut out = format!(
        "# Typo dream digest\n\n{} sessions, {} agent turns, {} tool calls ({} failed, {}), {} tokens in, {} out. Sessions: {}\n",
        d.sessions,
        d.turns,
        d.calls,
        d.errors,
        percent(d.errors, d.calls),
        d.input_tokens,
        d.output_tokens,
        dir.display()
    );
    let mut section = |title: &str, lines: Vec<String>| {
        if !lines.is_empty() {
            out.push_str(&format!("\n## {title}\n"));
            for line in lines {
                out.push_str(&format!("- {line}\n"));
            }
        }
    };
    let mut tools: Vec<_> = d.tools.iter().collect();
    tools.sort_by(|a, b| b.1.result_chars.cmp(&a.1.result_chars));
    section(
        "Tools (by output size; about 4 characters per token)",
        tools
            .iter()
            .take(limit)
            .map(|(name, s)| {
                format!(
                    "`{name}`: {} calls, {} failed ({}), {} output characters",
                    s.calls,
                    s.errors,
                    percent(s.errors, s.calls),
                    s.result_chars
                )
            })
            .collect(),
    );
    let mut failures: Vec<_> = d.failures.iter().collect();
    failures.sort_by(|a, b| b.1.0.cmp(&a.1.0));
    section(
        "Failures that repeat",
        failures
            .iter()
            .take(limit)
            .map(|((tool, message), (n, session))| {
                format!("`{tool}` ×{n}: {} ({session})", shorten(message, 110))
            })
            .collect(),
    );
    section(
        "Same tool called again right after it failed",
        top(&d.retries, limit, 2)
            .into_iter()
            .map(|(tool, n)| format!("`{tool}` ×{n}"))
            .collect(),
    );
    section(
        "Shell commands run most (busy-work candidates for a script or skill)",
        top(&d.commands, limit, 3)
            .into_iter()
            .map(|(command, n)| format!("`{}` ×{n}", shorten(&command, 60)))
            .collect(),
    );
    section(
        "Identical shell commands run again and again",
        top(&d.exact, limit, 3)
            .into_iter()
            .filter(|(c, _)| !c.is_empty())
            .map(|(command, n)| format!("`{}` ×{n}", shorten(&command, 90)))
            .collect(),
    );
    let mut rereads = d.rereads.clone();
    rereads.sort_by(|a, b| b.0.cmp(&a.0));
    section(
        "The same part of a file read three or more times in one session",
        rereads
            .iter()
            .take(limit)
            .map(|(n, path, session)| format!("`{}` ×{n} ({session})", shorten(path, 80)))
            .collect(),
    );
    let mut big = d.big.clone();
    big.sort_by(|a, b| b.0.cmp(&a.0));
    section(
        "Largest single tool outputs",
        big.iter()
            .take(limit)
            .map(|(n, tool, label, session)| {
                format!(
                    "{n} characters from `{tool}` {} ({session})",
                    shorten(label, 70)
                )
            })
            .collect(),
    );
    section(
        "How sessions start (first three tools)",
        top(&d.openings, limit, 2)
            .into_iter()
            .map(|(opening, n)| format!("{opening} ×{n}"))
            .collect(),
    );
    section(
        "The user corrected the agent",
        d.corrections
            .iter()
            .take(limit)
            .map(|(session, text)| format!("\"{text}\" ({session})"))
            .collect(),
    );
    let mut noisy = d.noisy_sessions.clone();
    noisy.sort_by(|a, b| b.0.cmp(&a.0));
    let mut lines: Vec<String> = noisy
        .iter()
        .take(limit.min(5))
        .map(|(errors, calls, session)| format!("{session}: {errors} failed of {calls} calls"))
        .collect();
    if d.bad_stops > 0 {
        lines.push(format!(
            "{} turns ended in an error or were aborted",
            d.bad_stops
        ));
    }
    section("Where to look first", lines);
    out
}

fn percent(part: usize, whole: usize) -> String {
    if whole == 0 {
        "0%".to_owned()
    } else {
        format!("{}%", part * 100 / whole)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(value: Value) -> String {
        value.dump()
    }

    fn session(calls: &[(&str, &str, &str, bool)]) -> String {
        let mut lines = vec![line(
            json::object! { "type": "session", "timestamp": "2026-12-01T10:00:00.000Z" },
        )];
        lines.push(line(json::object! { "type": "message", "message": { "role": "user", "content": [{ "type": "text", "text": "do it" }] } }));
        for (i, (tool, argument, output, failed)) in calls.iter().enumerate() {
            let id = format!("c{i}");
            let mut arguments = Value::new_object();
            // "path@offset" is a read of a window of the file.
            let (argument, offset) = argument
                .split_once('@')
                .map_or((*argument, None), |(path, offset)| {
                    (path, offset.parse::<u64>().ok())
                });
            arguments[if *tool == "bash" { "command" } else { "path" }] = argument.into();
            if let Some(offset) = offset {
                arguments["offset"] = offset.into();
            }
            lines.push(line(json::object! { "type": "message", "message": {
                "role": "assistant", "stopReason": "toolUse", "usage": { "input": 100, "output": 10 },
                "content": [{ "type": "toolCall", "id": id.as_str(), "name": *tool, "arguments": arguments.clone() }] } }));
            lines.push(line(json::object! { "type": "message", "message": {
            "role": "toolResult", "toolCallId": id.as_str(), "toolName": *tool, "isError": *failed,
            "content": [{ "type": "text", "text": *output }] } }));
        }
        lines.push(line(json::object! { "type": "message", "message": { "role": "user", "content": [{ "type": "text", "text": "No, don't do that" }] } }));
        lines.join("\n")
    }

    #[test]
    fn the_digest_finds_repeats_failures_and_corrections() {
        let text = session(&[
            ("bash", "cd app && git status", "clean", false),
            ("read", "/a/b.rs", "x", false),
            ("read", "/a/b.rs", "x", false),
            ("read", "/a/b.rs", "x", false),
            ("bash", "cargo test 12", "error: test 3 failed", true),
            ("bash", "cargo test 12", "error: test 7 failed", true),
            ("bash", "cargo test 12", "error: test 9 failed", true),
        ]);
        let mut digest = Digest::default();
        analyze("one.jsonl", &text, None, &mut digest);
        assert_eq!((digest.sessions, digest.calls, digest.errors), (1, 7, 3));
        assert_eq!(digest.commands["git status"], 1);
        assert_eq!(digest.commands["cargo test"], 3);
        assert_eq!(digest.exact["cargo test 12"], 3);
        assert_eq!(
            digest.rereads,
            vec![(3, "/a/b.rs".to_owned(), "one.jsonl".to_owned())]
        );
        // The two failures differ only in a number, so they group as one.
        assert_eq!(digest.failures.len(), 1);
        assert_eq!(digest.failures.values().next().unwrap().0, 3);
        assert_eq!(digest.retries["bash"], 2);
        assert_eq!(digest.corrections.len(), 1);
        let report = render(&digest, Path::new("/s"), 8);
        for expected in [
            "Failures that repeat",
            "The same part of a file read three or more times",
            "The user corrected the agent",
            "`cargo test` ×3",
            "Same tool called again right after it failed",
        ] {
            assert!(
                report.contains(expected),
                "{expected} missing from:\n{report}"
            );
        }
    }

    #[test]
    fn reads_of_different_parts_of_a_file_are_not_repeats() {
        let windows = session(&[
            ("read", "/a/b.rs@1", "x", false),
            ("read", "/a/b.rs@200", "x", false),
            ("read", "/a/b.rs@400", "x", false),
        ]);
        let mut digest = Digest::default();
        analyze("windows.jsonl", &windows, None, &mut digest);
        assert!(digest.rereads.is_empty(), "{:?}", digest.rereads);
        let same = session(&[
            ("read", "/a/b.rs@1", "x", false),
            ("read", "/a/b.rs@1", "x", false),
            ("read", "/a/b.rs@1", "x", false),
        ]);
        analyze("same.jsonl", &same, None, &mut digest);
        assert_eq!(digest.rereads.len(), 1);
    }

    #[test]
    fn old_sessions_and_other_files_are_skipped() {
        let text = session(&[("bash", "ls", "a", false)]);
        let mut digest = Digest::default();
        let cutoff = crate::session::parse_timestamp("2026-12-02T00:00:00Z");
        analyze("old.jsonl", &text, cutoff, &mut digest);
        assert_eq!((digest.sessions, digest.calls), (0, 0));
        assert!(render(&digest, Path::new("/s"), 8).starts_with("No sessions found"));
        analyze(
            "junk.jsonl",
            "not json\n{\"type\":\"message\"}",
            None,
            &mut digest,
        );
        assert_eq!(digest.sessions, 0);
    }

    #[test]
    fn shell_lines_reduce_to_commands_and_failures_to_the_line_before_the_status() {
        assert_eq!(
            command_parts("cd app && git status | rg x; cargo test -p y"),
            ["git status", "rg", "cargo test"]
        );
        assert_eq!(
            command_parts("# note\npython3 - <<'EOF'\nfrom x import y\nEOF"),
            ["python3"]
        );
        assert_eq!(
            failure_key(
                "out\nModuleNotFoundError: No module named 'PIL'\n\n\nCommand exited with code 1"
            ),
            "ModuleNotFoundError: No module named 'PIL' (Command exited with code N)"
        );
        assert_eq!(
            failure_key("Command timed out after 10 seconds"),
            "Command timed out after N seconds"
        );
        assert_eq!(
            failure_key("ENOENT: no such file '/a/b'\nmore"),
            "ENOENT: no such file '/a/b'"
        );
    }

    #[test]
    fn corrections_need_a_whole_opening_word() {
        for yes in [
            "No, use the other one",
            "Don't touch that",
            "stop",
            "undo that",
        ] {
            assert!(is_correction(yes), "{yes}");
        }
        for no in [
            "Nobody asked",
            "Now add tests",
            "note the change",
            "I think so",
        ] {
            assert!(!is_correction(no), "{no}");
        }
    }

    #[test]
    fn since_accepts_hours_days_and_all() {
        assert!(parse_since("all").unwrap().is_none());
        assert_eq!(parse_since("24h").unwrap(), Some(24 * 3_600_000));
        assert_eq!(parse_since("7d").unwrap(), Some(7 * DAY_MS));
        assert!(
            parse_since("soon").is_err() && parse_since("0d").is_err() && parse_since("d").is_err()
        );
    }
}
