"""A package that is one file can be switched off in `typo config`, in both modes."""
import json, os, pathlib, pty, select, subprocess, sys, tempfile, time

with tempfile.TemporaryDirectory() as temp:
    root = pathlib.Path(temp).resolve()
    user, project = root / "agent", root / "project"
    (project / ".pi").mkdir(parents=True)
    user.mkdir()
    extension = project / "ext.js"
    extension.write_text('module.exports = pi => pi.registerCommand("from-file", {handler() {}})')
    env = {"HOME": temp, "PATH": os.environ["PATH"], "PI_CODING_AGENT_DIR": str(user), "PI_OFFLINE": "1"}
    typo = sys.argv[1]

    def commands():
        out = subprocess.run([typo, "--mode", "rpc", "--approve", "--no-session"], cwd=project, env=env,
                             input='{"type":"get_commands"}\n', text=True, capture_output=True, timeout=30, check=True).stdout
        reply = next(json.loads(line) for line in out.splitlines() if '"command":"get_commands"' in line)
        return {command["name"] for command in reply["data"]["commands"]}

    def config(flags, keys, shown):
        master, slave = pty.openpty()
        proc = subprocess.Popen([typo, "config", "--approve", *flags], cwd=project, env=env, stdin=slave, stdout=slave, stderr=slave)
        os.close(slave)
        pending = bytearray()

        def expect(text):
            deadline = time.monotonic() + 30
            while text.encode() not in pending:
                assert select.select([master], [], [], max(0, deadline - time.monotonic()))[0], (text, pending[-750:])
                pending.extend(os.read(master, 32768))

        try:
            expect("ext.js")
            os.write(master, keys)
            expect(shown)
            os.write(master, b"\x1b")
            deadline = time.monotonic() + 10
            while proc.poll() is None:
                assert time.monotonic() < deadline
                if select.select([master], [], [], 0.05)[0]:
                    try:
                        os.read(master, 32768)
                    except OSError:
                        break
        finally:
            proc.kill()
            proc.wait()
            os.close(master)

    subprocess.run([typo, "install", str(extension)], cwd=project, env=env, check=True, timeout=30)
    assert "from-file" in commands()
    settings = project / ".pi" / "settings.json"
    config(["-l"], b" ", "project unload")
    source = json.loads(settings.read_text())["packages"][0]["source"]
    assert source.endswith("ext.js"), source
    assert "from-file" not in commands(), "unloaded for the project, still loaded"
    settings.unlink()
    config([], b" ", "[ ]")
    assert "from-file" not in commands(), "disabled, still loaded"
