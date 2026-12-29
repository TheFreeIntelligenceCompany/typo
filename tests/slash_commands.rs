//! End-to-end PTY integration tests exercising Typo's interactive slash
//! commands under Kitty keyboard protocol (Ghostty / cmux / Kitty / WezTerm).

#[cfg(unix)]
#[test]
fn interactive_slash_commands_work_end_to_end_under_kitty_protocol() {
    use std::process::Command;

    let script = r#"
import fcntl, json, os, pty, select, struct, subprocess, sys, tempfile, termios, time
from pathlib import Path

exe = sys.argv[1]

def spawn_kitty_session(agent_dir, work_dir, extra_args=()):
    m, s = pty.openpty()
    fcntl.ioctl(s, termios.TIOCSWINSZ, struct.pack("HHHH", 34, 120, 0, 0))
    env = dict(os.environ, HOME=str(work_dir.parent), TYPO_AGENT_DIR=str(agent_dir),
               TYPO_OFFLINE="1", COLORTERM="truecolor", TERM="xterm-256color")
    env.pop("PI_CODING_AGENT_DIR", None)
    p = subprocess.Popen([exe, "--no-extensions", *extra_args], cwd=str(work_dir), env=env,
                         stdin=s, stdout=s, stderr=s)
    os.close(s)
    buf = bytearray()
    replied_kitty = [False]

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
                if not replied_kitty[0] and b"\x1b[?u" in buf:
                    replied_kitty[0] = True
                    os.write(m, b"\x1b[?0u\x1b[?1;2c")

    def drain_exit(timeout=5.0):
        end = time.monotonic() + timeout
        while p.poll() is None and time.monotonic() < end:
            if select.select([m], [], [], 0.05)[0]:
                try:
                    if not os.read(m, 32768):
                        break
                except OSError:
                    break
        rc = p.wait(timeout=2)
        os.close(m)
        return rc

    return p, m, buf, wait_for, drain_exit

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    work = root / "work"
    agent = root / "agent"
    work.mkdir()
    agent.mkdir()
    (agent / "settings.json").write_text('{"freeModeAtStartup": false}')

    # 1. Fresh launch: First-run Color Mode Picker + Kitty arrows + /exit
    p, m, buf, wait_for, drain_exit = spawn_kitty_session(agent, work)
    try:
        wait_for("Welcome to Typo · Theme".encode())
        buf.clear()
        os.write(m, b"\x1b[1;1:1B\x1b[1;1:3B")  # Down -> Ember
        wait_for(b"\x1b[48;2;11;9;8m")
        buf.clear()
        os.write(m, b"\x1b[1;1:1A\x1b[1;1:3A")  # Up -> Obsidian
        wait_for(b"\x1b[48;2;0;0;0m")
        buf.clear()
        os.write(m, b"\x1b[13;1:1u")            # Enter -> save Obsidian
        wait_for(b"Welcome to Typo!")
        wait_for(("╭" + "─" * 116 + "╮").encode())

        # /help
        buf.clear()
        os.write(m, b"/help\r")
        # /help is taller than the 34-row viewport; its last row stays on screen.
        wait_for(b"/feedback")
        wait_for(b"/quit")

        # Unknown slash command without a model gives helpful error (not "No API key found")
        buf.clear()
        os.write(m, b"/doesnotexist\r")
        wait_for(b'Unknown command "/doesnotexist"')

        # /name + /session
        buf.clear()
        os.write(m, b"/name smoke-check\r")
        wait_for(b"Session name set: smoke-check")
        buf.clear()
        os.write(m, b"/session\r")
        wait_for(b"smoke-check")

        # /hotkeys
        buf.clear()
        os.write(m, b"/hotkeys\r")
        wait_for(b"Slash commands")

        # /theme ember + /theme obsidian (single Enter!)
        buf.clear()
        os.write(m, b"/theme ember\r")
        wait_for(b"\x1b[48;2;11;9;8m")
        buf.clear()
        os.write(m, b"/theme obsidian\r")
        wait_for(b"\x1b[48;2;0;0;0m")

        # /provider -> custom server -> offline model setup (ollama / qwen3:32b)
        buf.clear()
        os.write(m, b"/provider\r")
        # The overview's own row, whether or not Claude Code is installed and listed above it.
        wait_for(b"Connect another")
        buf.clear()
        os.write(m, b"\x1b[27;1:1u")
        # Only what the dialog covered is painted again, so wait for the chat behind it.
        wait_for(b"Run bash command")
        os.write(m, b"/provider custom\r")
        wait_for(b"Add a provider")
        os.write(m, b"ollama\r")  # a local server is not asked for a key
        wait_for(b"You are offline")
        os.write(m, b"\x1b[13;1:1u")
        wait_for("Add a model \u00b7 ".encode())
        os.write(m, b"qwen3:32b\r")
        wait_for(b"Saved Ollama.")

        # /settings open + Kitty Down + Esc
        buf.clear()
        os.write(m, b"/settings\r")
        wait_for(b"Settings")
        buf.clear()
        os.write(m, b"\x1b[1;1:1B\x1b[1;1:3B\x1b[27;1:1u")
        # What was printed before it is still there.
        wait_for(b"Saved Ollama.")

        # /clear resets session cleanly
        buf.clear()
        os.write(m, b"/clear\r")
        wait_for(b"Welcome to Typo!")

        # /exit exits cleanly with status 0
        os.write(m, b"/exit\r")
        assert drain_exit() == 0
    except Exception:
        if p.poll() is None:
            p.kill()
        raise

    # 2. Verify /q exits cleanly too
    p, m, buf, wait_for, drain_exit = spawn_kitty_session(agent, work)
    try:
        wait_for(b"Welcome to Typo!")
        os.write(m, b"/q\r")
        assert drain_exit() == 0
    except Exception:
        if p.poll() is None:
            p.kill()
        raise

    # 3. Verify /quit exits cleanly too
    p, m, buf, wait_for, drain_exit = spawn_kitty_session(agent, work)
    try:
        wait_for(b"Welcome to Typo!")
        os.write(m, b"/quit\r")
        assert drain_exit() == 0
    except Exception:
        if p.poll() is None:
            p.kill()
        raise

    models = json.loads((agent / "models.json").read_text())
    assert any(model["id"] == "qwen3:32b" for model in models["providers"]["ollama"]["models"])
"#;

    let status = Command::new("python3")
        .arg("-c")
        .arg(script)
        .arg(env!("CARGO_BIN_EXE_typo"))
        .status()
        .expect("run python3 slash command PTY suite");
    assert!(status.success(), "slash command PTY suite failed");
}

