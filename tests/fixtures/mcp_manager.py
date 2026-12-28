"""Exercise live MCP settings and verify their persistence through the terminal."""
from pty_helpers import drain_wait

import json
import os
from pathlib import Path
import pty
import select
import subprocess
import sys
import tempfile
import time

with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    config = root / "mcp.json"
    peer = sys.argv[2]
    config.write_text(json.dumps({"mcpServers": {"docs": {
        "command": "python3", "args": [peer], "env": {"MCP_FIXTURE_NAME": "echo"},
        "enabled": False, "exposure": "direct",
    }}}))
    env = {"PATH": os.environ["PATH"], "PI_CODING_AGENT_DIR": directory, "HOME": directory,
           "PI_OFFLINE": "1", "TERM": "xterm"}
    master, slave = pty.openpty()
    with subprocess.Popen([sys.argv[1], "--offline", "--tui-mode", "regular", "--no-session"],
                          cwd=root, env=env, stdin=slave, stdout=slave, stderr=slave) as child:
        os.close(slave)
        output = bytearray()
        def expect(text):
            marker = text.encode()
            deadline = time.monotonic() + 12
            while marker not in output:
                assert select.select([master], [], [], max(0, deadline - time.monotonic()))[0], bytes(output[-1400:])
                output.extend(os.read(master, 32768))
            del output[:output.index(marker) + len(marker)]
        def send(text):
            os.write(master, text.encode())
        try:
            expect("\x1b[7m \x1b[0m")
            send("/mcp \r")
            expect("MCP servers")
            expect("docs")
            send("\r")
            expect("MCP server docs")
            expect("Enable")
            send("\r")
            expect("\x1b[7m \x1b[0m")
            assert json.loads(config.read_text())["mcpServers"]["docs"]["enabled"] is True
            send("/mcp \r")
            expect("MCP servers")
            expect("connected")
            send("\r")
            expect("MCP server docs")
            send("Exposure\r")
            expect("Exposure of docs")
            send("hidden\r")
            expect("\x1b[7m \x1b[0m")
            deadline = time.monotonic() + 6
            while json.loads(config.read_text())["mcpServers"]["docs"]["exposure"] != "hidden":
                assert time.monotonic() < deadline, (config.read_text(), bytes(output[-1800:]))
                if select.select([master], [], [], .1)[0]:
                    output.extend(os.read(master, 32768))
            send("/mcp \r")
            expect("MCP servers")
            expect("connected · hidden")
            send("\r")
            expect("MCP server docs")
            send("Tools\r")
            expect("Tools of docs")
            expect("echo")
            # Esc goes back one screen at a time: tools, the server, the list, the chat.
            for screen in ("MCP server docs", "MCP servers", "\x1b[7m \x1b[0m"):
                send("\x1b")
                expect(screen)
            send("/quit\r")
            assert drain_wait(child, 8, master) == 0
        finally:
            if child.poll() is None:
                child.kill()
                child.wait()
            os.close(master)
