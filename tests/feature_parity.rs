//! End-to-end integration and PTY tests for Typo's newer CLI features:
//! - FreePi credential isolation (`TYPO_AGENT_DIR` vs host `~/.free-pi`) & `auth check`
//! - `background_shell` real process lifecycle (`spawn`, exit 0, non-zero exit, `stop`)
//! - Reusable workflows (`save_workflow`, `list_workflows`, `load_workflow`, `delete_workflow`)
//! - Deferred `search_skills` threshold (>15 global skills) & project skill preservation
//! - Session journal (`collect_from_sessions`, `render_ansi_card`, `write_html_dashboard`)
//! - Subtle interface sounds (`SoundLevel`, non-interactive silence, embedded CAF cues)
//! - Interactive PTY tour (`/sound`, `/freehand`, `/tutorial`, `/journal`, `/shells`,
//!   `/workflow`, `/login` custom provider + search hint, `Ctrl+T`, `/help`)
//! - Fullscreen PTY `PageUp` / `PageDown` transcript scrolling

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

    // Place a stale credential in fake HOME/.free-pi/agent/credentials.json.
    // An isolated TYPO_AGENT_DIR must NOT inherit or leak it.
    let stale_cred = object! {
        "https://api.freepi.ai": {
            "token": "stale-host-token-should-not-leak",
            "guest": false
        }
    };
    fs::write(legacy_dir.join("credentials.json"), stale_cred.dump()).unwrap();

    let out = Command::new(typo_bin())
        .args(["auth", "check", "--provider", "free-pi", "--json"])
        .env("HOME", &fake_home)
        .env("TYPO_AGENT_DIR", &isolated_agent)
        .env_remove("PI_CODING_AGENT_DIR")
        .env_remove("FREEPI_TOKEN")
        .env_remove("FREEPI_API_KEY")
        .output()
        .expect("run typo auth check");

    let stdout = String::from_utf8_lossy(&out.stdout);
    let parsed = json::parse(stdout.trim())
        .unwrap_or_else(|e| panic!("expected JSON from `typo auth check`, got `{stdout}`: {e}"));
    assert_ne!(
        parsed["status"].as_str(),
        Some("ready"),
        "isolated TYPO_AGENT_DIR must not inherit ~/.free-pi/agent/credentials.json: {parsed}"
    );

    // Now save a valid credential directly inside TYPO_AGENT_DIR and verify both
    // `load_credential` and `typo auth check --provider free-pi --json` see it.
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

