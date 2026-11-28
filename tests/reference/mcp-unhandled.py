"""Observe missing MCP connectors and registration ownership through normal RPC hooks."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading


def check(exe, handles_changes):
    with tempfile.TemporaryDirectory(prefix="mcp-unhandled-") as directory:
        root = Path(directory)
        extension = root / "replacement.mjs"
        extension.write_text('''
export default pi => {
    pi.registerCommand("mcp", {description:"Replacement", handler() {}});
    const server = {command:process.execPath,args:["--version"]};
    pi.registerMcpServer("initial",server);
    pi.registerMcpServer("initial",server);
    if (process.env.HANDLE_CHANGES === "1") pi.on("mcp_servers_change", () => {});
    pi.registerCommand("late", {handler: async () => {
        pi.registerMcpServer("later",server);
        pi.unregisterMcpServer("later");
        pi.registerMcpServer("later",server);
    }});
};''')
        env = {"PATH":os.environ["PATH"], "HOME":directory, "PI_CODING_AGENT_DIR":directory,
               "HANDLE_CHANGES":str(int(handles_changes))}
        commands = [{"type":"get_state","id":"before"},{"type":"prompt","id":"register","message":"/late"}]
        proc = subprocess.run([exe,"--offline","--no-session","--mode","rpc","-e",str(extension)],
                              input="".join(json.dumps(c)+"\n" for c in commands), cwd=root,
                              env=env, text=True, capture_output=True, timeout=15, check=True)
        events = [json.loads(line) for line in proc.stdout.splitlines()]
        assert any(e.get("id") == "register" and e["success"] for e in events), events
        actual = [(e.get("extensionPath"),e.get("event"),e.get("error")) for e in events if e.get("type") == "extension_error"]
        names = [] if handles_changes else ["initial","later"]
        expected = [(str(extension),"register_mcp_server",
                     f'MCP server "{name}" is registered, but no loaded extension connects MCP servers; another extension may have replaced the built-in MCP support') for name in names]
        assert actual == expected, (exe,handles_changes,actual,expected,proc.stderr)


def check_idle(exe):
    with tempfile.TemporaryDirectory(prefix="mcp-unhandled-idle-") as directory:
        root = Path(directory)
        extension = root / "idle.mjs"
        extension.write_text('''import fs from "node:fs";
export default pi => {
    pi.registerCommand("mcp", {handler() {}});
    const timer = setInterval(() => {
        if (!fs.existsSync("register")) return;
        clearInterval(timer);
        pi.registerMcpServer("idle",{command:process.execPath,args:["--version"]});
    }, 10);
};''')
        process = subprocess.Popen([exe,"--offline","--no-session","--mode","rpc","-e",str(extension)],
                                   cwd=root,env={"PATH":os.environ["PATH"],"HOME":directory,"PI_CODING_AGENT_DIR":directory},
                                   stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True)
        ready, reported = threading.Event(), threading.Event()
        errors = []
        def read():
            for line in process.stdout:
                event = json.loads(line)
                if event.get("id") == "ready" and event.get("success"):
                    ready.set()
                if event.get("type") == "extension_error":
                    errors.append(event)
                    reported.set()
        reader = threading.Thread(target=read)
        reader.start()
        try:
            process.stdin.write('{"id":"ready","type":"get_state"}\n')
            process.stdin.flush()
            assert ready.wait(8), "RPC command did not settle"
            (root/"register").touch()
            assert reported.wait(5), "No diagnostic reached the idle RPC client"
            assert len(errors) == 1 and errors[0]["extensionPath"] == str(extension)
            assert errors[0]["event"] == "register_mcp_server" and 'MCP server "idle" is registered' in errors[0]["error"]
        finally:
            process.stdin.close()
            process.terminate()
            try:
                process.wait(timeout=3)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
            reader.join()
            process.stdout.close()


if __name__ == "__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binaries",nargs="+", type=Path)
    for binary in parser.parse_args().binaries:
        for handled in (False,True):
            check(binary.resolve(strict=True),handled)
        check_idle(binary.resolve(strict=True))
        print(f"{binary.name}: startup, repeated, command and idle registrations passed")
