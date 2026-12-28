use json::JsonValue as Value;
use std::sync::{
    OnceLock,
    atomic::{AtomicU8, Ordering},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Compact,
    Full,
    Hidden,
}

impl Mode {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "compact" => Some(Self::Compact),
            "full" => Some(Self::Full),
            "hidden" => Some(Self::Hidden),
            _ => None,
        }
    }

    pub(crate) fn from_saved(value: &str) -> Self {
        Self::parse(value).unwrap_or(Self::Full)
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Full => "full",
            Self::Hidden => "hidden",
        }
    }

    fn as_byte(self) -> u8 {
        match self {
            Self::Compact => 0,
            Self::Full => 1,
            Self::Hidden => 2,
        }
    }

    fn from_byte(value: u8) -> Self {
        match value {
            0 => Self::Compact,
            2 => Self::Hidden,
            _ => Self::Full,
        }
    }
}

const USAGE: &str = "Usage: /tools [compact|full|hidden]";
const MAX_MODE_FILE_BYTES: u64 = 32;
static MODE: OnceLock<AtomicU8> = OnceLock::new();

fn open_mode_file(path: &std::path::Path) -> Result<std::fs::File, crate::Error> {
    #[cfg(unix)]
    {
        use rustix::fs::{Mode, OFlags, open};
        Ok(std::fs::File::from(open(
            path,
            OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
            Mode::empty(),
        )?))
    }
    #[cfg(not(unix))]
    {
        Ok(std::fs::File::open(path)?)
    }
}

fn mode_path() -> Result<std::path::PathBuf, crate::Error> {
    Ok(crate::resources::agent_dir()?.join("tools-mode"))
}

fn read_saved_mode(path: &std::path::Path) -> Mode {
    use std::io::Read;
    let path_metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Mode::Compact,
        Err(_) => return Mode::Full,
    };
    if !path_metadata.file_type().is_file() || path_metadata.len() > MAX_MODE_FILE_BYTES {
        return Mode::Full;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if path_metadata.nlink() != 1 {
            return Mode::Full;
        }
    }
    let Ok(file) = open_mode_file(path) else {
        return Mode::Full;
    };
    let Ok(opened_metadata) = file.metadata() else {
        return Mode::Full;
    };
    if !opened_metadata.is_file()
        || opened_metadata.len() > MAX_MODE_FILE_BYTES
        || !crate::permissions::same_open_file(&file, path)
    {
        return Mode::Full;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if opened_metadata.nlink() != 1
            || opened_metadata.dev() != path_metadata.dev()
            || opened_metadata.ino() != path_metadata.ino()
        {
            return Mode::Full;
        }
    }
    let mut bytes = Vec::new();
    if file
        .take(MAX_MODE_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.len() as u64 > MAX_MODE_FILE_BYTES
    {
        return Mode::Full;
    }
    String::from_utf8(bytes).map_or(Mode::Full, |value| Mode::from_saved(&value))
}

fn cached_mode() -> &'static AtomicU8 {
    MODE.get_or_init(|| {
        let mode = mode_path().map_or(Mode::Full, |path| read_saved_mode(&path));
        AtomicU8::new(mode.as_byte())
    })
}

/// Resolve the persisted mode only for FreePi. Other providers keep Typo's current transcript.
pub(crate) fn mode(freepi: bool) -> Mode {
    if freepi {
        Mode::from_byte(cached_mode().load(Ordering::Acquire))
    } else {
        Mode::Full
    }
}

/// Read or update the persisted tool transcript mode.
pub(crate) fn command(arg: &str) -> Result<String, crate::Error> {
    let requested = arg.trim();
    if requested.is_empty() {
        return Ok(format!(
            "Tool output display mode: {} ({USAGE})",
            mode(true).as_str()
        ));
    }
    let Some(mode) = Mode::parse(requested) else {
        return Err(USAGE.into());
    };
    let path = mode_path()?;
    let dir = path
        .parent()
        .ok_or("Could not resolve the FreePi settings directory")?;
    std::fs::create_dir_all(dir)?;
    write_mode(&path, mode)?;
    cached_mode().store(mode.as_byte(), Ordering::Release);
    Ok(format!(
        "Tool output display mode set to: {}",
        mode.as_str()
    ))
}

