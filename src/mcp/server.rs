//! General-purpose inbound stdio MCP server (`typo mcp serve`).
//!
//! Exposes Typo itself as a Model Context Protocol (MCP, JSON-RPC 2.0 over
//! stdio) server so external MCP clients (Claude Desktop, Cursor, Claude Code,
//! Codex, custom orchestrators) can invoke:
//! - Agentic turns (`typo_prompt`, with persistent sessions & verified `/goal` mode)
//! - First-class System-1 decision models (`typo_classify`)
//! - Session checklists (`typo_todo`), saved session inspection (`typo_sessions`),
//!   and model discovery (`typo_models`)
//! - Workspace coding tools (`read`, `grep`, `find`, `ls`, `write`, `edit`, `bash`),
//!   all strictly enforced by Typo's 3-layer `PermissionPolicy` + hard safety floor
//! - MCP Resources (`typo://sessions`, `typo://models`, `typo://permissions`, `typo://session/<id>`)
//! - MCP Prompts (`typo_goal` + discovered Typo prompt templates)
//!
//! Stdout carries newline-delimited JSON-RPC 2.0 MCP frames exclusively; all
//! diagnostics go to stderr.

use crate::{
    Args, Error,
    agent::Agent,
    catalog,
    decision,
    events::Events,
    permissions::{AskCause, ClassifierVerdict, PermissionMode, PermissionPolicy, PolicyVerdict},
    provider::Cancellation,
    resources::Resources,
    session::Session,
    tasks_loop::{GoalState, TodoList},
    tools,
};
use json::{JsonValue as Value, array, object};
use std::{
    collections::{HashMap, HashSet},
    io::{self, BufRead, BufReader, Write},
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

const SUPPORTED_VERSIONS: &[&str] = &[
    "2025-11-25",
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
];

/// How long queued calls may finish after stdin closes, so that piping requests
/// into the server still gets replies, before they are cancelled.
const EOF_GRACE: Duration = Duration::from_secs(2);

/// Requests accepted and not yet answered, keyed by their JSON-RPC id.
type InFlight = Arc<Mutex<HashMap<String, Cancellation>>>;

/// Every tool this server can offer, for `--tools`.
const TOOL_NAMES: &[&str] = &[
    "typo_prompt", "typo_classify", "typo_todo", "typo_sessions", "typo_models",
    "read", "grep", "find", "ls", "write", "edit", "bash",
];

const SERVE_HELP: &str = r#"Usage:
  typo mcp serve [options]

Expose Typo as a general-purpose Model Context Protocol (MCP) server over stdio
(newline-delimited JSON-RPC 2.0).

Options:
  --cwd <dir>               Workspace root directory (default: current directory)
  --provider <name>         Default LLM provider for `typo_prompt`
  --model <id>              Default LLM model for `typo_prompt`
  --thinking <level>        Default reasoning level (off|minimal|low|medium|high|xhigh|max)
  --permission-mode <mode>  Permission layer: unrestricted, ask, auto, or read-only
  --read-only               Shorthand for --permission-mode read-only (hides write/edit/bash)
  --subagents               Enable native Typo subagents inside `typo_prompt`
  --tools <list>            Comma-separated allowlist of MCP tools to expose
  --no-extensions           Disable JS/TS extensions for lower memory/startup
  --offline                 Skip background catalog network refreshes
  --approve                 Trust project-local .pi/ resources
  --no-approve              Do not trust project-local .pi/ resources"#;

#[derive(Clone)]
pub(crate) struct ServeConfig {
    pub cwd: PathBuf,
    pub base_args: Args,
    pub permission_override: Option<PermissionMode>,
    pub exposed_allowlist: Option<HashSet<String>>,
}

impl ServeConfig {
    pub fn parse(args: &[String]) -> Result<Option<Self>, Error> {
        if args.iter().any(|a| matches!(a.as_str(), "-h" | "--help")) {
            println!("{SERVE_HELP}");
            return Ok(None);
        }
        let mut cwd = std::env::current_dir()?;
        let mut base_args = Args::default();
        base_args.mode = Some("rpc".into());
        base_args.no_extensions = true;
        let mut permission_override: Option<PermissionMode> = None;
        let mut exposed_allowlist: Option<HashSet<String>> = None;

        let mut i = 0;
        while i < args.len() {
            match args[i].as_str() {
                "--cwd" => {
                    i += 1;
                    let raw = args.get(i).ok_or("--cwd requires a directory path")?;
                    let p = PathBuf::from(raw);
                    if !p.is_dir() {
                        return Err(format!("--cwd directory does not exist: {raw}").into());
                    }
                    cwd = p;
                }
                "--provider" => {
                    i += 1;
                    base_args.provider = Some(args.get(i).ok_or("--provider requires a value")?.clone());
                }
                "--model" => {
                    i += 1;
                    base_args.model = Some(args.get(i).ok_or("--model requires a value")?.clone());
                }
                "--thinking" => {
                    i += 1;
                    base_args.thinking = Some(args.get(i).ok_or("--thinking requires a value")?.clone());
                }
                "--permission-mode" => {
                    i += 1;
                    let raw = args.get(i).ok_or("--permission-mode requires unrestricted, ask, auto, or read-only")?;
                    permission_override = Some(
                        PermissionMode::parse(raw)
                            .ok_or_else(|| format!("Invalid --permission-mode `{raw}`"))?,
                    );
                }
                "--read-only" => {
                    permission_override = Some(PermissionMode::ReadOnly);
                }
                "--subagents" => {
                    base_args.subagents = true;
                    base_args.no_subagents = false;
                }
                "--tools" => {
                    i += 1;
                    let raw = args.get(i).ok_or("--tools requires a comma-separated list")?;
                    let set: HashSet<String> = raw
                        .split(',')
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty())
                        .collect();
                    let mut unknown: Vec<&str> =
                        set.iter().map(String::as_str).filter(|name| !TOOL_NAMES.contains(name)).collect();
                    if !unknown.is_empty() {
                        unknown.sort_unstable();
                        eprintln!("Warning: --tools names no tool: {}", unknown.join(", "));
                    }
                    exposed_allowlist = Some(set);
                }
                "--no-extensions" => base_args.no_extensions = true,
                "--extensions" => base_args.no_extensions = false,
                "--offline" => base_args.offline = true,
                "--no-session" => base_args.no_session = true,
                "--approve" | "-a" => base_args.project_trust_override = Some(true),
                "--no-approve" | "-na" => base_args.project_trust_override = Some(false),
                other => {
                    return Err(format!(
                        "Unknown option `{other}` for `typo mcp serve`. Run `typo mcp serve --help`."
                    )
                    .into());
                }
            }
            i += 1;
        }
        Ok(Some(Self {
            cwd,
            base_args,
            permission_override,
            exposed_allowlist,
        }))
    }
}

