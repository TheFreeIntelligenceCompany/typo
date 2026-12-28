"""Check theme discovery: shallow CLI/auto roots, recursive configured roots, names."""
import errno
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
        'export default pi=>{const capture=ctx=>{'
        'writeFileSync(process.env.THEME_OUT,JSON.stringify(ctx.ui.getAllThemes()));'
        'ctx.shutdown();};'
        'if(process.env.DISCOVERY_PATH){'
        'pi.on("resources_discover",e=>{writeFileSync(process.env.THEME_OUT+".ready",e.reason);'
        'return {themePaths:[process.env.DISCOVERY_PATH+"/"+e.reason]};});'
        'pi.registerCommand("capture-themes",{handler:(_args,ctx)=>capture(ctx)});'
        '}else pi.on("session_start",(_event,ctx)=>capture(ctx));};\n'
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

    def run(label, args, settings=None, preserve_agent=False, discovery_path=None):
        if not preserve_agent:
            shutil.rmtree(agent)
        agent.mkdir(exist_ok=True)
        (agent / "settings.json").write_text(json.dumps(settings or {}))
        out = root / f"{label}.json"
        m, s = pty.openpty()
        env = dict(
            _inherited(),
            HOME=str(root),
            PI_CODING_AGENT_DIR=str(agent),
            PI_OFFLINE="1",
            PI_SKIP_VERSION_CHECK="1",
            TERM="xterm-256color",
            COLORTERM="truecolor",
            THEME_OUT=str(out),
        )
        if discovery_path:
            env["DISCOVERY_PATH"] = str(discovery_path)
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
        command_phase = "startup"
        try:
            while time.monotonic() < end and child.poll() is None:
                if discovery_path:
                    marker = Path(str(out) + ".ready")
                    reason = marker.read_text() if marker.exists() else ""
                    if reason == "startup" and command_phase == "startup":
                        os.write(m, b"/reload\r")
                        command_phase = "reload"
                    elif reason == "reload" and command_phase == "reload":
                        os.write(m, b"/capture-themes\r")
                        command_phase = "captured"
                if select.select([m], [], [], 0.1)[0]:
                    try:
                        if not os.read(m, 32768):
                            break
                    except OSError as error:
                        if error.errno != errno.EIO:
                            raise
                        break
            child.wait(timeout=max(0.1, end - time.monotonic()))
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


    discovered = work / "discovered-themes"
    write_theme(discovered / "startup" / "sample.json", "startup-theme")
    write_theme(discovered / "reload" / "sample.json", "hook-theme")
    found = run("discovered", [], discovery_path=discovered)
    matches = [theme for theme in found if theme["name"] == "hook-theme"]
    assert len(matches) == 1 and Path(matches[0]["path"]).samefile(discovered / "reload" / "sample.json"), found
    assert "startup-theme" not in {theme["name"] for theme in found}, found
