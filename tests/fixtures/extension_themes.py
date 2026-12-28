"""Check synchronous extension theme selection and persistence in a real terminal."""
from pty_helpers import drain_wait

import json
import os
import pty
import select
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
    themes = root / "themes"
    themes.mkdir()
    custom = json.loads(Path(sys.argv[2]).read_text())
    custom.update(name="fixture", appearance="light")
    custom["colors"]["accent"] = "#123456"
    (themes / "palette.json").write_text(json.dumps(custom))
    ext = root / "themes.mjs"
    ext.write_text(r'''import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {Theme} from "@earendil-works/pi-coding-agent";
export default pi => {
    pi.on("session_start",(_event,ctx)=>{
        const ui=ctx.ui;
        assert.equal(ui.getAllThemes()[0].name,"system");
        assert.equal(ui.getAllThemes()[0].path,undefined);
        assert.equal(JSON.parse(readFileSync(ui.getAllThemes().find(t=>t.name==="dark").path)).name,"dark");
        const info=ui.getAllThemes().find(t=>t.name==="fixture");
        assert.ok(info.path.endsWith("/themes/palette.json"));
        const custom=ui.getTheme("fixture");
        assert.ok(custom instanceof Theme);
        assert.equal(custom.appearance,"light");
        assert.equal(custom.sourcePath,info.path);
        assert.equal(custom.getColorMode(),"truecolor");
        assert.equal(custom.fg("accent","color"),"\x1b[38;2;18;52;86mcolor\x1b[39m");
        assert.equal(ui.getTheme("no such theme"),undefined);
        ctx.ui.notify("Started with theme "+ui.theme.name);
    });
    pi.registerCommand("choose", {handler:(_args,ctx)=>{
        const ui=ctx.ui;
        const live=ui.theme;
        assert.equal(ui.setTheme("no such theme").success,false);
        assert.equal(live.name,"system");
        assert.deepEqual(ui.setTheme("fixture"),{success:true});
        assert.equal(live.name,"fixture");
        assert.deepEqual(live.colors.accent,{kind:"rgb",r:18,g:52,b:86});
        const temporary=new Theme({text:"#ffffff",muted:"#cccccc",thinkingXhigh:"#bbbbbb"},{selectedBg:"#123456"},"truecolor",{name:"one-off"});
        assert.equal(ui.setTheme(temporary).success,true);
        assert.equal(live.name,"one-off");
        assert.equal(live.getBgAnsi("selectedBg"),"\x1b[48;2;18;52;86m");
        const alternate=ui.getTheme("dark");
        assert.deepEqual(ui.setTheme(alternate),{success:true});
        assert.equal(live.name,"dark");
        ctx.ui.setWidget("theme",(_tui,theme)=>({invalidate(){},render(){return ["Widget theme "+theme.name]}}));
        ctx.ui.notify("Selected instance "+ui.theme.name);
    }});
}''')
    env = dict(_inherited(), HOME=temp, PI_CODING_AGENT_DIR=temp, TERM="xterm-256color", COLORTERM="truecolor")
    for initial, options in [("system",[]), ("light",["--use-theme","light"]), ("fixture",[])]:
        m,s=pty.openpty()
        p=subprocess.Popen([sys.argv[1],"--offline","--no-session","--tui-mode","regular","-e",str(ext),*options],cwd=root,env=env,stdin=s,stdout=s,stderr=s)
        os.close(s)
        buf=bytearray()
        def expect(marker):
            end=time.monotonic()+60
            while marker not in buf:
                assert select.select([m],[],[],max(0,end-time.monotonic()))[0],(marker,buf[-2400:])
                buf.extend(os.read(m,32768))
            del buf[:buf.index(marker)+len(marker)]
        try:
            expect(("Started with theme "+initial).encode())
            expect(b"\x1b[7m \x1b[0m")
            if initial=="system":
                os.write(m,b"/choose\r")
                expect(b"Selected instance dark")
                expect(b"Widget theme dark")
                assert json.loads((root/"settings.json").read_text())["theme"]=="fixture"
            os.write(m,b"/quit\r")
            assert drain_wait(p, 15, m) == 0
        finally:
            if p.poll() is None:p.kill()
            os.close(m)
