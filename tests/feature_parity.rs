//! End-to-end integration and PTY tests for Typo's newer CLI features:
//! - FreePi credential isolation (`TYPO_AGENT_DIR` vs host `~/.free-pi`) & `auth check`
//! - `background_shell` real process lifecycle (`spawn`, exit 0, non-zero exit, `stop` + PID reaping)
//! - Reusable workflows (`save_workflow`, `list_workflows`, `load_workflow`, template interpolation, `delete_workflow`)
//! - Deferred `search_skills` threshold (>15 global skills), project skill preservation & search matching
//! - Session journal (`collect_from_sessions`, `render_ansi_card`, `write_html_dashboard`)
//! - Subtle interface sounds (`SoundLevel`, non-interactive silence, embedded CAF cues)
//! - Interactive PTY tour (`/sound`, `/freehand`, `/tutorial`, `/journal`, `/shells`,
//!   `/workflow`, `/login` search + custom provider, `Ctrl+T`, `/help`) with allowlisted env
//! - Fullscreen PTY `PageUp` / `PageDown` transcript scrolling over a chained multi-turn session,
//!   with live redraws (typing, scrolling, `Ctrl+O` expand, resize) sent as DEC
//!   synchronized-output frames

use json::object;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

fn typo_bin() -> &'static str {
    env!("CARGO_BIN_EXE_typo")
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "typo-feature-parity-{label}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn freepi_agent_dir_isolation_does_not_leak_host_credentials() {
    let tmp = TempDir::new("freepi-iso");
    let fake_home = tmp.path().join("home");
    let legacy_dir = fake_home.join(".free-pi/agent");
    let isolated_agent = tmp.path().join("isolated-agent");
    fs::create_dir_all(&legacy_dir).unwrap();
    fs::create_dir_all(&isolated_agent).unwrap();

    // Write a VALID legacy credential in fake HOME/.free-pi/agent/credentials.json
    // (top-level `token` + `issuer`, matching what the legacy loader accepts).
    typo::freepi::credentials::save_credential(
        &legacy_dir,
        "stale-host-token-should-not-leak",
        typo::freepi::DEFAULT_BASE_URL,
    )
    .expect("save valid legacy credential");

    // 1. Without TYPO_AGENT_DIR, the default agent dir inside fake_home SHOULD
    //    inherit the legacy ~/.free-pi/agent/credentials.json and report ready.
    let out_legacy = Command::new(typo_bin())
        .args(["auth", "check", "--provider", "free-pi", "--json"])
        .env("HOME", &fake_home)
        .env_remove("TYPO_AGENT_DIR")
        .env_remove("PI_CODING_AGENT_DIR")
        .env_remove("FREEPI_TOKEN")
        .env_remove("FREEPI_API_KEY")
        .output()
        .expect("run typo auth check without TYPO_AGENT_DIR");
    let parsed_legacy = json::parse(String::from_utf8_lossy(&out_legacy.stdout).trim())
        .expect("valid JSON from default auth check");
    assert_eq!(
        parsed_legacy["status"].as_str(),
        Some("ready"),
        "expected valid legacy credential to be recognized without TYPO_AGENT_DIR: {parsed_legacy}"
    );

    // 2. With an explicit isolated TYPO_AGENT_DIR, typo MUST NOT inherit the
    //    legacy ~/.free-pi/agent/credentials.json.
    let out_iso = Command::new(typo_bin())
        .args(["auth", "check", "--provider", "free-pi", "--json"])
        .env("HOME", &fake_home)
        .env("TYPO_AGENT_DIR", &isolated_agent)
        .env_remove("PI_CODING_AGENT_DIR")
        .env_remove("FREEPI_TOKEN")
        .env_remove("FREEPI_API_KEY")
        .output()
        .expect("run typo auth check with isolated TYPO_AGENT_DIR");
    let parsed_iso = json::parse(String::from_utf8_lossy(&out_iso.stdout).trim())
        .expect("valid JSON from isolated auth check");
    assert_ne!(
        parsed_iso["status"].as_str(),
        Some("ready"),
        "isolated TYPO_AGENT_DIR must not inherit ~/.free-pi/agent/credentials.json: {parsed_iso}"
    );

    // 3. Saving a credential directly inside TYPO_AGENT_DIR makes it ready.
    typo::freepi::credentials::save_credential(
        &isolated_agent,
        "isolated-agent-token",
        typo::freepi::DEFAULT_BASE_URL,
    )
    .expect("save isolated credential");

    let loaded = typo::freepi::credentials::load_credential(
        &isolated_agent,
        typo::freepi::DEFAULT_BASE_URL,
    );
    assert_eq!(
        loaded.as_ref().map(|c| c.token.as_str()),
        Some("isolated-agent-token")
    );

    let out_ready = Command::new(typo_bin())
        .args(["auth", "check", "--provider", "free-pi", "--json"])
        .env("HOME", &fake_home)
        .env("TYPO_AGENT_DIR", &isolated_agent)
        .env_remove("PI_CODING_AGENT_DIR")
        .env_remove("FREEPI_TOKEN")
        .env_remove("FREEPI_API_KEY")
        .output()
        .expect("run typo auth check with saved cred");
    let parsed_ready = json::parse(String::from_utf8_lossy(&out_ready.stdout).trim())
        .expect("valid JSON from auth check");
    assert_eq!(
        parsed_ready["status"].as_str(),
        Some("ready"),
        "saved isolated credential should report ready: {parsed_ready}"
    );
}

