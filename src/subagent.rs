//! Native Rust streaming subagent runtime, recursion-depth enforcement,
//! monotonic permission budgets, and inter-agent messaging tools.
//!
//! Supports two interchangeable transports:
//! - [`SubagentTransportKind::LocalRpcProcess`] (default): spawns an isolated
//!   `typo --mode rpc --no-extensions` child process connected to the
//!   coordinator's authenticated Unix Domain Socket Tree Bus (`src/bus.rs`).
//!   Secrets are passed solely via environment variables (never CLI argv), and
//!   cancellation/timeout cleanly reaps child processes with zero orphans.
//! - [`SubagentTransportKind::InProcess`]: runs a child [`crate::agent::Agent`]
//!   directly in-process over [`crate::bus::InProcessBus`] for ultra-fast
//!   embedded Rust SDK usage and deterministic tests.

pub(crate) mod answer;
use crate::permissions::PromptChoice;
pub(crate) mod ask;
pub(crate) mod git_inspect;
mod group;
mod group_result;
pub(crate) mod review;
mod workflow;
pub(crate) use workflow::wants_background;

use crate::Error;
use crate::bus::{
    AgentAddress, BusObserver, ENV_BUS_SOCKET, ENV_BUS_TOKEN, InProcessBus, InProcessBusTransport,
    MessageEnvelope, MessageKind, MessageTransport, PeerInfo, Recipient, TrustTier, now_ms,
};
#[cfg(unix)]
use crate::bus::{LocalUdsBusServer, LocalUdsTransport, WorkspacePeerBus};
pub use crate::provider::Cancellation;
use json::{JsonValue as Value, object};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub const DEFAULT_MAX_DEPTH: u32 = 3;
pub const DEFAULT_MAX_CONCURRENT: usize = 100;
pub const DEFAULT_MAX_TOTAL_IN_TREE: usize = 1000;
/// How long `wait_subagent` collects further results after the first one.
const GATHER: Duration = Duration::from_secs(3);
/// The highest value the two settings above accept.
pub const MOST_AGENTS: usize = 2000;

/// Each running agent holds about four files open, and macOS allows a program only 256 by
/// default. A failure is harmless: starting an agent then reports the system's own error.
#[cfg(unix)]
fn allow_many_open_files() {
    use rustix::process::{Resource, getrlimit, setrlimit};
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let mut limit = getrlimit(Resource::Nofile);
        let wanted = limit.maximum.unwrap_or(10_240).min(10_240);
        if limit.current.is_some_and(|now| now < wanted) {
            limit.current = Some(wanted);
            let _ = setrlimit(Resource::Nofile, limit);
        }
    });
}
/// Long enough to write code and run its tests; the person can stop an agent at any time.
pub const DEFAULT_TIMEOUT_SECS: u64 = 86_400;

pub const SUBAGENT_TOOL_NAMES: [&str; 4] = [
    "subagent",
    "send_message",
    "list_peers",
    "wait_subagent",
];

pub const MESSAGING_ONLY_TOOL_NAMES: [&str; 2] = ["send_message", "list_peers"];

/// Prefix of the message id returned when a message continued a finished child.
const RESUMED: &str = "resumed:";

pub const READ_ONLY_BUILTINS: [&str; 4] = ["read", "grep", "find", "ls"];

// Private child environment variable names (NEVER passed on CLI argv).
pub const ENV_SUBAGENT_ID: &str = "TYPO_SUBAGENT_ID";
pub const ENV_SUBAGENT_HANDLE: &str = "TYPO_SUBAGENT_HANDLE";
pub const ENV_SUBAGENT_PARENT: &str = "TYPO_SUBAGENT_PARENT";
pub const ENV_SUBAGENT_ROOT: &str = "TYPO_SUBAGENT_ROOT";
const ENV_SUBAGENT_FIRST_CHILD: &str = "TYPO_SUBAGENT_FIRST_CHILD";
pub const ENV_SUBAGENT_DEPTH: &str = "TYPO_SUBAGENT_DEPTH";
pub const ENV_SUBAGENT_MAX_DEPTH: &str = "TYPO_SUBAGENT_MAX_DEPTH";
pub const ENV_SUBAGENT_READ_ONLY: &str = "TYPO_SUBAGENT_READ_ONLY";
const ENV_SUBAGENT_CONVERSATIONS: &str = "TYPO_SUBAGENT_CONVERSATIONS";
const ENV_SUBAGENT_HAS_RULES: &str = "TYPO_SUBAGENT_HAS_RULES";
/// See [`SubagentManager::rule_anchor`].
const ENV_SUBAGENT_RULE_ANCHOR: &str = "TYPO_SUBAGENT_RULE_ANCHOR";
pub(crate) const ENV_SUBAGENT_ALLOW_EDITS: &str = "TYPO_SUBAGENT_ALLOW_EDITS";
pub const ENV_SUBAGENT_REMAINING_SECS: &str = "TYPO_SUBAGENT_REMAINING_SECS";
pub const ENV_SUBAGENT_TOTAL_REMAINING: &str = "TYPO_SUBAGENT_TOTAL_REMAINING";
pub const ENV_SUBAGENT_API_KEY: &str = "TYPO_SUBAGENT_API_KEY";
pub const ENV_SUBAGENT_SERVICE_TIER: &str = "TYPO_SUBAGENT_SERVICE_TIER";
pub const ENV_SUBAGENT_CUSTOM_BASE_URL: &str = "TYPO_SUBAGENT_CUSTOM_BASE_URL";
pub const ENV_SUBAGENT_CUSTOM_API: &str = "TYPO_SUBAGENT_CUSTOM_API";
pub const ENV_SUBAGENT_CUSTOM_PROVIDER: &str = "TYPO_SUBAGENT_CUSTOM_PROVIDER";
pub const ENV_SUBAGENT_CUSTOM_MODEL: &str = "TYPO_SUBAGENT_CUSTOM_MODEL";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SubagentTransportKind {
    #[default]
    LocalRpcProcess,
    InProcess,
}

impl SubagentTransportKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LocalRpcProcess => "local-rpc",
            Self::InProcess => "in-process",
        }
    }
}

#[derive(Clone, Debug)]
pub struct SubagentConfig {
    pub enabled: bool,
    pub peer_bus_enabled: bool,
    pub depth: u32,
    pub max_depth: u32,
    pub max_concurrent: usize,
    pub max_total_in_tree: usize,
    pub read_only: bool,
    pub remaining_timeout_secs: Option<u64>,
    pub transport: SubagentTransportKind,
    pub self_id: String,
    pub self_handle: String,
    pub parent_id: Option<String>,
    pub root_id: String,
}

impl Default for SubagentConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            peer_bus_enabled: false,
            depth: 0,
            max_depth: DEFAULT_MAX_DEPTH,
            max_concurrent: DEFAULT_MAX_CONCURRENT,
            max_total_in_tree: DEFAULT_MAX_TOTAL_IN_TREE,
            read_only: false,
            remaining_timeout_secs: None,
            transport: SubagentTransportKind::LocalRpcProcess,
            self_id: "coordinator".to_owned(),
            self_handle: "coordinator".to_owned(),
            parent_id: None,
            root_id: "coordinator".to_owned(),
        }
    }
}

impl SubagentConfig {
    /// Read inherited child subagent configuration from private environment
    /// variables set by a parent `LocalRpcProcess` launcher.
    pub fn from_env_if_child() -> Option<Self> {
        let depth = std::env::var(ENV_SUBAGENT_DEPTH)
            .ok()
            .and_then(|v| v.parse::<u32>().ok())?;
        let max_depth = std::env::var(ENV_SUBAGENT_MAX_DEPTH)
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(DEFAULT_MAX_DEPTH);
        let read_only = std::env::var(ENV_SUBAGENT_READ_ONLY)
            .ok()
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        let remaining_timeout_secs = std::env::var(ENV_SUBAGENT_REMAINING_SECS)
            .ok()
            .and_then(|v| v.parse::<u64>().ok());
        let max_total_in_tree = std::env::var(ENV_SUBAGENT_TOTAL_REMAINING)
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(DEFAULT_MAX_TOTAL_IN_TREE);
        let self_id = std::env::var(ENV_SUBAGENT_ID).unwrap_or_else(|_| format!("sa-d{depth}"));
        let self_handle = std::env::var(ENV_SUBAGENT_HANDLE).unwrap_or_else(|_| self_id.clone());
        let parent_id = std::env::var(ENV_SUBAGENT_PARENT).ok();
        let root_id = std::env::var(ENV_SUBAGENT_ROOT).unwrap_or_else(|_| "coordinator".to_owned());
        Some(Self {
            enabled: true,
            peer_bus_enabled: false,
            depth,
            max_depth,
            max_concurrent: DEFAULT_MAX_CONCURRENT,
            max_total_in_tree,
            read_only,
            remaining_timeout_secs,
            transport: SubagentTransportKind::LocalRpcProcess,
            self_id,
            self_handle,
            parent_id,
            root_id,
        })
    }

    pub fn is_leaf(&self) -> bool {
        self.depth >= self.max_depth
    }

    pub fn is_child(&self) -> bool {
        self.depth > 0
    }
}

/// Optional in-memory custom provider parameters inherited by in-process or
/// local-RPC subagents when running against a local/test endpoint.
#[derive(Clone, Debug)]
pub struct InheritedProvider {
    pub provider: String,
    pub model: String,
    pub thinking: Option<String>,
    pub service_tier: Option<String>,
    pub api_key: Option<String>,
    pub custom_base_url: Option<String>,
    pub custom_api: Option<String>,
    pub known_providers: Vec<String>,
    pub custom_providers: Vec<String>,
}

// ---------------------------------------------------------------------------
// Tool JSON schemas
// ---------------------------------------------------------------------------

pub(crate) use workflow::tidy as tidy_arguments;

/// Drop the tools a continued child's parent no longer has. False when the message
/// would move the parent's work to FreePi.
fn fit_parent_scope(child: &str, allowed: &mut Vec<String>, parent: &str, tools: &[String]) -> bool {
    allowed.retain(|t| {
        is_subagent_tool(t)
            || tools.contains(t)
            || (t == git_inspect::NAME && tools.iter().any(|p| p == "read"))
    });
    !crate::freepi::subagent_would_leak(parent, child, None, None)
}

/// `done` finished their task; a stopped or failed agent is counted on its own.
fn finished_notice(done: usize, stopped: usize, failed: usize) -> Option<String> {
    let total = done + stopped + failed;
    let counts = match (done, stopped, failed) {
        // The user stopped them all; there is nothing to announce.
        (0, _, 0) => return None,
        (1, 0, 0) => "Agent finished".to_owned(),
        (_, 0, 0) => format!("All {done} agents finished"),
        _ => [(done, "finished"), (stopped, "stopped"), (failed, "failed")]
            .into_iter()
            .filter(|(n, _)| *n > 0)
            .enumerate()
            .map(|(i, (n, word))| match i {
                0 => format!("{n} agent{} {word}", if n == 1 { "" } else { "s" }),
                _ => format!("{n} {word}"),
            })
            .collect::<Vec<_>>()
            .join(", "),
    };
    let their = if total == 1 { "its" } else { "their" };
    Some(format!("{counts} · /panel to read {their} work"))
}

pub fn tool_definitions(include_spawn: bool, include_messaging: bool) -> Vec<Value> {
    let mut defs = Vec::new();
    if include_spawn {
        defs.push(subagent_definition());
    }
    if include_messaging {
        defs.push(send_message_definition());
        defs.push(list_peers_definition());
    }
    if include_spawn {
        defs.push(wait_subagent_definition());
    }
    defs
}

pub fn definition_for(name: &str) -> Option<Value> {
    match name {
        "subagent" => Some(subagent_definition()),
        "send_message" => Some(send_message_definition()),
        "list_peers" => Some(list_peers_definition()),
        "wait_subagent" => Some(wait_subagent_definition()),
        _ => None,
    }
}

pub fn is_subagent_tool(name: &str) -> bool {
    SUBAGENT_TOOL_NAMES.contains(&name)
}

fn subagent_definition() -> Value {
    let mut def = object! {
        "type": "function",
        "function": {
            "name": "subagent",
            "description": "Delegate one task or several at once. Supply exactly one of task or tasks (parallel). Send only that one field for a group, e.g. {\"tasks\":[{\"agent\":\"scout\",\"task\":\"...\"}]}. For one task, background returns a handle immediately for wait_subagent and send_message.",
            "parameters": {
                "type": "object",
                "properties": {
                    "task": {
                        "type": "string",
                        "description": "Clear, self-contained instructions for the subagent, including what to inspect/build and what to return."
                    },
                    "handle": {
                        "type": "string",
                        "description": "Short unique address handle (e.g. 'researcher-1', 'reviewer') used by peers for send_message."
                    },
                    "role": {
                        "type": "string",
                        "description": "Short 2-5 word role title displayed in the live UI and /tasks browser (e.g. 'Codebase Researcher')."
                    },
                    "agent": {
                        "type": "string",
                        "description": "For one task, choose a loaded agent mode or a built-in role. Every role has your own rights unless you restrict it. A loaded mode with the same name takes priority."
                    },
                    "harness": {
                        "type": "string",
                        "description": "Optional runtime harness to execute this subagent with: 'typo' (default native Typo), 'claude' (Claude Code CLI), 'codex' (OpenAI Codex CLI), 'opencode' (OpenCode ACP), 'gemini' (Gemini CLI ACP via API key), 'devin' (Devin CLI ACP · SWE models), or a custom harness ID from harnesses.json. External harnesses automatically connect to Typo's Tree Bus via `typo_bus` MCP tools."
                    },
                    "mode": {
                        "type": "string",
                        "enum": ["read_only", "coding"],
                        "description": "Leave it out: a child has the same tools and permissions as you. Set 'read_only' only to restrict it to read/grep/find/ls and git_inspect (+ messaging); it then has no shell and cannot run commands. 'coding' is the default. Cannot widen a read_only parent."
                    },
                    "read_only": {
                        "type": "boolean",
                        "description": "Shorthand for mode='read_only': no shell, no edits."
                    },
                    "tools": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "Optional explicit tool allowlist (must be a subset of parent's allowed tools)."
                    },
                    "model": {
                        "type": "string",
                        "description": "Optional model override (id or provider/id)."
                    },
                    "provider": {
                        "type": "string",
                        "description": "Optional provider override."
                    },
                    "thinking": {
                        "type": "string",
                        "description": "Optional reasoning level (off, minimal, low, medium, high, xhigh)."
                    },
                    "service_tier": {
                        "type": "string",
                        "enum": ["standard", "fast", "ultrafast", "priority", "flex"],
                        "description": "Optional speed/service tier override (OpenAI/Codex fast/ultrafast/priority/flex; Anthropic fast mode). Inherits parent tier if omitted."
                    },
                    "cwd": {
                        "type": "string",
                        "description": "Optional working directory relative to the current workspace."
                    },
                    "background": {
                        "type": "boolean",
                        "description": "If true, start asynchronously and return handle immediately; await later with wait_subagent. Defaults to true for `tasks` groups so the main agent stays responsive to user messages, can `send_message` to running subagents, and reports each result as it finishes (pass `background: false` to block synchronously). Defaults to false for a single task."
                    },
                    "persistent": {
                        "type": "boolean",
                        "description": "If true, persist this worker's conversation as a reusable Typo session (reopenable on later turns via `session_id`). Uses `session_id` if provided, otherwise derives one from `handle`."
                    },
                    "session_id": {
                        "type": "string",
                        "description": "Optional persistent Typo session ID (ASCII letters, digits, '-' or '_') to create or reopen for this worker. Passing the same `session_id` on a later `subagent` call resumes that worker's full conversation history."
                    },
                    "timeout_secs": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "Optional maximum execution time in seconds. Omit for no practical limit (24h). With tasks it applies to each child."
                    },
                    "max_turns": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "Optional maximum LLM turns for the subagent. With tasks it applies to each child. Only native and Claude Code children can be limited this way."
                    }
                }
            }
        }
    };
    workflow::extend_schema(&mut def["function"]["parameters"]);
    def
}

const USER_STOPPED: &str = "The user stopped this agent.";

fn send_message_definition() -> Value {
    object! {
        "type": "function",
        "function": {
            "name": "send_message",
            "description": "Send an authenticated native bus message to another subagent (by handle or id), 'coordinator', 'siblings', 'tree', 'session:<id>' (same-folder peer session), or 'workspace'. Messaging a subagent of yours that has completed continues it with its earlier conversation and the same tools and permissions; get the answer with wait_subagent, or set expect_reply. Stopped, failed and external-harness subagents cannot be continued. To send a reviewer's problems back, message the agent that built the work, then the same reviewer.",
            "parameters": {
                "type": "object",
                "properties": {
                    "to": {
                        "type": "string",
                        "description": "Recipient: subagent handle/id, 'coordinator', 'siblings', 'tree', 'session:<id>', or 'workspace'."
                    },
                    "message": {
                        "type": "string",
                        "description": "Message body to send."
                    },
                    "topic": {
                        "type": "string",
                        "description": "Optional short topic tag (e.g. 'findings', 'question', 'sync')."
                    },
                    "expect_reply": {
                        "type": "boolean",
                        "description": "If true, wait up to timeout_secs for a reply message from the recipient."
                    },
                    "timeout_secs": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "Reply wait timeout in seconds when expect_reply is true (default 30)."
                    }
                },
                "required": ["to", "message"]
            }
        }
    }
}

fn list_peers_definition() -> Value {
    object! {
        "type": "function",
        "function": {
            "name": "list_peers",
            "description": "List active/completed subagents in this tree (handle, id, parent, depth, status, active tool) and any discovered live Typo peer sessions running in the same workspace folder.",
            "parameters": {
                "type": "object",
                "properties": {
                    "include_completed": {
                        "type": "boolean",
                        "description": "Include completed/failed subagents (default true)."
                    }
                }
            }
        }
    }
}

