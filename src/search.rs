//! Optional read-only filesystem tools.
use crate::{Error, provider::Cancellation};
use ::ignore::WalkBuilder;
use globset::GlobBuilder;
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
fn executable(names: &[&str]) -> Option<PathBuf> {
    let filename = |name: &str| format!("{name}{}", std::env::consts::EXE_SUFFIX);
    if let Ok(agent) = crate::resources::agent_dir() {
        let local = agent.join("bin").join(filename(names[0]));
        if local.is_file() {
            return Some(local);
        }
    }
    let search_path = std::env::var_os("PATH")?;
    names.iter().find_map(|name| {
        let name = filename(name);
        std::env::split_paths(&search_path)
            .map(|dir| dir.join(&name))
            .find(|path| path.is_file())
    })
}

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
    if cancel.aborted() {
        return Err("Operation aborted".into());
    }
    let dir = directory(cwd, args)?;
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

fn builtin_find(
    dir: &Path,
    glob: &str,
    limit: f64,
    cancel: &Cancellation,
) -> Result<Vec<String>, Error> {
    let max = limit.to_string().parse::<usize>().map_err(|_| {
        let reason = if limit < 0.0 {
            "a value is required for '--max-results <count>' but none was supplied".to_owned()
        } else {
            let kind = if limit.fract() != 0.0 {
                "invalid digit found in string"
            } else {
                "number too large to fit in target type"
            };
            format!("invalid value '{limit}' for '--max-results <count>': {kind}")
        };
        format!("error: {reason}\n\nFor more information, try '--help'.")
    })?;
    if !dir.is_dir() {
        return Err(format!(
            "[fd error]: Search path {dir:?} is not a directory.\n[fd error]: No valid search paths given."
        )
        .into());
    }
    let pattern = find_pattern(if glob.is_empty() { "**" } else { glob });
    let matcher = GlobBuilder::new(&pattern)
        .literal_separator(true)
        .case_insensitive(!pattern.chars().any(char::is_uppercase))
        .build()
        .map_err(|error| format!("[fd error]: {error}"))?
        .compile_matcher();

    let mut walker = WalkBuilder::new(dir);
    walker
        .hidden(false)
        .require_git(in_git_repo(dir))
        .add_custom_ignore_filename(".fdignore")
        .sort_by_file_path(Path::cmp);
    let config = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".config")))
    };
    if let Some(file) = config
        .map(|dir| dir.join("fd/ignore"))
        .filter(|file| file.is_file())
    {
        walker.add_ignore(file);
    }

    let mut result = Vec::new();
    for entry in walker.build() {
        if cancel.aborted() {
            return Err("Operation aborted".into());
        }
        let Ok(entry) = entry else { continue };
        if entry.depth() == 0 {
            continue;
        }
        let file = entry.path();
        let candidate = if glob.contains('/') {
            file
        } else {
            Path::new(entry.file_name())
        };
        if matcher.is_match(candidate) {
            let relative = file.strip_prefix(dir)?;
            let is_dir = entry.file_type().is_some_and(|kind| kind.is_dir());
            let name = trailing_dir(relative, is_dir);
            result.push(if is_dir {
                name
            } else {
                name.trim_end().to_owned()
            });
            if max > 0 && result.len() == max {
                break;
            }
        }
    }
    Ok(result)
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
    if cancel.aborted() {
        return Err("Operation aborted".into());
    }
    let dir = resolve_search_path(cwd, args)?;
    let glob = args["pattern"]
        .as_str()
        .ok_or("Expected string field pattern")?;
    let limit = args["limit"].as_f64().unwrap_or(1000.0);
    let limit = if limit == 0.0 { 0.0 } else { limit };
    let lines = if let Some(fd) = executable(&["fd", "fdfind"]) {
        fd_find(&fd, &dir, glob, limit, cancel)?
    } else {
        builtin_find(&dir, glob, limit, cancel)?
    };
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

