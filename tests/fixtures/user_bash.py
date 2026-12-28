"""Verify interactive user_bash interception in both editor modes."""
import errno
import fcntl
import json
import os
from pathlib import Path
import pty
import select
import struct
import subprocess
import sys
import tempfile
import termios
import time


# The developer's own credentials and settings must not reach this fixture.
# `TYPO_AGENT_DIR` outranks the `PI_CODING_AGENT_DIR` set below (`resources::agent_dir`) and
# `TYPO_OFFLINE` is honoured beside `PI_OFFLINE` (`resources::offline`), so both are dropped
# rather than pinned. Names are matched by shape, not listed: thirty key-shaped variables
# exist today. Tracked in #140.
def _inherited():
    return {k: v for k, v in os.environ.items()
            if not (k.endswith(("_API_KEY", "_AUTH_TOKEN", "_OAUTH_TOKEN", "_TOKEN",
                                "_CREDENTIALS", "_BASE_URL"))
                    or k.startswith(("AWS_", "GOOGLE_", "GCLOUD_", "VERTEX_", "AZURE_",
                                     "ANTHROPIC_", "OPENAI_", "CLAUDE_CODE_"))
                    or k in ("TYPO_AGENT_DIR", "TYPO_SESSION_DIR", "TYPO_OFFLINE"))}