#[cfg(unix)]
#[test]
fn ux_walker_regressions_fixed_under_kitty_protocol() {
    use std::process::Command;

    let script = r#"
import fcntl, json, os, pty, select, struct, subprocess, sys, tempfile, termios, time
from pathlib import Path

exe = sys.argv[1]

def spawn(agent_dir, work_dir, extra_args=()):
    m, s = pty.openpty()
    fcntl.ioctl(s, termios.TIOCSWINSZ, struct.pack("HHHH", 34, 120, 0, 0))
    env = dict(os.environ, HOME=str(work_dir.parent), TYPO_AGENT_DIR=str(agent_dir),
               TYPO_OFFLINE="1", COLORTERM="truecolor", TERM="xterm-256color")
    for k in list(env):
        # AWS credentials connect Bedrock, which would be a second provider.
        if k.endswith("_API_KEY") or k.startswith(("PI_", "AWS_")):
            env.pop(k, None)
    p = subprocess.Popen([exe, "--no-extensions", *extra_args], cwd=str(work_dir), env=env,
                         stdin=s, stdout=s, stderr=s)
    os.close(s)
    buf = bytearray()
    replied = [False]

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
                if not replied[0] and b"\x1b[?u" in buf:
                    replied[0] = True
                    os.write(m, b"\x1b[?7u\x1b[?1;2c")

    def drain_exit(timeout=5.0):
        end = time.monotonic() + timeout
        while p.poll() is None and time.monotonic() < end:
            if select.select([m], [], [], 0.05)[0]:
                try:
                    if not os.read(m, 32768):
                        break
                except OSError:
                    break
        rc = p.wait(timeout=2)
        os.close(m)
        return rc

    return p, m, buf, wait_for, drain_exit

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    work = root / "work"
    agent = root / "agent"
    work.mkdir()
    agent.mkdir()
    (agent / "settings.json").write_text('{"freeModeAtStartup": false}')

    # 1. Onboarding: Paper -> System emits \x1b[0m\x1b[H\x1b[J (no BCE leak), Ctrl+D dismisses cleanly
    p, m, buf, wait_for, drain_exit = spawn(agent, work)
    try:
        wait_for("Welcome to Typo · Theme".encode())
        buf.clear()
        os.write(m, b"4")  # Paper
        wait_for(b"\x1b[48;2;248;246;241m")
        buf.clear()
        os.write(m, b"5")  # System
        wait_for(b"\x1b[0m\x1b[H\x1b[J")
        buf.clear()
        os.write(m, b"\x1b[100;5:1u")  # Kitty Ctrl+D dismisses onboarding
        wait_for(b"Welcome to Typo!")

        # /logout with empty auth.json shows visible notice (not wiped by redraw)
        buf.clear()
        os.write(m, b"/logout\r")
        wait_for(b"No keys or sign-ins to remove")

        # /tree on empty session prints inline notice without opening empty modal
        buf.clear()
        os.write(m, b"/tree\r")
        wait_for(b"No messages yet. Send one, then /tree")

        # /theme paper/ is rejected instead of silently autocompleting to /theme paper
        buf.clear()
        os.write(m, b"/theme paper/\r")
        wait_for(b'No theme "paper/"')

        # /help ends with Quick Start, so a newcomer sees /login first; /hotkeys includes Paste image
        buf.clear()
        os.write(m, b"/help\r")
        wait_for(b"/login")
        buf.clear()
        os.write(m, b"/hotkeys\r")
        wait_for(b"Paste image from clipboard")

        # /provider custom: invalid endpoint retry, then offline manual model save
        buf.clear()
        os.write(m, b"/provider custom\r")
        wait_for(b"Add a provider")
        os.write(m, b"ftp://my-proxy:9999/v1\r")
        wait_for(b"Addresses start with https:// or http://.")
        os.write(m, b"\x1b[117;5:1u")  # Ctrl+U clear
        os.write(m, b"http://my-proxy:9999/v1\r")
        wait_for(b"API key")
        os.write(m, b"\r")  # blank key is valid for offline setup
        wait_for(b"You are offline")
        os.write(m, b"\x1b[13;1:1u")  # enter a model ID manually
        wait_for("Add a model \u00b7 ".encode())
        os.write(m, b"proxy-m1\r")
        wait_for(b"Saved my-proxy.")

        # /model add is NOT hijacked by fuzzy model autocomplete + inline context window validation
        buf.clear()
        os.write(m, b"/model add\r")
        wait_for(b"Add a model to which provider?")
        os.write(m, b"\x1b[13;1:1u")  # select active provider my-proxy
        wait_for(b"Type the model ID")
        os.write(m, b"proxy-m2\r")
        wait_for(b"Context window")
        buf.clear()
        os.write(m, b"1M\r")  # invalid -> inline error, does NOT abort
        wait_for(b"Enter a number of tokens")
        os.write(m, b"\x1b[117;5:1u")  # Ctrl+U clear
        buf.clear()
        os.write(m, b"128000\r")
        wait_for(b"Added proxy-m2")

        # /model picker shows "Enter choose" and Ctrl+U clears Search:
        buf.clear()
        os.write(m, b"/model\r")
        wait_for(b"Select model")
        wait_for(b"select")
        os.write(m, b"zzzzzz")
        wait_for(b"No models match")
        buf.clear()
        os.write(m, b"\x1b[117;5:1u")  # Ctrl+U clears search
        wait_for(b"proxy-m2")  # the [ my-proxy ] tab drops the provider prefix
        os.write(m, b"\x1b[27;1:1u")  # Esc

        # /trust save redraws Welcome Card cleanly + shows confirmation
        buf.clear()
        os.write(m, b"/trust\r")
        wait_for(b"Project trust")
        buf.clear()
        os.write(m, b"\x1b[13;1:1u")
        wait_for(b"Welcome to Typo!")
        wait_for(b"Saved trust decision: trusted")

        os.write(m, b"/exit\r")
        assert drain_exit() == 0
    except Exception:
        if p.poll() is None:
            p.kill()
        raise

    models = json.loads((agent / "models.json").read_text())
    assert "my-proxy" in models["providers"], models
    ids = [m["id"] for m in models["providers"]["my-proxy"]["models"]]
    assert ids == ["proxy-m1", "proxy-m2"], ids
"#;

    let status = Command::new("python3")
        .arg("-c")
        .arg(script)
        .arg(env!("CARGO_BIN_EXE_typo"))
        .status()
        .expect("run ux walker regression suite");
    assert!(status.success(), "ux walker regression suite failed");
}