#[cfg(unix)]
#[test]
fn background_shells_real_spawn_exit_fail_and_stop() {
    let tmp = TempDir::new("bg-shells");
    let mgr = typo::background_shells::manager();
    let mut shell_settings = typo::shell::Settings::default();
    shell_settings.cwd = tmp.path().to_path_buf();

    // 1. Real fast command exiting 0 — poll until both status AND output reader complete.
    let ok_snap = mgr
        .spawn(false, &shell_settings, "echo BG_PARITY_OK", Some("ok-task"))
        .expect("spawn ok shell");
    let deadline = Instant::now() + Duration::from_secs(10);
    let finished_ok = loop {
        let cur = mgr.get(&ok_snap.id).expect("snapshot exists");
        if !cur.status.is_running()
            && cur.output_lines.iter().any(|l| l.contains("BG_PARITY_OK"))
        {
            break cur;
        }
        assert!(
            Instant::now() < deadline,
            "ok shell timed out: status={:?} lines={:?}",
            cur.status,
            cur.output_lines
        );
        std::thread::sleep(Duration::from_millis(40));
    };
    assert_eq!(
        finished_ok.status,
        typo::background_shells::ShellStatus::Exited(0)
    );

    // 2. Real failing command exiting 7 — poll until both status AND stderr marker appear.
    let fail_snap = mgr
        .spawn(
            false,
            &shell_settings,
            "echo BG_PARITY_ERR >&2; exit 7",
            Some("fail-task"),
        )
        .expect("spawn failing shell");
    let deadline = Instant::now() + Duration::from_secs(10);
    let finished_fail = loop {
        let cur = mgr.get(&fail_snap.id).expect("snapshot exists");
        if !cur.status.is_running()
            && cur.output_lines.iter().any(|l| l.contains("BG_PARITY_ERR"))
        {
            break cur;
        }
        assert!(
            Instant::now() < deadline,
            "fail shell timed out: status={:?} lines={:?}",
            cur.status,
            cur.output_lines
        );
        std::thread::sleep(Duration::from_millis(40));
    };
    assert_eq!(
        finished_fail.status,
        typo::background_shells::ShellStatus::Exited(7)
    );

    // 3. Long-running shell stopped cleanly — verify the actual OS process terminates.
    let long_snap = mgr
        .spawn(
            false,
            &shell_settings,
            "echo BG_PID=$$; exec sleep 30",
            Some("long-task"),
        )
        .expect("spawn long shell");

    let deadline = Instant::now() + Duration::from_secs(10);
    let child_pid: String = loop {
        let cur = mgr.get(&long_snap.id).expect("long snapshot");
        if let Some(pid) = cur
            .output_lines
            .iter()
            .find_map(|l| l.trim().strip_prefix("BG_PID="))
        {
            break pid.to_owned();
        }
        assert!(Instant::now() < deadline, "never saw BG_PID from long shell");
        std::thread::sleep(Duration::from_millis(40));
    };

    let stopped = mgr.stop(&long_snap.id).expect("stop long shell");
    assert!(stopped, "stop() should return true for running shell");
    let after_stop = mgr.get(&long_snap.id).expect("stopped snapshot");
    assert_eq!(
        after_stop.status,
        typo::background_shells::ShellStatus::Stopped
    );

    #[cfg(unix)]
    {
        let reap_deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let alive = Command::new("kill")
                .args(["-0", &child_pid])
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if !alive {
                break;
            }
            assert!(
                Instant::now() < reap_deadline,
                "stopped background shell PID {child_pid} is still alive"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

#[test]
fn workflows_save_list_load_interpolate_and_delete_roundtrip() {
    let tmp = TempDir::new("workflows");
    let agent_dir = tmp.path().join("agent");
    let work_dir = tmp.path().join("work");
    fs::create_dir_all(&agent_dir).unwrap();
    fs::create_dir_all(&work_dir).unwrap();

    let raw = object! {
        name: "release-check",
        description: "Verify build for a target branch",
        inputs: [
            { name: "branch", description: "Git branch", required: true }
        ],
        steps: [
            {
                id: "check",
                prompt: "Verify release checklist for {{branch}}"
            }
        ]
    };
    let spec = typo::workflows::WorkflowSpec::from_json(&raw).expect("parse workflow spec");
    let saved_path =
        typo::workflows::save_workflow(&spec, "global", &agent_dir, &work_dir).expect("save");
    assert!(saved_path.is_file());

    let listed = typo::workflows::list_workflows(&agent_dir, &work_dir, true);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].spec.name, "release-check");

    let loaded = typo::workflows::load_workflow("release-check", &agent_dir, &work_dir, true)
        .expect("load workflow");
    assert_eq!(loaded.spec.steps.len(), 1);

    let mut vars = std::collections::BTreeMap::new();
    vars.insert("branch".to_owned(), "freepi".to_owned());
    let step_outputs = std::collections::BTreeMap::new();
    let rendered = typo::workflows::interpolate_template_checked(
        &loaded.spec.steps[0].prompt,
        &vars,
        &step_outputs,
    )
    .expect("interpolate loaded step prompt");
    assert_eq!(rendered, "Verify release checklist for freepi");

    typo::workflows::delete_workflow("release-check", "global", &agent_dir, &work_dir)
        .expect("delete workflow");
    assert!(typo::workflows::list_workflows(&agent_dir, &work_dir, true).is_empty());
}

#[test]
fn journal_collects_real_sessions_and_writes_html_dashboard() {
    let tmp = TempDir::new("journal");
    let sessions_dir = tmp.path().join("sessions/project-a");
    fs::create_dir_all(&sessions_dir).unwrap();

    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let session_file = sessions_dir.join("2026-12-10T10-00-00-000Z_abc123.jsonl");
    let lines = [
        object! {
            type: "session",
            version: 3,
            id: "abc123",
            timestamp: "2026-12-10T10:00:00.000Z",
            cwd: tmp.path().to_string_lossy().as_ref()
        }
        .dump(),
        object! {
            type: "message",
            id: "m1",
            timestamp: now_ms,
            message: {
                role: "user",
                content: [{ type: "text", text: "Fix the auth check isolation bug" }]
            }
        }
        .dump(),
        object! {
            type: "message",
            id: "m2",
            parentId: "m1",
            timestamp: now_ms + 1000,
            message: {
                role: "assistant",
                content: [
                    { type: "toolCall", id: "tc1", name: "edit", arguments: { path: "src/freepi/credentials.rs" } },
                    { type: "text", text: "Updated credentials.rs so TYPO_AGENT_DIR stays isolated." }
                ]
            }
        }
        .dump(),
    ];
    fs::write(&session_file, lines.join("\n") + "\n").unwrap();

    let stats = typo::journal::collect_from_sessions(&tmp.path().join("sessions"), Some(3_600_000));
    assert_eq!(stats.sessions, 1);
    assert!(stats.turns >= 1);
    assert_eq!(stats.tool_calls, 1);
    assert_eq!(stats.tools.get("edit").copied(), Some(1));

    let summary = typo::journal::JournalSummary {
        generated_at_ms: now_ms + 5000,
        window_label: "last 1h".to_owned(),
        model_used: "deterministic".to_owned(),
        headline: "Isolated FreePi credentials for custom agent dirs".to_owned(),
        completed: vec!["Updated src/freepi/credentials.rs".to_owned()],
        in_progress: vec!["Adding integration test coverage".to_owned()],
        next_steps: vec!["Run platform matrix CI".to_owned()],
        waiting_on_user: vec![],
        notable_decisions: vec!["Kept zero-mock real-binary tests".to_owned()],
        stats,
    };

    let roundtrip =
        typo::journal::JournalSummary::from_json(&summary.to_json()).expect("json roundtrip");
    assert_eq!(roundtrip.headline, summary.headline);
    assert_eq!(roundtrip.completed, summary.completed);

    let card = typo::journal::render_ansi_card(&summary, None);
    assert!(card.contains("What Was Done"));
    assert!(card.contains("Working On"));
    assert!(card.contains("Up Next"));
    assert!(card.contains("Isolated FreePi credentials"));

    let html_out = tmp.path().join("journal.html");
    let written = typo::journal::write_html_dashboard(&summary, Some(&html_out)).expect("html");
    assert_eq!(written, html_out);
    let html = fs::read_to_string(&html_out).unwrap();
    assert!(
        html.to_ascii_lowercase().contains("<!doctype html>"),
        "expected HTML doctype in dashboard"
    );
    assert!(html.contains("Isolated FreePi credentials for custom agent dirs"));
    assert!(html.contains("What Was Done"));
}

#[test]
fn sound_non_interactive_cli_is_silent_and_cues_are_valid() {
    let tmp = TempDir::new("sound-cli");
    let out = Command::new(typo_bin())
        .args(["guide", "settings"])
        .env("TYPO_AGENT_DIR", tmp.path())
        .env("TMPDIR", tmp.path())
        .output()
        .expect("run typo guide settings");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("`sound`"),
        "guide settings should document `sound`: {stdout}"
    );
    // Non-interactive commands must never materialize CAF files in TMPDIR.
    assert!(!tmp.path().join("typo-bloom.caf").exists());
    assert!(!tmp.path().join("typo-success.caf").exists());

    // All 7 embedded cues must carry valid Apple CAF headers.
    for cue in [
        typo::sound::Cue::Bloom,
        typo::sound::Cue::Success,
        typo::sound::Cue::Error,
        typo::sound::Cue::Press,
        typo::sound::Cue::Click,
        typo::sound::Cue::Release,
        typo::sound::Cue::Toggle,
    ] {
        assert_eq!(&cue.bytes()[..4], b"caff", "invalid CAF: {}", cue.name());
    }
}

