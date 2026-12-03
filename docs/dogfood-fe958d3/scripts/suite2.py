#!/usr/bin/env python3
"""Round two: deterministic cases against a local mock model server (no API key).

  python3 suite2.py /path/to/pi-port [name-filter]

Expected behaviour is taken from the Pi 1.0.0 docs. A FAIL needs a look: it is
either a product gap or a wrong expectation in the case.
"""
import json, os, re, signal, subprocess, sys, threading, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(HERE, "..", "fixtures"))
sys.dont_write_bytecode = True
import suite, mock_llm
from suite import Box, running

PORT = mock_llm.start()
URL = "http://127.0.0.1:%d" % PORT
MODELS = ["echo", "flaky", "ratelimit", "quota", "alwaysfail", "stall", "garbage", "cutoff", "slow", "trunc",
          "think", "evil", "overflow", "big"]
CASES = []


class Mock(Box):
    def __init__(self, name):
        super().__init__(name)
        self.write(self.agent, "models.json", json.dumps({"providers": {"mock": {
            "baseUrl": URL + "/v1", "api": "openai-completions", "apiKey": "mock-key",
            "models": [{"id": m, "contextWindow": 200000, "maxTokens": 4096, "reasoning": m in ("echo", "think")} for m in MODELS]}}}))
        self.settings()
        self.env.pop("MORPH_API_KEY", None)
        mock_llm.HITS.clear()
        mock_llm.LOG.clear()

    def settings(self, **extra):
        base = {"defaultProvider": "mock", "defaultModel": "echo", "retry": {"baseDelayMs": 100}}
        base.update(extra)
        self.write(self.agent, "settings.json", json.dumps(base))

    def p(self, prompt, *args, **kw):
        return self.run("--no-session", *args, "-p", prompt, **kw)

    def call(self, calls, *args, **kw):
        r = self.p("CALL " + json.dumps(calls), *args, **kw)
        assert r.returncode == 0, r.stderr
        return r.stdout

    def reqs(self):
        return [e for e in mock_llm.LOG if "body" in e]

    def system(self, i=0):
        body = self.reqs()[i]["body"]
        return "".join(mock_llm.text_of(m.get("content")) for m in body["messages"] if m["role"] in ("system", "developer"))

    def tools(self, i=0):
        return sorted(t["function"]["name"] for t in self.reqs()[i]["body"].get("tools", []))


def case(fn):
    fn.box = Mock
    CASES.append(fn)
    return fn


def need(cond, detail=""):
    assert cond, str(detail)[:600]


# ---------------------------------------------------------------- providers
@case
def prov_env_command_and_headers(b):
    b.env["MY_KEY"] = "from-env"
    b.write(b.agent, "models.json", '''{ // comment
 "providers": {"mock": {"baseUrl": "%s/v1", "api": "openai-completions", "apiKey": "${MY_KEY}",
   "headers": {"X-Prov": "p", "X-Cmd": "!echo from-command", "X-Win": "provider"},
   "models": [{"id": "echo", "headers": {"x-win": "model"}},], }}, }''' % URL)
    r = b.p("hi")
    need("ECHO:hi" in r.stdout, r.stderr)
    h = b.reqs()[0]["headers"]
    need(h["authorization"] == "Bearer from-env" and h["x-prov"] == "p" and h["x-cmd"] == "from-command" and h["x-win"] == "model", h)


@case
def prov_credential_precedence(b):
    b.write(b.agent, "auth.json", json.dumps({"mock": {"type": "api_key", "key": "from-auth-json"}}))
    b.p("a")
    b.p("b", "--api-key", "from-flag", "--model", "mock/echo")
    got = [r["headers"]["authorization"] for r in b.reqs()]
    need(got == ["Bearer from-auth-json", "Bearer from-flag"], got)


@case
def prov_invalid_models_json_reported(b):
    b.write(b.agent, "models.json", '{"providers": {"mock": {"models": "nope"}}}')
    r = b.run("--list-models")
    need("models.json" in r.stdout + r.stderr, r.stdout + r.stderr)


@case
def prov_model_overrides(b):
    b.write(b.agent, "models.json", json.dumps({"providers": {"openai": {"baseUrl": URL + "/v1", "apiKey": "k",
            "modelOverrides": {"gpt-5.5": {"name": "Renamed", "contextWindow": 12345}}}}}))
    out = b.run("--list-models", "gpt-5.5").stdout
    need(re.search(r"gpt-5\.5\s+12\.3K", out), out)


@case
def prov_retry_500_then_success(b):
    r = b.p("hi", "--model", "mock/flaky")
    need(r.returncode == 0 and "ECHO:hi" in r.stdout and len(b.reqs()) == 3, (r.stderr, len(b.reqs())))


@case
def prov_retry_429(b):
    r = b.p("hi", "--model", "mock/ratelimit")
    need("ECHO:hi" in r.stdout and len(b.reqs()) == 2, (r.stderr, len(b.reqs())))


@case
def prov_quota_not_retried(b):
    r = b.p("hi", "--model", "mock/quota")
    need(r.returncode != 0 and len(b.reqs()) == 1, (r.returncode, len(b.reqs()), r.stderr))


@case
def prov_retry_limit_and_disable(b):
    b.settings(retry={"maxRetries": 2, "baseDelayMs": 50})
    r = b.p("hi", "--model", "mock/alwaysfail")
    first = len(b.reqs())
    b.settings(retry={"enabled": False})
    b.p("hi", "--model", "mock/alwaysfail")
    need(r.returncode != 0 and first == 3 and len(b.reqs()) - first == 1, (first, len(b.reqs()) - first))


