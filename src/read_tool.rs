//! Read tool content blocks and continuation offsets using Pi's head-truncation rules.
use crate::{Error, image, provider::Cancellation, tools};
use json::{JsonValue as Value, object};
use std::{fs, io::Read};

fn size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes}B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1}KB", bytes as f64 / 1024.)
    } else {
        format!("{:.1}MB", bytes as f64 / 1048576.)
    }
}

pub fn read(
    cwd: &std::path::Path,
    args: &Value,
    model: &Value,
    resize: bool,
    cancel: &Cancellation,
) -> Result<Value, Error> {
    let agent_dir = crate::resources::agent_dir().ok();
    read_in(cwd, args, model, resize, cancel, agent_dir.as_deref())
}

fn read_in(
    cwd: &std::path::Path,
    args: &Value,
    model: &Value,
    resize: bool,
    cancel: &Cancellation,
    agent_dir: Option<&std::path::Path>,
) -> Result<Value, Error> {
    if cancel.aborted() {
        return Err("Operation aborted".into());
    }
    let name = args["path"].as_str().ok_or("Expected string field path")?;
    let path = crate::tools::read_path(cwd, name)?;
    tools::check_file_access(&path, false)
        .map_err(|error| tools::fs_error(error, "access", Some(&path)))?;
    if path.is_dir() {
        return Err(tools::fs_error(
            std::io::ErrorKind::IsADirectory.into(),
            "read",
            None,
        ));
    }
    let file = crate::file_mutation::open_readable(fs::OpenOptions::new().read(true), &path)
        .map_err(|error| tools::fs_error(error, "open", Some(&path)))?
        .ok_or_else(|| format!("Cannot read {name}: not a regular file (a pipe or device)."))?;
    // The permission check approved a path; it may have been swapped for a link to a credential
    // file since. Check what was actually opened.
    if crate::permissions::is_credential_handle(&file, agent_dir) {
        return Err("Blocked by hard safety floor: direct access to a credential file".into());
    }
    let mut bytes = Vec::new();
    // Bounded by what is read, not by the reported size: /proc files report zero.
    file.take(crate::edit::MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| tools::fs_error(error, "read", None))?;
    if bytes.len() as u64 > crate::edit::MAX_BYTES {
        return Err(format!("Cannot read {name}: it is larger than 100 MiB. Use bash (head, sed or rg) to read part of it.").into());
    }
    if cancel.aborted() {
        return Err("Operation aborted".into());
    }
    if let Some(mime) = image::mime(&bytes) {
        let content = image::read_blocks(&bytes, mime, model, resize);
        if cancel.aborted() {
            return Err("Operation aborted".into());
        }
        return Ok(object! {content:content});
    }
    text(
        &String::from_utf8_lossy(&bytes),
        name,
        args["offset"].as_f64().unwrap_or(1.0),
        args["limit"].as_f64(),
    )
}
fn text(input: &str, path: &str, offset: f64, limit: Option<f64>) -> Result<Value, Error> {
    const LINES: usize = 2000;
    const BYTES: usize = 50 * 1024;
    let file_lines = input.split('\n').count();
    let total = file_lines as f64;
    let start_line = (offset - 1.0).max(0.0);
    if start_line >= total {
        return Err(
            format!("Offset {offset} is beyond end of file ({file_lines} lines total)").into(),
        );
    }
    let end_line = limit.map_or(total, |limit| (start_line + limit).min(total));
    let start = start_line as usize;
    // JavaScript slice truncates fractional indices and interprets negative ends from EOF.
    let end = if end_line.trunc() < 0.0 {
        (total + end_line.trunc()).max(0.0) as usize
    } else {
        end_line as usize
    };
    let end = end.max(start);
    let content = if end == start {
        ""
    } else {
        let mut newlines = input.match_indices('\n');
        let first = if start == 0 {
            0
        } else {
            newlines.nth(start - 1).unwrap().0 + 1
        };
        let last = if end == file_lines {
            input.len()
        } else {
            newlines.nth(end - start - 1).unwrap().0
        };
        &input[first..last]
    };
    let total_lines = if content.is_empty() {
        0
    } else {
        end - start - usize::from(content.ends_with('\n'))
    };
    let total_bytes = content.len();
    let mut result = Value::new_object();
    let output = if total_bytes > BYTES || total_lines > LINES {
        let mut bytes = 0;
        let mut take = 0;
        for line in content.split_terminator('\n').take(LINES) {
            let n = bytes + line.len() + usize::from(take > 0);
            if n > BYTES {
                break;
            }
            bytes = n;
            take += 1;
        }
        let prefix = &content[..bytes];
        let first = take == 0;
        let reason = if take == LINES || take == total_lines {
            "lines"
        } else {
            "bytes"
        };
        result["details"] = object! {truncation:object!{content:prefix,truncated:true,truncatedBy:reason,totalLines:total_lines,totalBytes:total_bytes,outputLines:take,outputBytes:bytes,lastLinePartial:false,firstLineExceedsLimit:first,maxLines:LINES,maxBytes:BYTES}};
        let line = start_line + 1.0;
        if first {
            // Pi's oversized-line diagnostic indexes the original array with the raw offset.
            if start_line.fract() != 0.0 {
                return Err(r#"The "string" argument must be of type string or an instance of Buffer or ArrayBuffer. Received undefined"#.into());
            }
            format!(
                "[Line {line} is {}, exceeds {} limit. Use bash: sed -n '{line}p' {path} | head -c {BYTES}]",
                size(content.find('\n').unwrap_or(total_bytes)),
                size(BYTES)
            )
        } else {
            let extra = if reason == "bytes" {
                format!(" ({} limit)", size(BYTES))
            } else {
                String::new()
            };
            format!(
                "{prefix}\n\n[Showing lines {line}-{} of {file_lines}{extra}. Use offset={} to continue.]",
                start_line + take as f64,
                line + take as f64
            )
        }
    } else if end_line < total {
        format!(
            "{content}\n\n[{} more lines in file. Use offset={} to continue.]",
            total - end_line,
            end_line + 1.0
        )
    } else {
        content.to_owned()
    };
    result["content"] = json::array![object! {"type":"text",text:output.as_str()}];
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numeric_read_bounds_match_pi_slice_and_continuation() {
        let input = "a\nb\nc\nd\ne";
        for (offset, limit, expected) in [
            (
                1.5,
                2.0,
                "a\nb\n\n[2.5 more lines in file. Use offset=3.5 to continue.]",
            ),
            (
                2.0,
                -2.0,
                "b\nc\nd\n\n[6 more lines in file. Use offset=0 to continue.]",
            ),
        ] {
            let result = text(input, "doc", offset, Some(limit)).unwrap();
            assert_eq!(result["content"][0]["text"], expected);
        }
    }
    #[test]
    fn upstream_line_truncation_and_offsets() {
        let lines = (1..=2500)
            .map(|n| format!("Line {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        let result = text(&lines, "large.txt", 1.0, None).unwrap();
        let out = result["content"][0]["text"].as_str().unwrap();
        assert!(out.ends_with(
            "Line 2000\n\n[Showing lines 1-2000 of 2500. Use offset=2001 to continue.]"
        ));
        assert_eq!(result["details"]["truncation"]["outputLines"], 2000);
        assert_eq!(result["details"]["truncation"]["truncatedBy"], "lines");
        assert_eq!(result["details"]["truncation"]["totalLines"], 2500);
        let slice = text(&lines, "large.txt", 41.0, Some(20.0)).unwrap();
        let out = slice["content"][0]["text"].as_str().unwrap();
        assert!(out.starts_with("Line 41\n"));
        assert!(out.ends_with("Line 60\n\n[2440 more lines in file. Use offset=61 to continue.]"));
        assert_eq!(
            text("a\nb\nc", "short", 100.0, None)
                .unwrap_err()
                .to_string(),
            "Offset 100 is beyond end of file (3 lines total)"
        );
    }

    #[test]
    fn byte_boundary_preserves_whole_utf8_lines_and_flags_oversized_first_line() {
        let first = "é".repeat(25600);
        let src = format!("{first}\nb");
        let result = text(&src, "doc.txt", 1.0, None).unwrap();
        assert_eq!(result["details"]["truncation"]["outputBytes"], 51200);
        assert!(
            result["content"][0]["text"]
                .as_str()
                .unwrap()
                .ends_with("[Showing lines 1-1 of 2 (50.0KB limit). Use offset=2 to continue.]")
        );
        let long = text(&format!("{first}x"), "doc.txt", 1.0, None).unwrap();
        assert_eq!(long["details"]["truncation"]["firstLineExceedsLimit"], true);
        assert_eq!(long["details"]["truncation"]["outputLines"], 0);
        let fractional = text(&format!("skip\n{first}x"), "doc.txt", 2.5, None).unwrap_err();
        assert_eq!(
            fractional.to_string(),
            r#"The "string" argument must be of type string or an instance of Buffer or ArrayBuffer. Received undefined"#
        );
        let exact_with_newline = text(&format!("{first}\n"), "doc.txt", 1.0, None).unwrap();
        let truncated = &exact_with_newline["details"]["truncation"];
        assert_eq!(truncated["totalBytes"], 51201);
        assert_eq!(truncated["totalLines"], 1);
        assert_eq!(truncated["outputBytes"], 51200);
        assert!(
            text(&format!("{first}\n"), "doc.txt", 2.0, None).unwrap()["content"][0]["text"]
                .is_empty()
        );
        assert_eq!(
            text("a\n", "doc.txt", 1.0, None).unwrap()["content"][0]["text"],
            "a\n"
        );
    }

    /// `read` is called after the permission check approved `link`. If `link` now points at a
    /// credential file (swapped in between), the opened file must still be refused.
    #[cfg(unix)]
    #[test]
    fn read_refuses_a_path_swapped_to_a_credential_file_after_approval() {
        let root = std::env::temp_dir().join(format!("typo-read-swap-{}-{}", std::process::id(), crate::session::millis()));
        let agent = root.join("agent");
        fs::create_dir_all(&agent).unwrap();
        fs::write(agent.join("auth.json"), "SYNTH_TOKEN_123\n").unwrap();
        fs::write(root.join("notes.txt"), "plain\n").unwrap();
        std::os::unix::fs::symlink(root.join("notes.txt"), root.join("link")).unwrap();
        let cancel = Cancellation::default();
        let args = object! {path:"link"};
        assert!(read_in(&root, &args, &Value::Null, false, &cancel, Some(&agent)).is_ok());
        fs::remove_file(root.join("link")).unwrap();
        std::os::unix::fs::symlink(agent.join("auth.json"), root.join("link")).unwrap();
        let error = read_in(&root, &args, &Value::Null, false, &cancel, Some(&agent)).unwrap_err().to_string();
        assert!(error.contains("credential"), "{error}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_file_too_large_to_read_is_refused() {
        let path = std::env::temp_dir().join(format!("typo-read-large-{}-{}", std::process::id(), crate::session::millis()));
        // Sparse: takes no room on disk.
        fs::File::create(&path).unwrap().set_len(crate::edit::MAX_BYTES + 1).unwrap();
        let args = object! {path:path.to_str().unwrap(), limit:1};
        let result = read_in(&std::env::temp_dir(), &args, &Value::Null, false, &Cancellation::default(), None);
        fs::remove_file(path).unwrap();
        let error = result.unwrap_err().to_string();
        assert!(error.contains("larger than 100 MiB") && error.contains("bash"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn read_refuses_pipes_and_endless_devices_instead_of_hanging() {
        let root = std::env::temp_dir().join(format!("typo-read-fifo-{}-{}", std::process::id(), crate::session::millis()));
        fs::create_dir_all(&root).unwrap();
        assert!(std::process::Command::new("mkfifo").arg(root.join("pipe")).status().unwrap().success());
        for name in ["pipe", "/dev/zero"] {
            let (send, receive) = std::sync::mpsc::channel();
            let cwd = root.clone();
            std::thread::spawn(move || {
                let args = object! {path:name};
                let result = read_in(&cwd, &args, &Value::Null, false, &Cancellation::default(), None);
                let _ = send.send(result.map(|_| ()).map_err(|error| error.to_string()));
            });
            let result = receive.recv_timeout(std::time::Duration::from_secs(5)).expect(name);
            assert!(result.unwrap_err().contains("not a regular file"), "{name}");
        }
        let empty = read_in(&root, &object! {path:"/dev/null"}, &Value::Null, false, &Cancellation::default(), None).unwrap();
        assert_eq!(empty["content"][0]["text"], "");
        let _ = fs::remove_dir_all(&root);
    }
}
