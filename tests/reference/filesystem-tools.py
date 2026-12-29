#!/usr/bin/env python3
"""Compare built-in filesystem tools in Pi 1.0 and the Rust CLI.

Usage: python3 tests/reference/filesystem-tools.py PI_BINARY RUST_BINARY [scenario ...]
Both binary paths must be absolute. Each scenario runs one loopback-provider
turn in a fresh fixture directory for each binary and compares the tool
results (text, error flag, details) and the resulting filesystem state.
Upstream case sources: packages/coding-agent/test/tools.test.ts,
edit-tool-legacy-input.test.ts, file-mutation-queue.test.ts, path-utils.test.ts.
"""

import http.server
import json
import os
import pathlib
import stat
import subprocess
import sys
import tempfile
import threading


# The developer's own credentials and settings must not reach this script.
# `TYPO_AGENT_DIR` outranks `PI_CODING_AGENT_DIR` (`resources::agent_dir`) and `TYPO_OFFLINE` is
# honoured beside `PI_OFFLINE` (`resources::offline`), so both are dropped rather than pinned.
# Names are matched by shape, not listed: thirty key-shaped variables exist today. Tracked in #140.
def _inherited():
    return {k: v for k, v in os.environ.items()
            if not (k.endswith(("_API_KEY", "_AUTH_TOKEN", "_OAUTH_TOKEN", "_TOKEN",
                                "_CREDENTIALS", "_BASE_URL"))
                    or k.startswith(("AWS_", "GOOGLE_", "GCLOUD_", "VERTEX_", "AZURE_",
                                     "ANTHROPIC_", "OPENAI_", "CLAUDE_CODE_"))
                    or k in ("TYPO_AGENT_DIR", "TYPO_SESSION_DIR", "TYPO_OFFLINE"))}

TOOLS = "read,write,edit,ls,find,grep,bash"


def png_bytes():
    import base64

    return base64.b64decode(
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGNgYGD4DwABBAEAX+XDSwAAAABJRU5ErkJggg=="
    )