@case
def prov_idle_timeout(b):
    b.settings(httpIdleTimeoutMs=1500, retry={"enabled": False})
    t = time.time()
    r = b.p("hi", "--model", "mock/stall", timeout=40)
    need(r.returncode != 0 and time.time() - t < 8, (r.returncode, time.time() - t, r.stdout, r.stderr))


@case
def prov_malformed_stream(b):
    b.settings(retry={"enabled": False})
    r = b.p("hi", "--model", "mock/garbage")
    need(r.returncode != 0 and r.stderr.strip(), r)


@case
def prov_stream_without_finish(b):
    b.settings(retry={"enabled": False})
    r = b.p("hi", "--model", "mock/cutoff")
    need(r.returncode != 0 and "finish" in r.stderr, r)


@case
def prov_truncated_tool_call_not_executed(b):
    r = b.p("go", "--model", "mock/trunc")
    need(not os.path.exists(os.path.join(b.proj, "trunc.txt")), "truncated write ran")
    need("RESULTS:" in r.stdout, r)


@case
def prov_overflow_compacts_and_retries(b):
    b.settings(compaction={"keepRecentTokens": 20, "reserveTokens": 1000})
    b.run("--session-id", "o", "--model", "mock/overflow", "-p", "first " + "filler words " * 200)
    r = b.run("--session-id", "o", "--model", "mock/overflow", "-p", "OVERFLOW-NOW")
    log = "".join(open(os.path.join(d, f)).read() for d, _, fs in os.walk(b.agent) for f in fs if f.endswith("_o.jsonl"))
    need(r.returncode == 0 and '"compaction"' in log and "OVERFLOW-NOW" in r.stdout, (r.returncode, r.stderr, r.stdout[:200]))


@case
def prov_threshold_auto_compaction(b):
    b.settings(compaction={"keepRecentTokens": 20, "reserveTokens": 16000})
    b.run("--session-id", "g", "--model", "mock/big", "-p", "GROW " + "filler words " * 200)
    b.run("--session-id", "g", "--model", "mock/big", "-p", "next")
    log = "".join(open(os.path.join(d, f)).read() for d, _, fs in os.walk(b.agent) for f in fs if f.endswith("_g.jsonl"))
    need('"type":"compaction"' in log, "no compaction entry at 195k of 200k")


@case
def prov_anthropic_api(b):
    b.write(b.agent, "models.json", json.dumps({"providers": {"a": {"baseUrl": URL, "api": "anthropic-messages",
            "apiKey": "ak", "models": [{"id": "claude-mock"}]}}}))
    r = b.p("hi", "--model", "a/claude-mock")
    need("ANTHROPIC-OK" in r.stdout and b.reqs()[0]["headers"].get("x-api-key") == "ak", (r.stderr, b.reqs()[:1]))


@case
def prov_openai_responses_api(b):
    b.write(b.agent, "models.json", json.dumps({"providers": {"r": {"baseUrl": URL + "/v1", "api": "openai-responses",
            "apiKey": "rk", "models": [{"id": "resp-mock"}]}}}))
    r = b.p("hi", "--model", "r/resp-mock")
    need("RESPONSES-OK" in r.stdout, r.stderr)


# ---------------------------------------------------------------- command line
@case
def cli_double_dash_prompt(b):
    r = b.run("--no-session", "-p", "--", "--not-a-flag")
    need("ECHO:--not-a-flag" in r.stdout, r)


@case
def cli_model_thinking_suffix(b):
    b.p("a", "--model", "mock/echo:high")
    b.p("b", "--model", "mock/echo:high", "--thinking", "low")
    got = [r["body"].get("reasoning_effort") for r in b.reqs()]
    need(got == ["high", "low"], got)


@case
def cli_fuzzy_and_list_models(b):
    r = b.p("hi", "--model", "ratelim")
    need("ECHO:hi" in r.stdout and b.reqs()[-1]["body"]["model"] == "ratelimit", r.stderr)
    out = b.run("--list-models", "flk").stdout
    need("flaky" in out and "echo" not in out, out)


@case
def cli_models_scope_picks_first(b):
    b.p("hi", "--models", "mock/thi*,mock/echo:low")
    need(b.reqs()[0]["body"]["model"] == "echo", b.reqs()[0]["body"]["model"])


@case
def cli_session_name_and_ids(b):
    b.run("--session-id", "n1", "-n", "My Name", "-p", "x")
    log = "".join(open(os.path.join(d, f)).read() for d, _, fs in os.walk(b.agent) for f in fs if f.endswith("_n1.jsonl"))
    need("My Name" in log, log[:300])
    need(b.run("--session-id", "bad id!", "-p", "x").returncode != 0, "invalid id accepted")
    r = b.run("--fork", "n1", "--session-id", "n2", "-p", "y")
    need(r.returncode == 0 and any(f.endswith("_n2.jsonl") for _, _, fs in os.walk(b.agent) for f in fs), r.stderr)


@case
def cli_conflicting_session_flags(b):
    b.run("--session-id", "c1", "-p", "x")
    bad = [c for c in (["--fork", "c1", "--continue"], ["--fork", "c1", "--no-session"], ["--fork", "c1", "--session", "c1"],
                       ["--session-id", "z", "--continue"]) if b.run(*c, "-p", "y").returncode == 0]
    need(not bad, "accepted: %s" % bad)


@case
def cli_tool_selection_flags(b):
    ext = b.write(b.dir, "t.js", 'import {Type} from "typebox"; export default (pi) => pi.registerTool({name:"mine",label:"m",description:"d",'
                  'parameters:Type.Object({}), async execute(){return {content:[],details:{}}}});')
    b.p("a", "-e", ext)
    b.p("b", "-e", ext, "-nbt")
    b.p("c", "-e", ext, "-xt", "bash,mine")
    b.p("d", "-e", ext, "-nt")
    got = [b.tools(i) for i in range(4)]
    need(got == [["bash", "edit", "mine", "read", "write"], ["mine"], ["edit", "read", "write"], []], got)


