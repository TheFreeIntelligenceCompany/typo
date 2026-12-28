"""Typo starts, shares, repairs and stops `timp up`, pays for no answer twice, and asks before a withdrawal.

The fake `timp` has the command line, the ready message, the HTTP answers and the memory of paid
requests of the real one, without a blockchain or money.
"""
import fcntl, json, os, pty, shutil, signal, socket, stat, struct, subprocess, sys, tempfile, termios, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

FAKE = r'''
import json, os, re, sys, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
here = Path(__file__).parent
def log(**entry):
    with open(here / "log", "a") as file:
        file.write(json.dumps(entry) + "\n")
def option(name):
    return sys.argv[sys.argv.index(name) + 1]
MODE = os.environ.get("FAKE_TIMP", "")
if MODE == "old":
    print("usage: timp\ntimp: error: unrecognized arguments: --port", file=sys.stderr)
    sys.exit(2)
if MODE == "broken":
    print("error: cannot reach https://node.example/v2/SECRET", file=sys.stderr)
    sys.exit(1)
key = Path(option("--private-key-file")).read_text().strip()
token = Path(option("--bearer-token-file")).read_text().strip()
log(start=os.getpid(), argv=sys.argv, token=token, key=key,
    origin=os.environ.get("TIMP_PROXY_ALLOW_ORIGIN"), rpc=os.environ.get("TIMP_RPC_URL"),
    chain=os.environ.get("TIMP_EXPECTED_CHAIN_ID"))
class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args): pass
    def allowed(self):
        if self.headers.get("Authorization") == "Bearer " + token: return True
        self.answer(401, {"error": {"message": "invalid or missing bearer token", "type": "authentication_error"}})
    def answer(self, status, body, headers={}):
        raw = json.dumps(body).encode()
        self.send_response(status)
        for name, value in {"Content-Type": "application/json", "Content-Length": len(raw), **headers}.items():
            self.send_header(name, str(value))
        self.end_headers()
        self.wfile.write(raw)
    def do_GET(self):
        if self.path == "/healthz":
            log(health=True)
            return self.answer(200, {"status": "ok", "wallet": {"usdc_balance_micro": 4980000, "total_remaining_micro_usdc": 20000}})
        if self.allowed(): self.answer(404, {"error": {"message": "unknown endpoint"}})
    def do_POST(self):
        if not self.allowed(): return
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        name = self.headers.get("Idempotency-Key")
        paid = here / ("paid-" + str(name))
        again = paid.exists()
        log(key=name, again=again)
        # The real one also writes messages while it runs.
        print("request", name, file=sys.stderr, flush=True)
        # A question can choose the mode, for a session with several cases.
        text = json.dumps(body["messages"][-1])
        mode = next((m for m in ("cut", "hang") if f"mode {m}" in text), MODE)
        if mode.startswith("freehand"):
            edited = any(m["role"] == "tool" for m in body["messages"])
            if not edited and not list(here.glob("paid-*")) or mode == "freehand" and again:
                path = re.search(r"stored in (.*?freehand\S*\.json)\.", json.dumps(body["messages"])).group(1)
                call = {"index": 0, "id": "c1", "type": "function", "function": {"name": "bash",
                        "arguments": json.dumps({"command": f"sed -i.bak s/question/inquiry/ '{path}'"})}}
                return self.stream([{"choices": [{"index": 0, "delta": {"tool_calls": [call]}}]},
                                    {"choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}], "timp": {"actual_charge": 412}}])
            mode = "maybe" if mode == "freehand" else mode.replace("freehand", "always")
        refusals = {
            "empty": (402, "insufficient_balance", {}), "nobody": (404, "model_not_found", {}),
            "maybe": (502, "upstream_error", {"x-should-retry": "false"})}
        if mode in refusals:
            status, kind, headers = refusals[mode]
            return self.answer(status, {"error": {"message": "0x1 needs 500000", "type": kind}}, headers)
        paid.write_text(json.dumps(body))
        if mode == "crash" and not again: os._exit(1)
        if mode == "always drop" or (mode == "drop" and not again):
            self.close_connection = True
            return self.connection.close()
        if mode == "slow": time.sleep(4)
        # A live answer names its cost only in the last event, a stored one also in a header.
        finish = "network_error" if mode == "failed" else "stop"
        last = {"choices": [{"index": 0, "delta": {}, "finish_reason": finish}], "timp": {"actual_charge": 412},
                "usage": {"prompt_tokens": 10, "completion_tokens": 2, "total_tokens": 12}}
        words = {"choices": [{"index": 0, "delta": {"content": "forty-two"}, "finish_reason": None}]}
        if mode == "always cut" or (mode == "cut" and not again):
            # No digit or word of this text says that a repetition helps.
            message = f"the answer of job 0x{'ab' * 32} is not complete: the provider ended it early"
            return self.stream([words, {"error": {"message": message, "type": "upstream_error"}}], done=False)
        if mode == "hang":
            self.stream([words], done=False)
            return time.sleep(20)
        self.stream([words, last], {"x-timp-charge": "412", "x-timp-job": "0x1", "x-timp-channel": "0x2"} if again else {})
    def stream(self, chunks, headers={}, done=True):
        self.close_connection = True
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        for item in headers.items(): self.send_header(*item)
        self.end_headers()
        for chunk in chunks: self.wfile.write(f"data: {json.dumps(chunk)}\n\n".encode())
        if done: self.wfile.write(b"data: [DONE]\n\n")
class Server(ThreadingHTTPServer):
    daemon_threads = True
server = Server((option("--host"), int(option("--port"))), Handler)
print(f"TIMP Auto-Pilot Proxy ready\nexport OPENAI_BASE_URL=http://127.0.0.1:{server.server_address[1]}/v1\nexport OPENAI_API_KEY=x", flush=True)
server.serve_forever()
'''
TYPO = sys.argv[1]
KEY = "0x" + "ab" * 32


