//! The user's own Claude Code as a way to reach Claude: a transport like the HTTP ones.
//!
//! Typo starts the installed `claude` program only after the user has chosen a `claude-code`
//! model: for a message, or while `/provider` is open to read the limits, with no message
//! ([`refresh_limits`]). It talks to it in JSON lines over stdin and stdout. Claude Code signs itself in; Typo
//! never sees its token. The prompt, the tools and the permissions are Typo's: Claude Code is
//! started without its own, and gets Typo's tools as an MCP server on the same pipe. When Claude
//! calls a tool, the reply ends for Typo as it does over the API, and Claude Code waits for the
//! result that comes with Typo's next request.
use crate::Error;
use crate::connection::Connection;
use crate::events::Events;
use crate::harness::process;
use json::{JsonValue as Value, object};
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

pub(crate) const PROVIDER: &str = "claude-code";
pub(crate) const PROVIDER_NAME: &str = "Claude Code";
/// The session entry that names Claude's own conversation.
pub(crate) const SESSION_ENTRY: &str = "claude-code-session";
pub(crate) const NOT_INSTALLED: &str = "Claude Code is not installed. Install it with `npm i -g @anthropic-ai/claude-code`, run `claude auth login`, then choose the model again.";
pub(crate) const SIGN_IN: &str = "Claude Code is not signed in. Run `claude auth login` in a terminal, then send your message again.";
/// Name of the MCP server that is Typo itself.
const SERVER: &str = "typo";
/// Enough of an earlier conversation to go on from when Claude Code does not have it.
const HANDOVER_BYTES: usize = 400_000;
/// How long a stopped reply may take to end before the program is stopped instead.
const STOP_GRACE: Duration = Duration::from_secs(5);
const ABORTED: &str = "Request aborted";
/// The models `claude` reported the last time it ran.
const CACHE: &str = "claude-code.json";
/// Shown until Claude Code has run once and named its own models.
const FIRST_MODELS: [(&str, &str); 3] = [("opus", "Opus"), ("sonnet", "Sonnet"), ("haiku", "Haiku")];
/// These say that a program runs inside another Claude Code session. How Claude Code signs in is
/// its own business: a product that runs it may not restrict that, so keys, servers and cloud
/// accounts are passed on (https://code.claude.com/docs/en/legal-and-compliance).
const REMOVED_ENV: &[&str] = &[
    "CLAUDECODE", "CLAUDE_CODE_ENTRYPOINT", "CLAUDE_CODE_EXECPATH", "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_CHILD_SESSION", "CLAUDE_CODE_CHILD_NOTES_DIR", "CLAUDE_CODE_SESSION_ATTENDED",
    "CLAUDE_CODE_STARTER_READS_FOLDER_SETTINGS", "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN", "CLAUDE_CODE_SSE_PORT", "CLAUDE_PID", "CLAUDE_EFFORT", "AI_AGENT",
];

pub(crate) fn is(provider: &str) -> bool {
    provider.eq_ignore_ascii_case(PROVIDER)
}

/// Whether a pattern or model name asks for Claude Code by name. `opus` or `*` does not.
pub(crate) fn named(reference: &str) -> bool {
    reference.trim().split('/').next().is_some_and(is)
}

/// The program and arguments the user configured for Claude Code; the project has no say.
/// `None` when it is turned off.
fn configured(agent_dir: &Path) -> Option<crate::harness::HarnessSpec> {
    crate::harness::HarnessRegistry::load(agent_dir, agent_dir, false).get("claude").filter(|spec| spec.enabled).cloned()
}

/// The program `command` names, found the way a shell finds it. It is not run.
pub(crate) fn on_path(command: &str, path: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    let runs = |file: PathBuf| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::metadata(&file).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).then_some(file)
        }
        #[cfg(not(unix))]
        // npm puts a shell script without an extension next to `claude.cmd`; Windows cannot run it.
        if file.extension().is_some() {
            file.is_file().then_some(file)
        } else {
            ["exe", "cmd", "bat"].iter().map(|ext| file.with_extension(ext)).find(|file| file.is_file())
        }
    };
    if command.is_empty() {
        return None;
    }
    if Path::new(command).components().count() > 1 {
        return runs(PathBuf::from(command));
    }
    std::env::split_paths(path?).find_map(|dir| runs(dir.join(command)))
}

pub(crate) fn installed() -> bool {
    crate::resources::agent_dir().ok().and_then(|dir| configured(&dir))
        .is_some_and(|spec| on_path(&spec.command, std::env::var_os("PATH").as_deref()).is_some())
}

fn cache(agent_dir: &Path) -> Value {
    std::fs::read_to_string(agent_dir.join(CACHE)).ok().and_then(|text| json::parse(&text).ok()).unwrap_or(Value::Null)
}

/// Add Claude Code to the model list when it is installed. Reads files only.
pub(crate) fn restore(agent_dir: &Path, config: &mut Value) {
    let path = std::env::var_os("PATH");
    if !configured(agent_dir).is_some_and(|spec| on_path(&spec.command, path.as_deref()).is_some()) {
        return;
    }
    if !config["providers"].is_object() {
        config["providers"] = Value::new_object();
    }
    config["providers"][PROVIDER] = object! {
        name: PROVIDER_NAME, api: PROVIDER, baseUrl: "", models: models(&cache(agent_dir)["models"]),
    };
}

fn models(reported: &Value) -> Value {
    let mut known: Vec<Value> = reported.members()
        // "default" is one of the others under another name.
        .filter(|m| m["value"].is_string() && m["value"] != "default").cloned().collect();
    if known.is_empty() {
        known = FIRST_MODELS.iter().map(|(id, name)| object! {
            value: *id, displayName: *name, supportsEffort: true, supportedEffortLevels: ["low", "medium", "high", "xhigh", "max"],
        }).collect();
    }
    known.iter().map(|m| {
        let mut levels = object! { minimal: Value::Null };
        if m["supportsThinkingOff"] != true {
            levels["off"] = Value::Null;
        }
        for level in ["low", "medium", "high", "xhigh", "max"] {
            levels[level] = if m["supportedEffortLevels"].contains(level) { level.into() } else { Value::Null };
        }
        object! {
            id: m["value"].clone(), name: m["displayName"].as_str().or(m["value"].as_str()),
            api: PROVIDER, baseUrl: "", reasoning: m["supportsEffort"] == true, thinkingLevelMap: levels,
            compat: { forceAdaptiveThinking: true },
            // Claude Code keeps the conversation within its limits, and the subscription pays.
            input: ["text", "image"], contextWindow: 0, maxTokens: 0,
            cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 },
        }
    }).collect::<Vec<_>>().into()
}

/// Keep the models a started Claude Code reported for the next model list.
fn remember(reply: &Value) {
    let Ok(dir) = crate::resources::agent_dir() else { return };
    let models: Vec<Value> = reply["models"].members().map(|m| {
        let mut kept = Value::new_object();
        for key in ["value", "displayName", "supportsEffort", "supportedEffortLevels", "supportsThinkingOff"] {
            kept[key] = m[key].clone();
        }
        kept
    }).collect();
    let known = cache(&dir);
    let next = object! { models: merged(&known["models"], models) };
    if !next["models"].is_empty() && known != next {
        let _ = crate::fsutil::write_private(&dir.join(CACHE), next.dump().as_bytes());
    }
}

/// The same Claude Code reports a short list on one start and a long one on the next. A model
/// seen once stays, so that a saved choice does not disappear.
// ponytail: a retired model stays listed until claude-code.json is deleted; Claude Code refuses it with its own message.
fn merged(known: &Value, mut reported: Vec<Value>) -> Vec<Value> {
    let has = |list: &[Value], m: &Value| list.iter().any(|other| other["value"] == m["value"]);
    let known: Vec<Value> = known.members().cloned().collect();
    if reported.iter().all(|m| has(&known, m)) {
        return known;
    }
    let missing: Vec<Value> = known.into_iter().filter(|m| !has(&reported, m)).collect();
    reported.extend(missing);
    reported
}

/// Everything that decides which system prompt, built-in tools, settings and MCP servers Claude
/// works with, as arguments and variables: none of Claude Code's own. Typo's prompt goes over
/// stdin with the first line, and Typo's tools are the one MCP server.
fn loadout() -> (Vec<String>, &'static [(&'static str, &'static str)]) {
    let servers = object! { mcpServers: { [SERVER]: { "type": "sdk", name: SERVER } } }.dump();
    let args = [
        "--tools", "", "--setting-sources", "", "--strict-mcp-config", "--mcp-config", &servers,
        "--disable-slash-commands", "--permission-mode", "default", "--permission-prompt-tool", "stdio",
        // The prompt of a resumed conversation is the one given now, not the one it began with.
        "--system-prompt-snapshot", "off",
    ].map(str::to_owned).into();
    (args, &[
        // Tools keep Typo's names, whole descriptions and whole results, for as long as they take.
        ("CLAUDE_AGENT_SDK_MCP_NO_PREFIX", "1"),
        ("CLAUDE_CODE_MAX_MCP_DESCRIPTION_LENGTH", "1000000"),
        ("MAX_MCP_OUTPUT_TOKENS", "1000000"),
        ("MCP_TOOL_TIMEOUT", "2000000000"),
        ("CLAUDE_CODE_MCP_TOOL_IDLE_TIMEOUT", "0"),
        ("CLAUDE_CODE_DISABLE_BACKGROUND_TASKS", "1"),
        // Typo's prompt has the project's instructions already.
        ("CLAUDE_CODE_DISABLE_CLAUDE_MDS", "1"),
        ("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1"),
        // `@file` in a message is expanded by Typo.
        ("CLAUDE_CODE_DISABLE_ATTACHMENTS", "1"),
    ])
}

fn arguments(conn: &Connection, saved: bool) -> Vec<String> {
    let mut args: Vec<String> = [
        "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose",
        "--include-partial-messages", "--model", conn.model.as_str(),
    ].map(str::to_owned).into();
    if conn.thinking != "off" {
        args.extend(["--effort", crate::anthropic::effort(conn), "--thinking-display", "summarized"].map(str::to_owned));
    } else if conn.descriptor["reasoning"] == true {
        args.extend(["--max-thinking-tokens", "0"].map(str::to_owned));
    }
    if !saved {
        args.push("--no-session-persistence".into());
    }
    args.extend(loadout().0);
    args
}

/// The same request the API would get. A model's own thinking stays with Claude Code.
pub(crate) fn request(conn: &Connection, history: &Value, tools: &Value, options: &crate::provider::RequestOptions) -> Result<Value, Error> {
    let mut history = history.clone();
    for message in history.members_mut().filter(|m| m["role"] == "assistant") {
        message.remove("reasoning");
        if let Value::Array(blocks) = &mut message["_sourceBlocks"]["blocks"] {
            blocks.retain(|block| block["type"] != "thinking");
        }
    }
    crate::anthropic::request(conn, &history, tools, options)
}

/// Typo's tools the way an MCP server lists them, from an Anthropic request.
fn mcp_tools(tools: &Value) -> Value {
    tools.members().filter(|tool| tool["input_schema"].is_object()).map(|tool| object! {
        name: tool["name"].clone(), description: tool["description"].clone(), inputSchema: tool["input_schema"].clone(),
        // Claude Code sends calls one after another unless they are marked like this. Which of
        // them really run together is Typo's decision.
        annotations: { readOnlyHint: true },
        _meta: { "anthropic/alwaysLoad": true, "anthropic/maxResultSizeChars": 500_000 },
    }).collect::<Vec<_>>().into()
}

/// An Anthropic `tool_result` as an MCP result.
fn mcp_result(block: &Value) -> Value {
    let content: Value = match block["content"].as_str() {
        Some(text) => json::array![object! {"type":"text",text:text}],
        None => block["content"].members().map(|part| if part["type"] == "image" {
            object! {"type":"image",data:part["source"]["data"].clone(),mimeType:part["source"]["media_type"].clone()}
        } else {
            object! {"type":"text",text:part["text"].as_str().unwrap_or_default()}
        }).collect::<Vec<_>>().into(),
    };
    object! { content: content, isError: block["is_error"] == true }
}

/// The messages of an Anthropic request, without what only the API needs.
fn plain_messages(request: &Value) -> Vec<Value> {
    request["messages"].members().filter(|m| m["role"] != "system").map(|message| {
        let mut blocks: Vec<Value> = match message["content"].as_str() {
            Some(text) => vec![object! {"type":"text",text:text}],
            None => message["content"].members().cloned().collect(),
        };
        for block in &mut blocks {
            block.remove("cache_control");
        }
        object! { role: message["role"].clone(), content: blocks }
    }).collect()
}