#[test]
fn deferred_search_skills_threshold_and_project_skill_preservation() {
    let tmp = TempDir::new("skills-defer");
    let global_skills = tmp.path().join("agent/skills");
    let proj_skills = tmp.path().join("work/.pi/skills/proj-only");
    fs::create_dir_all(&global_skills).unwrap();
    fs::create_dir_all(&proj_skills).unwrap();

    let mut catalog = typo::skills::Skills::default();

    // Seed 18 real global skills (>15 deferral threshold).
    for i in 0..18 {
        let dir = global_skills.join(format!("skill-{i:02}"));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("SKILL.md");
        fs::write(
            &file,
            format!(
                "---\nname: skill-{i:02}\ndescription: Global specialty skill number {i:02}\n---\nBody {i:02}\n"
            ),
        )
        .unwrap();
        catalog.add_discovered(&file, "user", Some(&global_skills));
    }

    // Seed 1 real project skill.
    let proj_file = proj_skills.join("SKILL.md");
    fs::write(
        &proj_file,
        "---\nname: proj-only\ndescription: Project-local specialty skill\n---\nProject body\n",
    )
    .unwrap();
    catalog.add_discovered(&proj_file, "project", Some(&proj_skills));

    assert!(
        catalog.needs_search(),
        "18 global skills must activate deferred search_skills"
    );

    let prompt_section = catalog.section(&["read", "search_skills"]);
    assert!(
        prompt_section.contains("proj-only"),
        "project skill must remain inlined in <available_skills>: {prompt_section}"
    );
    assert!(
        !prompt_section.contains("skill-07"),
        "global skills above threshold should be deferred behind search_skills: {prompt_section}"
    );

    let search_hits = catalog.search("number 07", 5);
    assert!(
        search_hits.contains("skill-07"),
        "search_skills query should locate deferred global skill: {search_hits}"
    );
}

