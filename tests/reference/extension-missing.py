#!/usr/bin/env python3
"""Extension paths that cannot be loaded, compared with official Pi.

    extension-missing.py PI RUST [scenario ...]

Each scenario starts in print, JSON, RPC and interactive mode against a loopback
provider that asks for a `bash` call. A path given with `-e` that does not exist
must stop startup before any provider request; a missing path listed in settings
is skipped silently. Records the exit status, extension errors, provider
requests and whether the tool ran. Interactive mode needs tmux.
"""
import json
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

REQUESTS = []


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        REQUESTS.append(body)
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Connection", "close")
        self.end_headers()
        if body["messages"][-1]["role"] == "tool":
            delta, reason = {"content": "TURN-DONE"}, "stop"
        else:
            delta = {"tool_calls": [{"index": 0, "id": "c1", "type": "function", "function": {
                "name": "bash", "arguments": json.dumps({"command": "touch TOOL-RAN"})}}]}
            reason = "tool_calls"
        for value in ({"choices": [{"index": 0, "delta": delta, "finish_reason": None}]},
                      {"choices": [{"index": 0, "delta": {}, "finish_reason": reason}]}):
            self.wfile.write(f"data: {json.dumps(value)}\n\n".encode())
        self.wfile.write(b"data: [DONE]\n\n")


GATE = 'export default function (pi) { pi.on("tool_call", () => ({ block: true, reason: "GATED" })); }\n'

# name -> (arguments, project files, global settings, project settings)
SCENARIOS = {
    "relative": (["-e", "./gone.js"], {}, None, None),
    "absolute": (["-e", "/nonexistent/gone.js"], {}, None, None),
    "tilde": (["-e", "~/gone.js"], {}, None, None),
    "file_url": (["-e", "file:///nonexistent/gone.js"], {}, None, None),
    "beside_real": (["-e", "gate.js", "-e", "typo.js"], {"gate.js": GATE}, None, None),
    "two_missing": (["-e", "one.js", "-e", "two.js"], {}, None, None),
    "discovery_off": (["-ne", "-e", "gone.js"], {}, None, None),
    "empty_directory": (["-e", "empty"], {"empty/readme.txt": "x"}, None, None),
    "dangling_link": (["-e", "dangling.js"], {}, None, None),
    "settings_global": ([], {}, {"extensions": ["./gone.js"]}, None),
    "settings_project": ([], {}, None, {"extensions": ["./gone.js"]}),
    "settings_beside_real": ([], {".pi/real.js": GATE}, None, {"extensions": ["./gone.js", "./real.js"]}),
    "present": (["-e", "gate.js"], {"gate.js": GATE}, None, None),
    "present_parent_path": (["-e", "sub/../gate.js"], {"gate.js": GATE, "sub/x": ""}, None, None),
    "directory_of_scripts": (["-e", "many"], {"many/gate.js": GATE}, None, None),
    "package_without_extensions": (["-e", "pkg"], {
        "pkg/package.json": '{"name":"p","pi":{"prompts":["./prompts"]}}',
        "pkg/prompts/one.md": "template"}, None, None),
    "directory_with_index": (["-e", "pkg"], {"pkg/index.js": GATE}, None, None),
    "directory_with_extensions_folder": (["-e", "pkg"], {"pkg/extensions/gate.js": GATE}, None, None),
    "skills_only_directory": (["-e", "pkg"], {
        "pkg/skills/s/SKILL.md": "---\nname: s\ndescription: d\n---\nbody\n"}, None, None),
}