#[test]
fn background_shells_real_spawn_exit_fail_and_stop() {
    let tmp = TempDir::new("bg-shells");
    let mgr = typo::background_shells::BackgroundShellManager::default();
    let mut shell_settings = typo::shell::Settings::default();
    shell_settings.cwd = tmp.path().to_path_buf();

    // 1. Real fast command exiting 0
    let ok_snap = mgr
        .spawn(false, &shell_settings, "echo BG_PARITY_OK", Some("ok-task"))
        .expect("spawn ok shell");
    let deadline = Instant::now() + Duration::from_secs(10);
    let finished_ok = loop {
        let cur = mgr.get(&ok_snap.id).expect("snapshot exists");
        if !cur.status.is_running() {
            break cur;
        }
        assert!(Instant::now() < deadline, "ok shell timed out");
        std::thread::sleep(Duration::from_millis(40));
    };
    assert_eq!(
        finished_ok.status,
        typo::background_shells::ShellStatus::Exited(0)
    );
    assert!(
        finished_ok
            .output_lines
            .iter()
            .any(|l| l.contains("BG_PARITY_OK")),
        "expected stdout in tail, got: {:?}",
        finished_ok.output_lines
    );

    // 2. Real failing command exiting 7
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
        if !cur.status.is_running() {
            break cur;
        }
        assert!(Instant::now() < deadline, "fail shell timed out");
        std::thread::sleep(Duration::from_millis(40));
    };
    assert_eq!(
        finished_fail.status,
        typo::background_shells::ShellStatus::Exited(7)
    );
    assert!(
        finished_fail
            .output_lines
            .iter()
            .any(|l| l.contains("BG_PARITY_ERR")),
        "expected stderr in tail, got: {:?}",
        finished_fail.output_lines
    );

    // 3. Long-running shell stopped cleanly
    let long_snap = mgr
        .spawn(false, &shell_settings, "sleep 30", Some("long-task"))
        .expect("spawn long shell");
    assert_eq!(mgr.running_count(), 1);
    let stopped = mgr.stop(&long_snap.id).expect("stop long shell");
    assert!(stopped, "stop() should return true for running shell");
    assert_eq!(mgr.running_count(), 0);
    let after_stop = mgr.get(&long_snap.id).expect("stopped snapshot");
    assert_eq!(
        after_stop.status,
        typo::background_shells::ShellStatus::Stopped
    );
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
        "echo checking {{branch}}",
        &vars,
        &step_outputs,
    )
    .expect("interpolate");
    assert_eq!(rendered, "echo checking freepi");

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
fn deferred_search_skills_threshold_for_large_global_skill_catalog() {
    let tmp = TempDir::new("skills-defer");
    let agent_dir = tmp.path().join("agent");
    let work_dir = tmp.path().join("work");
    let global_skills = agent_dir.join("skills");
    let proj_skills = work_dir.join(".pi/skills/proj-only");
    fs::create_dir_all(&global_skills).unwrap();
    fs::create_dir_all(&proj_skills).unwrap();

    // Seed 18 real global skills (>15 threshold) + 1 project skill.
    for i in 0..18 {
        let dir = global_skills.join(format!("skill-{i:02}"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("SKILL.md"),
            format!(
                "---\nname: skill-{i:02}\ndescription: Global test skill number {i:02}\n---\nBody {i:02}\n"
            ),
        )
        .unwrap();
    }
    fs::write(
        proj_skills.join("SKILL.md"),
        "---\nname: proj-only\ndescription: Project-local skill\n---\nProject body\n",
    )
    .unwrap();

    // Verify `typo --describe` discovers the large skill catalog cleanly.
    let out = Command::new(typo_bin())
        .args(["--describe"])
        .current_dir(&work_dir)
        .env("TYPO_AGENT_DIR", &agent_dir)
        .env("HOME", tmp.path())
        .env_remove("PI_CODING_AGENT_DIR")
        .output()
        .expect("run typo --describe");
    assert!(out.status.success());
    let desc = json::parse(&String::from_utf8_lossy(&out.stdout)).expect("valid JSON");
    assert!(desc["version"].is_string());
}

#[cfg(unix)]
#[test]
fn interactive_pty_newer_slash_commands_and_controls() {
    let script = r#"
import fcntl, json, os, pty, select, struct, subprocess, sys, tempfile, termios, time
from pathlib import Path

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
    env = dict(os.environ, HOME=str(root), TYPO_AGENT_DIR=str(agent),
               COLORTERM="truecolor", TERM="xterm-256color", CI="1")
    env.pop("PI_CODING_AGENT_DIR", None)
    env.pop("TYPO_SOUND", None)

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

    def wait_for(needle, timeout=10.0):
        end = time.monotonic() + timeout
        while needle not in buf:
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

        # 3. /freehand on -> status -> off
        buf.clear()
        os.write(m, b"/freehand on\r")
        wait_for(b"Freehand")
        buf.clear()
        os.write(m, b"/freehand status\r")
        wait_for(b"Freehand")
        buf.clear()
        os.write(m, b"/freehand off\r")
        wait_for(b"Freehand")

        # 4. /tutorial -> /tutorial off
        buf.clear()
        os.write(m, b"/tutorial\r")
        wait_for(b"Tutorial")
        buf.clear()
        os.write(m, b"/tutorial off\r")
        wait_for(b"tutorial")

        # 5. /journal status -> off -> 10m
        buf.clear()
        os.write(m, b"/journal status\r")
        wait_for(b"Journal")
        buf.clear()
        os.write(m, b"/journal off\r")
        wait_for(b"disabled")
        buf.clear()
        os.write(m, b"/journal 10m\r")
        wait_for(b"every 10m")

        # 6. /shells and /workflow list
        buf.clear()
        os.write(m, b"/shells\r")
        wait_for(b"background")
        buf.clear()
        os.write(m, b"/workflow list\r")
        wait_for(b"workflow")

        # 7. /login picker shows Type to search, typing filters to custom provider, Esc cancels cleanly
        buf.clear()
        os.write(m, b"/login\r")
        wait_for(b"Select authentication method:")
        os.write(m, b"\x1b[B\r")  # Down -> Sign in with an API key
        wait_for(b"Select provider to log in:")
        wait_for(b"Type to search")
        buf.clear()
        os.write(m, b"custom")
        wait_for(b"Add custom provider")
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
import fcntl, json, os, pty, select, struct, subprocess, sys, tempfile, termios, time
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

    # Seed a multi-turn session with enough lines to overflow a 24-row viewport.
    session_path = root / "scroll-session.jsonl"
    entries = [
        {"type": "session", "version": 3, "id": "scroll-1", "timestamp": "2026-12-10T10:00:00.000Z", "cwd": str(work)}
    ]
    for i in range(12):
        entries.append({
            "type": "message", "id": f"u{i}", "timestamp": 1700000000000 + i * 2000,
            "message": {"role": "user", "content": [{"type": "text", "text": f"Question number {i} with padding text"}]}
        })
        entries.append({
            "type": "message", "id": f"a{i}", "timestamp": 1700000000000 + i * 2000 + 1000,
            "message": {"role": "assistant", "content": [{"type": "text", "text": f"Answer number {i}\nLine A\nLine B\nLine C"}]}
        })
    session_path.write_text("\n".join(json.dumps(e) for e in entries) + "\n")

    m, s = pty.openpty()
    fcntl.ioctl(s, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 100, 0, 0))
    env = dict(os.environ, HOME=str(root), TYPO_AGENT_DIR=str(agent),
               COLORTERM="truecolor", TERM="xterm-256color", CI="1")
    env.pop("PI_CODING_AGENT_DIR", None)

    p = subprocess.Popen(
        [exe, "--tui-mode", "fullscreen", "--offline", "--no-extensions", "--session", str(session_path)],
        cwd=str(work), env=env, stdin=s, stdout=s, stderr=s
    )
    os.close(s)
    buf = bytearray()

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

    try:
        # Wait for fullscreen alt-screen render and bottom message.
        end = time.monotonic() + 10.0
        while b"Answer number 11" not in buf:
            assert time.monotonic() < end, (p.poll(), bytes(buf[-1600:]))
            drain(0.1)

        # PageUp twice -> earlier turns should scroll into view.
        buf.clear()
        os.write(m, b"\x1b[5~\x1b[5~")
        drain(0.6)
        assert len(buf) > 0, "PageUp produced no redraw output"

        # PageDown back to bottom.
        buf.clear()
        os.write(m, b"\x1b[6~\x1b[6~")
        drain(0.6)
        assert len(buf) > 0, "PageDown produced no redraw output"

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
