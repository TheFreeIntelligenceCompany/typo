"""Run a child on the attached Windows console and record console modes.

This fixture is launched by ``tests/windows/conpty_driver.py`` inside a
ConPTY.  Because a wrapper may receive redirected stdio, the probe opens
CONIN$/CONOUT$ and passes those handles to the child.  It samples the shared
console input/output modes before the child starts, while it runs, and after it
exits.  The driver uses those samples to check that the interactive editor
enabled raw input and restored the original modes on exit.

Usage:
    python console_mode_probe.py --result PATH [--ready PATH] -- EXE [ARGS...]

The result file is JSON.  This script exits 0 when it ran the child and wrote
a result, even when the child itself failed; the driver compares the child's
exit status separately.  When ``--ready`` is supplied, a small JSON marker is
written as soon as the input console mode first differs from the mode observed
before the child started.  The ConPTY driver uses that marker to wait for the
editor to enter raw input mode instead of guessing from screen contents.  With
``--control``/``--ack``, the driver can also ask the probe to inject exact
characters as synthesized console key events; this is required for bracketed
paste because ConPTY's VT input parser consumes the paste markers.
"""
import ctypes
import json
import os
import pathlib
import subprocess
import sys
import time
import traceback
from ctypes import wintypes

KEY_EVENT = 0x0001


class _CharUnion(ctypes.Union):
    _fields_ = [("UnicodeChar", ctypes.c_wchar), ("AsciiChar", ctypes.c_char)]


class _KeyEventRecord(ctypes.Structure):
    _fields_ = [
        ("bKeyDown", wintypes.BOOL),
        ("wRepeatCount", wintypes.WORD),
        ("wVirtualKeyCode", wintypes.WORD),
        ("wVirtualScanCode", wintypes.WORD),
        ("uChar", _CharUnion),
        ("dwControlKeyState", wintypes.DWORD),
    ]


class _EventUnion(ctypes.Union):
    _fields_ = [("KeyEvent", _KeyEventRecord)]


class _InputRecord(ctypes.Structure):
    _fields_ = [("EventType", wintypes.WORD), ("Event", _EventUnion)]


def _kernel32():
    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel32.GetConsoleMode.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.c_uint32)]
    kernel32.GetConsoleMode.restype = ctypes.c_int
    kernel32.WriteConsoleInputW.argtypes = [
        wintypes.HANDLE,
        ctypes.POINTER(_InputRecord),
        wintypes.DWORD,
        ctypes.POINTER(wintypes.DWORD),
    ]
    kernel32.WriteConsoleInputW.restype = wintypes.BOOL
    return kernel32


def _console_handles():
    """Open the console devices, not redirected inherited stdio.

    A wrapper can capture stdout/stderr through pipes or provide NUL as stdin.
    The probe therefore opens CONIN$/CONOUT$ and gives those handles to the
    child so Pi sees a real terminal on all three streams and the probe can
    sample the same input/output console modes.
    """
    import msvcrt

    flags = os.O_RDWR | os.O_BINARY
    # GetConsoleMode needs read access and WriteConsoleInputW needs write
    # access. Hand the descriptors directly to Popen. Python's console I/O
    # wrapper rejects a read/write stream for the output screen buffer.
    input_fd = os.open("CONIN$", flags)
    try:
        output_fd = os.open("CONOUT$", flags)
    except BaseException:
        os.close(input_fd)
        raise
    handles = {
        "input": msvcrt.get_osfhandle(input_fd),
        "output": msvcrt.get_osfhandle(output_fd),
    }
    handles["error"] = handles["output"]
    return input_fd, output_fd, handles


def _mode(kernel32, handle):
    if not handle or handle == ctypes.c_void_p(-1).value:
        return {"ok": False, "error": "console handle unavailable"}
    mode = ctypes.c_uint32()
    if not kernel32.GetConsoleMode(handle, ctypes.byref(mode)):
        return {
            "ok": False,
            "error": ctypes.FormatError(ctypes.get_last_error()).strip(),
            "winerror": ctypes.get_last_error(),
        }
    return {"ok": True, "value": mode.value}


def snapshot(kernel32, handles):
    return {
        "input": _mode(kernel32, handles["input"]),
        "output": _mode(kernel32, handles["output"]),
        "error": _mode(kernel32, handles["error"]),
    }


def _write_console_text(kernel32, handle, text):
    """Write exact characters as synthesized key events.

    A VK_PACKET/0 virtual key makes conhost's VT input translation emit the
    Unicode character unchanged.  This preserves ESC sequences such as
    bracketed-paste markers, which ConPTY's VT input parser would consume.
    """
    if not text:
        return 0
    records = (_InputRecord * len(text))()
    for index, char in enumerate(text):
        record = records[index]
        record.EventType = KEY_EVENT
        record.Event.KeyEvent.bKeyDown = True
        record.Event.KeyEvent.wRepeatCount = 1
        record.Event.KeyEvent.wVirtualKeyCode = 0
        record.Event.KeyEvent.wVirtualScanCode = 0
        record.Event.KeyEvent.uChar.UnicodeChar = char
        record.Event.KeyEvent.dwControlKeyState = 0
    written = wintypes.DWORD()
    if not kernel32.WriteConsoleInputW(handle, records, len(records), ctypes.byref(written)):
        error = ctypes.get_last_error()
        raise OSError(error, ctypes.FormatError(error).strip())
    return written.value