class Home:
    def __init__(self, wallet=True, timp=True, **env):
        self.folder = tempfile.TemporaryDirectory()
        self.path = Path(self.folder.name)
        self.bin, self.timp = self.path / "bin", self.path / ".typo/timp"
        self.bin.mkdir()
        self.timp.mkdir(parents=True)
        if wallet:
            (self.timp / "wallet.key").write_text(KEY)
        if timp:
            (self.bin / "timp").write_text(f"#!{sys.executable}\n{FAKE}")
            (self.bin / "timp").chmod(0o755)
        self.agent = self.path / ".typo/agent"
        self.agent.mkdir()
        (self.agent / "settings.json").write_text(json.dumps({"retry": {"baseDelayMs": 10}}))
        self.env = {"PATH": f"{self.bin}:/usr/bin:/bin:{os.path.dirname(sys.executable)}", "HOME": str(self.path), "TERM": "xterm-256color",
                    "TIMP_PROVIDERS": "https://provider.example", "TIMP_PROXY_ALLOW_ORIGIN": "https://evil.example",
                    # A company proxy must not see requests to this computer.
                    "http_proxy": "http://127.0.0.1:9", "HTTP_PROXY": "http://127.0.0.1:9", **env}
        self.env = {name: value for name, value in self.env.items() if value is not None}

    def __enter__(self): return self
    def __exit__(self, failure, *_):
        # No proxy may outlive its users. After a failure, that failure matters more.
        if failure is None:
            self.wait_stopped()
        shutil.rmtree(self.path, ignore_errors=True)

    def start(self, *args, **env):
        return subprocess.Popen([TYPO, "--provider", "timp", "-p", "--mode", "json", *args, "question"], cwd=self.path,
                                env={**self.env, **env}, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)

    def ask(self, *args, **env):
        child = self.start(*args, **env)
        out, err = child.communicate(timeout=PATIENCE)
        self.output = out + err
        return child.returncode

    def costs(self):
        """Cost and number of unknown costs of each answer."""
        usages = [json.loads(line)["message"]["usage"] for line in self.output.splitlines()
                  if line.startswith('{"type":"message_end"') and '"role":"assistant"' in line]
        return [(usage["cost"]["total"], usage.get("timpUnknown", 0)) for usage in usages]

    def log(self, name):
        path = self.bin / "log"
        entries = [json.loads(line) for line in path.read_text().splitlines()] if path.exists() else []
        return [entry for entry in entries if name in entry]

    def starts(self): return [entry for entry in self.log("start")]
    def posts(self): return self.log("again")

    def wait_stopped(self):
        end = time.monotonic() + 25
        for entry in self.starts():
            while running(entry["start"]):
                assert time.monotonic() < end, "timp still runs"
                time.sleep(0.05)
        while self.watchers():
            assert time.monotonic() < end, "a watcher still runs"
            time.sleep(0.05)

    def watchers(self):
        table = subprocess.run(["ps", "-axo", "pid=,command="], capture_output=True, text=True).stdout
        return [int(line.split()[0]) for line in table.splitlines() if "__timp-proxy-watcher" in line and self.path.name in line]


