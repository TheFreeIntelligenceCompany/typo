use super::{
    client::{Batch, BatchEvent, Client, Pages},
    list,
    resources::{ResourceCall, ResourceTool},
    search,
};
use crate::{Error, provider::Cancellation, resources::Resources};
use json::{JsonValue as Value, object};
use typo::Args;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub(crate) type CatalogPublisher = std::sync::Arc<dyn Fn(&str, u64, Value) + Send + Sync>;

/// Connection generations order live catalog patches against the full catalog.
/// Both the counter and the last installed generation of each server are
/// process-wide: a registry is rebuilt for every prompt while the host keeps the
/// catalog it was last sent, so a fresh registry still has to out-rank the
/// connections whose patches may still be in flight.
///
/// A generation is recorded only once its catalog is installed, never when the
/// connection is spawned: several registries may spawn the same server, and a
/// registry that advertises a generation it has not installed would make the
/// host reject the patch of the connection that actually completes.
fn catalog_generations() -> &'static std::sync::Mutex<std::collections::BTreeMap<String, u64>> {
    static GENERATIONS: std::sync::OnceLock<
        std::sync::Mutex<std::collections::BTreeMap<String, u64>>,
    > = std::sync::OnceLock::new();
    GENERATIONS.get_or_init(|| std::sync::Mutex::new(std::collections::BTreeMap::new()))
}

fn new_catalog_generation() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
}

/// Record that `server`'s catalog now comes from `generation`. A withdrawn
/// server keeps the high-water mark, so a late patch cannot resurrect it.
fn record_catalog_generation(server: &str, generation: u64) {
    if let Ok(mut generations) = catalog_generations().lock() {
        let entry = generations.entry(server.to_owned()).or_insert(generation);
        *entry = (*entry).max(generation);
    }
}

struct Tool {
    validator: std::sync::OnceLock<Result<super::arguments::Schema, String>>,
    info: Option<Value>,
    catalog_only: bool,
    target: Target,
    definition: Value,
    output_schema: Value,
    document: search::Document,
    active: bool,
    direct: bool,
}

#[derive(PartialEq, Eq)]
enum Target {
    Server { server: String, original: String },
    Resource(ResourceTool),
}
impl Target {
    fn belongs_to(&self, name: &str) -> bool {
        matches!(self,Self::Server{server,..} if server==name)
    }
}

struct Connection {
    config_order: usize,
    server: list::Server,
    client: Client,
    resources: bool,
}

#[derive(Default)]
pub(crate) struct ServerBatch {
    next_request: usize,
    requests: HashMap<usize, BatchRequest>,
    resource_calls: HashMap<usize, ResourceCall>,
    peers: VecDeque<ServerRequests>,
    failures: VecDeque<(usize, String)>,
    ready: VecDeque<BatchEvent>,
}

enum BatchRequest {
    Tool {
        index: usize,
        server: String,
        original: String,
        resources: bool,
    },
    Resource {
        index: usize,
        server: String,
        pages: Option<Pages>,
    },
}

struct ServerRequests {
    server: String,
    requests: Batch,
}

struct PendingSignIn {
    config_order: usize,
    server: list::Server,
    store: super::oauth_store::Store,
    tokens: Option<[u8; 32]>,
}

struct PendingConnection {
    id: u64,
    server: list::Server,
    cancel: Cancellation,
    worker: thread::JoinHandle<()>,
}

struct CompletedConnection {
    id: u64,
    generation: u64,
    config_order: usize,
    server: list::Server,
    oauth: Option<super::oauth_store::Store>,
    before: Option<[u8; 32]>,
    result: Result<(Client, Value, Vec<Value>), (bool, String)>,
}

enum PendingWait<'a> {
    Direct,
    All,
    Script(&'a str),
}

#[derive(Clone, Default)]
struct Selection {
    explicit: Vec<String>,
    excluded: Vec<String>,
    allowlist: bool,
}

#[derive(Default)]
struct ExtensionServers {
    configured: HashSet<String>,
    current: HashMap<String, Value>,
    auto_script: bool,
    script_disabled_by_config: bool,
    auto_search: bool,
    only_mode: bool,
}

fn uses(cfg: &Value, exposure: &str) -> bool {
    cfg["exposure"] == exposure || cfg["toolExposure"].entries().any(|(_, v)| v == exposure)
}
fn needs_script(cfg: &Value) -> bool {
    !cfg.has_key("exposure") || uses(cfg, "codemode") || uses(cfg, "codemode-deferred")
}

/// The extension-level default; the CLI has no per-server override.
const DEFAULT_STARTUP_WAIT_MS: u64 = 10_000;
/// Long enough to keep cancellation responsive without a busy wait.
const PENDING_POLL: Duration = Duration::from_millis(50);

fn contains_identifier(source: &str, word: &str) -> bool {
    let boundary = |c: char| !c.is_ascii_alphanumeric() && c != '_';
    source.match_indices(word).any(|(index, _)| {
        source[..index].chars().next_back().is_none_or(boundary)
            && source[index + word.len()..].chars().next().is_none_or(boundary)
    })
}

/// Mirrors Pi's `scriptNeedsServer`: a script that searches or enumerates
/// tools reaches every server, while a direct namespace reaches one.
fn script_needs_server(source: &str, server: &str) -> bool {
    ["searchTools", "describeNamespace", "describeTool", "ALL_TOOLS"]
        .iter()
        .any(|helper| contains_identifier(source, helper))
        || source.contains(&format!("mcp__{}", server.replace('-', "_")))
}

#[derive(Default)]
pub struct Registry {
    tool_info: Option<Value>,
    catalog_publisher: std::sync::Arc<std::sync::Mutex<Option<CatalogPublisher>>>,
    catalog_changed: bool,
    extension_servers: Option<ExtensionServers>,
    searchable: Vec<String>,
    listed: Vec<(String, String, &'static str)>,
    section_changed: bool,
    search_enabled: bool,
    pub codemode: bool,
    scripts_only: bool,
    connections: Vec<Connection>,
    /// Handshakes still in flight. They never block the first prompt unless
    /// the server has direct tools or a codemode script names it.
    pending: Vec<PendingConnection>,
    next_pending_id: u64,
    connect_results: Option<mpsc::Receiver<CompletedConnection>>,
    connect_sender: Option<mpsc::Sender<CompletedConnection>>,
    startup_waited: bool,
    startup_timed_out: bool,
    discovery_changed: bool,
    warned_unreachable: bool,
    /// Servers whose transport dropped, with their resources capability.
    /// Like Pi, the next call reconnects instead of failing forever.
    disconnected: HashMap<String, bool>,
    awaiting_sign_in: Vec<PendingSignIn>,
    status_entries: Vec<ServerStatus>,
    status_errors: Vec<String>,
    /// Attached servers whose connection has not been reported on yet.
    inline: Vec<String>,
    cwd: std::path::PathBuf,
    providers: crate::catalog::ProviderRegistrations,
    selection: Selection,
    tools: HashMap<String, Tool>,
    /// MCP tool names in the order the servers declared them. `tools` is a map,
    /// but Pi keeps the catalog order for script discovery and `describeNamespace`.
    order: Vec<String>,
}

fn server_entries(
    server: &list::Server,
    instructions: &str,
    tools: Vec<Value>,
    selection: &Selection,
    catalog: bool,
) -> Result<Vec<(String, Tool)>, Error> {
    let cfg = &server.config;
    let mut counts = HashMap::new();
    for tool in &tools {
        let original = tool["name"].as_str().ok_or("Missing MCP tool name")?;
        *counts
            .entry(sanitized(&server.name, original))
            .or_insert(0usize) += 1;
    }
    let mut entries = Vec::new();
    for tool in tools {
        let original = tool["name"].as_str().ok_or("Missing MCP tool name")?;
        let exposure = list::exposure(cfg, original);
        let mut name = sanitized(&server.name, original);
        if name.len() > 64 || counts[&name] > 1 {
            name = suffixed(&name, &server.name, original);
        }
        if selection.excluded.contains(&name) {
            continue;
        }
        let catalog_only = exposure == "hidden"
            || exposure == "direct"
                && selection.allowlist
                && !selection.explicit.contains(&name);
        if catalog_only && !catalog {
            continue;
        }
        let mut schema = tool["inputSchema"].clone();
        if schema.is_null() {
            schema = Value::new_object();
        }
        if !schema.is_object() {
            return Err(format!("Invalid input schema for {original}").into());
        }
        if !schema.has_key("type") {
            schema["type"] = "object".into();
        }
        if !schema.has_key("properties") {
            schema["properties"] = Value::new_object();
        }
        let desc = tool["description"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or(tool["title"].as_str())
            .or(tool["annotations"]["title"].as_str())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("MCP tool {original} from server {}", server.name));
        let definition = object! {"type":"function",function:{name:name.as_str(),description:desc,parameters:schema.clone()}};
        let document = search::Document::new(
            &definition["function"],
            &format!("mcp__{}", server.name.replace('-', "_")),
            cfg["description"].as_str().unwrap_or(""),
            instructions,
        );
        let mut output = object! {"type":"object",properties:{content:{"type":"array",items:{"type":"object"}},isError:{"type":"boolean"},_meta:{"type":"object"}},required:["content"]};
        if tool["outputSchema"].is_object() {
            output["properties"]["structuredContent"] = tool["outputSchema"].clone();
        }
        entries.push((
            name.clone(),
            Tool {
                output_schema: output,
                validator: Default::default(),
                catalog_only,
                info: catalog
                    .then(|| mcp_tool_info(&definition, server, &tool, exposure, instructions)),
                target: Target::Server {
                    server: server.name.clone(),
                    original: original.into(),
                },
                direct: exposure == "direct",
                active: exposure == "direct" || selection.explicit.contains(&name),
                document,
                definition,
            },
        ));
    }
    Ok(entries)
}

impl Registry {
    fn entries(
        &self,
        server: &list::Server,
        instructions: &str,
        tools: Vec<Value>,
    ) -> Result<Vec<(String, Tool)>, Error> {
        server_entries(
            server,
            instructions,
            tools,
            &self.selection,
            self.tool_info.is_some(),
        )
    }
}

impl Drop for Registry {
    fn drop(&mut self) {
        self.shutdown();
    }
}

enum ConnectionFailure {
    NeedsAuth,
    Failed(String),
}

struct ServerStatus {
    order: usize,
    server: list::Server,
    exposure: String,
    disabled: bool,
    failure: Option<ConnectionFailure>,
    oauth_url: Option<url::Url>,
}

/// One server as the panel shows it. No headers, environment or addresses: they may hold secrets.
#[derive(Clone, Debug, Default)]
pub(crate) struct ServerView {
    pub name: String,
    pub state: &'static str,
    pub connected: bool,
    pub disabled: bool,
    pub tools: Vec<String>,
    pub error: Option<String>,
    /// The file it is set in.
    pub source: String,
    /// Its program without arguments, or its address without path or query.
    pub runs: String,
    pub can_sign_in: bool,
    pub can_sign_out: bool,
}

impl ServerView {
    pub(crate) fn needs_attention(&self) -> bool {
        !self.disabled && (self.error.is_some() || self.state == "needs sign-in")
    }
}

const AUTH_ERROR_TEXT: &str = "MCP server requires sign-in";

/// Pi retries read-only requests once after a transient HTTP error; tool
/// calls are not retried because they may already have run.
fn is_transient_http_error(text: &str) -> bool {
    let Some(status) = text
        .strip_prefix("MCP HTTP request failed with status ")
        .and_then(|rest| rest.split(|c: char| !c.is_ascii_digit()).next())
        .and_then(|digits| digits.parse::<u16>().ok())
    else {
        return false;
    };
    matches!(status, 408 | 429 | 500..=599) && status != 501
}

fn oauth_url(config: &Value) -> Option<url::Url> {
    config["url"]
        .as_str()
        .filter(|_| {
            !config.has_key("auth")
                && !config["headers"]
                    .entries()
                    .any(|(key, _)| key.eq_ignore_ascii_case("authorization"))
        })
        .and_then(|url| super::http::server_url(url).ok())
        .filter(super::http::secure_endpoint)
}

fn sanitized(server: &str, tool: &str) -> String {
    format!("mcp__{server}__{tool}")
        .encode_utf16()
        .map(|u| {
            u8::try_from(u)
                .ok()
                .filter(u8::is_ascii_alphanumeric)
                .map(char::from)
                .unwrap_or('_')
        })
        .collect()
}

fn suffixed(name: &str, server: &str, tool: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(server);
    hash.update([0]);
    hash.update(tool);
    let suffix = format!("{:x}", hash.finalize());
    format!("{}_{}", &name[..name.len().min(55)], &suffix[..8])
}

fn mcp_tool_info(
    definition: &Value,
    server: &list::Server,
    tool: &Value,
    exposure: &str,
    instructions: &str,
) -> Value {
    let cfg = &server.config;
    let mut info = crate::extensions::Extensions::builtin_info(
        &definition["function"],
        "mcp",
        if exposure == "codemode" {
            "deferred"
        } else {
            exposure
        },
    );
    let mut group = object! {name:format!("mcp__{}",server.name.replace('-',"_"))};
    if let Some(desc) = cfg["description"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        group["description"] = desc.into();
    }
    if !instructions.is_empty() {
        group["instructions"] = instructions.into();
    }
    info["namespace"] = group;
    let mut hints = Value::new_object();
    for key in [
        "readOnlyHint",
        "destructiveHint",
        "idempotentHint",
        "openWorldHint",
    ] {
        if let Some(flag) = tool["annotations"][key].as_bool() {
            hints[key] = flag.into();
        }
    }
    if !hints.is_empty() {
        info["annotations"] = hints;
    }
    info
}
impl Registry {
    #[cfg(any(unix, windows))]
    fn manage(
        &mut self,
        definitions: &mut Value,
        model_only: &dyn Fn(&str) -> bool,
    ) -> Result<Option<(&'static str, String)>, Error> {
        use crate::session_picker::select_provider;
        let mut servers: Vec<_> = self.status_entries.iter().collect();
        servers.sort_by(|a, b| {
            (a.disabled, a.failure.is_none(), &a.server.name).cmp(&(
                b.disabled,
                b.failure.is_none(),
                &b.server.name,
            ))
        });
        // Esc goes back one screen: from a server's choices to the list, and from a
        // choice's own list to the server.
        let (name, key, value) = 'list: loop {
            let labels: Vec<_> = servers
                .iter()
                .map(|entry| {
                    let name = &entry.server.name;
                    match &entry.failure {
                        // A missing program says so in the row itself.
                        Some(ConnectionFailure::Failed(error)) if !entry.disabled && (error.starts_with("could not start") || error.starts_with("Nothing answered")) => {
                            // What to do about it is on the server's own screen.
                            format!("{name} · {}", error.split(". ").next().unwrap_or(error))
                        }
                        // The default exposure goes without saying.
                        _ if entry.exposure == "codemode" => format!("{name} · {}", self.state_of(entry)),
                        _ => format!("{name} · {} · {}", self.state_of(entry), entry.exposure),
                    }
                })
                .collect();
            let closes = crate::modal::esc_says("close");
            let Some(selected) = select_provider("MCP servers", &labels, "")? else {
                return Ok(None);
            };
            let entry = &servers[selected];
            let name = entry.server.name.clone();
            let connection = self.connections.iter().find(|connection| connection.server.name == name);
            let mut actions = Vec::new();
            if entry.disabled {
                actions.push(("Enable", "enable"));
            } else {
                // A server that failed for another reason is not asking for a sign-in.
                if entry.oauth_url.is_some() && !matches!(entry.failure, Some(ConnectionFailure::Failed(_))) {
                    actions.push(if connection.is_some() { ("Sign out", "logout") } else { ("Sign in", "login") });
                }
                if connection.is_some() {
                    actions.push(("Tools", "tools"));
                }
                actions.extend([
                    ("Reconnect", "reconnect"),
                    ("Exposure (how the model sees its tools)", "exposure"),
                    ("Disable", "disable"),
                ]);
            }
            if entry.server.scope != "extension" {
                actions.push(("Remove", "remove"));
            }
            let labels: Vec<_> = actions
                .iter()
                .map(|(label, _)| (*label).to_owned())
                .collect();
            // The whole error, where the list row had room for its start only.
            let mut title = format!("MCP server {name}");
            if let Some(ConnectionFailure::Failed(error)) = &entry.failure
                && !entry.disabled
            {
                let error: String = error.chars().take(300).collect();
                title = format!("{title}\n{error}");
            }
            drop(closes);
            let _back = crate::modal::esc_says("back");
            loop {
                let Some(selected) = select_provider(&title, &labels, "")? else {
                    continue 'list;
                };
                match actions[selected].1 {
                    "tools" => {
                        let mut tools = connection
                            .map(|connection| connection.client.offered_tools.clone())
                            .unwrap_or_default();
                        tools.sort();
                        if tools.is_empty() {
                            tools.push("The server offers no tools.".into());
                        }
                        select_provider(&format!("Tools of {name}"), &tools, "")?;
                    }
                    "exposure" => {
                        const CHOICES: [(&str, &str); 4] = [
                            ("codemode", "used by scripts it writes (default)"),
                            ("deferred", "found when needed"),
                            ("direct", "listed from the start"),
                            ("hidden", "not shown to the model"),
                        ];
                        let current = CHOICES.iter().position(|(key, _)| *key == entry.exposure);
                        let choices: Vec<_> = CHOICES
                            .iter()
                            .enumerate()
                            .map(|(i, (key, what))| {
                                format!("{key:<9} {what}{}", if Some(i) == current { " ✓" } else { "" })
                            })
                            .collect();
                        if let Some(selected) = crate::session_picker::select_provider_at(
                            &format!("Exposure of {name}"),
                            &choices,
                            "",
                            current,
                        )? {
                            break 'list (name, "exposure", Value::from(CHOICES[selected].0));
                        }
                    }
                    "enable" => break 'list (name, "enabled", Value::from(true)),
                    "disable" => break 'list (name, "enabled", Value::from(false)),
                    // Removing reloads the session, which the caller does.
                    "remove" => {
                        let local = if entry.server.scope == "project" { " --local" } else { "" };
                        return Ok(Some(("remove", format!("remove {name}{local}"))));
                    }
                    action => {
                        let command = format!("{action} {name}");
                        return Ok(self.command_notice(&command, definitions, true, model_only));
                    }
                }
            }
        };
        // Say what changed: the list closes, and a server that fails would otherwise
        // answer a change with nothing but its old error.
        let done = if key == "exposure" {
            format!("Exposure of {name} is now {}.", value.as_str().unwrap_or_default())
        } else {
            let on = if value.as_bool() == Some(true) { "on" } else { "off" };
            format!("MCP server \"{name}\" is {on}.")
        };
        Ok(Some(match self.change_option(&name, key, value, definitions, model_only)? {
            Some((level, problem)) => (level, format!("{done}\n{problem}")),
            None => ("info", done),
        }))
    }