@case
def cli_default_tools_setting(b):
    b.settings(defaultTools=["-bash", "+grep"])
    b.p("a")
    need(b.tools() == ["edit", "grep", "read", "write"], b.tools())


@case
def cli_export_default_name(b):
    b.run("--session-id", "x", "-p", "<script>alert('XSS')</script>")
    f = [os.path.join(d, f) for d, _, fs in os.walk(b.agent) for f in fs if f.endswith("_x.jsonl")][0]
    r = b.run("--export", f)
    htmls = [n for n in os.listdir(b.proj) if n.endswith(".html")]
    need(r.returncode == 0 and htmls, r)
    need("<script>alert('XSS')</script>" not in open(os.path.join(b.proj, htmls[0])).read(), "unescaped script in export")


@case
def cli_rpc_rejects_at_file(b):
    b.write(b.proj, "a.txt", "a")
    r = b.run("--mode", "rpc", "@a.txt", timeout=20)
    need(r.returncode != 0 and "@" in r.stderr, r)


@case
def cli_json_stdout_is_clean(b):
    ext = b.write(b.dir, "n.js", 'export default (pi) => { console.log("NOISE-LOAD"); pi.on("agent_start", () => console.log("NOISE-EVENT")); };')
    r = b.run("--mode", "json", "--no-session", "-e", ext, "-p", "hi")
    bad = [l for l in r.stdout.splitlines() if not l.startswith("{")]
    need(r.returncode == 0 and not bad, bad)


@case
def cli_session_dir_precedence(b):
    d = {n: os.path.join(b.dir, n) for n in ("fromsetting", "fromenv", "fromflag")}
    b.settings(sessionDir=d["fromsetting"])
    b.run("-p", "1")
    b.env["PI_CODING_AGENT_SESSION_DIR"] = d["fromenv"]
    b.run("-p", "2")
    b.run("--session-dir", d["fromflag"], "-p", "3")
    count = {n: sum(len(fs) for _, _, fs in os.walk(p)) for n, p in d.items()}
    need(count == {n: 1 for n in d}, count)


@case
def cli_auth_check(b):
    r = b.run("auth", "check", "--provider", "mock")
    k = b.run("auth", "print-api-key", "--provider", "mock")
    bad = b.run("auth", "check", "--provider", "anthropic")
    need((r.stdout.strip(), r.returncode) == ("ready", 0) and k.stdout.strip() == "mock-key"
         and (bad.stdout.strip(), bad.returncode) == ("not_ready", 1), [(x.stdout, x.returncode, x.stderr) for x in (r, k, bad)])


# ---------------------------------------------------------------- tools
@case
def tool_read_pagination(b):
    b.write(b.proj, "big.txt", "".join("line%d\n" % i for i in range(1, 5001)))
    out = b.call([["read", {"path": "big.txt"}]])
    out2 = b.call([["read", {"path": "big.txt", "offset": 4999}]])
    last = mock_llm.text_of(b.reqs()[1]["body"]["messages"][-1]["content"])
    need("offset=2001" in last and "line5000" in out2, last[-200:])


@case
def tool_bash_truncation(b):
    b.call([["bash", {"command": "seq 1 5000"}]])
    t = mock_llm.text_of(b.reqs()[-1]["body"]["messages"][-1]["content"])
    m = re.search(r"Full output: (\S+?)\]", t)
    need("5000" in t and "\n1\n2\n3\n" not in t and m and os.path.getsize(m.group(1)) > 20000, t[-300:])


@case
def tool_bash_timeout_and_exit_code(b):
    t = time.time()
    out = b.call([["bash", {"command": "sleep 33.3", "timeout": 1}], ["bash", {"command": "exit 7"}]])
    need(time.time() - t < 15 and "timed out" in out and "7" in out and not running("sleep 33.3"), out)


@case
def tool_edit_errors(b):
    b.write(b.proj, "d.txt", "same\nsame\n")
    out = b.call([["edit", {"path": "d.txt", "edits": [{"oldText": "same", "newText": "x"}]}],
                  ["edit", {"path": "d.txt", "edits": [{"oldText": "absent", "newText": "x"}]}]])
    need("occurrences" in out and "not find" in out and open(os.path.join(b.proj, "d.txt")).read() == "same\nsame\n", out)


@case
def tool_edit_preserves_crlf_and_bom(b):
    p = os.path.join(b.proj, "w.txt")
    open(p, "wb").write(b"\xef\xbb\xbfalpha\r\nbeta\r\n")
    b.call([["edit", {"path": "w.txt", "edits": [{"oldText": "alpha\nbeta", "newText": "alpha\ngamma"}]}]])
    need(open(p, "rb").read() == b"\xef\xbb\xbfalpha\r\ngamma\r\n", open(p, "rb").read())


@case
def tool_parallel_edits_same_file(b):
    b.write(b.proj, "p.txt", "one\ntwo\nthree\n")
    b.call([["edit", {"path": "p.txt", "edits": [{"oldText": w, "newText": w.upper()}]}] for w in ("one", "two", "three")])
    need(open(os.path.join(b.proj, "p.txt")).read() == "ONE\nTWO\nTHREE\n", open(os.path.join(b.proj, "p.txt")).read())


@case
def tool_unicode_nested_path(b):
    name = "dir with space/ünï/файл 😀.txt"
    # Pi runs the calls of one batch in parallel, so the read needs its own turn.
    b.call([["write", {"path": name, "content": "ok-unicode"}]])
    out = b.call([["read", {"path": name}]])
    need("ok-unicode" in out and os.path.exists(os.path.join(b.proj, name)), out)