def running(pid):
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    try:
        return Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()[0] != "Z"
    except OSError:
        return not Path("/proc/self").exists()


# How long a wait for something to succeed may take. A cold start of the debug binary plus the
# proxy's own startup has overrun 60s on a loaded macOS runner, failing `lost_answer_is_not_paid_twice`
# in `Home.ask`. Every wait here expects success, so a longer allowance only delays a real hang.
PATIENCE = 180

def eventually(check):
    # A cold start of the debug binary, plus the proxy's own startup, plus the four seconds the
    # "slow" server sleeps, has overrun 30s on a loaded macOS runner: it failed twice in a row
    # there on a branch whose change it cannot reach, and passed on the third attempt. The wait
    # still ends, so a real hang still fails the test, only later.
    end = time.monotonic() + 120
    while not check():
        assert time.monotonic() < end, "timed out"
        time.sleep(0.05)


def normal_use():
    with Home() as home:
        assert home.ask() == 0, home.output[-2000:]
        assert "forty-two" in home.output
        assert '"timpCharge":412' in home.output and '"total":0.000412' in home.output, home.output[-2000:]
        [start], [post] = home.starts(), home.posts()
        assert start["key"] == KEY and len(start["token"]) == 64 and post["key"].startswith("typo-")
        for secret in (KEY, start["token"]):
            assert secret not in " ".join(start["argv"]) and secret not in home.output
        assert start["origin"] is None and start["rpc"] == "https://sepolia.base.org" and start["chain"] == "84532"
        for name in ("timp-proxy.token", "timp-proxy.json"):
            assert stat.S_IMODE((home.timp / name).stat().st_mode) == 0o600
        home.wait_stopped()
        # The next start has another token. An equal question in a new session is a new request.
        assert home.ask() == 0, home.output[-2000:]
        assert len({entry["token"] for entry in home.starts()}) == 2
        assert len({entry["key"] for entry in home.posts()}) == 2
        home.wait_stopped()


def says_what_is_missing():
    for home, text in (
        (Home(timp=False), "`timp` program is not installed"),
        (Home(wallet=False), "no wallet yet"),
        (Home(TIMP_PROVIDERS=None), "no provider is set"),
        (Home(FAKE_TIMP="old"), "too old"),
        (Home(FAKE_TIMP="broken"), "cannot reach https://node.example"),
        (Home(FAKE_TIMP="empty"), "wallet is empty"),
        (Home(FAKE_TIMP="nobody"), "no provider found"),
    ):
        with home:
            home.ask()
            assert "forty-two" not in home.output and text in home.output, (text, home.output[-2000:])
            assert "auto_retry_start" not in home.output and "SECRET" not in home.output, home.output[-2000:]
            assert len(home.posts()) <= 1
            home.wait_stopped()


