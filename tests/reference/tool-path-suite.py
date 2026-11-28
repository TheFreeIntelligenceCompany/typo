#!/usr/bin/env python3
"""Compare Pi tool path resolution at the native and extension boundaries."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import runpy
import tempfile

HERE = Path(__file__).resolve().parent
SUITE = "packages/coding-agent/test/path-utils.test.ts"
sdk = runpy.run_path(str(HERE / "agent-sdk-suite.py"))
filesystem = runpy.run_path(str(HERE / "filesystem-tools.py"))

# Original line, input given to the tool, and file that must be selected.
# Lines with two inputs exercise both forms from the same upstream assertion.
ROWS = [
    (9, "~", "{home}"), (14, "~/Documents/file.txt", "{home}/Documents/file.txt"),
    (19, "~draft.md", "{work}/~draft.md"), (19, "@~draft.md", "{work}/~draft.md"),
    (24, "file\u00a0name.txt", "{work}/file name.txt"),
    (33, "{work}/absolute/path/file.txt", "{work}/absolute/path/file.txt"),
    (39, "relative/file.txt", "{work}/relative/file.txt"),
    (44, "~draft.md", "{work}/~draft.md"), (44, "@~draft.md", "{work}/~draft.md"),
    (71, "test-file.txt", "{work}/test-file.txt"),
    (79, "fileé.txt", "{work}/filee\u0301.txt"),
    (107, "Capture d'cran.txt", "{work}/Capture d’cran.txt"),
    (127, "Capture d'écran.txt", "{work}/Capture d’écran.txt"),
    (144, "Screenshot 2024 at 10.00.00 AM.png", "{work}/Screenshot 2024 at 10.00.00\u202fAM.png"),
    (159, "Screenshot 2025 at 10.00.00 am.png", "{work}/Screenshot 2025 at 10.00.00\u202fam.png"),
    (0, "{uri}/escaped%20name.txt", "{work}/escaped name.txt"),
    (0, "@{uri}/literal%2520.txt", "{work}/literal%20.txt"),
]


def markers(target):
    return "path-selected " + target


def native_calls(root):
    home = root.parent
    (home / "home-only-marker").write_text("home")
    replacements = {"work": str(root), "home": str(home), "uri": root.resolve().as_uri()}
    calls = []
    for line, given, target in ROWS:
        value = given.format(**replacements)
        if line == 9:
            calls.append(("ls", {"path": value}))
            continue
        file = Path(target.format(**replacements))
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(markers(target))
        calls.append(("read", {"path": value}))
    return calls


EXTENSION = r"""
import assert from 'node:assert/strict';
import fs from 'node:fs';
import {homedir} from 'node:os';
import path from 'node:path';
import {pathToFileURL} from 'node:url';
import {createReadTool, createWriteTool} from '@earendil-works/pi-coding-agent';

const cwd = process.cwd();
const expand = s => s.replaceAll('{work}', cwd).replaceAll('{home}', homedir())
    .replaceAll('{uri}', pathToFileURL(cwd).href);
const rows = ROWS;
const seen = [];
for (const [line, given, target] of rows) {
    const expected = path.normalize(expand(target));
    if (line !== 9) {
        fs.mkdirSync(path.dirname(expected), {recursive:true});
        fs.writeFileSync(expected, 'path-selected ' + target);
    }
    let observed;
    if (line > 44 || line === 0) {
        const tool = createReadTool(cwd, {operations: {
            access: async p => fs.promises.access(p),
            readFile: async p => { observed = p; return fs.promises.readFile(p); },
            detectImageMimeType: async () => undefined,
        }});
        const out = await tool.execute('read', {path:expand(given)});
        assert.equal(out.content[0].text, 'path-selected ' + target);
    } else {
        const tool = createWriteTool(cwd, {operations: {
            mkdir: async () => {}, writeFile: async p => { observed = p; },
        }});
        await tool.execute('write', {path:expand(given), content:'probe'});
    }
    // A normalization-insensitive filesystem can open the composed spelling directly.
    if (line === 79) assert.equal(observed.normalize('NFD'), expected.normalize('NFD'));
    else assert.equal(observed, expected);
    seen.push(line);
}
const writeFromUrl = createWriteTool(pathToFileURL(cwd).href, {operations: {
    mkdir: async () => {}, writeFile: async p => assert.equal(p, path.join(cwd, 'base.txt')),
}});
await writeFromUrl.execute('base', {path:'base.txt',content:'probe'});
await writeFromUrl.execute('url', {path:pathToFileURL(path.join(cwd, 'base.txt')).href,content:'probe'});
await assert.rejects(
    () => writeFromUrl.execute('bad', {path:pathToFileURL(cwd).href + '/bad%2Fpath',content:'probe'}),
    {code:'ERR_INVALID_FILE_URL_PATH'},
);
fs.writeFileSync('results.json', JSON.stringify(seen));
export default function() {}
"""


def check_binary(binary):
    data, _ = filesystem["run"](str(binary.resolve()), "path-utils", prepare_calls=native_calls)
    results = data["results"]
    assert len(results) == len(ROWS), results
    for idx, ((call_id, error, content, _), (line, given, expected)) in enumerate(zip(results, ROWS)):
        assert call_id == f"call{idx}" and not error, (line, given, results[idx])
        if line == 9:
            assert "home-only-marker" in content[0].splitlines(), results[idx]
        else:
            assert content == [markers(expected)], (line, results[idx])
    observed, _ = sdk["execute"](binary, EXTENSION.replace("= ROWS;", "= " + json.dumps(ROWS) + ";"), 45)
    assert observed == [r[0] for r in ROWS], observed


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    for arg in ("upstream", "pi", "rust"):
        ap.add_argument("--" + arg, required=True, type=Path)
    ap.add_argument("--write-report", action="store_true")
    args = ap.parse_args()
    upstream = args.upstream.resolve()
    suite = upstream / SUITE
    literals = sdk["literal_cases"](upstream, suite)
    assert {line for _, line in literals} == {r[0] for r in ROWS if r[0]}
    with tempfile.TemporaryDirectory() as tmp:
        rows = sdk["oracle"](upstream, suite, {"PATH": os.environ["PATH"], "HOME": tmp})
    assert [r["title"] for r in rows] == [t for t, _ in literals]
    assert all(r["status"] == "passed" for r in rows)
    for binary in (args.pi, args.rust):
        check_binary(binary)
        print(f"{binary.name}: {len(literals)} pinned path cases plus file-URL probes passed", flush=True)
    if args.write_report:
        import subprocess
        pin = subprocess.check_output(["git", "-C", upstream, "rev-parse", "HEAD"], text=True).strip()
        assert pin == "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
        argv = ["{python}", "tests/reference/tool-path-suite.py", "--upstream", "{upstream}",
                "--pi", "{pi}", "--rust", "{rust}"]
        record = {"suite": SUITE, "pin": pin, "argv": argv, "command": " ".join(argv),
                  "cases": [{"line": line, "title": title, "status": "verified",
                             "evidence": "tests/reference/tool-path-suite.py::native_calls and public tool factories"}
                            for title, line in literals], "generated_cases": []}
        label = "S" + hashlib.sha256(SUITE.encode()).hexdigest()[:10]
        (HERE / "upstream-suites" / (label + ".json")).write_text(json.dumps(record, indent=2) + "\n")
        print(label)


if __name__ == "__main__":
    main()
