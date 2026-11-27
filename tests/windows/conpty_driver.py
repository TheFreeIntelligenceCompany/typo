"""Native Windows ConPTY driver for the Rust port and official Pi.

The driver launches the real executable inside a Windows pseudoconsole,
resizes the pseudoconsole, observes the output stream, and injects exact input
as synthesized console key events through a small Python probe.  The probe
(``console_mode_probe.py``) runs as the ConPTY client and opens
``CONIN$``/``CONOUT$`` so redirected stdio cannot hide the executable's real
console handles.  It records the shared console modes before, during, and after
the interactive editor, so terminal/console mode restoration is observable
rather than guessed from escape sequences.  Console key events are used instead
of writing VT bytes to the ConPTY input pipe because ConPTY's input parser
consumes bracketed-paste markers.

Coverage:
  * fullscreen startup, alt-screen entry, typing, bracketed paste, clear,
    resize, single/double Ctrl+C, and exit;
  * a regular-mode foreground editor handoff, draft round-trip, shell cancellation, and /quit;
  * input/output console mode differences during the run and restoration after
    exit, when GetConsoleMode is available;
  * optional differential comparison against an official Pi executable.

The run is offline and isolated: HOME, USERPROFILE, the Pi agent directory,
and TEMP point into a per-scenario temporary tree, models.json defines only a
loopback fixture provider, and ``--offline`` is always passed.

Usage:
  python tests/windows/conpty_driver.py --exe target/debug/pi-port.exe
  python tests/windows/conpty_driver.py --exe ... --reference C:\\path\\pi.exe
  python tests/windows/conpty_driver.py --selftest
  python tests/windows/conpty_driver.py --dry-run --exe target/debug/pi-port.exe

ConPTY requires Windows 10 1809 or newer.  On non-Windows hosts only
``--selftest`` and ``--dry-run`` are meaningful; an actual run exits 0 with a
clear skip unless ``--require-windows`` is given.
"""
from __future__ import annotations

import argparse
import datetime
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import traceback

HERE = pathlib.Path(__file__).resolve().parent
PROBE = HERE / "console_mode_probe.py"
IS_WINDOWS = sys.platform == "win32"

EXTENDED_STARTUPINFO_PRESENT = 0x00080000
CREATE_UNICODE_ENVIRONMENT = 0x00000400
PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE = 0x00020016
WAIT_OBJECT_0 = 0x00000000
WAIT_TIMEOUT = 0x00000102
ERROR_INSUFFICIENT_BUFFER = 122

if IS_WINDOWS:
    import ctypes
    from ctypes import wintypes

    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)

    class COORD(ctypes.Structure):
        _fields_ = [("X", ctypes.c_short), ("Y", ctypes.c_short)]

    class STARTUPINFOW(ctypes.Structure):
        _fields_ = [
            ("cb", wintypes.DWORD),
            ("lpReserved", wintypes.LPWSTR),
            ("lpDesktop", wintypes.LPWSTR),
            ("lpTitle", wintypes.LPWSTR),
            ("dwX", wintypes.DWORD),
            ("dwY", wintypes.DWORD),
            ("dwXSize", wintypes.DWORD),
            ("dwYSize", wintypes.DWORD),
            ("dwXCountChars", wintypes.DWORD),
            ("dwYCountChars", wintypes.DWORD),
            ("dwFillAttribute", wintypes.DWORD),
            ("dwFlags", wintypes.DWORD),
            ("wShowWindow", wintypes.WORD),
            ("cbReserved2", wintypes.WORD),
            ("lpReserved2", ctypes.POINTER(wintypes.BYTE)),
            ("hStdInput", wintypes.HANDLE),
            ("hStdOutput", wintypes.HANDLE),
            ("hStdError", wintypes.HANDLE),
        ]

    class STARTUPINFOEXW(ctypes.Structure):
        _fields_ = [
            ("StartupInfo", STARTUPINFOW),
            ("lpAttributeList", ctypes.c_void_p),
        ]

    class PROCESS_INFORMATION(ctypes.Structure):
        _fields_ = [
            ("hProcess", wintypes.HANDLE),
            ("hThread", wintypes.HANDLE),
            ("dwProcessId", wintypes.DWORD),
            ("dwThreadId", wintypes.DWORD),
        ]

    HPCON = wintypes.HANDLE

    kernel32.CreatePipe.argtypes = [
        ctypes.POINTER(wintypes.HANDLE),
        ctypes.POINTER(wintypes.HANDLE),
        ctypes.c_void_p,
        wintypes.DWORD,
    ]
    kernel32.CreatePipe.restype = wintypes.BOOL
    kernel32.CloseHandle.argtypes = [wintypes.HANDLE]
    kernel32.CloseHandle.restype = wintypes.BOOL
    kernel32.CreatePseudoConsole.argtypes = [
        COORD,
        wintypes.HANDLE,
        wintypes.HANDLE,
        wintypes.DWORD,
        ctypes.POINTER(HPCON),
    ]
    kernel32.CreatePseudoConsole.restype = ctypes.c_long
    kernel32.ResizePseudoConsole.argtypes = [HPCON, COORD]
    kernel32.ResizePseudoConsole.restype = ctypes.c_long
    kernel32.ClosePseudoConsole.argtypes = [HPCON]
    kernel32.ClosePseudoConsole.restype = None
    kernel32.ReadFile.argtypes = [
        wintypes.HANDLE,
        ctypes.c_void_p,
        wintypes.DWORD,
        ctypes.POINTER(wintypes.DWORD),
        ctypes.c_void_p,
    ]
    kernel32.ReadFile.restype = wintypes.BOOL
    kernel32.WriteFile.argtypes = [
        wintypes.HANDLE,
        ctypes.c_void_p,
        wintypes.DWORD,
        ctypes.POINTER(wintypes.DWORD),
        ctypes.c_void_p,
    ]
    kernel32.WriteFile.restype = wintypes.BOOL
    kernel32.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
    kernel32.OpenProcess.restype = wintypes.HANDLE
    kernel32.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
    kernel32.WaitForSingleObject.restype = wintypes.DWORD
    kernel32.GetExitCodeProcess.argtypes = [
        wintypes.HANDLE,
        ctypes.POINTER(wintypes.DWORD),
    ]
    kernel32.GetExitCodeProcess.restype = wintypes.BOOL
    kernel32.TerminateProcess.argtypes = [wintypes.HANDLE, wintypes.UINT]
    kernel32.TerminateProcess.restype = wintypes.BOOL
    kernel32.InitializeProcThreadAttributeList.argtypes = [
        ctypes.c_void_p,
        wintypes.DWORD,
        wintypes.DWORD,
        ctypes.POINTER(ctypes.c_size_t),
    ]
    kernel32.InitializeProcThreadAttributeList.restype = wintypes.BOOL
    kernel32.UpdateProcThreadAttribute.argtypes = [
        ctypes.c_void_p,
        wintypes.DWORD,
        ctypes.c_size_t,
        ctypes.c_void_p,
        ctypes.c_size_t,
        ctypes.c_void_p,
        ctypes.c_void_p,
    ]
    kernel32.UpdateProcThreadAttribute.restype = wintypes.BOOL
    kernel32.DeleteProcThreadAttributeList.argtypes = [ctypes.c_void_p]
    kernel32.DeleteProcThreadAttributeList.restype = None
    kernel32.CreateProcessW.argtypes = [
        wintypes.LPCWSTR,
        wintypes.LPWSTR,
        ctypes.c_void_p,
        ctypes.c_void_p,
        wintypes.BOOL,
        wintypes.DWORD,
        ctypes.c_void_p,
        wintypes.LPCWSTR,
        ctypes.POINTER(STARTUPINFOW),
        ctypes.POINTER(PROCESS_INFORMATION),
    ]
    kernel32.CreateProcessW.restype = wintypes.BOOL


