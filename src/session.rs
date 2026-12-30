use crate::{Error, session_message};
use json::{JsonValue as Value, object};
use typo::Args;
use std::{
    collections::{BinaryHeap, HashMap, HashSet},
    env,
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

mod freepi_recovery;

pub fn millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn transcript_uses_freepi(transcript: &[Value], leaf: &Value) -> bool {
    branch_entries_value(transcript, Some(leaf.clone()))
        .find_map(|entry| {
            if entry["type"] == "model_change" {
                return Some(
                    entry["provider"]
                        .as_str()
                        .is_some_and(crate::freepi::is_freepi_provider),
                );
            }
            if entry["type"] == "message"
                && entry["message"]["role"] == "assistant"
                && let Some(provider) = entry["message"]["provider"].as_str()
            {
                return Some(crate::freepi::is_freepi_provider(provider));
            }
            None
        })
        .unwrap_or(false)
}

/// Saved when closing the terminal, not the user, ended a reply.
pub(crate) const CLOSED_ENTRY: &str = "typo.closed";
/// The background commands that closing Typo stopped.
pub(crate) const STOPPED_COMMANDS_ENTRY: &str = "typo.commands-stopped";

pub fn timestamp(ms: u64) -> String {
    // Gregorian civil date from Unix days, using 400-year eras.
    let days = ms / 86_400_000 + 719468;
    let era = days / 146097;
    let doe = days % 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        ms / 3600000 % 24,
        ms / 60000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

pub(crate) fn local_utc_offset_ms() -> Option<i64> {
    static OFFSET_MS: std::sync::OnceLock<Option<i64>> = std::sync::OnceLock::new();
    *OFFSET_MS.get_or_init(|| {
        #[cfg(windows)]
        {
            return Some(i64::from(chrono::Local::now().offset().local_minus_utc()) * 1000);
        }
        #[cfg(not(windows))]
        {
            let output = std::process::Command::new("date")
                .arg("+%z")
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output()
                .ok()?;
            if !output.status.success() {
                return None;
            }
            let text = String::from_utf8_lossy(&output.stdout);
            parse_tz_offset_ms(text.trim())
        }
    })
}

pub(crate) fn parse_tz_offset_ms(raw: &str) -> Option<i64> {
    let bytes = raw.as_bytes();
    if bytes.len() != 5 || !matches!(bytes[0], b'+' | b'-') {
        return None;
    }
    let sign = if bytes[0] == b'-' { -1i64 } else { 1i64 };
    let hours: i64 = raw[1..3].parse().ok()?;
    let mins: i64 = raw[3..5].parse().ok()?;
    if hours > 23 || mins > 59 {
        return None;
    }
    Some(sign * (hours * 3600 + mins * 60) * 1000)
}

/// Format an epoch-millisecond timestamp in local wall-clock time (`YYYY-MM-DD HH:MM:SS`),
/// falling back to UTC (`YYYY-MM-DD HH:MM:SS UTC`) if the local offset cannot be queried.
pub fn local_datetime(ms: u64) -> String {
    let offset = local_utc_offset_ms();
    let shifted = match offset {
        Some(delta) => (ms as i128 + i128::from(delta)).clamp(0, i128::from(u64::MAX)) as u64,
        None => ms,
    };
    let (year, month, day, hour, minute, second) = crate::clock::civil(shifted);
    let suffix = if offset.is_some() { "" } else { " UTC" };
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}{suffix}")
}
pub fn parse_timestamp(value: &str) -> Option<u64> {
    parse_signed_timestamp(value)?.try_into().ok()
}

pub(crate) fn parse_signed_timestamp(value: &str) -> Option<i64> {
    let (date, clock) = value.split_once(['T', 't']).unwrap_or((value, "00:00Z"));
    let (time, offset_seconds) = if let Some(time) = clock.strip_suffix(['Z', 'z']) {
        (time, 0)
    } else {
        let index = clock.find(['+', '-'])?;
        let (time, zone) = clock.split_at(index);
        let offset = &zone[1..];
        let (hours, minutes) = offset
            .split_once(':')
            .or_else(|| (offset.len() == 4 && offset.is_ascii()).then(|| offset.split_at(2)))?;
        if hours.len() != 2 || minutes.len() != 2 {
            return None;
        }
        let hours: u32 = hours.parse().ok()?;
        let minutes: u32 = minutes.parse().ok()?;
        if hours > 23 || minutes > 59 {
            return None;
        }
        let offset = i64::from(hours * 3600 + minutes * 60);
        (
            time,
            if zone.starts_with('+') {
                offset
            } else {
                -offset
            },
        )
    };
    let mut date = date.split('-');
    let year: i64 = date.next()?.parse().ok()?;
    let month: i64 = date.next()?.parse().ok()?;
    let day: i64 = date.next()?.parse().ok()?;
    if date.next().is_some()
        || !(0..=9999).contains(&year)
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
    {
        return None;
    }
    let mut time = time.split(':');
    let hour: u32 = time.next()?.parse().ok()?;
    let minute: u32 = time.next()?.parse().ok()?;
    let sec = time.next().unwrap_or("0");
    let (sec, fraction) = sec.split_once('.').unwrap_or((sec, ""));
    let sec: u32 = sec.parse().ok()?;
    if time.next().is_some()
        || hour >= 24
        || minute >= 60
        || sec >= 60
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let ms = fraction
        .bytes()
        .take(3)
        .zip([100, 10, 1])
        .map(|(b, factor)| i64::from(b - b'0') * factor)
        .sum::<i64>();
    let y = year - i64::from(month <= 2);
    let m = (month + 9) % 12;
    let days =
        365 * y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (153 * m + 2) / 5 + day
            - 1
            - 719468;
    Some(
        days * 86_400_000 + i64::from(hour * 3600 + minute * 60 + sec) * 1000 + ms
            - offset_seconds * 1000,
    )
}
fn random_uuid_bytes() -> Result<[u8; 16], Error> {
    let mut bytes = [0; 16];
    getrandom::getrandom(&mut bytes).map_err(|e| format!("Could not generate UUID: {e}"))?;
    bytes[8] = (bytes[8] & 63) | 128;
    Ok(bytes)
}

#[cfg(any(unix, windows))]
pub(crate) fn uuid_v4() -> Result<String, Error> {
    let mut bytes = random_uuid_bytes()?;
    bytes[6] = (bytes[6] & 15) | 64;
    Ok(format_uuid(bytes))
}

pub(crate) fn uuid() -> Result<String, Error> {
    let mut bytes = random_uuid_bytes()?;
    bytes[..6].copy_from_slice(&millis().to_be_bytes()[2..]);
    bytes[6] = (bytes[6] & 15) | 112;
    Ok(format_uuid(bytes))
}

fn format_uuid(bytes: [u8; 16]) -> String {
    let h = bytes.map(|b| format!("{b:02x}")).concat();
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}
fn lines(count: usize) -> String {
    format!("{count} line{}", if count == 1 { "" } else { "s" })
}

fn parse_entry(line: &[u8]) -> Option<Value> {
    // Windows editors start a file with a byte order mark.
    json::parse(String::from_utf8_lossy(line).trim_start_matches('\u{feff}'))
        .ok()
        .filter(Value::is_object)
}

fn valid_header(entry: &Value) -> bool {
    entry["type"] == "session" && entry["id"].is_string()
}

#[derive(Debug)]
pub(crate) struct InvalidSessionHeader(&'static str);

impl std::fmt::Display for InvalidSessionHeader {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(self.0)
    }
}

impl std::error::Error for InvalidSessionHeader {}

/// Stop discovery at the first parsed record, scanning at most one MiB plus an EOF probe.
pub fn read_header(input: &mut impl BufRead) -> Option<Value> {
    const LIMIT: u64 = 1024 * 1024;
    let mut limited = input.take(LIMIT + 1);
    let mut line = Vec::new();
    loop {
        line.clear();
        if limited.read_until(b'\n', &mut line).ok()? == 0 || limited.limit() == 0 {
            return None;
        }
        if let Some(entry) = parse_entry(&line) {
            return valid_header(&entry).then_some(entry);
        }
    }
}

/// Refuses a pipe or a device, which would block the read or never end it.
fn regular_file(path: &Path) -> Result<(), Error> {
    if fs::metadata(path).is_ok_and(|metadata| !metadata.is_file() && !metadata.is_dir()) {
        return Err(format!("Not a session file: {}", path.display()).into());
    }
    Ok(())
}

fn header(path: &Path) -> Option<Value> {
    regular_file(path).ok()?;
    read_header(&mut BufReader::new(File::open(path).ok()?))
}

// Pi v0.30.0 wrote sessions directly into the agent directory.
pub(crate) fn migrate_agent_root_sessions() {
    let Ok(agent) = crate::resources::agent_dir() else {
        return;
    };
    let Ok(entries) = fs::read_dir(&agent) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.as_encoded_bytes().ends_with(b".jsonl") {
            continue;
        }
        let source = entry.path();
        let Some(cwd) = legacy_session_cwd(&source) else {
            continue;
        };
        let directory = project_directory(&agent, &cwd);
        // Pi constructs an invalid destination on Windows by splitting the
        // source path on forward slashes. It creates the directory and leaves
        // the original transcript in place.
        if fs::create_dir_all(&directory).is_ok() && !cfg!(windows) {
            let destination = directory.join(name);
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            let _ = rustix::fs::renameat_with(
                rustix::fs::CWD,
                &source,
                rustix::fs::CWD,
                &destination,
                rustix::fs::RenameFlags::NOREPLACE,
            );
            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
            if fs::hard_link(&source, &destination).is_ok() {
                let _ = fs::remove_file(source);
            }
        }
    }
}

fn legacy_session_cwd(path: &Path) -> Option<String> {
    if !path.metadata().ok()?.is_file() {
        return None;
    }
    let mut first_line = Vec::new();
    BufReader::new(File::open(path).ok()?)
        .read_until(b'\n', &mut first_line)
        .ok()?;
    let header = parse_entry(&first_line)?;
    let cwd = header["cwd"].as_str()?;
    (header["type"] == "session" && !cwd.is_empty()).then(|| cwd.to_owned())
}

fn project_directory(agent: &Path, cwd: &str) -> PathBuf {
    let cwd = cwd.strip_prefix(['/', '\\']).unwrap_or(cwd);
    agent
        .join("sessions")
        .join(format!("--{}--", cwd.replace(['/', '\\', ':'], "-")))
}

fn header_matches_cwd(header: &Value, cwd: Option<&Path>) -> bool {
    cwd.is_none_or(|cwd| {
        crate::session_list::matches_cwd(header["cwd"].as_str().unwrap_or_default(), cwd)
    })
}

fn discover_recent(dir: &Path, cwd: Option<&Path>) -> Result<Option<PathBuf>, Error> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let mut candidates = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "jsonl")
            && let Ok(metadata) = path.metadata()
            && metadata.is_file()
            && let Ok(modified) = metadata.modified()
        {
            candidates.push((modified, path));
        }
    }
    // Only read headers as needed. A newer file can be invalid or belong to another project.
    let mut candidates = BinaryHeap::from(candidates);
    while let Some((_, path)) = candidates.pop() {
        if header(&path).is_some_and(|h| header_matches_cwd(&h, cwd)) {
            return Ok(Some(path));
        }
    }
    Ok(None)
}

fn discover(
    dir: &Path,
    cwd: Option<&Path>,
    query: Option<&str>,
    exact: bool,
) -> Result<Option<PathBuf>, Error> {
    let Some(query) = query else {
        return discover_recent(dir, cwd);
    };
    let mut best = None;
    if dir.exists() {
        for entry in fs::read_dir(dir)? {
            let p = entry?.path();
            if p.extension().is_none_or(|x| x != "jsonl") {
                continue;
            }
            let Some(h) = header(&p) else { continue };
            let Some(id) = h["id"].as_str() else { continue };
            let exact_match = id == query;
            if !header_matches_cwd(&h, cwd) || (!exact_match && (exact || !id.starts_with(query))) {
                continue;
            }
            let candidate = (exact_match, p.metadata()?.modified()?, p);
            if best.as_ref().is_none_or(|current| current < &candidate) {
                best = Some(candidate)
            }
        }
    }
    Ok(best.map(|(_, _, p)| p))
}

