//! Freepi background-job tools (`bg_output`, `bg_list`, `bg_stop`) and the
//! `/jobs` slash command, mirroring `packages/cli/src/bg-shell.ts`.
//!
//! This is an adapter over the shared [`crate::background_shells`] manager —
//! it does not spawn, buffer, or reap processes itself. Typo retains output as
//! a bounded *line* ring (`ShellSnapshot::output_lines` / `total_lines`) rather
//! than the Freepi CLI's byte ring, so byte-oriented fields are computed
//! against the retained buffer and evicted history is reported in lines
//! (`droppedLines`) instead of bytes. `ShellSnapshot` also does not expose pid,
//! signal, or wall-clock timestamps, so those Freepi fields are omitted.

use crate::{
    Error,
    background_shells::{self, ShellSnapshot, ShellStatus},
};
use json::{JsonValue as Value, object};
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::Duration,
};

/// Read buffered stdout/stderr and status for one background job.
pub(crate) const BG_OUTPUT_TOOL_NAME: &str = "bg_output";
/// List all background jobs in this session.
pub(crate) const BG_LIST_TOOL_NAME: &str = "bg_list";
/// Terminate a running background job and its process group.
pub(crate) const BG_STOP_TOOL_NAME: &str = "bg_stop";

/// Freepi `DEFAULT_BG_MAX_OUTPUT_RETURN_BYTES` — per-call return cap.
const MAX_OUTPUT_RETURN_BYTES: usize = 32 * 1024;
/// Freepi `BG_OUTPUT_PARAMS` `tail_lines` maximum.
const MAX_TAIL_LINES: usize = 500;
/// Lines shown by `/jobs output <id>` (Freepi uses `tailLines: 30`).
const COMMAND_TAIL_LINES: usize = 30;

/// Incremental `bg_output` read cursors keyed by job id: each value is
/// `(all-time lines delivered, bytes consumed into the next line)`, measured
/// against `ShellSnapshot::total_lines`, which is monotonic — so the cursor
/// stays correct while the line ring appends and evicts. If the cursor's line
/// was itself evicted, the next read clamps to the retained start and reports
/// `truncatedBefore`.
static READ_CURSORS: LazyLock<Mutex<HashMap<String, (usize, usize)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// OpenAI function-calling definitions for the Freepi background-job tools.
pub(crate) fn definitions() -> Vec<Value> {
    vec![
        object! {
            type: "function",
            function: {
                name: BG_OUTPUT_TOOL_NAME,
                description: "Read buffered stdout/stderr and status for a background shell job started with bash (background: true). By default returns unread output since the last check; pass offset: 0 or tail_lines to inspect earlier output.",
                parameters: {
                    type: "object",
                    properties: {
                        job_id: { type: "string", description: "Background job id returned by bash (for example \"sh-1\")." },
                        offset: { type: "number", description: "Byte offset to read from within the retained buffer. Omit to read unread output since the last check; pass 0 to read from the start of retained output." },
                        tail_lines: { type: "integer", minimum: 1, maximum: 500, description: "Return only the last N lines currently in the buffer (ignores offset)." }
                    },
                    required: ["job_id"]
                }
            }
        },
        object! {
            type: "function",
            function: {
                name: BG_STOP_TOOL_NAME,
                description: "Terminate a running background shell job (and its child process group).",
                parameters: {
                    type: "object",
                    properties: {
                        job_id: { type: "string", description: "Background job id to terminate (for example \"sh-1\")." }
                    },
                    required: ["job_id"]
                }
            }
        },
        object! {
            type: "function",
            function: {
                name: BG_LIST_TOOL_NAME,
                description: "List all background shell jobs in this session with their job_id, status, duration, and command.",
                parameters: { type: "object", properties: {} }
            }
        },
    ]
}