def setup(root, scenario, url):
    arguments, files, user, project_settings = SCENARIOS[scenario]
    project, agent = root / "project", root / "agent"
    project.mkdir(parents=True)
    agent.mkdir()
    for name, content in files.items():
        path = project / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content)
    if scenario == "dangling_link":
        (project / "dangling.js").symlink_to("nowhere.js")
    (agent / "models.json").write_text(json.dumps({"providers": {"fixture": {
        "baseUrl": url, "api": "openai-completions", "apiKey": "fixture", "models": [{"id": "local"}]}}}))
    settings = dict({"defaultProvider": "fixture", "defaultModel": "local", "quietStartup": True}, **(user or {}))
    (agent / "settings.json").write_text(json.dumps(settings))
    if project_settings is not None:
        (project / ".pi").mkdir(exist_ok=True)
        (project / ".pi/settings.json").write_text(json.dumps(project_settings))
    env = {"PATH": os.environ["PATH"], "HOME": str(root), "TERM": "xterm-256color",
           "PI_CODING_AGENT_DIR": str(agent), "PI_OFFLINE": "1", "LANG": "en_US.UTF-8"}
    return project, env, ["--offline", "--approve", "--no-session", *arguments]


def clean(text, root):
    for prefix in (str(root.resolve()), str(root)):
        text = text.replace(prefix, "<ROOT>")
    return text.replace("pi-port", "pi")


def errors(text):
    """Lines about extension loading, without parser-specific detail."""
    found = []
    for line in text.splitlines():
        line = line.strip()
        if re.search(r"(?i)extension", line) and re.search(r"(?i)error|fail|not found|exist|hint", line):
            # Module resolution wording belongs to the JavaScript runtime.
            found.append(re.sub(r"(Failed to load extension: ).*", r"\1<detail>", line))
    return found


