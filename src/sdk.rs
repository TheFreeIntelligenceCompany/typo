//! Embeddable in-process Rust SDK for Typo.
//!
//! Use [`AgentBuilder`] to configure and launch an in-process [`AgentSession`]
//! inside any Rust application with zero subprocess or Node.js overhead, and
//! register native Rust tools via [`CustomTool`].

use crate::{Error, agent::Agent, catalog, events::Events, session::Session};
use json::JsonValue as Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Handler function signature for a native in-process Rust tool.
pub type ToolHandler = Arc<dyn Fn(Value) -> Result<String, String> + Send + Sync>;

/// A native in-process Rust tool registered directly on an [`AgentSession`].
#[derive(Clone)]
pub struct CustomTool {
    pub name: String,
    pub description: String,
    pub parameters: Value,
    pub(crate) handler: ToolHandler,
}

impl CustomTool {
    /// Create a new native Rust tool with a JSON Schema `parameters` object.
    pub fn new<F>(
        name: impl Into<String>,
        description: impl Into<String>,
        parameters: Value,
        handler: F,
    ) -> Self
    where
        F: Fn(Value) -> Result<String, String> + Send + Sync + 'static,
    {
        Self {
            name: name.into(),
            description: description.into(),
            parameters,
            handler: Arc::new(handler),
        }
    }

    pub(crate) fn definition(&self) -> Value {
        json::object! {
            "type": "function",
            "function": {
                "name": self.name.as_str(),
                "description": self.description.as_str(),
                "parameters": self.parameters.clone(),
            }
        }
    }
}

/// Typed streaming event emitted during [`AgentSession::prompt_with_events`].
#[derive(Clone, Debug)]
pub enum StreamEvent {
    TextDelta(String),
    ThinkingDelta(String),
    ToolStart {
        name: String,
        call_id: String,
        args: Value,
    },
    ToolUpdate {
        name: String,
        call_id: String,
        partial_result: Value,
    },
    ToolEnd {
        name: String,
        call_id: String,
        is_error: bool,
        result: Value,
    },
    SubagentUpdate(Value),
    AgentMessage(Value),
    TurnEnd,
    Raw(Value),
}

impl StreamEvent {
    fn from_value(value: Value) -> Self {
        match value["type"].as_str() {
            Some("message_update") => {
                let delta = &value["assistantMessageEvent"];
                match delta["type"].as_str() {
                    Some("text_delta") => {
                        Self::TextDelta(delta["delta"].as_str().unwrap_or_default().to_owned())
                    }
                    Some("thinking_delta") => {
                        Self::ThinkingDelta(delta["delta"].as_str().unwrap_or_default().to_owned())
                    }
                    _ => Self::Raw(value),
                }
            }
            Some("tool_execution_start") => Self::ToolStart {
                name: value["toolName"].as_str().unwrap_or_default().to_owned(),
                call_id: value["toolCallId"].as_str().unwrap_or_default().to_owned(),
                args: value["args"].clone(),
            },
            Some("tool_execution_update") => Self::ToolUpdate {
                name: value["toolName"].as_str().unwrap_or_default().to_owned(),
                call_id: value["toolCallId"].as_str().unwrap_or_default().to_owned(),
                partial_result: value["partialResult"].clone(),
            },
            Some("tool_execution_end") => Self::ToolEnd {
                name: value["toolName"].as_str().unwrap_or_default().to_owned(),
                call_id: value["toolCallId"].as_str().unwrap_or_default().to_owned(),
                is_error: value["isError"] == true,
                result: value["result"].clone(),
            },
            Some("subagent_update") => Self::SubagentUpdate(value["subagent"].clone()),
            Some("agent_message") => Self::AgentMessage(value["message"].clone()),
            Some("turn_end") => Self::TurnEnd,
            _ => Self::Raw(value),
        }
    }
}

/// Final assistant response from a prompt turn.
#[derive(Clone, Debug)]
pub struct PromptResponse {
    pub text: String,
    pub stop_reason: Option<String>,
    pub raw_message: Value,
}

