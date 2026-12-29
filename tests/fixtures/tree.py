"""Navigate between sibling branches without forking a new session file."""
from pty_helpers import drain_wait

import re
import json
import os
from pathlib import Path
import pty
import select
import subprocess
import sys
import tempfile
import time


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

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    path = root / "transcripts/source.jsonl"
    path.parent.mkdir()
    records = [dict(type="session", version=3, id="tree-session", cwd=tmp),
               dict(type="message", id="s0", parentId=None,
                    message=dict(role="system", content="", timestamp=1,
                                 sections={"cwd": f"<cwd>\n{tmp}\n</cwd>"},
                                 toolsAdded=[{"name":"tree_check","description":"Branch tool",
                                              "parameters":{"type":"object","properties":{}}}]))]
    for id_, parent, role, text in [
        ("u1", "s0", "user", "shared setup"), ("a1", "u1", "assistant", "shared answer"),
        ("u2", "a1", "user", "old sibling"), ("a2", "u2", "assistant", "old result"),
        ("u3", "a1", "user", "current branch"), ("a3", "u3", "assistant", "current result")
    ]:
        records.append(dict(type="message", id=id_, parentId=parent, message=dict(
            role=role, content=[dict(type="text", text=text)]
        )))
    records.append(dict(type="thinking_level_change", thinkingLevel="medium", id="t3", parentId="a3"))
    original = "".join(json.dumps(e) + "\n" for e in records)
    path.write_text(original)
    (root / "keybindings.json").write_text(json.dumps({"app.session.tree":"f3"}))
    curl = root / "curl"
    curl.write_text("""#!/bin/sh
cat > request
if test -e stall-summary; then
    touch summary-started
    exec sleep 120
fi
printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"tree response"},"finish_reason":"stop"}],"usage":{"prompt_tokens":20,"completion_tokens":438}}'
""")
    curl.chmod(0o700)
    ext = root / "observe.cjs"
    ext.write_text("""const fs=require("node:fs"); module.exports=pi=>{
        pi.registerTool({name:"tree_check",label:"Branch tool",description:"Branch tool",
            parameters:{type:"object",properties:{}},defaultActive:false,
            execute:async()=>({content:[]})});
        pi.on("session_before_tree",async e=>{
            fs.appendFileSync("before",JSON.stringify(e.preparation)+"\\n");
            if(fs.existsSync("stall-hook") && e.preparation.userWantsSummary){
                fs.writeFileSync("hook-started","");
                await new Promise(resolve=>e.signal.addEventListener("abort",resolve,{once:true}));
                fs.writeFileSync("hook-aborted","");
                return {cancel:true};
            }
            if(fs.existsSync("veto"))return {cancel:true};
        });
        pi.on("session_tree",e=>{
            fs.appendFileSync("after",JSON.stringify(e)+"\\n");
            fs.writeFileSync("active-tools",JSON.stringify(pi.getActiveTools()));
        });
    }""")
    master, slave = pty.openpty()
    env = dict(_inherited(), PI_CODING_AGENT_DIR=tmp, PATH=tmp+os.pathsep+os.environ["PATH"],
               OPENROUTER_API_KEY="fixture")
    proc = subprocess.Popen([sys.argv[1], "--session", str(path), "-e", str(ext)], env=env,
                            cwd=root, stdin=slave, stdout=slave, stderr=slave)
    buf = bytearray()
    def wait(marker, timeout=12):
        end = time.monotonic()+timeout
        while marker not in buf:
            assert select.select([master], [], [], max(0,end-time.monotonic()))[0], (marker, buf)
            buf.extend(os.read(master, 32768))
        end = buf.index(marker) + len(marker)
        matched = bytes(buf[:end])
        del buf[:end]
        return matched
    def send(data):
        os.write(master,data)
    try:
        wait(b"current result", timeout=30)
        send(b"\x1b[27u\x1b[27u")
        first = wait(b"Enter open   Esc cancel")
        assert first.index(b"current branch") < first.index(b"old sibling")
        # Like Pi's tree help, the footer names the filter-cycle key.
        assert b"Ctrl+O filter" in first, first
        send(b"\x1bOd")
        wait(b"Enter open   Esc cancel")
        send(b"\x1b[1;3D")
        folded = wait(b"Enter open   Esc cancel")
        # Markers and role prefixes are coloured (Pi's tree look); compare the text.
        plain_folded = re.sub(rb"\x1b\[[0-9;]*m", b"", folded)
        assert "⊞ • user: current branch".encode() in plain_folded and b"current result" not in folded
        send(b"\x1bOc")
        assert b"current result" in wait(b"Enter open   Esc cancel")
        send(b"\x15")
        filtered = wait(b"Enter open   Esc cancel")
        assert "Session tree · user-only".encode() in filtered and b"assistant:" not in filtered
        send(b"no-such-entry")
        wait(b"no-such-entry")
        send(b"\x1b")
        wait(b"type to filter")
        send(b"\x01thinking: medium\r")
        wait(b"Already at this point")
        assert path.read_text()==original
        # Search the other branch. Escape at the summary prompt returns to its selection.
        send(b"\x1bOR")
        wait(b"Enter open   Esc cancel")
        send(b"old sibling\r")
        wait(b"Enter choose   Esc back")
        send(b"\x1b")
        wait(b"Enter open   Esc cancel")
        (root/"veto").touch()
        send(b"\r")
        wait(b"Enter choose   Esc back")
        send(b"\r")
        wait(b"Navigation cancelled")
        (root/"veto").unlink()
        assert path.read_text()==original and not (root/"after").exists()
        # Abort an in-flight provider call and reopen the tree without committing navigation.
        (root/"stall-hook").touch()
        send(b"/tree\r")
        wait(b"Enter open   Esc cancel")
        send(b"old sibling\r")
        wait(b"Enter choose   Esc back")
        send(b"\x1b[B\r")
        wait(b"Summarizing branch")
        end=time.monotonic()+12
        while not (root/"hook-started").exists():
            assert time.monotonic()<end
            time.sleep(.01)
        send(b"\x1b")
        wait(b"Enter open   Esc cancel")
        assert (root/"hook-aborted").exists() and path.read_text()==original
        (root/"stall-hook").unlink()
        (root/"stall-summary").touch()
        send(b"\r")
        wait(b"Enter choose   Esc back")
        send(b"\x1b[B\r")
        wait(b"Summarizing branch")
        end=time.monotonic()+12
        while not (root/"summary-started").exists():
            assert time.monotonic()<end
            time.sleep(.01)
        send(b"\x1b")
        wait(b"Enter open   Esc cancel")
        assert path.read_text()==original and not (root/"after").exists()
        (root/"stall-summary").unlink()
        send(b"\r")
        wait(b"Enter choose   Esc back")
        send(b"\r")
        wait(b"old sibling\x1b[7m \x1b[0m")
        send(b" revised\r")
        # The busy editor also renders the reply and cursor. Only the idle
        # footer includes the output usage from the completed turn.
        assert b"tree response" in wait("↓438".encode(), timeout=30)
        wire=json.loads(json.loads((root/"request").read_text().splitlines()[-1].removeprefix("data-binary = ")))
        assert [m["content"] for m in wire["messages"] if m["role"]!="system"]==[
            [{"type":"text","text":"shared setup"}], "shared answer",
            [{"type":"text","text":"old sibling revised"}]]
        assert [tool["function"]["name"] for tool in wire["tools"]]==["tree_check"]
        assert json.loads((root/"active-tools").read_text())==["tree_check"]
        new_records=[json.loads(row) for row in path.read_text().splitlines()]
        assert new_records[:len(records)]==records and new_records[len(records)]["parentId"]=="a1"
        assert json.loads((root/"after").read_text().splitlines()[-1])["newLeafId"]=="a1"
        prep=json.loads((root/"before").read_text().splitlines()[-1])
        assert prep["commonAncestorId"]=="a1" and [e["id"] for e in prep["entriesToSummarize"]]==["u3","a3","t3"]
        # Summarize the abandoned branch and keep a draft typed before opening the tree.
        send(b"unsent\x1bOR")
        wait(b"Enter open   Esc cancel")
        send(b"current branch\r")
        wait(b"Enter choose   Esc back")
        send(b"\x1b[B\r")
        wait(b"Navigated to selected point")
        summary_request=json.loads(json.loads((root/"request").read_text().splitlines()[-1].removeprefix("data-binary = ")))
        prompt=summary_request["messages"][-1]["content"]
        assert "<conversation>" in prompt and "old sibling revised" in prompt
        assert "current result" not in prompt and "shared setup" not in prompt
        send(b" continued\r")
        # The summary and the second reply each contribute another 438.
        assert b"tree response" in wait("↓1.3k".encode(), timeout=30)
        wire=json.loads(json.loads((root/"request").read_text().splitlines()[-1].removeprefix("data-binary = ")))
        assert wire["messages"][-1]["content"][0]["text"]=="unsent continued"
        persisted=[json.loads(row) for row in path.read_text().splitlines()]
        summary,=[e for e in persisted if e["type"]=="branch_summary"]
        assert summary["parentId"]=="a1" and "tree response" in summary["summary"]
        assert persisted[-3]["parentId"]==summary["id"] and persisted[-3]["message"]["role"]=="system"
        assert persisted[-2]["parentId"]==persisted[-3]["id"] and persisted[-2]["message"]["role"]=="user"
        send(b"/tree\r")
        wait(b"Enter open   Esc cancel")
        send(b"shared answerL")
        wait(b"Label (empty to remove)")
        send(b" Bookmark \r")
        wait(b"[Bookmark]")
        send(b"T")
        wait("Bookmark · ".encode())
        send(b"L")
        wait(b"Label (empty to remove)")
        send(b"\x15\r")
        wait(b"Enter open   Esc cancel")
        labels=[json.loads(row) for row in path.read_text().splitlines() if json.loads(row)["type"]=="label"]
        assert [(entry["targetId"],entry.get("label")) for entry in labels]==[("a1","Bookmark"),("a1",None)]
        send(b"\x1b")
        wait(b"type to filter")
        send(b"\x1b")
        wait(b"\x1b[?2004h")
        wait(b"\x1b[7m \x1b[0m")
        send(b"/quit\r")
        assert drain_wait(proc, 5, master) == 0
    finally:
        proc.kill()
        proc.wait()
        os.close(master)
        os.close(slave)
