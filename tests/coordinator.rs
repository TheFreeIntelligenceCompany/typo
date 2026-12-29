#![cfg(unix)]
//! `/coordinator` in a real terminal and over RPC: the real program and real files.

use std::process::Command;

const SCRIPT: &str = r##"
import fcntl, json, os, pathlib, pty, re, select, struct, subprocess, sys, tempfile, termios, time
exe = sys.argv[1]
with tempfile.TemporaryDirectory() as temp:
    root = pathlib.Path(temp)
    agent, work = root / "agent", root / "work"
    agent.mkdir(); (work / ".pi").mkdir(parents=True)
    (agent / "settings.json").write_text('{"theme":"obsidian"}')
    (work / ".pi" / "coordinators.json").write_text(json.dumps({"defaultProfile": "proj", "profiles": [{"name": "proj", "description": "FROM-PROJECT"}]}))
    env = dict(os.environ, HOME=str(root), TYPO_AGENT_DIR=str(agent), TYPO_SKIP_ONBOARDING="1", TERM="xterm-256color", OPENAI_API_KEY="unused")
    model = ["--offline", "--no-session", "--provider", "openai", "--model", "gpt-5.1"]
    saved = lambda: json.loads((agent / "coordinators.json").read_text())

    class Typo:
        def __init__(self, *flags, rows=30, cols=100):
            self.m, s = pty.openpty()
            fcntl.ioctl(s, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
            self.p = subprocess.Popen([exe, *model, *flags], stdin=s, stdout=s, stderr=s, env=env, cwd=work, preexec_fn=os.setsid, close_fds=True)
            os.close(s)
            self.buf, self.asked = bytearray(), set()
        def plain(self):
            return re.sub(r"\x1b(\[[0-9;?<>=]*[A-Za-z]|\][^\x07\x1b]*(\x07|\x1b\\))", "", self.buf.decode("utf8", "replace"))
        def wait(self, *needles, timeout=20):
            answers = {b"\x1b[?u": b"\x1b[?7u\x1b[?1;2c", b"\x1b]10;?": b"\x1b]10;rgb:ecea/e4e4/e4e4\x1b\\", b"\x1b]11;?": b"\x1b]11;rgb:0000/0000/0000\x1b\\"}
            end = time.monotonic() + timeout
            while time.monotonic() < end:
                if all(n in self.plain() for n in needles): return
                if select.select([self.m], [], [], 0.05)[0]:
                    self.buf.extend(os.read(self.m, 65536))
                    for q, a in answers.items():
                        if q in self.buf and q not in self.asked: self.asked.add(q); os.write(self.m, a)
            raise AssertionError(f"no {needles} in {self.plain()[-3000:]}")
        def send(self, keys, *needles):
            # A question ignores an Enter typed before it could be read.
            time.sleep(1.1)
            self.buf.clear(); os.write(self.m, keys.encode()); self.wait(*needles)
        def manager(self):
            return self.plain().split("╭ Coordinator ")[-1]
        def stop(self):
            self.p.kill(); self.p.wait(); os.close(self.m)

    esc, down = "\x1b", "\x1b[B"
    # A project's profiles are asked about like the rest of its settings.
    t = Typo()
    try:
        t.wait("coordinator profiles")
        assert "FROM-PROJECT" not in t.plain()
    finally:
        t.stop()

    t = Typo("--no-approve", rows=18, cols=60)
    try:
        t.wait("gpt-5.1")
        t.send("/coordinator\r", "+ New profile", "d duplicate", "x remove", "o off", "s save", "Esc close")
        t.send(down, "planner")
        t.send("x", "Remove specialist")
        t.send("\r", "Removed specialist")
        # Esc on the question keeps both the screen and the edit; so do o, n and d.
        for key in [esc, "o", "n", "d"]:
            t.send(key, "Unsaved changes in default", "Keep editing")
            t.send(esc, "+ New profile", "Unsaved changes — press s")
        t.send(esc, "Unsaved changes in default")
        t.send(down, "Discard")
        t.send("\r", "gpt-5.1")
        assert not (agent / "coordinators.json").exists()
        # Esc cancels the new-specialist steps.
        t.send("/coordinator\r", "+ New profile")
        t.send("a", "Add specialist agent")
        t.send("tester\r", "gpt-5")
        t.send(esc, "+ New profile")
        assert "tester" not in t.manager()
        t.send("a", "Add specialist agent")
        t.send("tester\r", "gpt-5")
        t.send("\r", "When to use `tester`")
        t.send("for tests\r", "Tool mode for")
        t.send(esc, "+ New profile")
        assert "tester" not in t.manager() and "Unsaved changes" not in t.manager(), t.manager()
        t.send("s", "Saved profile")
        # A new profile cannot take a saved name, and the typed command is not rewritten.
        t.send(esc, "gpt-5.1")
        t.send("/coordinator new default\r", "New coordinator profile")
        t.send("\r", "already exists")
    finally:
        t.stop()

    # A project profile cannot be saved or deleted from the menu.
    before = saved()
    t = Typo("--approve")
    try:
        t.wait("gpt-5.1")
        t.send("/coordinator proj\r", "Coordinator mode: proj")
        t.send("/coordinator\r", "+ New profile", "✓ proj")
        t.send("s", "comes from .pi/coordinators.json")
        t.send("x", "comes from .pi/coordinators.json")
        assert saved() == before
    finally:
        t.stop()

    # A file Typo cannot read says so, and saving does not replace the entry.
    broken = '{"profiles":[{"name":"default","agents":[{"whenToUse":"x"}]}]}'
    (agent / "coordinators.json").write_text(broken)
    t = Typo("--no-approve")
    try:
        t.wait("gpt-5.1")
        t.send("/coordinator\r", "profile `default` was skipped")
        t.send("s", "Not saved")
        assert (agent / "coordinators.json").read_text() == broken
    finally:
        t.stop()

    # The command line beats the profile, and a model that is not there is named.
    def rpc(*flags):
        p = subprocess.run([exe, "--mode", "rpc", "--offline", "--no-session", "--no-approve", *flags], input='{"id":"1","type":"get_state"}\n', capture_output=True, text=True, env=env, cwd=work, timeout=30)
        state = next(json.loads(l) for l in p.stdout.splitlines() if '"get_state"' in l)
        return state["data"]["model"]["id"], p.stderr
    node = lambda name, model: {"name": name, "coordinator": {"provider": "openai", "model": model}}
    (agent / "coordinators.json").write_text(json.dumps({"profiles": [node("other", "gpt-5.2"), node("gone", "no-such-model")]}))
    assert rpc("--provider", "openai", "--model", "gpt-5.1", "--coordinator", "other")[0] == "gpt-5.1"
    (agent / "settings.json").write_text('{"theme":"obsidian","defaultProvider":"openai","defaultModel":"gpt-5.1"}')
    assert rpc("--coordinator", "other")[0] == "gpt-5.2"
    used, said = rpc("--coordinator", "gone")
    assert used == "gpt-5.1" and "no-such-model is not available" in said, (used, said)
"##;

#[test]
fn coordinator_keeps_files_edits_and_choices() {
    let output = Command::new("python3")
        .args(["-c", SCRIPT, env!("CARGO_BIN_EXE_typo")])
        .output()
        .expect("python3");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}
