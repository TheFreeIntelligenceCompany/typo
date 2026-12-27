//! Newline-delimited RPC. The command reader stays responsive during model streaming.
mod output;
use crate::user_bash;
use crate::{Error, agent::Agent, events::Events, provider::Cancellation, session::Session};
use json::{JsonValue as Value, object};
use typo::Args;
use std::{
    collections::VecDeque,
    io::{self, BufRead, Write},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
    },
    thread,
};

enum ExtensionRequest {
    Command(String, String),
    Input(Value),
    UserMessage(Value, Value),
    InterruptedPreflight(bool),
}

pub enum Input {
    Line(String),
    SessionUpdate(Value),
    NotificationDone(u64),
    CommandDispatched(u64),
    ExtensionShutdown(u64),
    SessionHookDone(u64, Result<Value, String>),
    SessionHookAction(
        crate::extensions::SessionAction,
        mpsc::Sender<Result<Value, String>>,
    ),
    Event(Value),
    Entry(Value, Option<(Value, Value, bool)>),
    Projection(Value, Vec<Value>),
    ExtensionSelectionChanged(Box<crate::connection::Connection>, Option<Value>),
    ExtensionSelection(
        u64,
        crate::extensions::SessionAction,
        mpsc::Sender<Result<Value, String>>,
    ),
    PromptStarted(SyncSender<bool>, bool, Option<Value>),
    PreflightHookCompleted(PreflightCompletion),
    ArmPreflightDiscard(PreflightCompletion),
    ArbitrateOriginal,
    FlushSettled(SyncSender<()>),
    PreflightOperation(Value, Arc<crate::extensions::ModelOperations>),
    InterruptedPreflightSettled(u64, bool),
    PreflightTurnFinished(Option<PreflightFailure>, SyncSender<()>),
    CacheWarmed,
    Settling,
    LaunchAfterSettled(PreflightInput),
    Finished(Box<Agent>, Option<String>),
    NavigationPromptFinished(Option<String>),
    /// A branch summary committed its navigation while the prompt turn it
    /// accepted is still in flight. The agent stays with that worker.
    NavigationCommitted(Value),
    Compacted(
        Box<Agent>,
        Value,
        Result<Value, crate::compaction::Failure>,
        Option<Value>,
    ),
    TreeNavigated(
        Box<Agent>,
        Result<Value, String>,
        mpsc::Sender<Result<Value, String>>,
    ),
    BashUpdate(u64, Value),
    BashDone(u64, Value, Result<Value, String>),
    WaitForIdle(u64, Value),
    ExtensionDone(u64, Value, Result<(), String>),
    PromptIntercepted(u64, Value, Result<Value, String>),
    ExtensionUserIntercepted(u64, Value, Result<Value, String>),
    BusEvent(Value),
    Eof,
}
pub type Prompt = (String, Vec<Value>);
pub enum StartedInput {
    User(Prompt, bool),
    ExtensionUser(Prompt, bool),
    Custom(Value),
}
pub struct PreflightInput {
    pub(crate) input: StartedInput,
    pub(crate) request: Option<Value>,
}

pub enum PreflightFailure {
    Prompt(Value, String),
    Extension(&'static str, String),
}

pub(crate) type PreflightTurns = Arc<Mutex<Option<VecDeque<PreflightInput>>>>;

#[derive(Clone)]
pub struct PreflightCompletion {
    pub(crate) nested: bool,
    pub(crate) request: Option<Value>,
    pub(crate) discarded: Arc<AtomicBool>,
    /// Competing hooks may start a new turn if they finish after settlement.
    pub(crate) arbitrated: bool,
    /// A completed RPC preflight can acknowledge before an intercepted extension turn starts.
    pub(crate) acknowledge_before_start: bool,
    /// Ignore a queued completion once its prompt wins or its batch ends.
    pub(crate) suppressed: Arc<AtomicBool>,
}
pub(crate) enum TurnInput {
    User(Prompt),
    Custom(Value),
}
impl TurnInput {
    fn preview(&self) -> &str {
        match self {
            Self::User((text, _)) => text,
            Self::Custom(message) => message["content"].as_str().unwrap_or_default(),
        }
    }
}
pub type SharedQueue = Arc<Mutex<Queues>>;
#[derive(Default, Clone, Copy)]
pub struct QueueModes {
    pub all_steer: bool,
    pub all_follow: bool,
}
#[derive(Default)]
pub struct Queues {
    steer: VecDeque<TurnInput>,
    follow: VecDeque<TurnInput>,
    pub(crate) modes: QueueModes,
    pub(crate) next_turn_custom: Vec<Value>,
    pub(crate) deferred_custom: Vec<Value>,
}
impl Queues {
    /// A queue for one live turn, starting with the session's delivery modes.
    pub(crate) fn with_modes(modes: QueueModes) -> Self {
        Self {
            modes,
            ..Default::default()
        }
    }
    pub fn has_messages(&self) -> bool {
        !self.steer.is_empty() || !self.follow.is_empty()
    }
    /// Session-visible queued prompts. Agent-level custom messages are not
    /// part of Pi's steering/follow-up queues and do not affect this count.
    pub(crate) fn pending_message_count(&self) -> usize {
        self.steer
            .iter()
            .chain(&self.follow)
            .filter(|input| matches!(input, TurnInput::User(_)))
            .count()
    }
    pub(crate) fn pending_messages(&self) -> Result<Vec<Value>, Error> {
        self.steer
            .iter()
            .chain(&self.follow)
            .map(|input| match input {
                TurnInput::Custom(message) => Ok(message.clone()),
                TurnInput::User((text, images)) => {
                    let mut content = json::array![object! {"type":"text",text:text.as_str()}];
                    for image in
                        crate::session_message::blocks(&Value::from(images.clone()))?.members()
                    {
                        content.push(image.clone())?;
                    }
                    Ok(object! {role:"user",content:content,timestamp:crate::session::millis()})
                }
            })
            .collect()
    }
    fn data(&self) -> Value {
        let user = |input: &TurnInput| match input {
            TurnInput::User(_) => Some(input.preview().to_owned()),
            TurnInput::Custom(_) => None,
        };
        object! {steering:self.steer.iter().filter_map(user).collect::<Vec<_>>(),
        followUp:self.follow.iter().filter_map(user).collect::<Vec<_>>()}
    }
    pub fn event(&self) -> Value {
        let mut d = self.data();
        d["type"] = "queue_update".into();
        d
    }
    /// Rendered queue rows for the live prompt frame: steering then follow-ups.
    pub fn previews(&self) -> (Vec<String>, Vec<String>) {
        let user = |input: &TurnInput| match input {
            TurnInput::User(_) => Some(input.preview().to_owned()),
            TurnInput::Custom(_) => None,
        };
        (
            self.steer.iter().filter_map(user).collect(),
            self.follow.iter().filter_map(user).collect(),
        )
    }
    /// Drain session-visible queued prompts, steering first, for restoring to
    /// the editor. Agent-level custom messages stay in the agent queue.
    pub fn restore(&mut self) -> Vec<String> {
        let mut restored = Vec::new();
        for queue in [&mut self.steer, &mut self.follow] {
            let mut custom = VecDeque::new();
            for input in queue.drain(..) {
                match input {
                    TurnInput::User(_) => restored.push(input.preview().to_owned()),
                    TurnInput::Custom(_) => custom.push_back(input),
                }
            }
            *queue = custom;
        }
        restored
    }
    pub(crate) fn push_custom(&mut self, message: Value, follow: bool) {
        let queue = if follow {
            &mut self.follow
        } else {
            &mut self.steer
        };
        queue.push_back(TurnInput::Custom(message));
    }
    pub(crate) fn push_user(&mut self, prompt: Prompt, delivery: &Value) -> Result<(), Error> {
        let queue = match delivery.as_str() {
            Some("steer") => &mut self.steer,
            Some("followUp") => &mut self.follow,
            _ => return Err("Agent is already processing. Specify streamingBehavior ('steer' or 'followUp') to queue the message.".into()),
        };
        queue.push_back(TurnInput::User(prompt));
        Ok(())
    }
    pub(crate) fn take(&mut self, follow: bool) -> Vec<TurnInput> {
        let (queue, all) = if !self.steer.is_empty() {
            (&mut self.steer, self.modes.all_steer)
        } else if follow {
            (&mut self.follow, self.modes.all_follow)
        } else {
            return vec![];
        };
        let count = if all { queue.len() } else { queue.len().min(1) };
        queue.drain(..count).collect()
    }
}

static DETACHED_SUBAGENT: AtomicBool = AtomicBool::new(false);
/// The client closed stdout: the server loop ends as on EOF, which stops running commands.
static CLIENT_GONE: AtomicBool = AtomicBool::new(false);

fn is_subagent() -> bool {
    std::env::var_os("TYPO_SUBAGENT_ID").is_some()
}

/// Nobody can see or stop a child's background shells once it is gone, so they end
/// with it, and the parent is told which ones.
fn end_child_shells() -> Result<(), Error> {
    let shells = crate::background_shells::manager();
    let commands: Vec<String> = shells
        .list()
        .into_iter()
        .filter(|s| s.status.is_running())
        .map(|s| s.command)
        .collect();
    if commands.is_empty() {
        return Ok(());
    }
    shells.stop_all();
    write(object! {"type":"shells_ended",commands:commands})
}

pub(crate) fn write(value: Value) -> Result<(), Error> {
    if value["type"] == "agent_settled" && is_subagent() {
        end_child_shells()?;
    }
    let mut out = output::frame();
    if let Err(err) = value
        .write(&mut *out)
        .and_then(|()| out.write_all(b"\n"))
        .and_then(|()| out.flush())
    {
        if err.kind() == io::ErrorKind::BrokenPipe {
            if !DETACHED_SUBAGENT.load(Ordering::Relaxed) {
                CLIENT_GONE.store(true, Ordering::Relaxed);
            }
            return Ok(());
        }
        return Err(err.into());
    }
    Ok(())
}
fn response(cmd: &Value, result: Result<Option<Value>, Error>) -> Value {
    let mut r = object! {"type":"response",success:result.is_ok()};
    for (k, target) in [("id", "id"), ("type", "command")] {
        if cmd.has_key(k) {
            r[target] = cmd[k].clone()
        }
    }
    match result {
        Ok(Some(data)) => r["data"] = data,
        Err(e) => r["error"] = e.to_string().into(),
        _ => {}
    }
    r
}
fn input_prompt(cmd: &Value) -> Result<Prompt, Error> {
    if !cmd["images"].is_null() && !cmd["images"].is_array() {
        return Err("Expected images to be an array".into());
    }
    crate::input::prompt_parts(&cmd["message"], &cmd["images"])
}

/// Render a command field the way Pi's JavaScript template literals do:
/// a missing field is `undefined`, strings are unquoted, and objects use
/// the default Object string. Used only in protocol-visible diagnostics.
fn js_field(cmd: &Value, key: &str) -> String {
    if !cmd.has_key(key) {
        return "undefined".to_owned();
    }
    js_value(&cmd[key])
}
fn js_value(value: &Value) -> String {
    if let Some(text) = value.as_str() {
        return text.to_owned();
    }
    if value.is_null() {
        return "null".to_owned();
    }
    if value.is_array() {
        return value
            .members()
            .map(|item| {
                if item.is_null() {
                    String::new()
                } else {
                    js_value(item)
                }
            })
            .collect::<Vec<_>>()
            .join(",");
    }
    if value.is_object() {
        return "[object Object]".to_owned();
    }
    format!("{value}")
}

struct Replacement {
    session: Session,
    reason: &'static str,
    selected_text: Option<String>,
}

enum SettledPrompt {
    Rpc(Value),
    Started(PreflightInput),
}

struct Server {
    scope: Vec<crate::model_scope::ScopedModel>,
    active: Option<crate::agent::ActiveRun>,
    prompt_resources: Arc<crate::agent::PromptResources>,
    shell: crate::shell::Settings,
    auto_compaction: crate::resources::EnabledSetting,
    retry: crate::retry::Retry,
    args: Args,
    subagents: Arc<crate::subagent::SubagentManager>,
    agent: Option<Box<Agent>>,
    sender: SyncSender<Input>,
    receiver: mpsc::Receiver<Input>,
    deferred: VecDeque<Input>,
    session_hook_results: std::collections::HashMap<u64, Result<Value, String>>,
    startup_active: bool,
    stdin_closed: bool,
    shutdown_requested: bool,
    shutdown_requester: Option<u64>,
    cancel: Cancellation,
    queue: SharedQueue,
    state: Value,
    messages: Vec<Value>,
    entries: Vec<Value>,
    /// The active branch position. `entries` also holds abandoned branches, so
    /// the last entry is only the leaf while no navigation has occurred.
    leaf: Value,
    commands: Vec<Value>,
    mcp_status: Option<String>,
    extension_commands: crate::extensions::Commands,
    active_commands: std::collections::HashMap<u64, Cancellation>,
    dispatching_commands: std::collections::HashSet<u64>,
    command_seq: u64,
    idle_waiters: Vec<(u64, Value)>,
    header: Value,
    session_dir: Option<std::path::PathBuf>,
    relative_session_file: bool,
    system_prompt: Value,
    theme: Option<String>,
    theme_files: crate::export::ThemeFiles,
    tools: Value,
    settling: bool,
    arbitrate_original: bool,
    preflight_inference: bool,
    preflight_streamed: bool,
    preflight_agent_started: bool,
    /// A final `agent_end` arrived for the preflight turn. A prompt that finishes
    /// its hook after this point gets a turn of its own; one that finishes while
    /// the winner is still active is absorbed by that turn.
    preflight_ended: bool,
    armed_discards: VecDeque<PreflightCompletion>,
    interrupted_settlements: usize,
    settled_prompts: VecDeque<SettledPrompt>,
    settled_command: Option<u64>,
    abort_responses: Vec<Value>,
    /// The session stays held until a command's result is saved.
    bash: std::collections::HashMap<u64, (Cancellation, Option<Arc<crate::session::Working>>)>,
    bash_seq: u64,
    pending_bash: Vec<Value>,
    idle_history_recorded: bool,
    pending_compact: Option<Value>,
    pending_prompt: Option<Value>,
    /// The turn being prepared waits on the user, in an extension's dialog. Only then may
    /// a second prompt compete with it; otherwise one of the two would be dropped.
    preflight_dialog: bool,
    user_bash_hook: bool,
    before_switch_hook: bool,
    before_fork_hook: bool,
    pending_switches: VecDeque<(Value, Replacement)>,
    /// A tree navigation owns the session. It reports `isCompacting` like a
    /// compaction, but Pi cancels it when the session is switched.
    navigating: bool,
    /// Resolves the extension action waiting on `ctx.navigateTree` if the
    /// summary commits before the worker's prompt turn ends.
    navigation_reply: Option<mpsc::Sender<Result<Value, String>>>,
    navigation_replied: bool,
}
impl Server {
    fn is_settling(&self) -> bool {
        self.settling || self.interrupted_settlements > 0
    }