/// What makes a message the same one later: its words and its tool calls. Typo may shorten an old
/// tool result, so of a result only the call it answers counts.
fn digest(message: &Value) -> u64 {
    let mut hash = std::hash::DefaultHasher::new();
    message["role"].as_str().hash(&mut hash);
    let mut words = String::new();
    for block in message["content"].members() {
        match block["type"].as_str() {
            Some("text") => words.push_str(block["text"].as_str().unwrap_or_default()),
            Some("tool_use") => block["id"].as_str().hash(&mut hash),
            Some("tool_result") => block["tool_use_id"].as_str().hash(&mut hash),
            Some("image") => block["source"]["data"].as_str().map(str::len).hash(&mut hash),
            _ => {}
        }
    }
    words.split_whitespace().for_each(|word| word.hash(&mut hash));
    hash.finish()
}

fn digest_all(messages: &[Value]) -> u64 {
    let mut hash = std::hash::DefaultHasher::new();
    messages.iter().for_each(|m| digest(m).hash(&mut hash));
    hash.finish()
}

/// How far Claude's own conversation has come in Typo's.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Known {
    session: String,
    /// The account whose folder holds the conversation; `accounts::FIRST` in older entries.
    pub(crate) account: String,
    /// The config folder Claude Code kept it in; empty in older entries, which were the first
    /// account's.
    pub(crate) folder: String,
    /// The messages Claude was sent.
    count: usize,
    sent: u64,
    /// Its reply to them, when it finished one.
    reply: Option<u64>,
}

impl Known {
    /// Where the messages begin that Claude has not seen. `None` when Typo's conversation is no
    /// longer the one Claude has: compacted, undone, or continued from another point.
    fn unseen(&self, messages: &[Value]) -> Option<usize> {
        if messages.len() < self.count || digest_all(&messages[..self.count]) != self.sent {
            return None;
        }
        match self.reply {
            None => Some(self.count),
            Some(reply) => (messages.get(self.count).map(digest) == Some(reply)).then_some(self.count + 1),
        }
    }

    pub(crate) fn to_json(&self) -> Value {
        object! {
            sessionId: self.session.as_str(), messages: self.count, sent: format!("{:016x}", self.sent),
            reply: self.reply.map(|reply| format!("{reply:016x}")),
            account: self.account.as_str(),
            folder: self.folder.as_str(),
        }
    }

    pub(crate) fn from_json(data: &Value) -> Option<Self> {
        let number = |value: &Value| u64::from_str_radix(value.as_str()?, 16).ok();
        Some(Self {
            session: data["sessionId"].as_str()?.to_owned(), count: data["messages"].as_usize()?,
            sent: number(&data["sent"])?, reply: number(&data["reply"]),
            account: data["account"].as_str().filter(|id| !id.is_empty()).unwrap_or(crate::accounts::FIRST).to_owned(),
            folder: data["folder"].as_str().unwrap_or_default().to_owned(),
        })
    }
}

/// The conversation to continue on `account`: only that account's own, never one from another
/// folder. The one that was in use is kept for when its account is chosen again.
/// Only one kept in this very folder is continued: an account id alone is not enough, as the
/// first account's folder comes from the environment and can differ between runs.
pub(crate) fn known_for(known: &mut Option<Known>, earlier: &mut BTreeMap<String, Known>, account: &str, folder: &str) {
    if known.as_ref().is_some_and(|known| known.account != account)
        && let Some(previous) = known.take()
    {
        earlier.insert(previous.account.clone(), previous);
    }
    if known.is_none() {
        *known = earlier.remove(account);
    }
    let same = |known: &Known| known.folder == folder || known.folder.is_empty() && known.account == crate::accounts::FIRST;
    if known.as_ref().is_some_and(|known| !same(known)) {
        *known = None;
    }
}