/// A file error with the path it happened at; the kind stays, for callers that test it.
fn at(path: &Path, error: std::io::Error) -> std::io::Error {
    std::io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

/// Upgrade historical Pi transcripts before projecting their active branch.
fn migrate(raw: &[u8]) -> Result<Option<String>, Error> {
    let mut entries_in = raw.split(|b| *b == b'\n').filter_map(parse_entry);
    let mut h = entries_in
        .next()
        .ok_or(InvalidSessionHeader("Empty or invalid session file"))?;
    if !valid_header(&h) {
        return Err(InvalidSessionHeader("Missing session header").into());
    }
    let version = h["version"].as_f64().unwrap_or(1.0);
    if version >= 3.0 {
        return Ok(None);
    }
    let mut entries = Vec::new();
    let mut ids = HashSet::new();
    let mut order = vec![Value::Null]; // v1 indices include the header.
    for mut e in entries_in {
        if !e.is_object() {
            return Err("Invalid session entry".into());
        }
        if version < 2.0 {
            let id = unique_entry_id(&mut ids)?;
            e["parentId"] = order.last().cloned().unwrap_or(Value::Null);
            e["id"] = id.into();
            order.push(e["id"].clone());
            if e["type"] == "compaction"
                && let Some(index) = e.remove("firstKeptEntryIndex").as_usize()
                && let Some(kept) = order.get(index).filter(|id| !id.is_null())
            {
                e["firstKeptEntryId"] = kept.clone();
            }
        }
        if e["type"] == "message" && e["message"]["role"] == "hookMessage" {
            e["message"]["role"] = "custom".into();
        }
        entries.push(e);
    }
    h["version"] = 3.into();
    let mut output = h.dump();
    output.push('\n');
    for entry in entries {
        output.push_str(&entry.dump());
        output.push('\n');
    }
    Ok(Some(output))
}
fn unique_entry_id(ids: &mut HashSet<String>) -> Result<String, Error> {
    loop {
        let mut bytes = [0; 4];
        getrandom::getrandom(&mut bytes)
            .map_err(|e| format!("Could not generate entry identifier: {e}"))?;
        let id = format!("{:08x}", u32::from_be_bytes(bytes));
        if ids.insert(id.clone()) {
            return Ok(id);
        }
    }
}

pub fn memory_header(id: Option<&str>) -> Result<Value, Error> {
    header_for(id, &env::current_dir()?)
}
fn header_for(id: Option<&str>, cwd: &Path) -> Result<Value, Error> {
    let id = id.map(str::to_owned).map(Ok).unwrap_or_else(uuid)?;
    let cwd = cwd.to_string_lossy();
    #[cfg(windows)]
    let cwd = crate::path_input::canonical_windows_path(&cwd);
    Ok(object! {"type":"session",version:3,id:id,timestamp:timestamp(millis()),cwd:cwd.as_ref()})
}

pub fn stats(id: &Value, file: Option<&str>, entries: &[Value]) -> Value {
    let mut n = [0usize; 5];
    let mut tokens = [0u64; 4];
    let mut cost = 0.;
    for entry in entries {
        let usage = if entry["type"] == "message" {
            let m = &entry["message"];
            n[0] += 1;
            match m["role"].as_str() {
                Some("user") => {
                    n[1] += 1;
                    continue;
                }
                Some("assistant") => {
                    n[2] += 1;
                    n[3] += m["content"]
                        .members()
                        .filter(|b| b["type"] == "toolCall")
                        .count()
                }
                Some("toolResult") => n[4] += 1,
                _ => continue,
            }
            &m["usage"]
        } else if matches!(
            entry["type"].as_str(),
            Some("usage" | "branch_summary" | "compaction")
        ) {
            &entry["usage"]
        } else {
            continue;
        };
        for (index, key) in ["input", "output", "cacheRead", "cacheWrite"]
            .iter()
            .enumerate()
        {
            tokens[index] = tokens[index].saturating_add(usage[*key].as_u64().unwrap_or(0))
        }
        cost += usage["cost"]["total"].as_f64().unwrap_or(0.);
    }
    let mut data = object! {sessionId:id.clone(),totalMessages:n[0],userMessages:n[1],assistantMessages:n[2],toolCalls:n[3],toolResults:n[4],tokens:object!{input:tokens[0],output:tokens[1],cacheRead:tokens[2],cacheWrite:tokens[3],total:tokens.into_iter().fold(0u64, u64::saturating_add)},cost:cost};
    if let Some(file) = file {
        data["sessionFile"] = file.into()
    }
    data
}

pub fn branch_entries<'a>(
    entries: &'a [Value],
    leaf: Option<&'a str>,
) -> impl Iterator<Item = &'a Value> {
    branch_entries_value(entries, leaf.map(Value::from))
}

/// Whether an entry is a request, a reply, a tool result or the note about a cut-off one:
/// `!cmd`, /undo, a model change or an extension's message is not a new request.
fn asks_or_answers(entry: &Value) -> bool {
    match entry["type"].as_str() {
        Some("message") => matches!(entry["message"]["role"].as_str(), Some("user" | "assistant" | "toolResult")),
        Some("custom_message") => entry["customType"] == "cut-off-reply",
        _ => false,
    }
}

pub(crate) fn branch_entries_value(
    entries: &[Value],
    leaf: Option<Value>,
) -> impl Iterator<Item = &Value> {
    let mut cursor = leaf;
    let mut by_id: HashMap<_, _> = entries
        .iter()
        .filter(|entry| entry.has_key("id"))
        .map(|entry| (entry["id"].dump(), entry))
        .collect();
    std::iter::from_fn(move || {
        let id = cursor.take()?;
        if id.is_null() || id == false || id.as_f64() == Some(0.0) || id == "" {
            return None;
        }
        let entry = by_id.remove(&id.dump())?;
        cursor = Some(entry["parentId"].clone());
        Some(entry)
    })
}

pub fn resolved_labels(transcript: &[Value]) -> Value {
    let mut labels = Value::new_object();
    for entry in transcript.iter().filter(|e| e["type"] == "label") {
        let Some(target) = entry["targetId"].as_str() else {
            continue;
        };
        if entry["label"]
            .as_str()
            .is_some_and(|label| !label.is_empty())
        {
            labels[target] = entry.clone();
        } else {
            labels.remove(target);
        }
    }
    labels
}

// Labels apply across the whole session tree. Rebuild just the surviving labels
// after copying the conversation path so their old IDs cannot orphan children.
fn branched_entries(path: Vec<&Value>, transcript: &[Value]) -> Result<Vec<Value>, Error> {
    let mut result = Vec::with_capacity(path.len());
    let mut ids = HashSet::new();
    let mut parent = Value::Null;
    let mut skipped = Vec::new();
    let mut replacements: HashMap<String, Value> = HashMap::new();
    for entry in path.into_iter().rev() {
        let id = &entry["id"];
        if !entry.has_key("id") {
            return Err("Missing session entry id".into());
        }
        if entry["type"] == "label" {
            skipped.push(id.dump());
            continue;
        }
        for old in skipped.drain(..) {
            replacements.insert(old, id.clone());
        }
        let mut copy = entry.clone();
        copy["parentId"] = parent;
        if entry["type"] == "compaction"
            && entry["firstKeptEntryId"] != *id
            && let Some(replacement) = replacements.get(&entry["firstKeptEntryId"].dump())
        {
            copy["firstKeptEntryId"] = replacement.clone();
        }
        if let Some(id) = id.as_str() {
            ids.insert(id.to_owned());
        }
        parent = id.clone();
        result.push(copy);
    }

    let path_ids: HashSet<_> = result.iter().map(|entry| entry["id"].dump()).collect();
    let mut labels: Vec<Option<&Value>> = Vec::new();
    let mut label_positions = HashMap::new();
    for label in transcript.iter().filter(|entry| entry["type"] == "label") {
        let target = label["targetId"].dump();
        let value = &label["label"];
        let active =
            !value.is_null() && *value != false && *value != "" && value.as_f64() != Some(0.0);
        if let Some(&index) = label_positions.get(&target) {
            if active {
                labels[index] = Some(label);
            } else {
                labels[index] = None;
                label_positions.remove(&target);
            }
        } else if active {
            label_positions.insert(target, labels.len());
            labels.push(Some(label));
        }
    }
    for label in labels
        .into_iter()
        .flatten()
        .filter(|label| path_ids.contains(&label["targetId"].dump()))
    {
        let id = unique_entry_id(&mut ids)?;
        result.push(object! {"type":"label",id:id.as_str(),parentId:parent,targetId:label["targetId"].clone(),label:label["label"].clone(),timestamp:label["timestamp"].clone()});
        parent = id.into();
    }
    Ok(result)
}

/// The name an entry list gives the conversation, newest entry first.
fn last_name<'a>(mut newest_first: impl Iterator<Item = &'a Value>) -> Option<&'a str> {
    newest_first
        .find(|entry| entry["type"] == "session_info")
        .and_then(|entry| entry["name"].as_str())
        .map(trim_name)
        .filter(|name| !name.is_empty())
}

/// The worker retains its projected transcript while RPC commands share the append position
/// and the file writer. Only entries produced during this run are retained in the journal.
#[derive(Clone)]
pub(crate) struct RunJournal {
    pub(crate) start: usize,
    pub(crate) writer: std::sync::Arc<std::sync::Mutex<Session>>,
    /// The entries from before the run, for readers that need the whole conversation.
    before: std::sync::Arc<[Value]>,
}

impl RunJournal {
    /// The conversation's name, without copying the conversation.
    pub(crate) fn name<'a>(&'a self, writer: &'a Session) -> Option<&'a str> {
        last_name(writer.transcript.iter().rev().chain(self.before.iter().rev()))
    }

    /// The conversation so far, to read from: the entries from before the run and the run's own.
    pub(crate) fn whole(&self, writer: &Session) -> Session {
        let mut transcript = if writer.complete_transcript { Vec::new() } else { self.before.to_vec() };
        transcript.extend_from_slice(&writer.transcript);
        Session {
            journal: None,
            header: writer.header.clone(),
            ephemeral: true,
            complete_transcript: true,
            path: writer.path.clone(),
            transcript,
            pending: String::new(),
            leaf: writer.leaf.clone(),
            ids: HashSet::new(),
            size: 0,
            history: Vec::new(),
            damage: None,
            unanswered: Value::Null,
        }
    }

    /// Return entries the consumer has not synced yet. Before file recovery the
    /// writer contains only this run's tail; after recovery it contains the full
    /// transcript, so consumers must validate and offset from their current prefix.
    pub(crate) fn unsynced_entries<'a>(
        &self,
        current: &[Value],
        writer: &'a Session,
    ) -> Option<&'a [Value]> {
        let offset = if writer.complete_transcript {
            if writer.transcript.len() < current.len()
                || writer.transcript[..current.len()] != current[..]
            {
                return None;
            }
            current.len()
        } else {
            let synced = current.len().checked_sub(self.start)?;
            if synced > writer.transcript.len()
                || writer.transcript[..synced] != current[self.start..]
            {
                return None;
            }
            synced
        };
        (offset <= writer.transcript.len()).then(|| &writer.transcript[offset..])
    }
}

pub(crate) fn trim_name(name: &str) -> &str {
    name.trim_matches(typo::ecmascript_whitespace)
}

pub struct Session {
    journal: Option<RunJournal>,
    pub header: Value,
    ephemeral: bool,
    complete_transcript: bool,
    pub path: PathBuf,
    pub transcript: Vec<Value>,
    pending: String,
    leaf: Value,
    ids: HashSet<String>,
    size: u64,
    pub history: Vec<Value>,
    /// What to say when lines of the loaded file could not be read.
    pub damage: Option<String>,
    /// The request the loaded file ends with, when no reply to it was saved.
    unanswered: Value,
}
/// What a second Typo says that would write into a session another one works in.
pub(crate) const BUSY: &str = "Another Typo is still working in this session. When it is done, open it again with /resume. To go on now, use /new, or start Typo with --fork to work in a copy.";

/// Held while a run works in a session, so that a second Typo writes nothing into it: it would
/// repeat calls that have no result yet, and the first one's results could no longer be saved.
pub(crate) struct Working(PathBuf, File);

impl Working {
    pub(crate) fn is_for(&self, session: &Session) -> bool {
        session.working_file().is_ok_and(|path| path == self.0)
    }
}

/// The lock that stands for a session file.
fn working_file(session: &Path) -> Result<PathBuf, Error> {
    use std::hash::{Hash, Hasher};
    let mut name = std::hash::DefaultHasher::new();
    // The file of a new session does not exist yet, its folder does.
    let folder = session.parent().and_then(|folder| folder.canonicalize().ok());
    folder.map_or_else(|| session.to_path_buf(), |folder| folder.join(session.file_name().unwrap_or_default())).hash(&mut name);
    Ok(crate::resources::agent_dir()?.join("working").join(format!("{:016x}", name.finish())))
}

/// Whether another Typo works in the session at `session` at this moment.
pub(crate) fn busy_elsewhere(session: &Path) -> bool {
    let Ok(path) = working_file(session) else { return false };
    let mine = MINE.lock().unwrap_or_else(|e| e.into_inner());
    if mine.contains(&path) {
        return false;
    }
    // Shared, so that two that only ask do not take each other for a run.
    OpenOptions::new().read(true).open(&path).is_ok_and(|file| matches!(file.try_lock_shared(), Err(fs::TryLockError::WouldBlock)))
}

/// The locks this process holds. A second handle of the same process would not get past them.
static MINE: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

impl Drop for Working {
    fn drop(&mut self) {
        // The file stays: whoever opened it before it was removed would hold a lock nobody sees.
        // Unlocked while still on the list, or this process would take itself for another one.
        let _ = self.1.unlock();
        MINE.lock().unwrap_or_else(|e| e.into_inner()).retain(|path| *path != self.0);
    }
}

