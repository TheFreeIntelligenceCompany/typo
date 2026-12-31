"""`typo secret` beside the Rust executable: the same commands give the same output, exit code
and vault file."""
import json
import os
import re

from support import TYPO, Case, same


def both(case, steps):
    """Run the same commands in two empty homes and compare every result."""
    homes = {}
    for who in ("asm", "rust"):
        homes[who] = f"{case.root}/{who}"
        os.makedirs(homes[who], exist_ok=True)

    def one(who, args, **options):
        env = {"HOME": homes[who], **options.pop("env", {})}
        run = case.typo if who == "asm" else case.rust
        done = run("secret", *args, env=env, **options)

        def plain(data):
            data = data.replace(homes[who].encode(), b"<home>")
            data = re.sub(rb"\d{4}-\d\d-\d\d \d\d:\d\dZ", b"<date>", data)
            return re.sub(rb'"updatedAt":\s*\d{13}', b'"updatedAt":0', data)

        vault = f"{homes[who]}/.typo/agent/secrets.json"
        stored = None
        if os.path.isfile(vault):
            with open(vault, "rb") as file:
                stored = (os.stat(vault).st_mode & 0o777, plain(file.read()))
        return done.code, plain(done.out), plain(done.err), stored

    for args, options in steps:
        same(one("asm", args, **dict(options)), one("rust", args, **dict(options)), f"secret {args} {options}")
    return homes


def steps(*commands):
    return [(c, {}) if isinstance(c, list) else c for c in commands]


def test_store_list_get_remove(case):
    both(case, steps(
        [], ["help"], ["--help"], ["bogus"], ["list"], ["ls", "--json"], ["rm", "NOPE"], ["get", "NOPE"], ["path"],
        (["set", "TOKEN", "--stdin"], {"input": "tok-abcdef-123\r\n"}),
        (["set", "B_2", "--stdin"], {"input": "two\nlines\n"}),
        (["set", "UTF", "--stdin"], {"input": "p\u00e4ssw\u00f6rd \u2713"}),
        ["list"], ["list", "--json"], ["get", "TOKEN"], ["get", "B_2", "--show"], ["get", "UTF"],
        (["set", "TOKEN", "--stdin"], {"input": "replaced"}), ["list"], ["get", "TOKEN"],
        ["rm", "B_2"], ["remove", "B_2"], ["delete", "UTF"], ["list"],
    ))


def test_refusals(case):
    both(case, steps(
        ["set"], ["set", "1x", "--stdin"], ["set", "a-b", "--stdin"], ["set", "A", "B"], ["set", "A", "--nope"],
        ["set", "A", "--stdin", "--clipboard"], ["set", "A"], ["set", "x" * 65, "--stdin"],
        (["set", "EMPTY", "--stdin"], {"input": "\n"}), ["set", "C", "--clipboard"], ["rm"], ["rm", "a", "b"],
        ["get"], ["get", "a", "b"], ["get", "../x"], ["run"], ["run", "--"], ["run", "--", "true"],
        ["run", "A", "true"], ["run", "a-b", "--", "true"], ["run", "NOPE", "--", "true"], ["run", "X=NOPE", "--", "true"],
    ))


def test_broken_vault(case):
    for text in (b"{", b"[]", b"\xff", b"   \n", b'{"A": 5, "B": {"value": 7}, "C": {"value": "x", "updatedAt": "no"}}'):
        for who in ("asm", "rust"):
            folder = f"{case.root}/{who}/.typo/agent"
            os.makedirs(folder, exist_ok=True)
            with open(f"{folder}/secrets.json", "wb") as file:
                file.write(text)
            os.chmod(f"{folder}/secrets.json", 0o600)
        both(case, steps(["list"], ["list", "--json"], ["get", "A"], ["get", "C"]))


def test_run(case):
    both(case, steps(
        (["set", "TOKEN", "--stdin"], {"input": "tok-abcdef-123"}),
        ["run", "TOKEN", "--", "sh", "-c", "echo $TOKEN; env | sort | grep -c . ; echo err >&2; exit 7"],
        ["run", "GH_TOKEN=TOKEN", "TOKEN", "--", "printenv", "GH_TOKEN", "TOKEN"],
        ["run", "TOKEN", "--", "sh", "-c", "kill -9 $$"],
        ["run", "TOKEN", "--", "/nonexistent-program"], ["run", "TOKEN", "--", "no-such-program-here"],
        ["run", "TOKEN", "--", "/etc/passwd"], ["run", "TOKEN", "--", "/etc"],
    ))


def test_hidden_prompt(case):
    """Typed on a real terminal: nothing is shown, and the editing keys work."""
    pane = case.terminal(f"{TYPO} secret set NAME; echo done=$?", columns=100)
    case.wait_screen(pane, "Paste the value for NAME (input is hidden):")
    case.tmux("send-keys", "-t", pane, "-l", "wrong")
    case.tmux("send-keys", "-t", pane, "C-u")
    case.tmux("send-keys", "-t", pane, "-l", "hunter22x")
    case.tmux("send-keys", "-t", pane, "BSpace")
    case.tmux("send-keys", "-t", pane, "Enter")
    shown = case.wait_screen(pane, "done=0")
    assert "hunter" not in shown and "Stored NAME (8 characters)." in shown, shown
    vault = f"{case.home}/.typo/agent/secrets.json"
    with open(vault) as file:
        assert json.load(file)["NAME"]["value"] == "hunter22"
    assert os.stat(vault).st_mode & 0o777 == 0o600
    pane = case.terminal(f"{TYPO} secret set OTHER; echo done=$?; stty -a | grep -o ' echo '", columns=100)
    case.wait_screen(pane, "Paste the value for OTHER")
    case.tmux("send-keys", "-t", pane, "C-c")
    shown = case.wait_screen(pane, "done=1")
    assert "Cancelled." in shown, shown
    case.wait_screen(pane, "\n echo")
    pane = case.terminal(f"{TYPO} secret set MANY; echo done=$?", columns=100)
    case.wait_screen(pane, "Paste the value for MANY")
    case.tmux("set-buffer", "one\ntwo\n")
    case.tmux("paste-buffer", "-t", pane)
    shown = case.wait_screen(pane, "done=1")
    assert "more than one line" in shown and "two" not in shown, shown
    pane = case.terminal(f"{TYPO} secret get NAME; echo done=$?", columns=100)
    shown = case.wait_screen(pane, "done=1")
    assert "Refusing to print a secret to the terminal." in shown and "hunter22" not in shown, shown