#[derive(Clone)]
struct CustomProviderSpec {
    id: String,
    base_url: String,
    api: String,
    api_key: String,
    model_id: String,
    context_window: u64,
    max_tokens: u64,
}

/// Fluent builder for creating an embedded [`AgentSession`].
#[derive(Clone, Default)]
pub struct AgentBuilder {
    args: crate::Args,
    working_dir: Option<PathBuf>,
    session_file: Option<PathBuf>,
    in_memory: bool,
    native_tools: Vec<CustomTool>,
    custom_provider: Option<CustomProviderSpec>,
    subagent_transport: crate::subagent::SubagentTransportKind,
}

impl AgentBuilder {
    /// Start a new builder with sensible defaults for programmatic embedding
    /// (in-memory session, extensions disabled unless explicitly enabled).
    pub fn new() -> Self {
        let mut args = crate::Args::default();
        args.no_session = true;
        args.no_extensions = true;
        Self {
            args,
            working_dir: None,
            session_file: None,
            in_memory: true,
            native_tools: Vec::new(),
            custom_provider: None,
            subagent_transport: crate::subagent::SubagentTransportKind::LocalRpcProcess,
        }
    }

    /// Register an in-memory custom provider endpoint (e.g. Ollama, vLLM,
    /// LM Studio, or an OpenAI/Anthropic-compatible gateway) without touching
    /// disk config files, and select `model_id` as the active model.
    pub fn custom_provider(
        mut self,
        provider_id: impl Into<String>,
        base_url: impl Into<String>,
        api: impl Into<String>,
        api_key: impl Into<String>,
        model_id: impl Into<String>,
    ) -> Self {
        let api_key = api_key.into();
        self.custom_provider = Some(CustomProviderSpec {
            id: provider_id.into(),
            base_url: base_url.into(),
            api: api.into(),
            api_key: if api_key.is_empty() {
                "local".to_owned()
            } else {
                api_key
            },
            model_id: model_id.into(),
            context_window: 128_000,
            max_tokens: 16_384,
        });
        self
    }

    /// Select a provider (e.g. `"anthropic"`, `"openai"`, `"openrouter"`, or a
    /// custom provider ID from `models.json`).
    pub fn provider(mut self, provider: impl Into<String>) -> Self {
        self.args.provider = Some(provider.into());
        self
    }

    /// Select a model ID (e.g. `"claude-sonnet-4-6"`, `"gpt-5.5"`, `"qwen3:32b"`).
    pub fn model(mut self, model: impl Into<String>) -> Self {
        self.args.model = Some(model.into());
        self
    }

    /// Supply an explicit API key (overrides environment variables and `auth.json`).
    pub fn api_key(mut self, api_key: impl Into<String>) -> Self {
        self.args.api_key = Some(api_key.into());
        self
    }

    /// Replace the default system prompt.
    pub fn system_prompt(mut self, prompt: impl Into<String>) -> Self {
        self.args.system_prompt = Some(prompt.into());
        self
    }

    /// Append text to the system prompt.
    pub fn append_system_prompt(mut self, text: impl Into<String>) -> Self {
        self.args.append_system_prompt.push(text.into());
        self
    }