#[cfg(unix)]
#[test]
fn a_shell_command_and_mcp_add_work_with_nothing_connected() {
    let script = r#"
import os, pty, select, subprocess, sys, tempfile, time
with tempfile.TemporaryDirectory() as folder:
    m, s = pty.openpty()
    p = subprocess.Popen([sys.argv[1], "--no-session"], cwd=folder,
        env={"PATH": os.environ["PATH"], "HOME": folder, "PI_CODING_AGENT_DIR": folder, "TYPO_OFFLINE": "1"},
        stdin=s, stdout=s, stderr=s)
    os.close(s)
    seen = bytearray()
    def wait_for(needle):
        end = time.monotonic() + 15
        while needle not in seen:
            assert select.select([m], [], [], max(0, end - time.monotonic()))[0], (needle, bytes(seen[-1500:]))
            seen.extend(os.read(m, 16384))
    wait_for(b"not connected")
    os.write(m, b"!echo shell-$((40+2))\r")
    wait_for(b"shell-42")
    os.write(m, b"/mcp add npx -y some-package\r")
    wait_for(b"Give the server a name first")
    assert not os.path.exists(os.path.join(folder, "mcp.json"))
    os.write(m, b"/mcp add notes -- definitely-not-a-program\r")
    wait_for(b"Added global MCP server")
    with open(os.path.join(folder, "mcp.json")) as config:
        assert '"definitely-not-a-program"' in config.read()
    p.kill()
    p.wait()
"#;
    let status = std::process::Command::new("python3")
        .args(["-c", script, env!("CARGO_BIN_EXE_typo")])
        .status()
        .expect("run python3 PTY suite");
    assert!(status.success(), "!command did not run without a provider");
}