/// Dispatch a Freepi background-job tool call. User-facing failures come back
/// as `Ok` results with `isError: true` (matching the Freepi CLI, which returns
/// an `AgentToolResult` rather than throwing); an unrecognized `name` is a
/// wiring error and returns `Err`.
pub(crate) fn execute(
    name: &str,
    args: &Value,
    _cancel: &crate::provider::Cancellation,
) -> Result<Value, Error> {
    match name {
        BG_OUTPUT_TOOL_NAME => execute_output(args),
        BG_LIST_TOOL_NAME => execute_list(),
        BG_STOP_TOOL_NAME => execute_stop(args),
        other => Err(format!("Unknown Freepi background-job tool `{other}`.").into()),
    }
}

/// `/jobs [list | stop <id|all> | output|log <id> | clear]` — text for the TUI to print.
/// Only performs actions the user explicitly typed; registers no hooks.
pub(crate) fn command(arg: &str) -> Result<String, Error> {
    let mut parts = arg.trim().split_whitespace();
    let verb = parts.next().unwrap_or("").to_ascii_lowercase();
    let target = parts.next().unwrap_or("").to_owned();
    let mgr = background_shells::manager();

    match verb.as_str() {
        "" | "list" => Ok(format_jobs_list(&mgr.list())),
        "stop" => {
            if target.is_empty() {
                return Err("Usage: /jobs stop <job_id|all>".into());
            }
            if target.eq_ignore_ascii_case("all") {
                let running: Vec<String> = mgr
                    .list()
                    .into_iter()
                    .filter(|s| s.status.is_running())
                    .map(|s| s.id)
                    .collect();
                if running.is_empty() {
                    return Ok("No running background jobs.".into());
                }
                let count = running.len();
                for id in &running {
                    let _ = mgr.stop(id);
                }
                let plural = if count == 1 { "" } else { "s" };
                return Ok(format!("Stopped {count} background job{plural}."));
            }
            let Some(snap) = mgr.get(&target) else {
                return Ok(format!("Unknown background job \"{target}\"."));
            };
            if !snap.status.is_running() {
                return Ok(format!(
                    "Job {} already {}.",
                    snap.id,
                    job_status_label(&snap.status)
                ));
            }
            mgr.stop(&target)?;
            Ok(format!("Stopped background job {target}."))
        }
        "output" | "log" => {
            if target.is_empty() {
                return Err("Usage: /jobs output <job_id>".into());
            }
            let Some(snap) = mgr.get(&target) else {
                return Ok(format!("Unknown background job \"{target}\"."));
            };
            let retained = retained_text(&snap);
            let (body, _) = tail_lines(&retained, COMMAND_TAIL_LINES);
            let body = if body.is_empty() {
                "(no output)"
            } else {
                body.as_str()
            };
            Ok(format!(
                "[{} · {}]\n{}",
                snap.id,
                job_status_label(&snap.status),
                body
            ))
        }
        // Freepi `/jobs clear`: drop finished entries from the in-memory
        // manager only — no signals, no file deletions, running jobs stay.
        "clear" => {
            let removed = mgr.clear_finished();
            if removed.is_empty() {
                return Ok("No finished jobs to clear.".into());
            }
            {
                let mut cursors = READ_CURSORS.lock().unwrap_or_else(|e| e.into_inner());
                for id in &removed {
                    cursors.remove(id);
                }
            }
            let count = removed.len();
            let plural = if count == 1 { "" } else { "s" };
            Ok(format!("Cleared {count} finished background job{plural}."))
        }
        _ => Err("Usage: /jobs [stop <id|all> | output <id> | clear]".into()),
    }
}

// ---------- tool handlers ----------

fn execute_list() -> Result<Value, Error> {
    let mgr = background_shells::manager();
    let items = mgr.list();
    let running = items.iter().filter(|s| s.status.is_running()).count();
    let jobs: Vec<Value> = items.iter().map(job_listing_json).collect();
    Ok(ok_result(
        format_jobs_list(&items),
        object! { jobs: jobs, runningCount: running },
    ))
}