#[cfg(unix)]
#[test]
fn interactive_pty_newer_slash_commands_and_controls() {
    let script = r#"
import fcntl, json, os, pty, select, struct, subprocess, sys, tempfile, termios, time
from pathlib import Path
import re

exe = sys.argv[1]

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    work = root / "work"
    agent = root / "agent"
    work.mkdir()
    agent.mkdir()
    # Pre-seed theme + tutorial-offered so startup lands directly on the prompt.
    (agent / "settings.json").write_text(json.dumps({"theme": "obsidian"}))
    (agent / ".tutorial-offered").write_text("1\n")

    m, s = pty.openpty()
    fcntl.ioctl(s, termios.TIOCSWINSZ, struct.pack("HHHH", 34, 120, 0, 0))
    # Strict allowlisted env so NO host provider API keys can leak into the child
    # (prevents /tutorial or any command from ever making a real network/model call).
    env = {
        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
        "HOME": str(root),
        "TYPO_AGENT_DIR": str(agent),
        "COLORTERM": "truecolor",
        "TERM": "xterm-256color",
        "CI": "1",
        "LANG": "en_US.UTF-8",
    }

    p = subprocess.Popen(
        [exe, "--tui-mode", "regular", "--offline", "--no-extensions"],
        cwd=str(work), env=env, stdin=s, stdout=s, stderr=s
    )
    os.close(s)
    buf = bytearray()

    def drain(secs=0.4):
        end = time.monotonic() + secs
        while time.monotonic() < end:
            if select.select([m], [], [], 0.05)[0]:
                try:
                    chunk = os.read(m, 32768)
                except OSError:
                    break
                if not chunk:
                    break
                buf.extend(chunk)

    # Match what is on screen: no escape codes, and column padding counts as one space.
    def plain():
        text = re.sub(rb"\x1b\[[0-9;?]*[A-Za-z]|\x1b\][^\x07]*\x07", b"", bytes(buf))
        return re.sub(rb" +", b" ", text)

    def wait_for(needle, timeout=10.0):
        end = time.monotonic() + timeout
        while needle not in plain():
            assert time.monotonic() < end, (needle, p.poll(), bytes(buf[-1600:]))
            if select.select([m], [], [], 0.05)[0]:
                try:
                    chunk = os.read(m, 32768)
                except OSError:
                    break
                if not chunk:
                    break
                buf.extend(chunk)

    try:
        wait_for(b"Welcome to Typo!")
        drain(0.3)

        # The default-on idle checkpoint can be disabled and re-enabled without
        # changing ordinary auto-compaction.
        buf.clear()
        os.write(m, b"/settings\r")
        wait_for(b"Idle compaction")
        os.write(m, b"idle compaction")
        wait_for(b"Idle compaction on")
        for value in (False, True):
            buf.clear()
            os.write(m, b"\r")
            wait_for(b"Idle compaction " + (b"on" if value else b"off"))
            saved = json.loads((agent / "settings.json").read_text())
            assert saved["idleCompaction"] is value
            assert saved.get("compaction", {}).get("enabled", True) is True
        os.write(m, b"\x1b")
        drain(0.3)

        # 1. /help lists newer commands
        buf.clear()
        os.write(m, b"/help\r")
        wait_for(b"/sound [on|off|max]")
        wait_for(b"/journal [now|off]")
        wait_for(b"/tutorial [topic|off]")
        wait_for(b"/shells")
        wait_for(b"/freehand")

        # 2. /sound lifecycle + settings.json persistence
        buf.clear()
        os.write(m, b"/sound max\r")
        wait_for(b"Interface sounds: max")
        buf.clear()
        os.write(m, b"/sound off\r")
        wait_for(b"Interface sounds: off")
        buf.clear()
        os.write(m, b"/sound\r")
        wait_for(b"Interface sounds: on")

        # 3. /freehand on -> status -> off (exact state transition notices)
        buf.clear()
        os.write(m, b"/freehand on\r")
        wait_for(b"Freehand mode ON")
        buf.clear()
        os.write(m, b"/freehand status\r")
        wait_for(b"Freehand mode: ON")
        buf.clear()
        os.write(m, b"/freehand off\r")
        wait_for(b"Freehand mode OFF")

        # 4. /tutorial needs a model, and says so instead of switching silently
        buf.clear()
        os.write(m, b"/tutorial\r")
        wait_for(b"The tour needs a model.")
        buf.clear()
        os.write(m, b"/tutorial off\r")
        wait_for(b"Agent mode: default (off)")

        # 5. /journal status -> off -> 10m
        buf.clear()
        os.write(m, b"/journal status\r")
        wait_for(b"Journal")
        buf.clear()
        os.write(m, b"/journal off\r")
        wait_for(b"Periodic journal disabled")
        buf.clear()
        os.write(m, b"/journal 10m\r")
        wait_for(b"every 10m")

        # 6. /shells and /workflow list (the panel, and the empty-state notice)
        buf.clear()
        os.write(m, b"/shells\r")
        wait_for(b"Nothing is running")
        os.write(m, b"\x1b")
        drain(0.3)
        buf.clear()
        os.write(m, b"/workflow list\r")
        wait_for(b"No saved workflows yet.")

        # 7. /login picker shows Type to search, typing filters to the add-your-own-provider row, Esc cancels cleanly
        buf.clear()
        os.write(m, b"/login\r")
        wait_for(b"Connect a provider")
        wait_for(b"paste an address")
        buf.clear()
        os.write(m, b"url")
        wait_for(b"Add a provider by address")
        os.write(m, b"\x1b")  # Esc cancel
        drain(0.3)

        # 8. Ctrl+T toggles hideThinkingBlock and persists
        buf.clear()
        os.write(m, b"\x14")
        wait_for(b"Thinking blocks: hidden")

        # Exit cleanly
        os.write(m, b"/exit\r")
        end = time.monotonic() + 5.0
        while p.poll() is None and time.monotonic() < end:
            if select.select([m], [], [], 0.05)[0]:
                try:
                    if not os.read(m, 32768):
                        break
                except OSError:
                    break
        rc = p.wait(timeout=2)
        assert rc == 0, f"expected clean exit, got {rc}"

        settings = json.loads((agent / "settings.json").read_text())
        assert settings.get("sound") == "on", settings
        assert settings.get("hideThinkingBlock") is True, settings
    finally:
        if p.poll() is None:
            p.kill()
            p.wait()
        os.close(m)
"#;

    let status = Command::new("python3")
        .args(["-c", script, typo_bin()])
        .status()
        .expect("run python3 PTY test");
    assert!(status.success(), "interactive PTY feature parity test failed");
}