impl Session {
    fn working_file(&self) -> Result<PathBuf, Error> {
        working_file(&self.path)
    }
    /// `Ok(None)` when another run works in this session. Without a lock file nothing is refused.
    pub(crate) fn start_working(&self) -> Result<Option<Working>, Error> {
        // The lock is named after the real folder, which a link leads to once it exists.
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder)?;
        }
        let path = self.working_file()?;
        fs::create_dir_all(path.parent().unwrap_or(&path))?;
        let mut mine = MINE.lock().unwrap_or_else(|e| e.into_inner());
        let file = OpenOptions::new().create(true).truncate(false).write(true).open(&path)?;
        match file.try_lock() {
            Ok(()) => {
                mine.push(path.clone());
                Ok(Some(Working(path, file)))
            }
            Err(fs::TryLockError::WouldBlock) => Ok(None),
            Err(fs::TryLockError::Error(error)) => Err(error.into()),
        }
    }
    /// Whether another Typo works in this session at this moment.
    pub(crate) fn busy_elsewhere(&self) -> bool {
        !self.ephemeral && busy_elsewhere(&self.path)
    }
    pub(crate) fn is_saved(&self) -> bool {
        !self.ephemeral
    }
    pub(crate) fn begin_run_journal(&mut self) -> RunJournal {
        let writer = Self {
            journal: None,
            header: self.header.clone(),
            ephemeral: self.ephemeral,
            complete_transcript: false,
            path: self.path.clone(),
            transcript: Vec::new(),
            pending: std::mem::take(&mut self.pending),
            leaf: self.leaf.clone(),
            ids: std::mem::take(&mut self.ids),
            size: self.size,
            history: Vec::new(),
            damage: None,
            unanswered: Value::Null,
        };
        let journal = RunJournal {
            start: self.transcript.len(),
            before: self.transcript.as_slice().into(),
            writer: std::sync::Arc::new(std::sync::Mutex::new(writer)),
        };
        self.journal = Some(journal.clone());
        journal
    }
    fn sync_run_entries(&mut self, journal: &RunJournal, writer: &Session) {
        if let Some(entries) = journal.unsynced_entries(&self.transcript, writer) {
            self.transcript.extend_from_slice(entries);
        }
        self.leaf = writer.leaf.clone();
    }
    pub(crate) fn finish_run_journal(&mut self) {
        if let Some(journal) = self.journal.take() {
            let mut writer = journal.writer.lock().unwrap();
            self.sync_run_entries(&journal, &writer);
            self.pending = std::mem::take(&mut writer.pending);
            self.ids = std::mem::take(&mut writer.ids);
            self.size = writer.size;
        }
    }
    pub(crate) fn sync_run_journal(&mut self) {
        if let Some(journal) = self.journal.clone() {
            self.sync_run_entries(&journal, &journal.writer.lock().unwrap());
        }
    }
    /// Shared append position and file writer for threads that finish work while
    /// the owning agent is busy with another turn.
    pub(crate) fn run_journal(&self) -> Option<RunJournal> {
        self.journal.clone()
    }
    fn with_writer(
        &mut self,
        append: impl FnOnce(&mut Session) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let Some(journal) = self.journal.clone() else {
            return append(self);
        };
        let mut writer = journal.writer.lock().unwrap();
        if writer.size > 0
            && !writer.ephemeral
            && matches!(fs::symlink_metadata(&writer.path), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
        {
            let transcript = if writer.complete_transcript {
                if writer.transcript.len() < self.transcript.len()
                    || writer.transcript[..self.transcript.len()] != self.transcript[..]
                {
                    return Err("Cannot recover an inconsistent run journal".into());
                }
                writer.transcript.clone()
            } else {
                let synced = self
                    .transcript
                    .len()
                    .checked_sub(journal.start)
                    .ok_or("Run journal starts beyond the session transcript")?;
                if synced > writer.transcript.len()
                    || writer.transcript[..synced] != self.transcript[journal.start..]
                {
                    return Err("Cannot recover an incomplete run journal".into());
                }
                let mut transcript = self.transcript.clone();
                transcript.extend_from_slice(&writer.transcript[synced..]);
                transcript
            };
            if transcript_uses_freepi(&transcript, &writer.leaf) {
                let contents = freepi_recovery::encode_jsonl(&self.header, &transcript);
                writer.size =
                    freepi_recovery::restore_missing_file(&writer.path, contents.as_bytes())?;
                writer.pending.clear();
                writer.transcript = transcript;
                writer.complete_transcript = true;
            }
        }
        let result = append(&mut writer);
        self.sync_run_entries(&journal, &writer);
        result
    }
    pub fn boundary_preview(&self) -> Self {
        let mut branch: Vec<_> = self.branch_entries().cloned().collect();
        branch.reverse();
        Self {
            journal: None,
            header: self.header.clone(),
            ephemeral: true,
            complete_transcript: true,
            path: PathBuf::new(),
            ids: branch
                .iter()
                .filter_map(|e| e["id"].as_str().map(str::to_owned))
                .collect(),
            transcript: branch,
            pending: String::new(),
            leaf: self.leaf.clone(),
            size: 0,
            history: Vec::new(),
            damage: None,
            unanswered: Value::Null,
        }
    }
    pub fn memory(id: Option<&str>) -> Result<Self, Error> {
        Self::fresh(id, &env::current_dir()?, None, None)
    }
    pub(crate) fn open_or_create_at(path: &str) -> Result<Self, Error> {
        let cwd = env::current_dir()?;
        let path = crate::path_input::resolve(&cwd, &crate::path_input::normalize(path)?)?;
        match fs::metadata(&path) {
            Ok(metadata) if metadata.is_file() => Self::load(path),
            Ok(metadata) if metadata.is_dir() => {
                Err("EISDIR: illegal operation on a directory, read".into())
            }
            Ok(_) => Err(format!("Not a session file: {}", path.display()).into()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                Self::fresh(None, &cwd, None, Some(path))
            }
            Err(error) => Err(error.into()),
        }
    }
    pub(crate) fn accept_reopen_appends(&mut self, outgoing: &Self) {
        if same_file(&self.path, &outgoing.path)
            && self.header == outgoing.header
            && self.size < outgoing.size
            && outgoing.transcript.starts_with(&self.transcript)
        {
            // Keep the branch selected when the file was opened. The outgoing run
            // may have appended an aborted turn while the replacement waited.
            self.size = outgoing.size;
            self.ids.extend(outgoing.ids.iter().cloned());
        }
    }
    pub(crate) fn fresh(
        id: Option<&str>,
        cwd: &Path,
        directory: Option<&Path>,
        path: Option<PathBuf>,
    ) -> Result<Self, Error> {
        let header = header_for(id, cwd)?;
        let path = path.or_else(|| {
            directory.map(|dir| {
                let ts = header["timestamp"]
                    .as_str()
                    .unwrap()
                    .replace([':', '.'], "-");
                dir.join(format!("{ts}_{}.jsonl", header["id"]))
            })
        });
        let pending = if path.is_some() {
            format!("{header}\n")
        } else {
            String::new()
        };
        Ok(Self {
            journal: None,
            ephemeral: path.is_none(),
            complete_transcript: true,
            header,
            path: path.unwrap_or_default(),
            pending,
            leaf: Value::Null,
            ids: HashSet::new(),
            size: 0,
            transcript: vec![],
            history: vec![],
            damage: None,
            unanswered: Value::Null,
        })
    }
    pub fn successor(
        cwd: &Path,
        directory: Option<&Path>,
        parent: Option<&str>,
    ) -> Result<Self, Error> {
        let mut session = Self::fresh(None, cwd, directory, None)?;
        if let Some(parent) = parent {
            session.set_parent(parent);
        }
        Ok(session)
    }
    pub(crate) fn resolve_workspace(&self, fallback: &Path) -> Result<PathBuf, Error> {
        let Some(stored) = self.header["cwd"].as_str().filter(|s| !s.is_empty()) else {
            return Ok(fallback.to_owned());
        };
        crate::path_input::resolve(fallback, &crate::path_input::normalize(stored)?)
    }
    pub fn workspace(&self) -> Result<PathBuf, Error> {
        let fallback = env::current_dir()?;
        let cwd = self.resolve_workspace(&fallback)?;
        if !cwd.is_dir() {
            return Err(format!("Stored session working directory does not exist: {}\nSession file: {}\nCurrent working directory: {}",cwd.display(),self.path.display(),fallback.display()).into());
        }
        Ok(cwd)
    }
    /// The name, or else the first message, as in the list of saved sessions.
    pub(crate) fn title(&self) -> Option<String> {
        self.name().map(str::to_owned).or_else(|| {
            let entry = self.transcript.iter().find(|entry| entry["type"] == "message" && entry["message"]["role"] == "user")?;
            Some(crate::session_list::first_words(&entry["message"]["content"])).filter(|text| !text.is_empty())
        })
    }
    /// What this conversation is about, on one line: its name, or else what the first message
    /// of the current branch asks for.
    pub(crate) fn headline(&self) -> Option<String> {
        if let Some(name) = self.name() {
            return crate::session_list::one_line(name);
        }
        let first = self.branch_entries().filter(|entry| entry["type"] == "message" && entry["message"]["role"] == "user").last()?;
        let content = &first["message"]["content"];
        let text = content.as_str().map(str::to_owned)
            .unwrap_or_else(|| content.members().filter_map(|part| part["text"].as_str()).collect::<Vec<_>>().join(" "));
        crate::session_list::headline(&text)
    }
    pub fn name(&self) -> Option<&str> {
        last_name(self.transcript.iter().rev())
    }
    pub fn branch_entries(&self) -> impl Iterator<Item = &Value> {
        branch_entries_value(&self.transcript, Some(self.leaf.clone()))
    }
    pub fn branch_model(&self, is_virtual: impl Fn(&str, &str) -> bool) -> Option<(&str, &str)> {
        let mut branch = self.branch_entries();
        let model_change = |entry: &Value| entry["type"] == "model_change";
        fn selection(entry: &Value) -> Option<(&str, &str)> {
            entry["provider"].as_str().zip(entry["modelId"].as_str())
        }
        while let Some(entry) = branch.next() {
            if model_change(entry) {
                return selection(entry);
            }
            let message = &entry["message"];
            if message["role"] == "assistant"
                && message["api"] != "pi-virtual"
                && let Some(physical) = message["provider"].as_str().zip(message["model"].as_str())
            {
                return branch
                    .find(|entry| model_change(entry))
                    .and_then(selection)
                    .filter(|(provider, id)| is_virtual(provider, id))
                    .or(Some(physical));
            }
        }
        None
    }
    pub fn thinking(&self) -> Option<&str> {
        self.branch_entries()
            .find(|e| e["type"] == "thinking_level_change")
            .and_then(|e| e["thinkingLevel"].as_str())
    }
    pub fn projected_messages(&self) -> Result<Vec<Value>, Error> {
        let mut branch: Vec<_> = self.branch_entries().collect();
        branch.reverse();
        crate::session_message::project(branch)
    }
    pub fn set_parent(&mut self, parent: &str) {
        self.header["parentSession"] = parent.into();
        if !self.ephemeral {
            self.pending = format!("{}\n", self.header.dump());
        }
    }
    pub fn branch(&self, target: Option<&str>, cwd: &Path) -> Result<Self, Error> {
        self.branch_at(target.map(Value::from), cwd)
    }
    pub fn branch_at(&self, target: Option<Value>, cwd: &Path) -> Result<Self, Error> {
        Self::branch_from_value(
            cwd,
            &self.transcript,
            (!self.ephemeral).then_some(self.path.as_path()),
            target,
            None,
        )
    }
    pub(crate) fn branch_from_value(
        cwd: &Path,
        transcript: &[Value],
        source_file: Option<&Path>,
        target: Option<Value>,
        directory: Option<&Path>,
    ) -> Result<Self, Error> {
        if target.is_some()
            && let Some(path) = source_file
            && !path.try_exists()?
        {
            return Err(
                "This session has not been saved yet. Send a message before cloning or forking it."
                    .into(),
            );
        }
        let mut header = header_for(None, cwd)?;
        if let Some(path) = source_file {
            header["parentSession"] = std::path::absolute(path)?
                .to_string_lossy()
                .into_owned()
                .into();
        }
        let mut raw = header.dump();
        raw.push('\n');
        let parents: Vec<_> = branch_entries_value(transcript, target.clone()).collect();
        if parents.is_empty()
            && let Some(id) = target
        {
            return Err(format!("Entry {id} not found").into());
        }
        for e in branched_entries(parents, transcript)? {
            raw.push_str(&e.dump());
            raw.push('\n');
        }
        let path = if let Some(path) = source_file {
            let ts = header["timestamp"]
                .as_str()
                .unwrap()
                .replace([':', '.'], "-");
            directory
                .or_else(|| path.parent())
                .unwrap_or_else(|| Path::new(""))
                .join(format!("{ts}_{}.jsonl", header["id"]))
        } else {
            PathBuf::new()
        };
        let mut branch = Self::from_raw(path, raw.as_bytes())?;
        branch.ephemeral = source_file.is_none();
        branch.size = 0;
        if source_file.is_some() {
            branch.pending = raw;
            if branch.transcript.iter().any(|e| {
                e["type"] == "message"
                    && matches!(e["message"]["role"].as_str(), Some("user" | "assistant"))
            }) {
                branch.flush()?;
            }
        }
        Ok(branch)
    }
    pub fn select_model(&mut self, p: &str, id: &str) -> Result<(), Error> {
        self.with_writer(|writer| {
            writer.stage_entry(
                object! {"type":"model_change",provider:p,modelId:id},
                writer.size > 0,
            )
        })
    }
    pub fn record_thinking(&mut self, level: &str) -> Result<(), Error> {
        self.with_writer(|writer| {
            writer.stage_entry(
                object! {"type":"thinking_level_change",thinkingLevel:level},
                writer.size > 0,
            )
        })
    }
    pub fn rename(&mut self, name: &str) -> Result<(), Error> {
        self.with_writer(|writer| {
            let name = trim_name(name)
                .split(['\r', '\n'])
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            writer.stage_entry(object! {"type":"session_info",name:name}, writer.size > 0)
        })
    }
    pub fn validate(args: &Args) -> Result<(), Error> {
        if args.fork.as_ref().is_some_and(|value| !value.is_empty()) {
            let conflicts = [
                (
                    args.session.as_ref().is_some_and(|value| !value.is_empty()),
                    "--session",
                ),
                (args.continue_session, "--continue"),
                (args.resume, "--resume"),
                (args.no_session, "--no-session"),
            ]
            .into_iter()
            .filter_map(|(set, name)| set.then_some(name))
            .collect::<Vec<_>>();
            if !conflicts.is_empty() {
                return Err(
                    format!("--fork cannot be combined with {}", conflicts.join(", ")).into(),
                );
            }
        }
        if let Some(id) = &args.session_id {
            let conflicts = [
                (
                    args.session.as_ref().is_some_and(|value| !value.is_empty()),
                    "--session",
                ),
                (args.continue_session, "--continue"),
                (args.resume, "--resume"),
            ]
            .into_iter()
            .filter_map(|(set, name)| set.then_some(name))
            .collect::<Vec<_>>();
            if !conflicts.is_empty() {
                return Err(format!(
                    "--session-id cannot be combined with {}",
                    conflicts.join(", ")
                )
                .into());
            }
            Self::check_id(id)?;
        }
        Ok(())
    }
    /// An id becomes part of a file name, so it cannot name a path.
    pub(crate) fn check_id(id: &str) -> Result<(), Error> {
        if !id.starts_with(|c: char| c.is_ascii_alphanumeric())
            || !id.ends_with(|c: char| c.is_ascii_alphanumeric())
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            return Err("Session id must be non-empty, contain only alphanumeric characters, '-', '_', and '.', and start and end with an alphanumeric character".into());
        }
        Ok(())
    }
    pub fn directory(args: &Args, cwd: &str) -> Result<PathBuf, Error> {
        Ok(
            if let Some(d) = args.session_dir.as_deref().filter(|d| !d.is_empty()) {
                crate::path_input::normalize(d)?
            } else if let Some(d) = env::var("TYPO_SESSION_DIR")
                .ok()
                .filter(|d| !d.is_empty())
                .or_else(|| {
                    env::var("PI_CODING_AGENT_SESSION_DIR")
                        .ok()
                        .filter(|d| !d.is_empty())
                })
            {
                crate::path_input::normalize(&d)?
            } else {
                Self::default_directory(cwd)?
            },
        )
    }
    fn default_directory(cwd: &str) -> Result<PathBuf, Error> {
        Ok(project_directory(&crate::resources::agent_dir()?, cwd))
    }
    pub(crate) fn discovery_directory<'a>(
        args: &Args,
        cwd: &'a Path,
    ) -> Result<(PathBuf, Option<&'a Path>), Error> {
        let cwd_text = cwd.to_string_lossy();
        let directory = crate::path_input::resolve(cwd, &Self::directory(args, &cwd_text)?)?;
        let filter = if crate::session_list::custom_directory(args) {
            let default = crate::path_input::resolve(cwd, &Self::default_directory(&cwd_text)?)?;
            (directory != default).then_some(cwd)
        } else {
            None
        };
        Ok((directory, filter))
    }
    /// Resolve an ID before opening it so a match from another project can be forked with consent.
    pub(crate) fn resolve_selector(
        args: &Args,
        cwd: &Path,
        query: &str,
    ) -> Result<Option<(PathBuf, Option<String>)>, Error> {
        let (local, cwd_filter) = Self::discovery_directory(args, cwd)?;
        if let Some(path) = discover(&local, cwd_filter, Some(query), true)? {
            return Ok(Some((path, None)));
        }
        if let Some(matched) = crate::session_list::lookup(args, cwd, false, query)? {
            return Ok(Some((matched.path, None)));
        }
        Ok(crate::session_list::lookup(args, cwd, true, query)?
            .map(|matched| (matched.path, Some(matched.cwd))))
    }
    pub fn open(args: &Args) -> Result<Option<Self>, Error> {
        Self::validate(args)?;
        if args.no_session {
            return Ok(None);
        }
        let cwd = env::current_dir()?.to_string_lossy().into_owned();
        let cwd_path = Path::new(&cwd);
        let (dir, cwd_filter) = Self::discovery_directory(args, cwd_path)?;
        let selector = args.fork.as_deref().or(args.session.as_deref());
        let explicit = selector
            .filter(|p| p.ends_with(".jsonl") || p.contains(['/', '\\']))
            .map(|p| crate::path_input::resolve(cwd_path, &crate::path_input::normalize(p)?))
            .transpose()?;
        let mut path = explicit.clone();
        if let Some(target) = args.session_id.as_deref().filter(|_| args.fork.is_some())
            && discover(&dir, cwd_filter, Some(target), true)?.is_some()
        {
            return Err(format!("Session already exists with id '{target}'").into());
        }
        if path.is_none()
            && (selector.is_some() || args.session_id.is_some() || args.continue_session)
        {
            path = discover(
                &dir,
                cwd_filter,
                selector.or(args.session_id.as_deref()),
                selector.is_none(),
            )?;
            if path.is_none()
                && let Some(selector) = selector
            {
                return Err(format!("No session found matching '{selector}'").into());
            }
        }
        let session = if args.fork.is_some() {
            let source =
                crate::path_input::resolve(cwd_path, &path.ok_or("Fork source not found")?)?;
            let mut fork = match Self::read_export(source.clone()) {
                Ok(fork) => fork,
                Err(error)
                    if error.is::<InvalidSessionHeader>()
                        || error
                            .downcast_ref::<std::io::Error>()
                            .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
                {
                    return Err(format!(
                        "Cannot fork: source session file is empty or invalid: {}",
                        source.display()
                    )
                    .into());
                }
                Err(error) => return Err(error),
            };
            let id = args.session_id.clone().map(Ok).unwrap_or_else(uuid)?;
            let ts = timestamp(millis());
            let h = object! {"type":"session",version:3,id:id.as_str(),timestamp:ts.as_str(),cwd:cwd,parentSession:source.to_string_lossy().as_ref()};
            fork.path = dir.join(format!("{}_{id}.jsonl", ts.replace([':', '.'], "-")));
            fork.header = h.clone();
            fork.pending = h.dump();
            fork.pending.push('\n');
            for entry in &fork.transcript {
                fork.pending.push_str(&entry.dump());
                fork.pending.push('\n');
            }
            fork.size = 0;
            fork.flush()?;
            fork
        } else if let Some(p) = path.filter(|p| p.exists()) {
            if p.is_dir() {
                return Err("EISDIR: illegal operation on a directory, read".into());
            }
            Self::load(p)?
        } else {
            Self::fresh(args.session_id.as_deref(), cwd_path, Some(&dir), explicit)?
        };
        Ok(Some(session))
    }

    pub fn navigate(&mut self, leaf: Option<&str>, summary: Option<Value>) -> Result<(), Error> {
        self.with_writer(|writer| {
            if leaf.is_some_and(|id| !writer.ids.contains(id)) {
                return Err("Unknown session tree entry".into());
            }
            let previous = std::mem::replace(&mut writer.leaf, leaf.into());
            if let Some(entry) = summary
                && let Err(error) = writer.append_entry(entry)
            {
                writer.leaf = previous;
                return Err(error);
            }
            Ok(())
        })?;
        self.history = self.projected_messages()?;
        Ok(())
    }

    pub fn leaf_id(&self) -> &Value {
        &self.leaf
    }
    pub fn import(
        source: &Path,
        directory: &Path,
        mut allow: impl FnMut(&Path) -> Result<bool, Error>,
    ) -> Result<Option<Self>, Error> {
        let source = source
            .canonicalize()
            .map_err(|e| format!("{}: {e}", source.display()))?;
        fs::create_dir_all(directory)?;
        let directory = directory.canonicalize()?;
        if source.parent() == Some(&directory) {
            return if allow(&source)? {
                Self::load(source).map(Some)
            } else {
                Ok(None)
            };
        }
        let name = source.file_name().ok_or("Missing session filename")?;
        let stem = source.file_stem().unwrap_or(name);
        let mut destination = directory.join(name);
        for suffix in 1u64.. {
            if !destination.try_exists()? {
                if !allow(&destination)? {
                    return Ok(None);
                }
                if let Some(imported) = Self::copy_import(&source, &destination, &directory)? {
                    return Ok(Some(imported));
                }
            }
            let mut next = stem.to_os_string();
            next.push(format!("-{suffix}"));
            if let Some(extension) = source.extension() {
                next.push(".");
                next.push(extension);
            }
            destination = directory.join(next);
        }
        unreachable!()
    }

    fn copy_import(
        source: &Path,
        destination: &Path,
        directory: &Path,
    ) -> Result<Option<Self>, Error> {
        let temporary = directory.join(format!(".import-{}.tmp", uuid()?));
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut output = options.open(&temporary)?;
        let result = (|| {
            std::io::copy(&mut File::open(source)?, &mut output)?;
            output.sync_all()?;
            drop(output);
            // The user chose `source`; the copy being read is gone by the time they look.
            let mut imported = Self::load(temporary.clone()).map_err(|error| {
                error.to_string().replace(&temporary.display().to_string(), &source.display().to_string())
            })?;
            match fs::hard_link(&temporary, destination) {
                Ok(()) => {
                    imported.path = destination.to_owned();
                    // Loading kept the lines it could not read beside the temporary copy.
                    let kept = temporary.with_extension("jsonl.damaged");
                    if kept.try_exists()? {
                        let beside = destination.with_extension("jsonl.damaged");
                        // A file of that name is from an earlier session: leave both.
                        let beside = if beside.try_exists()? { kept.clone() } else { fs::rename(&kept, &beside)?; beside };
                        let name = |path: &Path| path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                        imported.damage = imported.damage.map(|said| said.replace(&name(&kept), &name(&beside)));
                    }
                    Ok(Some(imported))
                }
                // Windows reports an existing destination as PermissionDenied
                // (os error 5) instead of AlreadyExists. A destination that
                // appeared during the import is a collision, not a failure.
                Err(e)
                    if e.kind() == std::io::ErrorKind::AlreadyExists
                        || (cfg!(windows)
                            && e.kind() == std::io::ErrorKind::PermissionDenied
                            && destination.try_exists().unwrap_or(false)) =>
                {
                    Ok(None)
                }
                Err(e) => Err(e.into()),
            }
        })();
        fs::remove_file(temporary)?;
        result
    }
    pub fn read_export(path: PathBuf) -> Result<Self, Error> {
        regular_file(&path)?;
        let raw = fs::read(&path)?;
        let upgraded = migrate(&raw)?;
        Self::from_raw(
            path,
            upgraded.as_ref().map_or(raw.as_slice(), |s| s.as_bytes()),
        )
    }
    pub(crate) fn load(path: PathBuf) -> Result<Self, Error> {
        regular_file(&path)?;
        let raw = fs::read(&path).map_err(|error| at(&path, error))?;
        if raw.is_empty() {
            // An explicitly selected empty file already exists, so initialize it under its lock.
            let mut file = OpenOptions::new().write(true).open(&path)?;
            file.lock()?;
            if file.metadata()?.len() != 0 {
                return Err("Session changed during initialization".into());
            }
            let header = format!("{}\n", memory_header(None)?.dump());
            file.write_all(header.as_bytes())?;
            file.sync_data()?;
            return Self::from_raw(path, header.as_bytes());
        }
        let upgraded = migrate(&raw).map_err(|error| {
            if error.is::<InvalidSessionHeader>() {
                format!("Session file is not a valid pi session: {}", path.display()).into()
            } else {
                error
            }
        })?;
        let Some(upgraded) = upgraded else {
            let mut session = Self::from_raw(path, &raw)?;
            if !session.pending.is_empty() {
                // A file that cannot be written still opens for reading. The missing newline
                // stays queued, and the next save reports why it cannot be written.
                let _ = session.flush();
            }
            return Ok(session);
        };
        let mut session = Self::from_raw(path.clone(), upgraded.as_bytes())?;
        // The upgrade rewrites the file, so lines it cannot read are kept in a copy.
        let lost = raw.split(|b| *b == b'\n').filter(|line| !line.iter().all(u8::is_ascii_whitespace) && parse_entry(line).is_none()).count();
        if lost > 0 {
            let copy = path.with_extension("jsonl.damaged");
            fs::copy(&path, &copy).map_err(|error| at(&copy, error))?;
            session.damage = Some(format!(
                "{} of this session could not be read. The rest was kept; the old file is saved as {}.",
                lines(lost),
                copy.file_name().unwrap_or_default().to_string_lossy()
            ));
        }
        let original = File::open(&path)?;
        original.lock()?;
        #[cfg(windows)]
        let current = {
            // LockFileEx denies reads through a second handle, including our own.
            // Check that the path still names the locked file after waiting for it.
            let named = File::open(&path)?;
            let identity = |file: &File| -> std::io::Result<_> {
                let info = winapi_util::file::information(file)?;
                Ok((info.volume_serial_number(), info.file_index()))
            };
            if identity(&named)? != identity(&original)? {
                return Err("Session changed during migration".into());
            }
            let mut bytes = Vec::with_capacity(raw.len());
            (&original).read_to_end(&mut bytes)?;
            bytes
        };
        #[cfg(not(windows))]
        let current = fs::read(&path)?;
        if current != raw {
            return Err("Session changed during migration".into());
        }
        // Through a link, the file it leads to is replaced, so that the link stays.
        let target = path.canonicalize()?;
        let temporary = target.with_extension(format!("{}.tmp", uuid()?));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&temporary)?;
        let result = (|| -> std::io::Result<()> {
            file.set_permissions(original.metadata()?.permissions())?;
            file.write_all(upgraded.as_bytes())?;
            file.sync_all()?;
            fs::rename(&temporary, &target)
        })();
        if let Err(e) = result {
            let _ = fs::remove_file(temporary);
            return Err(e.into());
        }
        Ok(session)
    }
    fn from_raw(path: PathBuf, raw: &[u8]) -> Result<Self, Error> {
        let mut skipped_corrupt = 0usize;
        let mut records = raw.split(|b| *b == b'\n').filter_map(|line| {
            if let Some(entry) = parse_entry(line) {
                Some(entry)
            } else {
                if !line.iter().all(|b| b.is_ascii_whitespace()) {
                    skipped_corrupt += 1;
                }
                None
            }
        });
        let h = records.next().ok_or("Empty or invalid session file")?;
        if !valid_header(&h) || !h["version"].as_f64().is_some_and(|version| version >= 3.0) {
            return Err("Expected Pi v3 or newer session file".into());
        }
        let mut entries = HashMap::new();
        let mut transcript = Vec::new();
        let mut leaf = Value::Null;
        for e in records {
            let id = e["id"].as_str().map(str::to_owned);
            leaf = e["id"].clone();
            let index = transcript.len();
            transcript.push(e);
            if let Some(id) = id {
                entries.insert(id, index);
            }
        }
        let mut cut = false;
        let mut ancestry: Vec<_> = branch_entries_value(&transcript, Some(leaf.clone())).collect();
        if let Some(last) = ancestry.last() {
            let parent = &last["parentId"];
            if !parent.is_null() && parent != false && parent.as_f64() != Some(0.0) && parent != ""
            {
                if ancestry.iter().any(|entry| entry["id"] == *parent) {
                    return Err(format!(
                        "Cycle in session tree: {} cannot be opened because its history loops. Start a new session with /new, or run typo without --session or -c.",
                        path.display()
                    )
                    .into());
                }
                if skipped_corrupt > 0 {
                    cut = true;
                    eprintln!(
                        "Warning: session {} skipped {skipped_corrupt} malformed JSONL line(s); branch ancestry stopped at missing parent {}.",
                        path.display(),
                        parent.dump()
                    );
                }
            }
        }
        // Typo was killed or crashed before the reply was saved.
        let unanswered = ancestry
            .iter()
            .find(|entry| asks_or_answers(entry))
            .filter(|entry| entry["message"]["role"] == "user")
            .map_or(Value::Null, |entry| entry["id"].clone());
        ancestry.reverse();
        let history = session_message::project(ancestry)?;
        let damage = (skipped_corrupt > 0).then(|| {
            let kept = if cut { "Messages before the damage are not shown" } else { "The rest was kept" };
            format!("{} of this session could not be read. {kept}; the file was not rewritten.", lines(skipped_corrupt))
        });
        Ok(Self {
            journal: None,
            path,
            size: raw.len() as u64,
            transcript,
            header: h,
            ephemeral: false,
            complete_transcript: true,
            pending: if raw.ends_with(b"\n") {
                String::new()
            } else {
                "\n".into()
            },
            ids: entries.into_keys().collect(),
            leaf,
            history,
            damage,
            unanswered,
        })
    }
    fn stage(&mut self, mut entry: Value, identity: Option<(String, String)>) -> Result<(), Error> {
        let now = millis();
        let (id, recorded_at) = if let Some((id, timestamp)) = identity {
            if !self.ids.insert(id.clone()) {
                return Err("Duplicate extension entry ID".into());
            }
            (id, timestamp)
        } else {
            (unique_entry_id(&mut self.ids)?, timestamp(now))
        };
        entry["id"] = id.clone().into();
        entry["parentId"] = self.leaf.clone();
        if entry["type"] == "compaction"
            && entry["fromHook"] == true
            && entry["firstKeptEntryId"].is_null()
        {
            entry["firstKeptEntryId"] = id.clone().into();
        }
        entry["timestamp"] = recorded_at.into();
        if entry["type"] == "compaction" && entry["systemMessage"]["role"] == "system" {
            entry["systemMessage"]["timestamp"] = now.into();
        }
        self.leaf = id.into();
        if !self.ephemeral {
            self.pending.push_str(&entry.dump());
            self.pending.push('\n');
        }
        self.transcript.push(entry);
        Ok(())
    }
    pub fn append_entry(&mut self, entry: Value) -> Result<(), Error> {
        self.with_writer(|writer| writer.stage_entry(entry, true))
    }
    pub(crate) fn append_custom(&mut self, custom_type: &str, data: Value) -> Result<(), Error> {
        self.append_entry(object! {
            "type": "custom",
            customType: custom_type,
            data: data,
        })
    }
    pub(crate) fn append_custom_message(&mut self, message: &Value) -> Result<(), Error> {
        let mut entry = message.clone();
        entry.remove("role");
        entry["type"] = "custom_message".into();
        // The user's own `/workflow run`, or an `/undo` that changed files, is work done, like a
        // message: it starts the file.
        let starts = matches!(entry["customType"].as_str(), Some("undo" | "workflow"));
        self.with_writer(|writer| writer.stage_entry(entry, starts || writer.size > 0))
    }
    pub(crate) fn append_extension_entry(&mut self, mut entry: Value) -> Result<(), Error> {
        // A late `appendEntry` names the session the extension saw: never write it
        // into another one.
        // ponytail: no branch check; a run journal holds only the entries added since
        // the turn began, so it cannot tell which branch a parent is on. An entry left
        // waiting while idle lands on the branch current when it is written.
        let expect = entry.remove("expect");
        if let Some(id) = expect["sessionId"].as_str()
            && self.header["id"].as_str() != Some(id)
        {
            return Err("The session changed before this entry could be written".into());
        }
        let id = entry["id"]
            .as_str()
            .filter(|value| value.len() == 8 && value.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or("Invalid extension entry ID")?
            .to_owned();
        let timestamp = entry["timestamp"]
            .as_str()
            .ok_or("Missing extension entry timestamp")?
            .to_owned();
        self.with_writer(|writer| {
            match entry["type"].as_str() {
                Some("custom") if entry["customType"].is_string() => {}
                Some("session_info") if entry["name"].is_string() => {}
                Some("label") => {
                    let target = entry["targetId"].as_str().ok_or("Missing label target")?;
                    if !writer.ids.contains(target) {
                        return Err(format!("Entry {target} not found").into());
                    }
                    if entry.has_key("label") && !entry["label"].is_string() {
                        return Err("Invalid entry label".into());
                    }
                }
                _ => return Err("Invalid extension entry".into()),
            }
            writer.stage_entry_with_identity(entry, writer.size > 0, Some((id, timestamp)))
        })
    }
    fn stage_entry(&mut self, entry: Value, persist: bool) -> Result<(), Error> {
        self.stage_entry_with_identity(entry, persist, None)
    }
    fn stage_entry_with_identity(
        &mut self,
        entry: Value,
        persist: bool,
        identity: Option<(String, String)>,
    ) -> Result<(), Error> {
        let previous = self.leaf.clone();
        let pending = self.pending.len();
        self.stage(entry, identity)?;
        if persist
            && !self.ephemeral
            && let Err(error) = self.flush()
        {
            self.ids.remove(self.leaf.as_str().unwrap());
            self.leaf = previous;
            self.transcript.pop();
            self.pending.truncate(pending);
            return Err(error);
        }
        Ok(())
    }
    pub fn omit_last_attempt(&mut self) -> Result<(), Error> {
        // Turn-end extensions may have appended drafts after the failed response.
        let id = self
            .branch_entries()
            .find(|entry| entry["message"]["role"] == "assistant")
            .map(|entry| entry["id"].clone())
            .ok_or("Missing failed assistant message")?;
        self.append_entry(object! {"type":"context_edit",targetId:id,replacement:Value::Null})
    }
    /// Whether the newest reply was stopped after `ms` (Unix time).
    pub(crate) fn stopped_since(&self, ms: u64) -> bool {
        self.branch_entries()
            .find(|entry| matches!(entry["message"]["role"].as_str(), Some("user" | "assistant" | "toolResult")))
            .is_some_and(|entry| {
                entry["message"]["stopReason"] == "aborted" && entry["timestamp"].as_str().is_some_and(|at| *at >= *timestamp(ms))
            })
    }
    /// The hidden note the next message carries when the last request was stopped, or
    /// its reply was lost to an error: neither attempt is replayed to the model, which
    /// would otherwise take the request up again or know nothing of what was said.
    /// Only text is carried, so a half-made tool call is never run or replayed.
    pub(crate) fn cut_off_note(&self) -> Option<Value> {
        const CLOSED: &str = "Note from Typo, not written by the user: Typo was closed before the previous request finished. The user did not stop it. Do not continue it unless asked.";
        let note = |content: String| object! {customType:"cut-off-reply",display:false,content:content};
        if !self.unanswered.is_null()
            && self.branch_entries().find(|entry| asks_or_answers(entry)).is_some_and(|entry| entry["id"] == self.unanswered)
        {
            return Some(note(CLOSED.to_owned()));
        }
        let mut attempts = self
            .branch_entries()
            .filter(|entry| asks_or_answers(entry))
            .map(|entry| &entry["message"])
            .take_while(|message| message["role"] == "assistant")
            .peekable();
        let closed = self
            .branch_entries()
            .take_while(|entry| entry["message"]["role"] != "assistant")
            .any(|entry| entry["customType"] == CLOSED_ENTRY);
        let content = match attempts.peek()?["stopReason"].as_str()? {
            "aborted" if closed => CLOSED.to_owned(),
            "aborted" => "Note from Typo: the user stopped the previous request before it finished. Do not continue it unless asked.".to_owned(),
            "error" => {
                let text = attempts
                    .take_while(|message| matches!(message["stopReason"].as_str(), Some("error" | "aborted")))
                    .map(crate::session_message::user_text)
                    .find(|text| !text.trim().is_empty())?;
                format!("Note from Typo, not written by the user: an error cut off your previous reply. This is as much of your reply as the user saw:\n\n{text}")
            }
            _ => return None,
        };
        Some(note(content))
    }
    /// The hidden note that tells the model what closing Typo stopped, until a message
    /// has carried it once.
    pub(crate) fn closed_agents_note(&self) -> Option<Value> {
        let since: Vec<_> = self
            .branch_entries()
            .take_while(|entry| entry["customType"] != "agents-stopped-note")
            .collect();
        let short = |text: &Value, most: usize| text.as_str().unwrap_or_default().chars().take(most).collect::<String>();
        let agents: Vec<String> = since
            .iter()
            .filter(|entry| entry["customType"] == crate::subagent::STOPPED_ENTRY)
            .flat_map(|entry| entry["data"]["records"].members())
            .map(|agent| {
                let said = if agent["status"] == "completed" {
                    format!(" It had finished and answered: {}", short(&agent["finalOutput"], 2000))
                } else if agent["status"] == "failed" {
                    format!(" It had failed: {}", short(&agent["error"], 500))
                } else {
                    " It was stopped and did not finish.".into()
                };
                format!("- {}: {}\n {said}", agent["id"].as_str().unwrap_or_default(), short(&agent["task"], 200))
            })
            .collect();
        let commands: Vec<String> = since
            .iter()
            .filter(|entry| entry["customType"] == STOPPED_COMMANDS_ENTRY)
            .flat_map(|entry| entry["data"].members())
            .map(|command| format!("- {}", short(command, 200)))
            .collect();
        let parts: Vec<String> = [
            ("Typo closed this conversation before you had the results of these agents", agents),
            ("Closing Typo stopped these background commands, so they are no longer running", commands),
        ]
        .into_iter()
        .filter(|(_, lines)| !lines.is_empty())
        .map(|(title, lines)| format!("{title}:\n{}", lines.join("\n")))
        .collect();
        (!parts.is_empty()).then(|| {
            let content = format!("Note from Typo, not written by the user: {}", parts.join("\n"));
            object! {customType:"agents-stopped-note",display:false,content:content}
        })
    }
    pub fn record(&mut self, msg: &Value) -> Result<(), Error> {
        self.with_writer(|writer| {
            let persist =
                writer.size != 0 || matches!(msg["role"].as_str(), Some("user" | "assistant"));
            writer.stage_entry(object! {"type":"message",message:msg.clone()}, persist)
        })
    }
    fn flush(&mut self) -> Result<(), Error> {
        // A new name is taken in by the other Typo, see `adopt_renames`.
        let renames = || self.pending.lines().all(|line| line.is_empty() || json::parse(line).is_ok_and(|e| e["type"] == "session_info"));
        if self.size > 0 && self.busy_elsewhere() && !renames() {
            return Err(BUSY.into());
        }
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|error| at(parent, error))?
        }
        let mut options = OpenOptions::new();
        // Windows cannot lock an append-only handle. Seek while holding the
        // lock so validation and the following write use the same end offset.
        options.read(true).write(true);
        if self.size == 0 {
            options.create_new(true);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.append(true).mode(0o600);
        }
        let mut file = match options.open(&self.path) {
            Ok(file) => file,
            Err(error)
                if self.size > 0
                    && self.complete_transcript
                    && transcript_uses_freepi(&self.transcript, &self.leaf)
                    && error.kind() == std::io::ErrorKind::NotFound =>
            {
                let contents = freepi_recovery::encode_jsonl(&self.header, &self.transcript);
                let recovered_size =
                    freepi_recovery::restore_missing_file(&self.path, contents.as_bytes())?;
                self.size = recovered_size;
                self.pending.clear();
                return Ok(());
            }
            Err(error) => return Err(at(&self.path, error).into()),
        };
        file.lock()?;
        if file.seek(SeekFrom::End(0))? != self.size {
            self.adopt_renames(&mut file)?;
        }
        if let Err(error) = file
            .write_all(self.pending.as_bytes())
            .and_then(|()| file.sync_data())
        {
            // Undo a partial write while still locked, or no later save can succeed.
            let _ = if self.size == 0 {
                fs::remove_file(&self.path)
            } else {
                file.set_len(self.size)
            };
            return Err(error.into());
        }
        self.size += self.pending.len() as u64;
        self.pending.clear();
        Ok(())
    }
    /// Another process may rename an open session from `/resume`. Take in those
    /// lines and keep the current branch; any other appended data is a conflict.
    fn adopt_renames(&mut self, file: &mut fs::File) -> Result<(), Error> {
        const CONFLICT: &str = "Session changed in another process";
        let mut added = Vec::new();
        file.seek(SeekFrom::Start(self.size))?;
        file.read_to_end(&mut added)?;
        let added = String::from_utf8(added).map_err(|_| CONFLICT)?;
        if !added.ends_with('\n') {
            return Err(CONFLICT.into());
        }
        let renames = added
            .lines()
            .map(|line| {
                json::parse(line)
                    .ok()
                    .filter(|e| e["type"] == "session_info" && e["id"].is_string())
            })
            .collect::<Option<Vec<_>>>()
            .ok_or(CONFLICT)?;
        // They precede the entries still waiting to be written.
        let waiting = self.pending.lines().filter(|line| !line.is_empty()).count();
        let at = self.transcript.len().saturating_sub(waiting);
        self.ids
            .extend(renames.iter().filter_map(|e| e["id"].as_str().map(str::to_owned)));
        self.transcript.splice(at..at, renames);
        self.size += added.len() as u64;
        Ok(())
    }
}

