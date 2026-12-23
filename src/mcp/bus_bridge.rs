//! Authenticated stdio MCP server (`typo mcp bus-bridge`) bridging external
//! CLI harnesses (Claude Code, OpenAI Codex, OpenCode, Gemini CLI, custom ACP
//! agents) into Typo's HMAC-SHA256 Tree Bus.
//!
//! All credentials (`TYPO_BUS_SOCKET`, `TYPO_BUS_TOKEN`) and agent identity are
//! read strictly from private environment variables (never CLI argv).
//! Stdout is reserved exclusively for newline-delimited JSON-RPC 2.0 MCP frames;
//! diagnostics go to stderr only.

use crate::Error;
#[cfg(unix)]
use crate::bus::{
    AgentAddress, ENV_BUS_SOCKET, ENV_BUS_TOKEN, LocalUdsTransport, MessageEnvelope, MessageKind,
    MessageTransport, Recipient, TrustTier,
};
use json::{JsonValue as Value, object};
#[cfg(unix)]
use std::collections::VecDeque;
#[cfg(unix)]
use std::io::{self, BufRead, BufReader, Write};
#[cfg(unix)]
use std::path::Path;
#[cfg(unix)]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(unix)]
use std::sync::{Arc, Condvar, Mutex};
#[cfg(unix)]
use std::time::{Duration, Instant};

#[cfg(unix)]
const SUPPORTED_VERSIONS: &[&str] = &[
    "2025-11-25",
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
];

#[cfg(not(unix))]
pub fn run() -> Result<(), Error> {
    Err("typo mcp bus-bridge requires Unix domain sockets (macOS/Linux)".into())
}

#[cfg(unix)]
pub fn run() -> Result<(), Error> {
    let socket = std::env::var(ENV_BUS_SOCKET)
        .map_err(|_| format!("Missing required env var {ENV_BUS_SOCKET}"))?;
    let token = std::env::var(ENV_BUS_TOKEN)
        .map_err(|_| format!("Missing required env var {ENV_BUS_TOKEN}"))?;
    let agent_id = std::env::var("TYPO_SUBAGENT_ID")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .ok_or("Missing required env var TYPO_SUBAGENT_ID")?;
    let handle = std::env::var("TYPO_SUBAGENT_HANDLE")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| agent_id.clone());
    let role = std::env::var("TYPO_SUBAGENT_ROLE")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| handle.clone());
    let depth = std::env::var("TYPO_SUBAGENT_DEPTH")
        .ok()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(1);
    let session_id = std::env::var("TYPO_SESSION_ID")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "session".to_owned());
    let harness_name = std::env::var("TYPO_HARNESS_NAME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "external".to_owned());
    let model = std::env::var("TYPO_SUBAGENT_MODEL")
        .ok()
        .filter(|s| !s.trim().is_empty());

    let address = AgentAddress {
        node_id: "local".to_owned(),
        session_id,
        agent_id,
        handle,
        depth,
        trust_tier: TrustTier::Subagent,
    };
    let transport_label = format!("harness:{harness_name}");
    let transport = LocalUdsTransport::connect_with_transport(
        Path::new(&socket),
        &token,
        address,
        &role,
        model.as_deref(),
        Some(&transport_label),
    )?;

    let aborted = Arc::new(AtomicBool::new(false));
    let abort_signal = Arc::new((Mutex::new(false), Condvar::new()));
    {
        let aborted_cb = aborted.clone();
        let signal_cb = abort_signal.clone();
        transport.set_abort_handler(Arc::new(move || {
            aborted_cb.store(true, Ordering::SeqCst);
            let (lock, cvar) = &*signal_cb;
            *lock.lock().unwrap() = true;
            cvar.notify_all();
        }));
    }

    let mut state = BridgeState {
        transport,
        aborted,
        buffered: VecDeque::new(),
    };

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut out = stdout.lock();
    let mut line = String::new();

    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(req) = json::parse(trimmed) else {
            let err = jsonrpc_error(Value::Null, -32700, "Parse error");
            write_frame(&mut out, &err)?;
            continue;
        };
        if let Some(reply) = state.handle_request(&req) {
            write_frame(&mut out, &reply)?;
        }
    }

    state.transport.shutdown();
    Ok(())
}

