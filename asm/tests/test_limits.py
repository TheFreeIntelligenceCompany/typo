"""What a run refuses to do when a limit cannot be enforced or understood, and what it says when
the model cannot be reached; compared with the Rust executable."""
import json
import os
import subprocess
import time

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
    """A limit on a model that costs nothing per token is said not to apply; one that
    cannot be read stops the run. Both programs do the same."""
    sides = turns.sides(case, **turns.CLOSED)
    cases = [([], '{"sessionSpendLimit":5}'), (["--spend-limit", "2.5"], "{}"),
             (["--spend-limit", "0.01"], '{"sessionSpendLimit":null}'), ([], '{"sessionSpendLimit":"lots"}'),
             (["--spend-limit", "off"], '{"sessionSpendLimit":5}'), ([], '{"sessionSpendLimit":null}'), ([], "{}")]
    for flags, text in cases:
        runs = []
        for side in sides:
            settings(side, text)
            done = side.run("-ns", "--no-session", *flags, "-p", "hello", input=b"")
            runs.append((done.code, done.out.decode(), turns.plain(done.err.decode(), side)))
        same(runs[0], runs[1], f"{flags} {text}")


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


def test_nul_in_a_configured_command(case):
    """A hook or credential command with a NUL byte does not run up to it."""
    for side in turns.sides(case, **turns.CLOSED):
        settings(side, json.dumps({"retry": {"enabled": False}, "hooks": {"UserPromptSubmit": [
            {"hooks": [{"type": "command", "command": "touch hook-ran\0 --only-if-whole"}]}]}}))
        done = side.run("-ns", "-p", "hello", input=b"")
        assert b"could not start: nul byte found in provided data" in done.err, (side.name, done)
        settings(side, json.dumps({"retry": {"enabled": False}}))
        with open(f"{side.agent}/models.json") as file:
            models = json.load(file)
        models["providers"]["local"]["apiKey"] = "!touch key-ran; echo k\0 x"
        with open(f"{side.agent}/models.json", "w") as file:
            json.dump(models, file)
        done = side.run("-ns", "-p", "hello", input=b"")
        assert b"Failed to resolve API key" in done.err, (side.name, done)
        same([name for name in os.listdir(side.work) if name.endswith("-ran")], [], side.name)


def test_piped_input_is_whole(case):
    """Input of any size is part of the prompt; input that cannot be read stops the run."""
    seen = []
    for side in turns.sides(case, **turns.CLOSED):
        long = b"y" * 17_000_000
        runs = [side.run("-ns", *arguments, input=long) for arguments in (["-p", "hello"], ["-p"], ["--mode", "json"])]
        prompts = []
        for path in side.sessions():
            with open(path) as file:
                entries = [json.loads(line) for line in file]
            prompts += [len(e["message"]["content"][0]["text"]) for e in entries
                        if e.get("message", {}).get("role") == "user"]
        kept = len(side.sessions())
        folder = os.open("/", os.O_RDONLY)
        refused = subprocess.run([side.program, "-ns", "-p", "hello"], stdin=folder, capture_output=True,
                                 env=side.env, cwd=side.work, timeout=60)
        os.close(folder)
        same(len(side.sessions()), kept, f"{side.name}: no turn without its input")
        seen.append(([run.code for run in runs], [run.err for run in runs], sorted(prompts),
                     refused.returncode, refused.stdout, refused.stderr))
    same(*seen)
    same(seen[0][2], [17_000_000, 17_000_000, 17_000_005], "the prompts")
    same(seen[0][3:], (1, b"", b"Is a directory (os error 21)\n"), "stdin is a folder")


SHELL_OUTPUT = [
    "seq 5000000", "head -c 30000000 /dev/zero | tr '\\0' x", "seq 3000", "yes a | head -2000", "yes a | head -2001",
    "head -c 60000 /dev/zero", "printf '\\0\\xff'", "printf '\\xef\\xbb\\xbfhi\\xe2\\x82'",
    "printf '\\033[31mred\\033[0m\\r\\nx\\ty\\001\\177'",
    "printf 'b\\033(B\\033[mn\\033(0|l\\033)Baf\\033X \\033]0;t\\ne\\xc2\\x9b31mz \\xc2\\xa0\\xef\\xbf\\xba\\xef\\xbc\\xa1 \\033(!'",
    "printf 'a\\033['; sleep 0.1; printf '31mb\\342'; sleep 0.1; printf '\\202\\254c'",
    "for i in $(seq 700); do printf '\\342\\202\\254%.0s' $(seq 99); done",
    "exit 3", "kill -9 $$", "(sleep 0.03; echo late) & echo now", "echo $GIT_EDITOR; hello"]