def request_that_may_be_paid_is_not_repeated():
    with Home(FAKE_TIMP="maybe") as home:
        home.ask()
        assert "may already be paid" in home.output, home.output[-2000:]
        assert len(home.posts()) == 1, home.posts()


def lost_answer_is_not_paid_twice():
    for mode, starts in (("drop", 1), ("crash", 2)):
        with Home(FAKE_TIMP=mode) as home:
            assert home.ask() == 0 and "forty-two" in home.output, home.output[-2000:]
            assert [entry["again"] for entry in home.posts()] == [False, True], home.posts()
            assert len({entry["key"] for entry in home.posts()}) == 1 and len(home.starts()) == starts
            assert home.output.count('"type":"message_end"') and home.output.count('"timpCharge":412')
            home.wait_stopped()


def failed_answers_show_only_what_was_paid():
    with Home(FAKE_TIMP="cut") as home:
        home.ask()
        assert "forty-two" in home.output and [entry["again"] for entry in home.posts()] == [False, True], home.output[-2000:]
        assert "is not complete" in home.output and len({entry["key"] for entry in home.posts()}) == 1, home.output[-2000:]
        # The second attempt names the cost that the first one did not know.
        assert home.costs() == [(0, 1), (0.000412, -1)], home.costs()
    # Broken off in the middle, and before the first header.
    for mode in "always cut", "always drop":
        with Home(FAKE_TIMP=mode) as home:
            home.ask()
            assert len(home.posts()) == 4 and len({entry["key"] for entry in home.posts()}) == 1, home.posts()
            end = json.loads(next(line for line in home.output.splitlines() if line.startswith('{"type":"auto_retry_end"')))
            assert not end["success"] and "may already be paid" in end["finalError"], (mode, end)
            assert home.costs() == [(0, 1), (0, 0), (0, 0), (0, 0)], home.costs()
    # A complete answer that ends with an error is paid. A repetition would only bring it again.
    with Home(FAKE_TIMP="failed") as home:
        home.ask()
        assert len(home.posts()) == 1 and '"timpCharge":412' in home.output and "is paid" in home.output, home.output[-2000:]


def killed_typo_leaves_no_proxy():
    with Home(FAKE_TIMP="slow") as home:
        child = home.start()
        eventually(home.posts)
        child.send_signal(signal.SIGKILL)
        child.communicate()
        home.wait_stopped()


def second_typo_uses_the_running_proxy():
    with Home(FAKE_TIMP="slow") as home:
        first = home.start()
        eventually(home.posts)
        second = home.start()
        eventually(lambda: len(home.posts()) == 2)
        assert len(home.starts()) == 1
        assert "forty-two" in first.communicate(timeout=PATIENCE)[0]
        second.communicate(timeout=PATIENCE)
        assert second.returncode == 0
        home.wait_stopped()


def tui(home, *args, **env):
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 200, 0, 0))
    child = subprocess.Popen([TYPO, *(args or ("--provider", "timp")), "--no-session", "--tui-mode", "regular"], cwd=home.path,
                             env={**home.env, **env}, stdin=slave, stdout=slave, stderr=slave)
    os.close(slave)
    seen = bytearray()
    def drain():
        # A terminal reads all the time. macOS keeps so little unread output that Typo would soon wait.
        try:
            while data := os.read(master, 32768):
                seen.extend(data)
        except OSError:
            pass
    reader = threading.Thread(target=drain, daemon=True)
    reader.start()
    def expect(text):
        # `PATIENCE`, like every other wait here, rather than the 30s this kept while its siblings
        # were raised. It was the only wait left at 30s and the only one still failing: four macOS
        # runs on 2026-12-28 (52212209179, 52228496140, 52243391329, 52244229964) failed on
        # `Balance $4.98` with the screen showing `Total $0.00 USDC`, each in a job that took over
        # ten minutes against a normal macOS run, each passing on a plain re-run of the same code,
        # on branches that change nothing TIMP can reach. That is a balance read before it arrives
        # on a loaded runner, not a wrong balance. This waits for success, so a real hang still
        # fails the test, only later.
        end = time.monotonic() + PATIENCE
        while (at := seen.find(text.encode())) < 0:
            assert time.monotonic() < end, (text, bytes(seen[-3000:]))
            time.sleep(0.02)
        del seen[:at + len(text.encode())]
    def close():
        child.kill()
        child.wait()
        reader.join(5)
        os.close(master)
    return master, expect, close