for mode in ("regular", "fullscreen"):
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        (root / "settings.json").write_text(json.dumps({"shellCommandPrefix":"export USER_BASH_PREFIX=local-ok"}))
        interrupt = b"\x1b"
        if mode == "fullscreen":
            (root / "keybindings.json").write_text(json.dumps({"app.interrupt":"ctrl+r"}))
            interrupt = b"\x12"
        script = root / "intercept.cjs"
        script.write_text("""module.exports = pi => {
            pi.on("user_bash", async (event, ctx) => {
                if (ctx.cwd !== event.cwd || ctx.mode !== "tui") throw Error("wrong shell context");
                if (event.command === "touch should-never-exist") {
                    if (!event.excludeFromContext || !await ctx.ui.confirm("Use extension shell?", "Accept supplied result")) throw Error("wrong result context");
                    return {result:{output:"supplied-ok",exitCode:7,cancelled:false,truncated:false,extra:"omit"}};
                }
                if (event.command === "sandbox") return {operations:{
                    async exec(command,cwd,{onData}) {
                        if(command !== "export USER_BASH_PREFIX=local-ok\\nsandbox" || cwd !== ctx.cwd) throw Error("wrong invocation");
                        onData(Buffer.from("remote-")); onData(Buffer.from("ok"));
                        return {exitCode:3};
                    }
                }};
                if (event.command === "remote-wait") return {operations:{
                    async exec(command,cwd,{onData, signal}) {
                        onData(Buffer.from("REMOTE-waiting"));
                        await new Promise(resolve => signal.addEventListener("abort", resolve, {once:true}));
                        onData(Buffer.from("-aborted"));
                        return {exitCode:1};
                    }
                }};
                if (event.command === "touch blocked") throw Error("interception failed");
            });
        };""")
        master, slave = pty.openpty()
        proc = subprocess.Popen([sys.argv[1], "--no-session","--tui-mode",mode,"-e",script],
            cwd=root, env=dict(_inherited(), HOME=folder, PI_CODING_AGENT_DIR=folder, TMPDIR=folder),
            stdin=slave, stdout=slave, stderr=slave)
        os.close(slave)
        pending = bytearray()

        def expect(marker, timeout=10):
            deadline = time.monotonic() + timeout
            while marker not in pending:
                assert select.select([master], [], [], max(0,deadline-time.monotonic()))[0], (mode,marker,pending)
                pending.extend(os.read(master, 16384))
            stop = pending.index(marker) + len(marker)
            del pending[:stop]

        def submit(command):
            os.write(master, command.encode()+b"\r")

        def wait_for_exit():
            deadline = time.monotonic() + 8
            while proc.poll() is None and time.monotonic() < deadline:
                if select.select([master], [], [], 0.1)[0]:
                    try:
                        if not os.read(master, 16384):
                            break
                    except OSError as error:
                        if error.errno != errno.EIO:
                            raise
                        break
            assert proc.wait(timeout=max(0, deadline - time.monotonic())) == 0

        held_parent = held_child = None

        def command_of(pid):
            if not pid:
                return ""
            # -ww: BSD ps otherwise cuts the line at the terminal width, before the folder.
            return subprocess.run(["ps", "-ww", "-p", str(pid), "-o", "command="],
                capture_output=True, text=True).stdout

        def alive(pid):
            # Only trust a PID whose command line still carries this run's
            # unique temporary directory; never signal an unrelated process.
            return bool(pid) and str(root) in command_of(pid)

        try:
            expect(b"\x1b[7m \x1b[0m", timeout=30)
            # Cancel an unsent shell draft with the cursor before the bang.
            os.write(master, b"  !touch cancelled-draft\x01")
            os.write(master, b"\x1b[27u" if mode == "regular" else interrupt)
            os.write(master, b"\r")
            expect(b"\x1b[7m \x1b[0m")
            submit("!!  touch should-never-exist")
            expect(b"Accept supplied result")
            os.write(master,b"\r")
            expect(b"supplied-ok")
            expect(b"(exit 7)")
            expect(b"\x1b[7m \x1b[0m")
            submit("!  sandbox")
            expect(b"remote-ok")
            expect(b"(exit 3)")
            expect(b"\x1b[7m \x1b[0m")
            submit("!touch blocked")
            expect(b"interception failed")
            expect(b"\x1b[7m \x1b[0m")
            submit("!printf %s \"$USER_BASH_PREFIX\"")
            expect(b"local-ok")
            expect(b"\x1b[7m \x1b[0m")
            # Bash may print its own job-termination notice on stderr after
            # the process group is signalled. Isolate the command's sentinel.
            # Hold a child on a FIFO as well: cancellation then cannot race a
            # shell that finished on its own (a foreground `sleep` can fail to
            # start instantly under resource pressure), and releasing the FIFO
            # afterwards makes a missed process-group kill visible as `leaked`.
            held = root / "held"
            leaked = root / "leaked"
            local_wait = (
                "exec 2>/dev/null; printf 'LOCAL-%s' waiting; "
                f"mkfifo {held}; printf '%s' $$ > {root/'held-parent.pid'}; "
                f"( read -r release < {held}; [ \"$release\" = release ] && touch {leaked} ) & "
                f"printf '%s' $! > {root/'held-child.pid'}; sleep 30; wait")
            submit("!" + local_wait)
            expect(b"LOCAL-waiting")
            deadline = time.monotonic() + 10
            # The redirection creates the file before printf fills it.
            child_pid = root / "held-child.pid"
            while not (child_pid.exists() and child_pid.read_text()):
                assert time.monotonic() < deadline, (mode, "held child did not start", pending)
                if select.select([master], [], [], 0.05)[0]:
                    pending.extend(os.read(master, 16384))
            held_child = int(child_pid.read_text())
            held_parent = int((root / "held-parent.pid").read_text())
            assert alive(held_child) and alive(held_parent), (mode, held_parent, held_child)
            # Interrupt bytes inside a bracketed paste belong to the editor.
            os.write(master, b"\x1b[200~!printf " + interrupt + b"%s \x1b[201~")
            os.write(master, interrupt)
            expect(b"(cancelled)")
            expect(b"\x1b[7m \x1b[0m")
            # Both the shell and the child it started must be gone. If either
            # survived, release the FIFO so its side effect exposes the miss.
            deadline = time.monotonic() + 5
            while (alive(held_child) or alive(held_parent)) and time.monotonic() < deadline:
                time.sleep(0.02)
            try:
                fd = os.open(held, os.O_WRONLY | os.O_NONBLOCK)
            except OSError as error:
                assert error.errno == errno.ENXIO, (mode, error)
            else:
                os.write(fd, b"release\n")
                os.close(fd)
                time.sleep(0.2)
            assert not alive(held_child) and not alive(held_parent), (mode, "surviving shell tree")
            assert not leaked.exists(), (mode, "cancel left a side effect")
            submit("after-local")
            expect(b"after-local")
            expect(b"\x1b[7m \x1b[0m")
            submit("!remote-wait")
            expect(b"REMOTE-waiting")
            os.write(master, interrupt)
            expect(b"-aborted")
            expect(b"(cancelled)")
            expect(b"\x1b[7m \x1b[0m")
            submit("!exit 9")
            expect(b"(exit 9)")
            expect(b"\x1b[7m \x1b[0m")
            submit('!for ((n=1; n<=2005; n++)); do printf "line-%d\\n" "$n"; done')
            expect(b"Output truncated. Full output:")
            full_output, = root.glob("typo-bash-*.log")
            # The path wraps inside the conversation.
            expect(b"typo-bash-")
            assert full_output.read_text().splitlines() == [f"line-{n}" for n in range(1, 2006)]
            expect(b"\x1b[7m \x1b[0m")
            (root / "transcripts").mkdir()
            submit("/export transcripts/result.jsonl")
            expect(b"Session exported to:")
            expect(b"\x1b[7m \x1b[0m")
            submit("/quit")
            wait_for_exit()
            messages = [entry["message"] for entry in map(json.loads,(root/"transcripts/result.jsonl").read_text().splitlines())
                        if entry.get("message",{}).get("role") == "bashExecution"]
            assert len(messages) == 8
            local, after, remote, failed, truncated = messages[3:]
            assert local["cancelled"] and local["output"] == "LOCAL-waiting", local
            assert after["command"] == "printf %s after-local" and after["output"] == "after-local" and not after["cancelled"], after
            assert remote["cancelled"] and remote["output"] == "REMOTE-waiting-aborted", remote
            assert "exitCode" not in local and "exitCode" not in remote, (local, remote)
            assert failed["command"] == "exit 9" and failed["exitCode"] == 9 and not failed["cancelled"], failed
            assert truncated["truncated"] and truncated["fullOutputPath"] == str(full_output)
            assert truncated["output"].splitlines() == [f"line-{n}" for n in range(6, 2006)]
            assert not (root / "leaked").exists()
            messages = messages[:3]
            assert [m["command"] for m in messages] == ["touch should-never-exist","sandbox",'printf %s "$USER_BASH_PREFIX"'], messages
            assert [m["output"] for m in messages] == ["supplied-ok","remote-ok","local-ok"], messages
            assert [m["excludeFromContext"] for m in messages] == [True,False,False], messages
            assert [m["exitCode"] for m in messages] == [7,3,0], messages
            assert "extra" not in messages[0]
            assert not any((root / name).exists() for name in ("cancelled-draft", "should-never-exist", "blocked"))
        finally:
            for pid in (held_child, held_parent):
                if alive(pid):
                    try:
                        os.kill(pid, 9)
                    except ProcessLookupError:
                        pass
            if proc.poll() is None:
                proc.kill()
                proc.wait()
            os.close(master)

        result = root / "transcripts/result.jsonl"
        before_replay = result.read_bytes()
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 75, 180, 0, 0))
        proc = subprocess.Popen([sys.argv[1], "--offline", "--session", result, "--tui-mode", mode],
            cwd=root, env=dict(_inherited(), HOME=folder, PI_CODING_AGENT_DIR=folder),
            stdin=slave, stdout=slave, stderr=slave)
        os.close(slave)
        pending.clear()
        try:
            expect(b"! touch should-never-exist", timeout=30)
            expect(b"supplied-ok")
            expect(b"(exit 7)")
            expect(b"LOCAL-waiting")
            expect(b"(cancelled)")
            expect(b"! exit 9")
            expect(b"(exit 9)")
            expect(b"1990 earlier lines")
            expect(b"line-1996")
            expect(b"line-2005")
            expect(b"Output truncated. Full output: " + str(full_output).encode())
            expect(b"\x1b[7m \x1b[0m")
            submit("/quit")
            wait_for_exit()
            assert result.read_bytes() == before_replay
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
            os.close(master)
