#![cfg(unix)]
//! `/undo` in a real terminal with a provider that is not FreePi.

use std::process::Command;

const TERMINAL: &str = r##"
import fcntl, json, os, pathlib, pty, re, select, struct, subprocess, sys, tempfile, termios, time
exe = sys.argv[1]
def start(*more, approve=("--approve",)):
    global m, p
    m, s = pty.openpty()
    fcntl.ioctl(s, termios.TIOCSWINSZ, struct.pack("HHHH", 36, 120, 0, 0))
    buf.clear(); asked.clear()
    args = list(more) or ["--provider", "local", "--model", "m"]
    p = subprocess.Popen([exe, *approve, *args], stdin=s, stdout=s, stderr=s, env=env, cwd=work, preexec_fn=os.setsid, close_fds=True)
    os.close(s)
def stop():
    if p.poll() is None: p.kill(); p.wait()
    try: os.close(m)
    except OSError: pass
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
def run(line, *needles):
    send(line, line.split()[0])
    time.sleep(0.3)
    send("\r", *needles)
"##;

const SCRIPT: &str = r##"
with tempfile.TemporaryDirectory() as temp:
    root = pathlib.Path(temp)
    agent, work = root / "agent", root / "work"
    agent.mkdir(); work.mkdir()
    (agent / "settings.json").write_text('{"theme":"obsidian","retry":{"enabled":false}}')
    # Nothing listens on port 9: the send fails for real, after the checkpoint.
    (agent / "models.json").write_text(json.dumps({"providers": {"local": {"baseUrl": "http://127.0.0.1:9/v1", "api": "openai-completions", "apiKey": "none", "models": [{"id": "m"}]}}}))
    env = dict(os.environ, HOME=str(root), TYPO_AGENT_DIR=str(agent), TYPO_SKIP_ONBOARDING="1", TERM="xterm-256color", COLORTERM="truecolor")
    git = lambda *a: subprocess.run(["git", *a], cwd=work, env=env, check=True, capture_output=True, text=True).stdout
    git("init", "-q", "-b", "main"); git("config", "user.name", "A"); git("config", "user.email", "a@example.com")
    (work / "one.txt").write_text("one\n"); git("add", "."); git("commit", "-qm", "first")
    start()
    try:
        wait("/help commands")
        run("/undo", "Nothing to undo yet. Typo saves a checkpoint before each message you send.")
        run("change one", "change one")
        end = time.monotonic() + 30
        while not git("for-each-ref", "refs/freepi/checkpoints"):
            assert time.monotonic() < end, plain()[-3000:]
            if select.select([m], [], [], 0.05)[0]: buf.extend(os.read(m, 65536))
        (work / "one.txt").write_text("two\n"); (work / "added.txt").write_text("new\n")
        run("/undo list", "File checkpoints", "#1")
        run("/undo 1", "Restore project files to checkpoint #1?", "Restore files")
        send("\x1b[B\r", "Restored checkpoint #1.")
        assert (work / "one.txt").read_text() == "one\n"
        assert not (work / "added.txt").exists()
        # Ask mode belongs to the conversation: a turn runs in it, then it is reopened.
        run("/permissions ask", "Permission mode: ask.")
        run("change two", "Could not reach")
        time.sleep(0.5)
        os.write(m, b"/exit \r")
        end = time.monotonic() + 8
        while p.poll() is None and time.monotonic() < end:
            if select.select([m], [], [], 0.05)[0]:
                try: os.read(m, 65536)
                except OSError: break
        assert p.wait(timeout=3) == 0
        os.close(m)
        start("--continue")
        wait("This conversation used ask mode, so it still does.", "ask mode")
    finally:
        stop()
"##;

#[test]
fn undo_works_without_a_freepi_account() {
    drive(SCRIPT);
}