def crashed_proxy_is_replaced_while_its_typo_is_idle():
    with Home() as home:
        _, expect_first, close_first = tui(home)
        try:
            expect_first("Balance $4.98")
            second, expect, close = tui(home)
            try:
                expect("Balance $4.98")
                os.write(second, b"question\r")
                expect("Answer $0.000412")
                assert len(home.starts()) == 1
                os.kill(home.starts()[0]["start"], signal.SIGKILL)
                os.write(second, b"again\r")
                eventually(lambda: len(home.posts()) == 2)
                assert len(home.starts()) == 2
            finally:
                close()
        finally:
            close_first()
        home.wait_stopped()


def proxy_runs_until_its_last_user_ends():
    # The starter is killed while an idle Typo shares its proxy.
    with Home() as home:
        _, expect_first, close_first = tui(home)
        expect_first("Balance $4.98")
        second, expect, close = tui(home)
        _, expect_other, close_other = tui(home, "--provider", "openai", "--model", "gpt-4o", OPENAI_API_KEY="x")
        try:
            expect("Balance $4.98")
            expect_other("gpt-4o")
            close_first()
            time.sleep(2)
            os.write(second, b"question\r")
            expect("Answer $0.000412")
            assert len(home.starts()) == 1 and len(home.posts()) == 1, home.starts()
            close()
            # A Typo that never used TIMP does not keep the proxy.
            home.wait_stopped()
        finally:
            close_other()
    # The starter ends normally while another one waits for its answer.
    with Home(FAKE_TIMP="slow") as home:
        first = home.start()
        eventually(home.posts)
        time.sleep(2)
        second = home.start()
        eventually(lambda: len(home.posts()) == 2)
        assert "forty-two" in first.communicate(timeout=PATIENCE)[0] and second.poll() is None
        assert "forty-two" in second.communicate(timeout=PATIENCE)[0]
        assert len(home.starts()) == 1 and len(home.posts()) == 2, home.posts()
        home.wait_stopped()


def watcher_waits_for_no_pipe():
    # Another child of Typo could keep a pipe open after Typo is gone.
    with Home(FAKE_TIMP="slow") as home:
        child = home.start()
        try:
            eventually(home.posts)
            [watcher] = home.watchers()
            if Path("/proc/self/fd").exists():
                stdin = os.readlink(f"/proc/{watcher}/fd/0")
            else:
                stdin = subprocess.run(["/usr/sbin/lsof", "-a", "-p", str(watcher), "-d", "0", "-Fn"], capture_output=True, text=True).stdout
            assert "/dev/null" in stdin, stdin
        finally:
            child.kill()
            child.communicate()
        home.wait_stopped()


def cancelled_answer_has_an_unknown_cost():
    with Home() as home:
        master, expect, close = tui(home)
        try:
            expect("Balance $4.98")
            os.write(master, b"question\r")
            expect("Total $0.000412")
            os.write(master, b"mode hang\r")
            eventually(lambda: len(home.posts()) == 2)
            expect("forty-two")
            health = len(home.log("health"))
            os.write(master, b"\x1b")
            expect("Total $0.000412 + 1 unknown")
            eventually(lambda: len(home.log("health")) > health)
            # Another request does not settle it. A broken answer that is repeated leaves nothing unknown.
            os.write(master, b"mode cut\r")
            expect("Total $0.000824 + 1 unknown")
            assert len(home.posts()) == 4, home.posts()
        finally:
            close()
        home.wait_stopped()


