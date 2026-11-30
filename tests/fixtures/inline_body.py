"""Copy a curl `--config -` stream from stdin to stdout with the body inlined.

Typo passes request bodies over 32 KiB as `data-binary = "@<temp file>"` and
removes the file once curl exits, so a fake curl has to read it while running.
"""
import json
import pathlib
import sys

PREFIX = "data-binary = "

for line in sys.stdin.read().splitlines(keepends=True):
    if line.startswith(PREFIX):
        value = json.loads(line[len(PREFIX):])
        if value.startswith("@"):
            body = pathlib.Path(value[1:]).read_text(encoding="utf-8")
            line = PREFIX + json.dumps(body) + "\n"
    sys.stdout.write(line)
