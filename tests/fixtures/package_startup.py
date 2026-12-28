"""Check automatic package preparation at startup with a local npm stand-in."""
import json
import os
import pathlib
import subprocess
import sys
import tempfile

with tempfile.TemporaryDirectory() as name:
    root=pathlib.Path(name)
    agent=root/"agent"
    workspace=root/"project"
    agent.mkdir()
    (workspace/".pi").mkdir(parents=True)
    npm=root/"npm"
    npm.write_text("""#!/usr/bin/env python3
import json,os,pathlib,sys
args=sys.argv[1:]
assert "install" in args and "--prefix" in args,args
spec=next(arg for arg in args if arg.startswith("startup-"))
name,ver=spec.split("@")
dest=pathlib.Path(args[args.index("--prefix")+1])/"node_modules"/name
dest.mkdir(parents=True,exist_ok=True)
(dest/"package.json").write_text(json.dumps({"name":name,"version":ver,"pi":{"prompts":[name+".md"]}}))
(dest/(name+".md")).write_text("---\\nname: "+name+"\\ndescription: "+name+"\\n---\\n"+name)
with open(os.environ["INSTALLS"],"a") as f: f.write(spec+"\\n")
""")
    npm.chmod(0o700)
    settings=agent/"settings.json"
    user={"packages":["npm:startup-user@1.0.0"],"npmCommand":[str(npm)],"defaultProjectTrust":"never"}
    settings.write_text(json.dumps(user))
    (workspace/".pi"/"settings.json").write_text(json.dumps({"packages":["npm:startup-project@1.0.0"]}))
    # The developer's own credentials and settings must not reach this fixture.
    # `TYPO_AGENT_DIR` outranks the `PI_CODING_AGENT_DIR` set here (`resources::agent_dir`)
    # and `TYPO_OFFLINE` is honoured beside `PI_OFFLINE` (`resources::offline`), so both are
    # dropped rather than pinned: a case may set its own agent dir, and pinning overrode it.
    # Names are matched by shape, not listed: thirty key-shaped variables exist today.
    env=dict({k: v for k, v in os.environ.items()
             if not (k.endswith(("_API_KEY", "_AUTH_TOKEN", "_OAUTH_TOKEN", "_TOKEN",
                                 "_CREDENTIALS", "_BASE_URL"))
                     or k.startswith(("AWS_", "GOOGLE_", "GCLOUD_", "VERTEX_", "AZURE_",
                                      "ANTHROPIC_", "OPENAI_", "CLAUDE_CODE_"))
                     or k in ("TYPO_AGENT_DIR", "TYPO_SESSION_DIR", "TYPO_OFFLINE"))},USERPROFILE=name,PI_CODING_AGENT_DIR=str(agent),HOME=name,INSTALLS=str(root/"installs"),OPENROUTER_API_KEY="fixture")
    env.pop("RADIUS_API_KEY",None)
    env.pop("PI_OFFLINE",None)
    def commands(offline=False):
        run=subprocess.run([sys.argv[1],"--mode","rpc","--no-session","--model","openrouter/openai/gpt-4o-mini",*(["--offline"] if offline else [])],
                           cwd=workspace,env=env,input='{"id":"test","type":"get_commands"}\n',capture_output=True,text=True,timeout=30)
        assert run.returncode==0,run.stderr
        rows=[json.loads(line) for line in run.stdout.splitlines()]
        reply=next(row for row in rows if row.get("id")=="test")
        return {cmd["sourceInfo"]["source"]:cmd for cmd in reply["data"]["commands"]}
    assert "npm:startup-user@1.0.0" not in commands(True)
    assert not (root/"installs").exists()
    result=commands()
    assert "npm:startup-user@1.0.0" in result and "npm:startup-project@1.0.0" not in result,result
    assert "npm:startup-user@1.0.0" in commands(True)
    user["defaultProjectTrust"]="always"
    user["packages"]=["npm:startup-user@2.0.0"]
    settings.write_text(json.dumps(user))
    result=commands(True)
    assert not any(source.startswith("npm:startup-") for source in result),result
    result=commands()
    assert result["npm:startup-project@1.0.0"]["sourceInfo"]["scope"]=="project"
    assert result["npm:startup-user@2.0.0"]["sourceInfo"]["scope"]=="user"
    assert sorted((root/"installs").read_text().splitlines())==["startup-project@1.0.0","startup-user@1.0.0","startup-user@2.0.0"]