def setup(root: pathlib.Path, name: str):
    def w(rel, content, mode="w"):
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        if mode == "wb":
            path.write_bytes(content)
        else:
            path.write_text(content)

    if name.startswith("read-"):
        w("test.txt", "Hello, world!\nLine 2\nLine 3")
        w("offset.txt", "\n".join(f"Line {i}" for i in range(1, 101)))
        w("large.txt", "\n".join(f"Line {i}" for i in range(1, 2501)))
        w("bytes.txt", "\n".join(f"Line {i}: " + "x" * 200 for i in range(1, 501)))
        w("longline.txt", "x" * 60000 + "\nsecond\n")
        w("empty.txt", "")
        w("crlf.txt", "one\r\ntwo\r\n")
        w("binary.bin", b"a\xffb\xffc", "wb")
        w("image.txt", png_bytes(), "wb")
        w("notimage.png", "definitely not a png")
        w("real.txt", "symlink target\n")
        (root / "link.txt").symlink_to("real.txt")
        (root / "broken.txt").symlink_to("absent-target.txt")
        (root / "loop.txt").symlink_to("loop.txt")
        (root / "dir").mkdir(exist_ok=True)
        secret = root / "secret.txt"
        secret.write_text("secret\n")
        secret.chmod(0o000)
    elif name.startswith("write-"):
        w("existing.txt", "old content that is quite long\n")
        w("real.txt", "target\n")
        (root / "link.txt").symlink_to("real.txt")
        (root / "folder").mkdir(exist_ok=True)
    elif name.startswith("edit-"):
        w("edit.txt", "Hello, world!")
        w("multi.txt", "alpha\nbeta\ngamma\ndelta\n")
        w("gap.txt", "\n".join(f"line {i:03}" for i in range(1, 601)) + "\n")
        w("fuzzy.txt", "line one   \nline two  \nline three\n")
        w("quotes.txt", "console.log(\u2018hello\u2019);\nconst msg = \u201cHello World\u201d;\n")
        w("dashes.txt", "range: 1\u20135\nbreak\u2014here\n")
        w("nbsp.txt", "hello\u00a0world\n")
        w("dup.txt", "hello world   \nhello world\n")
        w("crlf.txt", "line one\r\nline two\r\nline three\r\n")
        w("bom.txt", "\ufefffirst\r\nsecond\r\nthird\r\n")
        w("mixed.txt", "hello\r\nworld\r\n---\r\nhello\nworld\n")
        ro = root / "readonly.txt"
        ro.write_text("hello\n")
        ro.chmod(0o444)
    elif name == "ls-collation":
        for entry in ["ä", "ö", "ü", "ß", "ø", "å", "æ", "œ", "ç", "ñ", "z", "a", "Ä", "Ö", "1", "_x", ".h", "Z", "é", "è"]:
            w(entry, "x")
    elif name.startswith("ls-"):
        w(".hidden-file", "secret")
        (root / ".hidden-dir").mkdir(exist_ok=True)
        w("b.txt", "b")
        w("A.txt", "a")
        (root / "sub").mkdir(exist_ok=True)
        for i in range(600):
            w(f"many/f{i:03}.txt", "x")
        (root / "realdir").mkdir(exist_ok=True)
        w("realdir/inner.txt", "inner")
        (root / "dirlink").symlink_to("realdir", target_is_directory=True)
        (root / "brokenlink").symlink_to("nope")
        locked = root / "locked"
        locked.mkdir(exist_ok=True)
        locked.chmod(0o000)
    elif name.startswith("find-3302-"):
        for file in ("some/parent/child/file.ext", "some/parent/child/test.spec.ts", "src/foo/bar/example.spec.ts"):
            w(file, "")
    elif name.startswith("find-3303-"):
        w("a/.gitignore", "ignored.txt\n")
        for file in ("a/ignored.txt", "a/kept.txt", "b/ignored.txt", "b/kept.txt", "root.txt"):
            w(file, "")
        if name == "find-3303-deep":
            w("a/deep/.gitignore", "secret.txt\n")
            for file in ("a/deep/ignored.txt", "a/deep/secret.txt", "a/deep/kept.txt"):
                w(file, "")
    elif name == "find-nested-repo":
        (root / ".git").mkdir()
        (root / "sub/.git").mkdir(parents=True)
        w(".gitignore", "ignored.txt\n")
        w("sub/.fdignore", "local.txt\n")
        for file in ("alpha.txt", "ignored.txt", "sub/ignored.txt", "sub/local.txt", "sub/match.txt"):
            w(file, "")
    elif name.startswith("find-"):
        w("visible.txt", "visible")
        w(".secret/hidden.txt", "hidden")
        w("ignored.txt", "ignored")
        w("kept.txt", "kept")
        w(".gitignore", "ignored.txt\n")
        w("sub/match.txt", "m")
        w("sub/other.rs", "r")
        w("UPPER.TXT", "u")
        for i in range(20):
            w(f"many/m{i:02}.txt", "x")
    elif name.startswith("grep-"):
        w("example.txt", "first line\nmatch line\nlast line")
        w("context.txt", "before\nmatch one\nafter\nmiddle\nmatch two\nafter two")
        w("mixed.rs", "Match in rust\n")
        w("long.txt", "match " + "y" * 600 + "\n")
        w("special.txt", "a+b (literal) match\n")
    elif name == "mutations-parallel":
        w("target.txt", "alpha\nbeta\ngamma\n")


