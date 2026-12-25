//! Optional read-only filesystem tools.
use crate::{Error, provider::Cancellation};
use json::{JsonValue as Value, object};
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{ExitStatus, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
};

const MAX_BYTES: usize = 50 * 1024;
fn wait_for_search(child: &Mutex<std::process::Child>) -> std::io::Result<ExitStatus> {
    loop {
        if let Some(status) = child.lock().unwrap().try_wait()? {
            return Ok(status);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn search_exit_error(tool: &str, status: ExitStatus, stderr: &[u8]) -> Error {
    let stderr = String::from_utf8_lossy(stderr);
    let message = stderr.trim();
    if !message.is_empty() {
        return message.to_owned().into();
    }
    match status.code() {
        Some(code) => format!("{tool} exited with code {code}").into(),
        None => format!("{tool} exited with code null").into(),
    }
}

fn resolve_search_path(cwd: &Path, args: &Value) -> Result<PathBuf, Error> {
    let name = args["path"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(".");
    crate::tools::resolve_path(cwd, name)
}
fn directory(cwd: &Path, args: &Value) -> Result<PathBuf, Error> {
    let p = resolve_search_path(cwd, args)?;
    let metadata = fs::metadata(&p).map_err(|_| format!("Path not found: {}", p.display()))?;
    if !metadata.is_dir() {
        return Err(format!("Not a directory: {}", p.display()).into());
    }
    Ok(p)
}
fn text_result(text: &str) -> Value {
    object! {content:json::array![object!{"type":"text",text:text}]}
}

fn output(lines: &[String], mut details: Value, mut notices: Vec<String>) -> Value {
    let raw = lines.join("\n");
    let mut text = if raw.len() > MAX_BYTES {
        let mut bytes = 0;
        let mut count = 0;
        for line in raw.split_terminator('\n') {
            let next = bytes + line.len() + usize::from(count > 0);
            if next > MAX_BYTES {
                break;
            }
            bytes = next;
            count += 1;
        }
        let prefix = &raw[..bytes];
        details["truncation"] = object! {content:prefix,truncated:true,truncatedBy:"bytes",
        totalLines:raw.split_terminator('\n').count(),totalBytes:raw.len(),outputLines:count,
        outputBytes:bytes,lastLinePartial:false,firstLineExceedsLimit:count==0,
        maxLines:9_007_199_254_740_991_u64,maxBytes:MAX_BYTES};
        notices.push("50.0KB limit reached".into());
        prefix.to_owned()
    } else {
        raw
    };
    if details["linesTruncated"] == true {
        notices.push("Some lines truncated to 500 chars. Use read tool to see full lines".into());
    }
    if !notices.is_empty() {
        text.push_str(&format!("\n\n[{}]", notices.join(". ")))
    }
    let mut result = text_result(&text);
    if !details.is_empty() {
        result["details"] = details;
    }
    result
}
pub fn ls(cwd: &Path, args: &Value, cancel: &Cancellation) -> Result<Value, Error> {
    ls_filtered(cwd, args, cancel, None)
}

fn ls_filtered(
    cwd: &Path,
    args: &Value,
    cancel: &Cancellation,
    policy: Option<&crate::freepi::room_policy::SearchPathPolicy>,
) -> Result<Value, Error> {
    if cancel.aborted() {
        return Err("Operation aborted".into());
    }
    let dir = directory(cwd, args)?;
    if policy.is_some_and(|policy| !policy.allows(&dir)) {
        return Err("Search path is outside the room project or protected".into());
    }
    let limit = args["limit"].as_f64().unwrap_or(500.0);
    let collator = icu_collator::Collator::try_new(Default::default(), Default::default())?;
    let read_error = |error| {
        format!(
            "Cannot read directory: {}",
            crate::tools::fs_error(error, "scandir", Some(&dir))
        )
    };
    let mut entries = Vec::new();
    for entry in fs::read_dir(&dir).map_err(read_error)? {
        if cancel.aborted() {
            return Err("Operation aborted".into());
        }
        let entry = entry.map_err(read_error)?;
        entries.push((entry.file_name().to_string_lossy().to_lowercase(), entry));
    }
    entries.sort_by(|(a, _), (b, _)| collator.compare(a, b));
    let mut lines = Vec::new();
    let mut details = Value::new_object();
    let mut notices = Vec::new();
    for (_, entry) in entries {
        if cancel.aborted() {
            return Err("Operation aborted".into());
        }
        if lines.len() as f64 >= limit {
            details["entryLimitReached"] = limit.into();
            notices.push(format!(
                "{limit} entries limit reached. Use limit={} for more",
                limit * 2.0
            ));
            break;
        }
        let Ok(meta) = fs::metadata(entry.path()) else {
            continue;
        };
        if policy.is_some_and(|policy| !policy.allows(&entry.path())) {
            continue;
        }
        lines.push(format!(
            "{}{}",
            entry.file_name().to_string_lossy(),
            if meta.is_dir() { "/" } else { "" }
        ));
    }
    if cancel.aborted() {
        return Err("Operation aborted".into());
    }
    Ok(if lines.is_empty() {
        text_result("(empty directory)")
    } else {
        output(&lines, details, notices)
    })
}
fn find_pattern(glob: &str) -> String {
    if !glob.contains('/') || glob.starts_with('/') || glob.starts_with("**/") {
        glob.to_owned()
    } else {
        format!("**/{glob}")
    }
}

fn in_git_repo(dir: &Path) -> bool {
    dir.ancestors().any(|parent| parent.join(".git").exists())
}

fn trailing_dir(relative: &Path, is_dir: bool) -> String {
    let name = relative.to_string_lossy();
    let mut name = if cfg!(windows) {
        name.replace('\\', "/")
    } else {
        name.into_owned()
    };
    if is_dir && !name.ends_with('/') {
        name.push('/');
    }
    name
}

fn fd_find(
    executable: &Path,
    dir: &Path,
    glob: &str,
    limit: f64,
    cancel: &Cancellation,
) -> Result<Vec<String>, Error> {
    let mut command = crate::process_env::command(executable);
    command.args(["--glob", "--color=never", "--hidden"]);
    if !in_git_repo(dir) {
        command.arg("--no-require-git");
    }
    if glob.contains('/') {
        command.arg("--full-path");
    }
    let pattern = find_pattern(glob);
    #[cfg(windows)]
    let pattern = pattern.replace('/', r"[/\\]");
    let mut child = command
        .arg("--max-results")
        .arg(limit.to_string())
        .args(["--", &pattern])
        .arg(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Failed to run fd: {error}"))?;
    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let child = Arc::new(Mutex::new(child));
    let _active = cancel.track(&child).map_err(|_| "Operation aborted")?;
    let errors = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        stderr.read_to_end(&mut bytes).map(|_| bytes)
    });
    let mut bytes = Vec::new();
    let read = stdout.read_to_end(&mut bytes);
    if read.is_err() {
        let _ = child.lock().unwrap().kill();
    }
    let status = wait_for_search(&child)?;
    let stderr = errors.join().map_err(|_| "fd error reader failed")??;
    read?;
    if cancel.aborted() {
        return Err("Operation aborted".into());
    }
    if !status.success() && bytes.is_empty() {
        return Err(search_exit_error("fd", status, &stderr));
    }
    Ok(String::from_utf8_lossy(&bytes)
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() {
                return None;
            }
            let path = Path::new(line);
            let trailing =
                line.ends_with(std::path::MAIN_SEPARATOR) || cfg!(windows) && line.ends_with('/');
            Some(trailing_dir(
                path.strip_prefix(dir).unwrap_or(path),
                trailing,
            ))
        })
        .collect())
}

pub fn find(cwd: &Path, args: &Value, cancel: &Cancellation) -> Result<Value, Error> {
    find_filtered(cwd, args, cancel, None)
}

fn find_filtered(
    cwd: &Path,
    args: &Value,
    cancel: &Cancellation,
    policy: Option<&crate::freepi::room_policy::SearchPathPolicy>,
) -> Result<Value, Error> {
    if cancel.aborted() {
        return Err("Operation aborted".into());
    }
    let dir = resolve_search_path(cwd, args)?;
    if policy.is_some_and(|policy| !policy.allows(&dir)) {
        return Err("Search path is outside the room project or protected".into());
    }
    let glob = args["pattern"]
        .as_str()
        .ok_or("Expected string field pattern")?;
    let limit = args["limit"].as_f64().unwrap_or(1000.0);
    let limit = if limit == 0.0 { 0.0 } else { limit };
    let fd = crate::tools_manager::ensure(crate::tools_manager::Tool::Fd, |_| {});
    if cancel.aborted() {
        return Err("Operation aborted".into());
    }
    let fd = fd.ok_or("fd is not available and could not be downloaded")?;
    let mut lines = fd_find(&fd, &dir, glob, limit, cancel)?;
    if let Some(policy) = policy {
        lines.retain(|line| {
            let candidate = Path::new(line.trim_end_matches('/'));
            policy.allows(&dir.join(candidate))
        });
    }
    if lines.is_empty() {
        return Ok(text_result("No files found matching pattern"));
    }
    let mut details = Value::new_object();
    let notices = if lines.len() as f64 >= limit {
        details["resultLimitReached"] = limit.into();
        vec![format!(
            "{limit} results limit reached. Use limit={} for more, or refine pattern",
            limit * 2.0
        )]
    } else {
        vec![]
    };
    Ok(output(&lines, details, notices))
}

pub(crate) fn grep(
    cwd: &Path,
    args: &Value,
    cancel: &Cancellation,
    deny: &[crate::permissions::PermissionRule],
) -> Result<Value, Error> {
    let agent_dir = crate::resources::agent_dir().ok();
    grep_filtered(cwd, args, cancel, agent_dir.as_deref(), None, deny)
}

/// The file of a ripgrep `--json` event. A name that is not UTF-8 arrives as base64 `bytes`.
fn event_path(data: &Value) -> Option<PathBuf> {
    if let Some(text) = data["path"]["text"].as_str() {
        return Some(PathBuf::from(text));
    }
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data["path"]["bytes"].as_str()?)
        .ok()?;
    #[cfg(unix)]
    let path = {
        use std::os::unix::ffi::OsStringExt;
        std::ffi::OsString::from_vec(bytes)
    };
    #[cfg(not(unix))]
    let path = String::from_utf8_lossy(&bytes).into_owned();
    Some(PathBuf::from(path))
}

