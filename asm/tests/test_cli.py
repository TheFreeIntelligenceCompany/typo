"""The command line: --version, --help, `typo guide`, argument errors, missing modules."""
import os
import re
import stat
import subprocess

from support import ASM, RUST, TYPO, Skip, same


def both(case, *arguments, **options):
    """Run both executables, each in its own HOME, and compare everything."""
    os.makedirs(f"{case.root}/rust-home", exist_ok=True)
    expected = case.rust(*arguments, env={"HOME": f"{case.root}/rust-home"}, **options)
    actual = case.typo(*arguments, **options)
    for part in ("err", "out", "code"):
        same(getattr(actual, part), getattr(expected, part), f"{part} of {arguments}")
    return actual


def test_version(case):
    for arguments in (["--version"], ["-v"], ["-v", "extra"], ["--offline", "--version"]):
        both(case, *arguments)
    version = re.search(r'^version = "(.*)"', open(f"{ASM}/../Cargo.toml").read(), re.M)[1]
    same(case.typo("--version").out.decode(), version + "\n", "version")
    same(os.listdir(case.home), [], "nothing is written")


def test_help(case):
    result = both(case, "--help")
    same(result.out, open(f"{ASM}/../src/help.txt", "rb").read(), "help")
    path = f"{case.home}/.typo/agent/auth.json"
    same(open(path).read(), "{}", "auth.json is made as the Rust version makes it")
    same(stat.S_IMODE(os.stat(path).st_mode), 0o600, "its mode")
    with open(path, "w") as file:
        file.write('{"keep":1}')
    both(case, "-h")
    same(open(path).read(), '{"keep":1}', "an existing file is kept")


def test_agent_folder(case):
    """TYPO_AGENT_DIR, then PI_CODING_AGENT_DIR, then ~/.typo/agent, as the Rust version chooses."""
    for name, variables in enumerate(({"TYPO_AGENT_DIR": "a"}, {"PI_CODING_AGENT_DIR": "b"}, {"TYPO_AGENT_DIR": "c", "PI_CODING_AGENT_DIR": "d"},
                                      {"TYPO_AGENT_DIR": "~/e"}, {"TYPO_AGENT_DIR": "", "PI_CODING_AGENT_DIR": "f"}, {})):
        trees = []
        for run in (case.rust, case.typo):
            home, folder = f"{case.root}/{name}{run.__name__}", f"{case.root}/{name}{run.__name__}/w"
            os.makedirs(folder)
            values = {k: v if v.startswith("~") or not v else f"{folder}/{v}" for k, v in variables.items()}
            assert run("--help", env={"HOME": home, **values}, cwd=folder).code == 0
            trees.append(sorted(os.path.relpath(f"{at}/{file}", home) for at, _, files in os.walk(home) for file in files))
        same(trees[1], trees[0], str(variables))
        same(len(trees[0]), 1, str(trees))


def test_help_on_terminals(case):
    """In a real terminal of each width the text is the same as the Rust version's."""
    case.rust("--version")
    os.makedirs(f"{case.root}/rust-home")
    for columns in (100, 80, 79, 60, 40, 20):
        shown = []
        for home, program in ((f"{case.root}/rust-home", RUST), (case.home, TYPO)):
            # `script` gives the program a terminal and keeps the exact bytes
            output = f"{case.root}/out"
            pane = case.terminal(f"HOME={home} script -qec '{program} --help' {output} >/dev/null; echo fin''ished", columns)
            case.wait_screen(pane, "finished")       # not in the command line as typed
            text = open(output, "rb").read()
            shown.append(text[text.index(b"\n") + 1:text.rindex(b"\nScript done")])
        same(shown[1], shown[0], f"help in {columns} columns")
        assert len(shown[0]) > 5000


def test_guide(case):
    topics = ["", "index", "settings", "models", "tools", "mcp", "skills", "secrets", "subagents", "hooks", "extensions",
              "extensions-reference", "schedule", "statusline", "permissions", "automation", "nonsense", "a\x1b[31mb"]
    for topic in topics:
        both(case, "guide", topic)
    both(case, "guide")
    both(case, "guide", "mcp", "extra")