pub fn grep(cwd: &Path, args: &Value, cancel: &Cancellation) -> Result<Value, Error> {
    if cancel.aborted() {
        return Err("Operation aborted".into());
    }
    let path = resolve_search_path(cwd, args)?;
    let is_directory = fs::metadata(&path)
        .map_err(|_| format!("Path not found: {}", path.display()))?
        .is_dir();
    let pattern = args["pattern"]
        .as_str()
        .ok_or("Expected string field pattern")?;
    let limit = args["limit"].as_f64().unwrap_or(100.0).max(1.0);
    let context = args["context"].as_f64().unwrap_or(0.0).max(0.0);
    let mut cmd = crate::process_env::command(executable(&["rg"]).unwrap_or_else(|| "rg".into()));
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
            match_count += 1;
            if let (Some(file), Some(n)) = (
                data["path"]["text"].as_str(),
                data["line_number"].as_usize(),
            ) {
                matches.push((
                    PathBuf::from(file),
                    n,
                    data["lines"]["text"].as_str().map(str::to_owned),
                ));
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
    if !limited && !status.success() && status.code() != Some(1) {
        return Err(search_exit_error("ripgrep", status, &stderr));
    }
    if match_count == 0 {
        return Ok(text_result("No matches found"));
    }
    let mut lines = Vec::new();
    let mut clipped = false;
    let mut cache = HashMap::new();
    for (file, n, line) in matches {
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
            lines.push(if n as f64 == i {
                format!("{name}:{i}: {text}")
            } else {
                format!("{name}-{i}- {text}")
            });
        };
        if context == 0.0
            && let Some(line) = line
        {
            let sanitized = line.replace('\r', "");
            add(n as f64, sanitized.strip_suffix('\n').unwrap_or(&sanitized));
            continue;
        }
        let content = cache.entry(file.clone()).or_insert_with(|| {
            fs::read(&file).ok().map(|bytes| {
                String::from_utf8_lossy(&bytes)
                    .replace("\r\n", "\n")
                    .replace('\r', "\n")
                    .split('\n')
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
        });
        if let Some(content) = content {
            let mut i = (n as f64 - context).max(1.0);
            let end = (n as f64 + context).min(content.len() as f64);
            while i <= end {
                let text = if i.fract() == 0.0 {
                    &content[i as usize - 1]
                } else {
                    ""
                };
                add(i, text);
                i += 1.0;
            }
        } else {
            add(n as f64, "(unable to read file)")
        }
    }
    let mut details = Value::new_object();
    let mut notices = Vec::new();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_find_supports_fd_globs_and_nested_git_ignore_boundaries() {
        let dir = std::env::temp_dir().join(format!("pi-find-walk-{}", std::process::id()));
        fs::create_dir_all(dir.join(".git")).unwrap();
        fs::create_dir_all(dir.join("sub/.git")).unwrap();
        for (file, content) in [
            (".gitignore", "ignored.txt\n"),
            ("sub/.fdignore", "local.txt\n"),
            ("alpha.txt", ""),
            ("ignored.txt", ""),
            ("sub/ignored.txt", ""),
            ("sub/local.txt", ""),
            ("sub/match.txt", ""),
        ] {
            fs::write(dir.join(file), content).unwrap();
        }
        let cancel = Cancellation::default();
        let alternates = builtin_find(&dir, "{alpha,beta}.txt", 1000.0, &cancel);
        let scoped = builtin_find(&dir, "sub/*.txt", 1000.0, &cancel);
        let too_small = builtin_find(&dir, "*.txt", 1.5, &cancel);
        let empty_pattern = builtin_find(&dir, "", 1000.0, &cancel).unwrap();
        let all = builtin_find(&dir, "**", 1000.0, &cancel).unwrap();
        for path in [dir.join("alpha.txt"), dir.join("absent")] {
            assert_eq!(
                builtin_find(&path, "[", 1000.0, &cancel)
                    .unwrap_err()
                    .to_string(),
                format!(
                    "[fd error]: Search path {path:?} is not a directory.\n[fd error]: No valid search paths given."
                )
            );
        }
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(alternates.unwrap(), ["alpha.txt"]);
        assert_eq!(scoped.unwrap(), ["sub/ignored.txt", "sub/match.txt"]);
        assert!(!empty_pattern.is_empty());
        assert_eq!(empty_pattern, all);
        assert!(
            too_small
                .unwrap_err()
                .to_string()
                .contains("invalid digit found in string")
        );
    }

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
}