    /// Set the working directory for built-in file/shell tools and project discovery.
    pub fn working_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.working_dir = Some(dir.into());
        self
    }

    /// Persist conversation history to a JSONL session file.
    pub fn session_file(mut self, path: impl Into<PathBuf>) -> Self {
        self.session_file = Some(path.into());
        self.in_memory = false;
        self.args.no_session = false;
        self
    }

    /// Create or reopen a persistent session by ID.
    pub fn session_id(mut self, id: impl Into<String>) -> Self {
        self.args.session_id = Some(id.into());
        self.in_memory = false;
        self.args.no_session = false;
        self
    }

    /// Keep the session purely in memory (default).
    pub fn in_memory(mut self) -> Self {
        self.session_file = None;
        self.in_memory = true;
        self.args.no_session = true;
        self
    }

    /// Disable all built-in tools (native tools added with [`Self::with_tool`]
    /// remain active).
    pub fn no_builtin_tools(mut self) -> Self {
        self.args.no_builtin_tools = true;
        self
    }

    /// Disable all tools (built-in and extension tools).
    pub fn no_tools(mut self) -> Self {
        self.args.no_tools = true;
        self
    }

    /// Skip discovery of AGENTS.md and CLAUDE.md in the agent directory and
    /// working directory ancestry, just like `--no-context-files`. Project
    /// approval controls other resources independently of this setting.
    pub fn no_context_files(mut self) -> Self {
        self.args.no_context_files = true;
        self
    }

    /// Set the hot-reload approval policy (`"ask"`, `"auto"`, or `"deny"`).
    pub fn hot_reload_policy(mut self, policy: impl Into<String>) -> Self {
        self.args.hot_reload_policy = Some(policy.into());
        self
    }

    /// Allow `reload_harness(mode: "exec")` under `hot_reload_policy("auto")`.
    pub fn allow_self_exec(mut self, allow: bool) -> Self {
        self.args.allow_self_exec = allow;
        self
    }

    /// Trust project-local `.pi/` resources (skills, plugins, agents, prompts) for this session.
    pub fn approve_project(mut self, approve: bool) -> Self {
        self.args.project_trust_override = Some(approve);
        self
    }

    /// Enable or disable JavaScript/TypeScript extensions (disabled by default
    /// in the Rust SDK for minimum memory and zero Node.js dependency).
    pub fn extensions(mut self, enabled: bool) -> Self {
        self.args.no_extensions = !enabled;
        self
    }

    /// Enable offline mode (skip background network catalog refreshes).
    pub fn offline(mut self) -> Self {
        self.args.offline = true;
        self
    }

    /// Set thinking level (`off`, `minimal`, `low`, `medium`, `high`, `xhigh`, `max`).
    pub fn thinking(mut self, level: impl Into<String>) -> Self {
        self.args.thinking = Some(level.into());
        self
    }

    /// Register a native in-process Rust tool callable by the model.
    pub fn with_tool(mut self, tool: CustomTool) -> Self {
        self.native_tools.push(tool);
        self
    }

    /// Restrict built-in tools to an explicit allowlist.
    pub fn tools(mut self, tools: Vec<String>) -> Self {
        self.args.tool_allowlist = true;
        self.args.tools = tools;
        self
    }

    /// Enable native streaming subagents (`subagent`, `send_message`,
    /// `list_peers`, `wait_subagent`) using the chosen transport.
    pub fn with_subagents(
        mut self,
        transport: crate::subagent::SubagentTransportKind,
    ) -> Self {
        self.args.subagents = true;
        self.args.no_subagents = false;
        self.subagent_transport = transport;
        self
    }

    /// Set the maximum subagent recursion depth (default 3).
    pub fn max_subagent_depth(mut self, depth: u32) -> Self {
        self.args.max_subagent_depth = Some(depth);
        self
    }

    /// Activate a saved coordinator profile on startup (enables subagents).
    pub fn coordinator(mut self, profile: impl Into<String>) -> Self {
        self.args.coordinator = Some(profile.into());
        self.args.subagents = true;
        self
    }

    /// Enable the authenticated same-folder workspace peer session bus.
    pub fn with_peer_bus(mut self, enabled: bool) -> Self {
        self.args.peer_bus = enabled;
        self
    }

    /// Build and initialize the [`AgentSession`].
    pub fn build(self) -> Result<AgentSession, Error> {
        self.build_inner(None)
    }

    pub(crate) fn build_with_subagent_manager(
        self,
        mgr: Arc<crate::subagent::SubagentManager>,
        parent_mode: Option<crate::permissions::PermissionMode>,
    ) -> Result<AgentSession, Error> {
        self.build_inner(Some((mgr, parent_mode)))
    }

    fn build_inner(
        mut self,
        injected_subagents: Option<(
            Arc<crate::subagent::SubagentManager>,
            Option<crate::permissions::PermissionMode>,
        )>,
    ) -> Result<AgentSession, Error> {
        let cwd = match self.working_dir.take() {
            Some(dir) => dir,
            None => std::env::current_dir()?,
        };
        let session = if let Some(path) = self.session_file.take() {
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)?;
            }
            Some(Session::open_or_create_at(&path.to_string_lossy())?)
        } else {
            Some(Session::memory(self.args.session_id.as_deref())?)
        };
        let mut agent = Agent::load_in(&self.args, session, &cwd)?;
        if let Some(custom) = self.custom_provider.take() {
            let config = json::object! {
                baseUrl: custom.base_url.as_str(),
                api: custom.api.as_str(),
                apiKey: custom.api_key.as_str(),
                models: [{
                    id: custom.model_id.as_str(),
                    name: custom.model_id.as_str(),
                    contextWindow: custom.context_window,
                    maxTokens: custom.max_tokens
                }]
            };
            agent
                .prompt_resources
                .providers
                .register_provider(&custom.id, config);
            let available = catalog::available(&agent.prompt_resources.providers)?;
            if let Some(model) = available
                .iter()
                .find(|m| m["provider"] == custom.id.as_str() && m["id"] == custom.model_id.as_str())
                .cloned()
            {
                let sink = Events::new(false);
                for event in agent.switch_model(&model, None, "set")? {
                    agent.session_event(event, &sink)?;
                }
            }
            agent.set_inherited_custom_provider(
                custom.id,
                custom.base_url,
                custom.api,
                custom.api_key,
            );
        }
        if let Some((mgr, parent_mode)) = injected_subagents {
            if let Some(mode) = parent_mode {
                agent.permissions.inherit_mode(mode);
            }
            agent.replace_subagent_manager(mgr)?;
        } else if self.args.subagents {
            agent.set_subagent_transport(self.subagent_transport)?;
        }
        for tool in self.native_tools {
            agent.register_native_tool(tool)?;
        }
        let sink = Events::new(false);
        agent.session_event(
            json::object! {"type": "session_start", "reason": "startup"},
            &sink,
        )?;
        Ok(AgentSession { agent })
    }
}

