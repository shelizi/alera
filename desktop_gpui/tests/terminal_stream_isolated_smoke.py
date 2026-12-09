#!/usr/bin/env python3
"""Isolated real Host -> CLI stream -> PTY smoke, never the user's live Host.

Usage: python desktop_gpui/tests/terminal_stream_isolated_smoke.py PATH_TO_NEW_ALERA_EXE
       [--native-app PATH_TO_GPUI_EXE --hold-seconds 40]

The test creates one temporary Runtime profile, project, workspace, and PTY,
asserts that GPUI's narrow stream protocol works with a real Host, and shuts
down only the processes that this test started.  No shared Alera profile or
application window is accessed.
"""

import base64
import argparse
import hashlib
import json
import os
from collections import deque
from pathlib import Path
import queue
import re
import socket
import subprocess
import sys
import tempfile
import threading
import time
import uuid


class SmokeError(Exception):
    pass


def probe_windows_interactive_desktop(os_name=None, user32=None):
    """Side-effect-free cursor write-permission preflight for manual IME tests.

    Both Win32 APIs are asked to restore their *own current* pointer position.
    This does not click, type, focus a window, or interact with any Host.
    A screenshot alone is not proof that input can be delivered to this desktop.
    """
    import ctypes
    from ctypes import wintypes

    if (os_name or os.name) != "nt":
        return False, "Windows desktop is required"

    class Point(ctypes.Structure):
        _fields_ = [("x", wintypes.LONG), ("y", wintypes.LONG)]

    if user32 is None:
        user32 = ctypes.WinDLL("user32", use_last_error=True)
        for name in ("GetCursorPos", "GetPhysicalCursorPos"):
            fn = getattr(user32, name)
            fn.argtypes = [ctypes.POINTER(Point)]
            fn.restype = wintypes.BOOL
        for name in ("SetCursorPos", "SetPhysicalCursorPos"):
            fn = getattr(user32, name)
            fn.argtypes = [ctypes.c_int, ctypes.c_int]
            fn.restype = wintypes.BOOL

    for getter, setter in (
        ("GetCursorPos", "SetCursorPos"),
        ("GetPhysicalCursorPos", "SetPhysicalCursorPos"),
    ):
        position = Point()
        if not getattr(user32, getter)(ctypes.byref(position)):
            return False, f"{getter} failed (win32={ctypes.get_last_error()})"
        if not getattr(user32, setter)(position.x, position.y):
            return False, f"{setter} failed (win32={ctypes.get_last_error()})"
        observed = Point()
        if not getattr(user32, getter)(ctypes.byref(observed)):
            return False, f"{getter} verification failed"
        if (position.x, position.y) != (observed.x, observed.y):
            return False, f"{setter} unexpectedly moved cursor"
    return True, "both logical and physical same-position cursor probes succeeded"


def checked_cli(executable, profile, *args, timeout=20):
    result = subprocess.run(
        [str(executable), *args[:1], "--runtime-dir", str(profile), "--json", *args[1:]],
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=timeout,
        env={**os.environ, "ALERA_RUNTIME_DIR": str(profile)},
        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
    )
    if result.returncode != 0:
        # CLI registration has no user terminal data. Keep diagnostics short
        # and never print the Host token or a PTY data frame.
        detail = (result.stderr or "no diagnostic").strip()[-400:]
        raise SmokeError(
            f"CLI {args[0]} {args[1]} failed with code {result.returncode}: {detail}"
        )
    try:
        return json.loads(result.stdout)
    except json.JSONDecodeError as error:
        raise SmokeError(f"CLI {args[0]} {args[1]} returned malformed JSON") from error