CALLS = {
    "read-basic": [("read", {"path": "test.txt"})],
    "read-missing": [("read", {"path": "nonexistent.txt"})],
    "read-dir": [("read", {"path": "dir"})],
    "read-offset": [("read", {"path": "offset.txt", "offset": 51})],
    "read-limit": [("read", {"path": "offset.txt", "limit": 10})],
    "read-offset-limit": [("read", {"path": "offset.txt", "offset": 41, "limit": 20})],
    "read-offset-beyond": [("read", {"path": "test.txt", "offset": 100})],
    "read-truncate-lines": [("read", {"path": "large.txt"})],
    "read-truncate-bytes": [("read", {"path": "bytes.txt"})],
    "read-long-line": [("read", {"path": "longline.txt"})],
    "read-empty": [("read", {"path": "empty.txt"})],
    "read-crlf": [("read", {"path": "crlf.txt"})],
    "read-invalid-utf8": [("read", {"path": "binary.bin"})],
    "read-image": [("read", {"path": "image.txt"})],
    "read-not-image": [("read", {"path": "notimage.png"})],
    "read-symlink": [("read", {"path": "link.txt"})],
    "read-broken-symlink": [("read", {"path": "broken.txt"})],
    "read-loop": [("read", {"path": "loop.txt"})],
    "read-longname": [("read", {"path": "x" * 300})],
    "read-unreadable": [("read", {"path": "secret.txt"})],
    "read-at-prefix": [("read", {"path": "@test.txt"})],
    "write-basic": [("write", {"path": "new.txt", "content": "Test content"})],
    "write-nested": [("write", {"path": "nested/dir/test.txt", "content": "Nested content"})],
    "write-overwrite": [("write", {"path": "existing.txt", "content": "short"})],
    "write-dir": [("write", {"path": "folder", "content": "x"})],
    "write-symlink": [("write", {"path": "link.txt", "content": "via link\n"})],
    "write-empty": [("write", {"path": "empty-new.txt", "content": ""})],
    "write-unicode": [("write", {"path": "uni.txt", "content": "héllo \u2014 wörld\n"})],
    "edit-basic": [("edit", {"path": "edit.txt", "edits": [{"oldText": "world", "newText": "testing"}]})],
    "edit-notfound": [("edit", {"path": "edit.txt", "edits": [{"oldText": "nonexistent", "newText": "x"}]})],
    "edit-missing": [("edit", {"path": "missing.txt", "edits": [{"oldText": "hello", "newText": "world"}]})],
    "edit-duplicate": [("edit", {"path": "multi.txt", "edits": [{"oldText": "a", "newText": "x"}]})],
    "edit-multi": [("edit", {"path": "multi.txt", "edits": [{"oldText": "alpha\n", "newText": "ALPHA\n"}, {"oldText": "gamma\n", "newText": "GAMMA\n"}]})],
    "edit-gap-diff": [("edit", {"path": "gap.txt", "edits": [{"oldText": "line 100\n", "newText": "LINE 100\n"}, {"oldText": "line 300\n", "newText": "LINE 300\n"}, {"oldText": "line 500\n", "newText": "LINE 500\n"}]})],
    "edit-overlap": [("edit", {"path": "multi.txt", "edits": [{"oldText": "alpha\nbeta\n", "newText": "x\n"}, {"oldText": "beta\ngamma\n", "newText": "y\n"}]})],
    "edit-no-partial": [("edit", {"path": "multi.txt", "edits": [{"oldText": "alpha\n", "newText": "ALPHA\n"}, {"oldText": "missing\n", "newText": "M\n"}]})],
    "edit-empty-edits": [("edit", {"path": "edit.txt", "edits": []})],
    "edit-nochange": [("edit", {"path": "edit.txt", "edits": [{"oldText": "Hello", "newText": "Hello"}]})],
    "edit-fuzzy-ws": [("edit", {"path": "fuzzy.txt", "edits": [{"oldText": "line one\nline two\n", "newText": "replaced\n"}]})],
    "edit-fuzzy-quotes": [("edit", {"path": "quotes.txt", "edits": [{"oldText": "console.log('hello');", "newText": "console.log('world');"}]})],
    "edit-fuzzy-dash": [("edit", {"path": "dashes.txt", "edits": [{"oldText": "range: 1-5\nbreak-here", "newText": "range: 10-50\nbreak--here"}]})],
    "edit-fuzzy-nbsp": [("edit", {"path": "nbsp.txt", "edits": [{"oldText": "hello world", "newText": "hello universe"}]})],
    "edit-fuzzy-dup": [("edit", {"path": "dup.txt", "edits": [{"oldText": "hello world", "newText": "replaced"}]})],
    "edit-crlf": [("edit", {"path": "crlf.txt", "edits": [{"oldText": "line two\n", "newText": "replaced line\n"}]})],
    "edit-bom-crlf": [("edit", {"path": "bom.txt", "edits": [{"oldText": "second\n", "newText": "REPLACED\n"}]})],
    "edit-mixed-endings-dup": [("edit", {"path": "mixed.txt", "edits": [{"oldText": "hello\nworld\n", "newText": "replaced\n"}]})],
    "edit-readonly": [("edit", {"path": "readonly.txt", "edits": [{"oldText": "hello", "newText": "world"}]})],
    "edit-legacy": [("edit", {"path": "edit.txt", "oldText": "world", "newText": "testing"})],
    "edit-stringified": [("edit", {"path": "edit.txt", "edits": json.dumps([{"oldText": "world", "newText": "testing"}])})],
    "ls-collation": [("ls", {"path": "."})],
    "ls-basic": [("ls", {"path": "."})],
    "ls-empty": [("ls", {"path": "sub"})],
    "ls-missing": [("ls", {"path": "absent"})],
    "ls-notdir": [("ls", {"path": "b.txt"})],
    "ls-limit": [("ls", {"path": "many", "limit": 5})],
    "ls-symlink-dir": [("ls", {"path": "dirlink"})],
    "ls-unreadable": [("ls", {"path": "locked"})],
    "find-nested-repo": [("find", {"pattern": "sub/*.txt"}), ("find", {"pattern": "{alpha,beta}.txt"})],
    "find-basic": [("find", {"pattern": "**/*.txt", "path": "."})],
    "find-hidden": [("find", {"pattern": "**/*.txt", "path": ".secret"})],
    "find-subpattern": [("find", {"pattern": "sub/*.txt"})],
    "find-nomatch": [("find", {"pattern": "*.zzz"})],
    "find-glob-error": [("find", {"pattern": "["})],
    "find-flag-pattern": [("find", {"pattern": "--help"})],
    "find-limit": [("find", {"pattern": "many/*.txt", "limit": 5})],
    "find-case": [("find", {"pattern": "*.TXT"})],
    "grep-file": [("grep", {"pattern": "match", "path": "example.txt"})],
    "grep-context-limit": [("grep", {"pattern": "match", "path": "context.txt", "limit": 1, "context": 1})],
    "grep-dir": [("grep", {"pattern": "match", "path": "."})],
    "grep-ignorecase": [("grep", {"pattern": "match in rust", "path": ".", "ignoreCase": True})],
    "grep-literal": [("grep", {"pattern": "a+b (literal)", "path": "special.txt", "literal": True})],
    "grep-glob": [("grep", {"pattern": "match", "path": ".", "glob": "*.rs"})],
    "grep-nomatch": [("grep", {"pattern": "zzzznotfound", "path": "."})],
    "grep-missing": [("grep", {"pattern": "match", "path": "absent"})],
    "grep-long-line": [("grep", {"pattern": "match", "path": "long.txt"})],
    "mutations-parallel": [
        ("edit", {"path": "target.txt", "edits": [{"oldText": "alpha", "newText": "ALPHA"}]}),
        ("edit", {"path": "target.txt", "edits": [{"oldText": "beta", "newText": "BETA"}]}),
    ],
}

