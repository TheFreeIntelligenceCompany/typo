//! Security and integration tests for Typo's native authenticated messaging bus
//! (`src/bus.rs`): Tree Bus UDS authentication, HMAC-SHA256 verification, replay
//! defense, payload caps, 0700/0600 permissions, and same-folder Workspace Peer
//! Bus isolation & stale-PID pruning.

#[cfg(unix)]
mod unix_bus_tests {
    use json::object;
    use std::fs;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixStream;
    use std::path::PathBuf;
    use std::time::Duration;
    use typo::bus::{
        AgentAddress, LocalUdsBusServer, LocalUdsTransport, MAX_PAYLOAD_BYTES, MessageEnvelope,
        MessageKind, MessageTransport, Recipient, TrustTier, WorkspacePeerBus, hex_encode,
        random_bytes, random_hex,
    };

    fn short_tmp_dir(prefix: &str) -> PathBuf {
        let dir = PathBuf::from(format!("/tmp/{prefix}-{}", random_hex(4).unwrap()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn uds_tree_bus_rejects_bad_token_and_coordinator_impersonation() {
        let coord = AgentAddress::local_coordinator("sess-sec-1");
        let server = LocalUdsBusServer::start(coord, Some("mock/model".into())).unwrap();

        // Check 0600 socket permissions
        let mode = fs::metadata(server.socket_path()).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "tree bus socket must be 0600");

        let child_addr = AgentAddress {
            node_id: "local".into(),
            session_id: "sess-sec-1".into(),
            agent_id: "sa-1".into(),
            handle: "worker-1".into(),
            depth: 1,
            trust_tier: TrustTier::Subagent,
        };

        // Wrong capability token must be rejected
        let wrong_token = hex_encode(&random_bytes(32).unwrap());
        let bad = LocalUdsTransport::connect(
            server.socket_path(),
            &wrong_token,
            child_addr.clone(),
            "Worker",
            None,
        );
        assert!(bad.is_err(), "wrong token must be rejected");

        // Impersonating coordinator must be rejected even with valid token
        let spoof_coord = AgentAddress::local_coordinator("sess-sec-1");
        let spoof = LocalUdsTransport::connect(
            server.socket_path(),
            server.token_hex(),
            spoof_coord,
            "FakeCoord",
            None,
        );
        assert!(spoof.is_err(), "client must not impersonate coordinator");

        server.shutdown();
    }

    #[test]
    fn uds_tree_bus_enforces_hmac_tamper_replay_sender_binding_and_size_cap() {
        let coord = AgentAddress::local_coordinator("sess-sec-2");
        let server = LocalUdsBusServer::start(coord, None).unwrap();

        let sa1_addr = AgentAddress {
            node_id: "local".into(),
            session_id: "sess-sec-2".into(),
            agent_id: "sa-1".into(),
            handle: "alpha".into(),
            depth: 1,
            trust_tier: TrustTier::Subagent,
        };
        let sa2_addr = AgentAddress {
            node_id: "local".into(),
            session_id: "sess-sec-2".into(),
            agent_id: "sa-2".into(),
            handle: "beta".into(),
            depth: 1,
            trust_tier: TrustTier::Subagent,
        };

        let c1 = LocalUdsTransport::connect(
            server.socket_path(),
            server.token_hex(),
            sa1_addr.clone(),
            "Alpha",
            None,
        )
        .unwrap();
        let c2 = LocalUdsTransport::connect(
            server.socket_path(),
            server.token_hex(),
            sa2_addr.clone(),
            "Beta",
            None,
        )
        .unwrap();

        // Legitimate sibling message alpha -> beta succeeds
        let sent = c1
            .send_signed(
                Recipient::Agent("beta".into()),
                MessageKind::Direct,
                Some("sync".into()),
                None,
                object! {"text": "hello beta"},
            )
            .unwrap();
        let inbox = c2.wait_inbox(Duration::from_secs(2));
        assert_eq!(inbox.len(), 1);
        assert_eq!(inbox[0].payload_text(), "hello beta");
        assert_eq!(inbox[0].from.handle, "alpha");

        // Replaying the exact same signed envelope must be rejected by ReplayGuard
        let replay_err = c1.send(sent.clone());
        assert!(replay_err.is_err(), "replayed seq must be rejected");

        // Tampering with payload after signing must be rejected (InvalidMac)
        let mut tampered = MessageEnvelope::new(
            sa1_addr.clone(),
            Recipient::Coordinator,
            MessageKind::Direct,
            c1.next_seq(),
            None,
            None,
            object! {"text": "original"},
        )
        .unwrap();
        tampered.sign(server.key());
        tampered.payload = object! {"text": "tampered!"};
        assert!(c1.send(tampered).is_err(), "tampered MAC must be rejected");

        // Sender spoofing (c1 authenticated as sa-1 trying to send with from=sa-2) must fail
        let mut spoofed = MessageEnvelope::new(
            sa2_addr.clone(),
            Recipient::Coordinator,
            MessageKind::Direct,
            99,
            None,
            None,
            object! {"text": "spoof"},
        )
        .unwrap();
        spoofed.sign(server.key());
        assert!(
            c1.send(spoofed).is_err(),
            "authenticated connection cannot spoof another agent_id"
        );

        // Oversized payload (> 256 KiB) must be rejected before routing
        let huge = "x".repeat(MAX_PAYLOAD_BYTES + 1024);
        assert!(
            MessageEnvelope::new(
                sa1_addr,
                Recipient::Coordinator,
                MessageKind::Direct,
                c1.next_seq(),
                None,
                None,
                object! {"text": huge.as_str()},
            )
            .is_err(),
            "oversized payload must be rejected"
        );

        c1.shutdown();
        c2.shutdown();
        server.shutdown();
    }

    #[test]
    fn bus_bridge_survives_a_non_utf8_line_on_stdin() {
        use std::process::{Command, Stdio};
        let coord = AgentAddress {
            node_id: "local".into(),
            session_id: "s-utf8".into(),
            agent_id: "coordinator".into(),
            handle: "coordinator".into(),
            depth: 0,
            trust_tier: TrustTier::Coordinator,
        };
        let server = LocalUdsBusServer::start(coord, None).unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_typo"))
            .args(["mcp", "bus-bridge"])
            .env("TYPO_BUS_SOCKET", server.socket_path())
            .env("TYPO_BUS_TOKEN", server.token_hex())
            .env("TYPO_SUBAGENT_ID", "sa-utf8")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(b"\xff\n{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n")
            .unwrap();
        let output = child.wait_with_output().unwrap();
        server.shutdown();
        assert!(output.status.success(), "{output:?}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(stdout.lines().any(|l| json::parse(l).unwrap()["id"] == 1), "{stdout}");
    }

    #[test]
    fn workspace_peer_messages_are_delivered_after_the_sender_restarts() {
        let rt_root = short_tmp_dir("typo-ws-rs-rt");
        let folder = short_tmp_dir("typo-ws-rs");
        let start = |session: &str| {
            WorkspacePeerBus::start_in_root(&rt_root, &folder, session, session, None).unwrap()
        };
        let receiver = start("sess-recv");
        let send = |sender: &WorkspacePeerBus, text: &str| {
            sender
                .send_text(Recipient::WorkspaceSession("sess-recv".into()), None, text)
                .unwrap()
        };
        let first = start("sess-send");
        for text in ["one", "two", "three"] {
            send(&first, text);
        }
        first.shutdown();
        drop(first);
        // The same session resumed, or `/peers off` then `/peers on`.
        let resumed = start("sess-send");
        assert_eq!(send(&resumed, "after restart"), 1);
        let texts: Vec<String> = std::iter::from_fn(|| {
            Some(receiver.wait_inbox(Duration::from_millis(500))).filter(|m| !m.is_empty())
        })
        .flatten()
        .map(|m| m.payload_text())
        .collect();
        assert_eq!(texts.last().map(String::as_str), Some("after restart"), "{texts:?}");
        resumed.shutdown();
        receiver.shutdown();
    }

    #[test]
    fn workspace_peer_bus_same_folder_discovery_isolation_and_stale_pid_pruning() {
        let rt_root = short_tmp_dir("typo-ws-rt");
        let folder_a = short_tmp_dir("typo-ws-a");
        let folder_b = short_tmp_dir("typo-ws-b");

        let ws_a1 = WorkspacePeerBus::start_in_root(
            &rt_root,
            &folder_a,
            "sess-a1",
            "term-one",
            Some("openrouter/deepseek/deepseek-chat".into()),
        )
        .unwrap();
        let ws_a2 = WorkspacePeerBus::start_in_root(
            &rt_root,
            &folder_a,
            "sess-a2",
            "term-two",
            Some("openrouter/deepseek/deepseek-chat".into()),
        )
        .unwrap();
        let ws_b = WorkspacePeerBus::start_in_root(
            &rt_root,
            &folder_b,
            "sess-b1",
            "other-folder",
            None,
        )
        .unwrap();

        // Verify strict 0700 directory and 0600 file permissions
        let dir_mode = fs::metadata(ws_a1.ws_dir()).unwrap().permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700, "workspace bus dir must be 0700");
        let key_mode = fs::metadata(ws_a1.ws_dir().join("workspace.key"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(key_mode, 0o600, "workspace.key must be 0600");
        let sock_mode = fs::metadata(ws_a1.socket_path()).unwrap().permissions().mode() & 0o777;
        assert_eq!(sock_mode, 0o600, "workspace peer socket must be 0600");

        // Same-folder discovery works; other folder is completely isolated
        let peers_a1 = ws_a1.list_peers();
        assert_eq!(peers_a1.len(), 1);
        assert_eq!(peers_a1[0].address.session_id, "sess-a2");
        assert!(ws_b.list_peers().is_empty(), "folder B must not see folder A peers");

        // Authenticated message exchange within folder A
        let count = ws_a1
            .send_text(
                Recipient::WorkspaceSession("sess-a2".into()),
                Some("handoff".into()),
                "SYNC_PAYLOAD_A1_TO_A2",
            )
            .unwrap();
        assert_eq!(count, 1);

        let received = ws_a2.wait_inbox(Duration::from_secs(2));
        assert_eq!(received.len(), 1);
        assert_eq!(received[0].from.trust_tier, TrustTier::WorkspacePeer);
        assert_eq!(received[0].payload_text(), "SYNC_PAYLOAD_A1_TO_A2");
        let llm_text = received[0].format_for_llm();
        assert!(llm_text.contains("UNTRUSTED PEER MESSAGE"));
        assert!(llm_text.contains("<peer_message>"));

        // Cross-folder raw socket attack using Folder B's key against Folder A's socket must fail!
        let key_b = fs::read_to_string(ws_b.ws_dir().join("workspace.key"))
            .unwrap()
            .trim()
            .to_owned();
        let mut raw = UnixStream::connect(ws_a2.socket_path()).unwrap();
        let fake_frame = object! {
            "type": "peer_send",
            "token": key_b.as_str(),
            "envelope": {},
        };
        writeln!(raw, "{}", fake_frame.dump()).unwrap();
        raw.flush().unwrap();
        let mut reader = BufReader::new(raw);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let reply = json::parse(&line).unwrap();
        assert_eq!(reply["type"], "err", "cross-folder key must be rejected");

        // Stale dead PID in peers.json must be pruned cleanly
        let peers_path = ws_a1.ws_dir().join("peers.json");
        let mut arr = json::parse(&fs::read_to_string(&peers_path).unwrap()).unwrap();
        let _ = arr.push(object! {
            "sessionId": "dead-sess",
            "handle": "ghost",
            "pid": 999_999u32,
            "socket": "/tmp/nonexistent-typo-ghost.sock",
            "startedMs": 1u64
        });
        fs::write(&peers_path, arr.dump()).unwrap();
        let pruned = ws_a1.list_peers();
        assert!(
            pruned.iter().all(|p| p.address.session_id != "dead-sess"),
            "dead PID peer must be pruned"
        );

        ws_a1.shutdown();
        ws_a2.shutdown();
        ws_b.shutdown();
        let _ = fs::remove_dir_all(&rt_root);
        let _ = fs::remove_dir_all(&folder_a);
        let _ = fs::remove_dir_all(&folder_b);
    }

    #[test]
    fn a_message_to_an_agent_that_left_is_not_reported_delivered() {
        let coord = AgentAddress::local_coordinator("sess-gone");
        let server = LocalUdsBusServer::start(coord, None).unwrap();
        let child = AgentAddress {
            node_id: "local".into(),
            session_id: "sess-gone".into(),
            agent_id: "sa-1".into(),
            handle: "worker".into(),
            depth: 1,
            trust_tier: TrustTier::Subagent,
        };
        let client = LocalUdsTransport::connect(
            server.socket_path(),
            server.token_hex(),
            child,
            "worker",
            None,
        )
        .unwrap();
        client.shutdown();
        std::thread::sleep(Duration::from_millis(600));
        let sent = server.send_from_coordinator(
            Recipient::Agent("sa-1".into()),
            MessageKind::Direct,
            None,
            None,
            object! {"text": "hello"},
        );
        assert!(sent.is_err(), "{sent:?}");
    }

    fn workspace(name: &str) -> (PathBuf, PathBuf) {
        let base = short_tmp_dir(name);
        fs::create_dir_all(base.join("cwd")).unwrap();
        (base.join("rt"), base.join("cwd"))
    }

    #[test]
    fn a_session_open_twice_can_send_from_both() {
        let (root, cwd) = workspace("typo-twice");
        let start = |id: &str| WorkspacePeerBus::start_in_root(&root, &cwd, id, id, None).unwrap();
        let receiver = start("receiver");
        let first = start("same");
        std::thread::sleep(Duration::from_millis(50));
        let second = start("same");
        let to = Recipient::WorkspaceSession("receiver".into());
        second.send_text(to.clone(), None, "from the second").unwrap();
        first.send_text(to, None, "from the first").unwrap();
        assert_eq!(receiver.poll_inbox().len(), 2);
    }

    #[test]
    fn an_unanswered_send_is_not_called_a_missing_peer() {
        let (root, cwd) = workspace("typo-slow");
        let start = |id: &str| WorkspacePeerBus::start_in_root(&root, &cwd, id, id, None).unwrap();
        let victim = start("victim");
        let sender = start("sender");
        // Two silent connections keep the receiver busy for longer than the sender waits.
        let _busy: Vec<UnixStream> =
            (0..2).map(|_| UnixStream::connect(victim.socket_path()).unwrap()).collect();
        std::thread::sleep(Duration::from_millis(100));
        let error = sender
            .send_text(Recipient::WorkspaceSession("victim".into()), None, "hi")
            .unwrap_err()
            .to_string();
        assert!(error.contains("not confirmed"), "{error}");
    }
}