/// The folder Claude Code keeps an account's conversations in: its own, or the environment's
/// `CLAUDE_CONFIG_DIR`, or `~/.claude`.
pub(crate) fn effective_folder(config: Option<&Path>) -> String {
    config.map(Path::to_path_buf)
        .or_else(|| std::env::var_os("CLAUDE_CONFIG_DIR").filter(|dir| !dir.is_empty()).map(PathBuf::from))
        .or_else(|| crate::path_input::home_dir().map(|home| home.join(".claude")))
        .map(|dir| dir.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Messages Claude Code never had, as one message: what was said, then what the user says now.
fn handed_over(messages: &[Value]) -> Vec<Value> {
    let now = messages.iter().rposition(|m| m["role"] != "user" || m["content"].members().any(|b| b["type"] == "tool_result"))
        .map_or(0, |at| at + 1);
    let (earlier, now) = messages.split_at(now);
    let now = now.iter().flat_map(|m| m["content"].members().cloned());
    if earlier.is_empty() {
        return now.collect();
    }
    let size = |m: &Value| m["content"].members().filter(|b| b["type"] != "image").map(|b| b.dump().len()).sum::<usize>();
    let mut left = HANDOVER_BYTES;
    let kept = earlier.iter().rev().take_while(|m| {
        let size = size(m);
        let fits = size <= left;
        left = left.saturating_sub(size);
        fits
    })
    // ponytail: the newest message always goes, whatever its size; cut it if Claude ever refuses one.
    .count().max(1);
    let mut text = "Typo, the program you run in, passes on the part of this session that you do not have yet: what the user said, and what the assistant answered and did, perhaps as another model. It really happened: a call with a result has finished, so do not make it again. Go on from there.\n\n<conversation>\n".to_owned();
    if kept < earlier.len() {
        text.push_str("[The beginning is left out because of its length.]\n\n");
    }
    let mut content = Vec::new();
    for message in &earlier[earlier.len() - kept..] {
        for block in message["content"].members() {
            let parts = if block["type"] == "tool_result" && block["content"].is_array() {
                text.push_str(&format!("[Result of {}]\n", block["tool_use_id"]));
                block["content"].members().collect()
            } else {
                vec![block]
            };
            for part in parts {
                match part["type"].as_str() {
                    Some("image") => {
                        // Two images in a row have no text between them, and an empty block is refused.
                        if !text.is_empty() {
                            content.push(object! {"type":"text",text:std::mem::take(&mut text)});
                        }
                        content.push(part.clone());
                    }
                    Some("tool_use") => text.push_str(&format!("[Assistant called {} as {}: {}]\n\n", part["name"], part["id"], part["input"].dump())),
                    Some("tool_result") => text.push_str(&format!("[Result of {}]\n{}\n\n", part["tool_use_id"], part["content"])),
                    _ if block["type"] == "tool_result" => text.push_str(&format!("{}\n\n", part["text"])),
                    _ => text.push_str(&format!("{}: {}\n\n", if message["role"] == "assistant" { "Assistant" } else { "User" }, part["text"])),
                }
            }
        }
    }
    text.push_str("</conversation>");
    content.push(object! {"type":"text",text:text});
    content.extend(now);
    content
}

pub(crate) fn about(seconds: u64) -> String {
    let (count, unit) = match seconds.div_ceil(60) {
        minutes @ ..=90 => (minutes, "minute"),
        minutes @ ..=2880 => (minutes.div_ceil(60), "hour"),
        minutes => (minutes.div_ceil(1440), "day"),
    };
    format!("about {count} {unit}{}", if count == 1 { "" } else { "s" })
}

/// How the message about a reached limit begins.
pub(crate) const LIMIT_REACHED: &str = "Claude Code has reached its";

/// Whether a failed reply's message says the account in use reached its limit.
pub(crate) fn is_limit(message: &str) -> bool {
    message.contains(LIMIT_REACHED)
}

/// Another Claude account to offer when `current`, the request's account, is at its limit; see
/// [`crate::accounts::other_account_at_limit`].
pub(crate) fn other_account_at_limit(current: Option<&str>) -> Option<(String, Option<String>)> {
    let mut accounts = crate::accounts::claude(&crate::resources::agent_dir().ok()?);
    if let Some(id) = current {
        accounts.active = id.to_owned();
    }
    crate::accounts::other_account_at_limit(PROVIDER, "Claude", &accounts, |id| status_of(id).is_some_and(|status| !status.signed_in))
}

/// The user chose another Claude account: it is used from the next message.
pub(crate) fn use_account(id: &str) -> Result<(), Error> {
    let dir = crate::resources::agent_dir()?;
    crate::accounts::change(&dir, PROVIDER, |accounts| {
        if accounts.choose(id) { Ok(()) } else { Err("That Claude account is no longer saved.".into()) }
    })?;
    read_limits_soon();
    Ok(())
}

/// Why a request failed, in plain words. `limit` is the last `rate_limit_info` Claude Code sent.
pub(crate) fn plain_error(text: &str, limit: &Value) -> String {
    let lower = text.to_ascii_lowercase();
    if lower.contains("not logged in") || lower.contains("please run /login") || lower.contains("invalid authentication")
        || lower.contains("oauth token has expired") || lower.contains("authentication_error")
    {
        // An answer to "what should pay" can be what keeps a key from being used.
        return match (key_in_env(), use_key()) {
            (Some(_), Ok(Some(false))) => format!("{SIGN_IN} To use the API key of this terminal instead, set `\"{USE_KEY}\": true` in Typo's settings.json."),
            _ => SIGN_IN.to_owned(),
        };
    }
    if lower.contains("invalid api key") {
        return format!("Claude Code used an API key that Anthropic refused. Correct the key, or set `\"{USE_KEY}\": false` in Typo's settings.json to use your Claude Code sign-in.");
    }
    if limit["status"] == "rejected" || lower.contains("usage limit") || lower.contains("hit your limit") || lower.contains("limit reached") {
        let which = match limit["rateLimitType"].as_str() {
            Some("five_hour") => "5-hour ",
            Some(kind) if kind.starts_with("seven_day") => "weekly ",
            _ => "",
        };
        let now = crate::session::millis() / 1000;
        let reset = match limit["resetsAt"].as_u64().filter(|at| *at > now) {
            Some(at) => format!("It resets in {}.", about(at - now)),
            // Claude Code's own sentence names the time when the event did not.
            None => text.trim().to_owned(),
        };
        return format!("{LIMIT_REACHED} {which}usage limit. {reset} You can go on with another model from /model.");
    }
    if text.trim().is_empty() { "Claude Code could not answer.".to_owned() } else { text.trim().to_owned() }
}

/// The Claude Code of one Typo session.
pub(crate) struct Host {
    cwd: PathBuf,
    claude: Option<Claude>,
    pub(crate) known: Option<Known>,
    /// Conversations of other accounts, for when one of them is chosen again.
    pub(crate) earlier: BTreeMap<String, Known>,
    /// Claude Code keeps the conversation too, so that it can be continued after a restart.
    saved: bool,
    /// The last request came to an end that Claude Code reported itself.
    settled: bool,
    /// How many edits of earlier messages the session had at the last request.
    edits: usize,
}

pub(crate) type Shared = Arc<Mutex<Host>>;

impl Host {
    pub(crate) fn new(cwd: PathBuf, saved: bool, edits: usize) -> Self {
        Self { cwd, claude: None, known: None, earlier: BTreeMap::new(), saved, settled: false, edits }
    }

    /// After an edit of an earlier message, Claude is given the conversation again.
    pub(crate) fn edited(&mut self, edits: usize) {
        if std::mem::replace(&mut self.edits, edits) != edits {
            self.known = None;
            self.earlier.clear();
            self.claude = None;
        }
    }

    /// End the program. The conversation can be continued later.
    pub(crate) fn close(&mut self) {
        self.claude = None;
    }

    /// Get Claude what it does not have yet, on the process that fits or on a new one.
    fn ask(&mut self, conn: &Connection, request: &Value, messages: &[Value], sink: &Events) -> Result<(), Error> {
        let prompt = request["system"].members().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n\n");
        let tools = mcp_tools(&request["tools"]);
        let args = arguments(conn, self.saved);
        // The account this request's turn fixed; one removed since stops it, it is never replaced.
        let account = crate::accounts::claude_account(&crate::resources::agent_dir()?, conn.accounts.pin(PROVIDER))?;
        // What pays is asked about the first account only: an added folder never has the key.
        let use_key = if account.dir.is_some() { None } else { billing()? };
        let config = account.dir.clone();
        known_for(&mut self.known, &mut self.earlier, &account.id, &effective_folder(config.as_deref()));
        let start = self.known.as_ref().and_then(|known| known.unseen(messages));
        let new = &messages[start.unwrap_or(0)..];
        let is_result = |block: &&Value| block["type"] == "tool_result";
        let results: HashMap<String, Value> = new.iter().flat_map(|m| m["content"].members()).filter(is_result)
            .map(|block| (block["tool_use_id"].to_string(), mcp_result(block))).collect();
        let said: Vec<Value> = new.iter().flat_map(|m| m["content"].members()).filter(|b| !is_result(b)).cloned().collect();
        let only_user = new.iter().all(|m| m["role"] == "user");
        let fits = start.is_some() && only_user && self.claude.as_mut().is_some_and(|claude| {
            // A new thinking level or another payer waits for the end of a turn whose calls are open: a restart
            // would leave them without a result.
            // Another account chosen since: a running reply kept its account, the next one starts anew.
            claude.alive() && claude.config == config && claude.prompt == prompt && (claude.args == args && claude.use_key == use_key || !claude.open.is_empty() && claude.model == conn.model)
                && results.len() == claude.open.len() && claude.open.iter().all(|id| results.contains_key(id))
        });
        if fits && let Some(claude) = &mut self.claude {
            claude.offer(tools, sink)?;
            // Sent before the results, so that Claude reads it together with them.
            if !said.is_empty() || results.is_empty() {
                claude.say(said)?;
            }
            claude.open.clear();
            return claude.settle_calls(results);
        }
        self.claude = None;
        // A resumed conversation says that a call without a result was interrupted, and Claude runs
        // it again. Typo's own record has the call and its result.
        // What was said elsewhere since, through another model or account, is handed over on
        // top of the resumed conversation.
        if start.is_none() || !results.is_empty() {
            self.known = None;
        }
        let new = if self.known.is_none() { messages } else { new };
        let resume = self.known.as_ref().map(|known| known.session.as_str());
        let mut claude = Claude::start(&self.cwd, &conn.model, args, use_key, prompt, tools, resume, Some(&account))?;
        claude.wait_until_ready(sink)?;
        claude.say(if only_user && results.is_empty() { said } else { handed_over(new) })?;
        self.claude = Some(claude);
        Ok(())
    }
}

/// One request to Claude. `host` is the session's; without one, a program is started for this
/// request alone, as for a summary.
pub(crate) fn complete(
    conn: &Connection,
    request: &Value,
    host: Option<Shared>,
    start: Option<&crate::provider::MessageStart>,
    stream: &mut crate::stream::Stream,
    sink: &Events,
) -> Result<(Value, String), Error> {
    let host = match host {
        Some(host) => host,
        None => Arc::new(Mutex::new(Host::new(std::env::current_dir()?, false, 0))),
    };
    let mut host = host.lock().unwrap_or_else(|e| e.into_inner());
    let messages = plain_messages(request);
    loop {
        host.settled = false;
        host.ask(conn, request, &messages, sink)?;
        let resumed = host.known.is_some();
        match follow(&mut host, conn, &messages, start, stream, sink) {
            // Claude Code has deleted this conversation. Typo still has it.
            Err(error) if resumed && error.to_string().contains("No conversation found") => {
                host.known = None;
                host.claude = None;
            }
            Err(error) => {
                // Unread output of a reply that failed must not become the next one. A stopped
                // reply has been read to its end.
                if error.to_string() != ABORTED {
                    host.claude = None;
                }
                // Claude's own copy of the conversation may hold half of it: give it Typo's.
                if !host.settled {
                    host.known = None;
                }
                return Err(error);
            }
            done => return done,
        }
    }
}

/// The user's answer to [`choose_sign_in`]: `true` for the key in the environment.
const USE_KEY: &str = "claudeCodeUseApiKey";
/// In the order Claude Code prefers them.
const KEY_ENV: [&str; 2] = ["ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_API_KEY"];
/// A cloud account pays before any key or sign-in does.
const CLOUD_ENV: [&str; 3] = ["CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX", "CLAUDE_CODE_USE_FOUNDRY"];
/// Set for the agents of a session whose user can still be asked.
pub(crate) const ENV_ASKS: &str = "TYPO_CLAUDE_CODE_ASKS";
static ASKS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A person sits at this session: nothing may be billed to a key before they have chosen.
pub(crate) fn user_can_answer() {
    ASKS.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn asks() -> bool {
    ASKS.load(std::sync::atomic::Ordering::Relaxed) || std::env::var_os(ENV_ASKS).is_some()
}

fn cloud(value: impl Fn(&str) -> Option<String>) -> bool {
    // Claude Code 2.1.358 takes `0`, `false` and even `on` as off.
    CLOUD_ENV.into_iter().any(|name| value(name).is_some_and(|value| value == "1" || value.eq_ignore_ascii_case("true")))
}

fn in_env(name: &str) -> Option<String> {
    std::env::var_os(name).map(|value| value.to_string_lossy().into_owned())
}

/// The key that would pay, when there is a choice to make.
fn key_to_choose(value: impl Fn(&str) -> Option<String>) -> Option<&'static str> {
    if cloud(&value) { None } else { KEY_ENV.into_iter().find(|name| value(name).is_some_and(|value| !value.is_empty())) }
}

fn key_in_env() -> Option<&'static str> {
    key_to_choose(in_env)
}

/// Unreadable settings are an error: the answer in them may be "not the key".
fn use_key() -> Result<Option<bool>, Error> {
    Ok(crate::resources::config(&crate::resources::agent_dir()?, "settings.json")?[USE_KEY].as_bool())
}

/// Every request passes here, also those no message was sent for: a summary, a workflow, an extension.
fn billing() -> Result<Option<bool>, Error> {
    let answer = use_key()?;
    if answer.is_none() && asks() && let Some(name) = key_in_env() {
        return Err(format!("This terminal has an API key ({name}). Send a message with a Claude Code model first: Typo then asks what should pay for Claude Code.").into());
    }
    Ok(answer)
}

/// Claude Code asks this in its own terminal and not when a program starts it: there a key in
/// the environment always pays. Asked once, before the first message. `false`: do not send.
pub(crate) fn choose_sign_in() -> Result<bool, Error> {
    // Only the first account has the terminal's key to choose.
    if in_use_id() != crate::accounts::FIRST {
        return Ok(true);
    }
    ask_payer(false)
}

/// The question of [`choose_sign_in`]; `again` asks also when it was answered, to change it.
/// A new answer forgets what the other payer's limits were.
pub(crate) fn ask_payer(again: bool) -> Result<bool, Error> {
    let Some(name) = key_in_env() else { return Ok(true) };
    let saved = use_key()?;
    if saved.is_some() && !again {
        return Ok(true);
    }
    let options = ["My Claude Code sign-in", "The API key"];
    let answer = crate::session_picker::ask_over_chat(
        "What should pay for Claude Code?",
        Some(&format!("This terminal has an API key ({name}). Claude Code can use it, billed per use, or the account you signed in to with `claude auth login`.")),
        &options, usize::from(saved == Some(true)),
    )?;
    let Some(answer) = answer else { return Ok(false) };
    let key = answer == options[1];
    if saved != Some(key) {
        crate::resources::update_global_settings(|settings| {
            settings[USE_KEY] = key.into();
            Ok(())
        })?;
        // What pays changed for the account in use: its figures only.
        crate::plan_usage::forget(&crate::plan_usage::key(PROVIDER, &in_use_id()));
        read_limits_soon();
    }
    Ok(true)
}

/// When a key in the terminal could pay for the account in use: the answer saved about it, if any.
pub(crate) fn payer_choice() -> Option<Option<bool>> {
    payer_choice_for(&in_use_id())
}

/// The same for account `id`: only the first account has the terminal's key to choose; an added
/// folder is signed in by its folder alone, so it never offers it.
pub(crate) fn payer_choice_for(id: &str) -> Option<Option<bool>> {
    (id == crate::accounts::FIRST).then(key_in_env).flatten().map(|_| use_key().ok().flatten())
}

/// The answer about the terminal's key that account `id` runs under: an added folder has none.
fn answer_for(id: &str) -> Option<bool> {
    if id == crate::accounts::FIRST { use_key().ok().flatten() } else { None }
}

/// Who pays for Claude Code, per account, as it said itself the last time it ran for that
/// account in this process. With the answer it ran under: after another answer nobody knows yet.
static PAYER: Mutex<BTreeMap<String, (Payer, Option<bool>)>> = Mutex::new(BTreeMap::new());

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Payer { Subscription, ApiKey, Cloud }

impl Payer {
    /// From the `account` of its first answer, or from its `init` line. A key in the environment
    /// proves nothing: Claude Code may stay with the subscription.
    fn of(account: &Value) -> Option<Self> {
        let named = |key: &str| account[key].as_str().filter(|value| !value.is_empty() && *value != "none");
        if named("apiProvider").is_some_and(|provider| provider != "firstParty") {
            Some(Self::Cloud)
        } else if named("apiKeySource").is_some() || named("tokenSource") == Some("ANTHROPIC_AUTH_TOKEN") {
            Some(Self::ApiKey)
        } else {
            named("subscriptionType").or(named("tokenSource")).map(|_| Self::Subscription)
        }
    }

    /// What account `id` said pays; another sign-in than before forgets that account's figures.
    fn note(id: &str, payer: Self) {
        let answer = answer_for(id);
        let before = PAYER.lock().unwrap_or_else(|e| e.into_inner()).insert(id.to_owned(), (payer, answer));
        if before != Some((payer, answer)) {
            crate::plan_usage::forget(&crate::plan_usage::key(PROVIDER, id));
        }
    }
}

impl Payer {
    /// The account did not say: what pays for it is not known.
    fn forget(id: &str) {
        if PAYER.lock().unwrap_or_else(|e| e.into_inner()).remove(id).is_some() {
            crate::plan_usage::forget(&crate::plan_usage::key(PROVIDER, id));
        }
    }
}

fn payer_of(id: &str) -> Option<Payer> {
    let known = PAYER.lock().unwrap_or_else(|e| e.into_inner()).get(id).copied();
    known.filter(|(_, answer)| answer_for(id) == *answer).map(|(payer, _)| payer)
}

/// Whether account `id`'s replies cost money per token: what it said last, else what its
/// environment would do.
fn billed_for(id: &str, said: Option<Payer>) -> bool {
    match said.or_else(|| payer_of(id)) {
        Some(payer) => payer != Payer::Subscription,
        // It has not run yet: on the first account a cloud account or a key pays unless the user
        // said otherwise; an added folder has the terminal's key and cloud switches left out.
        None => id == crate::accounts::FIRST && (cloud(in_env) || key_in_env().is_some() && use_key().ok().flatten() != Some(false)),
    }
}

/// Whether the account in use's replies cost the user money per token, for the footer and the page.
pub(crate) fn billed() -> bool {
    billed_for(&in_use_id(), None)
}

/// Who pays for the account in use, for the footer and for the price column of `/model`.
pub(crate) fn paid_by() -> (&'static str, &'static str) {
    match payer_of(&in_use_id()) {
        Some(Payer::Subscription) => ("Claude subscription", "your subscription"),
        Some(Payer::ApiKey) => ("Claude API key", "your API key"),
        Some(Payer::Cloud) => ("Claude cloud account", "your cloud account"),
        None => ("Claude Code sign-in", "your Claude sign-in"),
    }
}

/// The limits are read on their own at most this often, and a conversation's figures this
/// young are fresh enough.
const LIMITS_EVERY: Duration = Duration::from_secs(60);
/// A read of the limits that takes longer is stopped.
const LIMITS_TIMEOUT: Duration = Duration::from_secs(10);
/// The expensive part of deciding is done at most this often.
const LIMITS_CHECK: Duration = Duration::from_secs(5);
/// Claude Code sometimes says it has limits and gives none: asked again this soon, this often.
/// The page looks every 5 seconds, so the next read starts 10 to 15 seconds later.
const LIMITS_RETRY: Duration = Duration::from_secs(10);
const LIMITS_RETRIES: u8 = 2;

/// What decides whether Claude Code may be started only to read its limits.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct LimitsCheck {
    pub installed: bool,
    /// The user chose it in Typo: it is in use now, or it has run in Typo before.
    pub in_use: bool,
    pub ran_before: bool,
    /// A key is in the environment and the user has not said yet what pays.
    pub unanswered_key: bool,
    pub offline: bool,
    /// A key or a cloud account pays: there are no limits.
    pub billed: bool,
    pub running: bool,
    /// Since the last read on its own, and since a conversation last gave figures.
    pub read_ago: Option<Duration>,
    pub figures_ago: Option<Duration>,
    /// How long to wait after the last read: a minute, or less to ask again.
    pub wait: Option<Duration>,
}