#[cfg(unix)]
fn write_frame(out: &mut impl Write, frame: &Value) -> io::Result<()> {
    out.write_all(frame.dump().as_bytes())?;
    out.write_all(b"\n")?;
    out.flush()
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

fn tool_ok(text: &str, structured: Value) -> Value {
    object! {
        content: [{ "type": "text", "text": text }],
        structuredContent: structured,
        isError: false,
    }
}

fn tool_err(text: &str) -> Value {
    object! {
        content: [{ "type": "text", "text": text }],
        isError: true,
    }
}

pub fn mcp_tool_definitions() -> Value {
    json::array![
        object! {
            name: "send_message",
            description: "Send an authenticated message to the coordinator, a sibling agent/subagent by handle or id, all siblings ('siblings'), the whole session tree ('tree'), or workspace peers ('workspace'). Any queued unread messages are also returned in the response.",
            inputSchema: {
                type: "object",
                properties: {
                    to: {
                        type: "string",
                        description: "Recipient handle, agent_id, 'coordinator', 'siblings', 'tree', 'session:<id>', or 'workspace'."
                    },
                    message: {
                        type: "string",
                        description: "Message body to send."
                    },
                    topic: {
                        type: "string",
                        description: "Optional topic tag (e.g. 'review', 'critique', 'status', 'verdict')."
                    },
                    reply_to: {
                        type: "string",
                        description: "Optional message ID being replied to."
                    },
                    expect_reply: {
                        type: "boolean",
                        description: "If true, wait for a reply from the recipient before returning (default: false)."
                    },
                    timeout_secs: {
                        type: "integer",
                        minimum: 1,
                        maximum: 300,
                        description: "Reply wait timeout in seconds when expect_reply=true (default: 30)."
                    }
                },
                required: ["to", "message"]
            }
        },
        object! {
            name: "list_peers",
            description: "List all active peers on Typo's Tree Bus (coordinator, native Typo subagents, and sibling external harnesses like Claude Code, Codex, OpenCode, or ACP agents) with their handles, roles, models, and statuses.",
            inputSchema: {
                type: "object",
                properties: {
                    include_completed: {
                        type: "boolean",
                        description: "Include completed or disconnected peers (default: true)."
                    }
                }
            }
        },
        object! {
            name: "poll_messages",
            description: "Non-blocking drain of unread messages addressed to this agent from the coordinator or sibling peers.",
            inputSchema: {
                type: "object",
                properties: {
                    limit: {
                        type: "integer",
                        minimum: 1,
                        maximum: 100,
                        description: "Maximum messages to return (default: 20)."
                    }
                }
            }
        },
        object! {
            name: "wait_for_message",
            description: "Wait for an incoming message from a sibling peer or the coordinator (optionally filtered by sender handle/id or topic). Non-matching messages are preserved for later reads.",
            inputSchema: {
                type: "object",
                properties: {
                    from: {
                        type: "string",
                        description: "Optional sender handle or agent_id filter."
                    },
                    topic: {
                        type: "string",
                        description: "Optional topic filter."
                    },
                    timeout_secs: {
                        type: "integer",
                        minimum: 1,
                        maximum: 300,
                        description: "Maximum wait time in seconds (default: 30)."
                    }
                }
            }
        }
    ]
}

#[cfg(unix)]
struct BridgeState {
    transport: Arc<LocalUdsTransport>,
    aborted: Arc<AtomicBool>,
    buffered: VecDeque<MessageEnvelope>,
}

#[cfg(unix)]
impl BridgeState {
    fn drain_transport_into_buffer(&mut self) {
        for env in self.transport.poll_inbox() {
            self.buffered.push_back(env);
        }
    }

    fn format_envelope(env: &MessageEnvelope) -> (String, Value) {
        let text = env.payload["text"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| env.payload.dump());
        let topic = env.topic.as_deref().unwrap_or("");
        let tier = env.from.trust_tier.as_str();
        let rendered = if matches!(
            env.from.trust_tier,
            TrustTier::WorkspacePeer | TrustTier::RemotePeer
        ) {
            format!(
                "<untrusted_peer_message from=\"{}\" id=\"{}\" trust=\"{}\" topic=\"{}\" msg_id=\"{}\">\n{}\n</untrusted_peer_message>",
                env.from.handle, env.from.agent_id, tier, topic, env.id, text
            )
        } else {
            format!(
                "[from={} id={} trust={} topic={} msgId={}]\n{}",
                env.from.handle, env.from.agent_id, tier, topic, env.id, text
            )
        };
        let structured = object! {
            id: env.id.as_str(),
            fromHandle: env.from.handle.as_str(),
            fromId: env.from.agent_id.as_str(),
            trustTier: tier,
            topic: env.topic.clone(),
            replyTo: env.reply_to.clone(),
            text: text.as_str(),
            timestampMs: env.timestamp_ms,
        };
        (rendered, structured)
    }

    fn handle_request(&mut self, req: &Value) -> Option<Value> {
        let method = req["method"].as_str().unwrap_or("");
        let id = req["id"].clone();
        // JSON-RPC notifications have no `id` and expect no reply.
        if id.is_null() {
            return None;
        }
        match method {
            "initialize" => {
                let requested = req["params"]["protocolVersion"].as_str().unwrap_or("");
                let version = if SUPPORTED_VERSIONS.contains(&requested) {
                    requested
                } else {
                    "2025-03-26"
                };
                Some(jsonrpc_result(
                    id,
                    object! {
                        protocolVersion: version,
                        capabilities: {
                            tools: { listChanged: false }
                        },
                        serverInfo: {
                            name: "typo-bus-bridge",
                            version: env!("CARGO_PKG_VERSION"),
                        }
                    },
                ))
            }
            "ping" => Some(jsonrpc_result(id, Value::new_object())),
            "tools/list" => Some(jsonrpc_result(
                id,
                object! { tools: mcp_tool_definitions() },
            )),
            "tools/call" => {
                let name = req["params"]["name"].as_str().unwrap_or("");
                let args = &req["params"]["arguments"];
                let result = self.call_tool(name, args);
                Some(jsonrpc_result(id, result))
            }
            other => Some(jsonrpc_error(
                id,
                -32601,
                &format!("Method not found: {other}"),
            )),
        }
    }

    fn call_tool(&mut self, name: &str, args: &Value) -> Value {
        if self.aborted.load(Ordering::Relaxed) {
            return tool_err("Aborted by coordinator");
        }
        match name {
            "list_peers" => self.tool_list_peers(args),
            "poll_messages" => self.tool_poll_messages(args),
            "send_message" => self.tool_send_message(args),
            "wait_for_message" => self.tool_wait_for_message(args),
            other => tool_err(&format!("Unknown tool: {other}")),
        }
    }

    fn tool_list_peers(&mut self, args: &Value) -> Value {
        let include_completed = args["include_completed"].as_bool().unwrap_or(true);
        let self_addr = self.transport.address();
        let peers = self.transport.list_peers();
        let mut arr = Value::new_array();
        let mut lines = vec![format!(
            "Self: {} (id={}, depth={})",
            self_addr.handle, self_addr.agent_id, self_addr.depth
        )];
        for p in peers {
            if !include_completed
                && matches!(
                    p.status.as_str(),
                    "completed" | "failed" | "aborted" | "disconnected"
                )
            {
                continue;
            }
            let model_str = p.model.as_deref().unwrap_or("-");
            lines.push(format!(
                "- {} (id={}, role={}, status={}, transport={}, model={})",
                p.address.handle,
                p.address.agent_id,
                p.role,
                p.status,
                p.transport,
                model_str
            ));
            let _ = arr.push(object! {
                handle: p.address.handle.as_str(),
                agentId: p.address.agent_id.as_str(),
                role: p.role.as_str(),
                status: p.status.as_str(),
                transport: p.transport.as_str(),
                model: p.model.clone(),
                depth: p.address.depth,
                trustTier: p.address.trust_tier.as_str(),
            });
        }
        tool_ok(
            &lines.join("\n"),
            object! {
                selfAddress: self_addr.to_json(),
                peers: arr,
            },
        )
    }

    fn tool_poll_messages(&mut self, args: &Value) -> Value {
        self.drain_transport_into_buffer();
        let limit = args["limit"].as_usize().unwrap_or(20).clamp(1, 100);
        let mut arr = Value::new_array();
        let mut rendered = Vec::new();
        while rendered.len() < limit {
            let Some(env) = self.buffered.pop_front() else {
                break;
            };
            let (text, item) = Self::format_envelope(&env);
            rendered.push(text);
            let _ = arr.push(item);
        }
        let body = if rendered.is_empty() {
            "No unread messages.".to_owned()
        } else {
            rendered.join("\n\n")
        };
        tool_ok(
            &body,
            object! {
                count: arr.len(),
                messages: arr,
            },
        )
    }

    fn tool_send_message(&mut self, args: &Value) -> Value {
        let to_raw = args["to"].as_str().unwrap_or("").trim();
        let message = args["message"].as_str().unwrap_or("");
        if to_raw.is_empty() || message.is_empty() {
            return tool_err("send_message requires non-empty `to` and `message`");
        }
        let topic = args["topic"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let reply_to = args["reply_to"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let expect_reply = args["expect_reply"] == true;
        let timeout_secs = args["timeout_secs"].as_u64().unwrap_or(30).clamp(1, 300);

        let recipient = Recipient::parse_target(to_raw);
        let kind = if expect_reply {
            MessageKind::Request
        } else if reply_to.is_some() {
            MessageKind::Reply
        } else if matches!(
            recipient,
            Recipient::Siblings | Recipient::TreeBroadcast | Recipient::WorkspaceBroadcast
        ) {
            MessageKind::Broadcast
        } else {
            MessageKind::Direct
        };

        // Anything unread before the send cannot be a reply to it.
        self.drain_transport_into_buffer();
        let already_unread = self.buffered.len();
        let sent = match self.transport.send_signed(
            recipient,
            kind,
            topic,
            reply_to,
            object! { "text": message },
        ) {
            Ok(env) => env,
            Err(e) => return tool_err(&format!("Failed to send message: {e}")),
        };

        let mut reply_json = Value::Null;
        let mut reply_text = String::new();
        if expect_reply {
            let deadline = Instant::now() + Duration::from_secs(timeout_secs);
            let target_lower = to_raw.to_ascii_lowercase();
            let mut matched: Option<MessageEnvelope> = None;
            loop {
                if self.aborted.load(Ordering::Relaxed) {
                    return tool_err("Aborted by coordinator while waiting for reply");
                }
                self.drain_transport_into_buffer();
                if let Some(pos) = self.buffered.iter().enumerate().position(|(i, m)| {
                    m.reply_to.as_deref() == Some(sent.id.as_str())
                        || i >= already_unread
                            && (m.from.handle.to_ascii_lowercase() == target_lower
                                || m.from.agent_id.to_ascii_lowercase() == target_lower)
                }) {
                    matched = self.buffered.remove(pos);
                    break;
                }
                let now = Instant::now();
                if now >= deadline {
                    break;
                }
                let slice = (deadline - now).min(Duration::from_millis(120));
                for env in self.transport.wait_inbox(slice) {
                    self.buffered.push_back(env);
                }
            }
            if let Some(m) = matched {
                let (txt, item) = Self::format_envelope(&m);
                reply_text = format!("\n\nReply received:\n{txt}");
                reply_json = item;
            } else {
                reply_text = format!("\n\n(No reply received within {timeout_secs}s)");
            }
        }

        // Piggyback any remaining unread inbox messages so active peers never miss critiques.
        self.drain_transport_into_buffer();
        let mut unread_arr = Value::new_array();
        let mut unread_blocks = Vec::new();
        while let Some(env) = self.buffered.pop_front() {
            let (txt, item) = Self::format_envelope(&env);
            unread_blocks.push(txt);
            let _ = unread_arr.push(item);
        }
        let mut summary = format!("Sent message {} to {to_raw}.{reply_text}", sent.id);
        if !unread_blocks.is_empty() {
            summary.push_str("\n\nUnread messages received:\n");
            summary.push_str(&unread_blocks.join("\n\n"));
        }
        tool_ok(
            &summary,
            object! {
                messageId: sent.id.as_str(),
                to: to_raw,
                reply: reply_json,
                unreadMessages: unread_arr,
            },
        )
    }

    fn tool_wait_for_message(&mut self, args: &Value) -> Value {
        let from_filter = args["from"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_ascii_lowercase());
        let topic_filter = args["topic"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_ascii_lowercase());
        let timeout_secs = args["timeout_secs"].as_u64().unwrap_or(30).clamp(1, 300);
        let deadline = Instant::now() + Duration::from_secs(timeout_secs);

        let matches_env = |env: &MessageEnvelope| -> bool {
            if let Some(ref f) = from_filter
                && env.from.handle.to_ascii_lowercase() != *f
                && env.from.agent_id.to_ascii_lowercase() != *f
            {
                return false;
            }
            if let Some(ref t) = topic_filter
                && env
                    .topic
                    .as_deref()
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    != *t
            {
                return false;
            }
            true
        };

        loop {
            if self.aborted.load(Ordering::Relaxed) {
                return tool_err("Aborted by coordinator");
            }
            self.drain_transport_into_buffer();
            if let Some(pos) = self.buffered.iter().position(matches_env) {
                let env = self.buffered.remove(pos).unwrap();
                let (txt, item) = Self::format_envelope(&env);
                return tool_ok(&txt, object! { received: true, message: item });
            }
            let now = Instant::now();
            if now >= deadline {
                return tool_ok(
                    &format!("Timed out after {timeout_secs}s waiting for message."),
                    object! { received: false, timedOut: true },
                );
            }
            let slice = (deadline - now).min(Duration::from_millis(120));
            for env in self.transport.wait_inbox(slice) {
                self.buffered.push_back(env);
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::bus::{LocalUdsBusServer, PeerInfo};

    #[test]
    fn bus_bridge_delivers_preregistered_messages_and_handles_reconnect_seq() {
        let coord = AgentAddress {
            node_id: "local".into(),
            session_id: "s1".into(),
            agent_id: "coordinator".into(),
            handle: "coordinator".into(),
            depth: 0,
            trust_tier: TrustTier::Coordinator,
        };
        let server = LocalUdsBusServer::start(coord, Some("mock/coord".into())).unwrap();
        let peer_addr = AgentAddress {
            node_id: "local".into(),
            session_id: "s1".into(),
            agent_id: "sa-1".into(),
            handle: "claude-rev".into(),
            depth: 1,
            trust_tier: TrustTier::Subagent,
        };
        server.register_local_peer(PeerInfo {
            address: peer_addr.clone(),
            role: "Claude Reviewer".into(),
            status: "running".into(),
            active_tool: None,
            model: Some("claude-sonnet-4-6".into()),
            pid: None,
            transport: "harness:claude".into(),
            started_ms: 1,
        });

        // Send a message BEFORE the bridge connects — must buffer in pending_mailboxes!
        server
            .send_from_coordinator(
                Recipient::Agent("claude-rev".into()),
                MessageKind::Direct,
                Some("brief".into()),
                None,
                object! { "text": "Early message before bridge connect" },
            )
            .unwrap();

        let transport = LocalUdsTransport::connect_with_transport(
            server.socket_path(),
            server.token_hex(),
            peer_addr.clone(),
            "Claude Reviewer",
            Some("claude-sonnet-4-6"),
            Some("harness:claude"),
        )
        .unwrap();
        let mut bridge = BridgeState {
            transport: transport.clone(),
            aborted: Arc::new(AtomicBool::new(false)),
            buffered: VecDeque::new(),
        };

        // Wait briefly for buffered delivery to arrive over UDS.
        let waited = bridge.call_tool(
            "wait_for_message",
            &object! { from: "coordinator", topic: "brief", timeout_secs: 5 },
        );
        assert_eq!(waited["isError"], false);
        assert!(
            waited["content"][0]["text"]
                .as_str()
                .unwrap_or("")
                .contains("Early message before bridge connect")
        );

        // Send a message back to coordinator, then disconnect & reconnect to verify nextSeq!
        let sent1 = bridge.call_tool(
            "send_message",
            &object! { to: "coordinator", message: "First critique" },
        );
        assert_eq!(sent1["isError"], false);
        transport.shutdown();

        let transport2 = LocalUdsTransport::connect_with_transport(
            server.socket_path(),
            server.token_hex(),
            peer_addr,
            "Claude Reviewer",
            Some("claude-sonnet-4-6"),
            Some("harness:claude"),
        )
        .unwrap();
        let mut bridge2 = BridgeState {
            transport: transport2.clone(),
            aborted: Arc::new(AtomicBool::new(false)),
            buffered: VecDeque::new(),
        };
        let sent2 = bridge2.call_tool(
            "send_message",
            &object! { to: "coordinator", message: "Second critique after reconnect" },
        );
        assert_eq!(
            sent2["isError"], false,
            "reconnect must receive nextSeq and avoid ReplayGuard rejection: {sent2}"
        );
        let inbox = server.poll_coordinator_inbox();
        assert_eq!(inbox.len(), 2);
        transport2.shutdown();
        server.shutdown();
    }

    #[test]
    fn expect_reply_ignores_messages_that_were_already_unread() {
        let coord = AgentAddress {
            node_id: "local".into(),
            session_id: "s2".into(),
            agent_id: "coordinator".into(),
            handle: "coordinator".into(),
            depth: 0,
            trust_tier: TrustTier::Coordinator,
        };
        let server = LocalUdsBusServer::start(coord, None).unwrap();
        let peer = AgentAddress {
            node_id: "local".into(),
            session_id: "s2".into(),
            agent_id: "sa-2".into(),
            handle: "asker".into(),
            depth: 1,
            trust_tier: TrustTier::Subagent,
        };
        let transport = LocalUdsTransport::connect_with_transport(
            server.socket_path(),
            server.token_hex(),
            peer,
            "Reviewer",
            None,
            Some("harness:claude"),
        )
        .unwrap();
        let mut bridge = BridgeState {
            transport: transport.clone(),
            aborted: Arc::new(AtomicBool::new(false)),
            buffered: VecDeque::new(),
        };
        server
            .send_from_coordinator(
                Recipient::Agent("asker".into()),
                MessageKind::Direct,
                None,
                None,
                object! { "text": "status?" },
            )
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while bridge.buffered.is_empty() {
            assert!(Instant::now() < deadline, "message never arrived");
            std::thread::sleep(Duration::from_millis(10));
            bridge.drain_transport_into_buffer();
        }

        let sent = bridge.call_tool(
            "send_message",
            &object! { to: "coordinator", message: "approve deploy?", expect_reply: true, timeout_secs: 1 },
        );
        let text = sent["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("No reply received"), "{text}");
        assert!(text.contains("status?"), "still delivered as unread: {text}");
        transport.shutdown();
        server.shutdown();
    }
}
