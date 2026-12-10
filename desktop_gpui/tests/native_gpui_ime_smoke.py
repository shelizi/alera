"""Actual Windows input to a standalone GPUI Kit fixture; no Host or PTY.

The fixture process/path, explicit argument, foreground HWND and focus are
checked before every batch. No system IME setting is changed.
"""
import argparse
import ctypes
import hashlib
import os
from pathlib import Path
import queue
import re
import shutil
import subprocess
import tempfile
import threading
import time
import uuid

from native_ghostty_input_probe import input_packet, ZHUYIN_SCAN_CODES, native_message_counts

STATE = re.compile(r"GPUI_IME_STATE marked=(true|false) class=(empty|ascii|bopomofo|han|other) chars=([0-9]{1,4}) exact=(true|false)")
PROFILE = re.compile(r"Alera GPUI TSF: profile phase=preedit provider=asus-bopomofo langid=0404 active=true native=true")
NATIVE = re.compile(r"Alera GPUI TSF: native-message class=[a-z-]+")
CONTEXT = re.compile(r"Alera GPUI TSF: context manager=(true|false) thread_focus=(yes|no|unknown) document=(true|false) context=(true|false) view=(owned|none|other|unknown) readonly=(yes|no|unknown) transitory=(yes|no|unknown)")
READY = "GPUI_IME_READY native=true"
INSTALLED = "Alera GPUI TSF: native-message observer=installed"


def parse_state(line):
    match = STATE.fullmatch(line)
    if not match:
        return None
    marked, shape, chars, exact = match.groups()
    return marked == "true", shape, int(chars), exact == "true"