    fn listens(&self, event: &str) -> bool {
        self.agent.as_ref().is_some_and(|a| a.listens(event))
            || self.active.as_ref().is_some_and(|a| a.listens(event))
    }
    fn sync_entries(&mut self) {
        if let Some(active) = &self.active {
            let journal = &active.journal;
            let writer = journal.writer.lock().unwrap();
            if let Some(entries) = journal.unsynced_entries(&self.entries, &writer) {
                self.entries.extend_from_slice(entries);
            }
            self.leaf = writer.leaf_id().clone();
        } else if let Some(session) = self.agent.as_ref().and_then(|a| a.session.as_ref()) {
            self.entries
                .extend_from_slice(&session.transcript[self.entries.len()..]);
            self.leaf = session.leaf_id().clone();
        }
    }
    fn append_observed_entry(&mut self, entry: Value) {
        self.leaf = entry["id"].clone();
        self.entries.push(entry);
    }
    fn reproject_messages(&mut self) -> Result<(), Error> {
        let leaf = (!self.leaf.is_null()).then(|| self.leaf.clone());
        let mut branch: Vec<_> =
            crate::session::branch_entries_value(&self.entries, leaf).collect();
        branch.reverse();
        self.messages = crate::session_message::project(branch)?;
        Ok(())
    }
    fn bind(&mut self, agent: Box<Agent>) -> Result<(), Error> {
        self.bind_preserving(agent, None)
    }
    fn watch_subagents(&self) {
        let events = self.sender.clone();
        self.subagents.set_event_hook(Arc::new(move |event| {
            let _ = events.try_send(Input::BusEvent(event));
        }));
    }
    fn bind_preserving(
        &mut self,
        mut agent: Box<Agent>,
        preserve: Option<u64>,
    ) -> Result<(), Error> {
        if agent.session.is_none() {
            agent.session = Some(Session::memory(self.args.session_id.as_deref())?)
        }
        let s = agent.session.as_ref().unwrap();
        self.scope = agent.scope.clone();
        self.user_bash_hook = agent.listens("user_bash");
        self.before_switch_hook = agent.listens("session_before_switch");
        self.before_fork_hook = agent.listens("session_before_fork");
        for prompt in self.settled_prompts.drain(..) {
            if let SettledPrompt::Rpc(cmd) = prompt {
                write(response(&cmd, Err("Session replaced".into())))?;
            }
        }
        self.settled_command = None;
        self.header = s.header.clone();
        self.session_dir = s.path.parent().map(std::path::Path::to_path_buf);
        let (prompt, tools) = agent.export_context();
        self.system_prompt = prompt.clone();
        self.theme_files = agent.settings.theme_files.clone();
        self.theme = self
            .args
            .use_theme
            .clone()
            .or_else(|| agent.settings.theme.clone());
        self.tools = tools.clone();
        for (seq, cancel) in &self.active_commands {
            if preserve != Some(*seq) {
                cancel.abort();
            }
        }
        // A replaced session brings its own agents and bus; the old ones must not answer for it.
        if !Arc::ptr_eq(&self.subagents, &agent.subagents) {
            std::mem::replace(&mut self.subagents, agent.subagents.clone()).shutdown();
            self.watch_subagents();
        }
        self.extension_commands = agent.extension_commands().clone();
        self.commands = agent.commands();
        if let Some(alias) = &self.extension_commands.llama_command
            && let Some(command) = self
                .commands
                .iter_mut()
                .find(|command| command["sourceInfo"]["path"] == "builtin:llama.cpp")
        {
            command["name"] = alias.as_str().into();
        }
        self.mcp_status = agent.mcp_status();
        self.prompt_resources = agent.prompt_resources.clone();
        self.queue = Arc::new(Mutex::new(Queues {
            modes: agent.settings.queue_modes,
            ..Default::default()
        }));
        self.shell = agent.settings.shell.clone();
        self.retry = agent.settings.retry.clone();
        self.auto_compaction = agent.settings.auto_compaction.clone();
        self.entries = s.transcript.clone();
        self.leaf = s.leaf_id().clone();
        self.messages = s.projected_messages()?;
        self.state = object! {sessionId:s.header["id"].clone(),thinkingLevel:agent.thinking(),isCompacting:false,isStreaming:false,autoCompactionEnabled:self.auto_compaction.get()};
        self.state["model"] = agent.model_description();
        self.extension_commands
            .rpc_model_changed(&self.state["model"])?;
        if let Some(name) = s.name() {
            self.state["sessionName"] = name.into()
        }
        if !s.path.as_os_str().is_empty() {
            self.state["sessionFile"] = s.path.to_string_lossy().into_owned().into()
        }
        self.agent = Some(agent);
        Ok(())
    }
    fn discover_resources(&mut self, reason: &str) -> Result<(), Error> {
        if !self.listens("resources_discover") {
            return Ok(());
        }
        let event = self.idle()?.discovery_event(reason);
        let resources = self.session_hook(event)?;
        let agent = self.agent.as_mut().ok_or("Agent is busy")?;
        agent.apply_discovered_resources(&resources)?;
        self.prompt_resources = agent.prompt_resources.clone();
        self.system_prompt = agent.export_context().0.clone();
        self.commands = agent.commands();
        if let Some(alias) = &self.extension_commands.llama_command
            && let Some(command) = self
                .commands
                .iter_mut()
                .find(|command| command["sourceInfo"]["path"] == "builtin:llama.cpp")
        {
            command["name"] = alias.as_str().into();
        }
        self.theme_files = agent.settings.theme_files.clone();
        Ok(())
    }
    fn replace(&mut self, session: Session, reason: &str) -> Result<(), Error> {
        self.replace_preserving(session, reason, None)
    }
    fn replace_preserving(
        &mut self,
        mut session: Session,
        reason: &str,
        preserve: Option<u64>,
    ) -> Result<(), Error> {
        let (shutdown, start) = self.idle()?.replacement_events(Some(&session), reason);
        self.session_hook(shutdown)?;
        self.finish_outgoing_bash()?;
        // As in the terminal: reopening the same file may add nothing to it, or the
        // replacement, already loaded, would refuse every later write.
        let reopened = self.idle()?.session.as_ref().is_some_and(|old| crate::session::same_file(&old.path, &session.path));
        if reason == "resume" {
            session.accept_reopen_appends(self.idle()?.session.as_ref().unwrap());
        }
        let next = Agent::load(&self.args, Some(session))?;
        // Left running, its agents would also keep the old session locked.
        let old = self.idle()?;
        if !reopened
            && let Some(entry) = old.subagents.stopped_at_close(None)
            && let Some(session) = old.session.as_mut()
            && let Err(error) = session.append_entry(entry)
        {
            eprintln!("Could not save which agents were stopped: {error}");
        }
        old.subagents.abort_all();
        self.bind_preserving(Box::new(next), preserve)?;
        if reason == "resume" {
            self.args.relative_session_dir = None;
        }
        self.relative_session_file = self.args.relative_session_dir.is_some();
        self.session_hook(start)?;
        self.discover_resources("startup")
    }

    fn notify_session(&mut self, event: Value) -> Result<(), Error> {
        if !self.listens(event["type"].as_str().unwrap_or("")) {
            return Ok(());
        }
        let commands = self.extension_commands.clone();
        let context = self.command_context();
        let tx = self.sender.clone();
        let cancel = Cancellation::default();
        self.command_seq += 1;
        let seq = self.command_seq;
        self.active_commands.insert(seq, cancel.clone());
        let (started, ready) = mpsc::channel();
        thread::spawn(move || {
            let result = commands.notify(event, context, &cancel, |update| {
                if update["type"] == "notification_started" {
                    let _ = started.send(());
                    Ok(())
                } else if update["type"] == "extension_shutdown" {
                    tx.send(Input::ExtensionShutdown(seq))
                        .map_err(|_| "RPC server closed".into())
                } else {
                    write(update)
                }
            });
            drop(started);
            if let Err(error) = result
                && !cancel.aborted()
            {
                eprintln!("{error}");
            }
            let _ = tx.send(Input::NotificationDone(seq));
        });
        // Pi starts these listeners synchronously, then lets async handlers finish
        // alongside subsequent commands (including replies to their UI dialogs).
        let _ = ready.recv();
        Ok(())
    }

    fn session_hook(&mut self, event: Value) -> Result<Value, Error> {
        if event["type"] == "session_start" && let Some(notice) = self.idle()?.mcp_discovery_notice(None)? {
            write(notice)?;
        }
        if !self.listens(event["type"].as_str().unwrap_or("")) {
            return Ok(Value::Null);
        }
        self.dispatch_session_hook(event)
    }

    fn dispatch_session_hook(&mut self, event: Value) -> Result<Value, Error> {
        let accepting_queries = !self.startup_active;
        let context = self.command_context();
        let commands = self.extension_commands.clone();
        let tx = self.sender.clone();
        self.command_seq += 1;
        let seq = self.command_seq;
        thread::spawn(move || {
            let result = commands.lifecycle_with_session_actions(
                event,
                context,
                &Cancellation::default(),
                |update| {
                    tx.send(Input::SessionUpdate(update))
                        .map_err(|_| "RPC server closed".into())
                },
                &mut |request| {
                    let (reply, response) = mpsc::channel();
                    tx.send(Input::SessionHookAction(request, reply))
                        .map_err(|_| "RPC server closed")?;
                    response.recv()?.map_err(Into::into)
                },
            );
            let _ = tx.send(Input::SessionHookDone(
                seq,
                result.map_err(|e| e.to_string()),
            ));
        });
        // Once startup finishes, clients can inspect the currently bound session
        // while an extension waits for a dialog response during replacement.
        let mut dialogs = std::collections::HashSet::<String>::new();
        loop {
            if let Some(result) = self.session_hook_results.remove(&seq) {
                return result.map_err(Into::into);
            }
            match self.receiver.recv()? {
                Input::SessionHookDone(id, result) if id == seq => {
                    return result.map_err(Into::into);
                }
                Input::SessionHookDone(id, result) => {
                    self.session_hook_results.insert(id, result);
                }
                Input::SessionHookAction(request, reply) => {
                    if let crate::extensions::SessionAction::Compact {
                        options,
                        operation_id,
                    } = request
                    {
                        let result = self
                            .start_extension_compaction(options, operation_id)
                            .map(|()| object! {"__piPending":true})
                            .map_err(|error| error.to_string());
                        let _ = reply.send(result);
                    } else {
                        let result = self
                            .apply_extension_action(request)
                            .map_err(|error| error.to_string());
                        let _ = reply.send(result);
                    }
                }
                Input::SessionUpdate(update) => {
                    if update["type"] == "extension_shutdown" {
                        self.shutdown_requested = true;
                        continue;
                    }
                    if matches!(
                        update["method"].as_str(),
                        Some("input" | "select" | "confirm" | "editor")
                    ) {
                        let id = update["id"].as_str().ok_or("Missing dialog ID")?;
                        if self.stdin_closed {
                            self.extension_commands
                                .ui_response(&object! {id:id,cancelled:true})?;
                            continue;
                        }
                        dialogs.insert(id.to_owned());
                    }
                    write(update)?;
                }
                Input::Line(line) => match json::parse(&line) {
                    Ok(cmd) if cmd["type"] == "extension_ui_response" => {
                        if let Some(id) = cmd["id"].as_str() {
                            dialogs.remove(id);
                        }
                        self.extension_commands.ui_response(&cmd)?;
                    }
                    Ok(cmd)
                        if accepting_queries
                            && cmd["type"]
                                .as_str()
                                .is_some_and(|kind| kind.starts_with("get_")) =>
                    {
                        self.handle_command(cmd)?;
                    }
                    _ => self.deferred.push_back(Input::Line(line)),
                },
                Input::Eof => {
                    self.close_command_input();
                    for id in dialogs.drain() {
                        self.extension_commands
                            .ui_response(&object! {id:id,cancelled:true})?;
                    }
                    self.deferred.push_back(Input::Eof);
                }
                other => self.deferred.push_back(other),
            }
        }
    }
    fn idle(&mut self) -> Result<&mut Agent, Error> {
        self.agent
            .as_deref_mut()
            .ok_or_else(|| "Agent is busy".into())
    }
    fn resolve_idle_waiter(&self, seq: u64, id: Value) -> Result<(), Error> {
        if self.active_commands.get(&seq).is_some_and(|c| !c.aborted()) {
            self.extension_commands
                .ui_response(&object! {id:id,value:self.command_context()})?;
        }
        Ok(())
    }
    fn reported_session_file(&self) -> Option<std::borrow::Cow<'_, str>> {
        let file = self.state["sessionFile"].as_str()?;
        if self.relative_session_file
            && let Some(directory) = self.args.relative_session_dir.as_deref()
            && let Some(name) = std::path::Path::new(file).file_name()
        {
            return Some(
                std::path::Path::new(directory)
                    .join(name)
                    .to_string_lossy()
                    .into_owned()
                    .into(),
            );
        }
        Some(file.into())
    }
    fn state(&self) -> Value {
        let mut state = self.state.clone();
        if self.relative_session_file
            && let Some(file) = self.reported_session_file()
        {
            state["sessionFile"] = file.into_owned().into();
        }
        let queue = self.queue.lock().unwrap();
        state["pendingMessageCount"] = queue.pending_message_count().into();
        state["messageCount"] = self.messages.len().into();
        state["steeringMode"] = if queue.modes.all_steer {
            "all"
        } else {
            "one-at-a-time"
        }
        .into();
        state["followUpMode"] = if queue.modes.all_follow {
            "all"
        } else {
            "one-at-a-time"
        }
        .into();
        state
    }
    fn start_input(&mut self, request: Option<Value>, input: StartedInput) -> Result<(), Error> {
        let mut agent = self.agent.take().ok_or("Agent is busy")?;
        let turns = Arc::new(Mutex::new(Some(VecDeque::new())));
        let mut active = crate::agent::ActiveRun::begin(&mut agent);
        active.preflight_turns = Some(turns.clone());
        self.active = Some(active);
        self.pending_prompt = request;
        self.preflight_dialog = false;
        self.cancel = Cancellation::default();
        let mut sink = Events::new(true);
        sink.cancel = self.cancel.clone();
        sink.channel = Some(self.sender.clone());
        sink.queue = Some(self.queue.clone());
        sink.preflight_turns = Some(turns);
        let tx = self.sender.clone();
        thread::spawn(move || {
            let result = agent
                .run_started_input(input, &mut sink)
                .and_then(|text| agent.run_triggered_messages(&mut sink).map(|()| text));
            agent.release_preflight_turns(&sink);
            let error = result
                .err()
                .filter(|error| {
                    // The terminal assistant message already carries provider failures.
                    !error.is::<crate::agent::AssistantFailure>()
                })
                .map(|error| error.to_string());
            let _ = tx.send(Input::Finished(agent, error));
        });
        Ok(())
    }
    fn set_thinking(&mut self, requested: &str) -> Result<(), Error> {
        let event = if let Some(active) = &mut self.active {
            active.set_thinking(requested)?
        } else {
            self.idle()?.set_thinking(requested)?
        };
        if let Some(event) = event {
            let level = event["level"].as_str().unwrap();
            self.sync_entries();
            self.state["thinkingLevel"] = level.into();
            write(object! {"type":"thinking_level_changed",level:level})?;
            self.notify_session(event)?;
        }
        Ok(())
    }

