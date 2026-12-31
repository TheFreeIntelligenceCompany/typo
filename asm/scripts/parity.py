#!/usr/bin/env python3
"""Builds and checks PARITY.md, the list of everything the Rust version has.

  parity.py            add rows that the sources have and the ledger lacks; keep all states
  parity.py --check    change nothing; fail when a row is missing or a state is not explained
  parity.py --counts   print the number of rows in each state

The names come from the Rust sources (and, when it is built, from `typo --describe`), never
from memory. States and evidence are edited by hand in PARITY.md; a row is never removed.
"""
import glob
import json
import os
import re
import subprocess
import sys
import tempfile

ASM = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
ROOT = os.path.dirname(ASM)
LEDGER = f"{ASM}/PARITY.md"
STATES = ("done", "untested", "open", "blocked")


# capital names in the sources that are something else: compiler values, test switches,
# Gemini finish reasons, Android keys, clipboard types, placeholders
NOT_VARIABLES = re.compile(
    r"(CARGO_\w+|OUT_DIR|TYPO_(FREEPI_)?TEST_\w+|PI_TEST_\w+|PI_UPSTREAM_\w+|PI_PORT_TARGET|FUZZ_\w+|KEYCODE_\w+|IMAGE_(OTHER|PRO|REC|SAF)\w*"
    r"|FINISH_REASON_\w+|MALFORMED_\w+|MAX_TOKENS|NO_IMAGE|PROHIBITED_CONTENT|TOO_MANY_TOOL_CALLS|UNEXPECTED_TOOL_CALL|ALL_TOOLS|FETCH_HEAD"
    r"|UTF8_STRING|PI_CLIPBOARD|Q4_K_M|SHARED_RULES|RECOVERY_PHRASE|PRIVATE_KEY|API_KEY|MCP_STATE|MCP_HTTP_MODE)$")


def read(path):
    with open(f"{ROOT}/{path}", encoding="utf-8") as file:
        return file.read()


def product_sources():
    """Rust sources without their tests."""
    texts = {}
    for path in sorted(glob.glob(f"{ROOT}/src/**/*.rs", recursive=True)):
        name = os.path.relpath(path, ROOT)
        if re.search(r"(^|/)tests?(/|\.rs)|_(tests?|cases|suite|test_adapter)\.rs$|^src/bin/", name):
            continue
        text = read(name)
        end = re.search(r"#\[cfg\((all\()?test\b[^\]]*\)\]\s*\n\s*(pub(\(crate\))? )?mod \w+ \{", text)
        texts[name] = text[:end.start()] if end else text
    return texts


def body(text, start, end):
    begin = text.index(start)
    return text[begin:text.index(end, begin + len(start))]


def describe():
    program = os.environ.get("TYPO_RUST", f"{ROOT}/target/release/typo")
    if not os.path.exists(program):
        return {}
    with tempfile.TemporaryDirectory() as home:
        out = subprocess.run([program, "--describe"], capture_output=True, check=True,
                             env={"HOME": home, "PATH": os.environ["PATH"]}).stdout
    return json.loads(out)