# Pi's #3302 and #3303 suites compare sets of paths; fd visits files in parallel.
CHILD = "some/parent/child/"
SPECS = [CHILD + "test.spec.ts", "src/foo/bar/example.spec.ts"]
SUBTREE = [CHILD + "file.ext", CHILD + "test.spec.ts"]
SIBLINGS = ["a/kept.txt", "b/ignored.txt", "b/kept.txt", "root.txt"]
FIND_REGRESSIONS = {
    "find-3302-basename": ("*.spec.ts", SPECS),
    "find-3302-subtree": ("some/parent/child/**", SUBTREE),
    "find-3302-leading": ("**/parent/child/*", SUBTREE),
    "find-3302-spec": ("src/**/*.spec.ts", ["src/foo/bar/example.spec.ts"]),
    "find-3303-flat": ("**/*.txt", SIBLINGS),
    "find-3303-deep": ("**/*.txt", ["a/deep/kept.txt", *SIBLINGS]),
}
for scenario, (pattern, _) in FIND_REGRESSIONS.items():
    CALLS[scenario] = [("find", {"pattern": pattern})]

SCENARIOS = list(CALLS)


def snapshot(root: pathlib.Path):
    state = {}
    for dirpath, dirnames, filenames in os.walk(root, onerror=lambda _e: None):
        for entry in sorted(dirnames + filenames):
            path = pathlib.Path(dirpath) / entry
            rel = str(path.relative_to(root))
            if rel.startswith("agent"):
                continue
            try:
                if path.is_symlink():
                    state[rel] = ("link", os.readlink(path))
                elif path.is_dir():
                    state[rel] = ("dir", oct(stat.S_IMODE(path.stat().st_mode)))
                elif path.is_file():
                    try:
                        data = path.read_bytes().hex()
                    except PermissionError:
                        data = "<unreadable>"
                    state[rel] = ("file", data, oct(stat.S_IMODE(path.stat().st_mode)))
            except OSError:
                state[rel] = ("error",)
        dirnames[:] = [d for d in dirnames if d != "agent"]
    return state