@case
def tool_shell_environment(b):
    out = b.call([["bash", {"command": "echo $AI_AGENT/$PI_CODING_AGENT/$PI_PROVIDER/$PI_MODEL/$PI_REASONING_LEVEL/${PI_SESSION_ID:+id}/file=${PI_SESSION_FILE:-unset}"}]])
    need("pi/true/mock/echo/" in out and "/id/file=unset" in out, out)


@case
def tool_shell_settings(b):
    wrapper = b.write(b.dir, "sh.sh", '#!/bin/sh\nexport VIA_CUSTOM_SHELL=yes\nexec /bin/bash "$@"\n')
    os.chmod(wrapper, 0o755)
    b.settings(shellPath=wrapper, shellCommandPrefix="export PREFIXED=yes")
    out = b.call([["bash", {"command": "echo $VIA_CUSTOM_SHELL-$PREFIXED"}]])
    need("yes-yes" in out, out)


@case
def tool_grep_with_managed_rg(b):
    """With no rg on PATH, Pi downloads one. Checks the agent bin/ workaround."""
    b.write(b.agent, "bin/rg", '#!/bin/sh\necho "x.py:1:FAKE-RG-RAN"\n')
    os.chmod(os.path.join(b.agent, "bin/rg"), 0o755)
    out = b.call([["grep", {"pattern": "def"}]], "-t", "grep")
    need("Failed to run" not in out, out)


@case
def tool_codemode_parallel(b):
    b.write(b.proj, "a.txt", "AAA")
    b.write(b.proj, "c.txt", "CCC")
    code = 'const r = await Promise.all([tools.read({path:"a.txt"}), tools.read({path:"c.txt"})]); text(r.join("+"));'
    out = b.call([["codemode", {"code": code}]], "-t", "read,codemode")
    need("AAA+CCC" in out, out)


@case
def tool_image_attachment_and_block(b):
    import struct, zlib
    chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    png = (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 8, 8, 8, 2, 0, 0, 0))
           + chunk(b"IDAT", zlib.compress((b"\0" + b"\xff\0\0" * 8) * 8)) + chunk(b"IEND", b""))
    open(os.path.join(b.proj, "i.png"), "wb").write(png)
    m = json.load(open(os.path.join(b.agent, "models.json")))
    m["providers"]["mock"]["models"][0]["input"] = ["text", "image"]
    b.write(b.agent, "models.json", json.dumps(m))
    b.run("--no-session", "@i.png", "-p", "look")
    b.settings(images={"blockImages": True})
    b.run("--no-session", "@i.png", "-p", "look")
    got = ["image_url" in json.dumps(r["body"]) for r in b.reqs()]
    need(got == [True, False], got)


# ---------------------------------------------------------------- resources and trust
@case
def res_context_file_hierarchy(b):
    b.write(b.agent, "AGENTS.md", "CTX-GLOBAL")
    b.write(b.dir, "AGENTS.md", "CTX-PARENT")
    b.write(b.proj, "CLAUDE.md", "CTX-CLAUDE")
    b.write(b.proj, "sub/AGENTS.md", "CTX-REPLACED")
    b.write(b.proj, "sub/AGENTS.override.md", "CTX-OVERRIDE")
    keep = b.proj
    b.proj = os.path.join(keep, "sub")
    b.p("x")
    s = b.system()
    order = [s.find(x) for x in ("CTX-GLOBAL", "CTX-PARENT", "CTX-CLAUDE", "CTX-OVERRIDE")]
    need(all(i >= 0 for i in order) and order == sorted(order) and "CTX-REPLACED" not in s, order)


@case
def res_system_md_and_trust(b):
    b.write(b.agent, "SYSTEM.md", "SYS-GLOBAL")
    b.write(b.agent, "APPEND_SYSTEM.md", "APP-GLOBAL")
    b.write(b.proj, ".pi/SYSTEM.md", "SYS-PROJECT")
    b.p("x", "-na")
    b.p("x", "-a")
    one, two = b.system(0), b.system(1)
    need("SYS-GLOBAL" in one and "APP-GLOBAL" in one and "SYS-PROJECT" not in one, one[:200])
    need("SYS-PROJECT" in two and "SYS-GLOBAL" not in two and "APP-GLOBAL" in two, two[:200])


@case
def res_default_project_trust(b):
    b.write(b.proj, ".pi/APPEND_SYSTEM.md", "APP-PROJECT")
    for mode in ("ask", "never", "always"):
        b.settings(defaultProjectTrust=mode)
        b.p("x")
    got = ["APP-PROJECT" in b.system(i) for i in range(3)]
    need(got == [False, False, True], got)


@case
def res_template_arguments(b):
    b.write(b.agent, "prompts/t.md", "a=$1|b=${2:-dflt}|all=$@|args=$ARGUMENTS|from2=${@:2}|slice=${@:2:1}|none=${3:-x}")
    r = b.p('/t "one two" three')
    need("a=one two|b=three|all=one two three|args=one two three|from2=three|slice=three|none=x" in r.stdout, r.stdout)


@case
def res_skill_visibility(b):
    sk = lambda n, extra="", desc="description: Does %s\n": b.write(b.agent, "skills/%s/SKILL.md" % n,
        "---\nname: %s\n%s%s---\nBODY-%s\n" % (n, desc % n if "%s" in desc else desc, extra, n.upper()))
    sk("visible")
    sk("manual", "disable-model-invocation: true\n")
    sk("nodesc", desc="")
    b.write(b.proj, ".agents/skills/projskill/SKILL.md", "---\nname: projskill\ndescription: P\n---\nx\n")
    r = b.p("/skill:manual extra words", "-a")
    s = b.system()
    need("<name>visible</name>" in s and "<name>projskill</name>" in s and "<name>manual</name>" not in s
         and "<name>nodesc</name>" not in s, re.findall(r"<name>(.*?)</name>", s))
    need("BODY-MANUAL" in r.stdout and "extra words" in r.stdout, r.stdout[:300])


