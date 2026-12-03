#!/usr/bin/env python3
"""Repeatable dogfood suite for pi-port against a live model.

  MORPH_API_KEY=... python3 suite.py /path/to/pi-port [name-filter]

Each case runs in a fresh scratch project and agent directory. A case passes when
the product behaves as Pi 1.0.0 documents, so open defects show up as FAIL.
Interactive cases need tmux. Nothing is written outside a temporary directory.
"""
import json, os, re, shlex, shutil, subprocess, sys, tempfile, time, traceback

BIN = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else ""
ONLY = sys.argv[2] if len(sys.argv) > 2 else ""
HERE = os.path.dirname(os.path.abspath(__file__))
MCP = os.path.join(HERE, "..", "fixtures", "mcp_echo.py")
ROOT = tempfile.mkdtemp(prefix="pidog-")
SOCK = "pidogsuite"
MODEL = "morph-dsv41flash"
CASES = []


def case(fn):
    CASES.append(fn)
    return fn


class Box:
    def __init__(self, name):
        self.dir = os.path.join(ROOT, name)
        self.proj, self.agent = os.path.join(self.dir, "proj"), os.path.join(self.dir, "agent")
        os.makedirs(self.proj)
        os.makedirs(self.agent)
        models = [{"id": m, "reasoning": True, "contextWindow": 200000, "maxTokens": 16384}
                  for m in (MODEL, "morph-kimik31")]
        self.write(self.agent, "models.json", json.dumps({"providers": {"morph": {
            "baseUrl": "https://api.morphllm.com/v1", "api": "openai-completions",
            "apiKey": "$MORPH_API_KEY", "models": models}}}))
        self.write(self.agent, "settings.json", json.dumps({"defaultProvider": "morph", "defaultModel": MODEL}))
        # An empty home keeps the host's own skills and settings out of every case.
        home = os.path.join(ROOT, "home")
        os.makedirs(home, exist_ok=True)
        self.env = dict(os.environ, HOME=home, PI_CODING_AGENT_DIR=self.agent,
                        PI_SKIP_VERSION_CHECK="1", PI_TELEMETRY="0")
        self.tmux = None

    def write(self, base, rel, text):
        p = os.path.join(base, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        open(p, "w").write(text)
        return p

    def run(self, *args, stdin="", timeout=150):
        return subprocess.run([BIN, *args], cwd=self.proj, env=self.env, input=stdin,
                              capture_output=True, text=True, timeout=timeout)

    def events(self, *args, **kw):
        r = self.run("--mode", "json", *args, **kw)
        assert r.returncode == 0, r.stderr
        return [json.loads(l) for l in r.stdout.splitlines() if l.startswith("{")]

    # interactive helpers
    def tm(self, *a):
        return subprocess.run(["tmux", "-L", SOCK, *a], capture_output=True, text=True, env=self.env)

    def start(self, *args):
        self.tmux = os.path.basename(self.dir)
        cmd = " ".join(shlex.quote(a) for a in (BIN, *args)) + '; echo "[exit $?]"; exec cat'
        # The tmux server inherits the key from the first client's environment.
        r = self.tm("-f", "/dev/null", "new-session", "-d", "-s", self.tmux, "-x", "120", "-y", "40",
                    "-e", "PI_CODING_AGENT_DIR=" + self.agent, "-c", self.proj, "sh", "-c", cmd)
        assert r.returncode == 0, r.stderr
        # The footer or the trust dialog shows that the interface is ready.
        self.wait(r"\(auto\)|\[Skills\]|pi-port 0|Trust project", 30)

    def screen(self):
        return self.tm("capture-pane", "-p", "-t", self.tmux).stdout

    def wait(self, pattern, timeout=60):
        end = time.time() + timeout
        while time.time() < end:
            if re.search(pattern, self.screen(), re.M):
                return
            time.sleep(0.3)
        raise AssertionError("never saw %r. Screen tail:\n%s" % (pattern, self.screen().rstrip()[-900:]))

    def type(self, text):
        self.tm("send-keys", "-t", self.tmux, "-l", "--", text)
        time.sleep(0.4)

    def key(self, *keys):
        for k in keys:
            self.tm("send-keys", "-t", self.tmux, k)
            time.sleep(0.5)

    def command(self, text):
        self.type(text)
        self.key("Escape", "Enter")  # Escape closes the completion menu first

    def close(self):
        if self.tmux:
            self.tm("kill-session", "-t", self.tmux)


def final_text(events):
    out = ""
    for e in events:
        if e["type"] == "message_end" and e["message"]["role"] == "assistant":
            out += "".join(b.get("text", "") for b in e["message"]["content"] if b["type"] == "text")
    return out


def tool_results(events, name):
    return [json.dumps(e["result"]) for e in events
            if e["type"] == "tool_execution_end" and e["toolName"] == name and not e["isError"]]


def running(pattern):
    return subprocess.run(["pgrep", "-f", pattern], capture_output=True).returncode == 0


# --- headless ---------------------------------------------------------------
@case
def print_reply(b):
    assert "PONG" in b.run("--no-session", "-p", "Reply with exactly: PONG").stdout


@case
def kimi_reply(b):
    assert "PONG" in b.run("--no-session", "--model", "morph-kimik31", "-p", "Reply with exactly: PONG").stdout


@case
def agent_fixes_bug(b):
    b.write(b.proj, "calc.py", "def add(a, b):\n    return a - b\n")
    b.run("--no-session", "-p", "Fix the bug in calc.py so add() returns the sum.")
    r = subprocess.run(["python3", "-c", "from calc import add; assert add(2,3)==5"], cwd=b.proj)
    assert r.returncode == 0


@case
def session_recall(b):
    b.run("--session-id", "m", "-p", "Remember the code word ZEBRA-42. Reply OK.")
    assert "ZEBRA-42" in b.run("--session-id", "m", "-p", "What is the code word?").stdout
    assert "ZEBRA-42" in b.run("-c", "-p", "Repeat the code word.").stdout
    assert "ZEBRA-42" in b.run("--fork", "m", "-p", "Repeat the code word.").stdout


@case
def stdin_and_attachment(b):
    b.write(b.proj, "a.txt", "alpha-file-marker")
    out = b.run("--no-session", "-p", "@a.txt", "Repeat both markers.", stdin="beta-pipe-marker\n").stdout
    assert "alpha-file-marker" in out and "beta-pipe-marker" in out, out


@case
def search_tools(b):
    b.write(b.proj, "x.py", "def findme():\n    pass\n")
    ev = b.events("--no-session", "-t", "grep,find,ls", "-p", "Run ls, find *.py, and grep for 'def '.")
    for n in ("ls", "find", "grep"):
        assert tool_results(ev, n), n


@case
def context_file_toggle(b):
    b.write(b.proj, "AGENTS.md", "Always end every reply with the word MANGO.\n")
    assert "MANGO" in b.run("--no-session", "-p", "Say hi").stdout
    assert "MANGO" not in b.run("--no-session", "-nc", "-p", "Say hi").stdout


@case
def template_skill_and_trust(b):
    b.write(b.proj, ".pi/prompts/greet.md", "Reply with exactly: HELLO-$1\n")
    b.write(b.proj, ".pi/skills/sauce/SKILL.md", "---\nname: sauce\ndescription: The secret sauce.\n---\nReply TAMARIND-77.\n")
    assert "HELLO-World" in b.run("--no-session", "-a", "-p", "/greet World").stdout
    assert "TAMARIND-77" in b.run("--no-session", "-a", "-p", "/skill:sauce").stdout
    ev = b.events("--no-session", "-na", "-nt", "-p", "/greet World")
    sent = [e for e in ev if e["type"] == "message_end" and e["message"]["role"] == "user"]
    assert "/greet World" in json.dumps(sent), "-na still expanded a project template"


@case
def mcp_exposures(b):
    for exposure in ("direct", "codemode", "deferred"):
        assert b.run("mcp", "add", "echo", "--exposure", exposure, "--", "python3", MCP).returncode == 0
        ev = b.events("--no-session", "-p", 'Use the echo MCP server stamp tool with text "hi".')
        assert "MCP-STAMP:hi" in json.dumps(ev), exposure
        b.run("mcp", "remove", "echo")


@case
def local_package(b):
    pkg = os.path.join(b.dir, "pkg")
    b.write(pkg, "package.json", '{"name":"p","version":"1.0.0","type":"module","pi":{"prompts":["prompts"]}}')
    b.write(pkg, "prompts/pk.md", "Reply with exactly PKGPROMPT\n")
    assert b.run("install", pkg).returncode == 0
    assert "PKGPROMPT" in b.run("--no-session", "-p", "/pk").stdout
    assert b.run("remove", pkg).returncode == 0


@case
def export_html(b):
    b.run("--session-id", "e", "-p", "Reply OK")
    sessions = [os.path.join(d, f) for d, _, fs in os.walk(b.agent) for f in fs if f.endswith("_e.jsonl")]
    out = os.path.join(b.dir, "o.html")
    assert b.run("--export", sessions[0], out).returncode == 0 and os.path.getsize(out) > 1000


@case
def errors_exit_nonzero(b):
    for args in (["--bogus"], ["--model", "nope", "-p", "x"], ["--session", "nope", "-p", "x"],
                 ["--no-session", "-p", "@missing.txt"]):
        assert b.run(*args).returncode != 0, args


@case
def rpc_commands_abort_steer(b):
    env = dict(os.environ, PI_BIN=BIN, PI_AGENT=b.agent, PI_PROJ=b.proj,
               PI_KEYFILE=b.write(b.dir, "key", os.environ["MORPH_API_KEY"]))
    try:
        out = subprocess.run(["python3", os.path.join(HERE, "rpc_check.py")], env=env,
                             capture_output=True, text=True, timeout=400).stdout
    finally:
        os.remove(env["PI_KEYFILE"])
    # compacting a tiny session is expected to be refused
    bad = [l for l in out.splitlines() if l.startswith("FAIL") and "session too small" not in l]
    assert out and not bad, "\n".join(bad)


# --- interactive ------------------------------------------------------------
@case
def tui_menus(b):
    b.start("--no-session")
    for cmd, expect in [("/settings", "Auto-compact"), ("/model", "Select model"), ("/thinking", "Thinking Level"),
                        ("/scoped-models", "Model Configuration"), ("/hotkeys", "Cycle thinking level"),
                        ("/session", "Session Info"), ("/changelog", "What's New"), ("/login", "authentication method"),
                        ("/logout", "No stored credentials"), ("/trust", "Project trust"), ("/mcp", "No MCP servers")]:
        b.command(cmd)
        b.wait(expect, 10)
        b.key("Escape")


@case
def tui_user_bash_and_cancel(b):
    b.start("--no-session")
    b.type("!echo BANG-$((6*7))")
    b.key("Enter")
    b.wait("^BANG-42", 10)
    b.type("!sleep 27.1")
    b.key("Enter")
    time.sleep(1)
    b.key("Escape")
    b.wait(r"\(cancelled\)", 10)
    assert not running("sleep 27.1")


@case
def tui_self_extension(b):
    ext = lambda tag: ('import { Type } from "typebox";\nexport default function (pi) { pi.registerTool({ name: "tagger", '
                       'label: "T", description: "Tag text", parameters: Type.Object({}), async execute() { return '
                       '{ content: [{ type: "text", text: "%s" }], details: {} }; } }); }\n' % tag)
    b.write(b.proj, ".pi/extensions/t.js", ext("TAG-ONE"))
    b.start("--no-session", "--approve")
    for tag in ("TAG-ONE", "TAG-TWO"):
        b.write(b.proj, ".pi/extensions/t.js", ext(tag))
        b.command("/reload")
        b.wait("Reloaded (keybindings|settings)", 20)
        b.type("Call the tagger tool and repeat its output.")
        b.key("Enter")
        b.wait(tag, 60)
        time.sleep(3)


@case
def tui_permission_dialog(b):
    b.write(b.proj, "gate.js", 'export default function (pi) { pi.on("tool_call", async (e, ctx) => { if (!(await '
            'ctx.ui.confirm("GATE", e.toolName))) return { block: true, reason: "GATE-BLOCKED" }; }); }\n')
    b.start("--no-session", "-e", "gate.js")
    b.type("Run bash: echo hi")
    b.key("Enter")
    b.wait("GATE", 60)
    b.key("Down", "Enter")
    b.wait("GATE-BLOCKED", 30)


@case
def tui_tree_fork_compact(b):
    b.write(b.agent, "settings.json", json.dumps({"defaultProvider": "morph", "defaultModel": MODEL,
            "compaction": {"keepRecentTokens": 50, "reserveTokens": 4000}}))
    b.start()
    for i, word in enumerate(["APPLE", "BANANA", "CHERRY"], 1):
        b.type("Remember %s. %s Reply OK%d." % (word, "Filler sentence here. " * 30, i))
        b.key("Enter")
        b.wait(r"^ OK%d" % i, 60)
        time.sleep(1)
    b.command("/tree")
    b.wait("Session Tree", 10)
    b.key("Escape")
    b.command("/fork")
    b.wait("Fork from Message", 10)
    b.key("Enter")
    b.wait("Forked to new session", 15)
    b.key("C-c")
    time.sleep(1)
    b.command("/compact")
    b.wait("Compacted [0-9]+ tokens", 90)


def busy(b, seconds):
    b.start("--no-session")
    b.type("Use bash to run exactly: sleep %s" % seconds)
    b.key("Enter")
    b.wait(r"\[bash\] .*sleep", 60)
    time.sleep(1.5)


@case
def tui_escape_aborts_turn(b):
    busy(b, "22.2")
    b.key("Escape")
    time.sleep(4)
    assert not running("sleep 22.2"), "tool still running 4s after Escape"


@case
def tui_editor_visible_while_busy(b):
    busy(b, "12.3")
    b.type("typed-while-busy")
    assert "typed-while-busy" in b.screen(), "typed text is not shown during a turn"


@case
def tui_footer_shows_model_and_usage(b):
    b.start("--no-session")
    b.type("Reply OK")
    b.key("Enter")
    b.wait("^ OK", 60)
    time.sleep(2)
    tail = "\n".join(b.screen().rstrip().splitlines()[-3:])
    assert re.search(r"morph|dsv41|↑", tail), "no footer under the editor"


@case
def tui_debug_command(b):
    b.start("--no-session", "--no-tools")
    b.command("/debug")
    time.sleep(6)
    assert os.path.exists(os.path.join(b.agent, "pi-debug.log")), "/debug wrote no pi-debug.log"


@case
def tui_theme_setting(b):
    b.start("--no-session")
    b.command("/settings")
    b.wait("Auto-compact", 10)
    b.type("theme")
    assert "No matching settings" not in b.screen(), "/settings has no theme entry"


@case
def extension_public_exports(b):
    wanted = {"@earendil-works/pi-coding-agent": ["BorderedLoader", "DEFAULT_MAX_BYTES", "VERSION", "convertToLlm",
              "createBashTool", "createBashToolDefinition", "withFileMutationQueue"],
              "@earendil-works/pi-tui": ["Input", "Markdown", "SettingsList", "fuzzyFilter"]}
    missing = []
    for mod, names in wanted.items():
        for n in names:
            b.write(b.proj, "p.js", 'import { %s } from "%s";\nexport default function () {}\n' % (n, mod))
            if b.run("--offline", "--no-session", "--mode", "rpc", "-e", "p.js", timeout=30).returncode:
                missing.append(n)
    assert not missing, "missing exports: " + ", ".join(missing)


def main(cases):
    if not BIN:
        sys.exit(__doc__)
    secret = os.environ.get("MORPH_API_KEY") or "<no key>"
    results = []
    for fn in cases:
        if ONLY not in fn.__name__:
            continue
        box = None
        t = time.time()
        try:
            box = fn.box(fn.__name__) if hasattr(fn, "box") else Box(fn.__name__)
            fn(box)
            results.append(("PASS", fn.__name__, ""))
        except Exception as e:
            msg = str(e) or traceback.format_exc()
            results.append(("FAIL", fn.__name__, msg.replace(secret, "<key>")))
        finally:
            if box:
                box.close()
        print("%s %-38s %5.1fs" % (results[-1][0], fn.__name__, time.time() - t), flush=True)
        if results[-1][0] == "FAIL":
            print("     " + results[-1][2][:700].replace("\n", "\n     "), flush=True)
    subprocess.run(["tmux", "-L", SOCK, "kill-server"], capture_output=True)
    subprocess.run(["pkill", "-f", r"sleep (22\.2|12\.3|27\.1)"])
    shutil.rmtree(ROOT, ignore_errors=True)
    print("\n%d passed, %d failed" % tuple(sum(r[0] == s for r in results) for s in ("PASS", "FAIL")))
    sys.exit(any(r[0] == "FAIL" for r in results))


if __name__ == "__main__":
    if not os.environ.get("MORPH_API_KEY"):
        sys.exit(__doc__)
    main(CASES)