/// Whether two paths name one file, however each was spelled.
pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

#[cfg(test)]
mod discovery_tests {
    #[test]
    fn branched_labels_keep_map_order_after_updates_and_removals() {
        use super::*;
        let entries = vec![
            object! {type:"message",id:42,parentId:Value::Null},
            object! {type:"message",id:"42",parentId:42},
            object! {type:"label",id:"l1",targetId:42,label:"old"},
            object! {type:"label",id:"l2",targetId:"42",label:"string"},
            object! {type:"label",id:"l3",targetId:42,label:"updated"},
            object! {type:"label",id:"l4",targetId:42,label:Value::Null},
            object! {type:"label",id:"l5",targetId:42,label:"restored"},
        ];
        let branched = branched_entries(vec![&entries[1], &entries[0]], &entries).unwrap();
        let labels: Vec<_> = branched
            .iter()
            .filter(|entry| entry["type"] == "label")
            .collect();
        assert_eq!(labels.len(), 2);
        assert_eq!(labels[0]["targetId"], "42");
        assert_eq!(labels[0]["label"], "string");
        assert_eq!(labels[1]["targetId"], 42);
        assert_eq!(labels[1]["label"], "restored");
        assert_eq!(labels[1]["parentId"], labels[0]["id"]);
    }

    #[test]
    fn branch_uses_latest_duplicate_even_when_records_are_out_of_order() {
        use super::*;
        let entries = vec![
            object! {id:"root",parentId:Value::Null,value:"old"},
            object! {id:"child",parentId:"root"},
            object! {id:"root",parentId:Value::Null,value:"new"},
            object! {id:"leaf",parentId:"child"},
        ];
        let branch: Vec<_> = branch_entries(&entries, Some("leaf")).collect();
        assert_eq!(branch.len(), 3);
        assert_eq!(branch[2]["value"], "new");
    }
    use super::*;