def run(executable, mode="kit", image_name_hash=None):
    import psutil
    import win32api
    import win32gui
    import win32process
    from ctypes import wintypes as W

    executable = executable.resolve()
    live = mode == "workbench-live"
    expected_name = "alera-gpui-desktop.exe" if live else "native_ime_smoke.exe"
    copy_names = ("native_ime_smoke.exe", "alera-gpui-desktop.exe", "aleranative.exe")
    allowed = copy_names if image_name_hash else (expected_name,)
    if os.name != "nt" or executable.name.lower() not in allowed or not executable.is_file():
        raise RuntimeError("Expected the explicitly selected isolated native candidate")
    if image_name_hash:
        if not executable.parent.name.startswith("alera_gpui_ime_name_fixture_"):
            raise RuntimeError("Invalid disposable image-name comparison")
        binary = executable.read_bytes()
        if (hashlib.sha256(binary).hexdigest() != image_name_hash
                or (not live and (b"GPUI_IME_FIXTURE_REFUSED" not in binary
                                 or b"WORKBENCH_LIVE_IME_PASS" in binary))):
            raise RuntimeError("Disposable image-name fixture identity mismatch")
        del binary
    if live:
        # Never launch a shipping executable with this fixture's arguments.
        # Only the debug build of the live Workbench scenario is eligible.
        if not image_name_hash and executable.parent.name.lower() != "debug":
            raise RuntimeError("Workbench live fixture requires target/debug candidate")
        binary = executable.read_bytes()
        if not all(marker in binary for marker in (
                b"WORKBENCH_LIVE_IME_REFUSED", b"WORKBENCH_LIVE_IME_PASS",
                b"ALERA_GPUI_GRAPH_LIVE_IME", b"ALERA_GPUI_WORKBENCH_GRAPH_SMOKE")):
            raise RuntimeError("Candidate is missing the isolated live Workbench scenario")
        del binary
    for proc in psutil.process_iter(["pid", "name"]):
        try:
            if (proc.info["name"] or "").lower() not in (
                    "python.exe", "pythonw.exe", "native_ime_smoke.exe",
                    "alera-gpui-desktop.exe", "aleranative.exe"):
                continue
            if proc.pid == os.getpid():
                continue
            if any(len(a) < 512 and "\n" not in a and
                   (Path(a).name.lower() in ("native_win32_ime_baseline.py", "terminal_stream_isolated_smoke.py")
                    or a == "--isolated-native-ime-smoke"
                    or any(part.startswith("alera_gpui_stream_isolated_") for part in Path(a).parts))
                   for a in proc.cmdline()):
                raise RuntimeError("Another isolated input fixture is active")
        except (psutil.AccessDenied, psutil.NoSuchProcess, OSError, ValueError):
            continue

    if mode not in ("kit", "capture", "capture-late", "capture-nested", "workbench-live"):
        raise ValueError("Unknown standalone fixture mode")
    token = uuid.uuid4().hex
    args = [str(executable), "--isolated-native-ime-smoke", token, mode]
    print("STANDALONE_GPUI_IME_MODE " + mode, flush=True)
    env = {**os.environ, "ALERA_GPUI_TSF_TRACE": "1", "ALERA_GPUI_ISOLATED_INPUT_MARKER": token}
    for key in ("ALERA_GPUI_WORKBENCH_GRAPH_SMOKE", "ALERA_GPUI_GRAPH_SMOKE_SUITE",
                "ALERA_GPUI_GRAPH_LIVE_IME", "ALERA_GPUI_NATIVE_PREVIEW_SMOKE"):
        env.pop(key, None)
    if live:
        env.update(ALERA_GPUI_WORKBENCH_GRAPH_SMOKE="1",
                   ALERA_GPUI_GRAPH_SMOKE_SUITE="ghostty-ime",
                   ALERA_GPUI_GRAPH_LIVE_IME="1")
        env.pop("ALERA_GPUI_GHOSTTY_VISIBLE", None)
        env.pop("ALERA_GPUI_GHOSTTY_MIRROR", None)
    startup = subprocess.STARTUPINFO()
    startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
    startup.wShowWindow = 1
    process = subprocess.Popen(args, env=env, stdin=subprocess.DEVNULL,
                               stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                               startupinfo=startup, creationflags=subprocess.CREATE_NO_WINDOW)
    messages = queue.Queue()
    lines = []
    target = None

    def read():
        for raw in process.stdout:
            line = raw.decode("utf-8", errors="replace").strip()
            if (parse_state(line) is not None or PROFILE.fullmatch(line) or CONTEXT.fullmatch(line)
                    or line in (READY, INSTALLED, "GPUI_IME_PARENT_READY", "GPUI_IME_FOCUS_LOST", "GPUI_IME_READY native=false",
                                "WORKBENCH_LIVE_IME_PASS candidate_exact=1 primary_queue_exact=1 secondary_unchanged=1",
                                "WORKBENCH_GRAPH_SMOKE PASS")
                    or NATIVE.fullmatch(line) and native_message_counts([line])):
                messages.put(line)

    reader = threading.Thread(target=read, daemon=True)
    reader.start()

    def drain():
        while True:
            try:
                line = messages.get_nowait()
            except queue.Empty:
                return
            lines.append(line)
            print(line, flush=True)

    def guard():
        if process.poll() is not None:
            raise RuntimeError("Standalone fixture exited")
        try:
            owned = psutil.Process(process.pid)
            identity = (Path(owned.exe()).resolve(), list(owned.cmdline()[1:]))
        except (psutil.NoSuchProcess, psutil.AccessDenied, OSError) as exc:
            raise RuntimeError("Isolated fixture identity unavailable") from exc
        if identity != (executable, args[1:]):
            raise RuntimeError("Standalone fixture identity changed")
        hwnd = win32gui.GetForegroundWindow()
        if not hwnd or win32process.GetWindowThreadProcessId(hwnd)[1] != process.pid:
            raise RuntimeError("Standalone fixture lost foreground")
        if target is not None and hwnd != target:
            raise RuntimeError("Standalone fixture HWND changed")
        if any(win32api.GetAsyncKeyState(k) & 0x8000 for k in (0x10, 0x11, 0x12, 0x5b, 0x5c)):
            raise RuntimeError("A physical modifier is held")
        # The focused native window must still be our exact foreground HWND.
        class GUIThreadInfo(ctypes.Structure):
            _fields_ = [("cbSize", W.DWORD), ("flags", W.DWORD)] + [
                (name, W.HWND) for name in ("active", "focus", "capture", "menu_owner", "move_size", "caret")
            ] + [("caret_rect", W.RECT)]
        info = GUIThreadInfo()
        info.cbSize = ctypes.sizeof(info)
        api = ctypes.windll.user32.GetGUIThreadInfo
        api.argtypes = [W.DWORD, ctypes.POINTER(GUIThreadInfo)]
        api.restype = W.BOOL
        thread = win32process.GetWindowThreadProcessId(hwnd)[0]
        if not api(thread, ctypes.byref(info)) or info.focus != hwnd or info.active != hwnd:
            raise RuntimeError("Standalone native HWND focus mismatch")
        return hwnd

    def wait(predicate, seconds, require_focus=True):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            drain()
            if require_focus:
                guard()
            if predicate():
                return
            if process.poll() is not None:
                raise RuntimeError("Standalone fixture exited before required observation")
            time.sleep(0.05)
        raise RuntimeError("Standalone required observation missing")

    def send(key, final=False):
        guard()
        scan = ZHUYIN_SCAN_CODES[key]
        first = input_packet(scan=scan, flags=8)
        packets = (type(first) * 2)(first, type(first)())
        packets[1].type = 1
        packets[1].value.key.scan = scan
        packets[1].value.key.flags = 10
        api = ctypes.windll.user32.SendInput
        api.argtypes = [W.UINT, ctypes.c_void_p, ctypes.c_int]
        api.restype = W.UINT
        if api(2, ctypes.byref(packets), ctypes.sizeof(first)) != 2:
            raise RuntimeError("Standalone SendInput rejected batch")
        time.sleep(0.2)
        drain()
        if final and live and process.poll() == 0:
            # No additional input follows. The isolated scenario may have
            # finished cleanly while the driver was waiting for its result.
            reader.join(timeout=1)
            drain()
            return
        guard()

    def snapshots(start):
        return [state for line in lines[start:] if (state := parse_state(line)) is not None]

    try:
        if mode == "capture-nested":
            wait(lambda: "GPUI_IME_PARENT_READY" in lines, 10, require_focus=False)
            target = guard()
            # This is the middle of the fixture's full-size green parent,
            # not an estimated location in another application.
            _, _, w, h = win32gui.GetClientRect(target)
            if w < 300 or h < 200:
                raise RuntimeError("Unexpected standalone parent size")
            x, y = w // 2, h // 2
            for msg, button in ((0x0201, 1), (0x0202, 0)):
                guard()
                win32gui.PostMessage(target, msg, button, x | (y << 16))
            print("STANDALONE_NESTED_WINDOW_MESSAGE_FOCUS", flush=True)
        wait(lambda: READY in lines and INSTALLED in lines and
             any(PROFILE.fullmatch(x) for x in lines) and bool(snapshots(0)),
             15 if live else 10, require_focus=False)
        target = guard()
        if snapshots(0)[-1] != (False, "empty", 0, False):
            raise RuntimeError("Standalone fixture was not empty before input")
        start = len(lines)
        send("s")
        send("u")
        wait(lambda: any(x[0] and x[2] > 0 for x in snapshots(start)), 3)
        cancel = len(lines)
        send("escape")
        wait(lambda: bool(snapshots(cancel)) and snapshots(cancel)[-1] ==
             (False, "empty", 0, False), 3)
        start = len(lines)
        send("s")
        send("u")
        wait(lambda: any(x[0] and x[2] > 0 for x in snapshots(start)), 3)
        send("3")
        send("enter", final=True)
        wait(lambda: bool(snapshots(start)) and snapshots(start)[-1] ==
             (False, "han", 1, True), 3, require_focus=not live)
        counts = native_message_counts(lines[start:])
        if not counts.get("ime-composition-result", 0) and not counts.get("ime-composition-both", 0):
            raise RuntimeError("No native result message accompanied the exact candidate")
        if live:
            if "WORKBENCH_LIVE_IME_PASS candidate_exact=1 primary_queue_exact=1 secondary_unchanged=1" not in lines:
                wait(lambda: "WORKBENCH_LIVE_IME_PASS candidate_exact=1 primary_queue_exact=1 secondary_unchanged=1" in lines, 2, require_focus=False)
            if process.wait(timeout=8) != 0:
                raise RuntimeError("Workbench live scenario exited unsuccessfully")
            reader.join(timeout=1)
            drain()
            if "WORKBENCH_GRAPH_SMOKE PASS" not in lines:
                raise RuntimeError("Missing final Workbench scenario acceptance")
        print("STANDALONE_GPUI_IME_PASS exact=1 cancel=1", flush=True)
        return 0
    except RuntimeError as exc:
        drain()
        counts = native_message_counts(lines)
        print("STANDALONE_GPUI_IME_FAIL " + str(exc) + "; " +
              " ".join(f"{k}={v}" for k, v in sorted(counts.items())), flush=True)
        return 1
    finally:
        if process.poll() is None:
            process.terminate()
        process.wait(timeout=8)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("--mode", choices=("kit", "capture", "capture-late", "capture-nested", "workbench-live"), default="kit")
    parser.add_argument("--compare-image-name", action="store_true",
                        help="copy the standalone fixture to a disposable Workbench-named image")
    parser.add_argument("--image-name-matrix", action="store_true",
                        help="compare byte-identical copies in one disposable directory")
    args = parser.parse_args()
    if args.compare_image_name or args.image_name_matrix:
        source = args.executable.resolve()
        live = args.mode == "workbench-live"
        expected = "alera-gpui-desktop.exe" if live else "native_ime_smoke.exe"
        if (source.name.lower() != expected or not source.is_file()
                or (live and (not args.image_name_matrix or source.parent.name.lower() != "debug"))
                or (args.compare_image_name and args.image_name_matrix)):
            parser.error("Image-name comparison requires the selected debug fixture")
        with source.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        with tempfile.TemporaryDirectory(prefix="alera_gpui_ime_name_fixture_") as directory:
            print("STANDALONE_IMAGE_NAME_COMPARISON sha256=" + digest, flush=True)
            names = (("native_ime_smoke.exe", "alera-gpui-desktop.exe", "AleraNative.exe", "native_ime_smoke.exe")
                     if args.image_name_matrix else ("alera-gpui-desktop.exe",))
            results = []
            for name in names:
                copy = Path(directory) / name
                shutil.copy2(source, copy)
                print("IMAGE_NAME_MATRIX_BEGIN " + name, flush=True)
                result = run(copy, args.mode, image_name_hash=digest)
                results.append((name, result))
                print("IMAGE_NAME_MATRIX_END " + name + " exit=" + str(result), flush=True)
            print("IMAGE_NAME_MATRIX_RESULTS", results, flush=True)
            raise SystemExit(int(any(result for _, result in results)))
    raise SystemExit(run(args.executable, args.mode))