pub fn run(args: &[String]) -> Result<(), Error> {
    let Some(cfg) = ServeConfig::parse(args)? else {
        return Ok(());
    };
    let stdout: Box<dyn Write + Send> = Box::new(io::stdout());
    serve_stdio(cfg, BufReader::new(io::stdin()), stdout, true)
}

pub(crate) fn serve_stdio<R: BufRead + Send + 'static>(
    cfg: ServeConfig,
    reader: R,
    writer: Box<dyn Write + Send>,
    handle_signals: bool,
) -> Result<(), Error> {
    let in_flight = InFlight::default();
    let (queue, requests) = mpsc::channel();
    // Replies that cannot be delivered end the server, as a signal does.
    let (gone_in_flight, gone_queue) = (in_flight.clone(), queue.clone());
    let writer: Box<dyn Write + Send> = Box::new(crate::acp_server::ClientOutput(
        writer,
        Box::new(move || {
            for cancel in gone_in_flight.lock().unwrap().values() {
                cancel.abort();
            }
            let _ = gone_queue.send(None);
        }),
    ));
    let out = Arc::new(Mutex::new(writer));
    let mut state = McpServerState::new(cfg)?;
    let (reader_out, reader_in_flight) = (out.clone(), in_flight.clone());
    #[cfg(unix)]
    if handle_signals {
        stop_on_signals(in_flight.clone(), queue.clone())?;
    }
    #[cfg(not(unix))]
    let _ = handle_signals;
    // Tool calls block this thread, so stdin is read on its own: cancellations
    // and pings have to get through while a call runs.
    std::thread::Builder::new()
        .name("typo-mcp-stdin".into())
        .spawn(move || read_requests(reader, &reader_out, &reader_in_flight, queue))?;
    while let Ok(Some(request)) = requests.recv() {
        let (req, cancel): (Value, Cancellation) = request?;
        if cancel.aborted() {
            continue;
        }
        state.cancel = cancel.clone();
        let reply = state.handle_request(&req, &out);
        in_flight.lock().unwrap().remove(&req["id"].dump());
        // MCP: a cancelled request gets no response.
        if let Some(reply) = reply
            && !cancel.aborted()
        {
            let _ = write_frame(&out, &reply);
        }
    }
    state.shutdown();
    let signal = crate::terminal::process_signal();
    if signal != 0 {
        crate::background_shells::manager().stop_all_reporting();
        std::process::exit(128 + signal);
    }
    Ok(())
}

/// SIGINT, SIGTERM and SIGHUP cancel the running call, which stops its command, and end
/// the server. A second one exits at once.
#[cfg(unix)]
fn stop_on_signals(in_flight: InFlight, queue: mpsc::Sender<Queued>) -> Result<(), Error> {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    crate::stop_on_signals("typo-mcp-signals", &[SIGINT, SIGTERM, SIGHUP], move |signal| {
        let first = crate::terminal::set_process_signal(signal);
        if first {
            for cancel in in_flight.lock().unwrap().values() {
                cancel.abort();
            }
            let _ = queue.send(None);
            crate::acp_server::exit_if_client_stalls(signal);
        }
        first
    })?;
    Ok(())
}

/// A request for the serving thread, or `None` when there are no more.
type Queued = Option<Result<(Value, Cancellation), io::Error>>;