def collect():
    """Ordered {section: [(name, note)]}."""
    sources, described = product_sources(), describe()
    lib = sources["src/lib.rs"]
    everything = "\n".join(sources.values())
    sections = {}

    sections["Modes"] = ["interactive terminal", "print (`-p`)", "`--mode text`", "`--mode json`", "`--mode rpc`", "`--mode acp`",
                         "TUI mode `regular`", "TUI mode `fullscreen`"]

    parser = body(lib, "fn parse_args", "\n}\n")
    flags = re.findall(r'"(--?[a-z][a-z-]*)"', parser)
    flags += re.findall(r'"(--?[a-z][a-z-]*)"', body(lib, "REQUIRED_VALUE_FLAGS", "];"))
    flags += [f for option in described.get("options", []) for f in (option["long"], option.get("short")) if f]
    sections["Command line flags"] = [f"`{flag}`" for flag in dict.fromkeys(flags)]

    sections["Command line behaviour"] = [
        "argument errors: every message, stream and exit code", "`@file` arguments", "arguments behind `--`",
        "piped stdin as part of the prompt", "a misplaced subcommand is reported", "arguments that are not UTF-8 are refused",
        "session flags that conflict are refused", "unknown `--flags` go to extensions, or are refused",
        "`--help` laid out for terminals under 80 columns", "`--help` lists flags of extensions",
    ]

    commands = body(lib, "fn run_cli_with", "\n}\n")
    names = re.findall(r'"([a-z]+)"', commands)
    names += [n for s in described.get("subcommands", []) for n in [s["name"], *s.get("aliases", [])]]
    rows = []
    for name in dict.fromkeys(names):
        rows.append(f"`typo {name}`")
    for command, verbs in (("cron", "add list show run pause resume rm logs next tick install uninstall status"),
                           ("trigger", "add list rm fire serve install uninstall status"),
                           ("mcp", "list add remove login logout serve bus-bridge"), ("secret", "set list rm get run path"),
                           ("extension", "new list check"), ("auth", "check print-api-key print-bearer-token"),
                           ("workflow", "list show runs status delete"), ("harnesses", "list check")):
        rows += [f"`typo {command} {verb}`" for verb in verbs.split()]
    sections["Subcommands"] = rows

    completion = sources["src/editor_completion.rs"]
    slash = re.findall(r'^\s*\(\s*"([a-z0-9_-]+)",', body(completion, "const BUILTINS", "\n];"), re.M)
    sections["Slash commands"] = [f"`/{name}`" for name in dict.fromkeys(slash)] + ["`/mcp`", "`/llama`", "commands of extensions, prompt templates and skills"]

    constants = dict(re.findall(r'const (\w+): &str\s*=\s*"([a-z_]+)"', everything))
    tools = list(json.loads(read("assets/builtin-tools.json")))
    for name, text in sources.items():
        if name in ("src/session_message.rs", "src/responses.rs", "src/anthropic.rs", "src/mistral.rs", "src/provider.rs", "src/sdk.rs",
                    "src/timp_command.rs"):
            continue                    # they pass definitions on and define none
        own = {**constants, **dict(re.findall(r'const (\w+): &str\s*=\s*"([a-z_]+)"', text))}
        for match in re.finditer(r'"?type"?\s*:\s*"function"', text):
            found = re.search(r'"?name"?\s*:\s*(?:"([a-z_0-9]+)"|(?:\w+::)*([A-Z_]+)\b)', text[match.end():match.end() + 400])
            if found and (found[1] or found[2] in own):
                tools.append(found[1] or own[found[2]])
    for name in ("src/tasks_loop.rs", "src/mcp/bus_bridge.rs", "src/mcp/server.rs"):
        tools += [n for n in re.findall(r'"?name"?\s*:\s*"([a-z_0-9]+_[a-z_0-9]+|todo)"\s*,\s*"?description"?', sources[name])]
    for key in ("subagentTools", "harnessTools", "freepiTools"):
        tools += [t.get("name") or t["function"]["name"] for t in described.get(key, [])]
    tools += ["mcp__<server>__<tool>", "tools of extensions"]
    sections["Tools"] = [f"`{name}`" if " " not in name else name for name in dict.fromkeys(tools)]

    rpc = sources["src/rpc.rs"]
    listed = body(lib, '"stdinCommands"', "]")
    commands = re.findall(r'"type"\s*:\s*"([a-z_]+)"', listed) + [c["type"] for c in described.get("rpc", {}).get("stdinCommands", [])]
    for arm in re.findall(r'^ {8,16}((?:"[a-z_]+"(?: \| )?)+) =>', rpc, re.M):
        commands += re.findall(r'"([a-z_]+)"', arm)
    sections["RPC commands"] = [f"`{name}`" for name in dict.fromkeys(commands)]
    sections["Events (JSON and RPC output)"] = [
        f"`{name}`" for name in dict.fromkeys(described.get("rpc", {}).get("stdoutEvents", []) or re.findall(r'"([a-z_]+)"', body(lib, '"stdoutEvents"', "]")))]

    apis = ["openai-completions", "openai-responses", "anthropic-messages", "google-generative-ai", "google-vertex", "bedrock-converse-stream",
            "mistral-conversations", "azure-openai-responses", "openai-codex-responses", "pi-messages"]
    for api in apis:
        assert f'"{api}"' in everything, api
    sections["Provider APIs"] = [f"`{api}`" for api in apis] + ["external harness (Claude Code)"]
    names = sources["src/provider_names.rs"]
    providers = re.findall(r'\(\s*"([a-z0-9-]+)",\s*"[^"]*",\s*"[^"]*",?\s*\)', body(names, "PROVIDERS", "\n];"))
    sections["Providers"] = [f"`{p}`" for p in providers]
    stock = re.findall(r'^\s*\("([a-z0-9-]+)", "[^"]*", "', body(names, "STOCK", "\n];"), re.M)
    sections["Known provider addresses"] = [f"`{p}`" for p in stock if p not in providers]
    logins = sorted(os.path.basename(p)[:-3] for p in sources if p.endswith("_oauth.rs"))
    sections["Sign-in flows"] = [f"`{name}.rs`" for name in logins] + ["FreePi browser sign-in", "FreePi device code", "API key entry", "token refresh under the credentials lock"]

    formats = {
        "settings.json": "global and project settings", "auth.json": "keys and tokens", "models.json": "custom providers and models",
        "trust.json": "trusted folders", "permissions.json": "tool permissions", "keybindings.json": "keys", "mcp.json": "MCP servers",
        "harnesses.json": "external harnesses", "coordinators.json": "coordinator profiles", "secrets.json": "`typo secret` store",
        "accounts.json": "several accounts", "freepi.json": "FreePi state", "package.json": "package manifests",
    }
    for name in formats:
        assert f'{name}"' in everything or f"{name}`" in everything or name in everything, name
    sections["File formats"] = [f"`{name}` ({note})" for name, note in formats.items()] + [
        "session `.jsonl`, version 3 (Pi)", "older session versions, migrated", "sessions in the agent folder, migrated",
        "`oauth.json` and `settings.json` keys, migrated", "`AGENTS.md`, `CLAUDE.md` and other context files", "`SKILL.md`",
        "prompt templates", "agent modes (Markdown with frontmatter)", "themes (JSON)", "models.dev and bundled model catalog", "cron and trigger jobs",
        "journal entries", "HTML export", "imported Claude Code, Codex and OpenCode histories", "images: PNG, JPEG, GIF, WebP, BMP, TIFF, ICO", "3D models: OBJ, STL",
        "secret references (`$NAME`, `!command`, `typo secret`) in keys",
    ]

    found = set(re.findall(r'(?:\bvar(?:_os)?|\bflag|env_flag|nonempty_env|env_value|env_var)\(\s*"([A-Z][A-Z0-9_]+)"', everything))
    catalog = read("src/extensions/builtin-catalog.mjs")
    for names in re.findall(r"envs: \[([^\]]*)\]", catalog):
        found |= set(re.findall(r'"([A-Z][A-Z0-9_]+)"', names))
    # names with an underscore, wherever they are kept: tables, constants, child environments
    found |= set(re.findall(r'"\$?([A-Z][A-Z0-9]*(?:_[A-Z0-9]+)+)"', everything))
    found |= set(described.get("environment", {})) | {"AI_AGENT"}
    sections["Environment variables read or passed on"] = [f"`{n}`" for n in sorted(found) if not NOT_VARIABLES.match(n)]

    keys = re.findall(r'"((?:app|tui)\.[A-Za-z.]+)"', sources["src/keybindings.rs"])
    sections["Key actions"] = [f"`{k}`" for k in dict.fromkeys(keys)]
    settings = set(re.findall(r'\b(?:settings|merged|effective_settings|user_settings|project_settings)\[\s*"([a-zA-Z]+)"\s*\]', everything))
    settings |= set(re.findall(r'\.setting\(\s*"([a-zA-Z]+)"', everything))
    settings |= set(re.findall(r'\bpath: &\["([a-zA-Z]+)"', sources["src/interactive/settings.rs"]))
    settings |= {"sessionDir", "claudeCodeUseApiKey", "spendBonusCredits"}  # read through a constant or another name
    settings |= set(re.findall(r'^\s*"([a-zA-Z]+)":', body(read("docs/CONFIGURATION.md"), "## `settings.json`", "\n## "), re.M))
    sections["Settings"] = [f"`{k}`" for k in sorted(settings, key=str.lower)]
    sections["Exit codes"] = [f"{code}: {meaning}" for code, meaning in re.findall(r'"(\d+)": "([^"]+)"', body(lib, '"exitCodes"', "}"))]
    # code of the Rust version that no Linux program can have: windows_console.rs, sound.rs,
    # clipboard_image.rs, screenshot_tool.rs, automation.rs, trigger.rs, clipboard.rs
    sections["Other platforms"] = ["Windows console input and output", "Windows clipboard and sound", "macOS sound (`afplay`)",
                                   "macOS clipboard (`pbcopy`, `osascript`)", "macOS screenshots (`screencapture`)",
                                   "macOS scheduled jobs (`launchd`)"]
    return sections


