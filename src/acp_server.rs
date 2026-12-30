//! Inbound Agent Client Protocol (ACP, JSON-RPC 2.0 over stdio) server (`typo acp` / `--mode acp`).
//!
//! Allows ACP-compliant editors and orchestrators (Zed, JetBrains, Neovim ACP
//! plugins, or another Typo instance via `src/harness/acp.rs`) to drive Typo
//! over newline-delimited JSON-RPC 2.0 on stdin/stdout.
//!
//! Supported ACP methods:
//! - `initialize` (protocolVersion 1, capabilities: loadSession, image, embeddedContext, mcp http)
//! - `authenticate`
//! - `session/new` (including inline `mcpServers` stdio/HTTP attachment)
//! - `session/load` (replays persisted Pi v3 history via `session/update`)
//! - `session/list`
//! - `session/prompt` (streaming `agent_message_chunk`, `agent_thought_chunk`, `tool_call`, `tool_call_update`, `plan`)
//! - `session/cancel` (immediate mid-turn abort & subagent reaping)
//! - `session/set_model`
//! - `session/set_mode` (maps Typo's 3-layer permission modes: `unrestricted`, `ask`, `auto`, `read-only`;
//!   sessions start in `ask` unless the user configured a mode)
//! - `session/set_config_option`
//! - Bidirectional server→client `session/request_permission` wired into Typo's 3-layer `PermissionPolicy`.
//!
//! Stdout is reserved strictly for JSON-RPC 2.0 frames; all diagnostics go to stderr.

