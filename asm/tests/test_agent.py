"""The agent module against the Rust executable.

build/agent (tests/agent.asm) calls the module without the session startup, so these tests
do not depend on the session, provider or tool modules. The system prompt is compared with
the one the Rust executable writes into its session file; the request that file belongs to
goes to a closed local port, so no provider is involved. Turns with a model are not tested
here.
"""
import glob
import json
import os
import time

from support import ASM, Skip, same

AGENT = f"{ASM}/build/agent"
# Rust writes the session, then fails to connect. Nothing listens on port 1.
CLOSED = {"providers": {"closed": {"baseUrl": "http://127.0.0.1:1/v1", "apiKey": "none",
                                   "api": "openai-completions", "models": [{"id": "m1"}]}}}
NO_PROXY = {"HTTPS_PROXY": "", "https_proxy": "", "HTTP_PROXY": "", "http_proxy": ""}


def configure(c):
    agent_dir = f"{c.home}/.typo/agent"
    os.makedirs(agent_dir, exist_ok=True)
    with open(f"{agent_dir}/models.json", "w") as file:
        json.dump(CLOSED, file)
    with open(f"{agent_dir}/settings.json", "w") as file:
        json.dump({"retry": {"enabled": False}}, file)
    return agent_dir


def rust_system(c, options, cwd=None):
    c.rust("--mode", "json", *options, "hi", env=NO_PROXY, cwd=cwd)
    files = glob.glob(f"{c.home}/.typo/agent/sessions/**/*.jsonl", recursive=True)
    assert len(files) == 1, files
    with open(files[0]) as file:
        for line in file:
            message = json.loads(line).get("message", {})
            if message.get("role") == "system":
                return message
    raise AssertionError("the Rust session has no system message")


def compare_prompt(c, *options, skills=False, cwd=None):
    """The skills section needs the packages module, so only test_prompt_skills asks for it."""
    expected = rust_system(c, options, cwd)["sections"]
    done = c.run(AGENT, "sections", *options, cwd=cwd)
    assert done.code == 0, done
    actual = json.loads(done.out)
    if not skills:
        expected.pop("skills", None)
        actual.pop("skills", None)
    elif "skills" not in actual:
        raise Skip("the packages module (pkg_skills) lists no skills in this build")
    for name in sorted(set(expected) | set(actual)):
        same(actual.get(name), expected.get(name), f"section {name}")
    same(list(actual), list(expected), "section order")


def test_describe(c):
    expected, actual = c.rust("--describe"), c.typo("--describe")
    assert actual.code == 0, actual
    same(actual.out, expected.out, "--describe")


def test_prompt_default(c):
    configure(c)
    compare_prompt(c)


def test_prompt_context_files(c):
    agent_dir = configure(c)
    with open(f"{agent_dir}/AGENTS.md", "w") as file:
        file.write("Global rule.\n")
    c.write("AGENTS.md", "Project rule.\n")
    c.write("sub/CLAUDE.md", "Nested rule.\n")
    compare_prompt(c)


def test_prompt_parent_folders(c):
    configure(c)
    c.write("AGENTS.md", "Outer rule.\n")
    c.write("sub/CLAUDE.md", "Inner rule.\n")
    c.write("sub/deep/x", "")
    compare_prompt(c, cwd=c.path("sub/deep"))


def test_prompt_override_and_links(c):
    configure(c)
    c.write(".git/HEAD", "ref: refs/heads/main\n")
    c.write("AGENTS.md", "Replaced.\n")
    c.write("AGENTS.override.md", "Override.\n")
    with open(f"{c.root}/outside.md", "w") as file:
        file.write("Outside the project.\n")
    c.write("sub/inside.md", "A link that stays inside.\n")
    os.symlink(f"{c.root}/outside.md", c.path("sub/AGENTS.md"))
    os.symlink("inside.md", c.path("sub/CLAUDE.md"))
    compare_prompt(c, cwd=c.path("sub"))


def test_prompt_without_context_files(c):
    configure(c)
    c.write("AGENTS.md", "Project rule.\n")
    compare_prompt(c, "-nc")


def test_prompt_custom_and_appended(c):
    configure(c)
    c.write("AGENTS.md", "Project rule.\n")
    compare_prompt(c, "--system-prompt", "You are terse.", "--append-system-prompt", "Extra.")


def test_prompt_system_files(c):
    agent_dir = configure(c)
    with open(f"{agent_dir}/SYSTEM.md", "w") as file:
        file.write("Own preamble.\n")
    with open(f"{agent_dir}/APPEND_SYSTEM.md", "w") as file:
        file.write("Own addendum.\n")
    compare_prompt(c)