#[cfg(unix)]
#[test]
fn fullscreen_pty_pageup_pagedown_scroll_and_exit() {
    let script = r#"
import fcntl, json, os, pty, select, signal, struct, subprocess, sys, tempfile, termios, time
from pathlib import Path

exe = sys.argv[1]

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    work = root / "work"
    agent = root / "agent"
    work.mkdir()
    agent.mkdir()
    (agent / "settings.json").write_text(json.dumps({"theme": "obsidian"}))
    (agent / ".tutorial-offered").write_text("1\n")

    # Seed a chained multi-turn Pi v3 session (linked via parentId) with enough
    # lines to overflow a 24-row fullscreen viewport.
    session_path = root / "scroll-session.jsonl"
    entries = [
        {"type": "session", "version": 3, "id": "scroll-1", "timestamp": "2026-12-10T10:00:00.000Z", "cwd": str(work)}
    ]
    prev_id = None
    for i in range(12):
        uid = f"u{i}"
        aid = f"a{i}"
        u_entry = {
            "type": "message", "id": uid, "timestamp": 1700000000000 + i * 2000,
            "message": {"role": "user", "content": [{"type": "text", "text": f"Question number {i} with padding text"}]}
        }
        if prev_id is not None:
            u_entry["parentId"] = prev_id
        entries.append(u_entry)
        entries.append({
            "type": "message", "id": aid, "parentId": uid, "timestamp": 1700000000000 + i * 2000 + 1000,
            "message": {"role": "assistant", "content": [{"type": "text", "text": f"Answer number {i}\nLine A\nLine B\nLine C"}]}
        })
        prev_id = aid
    session_path.write_text("\n".join(json.dumps(e) for e in entries) + "\n")

    m, s = pty.openpty()
    fcntl.ioctl(s, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 100, 0, 0))
    env = {
        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
        "HOME": str(root),
        "TYPO_AGENT_DIR": str(agent),
        "COLORTERM": "truecolor",
        "TERM": "xterm-256color",
        "CI": "1",
        "LANG": "en_US.UTF-8",
    }

    p = subprocess.Popen(
        [exe, "--tui-mode", "fullscreen", "--offline", "--no-extensions", "--session", str(session_path)],
        cwd=str(work), env=env, stdin=s, stdout=s, stderr=s
    )
    os.close(s)
    buf = bytearray()
    # Prompt frame at 80 columns: 80 U+2500 border cells followed by the SGR
    # reset a styled frame always appends. A wider border's suffix still contains
    # BORDER_80, so BORDER_81 rejects every run of 81+ cells.
    BORDER_80 = b"\xe2\x94\x80" * 80 + b"\x1b"
    BORDER_81 = b"\xe2\x94\x80" * 81 + b"\x1b"
    # Draft "h" with the cursor's reverse-video cell right after it.
    DRAFT_H = b"h\x1b[7m "

    def drain(secs=0.5):
        end = time.monotonic() + secs
        while time.monotonic() < end:
            if select.select([m], [], [], 0.05)[0]:
                try:
                    chunk = os.read(m, 32768)
                except OSError:
                    break
                if not chunk:
                    break
                buf.extend(chunk)

    def wait_for(needle, timeout=10.0):
        end = time.monotonic() + timeout
        while needle not in buf:
            assert time.monotonic() < end, (needle, p.poll(), bytes(buf[-1600:]))
            drain(0.1)

    def wait_for_frame(offset, needles, bans=(), timeout=10.0):
        # Poll until a complete ?2026h..?2026l frame beginning at/after `offset`
        # carries every needle and none of the bans.
        end = time.monotonic() + timeout
        while True:
            data = bytes(buf[offset:])
            i, h = 0, -1
            while (i := data.find(b"\x1b[", i)) >= 0:
                j = i + 2
                while j < len(data) and not 0x40 <= data[j] <= 0x7E:
                    j += 1
                seq = data[i:j + 1]
                if seq == b"\x1b[?2026h":
                    h = i
                elif seq == b"\x1b[?2026l" and h >= 0:
                    frame = data[h:j + 1]
                    h = -1
                    if all(n in frame for n in needles) and all(
                        n not in frame for n in bans
                    ):
                        return frame
                i = j + 1
            assert time.monotonic() < end, (needles, p.poll(), data[-1600:])
            drain(0.1)

    try:
        # Initial viewport is anchored at the bottom (Answer number 11 visible).
        wait_for(b"Answer number 11")

        # PageUp repeatedly -> earlier turns (e.g. Question number 0) must scroll into view.
        buf.clear()
        for _ in range(10):
            os.write(m, b"\x1b[5~")
            drain(0.08)
        wait_for(b"Question number 0")

        # PageDown repeatedly -> bottom turn (Answer number 11) must return to view.
        buf.clear()
        for _ in range(10):
            os.write(m, b"\x1b[6~")
            drain(0.08)
        wait_for(b"Answer number 11")

        # Typing, deleting, scrolling, Ctrl+O and resizing repaint live. Every
        # erase must sit inside a DEC synchronized-output frame, or the terminal
        # can show a blank prompt or screen before the repaint arrives (flicker).
        drain(0.5)
        while buf.rfind(b"\x1b[?2026h") > buf.rfind(b"\x1b[?2026l"):
            drain(0.05)  # Recording must not start inside a frame.
        buf.clear()
        for key in [b"h", b"i", b"\x7f", b"\x1b[5~", b"\x1b[6~"]:
            os.write(m, key)
            drain(0.15)

        # Ctrl+O expands tool output while the draft is open: the status note and
        # the live draft must land inside the same synchronized frame; the global
        # scan below asserts no erase is emitted outside one.
        ctrl_o = len(buf)
        os.write(m, b"\x0f")  # Ctrl+O: toggle tool output expansion.
        wait_for_frame(ctrl_o, [b"Tool output: expanded", DRAFT_H])

        # Resize to 20x80. Only a synchronized frame completed after this offset
        # can prove the resize redrew the screen; the earlier typing frames
        # cannot. The redrawn frame must carry exactly the 80-column top border
        # and the surviving draft "h".
        pre_resize = len(buf)
        fcntl.ioctl(m, termios.TIOCSWINSZ, struct.pack("HHHH", 20, 80, 0, 0))
        p.send_signal(signal.SIGWINCH)
        wait_for_frame(pre_resize, [BORDER_80, DRAFT_H], [BORDER_81])
        drain(0.2)

        def scan():
            out = bytes(buf)
            i, inside, frames = 0, False, 0
            while (i := out.find(b"\x1b[", i)) >= 0:
                j = i + 2
                while j < len(out) and not 0x40 <= out[j] <= 0x7E:
                    j += 1
                seq, near = out[i:j + 1], out[max(0, i - 60):j + 60]
                if seq == b"\x1b[?2026h":
                    assert not inside, ("nested frame", near)
                    inside = True
                elif seq == b"\x1b[?2026l":
                    assert inside, ("frame end without start", near)
                    inside, frames = False, frames + 1
                elif seq[-1:] in (b"J", b"K"):
                    assert inside, ("erase outside a synchronized frame", near)
                i = j + 1
            return inside, frames, out

        # Read on until the capture ends outside a frame. A fixed drain can snapshot between a
        # frame's begin and its end, and the scan reads that as an unclosed frame: that is how
        # this test failed on a loaded macOS runner (run 52334448507) with
        # `AssertionError: unclosed synchronized frame` while the frames were closing normally -
        # `frames >= 3` below passed in the same scan. Waiting does not weaken the check. A frame
        # the program never closes is still unclosed three seconds later, so a real fault fails
        # exactly as before; only the snapshot boundary stops inventing one.
        frame_deadline = time.monotonic() + 3.0
        inside, frames, out = scan()
        while inside and time.monotonic() < frame_deadline:
            drain(0.1)
            inside, frames, out = scan()
        assert not inside, ("unclosed synchronized frame", out[-400:])
        assert frames >= 3, ("expected live redraws as synchronized frames", frames, out[-1600:])
        os.write(m, b"\x7f")  # Empty the prompt ("h") before /exit.
        drain(0.2)

        # Exit cleanly.
        os.write(m, b"/exit\r")
        end = time.monotonic() + 5.0
        while p.poll() is None and time.monotonic() < end:
            drain(0.1)
        rc = p.wait(timeout=2)
        assert rc == 0, f"expected clean fullscreen exit, got {rc}"
    finally:
        if p.poll() is None:
            p.kill()
            p.wait()
        os.close(m)
"#;

    let status = Command::new("python3")
        .args(["-c", script, typo_bin()])
        .status()
        .expect("run python3 fullscreen PTY test");
    assert!(status.success(), "fullscreen PTY PageUp/PageDown test failed");
}