/// Room-scoped search. Search roots are constrained to the project and every
/// candidate is filtered before its path or contents are formatted for output.
pub(crate) fn room_search(
    name: &str,
    cwd: &Path,
    args: &Value,
    cancel: &Cancellation,
    deny: &[crate::permissions::PermissionRule],
) -> Result<Value, Error> {
    if cancel.aborted() {
        return Err("Operation aborted".into());
    }
    let name = name.to_ascii_lowercase();
    if !matches!(name.as_str(), "ls" | "find" | "grep") {
        return Err(format!("Unsupported room search tool: {name}").into());
    }
    let agent_dir = crate::resources::agent_dir().ok();
    let policy = crate::freepi::room_policy::SearchPathPolicy::new(cwd, agent_dir.as_deref())
        .ok_or("Cannot resolve room project directory")?;
    match name.as_str() {
        "ls" => ls_filtered(cwd, args, cancel, Some(&policy)),
        "find" => find_filtered(cwd, args, cancel, Some(&policy)),
        "grep" => grep_filtered(cwd, args, cancel, agent_dir.as_deref(), Some(&policy), deny),
        _ => unreachable!(),
    }
}

fn room_candidate_allowed(
    policy: &crate::freepi::room_policy::SearchPathPolicy,
    search_root: &Path,
    candidate: &Path,
) -> bool {
    let path = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        search_root.join(candidate)
    };
    policy.allows(&path)
}