    #[test]
    fn session_header_uses_conventional_windows_paths() {
        for (canonical, stored) in [
            (r"\\?\C:\work", r"C:\work"),
            (r"\\?\UNC\server\share\work", r"\\server\share\work"),
            (r"C:\work", r"C:\work"),
            (r"\\server\share\work", r"\\server\share\work"),
            (r"\\?\Volume{abcd}\work", r"\\?\Volume{abcd}\work"),
        ] {
            assert_eq!(
                crate::path_input::canonical_windows_path(canonical).as_ref(),
                stored,
                "{canonical}"
            );
            #[cfg(windows)]
            assert_eq!(
                header_for(Some("path"), Path::new(canonical)).unwrap()["cwd"],
                stored
            );
        }
    }

    #[test]
    fn the_headline_is_of_the_branch_in_use() {
        let mut session = Session::memory(None).unwrap();
        assert_eq!(session.headline(), None);
        let ask = |session: &mut Session, text: &str| {
            session.append_entry(object! {"type":"message","message":{role:"user",content:[{"type":"text",text:text}]}}).unwrap();
        };
        ask(&mut session, "Fix login");
        ask(&mut session, "and logout");
        assert_eq!(session.headline().as_deref(), Some("Fix login"));
        session.navigate(None, None).unwrap();
        assert_eq!(session.headline(), None);
        ask(&mut session, "Build search");
        assert_eq!(session.headline().as_deref(), Some("Build search"));
        session.rename("My name").unwrap();
        assert_eq!(session.headline().as_deref(), Some("My name"));
    }