def run(binary, name, prepare_calls=None):
    with tempfile.TemporaryDirectory() as temporary:
        root = pathlib.Path(temporary) / "work"
        root.mkdir()
        agent = pathlib.Path(temporary) / "agent"
        agent.mkdir()
        if prepare_calls is None:
            setup(root, name)
            calls = CALLS[name]
        else:
            calls = prepare_calls(root)
        before = snapshot(root)
        requests = []

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                requests.append(request)
                if len(requests) == 1:
                    tool_calls = [
                        {
                            "index": i,
                            "id": f"call{i}",
                            "type": "function",
                            "function": {"name": tool, "arguments": json.dumps(args)},
                        }
                        for i, (tool, args) in enumerate(calls)
                    ]
                    message = {"role": "assistant", "content": None, "tool_calls": tool_calls}
                    finish = "tool_calls"
                else:
                    message = {"role": "assistant", "content": "done"}
                    finish = "stop"
                body = json.dumps({"choices": [{"delta": message, "finish_reason": finish}]}).encode()
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.end_headers()
                self.wfile.write(b"data: " + body + b"\n\n")

            def log_message(self, *_args):
                pass

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            model = {"providers": {"local": {
                "api": "openai-completions",
                "baseUrl": f"http://127.0.0.1:{server.server_port}/v1",
                "apiKey": "fixture",
                "models": [{"id": "test", "contextWindow": 100000, "maxTokens": 1024}],
            }}}
            (agent / "models.json").write_text(json.dumps(model))
            # Seed the same fd/rg the installed Pi uses so find/grep do not
            # depend on a network download in either binary.
            import shutil

            (agent / "bin").mkdir(exist_ok=True)
            for tool in ("fd", "rg"):
                source = pathlib.Path.home() / ".pi" / "agent" / "bin" / tool
                if not source.exists():
                    found = shutil.which(tool)
                    source = pathlib.Path(found) if found else source
                if source.exists():
                    shutil.copy(source, agent / "bin" / tool)
            env = dict(_inherited(), HOME=temporary, PI_CODING_AGENT_DIR=str(agent),
                       PI_OFFLINE="1", PI_SKIP_VERSION_CHECK="1")
            process = subprocess.run(
                [binary, "--mode", "json", "--no-session", "--provider", "local",
                 "--model", "test", "--tools", TOOLS, "hello"],
                cwd=root, env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=30)
        finally:
            server.shutdown()
        after = snapshot(root)
        changed = {k: v for k, v in after.items() if before.get(k) != v}
        added = {k: v for k, v in after.items() if k not in before}
        events = [json.loads(line) for line in process.stdout.splitlines() if line.strip("{")]
        results = []
        for event in events:
            if event.get("type") != "message_end":
                continue
            message = event.get("message", {})
            if message.get("role") != "toolResult":
                continue
            content = []
            for block in message.get("content", []):
                if block.get("type") == "text":
                    content.append(block.get("text", ""))
                else:
                    content.append(f"<{block.get('type')}:{block.get('mimeType')}:{len(block.get('data') or '')}>")
            details = message.get("details")
            results.append((message.get("toolCallId"), message.get("isError"), content, details))
        if name in FIND_REGRESSIONS:
            assert len(results) == 1, (name, results, process.stderr)
            tool_id, failed, content, details = results[0]
            assert not failed and len(content) == 1, results
            files = sorted(content[0].splitlines())
            assert files == sorted(FIND_REGRESSIONS[name][1]), (name, files)
            results = [(tool_id, failed, files, details)]
        physical = str(root.resolve())
        text = json.dumps({"results": results, "added": added, "changed": changed}, sort_keys=True, default=str)
        text = text.replace(physical, "<root>").replace(str(root), "<root>")
        return json.loads(text), process.stderr


def main():
    pi_binary, rust_binary = sys.argv[1], sys.argv[2]
    selected = sys.argv[3:] or SCENARIOS
    failures = 0
    for name in selected:
        try:
            pi, pi_err = run(pi_binary, name)
        except Exception as error:  # noqa: BLE001
            print(f"ERROR {name} pi: {error}")
            failures += 1
            continue
        try:
            rust, rust_err = run(rust_binary, name)
        except Exception as error:  # noqa: BLE001
            print(f"ERROR {name} rust: {error}")
            failures += 1
            continue
        if pi == rust:
            print(f"MATCH {name}")
        else:
            failures += 1
            print(f"DIFF {name}")
            print(f"  pi:   {json.dumps(pi)[:2000]}")
            print(f"  rust: {json.dumps(rust)[:2000]}")
            if pi_err.strip():
                print(f"  pi stderr: {pi_err[:500]}")
            if rust_err.strip():
                print(f"  rust stderr: {rust_err[:500]}")
    print(f"{len(selected) - failures}/{len(selected)} matched")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