def _win_error(prefix):
    error = ctypes.get_last_error()
    return OSError(error, f"{prefix}: {ctypes.FormatError(error).strip()}")


def _hresult_error(prefix, hresult):
    # HRESULTs are signed 32-bit values; show the conventional unsigned form.
    unsigned = hresult & 0xFFFFFFFF
    return OSError(unsigned, f"{prefix} failed with HRESULT 0x{unsigned:08X}")


class ConPty:
    """A minimal ConPTY host: output reader thread, input writer, resize."""

    def __init__(self, argv, env, cwd, cols=80, rows=24, ready_path=None):
        if not IS_WINDOWS:
            raise RuntimeError("ConPTY is only available on Windows")
        self.argv = [str(part) for part in argv]
        self.env = dict(env)
        self.cwd = str(cwd)
        self.cols = cols
        self.rows = rows
        self.ready_path = pathlib.Path(ready_path) if ready_path is not None else None
        self.output = bytearray()
        self.lock = threading.Lock()
        self.reader = None
        self.hpc = HPCON()
        self.input_read = wintypes.HANDLE()
        self.input_write = wintypes.HANDLE()
        self.output_read = wintypes.HANDLE()
        self.output_write = wintypes.HANDLE()
        self.process = PROCESS_INFORMATION()
        self.attr_buffer = None
        self.attribute_list = None
        self.exit_code = None
        self.started = False
        self.closed = False

    # -- lifecycle -----------------------------------------------------
    def start(self):
        self._create_pipes()
        hresult = kernel32.CreatePseudoConsole(
            COORD(self.cols, self.rows),
            self.input_read,
            self.output_write,
            0,
            ctypes.byref(self.hpc),
        )
        if hresult != 0:
            self._close_pipe_handles()
            raise _hresult_error("CreatePseudoConsole", hresult)
        # The pseudoconsole owns duplicates of the two ends.
        self._close_handle(self.input_read)
        self._close_handle(self.output_write)
        self.input_read = wintypes.HANDLE()
        self.output_write = wintypes.HANDLE()

        self._start_reader()
        self._create_process()
        self.started = True
        return self

    def _create_pipes(self):
        if not kernel32.CreatePipe(
            ctypes.byref(self.input_read),
            ctypes.byref(self.input_write),
            None,
            0,
        ):
            raise _win_error("CreatePipe(input)")
        if not kernel32.CreatePipe(
            ctypes.byref(self.output_read),
            ctypes.byref(self.output_write),
            None,
            0,
        ):
            self._close_pipe_handles()
            raise _win_error("CreatePipe(output)")

    def _start_reader(self):
        def read_loop():
            while True:
                buffer = ctypes.create_string_buffer(65536)
                read = wintypes.DWORD()
                ok = kernel32.ReadFile(
                    self.output_read,
                    buffer,
                    ctypes.sizeof(buffer),
                    ctypes.byref(read),
                    None,
                )
                if not ok or read.value == 0:
                    break
                with self.lock:
                    self.output.extend(buffer.raw[: read.value])

        self.reader = threading.Thread(
            target=read_loop, name="conpty-output", daemon=True
        )
        self.reader.start()

    def _create_process(self):
        size = ctypes.c_size_t(0)
        kernel32.InitializeProcThreadAttributeList(None, 1, 0, ctypes.byref(size))
        error = ctypes.get_last_error()
        if error != ERROR_INSUFFICIENT_BUFFER:
            raise _win_error("InitializeProcThreadAttributeList(size)")
        self.attr_buffer = ctypes.create_string_buffer(size.value)
        attribute_list = ctypes.cast(self.attr_buffer, ctypes.c_void_p)
        if not kernel32.InitializeProcThreadAttributeList(
            attribute_list, 1, 0, ctypes.byref(size)
        ):
            raise _win_error("InitializeProcThreadAttributeList")
        self.attribute_list = attribute_list

        if not kernel32.UpdateProcThreadAttribute(
            attribute_list,
            0,
            PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
            ctypes.c_void_p(self.hpc.value),
            ctypes.sizeof(HPCON),
            None,
            None,
        ):
            raise _win_error("UpdateProcThreadAttribute(PSEUDOCONSOLE)")

        startup = STARTUPINFOEXW()
        startup.StartupInfo.cb = ctypes.sizeof(STARTUPINFOEXW)
        startup.lpAttributeList = attribute_list
        command_line = subprocess.list2cmdline(self.argv)
        command_buffer = ctypes.create_unicode_buffer(command_line)
        environment = "\0".join(
            f"{key}={value}"
            for key, value in sorted(self.env.items(), key=lambda item: item[0].upper())
        )
        environment += "\0\0"
        environment_buffer = ctypes.create_unicode_buffer(environment)

        created = kernel32.CreateProcessW(
            None,
            command_buffer,
            None,
            None,
            False,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
            ctypes.cast(environment_buffer, ctypes.c_void_p),
            self.cwd,
            ctypes.byref(startup.StartupInfo),
            ctypes.byref(self.process),
        )
        if not created:
            raise _win_error(f"CreateProcessW({self.argv[0]})")

    def snapshot(self):
        with self.lock:
            return bytes(self.output)

    def write(self, data):
        view = memoryview(bytes(data))
        offset = 0
        while offset < len(view):
            chunk = view[offset:].tobytes()
            buffer = ctypes.create_string_buffer(chunk)
            written = wintypes.DWORD()
            if not kernel32.WriteFile(
                self.input_write,
                buffer,
                len(chunk),
                ctypes.byref(written),
                None,
            ):
                raise _win_error("WriteFile(ConPTY input)")
            if written.value == 0:
                raise OSError("WriteFile(ConPTY input) wrote no bytes")
            offset += written.value

    def resize(self, cols, rows):
        self.cols, self.rows = cols, rows
        hresult = kernel32.ResizePseudoConsole(self.hpc, COORD(cols, rows))
        if hresult != 0:
            raise _hresult_error("ResizePseudoConsole", hresult)
        return {"cols": cols, "rows": rows}

    def poll_exit(self):
        if not self.started or self.exit_code is not None:
            return self.exit_code
        result = kernel32.WaitForSingleObject(self.process.hProcess, 0)
        if result == WAIT_OBJECT_0:
            self.exit_code = self._read_exit_code()
        return self.exit_code

    def _read_exit_code(self):
        code = wintypes.DWORD()
        if not kernel32.GetExitCodeProcess(self.process.hProcess, ctypes.byref(code)):
            raise _win_error("GetExitCodeProcess")
        return int(code.value)

    def wait(self, timeout):
        if not self.started:
            raise RuntimeError("ConPTY process was not started")
        result = kernel32.WaitForSingleObject(
            self.process.hProcess, max(0, int(timeout * 1000))
        )
        timed_out = result == WAIT_TIMEOUT
        if timed_out:
            kernel32.TerminateProcess(self.process.hProcess, 1)
            kernel32.WaitForSingleObject(self.process.hProcess, 5000)
        self.exit_code = self._read_exit_code()
        self._drain_after_exit()
        return {"exit_code": self.exit_code, "timed_out": timed_out}

    def terminate(self):
        if self.started and self.poll_exit() is None:
            # The ConPTY client is the console-mode probe, not the editor.
            # Give the editor a chance to leave cleanly through its own exit
            # key before killing the wrapper.  Closing the pseudoconsole also
            # disconnects the child if the probe is terminated.
            try:
                self.write(b"\x03\x03")
            except OSError:
                pass
            if kernel32.WaitForSingleObject(self.process.hProcess, 1500) == WAIT_TIMEOUT:
                kernel32.TerminateProcess(self.process.hProcess, 1)
                kernel32.WaitForSingleObject(self.process.hProcess, 5000)
            self.exit_code = self._read_exit_code()

    def _drain_after_exit(self):
        # Give conhost a moment to forward the editor's final leave sequences.
        deadline = time.monotonic() + 3
        last = -1
        stable = 0
        while time.monotonic() < deadline:
            length = len(self.snapshot())
            if length == last:
                stable += 1
                if stable >= 6:
                    return
            else:
                stable = 0
            last = length
            time.sleep(0.05)

    def close(self):
        if self.closed:
            return
        self.closed = True
        if self.started:
            self.terminate()
        if self.hpc and self.hpc.value:
            kernel32.ClosePseudoConsole(self.hpc)
            self.hpc = HPCON()
        self._close_handle(self.input_write)
        self.input_write = wintypes.HANDLE()
        if self.reader is not None:
            self.reader.join(timeout=5)
        self._close_handle(self.output_read)
        self.output_read = wintypes.HANDLE()
        if self.attribute_list is not None:
            kernel32.DeleteProcThreadAttributeList(self.attribute_list)
            self.attribute_list = None
        self.attr_buffer = None
        if self.process.hThread:
            self._close_handle(self.process.hThread)
            self.process.hThread = wintypes.HANDLE()
        if self.process.hProcess:
            self._close_handle(self.process.hProcess)
            self.process.hProcess = wintypes.HANDLE()

    def _close_handle(self, handle):
        # HANDLE fields read from PROCESS_INFORMATION are Python integers.
        # Both those and standalone ctypes handles are false when null.
        if handle:
            kernel32.CloseHandle(handle)

    def _close_pipe_handles(self):
        for name in ("input_read", "input_write", "output_read", "output_write"):
            handle = getattr(self, name)
            self._close_handle(handle)
            setattr(self, name, wintypes.HANDLE())