    #[test]
    fn blank_session_info_clears_the_previous_title() {
        let mut session = Session::memory(None).unwrap();
        session.rename("First title").unwrap();
        session
            .append_entry(object! { "type":"session_info",name:"  " })
            .unwrap();
        assert_eq!(session.name(), None);
    }

    #[test]
    fn recreates_a_disappeared_session_from_header_and_transcript() {
        let root = std::env::temp_dir().join(uuid().unwrap());
        fs::create_dir(&root).unwrap();
        let sessions = root.join("sessions");
        let mut session = Session::fresh(None, &root, Some(&sessions), None).unwrap();
        session
            .record(&object! {role:"user",content:"before deletion"})
            .unwrap();
        session
            .append_entry(object! {
                type:"model_change",
                provider:"free-pi",
                modelId:"deepseek/deepseek-v4-flash"
            })
            .unwrap();
        let path = session.path.clone();
        fs::remove_file(&path).unwrap();
        session
            .record(&object! {role:"assistant",content:"after recovery"})
            .unwrap();

        let restored = Session::load(path.clone()).unwrap();
        assert_eq!(restored.header, session.header);
        assert_eq!(restored.transcript, session.transcript);
        assert_eq!(restored.history.len(), 2);
        assert_eq!(fs::read_dir(&sessions).unwrap().count(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_run_journal_reads_the_whole_conversation() {
        let mut session = Session::memory(None).unwrap();
        session.record(&object! {role:"user",content:"before"}).unwrap();
        session.append_entry(object! {type:"session_info",name:"mine"}).unwrap();
        let journal = session.begin_run_journal();
        let mut writer = journal.writer.lock().unwrap();
        writer.record(&object! {role:"assistant",content:"during"}).unwrap();
        let whole = journal.whole(&writer);
        assert_eq!((whole.name(), journal.name(&writer)), (Some("mine"), Some("mine")));
        assert_eq!(whole.transcript.len(), 3);
    }

    #[test]
    fn run_journal_recovers_the_full_freepi_session_after_file_disappears() {
        let root = std::env::temp_dir().join(uuid().unwrap());
        fs::create_dir(&root).unwrap();
        let sessions = root.join("sessions");
        let mut session = Session::fresh(None, &root, Some(&sessions), None).unwrap();
        session
            .record(&object! {role:"user",content:"before journal"})
            .unwrap();
        session
            .append_entry(object! {
                type:"model_change",
                provider:"free-pi",
                modelId:"deepseek/deepseek-v4-flash"
            })
            .unwrap();

        let path = session.path.clone();
        let journal = session.begin_run_journal();
        journal
            .writer
            .lock()
            .unwrap()
            .record(&object! {role:"assistant",content:"journal tail"})
            .unwrap();
        fs::remove_file(&path).unwrap();
        session
            .record(&object! {role:"assistant",content:"after recovery"})
            .unwrap();
        session.finish_run_journal();

        let restored = Session::load(path.clone()).unwrap();
        assert_eq!(restored.transcript.len(), 4);
        assert_eq!(restored.transcript, session.transcript);
        assert_eq!(restored.history.len(), 3);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn missing_personal_provider_session_is_not_recreated() {
        let root = std::env::temp_dir().join(uuid().unwrap());
        fs::create_dir(&root).unwrap();
        let sessions = root.join("sessions");
        let mut session = Session::fresh(None, &root, Some(&sessions), None).unwrap();
        session
            .record(&object! {role:"user",content:"saved"})
            .unwrap();
        let path = session.path.clone();
        fs::remove_file(&path).unwrap();

        assert!(
            session
                .record(&object! {role:"assistant",content:"not persisted"})
                .is_err()
        );
        assert!(!path.exists());
        // Live writes update the transcript. History is projected on load.
        assert_eq!(session.transcript.len(), 1);
        assert_eq!(session.transcript[0]["message"]["content"], "saved");
        assert!(session.pending.is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn incomplete_freepi_journal_writer_fails_closed_after_file_disappears() {
        let root = std::env::temp_dir().join(uuid().unwrap());
        fs::create_dir(&root).unwrap();
        let sessions = root.join("sessions");
        let mut session = Session::fresh(None, &root, Some(&sessions), None).unwrap();
        session
            .record(&object! {role:"user",content:"saved"})
            .unwrap();
        session
            .append_entry(object! {
                type:"model_change",
                provider:"free-pi",
                modelId:"deepseek/deepseek-v4-flash"
            })
            .unwrap();
        let path = session.path.clone();
        let journal = session.begin_run_journal();
        fs::remove_file(&path).unwrap();

        assert!(
            journal
                .writer
                .lock()
                .unwrap()
                .record(&object! {role:"assistant",content:"not persisted"})
                .is_err()
        );
        session.finish_run_journal();
        assert!(!path.exists());
        assert_eq!(session.transcript.len(), 2);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn latest_personal_model_selection_disables_freepi_recovery() {
        let root = std::env::temp_dir().join(uuid().unwrap());
        fs::create_dir(&root).unwrap();
        let sessions = root.join("sessions");
        let mut session = Session::fresh(None, &root, Some(&sessions), None).unwrap();
        session
            .record(&object! {role:"user",content:"saved"})
            .unwrap();
        session
            .append_entry(object! {
                type:"model_change",
                provider:"free-pi",
                modelId:"deepseek/deepseek-v4-flash"
            })
            .unwrap();
        session
            .append_entry(object! {
                type:"model_change",
                provider:"openai",
                modelId:"gpt-5"
            })
            .unwrap();
        let path = session.path.clone();
        fs::remove_file(&path).unwrap();

        assert!(
            session
                .record(&object! {role:"assistant",content:"not recovered"})
                .is_err()
        );
        assert!(!path.exists());
        assert_eq!(session.transcript.len(), 3);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn full_run_journal_transcript_recovers_again_after_a_second_disappearance() {
        let root = std::env::temp_dir().join(uuid().unwrap());
        fs::create_dir(&root).unwrap();
        let sessions = root.join("sessions");
        let mut session = Session::fresh(None, &root, Some(&sessions), None).unwrap();
        session
            .record(&object! {role:"user",content:"saved"})
            .unwrap();
        session
            .append_entry(object! {
                type:"model_change",
                provider:"free-pi",
                modelId:"deepseek/deepseek-v4-flash"
            })
            .unwrap();
        let path = session.path.clone();
        session.begin_run_journal();

        fs::remove_file(&path).unwrap();
        session
            .record(&object! {role:"assistant",content:"first recovery"})
            .unwrap();
        fs::remove_file(&path).unwrap();
        session
            .record(&object! {role:"assistant",content:"second recovery"})
            .unwrap();
        session.finish_run_journal();

        let restored = Session::load(path.clone()).unwrap();
        assert_eq!(restored.transcript, session.transcript);
        assert_eq!(restored.transcript.len(), 4);
        assert_eq!(restored.history.len(), 3);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_failed_import_names_the_chosen_file() {
        let root = std::env::temp_dir().join(uuid().unwrap());
        fs::create_dir(&root).unwrap();
        let source = root.join("bad.jsonl");
        fs::write(&source, "garbage\n").unwrap();
        let error = Session::import(&source, &root.join("stored"), |_| Ok(true))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("bad.jsonl") && !error.contains(".import-"), "{error}");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_damaged_old_session_keeps_its_backup_beside_the_import() {
        let root = std::env::temp_dir().join(uuid().unwrap());
        fs::create_dir(&root).unwrap();
        let source = root.join("old.jsonl");
        fs::write(&source, "{\"type\":\"session\",\"version\":2,\"id\":\"old\",\"cwd\":\"/tmp\"}\ngarbage line\n").unwrap();
        let imported = Session::import(&source, &root.join("stored"), |_| Ok(true)).unwrap().unwrap();
        assert!(root.join("stored/old.jsonl.damaged").is_file());
        let said = imported.damage.unwrap();
        assert!(said.contains("saved as old.jsonl.damaged"), "{said}");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn competing_import_preserves_existing_file_and_checks_the_next_destination() {
        let root = std::env::temp_dir().join(uuid().unwrap());
        fs::create_dir(&root).unwrap();
        let source = root.join("session.jsonl");
        let directory = root.join("stored");
        fs::write(&source, memory_header(None).unwrap().dump()).unwrap();
        let mut targets = Vec::new();
        let imported_result = Session::import(&source, &directory, |path| {
            targets.push(path.file_name().unwrap().to_owned());
            if targets.len() == 1 {
                fs::write(path, "another import")?;
                return Ok(true);
            }
            Ok(false)
        });
        let imported = imported_result.unwrap_or_else(|error| {
            panic!(
                "import failed: source={} directory={} targets={targets:?} error={error:?}",
                source.display(),
                directory.display()
            )
        });
        let listing: Vec<_> = directory
            .read_dir()
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            imported.is_none(),
            "expected competing import to be declined: targets={targets:?} listing={listing:?} directory={}",
            directory.display()
        );
        assert_eq!(
            targets,
            ["session.jsonl", "session-1.jsonl"],
            "import should try the next destination after a collision: listing={listing:?}"
        );
        assert_eq!(
            fs::read(directory.join("session.jsonl")).unwrap_or_else(|error| panic!(
                "failed to read competing file in {} listing={listing:?}: {error}",
                directory.display()
            )),
            b"another import",
            "competing file must be preserved: listing={listing:?}"
        );
        assert_eq!(
            listing.len(),
            1,
            "only the competing file should remain: listing={listing:?} directory={}",
            directory.display()
        );
        fs::remove_dir_all(&root)
            .unwrap_or_else(|error| panic!("failed to clean {}: {error}", root.display()));
    }

    #[test]
    fn branching_repairs_checkpoint_boundaries_and_uses_latest_labels() {
        let entries = [
            object! {"type":"message",id:"u",message:object! {role:"user",content:"first"}},
            object! {"type":"label",id:"l",parentId:"u",targetId:"u",label:"old"},
            object! {"type":"message",id:"a",parentId:"l",message:object! {role:"assistant",content:"reply"}},
            object! {"type":"compaction",id:"c",parentId:"a",firstKeptEntryId:"l",summary:"sum"},
            object! {"type":"label",id:"deleted",parentId:"c",targetId:"u"},
            object! {"type":"label",id:"new",parentId:"deleted",targetId:"c",label:"checkpoint",timestamp:"t"},
        ];
        let fork = branched_entries(entries[..4].iter().rev().collect(), &entries).unwrap();
        assert_eq!(fork.len(), 4);
        assert_eq!(fork[1]["parentId"], "u");
        assert_eq!(fork[2]["firstKeptEntryId"], "a");
        assert_eq!(fork[3]["targetId"], "c");
        assert_eq!(fork[3]["parentId"], "c");
        assert_eq!(fork[3]["timestamp"], "t");
    }

    #[test]
    fn late_extension_entry_is_refused_in_another_session() {
        use super::*;
        let mut session = Session::memory(None).unwrap();
        let user = |text: &str| object! { "type":"message", "message":{role:"user",content:text,timestamp:1} };
        session.append_entry(user("a")).unwrap();
        let a = session.leaf_id().as_str().unwrap().to_owned();
        session.append_entry(user("a2")).unwrap();
        let own = session.header["id"].as_str().unwrap().to_owned();
        let late = |id: &str, session_id: &str, parent: &str| object! {
            "type":"custom", id:id, timestamp:"2026-01-01T00:00:00Z", customType:"late", data:{},
            expect:{sessionId:session_id, parentId:parent}
        };
        // Leaf moved on along the same branch: written, parented to the current leaf.
        let leaf = session.leaf_id().clone();
        session.append_extension_entry(late("aaaaaaa1", &own, &a)).unwrap();
        let saved = session.transcript.last().unwrap();
        assert_eq!(saved["parentId"], leaf);
        assert!(!saved.has_key("expect"));
        // Another session.
        let err = session.append_extension_entry(late("aaaaaaa2", "other", &a)).unwrap_err();
        assert!(err.to_string().contains("session changed"), "{err}");
        assert_eq!(session.transcript.len(), 3);
        // A run journal starts with no transcript; the session check still holds there.
        let journal = session.begin_run_journal();
        let mut writer = journal.writer.lock().unwrap();
        writer.append_extension_entry(late("aaaaaaa3", &own, &a)).unwrap();
        assert!(writer.append_extension_entry(late("aaaaaaa4", "other", &a)).is_err());
    }

    #[test]
    fn custom_entry_between_messages_retains_identity_and_stays_out_of_model_context() {
        use super::*;
        let mut session = Session::memory(None).unwrap();
        session
            .append_entry(
                object! { "type":"message", "message":{role:"user",content:"hello",timestamp:1} },
            )
            .unwrap();
        let user = session.leaf_id().clone();
        session
            .append_extension_entry(object! {
                "type":"custom", id:"aabbccdd", timestamp:"2026-01-01T00:00:00Z",
                parentId:user.clone(), customType:"my_data", data:{foo:"bar"}
            })
            .unwrap();
        let custom = session.leaf_id().clone();
        session
            .append_entry(object! { "type":"message", "message":{
                role:"assistant", content:[{ "type":"text", text:"hi" }],
                api:"anthropic-messages", provider:"anthropic", model:"test", timestamp:2
            }})
            .unwrap();
        let mut path: Vec<_> = session.branch_entries().collect();
        path.reverse();
        assert_eq!(session.transcript.len(), 3);
        assert_eq!(
            path.iter().map(|e| &e["id"]).collect::<Vec<_>>(),
            [&user, &custom, session.leaf_id()]
        );
        assert_eq!(custom, "aabbccdd");
        assert_eq!(path[1]["type"], "custom");
        assert_eq!(path[1]["customType"], "my_data");
        assert_eq!(path[1]["data"], object! { foo:"bar" });
        assert_eq!(path[1]["parentId"], user);
        assert_eq!(path[2]["parentId"], custom);
        let messages = crate::session_message::project(path).unwrap();
        assert_eq!(
            messages
                .iter()
                .map(|m| m["role"].as_str())
                .collect::<Vec<_>>(),
            [Some("user"), Some("assistant")]
        );
    }

    #[test]
    fn tree_appends_navigation_and_effective_branch_match_pi() {
        use super::*;
        let mut session = Session::memory(Some("tree")).unwrap();
        assert_eq!(session.header["id"], "tree");
        assert_eq!(
            session.header["cwd"].as_str(),
            Some(env::current_dir().unwrap().to_string_lossy().as_ref())
        );
        assert!(session.path.as_os_str().is_empty());
        assert!(session.transcript.is_empty());
        assert_eq!(session.leaf_id(), &Value::Null);
        assert_eq!(session.branch_entries().count(), 0);
        assert!(
            crate::session_tree::forest(&session.transcript)
                .roots
                .is_empty()
        );
        let generated = Session::memory(None).unwrap();
        let generated_id = generated.header["id"].as_str().unwrap();
        assert_eq!(generated_id.len(), 36);
        assert_eq!(&generated_id[8..9], "-");

        session
            .append_entry(object! {"type":"message","message":{role:"user",content:"first"}})
            .unwrap();
        let first = session.leaf_id().as_str().unwrap().to_owned();
        assert_eq!(session.transcript[0]["parentId"], Value::Null);

        session.record_thinking("high").unwrap();
        let thinking = session.leaf_id().as_str().unwrap().to_owned();
        assert_eq!(session.transcript[1]["type"], "thinking_level_change");
        assert_eq!(session.transcript[1]["parentId"], first.as_str());
        assert_eq!(session.transcript[1]["thinkingLevel"], "high");

        session.select_model("fixture", "fixture/model").unwrap();
        let model = session.leaf_id().as_str().unwrap().to_owned();
        assert_eq!(session.transcript[2]["type"], "model_change");
        assert_eq!(session.transcript[2]["parentId"], thinking.as_str());
        assert_eq!(session.transcript[2]["provider"], "fixture");
        assert_eq!(session.transcript[2]["modelId"], "fixture/model");

        session
            .append_entry(object! {"type":"custom","customType":"note","data":"kept"})
            .unwrap();
        let custom = session.leaf_id().as_str().unwrap().to_owned();
        assert_eq!(session.transcript[3]["parentId"], model.as_str());

        session
            .append_entry(object! {
                "type":"compaction","summary":"checkpoint","firstKeptEntryId":first.clone(),
                "tokensBefore":1000,"usage":{input:11,output:7}
            })
            .unwrap();
        let compact = session.leaf_id().as_str().unwrap().to_owned();
        assert_eq!(session.transcript[4]["parentId"], custom.as_str());
        assert_eq!(session.transcript[4]["firstKeptEntryId"], first.as_str());
        assert_eq!(session.transcript[4]["usage"]["input"], 11);

        let mut full: Vec<_> = session
            .branch_entries()
            .map(|entry| entry["id"].as_str().unwrap())
            .collect();
        full.reverse();
        assert_eq!(
            full,
            [
                first.as_str(),
                thinking.as_str(),
                model.as_str(),
                custom.as_str(),
                compact.as_str()
            ]
        );
        let single: Vec<_> = branch_entries(&session.transcript, Some(first.as_str()))
            .map(|entry| entry["id"].as_str().unwrap())
            .collect();
        assert_eq!(single, [first.as_str()]);

        let linear = crate::session_tree::forest(&session.transcript);
        assert_eq!(linear.roots.len(), 1);
        let mut node = linear.roots[0];
        for id in [
            first.as_str(),
            thinking.as_str(),
            model.as_str(),
            custom.as_str(),
        ] {
            assert_eq!(session.transcript[node]["id"], id);
            assert_eq!(linear.children[node].len(), 1, "{id}");
            node = linear.children[node][0];
        }
        assert_eq!(session.transcript[node]["id"], compact.as_str());
        assert!(linear.children[node].is_empty());

        let old_leaf = session.leaf_id().clone();
        session
            .navigate(
                Some(&first),
                Some(object! {
                    "type":"branch_summary","fromId":old_leaf,"summary":"branch",
                    "usage":{input:3,output:2}
                }),
            )
            .unwrap();
        let summary = session.leaf_id().as_str().unwrap().to_owned();
        let saved = session.transcript.last().unwrap();
        assert_eq!(saved["type"], "branch_summary");
        assert_eq!(saved["parentId"], first.as_str());
        assert_eq!(saved["fromId"], compact.as_str());
        assert_eq!(saved["usage"]["input"], 3);

        session.navigate(Some(&first), None).unwrap();
        session
            .append_entry(object! {"type":"message","message":{role:"user",content:"left"}})
            .unwrap();
        let left = session.leaf_id().as_str().unwrap().to_owned();
        session.navigate(Some(&left), None).unwrap();
        session
            .append_entry(object! {"type":"message","message":{role:"user",content:"left-deep"}})
            .unwrap();
        let deep = session.leaf_id().as_str().unwrap().to_owned();
        session.navigate(Some(&first), None).unwrap();
        session
            .append_entry(object! {"type":"message","message":{role:"user",content:"right"}})
            .unwrap();
        let right = session.leaf_id().as_str().unwrap().to_owned();

        let branched = crate::session_tree::forest(&session.transcript);
        assert_eq!(branched.roots.len(), 1);
        let root = branched.roots[0];
        assert_eq!(session.transcript[root]["id"], first.as_str());
        assert_eq!(branched.children[root].len(), 4);
        let left_index = session
            .transcript
            .iter()
            .position(|entry| entry["id"] == left.as_str())
            .unwrap();
        assert_eq!(branched.children[left_index].len(), 1);
        assert_eq!(
            session.transcript[branched.children[left_index][0]]["id"],
            deep.as_str()
        );

        let mut current: Vec<_> = session
            .branch_entries()
            .map(|entry| entry["id"].as_str().unwrap())
            .collect();
        current.reverse();
        assert_eq!(current, [first.as_str(), right.as_str()]);
        let context = Value::from(session.projected_messages().unwrap()).dump();
        assert!(context.contains("right"), "{context}");
        assert!(!context.contains("left-deep"), "{context}");
        assert!(
            session
                .transcript
                .iter()
                .any(|entry| entry["id"] == model.as_str())
        );
        assert!(
            !session
                .transcript
                .iter()
                .any(|entry| entry["id"] == "missing")
        );

        let cwd = env::current_dir().unwrap();
        let fork = session.branch(Some(&left), &cwd).unwrap();
        let fork_ids: Vec<_> = fork
            .branch_entries()
            .map(|entry| entry["id"].as_str().unwrap())
            .collect();
        assert_eq!(fork_ids, [left.as_str(), first.as_str()]);
        assert_eq!(
            fork_ids.iter().filter(|id| **id == first.as_str()).count(),
            1
        );
        assert!(fork.path.as_os_str().is_empty());
        let active_fork = session.branch(Some(&right), &cwd).unwrap();
        let active_ids: Vec<_> = active_fork
            .transcript
            .iter()
            .map(|entry| entry["id"].as_str().unwrap())
            .collect();
        assert_eq!(active_ids, [first.as_str(), right.as_str()]);
        assert!(session.branch(Some("missing"), &cwd).is_err());
        assert!(session.navigate(Some("missing"), None).is_err());
        assert!(
            session
                .transcript
                .iter()
                .any(|entry| entry["id"] == summary.as_str())
        );
    }

    #[test]
    fn file_backed_load_preserves_tool_and_summary_usage() {
        use super::*;
        let root = env::temp_dir().join(uuid().unwrap());
        fs::create_dir(&root).unwrap();
        let path = root.join("usage.jsonl");
        let mut source = Session::fresh(Some("usage"), &root, None, Some(path.clone())).unwrap();
        source
            .append_entry(object! {"type":"message","message":{role:"user",content:"question"}})
            .unwrap();
        let root_id = source.leaf_id().as_str().unwrap().to_owned();
        let usage = object! {
            "input":10,"output":20,"cacheRead":30,"cacheWrite":40,"totalTokens":100,
            "cost":{input:0.1,output:0.2,cacheRead:0.3,cacheWrite:0.4,total:1.0}
        };
        source
            .append_entry(object! {
                "type":"message","message":{
                    "role":"toolResult","toolCallId":"call-1","toolName":"nested-model",
                    "content":[{"type":"text","text":"result"}],"isError":false,
                    "usage":usage.clone()
                }
            })
            .unwrap();
        source
            .append_entry(object! {
                "type":"compaction","summary":"summary","firstKeptEntryId":root_id.clone(),
                "tokensBefore":100,"usage":usage.clone()
            })
            .unwrap();
        source
            .append_entry(object! {
                "type":"branch_summary","fromId":root_id,"summary":"branch summary",
                "usage":usage.clone()
            })
            .unwrap();
        let reopened = Session::load(path).unwrap();
        for kind in ["compaction", "branch_summary"] {
            let entry = reopened
                .transcript
                .iter()
                .find(|entry| entry["type"] == kind)
                .unwrap();
            assert_eq!(entry["usage"], usage, "{kind}");
        }
        let tool = reopened
            .transcript
            .iter()
            .find(|entry| entry["message"]["role"] == "toolResult")
            .unwrap();
        assert_eq!(tool["message"]["usage"], usage);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn setup_entries_wait_for_the_first_user_message_before_creating_a_file() {
        use super::*;
        let root = env::temp_dir().join(uuid().unwrap());
        fs::create_dir(&root).unwrap();
        let path = root.join("session.jsonl");
        let mut session = Session::fresh(Some("setup"), &root, None, Some(path.clone())).unwrap();
        session.select_model("fixture", "fixture/model").unwrap();
        session.record_thinking("high").unwrap();
        assert!(
            !path.exists(),
            "setup metadata must stay pending until a message is appended"
        );
        let unflushed = match session.branch(Some("setup"), &root) {
            Ok(_) => panic!("an unsaved setup-only session must not be forkable"),
            Err(error) => error.to_string(),
        };
        assert_eq!(
            unflushed,
            "This session has not been saved yet. Send a message before cloning or forking it."
        );

        session
            .append_entry(object! {"type":"message","message":{role:"user",content:"first"}})
            .unwrap();
        let first = fs::read_to_string(&path).unwrap();
        let entries: Vec<_> = first
            .lines()
            .map(|line| json::parse(line).unwrap())
            .collect();
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[0]["id"], "setup");
        assert_eq!(entries[1]["type"], "model_change");
        assert_eq!(entries[2]["type"], "thinking_level_change");
        assert_eq!(entries[3]["message"]["role"], "user");

        session
            .append_entry(object! {
                "type":"message","message":{role:"assistant","content":"reply","stopReason":"stop"}
            })
            .unwrap();
        let appended = fs::read_to_string(&path).unwrap();
        assert!(appended.starts_with(&first));
        assert_eq!(appended.lines().count(), 5);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn forking_at_a_user_message_writes_only_that_branch_immediately() {
        use super::*;
        let root = env::temp_dir().join(uuid().unwrap());
        fs::create_dir(&root).unwrap();
        let source_path = root.join("source.jsonl");
        let mut source =
            Session::fresh(Some("source"), &root, None, Some(source_path.clone())).unwrap();
        source
            .append_entry(object! {"type":"message","message":{role:"user",content:"original"}})
            .unwrap();
        let user = source.leaf_id().as_str().unwrap().to_owned();
        let fork = source.branch(Some(&user), &root).unwrap();
        assert!(fork.path.exists());
        assert_ne!(fork.path, source_path);
        let entries: Vec<_> = fs::read_to_string(&fork.path)
            .unwrap()
            .lines()
            .map(|line| json::parse(line).unwrap())
            .collect();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1]["id"], user.as_str());
        assert_eq!(
            fork.branch_entries()
                .filter(|entry| entry["id"] == user.as_str())
                .count(),
            1
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn recent_session_uses_file_mtime_and_skips_invalid_candidates() {
        use super::*;
        let root = env::temp_dir().join(uuid().unwrap());
        assert_eq!(discover_recent(&root, None).unwrap(), None);
        fs::create_dir(&root).unwrap();
        assert_eq!(discover_recent(&root, None).unwrap(), None);
        let write = |name: &str, body: &str, seconds| {
            let path = root.join(name);
            fs::write(&path, body).unwrap();
            fs::OpenOptions::new()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds))
                .unwrap();
            path
        };
        let header = |cwd: &str| {
            object! {
                "type":"session",id:"fixture",timestamp:"2025-01-01T00:00:00Z",cwd:cwd
            }
            .dump()
        };
        write("ignored.txt", &header("/work"), 140);
        write("broken.jsonl", "{}", 130);
        assert_eq!(discover_recent(&root, None).unwrap(), None);
        let older = write("z.jsonl", &header("/work"), 100);
        assert_eq!(discover_recent(&root, None).unwrap(), Some(older.clone()));
        let newer = write("a.jsonl", &header("/other"), 120);
        assert_eq!(discover_recent(&root, None).unwrap(), Some(newer));
        assert_eq!(
            discover_recent(&root, Some(Path::new("/work"))).unwrap(),
            Some(older)
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn header_discovery_accepts_eof_at_the_limit_and_rejects_oversized_input() {
        let header = br#"{"type":"session","id":"found"}"#;
        let mut line = vec![b' '; 1024 * 1024 - header.len()];
        line.extend_from_slice(header);
        assert_eq!(read_header(&mut line.as_slice()).unwrap()["id"], "found");
        line.push(b' ');
        assert!(read_header(&mut line.as_slice()).is_none());
        assert!(
            read_header(&mut &b"garbage\n{}\n{\"type\":\"session\",\"id\":\"late\"}"[..]).is_none()
        );

        let root = env::temp_dir().join(uuid().unwrap());
        fs::create_dir(&root).unwrap();
        let path = root.join("large.jsonl");
        let header =
            object! {"type":"session",version:3,id:"large",cwd:root.to_string_lossy().as_ref()};
        let message = object! {
            "type":"message","id":"u","parentId":Value::Null,
            "message":{role:"user",content:"x".repeat(1024 * 1024 + 16)}
        };
        fs::write(&path, format!("{header}\n{message}\n")).unwrap();
        let loaded = Session::load(path).unwrap();
        assert_eq!(loaded.transcript.len(), 1);
        assert_eq!(loaded.header["id"], "large");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn commands_stopped_by_closing_are_told_once() {
        let root = env::temp_dir().join(uuid().unwrap());
        fs::create_dir(&root).unwrap();
        let mut session = Session::fresh(None, &root, Some(&root), None).unwrap();
        session.record(&object! {role:"user",content:"start the server"}).unwrap();
        session.append_custom(STOPPED_COMMANDS_ENTRY, json::array!["npm run dev"]).unwrap();
        let note = session.closed_agents_note().unwrap();
        let said = note["content"].as_str().unwrap();
        assert!(said.contains("background commands") && said.contains("- npm run dev"), "{said}");
        session.append_custom_message(&note).unwrap();
        assert!(session.closed_agents_note().is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_cut_off_or_stopped_reply_is_told_to_the_next_request() {
        let root = env::temp_dir().join(uuid().unwrap());
        fs::create_dir(&root).unwrap();
        let mut session = Session::fresh(None, &root, Some(&root), None).unwrap();
        let reply = |stop: &str, text: &str| {
            object! {role:"assistant",stopReason:stop,content:[
                {"type":"text",text:text},
                {"type":"toolCall",id:"half",name:"bash",arguments:{command:"rm -r x"}}
            ]}
        };
        let empty = object! {role:"assistant",stopReason:"error",content:[]};
        session.record(&object! {role:"user",content:"write an essay"}).unwrap();
        assert!(session.cut_off_note().is_none());
        session.record(&reply("error", "Once upon a time")).unwrap();
        for _ in 0..2 {
            session.omit_last_attempt().unwrap();
            session.record(&empty).unwrap();
        }
        let note = session.cut_off_note().unwrap();
        assert_eq!(note["display"], false);
        let said = note["content"].as_str().unwrap();
        assert!(said.ends_with("Once upon a time") && !said.contains("rm -r"), "{said}");
        // Read back from the file, and only told once.
        let mut session = Session::load(session.path.clone()).unwrap();
        assert_eq!(session.cut_off_note().unwrap(), note);
        session.append_custom_message(&note).unwrap();
        assert!(session.cut_off_note().is_none());
        // A retry that succeeds replaces what was lost.
        session.record(&object! {role:"user",content:"again"}).unwrap();
        session.record(&reply("error", "lost")).unwrap();
        session.omit_last_attempt().unwrap();
        session.record(&reply("stop", "done")).unwrap();
        assert!(session.cut_off_note().is_none());
        session.record(&object! {role:"user",content:"another"}).unwrap();
        session.record(&reply("aborted", "")).unwrap();
        assert!(session.cut_off_note().unwrap()["content"].as_str().unwrap().contains("user stopped"));
        assert!(session.stopped_since(0) && !session.stopped_since(crate::hot_reload::now_ms() + 60_000));
        // Closing the terminal is not the user stopping it.
        session.append_custom(CLOSED_ENTRY, Value::Null).unwrap();
        assert!(session.cut_off_note().unwrap()["content"].as_str().unwrap().contains("The user did not stop it"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn an_undo_in_a_session_without_messages_is_saved() {
        let root = env::temp_dir().join(uuid().unwrap());
        fs::create_dir(&root).unwrap();
        let mut session = Session::fresh(None, &root, Some(&root), None).unwrap();
        session.append_custom_message(&object! {role:"custom",customType:"other",content:"x",display:false}).unwrap();
        assert!(!session.path.exists());
        session.append_custom_message(&object! {role:"custom",customType:"undo",content:"files put back",display:false}).unwrap();
        assert!(fs::read_to_string(&session.path).unwrap().contains("files put back"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_stopped_request_is_not_forgotten_when_other_entries_follow_it() {
        let root = env::temp_dir().join(uuid().unwrap());
        fs::create_dir(&root).unwrap();
        let mut session = Session::fresh(None, &root, Some(&root), None).unwrap();
        let reply = |stop: &str| object! {role:"assistant",stopReason:stop,content:[{"type":"text",text:"x"}]};
        session.record(&object! {role:"user",content:"write a story"}).unwrap();
        session.record(&reply("aborted")).unwrap();
        // `!ls`, /undo, a tool list change, an extension's message, /model and compaction.
        session.record(&object! {role:"bashExecution",command:"ls",output:""}).unwrap();
        session.append_custom_message(&object! {role:"custom",customType:"undo",content:"files put back",display:false}).unwrap();
        session.record(&object! {role:"system",content:""}).unwrap();
        session.append_entry(object! {"type":"model_change",provider:"p",modelId:"m"}).unwrap();
        session.append_entry(object! {"type":"thinking_level_change",thinkingLevel:"low"}).unwrap();
        let note = session.cut_off_note().expect("the request stays stopped");
        assert!(note["content"].as_str().unwrap().contains("user stopped"));
        session.append_custom_message(&note).unwrap();
        session.record(&object! {role:"bashExecution",command:"ls",output:""}).unwrap();
        assert!(session.cut_off_note().is_none(), "told once");
        // An older stop that a later request got past is never brought up.
        session.record(&object! {role:"user",content:"one"}).unwrap();
        session.record(&reply("aborted")).unwrap();
        session.record(&object! {role:"user",content:"two"}).unwrap();
        session.record(&reply("stop")).unwrap();
        session.record(&object! {role:"bashExecution",command:"ls",output:""}).unwrap();
        assert!(session.cut_off_note().is_none());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_request_without_a_reply_is_not_carried_on_after_a_reopen() {
        let root = env::temp_dir().join(uuid().unwrap());
        fs::create_dir(&root).unwrap();
        let mut session = Session::fresh(None, &root, Some(&root), None).unwrap();
        session.record(&object! {role:"user",content:"one"}).unwrap();
        session.record(&object! {role:"assistant",stopReason:"stop",content:[]}).unwrap();
        session.record(&object! {role:"user",content:"write zed.txt"}).unwrap();
        // Messages delivered together in a running Typo are one request.
        assert!(session.cut_off_note().is_none());
        let mut session = Session::load(session.path.clone()).unwrap();
        let note = session.cut_off_note().expect("killed before the reply");
        assert!(note["content"].as_str().unwrap().contains("Do not continue it unless asked"));
        session.append_custom_message(&note).unwrap();
        assert!(session.cut_off_note().is_none(), "told once");
        session.record(&object! {role:"user",content:"what is 3+3?"}).unwrap();
        assert!(session.cut_off_note().is_none());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn non_object_jsonl_lines_do_not_wipe_session_leaf() {
        let root = env::temp_dir().join(uuid().unwrap());
        fs::create_dir(&root).unwrap();
        let path = root.join("non-object.jsonl");
        let header =
            object! {"type":"session",version:3,id:"non-obj",cwd:root.to_string_lossy().as_ref()};
        let message = object! {
            "type":"message","id":"u1","parentId":Value::Null,
            "message":{role:"user",content:"kept"}
        };
        fs::write(&path, format!("{header}\n{message}\n123\n[]\n\"junk\"\n")).unwrap();
        let loaded = Session::load(path).unwrap();
        assert_eq!(loaded.transcript.len(), 1);
        assert_eq!(loaded.leaf.as_str(), Some("u1"));
        assert_eq!(loaded.history.len(), 1);
        assert_eq!(loaded.damage.as_deref(), Some("3 lines of this session could not be read. The rest was kept; the file was not rewritten."));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn fuzz_local_datetime_extreme_timestamps_never_overflow_or_wrap() {
        for &ts in &[
            0u64,
            1,
            86_400_000,
            1_709_164_800_000,
            1_795_986_000_000,
            u64::MAX - 86_400_000,
            u64::MAX - 1,
            u64::MAX,
        ] {
            let formatted = local_datetime(ts);
            assert!(formatted.len() >= 19, "short datetime for {ts}: {formatted}");
            if ts >= u64::MAX - 86_400_000 {
                assert!(
                    !formatted.starts_with("1970-"),
                    "local_datetime({ts}) wrapped around to 1970: {formatted}"
                );
            }
        }
        let mut x = 0x71AE_5EED_u64;
        for _ in 0..2_000 {
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            let formatted = local_datetime(x.wrapping_mul(0x2545_F491_4F6C_DD1D));
            assert!(formatted.len() >= 19);
        }
    }
}

#[cfg(all(test, unix))]
mod write_tests {
    use super::*;
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

    fn dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("typo-{label}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }
    fn user(text: &str) -> Value {
        object! {role:"user",content:text}
    }
    fn assert_lines_parse(path: &Path, lines: usize) {
        let raw = fs::read_to_string(path).unwrap();
        assert!(raw.ends_with('\n'));
        assert_eq!(raw.lines().count(), lines, "{raw}");
        assert!(raw.lines().all(|line| json::parse(line).is_ok()), "{raw}");
    }

    #[cfg(unix)]
    #[test]
    fn a_session_reopened_through_a_link_takes_in_what_was_appended_meanwhile() {
        let dir = dir("reopen-link");
        fs::create_dir_all(dir.join("real")).unwrap();
        let _ = fs::remove_file(dir.join("link"));
        std::os::unix::fs::symlink(dir.join("real"), dir.join("link")).unwrap();
        let mut outgoing =
            Session::fresh(None, &dir, None, Some(dir.join("real/s.jsonl"))).unwrap();
        outgoing.record(&user("first")).unwrap();
        let mut next = Session::load(dir.join("link/s.jsonl")).unwrap();
        // The outgoing run records its cancelled command after the replacement was loaded.
        outgoing.record(&user("second")).unwrap();
        next.accept_reopen_appends(&outgoing);
        next.record(&user("third")).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    /// Root can write any file, so this shows the fault only as another user.
    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_written_still_opens_when_its_last_newline_is_missing() {
        use std::os::unix::fs::PermissionsExt;
        let dir = dir("unterminated-read-only");
        let path = dir.join("s.jsonl");
        let _ = fs::remove_file(&path);
        fs::write(&path, format!("{}", memory_header(None).unwrap())).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();
        assert!(Session::load(path).is_ok());
        fs::remove_dir_all(dir).unwrap();
    }

    /// The file size limit is per process, so the body runs in a child test process.
    #[test]
    fn failed_write_is_undone_so_later_saves_work() {
        const CHILD: &str = "TYPO_TEST_FSIZE_DIR";
        let Some(dir) = std::env::var_os(CHILD).map(PathBuf::from) else {
            let dir = dir("fsize");
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "session::write_tests::failed_write_is_undone_so_later_saves_work"])
                .arg("--nocapture")
                .env(CHILD, &dir)
                .status()
                .unwrap();
            fs::remove_dir_all(dir).unwrap();
            assert!(status.success());
            return;
        };
        // With a handler installed, a write past the limit fails with EFBIG instead of killing.
        let _hit = signal_hook::flag::register(
            signal_hook::consts::signal::SIGXFSZ,
            Default::default(),
        )
        .unwrap();
        let unlimited = getrlimit(Resource::Fsize);
        let limit = |bytes| {
            let current = Some(bytes);
            setrlimit(Resource::Fsize, Rlimit { current, ..unlimited }).unwrap()
        };
        let mut session = Session::fresh(None, &dir, Some(&dir), None).unwrap();

        // The first write creates the file: a partial one must not stay behind.
        limit(10);
        assert!(session.record(&user("first")).is_err());
        setrlimit(Resource::Fsize, unlimited.clone()).unwrap();
        assert!(!session.path.exists());
        session.record(&user("first")).unwrap();

        limit(fs::metadata(&session.path).unwrap().len() + 10);
        assert!(session.record(&user("second")).is_err());
        setrlimit(Resource::Fsize, unlimited.clone()).unwrap();
        session.record(&user("third")).unwrap();
        assert_lines_parse(&session.path, 3);
    }

    #[test]
    fn a_rename_from_another_process_does_not_block_saving() {
        let dir = dir("foreign-rename");
        let mut open = Session::fresh(None, &dir, Some(&dir), None).unwrap();
        open.record(&user("first")).unwrap();
        let mut other = Session::load(open.path.clone()).unwrap();
        other.rename("renamed elsewhere").unwrap();

        open.record(&user("second")).unwrap();
        assert_eq!(open.name(), Some("renamed elsewhere"));
        open.record(&user("third")).unwrap();
        assert_lines_parse(&open.path, 5);
        let reloaded = Session::load(open.path.clone()).unwrap();
        assert_eq!(reloaded.name(), Some("renamed elsewhere"));
        // The open session keeps its branch: the rename is not an ancestor of its messages.
        let branch: Vec<_> = reloaded
            .branch_entries()
            .map(|e| e["message"]["content"].to_string())
            .collect();
        assert_eq!(branch, ["third", "second", "first"]);

        // Any other appended data is still a conflict.
        other.record(&user("from elsewhere")).unwrap_err();
        let mut other = Session::load(open.path.clone()).unwrap();
        other.record(&user("from elsewhere")).unwrap();
        assert_eq!(
            open.record(&user("fourth")).unwrap_err().to_string(),
            "Session changed in another process"
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