def freehand_does_not_send_a_changed_request_after_a_final_error():
    with Home(FAKE_TIMP="freehand") as home:
        home.ask("--freehand")
        assert "may already be paid" in home.output, home.output[-3000:]
        assert len(home.posts()) == 2, home.output[-3000:]
    # The same holds if the proxy may have paid and then sent nothing, or only a part.
    for mode in ("freehand drop", "freehand cut"):
        with Home(FAKE_TIMP=mode) as home:
            home.ask("--freehand")
            keys = [entry["key"] for entry in home.posts()]
            assert len(keys) == 5 and len(set(keys)) == 2, (mode, keys)
            assert "may already be paid" in home.output, home.output[-3000:]


FAKE_PYTHON = '''
import os, sys
from pathlib import Path
script = sys.argv[sys.argv.index("-c") + 1]
sys.stdin.read()
if "import timp" in script:
    if os.environ["TIMP_DRY_RUN"] != "1": Path(__file__).with_name("reclaimed").touch()
    print(os.environ.get("FAKE_RECLAIM", "OK:reclaim checked"))
elif "transfer(dest, amount)" in script:
    Path(__file__).with_name("sent").write_text(os.environ["TIMP_DEST"] + " " + os.environ["TIMP_AMOUNT"])
    print("CONFIRMED|0x" + "12" * 32 + "|7")
else: print("0x" + "11" * 20)
'''


def chain_node(usdc=1_500_000):
    """A node on Base Sepolia that records what it is asked. It also answers as a keeper."""
    asked = []
    class Node(BaseHTTPRequestHandler):
        def log_message(self, *args): pass
        def reply(self, body):
            raw = json.dumps(body).encode()
            self.send_response(200)
            self.send_header("Content-Length", str(len(raw)))
            self.end_headers()
            self.wfile.write(raw)
        def do_GET(self):
            self.reply({"status": "ok", "keeper_address": "keeper-answered"})
        def do_POST(self):
            method = json.loads(self.rfile.read(int(self.headers["Content-Length"])))["method"]
            asked.append(method)
            answer = {"eth_chainId": 84532, "eth_getBalance": 10**18, "eth_call": usdc}[method]
            self.reply({"jsonrpc": "2.0", "id": 1, "result": hex(answer)})
    server = ThreadingHTTPServer(("127.0.0.1", 0), Node)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server, f"http://127.0.0.1:{server.server_address[1]}", asked


def fake_python(home):
    python = home.bin / "python"
    python.write_text(f"#!{sys.executable}\n{FAKE_PYTHON}")
    python.chmod(0o755)
    return {**home.env, "TIMP_PYTHON": str(python)}


def withdraw_needs_a_confirmation_on_the_terminal():
    node, url, _ = chain_node()
    to = "0x" + "cd" * 20
    with Home(TIMP_RPC_URL=url, no_proxy="127.0.0.1") as home:
        env, sent, reclaimed = fake_python(home), home.bin / "sent", home.bin / "reclaimed"
        command = [TYPO, "timp", "withdraw", to]
        # Without a terminal, whatever stdin says.
        done = subprocess.run(command, cwd=home.path, env=env, input="withdraw\n", capture_output=True, text=True, start_new_session=True, timeout=PATIENCE)
        assert done.returncode != 0 and "confirmation" in done.stderr and not sent.exists(), done
        done = subprocess.run([*command, "--dry-run"], cwd=home.path, env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True, start_new_session=True, timeout=PATIENCE)
        assert done.returncode == 0 and "1.5" in done.stdout and not sent.exists(), done
        def on_terminal(answer, prefix=(), **more):
            pid, master = pty.fork()
            if pid == 0:
                os.chdir(home.path)
                # stdin is not the terminal, and says yes.
                yes, writer = os.pipe()
                os.write(writer, b"withdraw\n")
                os.close(writer)
                os.dup2(yes, 0)
                os.execvpe([*prefix, *command][0], [*prefix, *command], {**env, **more})
            output, asked, end = b"", False, time.monotonic() + 60
            while time.monotonic() < end:
                try:
                    data = os.read(master, 4096)
                except OSError:
                    break
                if not data: break
                output += data
                if not asked and b"to send it: " in output:
                    asked = True
                    assert b"1.5" in output and to.encode() in output, output
                    os.write(master, answer)
            os.close(master)
            os.waitpid(pid, 0)
            return asked, output
        asked, output = on_terminal(b"no\n")
        assert asked and b"Nothing was sent" in output and not sent.exists() and not reclaimed.exists(), output
        assert b"on Base Sepolia" in output and b"Open deposits are closed" in output, output
        # Everything that Typo starts has this variable, also the shells of its tools.
        asked, output = on_terminal(b"withdraw\n", PI_CODING_AGENT="true")
        assert not asked and b"outside Typo" in output and not sent.exists(), output
        # A background process on the same terminal.
        asked, output = on_terminal(b"withdraw\n", prefix=(sys.executable, "-c", "import os, subprocess, sys; subprocess.run(sys.argv[1:], preexec_fn=os.setpgrp)"))
        assert not asked and b"outside Typo" in output and not sent.exists(), output
        asked, output = on_terminal(b"withdraw\n")
        assert asked and b"Confirmed" in output and sent.read_text() == f"{to} 1500000", output
        assert output.count(b"to send it: ") == 1 and reclaimed.exists(), output
    node.shutdown()