fn execute_stop(args: &Value) -> Result<Value, Error> {
    let Some(job_id) = job_id_arg(args) else {
        return Ok(error_result(&format!(
            "{BG_STOP_TOOL_NAME} requires a non-empty `job_id`."
        )));
    };
    let mgr = background_shells::manager();
    let Some(before) = mgr.get(job_id) else {
        return Ok(error_result(&unknown_job_text(job_id)));
    };
    if !before.status.is_running() {
        let text = format!(
            "Job {} already {} ({}).",
            before.id,
            job_status_label(&before.status),
            format_elapsed(before.elapsed())
        );
        let mut details = job_details(&before);
        details["alreadyStopped"] = true.into();
        return Ok(ok_result(text, details));
    }

    let stopped = mgr.stop(job_id)?;
    let after = mgr.get(job_id);
    if !stopped {
        // The job finished between the get() and the stop().
        let snap = after.as_ref().unwrap_or(&before);
        let text = format!(
            "Job {} already {} ({}).",
            snap.id,
            job_status_label(&snap.status),
            format_elapsed(snap.elapsed())
        );
        let mut details = job_details(snap);
        details["alreadyStopped"] = true.into();
        return Ok(ok_result(text, details));
    }
    let snap = after.as_ref().unwrap_or(&before);
    let text = format!(
        "Stopped background job {} after {}.",
        snap.id,
        format_elapsed(snap.elapsed())
    );
    let mut details = job_details(snap);
    details["alreadyStopped"] = false.into();
    Ok(ok_result(text, details))
}

fn execute_output(args: &Value) -> Result<Value, Error> {
    let Some(job_id) = job_id_arg(args) else {
        return Ok(error_result(&format!(
            "{BG_OUTPUT_TOOL_NAME} requires a non-empty `job_id`."
        )));
    };
    let Some(snap) = background_shells::manager().get(job_id) else {
        return Ok(error_result(&unknown_job_text(job_id)));
    };
    let retained = retained_text(&snap);
    let buffered = retained.len();
    let dropped_lines = snap.total_lines.saturating_sub(snap.output_lines.len());
    let header = format!(
        "[{} · {} · {} · {} total]",
        snap.id,
        job_status_label(&snap.status),
        format_elapsed(snap.elapsed()),
        format_bytes(buffered)
    );
    let mut details = job_details(&snap);

    if args["tail_lines"].is_number() {
        let n = args["tail_lines"]
            .as_usize()
            .unwrap_or(1)
            .clamp(1, MAX_TAIL_LINES);
        let (tail, truncated_by_bytes) = tail_lines(&retained, n);
        let mut notes = Vec::new();
        if dropped_lines > 0 {
            notes.push(format!(
                "oldest {dropped_lines} line(s) evicted from ring buffer"
            ));
        }
        if truncated_by_bytes {
            notes.push(format!(
                "tail capped to {}",
                format_bytes(MAX_OUTPUT_RETURN_BYTES)
            ));
        }
        let body = if tail.is_empty() {
            "(no output)".to_owned()
        } else {
            tail
        };
        return Ok(ok_result(
            format!("{header}{}\n{body}", note_line(&notes)),
            details,
        ));
    }

    // Range mode: `offset` is a byte offset into the retained buffer; omitting
    // it reads unread output since the last incremental check of this job.
    let incremental = !args["offset"].is_number();
    let offsets = line_offsets(&snap.output_lines);
    let evicted = dropped_lines;
    let mut truncated_before = false;
    let start = if incremental {
        let cursors = READ_CURSORS.lock().unwrap_or_else(|e| e.into_inner());
        let (delivered, partial) = cursors.get(job_id).copied().unwrap_or((0, 0));
        if delivered < evicted {
            truncated_before = true;
            0
        } else {
            let retained_idx = (delivered - evicted).min(snap.output_lines.len());
            (offsets[retained_idx] + partial).min(buffered)
        }
    } else {
        args["offset"].as_f64().unwrap_or(0.0).max(0.0) as usize
    };
    let start = ceil_char_boundary(&retained, start.min(buffered));
    let end = floor_char_boundary(
        &retained,
        start.saturating_add(MAX_OUTPUT_RETURN_BYTES).min(buffered),
    );
    let next_offset = end;
    let has_more = next_offset < buffered;
    if incremental {
        let mut first_unread = evicted;
        let lines = &snap.output_lines;
        while first_unread - evicted < lines.len() {
            let idx = first_unread - evicted;
            if offsets[idx] + lines[idx].len() <= end {
                first_unread += 1;
            } else {
                break;
            }
        }
        let idx = first_unread - evicted;
        let into_next = end.saturating_sub(offsets[idx.min(lines.len())]);
        let mut cursors = READ_CURSORS.lock().unwrap_or_else(|e| e.into_inner());
        cursors.insert(job_id.to_owned(), (first_unread, into_next));
    }
    let mut notes = Vec::new();
    if truncated_before {
        notes.push(format!(
            "older output truncated ({dropped_lines} line(s) evicted; buffer holds last {})",
            format_bytes(buffered)
        ));
    }
    let empty_label = if incremental && snap.total_lines > 0 {
        "(no new output)"
    } else {
        "(no output)"
    };
    let body = if retained[start..end].is_empty() {
        empty_label.to_owned()
    } else {
        retained[start..end].to_owned()
    };
    let more_line = if has_more {
        format!("\n\n[more output available; pass offset={next_offset} to continue]")
    } else {
        String::new()
    };
    details["nextOffset"] = next_offset.into();
    details["hasMore"] = has_more.into();
    Ok(ok_result(
        format!("{header}{}\n{body}{more_line}", note_line(&notes)),
        details,
    ))
}

