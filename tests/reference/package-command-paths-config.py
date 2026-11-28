#!/usr/bin/env python3
"""Drive either production config TUI for three pinned ConfigSelector cases.

Cases 17-19 of packages/coding-agent/test/package-command-paths.test.ts construct
the upstream TypeScript ConfigSelectorComponent in memory. The Rust port has no
in-process component API, so this adapter starts the selected executable with `config` in a PTY and
asserts the same persisted settings transitions from the pinned test bodies.

Standalone: python3 tests/reference/package-command-paths-config.py <pi-or-pi-port>
"""
import fcntl
import json
import os
import pty
import runpy
import select
import struct
import subprocess
import sys
import tempfile
import termios
import time
from pathlib import Path

Screen = runpy.run_path(str(Path(__file__).with_name("tui-editor-parity.py")))["Screen"]

CASES = {
	"cycles project package overrides in config local mode": 498,
	"toggles built-in extensions in config global mode": 529,
	"cycles project built-in extension overrides in config local mode": 559,
}


class Failure(Exception):
	pass


class Session:
	def __init__(self, binary: Path, root: Path, user: Path, project: Path, args: list[str]):
		self.binary = binary
		self.pending = bytearray()
		env = {
			"HOME": str(root),
			"PATH": os.environ["PATH"],
			"PI_CODING_AGENT_DIR": str(user),
			"PI_OFFLINE": "1",
		}
		master, slave = pty.openpty()
		# Generous fixed dimensions keep the selector's clipped rows stable.
		fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 120, 0, 0))
		self.master = master
		self.process = subprocess.Popen(
			[str(binary), "config", *args],
			cwd=project,
			env=env,
			stdin=slave,
			stdout=slave,
			stderr=slave,
		)
		os.close(slave)

	def expect(self, text: str, timeout: float = 20.0) -> None:
		deadline = time.monotonic() + timeout
		while True:
			screen = Screen(40, 120)
			screen.feed(self.pending.decode("utf-8", errors="replace"))
			lines = screen.lines()
			if any(text in line for line in lines):
				return
			remaining = max(0.0, deadline - time.monotonic())
			if not select.select([self.master], [], [], remaining)[0]:
				raise Failure(f"timed out waiting for {text!r}; screen={lines!r}")
			data = os.read(self.master, 65536)
			if not data:
				raise Failure(f"terminal closed before {text!r}; screen={lines!r}")
			self.pending.extend(data)

	def send(self, data: bytes) -> None:
		os.write(self.master, data)

	def query(self, text: str) -> None:
		self.send(b"\x15" + text.encode())
		self.expect("> " + text)

	def tail(self) -> str:
		return bytes(self.pending[-900:]).decode(errors="replace")

	def close(self) -> None:
		try:
			self.send(b"\x1b")
			deadline = time.monotonic() + 10
			while self.process.poll() is None:
				if time.monotonic() >= deadline:
					raise Failure(f"config still running after Escape; tty={termios.tcgetattr(self.master)[3]}; tail={self.tail()!r}")
				if select.select([self.master], [], [], 0.05)[0]:
					try:
						self.pending.extend(os.read(self.master, 65536))
					except OSError:
						break
			if self.process.wait(timeout=2) != 0:
				raise Failure(f"config exited {self.process.returncode}; tail={self.tail()!r}")
		finally:
			self.process.kill()
			self.process.wait()
			os.close(self.master)


def read_settings(path: Path, key: str):
	if not path.exists():
		raise Failure(f"{path} was not written")
	return json.loads(path.read_text()).get(key)


