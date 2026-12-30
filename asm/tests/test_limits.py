"""What a run refuses to do when a limit cannot be enforced or understood, and what it says when
the model cannot be reached; compared with the Rust executable."""
import json
import os
import subprocess

import turns
from support import same

UNREADABLE = ['{"permissionMode":5}', '{"permissionMode":true}', '{"permissionMode":["ask"]}', '{"permissionMode":{"a":1}}',
              '{"permissionMode":"ask"', '// c\n{"permissionMode":"ask",}', "[]", '{"permissionMode":"zz"}']
UNLIMITED = ["", '{"permissionMode":null}', '{"permissionMode":""}', "{}", '{"permissionMode":"unrestricted"}']


def settings(side, text):
    with open(f"{side.agent}/settings.json", "w") as file:
        file.write(text)


def said(side, done):
    """stderr, with the difference between asking first and refusing every tool taken out."""
    text = turns.plain(done.err.decode(), side)
    for old, new in (("Typo refuses every tool until", "Typo asks before every change until"),
                     ("then start Typo again", "then run /permissions reload or start Typo again")):
        text = text.replace(old, new)
    return text


def test_modes_that_cannot_be_read_are_reported(case):
    """Each broken settings file is named once, in the words of the Rust version. The prompt is
    a command that ends the run: Rust would try an unreachable server again and again."""
    ours, theirs = turns.sides(case, **turns.CLOSED)
    for text in UNREADABLE + UNLIMITED:
        for flags in ([], ["--permission-mode", "unrestricted"]):
            for mode in ([], ["--mode", "json"]):
                runs = []
                for side in (ours, theirs):
                    settings(side, text)
                    runs.append(said(side, side.run(*mode, "-ns", *flags, "-p", "/quit", input=b"")))
                same(*runs, f"{text} {flags} {mode}")
                assert text in UNLIMITED or flags or "every " in runs[0], (text, runs[0])


@turns.whole
def test_modes_that_cannot_be_read_stop_the_tools(case):
    """A settings file that may ask for a limit never lets a tool run, unless a flag lifts it."""
    ours, theirs = turns.sides(case)
    for text in UNREADABLE + UNLIMITED:
        for flags in ([], ["--permission-mode", "unrestricted"]):
            for side in (ours, theirs) if not flags or text == UNREADABLE[0] else (ours,):
                settings(side, text)
                made = f"{side.work}/made.txt"
                process = case.start(side.program, "-ns", "--mode", "json", *flags, "-p", turns.WRITE, env=side.env,
                                     cwd=side.work, stdin=subprocess.DEVNULL)
                ended = next(json.loads(line) for line in process.stdout if b'"tool_execution_end"' in line)
                process.kill()              # what the model makes of it does not matter
                said = process.communicate()[1]
                runs = text in UNLIMITED or bool(flags)
                same((os.path.exists(made), ended["isError"]), (runs, not runs), f"{side.name} {text} {flags} {said}")
                if runs:
                    os.remove(made)
                else:                       # an unknown mode is only explained at the start by Rust
                    assert b"Typo did not run `write`: " in said or b"unknown" in said, said


@turns.whole
def test_project_mode_that_cannot_be_read(case):
    """The settings of a trusted project count too; those of another one are not read."""
    for side in turns.sides(case):
        os.makedirs(f"{side.work}/.pi")
        with open(f"{side.work}/.pi/settings.json", "w") as file:
            file.write('{"permissionMode":5}')
        for flag, runs in (("--approve", False), ("--no-approve", True)):
            done = side.run("-ns", flag, "-p", turns.WRITE, input=b"")
            same(os.path.exists(f"{side.work}/made.txt"), runs, f"{side.name} {flag} {done}")