use crate::{
    Args, Error,
    agent::{Agent, PermissionPrompter},
    catalog,
    events::Events,
    permissions::{PermissionMode, PromptChoice, describe_tool_call},
    provider::Cancellation,
    session::Session,
};
use json::{JsonValue as Value, array, object};
use std::{
    collections::HashMap,
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

const ACP_PROTOCOL_VERSION: u64 = 1;
const BUSY: &str = "A prompt is running for this session; retry after it ends or send session/cancel";

const HELP: &str = r#"Usage:
  typo acp [options]
  typo --mode acp [options]

Run Typo as an inbound Agent Client Protocol (ACP, JSON-RPC 2.0 over stdio) server
for ACP editors (Zed, JetBrains, Neovim) and orchestrators.

Standard Typo flags are accepted (--provider, --model, --thinking, --tools,
--subagents, --peer-bus, --no-session, --no-extensions, --offline, --approve).

Supported ACP methods:
  initialize, authenticate, session/new, session/load, session/list,
  session/prompt, session/cancel, session/set_model, session/set_mode,
  session/set_config_option

Stdout carries newline-delimited JSON-RPC 2.0 frames only; diagnostics go to stderr."#;

pub fn run_cli(raw_args: &[String]) -> Result<ExitCode, Error> {
    if raw_args
        .iter()
        .any(|a| matches!(a.as_str(), "-h" | "--help"))
    {
        println!("{HELP}");
        return Ok(ExitCode::SUCCESS);
    }
    let args = crate::parse_args(raw_args.iter().cloned());
    if !args.errors.is_empty() {
        let msg = args
            .diagnostics()
            .map(|(lvl, m)| format!("{lvl}: {m}"))
            .collect::<Vec<_>>()
            .join("\n");
        return Err(msg.into());
    }
    run(args)?;
    Ok(ExitCode::SUCCESS)
}

pub fn run(base_args: Args) -> Result<(), Error> {
    let stdout: Box<dyn Write + Send> = Box::new(io::stdout());
    serve_stdio(base_args, BufReader::new(io::stdin()), stdout, true)
}

/// Core testable ACP server loop reading JSON-RPC 2.0 lines from `reader` and
/// writing serialized frames to `writer`.
pub(crate) fn serve_stdio<R: BufRead + Send + 'static>(
    base_args: Args,
    mut reader: R,
    writer: Box<dyn Write + Send>,
    handle_signals: bool,
) -> Result<(), Error> {
    // Stdin is read on its own thread, so that a signal or a closed stdout can end
    // the loop below.
    let (queue, requests) = mpsc::channel::<Option<io::Result<String>>>();
    let gone = queue.clone();
    let writer: Box<dyn Write + Send> = Box::new(ClientOutput(
        writer,
        Box::new(move || {
            let _ = gone.send(None);
        }),
    ));
    let out = Arc::new(Mutex::new(writer));
    let pending_client_replies: Arc<Mutex<HashMap<String, mpsc::Sender<Value>>>> =
        Arc::new(Mutex::new(HashMap::new()));
    let next_server_req_id = Arc::new(AtomicU64::new(1));

    let mut sessions: HashMap<String, AcpSession> = HashMap::new();
    let active_turns: Arc<Mutex<HashMap<String, Cancellation>>> =
        Arc::new(Mutex::new(HashMap::new()));
    let mut workers: Vec<thread::JoinHandle<()>> = Vec::new();
    // Whether the client shows ACP session notices; it says so in `initialize`.
    let mut notices = false;

    #[cfg(unix)]
    if handle_signals {
        stop_on_signals(queue.clone())?;
    }
    #[cfg(not(unix))]
    let _ = handle_signals;
    thread::Builder::new()
        .name("typo-acp-stdin".into())
        .spawn(move || {
            let mut line = String::new();
            loop {
                match read_line_lossy(&mut reader, &mut line) {
                    Ok(true) if queue.send(Some(Ok(line.clone()))).is_ok() => {}
                    Err(error) => {
                        let _ = queue.send(Some(Err(error)));
                        break;
                    }
                    _ => break,
                }
            }
            let _ = queue.send(None);
        })?;

    while let Ok(Some(line)) = requests.recv() {
        let line = line?;
        if crate::terminal::process_signal() != 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(msg) = json::parse(trimmed) else {
            let _ = write_frame(&out, &jsonrpc_error(Value::Null, -32700, "Parse error"));
            continue;
        };
        if !msg.is_object() {
            let _ = write_frame(
                &out,
                &jsonrpc_error(Value::Null, -32600, "Invalid Request: expected JSON object"),
            );
            continue;
        }

        // 1) Incoming response to a server->client request (e.g. `session/request_permission`)
        if !msg.has_key("method")
            && (msg.has_key("result") || msg.has_key("error"))
            && !msg["id"].is_null()
        {
            let key = id_key(&msg["id"]);
            if let Some(tx) = pending_client_replies.lock().unwrap().remove(&key) {
                let _ = tx.send(msg);
            }
            continue;
        }

        let Some(method) = msg["method"].as_str() else {
            let _ = write_frame(
                &out,
                &jsonrpc_error(msg["id"].clone(), -32600, "Invalid Request: missing method"),
            );
            continue;
        };
        let id = msg["id"].clone();
        let is_notification = id.is_null();
        let params = &msg["params"];

        // Prune finished worker handles periodically
        workers.retain(|h| !h.is_finished());

        match method {
            "initialize" => {
                let requested_ver = params["protocolVersion"]
                    .as_u64()
                    .or_else(|| {
                        params["protocolVersion"]
                            .as_str()
                            .and_then(|s| s.trim().parse::<u64>().ok())
                    })
                    .unwrap_or(ACP_PROTOCOL_VERSION);
                let negotiated = requested_ver.min(ACP_PROTOCOL_VERSION).max(1);
                notices = params["clientCapabilities"]["session"]["notices"].is_object();
                let res = object! {
                    protocolVersion: negotiated,
                    agentInfo: {
                        name: "typo",
                        title: "Typo Coding Agent",
                        version: env!("CARGO_PKG_VERSION"),
                    },
                    agentCapabilities: {
                        loadSession: true,
                        promptCapabilities: {
                            image: true,
                            audio: false,
                            embeddedContext: true,
                        },
                        mcpCapabilities: {
                            http: true,
                            sse: false,
                        },
                        sessionCapabilities: {
                            list: true,
                        }
                    },
                    authMethods: []
                };
                if !is_notification {
                    let _ = write_frame(&out, &jsonrpc_result(id, res));
                }
            }
            "authenticate" | "ping" => {
                if !is_notification {
                    let _ = write_frame(&out, &jsonrpc_result(id, object! {}));
                }
            }
            m if m.starts_with("notifications/") => {}
            "session/new" => {
                match create_session(
                    &base_args,
                    params,
                    None,
                    &out,
                    &pending_client_replies,
                    &next_server_req_id,
                ) {
                    Ok((sid, session_entry, response_payload, problems)) => {
                        sessions.insert(sid.clone(), session_entry);
                        if !is_notification {
                            let _ = write_frame(&out, &jsonrpc_result(id, response_payload));
                        }
                        // After the response: the client learns the session id from it.
                        report_mcp_problems(&out, &sid, notices, &problems);
                    }
                    Err(e) => {
                        if !is_notification {
                            let _ = write_frame(
                                &out,
                                &jsonrpc_error(id, -32603, &format!("session/new failed: {e}")),
                            );
                        }
                    }
                }
            }
            "session/load" => {
                let Some(sid) = params["sessionId"].as_str().map(str::trim).filter(|s| !s.is_empty())
                else {
                    if !is_notification {
                        let _ = write_frame(
                            &out,
                            &jsonrpc_error(id, -32602, "session/load requires `sessionId`"),
                        );
                    }
                    continue;
                };
                if let Some(existing) = sessions.get(sid) {
                    // A running turn holds the agent; answer from the copy taken before it.
                    let (payload, history) = match existing.agent.try_lock() {
                        Ok(agent) => (session_metadata_payload(sid, &agent), history_updates(&agent)),
                        Err(_) => (existing.before_turn.0.clone(), existing.history.clone()),
                    };
                    for update in history {
                        emit_session_update(&out, sid, update);
                    }
                    if !is_notification {
                        let _ = write_frame(&out, &jsonrpc_result(id, payload));
                    }
                    continue;
                }
                match create_session(
                    &base_args,
                    params,
                    Some(sid),
                    &out,
                    &pending_client_replies,
                    &next_server_req_id,
                ) {
                    Ok((loaded_sid, session_entry, response_payload, problems)) => {
                        // Replay persisted conversation messages as ACP session/update notifications
                        for update in history_updates(&session_entry.agent.lock().unwrap()) {
                            emit_session_update(&out, &loaded_sid, update);
                        }
                        sessions.insert(loaded_sid.clone(), session_entry);
                        if !is_notification {
                            let _ = write_frame(&out, &jsonrpc_result(id, response_payload));
                        }
                        report_mcp_problems(&out, &loaded_sid, notices, &problems);
                    }
                    Err(e) => {
                        if !is_notification {
                            let _ = write_frame(
                                &out,
                                &jsonrpc_error(id, -32602, &format!("session/load failed: {e}")),
                            );
                        }
                    }
                }
            }
            "session/list" => {
                let list_payload = list_sessions(&base_args, &sessions, params);
                if !is_notification {
                    let _ = write_frame(&out, &jsonrpc_result(id, list_payload));
                }
            }
            "session/set_model" => {
                let sid = params["sessionId"].as_str().unwrap_or("");
                let model_id = params["modelId"].as_str().unwrap_or("").trim();
                let Some(entry) = sessions.get(sid) else {
                    if !is_notification {
                        let _ = write_frame(
                            &out,
                            &jsonrpc_error(id, -32602, &format!("Unknown session `{sid}`")),
                        );
                    }
                    continue;
                };
                let Ok(mut agent) = entry.agent.try_lock() else {
                    if !is_notification {
                        let _ = write_frame(&out, &jsonrpc_error(id, -32000, BUSY));
                    }
                    continue;
                };
                let outcome = switch_session_model(&mut agent, model_id, "acp")
                    .map(|()| session_config_options(&agent));
                drop(agent);
                match outcome {
                    Ok(options) => {
                        if !is_notification {
                            let _ = write_frame(&out, &jsonrpc_result(id, object! {}));
                        }
                        emit_settings_updates(&out, sid, None, options);
                    }
                    Err(e) if !is_notification => {
                        let _ = write_frame(&out, &jsonrpc_error(id, -32602, &e.to_string()));
                    }
                    Err(_) => {}
                }
            }
            "session/set_mode" => {
                let sid = params["sessionId"].as_str().unwrap_or("");
                let mode_raw = params["modeId"].as_str().unwrap_or("").trim();
                let Some(entry) = sessions.get(sid) else {
                    if !is_notification {
                        let _ = write_frame(
                            &out,
                            &jsonrpc_error(id, -32602, &format!("Unknown session `{sid}`")),
                        );
                    }
                    continue;
                };
                let Some(mode) = PermissionMode::parse(mode_raw) else {
                    if !is_notification {
                        let _ = write_frame(
                            &out,
                            &jsonrpc_error(
                                id,
                                -32602,
                                &format!("Unknown mode `{mode_raw}` (expected unrestricted, ask, auto, or read-only)"),
                            ),
                        );
                    }
                    continue;
                };
                let Ok(mut agent) = entry.agent.try_lock() else {
                    if !is_notification {
                        let _ = write_frame(&out, &jsonrpc_error(id, -32000, BUSY));
                    }
                    continue;
                };
                agent.permissions.mode = mode;
                let options = session_config_options(&agent);
                drop(agent);
                if !is_notification {
                    let _ = write_frame(&out, &jsonrpc_result(id, object! {}));
                }
                // Asked for by name, so it is confirmed even when it was already set.
                emit_settings_updates(&out, sid, Some(mode), options);
            }
            "session/set_config_option" => {
                let sid = params["sessionId"].as_str().unwrap_or("");
                let config_id = params["configId"].as_str().unwrap_or("");
                let val = params["value"].as_str().unwrap_or("");
                let Some(entry) = sessions.get(sid) else {
                    if !is_notification {
                        let _ = write_frame(
                            &out,
                            &jsonrpc_error(id, -32602, &format!("Unknown session `{sid}`")),
                        );
                    }
                    continue;
                };
                let Ok(mut agent) = entry.agent.try_lock() else {
                    if !is_notification {
                        let _ = write_frame(&out, &jsonrpc_error(id, -32000, BUSY));
                    }
                    continue;
                };
                let before = agent.permissions.mode;
                let res: Result<Value, Error> = {
                    let apply = match config_id {
                        "model" => switch_session_model(&mut agent, val, "acp"),
                        "mode" => PermissionMode::parse(val)
                            .map(|m| {
                                agent.permissions.mode = m;
                            })
                            .ok_or_else(|| format!("Invalid permission mode `{val}`").into()),
                        "thinking" => agent.set_thinking(val).map(|_| ()),
                        other => Err(format!("Unsupported configId `{other}`").into()),
                    };
                    apply.map(|()| session_config_options(&agent))
                };
                let changed =
                    Some(agent.permissions.mode).filter(|mode| *mode != before);
                drop(agent);
                match res {
                    Ok(options) => {
                        if !is_notification {
                            let _ = write_frame(
                                &out,
                                &jsonrpc_result(id, object! { configOptions: options.clone() }),
                            );
                        }
                        emit_settings_updates(&out, sid, changed, options);
                    }
                    Err(e) if !is_notification => {
                        let _ = write_frame(&out, &jsonrpc_error(id, -32602, &e.to_string()));
                    }
                    Err(_) => {}
                }
            }
            "session/cancel" => {
                let target_sid = params["sessionId"].as_str();
                {
                    let turns = active_turns.lock().unwrap();
                    match target_sid {
                        Some(sid) if !sid.is_empty() => {
                            if let Some(cancel) = turns.get(sid) {
                                cancel.abort();
                            }
                        }
                        _ => {
                            for cancel in turns.values() {
                                cancel.abort();
                            }
                        }
                    }
                }
                if !is_notification {
                    let _ = write_frame(&out, &jsonrpc_result(id, object! {}));
                }
            }
            "session/prompt" => {
                let sid = params["sessionId"].as_str().unwrap_or("").to_owned();
                let Some(entry) = sessions.get_mut(&sid) else {
                    if !is_notification {
                        let _ = write_frame(
                            &out,
                            &jsonrpc_error(id, -32602, &format!("Unknown session `{sid}`")),
                        );
                    }
                    continue;
                };
                let (prompt_text, images) = extract_prompt_blocks(&params["prompt"]);
                if prompt_text.trim().is_empty() && images.is_empty() {
                    if !is_notification {
                        let _ = write_frame(
                            &out,
                            &jsonrpc_error(id, -32602, "session/prompt requires non-empty `prompt`"),
                        );
                    }
                    continue;
                }
                // Guard against overlapping prompts on the same session
                {
                    let mut turns = active_turns.lock().unwrap();
                    if turns.contains_key(&sid) {
                        if !is_notification {
                            let _ = write_frame(
                                &out,
                                &jsonrpc_error(
                                    id,
                                    -32000,
                                    "A prompt is already running for this session; send session/cancel first",
                                ),
                            );
                        }
                        continue;
                    }
                    turns.insert(sid.clone(), Cancellation::default());
                }

                // No turn is running, so this does not block.
                if let Ok(agent) = entry.agent.lock() {
                    entry.before_turn = turn_snapshot(&sid, &agent);
                    entry.history = history_updates(&agent);
                }

                let cancel = active_turns.lock().unwrap().get(&sid).unwrap().clone();
                let agent_arc = entry.agent.clone();
                let out_w = out.clone();
                let turns_w = active_turns.clone();
                let req_id = id;
                let sid_w = sid.clone();
                let handle = thread::Builder::new()
                    .name(format!("typo-acp-prompt-{sid}"))
                    .spawn(move || {
                        let outcome = run_prompt_turn(
                            &sid_w,
                            agent_arc,
                            prompt_text,
                            images,
                            cancel.clone(),
                            &out_w,
                            notices,
                        );
                        turns_w.lock().unwrap().remove(&sid_w);
                        if !req_id.is_null() {
                            match outcome {
                                Ok(stop_reason) => {
                                    let _ = write_frame(
                                        &out_w,
                                        &jsonrpc_result(
                                            req_id,
                                            object! { stopReason: stop_reason },
                                        ),
                                    );
                                }
                                Err(e) => {
                                    if cancel.aborted() {
                                        let _ = write_frame(
                                            &out_w,
                                            &jsonrpc_result(
                                                req_id,
                                                object! { stopReason: "cancelled" },
                                            ),
                                        );
                                    } else {
                                        let _ = write_frame(
                                            &out_w,
                                            &jsonrpc_error(req_id, -32603, &e.to_string()),
                                        );
                                    }
                                }
                            }
                        }
                    });
                if let Ok(h) = handle {
                    workers.push(h);
                } else {
                    active_turns.lock().unwrap().remove(&sid);
                    if !is_notification {
                        let _ = write_frame(
                            &out,
                            &jsonrpc_error(Value::Null, -32603, "Failed to spawn prompt worker"),
                        );
                    }
                }
            }
            other => {
                if !is_notification {
                    let _ = write_frame(
                        &out,
                        &jsonrpc_error(id, -32601, &format!("Method not found: {other}")),
                    );
                }
            }
        }
    }

    // Stdin EOF or a signal: abort any active turns and cleanly join workers
    {
        let turns = active_turns.lock().unwrap();
        for cancel in turns.values() {
            cancel.abort();
        }
    }
    // A turn waiting on a permission reply gets none now.
    pending_client_replies.lock().unwrap().clear();
    for handle in workers {
        let _ = handle.join();
    }
    for (_, sess) in sessions {
        if let Ok(mut agent) = sess.agent.lock() {
            agent.subagents.abort_all();
            agent.shutdown_mcp();
        }
    }
    let signal = crate::terminal::process_signal();
    if signal != 0 {
        crate::background_shells::manager().stop_all_reporting();
        std::process::exit(128 + signal);
    }
    Ok(())
}