def project_package_cycle(binary: Path) -> str:
	with tempfile.TemporaryDirectory(prefix="pi-pkg-config-") as name:
		root = Path(name).resolve()
		user, project = root / "agent", root / "project"
		package = user / "npm/node_modules/pi-tools"
		(project / ".pi").mkdir(parents=True)
		(package / "extensions").mkdir(parents=True)
		(package / "package.json").write_text(json.dumps({"name": "pi-tools", "version": "1.0.0"}))
		(package / "extensions/bar.ts").write_text("export default function () {}\n")
		(user / "settings.json").write_text(json.dumps({"packages": ["npm:pi-tools"]}))
		settings = project / ".pi/settings.json"
		session = Session(binary, root, user, project, ["-l", "--approve"])
		try:
			session.expect("Project Local Resources")
			session.query("bar")
			session.expect("bar.ts")
			session.send(b" ")
			session.expect("[-] bar.ts")
			want = [{"source": "npm:pi-tools", "autoload": False, "extensions": ["-extensions/bar.ts"]}]
			assert read_settings(settings, "packages") == want, (settings.read_text(), want)
			session.send(b" ")
			session.expect("[+] bar.ts")
			want = [{"source": "npm:pi-tools", "autoload": False, "extensions": ["+extensions/bar.ts"]}]
			assert read_settings(settings, "packages") == want, (settings.read_text(), want)
			session.send(b" ")
			session.expect("[x] bar.ts  inherited global")
			want = []
			assert read_settings(settings, "packages") == want, (settings.read_text(), want)
			session.close()
			return "three-state package cycle wrote -extensions/bar.ts, +extensions/bar.ts, then []"
		finally:
			if session.process.poll() is None:
				session.process.kill()
				session.process.wait()
			try:
				os.close(session.master)
			except OSError:
				pass


def global_builtin_toggle(binary: Path) -> str:
	with tempfile.TemporaryDirectory(prefix="pi-pkg-config-") as name:
		root = Path(name).resolve()
		user, project = root / "agent", root / "project"
		user.mkdir()
		(project / ".pi").mkdir(parents=True)
		settings = user / "settings.json"
		session = Session(binary, root, user, project, ["--approve"])
		try:
			session.expect("Global Resources")
			session.expect("Built-in")
			session.expect("llama.cpp")
			session.query("llama.cpp")
			session.send(b" ")
			session.expect("[ ] llama.cpp")
			assert read_settings(settings, "extensions") == ["-builtin:llama.cpp"], settings.read_text()
			session.send(b" ")
			session.expect("[x] llama.cpp")
			assert read_settings(settings, "extensions") == ["+builtin:llama.cpp"], settings.read_text()
			session.close()
			return "global list rendered Built-in/llama.cpp and wrote -/+builtin:llama.cpp"
		finally:
			if session.process.poll() is None:
				session.process.kill()
				session.process.wait()
			try:
				os.close(session.master)
			except OSError:
				pass


def project_builtin_cycle(binary: Path) -> str:
	with tempfile.TemporaryDirectory(prefix="pi-pkg-config-") as name:
		root = Path(name).resolve()
		user, project = root / "agent", root / "project"
		user.mkdir()
		(project / ".pi").mkdir(parents=True)
		(user / "settings.json").write_text(json.dumps({"extensions": ["-builtin:mcp"]}))
		settings = project / ".pi/settings.json"
		session = Session(binary, root, user, project, ["-l", "--approve"])
		try:
			session.expect("Project Local Resources")
			session.query("mcp")
			session.send(b" ")
			session.expect("[+] mcp")
			assert read_settings(settings, "extensions") == ["+builtin:mcp"], settings.read_text()
			session.send(b" ")
			session.expect("[-] mcp")
			assert read_settings(settings, "extensions") == ["-builtin:mcp"], settings.read_text()
			session.send(b" ")
			session.expect("[ ] mcp")
			assert read_settings(settings, "extensions") == [], settings.read_text()
			session.close()
			return "project override cycle wrote +builtin:mcp, -builtin:mcp, then []"
		finally:
			if session.process.poll() is None:
				session.process.kill()
				session.process.wait()
			try:
				os.close(session.master)
			except OSError:
				pass


SCENARIOS = {
	"cycles project package overrides in config local mode": project_package_cycle,
	"toggles built-in extensions in config global mode": global_builtin_toggle,
	"cycles project built-in extension overrides in config local mode": project_builtin_cycle,
}


def main() -> int:
	if len(sys.argv) != 2:
		print(__doc__, file=sys.stderr)
		return 2
	binary = Path(sys.argv[1]).resolve(strict=True)
	results = []
	for title, line in CASES.items():
		started = time.monotonic()
		try:
			detail = SCENARIOS[title](binary)
			results.append({"line": line, "title": title, "passed": True,
			                "seconds": round(time.monotonic() - started, 3), "detail": detail})
		except Exception as error:
			results.append({"line": line, "title": title, "passed": False,
			                "seconds": round(time.monotonic() - started, 3),
			                "detail": f"{type(error).__name__}: {error}"})
	print(json.dumps({"cases": results}, indent=2))
	return 0 if all(case["passed"] for case in results) else 1


if __name__ == "__main__":
	sys.exit(main())