def test_spending_limit_is_not_ignored(case):
    """This build cannot count what a request costs, so it sends none under a limit."""
    side = turns.sides(case, **turns.CLOSED)[0]
    cases = [([], '{"sessionSpendLimit":5}', True), (["--spend-limit", "2.5"], "{}", True),
             (["--spend-limit", "0.01"], '{"sessionSpendLimit":null}', True), ([], '{"sessionSpendLimit":"lots"}', True),
             (["--spend-limit", "off"], '{"sessionSpendLimit":5}', False), ([], '{"sessionSpendLimit":null}', False),
             ([], "{}", False)]
    for flags, text, refused in cases:
        settings(side, text)
        for mode in ([], ["--mode", "json"]):
            before = side.sessions()
            done = side.run("-ns", *mode, *flags, "-p", "hello", input=b"")
            same(b"cannot enforce a spending limit" in done.err, refused, f"{flags} {text} {done}")
            same(done.code, 1, f"{flags} {text}")
            if refused:
                same(side.sessions(), before, "nothing is saved")
        rpc = turns.Rpc(side, "-ns", *flags)
        rpc.send(type="prompt", message="hello")
        rpc.until(lambda event: event["type"] == "agent_settled" or event.get("success") is False)
        same("spending limit" in json.dumps(rpc.lines), refused, f"rpc {flags} {text}")
        rpc.end()


def test_unreachable_server_in_words(case):
    """The provider by its name, the host without a password, and what to do."""
    addresses = ["http://127.0.0.1:9/v1", "http://user:secret-word@127.0.0.1:9/v1", "http://localhost:9?key=secret-word",
                 "http://a@b:secret-word@[::1]:9/v1", "http://0.0.0.0:9#secret-word", "http://nothing.invalid/v1",
                 "http://user:secret-word@nothing.invalid:9/v1", "http://127.0.0.1:9"]
    names = [None, "My Server", "a\u001b[31mb\u0085c\u007f", "\u0007"]
    problems = []
    sides = turns.sides(case, **turns.CLOSED)
    for provider in ("local", "openai", "ollama", "xai", "huggingface", "zai-coding-cn", "wandb"):
        for number, address in enumerate(addresses):
            if provider != "local" and number not in (0, 6):
                continue
            for name in names if number == 1 else [names[1] if number == 2 else None]:
                entry = {"baseUrl": address, "apiKey": "unused", "api": "openai-completions",
                         "models": [{"id": "small", "contextWindow": 60000, "maxTokens": 2000}]}
                if name is not None:
                    entry["name"] = name
                runs = []
                for side in sides:
                    side.env.update(no_proxy="*", NO_PROXY="*")
                    with open(f"{side.agent}/models.json", "w") as file:
                        json.dump({"providers": {provider: entry}}, file)
                    done = side.run("-ns", "--no-session", "--model", f"{provider}/small", "-p", "hello", input=b"")
                    runs.append((done.code, done.out.decode(), done.err.decode()))
                if runs[0] != runs[1]:
                    problems.append(f"{provider} {address} {name!r}\n  actual   {runs[0]}\n  expected {runs[1]}")
                assert "secret-word" not in runs[0][1] + runs[0][2], runs[0]
    assert not problems, "\n".join(problems)


def test_nul_in_an_rpc_command(case):
    """Nothing of a command with a NUL byte runs, and the next one does."""
    seen = []
    for side in turns.sides(case, **turns.CLOSED):
        rpc = turns.Rpc(side, "-ns")
        rpc.send(type="bash", id="1", command="touch made\0; echo rest")
        refused = rpc.until(lambda event: event.get("type") == "response")
        rpc.send(type="bash", id="2", command="echo fine")
        fine = rpc.until(lambda event: event.get("type") == "response")
        rpc.end()
        assert not os.path.exists(f"{side.work}/made"), side.name
        seen.append((refused, fine["data"]["output"]))
    same(*seen)


def test_terminal_says_that_tools_are_off(case):
    """The terminal names the broken file, and its footer does not claim that tools run."""
    side = turns.sides(case, **turns.CLOSED)[0]
    for text, words, footer in (('{"permissionMode":5}', "refuses every tool until it is", "tools off"),
                                ('{"sessionSpendLimit":5}', "cannot enforce a spending limit", "run freely")):
        settings(side, text)
        pane = case.terminal(f"cd {side.work} && HOME={side.home} {side.program} -ns")
        case.wait_screen(pane, footer)
        case.tmux("send-keys", "-t", pane, "hello", "Enter")
        case.wait_screen(pane, words)
        case.wait_screen(pane, footer)