def test_output_of_an_rpc_command(case):
    """What a shell command printed: cleaned, its end when it is long, and the whole of it in a file."""
    seen = []
    for side in turns.sides(case, **turns.CLOSED):
        settings(side, json.dumps({"shellCommandPrefix": "hello() { echo from the prefix; }"}))
        side.env["TMPDIR"] = case.root
        rpc, answers = turns.Rpc(side, "-ns"), []
        for command in SHELL_OUTPUT:
            first = len(rpc.lines)
            data = rpc.ask("bash", command=command)["data"]
            told = "".join(e["delta"] for e in rpc.lines[first:] if e["type"] == "bash_execution_update")
            rpc.lines.clear()
            whole = None
            if "fullOutputPath" in data:
                with open(data["fullOutputPath"], newline="") as file:
                    whole = file.read()
                same(os.stat(data["fullOutputPath"]).st_mode & 0o777, 0o600, "the mode of the file")
                os.unlink(data["fullOutputPath"])
                data["fullOutputPath"] = "PATH"
                assert whole == told, f"{side.name} {command}: the file is not what the client was told"
            answers.append((command, data, len(told), hash(told)))
        kept = [{k: v for k, v in m.items() if k not in ("timestamp", "fullOutputPath")}
                for m in rpc.ask("get_messages")["data"]["messages"]]
        rpc.end()
        seen.append((answers, kept))
    for ours, theirs in zip(seen[0][0], seen[1][0]):
        assert ours == theirs, f"{ours[0]}\n  actual   {str(ours)[-600:]}\n  expected {str(theirs)[-600:]}"
    assert seen[0][1] == seen[1][1], "the messages differ"
    by_command = {command: data for command, data, *_ in seen[0][0]}
    assert by_command["seq 5000000"]["output"].endswith("\n4999999\n5000000"), "the end of the output"
    assert by_command["seq 3000"]["truncated"] and not by_command["yes a | head -2000"]["truncated"]


def test_background_writer_does_not_block_rpc(case):
    """A process that a command leaves behind may write for ever; abort_bash still ends it."""
    side = turns.sides(case, **turns.CLOSED)[0]
    side.env["TMPDIR"] = case.root
    rpc = turns.Rpc(side, "-ns")
    rpc.send(type="bash", id="run", command="while sleep 0.02; do echo y; done & echo up")
    rpc.until(lambda event: event.get("type") == "bash_execution_update")
    time.sleep(0.5)
    same(rpc.ask("get_state")["success"], True, "it answers meanwhile")
    rpc.send(type="abort_bash", id="stop")
    ended = rpc.until(lambda event: event.get("id") == "run" and event.get("type") == "response", 20)
    same(ended["data"]["cancelled"], True, "the command")
    same(rpc.end(), 0, "exit code")


def test_vault_values_in_shell_output(case):
    """What the user's own command prints reaches the model too, so vault values are taken out."""
    seen = []
    for side in turns.sides(case, **turns.CLOSED):
        added = side.run("secret", "set", "TOKEN", "--stdin", input=b"pass-word-1234")
        same(added.code, 0, repr(added))
        rpc = turns.Rpc(side, "-ns")
        shown = rpc.ask("bash", command="echo is pass-word-1234.")["data"]["output"]
        kept = rpc.ask("get_messages")["data"]["messages"][0]["output"]
        rpc.end()
        seen.append((shown, kept))
    same(*seen)
    same(seen[0][1], "is [secret TOKEN].\n", "the message")


def test_api_key_names_its_model(case):
    """--api-key never goes to the provider that a continued session used last."""
    refused = "--api-key requires a model to be specified via --model, --provider/--model, or --models\n"
    for side in turns.sides(case, **turns.CLOSED):
        side.run("-ns", "-p", "hello", input=b"")
        before = side.session()
        for arguments in (["hello"], [], ["--mode", "json", "hello"], ["--mode", "rpc"]):
            done = side.run("-ns", "-c", "--api-key", "KEYFROMFLAG", *(["-p"] if arguments[:1] != ["--mode"] else []),
                            *arguments, input=b"")
            same((done.code, done.out, done.err.decode()), (1, b"", refused), f"{side.name} {arguments}")
        same(side.session(), before, "the session")
        done = side.run("-ns", "-c", "-p", "--api-key", "KEYFROMFLAG", "--model", "small", "hello", input=b"")
        assert b"Could not reach" in done.err, done