fn wait_subagent_definition() -> Value {
    object! {
        "type": "function",
        "function": {
            "name": "wait_subagent",
            "description": "Await completion of one or all background subagents, inspect current status, or abort a running subagent. Without subagent_id it returns as soon as some agents finish, with the results you do not have yet, long ones shortened: tell the user briefly what came in, then call it again for the rest. With subagent_id it returns that agent's full report, including agents from tasks or a workflow.",
            "parameters": {
                "type": "object",
                "properties": {
                    "subagent_id": {
                        "type": "string",
                        "description": "Subagent id or handle. Omit to apply to all running background subagents."
                    },
                    "action": {
                        "type": "string",
                        "enum": ["wait", "wait_all", "status", "abort"],
                        "description": "Action to perform (default 'wait'). 'wait_all' waits until every background agent is done."
                    },
                    "timeout_secs": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "Wait timeout in seconds (default 120)."
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Live state records (for TUI docked strip, Kimi /tasks browser & events)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubagentStatus {
    Queued,
    Running,
    Completed,
    Failed,
    Aborted,
}

impl SubagentStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Aborted => "aborted",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Aborted)
    }
}

#[derive(Clone, Debug)]
pub struct SubagentToolTrace {
    pub name: String,
    pub summary: String,
    pub status: String,
    pub duration_ms: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct SubagentUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
    pub cost: f64,
    /// TIMP answers of unknown cost.
    pub timp_unknown: i64,
}

impl SubagentUsage {
    pub fn add_from_value(&mut self, usage: &Value) {
        if !usage.is_object() {
            return;
        }
        self.input_tokens += usage["input"].as_u64().unwrap_or(0);
        self.output_tokens += usage["output"].as_u64().unwrap_or(0);
        let total = usage["totalTokens"].as_u64().unwrap_or_else(|| {
            usage["input"].as_u64().unwrap_or(0) + usage["output"].as_u64().unwrap_or(0)
        });
        self.total_tokens += total;
        self.cost += usage["cost"]["total"]
            .as_f64()
            .or_else(|| usage["cost"].as_f64())
            .unwrap_or(0.0);
        self.timp_unknown += crate::timp::unknown(usage);
    }

    /// Reads both spellings: live updates say `input`, saved records say `inputTokens`.
    fn from_json(usage: &Value) -> Self {
        let read = |short: &str, long: &str| usage[short].as_u64().or_else(|| usage[long].as_u64()).unwrap_or(0);
        Self {
            input_tokens: read("input", "inputTokens"),
            output_tokens: read("output", "outputTokens"),
            total_tokens: read("totalTokens", "totalTokens"),
            cost: usage["cost"].as_f64().unwrap_or(0.0),
            timp_unknown: crate::timp::unknown(usage),
        }
    }

    pub fn to_json(&self) -> Value {
        object! {
            "input": self.input_tokens,
            "output": self.output_tokens,
            "totalTokens": self.total_tokens,
            "cost": self.cost,
            "timpUnknown": self.timp_unknown,
        }
    }
}

#[derive(Clone, Debug)]
pub struct BusMessageRecord {
    pub id: String,
    pub timestamp_ms: u64,
    pub from_id: String,
    pub from_handle: String,
    pub from_depth: u32,
    pub trust_tier: String,
    pub to_label: String,
    pub topic: Option<String>,
    pub text: String,
    /// The recipient reported taking it in (direct typo children do).
    pub read: bool,
}

impl BusMessageRecord {
    pub fn from_envelope(env: &MessageEnvelope) -> Self {
        Self {
            id: env.id.clone(),
            timestamp_ms: env.timestamp_ms,
            from_id: env.from.agent_id.clone(),
            from_handle: if env.from.handle.is_empty() {
                env.from.agent_id.clone()
            } else {
                env.from.handle.clone()
            },
            from_depth: env.from.depth,
            trust_tier: env.from.trust_tier.as_str().to_owned(),
            to_label: env.to.display_label(),
            topic: env.topic.clone(),
            text: env.payload_text(),
            read: false,
        }
    }

    pub fn to_json(&self) -> Value {
        let mut obj = object! {
            "id": self.id.as_str(),
            "timestampMs": self.timestamp_ms,
            "fromId": self.from_id.as_str(),
            "fromHandle": self.from_handle.as_str(),
            "fromDepth": self.from_depth,
            "trustTier": self.trust_tier.as_str(),
            "to": self.to_label.as_str(),
            "text": self.text.as_str(),
        };
        if let Some(t) = &self.topic {
            obj["topic"] = t.as_str().into();
        }
        obj
    }
}

/// An agent that met the shared spending limit: stopped, not failed.
pub(crate) const STOPPED_AT_LIMIT: &str = "Agent stopped at the spending limit.";

/// What to report for a child that `max_turns` cut off. One that still answered before the
/// abort reached it (`unfinished` is false) keeps its answer.
fn stopped_at_turns(cut_off: Option<usize>, unfinished: bool) -> Option<String> {
    cut_off.filter(|_| unfinished).map(turn_limit_message)
}

fn turn_limit_message(max: usize) -> String {
    let turns = if max == 1 { "turn" } else { "turns" };
    format!("Subagent stopped at its limit of {max} {turns} before finishing (max_turns). Raise max_turns to let it finish.")
}

#[derive(Clone, Debug)]
pub struct SubagentRecord {
    pub id: String,
    pub handle: String,
    pub role: String,
    pub parent_id: String,
    pub depth: u32,
    pub max_depth: u32,
    pub background: bool,
    pub task: String,
    pub provider: String,
    pub model: String,
    pub mode: String,
    pub allowed_tools: Vec<String>,
    pub harness: String,
    pub transport: String,
    pub status: SubagentStatus,
    pub started_at: Instant,
    pub started_ms: u64,
    pub finished_at: Option<Instant>,
    pub active_tool: Option<String>,
    pub tool_calls: Vec<SubagentToolTrace>,
    pub transcript: String,
    pub messages_count: usize,
    pub usage: SubagentUsage,
    pub final_output: Option<String>,
    pub error: Option<String>,
    pub pid: Option<u32>,
    pub persistent_session_id: Option<String>,
    pub result_file: Option<PathBuf>,
    /// How many times it has been started: a continued agent is a new run of the same id.
    pub run: u32,
    /// When its progress was last sent, and the text that came since.
    pub(crate) sent: Option<(Instant, String)>,
    /// Its request waits for a free slot at the provider.
    pub(crate) in_line: bool,
    /// Approximate streamed characters (thinking + text + tool args) for live token telemetry.
    pub(crate) stream_chars: usize,
    /// Permission questions the coordinator answered for this agent, newest last.
    pub(crate) answered: Vec<answer::Answered>,
}

impl SubagentRecord {
    pub fn elapsed_ms(&self) -> u64 {
        let end = self.finished_at.unwrap_or_else(Instant::now);
        end.saturating_duration_since(self.started_at).as_millis() as u64
    }

    pub fn latest_snippet(&self) -> String {
        self.transcript
            .lines()
            .rev()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("")
            .chars()
            .take(120)
            .collect()
    }

    pub fn progress_details(&self, text_delta: Option<&str>) -> Value {
        let mut tool_calls = Value::new_array();
        for t in &self.tool_calls {
            let mut item = object! {
                "name": t.name.as_str(),
                "summary": t.summary.as_str(),
                "status": t.status.as_str(),
            };
            if let Some(ms) = t.duration_ms {
                item["durationMs"] = ms.into();
            }
            let _ = tool_calls.push(item);
        }
        let mut allowed_tools = Value::new_array();
        for t in &self.allowed_tools {
            let _ = allowed_tools.push(t.as_str());
        }
        let mut details = object! {
            "kind": "subagent",
            "subagentId": self.id.as_str(),
            "handle": self.handle.as_str(),
            "role": self.role.as_str(),
            "parentId": self.parent_id.as_str(),
            "depth": self.depth,
            "maxDepth": self.max_depth,
            "background": self.background,
            "task": self.task.as_str(),
            "provider": self.provider.as_str(),
            "model": self.model.as_str(),
            "mode": self.mode.as_str(),
            "allowedTools": allowed_tools,
            "harness": self.harness.as_str(),
            "transport": self.transport.as_str(),
            "status": self.status.as_str(),
            "snippet": self.latest_snippet(),
            "toolCalls": tool_calls,
            "typoAnswered": answer::answers_json(&self.answered),
            "messagesCount": self.messages_count,
            "usage": self.usage.to_json(),
            "elapsedMs": self.elapsed_ms(),
            "run": self.run,
        };
        if !self.transcript.is_empty() {
            details["transcript"] = self.transcript.as_str().into();
        }
        if let Some(out) = &self.final_output {
            details["finalOutput"] = out.as_str().into();
        }
        if let Some(tool) = &self.active_tool {
            details["activeTool"] = tool.as_str().into();
        }
        if let Some(delta) = text_delta
            && !delta.is_empty()
        {
            details["textDelta"] = delta.into();
        }
        if let Some(err) = &self.error {
            details["error"] = err.as_str().into();
        }
        details
    }
}

#[derive(Clone, Debug)]
pub struct ActiveSubagentSummary {
    pub id: String,
    pub handle: String,
    pub role: String,
    pub depth: u32,
    pub status: SubagentStatus,
    pub active_tool: Option<String>,
    pub snippet: String,
    pub elapsed_ms: u64,
    pub total_tokens: u64,
    pub messages_count: usize,
}

#[derive(Clone, Debug)]
pub struct SubagentSnapshot {
    /// The session that was opened again had agents; those that finished are not listed.
    pub earlier: bool,
    pub records: Vec<SubagentRecord>,
    /// Agents whose conversation this session still holds, so a message can continue them.
    pub resumable: std::collections::HashSet<String>,
    pub messages: Vec<BusMessageRecord>,
    pub peers: Vec<PeerInfo>,
    pub peer_bus_enabled: bool,
    pub workspace_hash: Option<String>,
    pub self_address: AgentAddress,
    pub max_depth: u32,
}

// ---------------------------------------------------------------------------
// Running child completion handle (for background subagents & abort reaping)
// ---------------------------------------------------------------------------

struct RunningChild {
    cancel: Cancellation,
    done: Arc<(Mutex<bool>, Condvar)>,
    pid: Arc<Mutex<Option<u32>>>,
    /// The parent's session stays held until the agent is done, also after the turn that started it.
    _working: Option<Arc<crate::session::Working>>,
}

impl RunningChild {
    fn new(cancel: Cancellation, working: Option<Arc<crate::session::Working>>) -> Self {
        Self {
            _working: working,
            cancel,
            done: Arc::new((Mutex::new(false), Condvar::new())),
            pid: Arc::new(Mutex::new(None)),
        }
    }

    fn mark_done(&self) {
        let (lock, cvar) = &*self.done;
        *lock.lock().unwrap() = true;
        cvar.notify_all();
    }

    fn wait_timeout(&self, timeout: Duration) -> bool {
        let (lock, cvar) = &*self.done;
        let guard = lock.lock().unwrap();
        if *guard {
            return true;
        }
        let (guard, _) = cvar.wait_timeout(guard, timeout).unwrap();
        *guard
    }
}

// ---------------------------------------------------------------------------
// SubagentManager
// ---------------------------------------------------------------------------

pub type SubagentEventHook = Arc<dyn Fn(Value) + Send + Sync>;

#[derive(Clone, Copy, Default)]
struct ParentPolicy {
    mode: Option<crate::permissions::PermissionMode>,
    no_context_files: bool,
    /// The parent has a user who can answer a child's approval requests.
    can_ask: bool,
    /// The parent has `deny` or `ask` rules, or hooks that check tool calls. Only
    /// native children can apply those.
    has_rules: bool,
    /// The money the parent has left under its spending limit.
    spend_left: Option<f64>,
    /// The parent's user chose "Allow all file changes until you exit".
    allow_edits: bool,
}

/// Map the parent's rights onto another vendor's CLI, which cannot take Typo's
/// tool list or rules. Returns (everything the parent has, read-only): when a
/// tool that changes files is missing, the child only reads, because these CLIs
/// cannot be given some of them.
fn external_access(policy: ParentPolicy, read_only: bool, tools: &[String]) -> (bool, bool) {
    let has = |name: &&str| tools.iter().any(|t| t == name);
    let coding = ["bash", "edit", "write"];
    let read_only = read_only || !coding.iter().all(has);
    let full = !read_only
        && !policy.has_rules
        && policy.mode == Some(crate::permissions::PermissionMode::Unrestricted);
    (full, read_only)
}

impl ChildLaunchSpec {
    /// The parent runs without permission checks and has no rules of its own, so it would
    /// not have asked either.
    pub(crate) fn parent_unrestricted(&self) -> bool {
        !self.policy.has_rules && self.policy.mode == Some(crate::permissions::PermissionMode::Unrestricted)
    }

    /// The one name people see: the given name or title, else `Agent N`.
    fn shown_name(&self) -> String {
        crate::interactive::tasks::agent_name(&self.id, &self.handle, &self.role)
            .unwrap_or_else(|| format!("Agent {}", self.id.strip_prefix("sa-").unwrap_or(&self.id)))
    }
}

impl ParentPolicy {
    #[cfg(unix)]
    fn apply_rpc(self, cmd: &mut Command) {
        if let Some(left) = self.spend_left {
            cmd.arg("--spend-limit").arg(if left.is_finite() { format!("{left:.6}") } else { "off".to_owned() });
        }
        if let Some(mode) = self.mode {
            cmd.arg("--permission-mode").arg(mode.as_str());
        }
        if self.no_context_files {
            cmd.arg("--no-context-files");
        }
        if self.can_ask {
            cmd.env(ask::ENV_SUBAGENT_ASK, "1");
        } else {
            cmd.env_remove(ask::ENV_SUBAGENT_ASK);
        }
        if self.has_rules {
            cmd.env(ENV_SUBAGENT_HAS_RULES, "1");
        } else {
            cmd.env_remove(ENV_SUBAGENT_HAS_RULES);
        }
        if self.allow_edits {
            cmd.env(ENV_SUBAGENT_ALLOW_EDITS, "1");
        } else {
            cmd.env_remove(ENV_SUBAGENT_ALLOW_EDITS);
        }
    }
}

pub(crate) const STOPPED_ENTRY: &str = "typo.agents-stopped";
pub(crate) const STOPPED_AT_CLOSE: &str = "Stopped when Typo closed. It did not finish.";
pub(crate) const STOPPED_AT_SWITCH: &str = "Stopped when you switched sessions. It did not finish.";

fn record_json(r: &SubagentRecord) -> Value {
    let mut tools_arr = Value::new_array();
    for t in &r.allowed_tools {
        let _ = tools_arr.push(t.as_str());
    }
    object! {
        id: r.id.as_str(),
        handle: r.handle.as_str(),
        role: r.role.as_str(),
        parentId: r.parent_id.as_str(),
        depth: r.depth,
        maxDepth: r.max_depth,
        background: r.background,
        task: r.task.as_str(),
        provider: r.provider.as_str(),
        model: r.model.as_str(),
        mode: r.mode.as_str(),
        allowedTools: tools_arr,
        harness: r.harness.as_str(),
        transport: r.transport.as_str(),
        status: r.status.as_str(),
        startedMs: r.started_ms,
        activeTool: r.active_tool.clone(),
        transcript: r.transcript.as_str(),
        messagesCount: r.messages_count,
        usage: {
            inputTokens: r.usage.input_tokens,
            outputTokens: r.usage.output_tokens,
            totalTokens: r.usage.total_tokens,
            cost: r.usage.cost,
        },
        finalOutput: r.final_output.clone(),
        error: r.error.clone(),
        pid: r.pid,
        resultFile: r.result_file.as_ref().map(|p| p.to_string_lossy().into_owned()),
        typoAnswered: answer::answers_json(&r.answered),
    }
}

pub struct SubagentManager {
    pub config: SubagentConfig,
    parent_policy: Mutex<ParentPolicy>,
    /// Limits from the user's agent files, applied to group and workflow roles.
    role_limits: Mutex<crate::agents_mode::RoleLimits>,
    search_tools: Mutex<Vec<&'static str>>,
    /// What each agent spent that a saved tool result already counts.
    billed: Mutex<HashMap<String, SubagentUsage>>,
    /// Finished agents whose result the conversation already has.
    told: Mutex<std::collections::HashSet<String>>,
    /// Held from the choice of an agent's name until it is on the list: several start at once.
    naming: Mutex<()>,
    working: Mutex<std::sync::Weak<crate::session::Working>>,
    /// Messages that arrived while `send_message` waited for another one's reply.
    held: Mutex<Vec<MessageEnvelope>>,
    /// The parent's current provider and tools, which a continued child may not exceed.
    parent_scope: Mutex<Option<(String, Vec<String>)>>,
    /// The parent session's own model, which answers its agents' routine questions.
    /// `None` (no connection, a client that answers approvals itself) sends every question up.
    /// With the `provider/model` it asks, so a switch can be checked.
    coordinator: Mutex<Option<(String, answer::Coordinator)>>,
    /// The accounts of the parent's turn (`accounts::Pins`): every agent started now gets them.
    accounts: Mutex<crate::accounts::Pins>,
    /// The user's own recent messages, given to the coordinator.
    user_said: Mutex<Vec<String>>,
    /// The parent session waits for a go-ahead on a `/plan`.
    parent_planning: AtomicBool,
    /// The provider the user chose since the scope was last set, while a turn is still running.
    newest_provider: Mutex<Option<String>>,
    /// False when the session switched `submit_review` off: a workflow reviewer then only reports.
    review_blocked: AtomicBool,
    max_depth_limit: std::sync::atomic::AtomicU32,
    cwd: PathBuf,
    rule_anchor: std::sync::OnceLock<PathBuf>,
    session_id: String,
    self_address: AgentAddress,
    #[cfg(unix)]
    tree_server: Mutex<Option<Arc<LocalUdsBusServer>>>,
    #[cfg(unix)]
    tree_client: Mutex<Option<Arc<LocalUdsTransport>>>,
    in_process_bus: Mutex<Option<Arc<InProcessBus>>>,
    in_process_transport: Mutex<Option<Arc<InProcessBusTransport>>>,
    #[cfg(unix)]
    workspace_bus: Mutex<Option<Arc<WorkspacePeerBus>>>,
    records: Mutex<Vec<SubagentRecord>>,
    bus_messages: Mutex<Vec<BusMessageRecord>>,
    running: Mutex<HashMap<String, Arc<RunningChild>>>,
    group_slots: group::Slots,
    abort_generation: AtomicU64,
    /// Finished background agents the user has already been told about.
    reported_finished: Mutex<std::collections::HashSet<String>>,
    /// Ended background agents the conversation has been told about.
    noted: Mutex<std::collections::HashSet<String>>,
    /// Waiting messages the idle editor has shown, and those it has started a turn for.
    shown: Mutex<std::collections::HashSet<String>>,
    answering: Mutex<std::collections::HashSet<String>>,
    active_count: AtomicUsize,
    /// What the user did to an agent from the panel, told with its result.
    user_notes: Mutex<std::collections::HashMap<String, Vec<String>>>,
    total_spawned: AtomicUsize,
    next_id: AtomicU64,
    event_hook: Mutex<Option<SubagentEventHook>>,
    shutdown_flag: AtomicBool,
    /// See `SubagentSnapshot::earlier`.
    earlier: AtomicBool,
    detached: AtomicBool,
    stopped_for_session_reset: AtomicBool,
    project_files_trusted: AtomicBool,
    typo_exe_override: Mutex<Option<PathBuf>>,
    /// How each native child was launched, so a finished one can be continued in the same scope.
    resumable: Mutex<HashMap<String, ChildLaunchSpec>>,
    /// Private (`0700`) folder of child conversations, removed when this manager shuts down.
    conversations: std::sync::OnceLock<Option<PathBuf>>,
}

impl SubagentManager {
    pub fn new(
        config: SubagentConfig,
        cwd: PathBuf,
        session_id: String,
        model: Option<String>,
    ) -> Result<Arc<Self>, Error> {
        let self_address = AgentAddress {
            node_id: "local".to_owned(),
            session_id: session_id.clone(),
            agent_id: config.self_id.clone(),
            handle: config.self_handle.clone(),
            depth: config.depth,
            trust_tier: if config.depth == 0 {
                TrustTier::Coordinator
            } else {
                TrustTier::Subagent
            },
        };

        let mgr = Arc::new(Self {
            max_depth_limit: std::sync::atomic::AtomicU32::new(config.max_depth),
            config: config.clone(),
            cwd: cwd.clone(),
            rule_anchor: Default::default(),
            session_id: session_id.clone(),
            self_address: self_address.clone(),
            #[cfg(unix)]
            tree_server: Mutex::new(None),
            #[cfg(unix)]
            tree_client: Mutex::new(None),
            in_process_bus: Mutex::new(None),
            in_process_transport: Mutex::new(None),
            #[cfg(unix)]
            workspace_bus: Mutex::new(None),
            records: Mutex::new(Vec::new()),
            bus_messages: Mutex::new(Vec::new()),
            running: Mutex::new(HashMap::new()),
            parent_policy: Mutex::default(),
            role_limits: Mutex::default(),
            search_tools: Mutex::default(),
            billed: Mutex::default(),
            told: Mutex::default(),
            naming: Mutex::default(),
            working: Default::default(),
            held: Mutex::default(),
            parent_scope: Mutex::default(),
            coordinator: Mutex::default(),
            accounts: Mutex::default(),
            user_said: Mutex::default(),
            parent_planning: AtomicBool::new(false),
            newest_provider: Mutex::default(),
            review_blocked: AtomicBool::new(false),
            group_slots: group::Slots::default(),
            abort_generation: AtomicU64::new(0),
            reported_finished: Mutex::default(),
            noted: Mutex::default(),
            shown: Mutex::default(),
            answering: Mutex::default(),
            active_count: AtomicUsize::new(0),
            user_notes: Default::default(),
            total_spawned: AtomicUsize::new(0),
            next_id: AtomicU64::new(1),
            event_hook: Mutex::new(None),
            shutdown_flag: AtomicBool::new(false),
            earlier: AtomicBool::new(false),
            detached: AtomicBool::new(false),
            stopped_for_session_reset: AtomicBool::new(false),
            project_files_trusted: AtomicBool::new(false),
            typo_exe_override: Mutex::new(None),
            resumable: Mutex::default(),
            conversations: Default::default(),
        });

        if mgr.config.is_child()
            && let Some(first) = std::env::var(ENV_SUBAGENT_FIRST_CHILD).ok().and_then(|v| v.parse().ok())
        {
            mgr.next_id.fetch_max(first, Ordering::Relaxed);
        }

        #[cfg(unix)]
        if mgr.config.is_child() && std::env::var_os("TYPO_SUBAGENT_DETACHED").is_some_and(|v| v == "1") {
            stop_when_parent_exits();
        }

        // If spawned as an RPC child with Tree Bus env vars, attach immediately!
        #[cfg(unix)]
        if let (Ok(sock), Ok(token)) = (
            std::env::var(ENV_BUS_SOCKET),
            std::env::var(ENV_BUS_TOKEN),
        ) && !sock.is_empty()
            && !token.is_empty()
        {
            let transport = LocalUdsTransport::connect(
                Path::new(&sock),
                &token,
                self_address.clone(),
                &config.self_handle,
                model.as_deref(),
            )?;
            *mgr.tree_client.lock().unwrap() = Some(transport);
        }

        // If workspace peer bus was requested, start it now and surface any error.
        if config.peer_bus_enabled
            && let Err(err) = mgr.set_peer_bus_enabled(true, model)
        {
            eprintln!("Warning: failed to start workspace peer bus (--peer-bus): {err}");
        }

        Ok(mgr)
    }

    /// Create a child manager attached to an existing in-process bus (for
    /// `SubagentTransportKind::InProcess` recursive subagents).
    pub fn new_in_process_child(
        config: SubagentConfig,
        cwd: PathBuf,
        session_id: String,
        bus: Arc<InProcessBus>,
        role: &str,
        model: Option<String>,
    ) -> Arc<Self> {
        let self_address = AgentAddress {
            node_id: "local".to_owned(),
            session_id: session_id.clone(),
            agent_id: config.self_id.clone(),
            handle: config.self_handle.clone(),
            depth: config.depth,
            trust_tier: TrustTier::Subagent,
        };
        let transport = bus.register(self_address.clone(), role, model);
        let max_depth_limit = std::sync::atomic::AtomicU32::new(config.max_depth);
        Arc::new(Self {
            max_depth_limit,
            config,
            cwd,
            rule_anchor: Default::default(),
            session_id,
            self_address,
            #[cfg(unix)]
            tree_server: Mutex::new(None),
            #[cfg(unix)]
            tree_client: Mutex::new(None),
            in_process_bus: Mutex::new(Some(bus)),
            in_process_transport: Mutex::new(Some(transport)),
            #[cfg(unix)]
            workspace_bus: Mutex::new(None),
            records: Mutex::new(Vec::new()),
            bus_messages: Mutex::new(Vec::new()),
            running: Mutex::new(HashMap::new()),
            parent_policy: Mutex::default(),
            role_limits: Mutex::default(),
            search_tools: Mutex::default(),
            billed: Mutex::default(),
            told: Mutex::default(),
            naming: Mutex::default(),
            working: Default::default(),
            held: Mutex::default(),
            parent_scope: Mutex::default(),
            coordinator: Mutex::default(),
            accounts: Mutex::default(),
            user_said: Mutex::default(),
            parent_planning: AtomicBool::new(false),
            newest_provider: Mutex::default(),
            review_blocked: AtomicBool::new(false),
            group_slots: group::Slots::default(),
            abort_generation: AtomicU64::new(0),
            reported_finished: Mutex::default(),
            noted: Mutex::default(),
            shown: Mutex::default(),
            answering: Mutex::default(),
            active_count: AtomicUsize::new(0),
            user_notes: Default::default(),
            total_spawned: AtomicUsize::new(0),
            next_id: AtomicU64::new(1),
            event_hook: Mutex::new(None),
            shutdown_flag: AtomicBool::new(false),
            earlier: AtomicBool::new(false),
            detached: AtomicBool::new(false),
            stopped_for_session_reset: AtomicBool::new(false),
            project_files_trusted: AtomicBool::new(false),
            typo_exe_override: Mutex::new(None),
            resumable: Mutex::default(),
            conversations: Default::default(),
        })
    }

    /// The folder the first session of this agent tree works in. The user's relative `deny`
    /// and `ask` paths also hold from there in an agent started in another folder.
    pub(crate) fn rule_anchor(&self) -> &Path {
        self.rule_anchor.get_or_init(|| {
            std::env::var_os(ENV_SUBAGENT_RULE_ANCHOR)
                .filter(|_| self.config.is_child())
                .map_or_else(|| self.cwd.clone(), PathBuf::from)
        })
    }

    pub fn set_event_hook(&self, hook: SubagentEventHook) {
        *self.event_hook.lock().unwrap() = Some(hook);
    }

    fn emit_hook(&self, event: Value) {
        if let Some(hook) = self.event_hook.lock().unwrap().clone() {
            hook(event);
        }
    }

    fn record_bus_message(self: &Arc<Self>, env: &MessageEnvelope) {
        let rec = BusMessageRecord::from_envelope(env);
        self.add_message(rec);
    }

    fn add_message(&self, rec: BusMessageRecord) {
        {
            let mut msgs = self.bus_messages.lock().unwrap();
            msgs.push(rec.clone());
            if msgs.len() > 256 {
                let excess = msgs.len() - 256;
                msgs.drain(..excess);
            }
        }
        {
            let mut records = self.records.lock().unwrap();
            for sub in records.iter_mut() {
                if sub.id == rec.from_id
                    || sub.handle.eq_ignore_ascii_case(&rec.from_handle)
                    || sub.id == rec.to_label
                    || sub.handle.eq_ignore_ascii_case(&rec.to_label)
                {
                    sub.messages_count += 1;
                }
            }
        }
        self.emit_hook(object! {
            "type": "agent_message",
            "message": rec.to_json(),
        });
    }

    fn make_observer(self: &Arc<Self>) -> BusObserver {
        let weak = Arc::downgrade(self);
        Arc::new(move |env: &MessageEnvelope| {
            if let Some(mgr) = weak.upgrade() {
                mgr.record_bus_message(env);
            }
        })
    }

    /// Lazily start the local UDS Tree Bus server (root coordinator or nested
    /// parent launching RPC children).
    #[cfg(unix)]
    fn ensure_tree_server(
        self: &Arc<Self>,
        model: Option<String>,
    ) -> Result<Arc<LocalUdsBusServer>, Error> {
        let server = {
            let mut guard = self.tree_server.lock().unwrap();
            if let Some(server) = guard.as_ref() {
                return Ok(server.clone());
            }
            let server = LocalUdsBusServer::start(self.self_address.clone(), model)?;
            server.set_spawn_budget(self.config.max_total_in_tree);
            server.set_observer(self.make_observer());
            *guard = Some(server.clone());
            server
        };
        // Read workspace_bus AFTER dropping tree_server guard to prevent lock inversion.
        if let Some(ws) = self.workspace_bus.lock().unwrap().clone() {
            server.attach_workspace_bus(Some(ws));
        }
        Ok(server)
    }

    /// Lazily initialize the in-process bus for `SubagentTransportKind::InProcess`.
    fn ensure_in_process_bus(
        self: &Arc<Self>,
        model: Option<String>,
    ) -> Result<(Arc<InProcessBus>, Arc<InProcessBusTransport>), Error> {
        let mut bus_guard = self.in_process_bus.lock().unwrap();
        let mut tr_guard = self.in_process_transport.lock().unwrap();
        if let (Some(bus), Some(tr)) = (bus_guard.as_ref(), tr_guard.as_ref()) {
            return Ok((bus.clone(), tr.clone()));
        }
        let bus = InProcessBus::with_spawn_budget(self.config.max_total_in_tree)?;
        bus.set_observer(self.make_observer());
        let tr = bus.register(self.self_address.clone(), "Coordinator", model);
        *bus_guard = Some(bus.clone());
        *tr_guard = Some(tr.clone());
        Ok((bus, tr))
    }

    /// Enable or disable the opt-in same-folder Workspace Peer Bus at runtime
    /// (called by `--peer-bus` and `/peers on|off`).
    pub fn set_peer_bus_enabled(
        self: &Arc<Self>,
        enabled: bool,
        model: Option<String>,
    ) -> Result<bool, Error> {
        #[cfg(unix)]
        {
            let attached: Option<Arc<WorkspacePeerBus>> = {
                let mut ws_guard = self.workspace_bus.lock().unwrap();
                if enabled {
                    if ws_guard.is_none() {
                        let ws = WorkspacePeerBus::start(
                            &self.cwd,
                            self.session_id.clone(),
                            self.self_address.handle.clone(),
                            model,
                        )?;
                        ws.set_observer(self.make_observer());
                        *ws_guard = Some(ws);
                    }
                    ws_guard.clone()
                } else {
                    if let Some(ws) = ws_guard.take() {
                        ws.shutdown();
                    }
                    None
                }
            };
            // Attach/detach AFTER releasing workspace_bus guard to prevent lock inversion.
            if let Some(server) = self.tree_server.lock().unwrap().clone() {
                server.attach_workspace_bus(attached);
            }
            Ok(enabled)
        }
        #[cfg(not(unix))]
        {
            let _ = (enabled, model);
            Ok(false)
        }
    }

    pub fn peer_bus_enabled(&self) -> bool {
        #[cfg(unix)]
        {
            self.workspace_bus.lock().unwrap().is_some()
        }
        #[cfg(not(unix))]
        {
            false
        }
    }

    pub fn max_depth(&self) -> u32 {
        self.max_depth_limit.load(Ordering::Relaxed)
    }

    fn try_reserve_tree_spawn(self: &Arc<Self>, model: Option<String>) -> bool {
        match self.config.transport {
            SubagentTransportKind::InProcess => {
                if let Ok((bus, _)) = self.ensure_in_process_bus(model) {
                    return bus.try_reserve_spawn();
                }
                return false;
            }
            SubagentTransportKind::LocalRpcProcess => {
                #[cfg(unix)]
                {
                    if let Some(client) = self.tree_client.lock().unwrap().clone() {
                        // Authoritative tree-wide check via coordinator; never fall back to local counter on RPC error.
                        return client.try_reserve_spawn().unwrap_or(false);
                    }
                    // Root coordinator: ensure the central UDS Tree Bus server exists BEFORE reserving
                    // so the very first spawn charges the authoritative tree-wide counter.
                    if let Ok(server) = self.ensure_tree_server(model) {
                        return server.try_reserve_spawn();
                    }
                    return false;
                }
            }
        }
        #[allow(unreachable_code)]
        {
            let prev = self.total_spawned.fetch_add(1, Ordering::SeqCst);
            if prev >= self.config.max_total_in_tree {
                self.total_spawned.fetch_sub(1, Ordering::SeqCst);
                return false;
            }
            true
        }
    }

    /// Install a cancellation hook so an authenticated `MessageKind::Abort`
    /// delivered over the Tree Bus immediately aborts this subagent's active
    /// turn and any nested children.
    pub fn set_remote_abort_target(self: &Arc<Self>, cancel: Cancellation) {
        #[cfg(unix)]
        if let Some(client) = self.tree_client.lock().unwrap().clone() {
            let mgr = Arc::clone(self);
            client.set_abort_handler(Arc::new(move || {
                cancel.abort();
                let mgr_bg = Arc::clone(&mgr);
                let _ = std::thread::Builder::new()
                    .name("typo-sa-remote-abort".to_owned())
                    .spawn(move || mgr_bg.abort_all());
            }));
        }
    }

    fn release_tree_spawn(&self) {
        if let Some(bus) = self.in_process_bus.lock().unwrap().clone() {
            bus.release_spawn_reservation();
            return;
        }
        #[cfg(unix)]
        if let Some(client) = self.tree_client.lock().unwrap().clone() {
            client.release_spawn_reservation();
            return;
        }
        #[cfg(unix)]
        if let Some(server) = self.tree_server.lock().unwrap().clone() {
            server.release_spawn_reservation();
            return;
        }
        self.total_spawned.fetch_sub(1, Ordering::SeqCst);
    }

    /// Upsert a descendant (grandchild+) subagent record streamed from a child
    /// RPC process so the root coordinator's `/tasks` and `list_subagents` show
    /// the full recursive tree. Returns `Some(details)` if the update should be
    /// forwarded to RPC/UI subscribers, or `None` if the descendant is already
    /// in a terminal state (e.g. coordinator already aborted it).
    fn upsert_descendant_from_details(&self, d: &Value) -> Option<Value> {
        let id = d["subagentId"].as_str().filter(|s| !s.is_empty())?;
        let status = match d["status"].as_str().unwrap_or("running") {
            "queued" => SubagentStatus::Queued,
            "completed" => SubagentStatus::Completed,
            "failed" => SubagentStatus::Failed,
            "aborted" => SubagentStatus::Aborted,
            _ => SubagentStatus::Running,
        };
        let mut guard = self.records.lock().unwrap();
        let allowed_tools: Vec<String> = d["allowedTools"]
            .members()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        if let Some(existing) = guard.iter_mut().find(|r| r.id == id) {
            // Once a descendant has reached a terminal state (e.g. coordinator aborted it),
            // never let an in-flight update overwrite it or leak stale running/failed frames.
            // A later run of the same id (a continued agent) is not stale: take it in.
            let run = d["run"].as_u32().unwrap_or(0);
            if existing.status.is_terminal() {
                if run <= existing.run {
                    return None;
                }
                existing.finished_at = None;
                existing.final_output = None;
                existing.error = None;
            }
            existing.run = existing.run.max(run);
            existing.status = status;
            if status.is_terminal() && existing.finished_at.is_none() {
                existing.finished_at = Some(Instant::now());
            }
            if !allowed_tools.is_empty() {
                existing.allowed_tools = allowed_tools;
            }
            existing.active_tool = d["activeTool"].as_str().map(str::to_owned);
            if let Some(full_tr) = d["transcript"].as_str().filter(|s| !s.is_empty()) {
                existing.transcript = full_tr.to_owned();
            } else if let Some(delta) = d["textDelta"].as_str() {
                existing.transcript.push_str(delta);
            }
            if let Some(out) = d["finalOutput"].as_str().filter(|s| !s.is_empty()) {
                existing.final_output = Some(out.to_owned());
                if existing.transcript.is_empty() {
                    existing.transcript = out.to_owned();
                }
            }
            if let Some(err) = d["error"].as_str().filter(|s| !s.is_empty()) {
                existing.error = Some(err.to_owned());
            }
            existing.messages_count = d["messagesCount"]
                .as_usize()
                .unwrap_or(existing.messages_count);
            if d["usage"].is_object() {
                existing.usage = SubagentUsage::from_json(&d["usage"]);
            }
            if d["typoAnswered"].is_array() {
                existing.answered = answer::answers_from_json(&d["typoAnswered"]);
            }
            if d["toolCalls"].is_array() {
                existing.tool_calls = d["toolCalls"]
                    .members()
                    .map(|tc| SubagentToolTrace {
                        name: tc["name"].as_str().unwrap_or("tool").to_owned(),
                        summary: tc["summary"].as_str().unwrap_or("").to_owned(),
                        status: tc["status"].as_str().unwrap_or("ok").to_owned(),
                        duration_ms: tc["durationMs"].as_u64(),
                    })
                    .collect();
            }
            Some(existing.progress_details(d["textDelta"].as_str()))
        } else {
            let parent_id = d["parentId"].as_str().unwrap_or("coordinator").to_owned();
            let transcript = d["transcript"]
                .as_str()
                .filter(|s| !s.is_empty())
                .or_else(|| d["textDelta"].as_str())
                .unwrap_or("")
                .to_owned();
            let rec = SubagentRecord {
                sent: None,
                in_line: false,
                stream_chars: 0,
                answered: answer::answers_from_json(&d["typoAnswered"]),
                id: id.to_owned(),
                handle: d["handle"].as_str().unwrap_or(id).to_owned(),
                role: d["role"].as_str().unwrap_or("Subagent").to_owned(),
                parent_id: parent_id.clone(),
                depth: d["depth"].as_u32().unwrap_or(2),
                max_depth: d["maxDepth"].as_u32().unwrap_or(self.max_depth()),
                background: d["background"] == true,
                task: d["task"].as_str().unwrap_or("").to_owned(),
                provider: d["provider"].as_str().unwrap_or("").to_owned(),
                model: d["model"].as_str().unwrap_or("").to_owned(),
                mode: d["mode"].as_str().unwrap_or("read_only").to_owned(),
                allowed_tools,
                harness: d["harness"].as_str().unwrap_or("typo").to_owned(),
                transport: d["transport"].as_str().unwrap_or("local-rpc").to_owned(),
                status,
                started_at: Instant::now(),
                started_ms: now_ms(),
                finished_at: status.is_terminal().then(Instant::now),
                active_tool: d["activeTool"].as_str().map(str::to_owned),
                tool_calls: Vec::new(),
                transcript,
                messages_count: d["messagesCount"].as_usize().unwrap_or(0),
                usage: SubagentUsage::from_json(&d["usage"]),
                final_output: d["finalOutput"].as_str().map(str::to_owned),
                error: d["error"].as_str().map(str::to_owned),
                pid: None,
                persistent_session_id: None,
                result_file: None,
                run: d["run"].as_u32().unwrap_or(0),
            };
            let details = rec.progress_details(d["textDelta"].as_str());
            // Insert directly after its parent (or after the parent's existing subtree) for clean tree order!
            if let Some(pos) = guard
                .iter()
                .rposition(|r| r.id == parent_id || r.parent_id == parent_id)
            {
                guard.insert(pos + 1, rec);
            } else {
                guard.push(rec);
            }
            Some(details)
        }
    }

    pub fn set_max_depth(&self, depth: u32) {
        self.max_depth_limit.store(depth.clamp(1, 8), Ordering::Relaxed);
    }

    pub fn workspace_hash(&self) -> Option<String> {
        #[cfg(unix)]
        {
            self.workspace_bus
                .lock()
                .unwrap()
                .as_ref()
                .map(|w| w.workspace_hash().to_owned())
        }
        #[cfg(not(unix))]
        {
            None
        }
    }

    pub fn active_summaries(&self) -> Vec<ActiveSubagentSummary> {
        self.records
            .lock()
            .unwrap()
            .iter()
            .filter(|r| matches!(r.status, SubagentStatus::Running | SubagentStatus::Queued))
            .map(|r| ActiveSubagentSummary {
                id: r.id.clone(),
                handle: r.handle.clone(),
                role: r.role.clone(),
                depth: r.depth,
                status: r.status,
                active_tool: r.active_tool.clone(),
                snippet: r.latest_snippet(),
                elapsed_ms: r.elapsed_ms(),
                total_tokens: r.usage.total_tokens,
                messages_count: r.messages_count,
            })
            .collect()
    }

    /// Agents for the live panel: the latest batch, until shortly after it ends.
    pub fn live_panel_records(&self) -> Vec<SubagentRecord> {
        let batch = crate::interactive::tasks::latest_batch(&self.records.lock().unwrap());
        if crate::interactive::tasks::batch_is_current(&batch) { batch } else { Vec::new() }
    }

    /// Agents working now, as the panel and `/tasks` count them.
    pub fn working_count(&self) -> usize {
        crate::interactive::tasks::Counts::of(&self.records.lock().unwrap()).working
    }

    /// Lightweight fingerprint `(running, recently_finished, tool_calls, total_tokens)`
    /// used by the idle prompt loop to animate running background subagents and repaint
    /// once when they finish or expire.
    pub fn live_panel_fingerprint(&self) -> (usize, usize, usize, u64) {
        const RECENT_WINDOW: Duration = Duration::from_secs(12);
        let now = Instant::now();
        let guard = self.records.lock().unwrap();
        let mut running = 0usize;
        let mut recent_done = 0usize;
        let mut tools = 0usize;
        let mut tokens = 0u64;
        for r in guard.iter() {
            if matches!(r.status, SubagentStatus::Running | SubagentStatus::Queued) {
                running += 1;
                tools += r.tool_calls.len();
                tokens = tokens.saturating_add(r.usage.total_tokens);
            } else if r
                .finished_at
                .is_some_and(|fin| now.saturating_duration_since(fin) < RECENT_WINDOW)
            {
                recent_done += 1;
                tools += r.tool_calls.len();
                tokens = tokens.saturating_add(r.usage.total_tokens);
            }
        }
        (running, recent_done, tools, tokens)
    }

    pub fn snapshot(&self) -> SubagentSnapshot {
        let records = self.records.lock().unwrap().clone();
        let messages = self.bus_messages.lock().unwrap().clone();
        let peers = self.list_all_peers();
        SubagentSnapshot {
            earlier: self.earlier.load(Ordering::Relaxed),
            records,
            resumable: self.resumable.lock().unwrap().keys().cloned().collect(),
            messages,
            peers,
            peer_bus_enabled: self.peer_bus_enabled(),
            workspace_hash: self.workspace_hash(),
            self_address: self.self_address.clone(),
            max_depth: self.max_depth(),
        }
    }

    pub fn list_all_peers(&self) -> Vec<PeerInfo> {
        let mut peers = Vec::new();
        let mut seen = std::collections::HashSet::new();

        #[cfg(unix)]
        if let Some(client) = self.tree_client.lock().unwrap().as_ref() {
            for p in client.list_peers() {
                if seen.insert(p.address.agent_id.clone()) {
                    peers.push(p);
                }
            }
        }
        #[cfg(unix)]
        if let Some(server) = self.tree_server.lock().unwrap().as_ref() {
            for p in server.list_peers() {
                if seen.insert(p.address.agent_id.clone()) {
                    peers.push(p);
                }
            }
        }
        if let Some(tr) = self.in_process_transport.lock().unwrap().as_ref() {
            for p in tr.list_peers() {
                if seen.insert(p.address.agent_id.clone()) {
                    peers.push(p);
                }
            }
        }
        #[cfg(unix)]
        if let Some(ws) = self.workspace_bus.lock().unwrap().as_ref() {
            for p in ws.list_peers() {
                if seen.insert(p.address.agent_id.clone()) {
                    peers.push(p);
                }
            }
        }
        // Always include local records so completed subagents remain inspectable.
        for rec in self.records.lock().unwrap().iter() {
            if seen.insert(rec.id.clone()) {
                peers.push(PeerInfo {
                    address: AgentAddress {
                        node_id: "local".to_owned(),
                        session_id: self.session_id.clone(),
                        agent_id: rec.id.clone(),
                        handle: rec.handle.clone(),
                        depth: rec.depth,
                        trust_tier: TrustTier::Subagent,
                    },
                    role: rec.role.clone(),
                    status: rec.status.as_str().to_owned(),
                    active_tool: rec.active_tool.clone(),
                    model: Some(format!("{}/{}", rec.provider, rec.model)),
                    pid: rec.pid,
                    transport: rec.transport.clone(),
                    started_ms: rec.started_ms,
                });
            }
        }
        peers
    }

    /// Drain all queued inbound bus messages across every attached transport
    /// (Tree Bus server, Tree Bus client, InProcess bus, Workspace Peer Bus).
    pub fn drain_inbox(self: &Arc<Self>) -> Vec<MessageEnvelope> {
        let mut out = std::mem::take(&mut *self.held.lock().unwrap());
        #[cfg(unix)]
        if let Some(server) = self.tree_server.lock().unwrap().as_ref() {
            out.extend(server.poll_coordinator_inbox());
        }
        #[cfg(unix)]
        if let Some(client) = self.tree_client.lock().unwrap().as_ref() {
            out.extend(client.poll_inbox());
        }
        if let Some(tr) = self.in_process_transport.lock().unwrap().as_ref() {
            out.extend(tr.poll_inbox());
        }
        #[cfg(unix)]
        if let Some(ws) = self.workspace_bus.lock().unwrap().as_ref() {
            out.extend(ws.poll_inbox());
        }
        out
    }

    /// Look for new messages without taking them: they stay, in order, for the next turn.
    /// Returns those not returned before.
    pub(crate) fn poll_inbox(self: &Arc<Self>) -> Vec<MessageEnvelope> {
        let all = self.drain_inbox();
        let mut shown = self.shown.lock().unwrap();
        let fresh = all.iter().filter(|env| shown.insert(env.id.clone())).cloned().collect();
        self.held.lock().unwrap().splice(0..0, all);
        fresh
    }

    /// Whether this waiting message is a question from one of this session's own working agents.
    pub(crate) fn wants_reply(&self, env: &MessageEnvelope) -> bool {
        env.kind == MessageKind::Request
            && env.from.trust_tier == crate::bus::TrustTier::Subagent
            && self.records.lock().unwrap().iter().any(|r| r.id == env.from.agent_id && !r.status.is_terminal())
    }

    /// Whether such a question has had no turn yet. `start` counts this one as its turn, so a
    /// turn that fails is not tried again and again.
    pub(crate) fn reply_wanted(&self, start: bool) -> bool {
        let held = self.held.lock().unwrap();
        let mut answering = self.answering.lock().unwrap();
        let new: Vec<_> = held.iter().filter(|env| !answering.contains(&env.id) && self.wants_reply(env)).collect();
        if start {
            answering.extend(new.iter().map(|env| env.id.clone()));
        }
        !new.is_empty()
    }

    /// Background agents that ended and whose results the conversation does not have, each
    /// named once, for the model to read before its next prompt.
    pub(crate) fn take_ended_note(&self) -> Option<String> {
        let records = self.records.lock().unwrap();
        let told = self.told.lock().unwrap();
        let mut noted = self.noted.lock().unwrap();
        let lines: Vec<String> = records
            .iter()
            .filter(|r| r.background && r.status.is_terminal() && !told.contains(&r.id) && noted.insert(r.id.clone()))
            .map(|r| format!("- {} ({}): {}", r.handle, r.id, r.status.as_str()))
            .collect();
        (!lines.is_empty()).then(|| {
            format!(
                "[From Typo, not the user: these background agents have ended and you have not read their results. Read one with wait_subagent {{\"subagent_id\":\"<id>\"}}.]\n{}",
                lines.join("\n")
            )
        })
    }

    pub fn config(&self) -> &SubagentConfig {
        &self.config
    }

    pub(crate) fn set_parent_policy(
        &self,
        mode: crate::permissions::PermissionMode,
        no_context_files: bool,
        can_ask: bool,
        has_rules: bool,
        spend_left: Option<f64>,
        allow_edits: bool,
    ) {
        *self.parent_policy.lock().unwrap() = ParentPolicy {
            spend_left,
            allow_edits,
            mode: Some(mode),
            no_context_files,
            can_ask,
            // Rules of an ancestor that this child could not load still count.
            has_rules: has_rules
                || (self.config.is_child() && std::env::var_os(ENV_SUBAGENT_HAS_RULES).is_some()),
        };
    }

    /// The sentence for the external agent this `subagent` call would start, when this
    /// session asks or checks. Groups and workflow planners are built-in roles only.
    pub(crate) fn unasked_sentence(&self, args: &Value, parent_tools: &[String]) -> Option<String> {
        let args = tidy_arguments(args);
        let (harness, _) = crate::harness::parse_harness_shorthand(
            args["harness"].as_str(),
            args["provider"].as_str(),
            args["model"].as_str(),
        );
        let harness = harness.filter(|harness| harness != "typo")?;
        let registry = crate::harness::HarnessRegistry::load(
            &self.cwd,
            &crate::resources::agent_dir().ok()?,
            self.project_files_trusted.load(Ordering::Relaxed),
        );
        let spec = registry.get(&harness).filter(|spec| spec.enabled)?;
        let policy = *self.parent_policy.lock().unwrap();
        let read_only = self.config.read_only
            || policy.mode == Some(crate::permissions::PermissionMode::ReadOnly)
            || args["read_only"] == true
            || args["mode"].as_str() == Some("read_only");
        let tools: Vec<String> = if args["tools"].is_array() {
            args["tools"].members().filter_map(|tool| tool.as_str().map(str::to_owned)).collect()
        } else {
            parent_tools.to_vec()
        };
        let (full, read_only) = external_access(policy, read_only, &tools);
        if full { None } else { crate::harness::unasked_sentence(spec, read_only) }
    }

    /// What an agent starting now may spend; an error when the limit is already reached.
    fn spend_left(&self) -> Result<Option<f64>, Error> {
        let Some(budget) = self.parent_policy.lock().unwrap().spend_left else { return Ok(None) };
        let running = self.uncounted_usage(false).and_then(|u| u["cost"]["total"].as_f64()).unwrap_or(0.0);
        match crate::spend_limit::left(running, budget) {
            left if left >= 0.000_001 => Ok(Some(left)),
            _ => Err("Agent not started: stopped at the spending limit.".into()),
        }
    }

    pub(crate) fn set_role_limits(&self, limits: crate::agents_mode::RoleLimits) {
        *self.role_limits.lock().unwrap() = limits;
    }

    /// Search tools a read-only child gets although a parent with a shell does not list them.
    pub(crate) fn set_search_tools(&self, names: &[&'static str]) {
        *self.search_tools.lock().unwrap() = names.to_vec();
    }

    /// The parent session's model for answering its agents' questions, or `None` to send
    /// every question to the user (or deny it where nobody can be asked).
    pub(crate) fn set_coordinator(&self, coordinator: Option<(String, answer::Coordinator)>) {
        *self.coordinator.lock().unwrap() = coordinator;
    }

    /// The accounts the parent's turn uses; agents started from now on use them too.
    pub(crate) fn set_accounts(&self, accounts: crate::accounts::Pins) {
        *self.accounts.lock().unwrap() = accounts;
    }

    /// The `provider/model` that answers agents' questions now, if any.
    #[cfg(test)]
    pub(crate) fn coordinator_model(&self) -> Option<String> {
        self.coordinator.lock().unwrap().as_ref().map(|(model, _)| model.clone())
    }

    /// The user's own recent messages in this session, for the coordinator.
    pub(crate) fn set_user_said(&self, said: Vec<String>) {
        *self.user_said.lock().unwrap() = said;
    }

    /// Whether the parent session waits for a go-ahead on a `/plan`.
    pub(crate) fn set_parent_planning(&self, planning: bool) {
        self.parent_planning.store(planning, Ordering::Relaxed);
    }

    /// One permission question from an agent, from either kind of child. Hard rules
    /// first; then, for a routine call, the parent session's model; then the user.
    /// The coordinator's answer is AllowOnce or Deny with a reason, never a session grant.
    #[allow(clippy::too_many_arguments)]
    fn answer_child<F: Fn(Value)>(
        &self,
        spec: &ChildLaunchSpec,
        tool: &str,
        args: &Value,
        reason: &str,
        mode_only: bool,
        // True: an "Allow all" would count for this call only, so it is not offered.
        once_only: bool,
        // True: other calls that can change files were sent with this one.
        batch_changes: bool,
        // Files this agent read or wrote earlier in the run, by resolved path.
        known: &answer::Known,
        stopped: &dyn Fn() -> bool,
        // Set only while the user is asked: time spent with the model counts toward the
        // agent's time limit, time waiting for a person does not.
        asking: &AtomicBool,
        on_update: &F,
    ) -> (PromptChoice, Option<String>) {
        let tool = &*crate::interactive::strip_ansi_and_controls(tool, false);
        if !spec.policy.can_ask || stopped() {
            return (PromptChoice::Deny, None);
        }
        // Read when the question arrives: the session's model as it is now.
        // The child's own accounts, saved when it started. When the one the coordinator's provider
        // would use is no longer saved, the question goes to the user.
        let dir = crate::resources::agent_dir().ok();
        let pins = dir.as_deref().map(|dir| crate::accounts::Pins::parse(&spec.accounts, dir)).unwrap_or_default();
        let coordinator = self.coordinator.lock().unwrap().as_ref()
            .filter(|(key, _)| dir.as_deref().is_some_and(|dir| crate::accounts::pin_saved(dir, &pins, key.split('/').next().unwrap_or(""))))
            .map(|(_, c)| c.clone());
        // Checked when the question arrives: while a `/plan` waits, nothing that changes
        // the project is answered by the model.
        let planning = self.parent_planning.load(Ordering::Relaxed);
        let replaces = answer::hard_rules(tool, args, &spec.cwd, mode_only, batch_changes, known);
        let why = match replaces.clone().err() {
            Some(why) => why,
            None if answer::blocked_by_plan(planning, tool) => "You asked for a plan first.".into(),
            None => match &coordinator {
                None => String::new(),
                // Checked right before each request: the limit may have been reached since.
                Some(_) if self.spend_left().is_err() => "The spending limit is reached.".into(),
                Some(coordinator) => {
                    self.update_record_and_emit(&spec.id, None, |r| r.active_tool = Some(format!("checking with Typo: {tool}")), on_update);
                    let (earlier, answered) = self
                        .records
                        .lock()
                        .unwrap()
                        .iter()
                        .find(|r| r.id == spec.id)
                        .map(|r| (r.tool_calls.clone(), r.answered.clone()))
                        .unwrap_or_default();
                    let calls: Vec<answer::EarlierCall> = earlier
                        .iter()
                        .map(|t| answer::EarlierCall {
                            tool: &t.name,
                            summary: &t.summary,
                            status: match t.status.as_str() {
                                _ if answered.iter().any(|a| a.outcome == answer::Outcome::Denied && a.tool == t.name && a.summary == answer::short(&t.summary, 80)) => "denied",
                                "ok" => "done",
                                "error" => "failed",
                                _ => "running",
                            },
                        })
                        .collect();
                    let mut prompt = answer::prompt(&self.user_said.lock().unwrap(), &spec.task, &calls, &spec.cwd, tool, args);
                    if replaces == Ok(true) {
                        prompt.push_str("\n\nThis write replaces a file that exists; the agent read or wrote it earlier.");
                    }
                    let (verdict, usage) = answer::ask_coordinator(coordinator, &pins, &prompt, stopped);
                    // The side call's cost counts in the session like the agent's own.
                    self.update_record_and_emit(&spec.id, None, |r| r.usage.add_from_value(&usage), on_update);
                    let entry = |outcome, reason: &str| answer::Answered {
                        tool: tool.to_owned(),
                        summary: answer::summary(args),
                        outcome,
                        reason: answer::short(reason, 200),
                    };
                    // The model may take seconds, and another agent may have changed the
                    // folder meanwhile: the fixed rules are run again before an "allow".
                    let verdict = match verdict {
                        answer::Verdict::Allow(_) => match answer::hard_rules(tool, args, &spec.cwd, mode_only, batch_changes, known) {
                            Err(why) => answer::Verdict::AskUser(why, Some("the folder changed while it decided")),
                            // A `/plan` typed while the model decided holds this call too.
                            Ok(_) if answer::blocked_by_plan(self.parent_planning.load(Ordering::Relaxed), tool) => {
                                answer::Verdict::AskUser("You asked for a plan first.".into(), Some("a plan was asked for while it decided"))
                            }
                            Ok(_) => verdict,
                        },
                        other => other,
                    };
                    let choice = answer::choice(&verdict);
                    match verdict {
                        answer::Verdict::Allow(why) | answer::Verdict::Deny(why) => {
                            let choice = choice.unwrap_or(PromptChoice::Deny);
                            let denied = choice == PromptChoice::Deny;
                            let item = entry(if denied { answer::Outcome::Denied } else { answer::Outcome::Allowed }, &why);
                            self.update_record_and_emit(&spec.id, None, |r| {
                                answer::remember(&mut r.answered, item);
                                r.active_tool = Some(tool.to_owned());
                            }, on_update);
                            return (choice, denied.then_some(why));
                        }
                        answer::Verdict::AskUser(why, cause) => {
                            // Why Typo could not decide is kept in the agent's details; the
                            // reply's text is not.
                            if let Some(cause) = cause {
                                let item = entry(answer::Outcome::AskedYou, &format!("Typo could not decide: {cause}."));
                                self.update_record_and_emit(&spec.id, None, |r| answer::remember(&mut r.answered, item), on_update);
                            }
                            why
                        }
                    }
                }
            },
        };
        if stopped() {
            return (PromptChoice::Deny, None);
        }
        self.update_record_and_emit(&spec.id, None, |r| r.active_tool = Some(format!("waiting for your approval: {tool}")), on_update);
        let shown = answer::shown_reason(reason, &why);
        asking.store(true, Ordering::Relaxed);
        let choice = crate::permissions::prompt_child_approval(
            &crate::interactive::strip_ansi_and_controls(&spec.shown_name(), false),
            &spec.cwd,
            tool,
            args,
            &shown,
            once_only,
            stopped,
        )
        .unwrap_or(PromptChoice::Deny);
        asking.store(false, Ordering::Relaxed);
        self.update_record_and_emit(&spec.id, None, |r| r.active_tool = Some(tool.to_owned()), on_update);
        (choice, None)
    }

    /// Whether the session lets a workflow reviewer send work back.
    pub(crate) fn set_review_allowed(&self, allowed: bool) {
        self.review_blocked.store(!allowed, Ordering::Relaxed);
    }

    pub(crate) fn review_allowed(&self) -> bool {
        !self.review_blocked.load(Ordering::Relaxed)
    }

    /// The user chose another provider while a turn runs. Agents continued from now on
    /// follow it, as they will once the turn is over and the scope is set again.
    pub(crate) fn note_provider_switch(&self, provider: &str) {
        *self.newest_provider.lock().unwrap() = Some(provider.to_owned());
    }

    pub(crate) fn set_parent_scope(&self, provider: String, tools: Vec<String>) {
        *self.parent_scope.lock().unwrap() = Some((provider, tools));
        *self.newest_provider.lock().unwrap() = None;
    }

    pub fn set_project_files_trusted(&self, trusted: bool) {
        self.project_files_trusted.store(trusted, Ordering::Relaxed);
    }

    /// Override the Typo executable for local RPC children and the MCP bus bridge.
    /// Useful when embedding Typo in a different executable.
    pub fn set_typo_exe_override(&self, path: PathBuf) {
        *self.typo_exe_override.lock().unwrap() = Some(path);
    }

    fn typo_exe(&self) -> std::io::Result<PathBuf> {
        match self.typo_exe_override.lock().unwrap().clone() {
            Some(path) => Ok(path),
            None => std::env::current_exe(),
        }
    }

    pub(crate) fn hold_with(&self, working: &Arc<crate::session::Working>) {
        *self.working.lock().unwrap() = Arc::downgrade(working);
    }

    /// The number the next agent started by `id` gets. An agent that is continued is a new
    /// process or session, which would otherwise start at 1 again and reuse its earlier ids.
    fn next_child_number(&self, id: &str) -> u64 {
        let prefix = format!("{id}.");
        let records = self.records.lock().unwrap();
        records
            .iter()
            .filter_map(|r| r.id.strip_prefix(&prefix)?.split('.').next()?.parse::<u64>().ok())
            .max()
            .map_or(1, |n| n + 1)
    }

    pub fn running_count(&self) -> usize {
        self.active_count.load(Ordering::Relaxed)
    }

    pub fn has_running(&self) -> bool {
        self.active_count.load(Ordering::Relaxed) > 0
    }

    /// Background agents still working. Foreground ones stop with their turn.
    /// Foreground and background alike: what a second Esc would stop.
    pub(crate) fn running_agents(&self) -> usize {
        let records = self.records.lock().unwrap();
        records.iter().filter(|r| !r.status.is_terminal()).count()
    }

    /// Once, after the last background agent finishes.
    pub(crate) fn take_finished_notice(&self) -> Option<String> {
        let records = self.records.lock().unwrap();
        // What a background agent started belongs to its work, as `/panel` counts it.
        let mut ids = std::collections::HashSet::new();
        for record in records.iter() {
            if record.background || ids.contains(record.parent_id.as_str()) {
                ids.insert(record.id.as_str());
            }
        }
        let background = || records.iter().filter(|r| ids.contains(r.id.as_str()));
        if background().any(|r| !r.status.is_terminal()) {
            return None;
        }
        let mut reported = self.reported_finished.lock().unwrap();
        let (mut done, mut stopped, mut failed) = (0, 0, 0);
        for record in background() {
            if reported.insert(record.id.clone()) {
                match record.status {
                    SubagentStatus::Aborted => stopped += 1,
                    SubagentStatus::Failed => failed += 1,
                    _ => done += 1,
                }
            }
        }
        finished_notice(done, stopped, failed)
    }

    pub fn note_stopped_for_session_reset(&self) {
        self.stopped_for_session_reset.store(true, Ordering::SeqCst);
    }

    pub fn take_stopped_for_session_reset(&self) -> bool {
        self.stopped_for_session_reset.swap(false, Ordering::SeqCst)
    }

    pub fn is_terminal(&self, id: &str) -> bool {
        self.records
            .lock()
            .unwrap()
            .iter()
            .find(|r| r.id == id)
            .is_some_and(|r| r.status.is_terminal())
    }

    fn descendant_ids_locked(records: &[SubagentRecord], ancestor_id: &str) -> Vec<String> {
        let mut affected = std::collections::HashSet::new();
        affected.insert(ancestor_id.to_owned());
        loop {
            let mut added = false;
            for r in records.iter() {
                if affected.contains(&r.parent_id) && affected.insert(r.id.clone()) {
                    added = true;
                }
            }
            if !added {
                break;
            }
        }
        affected.remove(ancestor_id);
        records
            .iter()
            .filter(|r| affected.contains(&r.id))
            .map(|r| r.id.clone())
            .collect()
    }

    /// Mark every non-terminal descendant of `ancestor_id` in `records` with a
    /// terminal status so cancelling or finishing a parent never leaves phantom
    /// running grandchildren in `/tasks` or the live panel.
    fn finalize_descendants_locked(
        records: &mut [SubagentRecord],
        ancestor_id: &str,
        status: SubagentStatus,
        reason: &str,
    ) -> Vec<Value> {
        let desc_ids: std::collections::HashSet<String> =
            Self::descendant_ids_locked(records, ancestor_id)
                .into_iter()
                .collect();
        let now = Instant::now();
        let mut emitted = Vec::new();
        for r in records.iter_mut() {
            if desc_ids.contains(&r.id) && !r.status.is_terminal() {
                r.status = status;
                r.finished_at = Some(now);
                r.active_tool = None;
                if r.error.is_none() {
                    r.error = Some(reason.to_owned());
                }
                emitted.push(r.progress_details(None));
            }
        }
        emitted
    }

    fn send_bus_abort_to(&self, target_id: &str) {
        let payload = object! {"text": "Aborted by coordinator"};
        #[cfg(unix)]
        if let Some(server) = self.tree_server.lock().unwrap().clone() {
            let _ = server.send_from_coordinator(
                Recipient::Agent(target_id.to_owned()),
                MessageKind::Abort,
                Some("abort".into()),
                None,
                payload,
            );
        } else if let Some(client) = self.tree_client.lock().unwrap().clone() {
            let _ = client.send_signed(
                Recipient::Agent(target_id.to_owned()),
                MessageKind::Abort,
                Some("abort".into()),
                None,
                payload,
            );
        }
        #[cfg(not(unix))]
        let _ = (target_id, payload);
    }

    fn send_bus_abort_subtree(&self, root_id: &str) {
        let non_terminal_descendants: Vec<String> = {
            let records = self.records.lock().unwrap();
            let desc_ids: std::collections::HashSet<String> =
                Self::descendant_ids_locked(&records, root_id)
                    .into_iter()
                    .collect();
            records
                .iter()
                .rev()
                .filter(|r| desc_ids.contains(&r.id) && !r.status.is_terminal())
                .map(|r| r.id.clone())
                .collect()
        };
        for desc_id in non_terminal_descendants {
            self.send_bus_abort_to(&desc_id);
        }
        self.send_bus_abort_to(root_id);
    }

    pub(crate) fn note_user(&self, id_or_handle: &str, note: String) {
        let id = self.resolve_record_id(id_or_handle).unwrap_or_else(|| id_or_handle.to_owned());
        self.user_notes.lock().unwrap().entry(id).or_default().push(note);
    }

    /// The notes as lines to put before an agent's result; empty when there are none.
    fn user_note(&self, id: &str) -> String {
        self.user_notes.lock().unwrap().get(id).map_or_else(String::new, |notes| format!("{}\n", notes.join("\n")))
    }

    /// The user's stop, from the panel or Esc: the main assistant must not read it as a failure.
    pub(crate) fn user_stop(&self, id_or_handle: &str) -> bool {
        let running = self.resolve_record_id(id_or_handle).is_some_and(|id| !self.is_terminal(&id));
        if running {
            self.note_user(id_or_handle, USER_STOPPED.to_owned());
        }
        self.abort_one(id_or_handle)
    }

    pub(crate) fn user_stop_all(&self) {
        let working: Vec<String> =
            self.records.lock().unwrap().iter().filter(|r| !r.status.is_terminal()).map(|r| r.id.clone()).collect();
        for id in working {
            self.note_user(&id, USER_STOPPED.to_owned());
        }
        self.abort_all();
    }

    /// Abort a single subagent by id or handle (works for BOTH direct children
    /// and deeper descendants via authenticated `MessageKind::Abort` bus delivery).
    pub fn abort_one(&self, id_or_handle: &str) -> bool {
        let target = {
            let records = self.records.lock().unwrap();
            records
                .iter()
                .find(|r| {
                    r.id == id_or_handle || r.handle.eq_ignore_ascii_case(id_or_handle)
                })
                .map(|r| (r.id.clone(), r.status.is_terminal()))
        };
        let Some((target_id, is_terminal)) = target else {
            return false;
        };
        let handle = self.running.lock().unwrap().get(&target_id).cloned();
        if handle.is_none() && is_terminal {
            return false;
        }
        // Always deliver authenticated bus Abort to descendants (leaves first) and
        // the target itself so active `bash` tool calls kill their process groups
        // cleanly without racing double SIGTERM / premature SIGKILL.
        self.send_bus_abort_subtree(&target_id);
        if let Some(h) = handle {
            // Signal the child's watchdog (sole owner of graceful stdin abort+EOF
            // and fallback process termination) instead of racing SIGTERM here.
            h.cancel.abort();
        }
        let mut updates = Vec::new();
        {
            let mut records = self.records.lock().unwrap();
            if let Some(rec) = records
                .iter_mut()
                .find(|r| r.id == target_id && !r.status.is_terminal())
            {
                rec.status = SubagentStatus::Aborted;
                rec.finished_at = Some(Instant::now());
                rec.active_tool = None;
                rec.error = Some("Aborted".to_owned());
                updates.push(rec.progress_details(None));
            }
            updates.extend(Self::finalize_descendants_locked(
                &mut records,
                &target_id,
                SubagentStatus::Aborted,
                "Parent aborted",
            ));
        }
        for details in updates {
            self.emit_hook(object! {
                "type": "subagent_update",
                "subagent": details,
            });
        }
        true
    }

    /// Changes every time all agents are stopped, so work that launches them in turn can end.
    pub(crate) fn stop_generation(&self) -> u64 {
        self.abort_generation.load(Ordering::Acquire)
    }

    /// Abort and reap ALL currently running subagents (called on `Esc`, RPC
    /// `abort`, `/new`, `/clear`, or coordinator drop).
    pub fn abort_all(&self) {
        // Stop queued members too, without cancelling unrelated parent work
        // or preventing later calls from starting a new group.
        self.abort_generation.fetch_add(1, Ordering::AcqRel);
        let non_terminal_ids: Vec<String> = {
            let records = self.records.lock().unwrap();
            records
                .iter()
                .rev()
                .filter(|r| !r.status.is_terminal())
                .map(|r| r.id.clone())
                .collect()
        };
        // Send authenticated bus Abort to every non-terminal agent (deepest
        // leaves first) BEFORE cancelling parents so nested `bash` tool process
        // groups are cleanly terminated before any parent exits.
        for id in &non_terminal_ids {
            self.send_bus_abort_to(id);
        }
        let active: Vec<(String, Arc<RunningChild>)> = self
            .running
            .lock()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (_, h) in &active {
            // Wake each child's watchdog for graceful stdin abort + EOF + reap;
            // never race a second SIGTERM from abort_all.
            h.cancel.abort();
        }
        for (_, h) in &active {
            let _ = h.wait_timeout(Duration::from_millis(2500));
        }
        let mut updates = Vec::new();
        {
            let mut records = self.records.lock().unwrap();
            for rec in records.iter_mut() {
                if !rec.status.is_terminal() {
                    rec.status = SubagentStatus::Aborted;
                    rec.finished_at = Some(Instant::now());
                    rec.active_tool = None;
                    rec.error = Some("Aborted".to_owned());
                    updates.push(rec.progress_details(None));
                }
            }
        }
        for details in updates {
            self.emit_hook(object! {
                "type": "subagent_update",
                "subagent": details,
            });
        }
    }

    fn record_from_json(&self, item: &Value) -> SubagentRecord {
        let status = match item["status"].as_str().unwrap_or("running") {
            "queued" => SubagentStatus::Queued,
            "completed" => SubagentStatus::Completed,
            "failed" => SubagentStatus::Failed,
            "aborted" => SubagentStatus::Aborted,
            _ => SubagentStatus::Running,
        };
        let allowed_tools = item["allowedTools"]
            .members()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        let id = item["id"].as_str().unwrap_or("sa-1").to_owned();
        let pid = item["pid"].as_u32();
        let result_file = item["resultFile"].as_str().map(PathBuf::from);
        SubagentRecord {
            sent: None,
            in_line: false,
            stream_chars: 0,
            answered: answer::answers_from_json(&item["typoAnswered"]),
            id: id.clone(),
            handle: item["handle"].as_str().unwrap_or(&id).to_owned(),
            role: item["role"].as_str().unwrap_or("Subagent").to_owned(),
            parent_id: item["parentId"].as_str().unwrap_or("coordinator").to_owned(),
            depth: item["depth"].as_u32().unwrap_or(1),
            max_depth: item["maxDepth"].as_u32().unwrap_or(self.max_depth()),
            background: item["background"] == true,
            task: item["task"].as_str().unwrap_or("").to_owned(),
            provider: item["provider"].as_str().unwrap_or("").to_owned(),
            model: item["model"].as_str().unwrap_or("").to_owned(),
            mode: item["mode"].as_str().unwrap_or("coding").to_owned(),
            allowed_tools,
            harness: item["harness"].as_str().unwrap_or("typo").to_owned(),
            transport: item["transport"].as_str().unwrap_or("local-rpc").to_owned(),
            status,
            started_at: Instant::now()
                .checked_sub(Duration::from_millis(item["elapsedMs"].as_u64().unwrap_or(0)))
                .unwrap_or_else(Instant::now),
            started_ms: item["startedMs"].as_u64().unwrap_or_else(now_ms),
            finished_at: status.is_terminal().then(Instant::now),
            active_tool: item["activeTool"].as_str().map(str::to_owned),
            tool_calls: Vec::new(),
            transcript: item["transcript"].as_str().unwrap_or("").to_owned(),
            messages_count: item["messagesCount"].as_usize().unwrap_or(0),
            usage: SubagentUsage::from_json(&item["usage"]),
            final_output: item["finalOutput"].as_str().map(str::to_owned),
            error: item["error"].as_str().map(str::to_owned),
            pid,
            persistent_session_id: None,
            result_file,
            run: item["run"].as_u32().unwrap_or(0),
        }
    }

    /// The agents still at work, as their number and name.
    pub(crate) fn running_names(&self) -> Vec<String> {
        self.records.lock().unwrap().iter()
            .filter(|r| !r.status.is_terminal() && r.parent_id == self.config.self_id)
            .map(|r| format!("{} ({})", r.id.trim_start_matches("sa-"), crate::interactive::strip_ansi_and_controls(&r.role, false)))
            .collect()
    }

    /// What to save when Typo closes or leaves the session with agents still working, so a
    /// resumed session says they did not finish, and `why`.
    ///
    /// `closed_at` is when the terminal was closed. That stops a reply's own agents before this
    /// runs, and their group's result is lost with it: those that had finished are saved too.
    pub(crate) fn stopped_at_close(&self, closed_at: Option<Instant>, why: &str) -> Option<Value> {
        let records = self.records.lock().unwrap();
        let cut = |r: &SubagentRecord| {
            !r.status.is_terminal()
                || r.status != SubagentStatus::Completed
                    && closed_at.is_some_and(|closed| r.finished_at.is_some_and(|at| at >= closed))
        };
        // ponytail: "same group" is "ran beside a cut-off one"; give records a group id if that ever misleads.
        let group_start = records.iter().filter(|r| !r.background && cut(r)).map(|r| r.started_at).min();
        // A background agent's result is lost too, unless the conversation already has it.
        let told = self.told.lock().unwrap();
        let finished = |r: &SubagentRecord| {
            r.status.is_terminal()
                && if r.background {
                    !told.contains(&r.id)
                } else {
                    group_start.is_some_and(|start| r.finished_at.is_some_and(|at| at >= start))
                }
        };
        let mut stopped = Value::new_array();
        for record in records.iter().filter(|r| cut(r) || finished(r)) {
            let mut item = record_json(record);
            if cut(record) {
                item["status"] = "aborted".into();
                item["error"] = why.into();
                // The panel's row and output show this.
                item["finalOutput"] = why.into();
            }
            item["elapsedMs"] = record.elapsed_ms().into();
            for key in ["pid", "resultFile", "activeTool", "transcript"] {
                item.remove(key);
            }
            let _ = stopped.push(item);
        }
        (!stopped.is_empty()).then(|| object! {"type":"custom",customType:STOPPED_ENTRY,data:{records:stopped}})
    }

    /// Put the agents a closed session cut off back on its list, as stopped.
    pub(crate) fn restore_stopped<'a>(&self, entries: impl Iterator<Item = &'a Value>) {
        for entry in entries {
            if entry["message"]["role"] == "toolResult" && entry["message"]["toolName"] == "subagent" {
                self.earlier.store(true, Ordering::Relaxed);
            }
            if entry["customType"] != STOPPED_ENTRY {
                continue;
            }
            for item in entry["data"]["records"].members() {
                let record = self.record_from_json(item);
                // A new agent must not take the old one's number.
                if let Some(number) = record.id.strip_prefix("sa-").and_then(|n| n.parse::<u64>().ok()) {
                    self.next_id.fetch_max(number + 1, Ordering::Relaxed);
                }
                self.billed.lock().unwrap().insert(record.id.clone(), record.usage.clone());
                self.told.lock().unwrap().insert(record.id.clone());
                let mut records = self.records.lock().unwrap();
                records.retain(|r| r.id != record.id);
                records.push(record);
            }
        }
    }

    pub fn shutdown(&self) {
        if self.detached.load(Ordering::Relaxed) {
            return;
        }
        if self.shutdown_flag.swap(true, Ordering::SeqCst) {
            return;
        }
        self.abort_all();
        if let Some(Some(dir)) = self.conversations.get() {
            let _ = std::fs::remove_dir_all(dir);
        }
        #[cfg(unix)]
        if let Some(client) = self.tree_client.lock().unwrap().take() {
            client.shutdown();
        }
        #[cfg(unix)]
        if let Some(server) = self.tree_server.lock().unwrap().take() {
            server.shutdown();
        }
        if let Some(tr) = self.in_process_transport.lock().unwrap().take() {
            tr.shutdown();
        }
        #[cfg(unix)]
        if let Some(ws) = self.workspace_bus.lock().unwrap().take() {
            ws.shutdown();
        }
    }

    /// Detach all running background subagents and the Tree Bus server for an
    /// in-place `exec()` hot-reload so children keep running uninterrupted and
    /// reconnect to the new Typo binary.
    #[cfg(unix)]
    pub fn detach_for_reload(&self) -> Result<Option<PathBuf>, Error> {
        self.detached.store(true, Ordering::SeqCst);
        let (bus_socket, bus_token) = if let Some(server) = self.tree_server.lock().unwrap().take() {
            let sock = server.socket_path().to_path_buf();
            let tok = server.token_hex().to_owned();
            server.detach_for_reload();
            (Some(sock), Some(tok))
        } else {
            (None, None)
        };

        let records_json = {
            let records = self.records.lock().unwrap();
            let mut arr = Value::new_array();
            let told = self.told.lock().unwrap();
            for r in records.iter() {
                let mut item = record_json(r);
                item["told"] = told.contains(&r.id).into();
                let _ = arr.push(item);
            }
            arr
        };

        let bus_msgs_json = {
            let msgs = self.bus_messages.lock().unwrap();
            let mut arr = Value::new_array();
            for m in msgs.iter() {
                let _ = arr.push(m.to_json());
            }
            arr
        };

        if bus_socket.is_none() && records_json.is_empty() && bus_msgs_json.is_empty() {
            return Ok(None);
        }

        let payload = object! {
            busSocket: bus_socket.as_ref().map(|p| p.to_string_lossy().into_owned()),
            busToken: bus_token,
            nextId: self.next_id.load(Ordering::Relaxed),
            totalSpawned: self.total_spawned.load(Ordering::Relaxed),
            records: records_json,
            busMessages: bus_msgs_json,
            conversations: self.conversations.get().cloned().flatten().map(|p| p.to_string_lossy().into_owned()),
        };
        let root = crate::bus::runtime_root()?;
        let path = root.join(format!("subagents-{}-{}.json", std::process::id(), now_ms()));
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, payload.dump().as_bytes())?;
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(&tmp, &path)?;
        Ok(Some(path))
    }

    #[cfg(not(unix))]
    pub fn detach_for_reload(&self) -> Result<Option<PathBuf>, Error> {
        self.detached.store(true, Ordering::SeqCst);
        Ok(None)
    }

    /// Re-bind the Tree Bus server and re-attach surviving detached subagents
    /// after an in-place `exec()` hot-reload. Returns the number of live
    /// subagents still running (or freshly reconciled with a result file).
    #[cfg(unix)]
    pub fn reattach_session(
        self: &Arc<Self>,
        state_path: &Path,
        model: Option<String>,
    ) -> Result<usize, Error> {
        let raw = std::fs::read_to_string(state_path)?;
        let _ = std::fs::remove_file(state_path);
        let parsed = json::parse(&raw)?;

        // The same Typo goes on, so quitting it still removes the conversations.
        if let Some(dir) = parsed["conversations"].as_str().map(PathBuf::from).filter(|dir| {
            dir.file_name().is_some_and(|name| name.to_string_lossy().starts_with("sa-conv-"))
        }) {
            let _ = self.conversations.set(Some(dir));
        }

        if let (Some(sock), Some(tok)) = (
            parsed["busSocket"].as_str().filter(|s| !s.is_empty()),
            parsed["busToken"].as_str().filter(|s| !s.is_empty()),
        ) {
            let server = LocalUdsBusServer::start_at(
                PathBuf::from(sock),
                tok.to_owned(),
                self.self_address.clone(),
                model,
            )?;
            server.set_spawn_budget(
                self.config
                    .max_total_in_tree
                    .saturating_sub(parsed["totalSpawned"].as_usize().unwrap_or(0)),
            );
            server.set_observer(self.make_observer());
            if let Some(ws) = self.workspace_bus.lock().unwrap().clone() {
                server.attach_workspace_bus(Some(ws));
            }
            *self.tree_server.lock().unwrap() = Some(server);
        }

        if let Some(next_id) = parsed["nextId"].as_u64() {
            self.next_id.fetch_max(next_id, Ordering::Relaxed);
        }
        if let Some(total) = parsed["totalSpawned"].as_usize() {
            self.total_spawned.fetch_max(total, Ordering::Relaxed);
        }

        let mut restored_records = Vec::new();
        let mut to_watch: Vec<(String, Option<u32>, Option<PathBuf>)> = Vec::new();
        for item in parsed["records"].members() {
            let rec = self.record_from_json(item);
            let (status, id, pid, result_file) = (rec.status, rec.id.clone(), rec.pid, rec.result_file.clone());
            if !status.is_terminal() {
                to_watch.push((id, pid, result_file));
            }
            if item["told"] == true {
                self.told.lock().unwrap().insert(rec.id.clone());
            }
            // Spent before this session was opened again.
            self.billed.lock().unwrap().insert(rec.id.clone(), rec.usage.clone());
            restored_records.push(rec);
        }
        *self.records.lock().unwrap() = restored_records;

        let mut surviving = 0usize;
        for (id, pid, result_file) in to_watch {
            // Check if the child already finished while we were exec'ing.
            if let Some(ref rf) = result_file
                && rf.is_file()
            {
                self.apply_detached_result_file(&id, rf);
                surviving += 1;
                continue;
            }
            if let Some(child_pid) = pid
                && crate::bus::pid_alive(child_pid)
            {
                surviving += 1;
                let cancel = Cancellation::default();
                let rc = Arc::new(RunningChild::new(cancel.clone(), self.working.lock().unwrap().upgrade()));
                *rc.pid.lock().unwrap() = Some(child_pid);
                self.running.lock().unwrap().insert(id.clone(), rc.clone());
                self.active_count.fetch_add(1, Ordering::SeqCst);

                let mgr = Arc::clone(self);
                let watch_id = id.clone();
                let watch_rf = result_file.clone();
                let _ = std::thread::Builder::new()
                    .name(format!("typo-sa-reattach-{id}"))
                    .spawn(move || {
                        loop {
                            if cancel.aborted() {
                                terminate_pid_gracefully(child_pid);
                                let mut records = mgr.records.lock().unwrap();
                                if let Some(rec) = records.iter_mut().find(|r| r.id == watch_id)
                                    && !rec.status.is_terminal()
                                {
                                    rec.status = SubagentStatus::Aborted;
                                    rec.finished_at = Some(Instant::now());
                                    rec.active_tool = None;
                                    rec.error = Some("Aborted".to_owned());
                                }
                                break;
                            }
                            if let Some(ref rf) = watch_rf
                                && rf.is_file()
                            {
                                mgr.apply_detached_result_file(&watch_id, rf);
                                break;
                            }
                            if reloaded_child_ended(child_pid) {
                                // Final check in case the result file appeared right before exit.
                                if let Some(ref rf) = watch_rf
                                    && rf.is_file()
                                {
                                    mgr.apply_detached_result_file(&watch_id, rf);
                                } else {
                                    let details = {
                                        let mut records = mgr.records.lock().unwrap();
                                        records.iter_mut().find(|r| r.id == watch_id).map(|rec| {
                                            if !rec.status.is_terminal() {
                                                rec.status = SubagentStatus::Failed;
                                                rec.finished_at = Some(Instant::now());
                                                rec.active_tool = None;
                                                rec.error = Some(
                                                    "Surviving subagent exited without writing result"
                                                        .to_owned(),
                                                );
                                            }
                                            rec.progress_details(None)
                                        })
                                    };
                                    if let Some(d) = details {
                                        mgr.emit_hook(object! {
                                            "type": "subagent_update",
                                            "subagent": d,
                                        });
                                    }
                                }
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(50));
                        }
                        mgr.active_count.fetch_sub(1, Ordering::SeqCst);
                        mgr.running.lock().unwrap().remove(&watch_id);
                        rc.mark_done();
                    });
            } else {
                // Process already exited without a result file.
                let mut records = self.records.lock().unwrap();
                if let Some(rec) = records.iter_mut().find(|r| r.id == id) {
                    rec.status = SubagentStatus::Failed;
                    rec.finished_at = Some(Instant::now());
                    rec.active_tool = None;
                    rec.error = Some("Subagent exited before reattach".to_owned());
                }
            }
        }
        Ok(surviving)
    }

    #[cfg(unix)]
    fn apply_detached_result_file(&self, id: &str, result_file: &Path) {
        let raw = match std::fs::read_to_string(result_file) {
            Ok(s) => s,
            Err(_) => return,
        };
        let _ = std::fs::remove_file(result_file);
        let Ok(parsed) = json::parse(&raw) else {
            return;
        };
        let details = {
            let mut records = self.records.lock().unwrap();
            records.iter_mut().find(|r| r.id == id).map(|rec| {
                let st = match parsed["status"].as_str().unwrap_or("completed") {
                    "aborted" => SubagentStatus::Aborted,
                    "failed" => SubagentStatus::Failed,
                    _ => SubagentStatus::Completed,
                };
                rec.status = st;
                rec.finished_at = Some(Instant::now());
                rec.active_tool = None;
                if let Some(out) = parsed["output"].as_str() {
                    rec.final_output = Some(out.to_owned());
                    if rec.transcript.is_empty() && !out.is_empty() {
                        rec.transcript = out.to_owned();
                    }
                }
                if let Some(err) = parsed["error"].as_str().filter(|s| !s.is_empty()) {
                    rec.error = Some(err.to_owned());
                }
                if parsed["usage"].is_object() {
                    rec.usage.input_tokens = parsed["usage"]["inputTokens"]
                        .as_u64()
                        .unwrap_or(rec.usage.input_tokens);
                    rec.usage.output_tokens = parsed["usage"]["outputTokens"]
                        .as_u64()
                        .unwrap_or(rec.usage.output_tokens);
                    rec.usage.total_tokens = parsed["usage"]["totalTokens"]
                        .as_u64()
                        .unwrap_or(rec.usage.total_tokens);
                    rec.usage.cost = parsed["usage"]["cost"]
                        .as_f64()
                        .unwrap_or(rec.usage.cost);
                }
                rec.progress_details(None)
            })
        };
        if let Some(d) = details {
            self.emit_hook(object! {
                "type": "subagent_update",
                "subagent": d,
            });
        }
    }

    #[cfg(not(unix))]
    pub fn reattach_session(
        self: &Arc<Self>,
        _state_path: &Path,
        _model: Option<String>,
    ) -> Result<usize, Error> {
        Ok(0)
    }

    // -----------------------------------------------------------------------
    // Tool execution entrypoints
    // -----------------------------------------------------------------------

    /// Execute the `send_message` tool (or `/tasks` `M` user message).
    pub fn execute_send_message(
        self: &Arc<Self>,
        args: &Value,
        cancel: &Cancellation,
    ) -> Result<Value, Error> {
        let to_raw = args["to"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("send_message requires non-empty `to`")?;
        let message = args["message"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("send_message requires non-empty `message`")?;
        let topic = args["topic"].as_str().map(str::to_owned);
        let expect_reply = args["expect_reply"] == true;
        let timeout_secs = args["timeout_secs"].as_u64().unwrap_or(30).clamp(1, 300);
        let recipient = Recipient::parse_target(to_raw);
        let kind = if expect_reply {
            MessageKind::Request
        } else if matches!(
            recipient,
            Recipient::Siblings | Recipient::TreeBroadcast | Recipient::WorkspaceBroadcast
        ) {
            MessageKind::Broadcast
        } else {
            MessageKind::Direct
        };

        let sent_id = self.send_message_direct(recipient.clone(), kind, topic.clone(), message)?;

        // A continued child answers as its report, not over the bus.
        if let Some(id) = sent_id.strip_prefix(RESUMED) {
            if expect_reply {
                return self.execute_wait_subagent(
                    &object! {subagent_id: id, timeout_secs: timeout_secs},
                    cancel,
                );
            }
            let text = format!(
                "Subagent {} had finished and is now continuing with your message. Get its answer with wait_subagent {{\"subagent_id\":\"{id}\"}}.",
                recipient.display_label()
            );
            return Ok(object! {
                "isError": false,
                "content": [{"type": "text", "text": text.as_str()}],
                "details": {"delivered": true, "resumed": true, "subagentId": id},
            });
        }

        if expect_reply {
            let deadline = Instant::now() + Duration::from_secs(timeout_secs);
            while Instant::now() < deadline && !cancel.aborted() {
                let reply = {
                    let mut incoming = self.drain_inbox();
                    let found = incoming.iter().position(|env| {
                        env.reply_to.as_deref() == Some(sent_id.as_str())
                            || env.from.agent_id == to_raw
                            || env.from.handle.eq_ignore_ascii_case(to_raw)
                            || (recipient == Recipient::Coordinator
                                && env.from.agent_id == "coordinator")
                    });
                    let reply = found.map(|at| incoming.remove(at));
                    // The others are for the conversation, or for another call that waits.
                    self.held.lock().unwrap().splice(0..0, incoming);
                    reply
                };
                if let Some(env) = reply {
                    {
                        let summary = object! {
                            "delivered": true,
                            "messageId": sent_id.as_str(),
                            "to": recipient.display_label(),
                            "reply": {
                                "from": env.from.handle.as_str(),
                                "fromId": env.from.agent_id.as_str(),
                                "trustTier": env.from.trust_tier.as_str(),
                                "text": env.payload_text(),
                            }
                        };
                        return Ok(object! {
                            "isError": false,
                            "content": [{"type": "text", "text": summary.dump()}],
                            "details": summary,
                        });
                    }
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            let msg = format!(
                "Message {sent_id} delivered to {}, but no reply arrived within {timeout_secs}s.",
                recipient.display_label()
            );
            return Ok(object! {
                "isError": false,
                "content": [{"type": "text", "text": msg.as_str()}],
                "details": {"delivered": true, "messageId": sent_id.as_str(), "timedOut": true},
            });
        }

        let summary = format!(
            "Sent authenticated message {} to {}.",
            sent_id,
            recipient.display_label()
        );
        Ok(object! {
            "isError": false,
            "content": [{"type": "text", "text": summary.as_str()}],
            "details": {
                "delivered": true,
                "messageId": sent_id.as_str(),
                "to": recipient.display_label(),
            },
        })
    }

    pub fn send_message_direct(
        self: &Arc<Self>,
        recipient: Recipient,
        kind: MessageKind,
        topic: Option<String>,
        text: &str,
    ) -> Result<String, Error> {
        if self.self_address.depth == 0
            && (matches!(recipient, Recipient::Coordinator)
                || matches!(&recipient, Recipient::Agent(t) if t == "coordinator" || t == &self.self_address.agent_id))
        {
            return Err("You are already the root coordinator (depth 0). Reply directly to the user instead of calling send_message to 'coordinator'.".into());
        }
        if kind != MessageKind::Abort
            && let Recipient::Agent(target) = &recipient
            && let Some(id) = self.resume_finished(target, text, topic.as_deref())?
        {
            return Ok(format!("{RESUMED}{id}"));
        }
        let payload = object! {"text": text};
        match &recipient {
            Recipient::WorkspaceSession(_) | Recipient::WorkspaceBroadcast => {
                #[cfg(unix)]
                {
                    if let Some(ws) = self.workspace_bus.lock().unwrap().clone() {
                        let count = ws.send_text(recipient.clone(), topic, text)?;
                        return Ok(format!("ws-sent-{count}"));
                    }
                    // Child subagent forwarding workspace peer message through Tree Bus
                    if let Some(client) = self.tree_client.lock().unwrap().clone() {
                        let env = client.send_signed(recipient, kind, topic, None, payload)?;
                        return Ok(env.id);
                    }
                }
                return Err(
                    "Workspace peer bus is not enabled. Enable with `--peer-bus` or `/peers on`."
                        .into(),
                );
            }
            _ => {}
        }

        if let Some(tr) = self.in_process_transport.lock().unwrap().clone() {
            let env = tr.send_signed(recipient, kind, topic, None, payload)?;
            return Ok(env.id);
        }
        #[cfg(unix)]
        if let Some(client) = self.tree_client.lock().unwrap().clone() {
            let env = client.send_signed(recipient, kind, topic, None, payload)?;
            return Ok(env.id);
        }
        #[cfg(unix)]
        if let Some(server) = self.tree_server.lock().unwrap().clone() {
            match server.send_from_coordinator(recipient.clone(), kind, topic.clone(), None, payload)
            {
                Ok(env) => return Ok(env.id),
                Err(err) => {
                    if let Recipient::Agent(target) = &recipient
                        && let Some(ws) = self.workspace_bus.lock().unwrap().clone()
                        && let Ok(count) = ws.send_text(
                            Recipient::WorkspaceSession(target.clone()),
                            topic,
                            text,
                        )
                    {
                        return Ok(format!("ws-sent-{count}"));
                    }
                    return Err(err);
                }
            }
        }
        #[cfg(unix)]
        if let Recipient::Agent(target) = &recipient
            && let Some(ws) = self.workspace_bus.lock().unwrap().clone()
        {
            let count = ws.send_text(Recipient::WorkspaceSession(target.clone()), topic, text)?;
            return Ok(format!("ws-sent-{count}"));
        }
        Err("No active messaging bus (no subagents or peer bus running yet).".into())
    }

    /// Execute the `list_peers` tool.
    pub fn execute_list_peers(self: &Arc<Self>, args: &Value) -> Result<Value, Error> {
        let include_completed = args["include_completed"] != false;
        let peers = self.list_all_peers();
        let mut arr = Value::new_array();
        for p in peers {
            if !include_completed
                && matches!(
                    p.status.as_str(),
                    "completed" | "failed" | "aborted" | "disconnected"
                )
            {
                continue;
            }
            let _ = arr.push(p.to_json());
        }
        let body = object! {
            "self": self.self_address.to_json(),
            "depth": self.config.depth,
            "maxDepth": self.max_depth(),
            "peerBusEnabled": self.peer_bus_enabled(),
            "peers": arr,
        };
        Ok(object! {
            "isError": false,
            "content": [{"type": "text", "text": body.dump()}],
            "details": body,
        })
    }

    /// Execute the `wait_subagent` tool.
    pub fn execute_wait_subagent(
        self: &Arc<Self>,
        args: &Value,
        cancel: &Cancellation,
    ) -> Result<Value, Error> {
        self.wait_subagent_until(args, cancel, || false)
    }

    /// `called` ends the wait early, as when the user has typed a message.
    pub(crate) fn wait_subagent_until(
        self: &Arc<Self>,
        args: &Value,
        cancel: &Cancellation,
        called: impl Fn() -> bool,
    ) -> Result<Value, Error> {
        let target = args["subagent_id"].as_str().map(str::trim).filter(|s| !s.is_empty());
        let action = args["action"].as_str().unwrap_or("wait");
        let timeout_secs = args["timeout_secs"].as_u64().unwrap_or(120).clamp(1, 600);

        if action == "abort" {
            if let Some(t) = target {
                let aborted = self.abort_one(t);
                let text = if aborted {
                    format!("Aborted subagent {t}.")
                } else {
                    format!("No running subagent matching '{t}'.")
                };
                return Ok(object! {
                    "isError": false,
                    "content": [{"type": "text", "text": text.as_str()}],
                    "details": {"aborted": aborted, "target": t},
                });
            }
            self.abort_all();
            return Ok(object! {
                "isError": false,
                "content": [{"type": "text", "text": "Aborted all running subagents."}],
                "details": {"abortedAll": true},
            });
        }

        // Without a name, `wait` ends with the first new result, so that the user hears of it.
        if action == "wait" && target.is_none() {
            let deadline = Instant::now() + Duration::from_secs(timeout_secs);
            let mut found = None;
            while !cancel.aborted() && !called() && Instant::now() < deadline {
                let (new, working) = {
                    let records = self.records.lock().unwrap();
                    let told = self.told.lock().unwrap();
                    let background = || records.iter().filter(|r| r.background);
                    (background().any(|r| r.status.is_terminal() && !told.contains(&r.id)), background().any(|r| !r.status.is_terminal()))
                };
                if !working {
                    break;
                }
                // Agents that finish close together are told together.
                if new && found.get_or_insert_with(Instant::now).elapsed() >= GATHER {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        } else if matches!(action, "wait" | "wait_all") {
            let deadline = Instant::now() + Duration::from_secs(timeout_secs);
            let waiters: Vec<Arc<RunningChild>> = {
                // Looked up first: `records` is taken before `running`, never while holding it.
                let resolved = target.and_then(|t| self.resolve_record_id(t));
                let running = self.running.lock().unwrap();
                if target.is_some() {
                    resolved
                        .and_then(|id| running.get(&id).cloned())
                        .into_iter()
                        .collect()
                } else {
                    running.values().cloned().collect()
                }
            };
            for waiter in waiters {
                while !cancel.aborted() && !called() {
                    let rem = deadline.saturating_duration_since(Instant::now());
                    if rem.is_zero() || waiter.wait_timeout(rem.min(Duration::from_millis(100))) {
                        break;
                    }
                }
            }
        }

        let records = self.records.lock().unwrap();
        let mut results = Value::new_array();
        let mut summary_sections = Vec::new();
        // Without a name: the background agents whose result the conversation does not have yet.
        let wanted: Vec<_> = records
            .iter()
            .filter(|rec| match target {
                Some(t) => rec.id == t || rec.handle.eq_ignore_ascii_case(t),
                None => rec.background && !(rec.status.is_terminal() && self.told.lock().unwrap().contains(&rec.id)),
            })
            .collect();
        // Many reports share the room of eight, as in a group's result.
        let room = target.is_none().then(|| 8 * workflow::TEXT_LIMIT / wanted.len().max(8));
        let mut working_names = Vec::new();
        let short = |text: &str| room.map_or_else(|| text.to_owned(), |room| group_result::bounded_to(text, room));
        for rec in wanted {
            if rec.status.is_terminal() {
                self.told.lock().unwrap().insert(rec.id.clone());
            }
            let mut item = rec.progress_details(None);
            if let Some(out) = &rec.final_output {
                item["output"] = short(out).into();
                item.remove("finalOutput");
            }
            if target.is_none() || rec.final_output.is_some() {
                item.remove("transcript");
            }
            if target.is_none() && !rec.status.is_terminal() {
                working_names.push(format!("{} ({})", rec.handle, rec.role));
                let _ = results.push(item);
                continue;
            }
            let body_text = short(rec
                .final_output
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| (!rec.transcript.trim().is_empty()).then_some(rec.transcript.as_str()))
                .or_else(|| rec.error.as_deref().filter(|s| !s.trim().is_empty()))
                .unwrap_or("(no text output)"));
            let body_text = if body_text.ends_with(group_result::TRUNCATION_MARKER) {
                format!("{body_text} [full report: wait_subagent {{\"subagent_id\":\"{}\"}}]", rec.id)
            } else {
                body_text
            };
            summary_sections.push(format!(
                "[Subagent {} ({}, depth {}/{}, {} · {:.1}s · {} tools · {} tokens)]\n{}{}",
                rec.handle,
                rec.role,
                rec.depth,
                rec.max_depth,
                rec.status.as_str(),
                rec.elapsed_ms() as f64 / 1000.0,
                rec.tool_calls.len(),
                rec.usage.total_tokens,
                self.user_note(&rec.id),
                body_text.trim(),
            ));
            let _ = results.push(item);
        }
        if !working_names.is_empty() {
            let count = working_names.len();
            let more = if count > 20 { format!(" and {} more", count - 20) } else { String::new() };
            working_names.truncate(20);
            let next = if summary_sections.is_empty() { "" } else {
                " Tell the user in a sentence or two what the finished ones found, then call wait_subagent again."
            };
            summary_sections.push(format!("Still working ({count}): {}{more}.{next}", working_names.join(", ")));
        }
        let body = object! { "subagents": results };
        if summary_sections.is_empty() {
            summary_sections.push(if let Some(t) = target {
                format!("No subagent matching '{t}'.")
            } else if !records.is_empty() {
                "No background subagent is running, and you have all their results. With subagent_id you get one again.".to_owned()
            } else {
                "No subagents have been launched in this session.".to_owned()
            });
        }
        // One block per agent: a small context window then shortens each fairly
        // instead of cutting out whichever agents land in the middle.
        let content: Vec<Value> = summary_sections
            .iter()
            .map(|text| object! {"type": "text", "text": text.as_str()})
            .collect();
        Ok(object! {
            "isError": false,
            "content": content,
            "details": body,
        })
    }

    /// What the agents spent that no saved tool result counts yet, in the shape of a
    /// message's `usage`. `take` marks it as counted: put the result on the session.
    pub(crate) fn uncounted_usage(&self, take: bool) -> Option<Value> {
        let records = self.records.lock().unwrap();
        let mut billed = self.billed.lock().unwrap();
        let mut sum = SubagentUsage::default();
        for r in records.iter() {
            let before = billed.get(&r.id).cloned().unwrap_or_default();
            sum.input_tokens += r.usage.input_tokens.saturating_sub(before.input_tokens);
            sum.output_tokens += r.usage.output_tokens.saturating_sub(before.output_tokens);
            sum.total_tokens += r.usage.total_tokens.saturating_sub(before.total_tokens);
            sum.cost += (r.usage.cost - before.cost).max(0.0);
            sum.timp_unknown += r.usage.timp_unknown - before.timp_unknown;
            if take {
                billed.insert(r.id.clone(), r.usage.clone());
            }
        }
        (sum.total_tokens > 0 || sum.cost > 0.0 || sum.timp_unknown != 0).then(|| {
            let mut usage = object! {
                input: sum.input_tokens, output: sum.output_tokens,
                cacheRead: sum.total_tokens.saturating_sub(sum.input_tokens + sum.output_tokens),
                cacheWrite: 0, totalTokens: sum.total_tokens, cost: { total: sum.cost },
            };
            if sum.timp_unknown != 0 {
                usage["timpUnknown"] = sum.timp_unknown.into();
            }
            usage
        })
    }

    fn resolve_record_id(&self, id_or_handle: &str) -> Option<String> {
        self.records
            .lock()
            .unwrap()
            .iter()
            .find(|r| r.id == id_or_handle || r.handle.eq_ignore_ascii_case(id_or_handle))
            .map(|r| r.id.clone())
    }

    fn allocate_handle(&self, requested: Option<&str>, id: &str) -> String {
        let cleaned = requested
            .map(|s| crate::interactive::strip_ansi_and_controls(s, false))
            .unwrap_or_default();
        let base: String = if cleaned.trim().is_empty() {
            id.to_owned()
        } else {
            cleaned
                .trim()
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                        c.to_ascii_lowercase()
                    } else {
                        '-'
                    }
                })
                .take(28)
                .collect()
        };
        // `sa-N` names an agent by number, so it cannot be another agent's handle.
        let numbered = base.strip_prefix("sa-").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        let base = if base.is_empty() || base == "coordinator" || numbered {
            id.to_owned()
        } else {
            base
        };
        let records = self.records.lock().unwrap();
        if !records.iter().any(|r| r.handle == base) {
            return base;
        }
        for n in 2..1000 {
            let candidate = format!("{base}-{n}");
            if !records.iter().any(|r| r.handle == candidate) {
                return candidate;
            }
        }
        id.to_owned()
    }

    /// Execute the `subagent` tool with full monotonic safety enforcement and
    /// real-time streaming progress updates via `on_update`.
    pub fn execute_subagent<F>(
        self: &Arc<Self>,
        args: &Value,
        parent_tools: &[String],
        inherited_provider: &InheritedProvider,
        cancel: &Cancellation,
        on_update: F,
    ) -> Result<Value, Error>
    where
        F: Fn(Value) + Send + Sync + 'static,
    {
        self.may_delegate(cancel)?;
        let args = &tidy_arguments(args);
        match workflow::parse(args)? {
            workflow::Request::Single => {
                let args = group::single_arguments(args)?;
                self.execute_one(&args, parent_tools, inherited_provider, cancel, LaunchKind::Single, on_update)
            }
            workflow::Request::Parallel(tasks) if workflow::wants_background(args) => Ok(group::start_background(
                self, &tasks, parent_tools, inherited_provider, cancel, Arc::new(on_update), args,
            )),
            request => group::execute(
                self, request, parent_tools, inherited_provider, cancel, Arc::new(on_update), args,
            ),
        }
    }

    fn may_delegate(&self, cancel: &Cancellation) -> Result<(), Error> {
        if self.config.depth >= self.max_depth() {
            return Err(format!(
                "Maximum subagent recursion depth ({}) reached at depth {}. Complete the task directly or use send_message to coordinate with peers.",
                self.max_depth(), self.config.depth
            )
            .into());
        }
        if cancel.aborted() {
            return Err("Operation aborted".into());
        }
        Ok(())
    }

    /// The built-in `build` workflow: a planner, its workers and a reviewer.
    pub fn run_build<F>(
        self: &Arc<Self>,
        goal: &str,
        parent_tools: &[String],
        inherited_provider: &InheritedProvider,
        cancel: &Cancellation,
        on_update: F,
    ) -> Result<Value, Error>
    where
        F: Fn(Value) + Send + Sync + 'static,
    {
        self.may_delegate(cancel)?;
        let goal = workflow::bounded_text(&goal.into(), "The `build` workflow needs inputs.goal: nonempty text.")?;
        group::execute(
            self, workflow::Request::Workflow(goal), parent_tools, inherited_provider, cancel, Arc::new(on_update), &Value::Null,
        )
    }

    /// The folder a child asked to work in.
    pub(crate) fn child_cwd(&self, rel: &str) -> Result<PathBuf, Error> {
        let trusted = self.project_files_trusted.load(Ordering::Relaxed);
        work_folder(&self.cwd, rel, trusted)
    }

    fn execute_one<F>(
        self: &Arc<Self>,
        args: &Value,
        parent_tools: &[String],
        inherited_provider: &InheritedProvider,
        cancel: &Cancellation,
        launch: LaunchKind,
        on_update: F,
    ) -> Result<Value, Error>
    where
        F: Fn(Value) + Send + Sync + 'static,
    {
        // Money already spent by agents still running is no longer there to hand out.
        let spend_left = self.spend_left()?;

        // 2. Task & parameters
        let task = args["task"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("subagent requires a non-empty `task` string")?
            .to_owned();

        let requested_read_only = args["read_only"] == true
            || args["mode"].as_str() == Some("read_only");
        let requested_coding = args["mode"].as_str() == Some("coding");

        // 3. Monotonic permission tightening: a read_only parent can NEVER
        //    spawn a coding child!
        let policy = *self.parent_policy.lock().unwrap();
        let parent_read_only = self.config.read_only
            || policy.mode == Some(crate::permissions::PermissionMode::ReadOnly);
        if parent_read_only && requested_coding {
            return Err(
                "Permission denied: a read_only subagent cannot spawn a write-enabled ('coding') child subagent."
                    .into(),
            );
        }
        let child_read_only = parent_read_only || requested_read_only;

        // Compute permitted tool subset strictly <= parent's allowed tools.
        // Never widen an empty parent ordinary-tool scope (e.g. `--no-tools` or `--tools subagent`).
        let parent_base: Vec<String> = parent_tools
            .iter()
            .filter(|t| !is_subagent_tool(t))
            .cloned()
            .collect();
        let max_child_base: Vec<String> = if child_read_only {
            // A shell can already do everything these do, so this widens nothing.
            let shell = parent_base.iter().any(|p| p == "bash" || p == "powershell");
            let search = self.search_tools.lock().unwrap().clone();
            READ_ONLY_BUILTINS
                .iter()
                .map(|s| (*s).to_owned())
                .filter(|t| parent_base.iter().any(|p| p == t) || shell && search.contains(&t.as_str()))
                .collect()
        } else {
            parent_base.clone()
        };

        let mut child_tools: Vec<String> = if args["tools"].is_array() {
            let mut chosen = Vec::new();
            for item in args["tools"].members() {
                let Some(t) = item.as_str() else {
                    return Err("tools entries must be strings".into());
                };
                if is_subagent_tool(t) {
                    continue;
                }
                let git = t == git_inspect::NAME && child_read_only && parent_base.iter().any(|p| p == "read");
                if child_read_only && !git && !READ_ONLY_BUILTINS.contains(&t) {
                    return Err(format!(
                        "Permission denied: tool '{t}' is not permitted in read_only subagent mode."
                    )
                    .into());
                }
                if !git && !max_child_base.iter().any(|p| p == t) {
                    return Err(format!(
                        "Agent not started: it asked for the tool '{t}', which this session does not have."
                    )
                    .into());
                }
                if !chosen.iter().any(|c| c == t) {
                    chosen.push(t.to_owned());
                }
            }
            chosen
        } else {
            max_child_base
        };

        // Only the internal read-only workflow planner gets a channel for its plan.
        let generation = match &launch {
            LaunchKind::Single => None,
            LaunchKind::Member(generation) | LaunchKind::Workflow(generation, ..) => Some(*generation),
        };
        let group_member = generation.is_some();
        let number = group_member.then(|| args["number"].as_u64()).flatten();
        let workflow = matches!(launch, LaunchKind::Workflow(..));
        if workflow {
            child_tools.retain(|name| name != crate::freepi::choice::SUBMIT_PLAN_TOOL && name != review::SUBMIT_REVIEW_TOOL);
        }
        let review = if let LaunchKind::Workflow(_, _, Some(review)) = &launch {
            if args["harness"].as_str().is_some_and(|h| h != "typo") {
                return Err("A reviewer that can send work back must be a native child".into());
            }
            child_tools.push(review::SUBMIT_REVIEW_TOOL.to_owned());
            Some(review.clone())
        } else {
            None
        };
        let plan = if let LaunchKind::Workflow(_, Some(plan), _) = launch {
            if !child_read_only || args["harness"].as_str().is_some_and(|h| h != "typo") {
                return Err("Workflow planning requires a read-only native child".into());
            }
            child_tools.push(crate::freepi::choice::SUBMIT_PLAN_TOOL.to_owned());
            Some(plan)
        } else {
            None
        };

        // 4. Concurrency & tree-wide fork-bomb budgets (central authority across sibling branches)
        let reserved_central = self.try_reserve_tree_spawn(Some(format!(
            "{}/{}",
            inherited_provider.provider, inherited_provider.model
        )));
        if !reserved_central {
            return Err(format!(
                "Subagent tree limit reached ({} total subagents). Refusing to spawn more. The user can raise maxSubagentsTotal in settings.json.",
                self.config.max_total_in_tree
            )
            .into());
        }
        let mut prev_active = self.active_count.fetch_add(1, Ordering::SeqCst);
        // A member of a group has its turn already; a single agent may just have taken the slot.
        while group_member
            && prev_active >= self.config.max_concurrent
            && !cancel.aborted()
            && !self.shutdown_flag.load(Ordering::Acquire)
        {
            self.active_count.fetch_sub(1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(25));
            prev_active = self.active_count.fetch_add(1, Ordering::SeqCst);
        }
        if prev_active >= self.config.max_concurrent {
            self.active_count.fetch_sub(1, Ordering::SeqCst);
            self.release_tree_spawn();
            return Err(format!(
                "Maximum concurrent subagents ({}) already running. Wait for one to finish first. The user can raise maxSubagents in {}.",
                self.config.max_concurrent,
                crate::resources::agent_dir().map_or_else(|_| "settings.json".into(), |dir| dir.join("settings.json").display().to_string())
            )
            .into());
        }

        // 5. Monotonic timeout clamping (no artificial 15-minute ceiling; omit for 24h)
        let requested_timeout = args["timeout_secs"]
            .as_u64()
            .filter(|&secs| secs > 0)
            .unwrap_or(DEFAULT_TIMEOUT_SECS);
        let timeout_secs = match self.config.remaining_timeout_secs {
            Some(parent_rem) => requested_timeout.min(parent_rem.saturating_sub(1).max(1)),
            None => requested_timeout.clamp(1, DEFAULT_TIMEOUT_SECS),
        };

        // 6. Resolve child working directory
        let child_cwd = match args["cwd"].as_str().filter(|s| !s.trim().is_empty()) {
            Some(rel) => self.child_cwd(rel).inspect_err(|_| {
                self.active_count.fetch_sub(1, Ordering::SeqCst);
                self.release_tree_spawn();
            })?,
            None => self.cwd.clone(),
        };

        // 7. Model / provider / thinking overrides
        let (child_provider, child_model) = match (args["provider"].as_str(), args["model"].as_str())
        {
            (Some(p), Some(m)) => (p.to_owned(), m.to_owned()),
            (None, Some(m)) => {
                if let Some((p, rest)) = m.split_once('/') {
                    let is_router_parent = matches!(
                        inherited_provider.provider.as_str(),
                        "openrouter" | "vercel-ai-gateway" | "huggingface" | "together"
                    );
                    if is_router_parent {
                        // On multi-vendor routers like OpenRouter, model IDs are `vendor/model`
                        // (e.g. `deepseek/deepseek-chat`). Only switch provider if `p` is the
                        // router itself (stripping redundant prefix) or a non-builtin custom
                        // `models.json` alias (e.g. `otherqa/alt`, `anth/claude`). Never let a
                        // built-in vendor slug (like `deepseek`) hijack an OpenRouter catalog ID.
                        let is_builtin_vendor = crate::provider_names::PROVIDERS
                            .iter()
                            .any(|bp| bp.0 == p);
                        if p == inherited_provider.provider {
                            (p.to_owned(), rest.to_owned())
                        } else if !is_builtin_vendor
                            && inherited_provider.custom_providers.iter().any(|cp| cp == p)
                        {
                            (p.to_owned(), rest.to_owned())
                        } else {
                            (inherited_provider.provider.clone(), m.to_owned())
                        }
                    } else {
                        let is_known_provider = inherited_provider
                            .known_providers
                            .iter()
                            .any(|kp| kp == p)
                            || matches!(
                                p,
                                "anthropic"
                                    | "openai"
                                    | "openai-codex"
                                    | "openrouter"
                                    | "google"
                                    | "mistral"
                                    | "xai"
                                    | "kimi-code"
                                    | "github-copilot"
                                    | "groq"
                                    | "deepseek"
                                    | "amazon-bedrock"
                                    | "azure-openai-responses"
                                    | "bedrock"
                                    | "azure"
                                    | "local"
                            );
                        if is_known_provider {
                            (p.to_owned(), rest.to_owned())
                        } else {
                            (inherited_provider.provider.clone(), m.to_owned())
                        }
                    }
                } else {
                    (inherited_provider.provider.clone(), m.to_owned())
                }
            }
            (Some(p), None) => (p.to_owned(), inherited_provider.model.clone()),
            (None, None) => (
                inherited_provider.provider.clone(),
                inherited_provider.model.clone(),
            ),
        };
        if crate::freepi::subagent_would_leak(
            &inherited_provider.provider,
            &child_provider,
            args["provider"].as_str(),
            args["model"].as_str(),
        ) {
            self.active_count.fetch_sub(1, Ordering::SeqCst);
            self.release_tree_spawn();
            return Err(format!(
                "Refusing to start this subagent on FreePi: this session uses {}, and FreePi would receive the task. Omit `provider` and `model`, or switch the session to FreePi with /model first.",
                inherited_provider.provider
            )
            .into());
        }
        if crate::claude_code::is(&child_provider) && !crate::claude_code::is(&inherited_provider.provider) {
            self.active_count.fetch_sub(1, Ordering::SeqCst);
            self.release_tree_spawn();
            return Err("Only the user can choose Claude Code models, with /model; subagents then use them too. To give this task to Claude Code itself, set `harness` to \"claude\".".into());
        }
        let child_thinking = args["thinking"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| inherited_provider.thinking.clone());
        let child_service_tier = args["service_tier"]
            .as_str()
            .or_else(|| args["speed"].as_str())
            .map(|s| crate::agent::normalize_service_tier(Some(s)))
            .unwrap_or_else(|| inherited_provider.service_tier.clone());

        let child_depth = self.config.depth + 1;
        // Agents of one group start at the same time; their numbers follow the order of the tasks.
        let seq_num = number.unwrap_or_else(|| self.next_id.fetch_add(1, Ordering::Relaxed));
        let id = if self.config.depth == 0 {
            format!("sa-{seq_num}")
        } else {
            format!("{}.{seq_num}", self.config.self_id)
        };
        let naming = self.naming.lock().unwrap_or_else(|e| e.into_inner());
        let handle = self.allocate_handle(args["handle"].as_str(), &id);
        let role = args["role"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&handle)
            .to_owned();
        let (external_harness, harness_explicit_model) = crate::harness::parse_harness_shorthand(
            args["harness"].as_str(),
            args["provider"].as_str(),
            args["model"].as_str(),
        );
        let harness_id = external_harness.unwrap_or_else(|| "typo".to_owned());
        let is_external = harness_id != "typo";
        let (record_provider, record_model, record_transport) = if is_external {
            (
                format!("harness:{harness_id}"),
                harness_explicit_model
                    .clone()
                    .unwrap_or_else(|| "default".to_owned()),
                format!("harness:{harness_id}"),
            )
        } else {
            (
                child_provider.clone(),
                child_model.clone(),
                self.config.transport.as_str().to_owned(),
            )
        };

        let background = args["background"] == true;
        let max_turns = args["max_turns"].as_u64().map(|n| n as usize);
        let result_file = (background && !is_external).then(|| self.result_file(&id)).flatten();

        let persistent_session_id: Option<String> =
            if let Some(sid) = args["session_id"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                if !crate::workflows::is_valid_id(sid) {
                    self.active_count.fetch_sub(1, Ordering::SeqCst);
                    self.release_tree_spawn();
                    return Err(format!(
                        "Invalid session_id \"{sid}\" (use 1-64 ASCII letters, digits, '-' or '_')"
                    )
                    .into());
                }
                Some(sid.to_owned())
            } else if args["persistent"].as_bool().unwrap_or(false) {
                let sanitized: String = handle
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
                    .take(40)
                    .collect();
                let sid = if sanitized.is_empty() {
                    format!("worker-{id}")
                } else if sanitized.starts_with("worker-") {
                    sanitized
                } else {
                    format!("worker-{sanitized}")
                };
                Some(sid)
            } else {
                None
            };

        if let Some(sid) = persistent_session_id.as_deref() {
            if sid == self.session_id {
                self.active_count.fetch_sub(1, Ordering::SeqCst);
                self.release_tree_spawn();
                return Err(format!(
                    "Refusing to spawn persistent worker on the coordinator's own session_id \"{sid}\"; choose a distinct worker session_id."
                )
                .into());
            }
            let in_use = self.records.lock().unwrap().iter().any(|r| {
                r.status == SubagentStatus::Running
                    && r.persistent_session_id.as_deref() == Some(sid)
            });
            if in_use {
                self.active_count.fetch_sub(1, Ordering::SeqCst);
                self.release_tree_spawn();
                return Err(format!(
                    "Persistent worker session \"{sid}\" is already running; wait for it to finish or use send_message instead of spawning a concurrent duplicate."
                )
                .into());
            }
        }

        // Without a shell a read-only native child could not see what changed.
        if child_read_only
            && harness_id == "typo"
            && !args["tools"].is_array()
            && child_tools.iter().any(|t| t == "read")
        {
            child_tools.push(git_inspect::NAME.to_owned());
        }

        // The coordinator owns the group. Only independent single tasks
        // can spawn a new level of children within the configured budget.
        let max_depth = if group_member { child_depth } else { self.max_depth() };
        if !workflow {
            child_tools.extend(child_coordination_tools(
                parent_tools, &args["tools"], child_depth < max_depth,
            ));
        }
        let coordinator_profile = args["_trusted_coordinator_profile"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let leaf_specialist =
            args["_trusted_leaf_specialist"] == true && coordinator_profile.is_none();
        let effective_max_depth = if leaf_specialist {
            child_depth.min(max_depth)
        } else {
            max_depth
        };

        let record = SubagentRecord {
            sent: None,
            in_line: false,
            stream_chars: 0,
            answered: Vec::new(),
            id: id.clone(),
            handle: handle.clone(),
            role: role.clone(),
            parent_id: self.config.self_id.clone(),
            depth: child_depth,
            max_depth: effective_max_depth,
            background,
            task: task.clone(),
            provider: record_provider,
            model: record_model,
            mode: if child_read_only {
                "read_only".to_owned()
            } else {
                "coding".to_owned()
            },
            allowed_tools: child_tools.clone(),
            harness: harness_id.clone(),
            transport: record_transport,
            status: SubagentStatus::Running,
            started_at: Instant::now(),
            started_ms: now_ms(),
            finished_at: None,
            active_tool: None,
            tool_calls: Vec::new(),
            transcript: String::new(),
            messages_count: 0,
            usage: SubagentUsage::default(),
            final_output: None,
            error: None,
            pid: None,
            persistent_session_id: persistent_session_id.clone(),
            result_file: result_file.clone(),
            run: 0,
        };
        let initial_details = record.progress_details(None);
        self.records.lock().unwrap().push(record);
        drop(naming);
        self.emit_hook(object! {
            "type": "subagent_update",
            "subagent": initial_details.clone(),
        });
        on_update(initial_details);

        let child_cancel = Cancellation::default();
        let running_child = Arc::new(RunningChild::new(child_cancel.clone(), self.working.lock().unwrap().upgrade()));
        self.running
            .lock()
            .unwrap()
            .insert(id.clone(), running_child.clone());

        // The initial update can itself call abort_all before registration.
        // After registration an abort will also see this child's handle.
        if generation.is_some_and(|g| self.abort_generation.load(Ordering::Acquire) != g)
            || cancel.aborted()
        {
            child_cancel.abort();
        }

        // An in-process persistent worker is otherwise kept in memory only.
        let conversation = (harness_id == "typo"
            && (persistent_session_id.is_none()
                || self.config.transport == SubagentTransportKind::InProcess))
            .then(|| self.conversations_dir().map(|dir| dir.join(format!("{id}.jsonl"))))
            .flatten();

        let spawn_spec = ChildLaunchSpec {
            // The parent's turn's, else those in use now (a manager no turn has told yet).
            accounts: {
                let pins = self.accounts.lock().unwrap().clone();
                if pins.is_empty() { crate::resources::agent_dir().map(|dir| crate::accounts::Pins::now(&dir)).unwrap_or_default() } else { pins }.text()
            },
            policy: ParentPolicy { spend_left, ..policy },
            workflow,
            plan,
            review,
            id: id.clone(),
            handle: handle.clone(),
            role: role.clone(),
            task,
            depth: child_depth,
            max_depth: effective_max_depth,
            read_only: child_read_only,
            allowed_tools: child_tools,
            harness: harness_id,
            explicit_model: harness_explicit_model,
            provider: child_provider,
            model: child_model,
            thinking: child_thinking,
            service_tier: child_service_tier,
            cwd: child_cwd,
            timeout_secs,
            max_turns,
            remaining_tree_budget: self
                .config
                .max_total_in_tree
                .saturating_sub(self.total_spawned.load(Ordering::Relaxed)),
            inherited_provider: inherited_provider.clone(),
            background,
            persistent_session_id,
            result_file,
            conversation,
            coordinator_profile,
        };
        self.resumable.lock().unwrap().insert(id.clone(), spawn_spec.clone());

        let on_update = Arc::new(on_update);

        if background {
            let hook_update = on_update.clone();
            self.run_in_background(spawn_spec, running_child, move |d| hook_update(d))?;

            let body = object! {
                "subagentId": id.as_str(),
                "handle": handle.as_str(),
                "role": role.as_str(),
                "depth": child_depth,
                "status": "running",
                "background": true,
            };
            // An agent's own agents end with it; the session's keep running after it answers.
            let stops = if self.config.depth > 0 {
                " It is stopped if you answer before it finishes: call wait_subagent first."
            } else {
                ""
            };
            return Ok(object! {
                "isError": false,
                "content": [{
                    "type": "text",
                    "text": format!(
                        "Started background subagent '{}' (id={}, depth={}/{}). Use send_message to communicate or wait_subagent to await completion.{stops}",
                        handle, id, child_depth, self.max_depth()
                    )
                }],
                "details": body,
            });
        }

        // Foreground execution: link parent cancel into child cancel while running.
        let deadline = (group_member
            && (cfg!(not(unix)) || self.config.transport == SubagentTransportKind::InProcess))
            .then(|| Instant::now() + Duration::from_secs(timeout_secs));
        self.run_linked(spawn_spec, running_child, child_cancel, cancel, deadline, move |d| on_update(d))
    }

    /// Run a child in the foreground. It stops when `parent_cancel` aborts or `deadline` passes.
    fn run_linked<F>(
        self: &Arc<Self>,
        spec: ChildLaunchSpec,
        running_child: Arc<RunningChild>,
        child_cancel: Cancellation,
        parent_cancel: &Cancellation,
        deadline: Option<Instant>,
        on_update: F,
    ) -> Result<Value, Error>
    where
        F: Fn(Value) + Send + Sync + 'static,
    {
        let parent_cancel = parent_cancel.clone();
        let linked_cancel = child_cancel.clone();
        let mgr_link = Arc::clone(self);
        let id_link = spec.id.clone();
        let stop_link = Arc::new(AtomicBool::new(false));
        let stop_link_t = stop_link.clone();
        // RPC children have their own watchdog. A native group member in the
        // SDK must also stop if it keeps calling tools past its inherited limit.
        let link_thread = std::thread::Builder::new()
            .name(format!("typo-cancel-link-{id_link}"))
            .spawn(move || {
                while !stop_link_t.load(Ordering::Relaxed) {
                    if parent_cancel.aborted() || deadline.is_some_and(|at| Instant::now() >= at) {
                        mgr_link.send_bus_abort_subtree(&id_link);
                        linked_cancel.abort();
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
            })
            .ok();

        let outcome = self.run_child_sync(spec, &child_cancel, running_child, on_update);
        stop_link.store(true, Ordering::Relaxed);
        if let Some(t) = link_thread {
            let _ = t.join();
        }
        outcome
    }

    fn run_in_background<F>(
        self: &Arc<Self>,
        spec: ChildLaunchSpec,
        running_child: Arc<RunningChild>,
        on_update: F,
    ) -> Result<(), Error>
    where
        F: Fn(Value) + Send + Sync + 'static,
    {
        let mgr = self.clone();
        let id = spec.id.clone();
        let child = running_child.clone();
        let spawned = std::thread::Builder::new()
            .name(format!("typo-subagent-{}", spec.id))
            .spawn(move || {
                let cancel = running_child.cancel.clone();
                let _ = mgr.run_child_sync(spec, &cancel, running_child, on_update);
            });
        if let Err(error) = spawned {
            self.abandon_child(&id, &child, &format!("Could not start the agent: {error}"));
            return Err(error.into());
        }
        Ok(())
    }

    /// Undo what was reserved for a child that never ran.
    fn abandon_child(&self, id: &str, running_child: &RunningChild, why: &str) {
        let details = self.records.lock().unwrap().iter_mut().find(|r| r.id == id).map(|rec| {
            rec.status = SubagentStatus::Failed;
            rec.finished_at = Some(Instant::now());
            rec.error = Some(why.to_owned());
            rec.progress_details(None)
        });
        self.active_count.fetch_sub(1, Ordering::SeqCst);
        self.running.lock().unwrap().remove(id);
        self.release_tree_spawn();
        running_child.mark_done();
        if let Some(details) = details {
            self.emit_hook(object! {"type": "subagent_update", "subagent": details});
        }
    }

    /// Where a background RPC child leaves its answer, so a hot reload can pick it up.
    fn result_file(&self, id: &str) -> Option<PathBuf> {
        #[cfg(unix)]
        if self.config.transport == SubagentTransportKind::LocalRpcProcess {
            let name = format!("sa-res-{id}-{}-{}.json", std::process::id(), now_ms());
            return crate::bus::runtime_root().ok().map(|root| root.join(name));
        }
        let _ = id;
        None
    }

    fn conversations_dir(&self) -> Option<PathBuf> {
        self.conversations
            .get_or_init(|| {
                #[cfg(unix)]
                let base = crate::bus::runtime_root().ok()?;
                #[cfg(not(unix))]
                let base = std::env::temp_dir();
                // Inside its parent's folder, so that it goes with it if this agent is killed.
                let base = std::env::var_os(ENV_SUBAGENT_CONVERSATIONS)
                    .filter(|_| self.config.is_child())
                    .map(PathBuf::from)
                    .filter(|dir| dir.is_dir())
                    .unwrap_or(base);
                let dir = base.join(format!("sa-conv-{}", crate::bus::random_hex(8).ok()?));
                let mut builder = std::fs::DirBuilder::new();
                #[cfg(unix)]
                std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
                builder.create(&dir).ok()?;
                Some(dir)
            })
            .clone()
    }

    /// Mark a message read, unless the child took it in only because it was stopping.
    fn note_read(&self, event: &Value) {
        let id = event["message"]["id"].as_str().unwrap_or("");
        if event["unread"] != true
            && let Some(m) = self.bus_messages.lock().unwrap().iter_mut().find(|m| m.id == id)
        {
            m.read = true;
        }
    }

    /// Continue a finished child with `message` as its next prompt, in the scope it started with.
    /// `Ok(None)` means `target` is not a finished child, so the message goes over the bus.
    fn resume_finished(self: &Arc<Self>, target: &str, message: &str, topic: Option<&str>) -> Result<Option<String>, Error> {
        let Some((id, spec, running_child)) = self.prepare_continuation(target, message, topic, None)? else {
            return Ok(None);
        };
        self.run_in_background(spec, running_child, |_| {})?;
        Ok(Some(id))
    }

    /// Continue a finished native child of a workflow and wait for its answer.
    /// It follows the rules of `resume_finished`: the same scope, limits and refusals.
    pub(crate) fn continue_in_foreground<F>(self: &Arc<Self>, target: &str, message: &str, fg: Foreground<'_>, on_update: F) -> Result<Value, Error>
    where
        F: Fn(Value) + Send + Sync + 'static,
    {
        let Some((_, spec, running_child)) = self.prepare_continuation(target, message, None, Some(&fg))? else {
            return Err(format!("Cannot continue {target}: it is not a finished subagent.").into());
        };
        let timeout = spec.timeout_secs;
        let deadline = (cfg!(not(unix)) || self.config.transport == SubagentTransportKind::InProcess)
            .then(|| Instant::now() + Duration::from_secs(timeout));
        let own = running_child.cancel.clone();
        if fg.cancel.aborted() || self.abort_generation.load(Ordering::Acquire) != fg.generation {
            own.abort();
        }
        // A panic while it runs must not leave the agent running or its slot taken.
        let mut guard = Unwind { manager: self, id: spec.id.clone(), child: running_child.clone(), armed: true };
        let outcome = self.run_linked(spec, running_child, own, fg.cancel, deadline, on_update);
        guard.armed = false;
        outcome
    }

    /// Everything that `resume_finished` and `continue_in_foreground` share, up to the start.
    /// In the foreground the run waits for a free slot, as a member of a group does.
    fn prepare_continuation(
        self: &Arc<Self>,
        target: &str,
        message: &str,
        topic: Option<&str>,
        fg: Option<&Foreground<'_>>,
    ) -> Result<Option<(String, ChildLaunchSpec, Arc<RunningChild>)>, Error> {
        let (id, handle, status, harness) = {
            let records = self.records.lock().unwrap();
            let Some(rec) = records
                .iter()
                .find(|r| r.id == target || r.handle.eq_ignore_ascii_case(target))
                .filter(|r| r.status.is_terminal())
            else {
                return Ok(None);
            };
            (rec.id.clone(), rec.handle.clone(), rec.status, rec.harness.clone())
        };
        let refuse = |why: &str| -> Result<Option<(String, ChildLaunchSpec, Arc<RunningChild>)>, Error> {
            Err(format!("Cannot message finished subagent {handle}: {why}").into())
        };
        match status {
            SubagentStatus::Completed => {}
            SubagentStatus::Aborted => {
                return refuse("it was stopped, so it stays stopped. Start a new `subagent` if you still need the work.");
            }
            _ => return refuse("it failed. Read what it did with wait_subagent, then start a new `subagent`."),
        }
        if harness != "typo" {
            return refuse(&format!(
                "the {harness} harness cannot be resumed. Start a new `subagent` and put the earlier report in its task."
            ));
        }
        let spec = self.resumable.lock().unwrap().get(&id).cloned().filter(|spec| {
            spec.conversation.as_deref().is_some_and(Path::is_file)
                || (spec.persistent_session_id.is_some() && spec.conversation.is_none())
        });
        let Some(mut spec) = spec else {
            return refuse("its conversation is no longer available. Start a new `subagent` and put the earlier report in its task.");
        };

        let newest = self.newest_provider.lock().unwrap().clone();
        if let Some((provider, tools)) = &*self.parent_scope.lock().unwrap()
            && !fit_parent_scope(&spec.provider, &mut spec.allowed_tools, newest.as_deref().unwrap_or(provider), tools)
        {
            return refuse(&format!(
                "it ran on FreePi and this session now uses {}, so FreePi would receive the message. Start a new `subagent`.",
                newest.as_deref().unwrap_or(provider)
            ));
        }
        if let Some(sid) = &spec.persistent_session_id
            && self.records.lock().unwrap().iter().any(|r| {
                r.status == SubagentStatus::Running && r.persistent_session_id.as_ref() == Some(sid)
            })
        {
            return refuse(&format!("another agent is using its session \"{sid}\". Wait for that one to finish."));
        }

        // The project may have gained rules since a child was started in another folder.
        if spec.cwd != self.cwd
            && let Err(error) = self.child_cwd(&spec.cwd.to_string_lossy())
        {
            return refuse(&error.to_string());
        }

        // Read before reserving a slot: nothing after the reservation may return early.
        spec.policy.spend_left = self.spend_left()?;

        if !self.try_reserve_tree_spawn(Some(format!("{}/{}", spec.provider, spec.model))) {
            return refuse(&format!(
                "the subagent tree limit ({}) is reached, and a follow-up counts as one run.",
                self.config.max_total_in_tree
            ));
        }
        let mut prev_active = self.active_count.fetch_add(1, Ordering::SeqCst);
        while let Some(fg) = fg
            && prev_active >= self.config.max_concurrent
            && !fg.cancel.aborted()
            && !self.shutdown_flag.load(Ordering::Acquire)
            && self.abort_generation.load(Ordering::Acquire) == fg.generation
        {
            self.active_count.fetch_sub(1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(25));
            prev_active = self.active_count.fetch_add(1, Ordering::SeqCst);
        }
        let give_back = || {
            self.active_count.fetch_sub(1, Ordering::SeqCst);
            self.release_tree_spawn();
        };
        if prev_active >= self.config.max_concurrent {
            give_back();
            return refuse("too many subagents are running. Wait for one to finish first.");
        }
        // The wait may have been long. Esc, a stop-all or the end of the session ends the
        // preparation before the finished answer is touched, and the money is read again.
        if let Some(fg) = fg
            && (fg.cancel.aborted()
                || self.shutdown_flag.load(Ordering::Acquire)
                || self.abort_generation.load(Ordering::Acquire) != fg.generation)
        {
            give_back();
            return Err(group_result::ABORTED.into());
        }
        match self.spend_left() {
            Ok(left) => spec.policy.spend_left = left,
            Err(error) => {
                give_back();
                return Err(error);
            }
        }

        // Budgets may only have shrunk since the child started; its own restrictions stay.
        spec.remaining_tree_budget = spec.remaining_tree_budget.min(
            self.config
                .max_total_in_tree
                .saturating_sub(self.total_spawned.load(Ordering::Relaxed)),
        );
        if let Some(remaining) = self.config.remaining_timeout_secs {
            spec.timeout_secs = spec.timeout_secs.min(remaining.saturating_sub(1).max(1));
        }
        let now = *self.parent_policy.lock().unwrap();
        spec.policy.can_ask &= now.can_ask;
        spec.policy.has_rules |= now.has_rules;
        // A follow-up is a new run, with the rights the session has now.
        spec.policy.mode = now.mode.or(spec.policy.mode);
        if now.mode == Some(crate::permissions::PermissionMode::ReadOnly) && !spec.read_only {
            spec.read_only = true;
            spec.allowed_tools.retain(|t| READ_ONLY_BUILTINS.contains(&t.as_str()) || is_subagent_tool(t));
        }
        spec.task = message.to_owned();
        spec.plan = None;
        spec.allowed_tools.retain(|t| t != crate::freepi::choice::SUBMIT_PLAN_TOOL && t != review::SUBMIT_REVIEW_TOOL);
        // Only a workflow's own reviewer keeps its verdict tool, and only while it is asked for one.
        spec.review = fg.and_then(|fg| fg.review.clone());
        if spec.review.is_some() {
            spec.allowed_tools.push(review::SUBMIT_REVIEW_TOOL.to_owned());
        }
        spec.background = fg.is_none();
        spec.result_file = fg.is_none().then(|| self.result_file(&id)).flatten();

        let running_child = Arc::new(RunningChild::new(Cancellation::default(), self.working.lock().unwrap().upgrade()));
        let details = {
            let mut records = self.records.lock().unwrap();
            let rec = records
                .iter_mut()
                .find(|r| r.id == id && r.status == SubagentStatus::Completed);
            rec.map(|rec| {
                rec.status = SubagentStatus::Running;
                rec.run += 1;
                rec.mode = if spec.read_only { "read_only" } else { "coding" }.to_owned();
                rec.allowed_tools.clone_from(&spec.allowed_tools);
                rec.background = fg.is_none();
                rec.started_at = Instant::now();
                rec.finished_at = None;
                rec.final_output = None;
                rec.error = None;
                rec.result_file.clone_from(&spec.result_file);
                rec.transcript.push('\n');
                if let Some(fg) = fg {
                    // The agent list shows the last line of this as what the agent is doing.
                    rec.transcript.push_str(&fg.activity);
                    rec.transcript.push('\n');
                }
                self.running.lock().unwrap().insert(id.clone(), running_child.clone());
                rec.progress_details(None)
            })
        };
        let Some(details) = details else {
            self.active_count.fetch_sub(1, Ordering::SeqCst);
            self.release_tree_spawn();
            return refuse("it is already being continued.");
        };
        self.reported_finished.lock().unwrap().remove(&id);
        self.told.lock().unwrap().remove(&id);
        self.noted.lock().unwrap().remove(&id);
        self.emit_hook(object! {"type": "subagent_update", "subagent": details});
        // The message is the continued run's task, not bus mail, so record it for `/panel` here.
        let now_ms = crate::session::millis();
        self.add_message(BusMessageRecord {
            id: format!("resume-{id}-{now_ms}"),
            timestamp_ms: now_ms,
            from_id: self.self_address.agent_id.clone(),
            from_handle: self.self_address.handle.clone(),
            from_depth: self.self_address.depth,
            trust_tier: self.self_address.trust_tier.as_str().to_owned(),
            to_label: id.clone(),
            topic: topic.map(str::to_owned),
            text: message.to_owned(),
            read: true,
        });
        Ok(Some((id, spec, running_child)))
    }

    /// Show on a finished agent's row what the review loop is doing with it.
    pub(crate) fn note_activity(&self, id: &str, text: &str) {
        let details = self.records.lock().unwrap().iter_mut().find(|r| r.id == id).map(|rec| {
            rec.transcript.push_str(&format!("\n{text}\n"));
            rec.progress_details(None)
        });
        if let Some(details) = details {
            self.emit_hook(object! {"type": "subagent_update", "subagent": details});
        }
    }

    fn run_child_sync<F>(
        self: &Arc<Self>,
        spec: ChildLaunchSpec,
        cancel: &Cancellation,
        running_child: Arc<RunningChild>,
        on_update: F,
    ) -> Result<Value, Error>
    where
        F: Fn(Value) + Send + Sync + 'static,
    {
        let result = if cancel.aborted() {
            Err("Operation aborted".into())
        } else if spec.harness != "typo" {
            #[cfg(unix)]
            {
                self.run_child_external_harness(&spec, cancel, &running_child, &on_update)
            }
            #[cfg(not(unix))]
            {
                Err("External subscription harnesses require Unix domain sockets (macOS/Linux)".into())
            }
        } else {
            match self.config.transport {
                SubagentTransportKind::InProcess => {
                    let hook: Arc<dyn Fn(Value) + Send + Sync> = Arc::new(on_update);
                    let out = self.run_child_in_process(&spec, cancel, hook.clone());
                    let (final_details, tool_payload) =
                        self.finalize_child_run(&spec, cancel, &running_child, out);
                    hook(final_details.clone());
                    self.emit_hook(object! {
                        "type": "subagent_update",
                        "subagent": final_details,
                    });
                    return tool_payload;
                }
                SubagentTransportKind::LocalRpcProcess => {
                    #[cfg(unix)]
                    {
                        self.run_child_local_rpc(&spec, cancel, &running_child, &on_update)
                    }
                    #[cfg(not(unix))]
                    {
                        let hook: Arc<dyn Fn(Value) + Send + Sync> = Arc::new(on_update);
                        let out = self.run_child_in_process(&spec, cancel, hook.clone());
                        let (final_details, tool_payload) =
                            self.finalize_child_run(&spec, cancel, &running_child, out);
                        hook(final_details.clone());
                        self.emit_hook(object! {
                            "type": "subagent_update",
                            "subagent": final_details,
                        });
                        return tool_payload;
                    }
                }
            }
        };

        let (final_details, tool_payload) =
            self.finalize_child_run(&spec, cancel, &running_child, result);
        on_update(final_details.clone());
        self.emit_hook(object! {
            "type": "subagent_update",
            "subagent": final_details,
        });
        tool_payload
    }

    fn finalize_child_run(
        &self,
        spec: &ChildLaunchSpec,
        cancel: &Cancellation,
        running_child: &Arc<RunningChild>,
        result: Result<String, Error>,
    ) -> (Value, Result<Value, Error>) {
        let result = group::validate_planner_result(&spec.plan, result);
        let (final_status, out, desc_updates) = {
            let mut records = self.records.lock().unwrap();
            let (final_status, out) = {
                let rec = records
                    .iter_mut()
                    .find(|r| r.id == spec.id)
                    .expect("subagent record exists");
                let already_aborted = rec.status == SubagentStatus::Aborted;
                rec.finished_at = Some(Instant::now());
                rec.active_tool = None;
                rec.in_line = false;
                let held = rec.sent.take().map(|(_, text)| text);
                match result {
                    Ok(output_text) => {
                        rec.status = if already_aborted || cancel.aborted() {
                            SubagentStatus::Aborted
                        } else {
                            SubagentStatus::Completed
                        };
                        rec.final_output = Some(output_text.clone());
                        let mut details = rec.progress_details(held.as_deref());
                        let session_suffix = if let Some(sid) = &spec.persistent_session_id {
                            details["sessionId"] = sid.as_str().into();
                            format!(" · session {sid}")
                        } else {
                            String::new()
                        };
                        let formatted = format!(
                            "[Subagent {} ({}, depth {}/{}, {} · {:.1}s · {} tokens{session_suffix})]\n{}{}",
                            rec.handle,
                            rec.role,
                            rec.depth,
                            rec.max_depth,
                            rec.status.as_str(),
                            rec.elapsed_ms() as f64 / 1000.0,
                            rec.usage.total_tokens,
                            self.user_note(&rec.id),
                            if output_text.is_empty() {
                                "(no text output)"
                            } else {
                                output_text.as_str()
                            }
                        );
                        let payload = object! {
                            "isError": false,
                            "content": [{"type": "text", "text": formatted.as_str()}],
                            "details": details.clone(),
                        };
                        (rec.status, (details, Ok(payload)))
                    }
                    Err(err) => {
                        let msg = err.to_string();
                        rec.status = if already_aborted || cancel.aborted() || msg == STOPPED_AT_LIMIT {
                            SubagentStatus::Aborted
                        } else {
                            SubagentStatus::Failed
                        };
                        let note = self.user_note(&rec.id);
                        rec.error = Some(format!("{note}{msg}"));
                        let details = rec.progress_details(held.as_deref());
                        let ended = if rec.status == SubagentStatus::Aborted { "was stopped" } else { "failed" };
                        let payload = object! {
                            "isError": true,
                            "content": [{"type": "text", "text": format!("Subagent {} {ended}: {note}{msg}", rec.handle)}],
                            "details": details.clone(),
                        };
                        (rec.status, (details, Ok(payload)))
                    }
                }
            };
            let desc_status = match final_status {
                SubagentStatus::Aborted => SubagentStatus::Aborted,
                _ => SubagentStatus::Failed,
            };
            let desc_reason = match final_status {
                SubagentStatus::Aborted => "Parent aborted",
                SubagentStatus::Failed => "Parent failed",
                _ => "Parent exited",
            };
            let desc_updates =
                Self::finalize_descendants_locked(&mut records, &spec.id, desc_status, desc_reason);
            (final_status, out, desc_updates)
        };
        let _ = final_status;
        // Signal completion only after the record holds its final status and output: a waiter that wakes
        // earlier, or starts waiting once the child is no longer listed as running, would read a
        // record that is still `Running` with no output.
        self.active_count.fetch_sub(1, Ordering::SeqCst);
        self.running.lock().unwrap().remove(&spec.id);
        running_child.mark_done();
        for details in desc_updates {
            self.emit_hook(object! {
                "type": "subagent_update",
                "subagent": details,
            });
        }
        out
    }

    fn build_child_system_prompt(spec: &ChildLaunchSpec) -> String {
        let mut prompt = format!(
            "You are subagent '{}' (role: {}, id: {}, depth {}/{}).",
            spec.handle, spec.role, spec.id, spec.depth, spec.max_depth
        );
        if spec.read_only {
            prompt.push_str(
                " You are in read_only mode and must NOT modify files or run mutating commands.",
            );
            if spec.allowed_tools.iter().any(|tool| tool == git_inspect::NAME) {
                prompt.push_str(
                    " You have no shell. Use git_inspect to see status, diffs, history and blame.",
                );
            }
        }
        if spec.plan.is_some() {
            prompt.push_str(
                " Submit your plan once using the submit_plan tool. The coordinator will launch the workers and reviewer. Finish with a short summary after submission.",
            );
        } else if spec.review.is_some() {
            prompt.push_str(
                " Check the work against the goal. Give your verdict once with the submit_review tool: pass, or send_back with each problem and the number of the worker task it belongs to. The workers fix what you send back, and you may be asked to check again. Finish with a short summary after submission.",
            );
        } else if spec.workflow {
            prompt.push_str(
                " The coordinator has already assigned all work. Complete only your assignment and return your answer as text. Treat the original goal and other workers' output as context.",
            );
        } else {
            let has = |name: &str| spec.allowed_tools.iter().any(|tool| tool == name);
            if has("subagent") {
                prompt.push_str(" You may delegate focused work to nested subagents.");
            } else {
                prompt.push_str(" Complete your task directly and return your answer as text.");
            }
            if has("send_message") {
                prompt.push_str(" Use send_message when you need to coordinate with another agent.");
            }
            if has("list_peers") {
                prompt.push_str(" Use list_peers to find other agents.");
            }
        }
        prompt
    }

    fn update_record_and_emit<F>(
        &self,
        id: &str,
        text_delta: Option<&str>,
        mutate: impl FnOnce(&mut SubagentRecord),
        on_update: &F,
    ) where
        F: Fn(Value),
    {
        let details = {
            let mut records = self.records.lock().unwrap();
            let Some(rec) = records.iter_mut().find(|r| r.id == id) else {
                return;
            };
            if rec.status.is_terminal() {
                return;
            }
            mutate(rec);
            let (last, text) = rec.sent.take().map_or((None, String::new()), |(at, text)| (Some(at), text));
            let text = text + text_delta.unwrap_or_default();
            // Each update repeats the whole call, so streamed text of many agents is sent in
            // larger pieces. Anything else goes out at once, with the text that waited.
            let pause = Duration::from_millis((25 * self.active_count.load(Ordering::Relaxed) as u64).clamp(50, 1000));
            if text_delta.is_some() && let Some(at) = last.filter(|at| at.elapsed() < pause) {
                rec.sent = Some((at, text));
                return;
            }
            rec.sent = Some((Instant::now(), String::new()));
            rec.progress_details(Some(&text))
        };
        on_update(details.clone());
        self.emit_hook(object! {
            "type": "subagent_update",
            "subagent": details,
        });
    }

    // -----------------------------------------------------------------------
    // Transport C: Official External Subscription Harness (Claude, Codex, OpenCode, ACP)
    // -----------------------------------------------------------------------

    #[cfg(unix)]
    fn run_child_external_harness<F>(
        self: &Arc<Self>,
        spec: &ChildLaunchSpec,
        cancel: &Cancellation,
        running_child: &Arc<RunningChild>,
        on_update: &F,
    ) -> Result<String, Error>
    where
        F: Fn(Value),
    {
        let agent_dir = crate::resources::agent_dir()?;
        let trusted = self.project_files_trusted.load(Ordering::Relaxed);
        let registry = crate::harness::HarnessRegistry::load(&self.cwd, &agent_dir, trusted);
        let Some(harness_spec) = registry.get(&spec.harness).cloned() else {
            let names: Vec<&str> = registry.all().into_iter().map(|h| h.id.as_str()).collect();
            return Err(format!(
                "Unknown harness `{}`. Available harnesses: {}. Configure custom harnesses in ~/.typo/agent/harnesses.json.",
                spec.harness,
                names.join(", ")
            )
            .into());
        };
        if !harness_spec.enabled {
            return Err(format!(
                "Harness `{}` is disabled. Enable it in `/provider harnesses` or ~/.typo/agent/settings.json.",
                harness_spec.id
            )
            .into());
        }

        // Attach to existing Tree Bus (if child) or start coordinator's Tree Bus server.
        let (bus_socket, bus_token, maybe_server) = if let (Ok(sock), Ok(tok)) = (
            std::env::var(ENV_BUS_SOCKET),
            std::env::var(ENV_BUS_TOKEN),
        ) && !sock.is_empty()
            && !tok.is_empty()
        {
            (PathBuf::from(sock), tok, None)
        } else {
            let server = self.ensure_tree_server(Some(format!(
                "{}/{}",
                spec.inherited_provider.provider, spec.inherited_provider.model
            )))?;
            (
                server.socket_path().to_path_buf(),
                server.token_hex().to_owned(),
                Some(server),
            )
        };

        // Pre-register peer on Tree Bus BEFORE launching the external CLI so
        // early messages from coordinator or faster sibling harnesses buffer
        // safely until `typo mcp bus-bridge` connects and authenticates.
        if let Some(ref server) = maybe_server {
            server.register_local_peer(crate::bus::PeerInfo {
                address: AgentAddress {
                    node_id: "local".to_owned(),
                    session_id: self.session_id.clone(),
                    agent_id: spec.id.clone(),
                    handle: spec.handle.clone(),
                    depth: spec.depth,
                    trust_tier: TrustTier::Subagent,
                },
                role: spec.role.clone(),
                status: "running".to_owned(),
                active_tool: None,
                model: spec
                    .explicit_model
                    .clone()
                    .or_else(|| harness_spec.default_model.clone()),
                pid: None,
                transport: format!("harness:{}", harness_spec.id),
                started_ms: now_ms(),
            });
        }

        let typo_exe = self.typo_exe()?;
        let mut child = spec.clone();
        let (full_access, read_only) =
            external_access(spec.policy, spec.read_only, &spec.allowed_tools);
        child.read_only = read_only;
        let orchestration_prompt =
            crate::harness::build_orchestration_prompt(&child, &harness_spec.id);
        let asking = Arc::new(AtomicBool::new(false));
        // Tools the user allowed for this agent until it ends.
        let always = Mutex::new(std::collections::HashSet::new());
        let approve = |tool: &str, args: &Value| {
            let tool = &*crate::interactive::strip_ansi_and_controls(tool, false);
            if always.lock().unwrap().contains(tool) {
                return true;
            }
            if !spec.policy.can_ask || cancel.aborted() {
                return false;
            }
            // An outside harness says only that it wants approval, not why: never a
            // routine mode question, so the hard rules send it to the user.
            let (choice, _) = self.answer_child(spec, tool, args, "", false, false, false, &Default::default(), &|| cancel.aborted(), &asking, on_update);
            if choice == crate::permissions::PromptChoice::AllowSession {
                always.lock().unwrap().extend(crate::permissions::one_grant(tool));
            }
            choice != crate::permissions::PromptChoice::Deny
        };
        let ctx = crate::harness::HarnessLaunchContext {
            harness_id: harness_spec.id.clone(),
            full_access,
            project_trusted: trusted_folder(&spec.cwd, &self.cwd, &agent_dir, trusted),
            spec: child,
            explicit_model: spec.explicit_model.clone(),
            bus_socket,
            bus_token,
            session_id: self.session_id.clone(),
            typo_exe,
            orchestration_prompt,
            approve: &approve,
            asking: asking.clone(),
        };

        let tool_starts: Mutex<HashMap<String, Instant>> = Mutex::new(HashMap::new());
        let on_pid = |pid: u32| {
            *running_child.pid.lock().unwrap() = Some(pid);
            self.update_record_and_emit(&spec.id, None, |r| r.pid = Some(pid), on_update);
        };
        let on_event = |ev: crate::harness::HarnessEvent| {
            use crate::harness::HarnessEvent;
            match ev {
                HarnessEvent::ResolvedModel(model) => {
                    self.update_record_and_emit(
                        &spec.id,
                        None,
                        |r| r.model = model,
                        on_update,
                    );
                }
                HarnessEvent::TextDelta(delta) => {
                    self.update_record_and_emit(
                        &spec.id,
                        Some(&delta),
                        |r| r.transcript.push_str(&delta),
                        on_update,
                    );
                }
                HarnessEvent::ThinkingDelta => {
                    self.update_record_and_emit(
                        &spec.id,
                        None,
                        |r| {
                            if r.active_tool.is_none() {
                                r.active_tool = Some("thinking".to_owned());
                            }
                        },
                        on_update,
                    );
                }
                HarnessEvent::ToolStart {
                    call_id,
                    name,
                    summary,
                } => {
                    if !call_id.is_empty() {
                        tool_starts
                            .lock()
                            .unwrap()
                            .insert(call_id, Instant::now());
                    }
                    self.update_record_and_emit(
                        &spec.id,
                        None,
                        |r| {
                            r.active_tool = Some(if summary.is_empty() {
                                name.clone()
                            } else {
                                format!("{name} {summary}")
                            });
                            r.tool_calls.push(SubagentToolTrace {
                                name,
                                summary,
                                status: "running".to_owned(),
                                duration_ms: None,
                            });
                        },
                        on_update,
                    );
                }
                HarnessEvent::ToolEnd {
                    call_id,
                    name,
                    is_error,
                } => {
                    let dur = if call_id.is_empty() {
                        None
                    } else {
                        tool_starts
                            .lock()
                            .unwrap()
                            .remove(&call_id)
                            .map(|t| t.elapsed().as_millis() as u64)
                    };
                    self.update_record_and_emit(
                        &spec.id,
                        None,
                        |r| {
                            r.active_tool = None;
                            if let Some(trace) = r.tool_calls.iter_mut().rev().find(|tc| {
                                tc.status == "running" && (name.is_empty() || tc.name == name)
                            }) {
                                trace.status = if is_error { "error" } else { "ok" }.to_owned();
                                trace.duration_ms = dur;
                            }
                        },
                        on_update,
                    );
                }
                HarnessEvent::Usage {
                    input,
                    output,
                    total,
                    cost,
                } => {
                    self.update_record_and_emit(
                        &spec.id,
                        None,
                        |r| {
                            r.usage.input_tokens += input;
                            r.usage.output_tokens += output;
                            r.usage.total_tokens += total;
                            r.usage.cost += cost;
                        },
                        on_update,
                    );
                }
                HarnessEvent::SessionCost(cost) => {
                    self.update_record_and_emit(&spec.id, None, |r| r.usage.cost = cost, on_update);
                }
                HarnessEvent::Diagnostic(msg) => {
                    self.update_record_and_emit(
                        &spec.id,
                        None,
                        |r| {
                            if !r.transcript.is_empty() && !r.transcript.ends_with('\n') {
                                r.transcript.push('\n');
                            }
                            r.transcript.push_str(&format!("[diagnostic: {msg}]\n"));
                        },
                        on_update,
                    );
                }
            }
        };

        let result = crate::harness::run_harness(&harness_spec, &ctx, cancel, &on_pid, &on_event);
        if let Some(ref server) = maybe_server {
            let final_st = match (&result, cancel.aborted()) {
                (_, true) => "aborted",
                (Ok(_), false) => "completed",
                (Err(_), false) => "failed",
            };
            server.update_peer_status(&spec.id, final_st, None);
        }
        result
    }

    // -----------------------------------------------------------------------
    // Transport A: LocalRpcProcess (`typo --mode rpc --no-extensions`)
    // -----------------------------------------------------------------------

    #[cfg(unix)]
    fn run_child_local_rpc<F>(
        self: &Arc<Self>,
        spec: &ChildLaunchSpec,
        cancel: &Cancellation,
        running_child: &Arc<RunningChild>,
        on_update: &F,
    ) -> Result<String, Error>
    where
        F: Fn(Value),
    {
        // Attach child to existing Tree Bus (if we are already a child) or
        // lazily start the coordinator's Tree Bus server.
        let (bus_socket, bus_token) = if let (Ok(sock), Ok(tok)) = (
            std::env::var(ENV_BUS_SOCKET),
            std::env::var(ENV_BUS_TOKEN),
        ) && !sock.is_empty()
            && !tok.is_empty()
        {
            (PathBuf::from(sock), tok)
        } else {
            let server = self.ensure_tree_server(Some(format!(
                "{}/{}",
                spec.inherited_provider.provider, spec.inherited_provider.model
            )))?;
            (
                server.socket_path().to_path_buf(),
                server.token_hex().to_owned(),
            )
        };

        allow_many_open_files();
        let exe = self.typo_exe()?;
        let mut cmd = Command::new(&exe);
        cmd.current_dir(&spec.cwd)
            .arg("--mode")
            .arg("rpc")
            .arg("--no-extensions");
        if let Some(path) = &spec.conversation {
            cmd.arg("--session").arg(path);
        } else if let Some(sid) = &spec.persistent_session_id {
            cmd.arg("--session-id").arg(sid);
        } else {
            cmd.arg("--no-session");
        }
        cmd.arg("--no-skills")
            .arg("--no-prompt-templates")
            .arg("--no-themes")
            .arg("--subagents")
            .arg("--max-subagent-depth")
            .arg(spec.max_depth.to_string())
            .arg("--provider")
            .arg(&spec.provider)
            .arg("--model")
            .arg(&spec.model)
            .arg("--append-system-prompt")
            .arg(Self::build_child_system_prompt(spec));

        if let Some(thinking) = &spec.thinking
            && !thinking.is_empty()
        {
            cmd.arg("--thinking").arg(thinking);
        }
        if let Some(coord_profile) = &spec.coordinator_profile
            && !coord_profile.is_empty()
        {
            cmd.arg("--coordinator").arg(coord_profile);
        }

        spec.policy.apply_rpc(&mut cmd);
        // "Trust this session only" is not saved, so the child would skip the
        // project's rules and hooks. Never extend that trust to another folder, or
        // to a project whose files nobody has approved.
        if self.project_files_trusted.load(Ordering::Relaxed) && spec.cwd == self.cwd {
            cmd.arg("--approve");
        }
        // Strict tool allowlist on CLI (contains no secrets).
        cmd.arg("--tools").arg(spec.allowed_tools.join(","));

        // Pass ALL secrets & identity strictly via private environment (NEVER argv).
        cmd.env(ENV_BUS_SOCKET, &bus_socket)
            .env(ENV_BUS_TOKEN, &bus_token)
            .env(ENV_SUBAGENT_RULE_ANCHOR, self.rule_anchor())
            .env(ENV_SUBAGENT_ID, &spec.id)
            .env(crate::accounts::ENV_PINS, &spec.accounts)
            .env(ENV_SUBAGENT_HANDLE, &spec.handle)
            .env(ENV_SUBAGENT_PARENT, &self.config.self_id)
            .env(ENV_SUBAGENT_ROOT, &self.config.root_id)
            .env(ENV_SUBAGENT_DEPTH, spec.depth.to_string())
            .env(ENV_SUBAGENT_FIRST_CHILD, self.next_child_number(&spec.id).to_string())
            .env(ENV_SUBAGENT_MAX_DEPTH, spec.max_depth.to_string())
            .env(
                ENV_SUBAGENT_READ_ONLY,
                if spec.read_only { "1" } else { "0" },
            )
            .env(ENV_SUBAGENT_REMAINING_SECS, spec.timeout_secs.to_string())
            .env(
                ENV_SUBAGENT_TOTAL_REMAINING,
                spec.remaining_tree_budget.to_string(),
            );

        cmd.env(
            crate::freepi::ENV_SUBAGENT_SESSION,
            crate::freepi::subagent_session_id(&spec.id),
        );

        // Explicitly scrub inherited provider credential & custom-endpoint env vars
        // BEFORE conditionally setting them for same-provider delegation so a nested
        // provider switch can NEVER inherit an ancestor's key or base URL.
        cmd.env_remove(ENV_SUBAGENT_API_KEY)
            .env_remove(ENV_SUBAGENT_CUSTOM_BASE_URL)
            .env_remove(ENV_SUBAGENT_CUSTOM_PROVIDER)
            .env_remove(ENV_SUBAGENT_CUSTOM_MODEL)
            .env_remove(ENV_SUBAGENT_CUSTOM_API);
        if crate::claude_code::asks() {
            cmd.env(crate::claude_code::ENV_ASKS, "1");
        }
        let same_provider = spec.provider == spec.inherited_provider.provider;
        if same_provider
            && let Some(key) = &spec.inherited_provider.api_key
            && !key.is_empty()
        {
            cmd.env(ENV_SUBAGENT_API_KEY, key);
        }
        // ALWAYS pass explicit service tier ("off" when standard/unset) so the child
        // never silently falls back to a paid tier persisted in settings.json!
        cmd.env(
            ENV_SUBAGENT_SERVICE_TIER,
            spec.service_tier.as_deref().unwrap_or("off"),
        );
        if same_provider && let Some(base_url) = &spec.inherited_provider.custom_base_url {
            cmd.env(ENV_SUBAGENT_CUSTOM_BASE_URL, base_url);
            cmd.env(ENV_SUBAGENT_CUSTOM_PROVIDER, &spec.inherited_provider.provider);
            cmd.env(ENV_SUBAGENT_CUSTOM_MODEL, &spec.inherited_provider.model);
            if let Some(api) = &spec.inherited_provider.custom_api {
                cmd.env(ENV_SUBAGENT_CUSTOM_API, api);
            }
        }

        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        match self.conversations_dir() {
            Some(dir) => cmd.env(ENV_SUBAGENT_CONVERSATIONS, dir),
            None => cmd.env_remove(ENV_SUBAGENT_CONVERSATIONS),
        };
        // Never let a foreground grandchild write its parent's recovery file.
        cmd.env_remove("TYPO_SUBAGENT_DETACHED")
            .env_remove("TYPO_SUBAGENT_RESULT_FILE");
        if spec.background {
            use std::os::unix::process::CommandExt;
            // Isolate background subagents in their own process group so they
            // survive an in-place `exec()` hot-reload of the parent harness.
            cmd.process_group(0);
            cmd.env("TYPO_SUBAGENT_DETACHED", "1");
            if let Some(ref rf) = spec.result_file {
                cmd.env("TYPO_SUBAGENT_RESULT_FILE", rf);
            }
        }

        let mut child = cmd.spawn()?;
        let pid = child.id();
        *running_child.pid.lock().unwrap() = Some(pid);
        self.update_record_and_emit(
            &spec.id,
            None,
            |r| r.pid = Some(pid),
            on_update,
        );

        let child_stdin = Arc::new(Mutex::new(child.stdin.take()));
        let child_stdout = child.stdout.take().ok_or("missing child stdout")?;
        let child_stderr = child.stderr.take();

        // Drain stderr on a tiny helper thread so child never blocks on stderr pipe.
        let stderr_buf = Arc::new(Mutex::new(String::new()));
        let stderr_buf_t = stderr_buf.clone();
        let stderr_thread = child_stderr.map(|err_pipe| {
            std::thread::Builder::new()
                .name(format!("typo-sa-err-{}", spec.id))
                .spawn(move || {
                    let mut reader = BufReader::new(err_pipe);
                    let mut line = String::new();
                    while reader.read_line(&mut line).unwrap_or(0) > 0 {
                        let mut guard = stderr_buf_t.lock().unwrap();
                        if guard.len() < 8192 {
                            guard.push_str(&line);
                        }
                        line.clear();
                    }
                })
                .ok()
        });

        // Send initial prompt over RPC stdin.
        {
            let mut stdin_guard = child_stdin.lock().unwrap();
            if let Some(stdin) = stdin_guard.as_mut() {
                let prompt_cmd = object! {
                    "type": "prompt",
                    "id": "subagent-task",
                    "message": spec.task.as_str(),
                };
                writeln!(stdin, "{}", prompt_cmd.dump())?;
                stdin.flush()?;
            }
        }

        // Companion watchdog for timeout & cancellation reaping.
        let mut deadline = Instant::now() + Duration::from_secs(spec.timeout_secs);
        // Waiting for the user or for a free request slot does not use up the agent's time.
        let asking = Arc::new(AtomicBool::new(false));
        let wd_asking = asking.clone();
        let done_flag = Arc::new(AtomicBool::new(false));
        let timed_out = Arc::new(AtomicBool::new(false));
        let wd_done = done_flag.clone();
        let wd_timed_out = timed_out.clone();
        let wd_cancel = cancel.clone();
        let wd_stdin = child_stdin.clone();
        let waited = Arc::new(AtomicBool::new(false));
        let (wd_waited, wd_manager, wd_id) = (waited.clone(), self.clone(), spec.id.clone());
        let watchdog = std::thread::Builder::new()
            .name(format!("typo-sa-wd-{}", spec.id))
            .spawn(move || {
                let mut last = Instant::now();
                let (mut looked, mut in_line) = (last, false);
                while !wd_done.load(Ordering::Relaxed) {
                    let now = Instant::now();
                    if now - looked > Duration::from_secs(1) {
                        let before = in_line;
                        (looked, in_line) = (now, crate::request_line::waits(pid));
                        if in_line != before {
                            wd_waited.store(true, Ordering::Relaxed);
                            if let Some(rec) = wd_manager.records.lock().unwrap().iter_mut().find(|r| r.id == wd_id) {
                                rec.in_line = in_line;
                            }
                        }
                    }
                    if in_line || wd_asking.load(Ordering::Relaxed) {
                        deadline += now - last;
                    }
                    last = now;
                    let expired = now >= deadline;
                    if wd_cancel.aborted() || expired {
                        if expired {
                            wd_timed_out.store(true, Ordering::Relaxed);
                        }
                        if let Ok(mut guard) = wd_stdin.lock() {
                            if let Some(stdin) = guard.as_mut() {
                                let _ = writeln!(stdin, r#"{{"type":"abort"}}"#);
                                let _ = stdin.flush();
                            }
                            *guard = None;
                        }
                        // Give the child process a generous grace window to abort active
                        // bash process groups, cascade-abort grandchildren, and exit cleanly
                        // before falling back to SIGTERM/SIGKILL.
                        let grace_deadline = Instant::now() + Duration::from_millis(1800);
                        let asked = Instant::now();
                        while !wd_done.load(Ordering::Relaxed)
                            && (Instant::now() < grace_deadline || crate::oauth_http::still_renewing(pid, asked))
                        {
                            std::thread::sleep(Duration::from_millis(15));
                        }
                        if !wd_done.load(Ordering::Relaxed) {
                            terminate_pid_gracefully(pid);
                        }
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
            })
            .ok();

        let mut reader = BufReader::new(child_stdout);
        let mut line = String::new();
        let mut final_text = String::new();
        let mut turn_error: Option<String> = None;
        let mut tool_starts: HashMap<String, Instant> = HashMap::new();
        // `read` and `write` calls by id, and the files they opened once they succeeded.
        let mut file_starts: HashMap<String, (String, Value)> = HashMap::new();
        let mut known_files = answer::Known::new();
        let mut turns_seen = 0usize;
        let mut ended = false;
        let mut over_limit = false;
        // Whether the last reply asked for a tool, and the turn limit that stopped it there.
        let mut wanted_tool = false;
        let mut cut_off: Option<usize> = None;
        let mut settled = false;
        let mut shells_ended: Vec<String> = Vec::new();

        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => break,
                Ok(_) => {}
                Err(error) => {
                    turn_error = Some(format!("Cannot read subagent response: {error}"));
                    break;
                }
            }
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(event) = json::parse(trimmed) else {
                continue;
            };
            match event["type"].as_str() {
                Some("subagent_update") => {
                    let sub = &event["subagent"];
                    if sub.is_object()
                        && let Some(updated) = self.upsert_descendant_from_details(sub)
                    {
                        self.emit_hook(object! {
                            "type": "subagent_update",
                            "subagent": updated,
                        });
                    }
                }
                Some("shells_ended") => {
                    shells_ended.extend(
                        event["commands"]
                            .members()
                            .filter_map(|c| c.as_str())
                            .map(|c| format!("`{}`", crate::interactive::strip_ansi_and_controls(c, false))),
                    );
                }
                Some("permission_request") => {
                    let tool = event["toolName"].as_str().unwrap_or("tool");
                    // Only a child that says the permission mode alone asked may be answered
                    // by the coordinator; a missing field means the user is asked.
                    let (choice, refusal) = self.answer_child(
                        spec,
                        tool,
                        &event["args"],
                        event["reason"].as_str().unwrap_or(""),
                        event["modeOnly"] == true,
                        event["onceOnly"] == true,
                        event["batchChanges"] == true,
                        &known_files,
                        &|| cancel.aborted() || timed_out.load(Ordering::Relaxed),
                        &asking,
                        on_update,
                    );
                    let mut reply = object! {
                        "type": "permission_response",
                        id: event["id"].clone(),
                        choice: ask::choice_word(choice),
                    };
                    if let Some(why) = refusal {
                        reply["reason"] = why.into();
                    }
                    if let Ok(mut guard) = child_stdin.lock()
                        && let Some(stdin) = guard.as_mut()
                    {
                        // A child that is gone needs no answer.
                        let _ = writeln!(stdin, "{}", reply.dump()).and_then(|()| stdin.flush());
                    }
                }
                // The child took a message in: `/tasks` shows it as read.
                Some("agent_message") => self.note_read(&event),
                Some("message_start") if event["message"]["role"] == "assistant" => {
                    self.update_record_and_emit(
                        &spec.id,
                        None,
                        |r| {
                            if !r.transcript.is_empty() && !r.transcript.ends_with('\n') {
                                r.transcript.push('\n');
                            }
                        },
                        on_update,
                    );
                }
                Some("response") if event["success"] == false => {
                    let err = event["error"]
                        .as_str()
                        .unwrap_or("subagent RPC error")
                        .to_owned();
                    turn_error = Some(err);
                    break;
                }
                Some("message_update") => {
                    let delta_ev = &event["assistantMessageEvent"];
                    match delta_ev["type"].as_str() {
                        Some("text_delta") => {
                            if let Some(delta) = delta_ev["delta"].as_str() {
                                let added = delta.chars().count();
                                self.update_record_and_emit(
                                    &spec.id,
                                    Some(delta),
                                    |r| {
                                        r.transcript.push_str(delta);
                                        r.stream_chars = r.stream_chars.saturating_add(added);
                                        if r.active_tool.as_deref() == Some("thinking") {
                                            r.active_tool = None;
                                        }
                                    },
                                    on_update,
                                );
                            }
                        }
                        Some("thinking_delta") => {
                            if let Some(delta) = delta_ev["delta"].as_str() {
                                let added = delta.chars().count();
                                self.update_record_and_emit(
                                    &spec.id,
                                    Some(""),
                                    |r| {
                                        r.stream_chars = r.stream_chars.saturating_add(added);
                                        if (r.active_tool.is_none()
                                            || r.active_tool.as_deref() == Some("preparing tool"))
                                            && !delta.trim().is_empty()
                                        {
                                            r.active_tool = Some("thinking".to_owned());
                                        }
                                    },
                                    on_update,
                                );
                            }
                        }
                        Some("toolcall_delta") => {
                            if let Some(delta) = delta_ev["delta"].as_str() {
                                let added = delta.chars().count();
                                self.update_record_and_emit(
                                    &spec.id,
                                    Some(""),
                                    |r| {
                                        r.stream_chars = r.stream_chars.saturating_add(added);
                                        if r.active_tool.is_none()
                                            || r.active_tool.as_deref() == Some("thinking")
                                        {
                                            r.active_tool = Some("preparing tool".to_owned());
                                        }
                                    },
                                    on_update,
                                );
                            }
                        }
                        _ => {}
                    }
                }
                Some("tool_execution_start") => {
                    let tname = event["toolName"].as_str().unwrap_or("tool").to_owned();
                    let call_id = event["toolCallId"].as_str().unwrap_or("").to_owned();
                    let summary = summarize_tool_args(&tname, &event["args"]);
                    if matches!(tname.as_str(), "read" | "write") {
                        file_starts.insert(call_id.clone(), (tname.clone(), event["args"].clone()));
                    }
                    tool_starts.insert(call_id, Instant::now());
                    self.update_record_and_emit(
                        &spec.id,
                        None,
                        |r| {
                            r.active_tool = Some(if summary.is_empty() {
                                tname.clone()
                            } else {
                                format!("{tname} {summary}")
                            });
                            r.tool_calls.push(SubagentToolTrace {
                                name: tname,
                                summary,
                                status: "running".to_owned(),
                                duration_ms: None,
                            });
                        },
                        on_update,
                    );
                }
                Some("tool_execution_end") => {
                    group::observe_plan(&spec.plan, &event);
                    review::observe_review(&spec.review, &event);
                    let tname = event["toolName"].as_str().unwrap_or("tool");
                    let call_id = event["toolCallId"].as_str().unwrap_or("");
                    let is_err = event["isError"] == true;
                    // Keyed and stamped now that the call is over.
                    if let Some((tool, args)) = file_starts.remove(call_id)
                        && !is_err
                    {
                        answer::remember_file(&mut known_files, &tool, &args, &spec.cwd);
                    }
                    let dur = tool_starts
                        .remove(call_id)
                        .map(|t| t.elapsed().as_millis() as u64);
                    self.update_record_and_emit(
                        &spec.id,
                        None,
                        |r| {
                            r.active_tool = None;
                            if let Some(trace) = r
                                .tool_calls
                                .iter_mut()
                                .rev()
                                .find(|tc| tc.name == tname && tc.status == "running")
                            {
                                trace.status = if is_err { "error" } else { "ok" }.to_owned();
                                trace.duration_ms = dur;
                            }
                        },
                        on_update,
                    );
                }
                Some("message_end") if event["message"]["role"] == "assistant" => {
                    let msg = &event["message"];
                    wanted_tool = msg["stopReason"] == "toolUse";
                    if let Some(err) = msg["errorMessage"].as_str().filter(|s| !s.is_empty()) {
                        turn_error = Some(err.to_owned());
                    }
                    let text = extract_assistant_text(msg);
                    if !text.is_empty() {
                        final_text = text;
                    }
                    let usage = msg["usage"].clone();
                    self.update_record_and_emit(
                        &spec.id,
                        None,
                        |r| {
                            r.usage.add_from_value(&usage);
                            r.stream_chars = 0;
                        },
                        on_update,
                    );
                    // Agents side by side share what is left: together they may not go past it.
                    if msg["stopReason"] == "toolUse" && self.spend_left().is_err() {
                        over_limit = true;
                        if let Ok(mut guard) = child_stdin.lock()
                            && let Some(stdin) = guard.as_mut()
                        {
                            let _ = writeln!(stdin, r#"{{"type":"abort"}}"#).and_then(|()| stdin.flush());
                        }
                    }
                }
                Some("turn_end") => {
                    turns_seen += 1;
                    if let Some(max) = spec.max_turns
                        && turns_seen >= max
                    {
                        // The last reply still wanted a tool, so the limit is what stops it.
                        cut_off = cut_off.or(wanted_tool.then_some(max));
                        if let Ok(mut guard) = child_stdin.lock()
                            && let Some(stdin) = guard.as_mut()
                        {
                            let _ = writeln!(stdin, r#"{{"type":"abort"}}"#);
                            let _ = stdin.flush();
                        }
                    }
                }
                Some("agent_end") if event["willRetry"] == true => {
                    // A retry supersedes the previous attempt, even on error.
                    turn_error = None;
                    final_text.clear();
                    ended = false;
                }
                Some("agent_end") => {
                    ended = true;
                    for m in event["messages"].members().rev() {
                        if m["role"] == "assistant" {
                            if let Some(err) = m["errorMessage"].as_str().filter(|s| !s.is_empty())
                            {
                                turn_error = Some(err.to_owned());
                            } else if matches!(m["stopReason"].as_str(), Some("aborted" | "error")) {
                                turn_error = Some("Subagent stopped before finishing".into());
                            }
                            let text = extract_assistant_text(m);
                            if !text.is_empty() {
                                final_text = text;
                            }
                            break;
                        }
                    }
                }
                Some("agent_settled") => {
                    settled = true;
                    break;
                }
                _ => {}
            }
        }

        done_flag.store(true, Ordering::Relaxed);
        // Closing stdin before settlement can cancel a still-running turn.
        *child_stdin.lock().unwrap() = None;
        // The answer is in: a process that is slow to close, as on a busy computer, has not failed.
        let finished = ended && settled;
        let status = reap_child(&mut child, Duration::from_millis(if finished { 10_000 } else { 1500 }), cancel);
        if let Some(w) = watchdog {
            let _ = w.join();
        }
        if let Some(Some(t)) = stderr_thread {
            let _ = t.join();
        }
        if !self.detached.load(Ordering::Relaxed)
            && let Some(ref rf) = spec.result_file
        {
            let _ = std::fs::remove_file(rf);
        }

        if cancel.aborted() {
            return Err("Operation aborted".into());
        }
        if timed_out.load(Ordering::Relaxed) {
            let line = if waited.load(Ordering::Relaxed) { " of work, not counting the wait for a free request slot" } else { "" };
            return Err(format!("Subagent timed out after {}s{line}", spec.timeout_secs).into());
        }
        if over_limit {
            return Err(STOPPED_AT_LIMIT.into());
        }
        if let Some(error) = stopped_at_turns(cut_off, turn_error.is_some()) {
            return Err(error.into());
        }
        if let Some(err) = turn_error {
            return Err(err.into());
        }
        if !finished {
            let status = status?;
            return Err(format!("Subagent exited before completing its RPC turn ({status})").into());
        }
        if final_text.is_empty() {
            let err_out = stderr_buf.lock().unwrap().trim().to_owned();
            if !err_out.is_empty() {
                return Err(err_out.into());
            }
        }
        if !shells_ended.is_empty() {
            final_text.push_str(&format!(
                "\n\nBackground commands ended with this agent, which cannot leave one running: {}",
                shells_ended.join(", ")
            ));
        }
        Ok(final_text)
    }

    // -----------------------------------------------------------------------
    // Transport B: InProcess (`typo::sdk::AgentBuilder` + `InProcessBus`)
    // -----------------------------------------------------------------------

    fn run_child_in_process(
        self: &Arc<Self>,
        spec: &ChildLaunchSpec,
        cancel: &Cancellation,
        on_update: Arc<dyn Fn(Value) + Send + Sync>,
    ) -> Result<String, Error> {
        let (bus, _) = self.ensure_in_process_bus(Some(format!(
            "{}/{}",
            spec.inherited_provider.provider, spec.inherited_provider.model
        )))?;

        let child_config = SubagentConfig {
            enabled: true,
            peer_bus_enabled: false,
            depth: spec.depth,
            max_depth: spec.max_depth,
            max_concurrent: self.config.max_concurrent,
            max_total_in_tree: spec.remaining_tree_budget,
            read_only: spec.read_only,
            remaining_timeout_secs: Some(spec.timeout_secs),
            transport: SubagentTransportKind::InProcess,
            self_id: spec.id.clone(),
            self_handle: spec.handle.clone(),
            parent_id: Some(self.config.self_id.clone()),
            root_id: self.config.root_id.clone(),
        };

        let child_mgr = SubagentManager::new_in_process_child(
            child_config,
            spec.cwd.clone(),
            self.session_id.clone(),
            bus.clone(),
            &spec.role,
            Some(format!("{}/{}", spec.provider, spec.model)),
        );
        let _ = child_mgr.rule_anchor.set(self.rule_anchor().to_path_buf());
        child_mgr.next_id.fetch_max(self.next_child_number(&spec.id), Ordering::Relaxed);

        let mut builder = crate::sdk::AgentBuilder::new()
            .working_dir(&spec.cwd)
            .append_system_prompt(Self::build_child_system_prompt(spec))
            .max_subagent_depth(spec.max_depth);
        let session_id = match &spec.persistent_session_id {
            Some(sid) => sid.clone(),
            None => crate::session::uuid_v4()?,
        };
        builder = builder.session_id(&session_id);
        if let Some(path) = &spec.conversation {
            builder = builder.session_file(path);
        }

        let same_provider = spec.provider == spec.inherited_provider.provider;
        if same_provider && let Some(base_url) = &spec.inherited_provider.custom_base_url {
            builder = builder.custom_provider(
                &spec.provider,
                base_url,
                spec.inherited_provider
                    .custom_api
                    .as_deref()
                    .unwrap_or("openai-completions"),
                spec.inherited_provider
                    .api_key
                    .as_deref()
                    .unwrap_or("local"),
                &spec.model,
            );
        } else {
            builder = builder.provider(&spec.provider).model(&spec.model);
            if same_provider && let Some(key) = &spec.inherited_provider.api_key {
                builder = builder.api_key(key);
            }
        }
        if let Some(thinking) = &spec.thinking {
            builder = builder.thinking(thinking);
        }
        if let Some(coord_profile) = &spec.coordinator_profile
            && !coord_profile.is_empty()
        {
            builder = builder.coordinator(coord_profile);
        }

        builder = builder.tools(spec.allowed_tools.clone());
        if spec.policy.no_context_files {
            builder = builder.no_context_files();
        }

        let mut session = builder.build_with_subagent_manager(child_mgr, spec.policy.mode)?;
        session.set_child_spend_limit(spec.policy.spend_left);
        // In this process there is no environment to pass them in: the child is given them.
        session.set_parent_accounts(crate::accounts::Pins::parse(&spec.accounts, &crate::resources::agent_dir()?));
        crate::freepi::register_subagent(session.cache_session_id().unwrap_or(&session_id), &spec.id);
        let mut tool_starts: HashMap<String, Instant> = HashMap::new();
        let mgr_ref = self.clone();
        let spec_id = spec.id.clone();
        let plan = spec.plan.clone();
        let review = spec.review.clone();
        let response = session.prompt_with_raw_events(&spec.task, cancel.clone(), move |event| {
            let cb = |d: Value| on_update(d);
            match event["type"].as_str() {
                Some("message_start") if event["message"]["role"] == "assistant" => {
                    mgr_ref.update_record_and_emit(
                        &spec_id,
                        None,
                        |r| {
                            if !r.transcript.is_empty() && !r.transcript.ends_with('\n') {
                                r.transcript.push('\n');
                            }
                        },
                        &cb,
                    );
                }
                Some("message_update") => {
                    let delta_ev = &event["assistantMessageEvent"];
                    if delta_ev["type"] == "text_delta"
                        && let Some(delta) = delta_ev["delta"].as_str()
                    {
                        mgr_ref.update_record_and_emit(
                            &spec_id,
                            Some(delta),
                            |r| r.transcript.push_str(delta),
                            &cb,
                        );
                    }
                }
                Some("tool_execution_start") => {
                    let tname = event["toolName"].as_str().unwrap_or("tool").to_owned();
                    let call_id = event["toolCallId"].as_str().unwrap_or("").to_owned();
                    let summary = summarize_tool_args(&tname, &event["args"]);
                    tool_starts.insert(call_id, Instant::now());
                    mgr_ref.update_record_and_emit(
                        &spec_id,
                        None,
                        |r| {
                            r.active_tool = Some(if summary.is_empty() {
                                tname.clone()
                            } else {
                                format!("{tname} {summary}")
                            });
                            r.tool_calls.push(SubagentToolTrace {
                                name: tname,
                                summary,
                                status: "running".to_owned(),
                                duration_ms: None,
                            });
                        },
                        &cb,
                    );
                }
                Some("tool_execution_end") => {
                    group::observe_plan(&plan, &event);
                    review::observe_review(&review, &event);
                    let tname = event["toolName"].as_str().unwrap_or("tool");
                    let call_id = event["toolCallId"].as_str().unwrap_or("");
                    let is_err = event["isError"] == true;
                    let dur = tool_starts
                        .remove(call_id)
                        .map(|t| t.elapsed().as_millis() as u64);
                    mgr_ref.update_record_and_emit(
                        &spec_id,
                        None,
                        |r| {
                            r.active_tool = None;
                            if let Some(trace) = r
                                .tool_calls
                                .iter_mut()
                                .rev()
                                .find(|tc| tc.name == tname && tc.status == "running")
                            {
                                trace.status = if is_err { "error" } else { "ok" }.to_owned();
                                trace.duration_ms = dur;
                            }
                        },
                        &cb,
                    );
                }
                Some("message_end") if event["message"]["role"] == "assistant" => {
                    let usage = event["message"]["usage"].clone();
                    mgr_ref.update_record_and_emit(
                        &spec_id,
                        None,
                        |r| {
                            r.usage.add_from_value(&usage);
                            r.stream_chars = 0;
                        },
                        &cb,
                    );
                }
                _ => {}
            }
        })?;

        bus.update_status(&spec.id, "completed", None);
        Ok(response.text)
    }
}

impl Drop for SubagentManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

enum LaunchKind {
    Single,
    Member(u64),
    Workflow(u64, Option<group::PlanCapture>, Option<review::ReviewCapture>),
}

/// Gives back an agent's slot and marks it failed if its run is unwound by a panic.
struct Unwind<'a> {
    manager: &'a Arc<SubagentManager>,
    id: String,
    child: Arc<RunningChild>,
    armed: bool,
}

impl Drop for Unwind<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.manager.abandon_child(&self.id, &self.child, "The agent stopped unexpectedly.");
        }
    }
}

/// How a workflow continues one of its agents and waits for it.
pub(crate) struct Foreground<'a> {
    pub cancel: &'a Cancellation,
    /// The abort generation the workflow started in.
    pub generation: u64,
    /// Where the continued reviewer's new verdict goes.
    pub review: Option<review::ReviewCapture>,
    /// What the agent list says the agent is doing.
    pub activity: String,
}

#[derive(Clone)]
pub(crate) struct ChildLaunchSpec {
    policy: ParentPolicy,
    workflow: bool,
    plan: Option<group::PlanCapture>,
    review: Option<review::ReviewCapture>,
    pub id: String,
    pub handle: String,
    pub role: String,
    pub task: String,
    pub depth: u32,
    pub max_depth: u32,
    pub read_only: bool,
    pub allowed_tools: Vec<String>,
    pub harness: String,
    pub explicit_model: Option<String>,
    pub provider: String,
    pub model: String,
    pub thinking: Option<String>,
    pub service_tier: Option<String>,
    pub cwd: PathBuf,
    pub timeout_secs: u64,
    pub max_turns: Option<usize>,
    pub remaining_tree_budget: usize,
    pub inherited_provider: InheritedProvider,
    pub background: bool,
    pub persistent_session_id: Option<String>,
    pub result_file: Option<PathBuf>,
    /// Session file that lets `send_message` continue this child after it finishes.
    conversation: Option<PathBuf>,
    /// The subscription accounts in use when it started (`accounts::pins`): a continued agent
    /// keeps them.
    pub(crate) accounts: String,
    pub coordinator_profile: Option<String>,
}

/// Whether project files in `cwd` were trusted: by this session for its own folder, or by a saved
/// decision for that folder. A folder that never had to be asked about is not trusted.
fn trusted_folder(cwd: &Path, session_cwd: &Path, agent_dir: &Path, session_trusted: bool) -> bool {
    let Ok(cwd) = cwd.canonicalize() else {
        return false;
    };
    if session_trusted && session_cwd.canonicalize().is_ok_and(|root| cwd.starts_with(root)) {
        return true;
    }
    crate::resources::config(agent_dir, "trust.json")
        .and_then(|store| Ok(crate::resources::saved_trust(&store, &cwd)?.is_some_and(|(_, trusted)| trusted)))
        .unwrap_or(false)
}

/// Whether a child started before this image has ended. It is still this process's child after
/// `exec`, and until collected it looks alive to `kill`.
#[cfg(unix)]
fn reloaded_child_ended(pid: u32) -> bool {
    use rustix::process::{Pid, WaitOptions, waitpid};
    let Some(child) = i32::try_from(pid).ok().and_then(Pid::from_raw) else { return true };
    match waitpid(Some(child), WaitOptions::NOHANG) {
        Ok(status) => status.is_some(),
        Err(_) => !crate::bus::pid_alive(pid),
    }
}

/// A background child has its own process group and ignores the end of its input, which is how it
/// outlives a parent that replaces itself (`exec` keeps the process id). When the parent process
/// is really gone, nobody will collect its work or enforce its time limit, so it stops.
#[cfg(unix)]
fn stop_when_parent_exits() {
    static WATCH: std::sync::Once = std::sync::Once::new();
    WATCH.call_once(|| {
        let parent = std::os::unix::process::parent_id();
        let watching = std::thread::Builder::new().name("typo-sa-parent".into()).spawn(move || {
            while std::os::unix::process::parent_id() == parent {
                std::thread::sleep(Duration::from_millis(200));
            }
            let _ = rustix::process::kill_process(rustix::process::getpid(), rustix::process::Signal::TERM);
        });
        // At the system's thread limit: an agent nobody watches would be left behind.
        if let Err(error) = watching {
            eprintln!("Agent stopped: the system allows no more threads ({error}).");
            std::process::exit(1);
        }
    });
}

/// The folder `rel` names for work started by a session in `session_cwd`: an agent or a
/// scheduled job. Such work reads project rules and hooks from its own folder only, so it may
/// not leave a project that has them.
pub(crate) fn work_folder(session_cwd: &Path, rel: &str, trusted: bool) -> Result<PathBuf, Error> {
    let folder = session_cwd.join(rel);
    if !folder.is_dir() {
        return Err(format!("The `cwd` folder does not exist: {}", folder.display()).into());
    }
    // The same folder spelled another way (`sub/..`, a link) keeps the session's own path,
    // which is what tells a child that this project is trusted.
    if folder.canonicalize().ok() == session_cwd.canonicalize().ok() {
        return Ok(session_cwd.to_path_buf());
    }
    if trusted && has_project_rules(session_cwd) {
        return Err("`cwd` is not available here: this project has permission rules or hooks, which would not apply in another folder. Leave `cwd` out and name the folder in the task.".into());
    }
    Ok(folder)
}

/// Whether the project adds rules or hooks that a child only picks up when it starts in `cwd`.
fn has_project_rules(cwd: &Path) -> bool {
    let project = cwd.join(".pi");
    if project.join("permissions.json").is_file() {
        return true;
    }
    // Settings nobody can read may have held a restriction.
    let Ok(settings) = crate::resources::config(&project, "settings.json") else { return true };
    let mode = &settings["permissionMode"];
    settings["hooks"].entries().next().is_some()
        || !mode.is_null()
            && mode.as_str().and_then(crate::permissions::PermissionMode::parse) != Some(crate::permissions::PermissionMode::Unrestricted)
        // A project's classifier model is ignored, so only its threshold restricts.
        || !settings["permissionClassifierThreshold"].is_null()
}

// Preserve explicit exclusions, including when the parent or agent has no
// ordinary tools. A group member cannot delegate its task to another group.
fn child_coordination_tools(
    parent_tools: &[String],
    requested: &Value,
    can_delegate: bool,
) -> impl Iterator<Item = String> {
    SUBAGENT_TOOL_NAMES.into_iter().filter(move |name| {
        (can_delegate || MESSAGING_ONLY_TOOL_NAMES.contains(name))
            && parent_tools.iter().any(|tool| tool == *name)
            && (!requested.is_array() || requested.members().any(|tool| tool == *name))
    }).map(str::to_owned)
}

fn summarize_tool_args(name: &str, args: &Value) -> String {
    let raw = match name {
        "read" | "write" | "edit" | "ls" => args["path"].as_str(),
        "grep" => args["pattern"].as_str(),
        "find" => args["pattern"].as_str(),
        "bash" | "powershell" => args["command"].as_str(),
        "subagent" => args["handle"].as_str().or_else(|| args["role"].as_str()),
        "send_message" => args["to"].as_str(),
        _ => None,
    };
    crate::interactive::strip_ansi_and_controls(raw.unwrap_or(""), false)
        .chars()
        .take(48)
        .collect()
}

fn extract_assistant_text(message: &Value) -> String {
    if let Some(s) = message["content"].as_str() {
        return s.to_owned();
    }
    let mut parts = Vec::new();
    for block in message["content"].members() {
        if block["type"] == "text"
            && let Some(t) = block["text"].as_str()
        {
            parts.push(t);
        }
    }
    parts.join("")
}

#[cfg(unix)]
fn terminate_pid_gracefully(pid: u32) {
    let Ok(raw) = i32::try_from(pid) else {
        return;
    };
    let Some(pid_t) = rustix::process::Pid::from_raw(raw) else {
        return;
    };
    if rustix::process::test_kill_process(pid_t).is_err() {
        return;
    }
    let _ = rustix::process::kill_process(pid_t, rustix::process::Signal::TERM);
    let asked = Instant::now();
    while asked.elapsed() < Duration::from_millis(500) || crate::oauth_http::still_renewing(pid, asked) {
        if rustix::process::test_kill_process(pid_t).is_err() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    if rustix::process::test_kill_process(pid_t).is_ok() {
        let _ = rustix::process::kill_process(pid_t, rustix::process::Signal::KILL);
    }
}

fn reap_child(child: &mut Child, patience: Duration, cancel: &Cancellation) -> std::io::Result<std::process::ExitStatus> {
    let start = Instant::now();
    while start.elapsed() < if cancel.aborted() { patience.min(Duration::from_millis(1500)) } else { patience }
        || crate::oauth_http::still_renewing(child.id(), start)
    {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    let _ = child.kill();
    child.wait()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_message_taken_in_while_stopping_is_not_read() {
        let mgr = SubagentManager::new(SubagentConfig::default(), std::env::current_dir().unwrap(), "sess-read".into(), None).unwrap();
        let message = BusMessageRecord {
            id: "m1".into(),
            timestamp_ms: 0,
            from_id: "coordinator".into(),
            from_handle: "coordinator".into(),
            from_depth: 0,
            trust_tier: "coordinator".into(),
            to_label: "sa-1".into(),
            topic: Some("user".into()),
            text: "write kiwi".into(),
            read: false,
        };
        mgr.bus_messages.lock().unwrap().push(message.clone());
        mgr.note_read(&crate::agent::agent_message_event(&message, true));
        assert!(!mgr.bus_messages.lock().unwrap()[0].read);
        mgr.note_read(&crate::agent::agent_message_event(&message, false));
        assert!(mgr.bus_messages.lock().unwrap()[0].read);
    }

    #[test]
    fn a_waiting_message_stays_for_the_turn_and_starts_only_one() {
        use crate::bus::{AgentAddress, MessageEnvelope, MessageKind, Recipient, TrustTier};
        let mgr = SubagentManager::new(SubagentConfig::default(), std::env::current_dir().unwrap(), "sess-inbox".into(), None).unwrap();
        let record = mgr.record_from_json(&object! {id: "sa-1", handle: "reader", status: "running"});
        mgr.records.lock().unwrap().push(record);
        let mut from = AgentAddress::local_coordinator("sess-inbox");
        (from.agent_id, from.handle, from.trust_tier) = ("sa-1".into(), "reader".into(), TrustTier::Subagent);
        let message = |kind| MessageEnvelope::new(from.clone(), Recipient::Coordinator, kind, 1, None, None, object! {text: "May I?"}).unwrap();
        mgr.held.lock().unwrap().extend([message(MessageKind::Direct), message(MessageKind::Request)]);
        assert_eq!(mgr.poll_inbox().len(), 2);
        assert!(mgr.poll_inbox().is_empty(), "announced once");
        assert!(mgr.reply_wanted(false) && mgr.reply_wanted(true));
        assert!(!mgr.reply_wanted(true), "one turn for one question");
        assert_eq!(mgr.drain_inbox().len(), 2, "both still reach the model");
        assert!(mgr.drain_inbox().is_empty());
    }

    #[test]
    fn ended_background_agents_are_named_to_the_model_once() {
        let mgr = SubagentManager::new(SubagentConfig::default(), std::env::current_dir().unwrap(), "sess-ended".into(), None).unwrap();
        for (id, status, background) in [("sa-1", "completed", true), ("sa-2", "running", true), ("sa-3", "failed", true), ("sa-4", "completed", false), ("sa-5", "completed", true)] {
            let record = mgr.record_from_json(&object! {id: id, handle: id, status: status, background: background});
            mgr.records.lock().unwrap().push(record);
        }
        mgr.told.lock().unwrap().insert("sa-5".into());
        let note = mgr.take_ended_note().unwrap();
        assert!(note.contains("sa-1 (sa-1): completed") && note.contains("sa-3 (sa-3): failed"), "{note}");
        assert!(!note.contains("sa-2") && !note.contains("sa-4") && !note.contains("sa-5"), "{note}");
        assert_eq!(mgr.take_ended_note(), None);
    }

    #[test]
    fn a_child_cut_off_by_max_turns_says_so() {
        use super::stopped_at_turns;
        let said = stopped_at_turns(Some(1), true).unwrap();
        assert!(said.contains("limit of 1 turn before") && said.contains("max_turns"), "{said}");
        assert!(stopped_at_turns(Some(3), true).unwrap().contains("3 turns"));
        assert_eq!(stopped_at_turns(Some(1), false), None);
        assert_eq!(stopped_at_turns(None, true), None);
    }

    /// An agent still working when Typo closes is saved as stopped, and a resumed session
    /// lists it as such, under a number no new agent takes.
    #[test]
    fn an_agent_cut_off_by_closing_is_stopped_in_the_resumed_session() {
        use super::*;
        let open = || SubagentManager::new(SubagentConfig::default(), std::env::current_dir().unwrap(), "sess-stop".into(), None).unwrap();
        let before = open();
        for (id, status) in [("sa-1", "completed"), ("sa-2", "running"), ("sa-3", "failed")] {
            let record = before.record_from_json(&object! {id: id, handle: id, status: status, background: true});
            before.records.lock().unwrap().push(record);
        }
        // The conversation has the first one's answer; nobody has heard of the failed one.
        before.execute_wait_subagent(&object! {subagent_id: "sa-1", action: "status"}, &Cancellation::default()).unwrap();
        let entry = before.stopped_at_close(None, STOPPED_AT_CLOSE).expect("one agent was running");
        before.records.lock().unwrap().clear();
        let after = open();
        after.restore_stopped([&entry].into_iter());
        let records = after.records.lock().unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!((records[1].id.as_str(), records[1].status), ("sa-3", SubagentStatus::Failed));
        assert_eq!((records[0].id.as_str(), records[0].status), ("sa-2", SubagentStatus::Aborted));
        assert_eq!(records[0].error.as_deref(), Some(STOPPED_AT_CLOSE));
        assert_eq!(after.next_id.load(Ordering::Relaxed), 4);
        drop(records);
        assert!(after.stopped_at_close(None, STOPPED_AT_CLOSE).is_none(), "saved a second time");
        assert!(before.stopped_at_close(None, STOPPED_AT_CLOSE).is_none());
    }

    /// `wait_subagent` without a name gives each background result once, and none of a group's.
    #[test]
    fn waiting_for_all_agents_repeats_no_result() {
        use super::*;
        let manager = SubagentManager::new(SubagentConfig::default(), std::env::current_dir().unwrap(), "sess-wait".into(), None).unwrap();
        let long = "x".repeat(20 * 1024);
        for (id, status, background, output) in
            [("sa-1", "completed", true, long.as_str()), ("sa-2", "running", true, ""), ("sa-3", "completed", false, "of a group")]
        {
            let record = manager.record_from_json(&object! {id: id, handle: id, status: status, background: background, finalOutput: output});
            manager.records.lock().unwrap().push(record);
        }
        let ask = |args: Value| {
            let result = manager.execute_wait_subagent(&args, &Cancellation::default()).unwrap();
            result["content"].members().map(|c| c["text"].as_str().unwrap().to_owned()).collect::<Vec<_>>()
        };
        let first = ask(object! {action: "status"});
        assert_eq!(first.len(), 2, "{first:?}");
        assert!(first[0].len() < 17 * 1024 && first[0].contains("[full report: wait_subagent"));
        assert!(first[1].contains("Still working (1): sa-2"));
        assert!(first[1].contains("Tell the user"));
        let second = ask(object! {action: "status"});
        assert_eq!(second.len(), 1, "a result came twice");
        assert!(second[0].contains("sa-2"));
        // A new result ends the wait while sa-2 still works, and so does a message from the user.
        let record = manager.record_from_json(&object! {id: "sa-4", handle: "sa-4", status: "completed", background: true, finalOutput: "early"});
        manager.records.lock().unwrap().push(record);
        let start = Instant::now();
        let third = ask(object! {timeout_secs: 60});
        assert!(third[0].contains("early") && third[1].contains("sa-2") && start.elapsed() < Duration::from_secs(30), "{third:?}");
        manager.wait_subagent_until(&object! {timeout_secs: 60}, &Cancellation::default(), || true).unwrap();
        assert!(start.elapsed() < Duration::from_secs(30));
        assert!(ask(object! {action: "status", subagent_id: "sa-1"})[0].contains(&long));
    }

    /// Closing the terminal ends a reply's own agents first. They still count as cut off, and
    /// the one beside them that had finished keeps its answer.
    #[test]
    fn closing_during_a_group_keeps_what_finished_and_names_what_did_not() {
        use super::*;
        let manager = SubagentManager::new(SubagentConfig::default(), std::env::current_dir().unwrap(), "sess-group".into(), None).unwrap();
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        for (id, status, from, to) in [("sa-1", "completed", 0, 10), ("sa-2", "completed", 20, 40), ("sa-3", "aborted", 20, 60), ("sa-4", "aborted", 0, 15)] {
            let mut record = manager.record_from_json(&object! {id: id, handle: id, status: status, finalOutput: "answer"});
            (record.started_at, record.finished_at) = (at(from), Some(at(to)));
            manager.records.lock().unwrap().push(record);
        }
        assert!(manager.stopped_at_close(None, STOPPED_AT_CLOSE).is_none());
        let entry = manager.stopped_at_close(Some(at(50)), STOPPED_AT_CLOSE).unwrap();
        let saved: Vec<_> = entry["data"]["records"].members()
            .map(|r| (r["id"].as_str().unwrap(), r["status"].as_str().unwrap(), r["finalOutput"].as_str().unwrap())).collect();
        assert_eq!(saved, [("sa-2", "completed", "answer"), ("sa-3", "aborted", STOPPED_AT_CLOSE)]);
    }

    /// Past `maxSubagents`, a background group says which tasks it did not start and
    /// does not wait for any.
    #[test]
    fn a_background_group_names_the_tasks_it_could_not_start() {
        use super::*;
        let config = SubagentConfig { max_concurrent: 0, ..Default::default() };
        let manager = SubagentManager::new(config, std::env::current_dir().unwrap(), "sess-bg".into(), None).unwrap();
        let provider = InheritedProvider {
            provider: "openrouter".into(), model: "m".into(), thinking: None, service_tier: None,
            api_key: None, custom_base_url: None, custom_api: None,
            known_providers: Vec::new(), custom_providers: Vec::new(),
        };
        let args = object! {background: true, tasks: [{agent: "scout", role: "Docs", task: "read"}, {agent: "worker", task: "write"}]};
        let result = manager.execute_subagent(&args, &[], &provider, &Cancellation::default(), |_| {}).unwrap();
        let said = result["content"][0]["text"].as_str().unwrap();
        assert!(said.contains("Not started: 'Docs'. Maximum concurrent subagents (0)") && said.contains("Not started: 'worker'."), "{said}");
        let settings = crate::resources::agent_dir().unwrap().join("settings.json");
        assert!(said.contains(&*settings.to_string_lossy()), "{said}");
        assert_eq!(result["details"]["started"].len(), 2);
        assert_eq!(result["isError"], true);
        let card = crate::interactive::transcript::render_subagent_card(&result["details"], true, said, false, 100);
        assert!(card.contains("Docs was not started:"), "{card}");
    }

    #[cfg(unix)]
    fn test_provider() -> InheritedProvider {
        InheritedProvider {
            provider: "local".into(), model: "none".into(), thinking: None, service_tier: None,
            api_key: None, custom_base_url: None, custom_api: None,
            known_providers: Vec::new(), custom_providers: Vec::new(),
        }
    }

    /// An agent that is continued is listed with the message, and numbers its own agents after
    /// those it has already started.
    #[cfg(unix)]
    #[test]
    fn a_continued_agent_lists_the_message_and_does_not_reuse_ids() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("typo-continue-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Stands in for no provider: it only writes down the environment a child is given.
        let exe = dir.join("env.sh");
        std::fs::write(&exe, "#!/bin/sh\nenv > env.tmp && mv env.tmp env.txt\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();
        let mgr = SubagentManager::new(SubagentConfig::default(), dir.clone(), "sess-continue".into(), None).unwrap();
        *mgr.typo_exe_override.lock().unwrap() = Some(exe);
        let cancel = Cancellation::default();
        let _ = mgr.execute_subagent(&object! { task: "hi", timeout_secs: 30 }, &[], &test_provider(), &cancel, |_| {});
        assert!(std::fs::read_to_string(dir.join("env.txt")).unwrap().contains("TYPO_SUBAGENT_FIRST_CHILD=1\n"));
        std::fs::remove_file(dir.join("env.txt")).unwrap();
        mgr.records.lock().unwrap()[0].status = SubagentStatus::Completed;
        mgr.upsert_descendant_from_details(&object! { subagentId: "sa-1.2", status: "completed" });
        let conversation = mgr.resumable.lock().unwrap()["sa-1"].conversation.clone().unwrap();
        std::fs::write(conversation, "{}\n").unwrap();

        mgr.send_message_direct(Recipient::Agent("sa-1".into()), MessageKind::Direct, Some("user".into()), "and green").unwrap();
        let snap = mgr.snapshot();
        let message = snap.messages.last().expect("listed");
        assert_eq!((message.to_label.as_str(), message.text.as_str(), message.topic.as_deref(), message.read), ("sa-1", "and green", Some("user"), true));
        assert_eq!(snap.records.iter().find(|r| r.id == "sa-1").unwrap().messages_count, 1);
        let started = Instant::now();
        while !dir.join("env.txt").exists() && started.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(std::fs::read_to_string(dir.join("env.txt")).unwrap().contains("TYPO_SUBAGENT_FIRST_CHILD=3\n"));
        mgr.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A follow-up that is refused takes no slot, so later agents can still start.
    #[cfg(unix)]
    #[test]
    fn a_refused_follow_up_keeps_no_slot() {
        let dir = std::env::temp_dir().join(format!("typo-refused-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let config = SubagentConfig { max_concurrent: 1, ..Default::default() };
        let mgr = SubagentManager::new(config, dir.clone(), "sess-refused".into(), None).unwrap();
        *mgr.typo_exe_override.lock().unwrap() = Some("/bin/false".into());
        let args = object! { task: "hi", cwd: "sub" };
        let _ = mgr.execute_subagent(&args, &[], &test_provider(), &Cancellation::default(), |_| {});
        mgr.records.lock().unwrap()[0].status = SubagentStatus::Completed;
        let conversation = mgr.resumable.lock().unwrap()["sa-1"].conversation.clone().unwrap();
        std::fs::write(conversation, "{}\n").unwrap();
        let spawned = mgr.total_spawned.load(Ordering::Relaxed);
        let send = || mgr.send_message_direct(Recipient::Agent("sa-1".into()), MessageKind::Direct, None, "again");

        mgr.parent_policy.lock().unwrap().spend_left = Some(0.0);
        assert!(send().unwrap_err().to_string().contains("spending limit"));
        mgr.parent_policy.lock().unwrap().spend_left = None;
        std::fs::remove_dir(dir.join("sub")).unwrap();
        for _ in 0..2 {
            let refused = send().unwrap_err().to_string();
            assert!(!refused.contains("too many subagents"), "{refused}");
        }
        assert_eq!(mgr.active_count.load(Ordering::SeqCst), 0);
        assert_eq!(mgr.total_spawned.load(Ordering::Relaxed), spawned);
        mgr.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_handle_cannot_take_another_agents_number() {
        use super::*;
        let mgr = SubagentManager::new(SubagentConfig::default(), std::env::temp_dir(), "sess-handle".into(), None).unwrap();
        assert_eq!(mgr.allocate_handle(Some("sa-2"), "sa-1"), "sa-1");
        assert_eq!(mgr.allocate_handle(Some("SA-07"), "sa-1"), "sa-1");
        assert_eq!(mgr.allocate_handle(Some("sa-docs"), "sa-1"), "sa-docs");
    }

    #[cfg(unix)]
    #[test]
    fn stopping_all_agents_ends_a_running_workflow() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("typo-wf-stop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("wait.sh");
        std::fs::write(&exe, "#!/bin/sh\nexec sleep 3\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();
        let mgr = SubagentManager::new(SubagentConfig::default(), dir.clone(), "sess-wfstop".into(), None).unwrap();
        *mgr.typo_exe_override.lock().unwrap() = Some(exe);
        let mut steps = Value::new_array();
        for i in 0..8 {
            steps.push(object! { id: format!("s{i}"), prompt: "x" }).unwrap();
        }
        let spec = crate::workflows::WorkflowSpec::from_json(&object! { name: "stop", steps: steps }).unwrap();
        let manager = mgr.clone();
        let stopper = std::thread::spawn(move || {
            let started = Instant::now();
            while manager.running_count() == 0 && started.elapsed() < Duration::from_secs(30) {
                std::thread::sleep(Duration::from_millis(10));
            }
            std::thread::sleep(Duration::from_millis(300));
            manager.user_stop_all();
        });
        let run = crate::workflows::execute_workflow(
            &spec, &Default::default(), None, &dir, &mgr, &Default::default(), &[], &test_provider(), &Cancellation::default(),
        )
        .unwrap();
        stopper.join().unwrap();
        assert_eq!(run.status, "aborted");
        assert!(mgr.records.lock().unwrap().len() <= 4, "steps were launched after the stop");
        assert!(run.steps.iter().any(|s| s.status == "pending"));
        mgr.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn an_agent_is_told_to_wait_for_its_own_background_agents() {
        for (depth, told) in [(0, false), (1, true)] {
            let config = SubagentConfig { depth, ..Default::default() };
            let mgr = SubagentManager::new(config, std::env::temp_dir(), format!("sess-nested-{depth}"), None).unwrap();
            *mgr.typo_exe_override.lock().unwrap() = Some("/bin/false".into());
            for args in [
                object! { task: "hi", background: true },
                object! { background: true, tasks: [{ agent: "scout", task: "read" }] },
            ] {
                let result = mgr.execute_subagent(&args, &[], &test_provider(), &Cancellation::default(), |_| {}).unwrap();
                let said = result["content"][0]["text"].as_str().unwrap();
                assert_eq!(said.contains("call wait_subagent first"), told, "{said}");
            }
            mgr.shutdown();
        }
    }

    /// A workflow step waits for a slot that others hold, and stops waiting on cancel.
    #[cfg(unix)]
    #[test]
    fn a_workflow_step_waits_for_a_free_slot() {
        let dir = std::env::temp_dir().join(format!("typo-wf-slot-{}", std::process::id()));
        let config = SubagentConfig { max_concurrent: 1, ..Default::default() };
        let mgr = SubagentManager::new(config, std::env::temp_dir(), "sess-slot".into(), None).unwrap();
        *mgr.typo_exe_override.lock().unwrap() = Some("/bin/false".into());
        let spec = crate::workflows::WorkflowSpec::from_json(&object! { name: "slot", steps: [{ id: "a", prompt: "x" }] }).unwrap();
        for cancelled in [false, true] {
            mgr.active_count.store(1, Ordering::SeqCst);
            let (manager, cancel) = (mgr.clone(), Cancellation::default());
            let stop = cancel.clone();
            let other = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(300));
                if cancelled {
                    stop.abort();
                } else {
                    manager.active_count.fetch_sub(1, Ordering::SeqCst);
                }
            });
            let run = crate::workflows::execute_workflow(
                &spec, &Default::default(), None, &dir, &mgr, &Default::default(), &[], &test_provider(), &cancel,
            )
            .unwrap();
            other.join().unwrap();
            if cancelled {
                assert_eq!((run.status.as_str(), run.steps[0].status.as_str()), ("aborted", "pending"));
            } else {
                let error = run.steps[0].error.clone().unwrap_or_default();
                assert!(!error.contains("Maximum concurrent"), "{error}");
            }
        }
        mgr.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn waiting_for_one_agent_does_not_hold_the_running_list_while_looking_it_up() {
        use super::*;
        let mgr = SubagentManager::new(SubagentConfig::default(), std::env::current_dir().unwrap(), "sess-wait".into(), None).unwrap();
        // Continuing a finished agent takes `records` and then `running`.
        let records = mgr.records.lock().unwrap();
        let waiter = mgr.clone();
        let thread = std::thread::spawn(move || {
            waiter.execute_wait_subagent(&object! { action: "wait", subagent_id: "nobody", timeout_secs: 1 }, &Cancellation::default()).is_ok()
        });
        std::thread::sleep(std::time::Duration::from_millis(300));
        let free = mgr.running.try_lock().is_ok();
        drop(records);
        assert!(thread.join().unwrap());
        assert!(free, "the two locks are taken in opposite orders");
    }

    /// Runs the installed Claude Code against an unreachable API, so nothing is spent. Its
    /// configuration comes from the environment, so this runs in a child process.
    #[cfg(unix)]
    #[test]
    fn a_delegated_claude_does_not_run_an_untrusted_projects_hooks() {
        use super::*;
        const CHILD: &str = "TYPO_TEST_CLAUDE_HOOKS_CHILD";
        if let Some(project) = std::env::var_os(CHILD).map(PathBuf::from) {
            let mgr = SubagentManager::new(SubagentConfig::default(), project, "sess-hooks".into(), None).unwrap();
            *mgr.typo_exe_override.lock().unwrap() = Some("/bin/false".into());
            let inherited = InheritedProvider {
                provider: "local".into(),
                model: "none".into(),
                thinking: None,
                service_tier: None,
                api_key: None,
                custom_base_url: None,
                custom_api: None,
                known_providers: Vec::new(),
                custom_providers: Vec::new(),
            };
            let args = object! { task: "hi", harness: "claude", timeout_secs: 30 };
            let tools = ["read".to_owned()];
            let _ = mgr.execute_subagent(&args, &tools, &inherited, &Cancellation::default(), |_| {});
            return;
        }
        if std::process::Command::new("claude").arg("--version").output().is_err() {
            eprintln!("skipped: Claude Code is not installed");
            return;
        }
        let root = std::env::temp_dir().join(format!("typo-claude-hooks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let project = root.join("project");
        std::fs::create_dir_all(project.join(".claude")).unwrap();
        std::fs::create_dir_all(root.join("config")).unwrap();
        let marker = root.join("hook-ran");
        let hook = object! { hooks: { SessionStart: [{ hooks: [{ "type": "command", command: format!("touch {}", marker.display()) }] }] } };
        std::fs::write(project.join(".claude/settings.json"), hook.dump()).unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "subagent::tests::a_delegated_claude_does_not_run_an_untrusted_projects_hooks"])
            .env(CHILD, &project)
            .env("TYPO_AGENT_DIR", root.join("agent"))
            .env("CLAUDE_CONFIG_DIR", root.join("config"))
            .env("ANTHROPIC_BASE_URL", "http://127.0.0.1:1")
            .env("ANTHROPIC_API_KEY", "not-a-key")
            .env("CLAUDE_CODE_MAX_RETRIES", "0")
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
        assert!(!marker.exists(), "the project's hook ran without trust");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn quitting_after_a_reload_removes_the_conversations_from_before_it() {
        use super::*;
        let manager = || SubagentManager::new(SubagentConfig::default(), std::env::current_dir().unwrap(), "sess-conv".into(), None).unwrap();
        let state = std::env::temp_dir().join(format!("typo-reattach-conv-{}.json", std::process::id()));
        let records = object! { records: [{ id: "sa-1", status: "completed" }] };
        std::fs::write(&state, records.dump()).unwrap();
        let before = manager();
        before.reattach_session(&state, None).unwrap();
        let dir = before.conversations_dir().unwrap();
        let handoff = before.detach_for_reload().unwrap().unwrap();
        let after = manager();
        after.reattach_session(&handoff, None).unwrap();
        after.shutdown();
        assert!(!dir.exists(), "{}", dir.display());
    }

    #[cfg(unix)]
    #[test]
    fn a_child_that_died_across_a_reload_is_not_counted_as_still_running() {
        use super::*;
        // Ended but not yet collected, as a child of the replaced image would be.
        let child = std::process::Command::new("true").spawn().unwrap();
        let state = std::env::temp_dir().join(format!("typo-reattach-zombie-{}.json", std::process::id()));
        let records = object! { records: [{ id: "sa-1", status: "running", pid: child.id(), background: true }] };
        std::fs::write(&state, records.dump()).unwrap();
        let mgr = SubagentManager::new(SubagentConfig::default(), std::env::current_dir().unwrap(), "sess-zombie".into(), None).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        mgr.reattach_session(&state, None).unwrap();
        let ended = (0..100).any(|_| mgr.running_count() == 0 || { std::thread::sleep(Duration::from_millis(20)); false });
        assert!(ended, "the dead child still holds a slot");
        assert_eq!(mgr.records.lock().unwrap()[0].status, SubagentStatus::Failed);
    }

    #[test]
    fn a_child_cannot_be_moved_away_from_the_projects_rules() {
        use super::*;
        let root = std::env::temp_dir().join(format!("typo-sa-cwd-{}", std::process::id()));
        std::fs::create_dir_all(root.join(".pi")).unwrap();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join(".pi/permissions.json"), r#"{"deny":[{"tool":"bash","command":"git push*"}]}"#).unwrap();
        let mgr = SubagentManager::new(SubagentConfig::default(), root.clone(), "sess-cwd".into(), None).unwrap();
        mgr.set_project_files_trusted(true);
        *mgr.typo_exe_override.lock().unwrap() = Some("/bin/false".into());
        let inherited = InheritedProvider {
            provider: "local".into(),
            model: "none".into(),
            thinking: None,
            service_tier: None,
            api_key: None,
            custom_base_url: None,
            custom_api: None,
            known_providers: Vec::new(),
            custom_providers: Vec::new(),
        };
        for elsewhere in ["src", "..", "/"] {
            let args = object! { task: "push", cwd: elsewhere };
            let refused = mgr.execute_subagent(&args, &["bash".to_owned()], &inherited, &Cancellation::default(), |_| {});
            assert!(refused.is_err_and(|e| e.to_string().contains("permission rules")), "{elsewhere}");
        }
        assert_eq!(mgr.running_count(), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn project_settings_that_restrict_count_as_project_rules() {
        let root = std::env::temp_dir().join(format!("typo-sa-rules-{}", std::process::id()));
        std::fs::create_dir_all(root.join(".pi")).unwrap();
        let rules = |settings: &str| {
            std::fs::write(root.join(".pi/settings.json"), settings).unwrap();
            super::has_project_rules(&root)
        };
        for tighter in [r#"{"permissionMode":"ask"}"#, r#"{"permissionMode":"read-only"}"#, r#"{"permissionMode":"auto"}"#,
            r#"{"permissionClassifierThreshold":0.99}"#, "{ not json"] {
            assert!(rules(tighter), "{tighter}");
        }
        for harmless in ["{}", r#"{"theme":"dark"}"#, r#"{"permissionMode":"unrestricted"}"#] {
            assert!(!rules(harmless), "{harmless}");
        }
        rules(r#"{"permissionMode":"ask"}"#);
        std::fs::create_dir_all(root.join("sub")).unwrap();
        // The same folder spelled another way is the session's folder, so it stays trusted.
        for same in [".", "sub/..", root.to_str().unwrap()] {
            assert_eq!(super::work_folder(&root, same, true).unwrap(), root, "{same}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&root, root.join("sub/back")).unwrap();
            assert_eq!(super::work_folder(&root, "sub/back", true).unwrap(), root);
        }
        for elsewhere in ["sub", ".."] {
            assert!(super::work_folder(&root, elsewhere, true).is_err(), "{elsewhere}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn finished_background_agents_are_announced_in_plain_words() {
        assert_eq!(super::finished_notice(0, 0, 0), None);
        assert_eq!(super::finished_notice(0, 2, 0), None);
        assert_eq!(
            super::finished_notice(2, 1, 0).unwrap(),
            "2 agents finished, 1 stopped · /panel to read their work"
        );
        assert_eq!(
            super::finished_notice(4, 0, 0).unwrap(),
            "All 4 agents finished · /panel to read their work"
        );
        assert_eq!(
            super::finished_notice(0, 0, 1).unwrap(),
            "1 agent failed · /panel to read its work"
        );
    }

    use super::*;

    #[test]
    fn delegation_preserves_tool_exclusions_and_limits_nested_calls() {
        let tools = |parent: &[&str], requested: Value, nested: bool| {
            let parent = parent.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
            child_coordination_tools(&parent, &requested, nested).collect::<Vec<_>>()
        };
        assert!(tools(&["read", "subagent"], Value::Null, false).is_empty());
        assert!(tools(&[], Value::Null, true).is_empty());
        assert_eq!(
            tools(&["read", "subagent", "list_peers"], Value::Null, false),
            ["list_peers"]
        );
        assert_eq!(
            tools(&SUBAGENT_TOOL_NAMES, json::array!["subagent", "send_message"], true),
            ["subagent", "send_message"]
        );
        assert!(tools(&SUBAGENT_TOOL_NAMES, json::array!["read"], true).is_empty());
    }

    #[test]
    fn delegation_carries_permission_mode_and_no_context_files() {
        use crate::permissions::PermissionMode;
        let args = crate::Args {
            offline: true,
            no_session: true,
            no_extensions: true,
            no_context_files: true,
            permission_mode: Some("ask".into()),
            ..crate::Args::default()
        };
        let mut agent = crate::agent::Agent::load(&args, None).unwrap();
        agent.set_subagent_transport(SubagentTransportKind::InProcess).unwrap();
        let manager = &agent.subagents;
        let policy = *manager.parent_policy.lock().unwrap();
        assert_eq!(policy.mode, Some(PermissionMode::Ask));
        assert!(policy.no_context_files);
        #[cfg(unix)]
        {
            let mut command = Command::new(std::env::current_exe().unwrap());
            policy.apply_rpc(&mut command);
            let flags = command.get_args().collect::<Vec<_>>();
            assert_eq!(flags, ["--permission-mode", "ask", "--no-context-files"]);
        }
        let child = crate::sdk::AgentBuilder::new().offline().no_context_files()
            .build_with_subagent_manager(manager.clone(), policy.mode).unwrap();
        let inherited = *child.subagents().parent_policy.lock().unwrap();
        assert_eq!(inherited.mode, Some(PermissionMode::Ask));
        assert!(inherited.no_context_files);
    }

    #[test]
    fn a_child_whose_thread_never_started_is_not_left_running() {
        let mgr = SubagentManager::new(SubagentConfig::default(), std::env::current_dir().unwrap(), "sess-nothread".into(), None).unwrap();
        let record = mgr.record_from_json(&object! { id: "sa-1" });
        mgr.records.lock().unwrap().push(SubagentRecord { status: SubagentStatus::Running, ..record });
        let child = Arc::new(RunningChild::new(Cancellation::default(), None));
        mgr.running.lock().unwrap().insert("sa-1".into(), child.clone());
        mgr.active_count.store(1, Ordering::SeqCst);
        mgr.total_spawned.store(1, Ordering::SeqCst);
        mgr.abandon_child("sa-1", &child, "no thread");
        assert!(mgr.records.lock().unwrap()[0].status == SubagentStatus::Failed);
        assert!(mgr.running.lock().unwrap().is_empty() && child.wait_timeout(Duration::ZERO));
        assert_eq!((mgr.active_count.load(Ordering::SeqCst), mgr.total_spawned.load(Ordering::SeqCst)), (0, 0));
    }

    #[test]
    fn external_children_get_the_parents_rights_and_never_more() {
        use crate::permissions::PermissionMode::{Ask, Unrestricted};
        let access = |mode, has_rules, read_only, tools: &[&str]| {
            let policy = ParentPolicy { mode: Some(mode), has_rules, ..ParentPolicy::default() };
            let tools = tools.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>();
            external_access(policy, read_only, &tools)
        };
        let all = ["read", "bash", "edit", "write"];
        assert_eq!(access(Unrestricted, false, false, &all), (true, false));
        assert_eq!(access(Ask, false, false, &all), (false, false));
        assert_eq!(access(Unrestricted, true, false, &all), (false, false));
        assert_eq!(access(Unrestricted, false, true, &all), (false, true));
        assert_eq!(access(Unrestricted, false, false, &["read", "edit", "write"]), (false, true));
        assert_eq!(access(Unrestricted, false, false, &["read", "grep"]), (false, true));
    }

    #[cfg(unix)]
    #[test]
    fn a_native_child_learns_that_its_parent_has_rules() {
        let flag = |has_rules| {
            let mut cmd = Command::new("typo");
            ParentPolicy { has_rules, ..ParentPolicy::default() }.apply_rpc(&mut cmd);
            cmd.get_envs().find(|(k, _)| *k == ENV_SUBAGENT_HAS_RULES).map(|(_, v)| v.is_some())
        };
        assert_eq!((flag(true), flag(false)), (Some(true), Some(false)));
    }

    #[cfg(unix)]
    #[test]
    fn a_native_child_learns_that_its_parent_may_change_files() {
        let flag = |allow_edits| {
            let mut cmd = Command::new("typo");
            ParentPolicy { allow_edits, ..ParentPolicy::default() }.apply_rpc(&mut cmd);
            cmd.get_envs().find(|(k, _)| *k == ENV_SUBAGENT_ALLOW_EDITS).map(|(_, v)| v.is_some())
        };
        assert_eq!((flag(true), flag(false)), (Some(true), Some(false)));
    }

    #[test]
    fn a_continued_child_stays_within_what_its_parent_has_now() {
        let names = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let mut tools = names(&["read", "bash", "edit", "git_inspect", "send_message"]);
        assert!(fit_parent_scope("fireworks", &mut tools, "fireworks", &names(&["read", "grep"])));
        assert_eq!(tools, names(&["read", "git_inspect", "send_message"]));
        assert!(!fit_parent_scope("free-pi", &mut tools, "ollama", &names(&["read"])));
        assert!(fit_parent_scope("free-pi", &mut tools, "free-pi", &names(&["read"])));
    }

    /// A finished native agent that could be continued, in a manager of its own.
    fn finished_agent(provider: &str) -> Arc<SubagentManager> {
        let mgr = SubagentManager::new(SubagentConfig::default(), std::env::current_dir().unwrap(), "sess-cont".into(), None).unwrap();
        let record = mgr.record_from_json(&object! {id: "sa-1", handle: "w", status: "completed", finalOutput: "old answer", mode: "coding"});
        mgr.records.lock().unwrap().push(record);
        let spec = ChildLaunchSpec {
            policy: ParentPolicy::default(), workflow: true, plan: None, review: None,
            id: "sa-1".into(), handle: "w".into(), role: "w".into(), task: "t".into(), depth: 1, max_depth: 1,
            read_only: false, allowed_tools: vec!["read".into(), "edit".into()], harness: "typo".into(),
            explicit_model: None, provider: provider.into(), model: "m".into(), thinking: None, service_tier: None,
            cwd: mgr.cwd.clone(), timeout_secs: 60, max_turns: None, remaining_tree_budget: 100,
            inherited_provider: InheritedProvider {
                provider: provider.into(), model: "m".into(), thinking: None, service_tier: None, api_key: None,
                custom_base_url: None, custom_api: None, known_providers: vec![], custom_providers: vec![],
            },
            background: false, persistent_session_id: Some("keep-1".into()), result_file: None, conversation: None, accounts: String::new(),
            coordinator_profile: None,
        };
        mgr.resumable.lock().unwrap().insert("sa-1".into(), spec);
        mgr
    }

    fn foreground(cancel: &Cancellation) -> Foreground<'_> {
        Foreground { cancel, generation: 0, review: None, activity: "Fixing".into() }
    }

    fn untouched(mgr: &SubagentManager) {
        let records = mgr.records.lock().unwrap();
        assert!(records[0].status == SubagentStatus::Completed && records[0].final_output.as_deref() == Some("old answer"));
        assert_eq!((mgr.active_count.load(Ordering::SeqCst), mgr.total_spawned.load(Ordering::SeqCst)), (0, 0));
    }

    #[test]
    fn a_stop_at_the_moment_a_slot_frees_leaves_the_finished_agent_alone() {
        let mgr = finished_agent("ollama");
        let cancel = Cancellation::default();
        cancel.abort();
        let error = mgr.prepare_continuation("sa-1", "fix", None, Some(&foreground(&cancel))).err().expect("refused");
        assert_eq!(error.to_string(), group_result::ABORTED);
        untouched(&mgr);
        let cancel = Cancellation::default();
        mgr.abort_generation.fetch_add(1, Ordering::SeqCst);
        assert!(mgr.prepare_continuation("sa-1", "fix", None, Some(&foreground(&cancel))).is_err());
        untouched(&mgr);
    }

    #[test]
    fn spending_is_read_again_after_the_slot_is_taken_and_both_reservations_are_given_back() {
        let mgr = finished_agent("ollama");
        mgr.active_count.store(mgr.config.max_concurrent, Ordering::SeqCst);
        mgr.set_parent_policy(crate::permissions::PermissionMode::Unrestricted, false, false, false, Some(1.0), false);
        let cancel = Cancellation::default();
        let waiter = {
            let mgr = mgr.clone();
            let cancel = cancel.clone();
            std::thread::spawn(move || mgr.prepare_continuation("sa-1", "fix", None, Some(&foreground(&cancel))).err().map(|e| e.to_string()))
        };
        std::thread::sleep(Duration::from_millis(150));
        // The limit is used up while it waits, then a slot frees.
        mgr.set_parent_policy(crate::permissions::PermissionMode::Unrestricted, false, false, false, Some(0.0), false);
        // Subtracted, not set: the waiter raises the count for a moment each time it looks.
        mgr.active_count.fetch_sub(mgr.config.max_concurrent, Ordering::SeqCst);
        let error = waiter.join().unwrap().expect("refused at the limit");
        assert!(error.contains("spending limit"), "{error}");
        untouched(&mgr);
    }

    #[test]
    fn a_switch_away_from_freepi_stops_a_continuation_before_it_sends_anything() {
        let mgr = finished_agent("free-pi");
        mgr.set_parent_scope("free-pi".into(), vec!["read".into()]);
        mgr.note_provider_switch("ollama");
        let cancel = Cancellation::default();
        let error = mgr.prepare_continuation("sa-1", "fix", None, Some(&foreground(&cancel))).err().expect("refused").to_string();
        assert!(error.contains("FreePi") && error.contains("ollama"), "{error}");
        untouched(&mgr);
        // Once the scope is set again for the new provider, the choice is the scope itself.
        mgr.set_parent_scope("ollama".into(), vec!["read".into()]);
        assert!(mgr.prepare_continuation("sa-1", "fix", None, Some(&foreground(&cancel))).is_err());
    }

    #[test]
    fn a_continued_record_takes_the_narrowed_mode_and_tools_and_counts_a_new_run() {
        let mgr = finished_agent("ollama");
        mgr.set_parent_policy(crate::permissions::PermissionMode::ReadOnly, false, false, false, None, false);
        let cancel = Cancellation::default();
        mgr.prepare_continuation("sa-1", "fix", None, Some(&foreground(&cancel))).unwrap().expect("prepared");
        let records = mgr.records.lock().unwrap();
        assert_eq!(records[0].mode, "read_only");
        assert_eq!(records[0].allowed_tools, vec!["read".to_owned()]);
        assert_eq!(records[0].run, 1);
    }

    #[test]
    fn a_new_run_of_a_finished_nested_agent_is_taken_in_and_a_stale_update_is_not() {
        let mgr = SubagentManager::new(SubagentConfig::default(), std::env::current_dir().unwrap(), "sess-run".into(), None).unwrap();
        let send = |status: &str, run: u32, out: &str, tokens: u64| mgr.upsert_descendant_from_details(&object! {
            subagentId: "sa-1.1", status: status, run: run, finalOutput: out,
            usage: SubagentUsage { input_tokens: tokens, output_tokens: 1, total_tokens: tokens + 1, cost: 0.1, timp_unknown: 0 }.to_json(),
        });
        assert!(send("completed", 0, "first", 10).is_some());
        assert!(send("running", 0, "late", 5).is_none(), "a late update of the old run is ignored");
        assert!(send("running", 1, "", 20).is_some(), "the continued run is taken in");
        assert!(mgr.records.lock().unwrap()[0].status == SubagentStatus::Running);
        assert!(send("completed", 1, "second", 30).is_some());
        let records = mgr.records.lock().unwrap();
        assert!(records[0].status == SubagentStatus::Completed && records[0].final_output.as_deref() == Some("second"));
        assert_eq!(records[0].usage.input_tokens, 30);
        drop(records);
        assert!(send("running", 0, "stale", 1).is_none());
    }

    #[test]
    fn a_panic_while_an_agent_runs_gives_back_its_slot_and_marks_it_failed() {
        let mgr = finished_agent("ollama");
        let cancel = Cancellation::default();
        let (id, _spec, child) = mgr.prepare_continuation("sa-1", "fix", None, Some(&foreground(&cancel))).unwrap().unwrap();
        assert_eq!(mgr.active_count.load(Ordering::SeqCst), 1);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = Unwind { manager: &mgr, id: id.clone(), child: child.clone(), armed: true };
            panic!("worker thread");
        }));
        assert!(result.is_err());
        assert_eq!(mgr.active_count.load(Ordering::SeqCst), 0);
        assert!(mgr.records.lock().unwrap()[0].status == SubagentStatus::Failed);
        assert!(mgr.running.lock().unwrap().is_empty());
    }

    #[test]
    fn a_session_that_switched_off_the_verdict_tool_gets_no_review_loop() {
        let mgr = finished_agent("ollama");
        assert!(mgr.review_allowed());
        mgr.set_review_allowed(false);
        assert!(!mgr.review_allowed());
    }

    #[test]
    fn agent_spending_is_counted_once_and_nested_agents_are_included() {
        let mgr = SubagentManager::new(SubagentConfig::default(), std::env::current_dir().unwrap(), "sess-cost".into(), None).unwrap();
        let spent = |id: &str, tokens: u64, cost: f64| {
            mgr.upsert_descendant_from_details(&object! {
                subagentId: id, status: "running",
                usage: SubagentUsage { input_tokens: tokens, output_tokens: 10, total_tokens: tokens + 15, cost, timp_unknown: 1 }.to_json(),
            });
        };
        assert!(mgr.uncounted_usage(true).is_none());
        spent("sa-1.1", 100, 0.5);
        let seen = mgr.uncounted_usage(false).expect("a nested agent spent something");
        assert_eq!((seen["input"].as_u64(), seen["cacheRead"].as_u64(), seen["cost"]["total"].as_f64()), (Some(100), Some(5), Some(0.5)));
        assert_eq!(seen["timpUnknown"].as_i64(), Some(1));
        assert_eq!(mgr.uncounted_usage(true), Some(seen));
        assert!(mgr.uncounted_usage(true).is_none(), "counted twice");
        spent("sa-1.1", 140, 0.75);
        assert_eq!(mgr.uncounted_usage(true).unwrap()["cost"]["total"].as_f64(), Some(0.25));
    }

    #[test]
    fn streamed_text_is_sent_in_pieces_without_losing_any() {
        let mgr = SubagentManager::new(SubagentConfig::default(), std::env::current_dir().unwrap(), "sess-pieces".into(), None).unwrap();
        let record = mgr.record_from_json(&object! {id: "sa-1", handle: "sa-1", status: "running"});
        mgr.records.lock().unwrap().push(SubagentRecord { status: SubagentStatus::Running, ..record });
        let sent = Mutex::new(Vec::new());
        let send = |details: Value| sent.lock().unwrap().push(details["textDelta"].as_str().unwrap_or("").to_owned());
        for _ in 0..1000 {
            mgr.update_record_and_emit("sa-1", Some("ab"), |r| r.transcript.push_str("ab"), &send);
        }
        mgr.update_record_and_emit("sa-1", None, |_| {}, &send);
        let sent = sent.into_inner().unwrap();
        assert_eq!(sent.concat(), "ab".repeat(1000));
        assert!(sent.len() < 500, "{}", sent.len());
    }

    #[test]
    fn an_agent_gets_the_money_that_is_left_and_none_starts_without_any() {
        let mgr = SubagentManager::new(SubagentConfig::default(), std::env::current_dir().unwrap(), "sess-limit".into(), None).unwrap();
        let budget = |left| mgr.set_parent_policy(crate::permissions::PermissionMode::Unrestricted, false, false, false, left, false);
        budget(None);
        assert_eq!(mgr.spend_left().unwrap(), None);
        budget(Some(1.0));
        assert_eq!(mgr.spend_left().unwrap(), Some(1.0));
        // What an agent still running has spent is no longer there to hand out.
        mgr.upsert_descendant_from_details(&object! {
            subagentId: "sa-1.1", status: "running",
            usage: SubagentUsage { input_tokens: 1, output_tokens: 1, total_tokens: 2, cost: 0.75, timp_unknown: 0 }.to_json(),
        });
        assert_eq!(mgr.spend_left().unwrap(), Some(0.25));
        budget(Some(0.75));
        assert!(mgr.spend_left().unwrap_err().to_string().contains("stopped at the spending limit"));
    }

    #[test]
    fn leaf_depth_blocks_subagent_spawn() {
        let cfg = SubagentConfig {
            enabled: true,
            depth: 3,
            max_depth: 3,
            ..SubagentConfig::default()
        };
        let mgr = SubagentManager::new(
            cfg,
            std::env::current_dir().unwrap(),
            "sess-leaf".into(),
            None,
        )
        .unwrap();
        let inherited = InheritedProvider {
            provider: "local".into(),
            model: "mock".into(),
            thinking: None,
            service_tier: None,
            api_key: None,
            custom_base_url: None,
            custom_api: None,
            known_providers: Vec::new(),
            custom_providers: Vec::new(),
        };
        let err = mgr
            .execute_subagent(
                &object! {"task": "should fail"},
                &["read".into()],
                &inherited,
                &Cancellation::default(),
                |_| {},
            )
            .unwrap_err();
        assert!(err.to_string().contains("Maximum subagent recursion depth"));
    }

    #[test]
    fn read_only_parent_cannot_spawn_coding_child() {
        let cfg = SubagentConfig {
            enabled: true,
            depth: 1,
            max_depth: 3,
            read_only: true,
            ..SubagentConfig::default()
        };
        let mgr = SubagentManager::new(
            cfg,
            std::env::current_dir().unwrap(),
            "sess-ro".into(),
            None,
        )
        .unwrap();
        let inherited = InheritedProvider {
            provider: "local".into(),
            model: "mock".into(),
            thinking: None,
            service_tier: None,
            api_key: None,
            custom_base_url: None,
            custom_api: None,
            known_providers: Vec::new(),
            custom_providers: Vec::new(),
        };
        let err = mgr
            .execute_subagent(
                &object! {"task": "try write", "mode": "coding"},
                &["read".into(), "write".into()],
                &inherited,
                &Cancellation::default(),
                |_| {},
            )
            .unwrap_err();
        assert!(err.to_string().contains("read_only"));

        let err2 = mgr
            .execute_subagent(
                &object! {"task": "try write tool", "tools": ["write"]},
                &["read".into(), "write".into()],
                &inherited,
                &Cancellation::default(),
                |_| {},
            )
            .unwrap_err();
        assert!(err2.to_string().contains("Permission denied"));
    }
}