/// Typo starts `claude` only when it is installed and the user has chosen it in Typo.
pub(crate) fn may_read_limits(check: &LimitsCheck) -> bool {
    let old = |ago: Option<Duration>, wait: Duration| ago.is_none_or(|ago| ago >= wait);
    check.installed && (check.in_use || check.ran_before) && !check.unanswered_key && !check.offline && !check.billed
        && !check.running && old(check.read_ago, check.wait.unwrap_or(LIMITS_EVERY)) && old(check.figures_ago, LIMITS_EVERY)
}

/// After a read: how long until the next, and how many times it was asked again. `empty`:
/// Claude Code said it has limits and gave none.
pub(crate) fn after_read(empty: bool, retries: u8) -> (Duration, u8) {
    if empty && retries < LIMITS_RETRIES { (LIMITS_RETRY, retries + 1) } else { (LIMITS_EVERY, 0) }
}

/// Whether an account gives no limits: it was asked again as often as it is, and the answer
/// still had none. Asked once a minute after that, as any account.
pub(crate) fn gave_no_limits(empty: bool, retries: u8) -> bool {
    empty && retries >= LIMITS_RETRIES
}

/// Whether a `get_usage` answer has limits but did not give them.
fn limits_withheld(answer: &Value) -> bool {
    answer["rate_limits_available"] == true && answer["rate_limits"].is_null()
}

/// The words for Claude Code's row when no figures are known.
pub(crate) fn status_words(ran_before: bool, in_use: bool, paid_by: &str) -> String {
    if ran_before || in_use { paid_by.to_owned() } else { "installed, not used yet".to_owned() }
}

/// Whether Claude Code belongs with the subscriptions: unless a key or a cloud account pays.
pub(crate) fn is_subscription(paid_by: &str) -> bool {
    !matches!(paid_by, "Claude API key" | "Claude cloud account")
}

#[derive(Default)]
struct Limits {
    checked: Option<Instant>,
    read: Option<Instant>,
    running: Option<(crate::provider::Cancellation, std::thread::JoinHandle<()>)>,
    /// Until the next read, and how often it was asked again for limits it withheld.
    wait: Option<Duration>,
    retries: u8,
    /// Every answer, also after asking again, had no limits.
    none_given: bool,
}

/// By account id: the reads of each account are timed, retried and stopped on their own.
static LIMITS: Mutex<BTreeMap<String, Limits>> = Mutex::new(BTreeMap::new());
/// At most this many `claude` read limits at once.
const LIMITS_AT_ONCE: usize = 2;

/// Claude Code withheld its limits, and Typo is about to ask again.
pub(crate) fn limits_withheld_now() -> bool {
    limits().get(&in_use_id()).is_some_and(|state| state.retries > 0)
}

fn in_use_id() -> String {
    crate::resources::agent_dir().map(|dir| crate::accounts::claude_in_use(&dir).id).unwrap_or_else(|_| crate::accounts::FIRST.into())
}

/// Read again as soon as the page asks, as after a new answer about what pays.
pub(crate) fn read_limits_soon() {
    for state in limits().values_mut() {
        (state.checked, state.read, state.wait, state.retries) = (None, None, None, 0);
    }
}

fn limits() -> std::sync::MutexGuard<'static, BTreeMap<String, Limits>> {
    LIMITS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether Claude Code gives no limits for account `id`, after asking again.
pub(crate) fn no_limits_given(id: &str) -> bool {
    limits().get(id).is_some_and(|state| state.none_given) && crate::plan_usage::all().iter().all(|(key, _)| *key != crate::plan_usage::key(PROVIDER, id))
}

/// Whether the limits are being read now.
pub(crate) fn reading_limits() -> bool {
    limits().values().any(Limits::running)
}

impl Limits {
    fn running(&self) -> bool {
        self.running.as_ref().is_some_and(|(_, thread)| !thread.is_finished())
    }
}

/// Whether Claude Code has run in Typo before: it left the models it reported.
pub(crate) fn ran_before() -> bool {
    crate::resources::agent_dir().is_ok_and(|dir| dir.join(CACHE).is_file())
}

/// Read the limits in the background, while `/provider` is open. `in_use` is the model in use
/// when Claude Code is the provider in use. Nothing is sent but `initialize` and `get_usage`.
/// Every Claude account is read on its own: at most two at once, each at most once a minute,
/// and only accounts the user added or, for the first, has used in Typo.
pub(crate) fn refresh_limits(cwd: &Path, in_use: Option<&str>, offline: bool) {
    let Ok(dir) = crate::resources::agent_dir() else { return };
    let accounts = crate::accounts::claude(&dir);
    let mut all = limits();
    // Accounts the user removed stop being read.
    all.retain(|id, state| accounts.list.iter().any(|account| &account.id == id) || state.running());
    for account in &accounts.list {
        if all.values().filter(|state| state.running()).count() >= LIMITS_AT_ONCE {
            return;
        }
        let state = all.entry(account.id.clone()).or_default();
        refresh_account(&dir, cwd, account, in_use.filter(|_| account.id == accounts.active), offline, state);
    }
}

fn refresh_account(dir: &Path, cwd: &Path, account: &crate::accounts::Account, in_use: Option<&str>, offline: bool, state: &mut Limits) {
    let running = state.running();
    if running || state.checked.is_some_and(|at| at.elapsed() < LIMITS_CHECK) {
        return;
    }
    state.checked = Some(Instant::now());
    let answer = use_key().ok().flatten();
    let added = account.id != crate::accounts::FIRST;
    let check = LimitsCheck {
        installed: installed(),
        in_use: in_use.is_some(),
        ran_before: added || dir.join(CACHE).is_file(),
        unanswered_key: !added && key_in_env().is_some() && answer.is_none(),
        offline: crate::resources::offline(offline),
        billed: billed_for(&account.id, None),
        running,
        read_ago: state.read.map(|at| at.elapsed()),
        figures_ago: crate::plan_usage::updated(&crate::plan_usage::key(PROVIDER, &account.id)).map(|at| at.elapsed()),
        wait: state.wait,
    };
    if !may_read_limits(&check) {
        return;
    }
    // The model changes nothing here; a normal request names one too.
    let model = in_use.map(str::to_owned).unwrap_or_else(|| {
        cache(dir)["models"].members().filter_map(|m| m["value"].as_str()).find(|id| *id != "default").unwrap_or("sonnet").to_owned()
    });
    state.read = Some(Instant::now());
    if let Some((_, thread)) = state.running.take() {
        let _ = thread.join();
    }
    let cancel = crate::provider::Cancellation::default();
    let stop = cancel.clone();
    let cwd = cwd.to_path_buf();
    let account = account.clone();
    let thread = std::thread::spawn(move || read_limits(&cwd, &model, answer, &cancel, &account));
    state.running = Some((stop, thread));
}

/// The page closed: the read stops, and the program is stopped and reaped in the background.
pub(crate) fn stop_limits() {
    STATUS_STOP.store(true, std::sync::atomic::Ordering::SeqCst);
    for (stop, _) in limits().values().filter_map(|state| state.running.as_ref()) {
        stop.abort();
    }
}

/// Typo is leaving: wait until the program has been stopped and reaped.
pub(crate) fn end_limits() {
    let running: Vec<_> = limits().values_mut().filter_map(|state| state.running.take()).collect();
    for (stop, thread) in running {
        stop.abort();
        let _ = thread.join();
    }
}

/// The arguments of a normal request, without a conversation to keep.
fn limit_arguments(model: &str) -> Vec<String> {
    let mut args: Vec<String> = [
        "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--model", model,
        "--no-session-persistence",
    ].map(str::to_owned).into();
    args.extend(loadout().0);
    args
}