def test_prompt_tool_selection(c):
    configure(c)
    compare_prompt(c, "--tools", "read,bash")


def test_prompt_excluded_tool(c):
    configure(c)
    compare_prompt(c, "--exclude-tools", "bash")


def test_prompt_skills(c):
    configure(c)
    compare_prompt(c, skills=True)


def rpc(c, program, commands):
    text = "".join(line if isinstance(line, str) else json.dumps(line) for line in
                   [f"{x}\n" if isinstance(x, str) else json.dumps(x) + "\n" for x in commands])
    done = c.run(*program, input=text, env=NO_PROXY)
    assert done.code == 0, done
    return [json.loads(line) for line in done.out.splitlines()]


def compare_rpc(c, commands):
    configure(c)
    expected = rpc(c, [os.environ.get("TYPO_RUST", f"{ASM}/../target/release/typo"), "--mode", "rpc"], commands)
    actual = rpc(c, [AGENT, "rpc"], commands)
    same(actual, expected, "rpc output")


def test_rpc_refusals(c):
    c.rust("--version")
    compare_rpc(c, [
        {"foo": 1}, "[1]", {"type": "nope", "id": 2},
        {"type": "set_steering_mode", "mode": "sometimes", "id": "a"},
        {"type": "set_follow_up_mode", "mode": "all"},
        {"type": "set_session_name", "name": "   "},
        {"type": "prompt", "id": 3},
        {"type": "prompt", "message": "x", "images": 5},
        {"type": "set_auto_retry", "enabled": "yes"},
        {"type": "set_auto_compaction"},
    ])


def test_rpc_queues(c):
    c.rust("--version")
    compare_rpc(c, [
        {"type": "steer", "message": "one", "id": 1},
        {"type": "follow_up", "message": "two", "id": 2},
        {"type": "clear_queue", "id": 3},
        {"type": "abort", "id": 4},
        {"type": "abort_bash", "id": 5},
        {"type": "abort_retry", "id": 6},
        {"type": "get_last_assistant_text", "id": 7},
    ])


def test_rpc_terminal_command(c):
    c.rust("--version")
    compare_rpc(c, [{"type": "prompt", "message": "/model m1", "id": 1},
                    {"type": "prompt", "message": "/quit"}])


def test_rpc_parse_error(c):
    lines = rpc(c, [AGENT, "rpc"], ["not json"])
    assert len(lines) == 1 and lines[0]["command"] == "parse" and lines[0]["success"] is False, lines
    assert lines[0]["error"].startswith("Failed to parse command: "), lines


def test_rpc_shell_command(c):
    """The client keeps stdin open until the response: its end cancels a running command."""
    configure(c)
    c.rust("--version")

    def one(*program):
        process = c.start(*program, env=NO_PROXY)
        process.stdin.write(b'{"type":"bash","command":"printf \'a\\\\nb\\\\n\'; exit 3","id":9}\n')
        process.stdin.flush()
        output = ""
        while True:
            line = json.loads(process.stdout.readline())
            if line["type"] == "response":
                break
            output += line["delta"]
        process.communicate(timeout=20)
        assert process.returncode == 0, process.returncode
        return output, line

    rust = os.environ.get("TYPO_RUST", f"{ASM}/../target/release/typo")
    same(one(AGENT, "rpc"), one(rust, "--mode", "rpc"), "bash")


def test_rpc_abort_shell_command(c):
    process = c.start(AGENT, "rpc")
    started = time.monotonic()
    process.stdin.write(b'{"type":"bash","command":"echo up; sleep 30","id":1}\n')
    process.stdin.flush()
    first = json.loads(process.stdout.readline())
    assert first["type"] == "bash_execution_update", first
    out, _ = process.communicate(b'{"type":"abort_bash","id":2}\n', timeout=20)
    lines = [json.loads(line) for line in out.splitlines()]
    result = [x for x in lines if x.get("id") == 1 and x["type"] == "response"]
    assert result and result[0]["data"]["cancelled"] is True, lines
    assert time.monotonic() - started < 15, "the shell command was not stopped"


def test_signal_while_waiting_for_stdin(c):
    """A pipe nobody closes: the program waits for it, and a signal still ends it."""
    configure(c)
    for program in (TYPO, RUST):
        for number in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
            process = c.start(program, "-p", "hi")
            time.sleep(0.4)
            same(process.poll(), None, "still waiting")
            process.send_signal(number)
            same(process.wait(5), 128 + number, f"{program} after signal {number}")