const PLAIN: &str = r##"
with tempfile.TemporaryDirectory() as temp:
    root = pathlib.Path(temp).resolve()
    agent, work = root / "agent", root / "work"
    agent.mkdir(); work.mkdir()
    (agent / "settings.json").write_text('{"theme":"obsidian","retry":{"enabled":false}}')
    (agent / "models.json").write_text(json.dumps({"providers": {"local": {"baseUrl": "http://127.0.0.1:9/v1", "api": "openai-completions", "apiKey": "none", "models": [{"id": "m"}]}}}))
    env = dict(os.environ, HOME=str(root), TYPO_AGENT_DIR=str(agent), TYPO_SKIP_ONBOARDING="1", TERM="xterm-256color", COLORTERM="truecolor")
    (work / "one.txt").write_text("one\n")
    (work / ".env").write_text("KEY=before\n")
    (work / "sub").mkdir(); (work / "sub" / "in.txt").write_text("nested\n")
    subprocess.run(["git", "init", "-q"], cwd=work / "sub", env=env, check=True)
    def sessions():
        return "".join(f.read_text() for f in (agent / "sessions").rglob("*.jsonl"))
    start()
    try:
        wait("/help commands")
        run("change one", "Could not reach")
        time.sleep(0.5)
        assert list((agent / "checkpoints").iterdir()), plain()[-3000:]
        (work / "one.txt").write_text("two\n"); (work / "added.txt").write_text("new\n")
        (work / ".env").write_text("KEY=after\n")
        run("/undo 1", "Restore project files to checkpoint #1?", "Restore files", ".env", "sub/")
        send("\x1b[B\r", "Restored checkpoint #1.")
        assert (work / "one.txt").read_text() == "one\n"
        assert not (work / "added.txt").exists()
        assert (work / ".env").read_text() == "KEY=after\n"
        assert (work / "sub" / "in.txt").read_text() == "nested\n"
        assert not (work / ".git").exists()
        said = sessions()
        assert '"customType":"undo"' in said and "Restored: one.txt" in said and "Removed: added.txt" in said, said
        run("/undo back", "Take back the last undo?", "Restore files")
        send("\x1b[B\r", "Took back the last undo.")
        assert (work / "one.txt").read_text() == "two\n"
        assert (work / "added.txt").read_text() == "new\n"
        assert "Restored: added.txt, one.txt" in sessions()
    finally:
        stop()
    # Without Git on the PATH there is nowhere to keep copies, and /undo says so.
    env["PATH"] = str(root / "nothing")
    start()
    try:
        wait("/help commands")
        run("/undo", "Undo needs Git, which is not installed.")
    finally:
        stop()
"##;

#[test]
fn undo_works_in_a_folder_without_git() {
    drive(PLAIN);
}

const TRUST_LATER: &str = r##"
with tempfile.TemporaryDirectory() as temp:
    root = pathlib.Path(temp).resolve()
    agent, work = root / "agent", root / "work"
    agent.mkdir(); work.mkdir()
    (agent / "settings.json").write_text('{"theme":"obsidian","retry":{"enabled":false}}')
    # Nothing listens on port 9: every send fails for real, after its checkpoint.
    (agent / "models.json").write_text(json.dumps({"providers": {"local": {"baseUrl": "http://127.0.0.1:9/v1", "api": "openai-completions", "apiKey": "none", "models": [{"id": "m"}]}}}))
    env = dict(os.environ, HOME=str(root), TYPO_AGENT_DIR=str(agent), TYPO_SKIP_ONBOARDING="1", TERM="xterm-256color", COLORTERM="truecolor")
    (work / "one.txt").write_text("one\n")
    (work / ".pi").mkdir(); (work / ".pi" / "settings.json").write_text("{}")
    start(approve=())
    try:
        wait("Trust this folder?", "/undo")
        time.sleep(0.5)
        send("\r", "/help commands")
        run("/undo", "Can't undo", "run /trust")
        run("/trust", "Trust this folder")
        time.sleep(0.5)
        send("\r", "Undo is on from your next message.")
        run("first request", "Could not reach")
        # A checkpoint's time is in whole seconds.
        time.sleep(1.5)
        run("second request", "Could not reach")
        (work / "one.txt").write_text("two\n")
        run("/undo list", "File checkpoints", "#1", 'before "second request"')
        assert 'before "first request"' not in plain(), plain()[-3000:]
        work.rename(root / "moved")
        run("third request", "Checkpoint skipped. This session's folder is gone")
        run("/undo", "This session's folder is gone")
        assert not work.exists()
    finally:
        stop()
"##;

#[test]
fn trusting_later_turns_undo_on_and_each_checkpoint_names_its_request() {
    drive(TRUST_LATER);
}

fn drive(script: &str) {
    let script = format!("{TERMINAL}{script}");
    let out = Command::new("python3").args(["-c", &script, env!("CARGO_BIN_EXE_typo")]).output().unwrap();
    assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
}
