use json::{JsonValue as Value, object};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::Read,
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const STATE_FILE: &str = "dream-state.json";
const MAX_SESSION_FILE_BYTES: u64 = 10 * 1024 * 1024;
const MAX_TOTAL_SESSION_READ_BYTES: u64 = 20 * 1024 * 1024;
const MAX_SESSION_FILES: usize = 4096;
const MAX_SESSIONS: usize = 10;
const MIN_MESSAGES: usize = 4;
const PER_SESSION_CAP: usize = 5_000;
const TOTAL_CAP: usize = 40_000;
const MIN_NUDGE_SESSIONS: usize = 5;
const AGED_NUDGE_SESSIONS: usize = 3;
const AGED_DAYS: u64 = 7;
const NUDGE_COOLDOWN: u64 = 48 * 60 * 60 * 1000;
const NUDGE_BACKOFF: u64 = 7 * 24 * 60 * 60 * 1000;

fn invalid(message: &str) -> crate::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, message).into()
}

fn repo_key(cwd: &Path) -> String {
    let path = cwd.canonicalize().unwrap_or_else(|_| {
        if cwd.is_absolute() {
            cwd.to_path_buf()
        } else {
            std::env::current_dir().unwrap_or_default().join(cwd)
        }
    });
    let hash = Sha256::digest(path.to_string_lossy().as_bytes());
    hash[..8].iter().map(|byte| format!("{byte:02x}")).collect()
}

fn state_path(agent_dir: &Path) -> PathBuf {
    agent_dir.join(STATE_FILE)
}

fn read_state(agent_dir: &Path) -> Result<Value, crate::Error> {
    let path = state_path(agent_dir);
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            Err(invalid("Dream state must be a regular file."))
        }
        Ok(metadata) if metadata.len() > 1024 * 1024 => Err(invalid("Dream state is too large.")),
        Ok(_) => {
            let raw = fs::read_to_string(path)?;
            let state = json::parse(&raw).map_err(|_| invalid("Dream state is malformed."))?;
            if state.is_object() {
                Ok(state)
            } else {
                Err(invalid("Dream state must be an object."))
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Value::new_object()),
        Err(error) => Err(error.into()),
    }
}