    fn state_of(&self, entry: &ServerStatus) -> &'static str {
        if entry.disabled {
            "disabled"
        } else if matches!(entry.failure, Some(ConnectionFailure::NeedsAuth)) {
            "needs sign-in"
        } else if self.connections.iter().any(|connection| connection.server.name == entry.server.name) {
            "connected"
        } else if entry.failure.is_some() {
            "failed"
        } else {
            "starting"
        }
    }

    pub(crate) fn command_notice(
        &mut self,
        arguments: &str,
        definitions: &mut Value,
        interactive: bool,
        model_only: &dyn Fn(&str) -> bool,
    ) -> Option<(&'static str, String)> {
        self.extension_servers.as_ref()?;
        let mut words = arguments.split_whitespace();
        let Some(action) = words.next() else {
            #[cfg(any(unix, windows))]
            if interactive && !self.status_entries.is_empty() {
                return match self.manage(definitions, model_only) {
                    Ok(notice) => Some(notice.unwrap_or(("info", String::new()))),
                    Err(error) => Some(("error", error.to_string())),
                };
            }
            return self.status().map(|status| ("info", status));
        };
        let name = words.next();
        let extra = words.next().is_some();
        if let (true, Some(name), false) = (matches!(action, "enable" | "disable"), name, extra) {
            let on = action == "enable";
            return Some(match self.change_option(name, "enabled", on.into(), definitions, model_only) {
                Ok(Some(error)) => error,
                Ok(None) => ("info", format!("MCP server \"{name}\" is {}.", if on { "on" } else { "off" })),
                Err(error) => ("error", error.to_string()),
            });
        }
        if extra || !matches!(action, "login" | "logout" | "reconnect") {
            return Some(("warning", super::COMMAND_USAGE.into()));
        }
        if let Some(name) = name
            && !self
                .status_entries
                .iter()
                .any(|entry| entry.server.name == name)
        {
            return Some(("error", format!("No MCP server named \"{name}\".")));
        }
        let mut candidates = self.status_entries.iter().filter(|entry| {
            name.is_none_or(|name| entry.server.name == name)
                && !entry.disabled
                && (action == "reconnect" || entry.oauth_url.is_some())
        });
        let Some(mut server) = candidates.next() else {
            let level = if name.is_some() { "error" } else { "info" };
            let message = if action == "reconnect" {
                "No enabled MCP server to reconnect."
            } else {
                "No enabled MCP server uses OAuth. Only HTTP servers without an Authorization header do."
            };
            return Some((level, message.into()));
        };
        let remaining: Vec<_> = candidates.collect();
        if !remaining.is_empty() {
            let all = std::iter::once(server).chain(remaining).collect::<Vec<_>>();
            let mut preferred = all.iter().filter(|entry| {
                if action == "reconnect" {
                    entry.failure.is_some()
                } else {
                    self.awaiting_sign_in
                        .iter()
                        .any(|pending| pending.server.name == entry.server.name)
                }
            });
            let first = preferred.next();
            if let Some(first) = first
                && preferred.next().is_none()
            {
                server = first;
            } else {
                #[cfg(any(unix, windows))]
                if interactive {
                    let labels: Vec<_> =
                        all.iter().map(|entry| entry.server.name.clone()).collect();
                    return match crate::session_picker::select_provider("MCP server", &labels, "") {
                        Ok(Some(index)) => self.command_notice(
                            &format!("{action} {}", labels[index]),
                            definitions,
                            true,
                            model_only,
                        ),
                        Ok(None) => Some(("info", String::new())),
                        Err(error) => Some(("error", error.to_string())),
                    };
                }
                return Some((
                    "warning",
                    format!("Specify an MCP server with /mcp {action} <server>."),
                ));
            }
        }
        let name = server.server.name.clone();
        let order = server.order;
        let config = server.server.clone();
        let login = action == "login";
        if login {
            if !interactive {
                return Some((
                    "error",
                    format!("Signing in to MCP server \"{name}\" requires interactive mode."),
                ));
            }
            if let Err(error) = self.sign_in(&config, server.oauth_url.as_ref().unwrap()) {
                let level = if error.is::<super::oauth_login::Cancelled>() {
                    "info"
                } else {
                    "error"
                };
                return Some((level, error.to_string()));
            }
        }
        match action {
            "logout" => {
                let store =
                    super::oauth_store::Store::new(&name, server.oauth_url.as_ref().unwrap());
                match store.and_then(|store| store.remove().map(|removed| (store, removed))) {
                    Ok((store, removed)) => {
                        self.withdraw_servers(&HashSet::from([name.clone()]), definitions);
                        self.set_failure(&name, Some(ConnectionFailure::NeedsAuth));
                        self.awaiting_sign_in.push(PendingSignIn {
                            config_order: order,
                            server: config,
                            store,
                            tokens: None,
                        });
                        self.register_resources(definitions);
                        let message = if removed {
                            format!("Signed out of MCP server \"{name}\".")
                        } else {
                            format!("No stored credentials for MCP server \"{name}\".")
                        };
                        Some(("info", message))
                    }
                    Err(error) => Some(("error", error.to_string())),
                }
            }
            _ => {
                let removed = HashSet::from([name.clone()]);
                self.withdraw_servers(&removed, definitions);
                self.status_entries
                    .retain(|entry| entry.server.name != name);
                let mut errors = Vec::new();
                self.connect_servers(vec![(order, config)], definitions, &mut errors, false);
                self.register_resources(definitions);
                if let Some(error) = errors.first() {
                    Some(("error", error.clone()))
                } else if let Some(connection) =
                    self.connections.iter().find(|c| c.server.name == name)
                {
                    let tools = connection.client.offered_tools.len();
                    let noun = if tools == 1 { "tool" } else { "tools" };
                    let message = if login {
                        format!("Signed in to MCP server \"{name}\" ({tools} tools).")
                    } else {
                        format!(
                            "Reconnected to MCP server \"{name}\" (connected · {tools} {noun})."
                        )
                    };
                    Some(("info", message))
                } else {
                    Some((
                        "warning",
                        format!("MCP server \"{name}\" has no active tool exposure."),
                    ))
                }
            }
        }
    }
    fn sign_in(&self, server: &list::Server, url: &url::Url) -> Result<(), Error> {
        if self
            .connections
            .iter()
            .any(|connection| connection.server.name == server.name)
        {
            return Ok(());
        }
        let challenge = match Client::connect(
            &server.name,
            &server.config,
            Some(&self.providers),
            &self.cwd,
        ) {
            Ok(_) => return Ok(()),
            Err(error) => error.downcast::<super::http::AuthRequired>()?,
        };
        super::oauth_login::sign_in_with_cancel(
            &server.name,
            url,
            &server.config["oauth"],
            &challenge,
            std::time::Duration::from_secs(300),
            Some(&Cancellation::default()),
        )
    }
    fn sign_in_message(server: &list::Server) -> String {
        let name = &server.name;
        match server.config["auth"]["provider"].as_str() {
            Some(provider) => {
                format!("MCP server \"{name}\" requires sign-in. Run /login {provider} to sign in.")
            }
            None => format!("MCP server \"{name}\" requires sign-in. Run /mcp to sign in."),
        }
    }

    fn set_failure(&mut self, name: &str, failure: Option<ConnectionFailure>) {
        if let Some(status) = self.status_entries.iter_mut().find(|entry| entry.server.name == name) {
            status.failure = failure;
        }
    }

    fn note_disconnected(&mut self, name: &str) {
        if let Some(index) = self
            .connections
            .iter()
            .position(|connection| connection.server.name == name)
        {
            let connection = self.connections.remove(index);
            self.disconnected
                .insert(name.to_owned(), connection.resources);
        }
    }

    /// Pi drops the client and asks for a fresh sign-in when a request is
    /// rejected after any token refresh the transport already attempted.
    fn note_auth_failure(&mut self, name: &str) {
        self.note_disconnected(name);
        let Some((order, server)) = self
            .status_entries
            .iter()
            .find(|entry| entry.server.name == name)
            .map(|entry| (entry.order, entry.server.clone()))
        else {
            return;
        };
        if let Some(url) = oauth_url(&server.config)
            && let Ok(store) = super::oauth_store::Store::new(name, &url)
            && !self
                .awaiting_sign_in
                .iter()
                .any(|pending| pending.server.name == name)
        {
            let tokens = store.token_fingerprint().ok().flatten();
            self.awaiting_sign_in.push(PendingSignIn {
                config_order: order,
                server: server.clone(),
                store,
                tokens,
            });
        }
        self.set_failure(name, Some(ConnectionFailure::NeedsAuth));
    }

    fn ensure_connection(&mut self, server: &str) -> Result<(), String> {
        if let Some(connection) = self
            .connections
            .iter_mut()
            .find(|c| c.server.name == server)
        {
            if !connection.client.peer_exited() {
                return Ok(());
            }
            self.note_disconnected(server);
        }
        let awaited = self.status_entries.iter().any(|entry| {
            entry.server.name == server
                && matches!(entry.failure, Some(ConnectionFailure::NeedsAuth))
        });
        if !awaited && !self.disconnected.contains_key(server) {
            return Err("Missing MCP connection".into());
        }
        self.reconnect_connection(server)
    }

    fn reconnect_connection(&mut self, server_name: &str) -> Result<(), String> {
        let Some((order, server)) = self
            .status_entries
            .iter()
            .find(|entry| entry.server.name == server_name)
            .map(|entry| (entry.order, entry.server.clone()))
        else {
            return Err("Missing MCP connection".into());
        };
        let connected = Client::connect(
            &server.name,
            &server.config,
            Some(&self.providers),
            &self.cwd,
        )
        .and_then(|(mut client, caps, tools)| {
            self.entries(&server, &client.instructions, tools.clone())?;
            client.publish_reconnected_tools(tools);
            Ok((client, caps))
        });
        match connected {
            Ok((client, caps)) => {
                let resources = caps.has_key("resources") && server.config["exposure"] != "hidden";
                self.disconnected.remove(server_name);
                self.awaiting_sign_in
                    .retain(|pending| pending.server.name != server_name);
                self.insert_connection(Connection {
                    config_order: order,
                    server,
                    client,
                    resources,
                });
                Ok(())
            }
            Err(error) => {
                if error.is::<super::http::AuthRequired>() {
                    self.note_auth_failure(server_name);
                    return Err(Self::sign_in_message(&server));
                }
                Err(format!(
                    "MCP server \"{server_name}\" failed to connect: {error}"
                ))
            }
        }
    }

    /// Every configured server in config order, and the config errors.
    pub(crate) fn view(&self) -> (Vec<ServerView>, Vec<String>) {
        let mut entries: Vec<_> = self.status_entries.iter().collect();
        entries.sort_by_key(|entry| entry.order);
        let servers = entries
            .into_iter()
            .map(|entry| {
                let connection = self.connections.iter().find(|c| c.server.name == entry.server.name);
                let connected = connection.is_some() && !entry.disabled;
                let needs_auth = matches!(entry.failure, Some(ConnectionFailure::NeedsAuth));
                let error = match &entry.failure {
                    Some(ConnectionFailure::Failed(error)) if !connected && !entry.disabled => Some(error.clone()),
                    _ => None,
                };
                let mut tools = connection.map(|c| c.client.offered_tools.clone()).unwrap_or_default();
                tools.sort();
                let oauth = entry.oauth_url.is_some() && !entry.disabled;
                ServerView {
                    name: entry.server.name.clone(),
                    state: if entry.disabled {
                        "off"
                    } else if connected {
                        "connected"
                    } else if needs_auth {
                        "needs sign-in"
                    } else if error.is_some() {
                        "failed"
                    } else {
                        "starting"
                    },
                    connected,
                    disabled: entry.disabled,
                    tools,
                    error,
                    source: entry.server.source.clone(),
                    runs: match (entry.server.config["command"].as_str(), entry.server.config["url"].as_str()) {
                        (Some(command), _) => command.to_owned(),
                        (None, Some(url)) => {
                            let host = url.split_once("://").map_or(url, |(_, rest)| rest);
                            let host = host.split(['/', '?', '#']).next().unwrap_or_default();
                            host.rsplit('@').next().unwrap_or_default().to_owned()
                        }
                        _ => String::new(),
                    },
                    can_sign_in: oauth && !connected && needs_auth,
                    can_sign_out: oauth && connected,
                }
            })
            .collect();
        (servers, self.status_errors.iter().map(|e| e.to_string()).collect())
    }

    /// Save one option of a server, then connect it again with it.
    fn change_option(
        &mut self,
        name: &str,
        key: &str,
        value: Value,
        definitions: &mut Value,
        model_only: &dyn Fn(&str) -> bool,
    ) -> Result<Option<(&'static str, String)>, Error> {
        let Some((order, mut server)) = self
            .status_entries
            .iter()
            .find(|entry| entry.server.name == name)
            .map(|entry| (entry.order, entry.server.clone()))
        else {
            return Err(format!("No MCP server named \"{name}\".").into());
        };
        server.set_option(key, value)?;
        self.withdraw_servers(&HashSet::from([name.to_owned()]), definitions);
        self.status_entries
            .retain(|entry| entry.server.name != name);
        self.activate_discovery(std::iter::once(&server), definitions, model_only);
        let mut errors = Vec::new();
        self.connect_servers(vec![(order, server)], definitions, &mut errors, false);
        self.register_resources(definitions);
        Ok(errors.into_iter().next().map(|error| ("error", error)))
    }

    pub(crate) fn status(&self) -> Option<String> {
        self.extension_servers.as_ref()?;
        if self.status_entries.is_empty() && self.status_errors.is_empty() {
            return Some(
                "No MCP servers yet. Add one with /mcp add <name> <command or URL>, for example /mcp add docs https://mcp.example.com/mcp."
                    .to_owned(),
            );
        }
        let mut entries = self.status_entries.iter().collect::<Vec<_>>();
        entries.sort_by_key(|entry| entry.order);
        let mut lines = Vec::new();
        for entry in entries {
            let ServerStatus {
                server,
                exposure,
                disabled,
                failure,
                ..
            } = entry;
            let name = &server.name;
            let state = if matches!(failure, Some(ConnectionFailure::NeedsAuth)) {
                format!("needs sign-in, run /mcp login {name}")
            } else if let Some(connection) =
                self.connections.iter().find(|c| c.server.name == *name)
            {
                let count = connection.client.offered_tools.len();
                format!("connected, {count} tools")
            } else if *disabled {
                "disabled".to_owned()
            } else if failure.is_some() {
                "failed".to_owned()
            } else {
                "starting".to_owned()
            };
            match failure {
                Some(ConnectionFailure::Failed(error)) if state == "failed" && error.starts_with("could not start") => {
                    lines.push(format!("{name}: {error}"));
                }
                Some(ConnectionFailure::Failed(error)) if state == "failed" => {
                    lines.push(format!("{name}: {state} ({exposure})"));
                    lines.extend(error.lines().map(|line| format!("    {line}")));
                }
                _ => lines.push(format!("{name}: {state} ({exposure})")),
            }
        }
        lines.extend(
            self.status_errors
                .iter()
                .map(|error| format!("config error: {error}")),
        );
        Some(lines.join("\n"))
    }

    /// Publish catalog entries for a server whose handshake finished while the
    /// agent was blocked in an extension hook. Workers only publish after the
    /// initial full catalog has been installed, so this patch can only add to a
    /// catalog the host already knows about.
    pub(crate) fn set_catalog_publisher(&mut self, publisher: Option<CatalogPublisher>) {
        *self.catalog_publisher.lock().unwrap() = publisher;
    }

    pub fn load(
        args: &Args,
        resources: &Resources,
        selected_names: &[String],
        definitions: &mut Value,
        registrations: &Value,
        extensions_loaded: bool,
    ) -> Self {
        let mut registry = Self::default();
        registry.cwd = resources.cwd.clone();
        registry.providers = resources.providers();
        registry.selection = Selection {
            explicit: selected_names.to_vec(),
            excluded: args.exclude_tools.clone(),
            allowlist: args.tool_allowlist || args.no_tools,
        };
        let extension = |name: &str| resources.builtin_extension_enabled(name);
        if extensions_loaded {
            let mut info = Value::new_object();
            for (source, definition) in [
                ("codemode", crate::codemode::definition()),
                ("tool-search", search::definition()),
            ] {
                if extension(&format!("builtin:{source}")) {
                    let function = &definition["function"];
                    let name = function["name"].as_str().unwrap();
                    info[name] =
                        crate::extensions::Extensions::builtin_info(function, source, "model-only");
                }
            }
            registry.tool_info = Some(info);
        }
        let search_allowed = extension("builtin:tool-search")
            && !args.exclude_tools.iter().any(|n| n == search::NAME);
        let explicit_search = selected_names.iter().any(|n| n == search::NAME);
        let defaults = !args.no_tools && !args.tool_allowlist;
        registry.search_enabled = search_allowed && explicit_search;
        let mut servers = Vec::new();
        let mut errors = Vec::new();
        let replacement = registrations["mcpReplacement"].as_str();
        let builtin_enabled = extension("builtin:mcp");
        if builtin_enabled && let Some(path) = replacement {
            eprintln!(
                "Warning: Extension package \"builtin:mcp\": Extension {path} registers command `/mcp`, so built-in extension `mcp` was not loaded. To use `mcp`, run `pi config` and make sure it is enabled under Built-in extensions, then disable or remove the existing extension. We recommend only having one or the other loaded at a time."
            );
        }
        let mut auto = None;
        if builtin_enabled && replacement.is_none() {
            auto = list::load_scopes(
                &resources.agent, &resources.cwd, resources.trusted, &mut servers, &mut registry.status_errors,
            );
            let configured = servers
                .iter()
                .map(|s| s.name.replace('-', "_"))
                .collect::<HashSet<_>>();
            let mut current = HashMap::new();
            for entry in registrations["mcpServers"].members() {
                match list::Server::registered(entry) {
                    Ok(server) if !configured.contains(&server.name.replace('-', "_")) => {
                        current.insert(server.name.clone(), entry.clone());
                        servers.push(server);
                    }
                    Ok(_) => {}
                    Err(e) => errors.push(e.to_string()),
                }
            }
            registry.extension_servers = Some(ExtensionServers {
                configured,
                current,
                auto_script: defaults
                    && auto.unwrap_or(true)
                    && extension("builtin:codemode")
                    && !args.exclude_tools.iter().any(|n| n == "codemode"),
                auto_search: defaults && search_allowed,
                script_disabled_by_config: auto == Some(false) && extension("builtin:codemode"),
                only_mode: resources.setting("codemode")["mode"] == "only",
            });
        }
        registry.codemode = extension("builtin:codemode")
            && !args.exclude_tools.iter().any(|x| x == "codemode")
            && (selected_names.iter().any(|x| x == "codemode")
                || defaults
                    && auto.unwrap_or(true)
                    && (servers
                        .iter()
                        .any(|s| s.config["enabled"] != false && needs_script(&s.config))
                        // Saved tools are only reachable from a script.
                        || !crate::codemode::library::list(&resources.agent, &resources.cwd, resources.trusted)
                            .is_empty()));
        registry.scripts_only =
            registry.codemode && resources.setting("codemode")["mode"] == "only";
        if registry.scripts_only {
            *definitions = Value::new_array();
        }
        if registry.codemode {
            definitions
                .push(crate::codemode::definition())
                .expect("tool definitions array");
        }
        if search_allowed
            && defaults
            && servers
                .iter()
                .any(|s| s.config["enabled"] != false && uses(&s.config, "deferred"))
        {
            registry.search_enabled = true;
        }
        if registry.search_enabled {
            definitions
                .push(search::definition())
                .expect("tool definitions array");
        }
        registry.status_errors.extend(errors.iter().cloned());
        registry.connect_servers(
            servers.into_iter().enumerate().collect(),
            definitions,
            &mut errors,
            true,
        );
        registry.register_resources(definitions);
        registry.section_changed = false;
        for error in errors {
            eprintln!("Warning: MCP: {error}");
        }
        registry
    }

    fn connect_servers(
        &mut self,
        servers: Vec<(usize, list::Server)>,
        definitions: &mut Value,
        errors: &mut Vec<String>,
        background: bool,
    ) {
        self.status_entries
            .extend(servers.iter().map(|(order, server)| {
                ServerStatus {
                    order: *order,
                    server: server.clone(),
                    exposure: server.config["exposure"]
                        .as_str()
                        .unwrap_or("codemode")
                        .to_owned(),
                    disabled: server.config["enabled"] == false,
                    failure: None,
                    oauth_url: oauth_url(&server.config),
                }
            }));
        // Pi connects enabled servers even when their tools are only reachable
        // from an extension through the nested tool API.
        let selected: Vec<_> = servers
            .into_iter()
            .filter(|(_, server)| server.config["enabled"] != false)
            .collect();
        self.discovery_changed |= !selected.is_empty();
        if background {
            for (config_order, server) in selected {
                // Pi lists an indirect server as soon as it knows about it,
                // then patches the summary when instructions arrive.
                self.update_server_listing(&server, None);
                self.spawn_connection(config_order, server);
            }
            return;
        }
        let cwd = &self.cwd;
        let connections = super::map_servers(selected, |(config_order, server)| {
            let oauth = oauth_url(&server.config)
                .and_then(|url| super::oauth_store::Store::new(&server.name, &url).ok());
            let before = oauth
                .as_ref()
                .and_then(|store| store.token_fingerprint().ok().flatten());
            let connected =
                Client::connect(&server.name, &server.config, Some(&self.providers), cwd)
                    .map_err(|e| (e.is::<super::http::AuthRequired>(), e.to_string()));
            (config_order, server, oauth, before, connected)
        });
        for (config_order, server, oauth, before, connected) in connections {
            let generation = new_catalog_generation();
            self.complete_connection(
                generation,
                config_order,
                server,
                oauth,
                before,
                connected,
                definitions,
                errors,
            );
        }
    }

    fn connection_sender(&mut self) -> mpsc::Sender<CompletedConnection> {
        if self.connect_sender.is_none() {
            let (sender, receiver) = mpsc::channel();
            self.connect_sender = Some(sender);
            self.connect_results = Some(receiver);
        }
        self.connect_sender
            .as_ref()
            .expect("MCP connection sender")
            .clone()
    }

    fn spawn_connection(&mut self, config_order: usize, server: list::Server) {
        let id = self.next_pending_id;
        self.next_pending_id += 1;
        let oauth = oauth_url(&server.config)
            .and_then(|url| super::oauth_store::Store::new(&server.name, &url).ok());
        let before = oauth
            .as_ref()
            .and_then(|store| store.token_fingerprint().ok().flatten());
        let sender = self.connection_sender();
        let cancel = Cancellation::default();
        let worker_cancel = cancel.clone();
        let providers = self.providers.clone();
        let cwd = self.cwd.clone();
        let pending_server = server.clone();
        let worker_server = server;
        let publisher = std::sync::Arc::clone(&self.catalog_publisher);
        let selection = self.selection.clone();
        let catalog = self.tool_info.is_some();
        let generation = new_catalog_generation();
        let publish_name = worker_server.name.clone();
        let spawned = thread::Builder::new()
            .name(format!("mcp-connect-{}", pending_server.name))
            .spawn(move || {
                let result = if worker_cancel.aborted() {
                    Err((false, "MCP request aborted".to_owned()))
                } else {
                    Client::connect_with_cancel(
                        &worker_server.name,
                        &worker_server.config,
                        Some(&providers),
                        &cwd,
                        Some(&worker_cancel),
                    )
                    .map_err(|error| (error.is::<super::http::AuthRequired>(), error.to_string()))
                };
                // Build the same entries `complete_connection` will build, but
                // hold them until after the completion is queued. If a refresh
                // drains that completion first, the later patch is idempotent;
                // if a hook is waiting, the patch is what makes the tool visible.
                let info = if catalog {
                    result
                        .as_ref()
                        .ok()
                        .map(|(client, caps, tools)| {
                            let mut info = Value::new_object();
                            if let Ok(entries) = server_entries(
                                &worker_server,
                                &client.instructions,
                                tools.clone(),
                                &selection,
                                true,
                            ) {
                                for (name, mut tool) in entries {
                                    if let Some(value) = tool.info.take() {
                                        info[&name] = value;
                                    }
                                }
                            }
                            // Resource helpers are registered by the completed
                            // connection, even when this server contributes no
                            // server tool entries. Publish the same catalog
                            // shapes `register_resources` will install.
                            if caps.has_key("resources")
                                && worker_server.config["exposure"] != "hidden"
                            {
                                let direct = worker_server.config["exposure"] == "direct";
                                for kind in ResourceTool::ALL {
                                    let name = kind.name();
                                    if selection.excluded.iter().any(|n| n == name)
                                        || selection.allowlist
                                            && !selection.explicit.iter().any(|n| n == name)
                                    {
                                        continue;
                                    }
                                    info[name] = Self::resource_info(kind, direct);
                                }
                            }
                            info
                        })
                        .filter(|info| !info.is_empty())
                } else {
                    None
                };
                let _ = sender.send(CompletedConnection {
                    id,
                    generation,
                    config_order,
                    server: worker_server,
                    oauth,
                    before,
                    result,
                });
                let publish = publisher.lock().unwrap().clone();
                if let Some(info) = info
                    && let Some(publish) = publish
                {
                    publish(&publish_name, generation, info);
                }
            });
        match spawned {
            Ok(handle) => {
                self.pending.push(PendingConnection {
                    id,
                    server: pending_server,
                    cancel,
                    worker: handle,
                });
            }
            Err(error) => {
                let message = format!("MCP connection worker failed: {error}");
                if let Some(status) = self
                    .status_entries
                    .iter_mut()
                    .find(|status| status.server.name == pending_server.name)
                {
                    status.failure = Some(ConnectionFailure::Failed(message.clone()));
                }
                eprintln!("Warning: MCP: {message}");
            }
        }
    }

    fn complete_connection(
        &mut self,
        generation: u64,
        config_order: usize,
        server: list::Server,
        oauth: Option<super::oauth_store::Store>,
        before: Option<[u8; 32]>,
        connected: Result<(Client, Value, Vec<Value>), (bool, String)>,
        definitions: &mut Value,
        errors: &mut Vec<String>,
    ) -> bool {
        let connected = connected.and_then(|(client, caps, tools)| {
            let entries = self
                .entries(&server, &client.instructions, tools)
                .map_err(|e| (false, e.to_string()))?;
            self.insert(entries, definitions);
            Ok((
                client,
                caps.has_key("resources") && server.config["exposure"] != "hidden",
            ))
        });
        let instructions = connected
            .as_ref()
            .ok()
            .map(|(client, _)| client.instructions.as_str());
        self.update_server_listing(&server, instructions);
        match connected {
            Ok((client, resources)) => {
                record_catalog_generation(&server.name, generation);
                self.insert_connection(Connection {
                    config_order,
                    client,
                    server,
                    resources,
                });
                self.register_resources(definitions);
                self.catalog_changed |= self.tool_info.is_some();
                true
            }
            Err((needs_auth, e)) => {
                if let Some(status) = self
                    .status_entries
                    .iter_mut()
                    .find(|status| status.server.name == server.name)
                {
                    status.failure = Some(if needs_auth {
                        ConnectionFailure::NeedsAuth
                    } else {
                        ConnectionFailure::Failed(e.clone())
                    });
                }
                errors.push(format!("{}: {e}", server.name));
                if needs_auth && let Some(store) = oauth {
                    self.awaiting_sign_in.push(PendingSignIn {
                        config_order,
                        server,
                        store,
                        tokens: before,
                    });
                }
                false
            }
        }
    }

    fn finish_completed(
        &mut self,
        completed: CompletedConnection,
        definitions: &Value,
        next: &mut Option<Value>,
    ) {
        let Some(index) = self
            .pending
            .iter()
            .position(|pending| pending.id == completed.id)
        else {
            return;
        };
        let _ = self.pending.swap_remove(index).worker.join();
        let mut working = next.take().unwrap_or_else(|| definitions.clone());
        let mut errors = Vec::new();
        self.complete_connection(
            completed.generation,
            completed.config_order,
            completed.server,
            completed.oauth,
            completed.before,
            completed.result,
            &mut working,
            &mut errors,
        );
        *next = Some(working);
        for error in errors {
            eprintln!("Warning: MCP: {error}");
        }
    }

    fn drain_completed(&mut self, definitions: &Value, next: &mut Option<Value>) {
        loop {
            let completed = match self.connect_results.as_ref().map(mpsc::Receiver::try_recv) {
                Some(Ok(completed)) => completed,
                Some(Err(mpsc::TryRecvError::Empty)) | None => return,
                Some(Err(mpsc::TryRecvError::Disconnected)) => {
                    self.pending.clear();
                    return;
                }
            };
            self.finish_completed(completed, definitions, next);
        }
    }

    fn wait_pending(
        &mut self,
        definitions: &Value,
        next: &mut Option<Value>,
        wait: PendingWait<'_>,
        deadline: Option<Instant>,
        cancel: &Cancellation,
    ) {
        let wanted = |pending: &PendingConnection| match &wait {
            PendingWait::Direct => uses(&pending.server.config, "direct"),
            PendingWait::All => true,
            PendingWait::Script(code) => script_needs_server(code, &pending.server.name),
        };
        loop {
            self.drain_completed(definitions, next);
            if cancel.aborted() || !self.pending.iter().any(wanted) {
                return;
            }
            let remaining = deadline.map(|deadline| deadline.saturating_duration_since(Instant::now()));
            if remaining.is_some_and(|remaining| remaining.is_zero()) {
                return;
            }
            let interval = remaining.map_or(PENDING_POLL, |remaining| remaining.min(PENDING_POLL));
            let Some(receiver) = &self.connect_results else {
                self.pending.clear();
                return;
            };
            match receiver.recv_timeout(interval) {
                Ok(completed) => self.finish_completed(completed, definitions, next),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    self.pending.clear();
                    return;
                }
            }
        }
    }

    fn waited_definitions(
        &mut self,
        definitions: &Value,
        wait: PendingWait<'_>,
        deadline: Option<Instant>,
        cancel: &Cancellation,
    ) -> Option<Value> {
        let mut next = None;
        self.wait_pending(definitions, &mut next, wait, deadline, cancel);
        self.catalog_changed |= self.tool_info.is_some() && next.is_some();
        next.filter(|defs| defs != definitions)
    }

    /// Wait for the servers a codemode script reaches. Like Pi, this has no
    /// timeout: an explicit script reference is a request for that server.
    pub fn wait_for_script(
        &mut self,
        definitions: &Value,
        source: &str,
        cancel: &Cancellation,
    ) -> Option<Value> {
        self.waited_definitions(definitions, PendingWait::Script(source), None, cancel)
    }

    /// `tool_search` and the resource tools reach every server.
    pub fn wait_for_all(&mut self, definitions: &Value, cancel: &Cancellation) -> Option<Value> {
        self.waited_definitions(definitions, PendingWait::All, None, cancel)
    }

    /// Apply every handshake that already completed. A nested tool call may be
    /// the first point after an early catalog patch where the registry itself
    /// is asked about the new tool, so it cannot wait for a prompt refresh.
    pub(crate) fn drain_ready(&mut self, definitions: &Value) -> Option<Value> {
        let mut next = None;
        self.drain_completed(definitions, &mut next);
        self.catalog_changed |= self.tool_info.is_some() && next.is_some();
        next.filter(|next| next != definitions)
    }

    fn update_server_listing(&mut self, server: &list::Server, instructions: Option<&str>) {
        let script = needs_script(&server.config);
        if !script && !uses(&server.config, "deferred") {
            return;
        }
        let namespace = format!("mcp__{}", server.name.replace('-', "_"));
        let summary = server.config["description"]
            .as_str()
            .map(str::trim)
            .filter(|description| !description.is_empty())
            .or(instructions)
            .unwrap_or_default()
            .lines()
            .next()
            .unwrap_or_default()
            .trim()
            .to_owned();
        let route = if script { "codemode" } else { "tool_search" };
        if let Some((_, previous, previous_route)) = self
            .listed
            .iter_mut()
            .find(|(name, _, _)| name == &namespace)
        {
            if *previous != summary || *previous_route != route {
                *previous = summary;
                *previous_route = route;
                self.section_changed = true;
            }
        } else {
            self.listed.push((namespace, summary, route));
            self.section_changed = true;
        }
    }

    fn insert_connection(&mut self, connection: Connection) {
        self.set_failure(&connection.server.name, None);
        let index = self
            .connections
            .partition_point(|existing| existing.config_order < connection.config_order);
        self.connections.insert(index, connection);
    }

    fn sync_registered(
        &mut self,
        entries: &Value,
        definitions: &mut Value,
        model_only: impl Fn(&str) -> bool,
    ) {
        let Some(state) = self.extension_servers.as_mut() else {
            return;
        };
        let mut current = HashMap::new();
        let mut added = Vec::new();
        for (index, entry) in entries.members().enumerate() {
            let server = match list::Server::registered(entry) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("Warning: MCP: {e}");
                    continue;
                }
            };
            if state.configured.contains(&server.name.replace('-', "_")) {
                continue;
            }
            current.insert(server.name.clone(), entry.clone());
            if state.current.get(&server.name) != Some(entry) {
                added.push((state.configured.len() + index, server));
            }
        }
        let removed = state
            .current
            .iter()
            .filter(|(name, old)| current.get(*name) != Some(*old))
            .map(|(name, _)| name.clone())
            .collect::<HashSet<_>>();
        state.current = current;
        if removed.is_empty() && added.is_empty() {
            return;
        }
        self.activate_discovery(
            added.iter().map(|(_, server)| server),
            definitions,
            &model_only,
        );
        self.withdraw_servers(&removed, definitions);
        self.status_entries
            .retain(|status| !removed.contains(&status.server.name));
        let mut errors = Vec::new();
        self.connect_servers(added, definitions, &mut errors, true);
        for e in errors {
            eprintln!("Warning: MCP: {e}");
        }
        self.register_resources(definitions);
        self.section_changed = true;
    }

    /// Dynamically attach inline MCP servers supplied by an inbound ACP
    /// `session/new` or `session/load` request (`mcpServers: [...]`).
    /// Connecting happens in the background. Returns why any server was refused.
    pub(crate) fn attach_inline_servers(
        &mut self,
        mcp_servers: &Value,
        definitions: &mut Value,
    ) -> Vec<String> {
        let mut problems = Vec::new();
        if !mcp_servers.is_array() || mcp_servers.is_empty() {
            return problems;
        }
        let base_order = self.status_entries.len();
        let mut added: Vec<(usize, list::Server)> = Vec::new();
        let key = |name: &str| name.replace('-', "_");
        for (idx, item) in mcp_servers.members().enumerate() {
            let Some(name) = item["name"].as_str().map(str::trim).filter(|s| !s.is_empty()) else {
                problems.push(format!("server number {} has no name", idx + 1));
                continue;
            };
            // Tool names come from the server name, so a second one would take over the first.
            if let Some(other) = self
                .status_entries
                .iter()
                .filter(|entry| !entry.disabled)
                .map(|entry| &entry.server.name)
                .chain(added.iter().map(|(_, server)| &server.name))
                .find(|other| key(other) == key(name))
            {
                problems.push(format!("server \"{name}\" conflicts with \"{other}\""));
                continue;
            }
            let mut config = Value::new_object();
            config["exposure"] = "direct".into();
            if let Some(cmd) = item["command"].as_str().filter(|s| !s.trim().is_empty()) {
                config["command"] = cmd.into();
                if item["args"].is_array() {
                    config["args"] = item["args"].clone();
                }
                if item["env"].is_array() {
                    let mut env_obj = Value::new_object();
                    for pair in item["env"].members() {
                        if let (Some(k), Some(v)) =
                            (pair["name"].as_str(), pair["value"].as_str())
                        {
                            env_obj[k] = v.into();
                        }
                    }
                    config["env"] = env_obj;
                } else if item["env"].is_object() {
                    config["env"] = item["env"].clone();
                }
            } else if let Some(url) = item["url"].as_str().filter(|s| !s.trim().is_empty()) {
                config["url"] = url.into();
                if item["headers"].is_array() {
                    let mut hdr_obj = Value::new_object();
                    for pair in item["headers"].members() {
                        if let (Some(k), Some(v)) =
                            (pair["name"].as_str(), pair["value"].as_str())
                        {
                            hdr_obj[k] = v.into();
                        }
                    }
                    config["headers"] = hdr_obj;
                } else if item["headers"].is_object() {
                    config["headers"] = item["headers"].clone();
                }
            } else {
                problems.push(format!("server \"{name}\" needs a command or a url"));
                continue;
            }
            let entry = object! { name: name, config: config };
            match list::Server::registered(&entry) {
                Ok(server) => {
                    // It takes the place of a switched-off server of the same name.
                    self.status_entries
                        .retain(|old| !old.disabled || key(&old.server.name) != key(name));
                    added.push((base_order + idx, server));
                }
                Err(e) => problems.push(e.to_string()),
            }
        }
        if added.is_empty() {
            return problems;
        }
        self.inline
            .extend(added.iter().map(|(_, server)| server.name.clone()));
        let mut errors = Vec::new();
        self.connect_servers(added, definitions, &mut errors, true);
        problems.append(&mut errors);
        self.register_resources(definitions);
        self.section_changed = true;
        problems
    }

    /// The attached servers that have failed by now, each reported once.
    pub(crate) fn take_inline_failures(&mut self) -> Vec<String> {
        let mut failed = Vec::new();
        self.inline.retain(|name| {
            if self.pending.iter().any(|entry| &entry.server.name == name) {
                return true;
            }
            let failure = self
                .status_entries
                .iter()
                .find(|entry| &entry.server.name == name)
                .and_then(|entry| entry.failure.as_ref());
            match failure {
                Some(ConnectionFailure::Failed(e)) => failed.push(format!("{name}: {e}")),
                Some(ConnectionFailure::NeedsAuth) => failed.push(format!("{name}: it requires sign-in")),
                None => {}
            }
            false
        });
        failed
    }

    fn activate_discovery<'a>(
        &mut self,
        servers: impl Iterator<Item = &'a list::Server>,
        definitions: &mut Value,
        model_only: &dyn Fn(&str) -> bool,
    ) {
        let Some(state) = &self.extension_servers else {
            return;
        };
        let mut activate_script = false;
        let mut activate_search = false;
        for server in servers.filter(|server| server.config["enabled"] != false) {
            activate_script |= state.auto_script && needs_script(&server.config);
            activate_search |= state.auto_search && uses(&server.config, "deferred");
        }
        if !self.codemode && activate_script {
            self.codemode = true;
            self.scripts_only = state.only_mode;
            if self.scripts_only
                && let Value::Array(items) = definitions
            {
                items.retain(|def| {
                    def["function"]["name"]
                        .as_str()
                        .is_some_and(|name| name == search::NAME || model_only(name))
                });
            }
            definitions
                .push(crate::codemode::definition())
                .expect("tool definitions array");
        }
        if !self.search_enabled && activate_search {
            self.search_enabled = true;
            definitions
                .push(search::definition())
                .expect("tool definitions array");
        }
    }

    fn withdraw_servers(&mut self, removed: &HashSet<String>, definitions: &mut Value) {
        // Out-rank every connection of a withdrawn server, including the ones
        // still handshaking, so their catalog patch cannot bring it back.
        for server in removed {
            record_catalog_generation(server, new_catalog_generation());
        }
        for entry in self.pending.extract_if(.., |entry| removed.contains(&entry.server.name)) {
            entry.cancel.abort();
            let _ = entry.worker.join();
        }
        for server in removed {
            Self::hide_server_tools(&mut self.tool_info, server);
        }
        self.connections
            .retain(|c| !removed.contains(&c.server.name));
        self.awaiting_sign_in
            .retain(|p| !removed.contains(&p.server.name));
        self.listed.retain(|(prefix, _, _)| {
            !removed
                .iter()
                .any(|name| prefix == &format!("mcp__{}", name.replace('-', "_")))
        });
        let mut withdrawn = HashSet::new();
        self.tools.retain(|name, tool| {
            let drop = match &tool.target {
                Target::Server { server, .. } => removed.contains(server),
                Target::Resource(_) => false,
            };
            if drop {
                withdrawn.insert(name.clone());
            }
            !drop
        });
        self.searchable.retain(|n| !withdrawn.contains(n));
        if let Value::Array(items) = definitions {
            items.retain(|d| {
                !d["function"]["name"]
                    .as_str()
                    .is_some_and(|n| withdrawn.contains(n))
            });
        }
        self.section_changed = true;
        self.catalog_changed = true;
    }

    fn resource_info(kind: ResourceTool, direct: bool) -> Value {
        let definition = kind.definition();
        let mut info = crate::extensions::Extensions::builtin_info(
            &definition["function"],
            "mcp",
            if direct { "direct" } else { "deferred" },
        );
        info["annotations"] = object! {readOnlyHint:true};
        info
    }

    fn register_resources(&mut self, definitions: &mut Value) {
        if !self.connections.iter().any(|c| c.resources) {
            for kind in ResourceTool::ALL {
                let name = kind.name();
                if let Some(catalog) = &mut self.tool_info
                    && catalog.has_key(name)
                {
                    catalog[name]["exposure"] = "hidden".into();
                }
                if self.tools.remove(name).is_some() {
                    self.searchable.retain(|n| n != name);
                    if let Value::Array(items) = definitions {
                        items.retain(|d| d["function"]["name"] != name);
                    }
                }
            }
            return;
        }
        let direct = self
            .connections
            .iter()
            .any(|c| c.resources && c.server.config["exposure"] == "direct");
        let mut entries = Vec::new();
        for kind in ResourceTool::ALL {
            let name = kind.name().to_owned();
            let explicit = self.selection.explicit.contains(&name);
            if self.selection.excluded.contains(&name)
                || self.selection.allowlist && !explicit
            {
                continue;
            }
            let previous = self.tools.get(&name);
            if previous.is_some_and(|t| t.direct == direct) {
                continue;
            }
            let active = direct;
            if previous.is_some() {
                self.searchable.retain(|n| n != &name);
                if let Value::Array(items) = definitions {
                    items.retain(|d| d["function"]["name"] != name.as_str());
                }
            }
            let definition = kind.definition();
            let document = search::Document::new(&definition["function"], "", "", "");
            entries.push((
                name,
                Tool {
                    output_schema: kind.output_schema(),
                    validator: Default::default(),
                    catalog_only: false,
                    info: self
                        .tool_info
                        .as_ref()
                        .map(|_| Self::resource_info(kind, direct)),
                    target: Target::Resource(kind),
                    direct,
                    definition,
                    document,
                    active,
                },
            ));
        }
        self.insert(entries, definitions);
    }

    // entry construction lives in `server_entries` so a connection worker can
    // publish the same catalog shape before the agent drains its completion.

    fn insert(&mut self, entries: Vec<(String, Tool)>, definitions: &mut Value) {
        self.order.retain(|name| self.tools.contains_key(name));
        for (name, mut tool) in entries {
            // Two servers can spell one name (`a` with `b__c`, `a__b` with `c`): the first keeps it.
            if let Some(Tool { target: Target::Server { server: first, .. }, .. }) =
                self.tools.get(&name)
                && let Target::Server { server, original } = &tool.target
                && first != server
                && (self.searchable.contains(&name)
                    || definitions.members().any(|d| d["function"]["name"] == name.as_str()))
            {
                eprintln!(
                    "Warning: MCP: {server}: tool \"{original}\" is not offered: server \"{first}\" already has {name}. Rename one of the two servers."
                );
                continue;
            }
            if let (Some(catalog), Some(info)) = (&mut self.tool_info, tool.info.take()) {
                catalog[&name] = info;
            }
            if tool.catalog_only {
                continue;
            }
            if tool.active && !(self.scripts_only && tool.direct) {
                definitions
                    .push(tool.definition.clone())
                    .expect("tool definitions array");
            } else if !tool.active {
                self.searchable.push(name.clone());
            }
            if !self.tools.contains_key(&name) {
                self.order.push(name.clone());
            }
            self.tools.insert(name, tool);
        }
    }

    pub fn refresh(
        &mut self,
        definitions: &Value,
        cancel: &Cancellation,
        registered: Option<Value>,
        model_only: impl Fn(&str) -> bool,
    ) -> Option<Value> {
        // Install handshakes that completed before this refresh before applying
        // registration changes. A server removed at this boundary must withdraw
        // the catalog of the connection that just finished, not the previous
        // one, so its retained hidden names carry the latest definitions.
        let mut next = None;
        self.drain_completed(definitions, &mut next);
        if let Some(entries) = registered {
            let mut defs = next.take().unwrap_or_else(|| definitions.clone());
            self.sync_registered(&entries, &mut defs, model_only);
            next = Some(defs);
        }
        if !self.startup_waited {
            self.startup_waited = true;
            self.wait_pending(
                definitions,
                &mut next,
                PendingWait::Direct,
                Some(Instant::now() + Duration::from_millis(DEFAULT_STARTUP_WAIT_MS)),
                cancel,
            );
            self.startup_timed_out = !cancel.aborted()
                && self.pending.iter().any(|entry| uses(&entry.server.config, "direct"));
        }
        self.drain_completed(definitions, &mut next);
        let mut disconnected = Vec::new();
        for i in 0..self.connections.len() {
            if cancel.aborted() {
                break;
            }
            let changed = self.connections[i].client.changed_tools(cancel);
            if changed.is_err() && self.connections[i].client.is_closed() {
                let name = self.connections[i].server.name.clone();
                disconnected.push(name);
                continue;
            }
            let connection = &self.connections[i];
            let server = &connection.server;
            let entries = match changed.and_then(|tools| {
                tools
                    .map(|tools| self.entries(server, &connection.client.instructions, tools))
                    .transpose()
            }) {
                Ok(Some(entries)) => entries,
                Ok(None) => continue,
                Err(e) => {
                    eprintln!("Warning: MCP: {}: {e}", server.name);
                    continue;
                }
            };
            Self::hide_server_tools(&mut self.tool_info, &server.name);
            let mut entries = entries;
            for (name, new) in &mut entries {
                if let Some(old) = self.tools.get(name)
                    && old.target == new.target
                {
                    new.active |= old.active;
                }
            }
            let owned = |name: &str| {
                self.tools
                    .get(name)
                    .is_some_and(|t| t.target.belongs_to(&server.name))
            };
            let defs = next.get_or_insert_with(|| definitions.clone());
            if let Value::Array(items) = defs {
                items.retain(|def| !def["function"]["name"].as_str().is_some_and(owned));
            }
            self.searchable.retain(|name| !owned(name));
            self.tools.retain(|_, t| !t.target.belongs_to(&server.name));
            self.insert(entries, defs);
        }
        for name in disconnected {
            self.note_disconnected(&name);
        }
        for mut pending in std::mem::take(&mut self.awaiting_sign_in) {
            let server = &pending.server;
            if !cancel.aborted()
                && let Ok(tokens) = pending.store.token_fingerprint()
                && pending.tokens != tokens
            {
                pending.tokens = tokens;
                let connected = Client::connect(
                    &server.name,
                    &server.config,
                    Some(&self.providers),
                    &self.cwd,
                )
                .and_then(|(client, caps, tools)| {
                    let entries = self.entries(server, &client.instructions, tools)?;
                    Ok((client, caps, entries))
                });
                match connected {
                    Ok((client, caps, entries)) => {
                        let defs = next.get_or_insert_with(|| definitions.clone());
                        self.insert(entries, defs);
                        self.update_server_listing(server, Some(&client.instructions));
                        let resources =
                            caps.has_key("resources") && server.config["exposure"] != "hidden";
                        self.insert_connection(Connection {
                            config_order: pending.config_order,
                            server: pending.server,
                            client,
                            resources,
                        });
                        self.register_resources(defs);
                        continue;
                    }
                    Err(error) => {
                        eprintln!("Warning: MCP: {}: {error}", server.name);
                        if !error.is::<super::http::AuthRequired>() {
                            self.set_failure(&server.name, Some(ConnectionFailure::Failed(error.to_string())));
                            continue;
                        }
                    }
                }
            }
            self.awaiting_sign_in.push(pending);
        }
        // Keep unchanged declarations in place: their order is part of the provider's cache key.
        if let Some(Value::Array(items)) = &mut next {
            let positions: HashMap<_, _> = definitions
                .members()
                .enumerate()
                .filter_map(|(i, def)| Some((def["function"]["name"].as_str()?, i)))
                .collect();
            items.sort_by_key(|def| {
                positions
                    .get(def["function"]["name"].as_str().unwrap_or(""))
                    .copied()
                    .unwrap_or(usize::MAX)
            });
        }
        self.catalog_changed |= self.tool_info.is_some() && next.is_some();
        next.filter(|defs| defs != definitions)
    }

    pub fn is_resource_tool(&self, name: &str) -> bool {
        self.tools
            .get(name)
            .is_some_and(|tool| matches!(tool.target, Target::Resource(_)))
    }

    /// Close pending handshakes and live connections. Pending workers observe
    /// the cancellation and drop their child process; joining them here means
    /// shutdown and reload never leave an orphaned MCP server behind.
    pub fn shutdown(&mut self) {
        for entry in &self.pending {
            entry.cancel.abort();
        }
        // First, as a worker can wait long for another Typo that renews the same sign-in.
        self.connections.clear();
        for entry in self.pending.drain(..) {
            let _ = entry.worker.join();
        }
        self.connect_results.take();
        self.connect_sender.take();
        self.awaiting_sign_in.clear();
    }

    pub fn append_servers_section(&mut self, sections: &mut Value) {
        if self.listed.is_empty() {
            sections.remove("mcp_servers");
        } else {
            let section = search::servers_section(&mut self.listed);
            sections["mcp_servers"] = format!("<mcp_servers>\n{section}\n</mcp_servers>").into();
        }
    }
    pub fn take_discovery_warning(
        &mut self,
        definitions: &Value,
        replaced: &HashSet<String>,
    ) -> Option<String> {
        if !std::mem::take(&mut self.discovery_changed) || self.warned_unreachable {
            return None;
        }
        let active = |name: &str| {
            !replaced.contains(name) && definitions.members().any(|d| d["function"]["name"] == name)
        };
        if active("codemode") || active(search::NAME) {
            return None;
        }
        let mut script = false;
        let mut search = false;
        for entry in self.status_entries.iter().filter(|entry| !entry.disabled) {
            script |= needs_script(&entry.server.config);
            search |= uses(&entry.server.config, "deferred");
        }
        if !script && !search {
            return None;
        }
        let state = self.extension_servers.as_ref()?;
        let reason = if script && state.script_disabled_by_config && !replaced.contains("codemode") {
            " (autoEnableCodemode is false)"
        } else {
            ""
        };
        self.warned_unreachable = true;
        Some(format!("MCP tools are only reachable from the codemode or tool_search tool, but neither is active{reason}; they cannot be called."))
    }

    /// The servers a run waits for that have not answered, for a message.
    pub(crate) fn still_connecting(&self) -> String {
        let names: Vec<_> = self.pending.iter().filter(|entry| uses(&entry.server.config, "direct")).map(|entry| entry.server.name.as_str()).collect();
        names.join(", ")
    }

    pub fn take_startup_timeout(&mut self) -> bool {
        std::mem::take(&mut self.startup_timed_out)
    }

    pub fn take_section_change(&mut self) -> bool {
        std::mem::take(&mut self.section_changed)
    }
    fn hide_server_tools(catalog: &mut Option<Value>, server: &str) {
        if let Some(catalog) = catalog {
            let namespace = format!("mcp__{}", server.replace('-', "_"));
            for (_, info) in catalog.entries_mut() {
                if info["namespace"]["name"] == namespace.as_str() {
                    info["exposure"] = "hidden".into();
                }
            }
        }
    }
    pub fn take_catalog_change(&mut self) -> bool {
        std::mem::take(&mut self.catalog_changed)
    }
    pub fn tool_info(&self) -> Value {
        self.tool_info.clone().unwrap_or_else(Value::new_object)
    }
    pub(crate) fn catalog_generations(&self) -> Value {
        let mut generations = Value::new_object();
        if let Ok(known) = catalog_generations().lock() {
            for (name, generation) in known.iter() {
                generations[name.as_str()] = (*generation).into();
            }
        }
        generations
    }
    pub fn can_search(&self, name: &str) -> bool {
        self.search_enabled && name == search::NAME
    }
    pub fn declaration(&self, name: &str) -> Value {
        self.tools[name].definition["function"].clone()
    }
    pub(crate) fn active_definition(&self, name: &str) -> Option<Value> {
        if name == "codemode" && self.codemode {
            return Some(crate::codemode::definition());
        }
        if self.can_search(name) {
            return Some(search::definition());
        }
        self.tools
            .get(name)
            .filter(|tool| tool.active)
            .map(|tool| tool.definition.clone())
    }
    pub fn activate(&mut self, name: &str, definitions: &mut Value) {
        if let Some(tool) = self.tools.get_mut(name)
            && !tool.active
        {
            definitions
                .push(tool.definition.clone())
                .expect("tool definitions array");
            tool.active = true;
        }
    }
    pub fn search(&self, args: Value) -> Result<Value, Error> {
        let args = crate::tool_arguments::validate(
            search::NAME,
            args,
            &search::definition()["function"]["parameters"],
        )?;
        let query = args["query"].as_str().unwrap_or("");
        if query.trim().is_empty() {
            return Err("query must not be empty".into());
        }
        let limit = args["limit"].as_f64().unwrap_or(8.);
        if !limit.is_finite() || limit.fract() != 0. || limit <= 0. {
            return Err("limit must be a positive integer".into());
        }
        let candidates: Vec<_> = self
            .searchable
            .iter()
            .filter(|n| !self.tools[*n].active)
            .collect();
        let docs: Vec<_> = candidates
            .iter()
            .map(|n| &self.tools[*n].document)
            .collect();
        let loaded: Vec<_> = search::rank(query, &docs, limit as usize)
            .into_iter()
            .map(|i| candidates[i].as_str())
            .collect();
        let text = if loaded.is_empty() {
            "No matching tools found.".to_owned()
        } else {
            let lines = loaded
                .iter()
                .map(|&n| {
                    let desc = self.tools[n].definition["function"]["description"]
                        .as_str()
                        .unwrap_or("")
                        .trim()
                        .lines()
                        .next()
                        .unwrap_or("");
                    format!("- {n}: {desc}")
                })
                .collect::<Vec<_>>()
                .join("\n");
            format!(
                "Loaded {} tool{}. They are available from your next call:\n{lines}",
                loaded.len(),
                if loaded.len() == 1 { "" } else { "s" }
            )
        };
        Ok(object! {content:vec![object!{"type":"text",text:text}],details:{loaded:loaded}})
    }
    pub fn script_tools(&self, builtins: &[&str], declared: &HashSet<&str>) -> Vec<Value> {
        let mut tools: Vec<_> = crate::tools::definitions(builtins)
            .members()
            .map(|d| d["function"].clone())
            .collect();
        for name in &self.order {
            let Some(tool) = self.tools.get(name) else {
                continue;
            };
            if tool.direct && !self.scripts_only && !declared.contains(name.as_str()) {
                continue;
            }
            let mut f = self.declaration(name);
            f["outputSchema"] = self.tools[name].output_schema.clone();
            if let Target::Server { server, .. } = &self.tools[name].target
                && let Some(conn) = self.connections.iter().find(|c| c.server.name == *server)
            {
                f["namespace"] = format!("mcp__{}", server.replace('-', "_")).into();
                f["namespaceDescription"] = conn.server.config["description"].clone();
                f["instructions"] = conn.client.instructions.as_str().into();
            }
            tools.push(f);
        }
        for f in &mut tools {
            f["jsName"] = crate::codemode::identifier(f["name"].as_str().unwrap_or("")).into();
        }
        tools
    }
    pub fn active_names(&self) -> Vec<String> {
        let mut names: Vec<_> = self
            .tools
            .iter()
            .filter(|(_, tool)| tool.active)
            .map(|(name, _)| name.clone())
            .collect();
        if self.codemode {
            names.push("codemode".into());
        }
        if self.search_enabled {
            names.push(search::NAME.into());
        }
        names
    }
    pub fn contains(&self, name: &str) -> bool {
        self.tools.get(name).is_some_and(|tool| tool.active)
    }

    /// Whether a nested call may resolve to this MCP tool. A deferred or
    /// codemode tool is callable through `ctx.executeTool()` without being
    /// declared to the model; hidden tools stay unreachable.
    pub(crate) fn nested_callable(&self, name: &str) -> bool {
        self.tools.get(name).is_some_and(|tool| {
            tool.active
                || (!tool.direct && !tool.catalog_only)
                || (self.scripts_only && tool.direct)
        })
    }

    pub fn is_server_tool(&self, name: &str) -> bool {
        self.tools
            .get(name)
            .is_some_and(|tool| matches!(tool.target, Target::Server { .. }))
    }
    pub(crate) fn supports_parallel_call(&self, name: &str) -> bool {
        self.tools.get(name).is_some_and(|tool| {
            tool.active
                && match &tool.target {
                    Target::Server { server, .. } => self
                        .connections
                        .iter()
                        .any(|connection| &connection.server.name == server),
                    Target::Resource(_) => true,
                }
        })
    }

    pub(crate) fn enqueue_tool_call(
        &mut self,
        batch: &mut ServerBatch,
        index: usize,
        name: &str,
        args: Value,
        cancel: Option<Cancellation>,
    ) -> Result<(), Error> {
        let target = match &self.tools.get(name).ok_or("Unknown MCP tool")?.target {
            Target::Server { server, original } => Target::Server {
                server: server.clone(),
                original: original.clone(),
            },
            Target::Resource(tool) => Target::Resource(*tool),
        };
        match &target {
            Target::Server { server, original } => {
                let server = server.clone();
                let original = original.clone();
                if !batch.peers.iter().any(|peer| peer.server == server) {
                    self.ensure_connection(&server).map_err(Error::from)?;
                }
                let connection = self
                    .connections
                    .iter()
                    .find(|connection| connection.server.name == server)
                    .ok_or("Missing MCP connection")?;
                let request = BatchRequest::Tool {
                    index,
                    server: server.clone(),
                    original: original.clone(),
                    resources: connection.resources,
                };
                self.enqueue_batch_request(
                    batch,
                    &server,
                    request,
                    "tools/call",
                    object! {name:original.as_str(),arguments:args},
                    cancel,
                );
            }
            Target::Resource(tool) => {
                let mut names: Vec<String> = self
                    .connections
                    .iter()
                    .filter(|connection| connection.resources)
                    .map(|connection| connection.server.name.clone())
                    .collect();
                names.extend(
                    self.disconnected
                        .iter()
                        .filter(|(_, resources)| **resources)
                        .map(|(name, _)| name.clone()),
                );
                let (call, servers, params) = ResourceCall::prepare(*tool, &args, names, cancel)?;
                for server in &servers {
                    // Reconnect dropped peers; failures surface per request below.
                    if !batch.peers.iter().any(|peer| &peer.server == server) {
                        let _ = self.ensure_connection(server);
                    }
                }
                if servers.is_empty() {
                    batch.ready.push_back(BatchEvent::Completed(
                        index,
                        call.finish_listing().map_err(|e| e.to_string()),
                    ));
                    return Ok(());
                }
                let method = tool.method();
                for server in servers {
                    let request = BatchRequest::Resource {
                        index,
                        server: server.clone(),
                        pages: call.aggregate().then(Pages::default),
                    };
                    self.enqueue_batch_request(
                        batch,
                        &server,
                        request,
                        method,
                        params.clone(),
                        call.cancel.clone(),
                    );
                }
                batch.resource_calls.insert(index, call);
            }
        }
        Ok(())
    }

    fn enqueue_batch_request(
        &mut self,
        batch: &mut ServerBatch,
        server: &str,
        request: BatchRequest,
        method: &'static str,
        params: Value,
        cancel: Option<Cancellation>,
    ) {
        let id = batch.next_request;
        batch.next_request += 1;
        batch.requests.insert(id, request);
        if cancel.as_ref().is_some_and(Cancellation::aborted) {
            batch.failures.push_back((id, "MCP request aborted".into()));
            return;
        }
        let Some(connection) = self
            .connections
            .iter_mut()
            .find(|connection| connection.server.name == server)
        else {
            batch
                .failures
                .push_back((id, "Missing MCP connection".into()));
            return;
        };
        let peer_index = batch
            .peers
            .iter()
            .position(|peer| peer.server == server)
            .unwrap_or_else(|| {
                batch.peers.push_back(ServerRequests {
                    server: server.to_owned(),
                    requests: Batch::default(),
                });
                batch.peers.len() - 1
            });
        if let Err(error) = connection.client.start_batch_request(
            &mut batch.peers[peer_index].requests,
            id,
            method,
            params,
            cancel,
        ) {
            batch.failures.push_back((id, error.to_string()));
        }
    }

    pub(crate) fn next_server_batch_event(
        &mut self,
        batch: &mut ServerBatch,
        cancel: &Cancellation,
        max_wait: std::time::Duration,
    ) -> Option<BatchEvent> {
        if let Some(event) = batch.ready.pop_front() {
            return Some(event);
        }
        match self.poll_server_batch(batch, cancel, max_wait)? {
            BatchEvent::Waiting => Some(BatchEvent::Waiting),
            BatchEvent::Progress(id, params) => Some(match &batch.requests[&id] {
                BatchRequest::Tool {
                    index,
                    server,
                    original,
                    ..
                } => BatchEvent::Progress(*index, Self::tool_progress(server, original, &params)),
                BatchRequest::Resource { .. } => BatchEvent::Waiting,
            }),
            BatchEvent::Completed(id, result) => {
                let request = batch
                    .requests
                    .remove(&id)
                    .expect("pending MCP batch request");
                Some(match request {
                    BatchRequest::Tool {
                        index,
                        server,
                        original,
                        resources,
                    } => {
                        if matches!(&result, Err(text) if text.starts_with("MCP connection closed")) {
                            self.note_disconnected(&server);
                        }
                        let result = match result {
                            Err(text) if text == AUTH_ERROR_TEXT => {
                                let configured = self
                                    .status_entries
                                    .iter()
                                    .find(|entry| entry.server.name == server)
                                    .map(|entry| entry.server.clone());
                                self.note_auth_failure(&server);
                                Err(match &configured {
                                    Some(configured) => Self::sign_in_message(configured),
                                    None => text,
                                })
                            }
                            result => result.and_then(|value| {
                                super::result::convert(&server, &original, value, resources)
                                    .map_err(|error| error.to_string())
                            }),
                        };
                        BatchEvent::Completed(index, result)
                    }
                    BatchRequest::Resource {
                        index,
                        server,
                        pages,
                    } => self.complete_resource_request(batch, index, server, pages, result),
                })
            }
        }
    }

    fn complete_resource_request(
        &mut self,
        batch: &mut ServerBatch,
        index: usize,
        server: String,
        pages: Option<Pages>,
        result: Result<Value, String>,
    ) -> BatchEvent {
        if matches!(&result, Err(text) if text.starts_with("MCP connection closed")) {
            self.note_disconnected(&server);
        }
        let Some(mut pages) = pages else {
            let call = batch
                .resource_calls
                .remove(&index)
                .expect("pending resource call");
            let result = match result {
                Err(text) if text == AUTH_ERROR_TEXT => {
                    let configured = self
                        .status_entries
                        .iter()
                        .find(|entry| entry.server.name == server)
                        .map(|entry| entry.server.clone());
                    self.note_auth_failure(&server);
                    Err(match &configured {
                        Some(configured) => Self::sign_in_message(configured),
                        None => text,
                    })
                }
                result => result,
            };
            return BatchEvent::Completed(
                index,
                call.finish_page(result).map_err(|e| e.to_string()),
            );
        };
        let call = batch
            .resource_calls
            .get_mut(&index)
            .expect("pending resource listing");
        let method = call.tool.method();
        let page = result.and_then(|page| {
            pages
                .append("", method, call.tool.key(), &page)
                .map_err(|e| e.to_string())
        });
        let listing = match page {
            Ok(Some(params)) => {
                let cancel = call.cancel.clone();
                let request = BatchRequest::Resource {
                    index,
                    server: server.clone(),
                    pages: Some(pages),
                };
                self.enqueue_batch_request(batch, &server, request, method, params, cancel);
                return BatchEvent::Waiting;
            }
            Ok(None) => Ok(pages.items),
            Err(error) => Err(error),
        };
        if call.record(server, listing) {
            let call = batch
                .resource_calls
                .remove(&index)
                .expect("completed resource listing");
            BatchEvent::Completed(index, call.finish_listing().map_err(|e| e.to_string()))
        } else {
            BatchEvent::Waiting
        }
    }

    fn poll_server_batch(
        &mut self,
        batch: &mut ServerBatch,
        cancel: &Cancellation,
        max_wait: Duration,
    ) -> Option<BatchEvent> {
        if let Some((index, error)) = batch.failures.pop_front() {
            return Some(BatchEvent::Completed(index, Err(error)));
        }
        let peers = batch.peers.len();
        let max_wait = if peers == 1 { max_wait } else { Duration::ZERO };
        for _ in 0..peers {
            let mut peer = batch.peers.pop_front().expect("pending MCP peer");
            let event = self
                .connections
                .iter_mut()
                .find(|connection| connection.server.name == peer.server)
                .ok_or_else(|| Error::from("Missing MCP connection"))
                .and_then(|connection| {
                    connection
                        .client
                        .next_batch_event(&mut peer.requests, cancel, max_wait)
                });
            match event {
                Ok(None) => {}
                Ok(Some(BatchEvent::Waiting)) => batch.peers.push_back(peer),
                Ok(Some(event)) => {
                    batch.peers.push_back(peer);
                    return Some(event);
                }
                Err(error) => {
                    let error = error.to_string();
                    let closed = self
                        .connections
                        .iter()
                        .find(|connection| connection.server.name == peer.server)
                        .is_some_and(|connection| connection.client.is_closed());
                    if closed {
                        self.note_disconnected(&peer.server);
                    }
                    batch.failures.extend(
                        peer.requests
                            .pending_indices()
                            .map(|index| (index, error.clone())),
                    );
                    if let Some((index, error)) = batch.failures.pop_front() {
                        return Some(BatchEvent::Completed(index, Err(error)));
                    }
                }
            }
        }
        if batch.peers.is_empty() {
            return None;
        }
        // Poll all live peers before waiting so a slow peer does not delay a ready one.
        if peers > 1 {
            std::thread::sleep(Duration::from_millis(1));
        }
        Some(BatchEvent::Waiting)
    }

    fn tool_progress(server: &str, tool: &str, params: &Value) -> Value {
        let text = params["message"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| {
                let mut text = format!("Progress {}", params["progress"]);
                if params.has_key("total") {
                    text.push_str(&format!("/{}", params["total"]));
                }
                text
            });
        object! {content:[{"type":"text",text:text.as_str()}],details:{server:server,tool:tool}}
    }

    pub fn validate_arguments(&self, name: &str, arguments: Value) -> Result<Value, Error> {
        let tool = self.tools.get(name).ok_or("Unknown MCP tool")?;
        let schema = &tool.definition["function"]["parameters"];
        if matches!(tool.target, Target::Resource(_)) {
            return crate::tool_arguments::validate(name, arguments, schema);
        }
        let validator = tool
            .validator
            .get_or_init(|| super::arguments::Schema::new(schema));
        validator
            .as_ref()
            .map_err(|e| format!("Invalid input schema for {name}: {e}"))?
            .validate(name, arguments)
    }

    pub fn call(
        &mut self,
        name: &str,
        arguments: Value,
        cancel: &Cancellation,
        mut update: impl FnMut(Value) -> Result<(), Error>,
    ) -> Result<Value, Error> {
        let arguments = self.validate_arguments(name, arguments)?;
        let target = match &self.tools[name].target {
            Target::Server { server, original } => Target::Server {
                server: server.clone(),
                original: original.clone(),
            },
            Target::Resource(tool) => Target::Resource(*tool),
        };
        match &target {
            Target::Resource(_) => {
                // Read-only: Pi retries once after a transient HTTP error.
                let mut retried = false;
                loop {
                    let mut batch = ServerBatch::default();
                    self.enqueue_tool_call(&mut batch, 0, name, arguments.clone(), None)?;
                    let mut outcome = None;
                    while let Some(event) = self.next_server_batch_event(
                        &mut batch,
                        cancel,
                        Duration::from_millis(5),
                    ) {
                        if let BatchEvent::Completed(_, result) = event {
                            outcome = Some(result.map_err(Error::from));
                            break;
                        }
                    }
                    match outcome {
                        Some(Err(error))
                            if !retried && is_transient_http_error(&error.to_string()) =>
                        {
                            retried = true;
                            std::thread::sleep(Duration::from_millis(250));
                        }
                        Some(result) => return result,
                        None => return Err("MCP resource call did not complete".into()),
                    }
                }
            }
            Target::Server { server, original } => {
                let (server, original) = (server.clone(), original.clone());
                self.ensure_connection(&server).map_err(Error::from)?;
                let outcome = {
                    let connection = self
                        .connections
                        .iter_mut()
                        .find(|c| c.server.name == server)
                        .ok_or("Missing MCP connection")?;
                    let mut progress =
                        |params: &Value| update(Self::tool_progress(&server, &original, params));
                    let result = connection.client.request_with_progress(
                        "tools/call",
                        object! {name:original.as_str(),arguments:arguments},
                        Some(cancel),
                        Some(&mut progress),
                    );
                    let closed = connection.client.is_closed();
                    let resources = connection.resources;
                    result
                        .map(|value| (value, resources))
                        .map_err(|error| (error, closed))
                };
                match outcome {
                    Ok((result, resources)) => {
                        super::result::convert(&server, &original, result, resources)
                    }
                    Err((error, closed)) => {
                        if error.is::<super::http::AuthRequired>()
                            || error.to_string() == AUTH_ERROR_TEXT
                        {
                            let configured = self
                                .status_entries
                                .iter()
                                .find(|entry| entry.server.name == server)
                                .map(|entry| entry.server.clone());
                            self.note_auth_failure(&server);
                            return Err(match &configured {
                                Some(configured) => Self::sign_in_message(configured).into(),
                                None => error,
                            });
                        }
                        if closed {
                            self.note_disconnected(&server);
                        }
                        Err(error)
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enabling_codemode_only_preserves_discovery_and_model_only_tools() {
        let mut registry = Registry::default();
        registry.extension_servers = Some(ExtensionServers {
            auto_script: true,
            auto_search: true,
            only_mode: true,
            ..Default::default()
        });
        let server = list::Server::registered(&object! {
            name:"fixture", config:{command:"fixture", exposure:"codemode", toolExposure:{lookup:"deferred"}}
        }).unwrap();
        let mut definitions = json::array![
            object! {function:{name:"read"}},
            object! {function:{name:"extension_model_tool"}}
        ];
        for _ in 0..2 {
            registry.activate_discovery(std::iter::once(&server), &mut definitions, &|name| {
                name == "extension_model_tool"
            });
        }
        assert!(registry.scripts_only);
        let names: Vec<_> = definitions
            .members()
            .map(|definition| definition["function"]["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["extension_model_tool", "codemode", "tool_search"]);
    }

    #[test]
    fn search_requires_query_and_positive_integer_limit() {
        let registry = Registry::default();
        for (args, expected) in [
            (object! {query:"   "}, "query must not be empty"),
            (
                object! {query:"file",limit:0},
                "limit must be a positive integer",
            ),
            (
                object! {query:"file",limit:1.5},
                "limit must be a positive integer",
            ),
        ] {
            assert_eq!(registry.search(args).unwrap_err().to_string(), expected);
        }
        let result = registry.search(object! {query:"file"}).unwrap();
        assert_eq!(result["content"][0]["text"], "No matching tools found.");
        assert_eq!(result["details"]["loaded"], Value::new_array());
    }

    fn lifecycle_state(test: &str) -> std::path::PathBuf {
        let state = std::env::temp_dir().join(format!(
            "typo-mcp-lifecycle-{test}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&state);
        std::fs::create_dir_all(&state).unwrap();
        state
    }

    fn lifecycle_registry(
        state: &std::path::Path,
        extra_env: &[(&str, &str)],
    ) -> (Registry, Value) {
        let script = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/mcp_lifecycle.py"
        );
        let mut env = object! {MCP_STATE:state.to_string_lossy().into_owned()};
        for (key, value) in extra_env {
            env[*key] = (*value).into();
        }
        let server = list::Server::registered(&object! {
            name:"life", config:{command:"python3",args:[script],env:env,timeout:5,exposure:"direct"}
        })
        .unwrap();
        let mut registry = test_registry(&state);
        registry.status_entries.push(ServerStatus {
            order: 0,
            exposure: "direct".into(),
            disabled: false,
            failure: None,
            oauth_url: oauth_url(&server.config),
            server: server.clone(),
        });
        let (client, caps, tools) = Client::connect("life", &server.config, None, state).unwrap();
        let entries = registry
            .entries(&server, &client.instructions, tools)
            .unwrap();
        let mut definitions = Value::new_array();
        registry.insert(entries, &mut definitions);
        let resources = caps.has_key("resources");
        registry.insert_connection(Connection {
            config_order: 0,
            server,
            client,
            resources,
        });
        registry.register_resources(&mut definitions);
        (registry, definitions)
    }

    fn handshake_count(state: &std::path::Path) -> usize {
        std::fs::read_to_string(state.join("inits"))
            .map(|text| text.lines().count())
            .unwrap_or(0)
    }


    fn background_server(
        state: &std::path::Path,
        name: &str,
        exposure: &str,
        gate: &std::path::Path,
        extra_env: &[(&str, &str)],
    ) -> list::Server {
        let script = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/mcp_lifecycle.py"
        );
        let mut env = object! {MCP_STATE:state.to_string_lossy().into_owned(),
            MCP_GATE:gate.to_string_lossy().into_owned()};
        for (key, value) in extra_env {
            env[*key] = (*value).into();
        }
        list::Server::registered(&object! {
            name:name,
            config:{command:"python3",args:[script],timeout:5,exposure:exposure,env:env}
        })
        .unwrap()
    }

    fn release(gate: &std::path::Path) {
        std::fs::write(gate, "release").unwrap();
    }

    fn test_registry(cwd: &std::path::Path) -> Registry {
        let mut registry = Registry::default();
        registry.cwd = cwd.to_path_buf();
        registry.codemode = true;
        registry
    }

    #[test]
    fn background_codemode_waits_only_for_the_server_its_script_names() {
        let state = lifecycle_state("background-script");
        let docs_state = state.join("docs");
        let other_state = state.join("other");
        std::fs::create_dir_all(&docs_state).unwrap();
        std::fs::create_dir_all(&other_state).unwrap();
        let docs_gate = state.join("docs-gate");
        let other_gate = state.join("other-gate");
        std::fs::write(&docs_gate, "hold").unwrap();
        std::fs::write(&other_gate, "hold").unwrap();
        let docs = background_server(&docs_state, "docs", "codemode", &docs_gate, &[]);
        let other = background_server(&other_state, "other", "codemode", &other_gate, &[]);
        let mut registry = test_registry(&state);
        let mut definitions = Value::new_array();
        let mut errors = Vec::new();
        registry.connect_servers(
            vec![(0, docs), (1, other)],
            &mut definitions,
            &mut errors,
            true,
        );
        let cancel = Cancellation::default();
        let began = Instant::now();
        assert!(registry
            .refresh(&definitions, &cancel, None, |_| false)
            .is_none());
        assert!(began.elapsed() < Duration::from_secs(2));
        assert!(registry.pending.iter().any(|p| p.server.name == "other"));
        release(&docs_gate);
        registry.wait_for_script(
            &definitions,
            "await tools.mcp__docs__probe({label:'docs'})",
            &cancel,
        );
        assert!(registry.tools.contains_key("mcp__docs__probe"));
        assert!(!registry.tools.contains_key("mcp__other__probe"));
        assert!(registry.pending.iter().any(|p| p.server.name == "other"));
        #[cfg(unix)]
        {
            let deadline = Instant::now() + Duration::from_secs(2);
            while !std::fs::read_to_string(other_state.join("pid"))
                .is_ok_and(|pid| !pid.trim().is_empty())
                && Instant::now() < deadline
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            let pid = std::fs::read_to_string(other_state.join("pid"))
                .unwrap()
                .trim()
                .parse::<i32>()
                .unwrap();
            let pid = rustix::process::Pid::from_raw(pid).unwrap();
            drop(registry);
            let deadline = Instant::now() + Duration::from_secs(2);
            while rustix::process::test_kill_process(pid).is_ok() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(
                rustix::process::test_kill_process(pid).is_err(),
                "shutdown must cancel a held handshake and close its child"
            );
        }
        #[cfg(not(unix))]
        drop(registry);
        let _ = std::fs::remove_dir_all(&state);
    }


    #[test]
    fn background_connection_failure_is_recorded_without_blocking_others() {
        let state = lifecycle_state("background-failure");
        let failed_state = state.join("failed");
        let ready_state = state.join("ready");
        std::fs::create_dir_all(&failed_state).unwrap();
        std::fs::create_dir_all(&ready_state).unwrap();
        let failed_gate = state.join("failed-gate");
        let ready_gate = state.join("ready-gate");
        std::fs::write(&failed_gate, "release").unwrap();
        std::fs::write(&ready_gate, "hold").unwrap();
        let failed = background_server(
            &failed_state,
            "failed",
            "codemode",
            &failed_gate,
            &[("MCP_FAIL_INIT", "1")],
        );
        let ready = background_server(&ready_state, "ready", "codemode", &ready_gate, &[]);
        let mut registry = test_registry(&state);
        let mut definitions = Value::new_array();
        let mut errors = Vec::new();
        registry.connect_servers(
            vec![(0, failed), (1, ready)],
            &mut definitions,
            &mut errors,
            true,
        );
        let cancel = Cancellation::default();
        registry.refresh(&definitions, &cancel, None, |_| false);
        registry.wait_for_script(&definitions, "mcp__failed", &cancel);
        let failed_status = registry
            .status_entries
            .iter()
            .find(|status| status.server.name == "failed")
            .expect("failed server status");
        assert!(failed_status.failure.is_some());
        assert!(registry.pending.iter().any(|p| p.server.name == "ready"));
        release(&ready_gate);
        registry.wait_for_script(
            &definitions,
            "await tools.mcp__ready__probe({label:'ready'})",
            &cancel,
        );
        assert!(registry.tools.contains_key("mcp__ready__probe"));
        drop(registry);
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn startup_waits_for_direct_but_not_codemode_servers() {
        let state = lifecycle_state("background-mixed");
        let direct_state = state.join("direct");
        let script_state = state.join("script");
        std::fs::create_dir_all(&direct_state).unwrap();
        std::fs::create_dir_all(&script_state).unwrap();
        let direct_gate = state.join("direct-gate");
        let script_gate = state.join("script-gate");
        std::fs::write(&direct_gate, "hold").unwrap();
        std::fs::write(&script_gate, "hold").unwrap();
        let direct = background_server(&direct_state, "direct", "direct", &direct_gate, &[]);
        let script = background_server(&script_state, "script", "codemode", &script_gate, &[]);
        let mut registry = test_registry(&state);
        let mut definitions = Value::new_array();
        let mut errors = Vec::new();
        registry.connect_servers(
            vec![(0, direct), (1, script)],
            &mut definitions,
            &mut errors,
            true,
        );
        release(&direct_gate);
        let cancel = Cancellation::default();
        let next = registry
            .refresh(&definitions, &cancel, None, |_| false)
            .expect("direct server tools are declared after startup wait");
        let names: Vec<_> = next
            .members()
            .filter_map(|definition| definition["function"]["name"].as_str())
            .collect();
        assert!(names.contains(&"mcp__direct__probe"));
        assert!(!names.iter().any(|name| name.starts_with("mcp__script")));
        assert!(registry.pending.iter().any(|p| p.server.name == "script"));
        assert!(!registry.tools.contains_key("mcp__script__probe"));
        release(&script_gate);
        registry.wait_for_script(
            &definitions,
            "await tools.mcp__script__probe({label:'script'})",
            &cancel,
        );
        assert!(registry.tools.contains_key("mcp__script__probe"));
        drop(registry);
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn stdio_call_after_peer_exit_reconnects_with_a_fresh_handshake() {
        let state = lifecycle_state("sync-reconnect");
        let (mut registry, _definitions) =
            lifecycle_registry(&state, &[("MCP_EXIT_AFTER", "first")]);
        let cancel = Cancellation::default();
        let first = registry
            .call("mcp__life__probe", object! {label:"first"}, &cancel, |_| {
                Ok(())
            })
            .unwrap();
        assert_eq!(first["content"][0]["text"], "first");
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !registry.connections[0].client.peer_exited() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        let second = registry
            .call(
                "mcp__life__probe",
                object! {label:"second"},
                &cancel,
                |_| Ok(()),
            )
            .unwrap();
        assert_eq!(second["content"][0]["text"], "second");
        let third = registry
            .call("mcp__life__probe", object! {label:"third"}, &cancel, |_| {
                Ok(())
            })
            .unwrap();
        assert_eq!(third["content"][0]["text"], "third");
        assert_eq!(handshake_count(&state), 2);
        let resource = registry
            .call(
                "read_mcp_resource",
                object! {server:"life",uri:"docs://a"},
                &cancel,
                |_| Ok(()),
            )
            .unwrap();
        assert_eq!(
            resource["structuredContent"]["contents"][0]["text"],
            "doc body"
        );
        drop(registry);
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while !state.join("shutdown").exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            state.join("shutdown").exists(),
            "dropping the registry must close the stdio peer"
        );
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn stdio_batch_after_peer_exit_reconnects_for_the_next_batch() {
        let state = lifecycle_state("batch-reconnect");
        let (mut registry, _definitions) =
            lifecycle_registry(&state, &[("MCP_EXIT_AFTER", "first")]);
        let cancel = Cancellation::default();
        let mut batch = ServerBatch::default();
        for (index, label) in [(0, "first"), (1, "second")] {
            registry
                .enqueue_tool_call(
                    &mut batch,
                    index,
                    "mcp__life__probe",
                    object! {label:label},
                    None,
                )
                .unwrap();
        }
        let mut completed = Vec::new();
        while completed.len() < 2 {
            match registry.next_server_batch_event(
                &mut batch,
                &cancel,
                Duration::from_millis(5),
            ) {
                Some(BatchEvent::Completed(index, result)) => {
                    completed.push((index, result.map_err(|e| e.to_string())));
                }
                Some(_) => {}
                None => break,
            }
        }
        completed.sort_by_key(|(index, _)| *index);
        assert_eq!(
            completed[0].1.as_ref().unwrap()["content"][0]["text"],
            "first"
        );
        assert!(
            completed[1].1.as_ref().unwrap_err().contains("closed"),
            "{completed:?}"
        );
        let mut batch = ServerBatch::default();
        registry
            .enqueue_tool_call(
                &mut batch,
                0,
                "mcp__life__probe",
                object! {label:"third"},
                None,
            )
            .unwrap();
        let mut result = None;
        while result.is_none() {
            match registry.next_server_batch_event(
                &mut batch,
                &cancel,
                Duration::from_millis(5),
            ) {
                Some(BatchEvent::Completed(_, completed)) => result = Some(completed),
                Some(_) => {}
                None => break,
            }
        }
        assert_eq!(result.unwrap().unwrap()["content"][0]["text"], "third");
        assert_eq!(handshake_count(&state), 2);
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn stdio_discovery_failure_makes_one_handshake_attempt() {
        let state = lifecycle_state("discovery");
        let script = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/mcp_lifecycle.py"
        );
        let config = object! {command:"python3",args:[script],timeout:5,
        env:{MCP_STATE:state.to_string_lossy().into_owned(),MCP_FAIL_INIT:"1"}};
        assert!(
            Client::connect("life", &config, None, &state).is_err(),
            "a peer that exits during initialize must fail discovery"
        );
        assert_eq!(handshake_count(&state), 1);
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn transient_http_error_text_matches_pi_retry_bounds() {
        for (text, expected) in [
            ("MCP HTTP request failed with status 408", true),
            ("MCP HTTP request failed with status 429: slow down", true),
            ("MCP HTTP request failed with status 500", true),
            ("MCP HTTP request failed with status 503: unavailable", true),
            ("MCP HTTP request failed with status 501", false),
            ("MCP HTTP request failed with status 403: forbidden", false),
            ("MCP HTTP request failed with status 404: gone", false),
            ("MCP session expired", false),
            ("MCP connection closed", false),
        ] {
            assert_eq!(is_transient_http_error(text), expected, "{text}");
        }
        assert_eq!(
            Registry::sign_in_message(
                &list::Server::registered(&object! {
                    name:"radius", config:{url:"https://example.invalid/mcp",auth:{provider:"radius"}}
                })
                .unwrap()
            ),
            "MCP server \"radius\" requires sign-in. Run /login radius to sign in."
        );
        assert_eq!(
            Registry::sign_in_message(
                &list::Server::registered(&object! {
                    name:"docs", config:{url:"https://example.invalid/mcp"}
                })
                .unwrap()
            ),
            "MCP server \"docs\" requires sign-in. Run /mcp to sign in."
        );
    }
}

#[cfg(test)]
mod extension_suite;