/// An active in-process Typo coding-agent session.
pub struct AgentSession {
    agent: Agent,
}

impl AgentSession {
    pub(crate) fn cache_session_id(&self) -> Option<&str> {
        self.agent.cache_session_id()
    }

    /// Register an additional native Rust tool on a live session.
    pub fn register_tool(&mut self, tool: CustomTool) -> Result<(), Error> {
        self.agent.register_native_tool(tool)
    }

    /// Send a user prompt and wait for the complete assistant response
    /// (executing any tool calls automatically).
    pub fn prompt(&mut self, text: impl Into<String>) -> Result<PromptResponse, Error> {
        let mut sink = Events::new(false);
        self.run_prompt(text.into(), &mut sink)
    }

    /// Send a user prompt while streaming [`StreamEvent`] updates to `on_event`.
    pub fn prompt_with_events<F>(
        &mut self,
        text: impl Into<String>,
        mut on_event: F,
    ) -> Result<PromptResponse, Error>
    where
        F: FnMut(StreamEvent) + Send + 'static,
    {
        let mut sink = Events::with_callback(move |raw| on_event(StreamEvent::from_value(raw)));
        self.run_prompt(text.into(), &mut sink)
    }

    pub(crate) fn prompt_with_raw_events<F>(
        &mut self,
        text: impl Into<String>,
        cancel: crate::provider::Cancellation,
        mut on_event: F,
    ) -> Result<PromptResponse, Error>
    where
        F: FnMut(Value) + Send + 'static,
    {
        let mut sink = Events::with_callback(move |raw| on_event(raw));
        sink.cancel = cancel;
        self.run_prompt(text.into(), &mut sink)
    }