#[cfg(unix)]
#[test]
fn a_command_line_prompt_starting_with_a_bang_is_not_run() {
    // The model's server is a closed port: the prompt goes there and fails, and nothing runs.
    let script = r#"
import os, pty, select, subprocess, sys, tempfile, time
with tempfile.TemporaryDirectory() as folder:
    with open(os.path.join(folder, "models.json"), "w") as models:
        models.write('{"providers":{"local":{"baseUrl":"http://127.0.0.1:9/v1","api":"openai-completions","apiKey":"none","models":[{"id":"m"}]}}}')
    m, s = pty.openpty()
    p = subprocess.Popen([sys.argv[1], "--no-session", "--provider", "local", "--model", "m", "!touch marker"], cwd=folder,
        env={"PATH": os.environ["PATH"], "HOME": folder, "PI_CODING_AGENT_DIR": folder, "TYPO_OFFLINE": "1"},
        stdin=s, stdout=s, stderr=s)
    os.close(s)
    seen = bytearray()
    end = time.monotonic() + 40
    while time.monotonic() < end and b"127.0.0.1:9" not in seen:
        if select.select([m], [], [], 0.1)[0]:
            seen.extend(os.read(m, 16384))
    p.kill()
    p.wait()
    assert not os.path.exists(os.path.join(folder, "marker")), "the prompt ran as a shell command"
    assert b"127.0.0.1:9" in seen, bytes(seen[-1500:])
"#;
    let status = std::process::Command::new("python3")
        .args(["-c", script, env!("CARGO_BIN_EXE_typo")])
        .status()
        .expect("run python3 PTY suite");
    assert!(status.success(), "a command-line prompt ran as a shell command");
}

#[cfg(unix)]
#[test]
fn an_imported_conversation_keeps_its_stricter_permission_mode() {
    let script = r#"
import json, os, pty, select, subprocess, sys, tempfile, time
with tempfile.TemporaryDirectory() as folder:
    # Loose .jsonl files in the agent directory are moved at startup.
    os.mkdir(os.path.join(folder, "kept"))
    with open(os.path.join(folder, "kept", "old.jsonl"), "w") as old:
        stamp = "2026-01-01T00:00:00.000Z"
        old.write(json.dumps({"type": "session", "version": 3, "id": "old", "timestamp": stamp, "cwd": os.path.realpath(folder)}) + "\n")
        old.write(json.dumps({"type": "custom", "customType": "typo.permission-mode", "data": {"mode": "read-only"}, "id": "a", "parentId": None, "timestamp": stamp}) + "\n")
    m, s = pty.openpty()
    p = subprocess.Popen([sys.argv[1]], cwd=folder,
        env={"PATH": os.environ["PATH"], "HOME": folder, "PI_CODING_AGENT_DIR": folder, "TYPO_OFFLINE": "1"},
        stdin=s, stdout=s, stderr=s)
    os.close(s)
    seen = bytearray()
    def wait_for(needle):
        end = time.monotonic() + 15
        while needle not in seen:
            assert select.select([m], [], [], max(0, end - time.monotonic()))[0], (needle, bytes(seen[-1500:]))
            seen.extend(os.read(m, 16384))
    wait_for(b"not connected")
    os.write(m, b"/import kept/old.jsonl\r")
    wait_for(b"Replace current session")
    time.sleep(0.8)
    os.write(m, b"\r")
    wait_for(b"used Look only (read-only)")
    p.kill()
    p.wait()
"#;
    let status = std::process::Command::new("python3")
        .args(["-c", script, env!("CARGO_BIN_EXE_typo")])
        .status()
        .expect("run python3 PTY suite");
    assert!(status.success(), "/import dropped the read-only mode");
}