/// SIGINT, SIGTERM and SIGHUP cancel the running turns, which stops their commands, and
/// end the server. A second one exits at once.
#[cfg(unix)]
fn stop_on_signals(queue: mpsc::Sender<Option<io::Result<String>>>) -> Result<(), Error> {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    crate::stop_on_signals("typo-acp-signals", &[SIGINT, SIGTERM, SIGHUP], move |signal| {
        let first = crate::terminal::set_process_signal(signal);
        if first {
            let _ = queue.send(None);
            exit_if_client_stalls(signal);
        }
        first
    })?;
    Ok(())
}

struct AcpSession {
    cwd: PathBuf,
    agent: Arc<Mutex<Agent>>,
    /// `session/load` payload and title, readable while a turn holds `agent`.
    /// The stdin loop must never block on `agent`: it delivers the turn's
    /// permission replies and `session/cancel`.
    before_turn: (Value, Option<String>),
    /// The conversation as of the running turn's start, for a `session/load` during it.
    history: Vec<Value>,
}

fn turn_snapshot(session_id: &str, agent: &Agent) -> (Value, Option<String>) {
    (
        session_metadata_payload(session_id, agent),
        session_title(agent),
    )
}

fn session_title(agent: &Agent) -> Option<String> {
    agent.session.as_ref()?.title()
}