/// `grep` that drops every result from the credential files in `agent_dir`, so a search rooted
/// above the agent folder (or with no `path`) cannot return their contents, in any mode.
#[cfg(test)]
fn grep_with(cwd: &Path, args: &Value, cancel: &Cancellation, agent_dir: Option<&Path>) -> Result<Value, Error> {
    grep_filtered(cwd, args, cancel, agent_dir, None, &[])
}

fn grep_filtered(
    cwd: &Path,
    args: &Value,
    cancel: &Cancellation,
    agent_dir: Option<&Path>,
    policy: Option<&crate::freepi::room_policy::SearchPathPolicy>,
    deny: &[crate::permissions::PermissionRule],
) -> Result<Value, Error> {
    if cancel.aborted() {
        return Err("Operation aborted".into());
    }
    let rg = crate::tools_manager::ensure(crate::tools_manager::Tool::Rg, |_| {})
        .ok_or("ripgrep (rg) is not available and could not be downloaded")?;
    if cancel.aborted() {
        return Err("Operation aborted".into());
    }
    let path = resolve_search_path(cwd, args)?;
    if policy.is_some_and(|policy| !policy.allows(&path)) {
        return Err("Search path is outside the room project or protected".into());
    }
    let metadata =
        fs::metadata(&path).map_err(|_| format!("Path not found: {}", path.display()))?;
    let is_directory = metadata.is_dir();
    // ripgrep skips pipes and devices inside a folder, but reads one it is given by name.
    if !is_directory && !crate::file_mutation::is_readable_to_end(&metadata) {
        return Err(format!("Cannot search {}: not a regular file (a pipe or device).", path.display()).into());
    }
    let pattern = args["pattern"]
        .as_str()
        .ok_or("Expected string field pattern")?;
    let limit = args["limit"].as_f64().unwrap_or(100.0).max(1.0);
    let context = args["context"].as_f64().unwrap_or(0.0).max(0.0);
    let context = context.min(1000.0);
    let mut cmd = crate::process_env::command(rg);
    cmd.args(["--json", "--line-number", "--color=never", "--hidden"]);
    if args["ignoreCase"] == true {
        cmd.arg("--ignore-case");
    }
    if args["literal"] == true {
        cmd.arg("--fixed-strings");
    }
    if let Some(glob) = args["glob"].as_str().filter(|glob| !glob.is_empty()) {
        cmd.args(["--glob", glob]);
    }
    let mut child = cmd
        .args(["--", pattern])
        .arg(&path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to run ripgrep: {e}"))?;
    let stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let child = Arc::new(Mutex::new(child));
    let _active = cancel.track(&child).map_err(|_| "Operation aborted")?;
    let errors = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        stderr.read_to_end(&mut bytes).map(|_| bytes)
    });
    let mut matches = Vec::new();
    let mut match_count = 0;
    let mut credential_cache: HashMap<PathBuf, bool> = HashMap::new();
    let read = (|| -> Result<(), Error> {
        for line in BufReader::new(stdout).lines() {
            let line = line?;
            let Ok(event) = json::parse(&line) else {
                continue;
            };
            if event["type"] != "match" {
                continue;
            }
            let data = &event["data"];
            // Every filter below sees the real name, so no file slips past them.
            let Some(file) = event_path(data) else {
                continue;
            };
            if policy.is_some_and(|policy| !room_candidate_allowed(policy, &path, &file)) {
                continue;
            }
            let hidden = *credential_cache.entry(file.clone()).or_insert_with(|| {
                let file = path.join(&file);
                crate::permissions::is_credential_file(&file, agent_dir)
                    || crate::permissions::hidden_from_search(deny, &file, cwd)
            });
            if hidden {
                continue;
            }
            match_count += 1;
            if let Some(n) = data["line_number"].as_usize() {
                matches.push((file, n, data["lines"]["text"].as_str().map(str::to_owned)));
            }
            if match_count as f64 >= limit {
                break;
            }
        }
        Ok(())
    })();
    let limited = match_count as f64 >= limit;
    if limited || read.is_err() {
        let _ = child.lock().unwrap().kill();
    }
    let status = wait_for_search(&child)?;
    let stderr = errors.join().map_err(|_| "ripgrep error reader failed")??;
    read?;
    if cancel.aborted() {
        return Err("Operation aborted".into());
    }
    let failed = !limited && !status.success() && status.code() != Some(1);
    // Status 2 is also how ripgrep says one path of many could not be read; its matches stand.
    if failed && (status.code() != Some(2) || match_count == 0) {
        return Err(search_exit_error("ripgrep", status, &stderr));
    }
    if match_count == 0 {
        return Ok(text_result("No matches found"));
    }
    let mut lines = Vec::new();
    let mut clipped = false;
    // Only the last file: ripgrep reports the matches of one file together.
    let mut cache: Option<(PathBuf, Option<Option<Vec<String>>>)> = None;
    // Bytes formatted so far; `output` shows no more than MAX_BYTES of them.
    let size = std::cell::Cell::new(0);
    for (file, n, line) in matches {
        if cancel.aborted() {
            return Err("Operation aborted".into());
        }
        if size.get() > MAX_BYTES {
            break;
        }
        if policy.is_some_and(|policy| !room_candidate_allowed(policy, &path, &file)) {
            continue;
        }
        let relative = file.strip_prefix(&path).ok().filter(|p| {
            is_directory && !p.as_os_str().is_empty() && !p.to_string_lossy().starts_with("..")
        });
        let name = match relative {
            Some(path) => path.to_string_lossy().replace('\\', "/"),
            None => file
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        };
        let mut add = |i: f64, text: &str| {
            let mut text = text.to_owned();
            if text.encode_utf16().count() > 500 {
                text = String::from_utf16_lossy(&text.encode_utf16().take(500).collect::<Vec<_>>());
                text.push_str("... [truncated]");
                clipped = true
            }
            let line = if n as f64 == i {
                format!("{name}:{i}: {text}")
            } else {
                format!("{name}-{i}- {text}")
            };
            size.set(size.get() + line.len());
            lines.push(line);
        };
        if context == 0.0
            && let Some(line) = &line
        {
            let sanitized = line.replace('\r', "");
            add(n as f64, sanitized.strip_suffix('\n').unwrap_or(&sanitized));
            continue;
        }
        if cache.as_ref().is_none_or(|(cached, _)| *cached != file) {
            // None: unreadable or protected. Some(None): too large to hold for context.
            let load = || -> Option<Option<Vec<String>>> {
                // Re-check the opened file's identity: the path may have been swapped for a link
                // to a credential file since ripgrep read it.
                let handle =
                    crate::file_mutation::open_readable(fs::OpenOptions::new().read(true), &file)
                        .ok()??;
                if policy.is_some_and(|policy| !room_candidate_allowed(policy, &path, &file))
                    || crate::permissions::is_credential_handle(&handle, agent_dir)
                {
                    return None;
                }
                let mut bytes = Vec::new();
                handle.take(crate::edit::MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
                if bytes.len() as u64 > crate::edit::MAX_BYTES {
                    return Some(None);
                }
                // Count lines as ripgrep does: only `\n` ends one.
                Some(Some(
                    decoded(&bytes)
                        .split('\n')
                        .map(|line| line.replace('\r', ""))
                        .collect::<Vec<_>>(),
                ))
            };
            let content = load();
            cache = Some((file.clone(), content));
        }
        match cache.as_ref().and_then(|(_, content)| content.as_ref()) {
            Some(Some(content)) => {
                let mut i = (n as f64 - context).max(1.0);
                let end = (n as f64 + context).min(content.len() as f64);
                while i <= end && size.get() <= MAX_BYTES {
                    let text = if i.fract() == 0.0 {
                        &content[i as usize - 1]
                    } else {
                        ""
                    };
                    add(i, text);
                    i += 1.0;
                }
            }
            Some(None) if line.is_some() => {
                let line = line.unwrap_or_default().replace('\r', "");
                add(n as f64, line.strip_suffix('\n').unwrap_or(&line));
            }
            _ => add(n as f64, "(unable to read file)"),
        }
    }
    let mut details = Value::new_object();
    let mut notices = Vec::new();
    if failed {
        let said = String::from_utf8_lossy(&stderr);
        notices.push(format!("Some paths could not be searched: {}", said.lines().next().unwrap_or("unknown error")));
    }
    if limited {
        details["matchLimitReached"] = limit.into();
        notices.push(format!(
            "{limit} matches limit reached. Use limit={} for more, or refine pattern",
            limit * 2.0
        ))
    }
    if clipped {
        details["linesTruncated"] = true.into();
    }
    Ok(output(&lines, details, notices))
}