fn read_requests<R: BufRead>(
    mut reader: R,
    out: &Arc<Mutex<Box<dyn Write + Send>>>,
    in_flight: &InFlight,
    queue: mpsc::Sender<Queued>,
) {
    let mut line = String::new();
    loop {
        match crate::acp_server::read_line_lossy(&mut reader, &mut line) {
            Ok(false) => break,
            Ok(true) => {}
            Err(error) => {
                let _ = queue.send(Some(Err(error)));
                break;
            }
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(message) = json::parse(trimmed) else {
            let _ = write_frame(out, &jsonrpc_error(Value::Null, -32700, "Parse error"));
            continue;
        };
        // Protocol 2025-03-26 lets a client send several in an array. Each is answered by its id.
        let messages = match message {
            Value::Array(members) if !members.is_empty() => members,
            single => vec![single],
        };
        for req in messages {
            if !req.is_object() {
                let _ = write_frame(
                    out,
                    &jsonrpc_error(Value::Null, -32600, "Invalid Request: expected JSON object"),
                );
                continue;
            }
            if req["method"] == "notifications/cancelled" {
                let id = req["params"]["requestId"].dump();
                if let Some(cancel) = in_flight.lock().unwrap().get(&id) {
                    cancel.abort();
                }
                continue;
            }
            if req["method"] == "ping" && !req["id"].is_null() {
                let _ = write_frame(out, &jsonrpc_result(req["id"].clone(), object! {}));
                continue;
            }
            let cancel = Cancellation::default();
            if !req["id"].is_null() {
                in_flight
                    .lock()
                    .unwrap()
                    .insert(req["id"].dump(), cancel.clone());
            }
            if queue.send(Some(Ok((req, cancel)))).is_err() {
                return;
            }
        }
    }
    // The signal thread holds a sender too, so the end is said, not left to the last drop.
    let _ = queue.send(None);
    std::thread::sleep(EOF_GRACE);
    for cancel in in_flight.lock().unwrap().values() {
        cancel.abort();
    }
}

struct McpServerState {
    cfg: ServeConfig,
    resources: Resources,
    templates: crate::templates::Templates,
    policy: PermissionPolicy,
    shell: crate::shell::Settings,
    sessions: HashMap<String, Agent>,
    todos: TodoList,
    /// Cancels the request being handled.
    cancel: Cancellation,
}

/// `session_id`, or `sessionId` as results spell it.
fn requested_session(args: &Value) -> Result<Option<&str>, Error> {
    let value = if args["session_id"].is_null() { &args["sessionId"] } else { &args["session_id"] };
    if value.is_null() {
        return Ok(None);
    }
    let id = value.as_str().ok_or("`session_id` must be a string")?.trim();
    Ok(Some(id).filter(|id| !id.is_empty()))
}

fn no_session(id: &str) -> String {
    format!("No saved session has the id `{id}`. Omit `session_id` to start a new conversation.")
}

impl McpServerState {
    fn new(cfg: ServeConfig) -> Result<Self, Error> {
        let resources = Resources::for_session(&cfg.cwd, &cfg.base_args)?;
        let templates = crate::templates::Templates::load(
            &resources,
            cfg.base_args.no_prompt_templates,
            &cfg.base_args.prompt_template,
        );
        let agent_dir = crate::resources::agent_dir().unwrap_or_default();
        let mut policy = PermissionPolicy::load(
            &agent_dir,
            &cfg.cwd,
            resources.trusted,
            resources.setting("permissionMode").as_str(),
            resources.setting("permissionClassifierModel").as_str(),
            resources.setting("permissionClassifierThreshold").as_f64(),
        );
        if let Some(m) = cfg.permission_override {
            policy.mode = m;
        } else if let Some(said) = policy.ask_if_settings_unreadable(&agent_dir, &cfg.cwd, resources.trusted) {
            eprintln!("{said}");
        }
        for problem in policy.broken.iter().chain(&policy.warnings) {
            eprintln!("Warning: {problem}");
        }
        let mut shell = crate::shell::Settings::load(&resources);
        shell.cwd = cfg.cwd.clone();
        shell.deny = policy.deny.clone();
        shell.ask = policy.ask_in_force();
        Ok(Self {
            cfg,
            resources,
            templates,
            policy,
            shell,
            sessions: HashMap::new(),
            todos: TodoList::default(),
            cancel: Cancellation::default(),
        })
    }

    fn shutdown(&mut self) {
        for (_, mut agent) in self.sessions.drain() {
            agent.subagents.abort_all();
            agent.shutdown_mcp();
        }
    }

    fn is_tool_exposed(&self, name: &str) -> bool {
        if self.policy.mode == PermissionMode::ReadOnly
            && matches!(name, "write" | "edit" | "bash")
        {
            return false;
        }
        match &self.cfg.exposed_allowlist {
            Some(allow) => allow.contains(name),
            None => true,
        }
    }

    fn handle_request(
        &mut self,
        req: &Value,
        out: &Arc<Mutex<Box<dyn Write + Send>>>,
    ) -> Option<Value> {
        if !req.has_key("method")
            && (req.has_key("result") || req.has_key("error"))
            && !req["id"].is_null()
        {
            // Incoming response to a server notification/request; ignore cleanly.
            return None;
        }
        let Some(method) = req["method"].as_str() else {
            return Some(jsonrpc_error(req["id"].clone(), -32600, "Invalid Request: missing method"));
        };
        let id = req["id"].clone();
        let is_notification = id.is_null();

        if method.starts_with("notifications/") {
            return None;
        }

        let response = match method {
            "initialize" => {
                let requested = req["params"]["protocolVersion"].as_str().unwrap_or("");
                let negotiated = if SUPPORTED_VERSIONS.contains(&requested) {
                    requested
                } else {
                    SUPPORTED_VERSIONS[0]
                };
                jsonrpc_result(
                    id,
                    object! {
                        protocolVersion: negotiated,
                        capabilities: {
                            tools: { listChanged: false },
                            resources: { subscribe: false, listChanged: false },
                            prompts: { listChanged: false },
                            logging: {},
                            completions: {},
                        },
                        serverInfo: {
                            name: "typo",
                            version: env!("CARGO_PKG_VERSION"),
                        },
                        instructions: "Typo coding-agent MCP server. Use `typo_prompt` for multi-turn agentic coding/research tasks, `typo_classify` for fast System-1 decision classification, `typo_todo` for task checklists, and `read`/`grep`/`find`/`ls`/`write`/`edit`/`bash` for direct workspace operations (governed by Typo's 3-layer permission policy)."
                    },
                )
            }
            "ping" => jsonrpc_result(id, object! {}),
            "logging/setLevel" => {
                let level = req["params"]["level"].as_str().unwrap_or("");
                if matches!(
                    level,
                    "debug" | "info" | "notice" | "warning" | "error" | "critical" | "alert" | "emergency"
                ) {
                    jsonrpc_result(id, object! {})
                } else {
                    jsonrpc_error(id, -32602, &format!("Invalid logging level `{level}`"))
                }
            }
            "tools/list" => jsonrpc_result(id, object! { tools: self.tool_definitions() }),
            "tools/call" => {
                let name = req["params"]["name"].as_str().unwrap_or("");
                let args = if req["params"]["arguments"].is_object() {
                    &req["params"]["arguments"]
                } else {
                    &Value::Null
                };
                let progress_token = req["params"]["_meta"]["progressToken"].clone();
                if !self.is_tool_exposed(name) {
                    jsonrpc_result(
                        id,
                        tool_err(&format!(
                            "Tool `{name}` is not enabled on this Typo MCP server (permission mode: {}).",
                            self.policy.mode.as_str()
                        )),
                    )
                } else {
                    let result = self.call_tool(name, args, &progress_token, out);
                    jsonrpc_result(id, result)
                }
            }
            "resources/list" => jsonrpc_result(id, object! { resources: self.list_resources() }),
            "resources/templates/list" => jsonrpc_result(
                id,
                object! {
                    resourceTemplates: [
                        {
                            uriTemplate: "typo://session/{session_id}",
                            name: "Typo Session Transcript",
                            description: "Projected Pi v3 messages for a specific Typo session ID.",
                            mimeType: "application/json"
                        }
                    ]
                },
            ),
            "resources/read" => {
                let uri = req["params"]["uri"].as_str().unwrap_or("");
                match self.read_resource(uri) {
                    Ok(contents) => jsonrpc_result(id, object! { contents: contents }),
                    Err(e) => jsonrpc_error(id, -32602, &e.to_string()),
                }
            }
            "prompts/list" => jsonrpc_result(id, object! { prompts: self.list_prompts() }),
            "prompts/get" => {
                let name = req["params"]["name"].as_str().unwrap_or("");
                let args = &req["params"]["arguments"];
                match self.get_prompt(name, args) {
                    Ok(payload) => jsonrpc_result(id, payload),
                    Err(e) => jsonrpc_error(id, -32602, &e.to_string()),
                }
            }
            "completion/complete" => {
                let prefix = req["params"]["argument"]["value"].as_str().unwrap_or("");
                let mut values = array![];
                if req["params"]["ref"]["type"] == "ref/resource" {
                    for sid in self.sessions.keys() {
                        if sid.starts_with(prefix) {
                            let _ = values.push(sid.as_str());
                        }
                    }
                    if let Ok(saved) = crate::session_list::scan(&self.cfg.base_args, false) {
                        for item in saved {
                            if item.id.starts_with(prefix)
                                && !self.sessions.contains_key(&item.id)
                            {
                                let _ = values.push(item.id.as_str());
                            }
                        }
                    }
                }
                let total = values.len();
                jsonrpc_result(
                    id,
                    object! {
                        completion: {
                            values: values,
                            total: total,
                            hasMore: false
                        }
                    },
                )
            }
            other => {
                if is_notification {
                    return None;
                }
                jsonrpc_error(id, -32601, &format!("Method not found: {other}"))
            }
        };
        if is_notification {
            None
        } else {
            Some(response)
        }
    }

    fn tool_definitions(&self) -> Value {
        let mut all = vec![
            object! {
                name: "typo_prompt",
                description: "Run an autonomous Typo coding-agent turn in the configured workspace. Supports persistent multi-turn conversations via `session_id`, model overrides, read-only mode, and verified goal-completion loops (`goal_max_continuations`).",
                inputSchema: {
                    "type": "object",
                    properties: {
                        prompt: { "type": "string", description: "Instruction or question for Typo." },
                        session_id: { "type": "string", description: "Optional ID of a conversation to continue: the `sessionId` of an earlier result. Omit to start a new one." },
                        sessionId: { "type": "string", description: "Same as `session_id`." },
                        model: { "type": "string", description: "Optional model override (`provider/id` or model id)." },
                        thinking: { "type": "string", description: "Optional reasoning level (`off`, `low`, `medium`, `high`, `xhigh`, `max`)." },
                        read_only: { "type": "boolean", description: "Restrict this turn to read-only tools." },
                        goal_max_continuations: { "type": "integer", description: "Optional verified `/goal` continuation cap (1..=20)." }
                    },
                    required: ["prompt"]
                }
            },
            object! {
                name: "typo_classify",
                description: "Run Typo's first-class System-1 decision/classifier model (`typesafe/jev-latest`, Cloudflare System One, or local `llama-cpp`) on a single `state` object or a parallel batch of `items`.",
                inputSchema: {
                    "type": "object",
                    properties: {
                        model: { "type": "string", description: "Optional classifier `provider/id`." },
                        state: { "type": "object", description: "Single JSON state object to classify." },
                        items: { "type": "array", description: "Batch of items (objects or strings) to classify in parallel.", items: {} },
                        questions: { "type": "object", description: "Map of question_id -> { type: \"bool\"|\"choice\"|\"score\", instructions: \"...\", criteria?: ... }." },
                        concurrency: { "type": "integer", description: "Parallel worker count (1..=16, default 4)." },
                        timeout_ms: { "type": "integer", description: "Optional per-item timeout in milliseconds." }
                    },
                    required: ["questions"]
                }
            },
            object! {
                name: "typo_todo",
                description: "Manage a task checklist (`list`, `set`, `add`, `update`, `toggle`, `remove`, `clear`), or the checklist of the conversation `session_id`, which its agent reads with its `todo` tool.",
                inputSchema: {
                    "type": "object",
                    properties: {
                        action: { "type": "string", "enum": ["list", "set", "add", "update", "toggle", "remove", "clear"] },
                        session_id: { "type": "string", description: "Optional: the `sessionId` of a conversation, to use its checklist." },
                        items: { "type": "array", items: { "type": "object" } },
                        id: { "type": ["string", "integer"] },
                        text: { "type": "string", description: "Alias for title." },
                        title: { "type": "string" },
                        status: { "type": "string", "enum": ["pending", "in_progress", "done", "blocked"] },
                        note: { "type": "string" },
                        verified: { "type": "boolean" }
                    },
                    required: ["action"]
                }
            },
            object! {
                name: "typo_sessions",
                description: "List saved Pi v3 sessions for this workspace or read the projected messages of a specific session.",
                inputSchema: {
                    "type": "object",
                    properties: {
                        action: { "type": "string", "enum": ["list", "read"], description: "Operation (default: list)." },
                        session_id: { "type": "string", description: "Session ID or path (required for `read`)." },
                        all_workspaces: { "type": "boolean", description: "Include sessions from all directories when listing." }
                    }
                }
            },
            object! {
                name: "typo_models",
                description: "List available authenticated LLM and System-1 classifier models configured in Typo.",
                inputSchema: {
                    "type": "object",
                    properties: {
                        kind: { "type": "string", "enum": ["all", "chat", "classifier"], description: "Model category filter (default: all)." }
                    }
                }
            },
        ];

        // Append Typo's native workspace coding tools directly as MCP tools
        for def in tools::definitions(&["read", "grep", "find", "ls", "write", "edit", "bash"]).members() {
            let func = &def["function"];
            if let Some(name) = func["name"].as_str() {
                let mut schema = func["parameters"].clone();
                // No tool here reads or stops a background job, so none can be started.
                if name == "bash" {
                    schema["properties"].remove("background");
                    schema["properties"].remove("label");
                }
                all.push(object! {
                    name: name,
                    description: func["description"].as_str().unwrap_or(""),
                    inputSchema: schema,
                });
            }
        }

        let mut filtered = array![];
        for tool in all {
            if let Some(name) = tool["name"].as_str()
                && self.is_tool_exposed(name)
            {
                let _ = filtered.push(tool);
            }
        }
        filtered
    }

    fn check_direct_tool_permission(&self, tool_name: &str, args: &Value) -> Result<(), String> {
        match self.policy.evaluate_static(tool_name, args) {
            PolicyVerdict::Allow { .. } => Ok(()),
            PolicyVerdict::Deny { reason } => Err(reason),
            PolicyVerdict::Ask { reason, cause } => Err(unanswerable(tool_name, &reason, cause)),
            PolicyVerdict::NeedsClassifier => {
                let default_cls = self
                    .resources
                    .setting("defaultClassifierModel")
                    .as_str();
                match crate::permissions::classify_tool_call(
                    &self.policy,
                    default_cls,
                    tool_name,
                    args,
                    &self.cfg.cwd,
                    Some("MCP client tool call"),
                    &self.resources.providers(),
                    &self.cancel,
                ) {
                    ClassifierVerdict::AutoApprove { .. } => Ok(()),
                    ClassifierVerdict::EscalateToAsk { reason } => Err(unanswerable(tool_name, &reason, AskCause::Mode)),
                }
            }
        }
    }

    fn call_tool(
        &mut self,
        name: &str,
        args: &Value,
        progress_token: &Value,
        out: &Arc<Mutex<Box<dyn Write + Send>>>,
    ) -> Value {
        match name {
            "typo_prompt" => self.tool_typo_prompt(args, progress_token, out),
            "typo_classify" => self.tool_typo_classify(args),
            "typo_todo" => self.tool_typo_todo(args),
            "typo_sessions" => self.tool_typo_sessions(args),
            "typo_models" => self.tool_typo_models(args),
            "read" | "grep" | "find" | "ls" | "write" | "edit" | "bash" => {
                if let Err(reason) = self.check_direct_tool_permission(name, args) {
                    return tool_err(&reason);
                }
                if name == "bash" && args["background"] == true {
                    return tool_err("`typo mcp serve` cannot run background commands: nothing here can read or stop them. Run the command without `background`.");
                }
                let model = Value::new_object();
                match tools::execute(name, args.clone(), &self.cancel, &model, false, &self.shell) {
                    Ok(res) => {
                        let is_err = res["isError"] == true;
                        let mut text_parts = Vec::new();
                        for block in res["content"].members() {
                            if block["type"] == "text"
                                && let Some(t) = block["text"].as_str()
                            {
                                text_parts.push(t);
                            }
                        }
                        let text = text_parts.join("\n");
                        if is_err {
                            tool_err(&text)
                        } else {
                            tool_ok(&text, res["details"].clone())
                        }
                    }
                    Err(e) => tool_err(&e.to_string()),
                }
            }
            other => tool_err(&format!("Unknown MCP tool `{other}`")),
        }
    }

    /// The error for a prompt that was not sent. A conversation opened only for it is closed again.
    fn refuse_prompt(&mut self, sid: &str, opened_now: bool, error: &str) -> Value {
        if opened_now {
            self.sessions.remove(sid);
        }
        tool_err(error)
    }

    fn tool_typo_prompt(
        &mut self,
        args: &Value,
        progress_token: &Value,
        out: &Arc<Mutex<Box<dyn Write + Send>>>,
    ) -> Value {
        let Some(prompt) = args["prompt"].as_str().map(str::trim).filter(|s| !s.is_empty()) else {
            return tool_err("typo_prompt requires a non-empty `prompt` string");
        };
        let requested_sid = match requested_session(args) {
            Ok(id) => id,
            Err(e) => return tool_err(&e.to_string()),
        };
        let thinking = args["thinking"].as_str().map(str::trim).filter(|s| !s.is_empty());
        // `set_thinking` clamps to the model, which would hide a misspelt level.
        if let Some(level) = thinking
            && !crate::thinking::LEVELS.contains(&level)
        {
            return tool_err(&format!("Unknown thinking level `{level}`"));
        }

        let open_before = self.sessions.len();
        let sid = if let Some(existing_id) = requested_sid {
            if let Err(e) = Session::check_id(existing_id) {
                return tool_err(&e.to_string());
            }
            if !self.sessions.contains_key(existing_id) {
                match self.open_or_create_agent(Some(existing_id)) {
                    Ok((actual_id, agent)) => {
                        self.sessions.insert(actual_id.clone(), agent);
                        actual_id
                    }
                    Err(e) => return tool_err(&format!("Failed to initialize Typo session: {e}")),
                }
            } else {
                existing_id.to_owned()
            }
        } else {
            match self.open_or_create_agent(None) {
                Ok((actual_id, agent)) => {
                    self.sessions.insert(actual_id.clone(), agent);
                    actual_id
                }
                Err(e) => return tool_err(&format!("Failed to initialize Typo session: {e}")),
            }
        };

        let opened_now = self.sessions.len() > open_before;
        let agent = self.sessions.get_mut(&sid).unwrap();

        // Set on every call: `read_only` restricts this turn, not the session.
        agent.permissions.mode = if args["read_only"] == true {
            PermissionMode::ReadOnly
        } else {
            self.policy.mode
        };
        if let Some(model) = args["model"].as_str().map(str::trim).filter(|s| !s.is_empty())
            && let Err(e) = crate::acp_server::switch_session_model(agent, model, "mcp")
        {
            return self.refuse_prompt(&sid, opened_now, &e.to_string());
        }
        if let Some(level) = thinking
            && let Err(e) = agent.set_thinking(level)
        {
            return self.refuse_prompt(&sid, opened_now, &e.to_string());
        }

        let goal_cap = args["goal_max_continuations"].as_usize().filter(|n| *n > 0);
        // The goal wrapping would hide a terminal command from the check in `prompt`.
        if goal_cap.is_some()
            && let Some(name) = crate::editor_completion::builtin_in(prompt, &agent.commands())
        {
            let refusal = crate::editor_completion::terminal_only(name, false);
            return self.refuse_prompt(&sid, opened_now, &refusal);
        }

        let effective_prompt = if let Some(max_c) = goal_cap {
            let goal = GoalState::new(prompt.to_owned(), max_c.min(20));
            let initial = goal.initial_prompt();
            *agent.goal.lock().unwrap() = Some(goal);
            initial
        } else {
            prompt.to_owned()
        };

        let token_clone = progress_token.clone();
        let out_cb = out.clone();
        let progress_step = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let mut sink = Events::with_callback(move |ev| {
            if token_clone.is_null() {
                return;
            }
            if matches!(
                ev["type"].as_str(),
                Some("tool_execution_start" | "tool_execution_end" | "turn_end")
            ) {
                let step = progress_step.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                let msg = match ev["type"].as_str() {
                    Some("tool_execution_start") => {
                        format!("Running tool {}", ev["toolName"].as_str().unwrap_or("tool"))
                    }
                    Some("tool_execution_end") => {
                        format!("Completed tool {}", ev["toolName"].as_str().unwrap_or("tool"))
                    }
                    _ => "Turn completed".to_owned(),
                };
                let note = object! {
                    jsonrpc: "2.0",
                    method: "notifications/progress",
                    params: {
                        progressToken: token_clone.clone(),
                        progress: step,
                        message: msg.as_str(),
                    }
                };
                let _ = write_frame(&out_cb, &note);
            }
        });

        sink.cancel = self.cancel.clone();
        sink.from_client = true;

        let outcome = agent.prompt(effective_prompt, Vec::new(), &mut sink);
        if let Err(err) = outcome
            && !err.is::<crate::agent::AssistantFailure>()
        {
            return tool_err(&err.to_string());
        }

        let last = agent
            .session
            .as_ref()
            .and_then(|s| s.projected_messages().ok())
            .and_then(|msgs| msgs.into_iter().rev().find(|m| m["role"] == "assistant"))
            .unwrap_or(Value::Null);

        let stop_reason = last["stopReason"].as_str().unwrap_or("stop");
        if matches!(stop_reason, "error" | "aborted") {
            let err_msg = last["errorMessage"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or("Assistant request failed");
            return tool_err(err_msg);
        }

        let mut reply_text = String::new();
        for block in last["content"].members().filter(|b| b["type"] == "text") {
            if let Some(chunk) = block["text"].as_str() {
                reply_text.push_str(&crate::unicode::replace_lone(chunk));
            }
        }
        let structured = object! {
            sessionId: sid.as_str(),
            text: reply_text.as_str(),
            stopReason: stop_reason,
            durationMs: last["durationMs"].clone(),
            finishedAt: last["finishedAt"].clone(),
            usage: last["usage"].clone(),
        };
        tool_ok(&reply_text, structured)
    }

    fn open_or_create_agent(
        &self,
        requested_sid: Option<&str>,
    ) -> Result<(String, Agent), Error> {
        let mut args = self.cfg.base_args.clone();
        args.todo_tool = true;
        if let Some(sid) = requested_sid {
            args.session = Some(sid.to_owned());
        }
        let session = if args.no_session {
            // Nothing is saved, so only the conversations of this server can be continued.
            if let Some(sid) = requested_sid {
                return Err(no_session(sid).into());
            }
            Some(Session::memory(None)?)
        } else if let Some(sid) = requested_sid {
            let Some((path, _)) = Session::resolve_selector(&args, &self.cfg.cwd, sid)? else {
                return Err(no_session(sid).into());
            };
            Some(Session::load(path)?)
        } else {
            let dir = Session::directory(&args, &self.cfg.cwd.to_string_lossy())?;
            Some(Session::fresh(None, &self.cfg.cwd, Some(&dir), None)?)
        };

        let mut agent = Agent::load_in(&args, session, &self.cfg.cwd)?;
        let actual_id = agent
            .session
            .as_ref()
            .and_then(|s| s.header["id"].as_str())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("mcp-{}", crate::session::millis()));
        Ok((actual_id, agent))
    }

    fn tool_typo_classify(&self, args: &Value) -> Value {
        let providers = self.resources.providers();
        let default_cls = self.resources.setting("defaultClassifierModel").as_str();
        match decision::execute_tool(args, default_cls, &providers, &self.cancel) {
            Ok(res) => {
                let text = res["content"][0]["text"].as_str().unwrap_or("");
                if res["isError"] == true {
                    tool_err(text)
                } else {
                    tool_ok(text, res["details"].clone())
                }
            }
            Err(e) => tool_err(&e.to_string()),
        }
    }

    fn tool_typo_todo(&mut self, args: &Value) -> Value {
        let sid = match requested_session(args) {
            Ok(id) => id,
            Err(e) => return tool_err(&e.to_string()),
        };
        if let Some(sid) = sid {
            // A saved conversation that is not open yet, as `typo_prompt` would open it.
            if !self.sessions.contains_key(sid) {
                if let Err(e) = Session::check_id(sid) {
                    return tool_err(&e.to_string());
                }
                match self.open_or_create_agent(Some(sid)) {
                    Ok((_, agent)) => self.sessions.insert(sid.to_owned(), agent),
                    Err(e) => return tool_err(&e.to_string()),
                };
            }
            let agent = self.sessions.get_mut(sid).unwrap();
            let outcome = {
                let mut list = agent.todos.lock().unwrap();
                list.execute(args).map(|(s, m)| (s, m, list.to_json()))
            };
            return match outcome {
                Ok((summary, mutated, snapshot)) => {
                    if mutated && let Some(session) = agent.session.as_mut() {
                        let _ = session.append_custom(
                            crate::tasks_loop::TODO_CUSTOM_TYPE,
                            snapshot.clone(),
                        );
                    }
                    tool_ok(&summary, snapshot)
                }
                Err(e) => tool_err(&e.to_string()),
            };
        }
        match self.todos.execute(args) {
            Ok((summary, _)) => tool_ok(&summary, self.todos.to_json()),
            Err(e) => tool_err(&e.to_string()),
        }
    }

    fn tool_typo_sessions(&self, args: &Value) -> Value {
        let action = args["action"].as_str().unwrap_or("list");
        match action {
            "read" => {
                let Ok(Some(sid)) = requested_session(args) else {
                    return tool_err("typo_sessions(action=\"read\") requires `session_id`");
                };
                match self.read_session_messages(sid) {
                    Ok(payload) => tool_ok(&payload.dump(), payload),
                    Err(e) => tool_err(&e.to_string()),
                }
            }
            _ => {
                let all_ws = args["all_workspaces"] == true;
                let payload = self.sessions_index(all_ws);
                tool_ok(&payload.dump(), payload)
            }
        }
    }

    fn tool_typo_models(&self, args: &Value) -> Value {
        let kind = args["kind"].as_str().unwrap_or("all");
        let providers = self.resources.providers();
        let mut chat_arr = array![];
        let mut cls_arr = array![];
        if matches!(kind, "all" | "chat")
            && let Ok(models) = catalog::available(&providers)
        {
            for m in models {
                let _ = chat_arr.push(object! {
                    provider: m["provider"].clone(),
                    id: m["id"].clone(),
                    name: m["name"].clone(),
                    contextWindow: m["contextWindow"].clone(),
                    reasoning: m["reasoning"].clone(),
                });
            }
        }
        if matches!(kind, "all" | "classifier")
            && let Ok(classifiers) = decision::list_classifiers(false, &providers)
        {
            let authed: HashSet<String> = decision::list_classifiers(true, &providers)
                .unwrap_or_default()
                .into_iter()
                .map(|m| format!("{}/{}", m["provider"], m["id"]))
                .collect();
            for m in classifiers {
                let key = format!("{}/{}", m["provider"], m["id"]);
                let _ = cls_arr.push(object! {
                    provider: m["provider"].clone(),
                    id: m["id"].clone(),
                    api: m["api"].clone(),
                    available: authed.contains(&key),
                });
            }
        }
        let payload = object! {
            chat: chat_arr,
            classifiers: cls_arr,
        };
        tool_ok(&payload.dump(), payload)
    }

    fn sessions_index(&self, all_workspaces: bool) -> Value {
        let mut items = array![];
        let mut seen = HashSet::new();
        for (sid, agent) in &self.sessions {
            seen.insert(sid.clone());
            let name = agent
                .session
                .as_ref()
                .and_then(|s| s.name())
                .unwrap_or("");
            let _ = items.push(object! {
                id: sid.as_str(),
                cwd: self.cfg.cwd.to_string_lossy().as_ref(),
                name: name,
                active: true,
            });
        }
        if let Ok(saved) = crate::session_list::scan(&self.cfg.base_args, all_workspaces) {
            for s in saved {
                if seen.insert(s.id.clone()) {
                    let _ = items.push(object! {
                        id: s.id.as_str(),
                        cwd: s.cwd.as_str(),
                        name: s.name.as_str(),
                        firstMessage: s.first.as_str(),
                        path: s.path.to_string_lossy().as_ref(),
                        active: false,
                    });
                }
            }
        }
        object! { sessions: items }
    }

    fn read_session_messages(&self, sid: &str) -> Result<Value, Error> {
        if let Some(agent) = self.sessions.get(sid)
            && let Some(session) = &agent.session
        {
            let msgs = session.projected_messages()?;
            return Ok(object! { sessionId: sid, messages: msgs });
        }
        let path = if std::path::Path::new(sid).is_file() {
            PathBuf::from(sid)
        } else if let Some((p, _)) =
            Session::resolve_selector(&self.cfg.base_args, &self.cfg.cwd, sid)?
        {
            p
        } else {
            return Err(format!("Session `{sid}` not found").into());
        };
        // Reading must not initialise, repair or migrate the file.
        let session = Session::read_export(path)?;
        let msgs = session.projected_messages()?;
        Ok(object! {
            sessionId: session.header["id"].clone(),
            messages: msgs,
        })
    }

    fn list_resources(&self) -> Value {
        let mut out = array![
            object! {
                uri: "typo://sessions",
                name: "Workspace Sessions",
                description: "Index of live and saved Pi v3 sessions for the current workspace",
                mimeType: "application/json",
            },
            object! {
                uri: "typo://models",
                name: "Available Models",
                description: "Authenticated LLM and System-1 classifier models configured in Typo",
                mimeType: "application/json",
            },
            object! {
                uri: "typo://permissions",
                name: "Permissions Policy",
                description: "Effective 3-layer permissions mode and rule summary",
                mimeType: "text/plain",
            }
        ];
        for sid in self.sessions.keys() {
            let _ = out.push(object! {
                uri: format!("typo://session/{sid}"),
                name: format!("Session {sid}"),
                description: "Projected conversation transcript for this live Typo session",
                mimeType: "application/json",
            });
        }
        out
    }

    fn read_resource(&self, uri: &str) -> Result<Value, Error> {
        match uri {
            "typo://sessions" => {
                let text = self.sessions_index(false).dump();
                Ok(array![object! {
                    uri: uri,
                    mimeType: "application/json",
                    text: text.as_str(),
                }])
            }
            "typo://models" => {
                let text = self.tool_typo_models(&object! { kind: "all" })["structuredContent"].dump();
                Ok(array![object! {
                    uri: uri,
                    mimeType: "application/json",
                    text: text.as_str(),
                }])
            }
            "typo://permissions" => {
                let text = self.policy.format_summary(crate::permissions::classifier_connected(
                    &self.policy,
                    self.resources.setting("defaultClassifierModel").as_str(),
                    &self.resources.providers(),
                ));
                Ok(array![object! {
                    uri: uri,
                    mimeType: "text/plain",
                    text: text.as_str(),
                }])
            }
            other if other.starts_with("typo://session/") => {
                let sid = other.trim_start_matches("typo://session/");
                let text = self.read_session_messages(sid)?.dump();
                Ok(array![object! {
                    uri: uri,
                    mimeType: "application/json",
                    text: text.as_str(),
                }])
            }
            _ => Err(format!("Unknown Typo MCP resource URI: `{uri}`").into()),
        }
    }

    fn list_prompts(&self) -> Value {
        let mut prompts = array![object! {
            name: "typo_goal",
            description: "Run an autonomous, verified goal-completion loop with task tracking",
            arguments: [{
                name: "objective",
                description: "Concrete goal to achieve and verify",
                required: true,
            }]
        }];
        for cmd in &self.templates.commands {
            if let Some(name) = cmd["name"].as_str() {
                let desc = cmd["description"].as_str().unwrap_or("");
                let _ = prompts.push(object! {
                    name: name,
                    description: desc,
                    arguments: [{
                        name: "args",
                        description: "Optional template arguments",
                        required: false,
                    }]
                });
            }
        }
        prompts
    }

    fn get_prompt(&self, name: &str, args: &Value) -> Result<Value, Error> {
        if name == "typo_goal" {
            let obj = args["objective"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or("Prompt `typo_goal` requires an `objective` argument")?;
            let text = GoalState::new(obj.to_owned(), 8).initial_prompt();
            return Ok(object! {
                description: "Verified goal-completion workflow",
                messages: [{
                    role: "user",
                    content: { "type": "text", text: text.as_str() }
                }]
            });
        }
        if let Some(cmd) = self
            .templates
            .commands
            .iter()
            .find(|c| c["name"].as_str() == Some(name))
        {
            let arg_str = args["args"].as_str().unwrap_or("").trim();
            let raw = if arg_str.is_empty() {
                format!("/{name}")
            } else {
                format!("/{name} {arg_str}")
            };
            let rendered = self.templates.expand(raw);
            return Ok(object! {
                description: cmd["description"].as_str().unwrap_or(""),
                messages: [{
                    role: "user",
                    content: { "type": "text", text: rendered.as_str() }
                }]
            });
        }
        Err(format!("Unknown MCP prompt `{name}`").into())
    }
}

fn write_frame(out: &Arc<Mutex<Box<dyn Write + Send>>>, frame: &Value) -> io::Result<()> {
    let mut g = out.lock().unwrap();
    g.write_all(frame.dump().as_bytes())?;
    g.write_all(b"\n")?;
    g.flush()
}

/// A question no one can answer here, with how to allow the call.
fn unanswerable(tool_name: &str, reason: &str, cause: AskCause) -> String {
    // An `ask` rule comes before an `allow` rule, so adding one would not help.
    if cause == AskCause::KeyScript {
        return format!("Tool `{tool_name}` did not run: {}. Nobody can approve it here. An `allow` rule with this `command` in permissions.json allows it.", reason.trim_end_matches('.'));
    }
    let rules = if cause == AskCause::Rule { "change the `ask` rule that matched in" } else { "add a rule to" };
    format!("Tool `{tool_name}` did not run: {}. Nobody can approve it here. To allow it, start `typo mcp serve --permission-mode unrestricted` or {rules} permissions.json.", reason.trim_end_matches('.'))
}

fn jsonrpc_result(id: Value, result: Value) -> Value {
    object! { jsonrpc: "2.0", id: id, result: result }
}

fn jsonrpc_error(id: Value, code: i32, message: &str) -> Value {
    object! { jsonrpc: "2.0", id: id, error: { code: code, message: message } }
}

fn tool_ok(text: &str, structured: Value) -> Value {
    object! {
        content: [{ "type": "text", text: text }],
        structuredContent: structured,
        isError: false,
    }
}

fn tool_err(text: &str) -> Value {
    object! {
        content: [{ "type": "text", text: text }],
        isError: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct SharedBuf(Arc<Mutex<Vec<u8>>>);
    impl Write for SharedBuf {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_refusal_nobody_can_lift_says_how_to_allow_the_call() {
        let by_mode = unanswerable("bash", "Typo asks before commands.", AskCause::Mode);
        assert_eq!(by_mode, "Tool `bash` did not run: Typo asks before commands. Nobody can approve it here. To allow it, start `typo mcp serve --permission-mode unrestricted` or add a rule to permissions.json.");
        assert!(unanswerable("bash", "x", AskCause::Rule).contains("change the `ask` rule"));
    }

    #[test]
    fn typo_prompt_read_only_applies_to_that_call_only() {
        let dir = std::env::temp_dir().join(format!("typo-mcp-mode-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut base_args = Args::default();
        base_args.no_session = true;
        base_args.no_extensions = true;
        base_args.offline = true;
        let mut state = McpServerState::new(ServeConfig {
            cwd: dir.clone(),
            base_args,
            permission_override: Some(PermissionMode::Unrestricted),
            exposed_allowlist: None,
        })
        .unwrap();
        let (sid, mut agent) = state.open_or_create_agent(None).unwrap();
        // With no connection a turn fails before any request leaves the process.
        agent.connection = None;
        state.sessions.insert(sid.clone(), agent);
        let out: Arc<Mutex<Box<dyn Write + Send>>> =
            Arc::new(Mutex::new(Box::new(io::sink())));
        for (read_only, expected) in [
            (true, PermissionMode::ReadOnly),
            (false, PermissionMode::Unrestricted),
        ] {
            let call = object! { prompt: "hi", session_id: sid.as_str(), read_only: read_only };
            state.tool_typo_prompt(&call, &Value::Null, &out);
            assert_eq!(state.sessions[&sid].permissions.mode, expected);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_refused_typo_prompt_leaves_no_new_conversation() {
        let dir = std::env::temp_dir().join(format!("typo-mcp-refused-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut base_args = Args::default();
        base_args.no_session = true;
        base_args.no_extensions = true;
        base_args.offline = true;
        let mut state = McpServerState::new(ServeConfig {
            cwd: dir.clone(),
            base_args,
            permission_override: None,
            exposed_allowlist: None,
        })
        .unwrap();
        let out: Arc<Mutex<Box<dyn Write + Send>>> = Arc::new(Mutex::new(Box::new(io::sink())));
        let refused = [
            object! { prompt: "hi", model: "no/no" },
            object! { prompt: "hi", thinking: "banana" },
            object! { prompt: "/undo", goal_max_continuations: 2 },
        ];
        for call in &refused {
            assert_eq!(state.tool_typo_prompt(call, &Value::Null, &out)["isError"], true, "{call}");
            assert!(state.sessions.is_empty(), "{call}");
        }
        // A conversation that was open before stays.
        let (sid, agent) = state.open_or_create_agent(None).unwrap();
        state.sessions.insert(sid.clone(), agent);
        for call in refused {
            let mut call = call;
            call["session_id"] = sid.as_str().into();
            assert_eq!(state.tool_typo_prompt(&call, &Value::Null, &out)["isError"], true, "{call}");
            assert!(state.sessions.contains_key(&sid), "{call}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn typo_todo_with_a_session_id_is_the_list_that_session_reads() {
        let dir = std::env::temp_dir().join(format!("typo-mcp-todo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut base_args = Args::default();
        base_args.no_session = true;
        base_args.no_extensions = true;
        base_args.offline = true;
        let mut state = McpServerState::new(ServeConfig {
            cwd: dir.clone(),
            base_args,
            permission_override: None,
            exposed_allowlist: None,
        })
        .unwrap();
        let empty = state.tool_typo_todo(&object! { action: "list" }).dump();
        assert!(empty.contains("No todos yet") && !empty.contains("/todo"), "{empty}");
        let (sid, agent) = state.open_or_create_agent(None).unwrap();
        assert!(
            agent.active_parent_tool_names().iter().any(|n| n == "todo"),
            "the session's agent has no todo tool"
        );
        state.sessions.insert(sid, agent);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mcp_bash_neither_offers_nor_starts_background_commands() {
        let mut base_args = Args::default();
        base_args.no_session = true;
        base_args.no_extensions = true;
        base_args.offline = true;
        let mut state = McpServerState::new(ServeConfig {
            cwd: std::env::temp_dir(),
            base_args,
            permission_override: Some(PermissionMode::Unrestricted),
            exposed_allowlist: None,
        })
        .unwrap();
        let tools = state.tool_definitions();
        let bash = tools.members().find(|t| t["name"] == "bash").unwrap();
        assert!(!bash["inputSchema"]["properties"].has_key("background"), "{bash}");
        let out: Arc<Mutex<Box<dyn Write + Send>>> = Arc::new(Mutex::new(Box::new(io::sink())));
        let call = object! { command: "true", background: true };
        let result = state.call_tool("bash", &call, &Value::Null, &out);
        assert_eq!(result["isError"], true, "{result}");
    }

    #[test]
    fn mcp_serve_initialize_lists_tools_resources_prompts_and_respects_read_only() {
        let dir = std::env::temp_dir().join(format!("typo-mcp-serve-unit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("hello.txt"), "hello from mcp serve").unwrap();

        let mut base_args = Args::default();
        base_args.no_session = true;
        base_args.no_extensions = true;
        base_args.offline = true;
        let cfg = ServeConfig {
            cwd: dir.clone(),
            base_args,
            permission_override: Some(PermissionMode::ReadOnly),
            exposed_allowlist: None,
        };

        let input = concat!(
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-11-25\"}}\n",
            "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\"}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"read\",\"arguments\":{\"path\":\"hello.txt\"}}}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{\"name\":\"write\",\"arguments\":{\"path\":\"blocked.txt\",\"content\":\"nope\"}}}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"tools/call\",\"params\":{\"name\":\"typo_todo\",\"arguments\":{\"action\":\"add\",\"title\":\"Check MCP\"}}}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":6,\"method\":\"resources/list\"}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"resources/read\",\"params\":{\"uri\":\"typo://permissions\"}}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":8,\"method\":\"prompts/list\"}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"prompts/get\",\"params\":{\"name\":\"typo_goal\",\"arguments\":{\"objective\":\"Ship MCP\"}}}\n"
        );
        let buf = Arc::new(Mutex::new(Vec::new()));
        serve_stdio(cfg, BufReader::new(input.as_bytes()), Box::new(SharedBuf(buf.clone())), false).unwrap();

        let raw = String::from_utf8(buf.lock().unwrap().clone()).unwrap();
        let frames: Vec<Value> = raw.lines().map(|l| json::parse(l).unwrap()).collect();
        assert_eq!(frames.len(), 9, "{raw}");
        assert_eq!(frames[0]["result"]["protocolVersion"], "2025-11-25");
        assert_eq!(frames[0]["result"]["serverInfo"]["name"], "typo");

        // In read-only mode, write/edit/bash must NOT be advertised and calling write must fail!
        let tool_names: Vec<&str> = frames[1]["result"]["tools"]
            .members()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert!(tool_names.contains(&"typo_prompt"));
        assert!(tool_names.contains(&"typo_classify"));
        assert!(tool_names.contains(&"read"));
        assert!(!tool_names.contains(&"write"));
        assert!(!tool_names.contains(&"bash"));

        // `read` succeeds
        assert_eq!(frames[2]["result"]["isError"], false);
        assert!(frames[2]["result"]["content"][0]["text"].as_str().unwrap().contains("hello from mcp serve"));

        // `write` is rejected
        assert_eq!(frames[3]["result"]["isError"], true);
        assert!(!dir.join("blocked.txt").exists());

        // `typo_todo` works
        assert_eq!(frames[4]["result"]["isError"], false);
        assert!(frames[4]["result"]["content"][0]["text"].as_str().unwrap().contains("Check MCP"));

        // `resources/list` + `resources/read`
        assert!(frames[5]["result"]["resources"].len() >= 3);
        assert!(frames[6]["result"]["contents"][0]["text"].as_str().unwrap().contains("read-only"));

        // `prompts/list` + `prompts/get`
        assert!(frames[7]["result"]["prompts"].members().any(|p| p["name"] == "typo_goal"));
        assert!(frames[8]["result"]["messages"][0]["content"]["text"].as_str().unwrap().contains("Ship MCP"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