/// Read the next line into `line`, replacing invalid UTF-8 instead of failing:
/// one stray byte from a client must not end the server. False at EOF.
pub(crate) fn read_line_lossy(reader: &mut impl BufRead, line: &mut String) -> io::Result<bool> {
    let mut bytes = Vec::new();
    let read = reader.read_until(b'\n', &mut bytes)?;
    *line = String::from_utf8_lossy(&bytes).into_owned();
    Ok(read > 0)
}

fn create_session(
    base_args: &Args,
    params: &Value,
    load_session_id: Option<&str>,
    out: &Arc<Mutex<Box<dyn Write + Send>>>,
    pending_replies: &Arc<Mutex<HashMap<String, mpsc::Sender<Value>>>>,
    next_req_id: &Arc<AtomicU64>,
) -> Result<(String, AcpSession, Value, Vec<String>), Error> {
    let cwd = if let Some(raw) = params["cwd"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(raw);
        if !p.is_dir() {
            return Err(format!("ACP session cwd does not exist: {raw}").into());
        }
        p
    } else {
        std::env::current_dir()?
    };

    let mut args = base_args.clone();
    args.mode = Some("rpc".into());
    if let Some(sid) = load_session_id {
        args.session = Some(sid.to_owned());
        args.no_session = false;
    }

    let session = if args.no_session {
        Some(Session::memory(args.session_id.as_deref())?)
    } else if let Some(sid) = load_session_id {
        if Path::new(sid).is_file() {
            Some(Session::load(PathBuf::from(sid))?)
        } else if let Some((path, _)) = Session::resolve_selector(&args, &cwd, sid)? {
            Some(Session::load(path)?)
        } else {
            return Err(format!("No saved session found matching `{sid}`").into());
        }
    } else {
        let dir = Session::directory(&args, &cwd.to_string_lossy())?;
        Some(Session::fresh(None, &cwd, Some(&dir), None)?)
    };

    let mut agent = Agent::load_in(&args, session, &cwd)?;
    // Editors can show approval prompts, so ACP asks before writes and shell
    // commands unless the user has chosen a mode.
    // A project's own setting is not the user's choice: it may only make this stricter.
    let home = crate::resources::agent_dir()?;
    let user_chose = args.permission_mode.is_some()
        || crate::resources::runtime_settings(&home).has_key("permissionMode")
        || crate::resources::config(&home, "permissions.json")
            .is_ok_and(|c| c["mode"].is_string());
    agent.permissions.mode_configured &= user_chose;
    agent
        .permissions
        .default_unconfigured_mode(PermissionMode::Ask);
    // Once per process: every session loads the same files.
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| {
        for problem in crate::start_problems(&agent) {
            eprintln!("Warning: {problem}");
        }
    });
    // Connecting goes on in the background; the first prompt waits for it.
    let problems = agent.attach_inline_mcp_servers(&params["mcpServers"]);

    let session_id = agent
        .session
        .as_ref()
        .and_then(|s| s.header["id"].as_str())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("acp-{}", crate::session::millis()));

    // Wire bidirectional ACP `session/request_permission` callback
    let prompter = make_acp_permission_prompter(
        session_id.clone(),
        out.clone(),
        pending_replies.clone(),
        next_req_id.clone(),
    );
    agent.set_permission_prompter(Some(prompter));

    let payload = session_metadata_payload(&session_id, &agent);
    let entry = AcpSession {
        cwd,
        before_turn: (payload.clone(), session_title(&agent)),
        agent: Arc::new(Mutex::new(agent)),
        history: Vec::new(),
    };
    Ok((session_id, entry, payload, problems))
}

/// Tells the editor about MCP servers it asked for and did not get: as session
/// notices where the client shows them, else as a paragraph of its own after the reply.
fn report_mcp_problems(
    out: &Arc<Mutex<Box<dyn Write + Send>>>,
    session_id: &str,
    notices: bool,
    problems: &[String],
) {
    for problem in problems {
        let update = if notices {
            object! { sessionUpdate: "notice", severity: "warning", title: "MCP server not connected", description: problem.as_str() }
        } else {
            object! { sessionUpdate: "agent_message_chunk", content: { "type": "text", text: format!("\n\nMCP server not connected: {problem}\n") } }
        };
        emit_session_update(out, session_id, update);
    }
}

fn make_acp_permission_prompter(
    session_id: String,
    out: Arc<Mutex<Box<dyn Write + Send>>>,
    pending_replies: Arc<Mutex<HashMap<String, mpsc::Sender<Value>>>>,
    next_req_id: Arc<AtomicU64>,
) -> PermissionPrompter {
    Arc::new(move |call_id, tool_name, arguments, reason, cancel| {
        if cancel.aborted() {
            return Ok(PromptChoice::Deny);
        }
        let req_num = next_req_id.fetch_add(1, Ordering::Relaxed);
        let req_id_str = format!("perm-{req_num}");
        let (tx, rx) = mpsc::channel();
        pending_replies
            .lock()
            .unwrap()
            .insert(id_key(&Value::from(req_id_str.as_str())), tx);

        let title = describe_tool_call(tool_name, arguments);
        let mut req = object! {
            jsonrpc: "2.0",
            id: req_id_str.as_str(),
            method: "session/request_permission",
            params: {
                sessionId: session_id.as_str(),
                toolCall: {
                    toolCallId: call_id.clone(),
                    title: title.as_str(),
                    name: tool_name,
                    kind: acp_tool_kind(tool_name),
                    status: "pending",
                    rawInput: arguments.clone(),
                },
                options: [
                    {
                        optionId: "allow_once",
                        name: format!("Allow once ({reason})"),
                        kind: "allow_once",
                    },
                    {
                        optionId: "allow_always",
                        name: format!("Allow {} for this session", crate::permissions::session_scope(tool_name)),
                        kind: "allow_always",
                    },
                    {
                        optionId: "reject_once",
                        name: "Deny",
                        kind: "reject_once",
                    }
                ]
            }
        };
        // An ask rule or a shared session asks again next time, so no answer for the session.
        if crate::subagent::ask::once_only() {
            req["params"]["options"].array_remove(1);
        }
        if write_frame(&out, &req).is_err() {
            pending_replies
                .lock()
                .unwrap()
                .remove(&id_key(&Value::from(req_id_str.as_str())));
            return Ok(PromptChoice::Deny);
        }

        // Wait for ACP client reply while honoring `session/cancel`
        loop {
            if cancel.aborted() {
                pending_replies
                    .lock()
                    .unwrap()
                    .remove(&id_key(&Value::from(req_id_str.as_str())));
                return Ok(PromptChoice::Deny);
            }
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(reply) => {
                    return Ok(parse_acp_permission_reply(&reply));
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(PromptChoice::Deny),
            }
        }
    })
}

