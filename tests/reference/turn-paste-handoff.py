"""Compare large-paste rendering, undo and submitted text across a turn boundary."""
import argparse
import json
import os
from pathlib import Path
import runpy

fixture = runpy.run_path(str(Path(__file__).with_name("interactive-turn-input.py")))


def paste(byte, count):
    return b"\x1b[200~" + byte * count + b"\x1b[201~"


def observe(executable, mode):
    with fixture["held_turn"](executable, mode) as (term, server, stops):
        def visible(fragment):
            return any(fragment in row["text"] for row in term.screen.snapshot())

        def wait(predicate):
            return fixture["wait"](term, predicate, 12)

        os.write(term.master, paste(b"a", 1001))
        assert wait(lambda: visible("[paste #1 1001 chars]")), "first paste missing during turn"
        server.release.set()
        assert wait(stops.exists), "extension did not observe agent_end"
        os.write(term.master, b"\x01" + paste(b"b", 1002))
        markers = wait(lambda: visible("[paste #2 1002 chars][paste #1 1001 chars]"))
        literal = visible("a" * 24)
        os.write(term.master, b"\x05\x7f\x1f\r")
        assert wait(lambda: len(server.prompts) == 2), "second prompt never reached provider"
        return {"markers": markers, "literal": literal,
                "provider_text_after_undo": server.last_prompt == "b" * 1002 + "a" * 1001}


def check_undo_after_settlement(executable, mode):
    with fixture["held_turn"](executable, mode) as (term, server, stops):
        def wait(predicate):
            return fixture["wait"](term, predicate, 12)

        os.write(term.master, b"keep" + paste(b"c", 1003))
        assert wait(lambda: any("keep[paste #1 1003 chars]" in row["text"]
                                for row in term.screen.snapshot()))
        server.release.set()
        assert wait(stops.exists), "turn never settled"
        os.write(term.master, b"\x1f!\r")
        assert wait(lambda: len(server.prompts) == 2), "undo result never reached provider"
        return server.last_prompt == "keep!"


def check_paste_with_restored_queue(executable, mode):
    with fixture["held_turn"](executable, mode) as (term, server, stops):
        def wait(predicate):
            return fixture["wait"](term, predicate, 12)

        def visible(fragment):
            return any(fragment in row["text"] for row in term.screen.snapshot())

        os.write(term.master, b"steer-one\r")
        assert wait(lambda: visible("Steering: steer-one"))
        os.write(term.master, b"prefix " + paste(b"u", 1001))
        assert wait(lambda: visible("prefix [paste #1 1001 chars]"))
        os.write(term.master, b"\x1b")
        assert wait(stops.exists), "Escape did not settle the held turn"
        server.release.set()
        os.write(term.master, b"!\r")
        assert wait(lambda: len(server.prompts) == 2)
        return server.last_prompt == "steer-one\n\nprefix [paste #1 1001 chars]!"


def check_extension_paste(executable, mode):
    extension = """export default pi => {
        pi.on("agent_end", (_event, ctx) => ctx.ui.pasteToEditor("e".repeat(1001)));
    };"""
    with fixture["held_turn"](executable, mode, extension_code=extension) as (term, server, stops):
        def wait(predicate):
            return fixture["wait"](term, predicate, 12)

        def visible(fragment):
            return any(fragment in row["text"] for row in term.screen.snapshot())

        os.write(term.master, b"prefix")
        assert wait(lambda: visible("prefix"))
        server.release.set()
        assert wait(stops.exists)
        marker = wait(lambda: visible("prefix[paste #1 1001 chars]"))
        os.write(term.master, b"\r")
        assert wait(lambda: len(server.prompts) == 2)
        return marker and server.last_prompt == "prefix" + "e" * 1001


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    parser.add_argument("candidate", type=Path)
    args = parser.parse_args()
    expected = {"markers": True, "literal": False, "provider_text_after_undo": True,
                "undo_busy_paste": True, "restored_queue_text": True, "extension_paste": True}
    matches = True
    for mode in ("regular", "fullscreen"):
        for name, path in (("Pi", args.reference), ("Rust", args.candidate)):
            result = observe(path.resolve(strict=True), mode)
            result["undo_busy_paste"] = check_undo_after_settlement(path.resolve(strict=True), mode)
            result["restored_queue_text"] = check_paste_with_restored_queue(path.resolve(strict=True), mode)
            result["extension_paste"] = check_extension_paste(path.resolve(strict=True), mode)
            print(mode, name, json.dumps(result), flush=True)
            matches &= result == expected
    return 0 if matches else 1


if __name__ == "__main__":
    raise SystemExit(main())
