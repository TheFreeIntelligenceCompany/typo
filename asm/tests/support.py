"""What tests share. See run.py. Paths come from the Makefile."""
import os
import shutil
import signal
import subprocess
import tempfile
import time

ASM = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
TYPO = os.environ.get("TYPO_ASM", f"{ASM}/build/typo")
RUST = os.environ.get("TYPO_RUST", os.path.abspath(f"{ASM}/../target/release/typo"))
CORE = f"{ASM}/build/core"


class Skip(Exception):
    """This test cannot run here; the text says what is missing."""


class Result:
    def __init__(self, done):
        self.code, self.out, self.err = done.returncode, done.stdout, done.stderr

    def __repr__(self):
        return f"code {self.code}\nstdout {self.out!r}\nstderr {self.err!r}"


def as_bytes(value):
    return value.encode() if isinstance(value, str) else value


class Case:
    """An empty HOME (`home`) and project folder (`work`) for one test, in a new folder or in `root`."""

    def __init__(self, name, root=None):
        self.name, self.root = name, root

    def __enter__(self):
        if self.root:
            os.mkdir(self.root, 0o700)
        else:
            self.root = os.path.realpath(tempfile.mkdtemp(prefix="typo-asm-"))
        self.home, self.work = f"{self.root}/home", f"{self.root}/work"
        os.mkdir(self.home)
        os.mkdir(self.work)
        self.started, self.sessions = [], 0
        # nothing of the caller's configuration or keys gets in
        self.env = {
            "HOME": self.home, "PATH": os.environ["PATH"], "LANG": "C.UTF-8", "TERM": "xterm-256color",
        }
        return self

    def __exit__(self, *_):
        for process in self.started:
            if process.poll() is None:
                os.killpg(process.pid, signal.SIGKILL)
                process.wait()
        if self.sessions:
            self.tmux("kill-server", check=False)
        # a program that the end of its terminal just stopped may still be saving its session
        for _ in range(100):
            shutil.rmtree(self.root, ignore_errors=True)
            if not os.path.lexists(self.root):
                return
            time.sleep(0.1)
        raise RuntimeError(f"{self.root} cannot be removed: something still writes there")

    def path(self, name):
        return f"{self.work}/{name}"

    def write(self, name, content=b""):
        path = self.path(name)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "wb") as file:
            file.write(as_bytes(content))
        return path

    def run(self, *argv, input=b"", env=None, timeout=60, cwd=None):
        """Run a program to its end; output is bytes."""
        return Result(subprocess.run(
            argv, input=as_bytes(input), capture_output=True, timeout=timeout,
            env={**self.env, **(env or {})}, cwd=cwd or self.work,
        ))

    def start(self, *argv, env=None, cwd=None, **options):
        """Start a program in its own process group; ended with the test if still running."""
        options.setdefault("stdin", subprocess.PIPE)
        options.setdefault("stdout", subprocess.PIPE)
        options.setdefault("stderr", subprocess.PIPE)
        process = subprocess.Popen(
            argv, env={**self.env, **(env or {})}, cwd=cwd or self.work, start_new_session=True, **options)
        self.started.append(process)
        return process

    def typo(self, *arguments, **options):
        return self.run(TYPO, *arguments, **options)

    def core(self, *arguments, **options):
        return self.run(CORE, *arguments, **options)

    def rust(self, *arguments, **options):
        if not os.path.exists(RUST):
            raise Skip(f"no Rust reference at {RUST}; build it with cargo build --release --locked")
        return self.run(RUST, *arguments, **options)

    # a private tmux server for each test
    def tmux(self, *arguments, check=True):
        if not shutil.which("tmux"):
            raise Skip("tmux is not installed")
        done = subprocess.run(["tmux", "-S", f"{self.root}/tmux", "-f", "/dev/null", *arguments],
                              capture_output=True, env=self.env, cwd=self.work)
        if check and done.returncode:
            raise AssertionError(done.stderr.decode())
        return done.stdout.decode()

    def terminal(self, command, columns=100, rows=30):
        """Run a shell command in a new terminal and return the pane to use with screen()."""
        self.sessions += 1
        name = f"t{self.sessions}"
        # the shell stays, so that the screen can be read after the command
        self.tmux("new-session", "-d", "-s", name, "-x", str(columns), "-y", str(rows), "exec sh")
        self.tmux("send-keys", "-t", name, "-l", f"PS1=; clear; {command}")
        self.tmux("send-keys", "-t", name, "Enter")
        return name

    def screen(self, pane, *options):
        return self.tmux("capture-pane", "-p", "-t", pane, *options)

    def wait_screen(self, pane, text, seconds=10):
        """The screen once it shows a text."""
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            shown = self.screen(pane)
            if text in shown:
                return shown
            time.sleep(0.05)
        raise AssertionError(f"{text!r} did not appear on:\n{shown}")


def same(actual, expected, what=""):
    """Fail and show the first difference."""
    if actual == expected:
        return
    at = 0
    if hasattr(actual, "__len__") and hasattr(expected, "__len__"):
        shorter = min(len(actual), len(expected))
        at = next((i for i in range(shorter) if actual[i] != expected[i]), shorter)
        start = max(0, at - 30)
        actual, expected = actual[start:at + 200], expected[start:at + 200]
    raise AssertionError(f"{what}: first difference at {at}\n  actual   {actual!r}\n  expected {expected!r}")