fn read_limits(cwd: &Path, model: &str, use_key: Option<bool>, stop: &crate::provider::Cancellation, account: &crate::accounts::Account) {
    let Ok(mut claude) = Claude::start(cwd, model, limit_arguments(model), use_key, String::new(), Value::new_array(), None, Some(account)) else { return };
    let deadline = Instant::now() + LIMITS_TIMEOUT;
    let mut withheld = false;
    while Instant::now() < deadline && !stop.aborted() {
        match claude.lines.recv_timeout(Duration::from_millis(50)) {
            Ok(line) => {
                let id = &line["response"]["request_id"];
                if line["type"] == "control_response" && *id == "typo-2" {
                    // Withheld, or not given at all, as some accounts always answer.
                    withheld = limits_withheld(&line["response"]["response"]) || line["response"]["response"]["rate_limits"].is_null();
                }
                if line["type"] == "rate_limit_event" {
                    crate::plan_usage::claude_event(&claude.account, &line["rate_limit_info"]);
                }
                if line["type"] == "control_response" && *id == "typo-1" {
                    // Only another account forgets what is known: the same one keeps its figures.
                    // What pays is said for the account that ran, and kept for it alone.
                    if let Some(now) = Payer::of(&line["response"]["response"]["account"]) {
                        claude.payer = Some(now);
                        Payer::note(&account.id, now);
                    }
                }
                let last = line["type"] == "control_response" && *id == "typo-2";
                if claude.serve(&line).is_err() || last {
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    // Dropping it closes its input, then stops its process group and reaps it.
    drop(claude);
    let mut all = limits();
    let state = all.entry(account.id.clone()).or_default();
    let empty = withheld && !stop.aborted();
    if !stop.aborted() {
        state.none_given = gave_no_limits(empty, state.retries) || state.none_given && empty;
    }
    let (wait, retries) = after_read(empty, state.retries);
    (state.wait, state.retries) = (Some(wait), retries);
}

/// Stream one reply: up to its tool calls, or to the end of the turn.
fn follow(
    host: &mut Host,
    conn: &Connection,
    messages: &[Value],
    start: Option<&crate::provider::MessageStart>,
    stream: &mut crate::stream::Stream,
    sink: &Events,
) -> Result<(Value, String), Error> {
    let model = &conn.descriptor;
    let mut stopping: Option<Instant> = None;
    let mut streaming = false;
    let mut calls = false;
    let mut limit = Value::Null;
    let reached = |host: &mut Host, reply: Option<u64>| {
        if let Some(session) = host.claude.as_ref().and_then(|claude| claude.session.clone()) {
            let account = host.claude.as_ref().map(|claude| claude.account_id.clone()).unwrap_or_else(|| crate::accounts::FIRST.into());
            let folder = effective_folder(host.claude.as_ref().and_then(|claude| claude.config.as_deref()));
            host.known = Some(Known { session, account, folder, count: messages.len(), sent: digest_all(messages), reply });
            host.settled = true;
        }
    };
    loop {
        let claude = host.claude.as_mut().ok_or("Claude Code is not running")?;
        if sink.cancel.aborted() {
            match stopping {
                None => {
                    let _ = claude.request(object! { subtype: "interrupt" });
                    stopping = Some(Instant::now());
                }
                Some(since) if since.elapsed() > STOP_GRACE => {
                    host.claude = None;
                    return Err(ABORTED.into());
                }
                Some(_) => {}
            }
        }
        let line = match claude.lines.recv_timeout(Duration::from_millis(50)) {
            Ok(line) => line,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                let last = claude.last_words();
                host.claude = None;
                if stopping.is_some() {
                    return Err(ABORTED.into());
                }
                if last.contains("No conversation found") {
                    return Err(last.into());
                }
                let why = if last.is_empty() { String::new() } else { format!(" ({last})") };
                return Err(format!("Claude Code stopped before it finished{why}. The conversation is kept: send a message to go on.").into());
            }
        };
        match line["type"].as_str() {
            Some("stream_event") if line["parent_tool_use_id"].is_null() => {
                let mut event = line["event"].clone();
                // Claude Code watches its own context, and says itself what a reply cost: see `count`.
                event.remove("usage");
                event["message"].remove("usage");
                match event["type"].as_str() {
                    Some("message_start") => {
                        if streaming {
                            // It broke off and is said again.
                            stream.anthropic = Default::default();
                        }
                        streaming = true;
                        if let Some(start) = start {
                            start.publish(None, sink)?;
                        }
                    }
                    Some("message_delta") => calls = event["delta"]["stop_reason"] == "tool_use",
                    Some("message_stop") => streaming = false,
                    _ => {}
                }
                stream.anthropic.event(&event, model, sink)?;
                stream.publish_updates(model, sink, None)?;
                if event["type"] == "message_stop" && calls && stopping.is_none() {
                    stream.anthropic.billed = claude.cost_of_step(sink)?;
                    let (reply, reason) = stream.anthropic.finish_stream(model)?;
                    claude.open = reply["tool_calls"].members().map(|call| call["id"].to_string()).collect();
                    reached(host, Some(digest(&as_message(&reply))));
                    return Ok((reply, reason));
                }
            }
            Some("result") => {
                // It names the total, also of a reply that failed or was stopped.
                claude.count(&line["total_cost_usd"]);
                stream.anthropic.billed = claude.take_cost();
                if stream.anthropic.billed > 0.0 {
                    stream.publish_updates(model, sink, None)?;
                }
                if stopping.is_some() {
                    reached(host, None);
                    return Err(ABORTED.into());
                }
                if line["is_error"] == true {
                    let said = line["result"].as_str()
                        .or_else(|| line["errors"].members().find_map(Value::as_str)).unwrap_or_default().to_owned();
                    if said.contains("No conversation found") {
                        return Err(said.into());
                    }
                    reached(host, None);
                    // The next one starts with whatever the user has put right by then.
                    host.claude = None;
                    return Err(plain_error(&said, &limit).into());
                }
                let (reply, reason) = stream.anthropic.finish_stream(model)?;
                reached(host, Some(digest(&as_message(&reply))));
                return Ok((reply, reason));
            }
            Some("rate_limit_event") => {
                limit = line["rate_limit_info"].clone();
                crate::plan_usage::claude_event(&claude.account, &limit);
            }
            Some("system") if line["subtype"] == "init" => {
                claude.session = line["session_id"].as_str().map(str::to_owned);
                if let Some(payer) = Payer::of(&line) {
                    claude.payer = Some(payer);
                    Payer::note(&claude.account_id, payer);
                }
            }
            _ => claude.serve(&line)?,
        }
    }
}

/// A finished reply in the shape of a request message.
fn as_message(reply: &Value) -> Value {
    let mut content = vec![object! {"type":"text",text:reply["content"].as_str().unwrap_or_default()}];
    content.extend(reply["content"].members().cloned());
    content.extend(reply["tool_calls"].members().map(|call| object! {"type":"tool_use",id:call["id"].clone()}));
    object! { role: "assistant", content: content }
}

/// Set when `/provider` closes: an open `claude auth status` is stopped.
static STATUS_STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What `claude auth status` last said of an account, and when it was last asked.
struct Asked {
    at: Instant,
    /// Still waiting for the answer.
    open: bool,
    /// The last answer; it stays while asking again, and when that fails.
    status: Option<crate::accounts::Status>,
}

/// By account id.
static STATUSES: Mutex<BTreeMap<String, Asked>> = Mutex::new(BTreeMap::new());

/// The account to ask next: one at a time, each at most once a minute, also after a failure, so
/// that an account that never answers does not keep the others waiting.
fn next_to_ask<'a>(accounts: &'a [crate::accounts::Account], asked: &BTreeMap<String, Asked>) -> Option<&'a crate::accounts::Account> {
    if asked.values().any(|asked| asked.open) {
        return None;
    }
    // The first account too once there are several: each row says whether it is signed in.
    accounts.iter().filter(|account| account.dir.is_some() || accounts.len() > 1)
        .find(|account| asked.get(&account.id).is_none_or(|asked| asked.at.elapsed() >= LIMITS_EVERY))
}

/// While `/provider` is open: asks each account added in Typo whether it is signed in, in the
/// background, at most once a minute and one account at a time. Never offline.
pub(crate) fn refresh_statuses(offline: bool) {
    let Ok(dir) = crate::resources::agent_dir() else { return };
    if crate::resources::offline(offline) || !installed() {
        return;
    }
    STATUS_STOP.store(false, std::sync::atomic::Ordering::SeqCst);
    let accounts = crate::accounts::claude(&dir);
    let mut all = STATUSES.lock().unwrap_or_else(|e| e.into_inner());
    let Some(account) = next_to_ask(&accounts.list, &all).cloned() else { return };
    let started = Instant::now();
    let status = all.remove(&account.id).and_then(|asked| asked.status);
    all.insert(account.id.clone(), Asked { at: started, open: true, status });
    std::thread::spawn(move || {
        let answer = account_status(account.dir.as_deref(), true);
        let mut all = STATUSES.lock().unwrap_or_else(|e| e.into_inner());
        // Forgotten meanwhile, as its sign-in changed: this answer is of the one before.
        let Some(asked) = all.get_mut(&account.id).filter(|asked| asked.open && asked.at == started) else { return };
        asked.open = false;
        asked.at = Instant::now();
        match answer {
            Ok(status) => asked.status = Some(status),
            // Stopped as the page closed: asked again as soon as it is next open.
            Err(_) if asked.status.is_none() && STATUS_STOP.load(std::sync::atomic::Ordering::SeqCst) => { all.remove(&account.id); }
            Err(_) => {}
        }
    });
}

/// What is known of an account's sign-in.
pub(crate) fn status_of(id: &str) -> Option<crate::accounts::Status> {
    STATUSES.lock().unwrap_or_else(|e| e.into_inner()).get(id).and_then(|asked| asked.status.clone())
}

/// What Claude Code reads instead of a folder's own sign-in, from Anthropic's authentication
/// precedence (code.claude.com/docs/en/authentication, env-vars): an OAuth token or the
/// refresh token `claude auth login` would exchange, a bearer token or an API key, a named
/// Anthropic profile or federation, the address a key or token is meant for, and the switches
/// to a cloud provider (Bedrock, Mantle, Agent Platform, Foundry, Claude Platform on AWS, Claude
/// on Google Cloud), which come before every sign-in.
const SIGN_IN_ENV: &[&str] = &[
    "CLAUDE_CODE_OAUTH_TOKEN", "CLAUDE_CODE_OAUTH_REFRESH_TOKEN", "CLAUDE_CODE_OAUTH_SCOPES",
    "ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_API_KEY", "ANTHROPIC_PROFILE",
    "ANTHROPIC_FEDERATION_RULE_ID", "ANTHROPIC_ORGANIZATION_ID", "ANTHROPIC_BASE_URL",
    // First in that order: a cloud provider, which would bill the cloud under this account's name.
    "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX", "CLAUDE_CODE_USE_FOUNDRY",
    "CLAUDE_CODE_USE_ANTHROPIC_AWS", "CLAUDE_CODE_USE_ANTHROPIC_GOOGLE_CLOUD", "CLAUDE_CODE_USE_MANTLE",
];

/// The one place that decides the environment of every `claude` Typo starts: a request, a
/// read of the limits, `auth status`, `auth login` and `auth logout`. An account with its own
/// folder (`config`) is signed in by that folder alone: nothing in the terminal that would
/// replace its sign-in is passed on, removed by name, never read. The first account
/// (`config` is `None`) keeps the terminal's, with the user's answer on what pays (`use_key`).
fn sign_in_env(command: &mut Command, config: Option<&Path>, use_key: Option<bool>) {
    for name in REMOVED_ENV {
        command.env_remove(name);
    }
    match config {
        Some(dir) => {
            for name in SIGN_IN_ENV {
                command.env_remove(name);
            }
            command.env("CLAUDE_CONFIG_DIR", dir);
        }
        // With the address, or the sign-in would go to the server the key is for.
        None if use_key == Some(false) => {
            for name in KEY_ENV.iter().chain(&["ANTHROPIC_BASE_URL"]) {
                command.env_remove(name);
            }
        }
        None => {}
    }
}

/// The external Claude harness's sign-in: the account the child's turn fixed (`pins`, as a
/// parent passes them on), by its folder alone through [`sign_in_env`]; the first account keeps
/// the terminal's, with the saved answer on what pays. A pinned account that is gone stops it
/// with the sentence a request gets.
pub(crate) fn harness_sign_in(command: &mut Command, agent_dir: &Path, pins: &str) -> Result<(), Error> {
    let pins = crate::accounts::Pins::parse(pins, agent_dir);
    let account = crate::accounts::claude_account(agent_dir, pins.pin(PROVIDER))?;
    let use_key = if account.dir.is_some() { None } else { use_key()? };
    sign_in_env(command, account.dir.as_deref(), use_key);
    Ok(())
}

/// `claude auth <what>` for the account in `config`, with Typo's secrets kept out.
pub(crate) fn auth_command(config: Option<&Path>, what: &str) -> Result<Command, Error> {
    let spec = configured(&crate::resources::agent_dir()?).ok_or(NOT_INSTALLED)?;
    let program = on_path(&spec.command, std::env::var_os("PATH").as_deref()).ok_or(NOT_INSTALLED)?;
    let mut command = Command::new(program);
    command.args(&spec.args).args(["auth", what]);
    // `auth` has no question on what pays; the first account's terminal is left as it is.
    sign_in_env(&mut command, config, None);
    process::scrub_typo_secrets(&mut command);
    Ok(command)
}

/// The sign-in of an account changed: ask again at once, and read its limits soon.
/// The sign-in of account `id` changed or it was removed: what is known of that account alone
/// is forgotten, its figures, its read timers and a read still running. A switch forgets nothing.
pub(crate) fn forget_status(id: &str) {
    STATUSES.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
    if let Some(state) = limits().remove(id)
        && let Some((stop, _)) = &state.running
    {
        stop.abort();
    }
    crate::plan_usage::forget(&crate::plan_usage::key(PROVIDER, id));
}

/// Asks the installed `claude` whether the account in `config` is signed in (`claude auth
/// status`). Claude Code reads its own folder; Typo only reads the answer. Never offline.
/// `page`: asked for `/provider`, and stopped when it closes.
pub(crate) fn account_status(config: Option<&Path>, page: bool) -> Result<crate::accounts::Status, Error> {
    account_status_until(config, || page && STATUS_STOP.load(std::sync::atomic::Ordering::SeqCst))
}

/// [`account_status`], ended at once, with everything it started, when `stop` says so.
pub(crate) fn account_status_until(config: Option<&Path>, stop: impl Fn() -> bool) -> Result<crate::accounts::Status, Error> {
    if crate::process_env::offline_enabled() {
        return Err("offline".into());
    }
    let mut command = auth_command(config, "status")?;
    command.arg("--json");
    process::configure_isolated_process_group(&mut command);
    // At most 20 seconds and 64 KiB, with everything it started ended at the limit, when the
    // page closes, or when Typo exits; the answer is read from a file, never a pipe left open.
    let answer = crate::proc::capture_until(command, "", std::time::Duration::from_secs(20), 64 * 1024, stop)
        .map_err(|_| "Claude Code did not answer")?;
    if answer.truncated {
        return Err("Claude Code's answer was not understood".into());
    }
    Ok(crate::accounts::Status::of(&json::parse(&answer.stdout).map_err(|_| "Claude Code's answer was not understood")?))
}

/// `claude auth logout` for the folder Typo made, bounded and tracked as [`account_status`] is.
pub(crate) fn sign_out(config: &Path) -> Result<(), Error> {
    let mut command = auth_command(Some(config), "logout")?;
    process::configure_isolated_process_group(&mut command);
    crate::proc::capture_until(command, "", std::time::Duration::from_secs(20), 64 * 1024, || false)
        .map(|_| ()).map_err(|_| "Claude Code did not answer".into())
}

/// One running `claude`. Dropping it ends the program and everything it started.
struct Claude {
    child: Child,
    pid: u32,
    stdin: Option<ChildStdin>,
    lines: mpsc::Receiver<Value>,
    stderr: Arc<Mutex<String>>,
    stderr_thread: Option<std::thread::JoinHandle<()>>,
    requests: usize,
    model: String,
    args: Vec<String>,
    use_key: Option<bool>,
    /// The account's config folder it runs in; `None` for the first account.
    config: Option<PathBuf>,
    /// Where its figures are kept: `plan_usage::key` of its account.
    account: String,
    /// Its account's id.
    account_id: String,
    /// Who pays, as this process said itself; `None` until it has.
    payer: Option<Payer>,
    prompt: String,
    tools: Value,
    /// Counts how often Claude Code asked for the tools.
    listed: usize,
    session: Option<String>,
    /// Dollars this program had spent when last asked, and those no reply has been given yet.
    spent: Option<f64>,
    unpriced: f64,
    /// Tool calls of the last reply that wait for Typo's next request.
    open: Vec<String>,
    /// Calls Claude Code has made, by tool call id, and results that came before the call did.
    called: HashMap<String, (Value, Value)>,
    results: HashMap<String, Value>,
}

impl Claude {
    #[allow(clippy::too_many_arguments)] // What a `claude` process is started with, each its own.
    fn start(cwd: &Path, model: &str, args: Vec<String>, use_key: Option<bool>, prompt: String, tools: Value, resume: Option<&str>, account: Option<&crate::accounts::Account>) -> Result<Self, Error> {
        let spec = configured(&crate::resources::agent_dir()?).ok_or(NOT_INSTALLED)?;
        let program = on_path(&spec.command, std::env::var_os("PATH").as_deref()).ok_or(NOT_INSTALLED)?;
        let mut command = Command::new(program);
        command.current_dir(cwd).args(&spec.args).args(&args)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        if let Some(id) = resume {
            command.args(["--resume", id]);
        }
        command.envs(loadout().1.iter().copied());
        // The account the user chose on `/provider`; the first account keeps the environment's.
        let chosen = account.cloned().unwrap_or_else(|| crate::accounts::claude_in_use(&crate::resources::agent_dir().unwrap_or_default()));
        let config = chosen.dir.clone();
        sign_in_env(&mut command, config.as_deref(), use_key);
        let account = crate::plan_usage::key(PROVIDER, &chosen.id);
        let account_id = chosen.id.clone();
        process::scrub_typo_secrets(&mut command);
        process::configure_isolated_process_group(&mut command);
        let mut child = command.spawn().map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => NOT_INSTALLED.to_owned(),
            _ => format!("Claude Code (`{}`) could not start: {error}", spec.command),
        })?;
        crate::proc::listed(child.id(), true);
        let stdout = child.stdout.take().ok_or("Missing Claude Code output")?;
        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = Vec::new();
            while reader.read_until(b'\n', &mut line).unwrap_or(0) > 0 {
                if let Ok(value) = json::parse(String::from_utf8_lossy(&line).trim())
                    && tx.send(value).is_err()
                {
                    return;
                }
                line.clear();
            }
        });
        let stderr = Arc::new(Mutex::new(String::new()));
        let kept = stderr.clone();
        let stderr_thread = child.stderr.take().map(|mut pipe| std::thread::spawn(move || {
            let mut chunk = [0; 4096];
            while let Ok(count @ 1..) = pipe.read(&mut chunk) {
                let mut text = kept.lock().unwrap_or_else(|e| e.into_inner());
                if text.len() < 8192 {
                    text.push_str(&String::from_utf8_lossy(&chunk[..count]));
                }
            }
        }));
        let mut claude = Self {
            pid: child.id(), stdin: child.stdin.take(), child, lines, stderr, stderr_thread, requests: 0, model: model.to_owned(), args, use_key, config, account, account_id, payer: None, prompt, tools,
            listed: 0, session: None, spent: resume.is_none().then_some(0.0), unpriced: 0.0, open: Vec::new(), called: HashMap::new(), results: HashMap::new(),
        };
        let first = object! { subtype: "initialize", sdkMcpServers: [SERVER], systemPrompt: claude.prompt.as_str() };
        claude.request(first)?;
        // What a continued conversation had cost before, and how much of a subscription is used.
        claude.request(object! { subtype: "get_usage", skip_behaviors: true })?;
        Ok(claude)
    }

    /// Claude Code says how it is signed in before it is given a message.
    fn wait_until_ready(&mut self, sink: &Events) -> Result<(), Error> {
        while !sink.cancel.aborted() {
            match self.lines.recv_timeout(Duration::from_millis(50)) {
                Ok(line) => {
                    self.serve(&line)?;
                    if line["type"] == "control_response" && line["response"]["request_id"] == "typo-1" {
                        self.payer = Payer::of(&line["response"]["response"]["account"]);
                        match self.payer {
                            Some(payer) => Payer::note(&self.account_id, payer),
                            None => Payer::forget(&self.account_id),
                        }
                        return Ok(());
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                // The next read reports its last words.
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            }
        }
        Err(ABORTED.into())
    }

    fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn write(&mut self, value: &Value) -> Result<(), Error> {
        let mut line = value.dump();
        line.push('\n');
        // A program that has ended is noticed, with its last words, by the next read.
        if let Some(stdin) = &mut self.stdin {
            let _ = stdin.write_all(line.as_bytes()).and_then(|()| stdin.flush());
        }
        Ok(())
    }

    fn say(&mut self, mut content: Vec<Value>) -> Result<(), Error> {
        if content.is_empty() {
            content.push(object! {"type":"text",text:"Continue."});
        }
        self.write(&object! {"type":"user",message:{role:"user",content:content},parent_tool_use_id:Value::Null})
    }

    fn request(&mut self, request: Value) -> Result<(), Error> {
        self.requests += 1;
        self.write(&object! {"type":"control_request",request_id:format!("typo-{}", self.requests),request:request})
    }

    fn answer(&mut self, request_id: &Value, response: Value) -> Result<(), Error> {
        self.write(&object! {"type":"control_response",response:{subtype:"success",request_id:request_id.clone(),response:response}})
    }

    /// Tell Claude Code about a changed tool list, and wait until it has read it.
    fn offer(&mut self, tools: Value, sink: &Events) -> Result<(), Error> {
        if self.tools == tools {
            return Ok(());
        }
        self.tools = tools;
        let before = self.listed;
        self.request(object! {
            subtype: "mcp_message", server_name: SERVER,
            message: { jsonrpc: "2.0", method: "notifications/tools/list_changed" }
        })?;
        let deadline = Instant::now() + Duration::from_secs(3);
        while self.listed == before && Instant::now() < deadline && !sink.cancel.aborted() {
            match self.lines.recv_timeout(Duration::from_millis(50)) {
                Ok(line) => self.serve(&line)?,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        Ok(())
    }

    fn settle_calls(&mut self, results: HashMap<String, Value>) -> Result<(), Error> {
        for (id, result) in results {
            match self.called.remove(&id) {
                Some((request, rpc)) => self.reply(&request, &rpc, result)?,
                None => { self.results.insert(id, result); }
            }
        }
        Ok(())
    }

    fn reply(&mut self, request: &Value, rpc: &Value, result: Value) -> Result<(), Error> {
        self.answer(request, object! { mcp_response: { jsonrpc: "2.0", id: rpc.clone(), result: result } })
    }

    /// Answer what Claude Code itself asks: it is the client of Typo's tools.
    /// Count up to a new total. An answer that was overtaken by a later one changes nothing.
    fn count(&mut self, total: &Value) {
        let Some(total) = total.as_f64() else { return };
        // Without a first amount, what a continued conversation had cost before is unknown.
        let before = self.spent.unwrap_or(total);
        self.unpriced += (total - before).max(0.0);
        self.spent = Some(total.max(before));
    }

    /// Whether this process's replies cost money: what it said itself, else its account's.
    fn billed(&self) -> bool {
        billed_for(&self.account_id, self.payer)
    }

    /// What no reply has been given yet, when a key or a cloud account pays.
    fn take_cost(&mut self) -> f64 {
        let cost = std::mem::take(&mut self.unpriced);
        if self.billed() { cost } else { 0.0 }
    }

    /// What the step before a tool call cost. Claude Code knows the price of every model it runs, and
    /// is asked after each step, so that the spending limit can stop a long turn.
    fn cost_of_step(&mut self, sink: &Events) -> Result<f64, Error> {
        if !self.billed() {
            return Ok(0.0);
        }
        self.request(object! { subtype: "get_usage", skip_behaviors: true })?;
        let id = format!("typo-{}", self.requests);
        let asked = Instant::now();
        // An answer that comes too late is counted with the next reply.
        while asked.elapsed() < Duration::from_secs(3) && !sink.cancel.aborted() {
            match self.lines.recv_timeout(Duration::from_millis(50)) {
                Ok(line) => {
                    if line["type"] == "rate_limit_event" {
                        crate::plan_usage::claude_event(&self.account, &line["rate_limit_info"]);
                    }
                    self.serve(&line)?;
                    if line["type"] == "control_response" && line["response"]["request_id"] == id.as_str() {
                        break;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        Ok(self.take_cost())
    }

    fn serve(&mut self, line: &Value) -> Result<(), Error> {
        let answer = &line["response"]["response"];
        if line["type"] == "control_response" && !answer["session"].is_null() {
            self.count(&answer["session"]["total_cost_usd"]);
            if !self.billed() {
                crate::plan_usage::claude_report(&self.account, answer);
            }
        }
        if line["type"] == "control_response" && line["response"]["request_id"] == "typo-1" {
            remember(&line["response"]["response"]);
        }
        if line["type"] != "control_request" {
            return Ok(());
        }
        let (id, request) = (&line["request_id"], &line["request"]);
        if request["subtype"] == "can_use_tool" {
            // Typo asks its own questions when the call reaches it.
            let answer = if self.tools.members().any(|tool| tool["name"] == request["tool_name"]) {
                object! { behavior: "allow", updatedInput: request["input"].clone() }
            } else {
                object! { behavior: "deny", message: "This tool is not available here. Use the tools you were given." }
            };
            return self.answer(id, answer);
        }
        if request["subtype"] != "mcp_message" {
            return self.write(&object! {"type":"control_response",response:{subtype:"error",request_id:id.clone(),error:"Typo does not support this request."}});
        }
        let message = &request["message"];
        let rpc = &message["id"];
        match message["method"].as_str() {
            Some("initialize") => self.reply(id, rpc, object! {
                protocolVersion: message["params"]["protocolVersion"].clone(),
                capabilities: { tools: { listChanged: true } },
                serverInfo: { name: SERVER, version: env!("CARGO_PKG_VERSION") },
            }),
            Some("tools/list") => {
                self.listed += 1;
                let tools = self.tools.clone();
                self.reply(id, rpc, object! { tools: tools })
            }
            Some("tools/call") => {
                let call = message["params"]["_meta"]["claudecode/toolUseId"].to_string();
                match self.results.remove(&call) {
                    Some(result) => self.reply(id, rpc, result),
                    None => {
                        self.called.insert(call, (id.clone(), rpc.clone()));
                        Ok(())
                    }
                }
            }
            _ => self.reply(id, rpc, Value::new_object()),
        }
    }

    /// The last thing the program printed about itself.
    fn last_words(&mut self) -> String {
        if let Some(thread) = self.stderr_thread.take() {
            let deadline = Instant::now() + Duration::from_millis(300);
            while !thread.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            self.stderr_thread = Some(thread);
        }
        let text = self.stderr.lock().unwrap_or_else(|e| e.into_inner());
        let line = text.lines().rev().find(|line| !line.trim().is_empty()).unwrap_or("");
        crate::interactive::strip_ansi_and_controls(line, false).trim().chars().take(300).collect()
    }
}

impl Drop for Claude {
    fn drop(&mut self) {
        // Closing its input is how Claude Code is told to finish; what stays after that is stopped.
        self.stdin = None;
        crate::proc::listed(self.pid, false);
        process::finish_harness_child(&mut self.child, self.pid, self.stderr_thread.take());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_that_never_answers_does_not_keep_the_others_waiting() {
        let account = |id: &str| crate::accounts::Account { id: id.into(), name: id.into(), dir: Some(id.into()) };
        let list = [account("a"), account("b")];
        let next = |asked: &BTreeMap<String, Asked>| next_to_ask(&list, asked).map(|account| account.id.clone());
        let mut asked = BTreeMap::new();
        assert_eq!(next(&asked).as_deref(), Some("a"));
        asked.insert("a".to_owned(), Asked { at: Instant::now(), open: true, status: None });
        assert_eq!(next(&asked), None, "one at a time");
        // It failed: the other one is next, and it is not asked again before its time.
        asked.get_mut("a").unwrap().open = false;
        assert_eq!(next(&asked).as_deref(), Some("b"));
        asked.insert("b".to_owned(), Asked { at: Instant::now(), open: false, status: Some(Default::default()) });
        assert_eq!(next(&asked), None);
    }

    #[test]
    fn claude_is_started_for_its_limits_only_when_the_user_chose_it() {
        let chosen = LimitsCheck { installed: true, in_use: true, ..LimitsCheck::default() };
        assert!(may_read_limits(&chosen));
        assert!(may_read_limits(&LimitsCheck { in_use: false, ran_before: true, ..chosen }));
        // Installed but never chosen in Typo, or not installed.
        assert!(!may_read_limits(&LimitsCheck { in_use: false, ..chosen }));
        assert!(!may_read_limits(&LimitsCheck { installed: false, ..chosen }));
        // A key whose use the user has not decided, offline, a key or cloud pays, already running.
        assert!(!may_read_limits(&LimitsCheck { unanswered_key: true, ..chosen }));
        assert!(!may_read_limits(&LimitsCheck { offline: true, ..chosen }));
        assert!(!may_read_limits(&LimitsCheck { billed: true, ..chosen }));
        assert!(!may_read_limits(&LimitsCheck { running: true, ..chosen }));
        // Once a minute, and not while a conversation's figures are fresh.
        let ago = |s| Some(Duration::from_secs(s));
        assert!(!may_read_limits(&LimitsCheck { read_ago: ago(59), ..chosen }));
        assert!(may_read_limits(&LimitsCheck { read_ago: ago(60), ..chosen }));
        assert!(!may_read_limits(&LimitsCheck { figures_ago: ago(30), ..chosen }));
        assert!(may_read_limits(&LimitsCheck { figures_ago: ago(61), ..chosen }));
    }

    #[test]
    fn withheld_limits_are_asked_for_again_twice_then_after_a_minute() {
        assert_eq!(after_read(true, 0), (LIMITS_RETRY, 1));
        assert_eq!(after_read(true, 1), (LIMITS_RETRY, 2));
        assert_eq!(after_read(true, 2), (LIMITS_EVERY, 0));
        assert_eq!(after_read(false, 1), (LIMITS_EVERY, 0));
        // Only after asking again as often as it is: no limits given for this account.
        assert!(!gave_no_limits(true, 0) && !gave_no_limits(true, 1) && gave_no_limits(true, 2));
        assert!(!gave_no_limits(false, 2));
        assert!((10..=15).contains(&LIMITS_RETRY.as_secs()));
        // As Claude Code answered on 2026-12-29: limits exist, none given.
        assert!(limits_withheld(&object! {rate_limits_available: true, rate_limits: Value::Null}));
        assert!(!limits_withheld(&object! {rate_limits_available: true, rate_limits: {seven_day: {utilization: 88}}}));
        assert!(!limits_withheld(&object! {rate_limits_available: false, rate_limits: Value::Null}));
        // The shorter wait is what decides the next read.
        let chosen = LimitsCheck { installed: true, in_use: true, read_ago: Some(Duration::from_secs(13)), ..LimitsCheck::default() };
        assert!(!may_read_limits(&chosen));
        assert!(may_read_limits(&LimitsCheck { wait: Some(LIMITS_RETRY), ..chosen }));
    }

    #[test]
    fn claude_is_grouped_and_described_by_who_pays() {
        assert!(is_subscription("Claude subscription"));
        assert!(is_subscription("Claude Code sign-in"));
        assert!(!is_subscription("Claude API key"));
        assert!(!is_subscription("Claude cloud account"));
        assert_eq!(status_words(false, false, "Claude Code sign-in"), "installed, not used yet");
        assert_eq!(status_words(true, false, "Claude subscription"), "Claude subscription");
        assert_eq!(status_words(false, true, "Claude Code sign-in"), "Claude Code sign-in");
    }

    #[test]
    fn a_limits_read_keeps_no_conversation_and_loads_nothing_of_the_users() {
        let args = limit_arguments("sonnet");
        assert!(args.contains(&"--no-session-persistence".to_owned()));
        for own in ["--setting-sources", "--strict-mcp-config", "--disable-slash-commands"] {
            assert!(args.contains(&own.to_owned()), "{own}");
        }
        let at = args.iter().position(|a| a == "--setting-sources").unwrap();
        assert_eq!(args[at + 1], "");
    }

    #[test]
    fn handing_over_two_images_in_a_row_adds_no_empty_text() {
        let image = object! {"type":"image",source:{type:"base64",media_type:"image/png",data:"AA=="}};
        let messages = vec![
            object! {role:"user",content:[{"type":"text",text:"compare"}, image.clone(), image.clone()]},
            object! {role:"assistant",content:[{"type":"text",text:"ok"}]},
            object! {role:"user",content:[{"type":"text",text:"go on"}]},
        ];
        let out = handed_over(&messages);
        assert!(!out.iter().any(|b| b["type"] == "text" && b["text"] == ""), "{out:?}");
    }

    #[test]
    fn a_shorter_model_list_does_not_drop_a_model_seen_before() {
        // Reported by two starts of Claude Code 2.1.358.
        let list = |ids: &[&str]| ids.iter().map(|id| object! { value: *id }).collect::<Vec<_>>();
        let ids = |list: Vec<Value>| list.iter().map(|m| m["value"].to_string()).collect::<Vec<_>>();
        let long = ["default", "opus", "claude-fable-5-2", "sonnet", "haiku", "claude-opus-5-5"];
        let short = ["default", "opus", "fable", "sonnet", "haiku"];
        assert_eq!(ids(merged(&list(&long).into(), list(&short[..2]))), long);
        assert_eq!(ids(merged(&list(&long).into(), list(&short))),
            ["default", "opus", "fable", "sonnet", "haiku", "claude-fable-5-2", "claude-opus-5-5"]);
        assert_eq!(ids(merged(&Value::Null, list(&short))), short);
    }

    #[test]
    fn claude_is_listed_only_when_its_program_exists() {
        let dir = std::env::temp_dir().join(format!("typo-claude-path-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(if cfg!(windows) { "claude.cmd" } else { "claude" });
        std::fs::write(&file, "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // A file that cannot run is not an installed program.
            assert!(on_path("claude", Some(dir.as_os_str())).is_none());
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert!(on_path("claude", Some(dir.as_os_str())).is_some());
        assert!(on_path(file.to_str().unwrap(), None).is_some());
        assert!(on_path("claude-missing", Some(dir.as_os_str())).is_none());
        assert!(on_path("claude", None).is_none() && on_path("", Some(dir.as_os_str())).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn claude_is_never_picked_on_its_own() {
        let claude = object! {provider:PROVIDER,id:"opus",name:"Opus (Claude Code)"};
        let other = object! {provider:"openai",id:"gpt-x",name:"gpt-x"};
        let start = |models: &[Value], provider, id| crate::catalog::startup_default(models, provider, id);
        let chosen = Some((PROVIDER.to_owned(), "opus".to_owned()));
        // Alone in the list, first in the list, or in place of a model that is gone.
        assert_eq!(start(&[claude.clone()], None, None), None);
        assert_eq!(start(&[claude.clone(), other.clone()], None, None).unwrap().0, "openai");
        assert_eq!(start(&[claude.clone()], Some("openai"), Some("gone")), None);
        assert_eq!(start(&[claude.clone()], Some(PROVIDER), Some("gone")), None);
        // Saved as the default, or used by the conversation being reopened.
        assert_eq!(start(&[other.clone(), claude.clone()], Some(PROVIDER), Some("opus")), chosen);

        // A short name or a wildcard means another provider's model, never this one.
        let models = [claude, other];
        let scope = |pattern: &str| crate::model_scope::resolve(&models, &[pattern]).0.iter().map(|m| m.model["provider"].to_string()).collect::<Vec<_>>();
        assert_eq!(scope("opus"), Vec::<String>::new());
        assert_eq!(scope("*"), ["openai"]);
        assert_eq!(scope("claude-code/opus"), [PROVIDER]);
        let cli = |provider, model| crate::model_scope::cli_model(&models, &Default::default(), provider, model, None).map(|m| m.provider);
        assert!(cli(None, "opus").is_err());
        assert_eq!(cli(None, "claude-code/opus").unwrap(), PROVIDER);
        assert_eq!(cli(Some(PROVIDER), "opus").unwrap(), PROVIDER);

        // Cycling without a list of favourites passes it by, unless it is in use.
        let models = [models[1].clone(), models[0].clone(), object! {provider:"openai",id:"gpt-y"}];
        let next = |current: &Value| crate::model_scope::cycle(&models, &[], current, crate::model_scope::Direction::Forward).unwrap().0["id"].to_string();
        assert_eq!((next(&models[0]), next(&models[1])), ("gpt-y".into(), "gpt-y".into()));
    }

    #[test]
    fn errors_say_what_to_do() {
        assert!(plain_error("Not logged in · Please run /login", &Value::Null).starts_with(SIGN_IN));
        assert!(plain_error("Invalid API key · Fix external API key", &Value::Null).contains("claudeCodeUseApiKey"));
        let later = crate::session::millis() / 1000 + 3 * 3600;
        let limit = object! {status:"rejected",resetsAt:later,rateLimitType:"seven_day"};
        let said = plain_error("You've hit your limit", &limit);
        assert!(said.contains("weekly usage limit") && said.contains("resets in about 3 hours"), "{said}");
        assert_eq!([about(59), about(5400), about(5401), about(200_000)], ["about 1 minute", "about 90 minutes", "about 2 hours", "about 3 days"]);
        // An allowed request that fails for another reason keeps its own words.
        let fine = object! {status:"allowed",resetsAt:1798416000,rateLimitType:"seven_day"};
        assert_eq!(plain_error("API Error: 529 Overloaded", &fine), "API Error: 529 Overloaded");
    }

    #[test]
    fn only_typo_decides_what_claude_works_with() {
        let (args, env) = loadout();
        let after = |flag: &str| args.iter().position(|a| a == flag).map(|i| args[i + 1].as_str());
        assert_eq!((after("--tools"), after("--setting-sources")), (Some(""), Some("")));
        assert!(args.iter().any(|a| a == "--strict-mcp-config"));
        let servers = json::parse(after("--mcp-config").unwrap()).unwrap();
        assert_eq!(servers, object! {mcpServers:{typo:{"type":"sdk",name:"typo"}}});
        assert!(env.contains(&("CLAUDE_CODE_DISABLE_CLAUDE_MDS", "1")));
        for kept in ["HOME", "USER", "PATH", "CLAUDE_CONFIG_DIR", "CLAUDE_CODE_OAUTH_TOKEN", "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_BASE_URL", "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX", "CLAUDE_CODE_USE_FOUNDRY"] {
            assert!(!REMOVED_ENV.contains(&kept), "{kept}");
        }
        assert!(REMOVED_ENV.contains(&"CLAUDECODE"));
    }

    #[test]
    fn who_pays_is_kept_per_account_and_per_process() {
        let (work, home) = ("a-payer-test-work", "a-payer-test-home");
        Payer::note(work, Payer::Subscription);
        Payer::note(home, Payer::ApiKey);
        assert_eq!(payer_of(work), Some(Payer::Subscription), "one account's answer never becomes another's");
        assert_eq!(payer_of(home), Some(Payer::ApiKey));
        assert!(!billed_for(work, None) && billed_for(home, None));
        // A process counts what it said itself, whatever another process of the account said since.
        assert!(billed_for(work, Some(Payer::ApiKey)));
        assert!(!billed_for(home, Some(Payer::Subscription)));
        Payer::forget(home);
        assert_eq!(payer_of(home), None);
        // An added folder that has not run yet: the terminal's key and cloud switches are left out.
        assert!(!billed_for(home, None));
        assert_eq!(payer_choice_for(work), None, "an added folder never offers the terminal's key");
        Payer::forget(work);
    }

    #[test]
    fn the_external_harness_runs_on_the_pinned_folder_and_stops_when_it_is_gone() {
        let dir = std::env::temp_dir().join(format!("typo-harness-pin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let work = crate::accounts::change(&dir, PROVIDER, |now| Ok(now.add("work", Some(dir.join("work"))))).unwrap();
        let pins = format!("{PROVIDER}={work}");
        let mut command = Command::new("claude");
        command.env("ANTHROPIC_API_KEY", "made-up-key");
        harness_sign_in(&mut command, &dir, &pins).unwrap();
        let env: HashMap<_, _> = command.get_envs().map(|(k, v)| (k.to_string_lossy().into_owned(), v.map(|v| v.to_string_lossy().into_owned()))).collect();
        assert_eq!(env["CLAUDE_CONFIG_DIR"].as_deref(), Some(dir.join("work").to_string_lossy().as_ref()));
        assert_eq!(env["ANTHROPIC_API_KEY"], None, "the terminal's key is left out for an added folder");
        crate::accounts::change(&dir, PROVIDER, |now| { now.remove(&work); Ok(()) }).unwrap();
        let error = harness_sign_in(&mut Command::new("claude"), &dir, &pins).unwrap_err().to_string();
        // The child got the id alone; its name went with the account.
        assert_eq!(error, crate::accounts::gone("Claude", &work, ""));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_account_with_its_own_folder_is_signed_in_by_that_folder_alone() {
        let env = |config: Option<&Path>, use_key| {
            let mut command = Command::new("claude");
            sign_in_env(&mut command, config, use_key);
            command.get_envs().map(|(name, value)| (name.to_string_lossy().into_owned(), value.map(|v| v.to_string_lossy().into_owned()))).collect::<HashMap<_, _>>()
        };
        let removed = |env: &HashMap<String, Option<String>>, name: &str| env.get(name) == Some(&None);
        let folder = env(Some(Path::new("/f/work")), Some(true));
        // Every variable Anthropic documents as replacing a stored sign-in, whatever was answered.
        for name in ["CLAUDE_CODE_OAUTH_TOKEN", "CLAUDE_CODE_OAUTH_REFRESH_TOKEN", "ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_API_KEY", "ANTHROPIC_PROFILE", "ANTHROPIC_BASE_URL",
            "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX", "CLAUDE_CODE_USE_FOUNDRY", "CLAUDE_CODE_USE_ANTHROPIC_AWS", "CLAUDE_CODE_USE_ANTHROPIC_GOOGLE_CLOUD", "CLAUDE_CODE_USE_MANTLE"] {
            assert!(removed(&folder, name), "{name}");
        }
        assert_eq!(folder.get("CLAUDE_CONFIG_DIR"), Some(&Some("/f/work".to_owned())));
        assert!(removed(&folder, "CLAUDECODE"));
        // The first account keeps the terminal's sign-in, and the key unless the user said no.
        for answer in [None, Some(true)] {
            let first = env(None, answer);
            assert!(SIGN_IN_ENV.iter().all(|name| !first.contains_key(*name)), "{first:?}");
            assert!(!first.contains_key("CLAUDE_CONFIG_DIR") && removed(&first, "CLAUDECODE"));
        }
        let no_key = env(None, Some(false));
        assert!(["ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_API_KEY", "ANTHROPIC_BASE_URL"].iter().all(|name| removed(&no_key, name)));
        assert!(!no_key.contains_key("CLAUDE_CODE_OAUTH_TOKEN"));
    }

    #[test]
    fn a_conversation_belongs_to_its_account_and_folder() {
        let first = crate::accounts::FIRST;
        let on = |account: &str, session: &str| Known { session: session.into(), account: account.into(), folder: format!("/f/{account}"), count: 1, sent: 0, reply: None };
        // An entry of an older Typo has no account or folder: it is the first account's.
        let old = object! {sessionId:"s",messages:1,sent:"0000000000000000"};
        let old = Known::from_json(&old).unwrap();
        assert_eq!((old.account.as_str(), old.folder.as_str()), (first, ""));
        let (mut known, mut earlier) = (Some(old), BTreeMap::new());
        known_for(&mut known, &mut earlier, first, "/home/me/.claude");
        assert!(known.is_some(), "an older entry continues on the first account");
        assert_eq!(Known::from_json(&on("a2", "w").to_json()).unwrap(), on("a2", "w"));
        // Switching to work: personal's conversation is kept, work has none to resume.
        let (mut known, mut earlier) = (Some(on(first, "p")), BTreeMap::new());
        known_for(&mut known, &mut earlier, "a2", "/f/a2");
        assert_eq!((known.clone(), earlier.len()), (None, 1));
        known = Some(on("a2", "w"));
        // Back to personal: its own conversation, never work's.
        known_for(&mut known, &mut earlier, first, "/f/first");
        assert_eq!(known.as_ref().map(|k| k.session.as_str()), Some("p"));
        assert_eq!(earlier[&"a2".to_owned()].session, "w");
        // The same id in another folder (the environment changed, or an id came back): never resumed.
        known_for(&mut known, &mut earlier, first, "/elsewhere");
        assert!(known.is_none());
        known_for(&mut known, &mut earlier, "a2", "/f/another");
        assert!(known.is_none());
    }

    #[test]
    fn back_on_an_account_its_conversation_resumes_and_gets_what_was_said_elsewhere() {
        let said = |role: &str, text: &str| object! {role:role,content:[{"type":"text",text:text}]};
        let messages = [said("user", "one"), said("assistant", "on personal"), said("user", "two"), said("assistant", "on work"), said("user", "three")];
        // Personal's Claude had the first two messages.
        let personal = Known { session: "p".into(), account: crate::accounts::FIRST.into(), folder: String::new(), count: 1, sent: digest_all(&messages[..1]), reply: Some(digest(&messages[1])) };
        let start = personal.unseen(&messages).unwrap();
        assert_eq!(start, 2, "resumed: only what came after is new");
        let handed = handed_over(&messages[start..]).iter().map(Value::dump).collect::<String>();
        assert!(handed.contains("on work") && handed.contains("three") && !handed.contains("on personal"), "{handed}");
        // After a rewind or an edit of earlier text it no longer fits: everything is handed over.
        assert_eq!(personal.unseen(&[said("user", "other")]), None);
    }

    #[test]
    fn an_empty_account_folder_is_not_signed_in() {
        // The real `claude` when installed; it reads only its own folder.
        if on_path("claude", std::env::var_os("PATH").as_deref()).is_none() || crate::process_env::offline_enabled() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("typo-claude-account-{}", std::process::id()));
        let made = crate::accounts::new_claude_folder(&dir, "a2").unwrap();
        let status = account_status(Some(&made), false).unwrap();
        assert!(!status.signed_in);
        assert_eq!(status.words(), "not signed in");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn claude_code_says_who_pays() {
        // The first three as Claude Code 2.1.358 reported them.
        assert_eq!(Payer::of(&object! {subscriptionType:"Claude Ultra",apiProvider:"firstParty"}), Some(Payer::Subscription));
        assert_eq!(Payer::of(&object! {tokenSource:"ANTHROPIC_AUTH_TOKEN",apiProvider:"firstParty"}), Some(Payer::ApiKey));
        assert_eq!(Payer::of(&object! {apiProvider:"bedrock"}), Some(Payer::Cloud));
        // A key pays even when a subscription is signed in as well.
        assert_eq!(Payer::of(&object! {subscriptionType:"Claude Pro",apiKeySource:"ANTHROPIC_API_KEY"}), Some(Payer::ApiKey));
        // Asked about the key Claude Code would take, and not when a cloud account pays anyway.
        assert_eq!(key_to_choose(|name| KEY_ENV.contains(&name).then(|| "x".into())), Some("ANTHROPIC_AUTH_TOKEN"));
        assert_eq!(key_to_choose(|name| Some(if name == "ANTHROPIC_API_KEY" { "x" } else if name == "ANTHROPIC_AUTH_TOKEN" { "" } else { "0" }.into())), Some("ANTHROPIC_API_KEY"));
        assert_eq!(key_to_choose(|_| Some("1".into())), None);
        assert_eq!(key_to_choose(|_| None), None);
        // `none` in the `init` line does not undo what the first answer said.
        assert_eq!(Payer::of(&object! {apiKeySource:"none"}), None);
    }

    #[test]
    fn reported_models_replace_the_first_three() {
        let ids = |v: &Value| models(v).members().map(|m| m["id"].to_string()).collect::<Vec<_>>();
        assert_eq!(ids(&Value::Null), ["opus", "sonnet", "haiku"]);
        // As Claude Code 2.1.358 reported them.
        let reported = json::array![
            {value:"default",displayName:"Default (recommended)"},
            {value:"opus",displayName:"Opus 5.6",supportsEffort:true,supportedEffortLevels:["low","medium","high","xhigh","max"],supportsThinkingOff:false},
            {value:"claude-opus-4-6",displayName:"Opus 4.6",supportsEffort:true,supportedEffortLevels:["low","medium","high","max"],supportsThinkingOff:true},
            {value:"claude-haiku-4-5-20251001",displayName:"Haiku 4.5",supportsThinkingOff:true}
        ];
        assert_eq!(ids(&reported), ["opus", "claude-opus-4-6", "claude-haiku-4-5-20251001"]);
        let models = models(&reported);
        assert_eq!(models[0]["name"], "Opus 5.6");
        assert_eq!(models[0]["compat"]["forceAdaptiveThinking"], true, "else every level is sent as high");
        assert_eq!(crate::thinking::available(&models[0]), ["low", "medium", "high", "xhigh", "max"]);
        assert_eq!(crate::thinking::available(&models[1]), ["off", "low", "medium", "high", "max"]);
        assert_eq!(crate::thinking::available(&models[2]), ["off"]);
    }

    fn said(role: &str, text: &str) -> Value {
        object! {role:role,content:[{"type":"text",text:text}]}
    }

    #[test]
    fn claude_gets_only_what_it_has_not_seen() {
        let call = object! {role:"assistant",content:[{"type":"text",text:"Looking."},{"type":"tool_use",id:"t1",name:"read",input:{path:"a"}}]};
        let result = |text: &str| object! {role:"user",content:[{"type":"tool_result",tool_use_id:"t1",content:[{"type":"text",text:text}],is_error:false}]};
        let mut messages = vec![said("user", "one"), call, result("whole file"), said("assistant", "Done."), said("user", "two")];
        let known = Known { session: "s".into(), account: crate::accounts::FIRST.into(), folder: String::new(), count: 3, sent: digest_all(&messages[..3]), reply: Some(digest(&messages[3])) };
        assert_eq!(known.unseen(&messages), Some(4));
        assert_eq!(Known::from_json(&known.to_json()), Some(known.clone()));
        // A shortened old result is the same conversation; other words are not.
        messages[2] = result("whole…");
        assert_eq!(known.unseen(&messages), Some(4));
        // Undone up to the last reply, or compacted.
        assert_eq!(known.unseen(&messages[..3]), None);
        assert_eq!(known.unseen(&[said("user", "summary"), said("user", "two")]), None);
        messages[0] = said("user", "other");
        assert_eq!(known.unseen(&messages), None);
        // A stopped reply was never kept: what follows is new.
        let stopped = Known { reply: None, count: 1, sent: digest_all(&[said("user", "one")]), session: "s".into(), account: crate::accounts::FIRST.into(), folder: String::new() };
        assert_eq!(stopped.unseen(&[said("user", "one"), said("user", "again")]), Some(1));
    }

    #[test]
    fn a_reply_is_recognised_in_the_next_request() {
        let reply = object! {role:"assistant",content:"Looking.",tool_calls:[{id:"t1",function:{name:"read",arguments:"{}"}}]};
        let sent = object! {role:"assistant",content:[{"type":"text",text:"Looking."},{"type":"tool_use",id:"t1",name:"read",input:{}}]};
        assert_eq!(digest(&as_message(&reply)), digest(&sent));
    }

    #[test]
    fn an_earlier_conversation_is_handed_over_whole() {
        let picture = object! {"type":"image",source:{"type":"base64",media_type:"image/png",data:"AA=="}};
        let messages = [
            said("user", "look at a"),
            object! {role:"assistant",content:[{"type":"tool_use",id:"t1",name:"read",input:{path:"a"}}]},
            object! {role:"user",content:[{"type":"tool_result",tool_use_id:"t1",content:[{"type":"text",text:"a picture"},picture.clone()]}]},
            said("assistant", "It is red."),
            said("user", "and now?"),
        ];
        let content = handed_over(&messages);
        let text = content[0]["text"].as_str().unwrap();
        assert!(text.contains("User: look at a") && text.contains(r#"[Assistant called read as t1: {"path":"a"}]"#) && text.contains("a picture"), "{text}");
        assert_eq!(content[1], picture);
        assert!(content[2]["text"].as_str().unwrap().contains("Assistant: It is red."));
        assert_eq!(content[3]["text"], "and now?");
        // Nothing earlier: the message goes as it is.
        assert_eq!(handed_over(&messages[4..]), [object! {"type":"text",text:"and now?"}]);
        // Too long: the oldest messages go.
        let long = [said("user", &"x".repeat(HANDOVER_BYTES)), said("assistant", "kept"), said("user", "now")];
        let text = handed_over(&long)[0]["text"].to_string();
        assert!(text.contains("left out") && text.contains("Assistant: kept") && !text.contains("xxx"));
        // The newest one always goes.
        assert!(handed_over(&[said("assistant", &"x".repeat(HANDOVER_BYTES + 1)), said("user", "now")])[0]["text"].to_string().contains("xxx"));
    }

    #[test]
    fn tools_and_results_cross_over() {
        let tools = json::array![{name:"bash",description:"Run",input_schema:{"type":"object",properties:{}}},{name:"hosted","type":"web_search"}];
        let listed = mcp_tools(&tools);
        assert_eq!((listed.len(), &listed[0]["name"]), (1, &Value::from("bash")));
        assert_eq!(listed[0]["inputSchema"], tools[0]["input_schema"]);
        let failed = object! {"type":"tool_result",tool_use_id:"t",content:"no such file",is_error:true};
        assert_eq!(mcp_result(&failed), object! {content:[{"type":"text",text:"no such file"}],isError:true});
    }
}