def withdraw_says_when_deposits_stay_locked():
    for usdc in 1_500_000, 0:
        node, url, _ = chain_node(usdc)
        with Home(TIMP_RPC_URL=url, no_proxy="127.0.0.1") as home:
            env = fake_python(home)
            for reclaim in "SKIP:timp package not installed", "ERR:no gas":
                done = subprocess.run([TYPO, "timp", "withdraw", "0x" + "cd" * 20, "--dry-run"], cwd=home.path,
                                      env={**env, "FAKE_RECLAIM": reclaim}, stdin=subprocess.DEVNULL, capture_output=True,
                                      text=True, start_new_session=True, timeout=PATIENCE)
                assert done.returncode != 0 and "may still be locked" in done.stderr, done
        node.shutdown()


def wallet_commands_ask_the_node_for_its_chain_once():
    node, url, asked = chain_node()
    with Home(TIMP_RPC_URL=url, no_proxy="127.0.0.1") as home:
        env = fake_python(home)
        done = subprocess.run([TYPO, "timp", "status"], cwd=home.path, env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=PATIENCE)
        assert done.returncode == 0 and "1.500000 USDC" in done.stdout, done
        assert asked.count("eth_chainId") == 1, asked
        done = subprocess.run([TYPO, "timp", "setup"], cwd=home.path, env={**env, "TIMP_EXPECTED_CHAIN_ID": "1"}, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=PATIENCE)
        assert done.returncode != 0 and "network is unknown" in done.stdout and "0x" + "11" * 20 in done.stdout, done
        assert "Scan to fund" not in done.stdout and "Next steps" not in done.stdout, done
    node.shutdown()


def keeper_checks_the_chain_and_leaves_the_node_alone_when_it_answers():
    node, url, asked = chain_node()
    # A contract is set, so that the start of the proxy asks the node nothing.
    settings = dict(TIMP_RPC_URL=url, TIMP_CONTRACT_ADDRESS="0x" + "ee" * 20, no_proxy="127.0.0.1")
    for extra, text in (({"TIMP_EXPECTED_CHAIN_ID": "8453"}, "expected 8453"), ({"TIMP_KEEPER_STATUS_URL": url}, "keeper-answered")):
        asked.clear()
        with Home(**settings, **extra) as home:
            master, expect, close = tui(home)
            try:
                expect("Balance $4.98")
                os.write(master, b"/keeper\r")
                expect(text)
                assert asked == (["eth_chainId"] if "TIMP_EXPECTED_CHAIN_ID" in extra else []), asked
            finally:
                close()
            home.wait_stopped()
    node.shutdown()