fn write_state(agent_dir: &Path, state: &Value) -> Result<(), crate::Error> {
    fs::create_dir_all(agent_dir)?;
    let path = state_path(agent_dir);
    if fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        return Err(invalid("Refusing to replace linked Dream state."));
    }
    let temp = agent_dir.join(format!(".{STATE_FILE}.{}.tmp", crate::freepi::new_uuid()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let result = (|| {
        let mut file = options.open(&temp)?;
        file.write_all(state.pretty(2).as_bytes())?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        fs::rename(&temp, &path)?;
        Ok::<(), std::io::Error>(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map_err(Into::into)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn timestamp_ms(value: &Value) -> Option<u64> {
    value.as_str().and_then(crate::session::parse_timestamp)
}

pub(super) fn complete(agent_dir: &Path, cwd: &Path) -> Result<(), crate::Error> {
    fs::create_dir_all(agent_dir)?;
    let _lock = crate::fsutil::lock(&agent_dir.join(".dream-state.lock"), true)?;
    let mut state = read_state(agent_dir)?;
    let key = repo_key(cwd);
    state[&key] = object! {
        lastDreamAt: crate::session::timestamp(now_ms()),
        nudgedSinceDream: 0
    };
    write_state(agent_dir, &state)
}

pub(super) fn reset(agent_dir: &Path, cwd: &Path) -> Result<(), crate::Error> {
    fs::create_dir_all(agent_dir)?;
    let _lock = crate::fsutil::lock(&agent_dir.join(".dream-state.lock"), true)?;
    let mut state = read_state(agent_dir)?;
    state.remove(&repo_key(cwd));
    write_state(agent_dir, &state)
}

#[derive(Default)]
struct Parsed {
    id: String,
    digest: String,
}

fn clip(text: &str, limit: usize) -> String {
    let text = text.replace("\r\n", "\n").trim().to_owned();
    let chars = text.chars().count();
    if chars <= limit {
        text
    } else {
        format!("{}…", text.chars().take(limit - 1).collect::<String>())
    }
}

fn redact(text: &str) -> String {
    let text = crate::freepi::import::redact(text);
    crate::secret_command::redact(&text).unwrap_or(text)
}

fn text_content(content: &Value) -> String {
    if let Some(text) = content.as_str() {
        return text.to_owned();
    }
    let Value::Array(parts) = content else {
        return String::new();
    };
    parts
        .iter()
        .filter_map(|part| {
            (part["type"] == "text")
                .then(|| part["text"].as_str())
                .flatten()
        })
        .filter(|text| !text.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_session(
    path: &Path,
    modified: SystemTime,
    cwd: &Path,
    remaining_read_bytes: &mut u64,
) -> Option<Parsed> {
    let metadata = fs::symlink_metadata(path).ok()?;
    if !metadata.is_file()
        || metadata.file_type().is_symlink()
        || metadata.len() == 0
        || metadata.len() > MAX_SESSION_FILE_BYTES
        || metadata.len() > *remaining_read_bytes
    {
        return None;
    }
    let mut raw = Vec::with_capacity(metadata.len() as usize);
    let read_limit = (*remaining_read_bytes).min(MAX_SESSION_FILE_BYTES);
    fs::File::open(path)
        .ok()?
        .take(read_limit + 1)
        .read_to_end(&mut raw)
        .ok()?;
    if raw.len() as u64 > read_limit {
        return None;
    }
    *remaining_read_bytes = remaining_read_bytes.saturating_sub(raw.len() as u64);
    let raw = String::from_utf8(raw).ok()?;
    let mut entries = Vec::new();
    for line in raw.lines().take(100_000) {
        if line.len() > 1_000_000 {
            continue;
        }
        if let Ok(entry) = json::parse(line) {
            entries.push(entry);
        }
    }
    let mut id = path.file_stem()?.to_string_lossy().into_owned();
    let mut session_cwd = None;
    for entry in &entries {
        if entry["type"] == "session" {
            if let Some(value) = entry["id"].as_str() {
                id = value.to_owned();
            }
            session_cwd = entry["cwd"].as_str().map(str::to_owned);
        }
        if is_protected_entry(entry) {
            return None;
        }
    }
    let session_cwd = session_cwd?;
    if !same_project(Path::new(&session_cwd), cwd) {
        return None;
    }

    let mut users = Vec::new();
    let mut commands = Vec::new();
    let mut files = Vec::new();
    let mut errors = Vec::new();
    let mut notes = Vec::new();
    let mut compactions = 0usize;
    let mut tool_errors = 0usize;
    let mut messages = 0usize;
    for entry in &entries {
        if entry["type"] == "compaction" {
            compactions += 1;
            let summary = entry["summary"].as_str().unwrap_or("").trim();
            if !summary.is_empty() {
                notes.push(format!("[compaction summary] {}", clip(summary, 600)));
            }
            continue;
        }
        if entry["type"] != "message" || !entry["message"].is_object() {
            continue;
        }
        let message = &entry["message"];
        let role = message["role"].as_str().unwrap_or("");
        let text = text_content(&message["content"]).trim().to_owned();
        if role == "user" {
            if text.is_empty() {
                continue;
            }
            if text.starts_with("/dream")
                && text[6..].chars().next().is_none_or(char::is_whitespace)
            {
                return None;
            }
            messages += 1;
            users.push(clip(&text, 600));
        } else if role == "assistant" {
            messages += 1;
            if let Value::Array(calls) = &message["content"] {
                for call in calls.iter().filter(|part| part["type"] == "toolCall") {
                    let name = call["name"].as_str().unwrap_or("").to_ascii_lowercase();
                    if ["bash", "shell", "powershell"].contains(&name.as_str()) {
                        let command = call["arguments"]["command"]
                            .as_str()
                            .or_else(|| call["arguments"]["cmd"].as_str())
                            .unwrap_or("");
                        if !command.trim().is_empty() {
                            commands.push(clip(command, 200));
                        }
                    }
                    let file = call["arguments"]["path"]
                        .as_str()
                        .or_else(|| call["arguments"]["file_path"].as_str())
                        .unwrap_or("");
                    if !file.trim().is_empty() {
                        files.push(clip(file, 160));
                    }
                }
            }
            if !text.is_empty() {
                notes.push(clip(&text, 350));
            }
        } else if role == "toolResult" && message["isError"] == true {
            tool_errors += 1;
            let label = message["toolName"].as_str().unwrap_or("tool");
            errors.push(format!(
                "{label}: {}",
                clip(if text.is_empty() { "(error)" } else { &text }, 260)
            ));
        }
    }
    if messages < MIN_MESSAGES {
        return None;
    }

    let date = modified
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let date = crate::session::timestamp(date);
    let mut sections = vec![format!(
        "### Session {} ({} UTC, {} msgs, {} tool errors{})",
        clip(&id, 12),
        &date[..16].replace('T', " "),
        messages,
        tool_errors,
        if compactions > 0 {
            format!(", {compactions} compactions")
        } else {
            String::new()
        }
    )];
    let picked: Vec<_> = if users.len() <= 7 {
        users
    } else {
        let start = users.len().saturating_sub(6);
        let mut picked = vec![users[0].clone()];
        picked.extend(users.into_iter().skip(start));
        picked
    };
    if !picked.is_empty() {
        sections.push(format!(
            "User messages:\n{}",
            picked
                .iter()
                .map(|s| format!("- {s}"))
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }
    append_unique(&mut sections, "Tool errors", errors, 8);
    append_unique(&mut sections, "Commands run", commands, 10);
    let files = unique(files, 15);
    if !files.is_empty() {
        sections.push(format!("Files touched: {}", files.join(", ")));
    }
    let notes = unique(notes, usize::MAX);
    if !notes.is_empty() {
        sections.push(format!(
            "Closing notes:\n{}",
            notes
                .iter()
                .rev()
                .take(2)
                .rev()
                .map(|s| format!("- {s}"))
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }
    let digest = clip(&redact(&sections.join("\n\n")), PER_SESSION_CAP);
    Some(Parsed { id, digest })
}

fn same_project(session_cwd: &Path, cwd: &Path) -> bool {
    let left = session_cwd
        .canonicalize()
        .unwrap_or_else(|_| session_cwd.to_path_buf());
    let right = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    left == right
}

fn is_protected_entry(entry: &Value) -> bool {
    let kind = entry["type"].as_str().unwrap_or("").to_ascii_lowercase();
    if kind.contains("room") || kind.contains("private") {
        return true;
    }
    if entry["type"] == "custom"
        && entry["data"]["version"] == 1
        && matches!(
            entry["customType"].as_str(),
            Some("hive_tainted" | "remote_control")
        )
    {
        return true;
    }
    if has_protected_key(entry) {
        return true;
    }
    let provider = entry["provider"]
        .as_str()
        .or_else(|| entry["message"]["provider"].as_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let model = entry["model"]
        .as_str()
        .or_else(|| entry["model_id"].as_str())
        .or_else(|| entry["modelId"].as_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    provider.contains("private")
        || provider == "free-pi-defense"
        || model.starts_with("private/")
        || entry["section"] == "private"
}

fn has_protected_key(value: &Value) -> bool {
    match value {
        Value::Object(object) => object.iter().any(|(key, value)| {
            let key = key.to_ascii_lowercase();
            (key.contains("room") && !value.is_null())
                || (key.contains("private") && value.as_bool() == Some(true))
                || has_protected_key(value)
        }),
        Value::Array(values) => values.iter().any(has_protected_key),
        _ => false,
    }
}

fn unique(items: Vec<String>, limit: usize) -> Vec<String> {
    let mut result = Vec::new();
    for item in items {
        if !result.contains(&item) {
            result.push(item);
        }
    }
    let skip = result.len().saturating_sub(limit);
    result.into_iter().skip(skip).collect()
}

fn append_unique(sections: &mut Vec<String>, title: &str, items: Vec<String>, limit: usize) {
    let items = unique(items, limit);
    if !items.is_empty() {
        sections.push(format!(
            "{title}:\n{}",
            items
                .iter()
                .map(|s| format!("- {s}"))
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }
}

fn scan(session_dir: &Path, cwd: &Path, current_id: &str, since: u64) -> Vec<Parsed> {
    let Ok(dir_meta) = fs::symlink_metadata(session_dir) else {
        return Vec::new();
    };
    if !dir_meta.is_dir() || dir_meta.file_type().is_symlink() {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(session_dir) else {
        return Vec::new();
    };
    let mut candidates = Vec::new();
    for entry in entries.take(MAX_SESSION_FILES).flatten() {
        let path = entry.path();
        if path
            .extension()
            .is_none_or(|extension| extension != "jsonl")
        {
            continue;
        }
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            continue;
        }
        let modified = metadata.modified().unwrap_or(UNIX_EPOCH);
        let millis = modified
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        if since > 0 && millis <= since {
            continue;
        }
        candidates.push((path, modified));
    }
    candidates.sort_by_key(|(_, modified)| std::cmp::Reverse(*modified));
    let mut result = Vec::new();
    let mut remaining_read_bytes = MAX_TOTAL_SESSION_READ_BYTES;
    for (path, modified) in candidates {
        if result.len() >= MAX_SESSIONS {
            break;
        }
        if path
            .file_stem()
            .is_some_and(|stem| stem.to_string_lossy() == current_id)
        {
            continue;
        }
        let Some(parsed) = parse_session(&path, modified, cwd, &mut remaining_read_bytes) else {
            continue;
        };
        if parsed.id != current_id {
            result.push(parsed);
        }
    }
    result.reverse();
    result
}

pub(super) fn digests(
    agent_dir: &Path,
    cwd: &Path,
    session_dir: &Path,
    current_id: &str,
) -> Result<Vec<String>, crate::Error> {
    let state = read_state(agent_dir)?;
    let since = timestamp_ms(&state[&repo_key(cwd)]["lastDreamAt"]).unwrap_or(0);
    let selected = scan(session_dir, cwd, current_id, since);
    let mut output = Vec::new();
    let mut total = 0;
    for item in selected.iter().rev() {
        let size = item.digest.chars().count() + usize::from(!output.is_empty()) * 2;
        if total + size > TOTAL_CAP {
            break;
        }
        total += size;
        output.push(item.digest.clone());
    }
    output.reverse();
    Ok(output)
}

pub(super) fn nudge(
    agent_dir: &Path,
    cwd: &Path,
    session_dir: &Path,
    current_id: &str,
    friction: bool,
) -> bool {
    let state = match read_state(agent_dir) {
        Ok(state) => state,
        Err(_) => return false,
    };
    let key = repo_key(cwd);
    let previous = state[&key].clone();
    let now = now_ms();
    let last_dream = timestamp_ms(&previous["lastDreamAt"]);
    if in_nudge_cooldown(&previous, now) {
        return false;
    }
    let aged =
        last_dream.is_some_and(|time| now.saturating_sub(time) >= AGED_DAYS * 24 * 60 * 60 * 1000);
    let count = scan(session_dir, cwd, current_id, last_dream.unwrap_or(0)).len();
    let threshold = if friction || aged {
        AGED_NUDGE_SESSIONS
    } else {
        MIN_NUDGE_SESSIONS
    };
    if count < threshold {
        return false;
    }
    if fs::create_dir_all(agent_dir).is_err() {
        return false;
    }
    let Ok(_lock) = crate::fsutil::lock(&agent_dir.join(".dream-state.lock"), true) else {
        return false;
    };
    let mut state = match read_state(agent_dir) {
        Ok(state) => state,
        Err(_) => return false,
    };
    let current = state[&key].clone();
    if current["lastDreamAt"] != previous["lastDreamAt"] || in_nudge_cooldown(&current, now) {
        return false;
    }
    let mut updated = if previous.is_object() {
        current
    } else {
        Value::new_object()
    };
    let nudges = updated["nudgedSinceDream"]
        .as_u64()
        .unwrap_or(0)
        .saturating_add(1);
    updated["lastNudgedAt"] = crate::session::timestamp(now).into();
    updated["nudgedSinceDream"] = nudges.into();
    state[&key] = updated;
    write_state(agent_dir, &state).is_ok()
}

fn in_nudge_cooldown(state: &Value, now: u64) -> bool {
    let Some(last_nudged) = timestamp_ms(&state["lastNudgedAt"]) else {
        return false;
    };
    let cooldown = if state["nudgedSinceDream"].as_u64().unwrap_or(0) >= 2 {
        NUDGE_BACKOFF
    } else {
        NUDGE_COOLDOWN
    };
    now.saturating_sub(last_nudged) < cooldown
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};

    fn temp_root(label: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "typo-dream-{label}-{}-{}",
            std::process::id(),
            crate::freepi::new_uuid()
        ));
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn session(dir: &Path, id: &str, cwd: &Path, body: &str) {
        let file = dir.join(format!("{id}.jsonl"));
        let lines = [
            object! {"type":"session", id:id, cwd:cwd.to_string_lossy().as_ref()},
            object! {"type":"message", message:{role:"user", content:[{type:"text",text:"Build a small tool"}]}},
            object! {"type":"message", message:{role:"assistant", content:[{type:"text",text:"I will inspect the project"}]}},
            object! {"type":"message", message:{role:"user", content:[{type:"text",text:body}]}},
            object! {"type":"message", message:{role:"assistant", content:[{type:"text",text:"Fixed the issue"}]}},
        ];
        fs::write(
            file,
            lines
                .iter()
                .map(|line| line.dump())
                .collect::<Vec<_>>()
                .join("\n")
                + "\n",
        )
        .unwrap();
    }

    #[test]
    fn digests_keep_unicode_redact_secrets_and_exclude_other_projects_and_active_session() {
        let root = temp_root("digest");
        let agent = root.join("agent");
        let sessions = root.join("sessions");
        let project = root.join("project");
        let other = root.join("other");
        fs::create_dir_all(&sessions).unwrap();
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(&other).unwrap();
        session(
            &sessions,
            "good",
            &project,
            "Keep the café label and sk-123456789012345678901234",
        );
        session(
            &sessions,
            "wrong-cwd",
            &other,
            "Do not include this message",
        );
        session(
            &sessions,
            "active",
            &project,
            "This session is still active",
        );

        let digests = digests(&agent, &project, &sessions, "active").unwrap();
        assert_eq!(digests.len(), 1);
        assert!(digests[0].contains("café"));
        assert!(digests[0].contains("[REDACTED]"));
        assert!(!digests[0].contains("sk-123456789012345678901234"));
        assert!(!digests[0].contains("wrong-cwd"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn digest_skips_symlinks_oversized_and_private_or_room_sessions() {
        let root = temp_root("unsafe");
        let sessions = root.join("sessions");
        let project = root.join("project");
        fs::create_dir_all(&sessions).unwrap();
        fs::create_dir_all(&project).unwrap();
        session(&sessions, "valid", &project, "Unicode works: λ");
        session(
            &sessions,
            "private",
            &project,
            "exclude this private record",
        );
        fs::write(
            sessions.join("private.jsonl"),
            format!(
                "{}\n{}\n",
                fs::read_to_string(sessions.join("private.jsonl"))
                    .unwrap()
                    .trim_end(),
                object! {"type":"model_change", provider:"free-pi", model:"private/example"}
            ),
        )
        .unwrap();
        session(
            &sessions,
            "private-provider",
            &project,
            "exclude private provider history",
        );
        append(
            &sessions.join("private-provider.jsonl"),
            object! {"type":"model_change",provider:"free-pi-private",model:"regular/model"},
        );
        session(
            &sessions,
            "private-assistant",
            &project,
            "private assistant provider",
        );
        append(
            &sessions.join("private-assistant.jsonl"),
            object! {"type":"message", message:{role:"assistant",provider:"free-pi-private",content:[{type:"text",text:"private"}]}},
        );
        for (id, custom_type) in [("hive", "hive_tainted"), ("remote", "remote_control")] {
            session(&sessions, id, &project, "exclude custom-tainted record");
            append(
                &sessions.join(format!("{id}.jsonl")),
                object! {"type":"custom",customType:custom_type,data:{version:1}},
            );
        }
        session(&sessions, "room", &project, "exclude this room record");
        use std::io::Write as _;
        writeln!(
            fs::OpenOptions::new()
                .append(true)
                .open(sessions.join("room.jsonl"))
                .unwrap(),
            "{}",
            object! {"type":"room_context", room_id:"room-secret"}
        )
        .unwrap();
        fs::write(
            sessions.join("large.jsonl"),
            vec![b'x'; MAX_SESSION_FILE_BYTES as usize + 1],
        )
        .unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(sessions.join("valid.jsonl"), sessions.join("linked.jsonl"))
            .unwrap();

        let result = digests(&root.join("agent"), &project, &sessions, "").unwrap();
        assert!(result.iter().any(|s| s.contains("λ")));
        assert!(
            !result
                .iter()
                .any(|s| s.contains("exclude this private record"))
        );
        assert!(
            !result
                .iter()
                .any(|s| s.contains("private assistant provider"))
        );
        assert!(
            !result
                .iter()
                .any(|s| s.contains("exclude private provider history"))
        );
        assert!(
            !result
                .iter()
                .any(|s| s.contains("exclude custom-tainted record"))
        );
        assert!(
            !result
                .iter()
                .any(|s| s.contains("exclude this room record"))
        );
        assert!(!result.iter().any(|s| s.contains("large")));
        let _ = fs::remove_dir_all(root);
    }

    fn append(path: &Path, entry: Value) {
        use std::io::Write as _;
        writeln!(
            fs::OpenOptions::new().append(true).open(path).unwrap(),
            "{}",
            entry
        )
        .unwrap();
    }

    #[test]
    fn project_state_updates_preserve_other_projects_and_reset_only_this_project() {
        let root = temp_root("state");
        let agent = root.join("agent");
        let first = root.join("first");
        let second = root.join("second");
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        fs::create_dir_all(&agent).unwrap();
        fs::write(
            agent.join(STATE_FILE),
            object! {"unrelated-project": {"lastDreamAt":"2026-01-01T00:00:00.000Z"}}.dump(),
        )
        .unwrap();
        complete(&agent, &first).unwrap();
        complete(&agent, &second).unwrap();
        reset(&agent, &first).unwrap();
        let state = read_state(&agent).unwrap();
        assert!(!state.has_key(&repo_key(&first)));
        assert!(state.has_key(&repo_key(&second)));
        assert!(state.has_key("unrelated-project"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn completed_dream_watermark_excludes_old_sessions_until_reset() {
        let root = temp_root("watermark");
        let agent = root.join("agent");
        let sessions = root.join("sessions");
        let project = root.join("project");
        fs::create_dir_all(&sessions).unwrap();
        fs::create_dir_all(&project).unwrap();
        session(&sessions, "older", &project, "This real session is older");
        // Windows changes a file's times only through a writable handle.
        let old_file = fs::OpenOptions::new().append(true).open(sessions.join("older.jsonl")).unwrap();
        old_file
            .set_times(
                fs::FileTimes::new()
                    .set_modified(SystemTime::now() - std::time::Duration::from_secs(86_400)),
            )
            .unwrap();

        assert_eq!(digests(&agent, &project, &sessions, "").unwrap().len(), 1);
        complete(&agent, &project).unwrap();
        assert!(digests(&agent, &project, &sessions, "").unwrap().is_empty());
        reset(&agent, &project).unwrap();
        assert_eq!(digests(&agent, &project, &sessions, "").unwrap().len(), 1);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn nudge_marks_when_shown_and_obeys_cooldown() {
        let root = temp_root("nudge");
        let agent = root.join("agent");
        let sessions = root.join("sessions");
        let project = root.join("project");
        fs::create_dir_all(&sessions).unwrap();
        fs::create_dir_all(&project).unwrap();
        for id in ["one", "two", "three"] {
            session(&sessions, id, &project, "A repeated friction fix");
        }
        assert!(nudge(&agent, &project, &sessions, "", true));
        assert!(!nudge(&agent, &project, &sessions, "", true));
        let _ = fs::remove_dir_all(root);
    }
}