    fn apply_extension_replacement(
        &mut self,
        seq: Option<u64>,
        target: Replacement,
        options: &Value,
    ) -> Result<Value, Error> {
        let selected_text = target.selected_text.clone();
        self.replace_preserving(target.session, target.reason, seq)?;
        let mut result = object! {"cancelled":false,"__piStale":true};
        if let Some(text) = selected_text {
            result["selectedText"] = text.into();
        }
        if options["withSession"] == true {
            result["__piSessionContext"] = self.command_context();
            result["__piWithSession"] = true.into();
        }
        Ok(result)
    }
    fn apply_extension_action(
        &mut self,
        request: crate::extensions::SessionAction,
    ) -> Result<Value, Error> {
        self.apply_extension_action_on(None, request)
    }
    fn apply_extension_action_on(
        &mut self,
        seq: Option<u64>,
        request: crate::extensions::SessionAction,
    ) -> Result<Value, Error> {
        let model = match request {
            crate::extensions::SessionAction::Model(model) => model,
            crate::extensions::SessionAction::Thinking(level) => {
                self.set_thinking(&level)?;
                return Ok(self.state["thinkingLevel"].clone());
            }
            crate::extensions::SessionAction::AppendEntry(entry) => {
                let rename = entry["type"] == "session_info";
                let mut name = Value::Null;
                if let Some(active) = &self.active {
                    active.append_extension_entry(entry)?;
                } else {
                    let agent = self.idle()?;
                    let session = agent.session.as_mut().ok_or("Missing session")?;
                    session.append_extension_entry(entry)?;
                    if rename {
                        name = session.name().into();
                        agent.update_extension_session_name()?;
                    }
                }
                self.sync_entries();
                let saved = self
                    .entries
                    .last()
                    .cloned()
                    .ok_or("Missing extension entry")?;
                if saved["type"] == "custom" {
                    write(object! {"type":"entry_appended",entry:saved.clone()})?;
                } else if rename {
                    if self.active.is_some() {
                        name = saved["name"]
                            .as_str()
                            .filter(|name| !name.is_empty())
                            .into();
                    }
                    self.publish_session_name(name)?;
                }
                return Ok(saved);
            }
            crate::extensions::SessionAction::SendMessage { draft, options, .. } => {
                if self.active.is_some() && options["deliverAs"] == "nextTurn" {
                    if !draft["customType"].is_string() {
                        return Err("Missing custom message type".into());
                    }
                    self.queue.lock().unwrap().next_turn_custom.push(draft);
                    return Ok(Value::Null);
                }
                if self.state["isStreaming"] == true && options["triggerTurn"] == false {
                    if !draft["customType"].is_string() {
                        return Err("Missing custom message type".into());
                    }
                    self.queue.lock().unwrap().deferred_custom.push(draft);
                    return Ok(Value::Null);
                }
                if self.state["isStreaming"] == true {
                    let message = Agent::custom_turn_input(&draft)?;
                    let mut queue = self.queue.lock().unwrap();
                    queue.push_custom(message, options["deliverAs"] == "followUp");
                    return Ok(Value::Null);
                }
                if options["deliverAs"] != "nextTurn" && options["triggerTurn"] == true {
                    self.start_extension_input(StartedInput::Custom(Agent::custom_turn_input(
                        &draft,
                    )?))?;
                    return Ok(Value::Null);
                }
                let message = if let Some(active) = &self.active {
                    let message = Agent::custom_turn_input(&draft)?;
                    active
                        .journal
                        .writer
                        .lock()
                        .unwrap()
                        .append_custom_message(&message)?;
                    self.idle_history_recorded = true;
                    message
                } else {
                    let Some(message) = self
                        .idle()?
                        .receive_custom_message(draft, &options, false)?
                    else {
                        return Ok(Value::Null);
                    };
                    message
                };
                self.sync_entries();
                write(object! {"type":"message_start",message:message.clone()})?;
                self.messages.push(message.clone());
                write(object! {"type":"message_end",message:message})?;
                return Ok(Value::Null);
            }
            crate::extensions::SessionAction::SendUserMessage {
                content, options, ..
            } => {
                let prompt = crate::input::extension_prompt(&content)?;
                let expand = options["expandPromptTemplates"] == true;
                if self.state["isStreaming"] == true {
                    if self.extension_commands.intercepts_input {
                        let mut event = object! {"type":"input",source:"extension",text:prompt.0};
                        if !prompt.1.is_empty() {
                            event["images"] =
                                crate::session_message::blocks(&Value::from(prompt.1))?;
                        }
                        if let Some(delivery) = options["deliverAs"].as_str() {
                            event["streamingBehavior"] = delivery.into();
                        }
                        self.run_extension(
                            Value::Null,
                            ExtensionRequest::UserMessage(event, options),
                        );
                    } else {
                        self.route_extension_user(prompt, &options)?;
                    }
                } else {
                    self.start_extension_input(StartedInput::ExtensionUser(prompt, expand))?;
                }
                return Ok(Value::Null);
            }
            crate::extensions::SessionAction::Compact { .. } => {
                return Err("Compaction is unavailable from this session hook".into());
            }
            crate::extensions::SessionAction::NewSession { options } => {
                let cmd =
                    object! {"type":"new_session",parentSession:options["parentSession"].clone()};
                let Some(target) = self.prepare_switch(&cmd)? else {
                    return Ok(object! {"cancelled":true});
                };
                return self.apply_extension_replacement(seq, target, &options);
            }
            crate::extensions::SessionAction::Fork { entry_id, options } => {
                let cmd =
                    object! {"type":"fork",entryId:entry_id,position:options["position"].clone()};
                let Some(target) = self.prepare_fork(&cmd)? else {
                    return Ok(object! {"cancelled":true});
                };
                return self.apply_extension_replacement(seq, target, &options);
            }
            crate::extensions::SessionAction::SwitchSession { path, options } => {
                let cmd = object! {"type":"switch_session",sessionPath:path};
                let Some(target) = self.prepare_switch(&cmd)? else {
                    return Ok(object! {"cancelled":true});
                };
                return self.apply_extension_replacement(seq, target, &options);
            }
            crate::extensions::SessionAction::Reload => {
                let Some(mut agent) = self.agent.take() else {
                    return Err("Wait for the current response to finish before reloading.".into());
                };
                let args = self.args.clone();
                let mut sink = Events::new(true);
                sink.channel = Some(self.sender.clone());
                sink.cancel = self.cancel.clone();
                sink.queue = Some(self.queue.clone());
                if let Err(error) = agent.reload(&args, &sink) {
                    self.agent = Some(agent);
                    return Err(error);
                }
                self.bind_preserving(agent, seq)?;
                return Ok(object! {"__piStale":true});
            }
            // Nested tool calls are only available while a tool runs in the tool batch.
            crate::extensions::SessionAction::ExecuteTool { .. } => {
                return Err("Nested tool calls are not available in this context".into());
            }
            crate::extensions::SessionAction::CancelNestedTool { .. } => {
                return Ok(Value::Null);
            }
            crate::extensions::SessionAction::NavigateTree { target_id, options } => {
                self.check_tree_navigation()?;
                let mut sink = Events::new(true);
                sink.channel = Some(self.sender.clone());
                sink.cancel = self.cancel.clone();
                sink.queue = Some(self.queue.clone());
                let mut result = self
                    .idle()?
                    .extension_navigate_tree(&target_id, &options, &sink)?;
                let agent = self.agent.as_ref().ok_or("Missing agent")?;
                let session = agent.session.as_ref().ok_or("Missing session")?;
                self.entries = session.transcript.clone();
                self.leaf = session.leaf_id().clone();
                self.messages = session.projected_messages()?;
                result["__piSessionContext"] = self.command_context();
                return Ok(result);
            }
            crate::extensions::SessionAction::PreflightTurn(_) => unreachable!(),
        };
        let (selection, level) = if let Some(active) = &mut self.active {
            (active.apply_extension_model(&model)?, active.thinking())
        } else {
            let agent = self.idle()?;
            (agent.apply_extension_model(&model)?, agent.thinking())
        };
        let Some((description, events)) = selection else {
            return Ok(Value::Null);
        };
        self.sync_entries();
        self.state["model"] = description.clone();
        self.extension_commands.rpc_model_changed(&description)?;
        if self.state["thinkingLevel"] != level {
            self.state["thinkingLevel"] = level.into();
            write(object! {"type":"thinking_level_changed",level:level})?;
        }
        for event in events {
            if event["type"] == "model_select" {
                self.session_hook(event)?;
            } else {
                self.notify_session(event)?;
            }
        }
        Ok(description)
    }

    fn route_extension_user(&mut self, mut prompt: Prompt, options: &Value) -> Result<(), Error> {
        let expand = options["expandPromptTemplates"] == true;
        // Extension-authored input may expand local skills and templates,
        // but it must not be treated as a direct user request to fetch a guide.
        if expand {
            prompt.0 = self.prompt_resources.expand(prompt.0, write)?;
        }
        if self.state["isStreaming"] == true {
            let mut queue = self.queue.lock().unwrap();
            queue.push_user(prompt, &options["deliverAs"])?;
            write(queue.event())
        } else {
            self.start_extension_input(StartedInput::User(prompt, false))
        }
    }
    fn start_extension_input(&mut self, input: StartedInput) -> Result<(), Error> {
        self.start_or_queue_input(PreflightInput {
            input,
            request: None,
        })
    }

    fn start_or_queue_input(&mut self, input: PreflightInput) -> Result<(), Error> {
        let preflight = self
            .active
            .as_ref()
            .and_then(|run| run.preflight_turns.as_ref());
        if !self.is_settling()
            && let Some(turns) = preflight
            && let Some(inbox) = &mut *turns.lock().unwrap()
        {
            inbox.push_back(input);
            return Ok(());
        }
        if self.is_settling() || preflight.is_some() {
            self.settled_prompts
                .push_back(SettledPrompt::Started(input));
            return Ok(());
        }
        self.start_input(input.request, input.input)
    }

    fn publish_session_name(&mut self, name: Value) -> Result<(), Error> {
        self.sync_entries();
        let mut event = object! {"type":"session_info_changed"};
        if name.is_null() {
            self.state.remove("sessionName");
        } else {
            event["name"] = name.clone();
            self.state["sessionName"] = name;
        }
        write(event.clone())?;
        self.notify_session(event)
    }

