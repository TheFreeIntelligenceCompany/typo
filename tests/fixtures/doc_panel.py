"""The document panel: a paste goes into the comment being typed, `~` and quotes work in
`/doc`, and the panel keeps the theme after the session is replaced."""
import json, os, pathlib, pty, re, select, subprocess, sys, tempfile, time

with tempfile.TemporaryDirectory() as temp:
    root = pathlib.Path(temp).resolve()
    agent = root / "agent"
    agent.mkdir()
    (agent / "settings.json").write_text('{"theme":"light"}')
    (root / "my plan.md").write_text("# Zebraheading\n\nbody\n")
    (root / "old.jsonl").write_text(json.dumps({"type": "session", "version": 3, "id": "0198c000-0000-7000-8000-000000000001",
                                               "timestamp": "2026-01-01T00:00:00.000Z", "cwd": str(root)}) + "\n")
    env = {"HOME": temp, "PATH": os.environ["PATH"], "PI_CODING_AGENT_DIR": str(agent), "PI_OFFLINE": "1",
           "TERM": "xterm-256color", "COLORTERM": "truecolor"}
    master, slave = pty.openpty()
    subprocess.run(["stty", "rows", "40", "cols", "100"], stdin=slave, check=True)
    proc = subprocess.Popen([sys.argv[1]], env=env, cwd=root, stdin=slave, stdout=slave, stderr=slave)
    os.close(slave)
    seen = bytearray()

    def drain(quiet=0.5):
        while select.select([master], [], [], quiet)[0]:
            seen.extend(os.read(master, 32768))

    def send(keys, marker=None):
        start = len(seen)
        os.write(master, keys)
        deadline = time.monotonic() + 30
        while marker is not None and marker not in seen[start:]:
            assert select.select([master], [], [], max(0, deadline - time.monotonic()))[0], (keys, marker, bytes(seen[-2000:]))
            seen.extend(os.read(master, 32768))
        drain()
        return bytes(seen[start:])

    def heading_style(output):
        styles = re.findall(rb"((?:\x1b\[[0-9;]*m)+)Zebraheading", output)
        assert styles, output[-2000:]
        return styles[-1]

    try:
        drain(2)
        before = heading_style(send(b'/doc "~/my plan.md"\r', b"Zebraheading"))
        send(b"\x1b[C", b"type to comment")
        send(b"ab", b"ab")
        send(b"\x1b[200~PASTEDWORDS\x1b[201~", b"abPASTEDWORDS")
        send(b"\x1b")
        send(b"\x1b")
        send(b"/doc close\r")
        send(b"/import old.jsonl\r")
        send(b"\r")
        after = heading_style(send(b'/doc "my plan.md"\r', b"Zebraheading"))
        assert before == after, (before, after)
    finally:
        proc.kill()
        proc.wait()
        os.close(master)