ROW = re.compile(r"^\| (.*?) \| (\w+) \| (.*?) \|$")


def load():
    rows, section = {}, None
    if os.path.exists(LEDGER):
        with open(LEDGER, encoding="utf-8") as file:
            for line in file:
                if line.startswith("## "):
                    section = line[3:].strip()
                match = ROW.match(line.rstrip("\n"))
                if match and section and match[2] != "State":
                    rows.setdefault(section, {})[match[1]] = (match[2], match[3])
    return rows


def counts(rows):
    total = dict.fromkeys(STATES, 0)
    for section in rows.values():
        for state, _ in section.values():
            total[state] = total.get(state, 0) + 1
    return total


def save(rows):
    total = counts(rows)
    out = [
        "# Parity ledger", "",
        "What the Rust version has and what works in this build. DESIGN.md defines the states:",
        "`done` names the test or command that showed it, `untested` what was missing, `blocked`",
        "the reason. `scripts/parity.py` adds rows from the Rust sources and checks this file;",
        "states are edited by hand. A flag is `done` when it does its work, not when it is parsed.",
        "Tests are named as `make test` prints them.", "",
        ", ".join(f"{total[state]} {state}" for state in STATES) + ".", "",
    ]
    for section, entries in rows.items():
        out += [f"## {section}", "", "| Name | State | Evidence or reason |", "| --- | --- | --- |"]
        out += [f"| {name} | {state} | {note} |" for name, (state, note) in entries.items()] + [""]
    with open(LEDGER, "w", encoding="utf-8") as file:
        file.write("\n".join(out))


def main():
    rows = load()
    if "--counts" in sys.argv:
        print(", ".join(f"{n} {state}" for state, n in counts(rows).items()))
        return
    missing = []
    for section, names in collect().items():
        for name in names:
            name = name.replace("|", "\\|")
            if name not in rows.setdefault(section, {}):
                missing.append(f"{section}: {name}")
                rows[section][name] = ("open", "")
    if "--check" not in sys.argv:
        save(rows)
        print(f"{len(missing)} rows added; " + ", ".join(f"{n} {state}" for state, n in counts(rows).items()))
        return
    problems = [f"not in PARITY.md: {name}" for name in missing]
    for section, entries in rows.items():
        for name, (state, note) in entries.items():
            if state not in STATES:
                problems.append(f"{section}: {name}: unknown state {state}")
            elif state != "open" and not note.strip():
                problems.append(f"{section}: {name}: {state} without evidence or reason")
    with open(LEDGER, encoding="utf-8") as file:
        line = ", ".join(f"{counts(rows)[state]} {state}" for state in STATES) + "."
        if line not in file.read():
            problems.append(f"the totals should read: {line} (run scripts/parity.py)")
    print("\n".join(problems) or "PARITY.md is complete and explained")
    sys.exit(1 if problems else 0)


main()
