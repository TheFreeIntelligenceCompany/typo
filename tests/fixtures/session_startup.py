"""Resume from another workspace without resolving explicit launcher files against the saved cwd."""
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

exe=sys.argv[1]

def check_marker(path,text):
    assert text in path.read_text(), (path,text)

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp).resolve()
    launch=root/"launch"; target=root/"project"; agent=root/"agent"; saves=launch/"history"
    for d in [launch,target,agent,saves,launch/".pi",target/".pi/extensions",launch/"my-skill",agent/"extensions"]:
        d.mkdir(parents=True,exist_ok=True)
    env=dict(_inherited(),HOME=str(root),PI_CODING_AGENT_DIR=str(agent),PATH=str(root)+os.pathsep+os.environ["PATH"],TERM="xterm-256color")
    (launch/".pi/settings.json").write_text('{"sessionDir":"history"}')
    # A project's sessionDir counts only once the project is trusted.
    (agent/"trust.json").write_text(json.dumps({str(launch):True}))
    (launch/"attach.txt").write_text("LAUNCH-ATTACHMENT")
    (launch/"my-skill/SKILL.md").write_text("---\nname: source-skill\ndescription: Launcher skill\n---\nSkill body")
    (launch/"from-launch.md").write_text("---\ndescription: Launcher prompt\n---\nPROMPT-FROM-LAUNCH")
    (launch/"palette.json").write_text(Path(sys.argv[2]).read_text().replace('"name": "dark"', '"name": "startup-palette"'))
    (target/".pi/APPEND_SYSTEM.md").write_text("TARGET-SYSTEM")
    (launch/".pi/APPEND_SYSTEM.md").write_text("WRONG-LAUNCHER-SYSTEM")
    (target/".pi/extensions/project.ts").write_text('export default pi=>pi.on("session_start",()=>console.error("TARGET-EXTENSION"));')
    (agent/"extensions/policy.ts").write_text('import fs from "node:fs";export default pi=>pi.on("project_trust",(_e,ctx)=>{fs.appendFileSync(process.env.STARTUP_AUDIT,"trust "+ctx.cwd+"\\n");return {trusted:"yes"}})')
    (launch/"cli.ts").write_text('import fs from "node:fs";export default pi=>pi.on("session_start",(_,ctx)=>{fs.appendFileSync(process.env.STARTUP_AUDIT,"session "+ctx.cwd+"\\n");if(ctx.hasUI)ctx.ui.notify("Palette "+ctx.ui.getTheme("startup-palette")?.name);});')
    env["STARTUP_AUDIT"]=str(root/"audit")
    (agent/"models.json").write_text('{"providers":{"fixture":{"api":"openai-completions","apiKey":"dummy","baseUrl":"https://fixture.invalid","models":[{"id":"only"}]}}}')
    (root/"curl").write_text('#!/bin/sh\ncat > "$HOME/body"\nprintf \'data: %s\\n\\n\' \'{"choices":[{"delta":{"content":"fixture answer"},"finish_reason":"stop"}]}\'\n')
    (root/"curl").chmod(0o700)
    base=["--offline","--provider","fixture","--model","only","-e","cli.ts","--skill","my-skill","--theme","palette.json","--prompt-template","from-launch.md"]
    def history(name,cwd):
        path=saves/(name+".jsonl")
        rows=[dict(type="session",version=3,id=name,cwd=str(cwd)),dict(type="message",id="u1",parentId=None,message=dict(role="user",content="saved question",timestamp=1)),dict(type="message",id="a1",parentId="u1",message=dict(role="assistant",provider="fixture",model="only",api="openai-completions",content=[dict(type="text",text="saved answer")],stopReason="stop",timestamp=2))]
        rows.append(dict(type="session_info",id="name1",parentId="a1",name="workspace-"+name))
        path.write_text("".join(json.dumps(r)+"\n" for r in rows))
        return path
    def run(*args,input=b""):
        return subprocess.run([exe,*base,*args],cwd=launch,env=env,input=input,capture_output=True,timeout=80)
    def request():
        raw=(root/"body").read_text()
        line=next(s for s in raw.splitlines() if s.startswith("data-binary = "))
        return json.loads(json.loads(line[14:]))["messages"]
    for mode in [["-p"],["--mode","json"]]:
        saved=history("existing",target)
        prefix=saved.read_bytes()
        res=run(*mode,"--session",str(saved),"@attach.txt","continue")
        assert res.returncode==0,(res.stdout[-1500:],res.stderr)
        assert b"TARGET-EXTENSION" in res.stderr and b"fixture answer" in res.stdout,(res.stdout,res.stderr)
        messages=request()
        sysmsg=messages[0]["content"]
        assert "TARGET-SYSTEM" in sysmsg and "WRONG-LAUNCHER-SYSTEM" not in sysmsg and "source-skill" in sysmsg,sysmsg
        assert "saved answer" in str(messages) and "LAUNCH-ATTACHMENT" in str(messages)
        assert saved.read_bytes().startswith(prefix)
    check_marker(root/"audit","trust "+str(target))
    check_marker(root/"audit","session "+str(target))
    res=run("-p","--session",str(saved),"--no-approve","/from-launch")
    assert res.returncode==0 and b"TARGET-EXTENSION" not in res.stderr,res.stderr
    assert "PROMPT-FROM-LAUNCH" in str(request()) and "TARGET-SYSTEM" not in request()[0]["content"]
    nested = launch / "nested"
    nested.mkdir()
    normalized = history("normalized", "./discarded/../nested")
    stored_cwd = json.loads(normalized.read_text().splitlines()[0])["cwd"]
    for mode in [["-p"], ["--mode", "json"]]:
        res = run(*mode, "--session", str(normalized), "hello")
        assert res.returncode == 0 and b"fixture answer" in res.stdout, (res.stdout, res.stderr)
        assert (root / "audit").read_text().splitlines()[-1] == "session " + str(nested)
        assert json.loads(normalized.read_text().splitlines()[0])["cwd"] == stored_cwd
    as_url = history("as-url", nested.as_uri())
    res = run("-p", "--session", str(as_url), "hello")
    assert res.returncode == 0 and b"fixture answer" in res.stdout, (res.stdout, res.stderr)
    assert (root / "audit").read_text().splitlines()[-1] == "session " + str(nested)
    as_url.unlink()
    gone=history("missing",root/"gone")
    original=gone.read_bytes()
    for mode in [["-p"],["--mode","json"],["--mode","rpc"]]:
        res=run(*mode,"--session",str(gone),"--name","do not write","hello")
        assert res.returncode!=0 and b"Stored session working directory does not exist" in res.stderr and not res.stdout,(res.stdout,res.stderr)
        assert gone.read_bytes()==original
    # Unlike Pi, piped input is never read as the answer to "Fork this session?".
    res=run("-p","--session","exist","hello",input=b"yes\n")
    assert res.returncode!=0 and b"--fork exist" in res.stderr and not res.stdout,(res.stdout,res.stderr)
    prior=saved.read_bytes()
    res=run("-p","--fork","exist","hello")
    assert res.returncode==0 and b"fixture answer" in res.stdout,res.stderr
    assert saved.read_bytes()==prior
    forks=[p for p in saves.glob("*.jsonl") if p not in (saved,gone,normalized)]
    assert len(forks)==1 and json.loads(forks[0].read_text().splitlines()[0])["cwd"]==str(launch),forks
    forks[0].unlink()
    def ranked_history(id, cwd, activity, mtime):
        path = history(id, cwd)
        rows = [json.loads(line) for line in path.read_text().splitlines()]
        rows[1]["message"].update(content="history for " + id, timestamp=activity)
        path.write_text("".join(json.dumps(row) + "\n" for row in rows))
        os.utime(path, (mtime, mtime))
        return path

    for prefix, cwd in [("local-rank", launch), ("remote-rank", target)]:
        older = ranked_history(prefix + "-old", cwd, 100, 200)
        newer = ranked_history(prefix + "-new", cwd, 200, 100)
        flag = "--session" if cwd == launch else "--fork"
        result = run("-p", flag, prefix, "hello")
        assert result.returncode == 0, (result.stdout, result.stderr)
        assert "history for " + prefix + "-new" in str(request()), request()
        older.unlink()
        newer.unlink()
        exact = ranked_history(prefix, cwd, 100, 100)
        newer = ranked_history(prefix + "-new", cwd, 200, 200)
        result = run("-p", flag, prefix, "hello")
        assert result.returncode == 0, (result.stdout, result.stderr)
        assert any(message["content"] == "history for " + prefix for message in request())
        exact.unlink()
        newer.unlink()
    for path in saves.glob("*.jsonl"):
        if path not in (saved, gone, normalized):
            path.unlink()
    for scenario in ["resume","cancel","cancel-selection","fallback","normalized"]:
        m,s=pty.openpty()
        opts=["--resume"] if scenario=="resume" else ["--session",str(normalized if scenario=="normalized" else gone)]
        p=subprocess.Popen([exe,*base,"--tui-mode","regular",*opts],cwd=launch,env=env,stdin=s,stdout=s,stderr=s)
        os.close(s);buf=bytearray()
        def expect(marker):
            end=time.monotonic()+60
            while marker not in buf:
                assert select.select([m],[],[],max(0,end-time.monotonic()))[0],(scenario,marker,buf[-1400:])
                buf.extend(os.read(m,32768))
            del buf[:buf.index(marker)+len(marker)]
        try:
            if scenario=="resume":
                expect(b"Tab folders")
                os.write(m,b"\t")
                expect("◉ All".encode())  # Pi's active-scope marker in the /resume header
                os.write(m,b"existing")
                os.write(m,b"\r")
            elif scenario != "normalized":
                expect(b"continue in current cwd")
                expect(b"Enter choose")
                if scenario=="cancel-selection":
                    os.write(m,b"jj")
                    expect("→ Cancel".encode())
                    os.write(m,b"\r")
                else:
                    os.write(m,b"\x1b" if scenario=="cancel" else b"\r")
            if not scenario.startswith("cancel"):
                if scenario == "normalized":
                    expect(b"typo - workspace-normalized - nested\x07")
                elif scenario == "fallback":
                    expect(b"typo - workspace-missing - launch\x07")
                expect(b"Palette startup-palette")
                expect(b"\x1b[7m \x1b[0m")
                if scenario == "normalized":
                    os.write(m, b"/clone\r")
                    expect(b"Cloned to a new session")
                os.write(m,b"/quit\r")
            assert drain_wait(p, 20, m) == 0
            if scenario=="resume":assert (root/"audit").read_text().splitlines()[-1]=="session "+str(target)
            if scenario=="fallback":
                assert (root/"audit").read_text().splitlines()[-1]=="session "+str(launch)
                assert json.loads(gone.read_text().splitlines()[0])["cwd"]==str(root/"gone")
                assert gone.read_bytes().startswith(original)
            if scenario=="normalized":
                assert (root/"audit").read_text().splitlines()[-1]=="session "+str(nested)
                clone, = [p for p in saves.glob("*.jsonl") if p not in (saved, gone, normalized)]
                assert json.loads(clone.read_text().splitlines()[0])["cwd"] == str(nested)
        finally:
            if p.poll() is None:p.kill()
            os.close(m)
