"""Verify slash-menu editing and command discovery in both prompt renderers."""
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

for mode in ("regular", "fullscreen"):
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        prompts = root / "prompts"
        prompts.mkdir()
        (prompts / "greet-friend.md").write_text("---\ndescription: Say hello\n---\nHello $1")
        skill = root / "skills" / "analyze"
        skill.mkdir(parents=True)
        (skill / "SKILL.md").write_text("---\nname: analyze\ndescription: Analyze files\n---\nAnalyze them")
        choose_next = b"\x1b[B"
        complete = b"\t"
        if mode == "fullscreen":
            (root / "keybindings.json").write_text(json.dumps({"tui.select.down":"f5", "tui.input.tab":"f6", "tui.select.confirm":"f7"}))
            choose_next, complete = b"\x1b[15~", b"\x1b[17~"
        extension = root / "slash.mjs"
        extension.write_text(r'''import fs from "node:fs";
export default pi => {
    pi.registerCommand("greet-local", {description:"Run local greeting",handler:async(args,ctx)=>ctx.ui.notify("GREETED ["+args+"]","info")});
    pi.registerCommand("branches",{
        async getArgumentCompletions(prefix){return [{value:prefix+"-resolved",label:"Branch argument "+prefix,description:"async extension"}];},
        handler:async(args,ctx)=>ctx.ui.notify("BRANCH ["+args+"]")
    });
    pi.registerCommand("complete-fixture",{handler:(_args,ctx)=>{
        ctx.ui.addAutocompleteProvider(base=>({
            triggerCharacters:["#"],
            async getSuggestions(lines,line,col,opts) {
                const before=lines[line].slice(0,col);
                const prefix=before.match(/#\S*$/)?.[0];
                if(prefix==="#wait") {
                    fs.writeFileSync("waiting","");
                    await new Promise(resolve=>opts.signal.addEventListener("abort",()=>{fs.writeFileSync("aborted","");resolve();},{once:true}));
                    return {prefix,items:[{value:"wrong",label:"Stale suggestion"}]};
                }
                if(prefix==="#delegate") return base.getSuggestions(["/greet-l"],0,8,opts);
                if(prefix) return {prefix,items:[{value:"a",label:"Alpha " + prefix},{value:"b",label:"Beta",extra:"β"}]};
                if(opts.force) return {prefix:before,items:[{label:"Forced",value:"forced"}]};
                return base.getSuggestions(lines,line,col,opts);
            },
            applyCompletion(lines,line,col,item,prefix) {
                if(item.extra) {
                    const before=lines[line].slice(0,col-prefix.length);
                    return {lines:[...lines.slice(0,line),before+item.extra+"!"+lines[line].slice(col),...lines.slice(line+1)],cursorLine:line,cursorCol:before.length+1};
                }
                return base.applyCompletion(lines,line,col,item,prefix);
            }
        }));
        ctx.ui.addAutocompleteProvider(base=>({
            triggerCharacters:["%"],
            getSuggestions:(...args)=>base.getSuggestions(...args),
            applyCompletion:(...args)=>base.applyCompletion(...args)
        }));
        ctx.ui.notify("Wrappers ready");
    }});
};''')
        master, slave = pty.openpty()
        child = subprocess.Popen([sys.argv[1], "--no-session", "--tui-mode", mode, "-e", str(extension)],
            cwd=root, env={"PATH":os.environ["PATH"],"HOME":folder,"PI_CODING_AGENT_DIR":folder},stdin=slave,stdout=slave,stderr=slave)
        os.close(slave)
        buf = bytearray()
        def expect(message,timeout=30):
            marker = message.encode()
            end = time.monotonic()+timeout
            while marker not in buf:
                assert time.monotonic()<end,(mode,marker,buf[-1200:])
                assert select.select([master],[],[],max(0,end-time.monotonic()))[0],(mode,marker,buf[-1200:])
                buf.extend(os.read(master, 32768))
            del buf[:buf.index(marker)+len(marker)]
        def send(keys):
            os.write(master, keys)
        try:
            expect("\x1b[7m \x1b[0m",timeout=90)
            send(b"/")
            expect("→ settings")
            send(b"greet")
            expect("→ greet-friend")
            expect("greet-local")
            send(choose_next)
            expect("→ greet-local")
            send(complete+b"there\r")
            expect("GREETED [there]")
            send(b"/grlo")
            if mode == "fullscreen":
                send(b"\x1b[18~")
                expect("/greet-local ")
            else:
                # A guess: Enter runs it only after moving onto it.
                expect("→ greet-local")
                send(choose_next)
            send(b"\r")
            expect("GREETED []")
            send(b"/anlz")
            expect("→ skill:analyze")
            send(complete)
            expect("/skill:analyze ")
            send(b"\x03suffix\x01/greet-l")
            expect("→ greet-local")
            send(b"\x1b")
            expect("/greet-l\x1b[7ms\x1b[0muffix")
            send(complete*2)
            expect("/greet-local \x1b[7ms\x1b[0muffix")
            send(b"\r")
            expect("GREETED [suffix]")
            send(b"/branches abc")
            expect("→ Branch argument abc")
            send(complete)
            expect("/branches abc-resolved")
            send(b"\r")
            expect("BRANCH [abc-resolved]")
            send(b"/complete-fixture ")
            send(b"\r")
            expect("Wrappers ready")
            expect("\x1b[7m \x1b[0m")
            send("#wait".encode())
            end=time.monotonic()+10
            while not (root/"waiting").exists():
                assert time.monotonic()<end
                if select.select([master],[],[],0.02)[0]:
                    buf.extend(os.read(master,32768))
            send(b"x")
            # Earlier prefixes also produce suggestions. Wait for the response
            # to the edit that cancels the pending "#wait" request.
            expect("→ Alpha #waitx")
            assert (root/"aborted").exists()
            send(choose_next)
            expect("→ Beta")
            send(b"\r" if mode=="regular" else b"\x1b[18~")
            expect("β\x1b[7m!\x1b[0m")
            send(b"x")
            expect("βx\x1b[7m!\x1b[0m")
            send(b"\x01\x0bplain")
            send(complete)
            expect("forced")
            send(b"\x01\x0b#delegate")
            expect("→ greet-local")
            send(b"\x01\x0b/greet-l")
            expect("→ greet-local")
            send(complete)
            expect("/greet-local ")
            send(b"delegated\r")
            expect("GREETED [delegated]")
            send(b"/qt")
            # The extension resolves each prefix asynchronously. "/q" also
            # suggests quit, so wait for the frame that contains the full query.
            expect("/qt\x1b[7m")
            expect("→ quit")
            # A guess, so it is completed before Enter.
            send(complete)
            send(b"\r")
            assert drain_wait(child, 10, master) == 0
        finally:
            child.kill()
            child.wait()
            os.close(master)
