#![cfg(unix)]
//! What typing draws, in a real terminal.

use std::process::Command;

const SCRIPT: &str = r##"
import fcntl, json, os, pathlib, pty, re, select, struct, subprocess, sys, tempfile, termios, time
exe = sys.argv[1]
buf, asked = bytearray(), set()
answers = {b"\x1b[?u": b"\x1b[?7u\x1b[?1;2c", b"\x1b]10;?": b"\x1b]10;rgb:ecea/e4e4/e4e4\x1b\\", b"\x1b]11;?": b"\x1b]11;rgb:0000/0000/0000\x1b\\"}
plain = lambda: re.sub(r"\x1b(\[[0-9;?<>=]*[A-Za-z]|\][^\x07\x1b]*(\x07|\x1b\\))", "", buf.decode("utf8", "replace"))
def wait(needle, timeout=20):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        if needle in plain(): return
        if select.select([m], [], [], 0.05)[0]:
            buf.extend(os.read(m, 65536))
            for q, a in answers.items():
                if q in buf and q not in asked: asked.add(q); os.write(m, a)
    raise AssertionError(f"no {needle!r} in {plain()[-3000:]!r}")
with tempfile.TemporaryDirectory() as temp:
    root = pathlib.Path(temp)
    agent, work = root / "agent", root / "work"
    agent.mkdir(); work.mkdir()
    (agent / "settings.json").write_text('{"showHardwareCursor":true}')
    (agent / "models.json").write_text(json.dumps({"providers": {"local": {"baseUrl": "http://127.0.0.1:9/v1", "api": "openai-completions", "apiKey": "none", "models": [{"id": "m"}]}}}))
    env = dict(os.environ, HOME=str(root), TYPO_AGENT_DIR=str(agent), TYPO_SKIP_ONBOARDING="1", PI_OFFLINE="1", TERM="xterm-256color", COLORTERM="truecolor")
    m, s = pty.openpty()
    fcntl.ioctl(s, termios.TIOCSWINSZ, struct.pack("HHHH", 36, 120, 0, 0))
    p = subprocess.Popen([exe, "--approve", "--provider", "local", "--model", "m"], stdin=s, stdout=s, stderr=s, env=env, cwd=work, preexec_fn=os.setsid, close_fds=True)
    os.close(s)
    try:
        wait("/help commands")
        # Let the first screen finish before watching what one key draws.
        while select.select([m], [], [], 0.5)[0]: os.read(m, 65536)
        # `!` turns the box into the shell box, so its border is drawn again.
        buf.clear(); os.write(m, b"!")
        wait("─", timeout=5)
    finally:
        p.kill(); p.wait(); os.close(m)
"##;

#[test]
fn a_bang_redraws_the_box_border_with_the_hardware_cursor_on() {
    let output = Command::new("python3")
        .args(["-I", "-c", SCRIPT, env!("CARGO_BIN_EXE_typo")])
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}