def test_model_flags_without_a_prompt(case):
    """A model flag that is wrong, and what it says about models.json and --models."""
    lines = [["-p", "--model", "nosuch"], ["-c", "-p", "--model", "nosuch"], ["-p", "--provider", "local"],
             ["-p", "--api-key", "k"], ["--mode", "rpc", "--model", "nosuch"], ["--mode", "json", "--model", "nosuch"],
             ["-p", "--model", "odd/m", "hello"], ["-p", "--model", "odd/m"], ["--models", "zzz", "--print=1", "x"],
             ["-p", "--models", "zzz,*q:high,small:bogus", "x"], ["-p", "--models", "zzz", "--model", "small", "x"],
             ["-c", "-p", "--models", "zzz", "x"], ["-p", "--models", "zzz"]]
    problems, sides = [], turns.sides(case, **turns.CLOSED)
    for side in sides:
        side.run("-ns", "-p", "hello", input=b"")
        with open(f"{side.agent}/models.json") as file:
            models = json.load(file)
        models["providers"]["odd"] = {"baseUrl": "http://127.0.0.1:1/v1", "apiKey": "k", "api": "openai-completion",
                                      "models": [{"id": "m"}]}
        with open(f"{side.agent}/models.json", "w") as file:
            json.dump(models, file)
    for line in lines:
        ours, theirs = [side.run("-ns", *line, input=b"") for side in sides]
        if (ours.code, ours.out, ours.err) != (theirs.code, theirs.out, theirs.err):
            problems.append(f"{line}\n  actual   {ours}\n  expected {theirs}")
        assert ours.err, line
    for side in sides:
        with open(f"{side.agent}/models.json", "w") as file:
            file.write("{")
    ours, theirs = [side.run("-ns", "-p", "--model", "nosuch", input=b"").err.decode().replace(side.home, "HOME") for side in sides]
    if ours != theirs:
        problems.append(f"broken models.json\n  actual   {ours}\n  expected {theirs}")
    assert not problems, "\n".join(problems)


def test_switch_to_a_session_that_cannot_be(case):
    """A path that no session can have is refused, and the open session stays."""
    seen = []
    for side in turns.sides(case, **turns.CLOSED):
        side.put({"plain": "text\n"})
        rpc, answers = turns.Rpc(side, "-ns"), []
        opened = rpc.ask("get_state")["data"]["sessionFile"]
        for path in ("/proc/x/y", "n" * 3000, "n\0l", "plain/x", "file://host", "/dev/null", ""):
            answer = rpc.ask("switch_session", sessionPath=path)
            answers.append((answer["success"], answer["error"]))
            same(rpc.ask("get_state")["data"]["sessionFile"], opened, f"{side.name} after {path[:20]!r}")
        answers.append(rpc.ask("switch_session", sessionPath="new/deep/s.jsonl")["success"])
        rpc.end()
        seen.append(answers)
    same(*seen)
    assert not any(success for success, _ in seen[0][:-1]) and seen[0][-1], seen[0]


def test_state_without_a_model(case):
    """get_state answers a model object when there is no model to use."""
    seen = []
    for side in turns.sides(case, **turns.CLOSED):
        with open(f"{side.agent}/models.json", "w") as file:
            file.write("{}")
        rpc = turns.Rpc(side, "-ns")
        seen.append(json.dumps(rpc.ask("get_state")["data"]["model"]))
        rpc.end()
    same(*seen)
    assert '"id": "unknown"' in seen[0], seen[0]


def test_terminal_says_that_it_asks(case):
    """The terminal names the broken file, and its footer does not claim that tools run."""
    side = turns.sides(case, **turns.CLOSED)[0]
    settings(side, '{"permissionMode":5}')
    pane = case.terminal(f"cd {side.work} && HOME={side.home} {side.program} -ns")
    case.wait_screen(pane, "asks before every change")
    case.wait_screen(pane, "ask me first")
