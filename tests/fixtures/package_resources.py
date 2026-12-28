"""Exercise package filters, scope, transient resources, and HTML theme loading."""
import json
import os
import shutil
from pathlib import Path
import subprocess
import sys
import tempfile

binary = sys.argv[1]
with tempfile.TemporaryDirectory() as td:
    root = Path(td).resolve()
    cwd, agent = root/"project", root/"agent"
    cwd.mkdir()
    agent.mkdir()
    def put(base, name, content):
        path = base/name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content if isinstance(content,str) else json.dumps(content))
    def extension(name):
        return 'export default pi=>pi.registerCommand('+json.dumps(name)+',{description:"package command",handler:async()=>{}})'
    def skill(name):
        return f'---\nname: {name}\ndescription: Example package skill\n---\nRead this.'
    def commands(*args):
        process=subprocess.run([binary,"--mode","rpc","--offline","--no-session",*args],
                               cwd=cwd,env=env,input='{"type":"get_commands"}\n',text=True,capture_output=True,timeout=35)
        assert process.returncode == 0,process.stderr
        for line in process.stdout.splitlines():
            record=json.loads(line)
            if record.get("command")=="get_commands":
                assert record["success"],record
                return {item["name"]:item for item in record["data"]["commands"]
                        if item["sourceInfo"]["source"] != "builtin"}
        raise AssertionError(process.stdout)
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
                     or k in ("TYPO_AGENT_DIR", "TYPO_SESSION_DIR", "TYPO_OFFLINE"))},USERPROFILE=td,HOME=td,PI_CODING_AGENT_DIR=str(agent))
    package=agent/"pkgs"/"manifest"
    put(package,"package.json",{"pi":{"extensions":["actions/*.{js,ts,jsx}","!actions/@(unused|scratch).ts"],
        "prompts":["docs/**/*.md","!internal.md"],"skills":["guides"],"themes":["colors/*.json"]}})
    put(package,"actions/manifest.js",extension("from-manifest"))
    put(package,"actions/unused.ts","throw Error('manifest exclusion ignored')")
    put(package,"docs/nested/start.md","manifest prompt")
    put(package,"docs/nested/internal.md","hidden")
    put(package,"docs/.hidden/no.md","hidden")
    (package/"docs"/"loop").symlink_to(package/"docs",target_is_directory=True)
    put(package,"guides/selected/SKILL.md",skill("selected"))
    put(package,"guides/other/SKILL.md",skill("other"))
    conventional=agent/"pkgs"/"convention"
    put(conventional,"extensions/nested/index.js",extension("conventional-extension"))
    put(conventional,"prompts/hello.md","conventional prompt")
    put(conventional,"prompts/skipped.md","ignored")
    put(conventional,"prompts/.ignore","skipped.md\n")
    put(conventional,"skills/conventional/SKILL.md",skill("conventional"))
    put(agent,"settings.json",{"packages":[{"source":"pkgs/manifest","skills":["!guides/*","+guides/selected"]},"pkgs/convention"]})
    delta={"source":str(package),"autoload":False,"prompts":["-docs/nested/start.md"],
           "skills":["+guides/other"]}
    put(cwd,".pi/settings.json",{"packages":[delta]})
    base=commands("--no-approve")
    assert set(base)=={"from-manifest","conventional-extension","hello","start","skill:conventional","skill:selected"},base
    selected=base["skill:selected"]["sourceInfo"]
    assert selected["scope"]=="user" and selected["source"]=="pkgs/manifest" and selected["origin"]=="package"
    assert Path(selected["baseDir"]).samefile(package)
    trusted=commands("--approve")
    assert "start" not in trusted and "skill:other" in trusted and "skill:selected" in trusted,trusted
    assert trusted["skill:other"]["sourceInfo"]["scope"]=="project"
    # Full project overrides replace the matching user package.
    put(cwd,".pi/settings.json",{"packages":[{"source":str(package),"prompts":[],"extensions":[],"skills":[]}]})
    overridden=commands("--approve")
    assert set(overridden)=={"conventional-extension","hello","skill:conventional"},overridden
    explicit=commands("--no-approve","--no-extensions","--no-skills","--no-prompt-templates","-e",str(package))
    assert set(explicit)=={"from-manifest","start","skill:selected","skill:other"},explicit
    assert explicit["start"]["sourceInfo"]["source"]=="pkgs/manifest" and explicit["start"]["sourceInfo"]["origin"]=="package"
    assert explicit["from-manifest"]["sourceInfo"]["scope"]=="user"
    transient = cwd/"one-shot"
    shutil.copytree(package,transient,symlinks=True)
    cli=commands("--no-approve","--no-extensions","--no-skills","--no-prompt-templates","-e",str(transient))
    assert cli["from-manifest"]["sourceInfo"]["source"]=="cli" and cli["skill:other"]["sourceInfo"]["scope"]=="temporary"
    assert cli["start"]["sourceInfo"]["source"]==str(transient)
    colors = {}
    for line in Path(sys.argv[2]).read_text().splitlines():
        key=line.removeprefix("--").split(":")[0]
        if line.startswith("--") and not key.startswith("export"):
            colors[key]="#abcdef"
    put(package,"colors/nested-brand.json",{"name":"studio","colors":colors})
    put(cwd,"trace.jsonl",'{"type":"session","version":3,"id":"package-theme","cwd":"/tmp"}\n')
    result=subprocess.run([binary,"--export","trace.jsonl","out.html","--no-themes","-e",str(package),
                           "--use-theme","studio"],cwd=cwd,env=env,capture_output=True,text=True,timeout=15)
    assert result.returncode==0,result.stderr
    assert "--accent: #abcdef;" in (cwd/"out.html").read_text()
