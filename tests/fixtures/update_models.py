"""Refresh authenticated Radius catalogs on demand, with one local HTTP stand-in."""
import json
import os
import pathlib
import subprocess
import sys
import tempfile

with tempfile.TemporaryDirectory() as name:
    root=pathlib.Path(name)
    env=dict(HOME=name,PI_CODING_AGENT_DIR=name,PATH=name+os.pathsep+os.environ["PATH"])
    curl=root/"curl"
    curl.write_text("""#!/usr/bin/env python3
import json,pathlib,sys,os
root=pathlib.Path(os.environ["HOME"])
url=sys.argv[-1]
cfg=sys.stdin.read()
if url=="https://pi.dev/api/models/providers/groq?types=chat%2Cimage%2Cclassifier":
    assert "groq-key" not in cfg and "local-only" not in cfg
    requests=root/"catalog-requests"
    with requests.open("a") as count: count.write("request\\n")
    if (root/"error").exists():
        assert "If-None-Match: groq-cache" in cfg
        sys.stdout.write("HTTP/1.1 304 Not Modified\\r\\n\\r\\n")
    else:
        sys.stdout.write("HTTP/1.1 200 OK\\r\\nETag: groq-cache\\r\\nLast-Modified: Fri, 02 Oct 2026 00:00:00 GMT\\r\\n\\r\\n")
        print(json.dumps([{"id":"fresh"}]))
    sys.exit()
assert url=="https://team.invalid/v1/config" and "Bearer local-only" in cfg
if (root/"error").exists(): sys.exit(22)
print(json.dumps({"baseUrl":"https://team.invalid/v1","models":[{"id":"fast","name":"Fast","input":["text"],"reasoning":False,"cost":{},"contextWindow":16384,"maxTokens":2048}]}))
""")
    curl.chmod(0o700)
    (root/"models.json").write_text(json.dumps({"providers":{"team":{"baseUrl":"https://team.invalid/v1","oauth":"radius"}}}))
    (root/"auth.json").write_text(json.dumps({"team":{"type":"api_key","key":"local-only"},
        "groq":{"type":"api_key","key":"groq-key"}}))
    def update(): return subprocess.run([sys.argv[1],"update","--models"],env=env,cwd=root,capture_output=True,text=True,timeout=25)
    run=update()
    assert run.returncode==0 and "Model catalogs refreshed" in run.stdout,(run.stdout,run.stderr)
    path=root/"models-store.json"
    saved=json.loads(path.read_bytes())
    assert saved["team"]["models"][0]["id"]=="fast"
    assert saved["groq"]["models"][0]["id"]=="fresh"
    (root/"error").touch()
    run=update()
    assert run.returncode!=0 and "team:" in run.stderr,(run.stdout,run.stderr)
    current=json.loads(path.read_bytes())
    assert current["team"]==saved["team"]
    assert current["groq"]["models"]==saved["groq"]["models"]
    assert current["groq"]["etag"]=="groq-cache"
    assert (root/"catalog-requests").read_text()=="request\nrequest\n"