# ---------------------------------------------------------------------------
# Pure helpers (self-tested on any host)
# ---------------------------------------------------------------------------
def analyze_observables(data):
    """Extract the VT-mode and prompt observables from raw ConPTY output."""
    return {
        "alt_screen_enter": b"\x1b[?1049h" in data,
        "alt_screen_leave": b"\x1b[?1049l" in data,
        "bracketed_paste_on": b"\x1b[?2004h" in data,
        "bracketed_paste_off": b"\x1b[?2004l" in data,
        "cursor_show": b"\x1b[?25h" in data,
        "prompt": b"> " in data,
    }


def _mode_value(entry):
    if not isinstance(entry, dict) or not entry.get("ok"):
        return None
    return entry.get("value")


def analyze_console_modes(probe):
    """Summarize before/samples/after console modes from the probe result."""
    result = {
        "available": False,
        "error": None,
        "sample_count": 0,
        "streams": {},
    }
    if not isinstance(probe, dict):
        result["error"] = "probe result missing or not a JSON object"
        return result
    result["error"] = probe.get("error")
    samples = probe.get("samples") if isinstance(probe.get("samples"), list) else []
    result["sample_count"] = len(samples)
    before = probe.get("before") if isinstance(probe.get("before"), dict) else {}
    after = probe.get("after") if isinstance(probe.get("after"), dict) else {}
    available_streams = set()
    for stream in ("input", "output", "error"):
        before_value = _mode_value(before.get(stream))
        after_value = _mode_value(after.get(stream))
        sample_values = [
            _mode_value(sample.get(stream))
            for sample in samples
            if isinstance(sample, dict)
        ]
        changed = (
            before_value is not None
            and any(value is not None and value != before_value for value in sample_values)
        )
        restored = (
            before_value is not None
            and after_value is not None
            and before_value == after_value
        )
        stream_result = {
            "before": before_value,
            "after": after_value,
            "changed_during": changed,
            "restored": restored,
        }
        if before_value is not None and after_value is not None:
            available_streams.add(stream)
        if before_value is None:
            stream_result["error"] = "before mode unavailable"
        elif after_value is None:
            stream_result["error"] = "after mode unavailable"
        result["streams"][stream] = stream_result
    result["available"] = {"input", "output"} <= available_streams
    return result


def scenario_semantics(observations):
    """The stable subset compared against an official Pi binary."""
    return {
        "exit_zero": observations.get("exit_zero"),
        "alt_screen_entered": observations.get("alt_screen_enter"),
        "alt_screen_left": observations.get("alt_screen_leave"),
        "bracketed_paste_on": observations.get("bracketed_paste_on"),
        "bracketed_paste_off": observations.get("bracketed_paste_off"),
        "cursor_show": observations.get("cursor_show"),
        "typed_text_seen": observations.get("typed_text_seen"),
        "paste_marker_seen": observations.get("paste_marker_seen"),
        "alive_after_ctrl_c": observations.get("alive_after_ctrl_c"),
        "resize_redraw": observations.get("resize_redraw"),
        "input_mode_during_foreground": observations.get("input_mode_during_foreground"),
        "input_mode_after_foreground": observations.get("input_mode_after_foreground"),
        "foreground_received_draft": observations.get("foreground_received_draft"),
        "foreground_cooked_input": observations.get("foreground_cooked_input"),
        "foreground_returned_draft": observations.get("foreground_returned_draft"),
        "foreground_resumed_raw_input": observations.get("foreground_resumed_raw_input"),
        "shell_child_cancelled": observations.get("shell_child_cancelled"),
        "input_mode_changed": observations.get("console_input_changed"),
        "input_mode_restored": observations.get("console_input_restored"),
        "output_mode_restored": observations.get("console_output_restored"),
    }


def binary_failed(report):
    """True when a binary report contains a setup failure or a failed scenario."""
    if report.get("failure"):
        return True
    scenarios = report.get("scenarios")
    if not isinstance(scenarios, dict):
        return True
    return any(
        not isinstance(scenario, dict) or scenario.get("status") != "pass"
        for scenario in scenarios.values()
    )


def compare_reports(rust, reference):
    mismatches = []
    for scenario in sorted(set(rust["scenarios"]) & set(reference["scenarios"])):
        left = scenario_semantics(rust["scenarios"][scenario]["observations"])
        right = scenario_semantics(reference["scenarios"][scenario]["observations"])
        for key in left:
            if left[key] != right[key]:
                mismatches.append(
                    {
                        "scenario": scenario,
                        "observable": key,
                        "rust": left[key],
                        "reference": right[key],
                    }
                )
    return mismatches


def output_text(data, limit=6000):
    tail = bytes(data[-limit:])
    return tail.decode("utf-8", "backslashreplace")


