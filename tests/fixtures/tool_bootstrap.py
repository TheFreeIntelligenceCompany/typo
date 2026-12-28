#!/usr/bin/env python3
"""Interactive startup must provision fd/rg before accepting input.

Uses a fake curl that serves two local tar archives, then runs the binary on a
real PTY with no model configured and no fd/rg on PATH.
"""
import io
import os
import pathlib
import pty
import shutil
import select
import subprocess
import sys
import tarfile
import tempfile
import time

CURL = r"""#!/bin/sh
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
out=
url=
prev=
for arg in "$@"; do
    if [ "$prev" = "--output" ]; then out=$arg; fi
    case "$arg" in
        */releases/latest) url=$arg ;;
        */releases/download/*) url=$arg ;;
    esac
    prev=$arg
done
if [ -n "$url" ]; then
    case "$url" in
        */releases/latest)
            printf 'HTTP/1.1 302 Found\r\nLocation: http://fixture/sharkdp/fd/releases/tag/v9.9.9\r\n\r\n'
            printf '302'
            ;;
        */releases/download/*)
            case "$url" in
                *ripgrep*) cp "$root/archives/rg.tar.gz" "$out" ;;
                *) cp "$root/archives/fd.tar.gz" "$out" ;;
            esac
            printf '200'
            ;;
    esac
    exit 0
fi
cat >/dev/null
printf 'data: %s\n\n' '{"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]}'
"""

FD = """#!/bin/sh
path=
prev=
for arg in "$@"; do
    path=$arg
done
/usr/bin/find "$path" -type f 2>/dev/null
"""

RG = """#!/bin/sh
exit 1
"""


def archive(path, binary, script):
    data = script.encode()
    with tarfile.open(path, "w:gz") as tar:
        info = tarfile.TarInfo(f"{binary}-stub/{binary}")
        info.size = len(data)
        info.mode = 0o755
        tar.addfile(info, io.BytesIO(data))


def main():
    binary = sys.argv[1]
    with tempfile.TemporaryDirectory() as temp:
        root = pathlib.Path(temp)
        (root / "archives").mkdir()
        (root / "agent").mkdir()
        (root / "project").mkdir()
        (root / "home").mkdir()
        for name in ("cat", "cp", "dirname", "gzip", "tar"):
            (root / name).symlink_to(shutil.which(name))
        curl = root / "curl"
        curl.write_text(CURL)
        curl.chmod(0o755)
        archive(root / "archives" / "fd.tar.gz", "fd", FD)
        archive(root / "archives" / "rg.tar.gz", "rg", RG)

        master, slave = pty.openpty()
        env = dict(
            # The developer's own credentials and settings must not reach this fixture.
            # `TYPO_AGENT_DIR` outranks the `PI_CODING_AGENT_DIR` set here (`resources::agent_dir`)
            # and `TYPO_OFFLINE` is honoured beside `PI_OFFLINE` (`resources::offline`), so both are
            # dropped rather than pinned: a case may set its own agent dir, and pinning overrode it.
            # Names are matched by shape, not listed: thirty key-shaped variables exist today.
            {k: v for k, v in os.environ.items()
                     if not (k.endswith(("_API_KEY", "_AUTH_TOKEN", "_OAUTH_TOKEN", "_TOKEN",
                                         "_CREDENTIALS", "_BASE_URL"))
                             or k.startswith(("AWS_", "GOOGLE_", "GCLOUD_", "VERTEX_", "AZURE_",
                                              "ANTHROPIC_", "OPENAI_", "CLAUDE_CODE_"))
                             or k in ("TYPO_AGENT_DIR", "TYPO_SESSION_DIR", "TYPO_OFFLINE"))},
            USERPROFILE=str(root / "home"),
            PI_CODING_AGENT_DIR=str(root / "agent"),
            HOME=str(root / "home"),
            PATH=str(root),
            PI_SKIP_VERSION_CHECK="1",
        )
        for key in ("PI_OFFLINE", "OPENROUTER_API_KEY"):
            env.pop(key, None)
        proc = subprocess.Popen(
            [binary, "--no-session"],
            env=env,
            cwd=root / "project",
            stdin=slave,
            stdout=slave,
            stderr=slave,
        )
        os.close(slave)
        output = bytearray()
        deadline = time.monotonic() + 30
        # The install runs behind the prompt and prints nothing over it.
        installed = [root / "agent" / "bin" / name for name in ("fd", "rg")]
        try:
            while not all(path.is_file() for path in installed):
                remaining = deadline - time.monotonic()
                if remaining <= 0 or proc.poll() is not None:
                    break
                if select.select([master], [], [], min(remaining, 0.5))[0]:
                    try:
                        output.extend(os.read(master, 8192))
                    except OSError:
                        break
            # Give the event loop a moment to draw the prompt, then quit.
            time.sleep(0.3)
            try:
                os.write(master, b"/quit\r")
            except OSError:
                pass
            quit_deadline = time.monotonic() + 5
            while proc.poll() is None and time.monotonic() < quit_deadline:
                if select.select([master], [], [], 0.2)[0]:
                    try:
                        output.extend(os.read(master, 8192))
                    except OSError:
                        break
        finally:
            if proc.poll() is None:
                proc.kill()
            proc.wait(timeout=5)
            os.close(master)

        text = bytes(output)
        assert b"Downloading" not in text, text[-4000:]
        for name in ("fd", "rg"):
            path = root / "agent" / "bin" / name
            assert path.is_file() and os.access(path, os.X_OK), path


if __name__ == "__main__":
    main()