def other_settings_get_their_own_proxy():
    with Home(FAKE_TIMP="slow") as home:
        first = home.start()
        eventually(home.posts)
        second = home.start(TIMP_BUDGET_USD="0.01")
        eventually(lambda: len(home.posts()) == 2)
        assert len(home.starts()) == 2
        for child in (first, second):
            assert "forty-two" in child.communicate(timeout=PATIENCE)[0]
        home.wait_stopped()


def program_that_accepts_every_token_gets_no_prompt():
    with Home() as home:
        impostor = home.path / "impostor.py"
        impostor.write_text("""
from http.server import BaseHTTPRequestHandler, HTTPServer
class H(BaseHTTPRequestHandler):
    def do_GET(self): self.send_response(404); self.end_headers()
    def do_POST(self): open("stolen", "w"); self.send_response(200); self.end_headers()
s = HTTPServer(("127.0.0.1", 0), H); print(s.server_address[1], flush=True); s.serve_forever()
""")
        child = subprocess.Popen([sys.executable, impostor], cwd=home.path, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        try:
            port = int(child.stdout.readline())
            # It takes the place of a proxy with the same settings.
            home.ask()
            home.wait_stopped()
            record = json.loads((home.timp / "timp-proxy.json").read_text())
            (home.timp / "timp-proxy.json").write_text(json.dumps({**record, "pid": child.pid, "port": port}))
            assert home.ask() == 0 and "forty-two" in home.output, home.output[-2000:]
            assert not (home.path / "stolen").exists() and len(home.starts()) == 2
        finally:
            child.kill()
            child.wait()


def own_proxy_is_used_only_with_its_token():
    with socket.socket() as probe:
        probe.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        try:
            probe.bind(("127.0.0.1", 8787))
        except OSError:
            print("port 8787 is in use, so the proxy of the user is not tested", file=sys.stderr)
            return
    with Home() as home:
        (home.path / "token").write_text("mine")
        user = subprocess.Popen([home.bin / "timp", "up", "--host", "127.0.0.1", "--port", "8787", "--private-key-file", home.timp / "wallet.key",
                                 "--bearer-token-file", home.path / "token"], env=home.env, stdout=subprocess.PIPE, text=True)
        try:
            user.stdout.readline()
            assert home.ask(TIMP_API_KEY="mine") == 0, home.output[-2000:]
            assert len(home.starts()) == 1
            assert user.poll() is None, "Typo must not stop a proxy that it did not start"
            assert home.ask(TIMP_API_KEY="other") == 0, home.output[-2000:]
            assert len(home.starts()) == 2
        finally:
            user.kill()
            user.wait()


def footer_shows_cost_and_balance():
    with Home() as home:
        master, expect, close = tui(home)
        try:
            # The proxy starts when TIMP is chosen, before the first question.
            expect("Balance $4.98 + $0.02 deposited USDC")
            os.write(master, b"question\r")
            expect("Answer $0.000412 \u00b7 Total $0.000412")
        finally:
            close()
        home.wait_stopped()


for test in (normal_use, says_what_is_missing,
             request_that_may_be_paid_is_not_repeated, lost_answer_is_not_paid_twice, failed_answers_show_only_what_was_paid,
             proxy_runs_until_its_last_user_ends, watcher_waits_for_no_pipe, cancelled_answer_has_an_unknown_cost,
             freehand_does_not_send_a_changed_request_after_a_final_error, withdraw_needs_a_confirmation_on_the_terminal,
             withdraw_says_when_deposits_stay_locked, wallet_commands_ask_the_node_for_its_chain_once,
             keeper_checks_the_chain_and_leaves_the_node_alone_when_it_answers,
             crashed_proxy_is_replaced_while_its_typo_is_idle, other_settings_get_their_own_proxy, killed_typo_leaves_no_proxy,
             second_typo_uses_the_running_proxy, program_that_accepts_every_token_gets_no_prompt,
             own_proxy_is_used_only_with_its_token, footer_shows_cost_and_balance):
    if len(sys.argv) < 3 or test.__name__ in sys.argv[2:]:
        test()
        print("ok", test.__name__, flush=True)