# ---------------------------------------------------------------------------
# Isolated test data
# ---------------------------------------------------------------------------
def write_test_config(root, mode):
    agent = root / "agent"
    project = root / "project"
    temp = root / "tmp"
    for directory in (agent, project, temp):
        directory.mkdir(parents=True, exist_ok=True)
    models = {
        "providers": {
            "fixture": {
                "name": "Offline fixture",
                "api": "openai-completions",
                "apiKey": "fixture",
                "baseUrl": "http://127.0.0.1:1/v1",
                "models": [
                    {
                        "id": "offline",
                        "name": "Offline fixture",
                        "contextWindow": 8192,
                        "maxTokens": 1024,
                    }
                ],
            }
        }
    }
    settings = {
        "quietStartup": True,
        "fullscreenExitOutput": "resume-hint",
        "hideThinkingBlock": True,
        "tuiMode": mode,
        "defaultProvider": "fixture",
        "defaultModel": "offline",
        "enabledModels": ["fixture/offline"],
    }
    if mode == "regular":
        shutil.copyfile(PROBE, project / "console_mode_probe.py")
        settings["externalEditor"] = "python console_mode_probe.py --edit"
    (agent / "models.json").write_text(
        json.dumps(models, indent=2) + "\n", encoding="utf-8"
    )
    (agent / "settings.json").write_text(
        json.dumps(settings, indent=2) + "\n", encoding="utf-8"
    )
    return agent, project, temp


def isolated_env(root, agent, temp):
    env = dict(os.environ)
    for key in list(env):
        if (
            key.endswith(("_API_KEY", "_TOKEN"))
            or key.startswith(("ANTHROPIC_", "AWS_", "AZURE_OPENAI_", "GOOGLE_", "HF_"))
            or key
            in {
                "COPILOT_GITHUB_TOKEN",
                "GITHUB_TOKEN",
                "OPENAI_API_KEY",
                "OPENROUTER_API_KEY",
                "PI_API_KEY",
                "PI_CODING_AGENT_DIR",
                "PI_CODING_AGENT_SESSION_DIR",
                "PI_PACKAGE_DIR",
                "NO_COLOR",
            }
        ):
            env.pop(key, None)
    env.update(
        {
            "HOME": str(root),
            "USERPROFILE": str(root),
            "HOMEDRIVE": root.drive or "C:",
            "HOMEPATH": str(root)[2:] if root.drive else str(root),
            "APPDATA": str(root / "appdata"),
            "LOCALAPPDATA": str(root / "localappdata"),
            "TEMP": str(temp),
            "TMP": str(temp),
            "PI_CODING_AGENT_DIR": str(agent),
            "PI_OFFLINE": "1",
            "PI_SKIP_VERSION_CHECK": "1",
        }
    )
    (root / "appdata").mkdir(exist_ok=True)
    (root / "localappdata").mkdir(exist_ok=True)
    return env


# ---------------------------------------------------------------------------
# Scenario execution
# ---------------------------------------------------------------------------
class ScenarioFailure(AssertionError):
    pass


def wait_for(pty, predicate, timeout, description):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        data = pty.snapshot()
        if predicate(data):
            return data
        exit_code = pty.poll_exit()
        if exit_code is not None:
            raise ScenarioFailure(
                f"{description}: process exited with {exit_code}; tail={output_text(data, 3000)!r}"
            )
        time.sleep(0.03)
    raise ScenarioFailure(
        f"{description}: timed out after {timeout}s; tail={output_text(pty.snapshot(), 3000)!r}"
    )


def wait_for_startup(pty, timeout):
    """Wait until the probe sees raw input mode and the first frame settles.

    Screen contents are not a reliable readiness signal: the fullscreen UI uses
    an extension-provided editor widget without the plain ``> `` prefix used by
    the default layout, and ConPTY may coalesce the initial escape sequences.
    The console-mode probe therefore writes a sidecar marker when the input
    mode first changes, which is the editor's raw-mode handshake.
    """
    if pty.ready_path is None:
        raise ScenarioFailure("startup: no console-mode ready path was configured")
    deadline = time.monotonic() + timeout
    ready = None
    while time.monotonic() < deadline:
        if pty.ready_path.is_file():
            try:
                ready = json.loads(pty.ready_path.read_text(encoding="utf-8"))
                break
            except (OSError, json.JSONDecodeError):
                pass
        exit_code = pty.poll_exit()
        if exit_code is not None:
            raise ScenarioFailure(
                f"startup: process exited with {exit_code}; "
                f"tail={output_text(pty.snapshot(), 3000)!r}"
            )
        time.sleep(0.02)
    if ready is None:
        raise ScenarioFailure(
            f"startup: editor never entered raw input mode; "
            f"tail={output_text(pty.snapshot(), 3000)!r}"
        )

    # Regular mode can become raw before it paints or enables bracketed
    # paste.  Wait for that editor handshake, then let the first frame settle.
    paste_deadline = min(deadline, time.monotonic() + 5.0)
    while time.monotonic() < paste_deadline:
        data = pty.snapshot()
        if b"\x1b[?2004h" in data:
            break
        exit_code = pty.poll_exit()
        if exit_code is not None:
            raise ScenarioFailure(
                f"startup: process exited with {exit_code}; "
                f"tail={output_text(data, 3000)!r}"
            )
        time.sleep(0.03)
    time.sleep(0.2)
    last = -1
    stable = 0
    while time.monotonic() < deadline:
        data = pty.snapshot()
        if len(data) == last:
            stable += 1
            if stable >= 10:
                return {"ready": ready, "output": data}
        else:
            stable = 0
            last = len(data)
        exit_code = pty.poll_exit()
        if exit_code is not None:
            raise ScenarioFailure(
                f"startup: process exited with {exit_code}; "
                f"tail={output_text(data, 3000)!r}"
            )
        time.sleep(0.03)
    raise ScenarioFailure(
        f"startup: output never became idle after raw mode; "
        f"tail={output_text(pty.snapshot(), 3000)!r}"
    )


def wait_for_growth(pty, before, timeout, description="resize"):
    deadline = time.monotonic() + timeout
    last = -1
    stable = 0
    while time.monotonic() < deadline:
        data = pty.snapshot()
        if len(data) > before:
            if len(data) == last:
                stable += 1
                if stable >= 6:
                    return data
            else:
                stable = 0
            last = len(data)
        exit_code = pty.poll_exit()
        if exit_code is not None:
            raise ScenarioFailure(
                f"{description}: process exited with {exit_code}; "
                f"tail={output_text(data, 3000)!r}"
            )
        time.sleep(0.03)
    raise ScenarioFailure(
        f"{description}: no redraw after {timeout}s; "
        f"tail={output_text(pty.snapshot(), 3000)!r}"
    )


