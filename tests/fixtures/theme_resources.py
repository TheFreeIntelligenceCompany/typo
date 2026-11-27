"""Check theme discovery: shallow CLI/auto roots, recursive configured roots, names."""
import json
import os
import pty
import select
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path


with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    work = root / "work"
    work.mkdir()
    agent = root / "agent"
    agent.mkdir()
    dark = json.loads(Path(sys.argv[2]).read_text())
    extension = root / "themes.mjs"
    extension.write_text(
        'import {writeFileSync} from "node:fs";\n'
        'export default pi=>{pi.on("session_start",(_event,ctx)=>{'
        'writeFileSync(process.env.THEME_OUT,JSON.stringify(ctx.ui.getAllThemes()));'
        'ctx.shutdown();});};\n'
    )

    def write_theme(path, name=None, accent="#123456"):
        path.parent.mkdir(parents=True, exist_ok=True)
        document = json.loads(json.dumps(dark))
        document["colors"]["accent"] = accent
        if name is None:
            document.pop("name", None)
        else:
            document["name"] = name
        path.write_text(json.dumps(document))

    def run(label, args, settings=None, preserve_agent=False):
        if not preserve_agent:
            shutil.rmtree(agent)
        agent.mkdir(exist_ok=True)
        (agent / "settings.json").write_text(json.dumps(settings or {}))
        out = root / f"{label}.json"
        m, s = pty.openpty()
        env = dict(
            os.environ,
            HOME=str(root),
            PI_CODING_AGENT_DIR=str(agent),
            PI_OFFLINE="1",
            PI_SKIP_VERSION_CHECK="1",
            TERM="xterm-256color",
            COLORTERM="truecolor",
            THEME_OUT=str(out),
        )
        child = subprocess.Popen(
            [sys.argv[1], "--offline", "--no-session", "--tui-mode", "regular",
             "-e", str(extension), *args],
            cwd=work,
            env=env,
            stdin=s,
            stdout=s,
            stderr=s,
        )
        os.close(s)
        end = time.monotonic() + 30
        try:
            while time.monotonic() < end and child.poll() is None:
                select.select([m], [], [], 0.2)
            if child.poll() is None:
                child.terminate()
            child.wait(5)
        finally:
            if child.poll() is None:
                child.kill()
            os.close(m)
        assert child.returncode == 0
        assert out.exists(), label
        return json.loads(out.read_text())

    builtins = ["system", "dark", "light"]

    auto = agent / "themes"
    write_theme(auto / "c.json", "same", "#111111")
    write_theme(auto / "d.json", "same", "#222222")
    write_theme(auto / "unnamed.json")
    write_theme(auto / "nested" / "deep.json", "deep")
    found = run("auto", [], preserve_agent=True)
    names = [theme["name"] for theme in found]
    assert names == builtins + ["same"], names
    assert found[-1]["path"].endswith("/d.json"), found[-1]

    cli = work / "cli-themes"
    write_theme(cli / "top.json", "top")
    write_theme(cli / "nested" / "deep.json", "deep")
    names = [theme["name"] for theme in run("cli", ["--no-themes", "--theme", "cli-themes"])]
    assert names == builtins + ["top"], names

    configured = root / "configured"
    write_theme(configured / "top.json", "configured-top")
    write_theme(configured / "nested" / "deep.json", "configured-deep")
    names = [theme["name"] for theme in run(
        "configured", [], {"themes": [str(configured)]}
    )]
    assert names == ["system", "configured-deep", "configured-top", "dark", "light"], names