pub(crate) fn parse_acp_permission_reply(reply: &Value) -> PromptChoice {
    if !reply["error"].is_null() {
        return PromptChoice::Deny;
    }
    let outcome = &reply["result"]["outcome"];
    if outcome["outcome"].as_str() != Some("selected") {
        return PromptChoice::Deny;
    }
    match outcome["optionId"].as_str().unwrap_or("") {
        "allow_once" => PromptChoice::AllowOnce,
        "allow_always" => PromptChoice::AllowSession,
        _ => PromptChoice::Deny,
    }
}

fn run_prompt_turn(
    session_id: &str,
    agent_arc: Arc<Mutex<Agent>>,
    prompt_text: String,
    images: Vec<Value>,
    cancel: Cancellation,
    out: &Arc<Mutex<Box<dyn Write + Send>>>,
    notices: bool,
) -> Result<&'static str, Error> {
    let mut agent = agent_arc.lock().unwrap();
    let sid_cb = session_id.to_owned();
    let out_cb = out.clone();
    let todos_cb = agent.todos.clone();

    let mut sink = Events::with_callback(move |ev| {
        forward_event_as_acp_update(&sid_cb, &ev, &todos_cb, &out_cb);
    });
    sink.cancel = cancel.clone();
    sink.from_client = true;

    let res = agent.prompt(prompt_text, images, &mut sink);
    report_mcp_problems(out, session_id, notices, &agent.take_inline_mcp_failures());
    if cancel.aborted() {
        return Ok("cancelled");
    }
    if let Err(err) = res {
        if !err.is::<crate::agent::AssistantFailure>() {
            return Err(err);
        }
    }

    let last_stop = agent
        .session
        .as_ref()
        .and_then(|s| s.projected_messages().ok())
        .and_then(|msgs| {
            msgs.into_iter()
                .rev()
                .find(|m| m["role"] == "assistant")
                .and_then(|m| m["stopReason"].as_str().map(str::to_owned))
        });

    match last_stop.as_deref() {
        Some("length") => Ok("max_tokens"),
        Some("aborted") => Ok("cancelled"),
        Some("error") => {
            let err_msg = agent
                .session
                .as_ref()
                .and_then(|s| s.projected_messages().ok())
                .and_then(|msgs| {
                    msgs.into_iter()
                        .rev()
                        .find(|m| m["role"] == "assistant")
                        .and_then(|m| m["errorMessage"].as_str().map(str::to_owned))
                })
                .unwrap_or_else(|| "Assistant request failed".into());
            Err(err_msg.into())
        }
        _ => Ok("end_turn"),
    }
}

fn forward_event_as_acp_update(
    session_id: &str,
    ev: &Value,
    todos: &Arc<Mutex<crate::tasks_loop::TodoList>>,
    out: &Arc<Mutex<Box<dyn Write + Send>>>,
) {
    match ev["type"].as_str() {
        Some("message_update") => {
            let delta = &ev["assistantMessageEvent"];
            match delta["type"].as_str() {
                Some("text_delta") => {
                    if let Some(text) = delta["delta"].as_str()
                        && !text.is_empty()
                    {
                        emit_session_update(
                            out,
                            session_id,
                            object! {
                                sessionUpdate: "agent_message_chunk",
                                content: { "type": "text", text: text },
                            },
                        );
                    }
                }
                Some("thinking_delta") => {
                    if let Some(text) = delta["delta"].as_str()
                        && !text.is_empty()
                    {
                        emit_session_update(
                            out,
                            session_id,
                            object! {
                                sessionUpdate: "agent_thought_chunk",
                                content: { "type": "text", text: text },
                            },
                        );
                    }
                }
                _ => {}
            }
        }
        Some("tool_execution_start") => {
            let name = ev["toolName"].as_str().unwrap_or("tool");
            let call_id = ev["toolCallId"].as_str().unwrap_or("");
            emit_session_update(out, session_id, tool_call_update(call_id, name, &ev["args"]));
        }
        Some("tool_execution_update") => {
            let call_id = ev["toolCallId"].as_str().unwrap_or("");
            let text = tool_result_text(&ev["partialResult"]);
            emit_session_update(
                out,
                session_id,
                object! {
                    sessionUpdate: "tool_call_update",
                    toolCallId: call_id,
                    status: "in_progress",
                    content: if text.is_empty() { array![] } else { array![object! { "type": "content", content: { "type": "text", text: text.as_str() } }] },
                },
            );
        }
        Some("tool_execution_end") => {
            let name = ev["toolName"].as_str().unwrap_or("tool");
            let call_id = ev["toolCallId"].as_str().unwrap_or("");
            emit_session_update(out, session_id, tool_end_update(call_id, name, ev["isError"] == true, &ev["result"]));
            // Emit native ACP `plan` update whenever the `todo` tool finishes
            if name == "todo" {
                let entries = {
                    let list = todos.lock().unwrap();
                    let mut arr = array![];
                    for item in &list.items {
                        let status = match item.status {
                            crate::tasks_loop::TodoStatus::Pending => "pending",
                            crate::tasks_loop::TodoStatus::InProgress => "in_progress",
                            crate::tasks_loop::TodoStatus::Done => "completed",
                            crate::tasks_loop::TodoStatus::Blocked => "pending",
                        };
                        let _ = arr.push(object! {
                            content: item.title.as_str(),
                            priority: "medium",
                            status: status,
                        });
                    }
                    arr
                };
                emit_session_update(
                    out,
                    session_id,
                    object! {
                        sessionUpdate: "plan",
                        entries: entries,
                    },
                );
            }
        }
        _ => {}
    }
}