def inject_via_probe(pty, control_path, ack_path, sequence, text, timeout):
    """Ask the probe to inject exact console key events.

    ConPTY's VT input parser consumes bracketed-paste markers, so writing the
    paste sequence to the pseudoconsole input pipe would drop the markers.
    The probe writes synthesized key events to the shared console input buffer
    instead.  A zero virtual key makes conhost pass each Unicode character
    through unchanged.
    """
    payload = {"id": sequence, "text": text}
    temporary = control_path.with_name(control_path.name + ".tmp")
    temporary.write_text(json.dumps(payload) + "\n", encoding="utf-8")
    for attempt in range(20):
        try:
            os.replace(temporary, control_path)
            break
        except PermissionError:
            if attempt == 19:
                raise
            time.sleep(0.01)
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            ack = json.loads(ack_path.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            ack = None
        if isinstance(ack, dict) and ack.get("id") == sequence:
            if ack.get("error"):
                raise ScenarioFailure(
                    f"probe input injection failed: {ack['error']}"
                )
            if ack.get("written") != len(text):
                raise ScenarioFailure(
                    "probe input injection wrote "
                    f"{ack.get('written')} of {len(text)} characters"
                )
            return ack
        exit_code = pty.poll_exit()
        if exit_code is not None:
            raise ScenarioFailure(
                f"input injection: process exited with {exit_code}"
            )
        time.sleep(0.01)
    raise ScenarioFailure(
        "input injection timed out; tail="
        f"{output_text(pty.snapshot(), 3000)!r}"
    )


def wait_for_quiet(pty, timeout, required=()):
    deadline = time.monotonic() + timeout
    last = -1
    stable = 0
    while time.monotonic() < deadline:
        data = pty.snapshot()
        if all(item in data for item in required):
            if len(data) == last:
                stable += 1
                if stable >= 6:
                    return data
            else:
                stable = 0
            last = len(data)
        exit_code = pty.poll_exit()
        if exit_code is not None:
            raise ScenarioFailure(
                f"unexpected exit {exit_code}; tail={output_text(data, 3000)!r}"
            )
        time.sleep(0.03)
    missing = [item for item in required if item not in pty.snapshot()]
    raise ScenarioFailure(
        f"output did not settle (missing {missing!r}); tail={output_text(pty.snapshot(), 3000)!r}"
    )


def _check(checks, name, ok, detail=None, pending=False):
    status = "pending" if pending else ("pass" if ok else "fail")
    entry = {"name": name, "status": status}
    if detail is not None:
        entry["detail"] = detail
    checks.append(entry)
    return status


def _read_probe(path):
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except FileNotFoundError:
        return {"error": f"probe result not written: {path}", "samples": []}
    except (OSError, json.JSONDecodeError) as error:
        return {"error": f"probe result unreadable: {error}", "samples": []}


def check_shell_cancellation(project, pty, send, timeout):
    # A held child makes it possible to distinguish actual cancellation from
    # an early prompt redraw while the user's command is still running.
    (project / "held_shell.py").write_text(
        "import os, time\nfrom pathlib import Path\n"
        "Path('child.tmp').write_text(str(os.getpid()))\n"
        "Path('child.tmp').replace('child.pid')\n"
        "while not Path('release-child').exists(): time.sleep(.05)\n",
        encoding="utf-8",
    )
    handle = None
    try:
        send(b"!python held_shell.py\r")
        pid_file = project / "child.pid"
        wait_for(pty, lambda _: pid_file.exists(), timeout, "shell child startup")
        synchronize = 0x00100000
        handle = kernel32.OpenProcess(synchronize, False, int(pid_file.read_text()))
        if not handle:
            raise _win_error("OpenProcess(shell child)")
        if kernel32.WaitForSingleObject(handle, 0) != WAIT_TIMEOUT:
            raise ScenarioFailure("Shell child exited before Escape")
        send(b"\x1b")
        wait_for(pty, lambda _: kernel32.WaitForSingleObject(handle, 0) == WAIT_OBJECT_0,
                 timeout, "Escape to stop shell child")
    finally:
        (project / "release-child").touch()
        if handle:
            kernel32.CloseHandle(handle)


def run_scenario(exe, label, mode, root, timeout, cols=80, rows=24, log_dir=None):
    scenario = f"{mode}-{'ctrl-c' if mode == 'fullscreen' else 'quit'}"
    root.mkdir(parents=True, exist_ok=True)
    agent, project, temp = write_test_config(root, mode)
    env = isolated_env(root, agent, temp)
    probe_path = root / "console-mode.json"
    ready_path = root / "console-ready.json"
    control_path = root / "console-input.json"
    ack_path = root / "console-input-ack.json"
    args = [
        sys.executable,
        str(PROBE),
        "--result",
        str(probe_path),
        "--ready",
        str(ready_path),
        "--control",
        str(control_path),
        "--ack",
        str(ack_path),
        "--",
        str(exe),
        "--no-session",
        "--offline",
        "--approve",
        "--provider",
        "fixture",
        "--model",
        "offline",
        "--tui-mode",
        mode,
    ]
    pty = ConPty(args, env, project, cols, rows, ready_path=ready_path)
    checks = []
    observations = {
        "scenario": scenario,
        "binary_label": label,
        "mode": mode,
        "argv": [str(exe)],
    }
    failure = None
    sequence = [0]

    def send(data):
        sequence[0] += 1
        if isinstance(data, bytes):
            data = data.decode("utf-8")
        return inject_via_probe(pty, control_path, ack_path, sequence[0], data, timeout)

    try:
        pty.start()
        startup_result = wait_for_startup(pty, timeout)
        observations["startup_ready"] = startup_result["ready"]
        startup = startup_result["output"]
        observations["startup"] = analyze_observables(startup)
        _check(checks, "process_alive_at_startup", True)
        ready = startup_result["ready"]
        _check(
            checks,
            "startup_raw_mode_observed",
            ready.get("input") is not None
            and ready.get("input") != ready.get("before_input"),
            ready,
        )
        _check(
            checks,
            "bracketed_paste_enabled",
            observations["startup"]["bracketed_paste_on"],
        )
        if mode == "fullscreen":
            _check(
                checks,
                "alternate_screen_entered",
                observations["startup"]["alt_screen_enter"],
            )
            draft = b"typed-text"
            echo_start = len(pty.snapshot())
            send(draft)
            # The fullscreen UI may style the draft or place a cursor cell
            # inside it.  "typed" is long enough to avoid a false positive
            # from startup text while tolerating per-token styling.
            typed = wait_for(
                pty,
                lambda data: b"typed" in data[echo_start:],
                timeout,
                "typing echo",
            )
            observations["typed_text_seen"] = b"typed" in typed[echo_start:]
            _check(checks, "typing_echoed", observations["typed_text_seen"])

            paste_lines = "\n".join(f"pasted-{index}" for index in range(11))
            marker = b"[paste #1 +11 lines]"
            send("\x1b[200~" + paste_lines + "\x1b[201~")
            pasted = wait_for(
                pty,
                lambda data: marker in data,
                timeout,
                "bracketed paste marker",
            )
            observations["paste_marker_seen"] = marker in pasted
            observations["paste_marker"] = marker.decode()
            _check(checks, "paste_marker_seen", observations["paste_marker_seen"])

            before_resize = len(pty.snapshot())
            pty.resize(100, 31)
            after_resize = wait_for_growth(pty, before_resize, timeout)
            observations["resize"] = {
                "cols": 100,
                "rows": 31,
                "output_grew": len(after_resize) > before_resize,
                "delta": len(after_resize) - before_resize,
            }
            observations["resize_redraw"] = observations["resize"]["output_grew"]
            _check(
                checks,
                "resize_alive",
                pty.poll_exit() is None,
                observations["resize"],
            )
            _check(
                checks,
                "resize_redraw",
                observations["resize_redraw"],
                observations["resize"],
            )

            before_clear = len(pty.snapshot())
            send(b"\x15")  # Ctrl+U
            cleared = wait_for_growth(
                pty, before_clear, timeout, description="Ctrl+U clear"
            )
            new_output = cleared[before_clear:]
            observations["clear"] = {
                "redrawn": bool(new_output),
                "escape_output": b"\x1b[" in new_output,
                "paste_marker_removed": marker not in new_output,
            }
            _check(
                checks,
                "ctrl_u_clears_draft",
                observations["clear"]["redrawn"]
                and observations["clear"]["paste_marker_removed"],
                observations["clear"],
            )

            send(b"\x03")
            wait_for_quiet(pty, timeout)
            observations["alive_after_ctrl_c"] = pty.poll_exit() is None
            _check(
                checks,
                "single_ctrl_c_keeps_editor_alive",
                observations["alive_after_ctrl_c"],
            )

            # The editor treats two Ctrl+C bytes within 500 ms as exit.  Wait
            # past the first interrupt's window, then send the pair together.
            time.sleep(0.7)
            send(b"\x03\x03")
            exit_result = pty.wait(timeout)
        else:
            _check(
                checks,
                "regular_mode_has_no_alt_screen",
                not observations["startup"]["alt_screen_enter"],
            )
            start = len(pty.snapshot())
            send(b"original-draft")
            wait_for(pty, lambda data: b"original-draft" in data[start:], timeout, "original draft")
            handoff = send(b"\x07")
            foreground_path = project / "foreground.json"
            wait_for(pty, lambda _: foreground_path.exists(), timeout, "external editor launch")
            report = json.loads(foreground_path.read_text(encoding="utf-8"))
            observations["foreground_received_draft"] = report["received"] == "original-draft"
            _check(checks, "external_editor_received_draft", observations["foreground_received_draft"], report)
            # ENABLE_LINE_INPUT and ENABLE_ECHO_INPUT are the cooked input bits.
            foreground_mode = report["console"]["input"]
            observations["input_mode_during_foreground"] = foreground_mode.get("value")
            observations["foreground_cooked_input"] = (
                foreground_mode.get("ok") and foreground_mode["value"] & 0x6 == ready["before_input"] & 0x6
            )
            _check(checks, "foreground_cooked_input", observations["foreground_cooked_input"], foreground_mode)
            wait_for(pty, lambda data: b"returned-draft" in data[start:], timeout, "edited draft in resumed TUI")
            observations["foreground_returned_draft"] = True
            _check(checks, "external_editor_returned_draft", True)
            cleared = send(b"\x15")
            editor_mode = handoff["input_mode"]
            observations["input_mode_after_foreground"] = cleared["input_mode"].get("value")
            observations["foreground_resumed_raw_input"] = (
                editor_mode.get("ok") and editor_mode == cleared["input_mode"]
                and editor_mode["value"] != ready["before_input"]
            )
            _check(checks, "foreground_resumed_raw_input", observations["foreground_resumed_raw_input"],
                   {"before": editor_mode, "resumed": cleared["input_mode"]})
            wait_for_quiet(pty, timeout)
            check_shell_cancellation(project, pty, send, timeout)
            observations["shell_child_cancelled"] = True
            _check(checks, "escape_stopped_shell_child", True)
            wait_for_quiet(pty, timeout)
            draft = b"/quit"
            echo_start = len(pty.snapshot())
            send(draft)
            typed = wait_for(
                pty,
                lambda data: draft in data[echo_start:],
                timeout,
                "typing /quit",
            )
            observations["typed_text_seen"] = draft in typed[echo_start:]
            _check(checks, "typing_echoed", observations["typed_text_seen"])
            send(b"\r")
            exit_result = pty.wait(timeout)

        exit_code = exit_result["exit_code"]
        observations["exit"] = exit_result
        observations["probe_exit_zero"] = exit_code == 0
        _check(
            checks,
            "console_probe_wrapper_exit_zero",
            exit_code == 0 and not exit_result["timed_out"],
            exit_result,
        )
        probe = _read_probe(probe_path)
        observations["child_exit"] = probe.get("child_exit")
        observations["exit_zero"] = probe.get("child_exit") == 0
        _check(
            checks,
            "clean_exit",
            not exit_result["timed_out"] and observations["exit_zero"],
            {"probe": exit_result, "child_exit": observations.get("child_exit")},
        )
        final_data = pty.snapshot()
        observations["final"] = analyze_observables(final_data)
        observations["alt_screen_leave"] = observations["final"]["alt_screen_leave"]
        observations["bracketed_paste_off"] = observations["final"][
            "bracketed_paste_off"
        ]
        observations["cursor_show"] = observations["final"]["cursor_show"]
        if mode == "fullscreen":
            _check(
                checks,
                "alternate_screen_left",
                observations["final"]["alt_screen_leave"],
            )
        else:
            _check(
                checks,
                "alternate_screen_leave_matches_enter",
                observations["final"]["alt_screen_leave"]
                == observations["startup"]["alt_screen_enter"],
            )
        _check(
            checks,
            "bracketed_paste_disabled",
            observations["final"]["bracketed_paste_off"],
        )
        _check(checks, "cursor_shown", observations["final"]["cursor_show"])

        modes = analyze_console_modes(probe)
        observations["console_modes"] = modes
        _check(
            checks,
            "console_probe_result",
            modes["error"] is None and modes["available"],
            {"error": modes["error"], "sample_count": modes["sample_count"]},
        )
        input_mode = modes["streams"].get("input", {})
        output_mode = modes["streams"].get("output", {})
        observations["console_input_changed"] = input_mode.get("changed_during")
        observations["console_input_restored"] = input_mode.get("restored")
        observations["console_output_restored"] = output_mode.get("restored")
        _check(
            checks,
            "console_input_entered_raw_mode",
            bool(input_mode.get("changed_during")),
            input_mode,
        )
        _check(
            checks,
            "console_input_restored",
            bool(input_mode.get("restored")),
            input_mode,
        )
        _check(
            checks,
            "console_output_restored",
            bool(output_mode.get("restored")),
            output_mode,
        )
    except BaseException as error:  # noqa: BLE001 - turn all failures into a report
        failure = {
            "type": type(error).__name__,
            "message": str(error),
            "traceback": traceback.format_exc(),
        }
        _check(checks, "scenario_completed", False, failure)
        if pty.started and pty.poll_exit() is None:
            pty.terminate()
    finally:
        try:
            pty.close()
        except BaseException as error:  # noqa: BLE001
            if failure is None:
                failure = {
                    "type": type(error).__name__,
                    "message": str(error),
                    "traceback": traceback.format_exc(),
                }
                _check(checks, "conpty_closed", False, failure)
        observations["output_tail"] = output_text(pty.snapshot())
        observations["output_bytes"] = len(pty.snapshot())
        if log_dir is not None:
            try:
                log_dir.mkdir(parents=True, exist_ok=True)
                prefix = f"{label}.{scenario}"
                (log_dir / f"{prefix}.raw").write_bytes(pty.snapshot())
                if probe_path.exists():
                    shutil.copyfile(
                        probe_path, log_dir / f"{prefix}.console-mode.json"
                    )
            except OSError as error:
                observations["log_error"] = f"{type(error).__name__}: {error}"

    failed = [check for check in checks if check["status"] == "fail"]
    pending = [check for check in checks if check["status"] == "pending"]
    if failure is None and failed:
        failure = {
            "type": "CheckFailure",
            "message": ", ".join(check["name"] for check in failed),
        }
    return {
        "scenario": scenario,
        "status": "fail" if failed or failure else "pass",
        "failure": failure,
        "checks": checks,
        "observations": observations,
        "pending_count": len(pending),
    }


def version_probe(exe, env, cwd, timeout=15):
    try:
        completed = subprocess.run(
            [str(exe), "--version"],
            env=env,
            cwd=str(cwd),
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=timeout,
        )
        return {
            "status": "pass" if completed.returncode == 0 else "fail",
            "exit_code": completed.returncode,
            "stdout": completed.stdout.decode("utf-8", "backslashreplace").strip(),
            "stderr": completed.stderr.decode("utf-8", "backslashreplace").strip(),
        }
    except (OSError, subprocess.TimeoutExpired) as error:
        return {"status": "fail", "error": f"{type(error).__name__}: {error}"}


def run_binary(label, exe, root, timeout, log_dir):
    root.mkdir(parents=True, exist_ok=True)
    version_root = root / "_version"
    agent, project, temp = write_test_config(version_root, "fullscreen")
    env = isolated_env(version_root, agent, temp)
    version = version_probe(exe, env, project)
    scenarios = {}
    for mode in ("fullscreen", "regular"):
        scenario = f"{mode}-{'ctrl-c' if mode == 'fullscreen' else 'quit'}"
        try:
            result = run_scenario(
                exe, label, mode, root / mode, timeout, log_dir=log_dir
            )
        except BaseException as error:  # noqa: BLE001 - keep the other scenario
            result = {
                "scenario": scenario,
                "status": "fail",
                "failure": {
                    "type": type(error).__name__,
                    "message": str(error),
                    "traceback": traceback.format_exc(),
                },
                "checks": [
                    {
                        "name": "scenario_setup",
                        "status": "fail",
                        "detail": f"{type(error).__name__}: {error}",
                    }
                ],
                "observations": {"scenario": scenario, "binary_label": label},
                "pending_count": 0,
            }
        scenarios[result["scenario"]] = result
    return {
        "label": label,
        "path": str(exe),
        "version": version,
        "scenarios": scenarios,
    }


# ---------------------------------------------------------------------------
# Report and CLI
# ---------------------------------------------------------------------------
def summarize(binaries, pending):
    counts = {"pass": 0, "fail": 0, "pending": 0}
    for binary in binaries.values():
        if binary.get("failure"):
            counts["fail"] += 1
        for scenario in binary["scenarios"].values():
            for check in scenario["checks"]:
                counts[check["status"]] += 1
    for check in pending:
        counts[check["status"]] += 1
    return counts


def write_report(report, path):
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(path.name + ".tmp")
    temporary.write_text(
        json.dumps(report, indent=2, sort_keys=True, default=str) + "\n",
        encoding="utf-8",
    )
    os.replace(temporary, path)


def selftest():
    import ast

    checks = []

    def check(name, condition, detail=None):
        checks.append(
            {"name": name, "status": "pass" if condition else "fail", "detail": detail}
        )

    source = PROBE.read_text(encoding="utf-8")
    ast.parse(source)
    check("probe_parses", True)
    compile(source, str(PROBE), "exec")
    check("probe_compiles", True)

    sample = (
        b"\x1b[?1049h\x1b[?2004h> hello\r\x1b[2C"
        b"\x1b[?2004l\x1b[?25h\x1b[?1049l"
    )
    observables = analyze_observables(sample)
    check(
        "observables",
        all(
            observables[key]
            for key in (
                "alt_screen_enter",
                "alt_screen_leave",
                "bracketed_paste_on",
                "bracketed_paste_off",
                "cursor_show",
                "prompt",
            )
        ),
        observables,
    )

    probe = {
        "before": {"input": {"ok": True, "value": 7}, "output": {"ok": True, "value": 3}},
        "samples": [
            {"input": {"ok": True, "value": 0x280}, "output": {"ok": True, "value": 7}}
        ],
        "after": {"input": {"ok": True, "value": 7}, "output": {"ok": True, "value": 3}},
        "error": None,
    }
    modes = analyze_console_modes(probe)
    check("modes_available", modes["available"])
    check("modes_input_changed", modes["streams"]["input"]["changed_during"])
    check("modes_input_restored", modes["streams"]["input"]["restored"])
    check("modes_output_restored", modes["streams"]["output"]["restored"])

    broken = analyze_console_modes({"error": "boom", "samples": []})
    check("modes_missing_reported", not broken["available"] and broken["error"] == "boom")

    rust = {
        "scenarios": {
            "fullscreen-ctrl-c": {
                "status": "pass",
                "observations": {
                    "exit_zero": True,
                    "alt_screen_enter": True,
                    "alt_screen_leave": True,
                    "bracketed_paste_on": True,
                    "bracketed_paste_off": True,
                    "cursor_show": True,
                    "typed_text_seen": True,
                    "paste_marker_seen": True,
                    "alive_after_ctrl_c": True,
                    "resize_redraw": True,
                    "console_input_changed": True,
                    "console_input_restored": True,
                    "console_output_restored": True,
                }
            }
        }
    }
    reference = json.loads(json.dumps(rust))
    check("compare_equal", compare_reports(rust, reference) == [])
    check("binary_failure_reported", not binary_failed(rust))
    failed_scenario = json.loads(json.dumps(rust))
    failed_scenario["scenarios"]["fullscreen-ctrl-c"]["status"] = "fail"
    check("scenario_failure_reported", binary_failed(failed_scenario))
    reference["scenarios"]["fullscreen-ctrl-c"]["observations"][
        "console_input_restored"
    ] = False
    mismatches = compare_reports(rust, reference)
    check(
        "compare_detects_mismatch",
        len(mismatches) == 1
        and mismatches[0]["observable"] == "input_mode_restored",
        mismatches,
    )

    without_reference = pending_checks(False)
    check(
        "pending_without_reference",
        {item["name"] for item in without_reference}
        == {
            "physical_terminal_manual",
            "official_pi_reference",
        },
    )
    with_reference = pending_checks(True)
    check(
        "pending_with_reference",
        {item["name"] for item in with_reference}
        == {"physical_terminal_manual"},
    )

    quoting = subprocess.list2cmdline(
        ["C:\\Program Files\\pi\\pi.exe", "a b", 'c "d']
    )
    check(
        "windows_quoting",
        "Program Files" in quoting and '"c \\"d"' in quoting,
        quoting,
    )

    with tempfile.TemporaryDirectory() as temp:
        root = pathlib.Path(temp)
        agent, project, tmp = write_test_config(root, "fullscreen")
        check("isolated_agent_dir", agent.is_dir() and (agent / "models.json").is_file())
        check("isolated_project_dir", project.is_dir())
        check("isolated_temp_dir", tmp.is_dir())
        settings = json.loads((agent / "settings.json").read_text(encoding="utf-8"))
        check("settings_fullscreen", settings["tuiMode"] == "fullscreen")
        models = json.loads((agent / "models.json").read_text(encoding="utf-8"))
        check(
            "loopback_model",
            models["providers"]["fixture"]["baseUrl"].startswith("http://127.0.0.1:"),
        )
        env = isolated_env(root, agent, tmp)
        check(
            "isolated_env",
            env["PI_CODING_AGENT_DIR"] == str(agent)
            and env["PI_OFFLINE"] == "1"
            and env["HOME"] == str(root)
            and "OPENROUTER_API_KEY" not in env,
        )

        class FakePty:
            def poll_exit(self):
                return None

        control_path = root / "control.json"
        ack_path = root / "ack.json"
        injection = "\x1b[200~hello\x1b[201~"
        write_report({"id": 1, "written": len(injection)}, ack_path)
        ack = inject_via_probe(
            FakePty(), control_path, ack_path, 1, injection, 0.2
        )
        payload = json.loads(control_path.read_text(encoding="utf-8"))
        check(
            "injection_acknowledged",
            ack["written"] == len(injection)
            and payload == {"id": 1, "text": injection},
            {"ack": ack, "payload": payload},
        )
        write_report({"id": 2, "error": "synthetic failure"}, ack_path)
        try:
            inject_via_probe(FakePty(), control_path, ack_path, 2, "x", 0.2)
        except ScenarioFailure as error:
            check("injection_error_reported", "synthetic failure" in str(error))
        else:
            check("injection_error_reported", False)

    failed = [entry for entry in checks if entry["status"] == "fail"]
    for entry in checks:
        print(f"[{entry['status']}] {entry['name']}")
    print(
        json.dumps(
            {"checks": len(checks), "passed": len(checks) - len(failed), "failed": len(failed)},
            sort_keys=True,
        )
    )
    return 1 if failed else 0


def pending_checks(reference_supplied):
    checks = [
        {
            "name": "physical_terminal_manual",
            "status": "pending",
            "detail": (
                "ConPTY covers the Windows console API path; a person must still "
                "check a physical console/Windows Terminal with real keyboard, "
                "clipboard paste, and window drag-resize."
            ),
        },
    ]
    if not reference_supplied:
        checks.append(
            {
                "name": "official_pi_reference",
                "status": "pending",
                "detail": "No official Pi executable was supplied with --reference.",
            }
        )
    return checks


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", help="path to the Rust pi-port.exe under test")
    parser.add_argument("--reference", help="optional official Pi executable")
    parser.add_argument("--report", help="write a JSON report to this path")
    parser.add_argument("--log-dir", help="write raw ConPTY/probe logs here")
    parser.add_argument("--timeout", type=float, default=30.0)
    parser.add_argument("--cols", type=int, default=80)
    parser.add_argument("--rows", type=int, default=24)
    parser.add_argument(
        "--selftest", action="store_true", help="run pure offline checks and exit"
    )
    parser.add_argument(
        "--dry-run", action="store_true", help="print the planned run without ConPTY"
    )
    parser.add_argument(
        "--require-windows",
        action="store_true",
        help="fail instead of skipping when sys.platform is not win32",
    )
    args = parser.parse_args(argv)

    if args.selftest:
        return selftest()
    if args.dry_run:
        levels = ("fullscreen", "regular")
        print(f"driver: {pathlib.Path(__file__).resolve()}")
        print(f"probe:  {PROBE}")
        print(f"rust:   {args.exe or '<required>'} (scenarios: {', '.join(levels)})")
        print(f"reference: {args.reference or '<not supplied; comparison pending>'}")
        print(f"isolated env: temp HOME/USERPROFILE/PI_CODING_AGENT_DIR/TEMP")
        print(f"offline args: --offline --approve --provider fixture --model offline")
        return 0
    if not IS_WINDOWS:
        message = "ConPTY driver requires Windows 10 1809 or newer (sys.platform is not win32)"
        if args.require_windows:
            print(f"ERROR: {message}", file=sys.stderr)
            return 2
        print(f"SKIP: {message}")
        return 0
    if not args.exe:
        parser.error("--exe is required (or use --selftest/--dry-run)")

    exe = pathlib.Path(args.exe).resolve()
    if not exe.is_file():
        print(f"ERROR: executable not found: {exe}", file=sys.stderr)
        return 2
    reference = pathlib.Path(args.reference).resolve() if args.reference else None
    if reference is not None and not reference.is_file():
        print(f"ERROR: reference executable not found: {reference}", file=sys.stderr)
        return 2

    report_path = pathlib.Path(args.report).resolve() if args.report else None
    log_dir = (
        pathlib.Path(args.log_dir).resolve()
        if args.log_dir
        else (report_path.parent / "conpty-logs" if report_path else None)
    )

    report = {
        "schema": 1,
        "driver": str(pathlib.Path(__file__).resolve()),
        "generated_at": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "platform": {
            "system": sys.platform,
            "release": os.uname().release if hasattr(os, "uname") else "",
            "machine": os.environ.get("PROCESSOR_ARCHITECTURE", ""),
            "python": sys.version,
        },
        "argv": sys.argv,
        "binaries": {},
        "pending": pending_checks(reference is not None),
        "reference_comparison": None,
    }
    status = 0
    with tempfile.TemporaryDirectory(prefix="pi-conpty-") as temp:
        root = pathlib.Path(temp)
        for label, binary in (("rust", exe), ("reference", reference)):
            if binary is None:
                continue
            try:
                report["binaries"][label] = run_binary(
                    label, binary, root / label, args.timeout, log_dir
                )
            except BaseException as error:  # noqa: BLE001
                report["binaries"][label] = {
                    "label": label,
                    "path": str(binary),
                    "version": {"status": "fail", "error": str(error)},
                    "scenarios": {},
                    "failure": {
                        "type": type(error).__name__,
                        "message": str(error),
                        "traceback": traceback.format_exc(),
                    },
                }
        if reference is not None:
            rust_report = report["binaries"].get("rust")
            reference_report = report["binaries"].get("reference")
            comparison_error = None
            mismatches = []
            if rust_report is None or reference_report is None:
                comparison_error = "one binary did not produce a report"
            elif binary_failed(rust_report) or binary_failed(reference_report):
                comparison_error = "a binary failed before differential comparison"
            elif not rust_report.get("scenarios") or not reference_report.get("scenarios"):
                comparison_error = "a binary produced no scenarios"
            else:
                rust_scenarios = set(rust_report["scenarios"])
                reference_scenarios = set(reference_report["scenarios"])
                if rust_scenarios != reference_scenarios:
                    comparison_error = (
                        f"scenario mismatch: rust={sorted(rust_scenarios)} "
                        f"reference={sorted(reference_scenarios)}"
                    )
                else:
                    mismatches = compare_reports(rust_report, reference_report)
            report["reference_comparison"] = {
                "status": "pass" if comparison_error is None and not mismatches else "fail",
                "mismatches": mismatches,
            }
            if comparison_error is not None:
                report["reference_comparison"]["error"] = comparison_error

    counts = summarize(report["binaries"], report["pending"])
    if (
        report["reference_comparison"] is not None
        and report["reference_comparison"]["status"] == "fail"
    ):
        counts["fail"] += 1
    report["summary"] = counts
    if counts["fail"]:
        status = 1

    for label, binary in report["binaries"].items():
        print(f"== {label}: {binary['path']}")
        print(f"   version: {json.dumps(binary.get('version'), sort_keys=True)}")
        if "failure" in binary:
            print(f"   FAILED: {binary['failure']['message']}")
        for name, scenario in binary.get("scenarios", {}).items():
            print(f"   {name}: {scenario['status']}")
            for check in scenario["checks"]:
                if check["status"] != "pass":
                    print(
                        f"     [{check['status']}] {check['name']}: "
                        f"{json.dumps(check.get('detail'), sort_keys=True)}"
                    )
    if report["reference_comparison"] is not None:
        comparison = report["reference_comparison"]
        print(f"reference comparison: {comparison['status']}")
        for mismatch in comparison.get("mismatches", []):
            print(f"  MISMATCH {mismatch}")
        if comparison.get("error"):
            print(f"  ERROR {comparison['error']}")
    print("pending:")
    for check in report["pending"]:
        print(f"  [pending] {check['name']}: {check['detail']}")
    print(f"summary: {json.dumps(counts, sort_keys=True)}")

    if report_path is not None:
        write_report(report, report_path)
        print(f"report: {report_path}")
    if log_dir is not None:
        print(f"logs: {log_dir}")
    return status


if __name__ == "__main__":
    raise SystemExit(main())