ARGUMENT_ERRORS = [
    ["-x"], ["-x", "--name"], ["-"], ["--model"], ["--provider"], ["--thinking"], ["--mode"], ["--mode", "bogus"], ["--mode", "--print"],
    ["--tui-mode"], ["--tui-mode", "wide"], ["--name"], ["--name", "", "-p", "x"], ["--api-key", "", "-p", "x"], ["--api-key"],
    ["--agent"], ["--coordinator"], ["--service-tier"], ["--service-tier", "warp"], ["--max-subagent-depth"],
    ["--max-subagent-depth", "-1"], ["--max-subagent-depth", "4294967296"], ["--max-subagent-depth", "x"],
    ["--hot-reload-policy"], ["--hot-reload-policy", "maybe"], ["--permission-mode"], ["--permission-mode", "root"],
    ["--spend-limit"], ["--spend-limit", "lots"], ["--spend-limit", "-5"], ["--spend-limit", "0"], ["--reload-handoff"], ["--use-theme"],
    ["--import=other"], ["--new", "--continue"], ["--new", "--resume"], ["--new", "--session", "x"], ["--new", "--fork", "x"],
    ["--new", "--session-id", "x"], ["--new", "--import"], ["--import", "claude", "message"], ["--import", "--no-session"],
    ["--import", "codex", "--continue"], ["--mode", "rpc", "@file"], ["--fork", "a", "--continue"], ["--fork", "a", "--no-session"],
    ["--fork", "a", "--session", "b", "--resume"], ["--session-id", "a", "--continue"], ["--session-id", ""], ["--session-id", "../x"],
    ["--session-id", "-a"], ["--session-id", "a.", "-p", "x"], ["--import"], ["--import", "claude"], ["--import=opencode"],
    ["--offline", "cron", "list"], ["--offline", "mcp", "add", "x"], ["--offline", "secret", "get", "K"], ["-p", "trigger", "fire"],
    ["-a", "extension", "new"], ["-a", "auth", "check"], ["--models"], ["--tools"], ["--exclude-tools"], ["--extension"], ["--session"],
    ["--export"], ["--theme"], ["--skill"], ["--system-prompt"], ["--append-system-prompt"], ["--list-models", "x", "-q"],
    ["-x", "--thinking", "huge"],
]


def test_argument_errors(case):
    """Messages, streams and exit codes are the Rust version's."""
    for arguments in ARGUMENT_ERRORS:
        result = both(case, *arguments)
        assert result.code == 1 and result.err, (arguments, result)


def test_invalid_utf8_argument(case):
    for arguments in ([b"\xff"], [b"--version", b"a", b"\xc3"]):
        both(case, *arguments)


def test_no_standard_streams(case):
    """Descriptors 0-2 may be closed; no file of ours may take their place."""
    process = subprocess.run(["sh", "-c", f"exec {TYPO} --help <&- >&- 2>&-"], env=case.env, cwd=case.work)
    same(process.returncode, 0, "exit code")
    same(open(f"{case.home}/.typo/agent/auth.json").read(), "{}", "file")


def test_unwritten_parts_say_so(case):
    """Nothing pretends to work. This list shrinks as modules are written; see PARITY.md."""
    source = "".join(open(f"{ASM}/src/{name}").read() for name in os.listdir(f"{ASM}/src") if name.endswith(".asm"))
    commands = {
        "session_main": ["-p", "hi"], "agent_describe": ["--describe"], "hist_export_cli": ["--export", "x"],
        "pkg_cli": ["install", "x"], "pkg_config_cli": ["config"], "ext_cli": ["extension"], "mcp_cli": ["mcp", "list"],
        "media_cli": ["preview", "x"], "signin_auth_cli": ["auth", "check"], "signin_logout_cli": ["logout"],
        "freepi_timp_cli": ["timp"], "policy_secret_cli": ["secret", "list"], "auto_trigger_cli": ["trigger", "list"],
        "auto_cron_cli": ["cron", "list"], "auto_classify_cli": ["classify"], "hist_dream_cli": ["dream"],
        "hist_journal_cli": ["journal"], "acp_harnesses_cli": ["harnesses"], "acp_cli": ["acp"], "scr_panel_cli": ["panel"],
        "agents_workflow_cli": ["workflow"],
    }
    found = 0
    for entry, arguments in commands.items():
        if not re.search(rf"^STUB_CLI {entry},", source, re.M):
            continue
        found += 1
        result = case.typo(*arguments)
        assert result.code == 1 and result.out == b"" and b"is not implemented in the assembly build yet" in result.err, (arguments, result)
    if not found:
        raise Skip("no module is a stub any more")


def test_executable(case):
    """Static, no executable stack, no segment both writable and executable, no libc."""
    header = subprocess.run(["readelf", "-lW", TYPO], capture_output=True, text=True).stdout
    assert "INTERP" not in header and "DYNAMIC" not in header, header
    flags = {}
    for line in header.splitlines():
        match = re.match(r"\s+(LOAD|GNU_STACK)\s+(?:0x\w+\s+){5}([RWE ]{3})", line)
        if match:
            flags.setdefault(match[1], []).append(match[2])
    assert flags["LOAD"] and all(not ("W" in f and "E" in f) for f in flags["LOAD"]), header
    assert all("E" not in f for f in flags["GNU_STACK"]), header


def test_help_without_a_writable_home(case):
    """--help on a read-only HOME still prints; only auth.json is missing."""
    result = case.typo("--help", env={"HOME": "/proc"})
    assert result.code == 0 and len(result.out) > 5000 and result.err == b"", result