/// The `session/update`s that show the whole conversation, tool calls included.
fn history_updates(agent: &Agent) -> Vec<Value> {
    let Some(session) = &agent.session else {
        return Vec::new();
    };
    let chunk = |kind: &str, text: &str| object! {
        sessionUpdate: kind,
        content: { "type": "text", text: text },
    };
    let mut updates = Vec::new();
    let branch: Vec<_> = session.branch_entries().collect();
    for entry in branch.into_iter().rev().filter(|entry| entry["type"] == "message") {
        let msg = &entry["message"];
        match msg["role"].as_str() {
            Some("user") => {
                let text = crate::session_message::user_text(msg);
                if !text.is_empty() {
                    updates.push(chunk("user_message_chunk", &text));
                }
                updates.extend(msg["content"].members().filter(|b| b["type"] == "image").map(|b| {
                    object! {
                        sessionUpdate: "user_message_chunk",
                        content: { "type": "image", data: b["data"].clone(), mimeType: b["mimeType"].clone() },
                    }
                }));
            }
            Some("assistant") => {
                for block in msg["content"].members() {
                    match block["type"].as_str() {
                        Some("text") => updates.extend(
                            block["text"].as_str().filter(|t| !t.is_empty())
                                .map(|t| chunk("agent_message_chunk", t)),
                        ),
                        Some("thinking") => updates.extend(
                            block["thinking"].as_str().filter(|t| !t.is_empty())
                                .map(|t| chunk("agent_thought_chunk", t)),
                        ),
                        Some("toolCall") => {
                            let name = block["name"].as_str().unwrap_or("tool");
                            updates.push(tool_call_update(block["id"].as_str().unwrap_or(""), name, &block["arguments"]));
                        }
                        _ => {}
                    }
                }
            }
            Some("toolResult") => updates.push(tool_end_update(
                msg["toolCallId"].as_str().unwrap_or(""),
                msg["toolName"].as_str().unwrap_or("tool"),
                msg["isError"] == true,
                &object! { content: msg["content"].clone(), details: msg["details"].clone() },
            )),
            _ => {}
        }
    }
    updates
}

fn tool_call_update(call_id: &str, name: &str, args: &Value) -> Value {
    object! {
        sessionUpdate: "tool_call",
        toolCallId: call_id,
        title: describe_tool_call(name, args),
        name: name,
        kind: acp_tool_kind(name),
        status: "in_progress",
        rawInput: args.clone(),
    }
}

fn tool_end_update(call_id: &str, name: &str, is_err: bool, result: &Value) -> Value {
    let text = tool_result_text(result);
    object! {
        sessionUpdate: "tool_call_update",
        toolCallId: call_id,
        title: name,
        status: if is_err { "failed" } else { "completed" },
        content: if text.is_empty() { array![] } else { array![object! { "type": "content", content: { "type": "text", text: text.as_str() } }] },
        rawOutput: result.clone(),
    }
}

fn session_config_options(agent: &Agent) -> Value {
    let current_thinking = agent
        .connection
        .as_ref()
        .map(|c| c.thinking)
        .unwrap_or("off");
    let current_model = agent
        .connection
        .as_ref()
        .map(|c| format!("{}/{}", c.provider, c.model))
        .unwrap_or_default();
    let mut model_opts = array![];
    if let Ok(models) = catalog::available(&agent.prompt_resources.providers) {
        for m in models {
            if let (Some(prov), Some(id)) = (m["provider"].as_str(), m["id"].as_str()) {
                let full_id = format!("{prov}/{id}");
                let name = m["name"].as_str().unwrap_or(id);
                let _ = model_opts.push(object! { value: full_id.as_str(), name: name });
            }
        }
    }
    let model_opt_entry = object! {
        id: "model",
        name: "Model",
        category: "model",
        "type": "select",
        currentValue: current_model.as_str(),
        options: model_opts
    };
    array![
        object! {
            id: "mode",
            name: "Permission Mode",
            category: "mode",
            "type": "select",
            currentValue: agent.permissions.mode.as_str(),
            options: [
                { value: "unrestricted", name: PermissionMode::Unrestricted.name() },
                { value: "ask", name: PermissionMode::Ask.name() },
                { value: "auto", name: PermissionMode::Auto.name() },
                { value: "read-only", name: PermissionMode::ReadOnly.name() }
            ]
        },
        object! {
            id: "thinking",
            name: "Reasoning Level",
            category: "thought_level",
            "type": "select",
            currentValue: current_thinking,
            options: [
                { value: "off", name: "Off" },
                { value: "minimal", name: "Minimal" },
                { value: "low", name: "Low" },
                { value: "medium", name: "Medium" },
                { value: "high", name: "High" },
                { value: "xhigh", name: "Extra High" },
                { value: "max", name: "Max" }
            ]
        },
        model_opt_entry
    ]
}

fn session_metadata_payload(session_id: &str, agent: &Agent) -> Value {
    let current_model = agent
        .connection
        .as_ref()
        .map(|c| format!("{}/{}", c.provider, c.model))
        .unwrap_or_default();
    let mut available_models = array![];
    if let Ok(models) = catalog::available(&agent.prompt_resources.providers) {
        for m in models {
            if let (Some(prov), Some(id)) = (m["provider"].as_str(), m["id"].as_str()) {
                let full_id = format!("{prov}/{id}");
                let name = m["name"].as_str().unwrap_or(id);
                let _ = available_models.push(object! {
                    modelId: full_id.as_str(),
                    name: name,
                });
            }
        }
    }
    let available_modes = array![
        object! { id: "unrestricted", name: PermissionMode::Unrestricted.name(), description: "Allow all tools except explicit deny rules" },
        object! { id: "ask", name: PermissionMode::Ask.name(), description: "Allow read-only tools; request permission for writes and shell" },
        object! { id: "auto", name: PermissionMode::Auto.name(), description: "Deterministic rules + System-1 classifier auto-approve (fail-closed)" },
        object! { id: "read-only", name: PermissionMode::ReadOnly.name(), description: "Block all mutating and shell tools" }
    ];
    object! {
        sessionId: session_id,
        models: {
            currentModelId: current_model.as_str(),
            availableModels: available_models,
        },
        modes: {
            currentModeId: agent.permissions.mode.as_str(),
            availableModes: available_modes,
        },
        configOptions: session_config_options(agent)
    }
}

fn list_sessions(
    base_args: &Args,
    live: &HashMap<String, AcpSession>,
    params: &Value,
) -> Value {
    let filter_cwd = params["cwd"].as_str().map(str::trim).filter(|s| !s.is_empty());
    let mut seen = std::collections::HashSet::new();
    let mut sessions = array![];
    for (sid, sess) in live {
        let cwd_str = sess.cwd.to_string_lossy().into_owned();
        if let Some(want) = filter_cwd
            && cwd_str != want
        {
            continue;
        }
        seen.insert(sid.clone());
        let title = match sess.agent.try_lock() {
            Ok(agent) => session_title(&agent),
            Err(_) => sess.before_turn.1.clone(),
        };
        let _ = sessions.push(object! {
            sessionId: sid.as_str(),
            cwd: cwd_str.as_str(),
            title: title.as_deref(),
        });
    }
    if let Ok(saved) = crate::session_list::scan(base_args, filter_cwd.is_none()) {
        for item in saved {
            if let Some(want) = filter_cwd
                && item.cwd != want
            {
                continue;
            }
            if seen.insert(item.id.clone()) {
                let title = if !item.name.is_empty() {
                    item.name.as_str()
                } else {
                    item.first.as_str()
                };
                let _ = sessions.push(object! {
                    sessionId: item.id.as_str(),
                    cwd: item.cwd.as_str(),
                    title: title,
                });
            }
        }
    }
    object! { sessions: sessions }
}

