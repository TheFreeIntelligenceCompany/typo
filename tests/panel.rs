#![cfg(unix)]
//! `/panel` in a real terminal: the real program, a real git repository and a real MCP server.

use std::process::Command;

const SCRIPT: &str = r##"
import fcntl, json, os, pathlib, pty, re, select, struct, subprocess, sys, tempfile, termios, time
exe = sys.argv[1]
with tempfile.TemporaryDirectory() as temp:
    root = pathlib.Path(temp)
    agent, work = root / "agent", root / "work"
    agent.mkdir(); work.mkdir()
    (agent / "settings.json").write_text('{"theme":"obsidian"}')
    (agent / "mcp.json").write_text(json.dumps({"mcpServers": {"tools": {"command": exe, "args": ["mcp", "serve"]}}}))
    skill = agent / "skills" / "greet"; skill.mkdir(parents=True)
    (skill / "SKILL.md").write_text("---\nname: greet\ndescription: Say hello politely.\n---\nBe kind.\n")
    env = dict(os.environ, HOME=str(root), TYPO_AGENT_DIR=str(agent), TYPO_SKIP_ONBOARDING="1", TERM="xterm-256color", COLORTERM="truecolor")
    git = lambda *a: subprocess.run(["git", *a], cwd=work, env=env, check=True, capture_output=True, text=True).stdout
    git("init", "-q", "-b", "main"); git("config", "user.name", "A"); git("config", "user.email", "a@example.com")
    (work / "one.txt").write_text("one\n"); git("add", "."); git("commit", "-qm", "first")
    (work / "one.txt").write_text("two\n"); (work / "x\x1b[31mred.txt").write_text("new\n")
    m, s = pty.openpty()
    fcntl.ioctl(s, termios.TIOCSWINSZ, struct.pack("HHHH", 36, 120, 0, 0))
    p = subprocess.Popen([exe, "panel", "--approve", "--offline", "--no-session"], stdin=s, stdout=s, stderr=s, env=env, cwd=work, preexec_fn=os.setsid, close_fds=True)
    os.close(s)
    buf, asked = bytearray(), set()
    answers = {b"\x1b[?u": b"\x1b[?7u\x1b[?1;2c", b"\x1b]10;?": b"\x1b]10;rgb:ecea/e4e4/e4e4\x1b\\", b"\x1b]11;?": b"\x1b]11;rgb:0000/0000/0000\x1b\\"}
    plain = lambda: re.sub(r"\x1b(\[[0-9;?<>=]*[A-Za-z]|\][^\x07\x1b]*(\x07|\x1b\\))", "", buf.decode("utf8", "replace"))
    def wait(*needles, timeout=20):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            if all(n in plain() for n in needles): return
            if select.select([m], [], [], 0.05)[0]:
                buf.extend(os.read(m, 65536))
                for q, a in answers.items():
                    if q in buf and q not in asked: asked.add(q); os.write(m, a)
        raise AssertionError(f"no {needles} in {plain()[-3000:]}")
    def send(keys, *needles):
        buf.clear(); os.write(m, keys if isinstance(keys, bytes) else keys.encode()); wait(*needles)
    def click(x, y): return f"\x1b[<0;{x};{y}M\x1b[<0;{x};{y}m"
    def exit_chat():
        os.write(m, b"/exit \r")
        end = time.monotonic() + 8
        while p.poll() is None and time.monotonic() < end:
            if select.select([m], [], [], 0.05)[0]:
                try: os.read(m, 65536)
                except OSError: break
        assert p.wait(timeout=3) == 0
    try:
        # `typo panel` starts on Now.
        wait("1 Now", "Nothing is running", "2 files not committed", "Esc close")
        if sys.argv[2:] == ["accounts"]:
            def save(names):
                rows = [{"id": "first", "name": "Personal"}]
                rows += [{"id": ident, "name": name, "dir": str(root / ident)} for ident, name in names]
                path = agent / "next.json"
                path.write_text(json.dumps({"claude-code": {"active": "first", "accounts": rows}}))
                path.replace(agent / "accounts.json")
            save([("a1", "Redwood"), ("a2", "Seaside")])
            send(b"\x1b", "no model")
            send("/provider\r", "Claude · Redwood", "Claude · Seaside")
            send(b"\x1b[B", str(root / "a1"))
            # Change the selected row in another window, without pressing a key here.
            buf.clear()
            save([("a2", "Harbour")])
            wait("Claude · Harbour", timeout=5)
            # A second edit also has to appear, even if the minute just changed.
            buf.clear()
            save([("a2", "Orchard"), ("a3", "Valley")])
            wait("Claude · Orchard", "Claude · Valley", timeout=5)
            send(b"\x1b", "no model")
            exit_chat()
            sys.exit(0)
        # Changes: the diff, then stage and commit exactly one file.
        send("3", "one.txt", "-one", "+two", "Space stage")
        assert "\x1b[31mred" not in buf.decode("utf8", "replace"), "a file name must not colour the screen"
        send(" ", "In the next commit", "C commit 1")
        send("c", "Commit 1 file on main")
        # Letters that are keys elsewhere are text here.
        send("q1 fix", "q1 fix")
        send("\r", "Committed ")
        assert git("log", "-1", "--format=%s").strip() == "q1 fix"
        assert git("show", "--name-only", "--format=", "HEAD").split() == ["one.txt"]
        # A refused commit says what to run and keeps the message for the next try.
        git("config", "--unset", "user.name"); git("config", "--unset", "user.email"); git("config", "user.useConfigOnly", "true")
        send("c", "Commit all")
        send("second try", "second try")
        send("\r", "Run both in the chat", '!git config --global user.name "Your Name"', "!git config --global user.email you@example.com")
        send(b"\x1b", "C commit all")
        git("config", "user.name", "A"); git("config", "user.email", "a@example.com")
        send("c", "second try")
        send("\r", "Committed ")
        assert git("log", "-1", "--format=%s").strip() == "second try"
        # MCP: the server connects while the panel is open; turning it off is saved.
        send("5", "tools", "connected")
        send(" ", 'MCP server "tools" is off', "Space turn on")
        assert json.loads((agent / "mcp.json").read_text())["mcpServers"]["tools"]["enabled"] is False
        # Permissions, by mouse: open the tab, pick the third mode, click it again to use it.
        tabs = " 1 Now  2 Agents  3 Changes  4 Schedule  5 MCP  6 Skills  7 Permissions  8 Usage "
        send(click(tabs.index("Permissions") + 4, 1), "What may Typo do without asking?", "S keep")
        send(click(10, 8), "Enter choose")
        send(click(10, 8), "Permission mode: Ask me first (ask)")
        # The search is the same in every section: words in any order, arrows move, Esc shows all.
        send("3", "Recent commits", "Search: press /")
        send("/", "type to filter")
        send("try second", "1 found")
        send(b"\x1b", "press /")
        # Usage has its own section; N asks Typo to do something, and Esc drops it.
        send("8", "This session", "Nothing spent yet.")
        send("4", "Nothing is scheduled.", "N new")
        send("n", "What should run, and when?", "For example: check the build every 30 minutes")
        send("q every hour", "q every hour")
        send(b"\x1b", "Nothing is scheduled.")
        # A skill goes into the chat.
        send("6", "greet", "Be kind.")
        send("u", "/skill:greet")
        send(b"\x15", "ask me first")
        # Ctrl+R keeps a draft, and Esc gives it back.
        send("half a thought", "half a thought")
        send(b"\x12", "Nothing is running")
        # A small window says so and recovers.
        fcntl.ioctl(m, termios.TIOCSWINSZ, struct.pack("HHHH", 7, 30, 0, 0)); send("", "larger")
        fcntl.ioctl(m, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0)); send("", "This session")
        send(b"\x1b", "half a thought")
        os.write(m, b"\x15"); send("/panel schedule \r", "Nothing is scheduled.")
        send("q", "ask me first")
        # `/shells` is the Now section, and stopping there asks first.
        send("/shells start sleep 60\r", "Started background command")
        send("/shells \r", "Running", "sleep 60", "X stop")
        send("x", "Stop this command?", "Enter stop   Esc cancel")
        send("\r", "Stopped sleep 60.", "Ended")
        send("q", "ask me first")
        # Esc on a dialog gives the conversation back, not an empty screen.
        send("/permissions\r", "What may Typo do without asking?")
        send(b"\x1b", "Started background command")
        exit_chat()
    finally:
        if p.poll() is None: p.kill(); p.wait()
        os.close(m)
"##;

#[test]
fn panel_shows_and_controls_a_real_session() {
    let out = Command::new("python3").args(["-c", SCRIPT, env!("CARGO_BIN_EXE_typo")]).output().unwrap();
    assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
}

#[test]
fn panel_command_checks_its_section_and_needs_a_terminal() {
    let out = Command::new(env!("CARGO_BIN_EXE_typo")).arg("panel").stdin(std::process::Stdio::null()).output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("needs a terminal"));
}

#[test]
#[ignore = "requires Claude Code installed on PATH, no sign-in"]
fn an_open_provider_page_updates_when_an_account_is_removed_elsewhere() {
    let out = Command::new("python3")
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .args(["-c", SCRIPT, env!("CARGO_BIN_EXE_typo"), "accounts"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
}