// ---------- formatting ----------

/// Freepi `formatJobsList`: one `id · status · elapsed · bytes · command` row
/// per job (Typo lists newest first; pid is not exposed by `ShellSnapshot`).
fn format_jobs_list(jobs: &[ShellSnapshot]) -> String {
    if jobs.is_empty() {
        return "No background jobs in this session.".to_owned();
    }
    jobs.iter()
        .map(|j| {
            let elapsed = format_elapsed(j.elapsed());
            let cmd_preview: String = j.command.split_whitespace().collect::<Vec<_>>().join(" ");
            let short_cmd = if cmd_preview.chars().count() > 80 {
                let mut s: String = cmd_preview.chars().take(79).collect();
                s.push('…');
                s
            } else {
                cmd_preview
            };
            format!(
                "{} · {} · {} · {} · {}",
                j.id,
                job_status_label(&j.status),
                elapsed,
                format_bytes(retained_text(j).len()),
                short_cmd
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Freepi `formatBytes`.
fn format_bytes(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// Freepi `formatDuration` over a [`Duration`].
fn format_elapsed(elapsed: Duration) -> String {
    let secs = elapsed.as_secs_f64();
    if secs < 60.0 {
        if secs < 10.0 {
            format!("{secs:.1}s")
        } else {
            format!("{}s", secs.floor() as u64)
        }
    } else {
        format!(
            "{}m {}s",
            (secs / 60.0).floor() as u64,
            (secs % 60.0).floor() as u64
        )
    }
}

/// Freepi `formatJobStatus` (`running` / `stopped` / `exited (code N)`).
/// Typo additionally has `Failed`, which has no Freepi analogue.
fn job_status_label(status: &ShellStatus) -> String {
    match status {
        ShellStatus::Running => "running".to_owned(),
        ShellStatus::Stopped => "stopped".to_owned(),
        ShellStatus::Exited(code) => format!("exited (code {code})"),
        ShellStatus::Failed(err) => format!("failed ({err})"),
    }
}

/// Map [`ShellStatus`] onto the Freepi `BgJobStatus` union for `details`.
/// `Failed` reports as `exited` with the wait error surfaced via `error`,
/// matching how the Freepi snapshot reports spawn/close errors.
fn status_name(status: &ShellStatus) -> &'static str {
    match status {
        ShellStatus::Running => "running",
        ShellStatus::Stopped => "stopped",
        ShellStatus::Exited(_) | ShellStatus::Failed(_) => "exited",
    }
}

fn note_line(notes: &[String]) -> String {
    if notes.is_empty() {
        String::new()
    } else {
        format!("\n[{}]", notes.join("; "))
    }
}

// ---------- buffer model ----------

/// The retained output as a single buffer; `bg_output` byte offsets address
/// this text. Lines evicted from the 2000-line ring are unrecoverable.
fn retained_text(snap: &ShellSnapshot) -> String {
    snap.output_lines.join("\n")
}

/// Byte offset of each retained line's start within `retained_text`, plus a
/// trailing sentinel (`len + 1` when non-empty so `offsets[n]` is always valid).
fn line_offsets(lines: &[String]) -> Vec<usize> {
    let mut offsets = Vec::with_capacity(lines.len() + 1);
    let mut pos = 0usize;
    for line in lines {
        offsets.push(pos);
        pos += line.len() + 1;
    }
    offsets.push(pos);
    offsets
}

/// Last `n` lines of `text`, first capped to `MAX_OUTPUT_RETURN_BYTES` from the
/// end without splitting a UTF-8 sequence (Freepi `tailLines` order: cap bytes,
/// then take the last n lines). Returns `(text, truncated_by_bytes)`.
fn tail_lines(text: &str, n: usize) -> (String, bool) {
    let capped_start = ceil_char_boundary(text, text.len().saturating_sub(MAX_OUTPUT_RETURN_BYTES));
    let capped = &text[capped_start..];
    let lines: Vec<&str> = capped.split('\n').collect();
    let take = n.max(1).min(lines.len());
    (lines[lines.len() - take..].join("\n"), capped_start > 0)
}

fn floor_char_boundary(text: &str, idx: usize) -> usize {
    let mut i = idx.min(text.len());
    while i > 0 && !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn ceil_char_boundary(text: &str, idx: usize) -> usize {
    let mut i = idx.min(text.len());
    while i < text.len() && !text.is_char_boundary(i) {
        i += 1;
    }
    i
}

// ---------- result helpers ----------

fn job_id_arg(args: &Value) -> Option<&str> {
    args["job_id"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn unknown_job_text(job_id: &str) -> String {
    format!("Unknown background job \"{job_id}\". Call {BG_LIST_TOOL_NAME} to list jobs.")
}

fn error_result(text: &str) -> Value {
    object! {
        isError: true,
        content: [{ "type": "text", text: text }]
    }
}

fn ok_result(text: String, details: Value) -> Value {
    object! {
        isError: false,
        content: [{ "type": "text", text: text.as_str() }],
        details: details
    }
}

/// `details` payload shared by `bg_output` and `bg_stop`, keyed like the
/// Freepi tool results (`jobId`, `status`, `exitCode`, …). `droppedBytes` is
/// `0` when nothing was evicted and `null` when the byte count is unknowable;
/// `droppedLines` is always exact.
fn job_details(snap: &ShellSnapshot) -> Value {
    let mut details = object! { jobId: snap.id.as_str() };
    put_status_fields(&mut details, snap);
    put_buffer_fields(&mut details, snap);
    details
}

/// One entry of the `bg_list` `details.jobs` array, keyed like the Freepi
/// `BgJobSnapshot` (`id`, `command`, `cwd`, … rather than `jobId`).
fn job_listing_json(snap: &ShellSnapshot) -> Value {
    let cwd = snap.cwd.display().to_string();
    let mut job = object! {
        id: snap.id.as_str(),
        command: snap.command.as_str(),
        cwd: cwd.as_str(),
    };
    put_status_fields(&mut job, snap);
    put_buffer_fields(&mut job, snap);
    job
}

fn put_status_fields(obj: &mut Value, snap: &ShellSnapshot) {
    obj["status"] = status_name(&snap.status).into();
    obj["exitCode"] = match &snap.status {
        ShellStatus::Exited(code) => (*code).into(),
        _ => Value::Null,
    };
    if let ShellStatus::Failed(reason) = &snap.status {
        obj["error"] = reason.as_str().into();
    }
}

fn put_buffer_fields(obj: &mut Value, snap: &ShellSnapshot) {
    let buffered = retained_text(snap).len();
    let dropped_lines = snap.total_lines.saturating_sub(snap.output_lines.len());
    obj["totalBytes"] = buffered.into();
    obj["bufferedBytes"] = buffered.into();
    obj["droppedLines"] = dropped_lines.into();
    obj["droppedBytes"] = if dropped_lines == 0 {
        0.into()
    } else {
        Value::Null
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Cancellation;
    use std::time::Instant;

    // These tests use the same process-wide job registry. Clearing finished
    // entries must not race another test inspecting the results of its shell.
    static JOBS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn text_of(result: &Value) -> &str {
        result["content"][0]["text"].as_str().unwrap_or("")
    }

    fn spawn(command: &str) -> ShellSnapshot {
        let settings = crate::shell::test_settings(std::env::temp_dir(), None, None, vec![]);
        background_shells::manager()
            .spawn(false, &settings, command, None)
            .expect("spawn background shell")
    }

    fn wait_for_exit(id: &str) -> ShellSnapshot {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let snap = background_shells::manager()
                .get(id)
                .expect("spawned job must exist");
            if !snap.status.is_running() || Instant::now() >= deadline {
                return snap;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    #[cfg(unix)]
    fn background_shell_result_can_be_passed_to_bg_output() {
        let _jobs = JOBS.lock().unwrap_or_else(|e| e.into_inner());
        let settings = crate::shell::test_settings(std::env::temp_dir(), None, None, vec![]);
        let cancel = Cancellation::default();
        let result = crate::tools::execute(
            "bash",
            object! {command:"printf 'ready\\n'", background:true},
            &cancel,
            &object! {provider: crate::freepi::PROVIDER_ID},
            true,
            &settings,
        )
        .unwrap();
        let id = result["details"]["shellId"].as_str().unwrap();
        let job = wait_for_exit(id);
        assert_eq!(job.status, ShellStatus::Exited(0));
        assert_eq!(result["details"]["jobId"], id);
        assert_eq!(result["structuredContent"]["job_id"], id);
        let output = execute(BG_OUTPUT_TOOL_NAME, &result["structuredContent"], &cancel).unwrap();
        assert!(text_of(&output).contains("ready"));
    }

    #[test]
    fn definitions_match_freepi_tool_schemas() {
        let defs = definitions();
        let mut names: Vec<&str> = defs
            .iter()
            .filter_map(|d| d["function"]["name"].as_str())
            .collect();
        names.sort_unstable();
        assert_eq!(names, ["bg_list", "bg_output", "bg_stop"]);
        for def in &defs {
            assert_eq!(def["type"].as_str(), Some("function"));
            assert_eq!(
                def["function"]["parameters"]["type"].as_str(),
                Some("object")
            );
        }
        fn params_of<'a>(defs: &'a [Value], name: &str) -> &'a Value {
            &defs
                .iter()
                .find(|d| d["function"]["name"] == name)
                .unwrap_or_else(|| panic!("missing {name} definition"))["function"]["parameters"]
        }
        let out = params_of(&defs, BG_OUTPUT_TOOL_NAME);
        assert!(
            out["required"]
                .members()
                .any(|m| m.as_str() == Some("job_id"))
        );
        assert_eq!(out["properties"]["offset"]["type"].as_str(), Some("number"));
        assert_eq!(
            out["properties"]["tail_lines"]["type"].as_str(),
            Some("integer")
        );
        let stop = params_of(&defs, BG_STOP_TOOL_NAME);
        assert!(
            stop["required"]
                .members()
                .any(|m| m.as_str() == Some("job_id"))
        );
        let list = params_of(&defs, BG_LIST_TOOL_NAME);
        assert!(list["required"].members().next().is_none());
        assert!(list["properties"].entries().next().is_none());
    }

    #[test]
    fn execute_maps_tool_names_and_flags_unknown_jobs() {
        let cancel = Cancellation::default();
        // bg_list dispatches and succeeds without arguments.
        let listed = execute(BG_LIST_TOOL_NAME, &object! {}, &cancel).unwrap();
        assert_eq!(listed["isError"].as_bool(), Some(false));
        assert!(!text_of(&listed).is_empty());
        // Unknown job ids are in-band `isError` results naming bg_list.
        for (tool, args) in [
            (BG_OUTPUT_TOOL_NAME, object! { job_id: "sh-999999" }),
            (
                BG_OUTPUT_TOOL_NAME,
                object! { job_id: "sh-999999", tail_lines: 5 },
            ),
            (BG_STOP_TOOL_NAME, object! { job_id: "sh-999999" }),
        ] {
            let res = execute(tool, &args, &cancel).unwrap();
            assert_eq!(res["isError"].as_bool(), Some(true), "{tool} {args}");
            let text = text_of(&res);
            assert!(
                text.contains("Unknown background job \"sh-999999\""),
                "{text}"
            );
            assert!(text.contains(BG_LIST_TOOL_NAME), "{text}");
        }
        // Missing job_id is also an in-band error.
        let res = execute(BG_OUTPUT_TOOL_NAME, &object! {}, &cancel).unwrap();
        assert_eq!(res["isError"].as_bool(), Some(true));
        // Unknown tool names are wiring errors, not job errors.
        assert!(execute("bg_nope", &object! {}, &cancel).is_err());
    }

    #[test]
    fn non_latin_output_and_tail_lines_round_trip() {
        let _jobs = JOBS.lock().unwrap_or_else(|e| e.into_inner());
        let snap = spawn("printf 'café 世界 🚀\\nsecond line\\nthird line\\n'");
        let final_snap = wait_for_exit(&snap.id);
        assert_eq!(final_snap.status, ShellStatus::Exited(0));
        let cancel = Cancellation::default();

        // tail_lines mode returns only the last N lines.
        let res = execute(
            BG_OUTPUT_TOOL_NAME,
            &object! { job_id: snap.id.as_str(), tail_lines: 2 },
            &cancel,
        )
        .unwrap();
        assert_eq!(res["isError"].as_bool(), Some(false));
        let text = text_of(&res).to_owned();
        assert!(text.contains("[sh-"), "{text}");
        assert!(text.contains("exited (code 0)"), "{text}");
        assert!(text.contains("second line"), "{text}");
        assert!(text.contains("third line"), "{text}");
        assert!(!text.contains("café"), "{text}");
        assert_eq!(res["details"]["jobId"].as_str(), Some(snap.id.as_str()));
        assert_eq!(res["details"]["status"].as_str(), Some("exited"));
        assert_eq!(res["details"]["exitCode"].as_i64(), Some(0));

        // Offset 0 reads the whole retained buffer: non-Latin UTF-8 survives.
        let res = execute(
            BG_OUTPUT_TOOL_NAME,
            &object! { job_id: snap.id.as_str(), offset: 0 },
            &cancel,
        )
        .unwrap();
        let text = text_of(&res);
        assert!(text.contains("café 世界 🚀"), "{text}");

        // Incremental reads deliver everything once, then "(no new output)".
        let res = execute(
            BG_OUTPUT_TOOL_NAME,
            &object! { job_id: snap.id.as_str() },
            &cancel,
        )
        .unwrap();
        assert!(text_of(&res).contains("café 世界 🚀"));
        let res = execute(
            BG_OUTPUT_TOOL_NAME,
            &object! { job_id: snap.id.as_str() },
            &cancel,
        )
        .unwrap();
        assert!(
            text_of(&res).contains("(no new output)"),
            "{}",
            text_of(&res)
        );
        assert_eq!(res["details"]["hasMore"].as_bool(), Some(false));
    }

    #[test]
    fn stop_terminates_a_running_job_and_reports_already_stopped() {
        let _jobs = JOBS.lock().unwrap_or_else(|e| e.into_inner());
        let snap = spawn("sleep 60");
        let cancel = Cancellation::default();
        let res = execute(
            BG_STOP_TOOL_NAME,
            &object! { job_id: snap.id.as_str() },
            &cancel,
        )
        .unwrap();
        assert_eq!(res["isError"].as_bool(), Some(false));
        let text = text_of(&res);
        assert!(
            text.contains(&format!("Stopped background job {}", snap.id)),
            "{text}"
        );
        assert_eq!(res["details"]["status"].as_str(), Some("stopped"));
        assert_eq!(res["details"]["alreadyStopped"].as_bool(), Some(false));

        let res = execute(
            BG_STOP_TOOL_NAME,
            &object! { job_id: snap.id.as_str() },
            &cancel,
        )
        .unwrap();
        assert!(
            text_of(&res).contains("already stopped"),
            "{}",
            text_of(&res)
        );
        assert_eq!(res["details"]["alreadyStopped"].as_bool(), Some(true));
    }

    #[test]
    fn command_lists_jobs_and_reports_unknown_ids() {
        let _jobs = JOBS.lock().unwrap_or_else(|e| e.into_inner());
        let snap = spawn("printf 'jöbs-märker-デニソン-42\\n'");
        wait_for_exit(&snap.id);

        let out = command("").unwrap();
        assert!(out.contains(&snap.id), "{out}");
        assert!(out.contains("jöbs-märker-デニソン-42"), "{out}");
        assert!(out.contains("exited (code 0)"), "{out}");

        let out = command(&format!("output {}", snap.id)).unwrap();
        assert!(out.contains(&snap.id), "{out}");
        assert!(out.contains("jöbs-märker-デニソン-42"), "{out}");

        assert!(
            command("stop sh-999999")
                .unwrap()
                .contains("Unknown background job")
        );
        assert!(command("output").is_err());
        assert!(command("bogus").is_err());
        assert!(format_jobs_list(&[]).contains("No background jobs"));
    }

    #[test]
    fn clear_removes_finished_jobs_and_spares_running_ones() {
        let _jobs = JOBS.lock().unwrap_or_else(|e| e.into_inner());
        let done = spawn("printf 'parity-clear-check\\n'");
        let done = wait_for_exit(&done.id);
        assert_eq!(done.status, ShellStatus::Exited(0));
        let running = spawn("sleep 60");

        // /jobs clear drops finished entries but never touches running ones.
        let out = command("clear").unwrap();
        assert!(out.starts_with("Cleared "), "{out}");
        assert!(out.contains("finished background job"), "{out}");
        let mgr = background_shells::manager();
        assert!(mgr.get(&done.id).is_none(), "finished job must be cleared");
        let still = mgr
            .get(&running.id)
            .expect("running job must survive /jobs clear");
        assert!(still.status.is_running());

        // Once stopped the same job becomes clearable too.
        assert!(
            command(&format!("stop {}", running.id))
                .unwrap()
                .contains("Stopped")
        );
        let out = command("clear").unwrap();
        assert!(out.contains("finished background job"), "{out}");
        assert!(mgr.get(&running.id).is_none());
    }

    #[test]
    fn utf8_boundaries_never_split_multibyte() {
        let s = "aé世"; // 1 + 2 + 3 bytes
        assert_eq!(ceil_char_boundary(s, 2), 3);
        assert_eq!(ceil_char_boundary(s, 4), 6);
        assert_eq!(floor_char_boundary(s, 2), 1);
        assert_eq!(floor_char_boundary(s, 4), 3);
        assert_eq!(floor_char_boundary(s, s.len()), s.len());
    }
}