    fn command(&mut self, cmd: &Value) -> Result<Option<Value>, Error> {
        let kind = cmd["type"].as_str().unwrap_or("undefined");
        let data = match kind {
            "export_html" => {
                let snapshot = crate::export::Snapshot {
                    path: std::path::Path::new(self.state["sessionFile"].as_str().unwrap_or("")),
                    header: &self.header,
                    entries: &self.entries,
                    renderers: Some((&self.extension_commands, &self.shell.cwd)),
                    leaf: &self.leaf,
                };
                let path = crate::export::html(
                    snapshot,
                    cmd["outputPath"].as_str(),
                    self.theme.as_deref(),
                    &self.theme_files,
                    Some((&self.system_prompt, &self.tools)),
                )?;
                object! {path:path.to_string_lossy().as_ref()}
            }
            "get_commands" => object! {commands:self.commands.clone()},
            "get_state" => self.state(),
            "get_available_thinking_levels" => {
                object! {levels:crate::thinking::available(&self.state["model"])}
            }
            "set_thinking_level" => {
                // Pi clamps any level, including a missing one, to the
                // model's first supported level instead of erroring.
                self.set_thinking(cmd["level"].as_str().unwrap_or(""))?;
                return Ok(None);
            }
            "cycle_thinking_level" => {
                let Some(level) = crate::thinking::next(
                    &self.state["model"],
                    self.state["thinkingLevel"].as_str().unwrap_or("off"),
                ) else {
                    return Ok(Some(Value::Null));
                };
                self.set_thinking(level)?;
                object! {level:level}
            }
            "get_available_models" => {
                object! {models:crate::catalog::available(&self.prompt_resources.providers)?}
            }
            "set_model" | "cycle_model" => {
                let scope = &self.scope;
                let scoped = kind == "cycle_model" && !scope.is_empty();
                let available = crate::catalog::available(&self.prompt_resources.providers)?;
                let (next, level) = if kind == "set_model" {
                    let model = available
                        .iter()
                        .find(|m| m["id"] == cmd["modelId"] && m["provider"] == cmd["provider"])
                        .ok_or_else(|| {
                            format!(
                                "Model not found: {}/{}",
                                js_field(cmd, "provider"),
                                js_field(cmd, "modelId")
                            )
                        })?;
                    (model, None)
                } else {
                    let Some(choice) = crate::model_scope::cycle(
                        &available,
                        scope,
                        &self.state["model"],
                        crate::model_scope::Direction::Forward,
                    ) else {
                        return Ok(Some(Value::Null));
                    };
                    choice
                };
                let source = if kind == "cycle_model" {
                    "cycle"
                } else {
                    "set"
                };
                let (events, new_level) = if let Some(active) = &mut self.active {
                    (active.switch_model(next, level, source)?, active.thinking())
                } else {
                    let agent = self.agent.as_mut().unwrap();
                    (agent.switch_model(next, level, source)?, agent.thinking())
                };
                self.sync_entries();
                self.state["model"] = next.clone();
                self.extension_commands
                    .rpc_model_changed(&self.state["model"])?;
                if self.state["thinkingLevel"] != new_level {
                    self.state["thinkingLevel"] = new_level.into();
                    write(object! {"type":"thinking_level_changed",level:new_level})?;
                }
                for event in events {
                    if event["type"] == "model_select" {
                        self.session_hook(event)?;
                    } else {
                        self.notify_session(event)?;
                    }
                }
                if kind == "cycle_model" {
                    object! {model:next.clone(),thinkingLevel:self.state["thinkingLevel"].clone(),isScoped:scoped}
                } else {
                    next.clone()
                }
            }
            "get_last_assistant_text" => {
                let mut data = Value::new_object();
                if let Some(text) =
                    crate::session_message::last_assistant_text(self.messages.iter())
                {
                    data["text"] = text.into();
                }
                data
            }
            "get_session_stats" => {
                let file = self.reported_session_file();
                let mut stats =
                    crate::session::stats(&self.state["sessionId"], file.as_deref(), &self.entries);
                if let Some(window) = self.context_window().filter(|n| *n > 0) {
                    stats["contextUsage"] = crate::context::session_usage(&self.entries, window);
                }
                stats
            }
            "set_session_name" => {
                let name = crate::session::trim_name(cmd["name"].as_str().unwrap_or(""));
                if name.is_empty() {
                    return Err("Session name cannot be empty".into());
                }
                let name = if let Some(active) = &self.active {
                    active.rename(name)?
                } else {
                    let session = self.idle()?.rename_session(name)?;
                    session.transcript.last().unwrap()["name"].clone()
                };
                self.publish_session_name(name)?;
                return Ok(None);
            }
            "get_fork_messages" => {
                let msgs = crate::session_message::fork_messages(&self.entries)
                    .into_iter()
                    .map(|(id, text)| object! {entryId:id,text:text})
                    .collect::<Vec<_>>();
                object! {messages:msgs}
            }
            "steer" | "follow_up" | "prompt" => {
                let (text, images) = input_prompt(cmd)?;
                let prompt = (self.prompt_resources.expand(text, write)?, images);
                let behavior = if kind == "prompt" {
                    cmd["streamingBehavior"].as_str()
                } else {
                    Some(kind)
                };
                let mut q = self.queue.lock().unwrap();
                match behavior{
                    Some("steer")=>q.steer.push_back(TurnInput::User(prompt)),
                    Some("followUp"|"follow_up")=>q.follow.push_back(TurnInput::User(prompt)),
                    _=>return Err("Agent is already processing. Specify streamingBehavior ('steer' or 'followUp') to queue the message.".into())
                }
                write(q.event())?;
                object! {disposition:"queued"}
            }
            "set_steering_mode" | "set_follow_up_mode" => {
                let all = match cmd["mode"].as_str() {
                    Some("all") => true,
                    Some("one-at-a-time") => false,
                    _ => return Err("Invalid queue mode".into()),
                };
                let key = if kind == "set_steering_mode" {
                    "steeringMode"
                } else {
                    "followUpMode"
                };
                let settings = crate::resources::update_global_settings(|settings| {
                    settings[key] = cmd["mode"].clone();
                    Ok(())
                })?;
                let mut q = self.queue.lock().unwrap();
                if kind == "set_steering_mode" {
                    q.modes.all_steer = all
                } else {
                    q.modes.all_follow = all
                }
                drop(q);
                self.extension_commands
                    .settings_changed(settings, &[&[key]])?;
                return Ok(None);
            }
            "clear_queue" => {
                let mut q = self.queue.lock().unwrap();
                let data = q.data();
                q.steer.clear();
                q.follow.clear();
                write(q.event())?;
                data
            }
            "set_auto_compaction" => {
                let settings = self.auto_compaction.set(
                    cmd["enabled"]
                        .as_bool()
                        .ok_or("Expected enabled to be a boolean")?,
                )?;
                self.state["autoCompactionEnabled"] = self.auto_compaction.get().into();
                self.extension_commands
                    .settings_changed(settings, &[&["compaction", "enabled"]])?;
                return Ok(None);
            }
            "set_auto_retry" => {
                let settings = self.retry.enabled.set(
                    cmd["enabled"]
                        .as_bool()
                        .ok_or("Expected enabled to be a boolean")?,
                )?;
                self.extension_commands
                    .settings_changed(settings, &[&["retry", "enabled"]])?;
                return Ok(None);
            }
            "abort_retry" => {
                // Pi leaves a navigation's summary retry waiting; only an agent
                // turn's retry is cancelled by this command.
                if !self.navigating {
                    self.cancel.abort_retry();
                }
                return Ok(None);
            }
            "list_subagents" => {
                let snap = self.subagents.snapshot();
                let mut arr = Value::new_array();
                for r in &snap.records {
                    let mut item = r.progress_details(None);
                    if let Some(out) = &r.final_output {
                        item["output"] = out.as_str().into();
                    }
                    let _ = arr.push(item);
                }
                let mut msgs = Value::new_array();
                for m in &snap.messages {
                    let _ = msgs.push(m.to_json());
                }
                object! {
                    "subagents": arr,
                    "messages": msgs,
                    "maxDepth": snap.max_depth,
                    "peerBusEnabled": snap.peer_bus_enabled,
                }
            }
            "list_peers" => {
                let peers = self.subagents.list_all_peers();
                let mut arr = Value::new_array();
                for p in peers {
                    let _ = arr.push(p.to_json());
                }
                object! {
                    "peers": arr,
                    "peerBusEnabled": self.subagents.peer_bus_enabled(),
                }
            }
            "send_bus_message" => {
                let to = cmd["to"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or("send_bus_message requires `to`")?;
                let message = cmd["message"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or("send_bus_message requires `message`")?;
                let topic = cmd["topic"].as_str().map(str::to_owned);
                let recipient = crate::bus::Recipient::parse_target(to);
                if let Some(agent) = &self.agent {
                    agent.sync_delegation_policy();
                }
                let msg_id = self.subagents.send_message_direct(
                    recipient.clone(),
                    crate::bus::MessageKind::Direct,
                    topic,
                    message,
                )?;
                object! {
                    "delivered": true,
                    "messageId": msg_id.as_str(),
                    "to": recipient.display_label(),
                }
            }
            "poll_bus_inbox" => {
                let incoming = self.subagents.drain_inbox();
                let mut arr = Value::new_array();
                for env in incoming {
                    let rec = crate::subagent::BusMessageRecord::from_envelope(&env);
                    let mut item = rec.to_json();
                    item["formatted"] = env.format_for_llm().into();
                    let _ = arr.push(item);
                }
                object! { "messages": arr }
            }
            "abort_subagent" => {
                // `id` on an RPC command is the JSONL request correlation ID, so always
                // prefer explicit `subagentId` / `target` / `handle` before falling back to `id`.
                let target = cmd["subagentId"]
                    .as_str()
                    .or_else(|| cmd["target"].as_str())
                    .or_else(|| cmd["handle"].as_str())
                    .or_else(|| cmd["id"].as_str())
                    .ok_or("Missing required field: subagentId, handle, or target")?;
                let aborted = self.subagents.abort_one(target);
                object! { "aborted": aborted, "target": target }
            }
            "abort" => {
                self.subagents.abort_all();
                return Ok(None);
            }
            _ => return Err(format!("Unknown command: {}", js_field(cmd, "type")).into()),
        };
        Ok(Some(data))
    }
    fn record_bash(&mut self, message: Value) -> Result<(), Error> {
        if let Some(agent) = self.agent.as_mut() {
            agent.record_bash(&message)?;
            self.messages.push(message);
            self.sync_entries();
        } else if self.state["isStreaming"] != true
            && (self.state["isCompacting"] == true
                || self
                    .active
                    .as_ref()
                    .is_some_and(|run| run.preflight_turns.is_some())
                || self.is_settling())
            && let Some(active) = &self.active
        {
            // Nonstreaming worker phases can append without interrupting tool ordering.
            active.journal.writer.lock().unwrap().record(&message)?;
            self.sync_entries();
            self.idle_history_recorded = true;
            self.reproject_messages()?;
        } else {
            self.pending_bash.push(message)
        }
        Ok(())
    }
    fn flush_pending_bash(&mut self) {
        // Commands issued while streaming have already returned their shell result.
        for message in std::mem::take(&mut self.pending_bash) {
            if let Err(error) = self.record_bash(message) {
                eprintln!("Could not save bash result: {error}");
            }
        }
    }
    fn finish_bash(
        &mut self,
        seq: u64,
        cmd: Value,
        result: Result<Value, String>,
    ) -> Result<(), Error> {
        let _working = self.bash.remove(&seq);
        let result = result.map_err(Error::from).and_then(|data| {
            let message = user_bash::message(
                cmd["command"].as_str().unwrap(),
                &data,
                cmd["excludeFromContext"].as_bool(),
            );
            self.record_bash(message)?;
            Ok(Some(data))
        });
        write(response(&cmd, result))
    }
    fn finish_outgoing_bash(&mut self) -> Result<(), Error> {
        if self.bash.is_empty() {
            return Ok(());
        }
        for (cancel, _) in self.bash.values() {
            cancel.abort();
        }
        // The outgoing session remains bound until cancelled shell results are saved.
        let mut pending = std::mem::take(&mut self.deferred);
        while !self.bash.is_empty() {
            let input = match pending.pop_front() {
                Some(input) => input,
                None => self.receiver.recv()?,
            };
            match input {
                Input::BashUpdate(_, event) => write(event)?,
                Input::BashDone(seq, cmd, result) => self.finish_bash(seq, cmd, result)?,
                other => self.deferred.push_back(other),
            }
        }
        self.deferred.extend(pending);
        Ok(())
    }
    fn bash(&mut self, cmd: Value) -> Result<(), Error> {
        let command = cmd["command"]
            .as_str()
            .ok_or("Expected shell command")?
            .to_owned();
        let cancel = Cancellation::default();
        // A running turn holds the session itself.
        let working = self.agent.as_mut().map(|agent| agent.hold()).transpose()?.flatten();
        self.bash_seq += 1;
        let seq = self.bash_seq;
        self.bash.insert(seq, (cancel.clone(), working));
        let tx = self.sender.clone();
        let progress = tx.clone();
        let id = cmd["id"].clone();
        let shell = self.shell.clone();
        let hook = self.user_bash_hook.then(|| {
            user_bash::Hook::new(
                &self.extension_commands,
                self.command_context(),
                &shell,
                &command,
                cmd["excludeFromContext"] == true,
            )
        });
        let operation = self.cancel.clone();
        thread::spawn(move || {
            let chunks = move |s: &str| {
                let mut e = object! {"type":"bash_execution_update",delta:s};
                if !id.is_null() {
                    e["id"] = id.clone();
                }
                let _ = progress.send(Input::BashUpdate(seq, e));
            };
            let result = user_bash::run(&shell, &command, hook, &cancel, chunks, |e| {
                if e["type"] == "extension_abort" {
                    operation.abort();
                    return Ok(());
                }
                tx.send(if e["type"] == "extension_shutdown" {
                    Input::Event(e)
                } else {
                    Input::BashUpdate(seq, e)
                })
                .map_err(|_| "RPC output closed".into())
            })
            .map(user_bash::Execution::into_result)
            .map_err(|e| e.to_string());
            let _ = tx.send(Input::BashDone(seq, cmd, result));
        });
        Ok(())
    }
    fn check_tree_navigation(&self) -> Result<(), Error> {
        if self.state["isStreaming"] == true {
            return Err(
                "Wait for the current response to finish before navigating the session tree."
                    .into(),
            );
        }
        if self.state["isCompacting"] == true {
            return Err("Wait for the current compaction or tree navigation to finish before navigating the session tree.".into());
        }
        Ok(())
    }

    fn start_tree_navigation(
        &mut self,
        target: String,
        options: Value,
        reply: mpsc::Sender<Result<Value, String>>,
    ) -> Result<(), Error> {
        self.check_tree_navigation()?;
        let mut agent = self.agent.take().ok_or("Agent is busy")?;
        self.active = Some(crate::agent::ActiveRun::begin(&mut agent));
        let turns: PreflightTurns = Arc::new(Mutex::new(Some(VecDeque::new())));
        if let Some(active) = &mut self.active {
            active.preflight_turns = Some(turns.clone());
        }
        self.state["isCompacting"] = true.into();
        self.navigating = true;
        self.navigation_reply = Some(reply.clone());
        self.navigation_replied = false;
        self.cancel = Default::default();
        let mut sink = Events::new(true);
        sink.channel = Some(self.sender.clone());
        sink.cancel = self.cancel.clone();
        sink.queue = Some(self.queue.clone());
        sink.preflight_turns = Some(turns);
        sink.concurrent_navigation = true;
        let tx = self.sender.clone();
        thread::spawn(move || {
            let result = agent
                .extension_navigate_tree(&target, &options, &sink)
                .map_err(|error| error.to_string());
            // A prompt accepted just as navigation finished must still run.
            agent.release_preflight_turns(&sink);
            let _ = tx.send(Input::TreeNavigated(agent, result, reply));
        });
        Ok(())
    }
    fn start_compaction(&mut self, cmd: Value) -> Result<(), Error> {
        let instructions = cmd["customInstructions"].as_str().map(str::to_owned);
        self.start_compaction_inner(cmd, instructions, None)
    }
    fn start_extension_compaction(
        &mut self,
        options: Value,
        operation_id: Value,
    ) -> Result<(), Error> {
        let instructions = options["customInstructions"].as_str().map(str::to_owned);
        self.start_compaction_inner(Value::Null, instructions, Some(operation_id))
    }
    fn start_compaction_inner(
        &mut self,
        cmd: Value,
        instructions: Option<String>,
        operation_id: Option<Value>,
    ) -> Result<(), Error> {
        let Some(mut agent) = self.agent.take() else {
            if operation_id.is_some() {
                let message = if self.pending_compact.is_some() {
                    "Compaction in progress"
                } else {
                    "Wait for the current response to finish before compacting."
                };
                return Err(message.into());
            }
            if self.pending_compact.is_some() {
                return write(response(&cmd, Err("Compaction in progress".into())));
            }
            self.pending_compact = Some(cmd);
            self.cancel.abort();
            return Ok(());
        };
        self.active = Some(crate::agent::ActiveRun::begin(&mut agent));
        self.state["isCompacting"] = true.into();
        self.cancel = Default::default();
        let cancel = self.cancel.clone();
        let tx = self.sender.clone();
        write(object! {"type":"compaction_start",reason:"manual"})?;
        let mut sink = Events::new(true);
        sink.channel = Some(tx.clone());
        sink.cancel = cancel;
        sink.queue = Some(self.queue.clone());
        thread::spawn(move || {
            let result = agent.compact(instructions.as_deref(), &sink);
            let _ = tx.send(Input::Compacted(agent, cmd, result, operation_id));
        });
        Ok(())
    }
    fn prepare_switch(&mut self, cmd: &Value) -> Result<Option<Replacement>, Error> {
        let path = if cmd["type"] == "switch_session" {
            Some(cmd["sessionPath"].as_str().ok_or("Expected sessionPath")?)
        } else {
            None
        };
        if self.before_switch_hook
            && self.dispatch_session_hook(Agent::before_switch(path.map(std::path::Path::new)))?["cancel"]
                == true
        {
            return Ok(None);
        }
        let (session, reason) = if let Some(path) = path {
            let session = Session::open_or_create_at(path).map_err(|error| -> Error {
                match error.downcast_ref::<std::io::Error>() {
                    Some(_) => format!("{path}: {error}").into(),
                    None => error,
                }
            })?;
            session.workspace()?;
            (session, "resume")
        } else {
            let parent = cmd["parentSession"].as_str().filter(|s| !s.is_empty());
            (
                Session::successor(&self.shell.cwd, self.session_dir.as_deref(), parent)?,
                "new",
            )
        };
        Ok(Some(Replacement {
            session,
            reason,
            selected_text: None,
        }))
    }

    fn prepare_fork(&mut self, cmd: &Value) -> Result<Option<Replacement>, Error> {
        let clone = cmd["type"] == "clone";
        let entry_id = if clone {
            let leaf = &self.leaf;
            if leaf.is_null() || *leaf == false || *leaf == "" || leaf.as_f64() == Some(0.0) {
                return Err("Cannot clone session: no current entry selected".into());
            }
            leaf.clone()
        } else {
            cmd["entryId"].clone()
        };
        let position = cmd["position"]
            .as_str()
            .unwrap_or(if clone { "at" } else { "before" });
        if !matches!(position, "before" | "at") {
            return Err("fork position must be \"before\" or \"at\"".into());
        }
        let mut event = Agent::before_fork(entry_id.as_str().unwrap_or(""), position == "at");
        event["entryId"] = entry_id.clone();
        if self.before_fork_hook && self.dispatch_session_hook(event)?["cancel"] == true {
            return Ok(None);
        }
        let (target, selected_text) = if position == "at" {
            (Some(entry_id), None)
        } else {
            let entry = self
                .entries
                .iter()
                .rfind(|entry| entry.has_key("id") && entry["id"] == entry_id)
                .filter(|entry| entry["type"] == "message" && entry["message"]["role"] == "user")
                .ok_or("Invalid entry ID for forking")?;
            let parent = entry["parentId"].clone();
            let parent = (!parent.is_null()
                && parent != false
                && parent != ""
                && parent.as_f64() != Some(0.0))
            .then_some(parent);
            let text = crate::session_message::user_text(&entry["message"]);
            (parent, Some(text))
        };
        let file = self.state["sessionFile"].as_str().map(std::path::Path::new);
        let session = Session::branch_from_value(
            &self.shell.cwd,
            &self.entries,
            file,
            target,
            self.session_dir.as_deref(),
        )?;
        Ok(Some(Replacement {
            session,
            reason: "fork",
            selected_text,
        }))
    }

    fn request_session_switch(&mut self, cmd: &Value) -> Result<(), Error> {
        let target = if matches!(cmd["type"].as_str(), Some("clone" | "fork")) {
            self.prepare_fork(cmd)?
        } else {
            self.prepare_switch(cmd)?
        };
        let Some(target) = target else {
            return write(response(cmd, Ok(Some(object! {cancelled:true}))));
        };
        if self.agent.is_none() {
            // The outgoing worker owns its session until the aborted turn and
            // tool results have been recorded. Keep servicing its events.
            if let Some(compact) = self.pending_compact.take() {
                write(response(&compact, Err("Compaction cancelled".into())))?;
            }
            self.pending_switches.push_back((cmd.clone(), target));
            // Pi queues a fork/switch behind a running compaction instead of
            // cancelling it (#9178); an active turn or tree navigation is aborted.
            if self.state["isCompacting"] != true || self.navigating {
                self.cancel.abort();
            }
            return Ok(());
        }
        self.finish_session_switch(cmd, target)
    }

    fn finish_session_switch(&mut self, cmd: &Value, target: Replacement) -> Result<(), Error> {
        self.replace(target.session, target.reason)?;
        let mut result = object! {cancelled:false};
        if let Some(text) = target.selected_text {
            result["text"] = text.into();
        }
        write(response(cmd, Ok(Some(result))))
    }
    fn context_window(&self) -> Option<u64> {
        crate::context::model_window_from_messages(
            &self.state["model"],
            self.messages.iter().rev(),
            &self.prompt_resources.providers,
        )
    }
    fn command_context(&self) -> Value {
        let leaf = self
            .agent
            .as_ref()
            .and_then(|agent| agent.session.as_ref())
            .map(Session::leaf_id)
            .or_else(|| (!self.leaf.is_null()).then_some(&self.leaf));
        object! {mode:"rpc",header:self.header.clone(),entries:self.entries.clone(),leafId:leaf.cloned().unwrap_or(Value::Null),
        projection:crate::session_message::extension_projection(&self.entries,leaf,self.context_window()),labels:crate::session::resolved_labels(&self.entries),
        file:self.state["sessionFile"].clone(),sessionName:self.state["sessionName"].clone(),
        model:self.state["model"].clone(),thinkingLevel:self.state["thinkingLevel"].clone(),systemPrompt:self.system_prompt.clone(),busy:self.state["isStreaming"] == true || self.state["isCompacting"] == true,pending:self.state()["pendingMessageCount"].as_usize().unwrap_or(0)>0,trusted:self.prompt_resources.trusted,
        systemPromptOptions:self.agent.as_ref().map(|agent| agent.system_prompt_options_public()).unwrap_or_else(|| object!{cwd:self.shell.cwd.to_string_lossy().as_ref(),sections:Value::new_object(),selectedTools:Value::new_array(),toolSnippets:Value::new_object(),toolGuidelines:Value::new_object(),promptGuidelines:Value::new_array()})}
    }
    fn extension_command(&mut self, cmd: &Value) -> Result<bool, Error> {
        if !matches!(cmd["type"].as_str(), Some("prompt" | "steer" | "follow_up")) {
            return Ok(false);
        }
        if let Some(args) = cmd["message"].as_str().and_then(|text| {
            self.extension_commands
                .resolve(text)
                .is_none()
                .then(|| crate::mcp::command_arguments(text))
                .flatten()
        }) && let Some(status) = self.mcp_status.clone()
        {
            if cmd["type"] == "prompt" {
                let (level, message) = if let Some(agent) = &mut self.agent {
                    let result = agent.mcp_command(args, &Events::new(true))?;
                    self.mcp_status = agent.mcp_status();
                    let (prompt, tools) = agent.export_context();
                    self.system_prompt = prompt.clone();
                    self.tools = tools.clone();
                    self.sync_entries();
                    result.unwrap_or(("info", status))
                } else if args.is_empty() {
                    ("info", status)
                } else {
                    (
                        "warning",
                        "Wait for the current turn to finish before managing MCP servers.".into(),
                    )
                };
                write(
                    object! {"type":"extension_ui_request",id:crate::session::uuid()?,
                    method:"notify",message:message,notifyType:level},
                )?;
                write(response(cmd, Ok(Some(object! {disposition:"handled"}))))?;
            } else {
                write(response(cmd, Err("Extension command \"/mcp\" cannot be queued. Use prompt() or execute the command when not streaming.".into())))?;
            }
            return Ok(true);
        }
        let llama_command = self
            .extension_commands
            .llama_command
            .as_deref()
            .unwrap_or("llama");
        if self.prompt_resources.providers.llama
            && cmd["message"].as_str().is_some_and(|s| {
                s.strip_prefix('/')
                    .and_then(|command| command.split(' ').next())
                    == Some(llama_command)
                    && self.extension_commands.resolve(s).is_none()
            })
        {
            if cmd["type"] == "prompt" {
                write(
                    object! {"type":"extension_ui_request",id:crate::session::uuid()?,method:"notify",message:"/llama is available in interactive mode",notifyType:"warning"},
                )?;
                write(response(cmd, Ok(Some(object! {disposition:"handled"}))))?;
            } else {
                write(response(cmd,Err(format!("Extension command \"/{llama_command}\" cannot be queued. Use prompt() or execute the command when not streaming.").into())))?
            }
            return Ok(true);
        }
        let Some((name, args)) = cmd["message"]
            .as_str()
            .and_then(|text| self.extension_commands.resolve(text))
        else {
            return Ok(false);
        };
        if cmd["type"] != "prompt" {
            write(response(cmd,Err(format!("Extension command \"/{name}\" cannot be queued. Use prompt() or execute the command when not streaming.").into())))?;
            return Ok(true);
        }
        self.run_extension(
            cmd.clone(),
            ExtensionRequest::Command(name.to_owned(), args.to_owned()),
        );
        Ok(true)
    }
    fn dispatch_prompt(&mut self, cmd: Value) -> Result<(), Error> {
        let builtin = cmd["message"].as_str().and_then(|text| {
            let commands: Vec<Value> = (self.extension_commands.entries.iter())
                .chain(&self.prompt_resources.templates.commands)
                .chain(&self.prompt_resources.skills.commands)
                .cloned()
                .collect();
            crate::editor_completion::builtin_in(text, &commands)
        });
        if let Some(name) = builtin {
            let said = crate::editor_completion::terminal_only(name, true);
            return write(response(&cmd, Err(said.into())));
        }
        let navigation_prompt = cmd["type"] == "prompt"
            && self.agent.is_none()
            && self.navigating
            && self.state["isStreaming"] != true
            && self
                .active
                .as_ref()
                .is_some_and(|run| run.preflight_turns.is_some());
        // An accepted prompt still being prepared counts as running: a second one is
        // refused or queued by `command`, like one that arrives once it streams.
        let may_compete = self.pending_prompt.is_none() || self.preflight_dialog;
        if cmd["type"] == "prompt"
            && (self.agent.is_some()
                || (may_compete
                    && (navigation_prompt
                        || (self.state["isStreaming"] != true
                            && self.state["isCompacting"] != true
                            && self
                                .active
                                .as_ref()
                                .is_some_and(|run| run.preflight_turns.is_some())))))
        {
            if navigation_prompt && self.pending_prompt.is_none() {
                // Inference acknowledges this when PromptStarted arrives;
                // NavigationPromptFinished delivers failures raised before that.
                // A later queued prompt is acknowledged by its preflight turn.
                self.pending_prompt = Some(cmd.clone());
            }
            if let Err(e) = input_prompt(&cmd).and_then(|prompt| {
                self.start_or_queue_input(PreflightInput {
                    request: Some(cmd.clone()),
                    input: StartedInput::User(prompt, true),
                })
            }) {
                if navigation_prompt {
                    self.pending_prompt = None;
                }
                write(response(&cmd, Err(e)))?
            }
            return Ok(());
        }
        let result = self.command(&cmd);
        write(response(&cmd, result))
    }

    fn intercept_input(&mut self, cmd: Value) {
        let mut event = object! {"type":"input",source:"rpc",text:cmd["message"].clone()};
        if cmd.has_key("images") {
            event["images"] = cmd["images"].clone();
        }
        if self.state["isStreaming"] == true {
            let behavior = match cmd["type"].as_str() {
                Some("steer") => Some("steer"),
                Some("follow_up") => Some("followUp"),
                _ => cmd["streamingBehavior"].as_str(),
            };
            if let Some(behavior) = behavior {
                event["streamingBehavior"] = behavior.into();
            }
        }
        self.run_extension(cmd, ExtensionRequest::Input(event));
    }

    fn close_command_input(&mut self) {
        self.stdin_closed = true;
        // The JS process may still be delivering operations issued synchronously
        // by a command whose input line preceded EOF.
        for (seq, cancel) in &self.active_commands {
            if !self.dispatching_commands.contains(seq) {
                cancel.abort();
            }
        }
    }

    fn run_extension(&mut self, cmd: Value, request: ExtensionRequest) {
        let context = self.command_context();
        let operation = self.cancel.clone();
        let commands = self.extension_commands.clone();
        let tx = self.sender.clone();
        self.command_seq += 1;
        let seq = self.command_seq;
        let cancel = Cancellation::default();
        self.active_commands.insert(seq, cancel.clone());
        if matches!(&request, ExtensionRequest::Command(..)) {
            self.dispatching_commands.insert(seq);
        }
        thread::spawn(move || {
            let update = |event: Value| {
                if event["type"] == "extension_abort" {
                    operation.abort();
                    return Ok(());
                }
                let message = if event["type"] == "rpc_command_dispatched" {
                    Input::CommandDispatched(seq)
                } else if event["type"] == "extension_shutdown" {
                    Input::ExtensionShutdown(seq)
                } else if event["type"] == "wait_for_idle" {
                    Input::WaitForIdle(seq, event["id"].clone())
                } else {
                    Input::Event(event)
                };
                tx.send(message).map_err(|_| "RPC server closed".into())
            };
            let mut select_session = |request| {
                let (reply, response) = mpsc::channel();
                tx.send(Input::ExtensionSelection(seq, request, reply))
                    .map_err(|_| "RPC server closed")?;
                response.recv()?.map_err(Into::into)
            };
            let done = match request {
                ExtensionRequest::Command(name, args) => Input::ExtensionDone(
                    seq,
                    cmd,
                    commands
                        .invoke(&name, &args, context, &cancel, update, &mut select_session)
                        .map_err(|e| e.to_string()),
                ),
                ExtensionRequest::Input(event) => Input::PromptIntercepted(
                    seq,
                    cmd,
                    commands
                        .input(event, context, &cancel, update, &mut select_session)
                        .map_err(|e| e.to_string()),
                ),
                ExtensionRequest::UserMessage(event, options) => Input::ExtensionUserIntercepted(
                    seq,
                    options,
                    commands
                        .input(event, context, &cancel, update, &mut select_session)
                        .map_err(|e| e.to_string()),
                ),
                ExtensionRequest::InterruptedPreflight(report_error) => {
                    let result = commands.lifecycle_with_session_actions(
                        object! {"type":"agent_settled"},
                        context,
                        &cancel,
                        update,
                        &mut select_session,
                    );
                    if let Err(error) = result
                        && !cancel.aborted()
                    {
                        eprintln!("{error}");
                    }
                    Input::InterruptedPreflightSettled(seq, report_error)
                }
            };
            let _ = tx.send(done);
        });
    }

    fn interrupt_preflight(
        &mut self,
        completion: PreflightCompletion,
        acknowledged: bool,
        armed_before_start: bool,
    ) -> Result<bool, Error> {
        if completion.suppressed.load(Ordering::Acquire) {
            return Ok(false);
        }
        // The primary RPC prompt reached its hook while a follow-up already owned
        // inference. If the winner has already ended, let this prompt start its
        // own turn. Otherwise the active turn absorbs it: acknowledge it once and
        // discard it, exactly as Pi does while a request is held or in flight.
        if !armed_before_start
            && !completion.nested
            && self.preflight_inference
            && self.preflight_ended
        {
            return Ok(false);
        }
        if completion.arbitrated && !self.preflight_inference {
            // The competing turn already settled: acknowledge the prompt so
            // it can still start its own inference, without discarding it.
            if self.preflight_streamed {
                let cmd = if completion.nested {
                    completion.request.clone()
                } else {
                    self.pending_prompt.take()
                };
                if let Some(cmd) = cmd {
                    write(response(&cmd, Ok(Some(object! {disposition:"started"}))))?;
                }
            }
            return Ok(false);
        }
        if !self.preflight_inference {
            return Ok(false);
        }
        completion.discarded.store(true, Ordering::Release);
        let cmd = if completion.nested {
            completion.request
        } else {
            self.pending_prompt.take()
        };
        let report_error = cmd.is_none() && !acknowledged;
        if let Some(cmd) = cmd {
            write(response(&cmd, Ok(Some(object! {disposition:"started"}))))?;
        }
        self.state["isStreaming"] = false.into();
        if self.listens("agent_settled") {
            self.interrupted_settlements += 1;
            self.run_extension(
                Value::Null,
                ExtensionRequest::InterruptedPreflight(report_error),
            );
            Ok(false)
        } else {
            write(object! {"type":"agent_settled"})?;
            Ok(report_error)
        }
    }

    /// An accepted prompt that then failed (the session cannot be saved, the extension
    /// host is gone): Pi's clients read that from an assistant message. It is not stored.
    fn write_prompt_failure(&self, error: &str) -> Result<(), Error> {
        let model = &self.state["model"];
        let message = object! {role:"assistant",content:[],api:model["api"].clone(),
            provider:model["provider"].clone(),model:model["id"].clone(),
            usage:{input:0,output:0,cacheRead:0,cacheWrite:0,totalTokens:0,
                cost:{input:0,output:0,cacheRead:0,cacheWrite:0,total:0}},
            stopReason:"error",errorMessage:error,timestamp:crate::session::millis()};
        write(object! {"type":"message_start",message:message.clone()})?;
        write(object! {"type":"message_end",message:message})
    }
    fn write_preflight_collision() -> Result<(), Error> {
        write(
            object! {"type":"extension_error",extensionPath:"<runtime>",event:"send_user_message",
            error:crate::agent::PROMPT_IN_PROGRESS},
        )
    }
    fn write_history(&self, cmd: &Value) -> Result<(), Error> {
        let kind = cmd["type"].as_str().unwrap();
        let entries = if kind == "get_entries" && cmd.has_key("since") {
            let since = &cmd["since"];
            let Some(index) = self
                .entries
                .iter()
                .position(|e| e["id"] == *since)
            else {
                return write(response(
                    cmd,
                    Err(format!("Entry not found: {}", js_field(cmd, "since")).into()),
                ));
            };
            &self.entries[index + 1..]
        } else {
            &self.entries
        };
        // Stream borrowed history into a single JSONL frame. Sessions can contain
        // large tool outputs or images, which do not need a second in-memory copy.
        let mut out = output::frame();
        out.write_all(br#"{"type":"response","success":true,"command":"#)?;
        cmd["type"].write(&mut *out)?;
        if cmd.has_key("id") {
            out.write_all(br#","id":"#)?;
            cmd["id"].write(&mut *out)?;
        }
        out.write_all(br#","data":{"#)?;
        if kind != "get_messages" {
            out.write_all(br#""leafId":"#)?;
            self.leaf.write(&mut *out)?;
            out.write_all(b",")?;
        }
        if kind == "get_tree" {
            out.write_all(br#""tree":"#)?;
            crate::session_tree::write(entries, &mut *out)?;
        } else {
            let values = if kind == "get_messages" {
                out.write_all(br#""messages":["#)?;
                &self.messages[..]
            } else {
                out.write_all(br#""entries":["#)?;
                entries
            };
            for (index, value) in values.iter().enumerate() {
                if index != 0 {
                    out.write_all(b",")?;
                }
                value.write(&mut *out)?;
            }
            out.write_all(b"]")?;
        }
        out.write_all(b"}}\n")?;
        out.flush()?;
        Ok(())
    }
    fn line(&mut self, line: &str) -> Result<(), Error> {
        let cmd = match json::parse(line) {
            Ok(v) => v,
            Err(e) => {
                return write(response(
                    &object! {"type":"parse"},
                    Err(format!("Failed to parse command: {e}").into()),
                ));
            }
        };
        if self.is_settling() && cmd["type"] == "prompt" {
            self.settled_prompts.push_back(SettledPrompt::Rpc(cmd));
            return Ok(());
        }
        self.handle_command(cmd)
    }

    fn handle_command(&mut self, cmd: Value) -> Result<(), Error> {
        if self.extension_command(&cmd)? {
            return Ok(());
        }
        if matches!(
            cmd["type"].as_str(),
            Some("get_tree" | "get_entries" | "get_messages")
        ) {
            return self.write_history(&cmd);
        }
        if matches!(
            cmd["type"].as_str(),
            Some("new_session" | "switch_session" | "clone" | "fork")
        ) {
            if let Err(e) = self.request_session_switch(&cmd) {
                write(response(&cmd, Err(e)))?;
            }
            return Ok(());
        }
        if cmd["type"] == "compact" {
            return self.start_compaction(cmd);
        }
        if cmd["type"] == "prompt"
            && self.state["isCompacting"] == true
            && self.state["isStreaming"] != true
            && self.pending_prompt.is_none()
            && !self.navigating
        {
            return write(response(
                &cmd,
                Err(crate::compaction::MANUAL_PROMPT_BLOCKED.into()),
            ));
        }
        if cmd["type"] == "bash" {
            if let Err(e) = self.bash(cmd.clone()) {
                write(response(&cmd, Err(e)))?
            }
            return Ok(());
        }
        if cmd["type"] == "abort_bash" {
            for (cancel, _) in self.bash.values() {
                cancel.abort()
            }
            return write(response(&cmd, Ok(None)));
        }
        if cmd["type"] == "extension_ui_response" {
            self.preflight_dialog = false;
            return self.extension_commands.ui_response(&cmd);
        }
        if matches!(cmd["type"].as_str(), Some("prompt" | "steer" | "follow_up")) {
            if self.extension_commands.intercepts_input && cmd["message"].is_string() {
                self.intercept_input(cmd);
                return Ok(());
            }
            return self.dispatch_prompt(cmd);
        }
        if cmd["type"] == "abort" && !self.active_commands.is_empty() {
            self.extension_commands.end_if_blocked();
        }
        if cmd["type"] == "abort" && self.agent.is_none() && !self.is_settling() {
            self.cancel.abort();
            self.subagents.abort_all();
            self.abort_responses.push(cmd);
            return Ok(());
        }
        let result = self.command(&cmd);
        write(response(&cmd, result))
    }
}

pub fn run(args: Args, mut agent: Agent) -> Result<(), Error> {
    // A delegated child whose parent has a user asks there instead of refusing.
    if ["TYPO_SUBAGENT_ID", crate::subagent::ask::ENV_SUBAGENT_ASK]
        .iter()
        .all(|key| std::env::var_os(key).is_some())
    {
        agent.set_permission_prompter(Some(crate::subagent::ask::child_prompter()));
    }
    #[cfg(unix)]
    let stdout_flags = output::StdoutFlags::nonblocking()?;
    let (tx, rx) = mpsc::sync_channel(64);
    let mut s = Server {
        scope: Vec::new(),
        active: None,
        prompt_resources: agent.prompt_resources.clone(),
        shell: Default::default(),
        auto_compaction: agent.settings.auto_compaction.clone(),
        retry: agent.settings.retry.clone(),
        args,
        subagents: agent.subagents.clone(),
        agent: None,
        sender: tx.clone(),
        receiver: rx,
        deferred: VecDeque::new(),
        session_hook_results: Default::default(),
        startup_active: true,
        stdin_closed: false,
        shutdown_requested: false,
        shutdown_requester: None,
        cancel: Default::default(),
        queue: Default::default(),
        state: Value::Null,
        messages: vec![],
        entries: vec![],
        leaf: Value::Null,
        commands: vec![],
        mcp_status: None,
        extension_commands: Default::default(),
        active_commands: Default::default(),
        dispatching_commands: Default::default(),
        command_seq: 0,
        idle_waiters: Vec::new(),
        header: Value::Null,
        session_dir: None,
        relative_session_file: false,
        system_prompt: Value::Null,
        theme: None,
        theme_files: Default::default(),
        tools: Value::Null,
        settling: false,
        arbitrate_original: false,
        preflight_inference: false,
        preflight_streamed: false,
        preflight_agent_started: false,
        preflight_ended: false,
        armed_discards: VecDeque::new(),
        interrupted_settlements: 0,
        settled_prompts: VecDeque::new(),
        settled_command: None,
        abort_responses: vec![],
        bash: Default::default(),
        bash_seq: 0,
        pending_bash: vec![],
        idle_history_recorded: false,
        pending_compact: None,
        pending_prompt: None,
        preflight_dialog: false,
        user_bash_hook: false,
        before_switch_hook: false,
        before_fork_hook: false,
        pending_switches: VecDeque::new(),
        navigating: false,
        navigation_reply: None,
        navigation_replied: false,
    };
    s.bind(Box::new(agent))?;
    s.watch_subagents();
    s.relative_session_file = s.args.relative_session_dir.is_some()
        && s.state["sessionFile"].as_str().is_some_and(|path| {
            s.args.fork.is_some()
                || (s.args.session.is_none() && !std::path::Path::new(path).is_file())
        });
    if s.session_dir.is_some()
        && s.args
            .session_dir
            .as_ref()
            .is_some_and(|dir| !dir.is_empty())
    {
        let directory = Session::directory(&s.args, &s.shell.cwd.to_string_lossy())?;
        std::fs::create_dir_all(&directory)?;
        s.session_dir = Some(directory);
    }
    thread::spawn(move || {
        let mut input = io::stdin().lock();
        let mut bytes = Vec::new();
        loop {
            match input.read_until(b'\n', &mut bytes) {
                Ok(0) if bytes.is_empty() => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                // A supervisor may attach both stdin and stdout to the same
                // socket. Nonblocking stdout then also makes stdin nonblocking.
                #[cfg(unix)]
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    use rustix::event::{PollFd, PollFlags, poll};
                    match poll(&mut [PollFd::new(&input, PollFlags::IN)], None) {
                        Ok(_) | Err(rustix::io::Errno::INTR) => continue,
                        Err(_) => break,
                    }
                }
                Err(_) => break,
                Ok(_) => {}
            }
            let line = bytes.strip_suffix(b"\n").unwrap_or(&bytes);
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            // Pi's UTF-8 stream decoder replaces malformed bytes within each record.
            let line = String::from_utf8_lossy(line).into_owned();
            // Answered here: the server loop is busy with the turn that asked.
            if crate::subagent::ask::deliver(&line) {
                bytes.clear();
                continue;
            }
            if tx.send(Input::Line(line)).is_err() {
                return;
            }
            bytes.clear();
        }
        crate::subagent::ask::parent_gone();
        let _ = tx.send(Input::Eof);
    });
    s.session_hook(object! {"type":"session_start",reason:"startup"})?;
    s.discover_resources("startup")?;
    s.startup_active = false;
    if let Some(agent) = &s.agent {
        agent.warn_unknown_tools(&s.args);
    }
    #[cfg(unix)]
    let signals = {
        use signal_hook::consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM};
        use std::sync::atomic::Ordering;
        let sender = s.sender.clone();
        crate::stop_on_signals("typo-rpc-signals", &[SIGTERM, SIGHUP, SIGINT, SIGQUIT], move |signal| {
            let first = output::EXIT_SIGNAL.swap(signal, Ordering::SeqCst) == 0;
            if first {
                // The queue may be full, and this thread has to see a second signal.
                let sender = sender.clone();
                thread::spawn(move || {
                    let _ = sender.send(Input::Eof);
                });
            }
            first
        })?
    };
    let detached_subagent =
        std::env::var_os("TYPO_SUBAGENT_DETACHED").is_some_and(|v| v == "1");
    DETACHED_SUBAGENT.store(detached_subagent, Ordering::Relaxed);
    let result_file = std::env::var_os("TYPO_SUBAGENT_RESULT_FILE")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from);
    let mut detached_stdin_eof = false;
    let mut detached_last_text = String::new();
    // Why the last reply failed: the run's own error leaves this to the message.
    let mut detached_failure: Option<String> = None;
    let mut turn_limit = crate::subagent::TurnLimit::new(
        std::env::var(crate::subagent::ENV_SUBAGENT_MAX_TURNS).ok().and_then(|v| v.parse().ok()),
    );
    let mut cut_off = None;
    let mut detached_in_tokens = 0u64;
    let mut detached_out_tokens = 0u64;
    let mut detached_total_tokens = 0u64;
    let mut detached_cost = 0.0f64;
    let mut eof = false;
    loop {
        if s.shutdown_requested
            && s.agent.is_some()
            && !s
                .shutdown_requester
                .is_some_and(|seq| s.active_commands.contains_key(&seq))
        {
            for cancel in s.active_commands.values() {
                cancel.abort();
            }
            for (cancel, _) in s.bash.values() {
                cancel.abort();
            }
            if s.bash.is_empty() && s.active_commands.is_empty() {
                break;
            }
        }
        if !eof && CLIENT_GONE.load(Ordering::Relaxed) {
            crate::subagent::ask::parent_gone();
            s.deferred.push_front(Input::Eof);
        }
        let input = match s.deferred.pop_front() {
            Some(input) => input,
            None => s.receiver.recv()?,
        };
        match input {
            Input::SessionUpdate(_)
            | Input::SessionHookDone(_, _)
            | Input::SessionHookAction(_, _) => {
                unreachable!("session hooks drain their own events")
            }
            Input::CacheWarmed => {
                if let Some(agent) = s.agent.as_deref_mut() {
                    for entry in agent.drain_cache_warms() {
                        s.append_observed_entry(entry.clone());
                        write(object! {"type":"entry_appended",entry:entry})?;
                    }
                }
            }
            Input::Line(line) if !eof && !output::shutting_down() => s.line(&line)?,
            Input::Line(_) => {}
            Input::ExtensionShutdown(seq) => {
                s.shutdown_requested = true;
                s.shutdown_requester.get_or_insert(seq);
            }
            Input::Event(e) if e["type"] == "extension_shutdown" => s.shutdown_requested = true,
            Input::Event(e) if e["type"] == "session_info_changed" => {
                s.publish_session_name(e["name"].clone())?;
            }
            Input::Event(mut e) => {
                if e["type"] == "compaction_start" {
                    s.state["isCompacting"] = true.into();
                } else if e["type"] == "compaction_end" {
                    s.state["isCompacting"] = false.into();
                }
                if e["type"] == "extension_ui_request"
                    && matches!(e["method"].as_str(), Some("select" | "confirm" | "input" | "editor"))
                {
                    s.preflight_dialog = true;
                }
                if e["type"] == "compaction_end" && result_file.is_some() {
                    let u = &e["result"]["usage"];
                    detached_in_tokens += u["input"].as_u64().unwrap_or(0);
                    detached_out_tokens += u["output"].as_u64().unwrap_or(0);
                    detached_total_tokens += u["totalTokens"].as_u64().unwrap_or(0);
                    detached_cost += u["cost"]["total"].as_f64().unwrap_or(0.0);
                }
                // With the parent there, it counts and stops the child itself.
                if result_file.is_some()
                    && let Some(max) = turn_limit.reached(&e)
                    && detached_stdin_eof
                {
                    cut_off = Some(max);
                    s.cancel.abort();
                }
                if e["type"] == "message_end" {
                    if result_file.is_some() && e["message"]["role"] == "assistant" {
                        let reply = &e["message"];
                        detached_failure = reply["errorMessage"].as_str().filter(|m| !m.is_empty()).map(str::to_owned).or_else(|| {
                            matches!(reply["stopReason"].as_str(), Some("error" | "aborted"))
                                .then(|| "Subagent stopped before finishing".to_owned())
                        });
                        let mut text = String::new();
                        for part in e["message"]["content"].members() {
                            if part["type"] == "text"
                                && let Some(t) = part["text"].as_str()
                            {
                                text.push_str(t);
                            }
                        }
                        if !text.is_empty() {
                            detached_last_text = text;
                        }
                        let u = &e["message"]["usage"];
                        if u.is_object() {
                            detached_in_tokens += u["input"].as_u64().unwrap_or(0);
                            detached_out_tokens += u["output"].as_u64().unwrap_or(0);
                            detached_total_tokens += u["totalTokens"].as_u64().unwrap_or(0);
                            detached_cost += u["cost"]["total"].as_f64().unwrap_or(0.0);
                        }
                    }
                    s.messages.push(e["message"].clone())
                }
                if e["type"] == "agent_end" && !e.has_key("willRetry") {
                    e["willRetry"] = false.into();
                }
                if e["type"] == "agent_end"
                    && s.preflight_inference
                    && !e["willRetry"].as_bool().unwrap_or(false)
                {
                    s.preflight_ended = true;
                }
                let is_agent_start = e["type"] == "agent_start";
                // An intercepted extension prompt yields to input handlers before
                // inference. When the original RPC preflight has already finished,
                // its acceptance is visible before the nested turn starts.
                let mut acknowledged_original = false;
                if is_agent_start
                    && s.preflight_inference
                    && s.armed_discards.iter().any(|candidate| {
                        candidate.acknowledge_before_start && !candidate.suppressed.load(Ordering::Acquire)
                    })
                    && let Some(cmd) = s.pending_prompt.take()
                {
                    write(response(&cmd, Ok(Some(object! {disposition:"started"}))))?;
                    acknowledged_original = true;
                }
                write(e)?;
                if is_agent_start && s.preflight_inference {
                    s.preflight_agent_started = true;
                    let mut collisions = 0;
                    while let Some(completion) = s.armed_discards.pop_front() {
                        let acknowledged = acknowledged_original && !completion.nested;
                        collisions += usize::from(s.interrupt_preflight(completion, acknowledged, true)?);
                    }
                    // Rejection handlers run after the ready prompts settle.
                    for _ in 0..collisions {
                        Server::write_preflight_collision()?;
                    }
                }
            }
            Input::Entry(entry, context) => {
                if let Some((prompt, tools, emitted)) = context {
                    s.system_prompt = prompt;
                    s.tools = tools;
                    if !emitted {
                        s.messages.push(entry["message"].clone());
                    }
                }
                if s.active.is_some() {
                    s.sync_entries();
                } else {
                    s.append_observed_entry(entry);
                }
            }
            Input::Projection(entry, messages) => {
                if s.active.is_some() {
                    s.sync_entries();
                } else {
                    s.append_observed_entry(entry);
                }
                if s.idle_history_recorded {
                    s.reproject_messages()?;
                } else {
                    s.messages = messages;
                }
            }
            Input::ExtensionSelectionChanged(connection, thinking_event) => {
                s.sync_entries();
                s.state["model"] = connection.description();
                if s.state["thinkingLevel"] != connection.thinking {
                    s.state["thinkingLevel"] = connection.thinking.into();
                    write(object! {"type":"thinking_level_changed",level:connection.thinking})?;
                }
                if let Some(active) = &mut s.active {
                    active.sync_extension_model(*connection);
                }
                if let Some(event) = thinking_event {
                    s.notify_session(event)?;
                }
            }
            Input::ExtensionSelection(seq, request, reply) => {
                let active = s
                    .active_commands
                    .get(&seq)
                    .is_some_and(|cancel| !cancel.aborted());
                if !active {
                    let _ = reply.send(Err("Extension command cancelled".into()));
                } else if let crate::extensions::SessionAction::NavigateTree {
                    target_id,
                    options,
                } = request
                {
                    if let Err(error) = s.start_tree_navigation(target_id, options, reply.clone()) {
                        let _ = reply.send(Err(error.to_string()));
                    }
                } else if let crate::extensions::SessionAction::Compact {
                    options,
                    operation_id,
                } = request
                {
                    let result = s
                        .start_extension_compaction(options, operation_id)
                        .map(|()| object! {"__piPending":true})
                        .map_err(|error| error.to_string());
                    let _ = reply.send(result);
                } else {
                    let result = s
                        .apply_extension_action_on(Some(seq), request)
                        .map_err(|error| error.to_string());
                    let _ = reply.send(result);
                }
            }
            Input::BashUpdate(seq, event) => {
                if s.bash.contains_key(&seq) {
                    write(event)?;
                }
            }
            Input::BashDone(seq, cmd, result) => {
                s.finish_bash(seq, cmd, result)?;
            }
            Input::TreeNavigated(mut agent, result, reply) => {
                agent.finish_rpc_run();
                s.active = None;
                s.agent = Some(agent);
                s.state["isCompacting"] = false.into();
                s.navigating = false;
                s.navigation_reply = None;
                let replied = std::mem::take(&mut s.navigation_replied);
                let result = (|| -> Result<Value, Error> {
                    let agent = s.agent.as_mut().unwrap();
                    if std::mem::take(&mut s.idle_history_recorded) {
                        agent.rebuild_session_history()?;
                    }
                    let session = agent.session.as_ref().ok_or("Missing session")?;
                    s.entries = session.transcript.clone();
                    s.leaf = session.leaf_id().clone();
                    s.messages = session.projected_messages()?;
                    let mut result = result?;
                    result["__piSessionContext"] = s.command_context();
                    Ok(result)
                })();
                if !replied {
                    let _ = reply.send(result.map_err(|error| error.to_string()));
                }
                s.flush_pending_bash();
                if let Some(pending) = s.pending_compact.take() {
                    if eof {
                        // Every command is answered, also one that can no longer run.
                        write(response(&pending, Err("Compaction cancelled".into())))?;
                    } else {
                        s.start_compaction(pending)?;
                    }
                }
            }
            Input::NavigationCommitted(result) => {
                // The summary is durable now even though the prompt the
                // navigation accepted still owns the agent. Publish the new
                // branch and settle the extension action like Pi does when its
                // summary promise resolves, leaving `isStreaming` to the turn.
                s.sync_entries();
                s.reproject_messages()?;
                s.state["isCompacting"] = false.into();
                s.navigating = false;
                if let Some(reply) = s.navigation_reply.take() {
                    s.navigation_replied = true;
                    let mut result = result;
                    result["__piSessionContext"] = s.command_context();
                    let _ = reply.send(Ok(result));
                }
            }
            Input::Compacted(mut agent, cmd, result, operation_id) => {
                s.sync_entries();
                agent.finish_rpc_run();
                s.active = None;
                let aborted = result.as_ref().is_err_and(|e| e.aborted(&s.cancel));
                let failed_event = result
                    .as_ref()
                    .err()
                    .map(|e| e.event("manual", aborted, false));
                let history_recorded = std::mem::take(&mut s.idle_history_recorded);
                if history_recorded {
                    agent.rebuild_session_history()?;
                }
                if result.is_ok() || history_recorded {
                    let session = agent.session.as_ref().unwrap();
                    s.entries = session.transcript.clone();
                    s.leaf = session.leaf_id().clone();
                    s.messages = session.projected_messages()?;
                }
                s.agent = Some(agent);
                s.state["isCompacting"] = false.into();
                s.flush_pending_bash();
                let mut event = object! {"type":"compaction_end",reason:"manual",aborted:aborted,willRetry:false};
                match &result {
                    Ok(data) => event["result"] = data.clone(),
                    Err(e) if !aborted => {
                        event["errorMessage"] = format!("Compaction failed: {e}").into()
                    }
                    _ => {}
                }
                write(event)?;
                if let Some(failed) = failed_event {
                    s.session_hook(failed)?;
                }
                if let Some(pending) = s.pending_compact.take() {
                    if eof {
                        // Every command is answered, also one that can no longer run.
                        write(response(&pending, Err("Compaction cancelled".into())))?;
                    } else {
                        s.start_compaction(pending)?;
                    }
                }
                let answer = result.as_ref().map(Clone::clone).map_err(|e| e.to_string());
                if !cmd.is_null() {
                    write(response(&cmd, result.map(Some).map_err(Into::into)))?;
                }
                if let Some(operation_id) = operation_id {
                    s.extension_commands
                        .respond_to_session_action_message(operation_id, answer)?;
                }
            }
            Input::PromptStarted(ready, preflight_turn, cmd) => {
                s.state["isStreaming"] = true.into();
                s.preflight_inference = preflight_turn || std::mem::take(&mut s.arbitrate_original);
                if s.preflight_inference {
                    s.preflight_streamed = true;
                    s.preflight_agent_started = false;
                    s.preflight_ended = false;
                } else {
                    s.preflight_streamed = false;
                    // This prompt started on its own, so a held arbitrated
                    // completion must not acknowledge it a second time.
                    s.armed_discards.clear();
                }
                let cmd = if preflight_turn {
                    cmd
                } else {
                    s.pending_prompt.take()
                };
                if let Some(cmd) = cmd {
                    write(response(&cmd, Ok(Some(object! {disposition:"started"}))))?;
                }
                let _ = ready.send(std::mem::take(&mut s.idle_history_recorded));
            }
            Input::PreflightHookCompleted(completion) => {
                if completion.suppressed.load(Ordering::Acquire) {
                    continue;
                }
                if completion.arbitrated
                    && ((!s.preflight_inference && !s.preflight_streamed)
                        || (s.preflight_inference && !s.preflight_agent_started))
                {
                    // Settle each losing prompt after the winning agent_start is visible.
                    s.armed_discards.push_back(completion);
                } else if s.interrupt_preflight(completion, false, false)? {
                    Server::write_preflight_collision()?;
                }
            }
            Input::ArmPreflightDiscard(completion) => {
                s.armed_discards.push_back(completion);
            }
            Input::ArbitrateOriginal => s.arbitrate_original = true,
            Input::FlushSettled(published) => {
                if s.state["isStreaming"] == true || s.settling || s.preflight_inference {
                    if s.preflight_inference {
                        s.preflight_inference = false;
                        s.state["isStreaming"] = false.into();
                    }
                    s.settling = false;
                    write(object! {"type":"agent_settled"})?;
                }
                let _ = published.send(());
            }
            Input::PreflightOperation(mut frame, operations) => {
                if let Some(id) = frame["cancelModelOperation"].as_u64() {
                    operations.cancel(id);
                    continue;
                }
                let operation = frame.remove("modelOperation");
                let id = operation["id"].clone();
                let Some(action) =
                    crate::extensions::SessionAction::from_operation(&operation, false)
                else {
                    if s.cancel.aborted() {
                        s.extension_commands.respond_to_session_action(
                            id,
                            Err("Extension operation aborted".into()),
                        )?;
                    } else {
                        s.extension_commands
                            .dispatch_model_operation(operation, &operations)?;
                    }
                    continue;
                };
                let failure_event = action.message_error_event();
                // Pi's appendEntry is a plain session write, also after an abort.
                let appends = matches!(action, crate::extensions::SessionAction::AppendEntry(_));
                let result = if s.cancel.aborted() && !appends {
                    Err("Extension operation aborted".into())
                } else {
                    s.apply_extension_action(action)
                };
                if let (Some(event), Err(error)) = (failure_event, &result)
                    && !s.cancel.aborted()
                {
                    write(
                        object! {"type":"extension_error",extensionPath:"<runtime>",event:event,error:error.to_string()},
                    )?;
                }
                s.extension_commands.respond_to_session_action(id, result)?;
            }
            Input::InterruptedPreflightSettled(seq, report_error) => {
                s.active_commands.remove(&seq);
                s.interrupted_settlements -= 1;
                write(object! {"type":"agent_settled"})?;
                if report_error {
                    Server::write_preflight_collision()?;
                }
            }
            Input::PreflightTurnFinished(error, ready) => {
                let started = s.preflight_inference || s.settling;
                s.preflight_inference = false;
                s.state["isStreaming"] = false.into();
                s.settling = false;
                s.flush_pending_bash();
                match error {
                    Some(PreflightFailure::Prompt(cmd, error)) => {
                        write(response(&cmd, Err(error.into())))?
                    }
                    Some(PreflightFailure::Extension(_, error))
                        if started && s.cancel.aborted() && error == "Request aborted" => {}
                    Some(PreflightFailure::Extension(event, error)) => write(
                        object! {"type":"extension_error",extensionPath:"<runtime>",event:event,error:error},
                    )?,
                    None => {}
                }
                if started {
                    write(object! {"type":"agent_settled"})?;
                }
                if !eof
                    && let Some(turns) = s
                        .active
                        .as_ref()
                        .and_then(|run| run.preflight_turns.as_ref())
                    && let Some(inbox) = &mut *turns.lock().unwrap()
                {
                    while matches!(s.settled_prompts.front(), Some(SettledPrompt::Started(_))) {
                        if let Some(SettledPrompt::Started(input)) = s.settled_prompts.pop_front() {
                            inbox.push_back(input);
                        }
                    }
                    if inbox.is_empty() && s.settled_prompts.is_empty() {
                        for (seq, id) in std::mem::take(&mut s.idle_waiters) {
                            s.resolve_idle_waiter(seq, id)?;
                        }
                    }
                }
                let _ = ready.send(());
            }
            Input::Settling => {
                s.state["isStreaming"] = false.into();
                s.settling = true;
                s.preflight_inference = false;
            }
            Input::LaunchAfterSettled(input) => {
                s.settled_prompts.push_back(SettledPrompt::Started(input));
            }
            Input::Finished(mut agent, error) => {
                s.sync_entries();
                agent.finish_rpc_run();
                s.active = None;
                s.arbitrate_original = false;
                s.preflight_inference = false;
                s.preflight_streamed = false;
                s.preflight_ended = false;
                s.armed_discards.clear();
                if std::mem::take(&mut s.idle_history_recorded) {
                    agent.rebuild_session_history()?;
                }
                for entry in agent.drain_cache_warms() {
                    s.append_observed_entry(entry.clone());
                    write(object! {"type":"entry_appended",entry:entry})?;
                }
                let started = s.state["isStreaming"] == true || s.settling;
                s.settling = false;
                if let Some(ref error) = error {
                    if let Some(cmd) = s.pending_prompt.take() {
                        write(response(&cmd, Err(error.clone().into())))?;
                    } else if error != "Request aborted" {
                        s.write_prompt_failure(error)?;
                        // An aborted preflight that was already acknowledged has
                        // no prompt response left to deliver. Its cancellation is
                        // observable through the settlement/abort response, not a
                        // stray stderr line.
                        eprintln!("{error}");
                    }
                }
                s.state["isStreaming"] = false.into();
                s.agent = Some(agent);
                s.flush_pending_bash();
                if started {
                    write(object! {"type":"agent_settled"})?;
                }
                if let Some(ref res_path) = result_file {
                    let failure = cut_off
                        .map(crate::subagent::turn_limit_message)
                        .or_else(|| error.clone())
                        .or_else(|| detached_failure.clone());
                    let status = if s.cancel.aborted() && cut_off.is_none() {
                        "aborted"
                    } else if failure.is_some() {
                        "failed"
                    } else {
                        "completed"
                    };
                    let payload = object! {
                        status: status,
                        // Text from before a failure is not the answer.
                        output: if status == "completed" { detached_last_text.as_str() } else { "" },
                        error: failure,
                        usage: {
                            inputTokens: detached_in_tokens,
                            outputTokens: detached_out_tokens,
                            totalTokens: detached_total_tokens,
                            cost: detached_cost,
                        },
                        finishedMs: crate::session::millis(),
                    };
                    let tmp = res_path.with_extension(format!("tmp.{}", std::process::id()));
                    if std::fs::write(&tmp, payload.dump().as_bytes()).is_ok() {
                        #[cfg(unix)]
                        {
                            use std::os::unix::fs::PermissionsExt;
                            let _ = std::fs::set_permissions(
                                &tmp,
                                std::fs::Permissions::from_mode(0o600),
                            );
                        }
                        let _ = std::fs::rename(&tmp, res_path);
                    }
                    if detached_stdin_eof {
                        eof = true;
                        s.shutdown_requested = true;
                    }
                }
                if let Some(cmd) = s.pending_compact.take()
                    && !eof
                {
                    s.start_compaction(cmd)?;
                }
            }
            Input::NavigationPromptFinished(error) => {
                s.sync_entries();
                s.preflight_inference = false;
                s.preflight_streamed = false;
                s.preflight_ended = false;
                s.armed_discards.clear();
                let started = s.state["isStreaming"] == true || s.settling;
                s.settling = false;
                s.state["isStreaming"] = false.into();
                if let Some(ref error) = error {
                    if let Some(cmd) = s.pending_prompt.take() {
                        write(response(&cmd, Err(error.clone().into())))?;
                    } else if error != "Request aborted" {
                        s.write_prompt_failure(error)?;
                        eprintln!("{error}");
                    }
                } else if let Some(cmd) = s.pending_prompt.take() {
                    // A transformed prompt can finish without inference.
                    write(response(&cmd, Ok(Some(object! {disposition:"started"}))))?;
                }
                s.flush_pending_bash();
                if started {
                    write(object! {"type":"agent_settled"})?;
                }
            }
            Input::WaitForIdle(seq, id) => {
                if s.is_settling()
                    || s.agent.is_some()
                    || (s.state["isStreaming"] != true
                        && s.state["isCompacting"] != true
                        && s.active
                            .as_ref()
                            .and_then(|run| run.preflight_turns.as_ref())
                            .is_some_and(|turns| turns.lock().unwrap().is_some()))
                {
                    s.resolve_idle_waiter(seq, id)?;
                } else {
                    s.idle_waiters.push((seq, id));
                }
            }
            Input::PromptIntercepted(seq, mut cmd, result) => {
                let cancelled = s.active_commands.remove(&seq).is_none_or(|c| c.aborted());
                match result {
                    _ if cancelled => write(response(&cmd, Err("Input cancelled".into())))?,
                    Err(error) => write(response(&cmd, Err(error.into())))?,
                    Ok(result) if result["action"] == "handled" => {
                        write(response(&cmd, Ok(Some(object! {disposition:"handled"}))))?
                    }
                    Ok(mut result) => {
                        cmd["message"] = result.remove("text");
                        cmd["images"] = result.remove("images");
                        s.dispatch_prompt(cmd)?;
                    }
                }
            }
            Input::ExtensionUserIntercepted(seq, options, result) => {
                if s.active_commands.remove(&seq).is_some_and(|c| !c.aborted()) {
                    let result = result.map_err(Error::from).and_then(|value| {
                        if value["action"] == "handled" {
                            return Ok(());
                        }
                        let prompt = crate::input::prompt_parts(&value["text"], &value["images"])?;
                        s.route_extension_user(prompt, &options)
                    });
                    if let Err(error) = result {
                        write(object! {"type":"extension_error",extensionPath:"<runtime>",
                        event:"send_user_message",error:error.to_string()})?;
                    }
                }
            }
            Input::NotificationDone(seq) => {
                s.active_commands.remove(&seq);
            }
            Input::CommandDispatched(seq) => {
                s.dispatching_commands.remove(&seq);
                if s.stdin_closed && let Some(cancel) = s.active_commands.get(&seq) {
                    cancel.abort();
                }
            }
            Input::ExtensionDone(seq, cmd, result) => {
                s.dispatching_commands.remove(&seq);
                s.active_commands.remove(&seq);
                write(response(
                    &cmd,
                    result
                        .map(|_| Some(object! {disposition:"handled"}))
                        .map_err(Into::into),
                ))?;
            }
            Input::BusEvent(ev) => {
                if ev["type"] == "subagent_update"
                    && let Some(id) = ev["subagent"]["subagentId"].as_str()
                    && let Some(st) = ev["subagent"]["status"].as_str()
                    && matches!(st, "queued" | "running")
                    && s.subagents.is_terminal(id)
                {
                    // Drop stale queued non-terminal updates once the subagent has already terminated.
                } else {
                    write(ev)?;
                }
            }
            Input::Eof => {
                let got_signal = output::shutting_down();
                if detached_subagent
                    && !got_signal
                    && (s.active.is_some()
                        || s.state["isStreaming"] == true
                        || s.pending_prompt.is_some()
                        || !s.settled_prompts.is_empty()
                        || !s.active_commands.is_empty())
                {
                    // Parent likely performed an in-place `exec()` hot-reload which
                    // closed stdin/stdout pipes. Keep running the active turn to
                    // completion and publish the final result via `TYPO_SUBAGENT_RESULT_FILE`.
                    detached_stdin_eof = true;
                } else {
                    eof = true;
                    s.close_command_input();
                    for (cancel, _) in s.bash.values() {
                        cancel.abort()
                    }
                    s.cancel.abort();
                    s.subagents.shutdown();
                    // An aborted or timed-out child never settles.
                    if is_subagent() {
                        crate::background_shells::manager().stop_all();
                    }
                }
            }
        }
        if s.agent.is_some() {
            while let Some((cmd, target)) = s.pending_switches.pop_front() {
                if let Err(e) = s.finish_session_switch(&cmd, target) {
                    write(response(&cmd, Err(e)))?;
                }
            }
        }
        // A deferred action can be a slash command, an intercepted prompt,
        // or a model run. Finish each action before admitting the next one.
        while !eof
            && !s.shutdown_requested
            && s.agent.is_some()
            && !s
                .settled_command
                .is_some_and(|id| s.active_commands.contains_key(&id))
        {
            let Some(prompt) = s.settled_prompts.pop_front() else {
                break;
            };
            let sequence = s.command_seq;
            match prompt {
                SettledPrompt::Rpc(cmd) => s.handle_command(cmd)?,
                SettledPrompt::Started(input) => s.start_input(input.request, input.input)?,
            }
            s.settled_command = (s.command_seq != sequence).then_some(s.command_seq);
        }
        // A waiter registered during a running turn resolves after agent_settled
        // listeners and the actions they deferred. New waiters in those listeners
        // can return immediately because the underlying agent is already idle.
        if s.agent.is_some()
            && (eof
                || (s.settled_prompts.is_empty()
                    && !s
                        .settled_command
                        .is_some_and(|id| s.active_commands.contains_key(&id))))
        {
            for cmd in s.abort_responses.drain(..) {
                write(response(&cmd, Ok(None)))?;
            }
            for (seq, id) in std::mem::take(&mut s.idle_waiters) {
                s.resolve_idle_waiter(seq, id)?;
            }
        }
        if eof && s.agent.is_some() && s.bash.is_empty() && s.active_commands.is_empty() {
            break;
        }
    }
    let result = s
        .session_hook(object! {"type":"session_shutdown",reason:"quit"})
        .map(|_| ());
    #[cfg(unix)]
    {
        let signal = output::EXIT_SIGNAL.load(std::sync::atomic::Ordering::SeqCst);
        if signal != 0 {
            drop(s);
            if signal == signal_hook::consts::SIGHUP {
                let _ = output::drain_hangup();
            }
            signals.close();
            drop(stdout_flags);
            crate::background_shells::manager().stop_all_reporting();
            std::process::exit(128 + signal);
        }
        signals.close();
    }
    if CLIENT_GONE.load(Ordering::Relaxed) {
        return Err("Broken pipe: the RPC client closed stdout".into());
    }
    result
}

#[cfg(test)]
mod run_journal_tests {
    use crate::session::Session;
    use json::object;
    use std::fs;

    #[test]
    fn rpc_sync_entries_does_not_duplicate_after_freepi_session_recovery() {
        let root = std::env::temp_dir().join(crate::session::uuid().unwrap());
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
        let mut rpc_entries = session.transcript.clone();
        journal
            .writer
            .lock()
            .unwrap()
            .record(&object! {role:"assistant",content:"run journal tail"})
            .unwrap();
        fs::remove_file(&path).unwrap();
        session
            .record(&object! {role:"assistant",content:"after recovery"})
            .unwrap();

        let writer = journal.writer.lock().unwrap();
        let unsynced = journal.unsynced_entries(&rpc_entries, &writer).unwrap();
        rpc_entries.extend_from_slice(unsynced);
        drop(writer);
        session.finish_run_journal();
        let restored = Session::load(path).unwrap();
        assert_eq!(restored.transcript, session.transcript);
        assert_eq!(rpc_entries, restored.transcript);
        fs::remove_dir_all(root).unwrap();
    }
}