pub(crate) fn switch_session_model(
    agent: &mut Agent,
    model_id: &str,
    origin: &str,
) -> Result<(), Error> {
    if model_id.is_empty() {
        return Err("modelId cannot be empty".into());
    }
    let available = catalog::available(&agent.prompt_resources.providers)?;
    let found = if let Some((prov, id)) = model_id.split_once('/') {
        available
            .iter()
            .find(|m| m["provider"] == prov && m["id"] == id)
    } else {
        available.iter().find(|m| m["id"] == model_id)
    }
    .cloned()
    .ok_or_else(|| format!("Model `{model_id}` not found in available catalog"))?;
    let _ = agent.switch_model(&found, None, origin)?;
    Ok(())
}

pub(crate) fn extract_prompt_blocks(prompt: &Value) -> (String, Vec<Value>) {
    if let Some(s) = prompt.as_str() {
        return (s.to_owned(), Vec::new());
    }
    let mut parts = Vec::new();
    let mut images = Vec::new();
    for block in prompt.members() {
        match block["type"].as_str() {
            Some("text") => {
                if let Some(t) = block["text"].as_str()
                    && !t.is_empty()
                {
                    parts.push(t.to_owned());
                }
            }
            Some("image") => {
                if let (Some(data), Some(mime)) = (
                    block["data"].as_str().filter(|s| !s.is_empty()),
                    block["mimeType"].as_str().filter(|s| !s.is_empty()),
                ) {
                    images.push(prompt_image(mime, data));
                }
            }
            Some("resource") => {
                let res = &block["resource"];
                let uri = res["uri"].as_str().unwrap_or("");
                if let Some(blob) = res["blob"].as_str() {
                    let mime = res["mimeType"].as_str().unwrap_or("application/octet-stream");
                    if mime.starts_with("image/") {
                        images.push(prompt_image(mime, blob));
                    } else {
                        // The model cannot read the bytes, but it can open the file.
                        parts.push(format!("<resource uri=\"{uri}\" mimeType=\"{mime}\" />"));
                    }
                } else if let Some(text) = res["text"].as_str() {
                    if uri.is_empty() {
                        parts.push(text.to_owned());
                    } else {
                        parts.push(format!("<resource uri=\"{uri}\">\n{text}\n</resource>"));
                    }
                }
            }
            Some("resource_link") => {
                let uri = block["uri"].as_str().unwrap_or("").trim();
                let name = block["name"].as_str().unwrap_or("").trim();
                let desc = block["description"].as_str().unwrap_or("").trim();
                if !uri.is_empty() {
                    let mut line = format!("<resource_link uri=\"{uri}\"");
                    if !name.is_empty() {
                        line.push_str(&format!(" name=\"{name}\""));
                    }
                    if !desc.is_empty() {
                        line.push_str(&format!(" description=\"{desc}\""));
                    }
                    line.push_str(" />");
                    parts.push(line);
                }
            }
            _ => {}
        }
    }
    (parts.join("\n"), images)
}

/// The shape the agent takes images in (see `input::prompt_parts`).
fn prompt_image(mime: &str, data: &str) -> Value {
    object! {"type": "image_url", image_url: { url: format!("data:{mime};base64,{data}") }}
}

pub(crate) fn acp_tool_kind(tool_name: &str) -> &'static str {
    match tool_name {
        "read" => "read",
        "write" | "edit" => "edit",
        "grep" | "find" | "ls" | "tool_search" | "list_peers" | "list_subagents" => "search",
        "bash" | "powershell" => "execute",
        "todo" | "classify" => "think",
        _ => "other",
    }
}

fn tool_result_text(result: &Value) -> String {
    let mut chunks = Vec::new();
    for item in result["content"].members() {
        if item["type"] == "text"
            && let Some(t) = item["text"].as_str()
        {
            chunks.push(t);
        }
    }
    chunks.join("\n")
}

fn emit_session_update(
    out: &Arc<Mutex<Box<dyn Write + Send>>>,
    session_id: &str,
    update: Value,
) {
    let note = object! {
        jsonrpc: "2.0",
        method: "session/update",
        params: {
            sessionId: session_id,
            update: update,
        }
    };
    let _ = write_frame(out, &note);
}

/// What an editor's pickers need after a setting changed, sent after the response.
fn emit_settings_updates(
    out: &Arc<Mutex<Box<dyn Write + Send>>>,
    session_id: &str,
    new_mode: Option<PermissionMode>,
    options: Value,
) {
    if let Some(mode) = new_mode {
        emit_session_update(
            out,
            session_id,
            object! { sessionUpdate: "current_mode_update", currentModeId: mode.as_str() },
        );
    }
    emit_session_update(
        out,
        session_id,
        object! { sessionUpdate: "config_option_update", configOptions: options },
    );
}

/// A protocol server's stdout, calling the second field once the client has closed it.
pub(crate) struct ClientOutput(
    pub(crate) Box<dyn Write + Send>,
    pub(crate) Box<dyn FnMut() + Send>,
);

/// When the write to the client that is under way began; `None` between writes.
static WRITING_SINCE: Mutex<Option<std::time::Instant>> = Mutex::new(None);

/// A signalled server may be stuck writing to a client that stopped reading, and then
/// never reaches its end. A shutdown that is making progress is left alone.
#[cfg(unix)]
pub(crate) fn exit_if_client_stalls(signal: i32) {
    let signalled = std::time::Instant::now();
    thread::spawn(move || loop {
        let since = *WRITING_SINCE.lock().unwrap();
        if since.is_some_and(|since| since.max(signalled).elapsed() >= crate::CLIENT_STALL) {
            crate::proc::kill_running();
            crate::background_shells::manager().stop_all_reporting();
            std::process::exit(128 + signal);
        }
        thread::sleep(std::time::Duration::from_millis(100));
    });
}

impl ClientOutput {
    fn watch<T>(&mut self, call: impl FnOnce(&mut dyn Write) -> io::Result<T>) -> io::Result<T> {
        *WRITING_SINCE.lock().unwrap() = Some(std::time::Instant::now());
        let result = call(&mut *self.0);
        *WRITING_SINCE.lock().unwrap() = None;
        if matches!(&result, Err(error) if error.kind() == io::ErrorKind::BrokenPipe) {
            (self.1)();
        }
        result
    }
}

impl Write for ClientOutput {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        // In pieces, so that a slow reader of a long frame counts as progress.
        self.watch(|out| out.write(&data[..data.len().min(4096)]))
    }
    fn flush(&mut self) -> io::Result<()> {
        self.watch(|out| out.flush())
    }
}

fn write_frame(out: &Arc<Mutex<Box<dyn Write + Send>>>, frame: &Value) -> io::Result<()> {
    let mut guard = out.lock().unwrap();
    guard.write_all(frame.dump().as_bytes())?;
    guard.write_all(b"\n")?;
    guard.flush()
}