fn write_mode(path: &std::path::Path, mode: Mode) -> Result<(), crate::Error> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => {
            if !metadata.file_type().is_file() || metadata.len() > MAX_MODE_FILE_BYTES {
                return Err("Tool mode settings path is not a small regular file".into());
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    #[cfg(unix)]
    if let Ok(metadata) = std::fs::symlink_metadata(path) {
        use std::os::unix::fs::MetadataExt;
        if metadata.nlink() != 1 {
            return Err("Tool mode settings path has multiple hard links".into());
        }
    }
    crate::sound::write_atomic(&path, format!("{}\n", mode.as_str()).as_bytes())?;
    Ok(())
}

/// Whether a call/result stays visible under the selected FreePi mode.
pub(crate) fn tool_visible(
    mode: Mode,
    freepi: bool,
    expanded: bool,
    is_error: bool,
    has_media_card: bool,
    has_action_link: bool,
) -> bool {
    !freepi || expanded || mode == Mode::Full || is_error || has_media_card || has_action_link
}

fn output_text(result: &Value) -> String {
    if let Some(text) = result["content"].as_str() {
        return text.to_owned();
    }
    result["content"]
        .members()
        .filter(|part| part["type"] == "text")
        .filter_map(|part| part["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

// Extension renderers know their own calls. Built-ins need the same context
// when a later toolResult is replayed, without retaining file bodies or media.
pub(crate) fn remember_saved_args(rendered: &mut Value, message: &Value) {
    if message["role"] != "assistant" {
        return;
    }
    for call in message["content"]
        .members()
        .filter(|part| part["type"] == "toolCall")
    {
        let Some(id) = call["id"].as_str() else {
            continue;
        };
        if rendered[id]["args"].is_object() {
            continue;
        }
        let fields: &[&str] = match call["name"].as_str() {
            Some("bash") => &["command"],
            Some("read" | "edit" | "write" | "ls") => &["path", "file_path"],
            Some("grep" | "find") => &["pattern", "path"],
            _ => continue,
        };
        for &field in fields {
            if let Some(value) = call["arguments"][field].as_str() {
                rendered[id]["args"][field] = value.chars().take(1024).collect::<String>().into();
            }
        }
    }
}

fn call_summary(name: &str, args: &Value) -> String {
    let value = match name {
        "bash" => args["command"].as_str(),
        "read" | "edit" | "write" | "ls" => args["path"].as_str().or(args["file_path"].as_str()),
        "grep" | "find" => args["pattern"].as_str(),
        "subagent" => args["task"].as_str().or(args["role"].as_str()),
        _ => None,
    }
    .unwrap_or("")
    .lines()
    .next()
    .unwrap_or("");
    let clean = crate::interactive::strip_ansi_and_controls(value, false);
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    if name == "grep" && !args["path"].as_str().unwrap_or("").is_empty() {
        format!(
            "{clean} in {}",
            crate::interactive::strip_ansi_and_controls(args["path"].as_str().unwrap_or(""), false)
        )
    } else {
        clean
    }
}

fn action_lines(name: &str, result: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    if name == "web_search"
        && let Some(url) = result["details"]["sponsored"]["url"]
            .as_str()
            .filter(|url| {
                url.starts_with("https://index.trygravity.com/")
                    || url.starts_with("https://api.freepi.ai/r/s/")
            })
            .filter(|url| !url.chars().any(|c| c.is_control() || c.is_whitespace()))
    {
        let title = crate::interactive::strip_ansi_and_controls(
            result["details"]["sponsored"]["title"]
                .as_str()
                .unwrap_or("Sponsored"),
            false,
        );
        lines.push(format!("Sponsored · {title} — {url}"));
    }
    if matches!(name, "create_website" | "free_pi_buy_credits") {
        lines.extend(
            output_text(result)
                .lines()
                .filter(|line| line.contains("https://") || line.contains("http://"))
                .take(3)
                .map(|line| crate::interactive::strip_ansi_and_controls(line, false)),
        );
    }
    lines.dedup();
    lines
}

pub(crate) fn has_action_link(name: &str, result: &Value) -> bool {
    !action_lines(name, result).is_empty()
}

fn cost_line(name: &str, result: &Value) -> Option<String> {
    let noun = match name {
        "web_search" => "searches",
        "docs_lookup" => "docs lookups",
        _ => return None,
    };
    if result["details"]["ok"] != true {
        return None;
    }
    let usd = result["details"]["cost_usd"]
        .as_f64()
        .or_else(|| result["details"]["cost_usd"].as_str()?.parse::<f64>().ok())?;
    if !usd.is_finite() || usd <= 0.0 {
        return None;
    }
    let credits = crate::freepi::credits::usd_to_credits(usd);
    (credits > 0).then(|| {
        format!(
            "Used {} credits for {noun}",
            crate::freepi::credits::format_number(credits)
        )
    })
}

/// One concise completion row. Errors retain their first useful output line.
pub(crate) fn compact_result(
    name: &str,
    args: &Value,
    result: &Value,
    is_error: bool,
    width: usize,
) -> String {
    let verb = match name {
        "bash" => "Ran",
        "read" => "Read",
        "edit" => "Edited",
        "write" => "Wrote",
        "ls" => "Listed",
        "grep" => "Searched",
        "find" => "Found",
        _ => "Ran",
    };
    let summary = call_summary(name, args);
    let output = output_text(result);
    let first_output = output
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("Command exited"))
        .unwrap_or("");
    let body = if is_error {
        if first_output.is_empty() {
            "failed".to_owned()
        } else {
            crate::interactive::strip_ansi_and_controls(first_output, false)
        }
    } else {
        let count = output.lines().filter(|line| !line.is_empty()).count();
        if let Some(code) = result["details"]["exitCode"]
            .as_i64()
            .filter(|code| *code != 0)
        {
            format!("exit {code}")
        } else if count == 0 {
            "done".to_owned()
        } else if count == 1 {
            "1 line".to_owned()
        } else {
            format!("{count} lines")
        }
    };
    // The same mark as every other view of a denied call.
    if is_error && output.starts_with("The user denied this ") {
        let verb = match name { "write" => "Write", "edit" => "Edit", "bash" => "Bash", "read" => "Read", other => other };
        let room = width.saturating_sub(11).max(1);
        let raw = crate::session_picker::clipped_ellipsis(&format!("✗ {verb} {summary}"), room);
        return format!("{raw} · denied");
    }
    let glyph = if is_error { "✗" } else { "✓" };
    let raw = if summary.is_empty() {
        format!("{glyph} {verb} {name} · {body}")
    } else {
        format!("{glyph} {verb} {summary} · {body}")
    };
    let mut lines = vec![crate::session_picker::clipped_ellipsis(&raw, width.max(1))];
    lines.extend(action_lines(name, result));
    if let Some(cost) = cost_line(name, result) {
        lines.push(cost);
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_replay_keeps_the_file_path_without_copying_write_contents() {
        let mut rendered = Value::Null;
        let call = json::object! {
            role:"assistant", content:[{type:"toolCall", id:"write-1",
                name:"write", arguments:{path:"README.md",content:include_str!("../../README.md")}}]
        };
        remember_saved_args(&mut rendered, &call);
        let args = &rendered["write-1"]["args"];
        assert_eq!(call_summary("write", args), "README.md");
        assert!(!args.has_key("content"));
    }

    #[test]
    fn tool_modes_are_validated_and_unknown_saved_values_show_full_output() {
        assert_eq!(Mode::parse("compact"), Some(Mode::Compact));
        assert_eq!(Mode::parse("full"), Some(Mode::Full));
        assert_eq!(Mode::parse("hidden"), Some(Mode::Hidden));
        assert_eq!(Mode::from_saved("broken-value"), Mode::Full);
    }

    #[test]
    fn compact_result_keeps_a_short_command_summary_and_the_first_failure_line() {
        let args = json::object! {command:"cargo check --locked"};
        let ok = json::object! {
            content:[{type:"text",text:"Checking typo\nFinished dev profile"}],
            details:{exitCode:0}
        };
        let failed = json::object! {
            content:[{type:"text",text:"error: could not compile typo\nsecondary detail"}],
            details:{exitCode:101}
        };
        let success = compact_result("bash", &args, &ok, false, 80);
        assert!(success.contains("cargo check --locked"), "{success}");
        assert!(success.contains("2 lines"), "{success}");
        assert!(!success.contains("Finished dev profile"), "{success}");
        let failure = compact_result("bash", &args, &failed, true, 80);
        assert!(
            failure.contains("error: could not compile typo"),
            "{failure}"
        );
        assert!(!failure.contains("secondary detail"), "{failure}");
        let denied = json::object! {content:[{type:"text",text:"The user denied this `write` call, so it did not run."}]};
        let denied = compact_result("write", &json::object! {path:"b.txt"}, &denied, true, 80);
        assert!(denied.starts_with("✗ Write ") && denied.ends_with(" · denied"), "{denied}");
    }

    #[test]
    fn hidden_mode_still_draws_failures_and_media_cards() {
        assert!(tool_visible(Mode::Hidden, true, false, true, false, false));
        assert!(tool_visible(Mode::Hidden, true, false, false, true, false));
        assert!(!tool_visible(
            Mode::Hidden,
            true,
            false,
            false,
            false,
            false
        ));
        assert!(tool_visible(Mode::Hidden, true, false, false, false, true));
        assert!(tool_visible(Mode::Hidden, true, true, false, false, false));
        // Other providers keep the existing full transcript.
        assert!(tool_visible(
            Mode::Hidden,
            false,
            false,
            false,
            false,
            false
        ));
    }

    #[test]
    fn compact_metered_and_actionable_tool_results_keep_costs_and_links() {
        let result = json::object! {
            content:[{type:"text",text:"Buy credits at https://freepi.ai/extra-credits"}],
            details:{ok:true,cost_usd:"0.15"}
        };
        assert!(has_action_link("free_pi_buy_credits", &result));
        let line = compact_result(
            "free_pi_buy_credits",
            &json::JsonValue::new_object(),
            &result,
            false,
            80,
        );
        assert!(line.contains("https://freepi.ai/extra-credits"), "{line}");

        let search = json::object! {
            content:[{type:"text",text:"Found pages"}],
            details:{ok:true,cost_usd:"0.15"}
        };
        let line = compact_result(
            "web_search",
            &json::JsonValue::new_object(),
            &search,
            false,
            80,
        );
        assert!(line.contains("2,000 credits"), "{line}");
    }

    #[test]
    fn mode_settings_read_and_write_only_small_regular_files() {
        use std::time::{SystemTime, UNIX_EPOCH};

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("typo-tool-view-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("tools-mode");
        assert_eq!(read_saved_mode(&path), Mode::Compact);
        write_mode(&path, Mode::Hidden).unwrap();
        assert_eq!(read_saved_mode(&path), Mode::Hidden);
        std::fs::write(&path, b"invalid-but-small\n").unwrap();
        assert_eq!(read_saved_mode(&path), Mode::Full);
        std::fs::write(&path, vec![b'x'; (MAX_MODE_FILE_BYTES + 1) as usize]).unwrap();
        assert_eq!(read_saved_mode(&path), Mode::Full);
        let _ = std::fs::remove_dir_all(dir);
    }
}