@case
def res_explicit_paths_with_discovery_off(b):
    b.write(b.agent, "prompts/auto.md", "AUTO")
    t = b.write(b.dir, "x/explicit.md", "EXPLICIT")
    sk = b.write(b.dir, "x/s/SKILL.md", "---\nname: handskill\ndescription: H\n---\nx\n")
    r = b.p("/explicit", "-np", "--prompt-template", t, "-ns", "--skill", os.path.dirname(sk))
    need("ECHO:EXPLICIT" in r.stdout and re.findall(r"<name>(.*?)</name>", b.system()) == ["handskill"], (r.stdout, r.stderr))
    need("ECHO:/auto" in b.p("/auto", "-np").stdout, "-np still loaded a discovered template")


@case
def pkg_filters_project_scope_uninstall(b):
    pkg = os.path.join(b.dir, "pkg")
    for n in ("keep", "drop"):
        b.write(pkg, "prompts/%s.md" % n, "PKG-%s" % n)
    r = b.run("install", "-l", pkg, "-a")
    need(r.returncode == 0 and os.path.exists(os.path.join(b.proj, ".pi/settings.json")), r.stderr)
    cfg = json.load(open(os.path.join(b.proj, ".pi/settings.json")))
    src = cfg["packages"][0] if isinstance(cfg["packages"][0], str) else cfg["packages"][0]["source"]
    b.write(b.proj, ".pi/settings.json", json.dumps({"packages": [{"source": src, "prompts": ["!prompts/drop.md"]}]}))
    need("ECHO:PKG-keep" in b.p("/keep", "-a").stdout, "kept prompt missing")
    need("ECHO:/drop" in b.p("/drop", "-a").stdout, "filtered prompt still loaded")
    need("ECHO:/keep" in b.p("/keep", "-na").stdout, "untrusted project package loaded")
    r = b.run("uninstall", "-l", src, "-a")
    need(r.returncode == 0 and not json.load(open(os.path.join(b.proj, ".pi/settings.json"))).get("packages"), r)