/// The text ripgrep searched: it reads a byte order mark and decodes UTF-16 itself.
fn decoded(bytes: &[u8]) -> String {
    let utf16 = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest.chunks_exact(2).map(|pair| unit([pair[0], pair[1]])).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xff, 0xfe, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => utf16(rest, u16::from_be_bytes),
        _ => String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn fd_preserves_relative_paths_and_directory_suffixes() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("pi-fd-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let executable = dir.join("fd");
        fs::write(&executable, r#"#!/bin/sh
test "$1 $2 $3 $4 $5 $6 $7 $8 $9" = '--glob --color=never --hidden --no-require-git --full-path --max-results 3 -- **/sub/*.txt' || exit 9
printf '%s/sub/match.txt\n%s/sub/directory.txt/\n' "${10}" "${10}"
"#).unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
        let result = fd_find(
            &executable,
            &dir,
            "sub/*.txt",
            3.0,
            &Cancellation::default(),
        );
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(result.unwrap(), ["sub/match.txt", "sub/directory.txt/"]);
    }

    #[test]
    fn ls_collates_names_and_applies_numeric_limits_like_pi() {
        let dir = std::env::temp_dir().join(format!(
            "pi-ls-collation-{}-{}",
            std::process::id(),
            crate::session::millis()
        ));
        fs::create_dir(&dir).unwrap();
        for name in ["a", "é", "Z", "_log", ".hidden", "Å", "ab", "1"] {
            fs::write(dir.join(name), "").unwrap();
        }
        let cancel = Cancellation::default();
        let all = ls(&dir, &object! {}, &cancel).unwrap();
        let limited = ls(&dir, &object! {limit:2.5}, &cancel).unwrap();
        let empty = ls(&dir, &object! {limit:-1}, &cancel).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            all["content"][0]["text"],
            "_log\n.hidden\n1\na\nÅ\nab\né\nZ"
        );
        assert_eq!(
            limited["content"][0]["text"],
            "_log\n.hidden\n1\n\n[2.5 entries limit reached. Use limit=5 for more]"
        );
        assert_eq!(limited["details"]["entryLimitReached"], 2.5);
        assert_eq!(empty["content"][0]["text"], "(empty directory)");
    }

    #[test]
    fn ls_checks_cancellation_before_reading_the_path() {
        let cancel = Cancellation::default();
        cancel.abort();
        let error = ls(Path::new("."), &object! {path:"file:///%2f"}, &cancel).unwrap_err();
        assert_eq!(error.to_string(), "Operation aborted");
    }

    #[test]
    fn byte_limit_reports_complete_lines_and_counts_utf8_bytes() {
        let exact = "é".repeat(MAX_BYTES / 2);
        let lines = [exact.clone(), "z\nlast".into()];
        let result = output(&lines, Value::new_object(), Vec::new());
        let truncation = &result["details"]["truncation"];
        assert_eq!(truncation["totalLines"], 3);
        assert_eq!(truncation["totalBytes"], MAX_BYTES + 7);
        assert_eq!(truncation["outputLines"], 1);
        assert_eq!(truncation["outputBytes"], MAX_BYTES);
        assert_eq!(truncation["content"], exact.as_str());
        assert_eq!(truncation["firstLineExceedsLimit"], false);
        assert_eq!(
            result["content"][0]["text"],
            format!("{exact}\n\n[50.0KB limit reached]")
        );
        let long = output(&[format!("{exact}x")], Value::new_object(), Vec::new());
        assert_eq!(long["details"]["truncation"]["firstLineExceedsLimit"], true);
        assert_eq!(long["details"]["truncation"]["outputLines"], 0);
        let full = output(&[exact], Value::new_object(), Vec::new());
        assert!(!full.has_key("details"));
    }

    #[test]
    fn grep_context_reads_utf16_the_way_ripgrep_does() {
        let dir = std::env::temp_dir().join(format!("typo-grep-utf16-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let text = "one\r\nneedle here\r\nthree\r\n";
        for (name, unit) in [("le", u16::to_le_bytes as fn(u16) -> [u8; 2]), ("be", u16::to_be_bytes)] {
            let bytes: Vec<u8> = std::iter::once(0xfeff).chain(text.encode_utf16()).flat_map(unit).collect();
            fs::write(dir.join(name), bytes).unwrap();
            let result = grep_with(&dir, &object! {pattern:"needle",path:name,context:1}, &Cancellation::default(), None).unwrap();
            assert_eq!(result["content"][0]["text"], format!("{name}-1- one\n{name}:2: needle here\n{name}-3- three"));
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn grep_keeps_its_matches_when_one_folder_cannot_be_read() {
        let dir = std::env::temp_dir().join(format!("typo-grep-partial-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("ok.txt"), "needle\n").unwrap();
        // A folder whose path is too long to open, which not even root can read.
        let deep = "n=$(printf 'd%.0s' $(seq 200)); for i in $(seq 25); do mkdir $n && cd -P $n || exit 1; done";
        assert!(std::process::Command::new("sh").args(["-c", deep]).current_dir(&dir).status().unwrap().success());
        let result = grep_with(&dir, &object! {pattern:"needle"}, &Cancellation::default(), None);
        fs::remove_dir_all(&dir).unwrap();
        let text = result.unwrap()["content"][0]["text"].to_string();
        assert!(text.starts_with("ok.txt:1: needle") && text.contains("Some paths could not be searched"), "{text}");
    }

    #[test]
    fn grep_never_returns_credential_file_contents() {
        let root = std::env::temp_dir().join(format!("typo-grep-cred-{}-{}", std::process::id(), crate::session::millis()));
        let agent = root.join(".typo/agent");
        fs::create_dir_all(&agent).unwrap();
        fs::write(agent.join("auth.json"), "TOKEN_ABC123\n").unwrap();
        fs::write(agent.join("secrets.json"), "TOKEN_ABC123\n").unwrap();
        fs::write(agent.join("notes.md"), "TOKEN_ABC123\n").unwrap();
        fs::write(root.join("plain.txt"), "TOKEN_ABC123\n").unwrap();
        // Pi's folder next to the active one holds credentials too.
        let pi = root.join(".pi/agent");
        fs::create_dir_all(&pi).unwrap();
        fs::write(pi.join("auth.json"), "TOKEN_ABC123\n").unwrap();
        fs::write(pi.join("notes.md"), "TOKEN_ABC123\n").unwrap();
        let cancel = Cancellation::default();
        for args in [object! { pattern: "TOKEN_ABC123" }, object! { pattern: "TOKEN_ABC123", path: ".typo", context: 1 }, object! { pattern: "TOKEN_ABC123", path: ".pi" }] {
            let result = grep_with(&root, &args, &cancel, Some(&agent)).unwrap();
            let text = result["content"][0]["text"].as_str().unwrap().to_owned();
            assert!(!text.contains("auth.json") && !text.contains("secrets.json"), "{text}");
            assert!(text.contains("notes.md"), "{text}");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn grep_leaves_out_files_a_deny_rule_protects() {
        let root = std::env::temp_dir().join(format!("typo-grep-deny-{}-{}", std::process::id(), crate::session::millis()));
        fs::create_dir_all(root.join("private")).unwrap();
        fs::write(root.join("private/notes.txt"), "needle\n").unwrap();
        fs::write(root.join("open.txt"), "needle\n").unwrap();
        let cancel = Cancellation::default();
        for rule in [object! {tool: "read", path: "private/**"}, object! {tool: "*", path: root.join("private/notes.txt").to_str().unwrap()}] {
            let deny = [crate::permissions::PermissionRule::from_json(&rule).unwrap()];
            let result = grep(&root, &object! {pattern: "needle"}, &cancel, &deny).unwrap();
            let text = result["content"][0]["text"].as_str().unwrap();
            assert!(text.contains("open.txt") && !text.contains("notes.txt"), "{rule}: {text}");
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn room_grep_filters_protected_matches_and_explicit_globs() {
        let root = std::env::temp_dir().join(format!(
            "typo-room-search-{}-{}",
            std::process::id(),
            crate::session::millis()
        ));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join(".env"), "ROOM_SEARCH_SENTINEL=private\n").unwrap();
        fs::write(root.join("visible.txt"), "ROOM_SEARCH_SENTINEL=public\n").unwrap();
        let result = room_search(
            "grep",
            &root,
            &object! {pattern:"ROOM_SEARCH_SENTINEL",glob:".env"},
            &Cancellation::default(),
            &[],
        );
        let listed = room_search("ls", &root, &object! {}, &Cancellation::default(), &[]);
        let found = room_search(
            "find",
            &root,
            &object! {pattern:"*"},
            &Cancellation::default(),
            &[],
        );
        let _ = fs::remove_dir_all(&root);
        let text = result.unwrap()["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(!text.contains(".env"), "{text}");
        assert!(!text.contains("ROOM_SEARCH_SENTINEL=private"), "{text}");
        let listed = listed.unwrap()["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(!listed.lines().any(|line| line == ".env"), "{listed}");
        assert!(listed.contains("visible.txt"), "{listed}");
        let found = found.unwrap()["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(!found.contains(".env"), "{found}");
        assert!(found.contains("visible.txt"), "{found}");
    }

    #[cfg(unix)]
    #[test]
    fn grep_refuses_a_pipe_instead_of_hanging() {
        let root = std::env::temp_dir().join(format!("typo-grep-fifo-{}-{}", std::process::id(), crate::session::millis()));
        fs::create_dir_all(&root).unwrap();
        assert!(std::process::Command::new("mkfifo").arg(root.join("pipe")).status().unwrap().success());
        for name in ["pipe", "/dev/zero"] {
            let cancel = Cancellation::default();
            let (send, receive) = std::sync::mpsc::channel();
            let (cwd, cancelled) = (root.clone(), cancel.clone());
            std::thread::spawn(move || {
                let result = grep(&cwd, &object! {pattern:"x",path:name}, &cancelled, &[]);
                let _ = send.send(result.map(|_| ()).map_err(|error| error.to_string()));
            });
            let result = receive.recv_timeout(std::time::Duration::from_secs(5));
            cancel.abort();
            let error = result.expect(name).unwrap_err();
            assert!(error.contains("not a regular file"), "{name}: {error}");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn grep_context_counts_lines_like_ripgrep_when_there_is_a_lone_cr() {
        let root = std::env::temp_dir().join(format!("typo-grep-cr-{}-{}", std::process::id(), crate::session::millis()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("log.txt"), "a\rb\rc\nbefore\r\nneedle\nafter\n").unwrap();
        let result = grep(&root, &object! {pattern:"needle",context:1}, &Cancellation::default(), &[]).unwrap();
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(result["content"][0]["text"], "log.txt-2- before\nlog.txt:3: needle\nlog.txt-4- after");
    }

    #[test]
    fn grep_stops_formatting_context_it_cannot_show() {
        let root = std::env::temp_dir().join(format!("typo-grep-context-{}-{}", std::process::id(), crate::session::millis()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("log.txt"), "needle\n".repeat(5000)).unwrap();
        let result = grep(&root, &object! {pattern:"needle",context:1e9}, &Cancellation::default(), &[]).unwrap();
        fs::remove_dir_all(&root).unwrap();
        let total = result["details"]["truncation"]["totalLines"].as_usize().unwrap();
        assert!(total < 5000, "{total}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn grep_shows_and_filters_files_whose_names_are_not_utf8() {
        use std::os::unix::ffi::OsStrExt;
        let name = |bytes: &'static [u8]| std::ffi::OsStr::from_bytes(bytes);
        let root = std::env::temp_dir().join(format!("typo-grep-bytes-{}-{}", std::process::id(), crate::session::millis()));
        let agent = root.join("agent");
        fs::create_dir_all(&agent).unwrap();
        fs::create_dir_all(root.join("private")).unwrap();
        fs::write(agent.join("auth.json"), "needle credential\n").unwrap();
        // Another name for the credential file, and a file a deny rule covers.
        fs::hard_link(agent.join("auth.json"), root.join(name(b"key\xff"))).unwrap();
        fs::write(root.join("private").join(name(b"no\xfe")), "needle denied\n").unwrap();
        fs::write(root.join(name(b"caf\xe9.txt")), "needle visible\n").unwrap();
        let rule = object! {tool:"read",path:"private/**"};
        let deny = [crate::permissions::PermissionRule::from_json(&rule).unwrap()];
        for context in [0, 1] {
            let args = object! {pattern:"needle",context:context};
            let result = grep_filtered(&root, &args, &Cancellation::default(), Some(&agent), None, &deny).unwrap();
            let text = result["content"][0]["text"].as_str().unwrap();
            assert!(text.starts_with("caf\u{fffd}.txt:1: needle visible"), "{text}");
            assert!(!text.contains("credential") && !text.contains("denied"), "{text}");
        }
        fs::remove_dir_all(&root).unwrap();
    }
}