def _apply_control(kernel32, handle, control_path, ack_path, last_id, controls):
    try:
        payload = json.loads(control_path.read_text(encoding="utf-8"))
        sequence = int(payload["id"])
        text = payload["text"]
        if not isinstance(text, str):
            raise TypeError("control text is not a string")
    except (OSError, ValueError, KeyError, TypeError):
        return last_id
    if sequence <= last_id:
        return last_id
    try:
        input_mode = _mode(kernel32, handle)
        written = _write_console_text(kernel32, handle, text)
        controls.append({"id": sequence, "written": written})
        ack = {"id": sequence, "written": written, "input_mode": input_mode}
    except BaseException as error:  # noqa: BLE001 - report the injection failure
        controls.append(
            {
                "id": sequence,
                "error": f"{type(error).__name__}: {error}",
            }
        )
        ack = {"id": sequence, "error": f"{type(error).__name__}: {error}"}
    try:
        write_result(ack_path, ack)
    except OSError as error:
        controls.append({"id": sequence, "ack_error": f"{type(error).__name__}: {error}"})
    return sequence


def write_result(path, result):
    path = pathlib.Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(path.name + ".tmp")
    temporary.write_text(json.dumps(result, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    for attempt in range(20):
        try:
            os.replace(temporary, path)
            return
        except PermissionError:
            if attempt == 19:
                raise
            time.sleep(0.01)


def main(argv):
    if len(argv) == 2 and argv[0] == "--edit":
        input_fd, output_fd, handles = _console_handles()
        try:
            draft = pathlib.Path(argv[1])
            write_result("foreground.json", {
                "console": snapshot(_kernel32(), handles),
                "received": draft.read_text(encoding="utf-8"),
            })
            draft.write_text("returned-draft", encoding="utf-8")
        finally:
            os.close(input_fd)
            os.close(output_fd)
        return 0
    if "--" not in argv:
        print(
            "usage: console_mode_probe.py --result PATH [--ready PATH] -- EXE [ARGS...]",
            file=sys.stderr,
        )
        return 2
    separator = argv.index("--")
    options, child_argv = argv[:separator], argv[separator + 1 :]
    result_path = None
    ready_path = None
    control_path = None
    ack_path = None
    for index, option in enumerate(options):
        if option == "--result" and index + 1 < len(options):
            result_path = options[index + 1]
        elif option == "--ready" and index + 1 < len(options):
            ready_path = options[index + 1]
        elif option == "--control" and index + 1 < len(options):
            control_path = pathlib.Path(options[index + 1])
        elif option == "--ack" and index + 1 < len(options):
            ack_path = pathlib.Path(options[index + 1])
    if result_path is None or not child_argv:
        print("console_mode_probe: --result and a child command are required", file=sys.stderr)
        return 2

    kernel32 = _kernel32()
    input_fd, output_fd, handles = _console_handles()
    result = {
        "probe_pid": os.getpid(),
        "probe_python": sys.executable,
        "probe_python_version": sys.version,
        "child_argv": child_argv,
        "console_streams": {
            name: bool(value) for name, value in handles.items()
        },
        "before": snapshot(kernel32, handles),
        "samples": [],
        "controls": [],
        "after": None,
        "child_exit": None,
        "error": None,
    }
    child = None
    ready_written = False
    ready_error = None
    before_input = result["before"]["input"]
    before_mode = before_input.get("value") if before_input.get("ok") else None
    last_control = 0
    try:
        child = subprocess.Popen(
            child_argv,
            stdin=input_fd,
            stdout=output_fd,
            stderr=subprocess.STDOUT,
        )
        result["child_pid"] = child.pid
        deadline = time.monotonic() + 120
        # Sample fast enough to catch the editor's raw-mode window even on a
        # warm start, but not so fast that the file becomes huge.
        while child.poll() is None:
            sample = snapshot(kernel32, handles)
            result["samples"].append(sample)
            input_mode = sample["input"]
            if (
                ready_path is not None
                and not ready_written
                and before_mode is not None
                and input_mode.get("ok")
                and input_mode.get("value") != before_mode
            ):
                try:
                    write_result(
                        ready_path,
                        {
                            "probe_pid": os.getpid(),
                            "child_pid": child.pid,
                            "before_input": before_mode,
                            "input": input_mode.get("value"),
                            "elapsed_samples": len(result["samples"]),
                        },
                    )
                    ready_written = True
                except OSError as error:
                    ready_error = f"{type(error).__name__}: {error}"
            if control_path is not None and ack_path is not None:
                last_control = _apply_control(
                    kernel32,
                    handles["input"],
                    control_path,
                    ack_path,
                    last_control,
                    result["controls"],
                )
            if time.monotonic() > deadline:
                result["error"] = "child did not exit within 120 seconds"
                child.kill()
                break
            time.sleep(0.02)
        result["child_exit"] = child.wait()
    except BaseException as error:  # noqa: BLE001 - report any launch failure
        result["error"] = f"{type(error).__name__}: {error}"
        result["traceback"] = traceback.format_exc()
        if child is not None and child.poll() is None:
            child.kill()
            child.wait()
    finally:
        # Let conhost finish detaching the child before the final snapshot;
        # a process that genuinely leaves raw mode enabled still reports it.
        time.sleep(0.2)
        result["after"] = snapshot(kernel32, handles)
        result["sample_count"] = len(result["samples"])
        result["ready_written"] = ready_written
        result["ready_error"] = ready_error
        write_result(result_path, result)
        os.close(input_fd)
        os.close(output_fd)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
