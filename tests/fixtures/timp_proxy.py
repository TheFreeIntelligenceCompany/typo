"""Typo starts, uses, repairs and stops `timp up`, and pays for no answer twice.

The fake `timp` has the command line, the ready message, the HTTP answers and the memory of paid
requests of the real one, without a blockchain or money.
"""
import fcntl, json, os, pty, select, signal, socket, stat, struct, subprocess, sys, tempfile, termios, time
from pathlib import Path

FAKE = r'''
import json, os, sys, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
here = Path(__file__).parent
def log(**entry):
    with open(here / "log", "a") as file:
        file.write(json.dumps(entry) + "\n")
def option(name):
    return sys.argv[sys.argv.index(name) + 1]
mode = os.environ.get("FAKE_TIMP", "")
if mode == "old":
    print("usage: timp\ntimp: error: unrecognized arguments: --port", file=sys.stderr)
    sys.exit(2)
if mode == "broken":
    print("error: cannot reach https://node.example/v2/SECRET", file=sys.stderr)
    sys.exit(1)
key = Path(option("--private-key-file")).read_text().strip()
token = Path(option("--bearer-token-file")).read_text().strip()
log(start=os.getpid(), argv=sys.argv, token=token, key=key,
    origin=os.environ.get("TIMP_PROXY_ALLOW_ORIGIN"), rpc=os.environ.get("TIMP_RPC_URL"))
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
            return self.answer(200, {"status": "ok", "wallet": {"usdc_balance_micro": 4980000, "total_remaining_micro_usdc": 20000}})
        if self.allowed(): self.answer(404, {"error": {"message": "unknown endpoint"}})
    def do_POST(self):
        if not self.allowed(): return
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        name = self.headers.get("Idempotency-Key")
        paid = here / ("paid-" + str(name))
        again = paid.exists()
        log(key=name, again=again)
        refusals = {
            "empty": (402, "insufficient_balance", {}), "nobody": (404, "model_not_found", {}),
            "maybe": (502, "upstream_error", {"x-should-retry": "false"})}
        if mode in refusals:
            status, kind, headers = refusals[mode]
            return self.answer(status, {"error": {"message": "0x1 needs 500000", "type": kind}}, headers)
        paid.write_text(json.dumps(body))
        if mode == "crash" and not again: os._exit(1)
        if mode == "drop" and not again:
            self.close_connection = True
            return self.connection.close()
        if mode == "slow": time.sleep(4)
        finish = "network_error" if mode == "failed" else "stop"
        meta = {"x-timp-charge": "412", "x-timp-job": "0x1", "x-timp-channel": "0x2"}
        last = {"choices": [{"index": 0, "delta": {}, "finish_reason": finish}],
                "usage": {"prompt_tokens": 10, "completion_tokens": 2, "total_tokens": 12}}
        if mode == "released":
            meta, last["timp"] = {}, {"actual_charge": 412}
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        for item in meta.items(): self.send_header(*item)
        self.end_headers()
        for chunk in ({"choices": [{"index": 0, "delta": {"content": "forty-two"}}]}, last):
            self.wfile.write(f"data: {json.dumps(chunk)}\n\n".encode())
        if mode == "cut" and not again:
            self.wfile.write(b'data: {"error": {"message": "connection lost"}}\n\n')
            self.close_connection = True
            return
        self.wfile.write(b"data: [DONE]\n\n")
        self.close_connection = True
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
    def __exit__(self, *_): self.folder.cleanup()

    def start(self, *args, **env):
        return subprocess.Popen([TYPO, "--provider", "timp", "-p", "--mode", "json", *args, "question"], cwd=self.path,
                                env={**self.env, **env}, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)

    def ask(self, *args, **env):
        child = self.start(*args, **env)
        out, err = child.communicate(timeout=60)
        self.output = out + err
        return child.returncode

    def log(self, name):
        path = self.bin / "log"
        entries = [json.loads(line) for line in path.read_text().splitlines()] if path.exists() else []
        return [entry for entry in entries if name in entry]

    def starts(self): return [entry for entry in self.log("start")]
    def posts(self): return self.log("again")

    def wait_stopped(self):
        end = time.monotonic() + 15
        for entry in self.starts():
            while running(entry["start"]):
                assert time.monotonic() < end, "timp still runs"
                time.sleep(0.05)


def running(pid):
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    try:
        return Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()[0] != "Z"
    except OSError:
        return not Path("/proc/self").exists()


def eventually(check):
    end = time.monotonic() + 30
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
        assert start["origin"] is None and start["rpc"] == "https://sepolia.base.org"
        for name in ("timp-proxy.token", "timp-proxy.json"):
            assert stat.S_IMODE((home.timp / name).stat().st_mode) == 0o600
        home.wait_stopped()
        # The next start has another token. An equal question in a new session is a new request.
        assert home.ask() == 0, home.output[-2000:]
        assert len({entry["token"] for entry in home.starts()}) == 2
        assert len({entry["key"] for entry in home.posts()}) == 2
        home.wait_stopped()


def released_version_names_the_charge_in_the_stream():
    with Home(FAKE_TIMP="released") as home:
        assert home.ask() == 0 and '"timpCharge":412' in home.output, home.output[-2000:]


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
        totals = [json.loads(line)["message"]["usage"]["cost"]["total"] for line in home.output.splitlines()
                  if line.startswith('{"type":"message_end"') and '"role":"assistant"' in line]
        assert totals == [0, 0.000412], totals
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
        assert "forty-two" in first.communicate(timeout=30)[0]
        second.communicate(timeout=60)
        assert second.returncode == 0
        home.wait_stopped()


def tui(home, **env):
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 200, 0, 0))
    child = subprocess.Popen([TYPO, "--provider", "timp", "--no-session", "--tui-mode", "regular"], cwd=home.path,
                             env={**home.env, **env}, stdin=slave, stdout=slave, stderr=slave)
    os.close(slave)
    seen = b""
    def expect(text):
        nonlocal seen
        end = time.monotonic() + 30
        while text.encode() not in seen:
            left = end - time.monotonic()
            assert left > 0 and select.select([master], [], [], left)[0], (text, seen[-3000:])
            seen += os.read(master, 32768)
        seen = seen.split(text.encode(), 1)[1]
    def close():
        child.kill()
        child.wait()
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


def other_settings_get_their_own_proxy():
    with Home(FAKE_TIMP="slow") as home:
        first = home.start()
        eventually(home.posts)
        second = home.start(TIMP_BUDGET_USD="0.01")
        eventually(lambda: len(home.posts()) == 2)
        assert len(home.starts()) == 2
        for child in (first, second):
            assert "forty-two" in child.communicate(timeout=30)[0]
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


for test in (normal_use, released_version_names_the_charge_in_the_stream, says_what_is_missing,
             request_that_may_be_paid_is_not_repeated, lost_answer_is_not_paid_twice, failed_answers_show_only_what_was_paid,
             crashed_proxy_is_replaced_while_its_typo_is_idle, other_settings_get_their_own_proxy, killed_typo_leaves_no_proxy,
             second_typo_uses_the_running_proxy, program_that_accepts_every_token_gets_no_prompt,
             own_proxy_is_used_only_with_its_token, footer_shows_cost_and_balance):
    if len(sys.argv) < 3 or test.__name__ in sys.argv[2:]:
        test()
        print("ok", test.__name__, flush=True)
