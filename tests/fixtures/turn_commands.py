"""Check commands dispatched while a provider response is still open."""
import json
import os
import runpy
import sys
from pathlib import Path

reference = Path(__file__).resolve().parents[1] / "reference" / "interactive-turn-input.py"
sys.path.insert(0, str(reference.parent))
helpers = runpy.run_path(str(reference))
held_turn = helpers["held_turn"]
wait = helpers["wait"]

COMMANDS = r'''
import {appendFileSync} from "node:fs";
const log = value => appendFileSync(process.env.PI_TEST_STOPS, JSON.stringify(value) + "\n");
const text = message => {
    const content = message?.content;
    return typeof content === "string" ? content :
        content?.find?.(block => block.type === "text")?.text ?? content?.[0]?.text;
};
export default pi => pi.registerCommand("mark", {handler: async (_args, ctx) => {
    log({stage:"start", idle:ctx.isIdle(), draft:ctx.ui.getEditorText(),
         entries:ctx.sessionManager.getEntries().length});
    await ctx.waitForIdle();
    const branch = ctx.sessionManager.getBranch();
    const last = branch.filter(entry => entry.type === "message").at(-1);
    log({stage:"idle", idle:ctx.isIdle(), draft:ctx.ui.getEditorText(),
         entries:ctx.sessionManager.getEntries().length, sessionName:ctx.sessionManager.getSessionName(),
         role:last?.message?.role, text:text(last?.message)});
    pi.appendEntry("marker", {value:"mark-after-idle"});
    log({stage:"appended"});
    ctx.ui.notify("mark:appended");
}});
'''


def records(path):
    if not path.exists():
        return []
    result = []
    for line in path.read_text().splitlines():
        try:
            value = json.loads(line)
        except ValueError:
            continue
        if isinstance(value, dict):
            result.append(value)
    return result


def stage(path, name):
    return next((record for record in records(path) if record.get("stage") == name), None)


def check_live_command(exe, mode):
    with held_turn(exe, mode, extension_code=COMMANDS) as (term, server, stops):
        def visible(fragment):
            return any(fragment in row["text"] for row in term.screen.snapshot())

        os.write(term.master, b"/mark\r")
        assert wait(term, lambda: stage(stops, "start") is not None), "command never started"
        started = stage(stops, "start")
        assert started["idle"] is False, started
        assert server.release.is_set() is False

        os.write(term.master, b"/session\r")
        # A short fullscreen viewport scrolls the heading off the top. The
        # session fields demonstrate that the command ran while the turn was held.
        assert wait(term, lambda: visible("ID: ") and visible("Tools: 0 calls, 0 results")), term.screen.snapshot()
        assert server.release.is_set() is False

        os.write(term.master, b"/name live-turn\r")
        assert wait(term, lambda: visible("Session name set: live-turn")), "live /name did not render"
        assert server.release.is_set() is False

        os.write(term.master, b"VISIBLE_DRAFT")
        assert wait(term, lambda: visible("VISIBLE_DRAFT")), "draft did not appear"

        server.release.set()
        assert wait(term, lambda: stage(stops, "appended") is not None, 10), records(stops)
        assert wait(term, lambda: visible("mark:appended")), "command output did not render"
        assert wait(term, lambda: visible("VISIBLE_DRAFT")), "command erased the draft"
        idle = stage(stops, "idle")
        assert idle["idle"] is True, idle
        assert idle["role"] == "assistant", idle
        assert "END_STREAM" in (idle.get("text") or ""), idle
        assert idle["draft"] == "VISIBLE_DRAFT", idle
        assert idle["sessionName"] == "live-turn", idle
        assert server.requests == 1, server.prompts
        return (started["idle"], idle["idle"], idle["role"], idle["draft"], server.requests)


def check_alt_enter(exe, mode):
    with held_turn(exe, mode) as (term, server, stops):
        def visible(fragment):
            return any(fragment in row["text"] for row in term.screen.snapshot())

        os.write(term.master, b"/session\x1b[13;3u")
        assert wait(term, lambda: visible("Follow-up: /session")), "Alt+Enter was not queued"
        assert not visible("File: In-memory"), "Alt+Enter executed /session immediately"
        assert server.release.is_set() is False
        server.release.set()
        assert wait(term, lambda: server.requests == 2, 10), server.prompts
        assert server.prompts == ["initial", "/session"], server.prompts
        assert not visible("File: In-memory"), "queued /session was executed locally"
        return server.prompts


def check_mistyped(exe, mode):
    with held_turn(exe, mode) as (term, server, stops):
        def visible(fragment):
            return any(fragment in row["text"] for row in term.screen.snapshot())

        os.write(term.master, b"/modle\r")
        assert wait(term, lambda: visible("Did you mean /model?")), term.screen.snapshot()
        assert not visible("Read after this step"), "a mistyped command was queued"
        server.release.set()
        assert wait(term, lambda: stops.exists()), "the reply never ended"
        wait(term, lambda: server.requests > 1, 2)
        assert server.prompts == ["initial"], server.prompts


def check_input_dialog(exe, mode):
    extension = r"""
import {appendFileSync} from "node:fs";
export default pi => pi.registerCommand("asktest", {handler: async (_args, ctx) => {
    const value = await ctx.ui.input("TYPE_A_VALUE", "value");
    appendFileSync(process.env.PI_TEST_STOPS, JSON.stringify({stage: "resolved", value}) + "\n");
}});
"""
    with held_turn(exe, mode, extension_code=extension) as (term, server, stops):
        os.write(term.master, b"/asktest\r")
        assert wait(term, lambda: any("TYPE_A_VALUE" in row["text"] for row in term.screen.snapshot()))
        os.write(term.master, b"answer\r")
        assert wait(term, lambda: stage(stops, "resolved") is not None)
        assert stage(stops, "resolved")["value"] == "answer"
        assert not server.release.is_set() and server.requests == 1


def main(exe):
    failures = []
    for mode in ("regular", "fullscreen"):
        check_mistyped(exe, mode)
        print(f"{mode} mistyped command passed", flush=True)
        check_input_dialog(exe, mode)
        print(f"{mode} live input dialog passed", flush=True)
        observed = check_live_command(exe, mode)
        print(f"{mode} live command: {observed}", flush=True)
        if observed != (False, True, "assistant", "VISIBLE_DRAFT", 1):
            failures.append(f"{mode} live command: {observed}")
        observed = check_alt_enter(exe, mode)
        print(f"{mode} Alt+Enter: {observed}", flush=True)
        if observed != ["initial", "/session"]:
            failures.append(f"{mode} Alt+Enter: {observed}")
    if failures:
        raise SystemExit("\n".join(failures))


if __name__ == "__main__":
    main(str(Path(sys.argv[1]).resolve(strict=True)))