    /// An in-process agent spends no more than its parent has left.
    pub(crate) fn set_child_spend_limit(&mut self, left: Option<f64>) {
        self.agent.set_child_spend_limit(left);
    }

    /// The accounts its parent's turn uses, for an agent running in the parent's process.
    pub(crate) fn set_parent_accounts(&mut self, accounts: crate::accounts::Pins) {
        self.agent.set_parent_accounts(accounts);
    }

    /// Access the live [`crate::subagent::SubagentManager`] (tree state, bus
    /// messages, workspace peer bus, and cancellation controls).
    pub fn subagents(&self) -> &Arc<crate::subagent::SubagentManager> {
        &self.agent.subagents
    }

    fn run_prompt(&mut self, text: String, sink: &mut Events) -> Result<PromptResponse, Error> {
        let outcome = self.agent.prompt(text, Vec::new(), sink);
        if let Err(error) = outcome
            && !error.is::<crate::agent::AssistantFailure>()
        {
            return Err(error);
        }
        let messages = self.messages()?;
        let last = messages
            .into_iter()
            .rev()
            .find(|m| m["role"] == "assistant")
            .unwrap_or(Value::Null);
        let stop_reason = last["stopReason"].as_str().map(str::to_owned);
        if matches!(stop_reason.as_deref(), Some("error" | "aborted")) {
            let msg = last["errorMessage"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or("Assistant request failed");
            return Err(msg.into());
        }
        let mut combined = String::new();
        for block in last["content"].members().filter(|b| b["type"] == "text") {
            if let Some(chunk) = block["text"].as_str() {
                combined.push_str(&crate::unicode::replace_lone(chunk));
            }
        }
        Ok(PromptResponse {
            text: combined,
            stop_reason,
            raw_message: last,
        })
    }

    /// Return the current projected conversation messages.
    pub fn messages(&self) -> Result<Vec<Value>, Error> {
        match &self.agent.session {
            Some(session) => session.projected_messages(),
            None => Ok(Vec::new()),
        }
    }

    /// Switch the active model for subsequent turns.
    pub fn switch_model(&mut self, provider: &str, model_id: &str) -> Result<(), Error> {
        let available = catalog::available(&self.agent.prompt_resources.providers)?;
        let model = available
            .iter()
            .find(|m| m["provider"] == provider && m["id"] == model_id)
            .ok_or_else(|| format!("Model {provider}/{model_id} not found"))?
            .clone();
        let sink = Events::new(false);
        for event in self.agent.switch_model(&model, None, "set")? {
            self.agent.session_event(event, &sink)?;
        }
        Ok(())
    }

    /// Compact the session context, optionally with custom compaction instructions.
    pub fn compact(&mut self, instructions: Option<&str>) -> Result<Value, Error> {
        let sink = Events::new(false);
        self.agent.compact(instructions, &sink).map_err(Into::into)
    }

    /// Currently active provider ID, if selected.
    pub fn provider(&self) -> Option<&str> {
        self.agent.connection.as_ref().map(|c| c.provider.as_str())
    }

    /// Currently active model ID, if selected.
    pub fn model(&self) -> Option<&str> {
        self.agent.connection.as_ref().map(|c| c.model.as_str())
    }

    /// Path to the persisted JSONL session file, or `None` if in-memory.
    pub fn session_path(&self) -> Option<&Path> {
        self.agent
            .session
            .as_ref()
            .filter(|s| !s.path.as_os_str().is_empty())
            .map(|s| s.path.as_path())
    }
}

impl Drop for AgentSession {
    fn drop(&mut self) {
        let sink = Events::new(false);
        let _ = self.agent.session_event(
            json::object! {"type": "session_shutdown", "reason": "quit"},
            &sink,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_discovery_can_be_disabled_independently_of_project_approval() {
        let builder = AgentBuilder::new().approve_project(false);
        assert!(!builder.args.no_context_files);
        assert!(builder.no_context_files().args.no_context_files);
    }
}
