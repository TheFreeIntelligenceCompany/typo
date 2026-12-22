"""Verify Pi config global booleans and the three-state project override."""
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

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp).resolve()
    user=root/"agent"
    project=root/"project"
    pkg=root/"package"
    for directory in (user/"prompts", project/".pi"/"prompts", pkg/"prompts"):
        directory.mkdir(parents=True)
    (pkg/"prompts"/"package-note.md").write_text("from package")
    (user/"prompts"/"global-note.md").write_text("from global")
    (project/".pi"/"prompts"/"local-note.md").write_text("from project")
    us=user/"settings.json"
    ps=project/".pi"/"settings.json"
    us.write_text(json.dumps({"packages":["../package"],"extra":"keep"}))
    ps.write_text(json.dumps({"extra":"keep"}))
    env={"HOME":tmp,"PATH":os.environ["PATH"],"PI_CODING_AGENT_DIR":str(user),"PI_OFFLINE":"1"}
    master,slave=pty.openpty()
    proc=subprocess.Popen([sys.argv[1],"config","--approve"],cwd=project,env=env,stdin=slave,stdout=slave,stderr=slave)
    os.close(slave)
    pending=bytearray()
    def expect(text):
        marker=text.encode()
        deadline=time.monotonic()+30
        while marker not in pending:
            assert select.select([master],[],[],max(0,deadline-time.monotonic()))[0],(text,proc.poll(),pending[-750:])
            pending.extend(os.read(master,32768))
        del pending[:pending.index(marker)+len(marker)]
    def send(data):
        os.write(master,data)
    def query(name):
        send(b"\x15"+name.encode())
        expect("Search: "+name)
    try:
        expect("Global Resources")
        query("package-note")
        expect("[x] package-note.md")
        send(b" ")
        expect("[ ] package-note.md")
        assert json.loads(us.read_text())["packages"]==[{"source":"../package","prompts":["-prompts/package-note.md"]}]
        send(b"\t")
        expect("Project Local Resources")
        send(b" ")
        expect("[+] package-note.md  project load")
        source=os.path.relpath(pkg,ps.parent)
        assert json.loads(ps.read_text())["packages"]==[{"source":source,"autoload":False,"prompts":["+prompts/package-note.md"]}]
        send(b" ")
        expect("[-] package-note.md  project unload")
        send(b" ")
        expect("[ ] package-note.md  inherited global")
        assert json.loads(ps.read_text())["packages"]==[]
        query("global-note")
        send(b"\r")
        expect("[-] global-note.md  project unload")
        name=str(user/"prompts"/"global-note.md")
        assert json.loads(ps.read_text())["prompts"]==[name,"-"+name]
        query("local-note")
        send(b"\r")
        expect("[-] local-note.md  project unload")
        assert "-prompts/local-note.md" in json.loads(ps.read_text())["prompts"]
        query("builtin:codemode")
        send(b" ")
        expect("[-] codemode  project unload")
        assert json.loads(ps.read_text())["extensions"]==["-builtin:codemode"]
        send(b"\x1b")
        assert drain_wait(proc,10,master)==0
        assert json.loads(us.read_text())["extra"]==json.loads(ps.read_text())["extra"]=="keep"
    finally:
        proc.kill()
        proc.wait()
        os.close(master)
    # Verify the loader actually follows the persisted overrides, including a
    # disabled global prompt that the project names by absolute path.
    extension = root/"observe-tools.cjs"
    extension.write_text('module.exports = pi => pi.on("session_start", () => require("node:fs").writeFileSync("registered-tools",JSON.stringify(pi.getAllTools().map(t=>t.name))))')
    result=subprocess.run([sys.argv[1],"--mode","rpc","--approve","--no-session","-e",str(extension)],cwd=project,env=env,
        input='{"type":"get_commands"}\n',text=True,capture_output=True,timeout=30,check=True)
    response=next(json.loads(line) for line in result.stdout.splitlines() if '"command":"get_commands"' in line)
    names={command["name"] for command in response["data"]["commands"]}
    assert names.isdisjoint({"global-note","local-note","package-note"}),names
    tools=json.loads((project/"registered-tools").read_text())
    assert "codemode" not in tools and "tool_search" in tools,tools
    master,slave=pty.openpty()
    proc=subprocess.Popen([sys.argv[1],"config","--local","--approve"],cwd=project,env=env,stdin=slave,stdout=slave,stderr=slave)
    os.close(slave)
    pending=bytearray()
    try:
        expect("Project Local Resources")
        query("global-note")
        expect("[-] global-note.md  project unload")
        send(b"\t")
        expect("Global Resources")
        expect("[x] global-note.md")
        send(b"\x1b")
        assert drain_wait(proc,10,master)==0
    finally:
        proc.kill()
        proc.wait()
        os.close(master)
