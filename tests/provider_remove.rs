#![cfg(unix)]
//! `/provider remove` in a real terminal: the real program and its own `auth.json`.

use std::process::Command;

const SCRIPT: &str = r##"
import base64, fcntl, json, os, pathlib, pty, re, select, struct, subprocess, sys, tempfile, termios, time
exe = sys.argv[1]
def sign_in(user):
    claims = {"https://api.openai.com/auth": {"chatgpt_account_id": "w", "chatgpt_user_id": user}}
    token = "made-up." + base64.urlsafe_b64encode(json.dumps(claims).encode()).decode().rstrip("=") + ".made-up"
    return {"type": "oauth", "access": token, "refresh": "made-up-" + user, "expires": 9999999999999, "accountId": "w"}
with tempfile.TemporaryDirectory() as temp:
    root = pathlib.Path(temp)
    agent = root / "agent"; agent.mkdir()
    (agent / "settings.json").write_text('{"defaultProvider":"openai-codex"}')
    parked = {"record": sign_in("two"), "name": "work", "identity": {"workspace": "w", "user": "two"}}
    (agent / "auth.json").write_text(json.dumps({"openai-codex": sign_in("one"), "moreAccounts": {"openai-codex": {
        "inUse": {"id": "c1", "name": "personal", "identity": {"workspace": "w", "user": "one"}}, "parked": {"c2": parked}}}}))
    env = {"PATH": os.environ["PATH"], "HOME": str(root), "TYPO_AGENT_DIR": str(agent), "TYPO_SKIP_ONBOARDING": "1", "TERM": "xterm-256color"}
    m, s = pty.openpty()
    fcntl.ioctl(s, termios.TIOCSWINSZ, struct.pack("HHHH", 36, 120, 0, 0))
    p = subprocess.Popen([exe, "--approve", "--offline", "--no-session"], stdin=s, stdout=s, stderr=s, env=env, cwd=root, preexec_fn=os.setsid, close_fds=True)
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
        buf.clear(); os.write(m, keys.encode()); wait(*needles)
    try:
        wait("First time in Typo?", "auto-compact")
        send("/provider remove openai-codex\r", "Remove OpenAI Codex?", "2 account sign-ins", "To remove just one")
        # Enter typed right as a question opens does not answer it.
        time.sleep(1)
        send("\r", "Removed OpenAI Codex.")
        left = json.loads((agent / "auth.json").read_text())
        assert "openai-codex" not in left and "moreAccounts" not in left, list(left)
    finally:
        if p.poll() is None: p.kill(); p.wait()
        os.close(m)
"##;

#[test]
fn removing_codex_signs_out_every_account_it_says_it_does() {
    let out = Command::new("python3").args(["-c", SCRIPT, env!("CARGO_BIN_EXE_typo")]).output().unwrap();
    assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
}
