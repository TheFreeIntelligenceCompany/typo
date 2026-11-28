"""Native terminal-decoding evidence for the pinned decodePrintableKey case.

`decodePrintableKey` is intentionally not exported from `@earendil-works/pi-tui`
(upstream `packages/tui/src/index.ts` keeps it internal), so the public extension
replay cannot execute that case.  This fixture drives the production terminal
reader in a real PTY instead:

    xterm modifyOtherKeys shift+e   ESC [ 27 ; 2 ; 69 ~   -> E
    xterm modifyOtherKeys shift+ä   ESC [ 27 ; 2 ; 196 ~  -> Ä
    xterm modifyOtherKeys shift+sp  ESC [ 27 ; 2 ; 32 ~   -> a space
    xterm modifyOtherKeys shift+ret ESC [ 27 ; 2 ; 13 ~   -> a newline
    xterm modifyOtherKeys ctrl+shift+e (not printable)    -> ignored

The five sequences are typed inside a draft around plain characters; the
provider request must contain exactly the decoded text.  This exercises the
bytes -> stdin reassembly -> terminal decoder -> editor -> request path for
the upstream "should decode printable xterm modifyOtherKeys sequences" case.
The three printable outcomes are verified.  Shift+return and the ignored
ctrl+shift+e sequence both have an expected `undefined` helper return; the
fixture proves the editor takes its Newline path / contributes no draft text,
but the internal helper's exact return is not observable, so both are reported
as blocked rather than inferred.
"""

import fcntl
import json
import os
import pathlib
import pty
import select
import struct
import subprocess
import sys
import tempfile
import termios
import time

SEQUENCES = (
    (b"\x1b[27;2;69~", "E"),       # shift+e
    (b"\x1b[27;2;196~", "\u00c4"),  # shift+ä
    (b"\x1b[27;2;32~", " "),        # shift+space
    (b"\x1b[27;2;13~", "\n"),       # shift+enter
)
IGNORED = b"\x1b[27;6;69~"         # ctrl+shift+e is not printable


def main(binary: str) -> int:
    with tempfile.TemporaryDirectory() as tmp:
        root = pathlib.Path(tmp)
        curl = root / "curl"
        curl.write_text(
            "#!/bin/sh\n"
            "cat > request\n"
            "printf 'data: {\"choices\":[{\"delta\":{\"content\":\"fixture answer\"},"
            "\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":1,"
            "\"completion_tokens\":1}}\\n\\n'\n"
        )
        curl.chmod(0o700)
        env = dict(
            PATH=tmp + os.pathsep + os.environ["PATH"],
            HOME=tmp,
            PI_CODING_AGENT_DIR=tmp,
            OPENROUTER_API_KEY="fixture",
            PI_OFFLINE="1",
            NO_COLOR="1",
            FORCE_COLOR="0",
        )
        (root / "models.json").write_text(
            json.dumps(
                {
                    "providers": {
                        "fixture": {
                            "api": "openai-completions",
                            "apiKey": "dummy",
                            "baseUrl": "https://fixture.invalid",
                            "models": [{"id": "production"}],
                        }
                    }
                }
            )
        )
        (root / "settings.json").write_text(
            json.dumps({"defaultProvider": "fixture", "defaultModel": "production"})
        )
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
        proc = subprocess.Popen(
            [binary, "--no-session", "--tui-mode", "regular"],
            env=env,
            cwd=tmp,
            stdin=slave,
            stdout=slave,
            stderr=slave,
        )
        output = bytearray()

        def until(marker: bytes, timeout: float = 20.0) -> bytes:
            deadline = time.time() + timeout
            while marker not in output:
                remaining = deadline - time.time()
                assert remaining > 0, (marker, bytes(output))
                if select.select([master], [], [], remaining)[0]:
                    output.extend(os.read(master, 16384))
            return bytes(output)

        try:
            until(b"\x1b[7m \x1b[0m")
            time.sleep(0.2)
            draft = bytearray(b"x")
            for sequence, text in SEQUENCES:
                draft.extend(sequence)
                draft.extend(b"y")
            draft.extend(IGNORED)
            draft.extend(b"z\r")
            os.write(master, bytes(draft))
            until(b"fixture answer")
            line = (root / "request").read_text().splitlines()[-1]
            payload = json.loads(json.loads(line.removeprefix("data-binary = ")))
            observed = payload["messages"][-1]["content"][0]["text"]
            expected = "x" + "E" + "y" + "\u00c4" + "y" + " " + "y" + "\n" + "y" + "z"
            assert observed == expected, {
                "expected": expected,
                "observed": observed,
                "output_tail": bytes(output[-2000:]).decode("utf-8", "replace"),
            }
            # Sequence fragments must never survive as draft text.
            for fragment in ("[27;2;69~", "27;2;196~", "27;2;13~", "27;6;69~"):
                assert fragment not in observed, (fragment, observed)
            results = os.environ.get("PI_KEY_DECODING_RESULTS")
            if results:
                pathlib.Path(results).write_text(json.dumps({
                    "expected": expected,
                    "observed": observed,
                    "sequences": [
                        {"sequence": sequence.decode("ascii"), "text": text}
                        for sequence, text in SEQUENCES
                    ],
                    "ignored": IGNORED.decode("ascii"),
                    "fragments_absent": True,
                }))
            assert proc.poll() is None
            os.write(master, b"\x04")  # Ctrl+D exits the empty editor
            assert proc.wait(timeout=10) == 0
            return 0
        finally:
            proc.kill()
            proc.wait()
            os.close(slave)
            os.close(master)


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1]))
