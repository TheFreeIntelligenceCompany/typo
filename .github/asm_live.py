#!/usr/bin/env python3
"""Live check of the assembly build against OpenRouter: python3 asm_live.py TYPO

One cheap model through three wire formats. Needs OPENROUTER_API_KEY. Prints one line
per check and exits 1 if any failed. The key is never printed."""
import glob, json, os, subprocess, sys, tempfile, threading, time

TYPO = os.path.abspath(sys.argv[1])
KEY = os.environ.get("OPENROUTER_API_KEY", "").strip()
if not KEY:
    sys.exit("OPENROUTER_API_KEY is empty")
MODEL = "anthropic/claude-haiku-5.5"
APIS = ["openai-completions", "anthropic-messages", "openai-responses"]
failed = 0


def clean(text):
    return text.replace(KEY, "[KEY]")


class Box:
    def __init__(self):
        self.dir = tempfile.TemporaryDirectory()
        self.home, self.work = f"{self.dir.name}/home", f"{self.dir.name}/work"
        os.makedirs(f"{self.home}/.typo/agent")
        os.mkdir(self.work)
        providers = {f"live-{api}": {
            "baseUrl": "https://openrouter.ai/api/v1", "api": api, "apiKey": "$OPENROUTER_API_KEY",
            "models": [{"id": MODEL, "contextWindow": 200000, "maxTokens": 1024}]} for api in APIS}
        with open(f"{self.home}/.typo/agent/models.json", "w") as file:
            json.dump({"providers": providers}, file)
        self.argv_leak = False

    def run(self, *args, stdin=None, until=None):
        env = {"HOME": self.home, "PATH": os.environ["PATH"], "LANG": "C.UTF-8", "OPENROUTER_API_KEY": KEY}
        p = subprocess.Popen([TYPO, *args], cwd=self.work, env=env, text=True, stdin=subprocess.PIPE,
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        stop = threading.Event()

        def watch():
            while not stop.is_set():
                for path in glob.glob("/proc/[0-9]*/cmdline"):
                    try:
                        with open(path, "rb") as file:
                            self.argv_leak |= KEY.encode() in file.read()
                    except OSError:
                        pass
                time.sleep(0.02)
        thread = threading.Thread(target=watch)
        thread.start()
        try:
            if until is None:
                out, err = p.communicate(stdin or "", timeout=120)
            else:
                timer = threading.Timer(120, p.kill)
                timer.start()
                p.stdin.write(stdin)
                p.stdin.flush()
                out = ""
                for line in p.stdout:
                    out += line
                    if json.loads(line).get("type") == until:
                        break
                rest, err = p.communicate(timeout=30)
                out += rest
                timer.cancel()
        except subprocess.TimeoutExpired:
            p.kill()
            out, err = p.communicate()
            err += "\n[timed out]"
        finally:
            stop.set()
            thread.join()
        return p.returncode, clean(out), clean(err)

    def key_on_disk(self):
        found = subprocess.run(["grep", "-rlF", "-f", "-", self.dir.name], input=KEY, text=True, capture_output=True)
        return found.stdout.split()


def check(name, function):
    global failed
    started = time.monotonic()
    box = Box()
    try:
        detail = function(box)
        assert not box.argv_leak, "the key was visible in a process argument list"
        assert not box.key_on_disk(), f"the key was written to {box.key_on_disk()}"
        print(f"ok      {name}  {time.monotonic() - started:.1f}s  {clean(detail or '')}", flush=True)
    except Exception as error:
        failed += 1
        print(f"FAILED  {name}\n    {clean(repr(error))[:3000]}", flush=True)


def flags(api):
    return ["--provider", f"live-{api}", "--model", MODEL]


def reply(events):
    """Text of the last assistant message, which must have ended normally."""
    ended = [e["message"] for e in events if e.get("type") == "message_end" and e["message"].get("role") == "assistant"]
    assert ended and ended[-1].get("stopReason") not in ("error", "aborted"), ended[-1:]
    return "".join(b.get("text", "") for b in ended[-1]["content"] if b.get("type") == "text")


def answer(api):
    def go(box):
        code, out, err = box.run(*flags(api), "--no-session", "-p", "Reply with exactly the word: pineapple")
        assert code == 0 and "pineapple" in out.lower(), (code, out, err)
        return repr(out.strip()[:60])
    return go


def tools(api):
    def go(box):
        with open(f"{box.work}/secret.txt", "w") as file:
            file.write("the number is 48213\n")
        code, out, err = box.run(
            *flags(api), "--no-session", "--mode", "json",
            "Use the read tool on secret.txt. It contains a number. Then use the bash tool to write only that "
            "number to copy.txt with echo. Then reply with only the number.")
        events = [json.loads(line) for line in out.splitlines()]
        used = [e.get("toolName") for e in events if e.get("type") == "tool_execution_start"]
        copied = os.path.exists(f"{box.work}/copy.txt") and open(f"{box.work}/copy.txt").read().strip()
        assert code == 0 and "read" in used and "bash" in used and copied == "48213" and "48213" in reply(events), (
            code, used, copied, reply(events), out[-1500:], err)
        return f"tools {used}"
    return go


def resume(box):
    first = box.run(*flags(APIS[0]), "-p", "Remember this word: marigold. Reply with OK.")
    second = box.run(*flags(APIS[0]), "-c", "-p", "Which word did I ask you to remember? Reply with only the word.")
    assert first[0] == 0 and second[0] == 0 and "marigold" in second[1].lower(), (first, second)
    return repr(second[1].strip()[:60])


def rpc(box):
    prompt = json.dumps({"id": "1", "type": "prompt", "message": "Reply with exactly the word: pineapple"}) + "\n"
    code, out, err = box.run(*flags(APIS[0]), "--no-session", "--mode", "rpc", stdin=prompt, until="agent_settled")
    events = [json.loads(line) for line in out.splitlines()]
    updates = sum(e.get("type") == "message_update" for e in events)
    settled = any(e.get("type") == "agent_settled" for e in events)
    assert settled and updates and "pineapple" in reply(events).lower(), (code, reply(events), out[-1500:], err)
    return f"{updates} streamed updates"


def bad_model(box):
    code, out, err = box.run("--provider", "live-openai-completions", "--model", "no/such-model", "--no-session", "-p", "hi")
    assert code == 1 and err.strip(), (code, out, err)
    return repr(err.strip()[:100])


for api in APIS:
    check(f"answer {api}", answer(api))
    check(f"tools {api}", tools(api))
check("resume a saved session", resume)
check("rpc streaming", rpc)
check("unknown model is an error", bad_model)
sys.exit(1 if failed else 0)