def headless(binary, root, scenario, url, mode):
    project, env, arguments = setup(root, scenario, url)
    REQUESTS.clear()
    command = [binary, *arguments]
    if mode == "rpc":
        command += ["--mode", "rpc"]
        stdin = json.dumps({"id": "p", "type": "prompt", "message": "go"}) + "\n"
    else:
        command += (["--mode", "json"] if mode == "json" else []) + ["-p", "go"]
        stdin = ""
    if mode == "rpc":
        process = subprocess.Popen(command, cwd=project, env=env, stdin=subprocess.PIPE,
                                   stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        try:
            process.stdin.write(stdin)
            process.stdin.flush()
        except BrokenPipeError:
            pass
        end = time.monotonic() + 8
        while time.monotonic() < end and process.poll() is None and len(REQUESTS) < 2:
            time.sleep(0.1)
        time.sleep(0.5)
        try:
            _, err = process.communicate(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill()
            _, err = process.communicate()
        status = process.returncode
    else:
        done = subprocess.run(command, cwd=project, env=env, input=stdin, capture_output=True,
                              text=True, timeout=60)
        status, err = done.returncode, done.stderr
    return {"exit": status, "errors": errors(clean(err, root)), "requests": len(REQUESTS),
            "tool_ran": (project / "TOOL-RAN").exists()}


def interactive(binary, root, scenario, url):
    project, env, arguments = setup(root, scenario, url)
    REQUESTS.clear()
    command = "env -i " + " ".join(shlex.quote(f"{k}={v}") for k, v in env.items())
    command += " " + shlex.join([binary, *arguments]) + '; echo "[exit $?]"; sleep 60'
    tmux = ["tmux", "-L", f"extmissing-{os.getpid()}-{time.monotonic_ns()}", "-f", "/dev/null"]

    def screen():
        return subprocess.run([*tmux, "capture-pane", "-p", "-J", "-S", "-100", "-t", "p"],
                              capture_output=True, text=True).stdout

    subprocess.run([*tmux, "new-session", "-d", "-s", "p", "-x", "250", "-y", "40", "-c", str(project),
                    command], check=True)
    try:
        end = time.monotonic() + 30
        while "[exit " not in screen() and "(auto)" not in screen():
            assert time.monotonic() < end, screen()
            time.sleep(0.1)
        time.sleep(1.0)
        if "[exit " not in screen():
            subprocess.run([*tmux, "send-keys", "-t", "p", "-l", "go"], check=True)
            time.sleep(0.3)
            subprocess.run([*tmux, "send-keys", "-t", "p", "Enter"], check=True)
            end = time.monotonic() + 15
            while "TURN-DONE" not in screen() and time.monotonic() < end:
                time.sleep(0.1)
        text = screen()
        status = re.search(r"\[exit (\d+)\]", text)
        return {"exit": status and int(status.group(1)), "errors": errors(clean(text, root)),
                "requests": len(REQUESTS), "tool_ran": (project / "TOOL-RAN").exists()}
    finally:
        subprocess.run([*tmux, "kill-server"], capture_output=True)


def reload_after_delete(binary, root, url):
    """A `-e` extension deleted while running: `/reload` reports it and carries on."""
    results = {}
    for mode, extra in (("fullscreen", []), ("regular", ["--tui-mode", "regular"])):
        project, env, arguments = setup(root / mode, "present", url)
        REQUESTS.clear()
        command = "env -i " + " ".join(shlex.quote(f"{k}={v}") for k, v in env.items())
        command += " " + shlex.join([binary, *arguments, *extra]) + '; echo "[exit $?]"; sleep 60'
        tmux = ["tmux", "-L", f"extreload-{os.getpid()}-{time.monotonic_ns()}", "-f", "/dev/null"]

        def screen():
            return subprocess.run([*tmux, "capture-pane", "-p", "-J", "-S", "-100", "-t", "p"],
                                  capture_output=True, text=True).stdout

        def wait(text, timeout=20):
            end = time.monotonic() + timeout
            while text not in screen() and time.monotonic() < end:
                time.sleep(0.1)
            time.sleep(0.6)

        def keys(*values):
            subprocess.run([*tmux, "send-keys", "-t", "p", *values], check=True)
            time.sleep(0.4)

        subprocess.run([*tmux, "new-session", "-d", "-s", "p", "-x", "250", "-y", "40", "-c", str(project),
                        command], check=True)
        try:
            wait("(auto)")
            (project / "gate.js").unlink()
            keys("-l", "/reload")
            keys("Escape")
            keys("Enter")
            wait("Reloaded")
            after = clean(screen(), root / mode)
            keys("-l", "go")
            keys("Enter")
            wait("TURN-DONE")
            results[mode] = {"missing_reported": "Extension path does not exist: <ROOT>/project/gate.js" in after,
                             "reloaded": "Reloaded" in after, "requests": len(REQUESTS),
                             "tool_ran": (project / "TOOL-RAN").exists(), "exited": "[exit " in screen()}
        finally:
            subprocess.run([*tmux, "kill-server"], capture_output=True)
    return results


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    binaries = [str(Path(p).resolve(strict=True)) for p in sys.argv[1:3]]
    server = ThreadingHTTPServer(("127.0.0.1", 0), Provider)
    server.daemon_threads = True
    threading.Thread(target=server.serve_forever, daemon=True).start()
    url = f"http://127.0.0.1:{server.server_address[1]}/v1"
    failed = total = 0
    with tempfile.TemporaryDirectory(prefix="ext-missing-") as directory:
        base = Path(directory).resolve()
        for scenario in [name for name in sys.argv[3:] or SCENARIOS if name != "reload"]:
            for mode in ("print", "json", "rpc", "interactive"):
                records = []
                for index, binary in enumerate(binaries):
                    root = base / str(index) / f"{scenario}-{mode}"
                    run = interactive(binary, root, scenario, url) if mode == "interactive" \
                        else headless(binary, root, scenario, url, mode)
                    records.append(run)
                pi, rust = records
                total += 1
                if pi == rust:
                    print("same  ", scenario, mode, json.dumps(pi)[:220], flush=True)
                else:
                    failed += 1
                    print("DIFFER", scenario, mode, f"\n    pi   {json.dumps(pi)}\n    rust {json.dumps(rust)}",
                          flush=True)
        if not sys.argv[3:] or "reload" in sys.argv[3:]:
            pi, rust = (reload_after_delete(binary, base / str(index) / "reload", url)
                        for index, binary in enumerate(binaries))
            total += 1
            failed += pi != rust
            print("same  " if pi == rust else "DIFFER", "reload_after_delete", f"\n    pi   {json.dumps(pi)}\n    rust {json.dumps(rust)}")
    print(f"{total - failed} same, {failed} different of {total}")
    return int(failed > 0)


if __name__ == "__main__":
    sys.exit(main())