class StreamClient:
    def __init__(self, executable, profile):
        self.process = subprocess.Popen(
            [
                str(executable),
                "terminal",
                "--runtime-dir",
                str(profile),
                "--json",
                "--no-start",
                "stream",
            ],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
            encoding="utf-8",
            errors="replace",
            bufsize=1,
            env={**os.environ, "ALERA_RUNTIME_DIR": str(profile)},
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
        self.queue = queue.Queue()
        self.reader = threading.Thread(target=self._read, daemon=True)
        self.reader.start()

    def _read(self):
        for line in self.process.stdout:
            try:
                self.queue.put(json.loads(line))
            except json.JSONDecodeError:
                self.queue.put({"_invalid_json": True})
        self.queue.put({"_eof": True})

    def send(self, request_id, verb, payload):
        if self.process.poll() is not None:
            raise SmokeError("Native stream CLI exited before writing request")
        self.process.stdin.write(
            json.dumps({"id": request_id, "type": verb, "payload": payload}) + "\n"
        )
        self.process.stdin.flush()

    def until(self, predicate, timeout=12, ignored=None):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            try:
                item = self.queue.get(timeout=min(0.25, deadline - time.monotonic()))
            except queue.Empty:
                continue
            if item.get("_eof") or item.get("_invalid_json"):
                raise SmokeError("Native stream IPC closed or emitted malformed JSON")
            if predicate(item):
                return item
            if ignored is not None:
                ignored.append(item)
        raise SmokeError("Timed out waiting for Native stream response/output")

    def close(self):
        if self.process.poll() is None:
            try:
                self.process.stdin.close()
            except OSError:
                pass
            try:
                self.process.wait(timeout=3)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait(timeout=3)


def write_and_expect_host_output(stream, request_id, identity, command, marker, timeout=25):
    """Verify real scoped Host ACK and pushed output, never matching another PTY."""
    stream.send(
        request_id,
        "write",
        {**identity, "dataBase64": base64.b64encode(command.encode("utf-8")).decode()},
    )
    output = bytearray()
    acknowledged = False
    deadline = time.monotonic() + timeout
    expected = marker.encode("utf-8")
    while time.monotonic() < deadline:
        event = stream.until(lambda _: True, timeout=max(0.1, deadline - time.monotonic()))
        if event.get("id") == request_id:
            if not event.get("ok"):
                raise SmokeError("Host rejected scoped PTY input")
            acknowledged = True
        if event.get("event") in ("outputResyncRequired", "exit", "error") and (
            event.get("payload", {}).get("sessionId") == identity["sessionId"]
        ):
            raise SmokeError("Observed PTY exited or requested output resynchronization")
        if event.get("event") == "output":
            payload = event.get("payload", {})
            if payload.get("sessionId") == identity["sessionId"]:
                output.extend(base64.b64decode(payload["dataBase64"], validate=True))
        if acknowledged and expected in output:
            return len(output)
    raise SmokeError("Native stream did not deliver scoped Host output before deadline")


def return_from_unicode_shell(stream, identity, run_marker, workspace_name):
    """Leave only the disposable nested PowerShell; prove cmd is ready."""
    if re.fullmatch(r"[a-f0-9]{14}", run_marker) is None:
        raise ValueError("Invalid isolated run marker")
    if re.fullmatch(r"[A-Za-z0-9_-]+", workspace_name) is None:
        raise ValueError("Invalid isolated workspace prompt")
    write_and_expect_host_output(
        stream, 66, identity, "exit\r", workspace_name + ">", timeout=25,
    )
    marker = f"UNICODE_SHELL_RETURN_{run_marker}_1"
    command = f"for /L %i in (1,1,1) do @echo UNICODE_SHELL_RETURN_{run_marker}_%i\r"
    assert marker not in command
    write_and_expect_host_output(stream, 67, identity, command, marker, timeout=25)


def exercise_isolated_unicode_shell(stream, executable, profile, first, second, run_marker, workspace_name):
    """Validate real CJK ingress/egress without touching an existing Host.

    Command echo cannot satisfy ingress: expected base64 is computed by the
    child PowerShell, and the literal Unicode input has no expected base64.
    Egress sends ASCII only, so actual CJK bytes must originate in the PTY.
    """
    sample = "\u4f60\uff0c\u7e41\u9ad4\u4e2d\u6587\u6ce8\u97f3\u6e2c\u8a66\U0001f431"
    expected_b64 = base64.b64encode(sample.encode("utf-8")).decode("ascii")
    other_before = checked_cli(
        executable, profile, "terminal", "--no-start", "read",
        "--handle", second["sessionId"],
    )
    other_cursor = int(other_before["nextCursor"])

    write_and_expect_host_output(
        stream, 61, first, "chcp 65001\r", "65001", timeout=20,
    )
    write_and_expect_host_output(
        stream, 62, first, "powershell.exe -NoLogo -NoProfile -NoExit\r",
        "PS ", timeout=25,
    )
    ready = (
        "$u = New-Object System.Text.UTF8Encoding $false; "
        "[Console]::InputEncoding = $u; [Console]::OutputEncoding = $u; "
        "$OutputEncoding = $u; Write-Output 'UTF8_READY_" + run_marker + "'\r"
    )
    write_and_expect_host_output(
        stream, 63, first, ready, "UTF8_READY_" + run_marker, timeout=25,
    )
    ingress = (
        "Write-Output ('INPUT_' + [Convert]::ToBase64String("
        "[Text.Encoding]::UTF8.GetBytes('" + sample + "')))\r"
    )
    write_and_expect_host_output(
        stream, 64, first, ingress, "INPUT_" + expected_b64, timeout=30,
    )
    egress = (
        "[Console]::WriteLine('OUTPUT_' + "
        "[Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('"
        + expected_b64 + "')))\r"
    )
    write_and_expect_host_output(
        stream, 65, first, egress, "OUTPUT_" + sample, timeout=30,
    )
    # Subsequent ANSI stress and pager fixtures require the original cmd
    # shell. An outer PowerShell expands nested double-quoted -Command.
    return_from_unicode_shell(stream, first, run_marker, workspace_name)
    other_after = checked_cli(
        executable, profile, "terminal", "--no-start", "read",
        "--handle", second["sessionId"],
    )
    if int(other_after["nextCursor"]) != other_cursor:
        raise SmokeError("UTF-8 input contaminated the other isolated Host PTY")
    return len(sample.encode("utf-8"))


def host_rpc(control, verb, payload):
    # The control file exists *only* inside the random temporary profile.
    with socket.create_connection(("127.0.0.1", int(control["port"])), timeout=3) as client:
        client.settimeout(5)
        reader = client.makefile("rb")
        hello = {
            "id": 1,
            "type": "hello",
            "payload": {
                "protocolVersion": control["protocolVersion"],
                "token": control["token"],
                "clientKind": "cli",
            },
        }
        client.sendall((json.dumps(hello) + "\n").encode())
        if not json.loads(reader.readline()).get("ok"):
            raise SmokeError("Temporary Host refused its own hello")
        client.sendall(
            (json.dumps({"id": 2, "type": verb, "payload": payload}) + "\n").encode()
        )
        for _ in range(10):
            line = reader.readline()
            if not line:
                raise SmokeError("Temporary Host closed its control request")
            result = json.loads(line)
            if result.get("id") == 2:
                return result
    raise SmokeError("Temporary Host did not answer control request")


def fixture_bootstrap_timeouts(candidate, override=None):
    """Bound only isolated initialization, not stream/IME response gates."""
    if override is not None:
        if not 5 <= override <= 120:
            raise ValueError("Host startup timeout must be between 5 and 120")
        return override, max(20, override)
    return (90, 90) if candidate else (25, 20)


def wait_host_control(path, process, timeout=25):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise SmokeError(f"Isolated Host exited during startup: {process.returncode}")
        try:
            control = json.loads(path.read_text(encoding="utf-8"))
            if (control.get("port") and control.get("token")
                    and control.get("pid") == process.pid):
                return control
        except (OSError, ValueError):
            pass
        time.sleep(0.1)
    raise SmokeError("Isolated Host did not publish a control file")


def prepare_native_preview_state(state_dir, root, session_id, workspace_id, tab_id,
                                 second_session_id=None, second_tab_id=None, *, split=False):
    """Seed isolated Host previews without recreating Shells or Host identities."""
    state_dir.mkdir(parents=True, exist_ok=True)
    root = root.resolve()
    hash64 = 0xCBF29CE484222325
    for byte in str(root).encode("utf-8"):
        hash64 ^= byte
        hash64 = (hash64 * 0x100000001B3) & ((1 << 64) - 1)
    tabs = [{
        "handle": session_id, "workspace_id": workspace_id, "tab_id": tab_id,
    }]
    if second_session_id is not None:
        if not second_tab_id or second_session_id == session_id:
            raise SmokeError("Invalid independent secondary Native test tab")
        tabs.append({
            "handle": second_session_id, "workspace_id": workspace_id,
            "tab_id": second_tab_id,
        })
    saved = {
        "version": 1,
        "root": str(root),
        "layout": {
            "tabs": tabs,
            "active_handle": session_id,
            "transcript_view": False,
        },
    }
    path = state_dir / f"terminal-layout-{hash64:016x}.json"
    path.write_text(json.dumps(saved, ensure_ascii=False), encoding="utf-8")
    if split:
        if len(tabs) != 2:
            raise SmokeError("Split fixture requires two existing Host identities")
        layout = {
            "version": 1, "split_enabled": True, "axis": "horizontal",
            "focused_pane": "primary",
            "primary_editors": [], "secondary_editors": [],
            "primary_active_editor": None, "secondary_active_editor": None,
            "primary_hosts": [tabs[0]], "secondary_hosts": [tabs[1]],
            "primary_active_host": tabs[0], "secondary_active_host": tabs[1],
        }
        split_path = state_dir / f"workbench-layout-{hash64:016x}.json"
        with split_path.open("x", encoding="utf-8") as output:
            json.dump(layout, output)
    return path


def interrupt_only_native_private_stream(native_process, executable, profile,
                                         timeout=18):
    """Kill only this test Native window's scoped CLI stream child, not the Host.

    This tests Native's automatic 1/2/4/... retry without touching any other
    Alera/Classic process. Both the executable path and temporary runtime
    argument must match, and the child must descend from this Native PID.
    """
    import psutil  # Optional dependency; only required by --native-reconnect.

    executable = os.path.normcase(str(executable.resolve()))
    profile = os.path.normcase(str(profile.resolve()))
    owner = psutil.Process(native_process.pid)

    def find_scoped_streams():
        matches = []
        for child in owner.children(recursive=True):
            try:
                cmdline = child.cmdline()
                if (os.path.normcase(child.exe()) == executable
                        and "terminal" in cmdline and "stream" in cmdline
                        and "--no-start" in cmdline
                        and any(os.path.normcase(arg) == profile for arg in cmdline)):
                    matches.append(child)
            except (psutil.NoSuchProcess, psutil.AccessDenied):
                continue
        return matches

    deadline = time.monotonic() + timeout
    original = None
    while time.monotonic() < deadline:
        matches = find_scoped_streams()
        if len(matches) == 1:
            original = matches[0]
            break
        if native_process.poll() is not None:
            raise SmokeError("Native GUI exited before scoped stream appeared")
        time.sleep(0.2)
    if original is None:
        raise SmokeError("Native never started exactly one private CLI stream")

    first_pid = original.pid
    original.kill()
    original.wait(timeout=5)
    while time.monotonic() < deadline:
        matches = [child for child in find_scoped_streams()
                   if child.pid != first_pid]
        if len(matches) == 1:
            return first_pid, matches[0].pid
        if native_process.poll() is not None:
            raise SmokeError("Native exited after private stream interruption")
        time.sleep(0.2)
    raise SmokeError("Native did not respawn the private Host stream after interruption")


def unique_native_stream_pid(native_process, executable, profile, timeout=16,
                             excluded_pid=None):
    """Find one exact scoped CLI child of this *disposable* Native GUI."""
    import psutil

    expected_exe = os.path.normcase(str(executable.resolve()))
    expected_runtime = os.path.normcase(str(profile.resolve()))
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if native_process.poll() is not None:
            raise SmokeError("Native GUI exited during Host recovery")
        try:
            descendants = psutil.Process(native_process.pid).children(recursive=True)
        except psutil.NoSuchProcess as error:
            raise SmokeError("Disposable Native GUI disappeared") from error
        matched = []
        for child in descendants:
            if child.pid == excluded_pid:
                continue
            try:
                args = child.cmdline()
                if (os.path.normcase(child.exe()) == expected_exe
                        and "terminal" in args and "stream" in args
                        and "--no-start" in args
                        and any(os.path.normcase(arg) == expected_runtime for arg in args)):
                    matched.append(child.pid)
            except (psutil.NoSuchProcess, psutil.AccessDenied):
                continue
        if len(matched) == 1:
            return matched[0]
        time.sleep(0.2)
    raise SmokeError("Native never owned exactly one new private Host stream")


def isolated_worker_identity(profile, session_id):
    """Read ONLY the disposable runtime's persisted worker identity."""
    name = hashlib.sha256(session_id.encode("utf-8")).hexdigest() + ".json"
    record = json.loads((profile / "pty-workers" / name).read_text(encoding="utf-8"))
    pid = int(record["workerPid"])
    shell_pid = int(record["shellPid"])
    if pid <= 0 or shell_pid <= 0:
        raise SmokeError("Invalid isolated worker identity")
    return pid, shell_pid


def stop_only_isolated_worker(executable, pid):
    """Fallback teardown if Host crash left a test Worker orphan.

    Never search by image name or stop an unverified PID. The process must
    still be running exactly this experimental executable in Worker mode.
    """
    import psutil
    try:
        worker = psutil.Process(pid)
        if (os.path.normcase(worker.exe()) != os.path.normcase(str(executable.resolve()))
                or "__alera-terminal-pty-worker" not in worker.cmdline()):
            return
        descendants = worker.children(recursive=True)
        for child in descendants:
            child.kill()
        worker.kill()
        psutil.wait_procs(descendants + [worker], timeout=5)
    except (psutil.NoSuchProcess, psutil.AccessDenied):
        pass


def isolated_worker_process_alive(executable, pid):
    import psutil
    try:
        process = psutil.Process(pid)
        return (process.is_running()
                and os.path.normcase(process.exe()) == os.path.normcase(str(executable.resolve()))
                and "__alera-terminal-pty-worker" in process.cmdline())
    except (psutil.NoSuchProcess, psutil.AccessDenied):
        return False


def paced_load_command(run_marker, index, seconds, style="plain"):
    """Return an end sentinel NEVER present in the echoed input command.

    cmd.exe echoes the entire PowerShell command before executing it. A
    literal `LOAD_DONE_...` in that command produces a false-positive finish
    while the generator is still producing output. Compose its prefix only
    *inside* PowerShell after all loops are complete.
    """
    marker = f"LOAD_DONE_{run_marker}_{index}"
    if style == "plain":
        body = (
            f'for($i=0;$i -lt {seconds};$i++){{'
            'for($j=0;$j -lt 40;$j++){'
            f"Write-Output ('LOAD_{run_marker}_{index}_'+$i+'_'+$j+'_'+('x'*72))"
            '};Start-Sleep -Milliseconds 900}'
        )
    elif style == "ansi":
        # Exercise the actual VT emulator rather than a plain scrollback log:
        # alternate screen, cursor visibility, 18 cursor-addressed rows,
        # SGR color, erase-to-end-of-line, and restore original screen.
        # Escape is generated *inside* the disposable PowerShell process;
        # no control escapes enter cmd.exe's echoed command line.
        body = (
            "$e=[char]27;[Console]::Write($e+'[?1049h'+$e+'[?25l');"
            f'for($i=0;$i -lt {seconds};$i++){{'
            'for($j=0;$j -lt 40;$j++){'
            f"[Console]::Write($e+'['+(($j%18)+1)+';1H'+$e+'[3'+(($j%7)+1)+'m'+('ANSI_{run_marker}_{index}_'+$i+'_'+$j+'_'+('x'*72))+$e+'[0m'+$e+'[K')"
            '};Start-Sleep -Milliseconds 900}'
            ";[Console]::Write($e+'[?25h'+$e+'[?1049l')"
        )
    else:
        raise ValueError(f"Unknown isolated load style: {style}")
    command = (
        'powershell.exe -NoLogo -NoProfile -NonInteractive -Command "'
        + f"Write-Output ('LOAD_'+'BEGIN_{run_marker}_{index}');"
        + body
        + f";Write-Output ('LOAD_'+'DONE_{run_marker}_{index}')\""
    )
    assert marker not in command, "Shell input echo must not pass the completion gate"
    assert f"LOAD_BEGIN_{run_marker}_{index}" not in command, "Shell input echo must not pass the startup gate"
    return marker, command


class PacedLoadEvidence:
    """Track one owned PTY from its pre-command cursor without tail gaps.

    Markers are ASCII bytes in the authoritative Host page, not rendered
    screen text. Keep only a bounded suffix for page-split markers.
    """

    def __init__(self, cursor, run_marker, index):
        if type(cursor) is not int or cursor < 0:
            raise SmokeError("Invalid initial paced-load cursor")
        self.cursor = self.initial_cursor = cursor
        self.begin = f"LOAD_BEGIN_{run_marker}_{index}".encode("ascii")
        self.end = f"LOAD_DONE_{run_marker}_{index}".encode("ascii")
        self.suffix = b""
        self.started = False
        self.completed = False
        self.pages = 0

    def advance(self, state):
        if state.get("running") is not True:
            raise SmokeError("PTY stopped during sustained Host output")
        base, start, end = (state.get(key) for key in ("baseCursor", "cursor", "nextCursor"))
        if (any(type(value) is not int for value in (base, start, end))
                or state.get("truncated") is not False
                or not 0 <= base <= start == self.cursor <= end):
            raise SmokeError("Paced-load Host page has a cursor gap, truncation or rewind")
        encoded = state.get("dataBase64")
        if not isinstance(encoded, str):
            raise SmokeError("Paced-load Host page missing raw bytes")
        try:
            data = base64.b64decode(encoded, validate=True)
        except (ValueError, TypeError) as error:
            raise SmokeError("Paced-load Host page contains invalid Base64") from error
        if len(data) != end - start:
            raise SmokeError("Paced-load Host page byte length disagrees with its cursor")
        if not data:
            return
        observed = self.suffix + data
        if not self.started:
            begin_at = observed.find(self.begin)
            if begin_at >= 0:
                self.started = True
                observed = observed[begin_at + len(self.begin):]
            elif self.end in observed:
                raise SmokeError("Paced-load completion appeared without a fresh startup marker")
        if self.started and self.end in observed:
            self.completed = True
        self.suffix = observed[-(max(len(self.begin), len(self.end)) - 1):]
        self.cursor = end
        self.pages += 1

    def diagnostic(self):
        return (f"started={int(self.started)} completed={int(self.completed)} "
                f"bytes={self.cursor-self.initial_cursor} pages={self.pages} cursor={self.cursor}")


def real_tui_less_command(pager, document):
    """Limit the real full-screen TUI smoke to a read-only pager and safe paths."""
    pager, document = Path(pager), Path(document)
    for item in (pager, document):
        if not item.is_absolute() or any(char in str(item) for char in '"&|<>^%!\r\n'):
            raise ValueError("Real TUI requires absolute, shell-safe local paths")
    if pager.name.casefold() != "less.exe":
        raise ValueError("Only the read-only less.exe pager is allowed for real TUI smoke")
    return f'"{pager}" -R -- "{document}"'


def real_tui_row_marker(run_marker, pane, row):
    """Short marker fits even a narrow split pane without ConPTY wrapping."""
    if re.fullmatch(r"[a-f0-9]{14}", run_marker) is None or pane not in (0, 1):
        raise ValueError("Invalid isolated real TUI row identity")
    if not 0 <= row < 240:
        raise ValueError("Real TUI row outside 240-line fixture")
    return f"T{pane}_{run_marker[:6]}_{row:03d}"


def real_tui_shell_prompt_in_delta(output, workspace_name):
    """Require freshly emitted cmd.exe prompt after q, not a timer guess."""
    if not workspace_name or re.fullmatch(r"[A-Za-z0-9_-]+", workspace_name) is None:
        raise ValueError("Invalid isolated Workspace prompt")
    return workspace_name + ">" in str(output)


def real_tui_fixture_paths(workspace, run_marker, pane):
    """Unique, bounded temporary documents and return-to-Shell markers."""
    if pane not in (0, 1) or re.fullmatch(r"[a-f0-9]{14}", run_marker) is None:
        raise ValueError("Real TUI fixture requires a scoped pane and test run marker")
    workspace = Path(workspace)
    return (
        workspace / f"real-tui-{run_marker}-{pane}.txt",
        workspace / f"real-tui-finished-{run_marker}-{pane}.txt",
    )


def validate_real_tui_target(target, has_pager, host_restart, split_gate):
    if target not in ("primary", "both"):
        raise ValueError("Unknown real TUI target")
    if target == "both" and not (has_pager and host_restart and split_gate):
        raise ValueError(
            "Two real visible TUI panes require a pager, isolated Host restart, "
            "and a visually confirmed --native-split-gate"
        )


def native_visible_cursors_from_diagnostic(line, expected_count):
    """Parse only cursor positions, not PTY content, from isolated debug log."""
    if not line.startswith("GPUI_STREAM_DIAG "):
        raise SmokeError("Not an isolated Native stream diagnostic")
    active = re.search(r"\bactive=(\d+)\b", line)
    matches = re.findall(r"\((\d+), (true|false)\)", line)
    if not active or int(active.group(1)) < expected_count or len(matches) != expected_count:
        raise SmokeError("Not all expected visible PTYs are attached and live")
    if any(running != "true" for _, running in matches):
        raise SmokeError("A visible Native Terminal is not running")
    return [int(cursor) for cursor, _ in matches]


def native_primary_cursor_from_diagnostic(line):
    """The seed can have two tabs but only the primary viewport attached."""
    if not line.startswith("GPUI_STREAM_DIAG "):
        raise SmokeError("Not an isolated Native stream diagnostic")
    active = re.search(r"\bactive=(\d+)\b", line)
    matches = re.findall(r"\((\d+), (true|false)\)", line)
    if not active or int(active.group(1)) != 1 or not matches or matches[0][1] != "true":
        raise SmokeError("Primary Native Terminal is not the sole visible live stream")
    return int(matches[0][0])


def exercise_native_two_pty_sustained_load(executable, profile, native_process,
                                           handles, run_marker, seconds, style="plain",
                                           target="both"):
    """Run bounded output in one or both disposable cmd PTYs.

    40 lines per second per PTY for `seconds`: intentionally greater than the
    default 64 KiB stream read budget, but bounded and paced so this tests
    continual GUI dispatch/render rather than a single giant startup burst.
    Measure the isolated GUI's RSS and CPU time without profiling any other
    process, and require both original Shells to complete their work.
    """
    import psutil

    native = psutil.Process(native_process.pid)
    initial_rss = native.memory_info().rss
    cpu = native.cpu_times()
    initial_cpu = cpu.user + cpu.system
    if target not in ("both", "secondary") or len(handles) != 2:
        raise SmokeError("TUI load target must be both or second of two isolated PTYs")
    emitting_indices = (0, 1) if target == "both" else (1,)
    evidence = {}
    for index in emitting_indices:
        state = checked_cli(executable, profile, "terminal", "--no-start",
                            "read", "--handle", handles[index], timeout=6)
        if state.get("running") is not True:
            raise SmokeError("PTY not running before sustained Host output")
        evidence[index] = PacedLoadEvidence(state.get("nextCursor"), run_marker, index)
    started = time.monotonic()
    for index in emitting_indices:
        handle = handles[index]
        _, command = paced_load_command(run_marker, index, seconds, style=style)
        # No project scripts, network, secrets, or process replacement: the
        # one temporary cmd PTY runs its own bounded PowerShell generator.
        checked_cli(executable, profile, "terminal", "--no-start", "write",
                    "--handle", handle, "--text", command, "--enter", timeout=12)

    print(f"ISOLATED_NATIVE_TUI_LOAD_STARTED seconds={seconds} style={style} target={target}", flush=True)
    rss_peak = initial_rss
    observed = set()
    host_cursors = [0] * len(handles)
    deadline = time.monotonic() + seconds + 25
    while time.monotonic() < deadline and len(observed) < len(evidence):
        if native_process.poll() is not None:
            raise SmokeError("GPUI crashed during dual PTY sustained output")
        rss_peak = max(rss_peak, native.memory_info().rss)
        for index in emitting_indices:
            handle = handles[index]
            if index in observed:
                continue
            probe = evidence[index]
            state = checked_cli(executable, profile, "terminal", "--no-start",
                                "read", "--handle", handle, "--cursor", str(probe.cursor),
                                "--max-bytes", str(65_536), timeout=6)
            probe.advance(state)
            host_cursors[index] = probe.cursor
            if probe.completed:
                observed.add(index)
        if len(observed) < len(evidence):
            time.sleep(1)
    for index, probe in evidence.items():
        print(f"ISOLATED_NATIVE_TUI_LOAD_PTY index={index} {probe.diagnostic()}", flush=True)
    if len(observed) != len(evidence):
        raise SmokeError(
            f"TUI load did not complete: {len(observed)}/{len(evidence)} output markers; "
            + "; ".join(f"pty{index}: {probe.diagnostic()}" for index, probe in evidence.items())
        )
    elapsed = time.monotonic() - started
    if elapsed < seconds * 0.8:
        raise SmokeError(
            f"TUI load completion was premature ({elapsed:.1f}s < 80% of {seconds}s); "
            "check for echoed completion marker"
        )
    final_cpu = native.cpu_times()
    cpu_seconds = final_cpu.user + final_cpu.system - initial_cpu
    rss_growth = rss_peak - initial_rss
    if rss_growth > 256 * 1024 * 1024:
        raise SmokeError(f"Native RSS grew too far under bounded dual TUI load: {rss_growth}")
    print(
        f"ISOLATED_NATIVE_TUI_LOAD_PASS seconds={seconds} style={style} "
        f"target={target} elapsed={elapsed:.1f} "
        f"markers={len(observed)} rss_start_mib={initial_rss/1048576:.1f} "
        f"rss_peak_mib={rss_peak/1048576:.1f} "
        f"rss_growth_mib={rss_growth/1048576:.1f} "
        f"native_cpu_seconds={cpu_seconds:.2f} "
        f"host_terminal_end_cursors={host_cursors}", flush=True,
    )


def real_tui_read_after_cursor(executable, profile, handle, cursor):
    """Only data emitted AFTER the action may satisfy a new TUI redraw."""
    if cursor < 0:
        raise ValueError("Incremental TUI cursor must not be negative")
    return checked_cli(
        executable, profile, "terminal", "--no-start", "read", "--handle", handle,
        "--cursor", str(cursor), "--max-bytes", str(1024 * 1024), timeout=6,
    )


def exercise_native_real_tui(executable, profile, native_process, handle,
                             workspace, run_marker, pager):
    """Prove real full-screen less navigation and return to the ORIGINAL PTY Shell."""
    document = workspace / f"real-tui-{run_marker}.txt"
    completion = workspace / f"real-tui-finished-{run_marker}.txt"
    document.write_text(
        "".join(
            f"REAL_TUI_{run_marker}_ROW_{index:03d} " + ("#" * 66) + "\n"
            for index in range(240)
        ), encoding="utf-8",
    )
    command = real_tui_less_command(pager, document)
    started = time.monotonic()

    def read_cursor(after=None):
        if native_process.poll() is not None:
            raise SmokeError("Isolated GPUI window exited during real TUI interaction")
        if after is None:
            state = checked_cli(executable, profile, "terminal", "--no-start",
                                "read", "--handle", handle, timeout=6)
        else:
            state = real_tui_read_after_cursor(executable, profile, handle, after)
        if state.get("running") is not True:
            raise SmokeError("Original Host PTY stopped during real TUI interaction")
        return state, int(state.get("nextCursor", 0))

    def wait_redraw(older, expected, action):
        deadline = time.monotonic() + 18
        while time.monotonic() < deadline:
            # The ordinary Host read can return retained scrollback containing
            # the initial file header. Explicit cursor reads must show this
            # action's new screen content, not a previous navigation frame.
            state, cursor = read_cursor(after=older)
            if cursor >= older + 100 and expected in str(state.get("text", "")):
                return cursor
            time.sleep(0.25)
        raise SmokeError(f"Real less.exe did not repaint after {action}")

    _, initial = read_cursor()
    checked_cli(executable, profile, "terminal", "--no-start", "write",
                "--handle", handle, "--text", command, "--enter", timeout=12)
    first = wait_redraw(initial, f"REAL_TUI_{run_marker}_ROW_000", "opening")
    checked_cli(executable, profile, "terminal", "--no-start", "write",
                "--handle", handle, "--text", "G", timeout=8)
    last = wait_redraw(first, f"REAL_TUI_{run_marker}_ROW_239", "jump to file end")
    checked_cli(executable, profile, "terminal", "--no-start", "write",
                "--handle", handle, "--text", "g", timeout=8)
    top = wait_redraw(last, f"REAL_TUI_{run_marker}_ROW_000", "return to file start")

    # Do not infer pager exit from echoed 'q': the real cmd.exe must write a
    # new file OUTSIDE the pager's read-only input file.
    checked_cli(executable, profile, "terminal", "--no-start", "write",
                "--handle", handle, "--text", "q", timeout=8)
    time.sleep(0.6)
    checked_cli(executable, profile, "terminal", "--no-start", "write",
                "--handle", handle, "--text", f'echo restored> "{completion}"',
                "--enter", timeout=8)
    deadline = time.monotonic() + 12
    while time.monotonic() < deadline and not completion.is_file():
        read_cursor()
        time.sleep(0.25)
    if not completion.is_file() or completion.read_text(encoding="utf-8").strip() != "restored":
        raise SmokeError("Full-screen pager did not return input to its original Shell")
    _, final = read_cursor()
    if final <= top:
        raise SmokeError("No Shell output reached Host after the pager exited")
    print(
        f"ISOLATED_NATIVE_REAL_TUI_PASS app=less.exe "
        f"open_bytes={first-initial} end_redraw_bytes={last-first} "
        f"top_redraw_bytes={top-last} original_shell_restored=true "
        f"elapsed={time.monotonic()-started:.1f}s host_end_cursor={final}",
        flush=True,
    )
    return final


def wait_for_native_dual_tui_panes(native_process, diagnostic_path, timeout=45):
    """Fail closed until two Native live subscriptions are actually visible."""
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if native_process.poll() is not None:
            raise SmokeError("Isolated GPUI window exited before dual TUI attachment")
        if diagnostic_path.is_file():
            lines = [
                line.strip() for line in diagnostic_path.read_text(
                    encoding="utf-8", errors="replace"
                ).splitlines()
                if line.startswith("GPUI_STREAM_DIAG ")
            ]
            if lines:
                try:
                    cursors = native_visible_cursors_from_diagnostic(lines[-1], 2)
                    print(f"ISOLATED_REAL_TUI_DUAL_VISIBLE cursors={cursors}", flush=True)
                    return cursors
                except SmokeError:
                    pass
        time.sleep(0.35)
    raise SmokeError(
        "Two original PTYs did not become simultaneously visible in the "
        "disposable Native GPUI window; do not claim dual real-TUI acceptance"
    )


def exercise_native_dual_real_tui(executable, profile, native_process, handles,
                                  workspace, run_marker, pager, rounds=6):
    """Interleave real fullscreen pager redraws on two EXISTING Host PTYs.

    Both less instances must remain interactive concurrently. Every movement
    is authorized for its exact Host handle and checked against only output
    appended AFTER the previous movement. q must restore each original Shell.
    """
    import psutil

    if len(handles) != 2 or handles[0] == handles[1] or not 1 <= rounds <= 20:
        raise SmokeError("Real dual TUI requires two unique Host PTYs and 1..20 rounds")
    native = psutil.Process(native_process.pid)
    start_rss = native.memory_info().rss
    initial_cpu = native.cpu_times()
    start_cpu = initial_cpu.user + initial_cpu.system
    peak_rss = start_rss
    started = time.monotonic()
    documents = []
    completions = []
    cursors = []
    for pane, handle in enumerate(handles):
        document, completion = real_tui_fixture_paths(workspace, run_marker, pane)
        document.write_text(
            "".join(
                real_tui_row_marker(run_marker, pane, row)
                + " " + ("#" * 62) + "\n" for row in range(240)
            ), encoding="utf-8",
        )
        documents.append(document)
        completions.append(completion)
        current = checked_cli(
            executable, profile, "terminal", "--no-start", "read",
            "--handle", handle, timeout=6,
        )
        if current.get("running") is not True:
            raise SmokeError(f"Real dual TUI PTY {pane} is not live")
        cursors.append(int(current.get("nextCursor", 0)))

    def wait_for_pane_redraw(pane, previous, row, action):
        nonlocal peak_rss
        deadline = time.monotonic() + 18
        expected = real_tui_row_marker(run_marker, pane, row)
        wrong_pane = f"T{1-pane}_{run_marker[:6]}_"
        while time.monotonic() < deadline:
            if native_process.poll() is not None:
                raise SmokeError("GPUI exited with two real fullscreen pagers active")
            peak_rss = max(peak_rss, native.memory_info().rss)
            state = real_tui_read_after_cursor(
                executable, profile, handles[pane], previous,
            )
            text = str(state.get("text", ""))
            if state.get("running") is not True:
                raise SmokeError(f"Real TUI {pane} unexpectedly stopped")
            if wrong_pane in text:
                raise SmokeError("A real TUI rendered the other PTY's isolated file")
            current = int(state.get("nextCursor", 0))
            if current >= previous + 100 and expected in text:
                return current
            time.sleep(0.2)
        raise SmokeError(f"Real TUI {pane} did not repaint {action}")

    for pane, handle in enumerate(handles):
        checked_cli(
            executable, profile, "terminal", "--no-start", "write",
            "--handle", handle, "--text",
            real_tui_less_command(pager, documents[pane]), "--enter", timeout=12,
        )
    for pane in (0, 1):
        cursors[pane] = wait_for_pane_redraw(
            pane, cursors[pane], 0, "initial read-only fullscreen viewport",
        )
    print(f"ISOLATED_REAL_TUI_DUAL_OPEN cursors={cursors}", flush=True)
    for movement in range(rounds * 2):
        key = "G" if movement % 2 == 0 else "g"
        expected_row = 239 if key == "G" else 0
        # Send both navigation commands before waiting for either response:
        # both real pagers remain running during the same redraw window.
        for handle in handles:
            checked_cli(
                executable, profile, "terminal", "--no-start", "write",
                "--handle", handle, "--text", key, timeout=8,
            )
        for pane in (0, 1):
            cursors[pane] = wait_for_pane_redraw(
                pane, cursors[pane], expected_row, f"{key} movement {movement}",
            )
    for handle in handles:
        checked_cli(
            executable, profile, "terminal", "--no-start", "write",
            "--handle", handle, "--text", "q", timeout=8,
        )
    # This must not be a fixed sleep: a real pager may still be restoring
    # the alternate screen while the test sends its next command. Wait for
    # the newly emitted cmd.exe prompt in EACH original Host PTY.
    for pane, handle in enumerate(handles):
        deadline = time.monotonic() + 15
        returned_to_shell = False
        last_host_cursor = cursors[pane]
        while time.monotonic() < deadline:
            if native_process.poll() is not None:
                raise SmokeError("GPUI exited while real pagers were quitting")
            state = real_tui_read_after_cursor(
                executable, profile, handle, cursors[pane],
            )
            last_host_cursor = int(state.get("nextCursor", 0))
            if state.get("running") is not True:
                raise SmokeError(f"Real pager {pane} original Host PTY stopped")
            if real_tui_shell_prompt_in_delta(state.get("text", ""), workspace.name):
                returned_to_shell = True
                break
            time.sleep(0.2)
        if not returned_to_shell:
            raise SmokeError(
                f"Real pager {pane} did not emit a fresh cmd Shell prompt after q "
                f"(cursor_before={cursors[pane]}, cursor_after={last_host_cursor})"
            )
    for pane, handle in enumerate(handles):
        checked_cli(
            executable, profile, "terminal", "--no-start", "write",
            "--handle", handle,
            "--text", f'echo restored> "{completions[pane]}"',
            "--enter", timeout=8,
        )
    deadline = time.monotonic() + 14
    while time.monotonic() < deadline and not all(path.is_file() for path in completions):
        if native_process.poll() is not None:
            raise SmokeError("GPUI exited before both real TUI Shells were restored")
        time.sleep(0.25)
    if not all(path.is_file() and path.read_text(encoding="utf-8").strip() == "restored"
               for path in completions):
        restored = [path.is_file() and path.read_text(encoding="utf-8").strip() == "restored"
                    for path in completions]
        raise SmokeError(
            f"Real TUI Shell completion marker was not written for both panes: {restored}"
        )
    final_cursors = []
    for pane, handle in enumerate(handles):
        state = real_tui_read_after_cursor(executable, profile, handle, cursors[pane])
        final_cursor = int(state.get("nextCursor", 0))
        if state.get("running") is not True or final_cursor <= cursors[pane]:
            raise SmokeError(f"Real TUI {pane} Shell exit output did not reach Host")
        final_cursors.append(final_cursor)
    end_cpu = native.cpu_times()
    rss_growth = peak_rss - start_rss
    if rss_growth > 256 * 1048576:
        raise SmokeError("Native RSS increased more than 256 MiB during two real TUIs")
    print(
        f"ISOLATED_REAL_TUI_DUAL_PASS rounds={rounds} real_apps=2 "
        f"redraws={2*rounds*2} elapsed={time.monotonic()-started:.1f}s "
        f"host_end_cursors={final_cursors} both_shells_restored=true "
        f"rss_growth_mib={rss_growth/1048576:.1f} "
        f"native_cpu_seconds={end_cpu.user+end_cpu.system-start_cpu:.2f}",
        flush=True,
    )
    return final_cursors


def await_isolated_split_inspection(native_process, gate, timeout=75):
    """Optional human/UI-automation checkpoint before the disposable crash.

    The gate lives under the authorized integration worktree, never under
    Windows Temp (which is outside the remote tool workspace boundary). Merely
    acknowledging it does not assert two panes exist: the examiner must
    inspect the actual GPUI window before signaling, and verify after crash.
    This avoids clicking or probing any other running Alera window.
    """
    print(f"ISOLATED_NATIVE_SPLIT_GATE path={gate}", flush=True)
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if native_process.poll() is not None:
            raise SmokeError("Disposable GPUI exited before split inspection")
        if gate.is_file():
            print("ISOLATED_NATIVE_SPLIT_CONFIRMED", flush=True)
            return
        time.sleep(0.2)
    raise SmokeError("Timed out waiting for isolated GPUI split inspection")


def wait_ghostty_primary(native_process, diagnostic_path, *, cursor=0,
                          marker=False, timeout=30, expected_native=True):
    """Require the expected backend, never mere process liveness.

    Counts only themed native grid projections; plain diagnostic reads do not
    increment that counter. Cursor and marker are scoped to the visible pane.
    The debug probe logs no terminal text, tokens or session identities.
    """
    deadline = time.monotonic() + timeout
    last = None
    pattern = re.compile(
        r"GPUI_GHOSTTY_DIAG cursor=(\d+) native=([01]) ready=([01]) "
        r"frames=(\d+) marker=([01]) alternate=([01])"
    )
    while time.monotonic() < deadline:
        if native_process.poll() is not None:
            raise SmokeError("Isolated GPUI exited before Ghostty projection acceptance")
        lines = diagnostic_path.read_text(encoding="utf-8", errors="replace").splitlines()
        matches = [pattern.fullmatch(line.strip()) for line in lines
                   if line.startswith("GPUI_GHOSTTY_DIAG ")]
        valid = [match for match in matches if match is not None]
        if valid:
            last = tuple(map(int, valid[-1].groups()))
            current, native, ready, frames, visible_marker, alternate = last
            backend_matches = (native == 1 and frames > 0) if expected_native else (native == 0 and frames == 0)
            if current >= cursor and ready == 1 and backend_matches and (
                    not marker or visible_marker == 1):
                return last
        time.sleep(0.2)
    raise SmokeError(
        f"Expected backend acceptance failed (native={expected_native}, minimum cursor={cursor}, "
        f"marker={marker}, last={last}); no unexpected backend accepted"
    )


def exercise_visible_ghostty_marker(executable, profile, native_process,
                                   diagnostic_path, session_id, marker, label, *, expected_native=True):
    # Advance the real PTY output cursor. Even if the prior marker remains
    # visible, it cannot satisfy a new output-cursor threshold.
    initial = checked_cli(executable, profile, "terminal", "--no-start",
                          "read", "--handle", session_id)
    cursor = int(initial.get("nextCursor", 0))
    checked_cli(executable, profile, "terminal", "--no-start", "write",
                "--handle", session_id, "--text", "echo " + marker,
                "--enter", timeout=12)
    result = wait_ghostty_primary(native_process, diagnostic_path,
                                   cursor=cursor + 1, marker=True, expected_native=expected_native)
    print(f"ISOLATED_NATIVE_GHOSTTY_{label} cursor={result[0]} "
          f"native={result[1]} ready={result[2]} frames={result[3]} "
          f"marker={result[4]}", flush=True)
    return result


def parse_ghostty_dual_projection(line):
    """Two logical visible panes in one sample; no tab IDs or output text."""
    pane = r"\((\d+), (true|false), (true|false), (\d+), (true|false), (true|false), (true|false)\)"
    match = re.fullmatch(r"GPUI_GHOSTTY_DUAL primary=" + pane + r" secondary=" + pane, line.strip())
    if match is None:
        raise SmokeError("Invalid paired Ghostty projection diagnostic")
    def decode(fields):
        return tuple(int(value) if value.isdigit() else int(value == "true") for value in fields)
    return (decode(match.groups()[:7]), decode(match.groups()[7:]))


def dual_projection_ready(sample, *, min_cursors=(0, 0), after_frames=(0, 0),
                          own_markers=False, alternate=False):
    """Require independent fresh native frames, never a hidden background tab."""
    if len(sample) != 2 or len(min_cursors) != 2 or len(after_frames) != 2:
        return False
    for pane, cursor, frames in zip(sample, min_cursors, after_frames):
        current, native, ready, projected, own, foreign, alt = pane
        if (not native or not ready or current < cursor or projected <= frames
                or (own_markers and (not own or foreign))
                or (alternate and not alt)):
            return False
    return True


def ghostty_dual_samples(diagnostic_path):
    data = diagnostic_path.read_text(encoding="utf-8", errors="replace")
    lines = data.splitlines()
    if data and not data.endswith("\n"):
        lines = lines[:-1]
    return [parse_ghostty_dual_projection(line) for line in lines
            if line.startswith("GPUI_GHOSTTY_DUAL ")]


def wait_ghostty_dual_projection(native_process, diagnostic_path, *, min_cursors=(0, 0),
                                  after_frames=(0, 0), own_markers=False, timeout=45):
    deadline = time.monotonic() + timeout
    last = None
    while time.monotonic() < deadline:
        if native_process.poll() is not None:
            raise SmokeError("Isolated Native exited before dual Ghostty projection")
        samples = ghostty_dual_samples(diagnostic_path)
        if samples:
            last = samples[-1]
            if dual_projection_ready(last, min_cursors=min_cursors,
                                     after_frames=after_frames, own_markers=own_markers):
                return last
        time.sleep(0.2)
    raise SmokeError(f"Both Ghostty panes did not produce fresh independent projections; last={last}")


def dual_shell_marker_command(run_marker, index):
    if re.fullmatch(r"[a-f0-9]{14}", run_marker) is None or type(index) is not int or index not in (0, 1):
        raise ValueError("Invalid isolated dual Ghostty marker")
    prefix = f"GHOSTTY_PROBE_{run_marker}_P"
    # cmd /L is (start, step, end). A zero step would loop forever.
    command = f"for /L %i in ({index},1,{index}) do @echo {prefix}%i"
    marker = prefix + str(index)
    assert marker not in command
    return marker, command


def wait_dual_shell_marker(executable, profile, handle, cursor, marker, timeout=12):
    """Require bounded, exact fresh Host output and a returned cmd prompt."""
    deadline = time.monotonic() + timeout
    marker = marker.encode("ascii")
    prompt_cursor = None
    while time.monotonic() < deadline:
        state = checked_cli(executable, profile, "terminal", "--no-start", "read",
                            "--handle", handle, "--cursor", str(cursor),
                            "--max-bytes", "65536", timeout=6)
        base, start, end = (state.get(key) for key in ("baseCursor", "cursor", "nextCursor"))
        if (state.get("running") is not True or state.get("truncated") is not False
                or any(type(value) is not int for value in (base, start, end))
                or not 0 <= base <= start == cursor <= end < cursor + 65536):
            raise SmokeError("Dual Ghostty Shell marker emitted unbounded or discontinuous output")
        try:
            raw = base64.b64decode(state.get("dataBase64"), validate=True)
        except (ValueError, TypeError) as error:
            raise SmokeError("Invalid dual Ghostty Shell marker bytes") from error
        if len(raw) != end - cursor:
            raise SmokeError(f"Dual Ghostty Shell marker cursor mismatch: raw_bytes={len(raw)} cursor_bytes={end-cursor}")
        # ConPTY may redraw the completed marker, including after geometry
        # updates. Require the prompt AFTER its last occurrence, with a
        # stable authoritative cursor on consecutive reads. Never allow an
        # unbounded output loop to pass as a completed command.
        if marker in raw and b"workspace>" in raw.rsplit(marker, 1)[1]:
            if end == prompt_cursor:
                print(f"ISOLATED_DUAL_SHELL_RETURN cursor={end} bytes={len(raw)} marker_occurrences={raw.count(marker)} stable=1", flush=True)
                return end
            prompt_cursor = end
        else:
            prompt_cursor = None
        time.sleep(0.2)
    raise SmokeError("Dual Ghostty marker did not return to the original cmd prompt")


def verify_dual_ghostty_after_load(executable, profile, native_process, diagnostic_path,
                                    handles, run_marker, baseline):
    # Require one simultaneous alternate-screen sample, not unrelated observations.
    after_frames = tuple(pane[3] for pane in baseline)
    if not any(dual_projection_ready(sample, after_frames=after_frames, alternate=True)
               for sample in ghostty_dual_samples(diagnostic_path)):
        raise SmokeError("No simultaneous native alternate-screen projections in both panes")
    minimum = []
    for index, handle in enumerate(handles):
        state = checked_cli(executable, profile, "terminal", "--no-start",
                            "read", "--handle", handle, timeout=12)
        cursor = state.get("nextCursor")
        if state.get("running") is not True or type(cursor) is not int or cursor < 0:
            raise SmokeError("Invalid authoritative Host cursor for dual projection")
        marker, command = dual_shell_marker_command(run_marker, index)
        checked_cli(executable, profile, "terminal", "--no-start", "write",
                    "--handle", handle, "--text", command, "--enter", timeout=12)
        minimum.append(wait_dual_shell_marker(executable, profile, handle, cursor, marker))
    result = wait_ghostty_dual_projection(
        native_process, diagnostic_path, min_cursors=minimum,
        after_frames=after_frames, own_markers=True,
    )
    if any(pane[6] for pane in result):
        raise SmokeError("Dual Ghostty did not return both panes from alternate screen")
    print(f"ISOLATED_NATIVE_GHOSTTY_DUAL_PASSED cursors={[p[0] for p in result]} "
          f"frames={[p[3] for p in result]} alternate_both=1 independent_markers=2", flush=True)
    return result


def validate_native_engine_preference(preference, native_app, native_ghostty,
                                      native_ghostty_default, native_ghostty_fallback):
    if preference is None:
        return None
    valid = native_app is not None and (
        (preference == "ghostty" and native_ghostty and not native_ghostty_default
         and not native_ghostty_fallback)
        or (preference == "alacritty" and native_ghostty_fallback and not native_ghostty)
        or (preference == "automatic" and (
            (native_ghostty and native_ghostty_default and not native_ghostty_fallback)
            or (native_ghostty_fallback and not native_ghostty and not native_ghostty_default)))
    )
    if not valid:
        return "Persisted engine test requires a Native app and matching Ghostty/default/fallback gate"
    return None


def seed_native_engine_preference(native_state, preference):
    """Create only a new file in the disposable state, never overwrite."""
    if preference not in ("automatic", "ghostty", "alacritty"):
        raise ValueError("Invalid isolated engine preference")
    path = native_state / "native-terminal-engine-v1.txt"
    with path.open("xb") as file:
        file.write((preference + "\n").encode("ascii"))
    return path


def replace_isolated_engine_preference(path, expected, next_value):
    """Only the fixture-owned state file, after the first Native process exits."""
    allowed = ("ghostty", "alacritty")
    if expected not in (*allowed, "automatic") or next_value not in allowed or expected == next_value:
        raise ValueError("Engine restart requires distinct saved choices")
    if path.name != "native-terminal-engine-v1.txt" or path.read_bytes() != (expected + "\n").encode("ascii"):
        raise SmokeError("Unexpected engine preference before restart")
    temp = path.with_suffix(".restart.tmp")
    with temp.open("xb") as file:
        file.write((next_value + "\n").encode("ascii"))
        file.flush()
        os.fsync(file.fileno())
    os.replace(temp, path)
    if path.read_bytes() != (next_value + "\n").encode("ascii"):
        raise SmokeError("Engine restart preference readback mismatch")


def capture_engine_restart_workers(executable, profile, handles):
    workers = {}
    for handle in handles:
        state = checked_cli(executable, profile, "terminal", "--no-start",
                            "read", "--handle", handle, timeout=12)
        identity = isolated_worker_identity(profile, handle)
        if state.get("running") is not True or not isolated_worker_process_alive(executable, identity[0]):
            raise SmokeError("Original isolated PTY worker not running")
        cursor = state.get("nextCursor")
        if type(cursor) is not int or cursor < 0:
            raise SmokeError("Invalid engine restart PTY cursor")
        workers[handle] = (identity, cursor)
    return workers


def verify_engine_restart_workers(before, after):
    if set(before) != set(after) or any(
            after[handle][0] != identity or after[handle][1] < cursor
            for handle, (identity, cursor) in before.items()):
        raise SmokeError("Native restart replaced an original worker/shell or rewound its output cursor")


class RestartDiagnosticLog:
    """Drain the disposable child's pipe without inheriting a disk handle."""
    def __init__(self, path):
        self.path = path
        self.lock = threading.Lock()
        self.closed = False
        with path.open("xb"):
            pass

    def collect(self, pipe):
        try:
            for line in iter(pipe.readline, b""):
                with self.lock:
                    if self.closed:
                        break
                    with self.path.open("ab") as output:
                        output.write(line)
        finally:
            pipe.close()

    def close(self):
        # Synchronize with any active append. A descendant may retain the
        # pipe, but can never retain or reopen the diagnostic file.
        with self.lock:
            self.closed = True


def run_smoke(executable, native_app=None, hold_seconds=25,
              native_reconnect=False, native_host_restart=False,
              native_split_gate=False, native_load_seconds=0, native_load_style="plain",
              native_load_target="both", native_real_tui_pager=None,
              native_real_tui_target="primary", native_real_tui_rounds=6,
              unicode_shell_gate=False, native_ghostty=False, native_windows_input=False, native_keyboard_only=False, native_window_message_focus=False, native_agent_paths=(), native_ghostty_default=False, native_ghostty_fallback=False, native_zhuyin=False, host_startup_timeout=None, native_engine_preference=None, native_engine_restart_to=None, native_ghostty_dual=False, native_dual_input=False, native_dual_painted_focus=False):
    engine_error = validate_native_engine_preference(
        native_engine_preference, native_app, native_ghostty, native_ghostty_default, native_ghostty_fallback)
    if engine_error:
        raise ValueError(engine_error)
    if native_engine_restart_to is not None and (
            os.name != "nt" or native_engine_preference not in ("automatic", "ghostty", "alacritty")
            or native_engine_restart_to not in ("ghostty", "alacritty")
            or native_engine_restart_to == native_engine_preference):
        raise ValueError("Engine restart requires Windows and distinct saved choices")
    if native_ghostty_dual and (
            not native_ghostty or native_app is None or native_split_gate
            or native_engine_restart_to is not None or native_load_seconds < 10
            or native_load_style != "ansi" or native_load_target != "both"):
        raise ValueError("Dual Ghostty gate requires Native, Ghostty and concurrent ANSI load without manual split or restart")
    if native_dual_painted_focus and not native_dual_input:
        raise ValueError("Painted focus requires the explicit dual-input gate")
    if native_dual_input:
        if not native_ghostty_dual or native_windows_input or native_real_tui_pager is not None or native_agent_paths:
            raise ValueError("Dual input requires the isolated dual Ghostty gate without other input/TUI fixtures")
        available, detail = probe_windows_interactive_desktop()
        if not available:
            raise ValueError(f"Dual Ghostty input blocked: {detail}")
    validate_real_tui_target(native_real_tui_target, native_real_tui_pager is not None,
                             native_host_restart, native_split_gate)
    run_marker = uuid.uuid4().hex[:14]
    checks = []
    gate_path = None
    with tempfile.TemporaryDirectory(prefix="alera_gpui_stream_isolated_") as temp:
        root = Path(temp)
        profile = root / "runtime"
        workspace = root / "workspace"
        profile.mkdir()
        workspace.mkdir()
        control_file = profile / "runtime-host.json"
        token = uuid.uuid4().hex + uuid.uuid4().hex
        host_args = [
                str(executable),
                "runtime-host",
                "--runtime-dir",
                str(profile),
                "--control-file",
                str(control_file),
                "--token",
                token,
                "--persistent",
                "--login-shell",
                "false",
            ]
        host_env = {**os.environ, "ALERA_RUNTIME_DIR": str(profile)}
        if native_host_restart:
            # Only this disposable Host may keep its own PTY Worker alive
            # when its supervisor crashes. Production settings are untouched.
            host_env["ALERA_TERMINAL_WORKER_PROCESS"] = "1"
        host = subprocess.Popen(
            host_args,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
            stdin=subprocess.DEVNULL,
            env=host_env,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
        # Never leave a Windows stderr file locked by an inherited PTY worker.
        # Keep only bounded, token-redacted in-memory diagnostics on failure.
        host_diagnostics = deque(maxlen=24)
        def collect_host_stderr(process):
            for line in iter(process.stderr.readline, b""):
                host_diagnostics.append(line.decode("utf-8", errors="replace"))
        threading.Thread(target=collect_host_stderr, args=(host,), daemon=True).start()
        session_id = None
        second_session_id = None
        isolated_worker_pids = set()
        stream = None
        control = None
        native_process = None
        restart_diagnostics = None
        try:
            # Local Release/IME validation can run beside other optimized
            # Cargo builds on the same disk. Only extend the startup bound;
            # all readiness, backend and exact text checks stay strict.
            startup_timeout, setup_cli_timeout = fixture_bootstrap_timeouts(
                native_ghostty_default or native_ghostty_fallback or native_zhuyin,
                host_startup_timeout,
            )
            control = wait_host_control(control_file, host, timeout=startup_timeout)
            print("ISOLATED_HOST_CONTROL_READY", flush=True)
            project_id = "project-" + run_marker
            workspace_id = "workspace-" + run_marker
            checked_cli(
                executable,
                profile,
                "project",
                "add",
                "--id",
                project_id,
                "--name",
                "Isolated stream smoke",
                "--repo-path",
                str(workspace),
                "--kind",
                "folder",
                timeout=setup_cli_timeout,
            )
            print("ISOLATED_PROJECT_REGISTERED", flush=True)
            checked_cli(
                executable,
                profile,
                "workspace",
                "register",
                "--id",
                workspace_id,
                "--project-id",
                project_id,
                "--name",
                "Smoke workspace",
                "--path",
                str(workspace),
                "--kind",
                "main",
                timeout=setup_cli_timeout,
            )
            print("ISOLATED_WORKSPACE_REGISTERED", flush=True)
            # Never retry a mutating create on timeout: the Host may have
            # accepted it before the CLI deadline. The owned Host tree is
            # disposed in finally instead of creating a duplicate PTY.
            created = checked_cli(
                executable,
                profile,
                "terminal",
                "--no-start",
                "create",
                "--workspace-id",
                workspace_id,
                timeout=setup_cli_timeout,
            )
            session_id = created["attachment"]["sessionId"]
            print("ISOLATED_PRIMARY_PTY_CREATED", flush=True)
            tab_id = created["tab"]["id"]
            checks.append("isolated Host PTY created")

            stream = StreamClient(executable, profile)
            lease_id = "native-" + run_marker
            observe = {
                "sessionId": session_id,
                "workspaceId": workspace_id,
                "tabId": tab_id,
                "viewLeaseId": lease_id,
            }
            stream.send(1, "observe", observe)
            pre_ack = []
            response = stream.until(lambda item: item.get("id") == 1, ignored=pre_ack)
            if not response.get("ok") or response.get("payload", {}).get("running") is not True:
                raise SmokeError("Isolated Host refused observation of existing PTY")
            if response["payload"].get("created") is not False:
                raise SmokeError("Observe unexpectedly reported a newly created process")
            checks.append("no-mint existing-session observation")

            # An old or copied viewLeaseId must never be allowed to type into
            # the running Terminal, even if the sessionId is correct.
            unsafe = {
                **observe,
                "viewLeaseId": "not-the-observed-lease",
                "dataBase64": base64.b64encode(b"echo should-not-run\r").decode(),
            }
            stream.send(2, "write", unsafe)
            denied = stream.until(lambda item: item.get("id") == 2)
            if denied.get("ok"):
                raise SmokeError("Host accepted a write using a different Native view lease")
            checks.append("per-key Host view lease enforced")

            marker = "SMOKE_OUTPUT_" + run_marker
            command = ("echo " + marker + "\r").encode("utf-8")
            stream.send(
                3,
                "write",
                {**observe, "dataBase64": base64.b64encode(command).decode()},
            )
            observed = list(pre_ack)
            output = bytearray()
            got_write_ack = False
            deadline = time.monotonic() + 15
            while time.monotonic() < deadline and (not got_write_ack or marker.encode() not in output):
                event = stream.until(lambda _: True, timeout=max(0.1, deadline - time.monotonic()))
                observed.append(event)
                if event.get("id") == 3:
                    if not event.get("ok"):
                        raise SmokeError("Scoped Host PTY write failed")
                    got_write_ack = True
                if event.get("event") == "output" and event.get("payload", {}).get("sessionId") == session_id:
                    output.extend(base64.b64decode(event["payload"]["dataBase64"]))
            if not got_write_ack or marker.encode() not in output:
                raise SmokeError("Did not receive PTY output on Native's persistent stream")
            checks.append("live PTY write ACK + pushed output roundtrip")

            stream.send(
                4,
                "observe",
                {
                    **observe,
                    "sessionId": "missing-" + run_marker,
                    "viewLeaseId": "native-missing-" + run_marker,
                },
            )
            missing = stream.until(lambda item: item.get("id") == 4)
            if missing.get("ok"):
                raise SmokeError("Missing Terminal was minted by observeExisting")
            checks.append("missing PTY cannot be created by observation")
            if b"should-not-run" in output:
                raise SmokeError("A denied lease unexpectedly wrote into the PTY")

            # CLI socket EOF is a view detach, not a Host-owned process kill.
            stream.close()
            stream = None
            read = checked_cli(
                executable, profile, "terminal", "--no-start", "read", "--handle", session_id
            )
            if read.get("running") is not True:
                raise SmokeError("Closing Native stream unexpectedly killed its Host PTY")
            checks.append("closing CLI stream preserves Host PTY")

            # Reattach A on a *new* Host TCP connection/CLI child, with a fresh
            # view lease. A stale view lease must never be reusable across
            # Native window closes, but the Host PTY must remain running.
            stream = StreamClient(executable, profile)
            fresh = {**observe, "viewLeaseId": "reconnected-" + run_marker}
            stream.send(11, "observe", fresh)
            fresh_ack = stream.until(lambda item: item.get("id") == 11)
            if not fresh_ack.get("ok") or fresh_ack.get("payload", {}).get("created") is not False:
                raise SmokeError("Existing Host PTY was not re-observable after stream close")
            write_and_expect_host_output(
                stream, 12, fresh,
                "echo REATTACHED_" + run_marker + "\r",
                "REATTACHED_" + run_marker,
            )
            checks.append("fresh Native view lease reconnects same Host PTY without remint")

            second = checked_cli(
                executable, profile, "terminal", "--no-start", "create",
                "--workspace-id", workspace_id,
                timeout=setup_cli_timeout,
            )
            second_session_id = second["attachment"]["sessionId"]
            print("ISOLATED_SECONDARY_PTY_CREATED", flush=True)
            second_identity = {
                "sessionId": second_session_id,
                "workspaceId": workspace_id,
                "tabId": second["tab"]["id"],
                "viewLeaseId": "second-pane-" + run_marker,
            }
            initial_workers = {}
            if native_host_restart:
                for target in (session_id, second_session_id):
                    worker = isolated_worker_identity(profile, target)
                    initial_workers[target] = worker
                    isolated_worker_pids.add(worker[0])
                if initial_workers[session_id][0] == initial_workers[second_session_id][0]:
                    raise SmokeError("Test Host reused the same worker for two PTYs")
            if second_identity["sessionId"] == session_id or second_identity["tabId"] == tab_id:
                raise SmokeError("Second PTY reused the first session or tab identity")
            stream.send(13, "observe", second_identity)
            second_ack = stream.until(lambda item: item.get("id") == 13)
            if not second_ack.get("ok") or second_ack.get("payload", {}).get("created") is not False:
                raise SmokeError("Second Native pane did not observe its own running PTY")
            write_and_expect_host_output(
                stream, 14, second_identity,
                "echo SECOND_PANE_" + run_marker + "\r",
                "SECOND_PANE_" + run_marker,
            )
            write_and_expect_host_output(
                stream, 15, fresh,
                "echo FIRST_PANE_" + run_marker + "\r",
                "FIRST_PANE_" + run_marker,
            )
            checks.append("two distinct PTYs share one CLI stream with scoped input/output")
            if unicode_shell_gate:
                bytes_checked = exercise_isolated_unicode_shell(
                    stream, executable, profile, fresh, second_identity, run_marker, workspace.name,
                )
                checks.append(
                    f"Windows PowerShell UTF-8 CJK ingress/egress ({bytes_checked} bytes), second PTY unchanged"
                )


            # More than a default 64KiB Host read window, from a real
            # interactive Windows cmd.exe. The terminal must deliver the
            # final line without a resync event or deadlocked private pipe.
            bulk_line = "BULK_" + run_marker + "_" + ("x" * 64)
            # The last line is not present in the *input* command text, so
            # detecting it proves the loop completed rather than matching
            # an echoed command prompt before its output arrives.
            bulk_marker = bulk_line + "_950"
            bulk = f"for /L %i in (1,1,950) do @echo {bulk_line}_%i\r"
            count = write_and_expect_host_output(
                stream, 16, second_identity, bulk, bulk_marker, timeout=40,
            )
            if count < 64 * 1024:
                raise SmokeError(
                    f"High-volume Host stream was shorter than 64KiB: {count} bytes"
                )
            checks.append("sustained >64KiB real PTY output arrives without resync")

            # Releasing one private Native connection must preserve both
            # Host-owned PTYs. The independent CLI read remains available.
            stream.close()
            stream = None
            for terminal_id in [session_id, second_identity["sessionId"]]:
                remaining = checked_cli(
                    executable, profile, "terminal", "--no-start", "read",
                    "--handle", terminal_id,
                )
                if remaining.get("running") is not True:
                    raise SmokeError("Closing multi-pane stream terminated a Host PTY")
            checks.append("closing dual-session Native stream preserves both Host PTYs")

            if native_app is not None:
                native_state = root / "gpui-state"
                prepare_native_preview_state(
                    native_state, workspace, session_id, workspace_id, tab_id,
                    second_session_id, second_identity["tabId"],
                    split=native_ghostty_dual,
                )
                engine_path = None
                if native_engine_preference is not None:
                    engine_path = seed_native_engine_preference(native_state, native_engine_preference)
                native_home = root / "native-home"
                native_home.mkdir()
                native_stderr_path = root / "isolated-native.stderr.log"
                with native_stderr_path.open("wb") as native_stderr:
                    native_env = {
                        **os.environ,
                        "ALERA_CLI_PATH": str(executable),
                        "ALERA_RUNTIME_DIR": str(profile),
                        "ALERA_GPUI_STATE_DIR": str(native_state),
                        "HOME": str(native_home),
                        "USERPROFILE": str(native_home),
                        "APPDATA": str(native_home / "AppData" / "Roaming"),
                        "LOCALAPPDATA": str(native_home / "AppData" / "Local"),
                    }
                    if native_load_seconds or native_real_tui_pager is not None or native_ghostty or native_ghostty_fallback:
                        # Compile-time debug-only, opt-in cursor and queue
                        # counters; never logs PTY text or Host credentials.
                        native_env["ALERA_GPUI_ISOLATED_STREAM_DIAGNOSTICS"] = "1"
                    if native_ghostty or native_ghostty_fallback:
                        if native_engine_preference is not None:
                            native_env.pop("ALERA_GPUI_GHOSTTY_VISIBLE", None)
                            native_env.pop("ALERA_GPUI_GHOSTTY_MIRROR", None)
                        elif native_ghostty_fallback:
                            native_env["ALERA_GPUI_GHOSTTY_VISIBLE"] = "0"
                            native_env.pop("ALERA_GPUI_GHOSTTY_MIRROR", None)
                        elif native_ghostty_default:
                            # Exercise the compiled startup default, not an
                            # override inherited from the test runner.
                            native_env.pop("ALERA_GPUI_GHOSTTY_VISIBLE", None)
                            native_env.pop("ALERA_GPUI_GHOSTTY_MIRROR", None)
                        else:
                            native_env["ALERA_GPUI_GHOSTTY_VISIBLE"] = "1"
                        native_env["ALERA_GPUI_ISOLATED_GHOSTTY_MARKER"] = "GHOSTTY_PROBE_" + run_marker
                        if native_ghostty_dual:
                            native_env["ALERA_GPUI_ISOLATED_DUAL_GHOSTTY"] = "1"
                        if native_dual_input:
                            native_env["ALERA_GPUI_ISOLATED_DUAL_INPUT_PAINT"] = "1"
                    if native_windows_input:
                        native_env["ALERA_GPUI_ISOLATED_INPUT_MARKER"] = "GHOSTTY_INPUT_READY_" + run_marker
                        # All isolated native input runs explicitly opt in to
                        # exact cell geometry, including optimized preview.
                        native_env["ALERA_GPUI_TSF_TRACE"] = "1"
                    native_process = subprocess.Popen(
                        [str(native_app), str(workspace.resolve())],
                        cwd=workspace,
                        env=native_env,
                        stdin=subprocess.DEVNULL,
                        stdout=subprocess.DEVNULL,
                        stderr=native_stderr,
                        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
                    )
                    print(
                        f"ISOLATED_NATIVE_UI_READY pid={native_process.pid} "
                        f"workspace={workspace} seconds={hold_seconds}",
                        flush=True,
                    )
                    if native_ghostty or native_ghostty_fallback:
                        # Slow application loading is separate from the
                        # strict fresh-marker/reconnect response deadlines.
                        wait_ghostty_primary(
                            native_process, native_stderr_path,
                            expected_native=native_ghostty, timeout=max(30, startup_timeout),
                        )
                        exercise_visible_ghostty_marker(
                            executable, profile, native_process, native_stderr_path,
                            session_id, "GHOSTTY_PROBE_" + run_marker, "INITIAL",
                            expected_native=native_ghostty,
                        )
                        checks.append("visible Ghostty native grid projected real isolated PTY output"
                                      if native_ghostty else "explicit Alacritty fallback displayed real isolated PTY output")
                        if engine_path is not None:
                            if engine_path.read_bytes() != (native_engine_preference + "\n").encode("ascii"):
                                raise SmokeError("Native startup unexpectedly rewrote engine preference")
                            print(f"ISOLATED_NATIVE_ENGINE_PREFERENCE {native_engine_preference} backend_verified=1", flush=True)
                            checks.append("saved device-local engine preference selected expected backend without environment overrides")
                    if native_agent_paths:
                        from native_ghostty_agent_probe import exercise_agent
                        for name, agent_path in native_agent_paths:
                            try:
                                checks.append(exercise_agent(
                                    checked_cli, wait_ghostty_primary, executable, profile,
                                    native_process, native_stderr_path, session_id,
                                    workspace, name, agent_path,
                                ))
                            except RuntimeError as error:
                                raise SmokeError(str(error)) from error
                    if native_windows_input:
                        from native_ghostty_input_probe import exercise_input
                        try:
                            checks.extend(exercise_input(
                                checked_cli, wait_ghostty_primary, executable, profile,
                                native_process, native_stderr_path, session_id, second_session_id,
                                workspace, run_marker, keyboard_only=native_keyboard_only,
                                window_message_focus=native_window_message_focus,
                                zhuyin=native_zhuyin,
                            ))
                        except RuntimeError as error:
                            raise SmokeError(str(error)) from error
                    if native_reconnect:
                        old_pid, new_pid = interrupt_only_native_private_stream(
                            native_process, executable, profile
                        )
                        for terminal_id in (session_id, second_session_id):
                            state = checked_cli(
                                executable, profile, "terminal", "--no-start",
                                "read", "--handle", terminal_id,
                            )
                            if state.get("running") is not True:
                                raise SmokeError(
                                    "Native private relay restart terminated a Host PTY"
                                )
                        checks.append("Native private CLI stream automatically respawned; both Host PTYs survived")
                        print(
                            f"ISOLATED_NATIVE_STREAM_RECONNECTED old={old_pid} new={new_pid}",
                            flush=True,
                        )
                        if native_ghostty or native_ghostty_fallback:
                            exercise_visible_ghostty_marker(
                                executable, profile, native_process, native_stderr_path,
                                session_id, "GHOSTTY_PROBE_" + run_marker, "RECONNECTED",
                                expected_native=native_ghostty,
                            )
                            checks.append("visible Ghostty projected fresh PTY output after private stream reconnect"
                                          if native_ghostty else "explicit Alacritty fallback displayed fresh output after private stream reconnect")
                    if native_host_restart:
                        if native_split_gate:
                            gate_path = Path(__file__).resolve().parents[2] / (
                                f".gpui-split-{run_marker}.signal"
                            )
                            await_isolated_split_inspection(native_process, gate_path)
                        original_relay_pid = unique_native_stream_pid(
                            native_process, executable, profile
                        )
                        original_host_pid = host.pid
                        # Only the Host Popen owned by this test is killed;
                        # the two disposable Worker processes intentionally
                        # remain alive under the isolated runtime profile.
                        host.kill()
                        host.wait(timeout=10)
                        print(
                            f"ISOLATED_TEST_HOST_CRASHED pid={original_host_pid}",
                            flush=True,
                        )
                        time.sleep(0.6)
                        host = subprocess.Popen(
                            host_args,
                            stdin=subprocess.DEVNULL,
                            stdout=subprocess.DEVNULL,
                            stderr=subprocess.PIPE,
                            env=host_env,
                            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
                        )
                        threading.Thread(
                            target=collect_host_stderr, args=(host,), daemon=True
                        ).start()
                        control = wait_host_control(control_file, host, timeout=startup_timeout)
                        # This is intentionally a strict E2E check: Native
                        # must not need an external createOrAttach that could
                        # mint an unexpected Shell. It may only reobserve
                        # Host-owned, previously authenticated sessions.
                        restored = False
                        # Native backs off stream retries as far as 32s.
                        # Allow more than two maximum-delay retry periods
                        # before declaring genuine failure to auto-recover.
                        deadline = time.monotonic() + 75
                        while time.monotonic() < deadline:
                            if native_process.poll() is not None:
                                raise SmokeError("GUI exited when disposable Host restarted")
                            try:
                                state_a = checked_cli(
                                    executable, profile, "terminal", "--no-start",
                                    "read", "--handle", session_id, timeout=4,
                                )
                                state_b = checked_cli(
                                    executable, profile, "terminal", "--no-start",
                                    "read", "--handle", second_session_id, timeout=4,
                                )
                                restored = (state_a.get("running") is True
                                            and state_b.get("running") is True)
                            except (SmokeError, subprocess.TimeoutExpired):
                                restored = False
                            if restored:
                                break
                            time.sleep(0.5)
                        if not restored:
                            workers_still_alive = all(
                                isolated_worker_identity(profile, identity) == initial_workers[identity]
                                and isolated_worker_process_alive(
                                    executable, initial_workers[identity][0]
                                )
                                for identity in (session_id, second_session_id)
                            )
                            raise SmokeError(
                                "Native/Host did not automatically recover both persisted "
                                "PTY workers after actual Host crash (75s); "
                                f"original_workers_alive={workers_still_alive}; "
                                "recovery-only attach gap remains"
                            )
                        for identity in (session_id, second_session_id):
                            if isolated_worker_identity(profile, identity) != initial_workers[identity]:
                                raise SmokeError("Host restarted/replaced a PTY Worker or Shell")
                        # A CLI relay may reconnect its own socket without
                        # replacing its process. Unlike an explicit private
                        # CLI kill, Host restart does not require a new PID.
                        relay = unique_native_stream_pid(
                            native_process, executable, profile
                        )
                        checks.append(
                            "Native reobserved both original PTYs after actual isolated Host crash/restart"
                        )
                        print(
                            f"ISOLATED_NATIVE_HOST_RESTORED host={host.pid} "
                            f"relay={relay} initial_relay={original_relay_pid} "
                            "workers_preserved=2",
                            flush=True,
                        )
                    if native_load_seconds:
                        if native_ghostty_dual:
                            dual_baseline = wait_ghostty_dual_projection(
                                native_process, native_stderr_path, timeout=max(45, startup_timeout))
                            print(f"ISOLATED_NATIVE_GHOSTTY_DUAL_READY cursors={[p[0] for p in dual_baseline]} "
                                  f"frames={[p[3] for p in dual_baseline]}", flush=True)
                        exercise_native_two_pty_sustained_load(
                            executable, profile, native_process,
                            (session_id, second_session_id), run_marker,
                            native_load_seconds, style=native_load_style,
                            target=native_load_target,
                        )
                        if native_load_target == "both":
                            checks.append(
                                "simultaneous paced dual-PTY TUI output completed with bounded Native RSS"
                            )
                        else:
                            checks.append(
                                "background second-PTY TUI output completed while first terminal remained interactive"
                            )
                        if native_ghostty_dual:
                            verify_dual_ghostty_after_load(
                                executable, profile, native_process, native_stderr_path,
                                (session_id, second_session_id), run_marker, dual_baseline)
                            checks.append("both distinct visible Ghostty panes projected concurrent alternate-screen output and fresh independent Shell markers")
                    if native_ghostty and native_load_seconds and native_load_target == "both":
                        primary = checked_cli(executable, profile, "terminal", "--no-start",
                                              "read", "--handle", session_id)
                        result = wait_ghostty_primary(native_process, native_stderr_path,
                                                       cursor=int(primary.get("nextCursor", 0)))
                        if native_load_style == "ansi":
                            # Require the actual visible native screen to have
                            # observed alternate-screen mode during the load.
                            log = native_stderr_path.read_text(encoding="utf-8", errors="replace")
                            if not re.search(r"GPUI_GHOSTTY_DIAG cursor=\d+ native=1 ready=1 frames=[1-9]\d* marker=[01] alternate=1", log):
                                raise SmokeError("Visible Ghostty never projected the alternate-screen load")
                        print(f"ISOLATED_NATIVE_GHOSTTY_LOAD cursor={result[0]} frames={result[3]}", flush=True)
                        checks.append("visible Ghostty caught up to real primary PTY after sustained output")
                    if native_dual_input:
                        from native_ghostty_dual_input_probe import exercise_dual_input
                        try:
                            checks.extend(exercise_dual_input(
                                checked_cli, wait_ghostty_dual_projection,
                                executable, profile, native_process, native_stderr_path,
                                (session_id, second_session_id), workspace, run_marker,
                                painted_focus_only=native_dual_painted_focus))
                        except RuntimeError as error:
                            lines = native_stderr_path.read_text(encoding="utf-8", errors="replace").splitlines()
                            paint = [line for line in lines if re.fullmatch(
                                r"GPUI_GHOSTTY_DUAL_INPUT_(?:ROW column=\d+ bg=[0-9a-f]{6} expected=[01] selected=[01]|PAINT bg=[0-9a-f]{6} selected=[01] visible=[01] background_draw=[01] x=[-0-9.]+ y=[-0-9.]+ scale=[0-9.]+)", line)]
                            # Only numeric fixture diagnostics, never raw PTY text.
                            raise SmokeError(str(error) + "; paint=" + ("; ".join(list(dict.fromkeys(paint))[-8:]) or "none")) from error
                    if native_real_tui_pager is not None:
                        if native_real_tui_target == "both":
                            wait_for_native_dual_tui_panes(
                                native_process, native_stderr_path,
                            )
                            exercise_native_dual_real_tui(
                                executable, profile, native_process,
                                (session_id, second_session_id),
                                workspace, run_marker, native_real_tui_pager,
                                rounds=native_real_tui_rounds,
                            )
                            checks.append(
                                "two concurrently running real less pagers navigated independently and restored both Shells"
                            )
                        else:
                            pager_cursor = exercise_native_real_tui(
                                executable, profile, native_process, session_id,
                                workspace, run_marker, native_real_tui_pager,
                            )
                            if native_ghostty:
                                result = wait_ghostty_primary(
                                    native_process, native_stderr_path, cursor=pager_cursor,
                                )
                                print(f"ISOLATED_NATIVE_GHOSTTY_PAGER cursor={result[0]} frames={result[3]}", flush=True)
                                checks.append("visible Ghostty projected the real pager return to the original Shell")
                            checks.append(
                                "real full-screen pager repainted top/end/top and returned to same Host Shell"
                            )
                    until = time.monotonic() + hold_seconds
                    while time.monotonic() < until:
                        if native_process.poll() is not None:
                            raise SmokeError(
                                f"isolated GPUI window exited unexpectedly: "
                                f"code={native_process.returncode}"
                            )
                        time.sleep(0.2)
                checks.append("isolated Native GPUI window remained alive")
                if native_load_seconds or native_real_tui_pager is not None:
                    diagnostic_lines = [line.strip() for line in
                                        native_stderr_path.read_text(encoding="utf-8", errors="replace").splitlines()
                                        if line.startswith("GPUI_STREAM_DIAG ")]
                    for line in diagnostic_lines[-4:]:
                        print("ISOLATED_" + line, flush=True)
                    print(f"ISOLATED_GPUI_STREAM_DIAGNOSTIC_SAMPLES {len(diagnostic_lines)}", flush=True)
                    if native_split_gate:
                        if not diagnostic_lines:
                            raise SmokeError("No Native debug output cursors; cannot certify GUI catch-up")
                        native_cursors = native_visible_cursors_from_diagnostic(
                            diagnostic_lines[-1], 2,
                        )
                        final_host_cursors = [int(checked_cli(
                            executable, profile, "terminal", "--no-start", "read", "--handle", handle,
                        ).get("nextCursor", 0)) for handle in (session_id, second_session_id)]
                        if any(native_cursor < host_cursor for native_cursor, host_cursor in
                               zip(native_cursors, final_host_cursors)):
                            raise SmokeError(
                                "Native visible VT streams have not caught up to Host: "
                                f"Native={native_cursors}, Host={final_host_cursors}"
                            )
                        checks.append("both simultaneous Native visible VT cursors caught up to authenticated Host")
                        print(
                            f"ISOLATED_NATIVE_STREAM_CAUGHT_UP native={native_cursors} "
                            f"host={final_host_cursors}", flush=True,
                        )
                    if native_real_tui_pager is not None and not native_split_gate:
                        if not diagnostic_lines:
                            raise SmokeError("No Native debug cursors to check real TUI repaint")
                        native_cursor = native_primary_cursor_from_diagnostic(
                            diagnostic_lines[-1],
                        )
                        host_cursor = int(checked_cli(
                            executable, profile, "terminal", "--no-start", "read",
                            "--handle", session_id,
                        ).get("nextCursor", 0))
                        if native_cursor < host_cursor:
                            raise SmokeError(
                                "Real TUI output did not reach visible Native viewport: "
                                f"Native={native_cursor}, Host={host_cursor}"
                            )
                        checks.append("Native visible VT caught up after real TUI navigation")
                        print(
                            f"ISOLATED_NATIVE_REAL_TUI_CAUGHT_UP native={native_cursor} "
                            f"host={host_cursor}", flush=True,
                        )
                if native_engine_restart_to is not None:
                    handles = (session_id, second_session_id)
                    before = capture_engine_restart_workers(executable, profile, handles)
                    # Stop only the owned disposable Native process, not its
                    # Host or workers. This is a process restart, not a
                    # graceful-close UX test.
                    native_process.terminate()
                    native_process.wait(timeout=15)
                    if host.poll() is not None:
                        raise SmokeError("Native process exit terminated its Host")
                    verify_engine_restart_workers(before, capture_engine_restart_workers(executable, profile, handles))
                    replace_isolated_engine_preference(engine_path, native_engine_preference, native_engine_restart_to)
                    restart_log = root / "isolated-native-restart.stderr.log"
                    restart_diagnostics = RestartDiagnosticLog(restart_log)
                    native_process = subprocess.Popen(
                        [str(native_app), str(workspace.resolve())], cwd=workspace,
                        env=native_env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                        stderr=subprocess.PIPE, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
                    )
                    threading.Thread(target=restart_diagnostics.collect,
                                     args=(native_process.stderr,), daemon=True).start()
                    expected_native = native_engine_restart_to == "ghostty"
                    wait_ghostty_primary(native_process, restart_log, expected_native=expected_native,
                                         timeout=max(30, startup_timeout))
                    result = exercise_visible_ghostty_marker(
                        executable, profile, native_process, restart_log, session_id,
                        "GHOSTTY_PROBE_" + run_marker, "ENGINE_RESTART", expected_native=expected_native,
                    )
                    after = capture_engine_restart_workers(executable, profile, handles)
                    verify_engine_restart_workers(before, after)
                    if host.poll() is not None:
                        raise SmokeError("Isolated Host did not survive Native restart")
                    if engine_path.read_bytes() != (native_engine_restart_to + "\n").encode("ascii"):
                        raise SmokeError("Restarted Native rewrote the saved preference")
                    print(f"ISOLATED_NATIVE_ENGINE_RESTART {native_engine_preference}->{native_engine_restart_to} "
                          f"host={host.pid} original_workers=2 cursor={result[0]} native={result[1]}", flush=True)
                    checks.append("Native process restart selected the changed saved engine and preserved both original Host workers")
            return checks
        except Exception as error:
            diagnostics = "".join(host_diagnostics)[-900:].replace(token, "[redacted]").strip()
            raise SmokeError(
                f"{error}; isolated_host_exit={host.poll()}; "
                f"isolated_host_stderr={diagnostics or '(none)'}"
            ) from error
        finally:
            if restart_diagnostics is not None:
                restart_diagnostics.close()
            if gate_path is not None:
                gate_path.unlink(missing_ok=True)
            if native_process is not None and native_process.poll() is None:
                native_process.terminate()
                try:
                    native_process.wait(timeout=4)
                except subprocess.TimeoutExpired:
                    native_process.kill()
                    native_process.wait(timeout=3)
            if stream is not None:
                stream.close()
            if control is not None:
                for terminal_id in (session_id, second_session_id):
                    if terminal_id is None:
                        continue
                    try:
                        host_rpc(control, "terminate", {"sessionId": terminal_id})
                    except (OSError, KeyError, SmokeError):
                        pass
                if os.name != "nt":
                    try:
                        host_rpc(control, "host.shutdown", {})
                    except (OSError, KeyError, SmokeError):
                        pass
            if os.name == "nt" and host.poll() is None:
                # PTY workers can deliberately outlive a graceful Host
                # shutdown for crash recovery. This Host is disposable:
                # stop ONLY the exact process tree we just created, while
                # its parent is still alive so taskkill /T can find the
                # worker and its ConPTY bootstrap grandchildren.
                try:
                    subprocess.run(
                        ["taskkill", "/T", "/F", "/PID", str(host.pid)],
                        stdin=subprocess.DEVNULL,
                        stdout=subprocess.DEVNULL,
                        stderr=subprocess.DEVNULL,
                        timeout=12,
                        check=False,
                    )
                except (OSError, subprocess.TimeoutExpired):
                    pass
            if host.poll() is None:
                try:
                    host.wait(timeout=4)
                except subprocess.TimeoutExpired:
                    host.terminate()
                    try:
                        host.wait(timeout=3)
                    except subprocess.TimeoutExpired:
                        host.kill()
                        host.wait(timeout=3)
            for worker_pid in isolated_worker_pids:
                stop_only_isolated_worker(executable, worker_pid)


def validate_native_focus_mode(windows_input, zhuyin, keyboard_only,
                               window_message, physical):
    """Choose one explicit focus path for actual IME; never keyboard-only."""
    if window_message and physical:
        return "Choose only one native focus mode"
    if (window_message or physical) and not windows_input:
        return "Explicit native focus requires --native-windows-input"
    if physical and keyboard_only:
        return "Physical focus requires the exact painted cell"
    if zhuyin and (not windows_input or keyboard_only
                   or not (window_message or physical)):
        return "--native-zhuyin requires --native-windows-input and one explicit focus mode with exact painted cell"
    return None


def validate_native_zhuyin_image(zhuyin, native_app):
    """Release acceptance must use the shipped image identity."""
    if zhuyin and (native_app is None or native_app.name.lower() != "aleranative.exe"):
        return ("--native-zhuyin requires a disposable, hash-verified AleraNative.exe "
                "(shipped basename); use native_gpui_ime_smoke.py for filename A/B diagnostics")
    return None


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path, help="compiled Alera CLI (experimental)")
    parser.add_argument("--native-app", type=Path, help="optional GPUI exe to launch with an isolated preview tab")
    parser.add_argument("--native-reconnect", action="store_true",
                        help="kill only this Native GUI's scoped private relay and verify automatic respawn")
    parser.add_argument("--native-host-restart", action="store_true",
                        help="crash only disposable Host, verify Worker/Shell identity and Native reattach")
    parser.add_argument("--native-split-gate", action="store_true",
                        help="pause before isolated Host crash for actual GPUI dual-pane visual/focus inspection")
    parser.add_argument("--native-load-seconds", type=int, default=0,
                        help="run 10-60s of paced, concurrent output in both disposable PTYs")
    parser.add_argument("--native-load-style", choices=("plain", "ansi"), default="plain",
                        help="plain scrollback or ANSI/alternate-screen cursor-addressed TUI stress")
    parser.add_argument("--native-load-target", choices=("both", "secondary"), default="both",
                        help="emit in both PTYs or leave primary idle for foreground key latency testing")
    parser.add_argument("--native-real-tui-pager", type=Path,
                        help="opt-in actual full-screen, read-only less.exe (absolute Windows path)")
    parser.add_argument("--native-real-tui-target", choices=("primary", "both"),
                        default="primary", help="real less.exe in first viewport or both verified split panes")
    parser.add_argument("--native-real-tui-rounds", type=int, default=6,
                        help="1..20 interleaved top/end real pager redraw rounds per visible pane")
    parser.add_argument("--require-interactive-desktop", action="store_true",
                        help="fail before creating a Host if Win32 cursor input is unavailable; does not assert IME success")
    parser.add_argument("--unicode-shell-gate", action="store_true",
                        help="opt-in strict UTF-8 PowerShell CJK ingress/egress and second-PTY isolation")
    parser.add_argument("--native-ghostty", action="store_true",
                        help="require actual visible Ghostty projections and real PTY marker, no Alacritty fallback")
    parser.add_argument("--native-ghostty-default", action="store_true",
                        help="with --native-ghostty, remove both env overrides and require the compiled candidate default")
    parser.add_argument("--native-ghostty-fallback", action="store_true",
                        help="force and require Alacritty in a Ghostty-capable candidate, with real PTY markers")
    parser.add_argument("--native-engine-preference", choices=("automatic", "ghostty", "alacritty"),
                        help="seed an isolated device-local engine setting and verify without environment overrides")
    parser.add_argument("--native-engine-restart-to", choices=("ghostty", "alacritty"),
                        help="restart only the owned Native process with a different saved engine on the original Host PTYs")
    parser.add_argument("--native-ghostty-dual", action="store_true",
                        help="restore two existing split-pane identities and require independent native projections during ANSI load")
    parser.add_argument("--native-dual-input", action="store_true",
                        help="verify two actual pixel bands and targeted primary/secondary/primary Windows keyboard input")
    parser.add_argument("--native-dual-painted-focus", action="store_true",
                        help="separately verify scoped window-message focus at measured painted cells; does not certify desktop pixels")
    parser.add_argument("--native-windows-input", action="store_true",
                        help="opt-in real Win32 mouse and key input to foreground disposable Ghostty window only")
    parser.add_argument("--native-zhuyin", action="store_true",
                        help="require actual Windows IME preedit and exact Zhuyin candidate in existing Taiwan input layout")
    parser.add_argument("--native-keyboard-only", action="store_true",
                        help="allow keyboard-only acceptance when the exact painted mouse target cannot be established")
    parser.add_argument("--native-physical-focus", action="store_true",
                        help="explicitly use the guarded physical mouse at the exact painted cell for Zhuyin A/B testing")
    parser.add_argument("--native-window-message-focus", action="store_true",
                        help="focus the exact painted cell by a scoped HWND message instead of a global mouse click")
    parser.add_argument("--native-codex", type=Path,
                        help="opt-in isolated installed Codex startup/exit TUI (no model request)")
    parser.add_argument("--native-claude", type=Path,
                        help="opt-in isolated installed Claude Code startup/exit TUI (no model request)")
    parser.add_argument("--host-startup-timeout", type=int, default=None,
                        help="bounded isolated Host and setup CLI timeout (5..120 seconds; local candidate defaults to 90)")
    parser.add_argument("--hold-seconds", type=int, default=25)
    args = parser.parse_args()
    if not args.cli.is_file() or (args.native_app is not None and not args.native_app.is_file()):
        parser.error("CLI and optional Native app paths must be existing executable files")
    if args.host_startup_timeout is not None and not 5 <= args.host_startup_timeout <= 120:
        parser.error("--host-startup-timeout must be between 5 and 120")
    if not 1 <= args.hold_seconds <= 180:
        parser.error("--hold-seconds must be between 1 and 180")
    if (args.native_reconnect or args.native_host_restart) and args.native_app is None:
        parser.error("Native fault injection requires --native-app")
    if args.native_ghostty_fallback and (args.native_ghostty or args.native_app is None
                                         or args.native_host_restart or args.native_load_seconds
                                         or args.native_real_tui_pager is not None):
        parser.error("--native-ghostty-fallback requires a candidate --native-app and cannot mix native/load/host-restart/pager gates")
    if args.native_ghostty_default and not args.native_ghostty:
        parser.error("--native-ghostty-default requires --native-ghostty")
    engine_error = validate_native_engine_preference(
        args.native_engine_preference, args.native_app, args.native_ghostty,
        args.native_ghostty_default, args.native_ghostty_fallback)
    if engine_error:
        parser.error(engine_error)
    focus_error = validate_native_focus_mode(
        args.native_windows_input, args.native_zhuyin, args.native_keyboard_only,
        args.native_window_message_focus, args.native_physical_focus)
    if focus_error:
        parser.error(focus_error)
    image_error = validate_native_zhuyin_image(args.native_zhuyin, args.native_app)
    if image_error:
        parser.error(image_error)
    if args.native_keyboard_only and not args.native_windows_input:
        parser.error('--native-keyboard-only requires --native-windows-input')
    if args.native_windows_input and not (args.native_ghostty and args.require_interactive_desktop):
        parser.error("--native-windows-input requires --native-ghostty and --require-interactive-desktop")
    if args.native_dual_input and not (args.native_ghostty_dual and args.require_interactive_desktop):
        parser.error("--native-dual-input requires --native-ghostty-dual and --require-interactive-desktop")
    if args.native_dual_painted_focus and not args.native_dual_input:
        parser.error("--native-dual-painted-focus requires --native-dual-input")
    native_agent_paths = tuple((name, path.resolve()) for name, path in
                               (("codex", args.native_codex), ("claude", args.native_claude))
                               if path is not None)
    if native_agent_paths and not (args.native_app and args.native_ghostty):
        parser.error("Agent TUI acceptance requires --native-app and --native-ghostty")
    for name, path in native_agent_paths:
        allowed = ("codex.cmd", "codex.exe") if name == "codex" else ("claude.exe",)
        if not path.is_file() or path.name.lower() not in allowed:
            parser.error("Expected installed " + name + " executable")
    if args.native_ghostty and args.native_app is None:
        parser.error("--native-ghostty requires --native-app built with Ghostty diagnostics (Debug or local default-preview Release)")
    if args.require_interactive_desktop:
        if args.native_app is None:
            parser.error("--require-interactive-desktop needs --native-app")
        available, detail = probe_windows_interactive_desktop()
        if not available:
            parser.error(f"Windows IME UI acceptance BLOCKED: {detail}")
        print(f"WINDOWS_IME_DESKTOP_INPUT_READY: {detail}", flush=True)
    if args.native_reconnect and args.native_host_restart:
        parser.error("Use only one Native fault injection mode per isolated run")
    if args.native_split_gate and not args.native_host_restart:
        parser.error("--native-split-gate requires --native-host-restart")
    if args.native_load_seconds and not (args.native_app and
                                         10 <= args.native_load_seconds <= 60):
        parser.error("--native-load-seconds requires --native-app and 10..60 seconds")
    try:
        validate_real_tui_target(
            args.native_real_tui_target,
            args.native_real_tui_pager is not None,
            args.native_host_restart,
            args.native_split_gate,
        )
    except ValueError as error:
        parser.error(str(error))
    if not 1 <= args.native_real_tui_rounds <= 20:
        parser.error("--native-real-tui-rounds must be 1..20")
    if args.native_real_tui_pager is not None:
        if args.native_app is None or not args.native_real_tui_pager.is_file():
            parser.error("--native-real-tui-pager requires --native-app and an installed less.exe")
        try:
            real_tui_less_command(args.native_real_tui_pager.resolve(),
                                  Path.cwd().resolve() / "isolated-tui-input.txt")
        except ValueError as error:
            parser.error(str(error))
    try:
        results = run_smoke(
            args.cli.resolve(), native_app=args.native_app.resolve()
            if args.native_app is not None else None,
            hold_seconds=args.hold_seconds,
            host_startup_timeout=args.host_startup_timeout,
            native_reconnect=args.native_reconnect,
            native_host_restart=args.native_host_restart,
            native_split_gate=args.native_split_gate,
            native_load_seconds=args.native_load_seconds,
            native_load_style=args.native_load_style,
            native_load_target=args.native_load_target,
            native_real_tui_pager=args.native_real_tui_pager.resolve()
            if args.native_real_tui_pager is not None else None,
            native_real_tui_target=args.native_real_tui_target,
            native_real_tui_rounds=args.native_real_tui_rounds,
            unicode_shell_gate=args.unicode_shell_gate,
            native_ghostty=args.native_ghostty,
            native_ghostty_default=args.native_ghostty_default,
            native_ghostty_fallback=args.native_ghostty_fallback,
            native_engine_preference=args.native_engine_preference,
            native_engine_restart_to=args.native_engine_restart_to,
            native_ghostty_dual=args.native_ghostty_dual,
            native_dual_input=args.native_dual_input,
            native_dual_painted_focus=args.native_dual_painted_focus,
            native_windows_input=args.native_windows_input,
            native_zhuyin=args.native_zhuyin,
            native_keyboard_only=args.native_keyboard_only,
            native_window_message_focus=args.native_window_message_focus,
            native_agent_paths=native_agent_paths,
        )
    except (SmokeError, OSError, KeyError, ValueError, subprocess.TimeoutExpired) as error:
        print(f"FAIL: isolated Terminal stream smoke: {error}", file=sys.stderr)
        sys.exit(1)
    print(f"PASS: {len(results)} isolated Host/CLI stream contracts")
    for item in results:
        print(" - " + item)
