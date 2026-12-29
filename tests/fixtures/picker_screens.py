"""Lists and forms driven in a real terminal, offline, with a made-up key."""
import fcntl, json, os, pty, re, select, struct, subprocess, sys, tempfile, termios, time
from pathlib import Path

ANSI = re.compile(r"\x1b\[[0-9;?<>]*[A-Za-z~]|\x1b\][^\x07\x1b]*(\x07|\x1b\\)|\x1b_[^\x1b]*\x1b\\")


def run(size, steps):
    with tempfile.TemporaryDirectory() as tmp:
        outer = Path(tmp).resolve() / ("a-rather-long-parent-folder-name-" * 2)
        root, agent = outer / "the-trusted-project-folder", Path(tmp) / "agent"
        root.mkdir(parents=True)
        agent.mkdir()
        (agent / "settings.json").write_text(json.dumps(
            {"theme": "obsidian", "sound": "off", "freeModeAtStartup": False, "permissionMode": "ask"}))
        (agent / "trust.json").write_text(json.dumps({str(outer): True}))
        env = dict(HOME=tmp, PATH=os.environ["PATH"], TERM="xterm-256color", LANG="en_US.UTF-8",
                   TYPO_AGENT_DIR=str(agent), TYPO_OFFLINE="1", CI="1", OPENROUTER_API_KEY="sk-or-v1-made-up")
        m, s = pty.openpty()
        fcntl.ioctl(s, termios.TIOCSWINSZ, struct.pack("HHHH", size[1], size[0], 0, 0))
        process = subprocess.Popen([sys.argv[1], "--no-extensions", "--offline"], cwd=root, env=env,
                                   stdin=s, stdout=s, stderr=s, start_new_session=True)
        os.close(s)
        buf = bytearray()

        def text():
            return re.sub(r" {2,}", " ", ANSI.sub(" ", buf.decode("utf-8", "replace")))

        def wait_for(needle):
            end = time.monotonic() + 10
            while needle not in text():
                assert time.monotonic() < end, (needle, text()[-2500:])
                if select.select([m], [], [], 0.1)[0]:
                    buf.extend(os.read(m, 32768))
            # The rest of this draw.
            while select.select([m], [], [], 0.2)[0]:
                buf.extend(os.read(m, 32768))
            return text()

        def send(keys, needle):
            buf.clear()
            os.write(m, keys if isinstance(keys, bytes) else keys.encode())
            return wait_for(needle)

        try:
            wait_for("/")
            time.sleep(0.5)
            steps(send)
        finally:
            process.kill()
            process.wait()
            os.close(m)


def lists(send):
    # /trust: the folder an inherited decision comes from is shown to its end.
    screen = send("/trust\r", "Saved decision")
    saved = screen[screen.index("Saved decision"):screen.index("Current session")]
    assert "parent-folder-name-)" in re.sub(r"[\s│]", "", saved), saved
    send("\x1b", "ask me first")
    # A provider's name leads to the row that connects one.
    send("/provider\r", "Search: press /")
    # Letters are keys, as in /panel: "c" alone opens the ways to connect.
    send("/groq", 'Nothing matches "groq"')
    screen = send("\r", "+ Connect a provider")
    assert "No provider matches" not in screen, screen
    send(b"\x15", "External coding agents")
    screen = send(b"\x1b[200~gsk_madeupmadeupmadeupmadeup\x1b[201~", "That looks like a key. Choose its provider")
    assert "gsk_" not in screen and "•••" not in screen, screen
    # Esc goes back one step of a form, with what was typed still there.
    send("add a model", "Add a model by its ID")
    send("\r", "Add a model to which provider?")
    send("openrouter", "OpenRouter")
    send("\r", "Add a model · OpenRouter")
    send("zebra-1\r", "Context window")
    send("\x1b", "zebra-1")
    send("\x1b", "Add a model to which provider?")
    send("\x1b", "Search: press /")
    send("c", "External coding agents")
    send("external coding", "External coding agents")
    send("\r", "Add your own")
    send("add your own", "Add your own")
    send("\r", "Add a coding agent")
    screen = send("\r", "Enter a value.")
    assert "press Esc" not in screen, screen
    send("zed-agent\r", "Command · zed-agent")
    send("\x1b", "zed-agent")


def login_search(send):
    send("/login\r", "Connect a provider")
    screen = send("local", "+ Add a provider by address")
    screen = screen[screen.rindex("Connect a provider"):]
    assert screen.index("vLLM") < screen.index("+ Add a provider by address"), screen


def model_add_tab(send):
    send("/model\r", "Select model")
    send("\x1b[D", "Connect Anthropic, OpenAI")
    screen = send("sonnet", "sonnet")
    assert "Connect Anthropic, OpenAI" not in screen, screen


def favourites(send):
    send("/favourites\r", "In the chat, Ctrl+P switches between them")
    send("\x1b[B", "Ctrl+P whole provider")


def settings(send):
    send("/settings\r", "Settings")
    send("permission mode", "Kept for new sessions.")


run((120, 36), lists)
run((120, 36), login_search)
run((120, 36), model_add_tab)
run((120, 36), favourites)
run((60, 18), settings)