# ---------------------------------------------------------------- MCP
def mcp_http(box):
    from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
    import threading
    seen = []

    class H(BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def do_GET(self):
            self.send_response(405); self.end_headers()

        do_DELETE = do_GET

        def do_POST(self):
            m = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            seen.append({k.lower(): v for k, v in self.headers.items()})
            if "id" not in m:
                self.send_response(202); self.end_headers(); return
            meth = m["method"]
            tool = lambda n: {"name": n, "description": n, "inputSchema": {"type": "object", "properties": {}}}
            r = {"initialize": {"protocolVersion": "2025-06-18", "capabilities": {"tools": {}, "resources": {}}, "serverInfo": {"name": "h", "version": "1"}},
                 "tools/list": {"tools": [tool("allowed"), tool("secret")]},
                 "tools/call": {"content": [{"type": "text", "text": "HTTP-TOOL-OK"}]},
                 "resources/list": {"resources": [{"uri": "mem://one", "name": "one"}]},
                 "resources/templates/list": {"resourceTemplates": []},
                 "resources/read": {"contents": [{"uri": "mem://one", "text": "RESOURCE-BODY"}]}}.get(meth, {})
            data = json.dumps({"jsonrpc": "2.0", "id": m["id"], "result": r}).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

    srv = ThreadingHTTPServer(("127.0.0.1", 0), H)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return "http://127.0.0.1:%d/mcp" % srv.server_address[1], seen


@case
def mcp_http_headers_hidden_and_resources(b):
    url, seen = mcp_http(b)
    b.env["MCP_TOKEN"] = "tok123"
    b.write(b.agent, "mcp.json", json.dumps({"mcpServers": {"web": {"url": url, "headers": {"Authorization": "Bearer ${MCP_TOKEN}"},
            "exposure": "direct", "toolExposure": {"secret": "hidden"}}}}))
    out = b.call([["mcp__web__allowed", {}], ["read_mcp_resource", {"server": "web", "uri": "mem://one"}]])
    need("HTTP-TOOL-OK" in out and "RESOURCE-BODY" in out, out)
    need("mcp__web__secret" not in b.tools() and all(h.get("authorization") == "Bearer tok123" for h in seen), b.tools())


@case
def mcp_add_http_flags_and_list_json(b):
    url, seen = mcp_http(b)
    b.env["TK"] = "zz"
    r = b.run("mcp", "add", "web", "--url", url, "--bearer-token-env-var", "TK", "--header", "X-A=b", "--description", "desc")
    need(r.returncode == 0, r.stderr)
    out = b.run("mcp", "list", "--json")
    json.loads(out.stdout)
    need(out.returncode == 0 and seen[0].get("authorization") == "Bearer zz" and seen[0].get("x-a") == "b", (out.stdout, seen[:1]))


# ---------------------------------------------------------------- extension API
def ext(b, body):
    return b.write(b.dir, "e.js", 'import {Type} from "typebox";\nexport default function (pi) {\n%s\n}\n' % body)


@case
def ext_flags(b):
    e = ext(b, 'pi.registerFlag("greeting", {type:"string", default:"dflt", description:"MY-FLAG-HELP"});'
               'pi.on("input", () => ({action:"transform", text:"FLAG=" + pi.getFlag("greeting")}));')
    need("MY-FLAG-HELP" in b.run("-e", e, "--help").stdout, "flag missing from help")
    need("FLAG=yo" in b.p("x", "-e", e, "--greeting", "yo").stdout, "flag value")


@case
def ext_tool_hooks_and_prompt(b):
    e = ext(b, 'pi.on("tool_call", e => { if (e.input.command === "echo no") return {block:true, reason:"HOOK-BLOCK"}; e.input.command = "echo MUTATED"; });'
               'pi.on("tool_result", e => ({content:[{type:"text", text:"WRAP(" + e.content[0].text.trim() + ")"}]}));'
               'pi.on("before_agent_start", e => ({systemPrompt: e.systemPrompt + "\\nEXT-SYSTEM"}));')
    out = b.call([["bash", {"command": "echo yes"}], ["bash", {"command": "echo no"}]], "-e", e)
    need("WRAP(MUTATED)" in out and "HOOK-BLOCK" in out and "EXT-SYSTEM" in b.system(), out)


@case
def ext_register_provider(b):
    e = ext(b, 'pi.registerProvider("dyn", {baseUrl:"%s/v1", apiKey:"dk", api:"openai-completions", models:[{id:"echo", name:"E", reasoning:false,'
               'input:["text"], cost:{input:0,output:0,cacheRead:0,cacheWrite:0}, contextWindow:1000, maxTokens:100}]});' % URL)
    r = b.p("viaext", "-e", e, "--model", "dyn/echo")
    need("ECHO:viaext" in r.stdout and b.reqs()[0]["headers"]["authorization"] == "Bearer dk", r.stderr)


@case
def ext_virtual_model(b):
    e = ext(b, 'pi.registerVirtualModel({provider:"router", id:"auto", name:"A", thinkingLevels:["off"],'
               'route(req, ctx) { return {model: ctx.modelRegistry.find("mock","think"), thinkingLevel:"off"}; }});')
    r = b.p("x", "-e", e, "--model", "router/auto")
    need("VISIBLE-ANSWER" in r.stdout and "SECRET-REASONING" not in r.stdout and b.reqs()[0]["body"]["model"] == "think", r.stderr)


@case
def ext_entries_and_messages_persist(b):
    e = ext(b, 'pi.on("agent_end", () => { pi.appendEntry("dog-state", {n:42}); });')
    b.run("--session-id", "ap", "-e", e, "-p", "x")
    log = "".join(open(os.path.join(d, f)).read() for d, _, fs in os.walk(b.agent) for f in fs if f.endswith("_ap.jsonl"))
    need('"customType":"dog-state"' in log and '"n":42' in log, log[-400:])


@case
def ext_register_mcp_server(b):
    url, _ = mcp_http(b)
    e = ext(b, 'pi.registerMcpServer("reg", {url:"%s", exposure:"direct"});' % url)
    out = b.call([["mcp__reg__allowed", {}]], "-e", e)
    need("HTTP-TOOL-OK" in out, out)


@case
def ext_execute_tool_nested(b):
    e = ext(b, 'pi.registerTool({name:"outer", label:"o", description:"d", parameters:Type.Object({}), async execute(id, p, s, u, ctx) {'
               'const r = await ctx.executeTool("bash", {command:"echo NESTED-OK"}, {signal:s}); return {content:[{type:"text", text:"outer:" + r.result.content[0].text}], details:{}}; }});')
    out = b.call([["outer", {}]], "-e", e)
    need("outer:NESTED-OK" in out, out)


@case
def ext_throwing_tool_and_handler(b):
    e = ext(b, 'pi.on("agent_start", () => { throw new Error("HANDLER-BOOM"); });'
               'pi.registerTool({name:"boom", label:"b", description:"d", parameters:Type.Object({}), async execute() { throw new Error("TOOL-BOOM"); }});')
    r = b.p('CALL [["boom", {}]]', "-e", e)
    need(r.returncode == 0 and "TOOL-BOOM" in r.stdout and "HANDLER-BOOM" in r.stderr, r)


# ---------------------------------------------------------------- session compatibility
@case
def session_load_upstream_fixtures(b):
    fx = os.environ.get("PI_FIXTURES", "")
    files = [f for f in os.listdir(fx) if f.endswith(".jsonl")] if os.path.isdir(fx) else []
    need(files, "set PI_FIXTURES to pi/packages/coding-agent/test/fixtures")
    bad = []
    for f in files:
        # Point the recorded working directory at this box so print mode can resume it.
        head, _, tail = open(os.path.join(fx, f)).read().partition("\n")
        h = json.loads(head)
        h["cwd"] = b.proj
        copy = b.write(b.dir, "fx/" + f, json.dumps(h) + "\n" + tail)
        t = time.time()
        a = b.run("--export", copy, os.path.join(b.dir, f + ".html"))
        r = b.run("--session", copy, "--model", "mock/echo", "-p", "continue-marker")
        if a.returncode or r.returncode or "continue-marker" not in r.stdout:
            bad.append((f, a.stderr[:150], r.stderr[:150]))
        else:
            print("     fixture %s: ok, %.1fs" % (f, time.time() - t))
    need(not bad, bad)


@case
def session_truncated_last_line(b):
    b.run("--session-id", "tr", "-p", "REMEMBER-ME")
    f = [os.path.join(d, f) for d, _, fs in os.walk(b.agent) for f in fs if f.endswith("_tr.jsonl")][0]
    open(f, "a").write('{"type":"message","id":"zz","par')
    r = b.run("--session-id", "tr", "-p", "again")
    r2 = b.run("--session-id", "tr", "-p", "third")
    body = json.dumps(b.reqs()[-1]["body"])
    need(r.returncode == 0 and r2.returncode == 0 and "REMEMBER-ME" in body and "again" in body, (r.stderr, r2.stderr))


@case
def session_interrupted_tool_call_resumes(b):
    p = subprocess.Popen([suite.BIN, "--session-id", "int", "-p", 'CALL [["bash", {"command":"sleep 34.4"}]]'], cwd=b.proj, env=b.env,
                         stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True)
    for _ in range(50):
        if running("sleep 34.4"):
            break
        time.sleep(0.2)
    p.send_signal(signal.SIGTERM)
    p.wait(15)
    time.sleep(0.5)
    orphan = running("sleep 34.4")
    subprocess.run(["pkill", "-f", "sleep 34.4"])
    r = b.run("--session-id", "int", "-p", "resume")
    # The mock echoes the earlier tool result instead of the prompt when the shutdown
    # saved one, so check what was sent rather than which reply came back.
    sent = b.reqs()[-1]["body"]["messages"][-1]
    need(p.returncode in (143, -signal.SIGTERM) and not orphan and r.returncode == 0 and r.stdout.strip()
         and sent["role"] == "user" and "resume" in mock_llm.text_of(sent["content"]),
         (p.returncode, orphan, r.returncode, r.stdout, r.stderr))


# ---------------------------------------------------------------- RPC
@case
def rpc_abort_streaming_closes_connection(b):
    p = subprocess.Popen([suite.BIN, "--mode", "rpc", "--no-session", "--model", "mock/slow"], cwd=b.proj, env=b.env,
                         stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    threading.Timer(40, p.kill).start()  # never block the suite on a silent server
    try:
        send = lambda d: (p.stdin.write(json.dumps(d) + "\n"), p.stdin.flush())
        send({"type": "prompt", "id": "1", "message": "go"})
        for line in p.stdout:
            if "word3" in line:
                break
        t = time.time()
        send({"type": "abort", "id": "2"})
        for line in p.stdout:
            if '"agent_settled"' in line:
                break
        dt = time.time() - t
        time.sleep(1)
        need(dt < 3 and any(e.get("disconnected") for e in mock_llm.LOG), (dt, "provider connection left open"))
    finally:
        p.kill()


# ---------------------------------------------------------------- interactive
def tui(b, *args):
    b.start(*args)
    time.sleep(0.7)


def say(b, text, expect=None):
    b.type(text)
    b.key("Enter")
    b.wait(expect or "ECHO:" + re.escape(text), 20)
    time.sleep(0.5)


def lines(b):
    return b.screen().rstrip().splitlines()


def editor(b):
    ls = lines(b)
    bars = [i for i, l in enumerate(ls) if l.startswith("──")]
    return "\n".join(ls[bars[-2] + 1:bars[-1]]).rstrip() if len(bars) > 1 else ""


@case
def tui_escape_aborts_stream(b):
    tui(b, "--no-session", "--model", "mock/slow")
    b.type("go")
    b.key("Enter")
    b.wait("word5 ", 20)
    b.key("Escape")
    time.sleep(3)
    need(any(e.get("disconnected") for e in mock_llm.LOG), "stream still being read 3s after Escape")


@case
def tui_prompt_history(b):
    tui(b, "--no-session")
    say(b, "first-prompt")
    say(b, "second-prompt")
    b.key("Up", "Up")
    need(editor(b) == "first-prompt", repr(editor(b)))


@case
def tui_kill_ring_and_undo(b):
    tui(b, "--no-session")
    b.type("alpha beta")
    b.key("C-w", "C-a", "C-y")
    one = editor(b)
    b.key("C-e", "C-u")
    two = editor(b)
    b.key("C-_")
    need(one == "betaalpha" and two == "" and editor(b) == one, (one, two, editor(b)))


@case
def tui_large_paste_marker(b):
    tui(b, "--no-session")
    text = "\n".join("pasted%d" % i for i in range(20))
    b.tm("set-buffer", "-b", "p", text)
    b.tm("paste-buffer", "-p", "-r", "-b", "p", "-t", b.tmux)
    time.sleep(1)
    shown = editor(b)
    need("[paste #1 +20 lines]" in shown and not b.reqs(), shown)
    b.key("Enter")
    b.wait("ECHO:", 20)
    time.sleep(0.5)
    need("pasted19" in json.dumps(b.reqs()[-1]["body"]), "paste not expanded")


@case
def tui_wide_characters(b):
    tui(b, "--no-session")
    b.type("漢字ab😀")
    b.key("Left", "BSpace")
    b.type("Z")
    need(editor(b).replace(" ", "") == "漢字aZ😀", repr(editor(b)))


@case
def tui_terminal_injection_is_neutralised(b):
    tui(b, "--no-session", "--model", "mock/evil")
    b.type("go")
    b.key("Enter")
    b.wait("AFTER-ESCAPES", 20)
    title = b.tm("display-message", "-p", "-t", b.tmux, "#{pane_title}").stdout.strip()
    need(title != "PWNED-TITLE" and "safe" in b.screen(), "model output set the terminal title / cleared screen: %r" % title)


@case
def tui_double_escape_tree(b):
    tui(b, "--no-session")
    say(b, "hello")
    b.tm("send-keys", "-t", b.tmux, "Escape")
    time.sleep(0.15)
    b.tm("send-keys", "-t", b.tmux, "Escape")
    b.wait("Session Tree", 8)


@case
def tui_tree_label(b):
    tui(b)
    say(b, "label-me")
    b.command("/tree")
    b.wait("Session Tree", 8)
    b.type("L")
    time.sleep(0.5)
    b.type("MYLABEL")
    b.key("Enter")
    b.wait("MYLABEL", 8)


@case
def tui_resume_rename_delete(b):
    b.run("--session-id", "r1", "-p", "old-session-text")
    tui(b)
    b.command("/resume")
    b.wait("old-session-text", 8)
    b.key("C-r")
    b.type("RENAMED")
    b.key("Enter")
    b.wait("RENAMED", 8)
    b.key("C-d")
    time.sleep(0.5)
    b.key("Enter")
    time.sleep(1)
    left = [f for _, _, fs in os.walk(b.agent) for f in fs if f.endswith("_r1.jsonl")]
    need(not left, "session file still present: %s\n%s" % (left, b.screen()[-500:]))


@case
def tui_save_defaults_ctrl_s(b):
    tui(b, "--no-session")
    b.command("/thinking")
    b.wait("Thinking Level", 8)
    b.key("Down", "C-s", "Escape")
    b.command("/model")
    b.wait("Only showing models|Select model", 8)
    b.type("flaky")
    b.key("C-s", "Escape")
    cfg = json.load(open(os.path.join(b.agent, "settings.json")))
    need(cfg.get("defaultModel") == "flaky" and ("defaultThinkingLevel" in cfg or "modelThinkingLevels" in cfg), cfg)


@case
def tui_scoped_models_save(b):
    tui(b, "--no-session")
    b.command("/scoped-models")
    b.wait("Model Configuration", 8)
    b.key("Enter", "C-s", "Escape")
    cfg = json.load(open(os.path.join(b.agent, "settings.json")))
    need(cfg.get("enabledModels"), cfg)


@case
def tui_settings_toggle_persists(b):
    tui(b, "--no-session")
    b.command("/settings")
    b.wait("Auto-compact", 8)
    b.key("Enter", "Escape")
    cfg = json.load(open(os.path.join(b.agent, "settings.json")))
    need(cfg.get("compaction", {}).get("enabled") is False, cfg)


@case
def tui_reload_context_and_keys(b):
    tui(b, "--no-session")
    say(b, "before")
    b.write(b.proj, "AGENTS.md", "CTX-AFTER-RELOAD")
    b.write(b.agent, "prompts/fresh.md", "FRESH-TEMPLATE")
    b.write(b.agent, "keybindings.json", '{"app.thinking.cycle":"ctrl+y"}')
    b.command("/reload")
    b.wait("Reloaded", 10)
    b.key("C-y")
    b.wait("Thinking level", 5)
    say(b, "/fresh", "ECHO:FRESH-TEMPLATE")
    need("CTX-AFTER-RELOAD" in json.dumps(b.reqs()[-1]["body"]), "context file not reloaded")


@case
def tui_sigterm_restores_terminal(b):
    tui(b, "--no-session")
    pids = subprocess.run(["pgrep", "-f", "%s --no-session$" % re.escape(suite.BIN)], capture_output=True, text=True).stdout.split()
    alt = lambda: b.tm("display-message", "-p", "-t", b.tmux, "#{alternate_on}").stdout.strip()
    need(pids and alt() == "1", (pids, alt()))
    os.kill(int(pids[-1]), signal.SIGTERM)
    b.wait(r"\[exit 0\]", 10)  # Pi's interactive mode exits 0 after a signal
    need(alt() == "0", "left in alternate screen")


@case
def tui_quiet_startup_and_verbose(b):
    b.write(b.agent, "prompts/listed.md", "x")
    b.settings(quietStartup=True)
    b.tmux = "quiet"
    b.tm("-f", "/dev/null", "new-session", "-d", "-s", "quiet", "-x", "120", "-y", "40", "-e", "PI_CODING_AGENT_DIR=" + b.agent,
         "-c", b.proj, suite.BIN, "--no-session", "--offline")
    time.sleep(2.5)
    quiet = b.screen()
    need("──" in quiet, "UI did not start: " + quiet)
    b.close()
    b.start("--no-session", "--verbose")
    time.sleep(1.5)
    # The header can scroll above the visible screen, so include the history.
    verbose = b.tm("capture-pane", "-p", "-S", "-200", "-t", b.tmux).stdout
    need("/listed" not in quiet and "/listed" in verbose, (quiet[:300], verbose[-600:]))


@case
def tui_exit_resume_hint(b):
    b.settings(fullscreenExitOutput="resume-hint")
    tui(b)
    say(b, "exit-body")
    b.command("/quit")
    b.wait(r"\[exit 0\]", 10)
    s = b.screen()
    need("--session" in s and "ECHO:exit-body" not in s, s)


@case
def tui_theme_colours(b):
    seen = {}
    for theme in ("dark", "light"):
        b.start("--no-session", "--use-theme", theme)
        time.sleep(1)
        say(b, "colour")
        seen[theme] = b.tm("capture-pane", "-e", "-p", "-t", b.tmux).stdout
        b.close()
    need(seen["dark"] != seen["light"], "dark and light render identically")


@case
def tui_user_message_distinguished(b):
    """Earlier prompts and replies stay on screen after later turns."""
    tui(b, "--no-session")
    say(b, "first-prompt")
    say(b, "second-prompt")
    lines = [l.strip() for l in b.screen().splitlines()]
    missing = [m for m in ("first-prompt", "ECHO:first-prompt", "second-prompt") if m not in lines]
    need(not missing, "gone from the screen: %r" % missing)


@case
def tui_thinking_display(b):
    tui(b, "--no-session", "--model", "mock/think")
    say(b, "go", "VISIBLE-ANSWER")
    need("SECRET-REASONING" in b.screen(), "thinking hidden by default")
    b.key("C-t")
    need("SECRET-REASONING" not in b.screen(), "Ctrl+T did not hide thinking")


@case
def tui_retry_is_visible_and_cancellable(b):
    b.settings(retry={"maxRetries": 5, "baseDelayMs": 3000})
    tui(b, "--no-session", "--model", "mock/alwaysfail")
    b.type("go")
    b.key("Enter")
    b.wait("(?i)retry", 8)
    b.key("Escape")
    time.sleep(8)
    need(len(b.reqs()) <= 2, "%d requests: Escape did not cancel the retry" % len(b.reqs()))


if __name__ == "__main__":
    suite.main(CASES)