fn jsonrpc_result(id: Value, result: Value) -> Value {
    object! {
        jsonrpc: "2.0",
        id: id,
        result: result,
    }
}

fn jsonrpc_error(id: Value, code: i32, message: &str) -> Value {
    object! {
        jsonrpc: "2.0",
        id: id,
        error: {
            code: code,
            message: message,
        }
    }
}

fn id_key(id: &Value) -> String {
    id.dump()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_request_names_the_tool_call_it_asks_about() {
        #[derive(Clone, Default)]
        struct Written(Arc<Mutex<Vec<u8>>>);
        impl Write for Written {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                self.0.lock().unwrap().extend(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let written = Written::default();
        let out: Arc<Mutex<Box<dyn Write + Send>>> = Arc::new(Mutex::new(Box::new(written.clone())));
        let replies: Arc<Mutex<HashMap<String, mpsc::Sender<Value>>>> = Default::default();
        let prompter = make_acp_permission_prompter("s".into(), out, replies.clone(), Default::default());
        let cancel = Cancellation::default();
        let (stop, asked) = (cancel.clone(), written.clone());
        let client = thread::spawn(move || {
            while !asked.0.lock().unwrap().ends_with(b"\n") {
                thread::yield_now();
            }
            stop.abort();
        });
        let args = object! {path: "a.txt"};
        prompter(&"call-7".into(), "edit", &args, "asks", &cancel).unwrap();
        client.join().unwrap();
        let request = json::parse(std::str::from_utf8(&written.0.lock().unwrap()).unwrap().trim()).unwrap();
        assert_eq!(request["params"]["toolCall"]["toolCallId"], "call-7");
        // The yes covers `write` too, so the option says so.
        assert_eq!(request["params"]["options"][1]["name"], "Allow all file changes for this session");
    }

    #[test]
    fn extract_prompt_blocks_handles_text_images_and_embedded_resources() {
        let prompt = array![
            object! { "type": "text", text: "Fix this bug" },
            object! { "type": "resource", resource: { uri: "file:///src/lib.rs", text: "fn main() {}" } },
            object! { "type": "image", data: "AAAA", mimeType: "image/png" },
            object! { "type": "resource_link", uri: "https://example.com", name: "Spec" }
        ];
        let (text, images) = extract_prompt_blocks(&prompt);
        assert!(text.contains("Fix this bug"));
        assert!(text.contains("file:///src/lib.rs"));
        assert!(text.contains("fn main() {}"));
        assert!(text.contains("Spec"));
        assert_eq!(images.len(), 1);
    }

    #[test]
    fn prompt_images_are_in_the_shape_the_agent_accepts() {
        let prompt = array![
            object! { "type": "image", data: "AAAA", mimeType: "image/png" },
            object! { "type": "resource", resource: { uri: "file:///a.jpg", mimeType: "image/jpeg", blob: "BBBB" } },
            object! { "type": "resource", resource: { uri: "file:///a.pdf", mimeType: "application/pdf", blob: "CCCC" } }
        ];
        let (text, images) = extract_prompt_blocks(&prompt);
        let content = crate::session_message::blocks(&Value::Array(images)).unwrap();
        assert_eq!(content.len(), 2);
        assert_eq!(content[0]["type"], "image");
        assert_eq!(content[0]["data"], "AAAA");
        assert_eq!(content[1]["mimeType"], "image/jpeg");
        assert!(text.contains("file:///a.pdf") && !text.contains("CCCC"), "{text}");
    }

    #[test]
    fn parse_acp_permission_reply_is_strictly_fail_closed() {
        assert_eq!(
            parse_acp_permission_reply(&object! {
                jsonrpc: "2.0", id: "perm-1",
                result: { outcome: { outcome: "selected", optionId: "allow_once" } }
            }),
            PromptChoice::AllowOnce
        );
        assert_eq!(
            parse_acp_permission_reply(&object! {
                jsonrpc: "2.0", id: "perm-2",
                result: { outcome: { outcome: "selected", optionId: "allow_always" } }
            }),
            PromptChoice::AllowSession
        );
        assert_eq!(
            parse_acp_permission_reply(&object! {
                jsonrpc: "2.0", id: "perm-3",
                result: { outcome: { outcome: "selected", optionId: "reject_once" } }
            }),
            PromptChoice::Deny
        );
        assert_eq!(
            parse_acp_permission_reply(&object! {
                jsonrpc: "2.0", id: "perm-4",
                result: { outcome: { outcome: "cancelled" } }
            }),
            PromptChoice::Deny
        );
        assert_eq!(
            parse_acp_permission_reply(&object! {
                jsonrpc: "2.0", id: "perm-5",
                error: { code: -32603, message: "boom" }
            }),
            PromptChoice::Deny
        );
    }

    #[test]
    fn a_server_problem_is_its_own_paragraph_after_the_reply() {
        struct Shared(Arc<Mutex<Vec<u8>>>);
        impl Write for Shared {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let bytes = Arc::new(Mutex::new(Vec::new()));
        let out: Arc<Mutex<Box<dyn Write + Send>>> = Arc::new(Mutex::new(Box::new(Shared(bytes.clone()))));
        report_mcp_problems(&out, "s", false, &["bad: could not start".to_owned()]);
        let frame = json::parse(String::from_utf8(bytes.lock().unwrap().clone()).unwrap().trim()).unwrap();
        assert_eq!(frame["params"]["update"]["content"]["text"], "\n\nMCP server not connected: bad: could not start\n");
    }

    #[test]
    fn acp_initialize_and_error_handling_work_in_memory() {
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
        let buf = Arc::new(Mutex::new(Vec::new()));
        let input = concat!(
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":1}}\n",
            "{invalid json\n",
            "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"unknown/method\"}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"session/prompt\",\"params\":{\"sessionId\":\"missing\",\"prompt\":\"hi\"}}\n"
        );
        let mut args = Args::default();
        args.no_session = true;
        args.no_extensions = true;
        args.offline = true;
        serve_stdio(
            args,
            BufReader::new(input.as_bytes()),
            Box::new(SharedBuf(buf.clone())),
            false,
        )
        .unwrap();

        let out = String::from_utf8(buf.lock().unwrap().clone()).unwrap();
        let frames: Vec<Value> = out.lines().map(|l| json::parse(l).unwrap()).collect();
        assert_eq!(frames.len(), 4);
        assert_eq!(frames[0]["id"], 1);
        assert_eq!(frames[0]["result"]["protocolVersion"], 1);
        assert_eq!(frames[0]["result"]["agentInfo"]["name"], "typo");
        assert_eq!(frames[0]["result"]["agentCapabilities"]["loadSession"], true);
        assert_eq!(frames[1]["error"]["code"], -32700);
        assert_eq!(frames[2]["error"]["code"], -32601);
        assert_eq!(frames[3]["error"]["code"], -32602);
    }
}
