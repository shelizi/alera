"""Windows input acceptance for a disposable, foreground Ghostty GPUI only.

No production Host, clipboard, IME setting or other window is modified.
Win32 input is synthetic OS input, not proof of a human IME composition.
Every packet is scoped to the same foreground HWND and test process.
"""
import base64
import ctypes
import os
import re
from pathlib import Path
import time

from native_terminal_visual_latency_probe import isolated_window, physical_rect


def input_packet(vk=0, scan=0, flags=0):
    from ctypes import wintypes

    class Mouse(ctypes.Structure):
        _fields_ = [("dx", wintypes.LONG), ("dy", wintypes.LONG),
                    ("data", wintypes.DWORD), ("flags", wintypes.DWORD),
                    ("time", wintypes.DWORD), ("extra", ctypes.c_size_t)]

    class Key(ctypes.Structure):
        _fields_ = [("vk", wintypes.WORD), ("scan", wintypes.WORD),
                    ("flags", wintypes.DWORD), ("time", wintypes.DWORD),
                    ("extra", ctypes.c_size_t)]

    class Hardware(ctypes.Structure):
        _fields_ = [("msg", wintypes.DWORD), ("low", wintypes.WORD),
                    ("high", wintypes.WORD)]

    class Union(ctypes.Union):
        _fields_ = [("mouse", Mouse), ("key", Key), ("hardware", Hardware)]

    class Input(ctypes.Structure):
        _fields_ = [("type", wintypes.DWORD), ("value", Union)]

    packet = Input()
    packet.type = 1
    packet.value.key = Key(vk, scan, flags, 0, 0)
    return packet


def foreground_guard(process, workspace, expected_hwnd=None):
    import psutil
    import win32gui
    import win32process
    import win32api

    if process.poll() is not None:
        raise RuntimeError("Isolated GPUI process has exited")
    actual = psutil.Process(process.pid)
    if str(workspace.resolve()).casefold() not in [a.casefold() for a in actual.cmdline()[1:]]:
        raise RuntimeError("Refusing input: workspace argument does not match owned fixture")
    # Popen uses the absolute, caller-selected Native candidate path. Do not
    # accept a similarly named installed application or a different launch.
    hwnd = isolated_window(process.pid, expected_exe=process.args[0])
    if (expected_hwnd is not None and hwnd != expected_hwnd
            or win32gui.GetForegroundWindow() != hwnd
            or win32process.GetWindowThreadProcessId(hwnd)[1] != process.pid):
        raise RuntimeError("Refusing input: foreground HWND changed")
    if any(win32api.GetAsyncKeyState(k) & 0x8000 for k in (0x10, 0x11, 0x12, 0x5B, 0x5C)):
        raise RuntimeError("Refusing input: a physical modifier is held")
    return hwnd


def send_key_pair(process, workspace, hwnd, vk=0, scan=0, flags=0):
    foreground_guard(process, workspace, hwnd)
    first = input_packet(vk, scan, flags)
    second = input_packet(vk, scan, flags | 2)
    # Batch down/up so modifier/target handoff cannot split a held key.
    packets = (type(first) * 2)(first, type(first)())
    packets[1].type = second.type
    packets[1].value.key.vk = vk
    packets[1].value.key.scan = scan
    packets[1].value.key.flags = flags | 2
    api = ctypes.windll.user32.SendInput
    api.argtypes = [ctypes.c_uint, ctypes.c_void_p, ctypes.c_int]
    api.restype = ctypes.c_uint
    if api(2, ctypes.byref(packets), ctypes.sizeof(first)) != 2:
        raise RuntimeError("Win32 SendInput did not accept both key events")


def type_ascii(process, workspace, hwnd, text):
    if not text.isascii() or not text.isalnum():
        raise ValueError("Only harmless ASCII letters/digits are permitted")
    for char in text:
        send_key_pair(process, workspace, hwnd, vk=ord(char.upper()))
        time.sleep(0.025)
    send_key_pair(process, workspace, hwnd, vk=13)


def type_unicode(process, workspace, hwnd, text):
    if not text or len(text) > 32 or any(ord(c) < 32 for c in text):
        raise ValueError("Only short printable Unicode fixture text is permitted")
    raw = text.encode("utf-16-le")
    for i in range(0, len(raw), 2):
        send_key_pair(process, workspace, hwnd,
                      scan=int.from_bytes(raw[i:i+2], "little"), flags=4)
        time.sleep(0.025)
    send_key_pair(process, workspace, hwnd, vk=13)


def marker_band_point(mask):
    """Select an actual fixture-colored pixel, not an inferred screen position.

    A release build has no debug-only paint trace. Require a compact,
    continuous marker band with no disjoint same-color regions.
    """
    import numpy as np

    ys, xs = np.where(mask)
    if len(xs) < 200:
        return None
    x0, x1, y0, y1 = int(xs.min()), int(xs.max()), int(ys.min()), int(ys.max())
    if not (40 <= x1-x0 <= 600 and 5 <= y1-y0 <= 80):
        return None
    region = mask[y0:y1+1, x0:x1+1]
    if (region.mean() < 0.35
            or not region.any(axis=0).all()
            or not region.any(axis=1).all()):
        return None
    closest = int(np.argmin((2*xs-x0-x1)**2 + (2*ys-y0-y1)**2))
    return int(xs[closest]), int(ys[closest])


def color_band(camera, hwnd, diagnostic=False):
    import numpy as np

    left, top, width, height = physical_rect(hwnd)
    frame = np.asarray(camera.grab({"left": left, "top": top,
                                   "width": width, "height": height}))[:, :, :3]
    target = np.array([137, 231, 17], dtype=np.int16)
    distances = np.max(np.abs(frame.astype(np.int16) - target), axis=2)
    mask = distances <= 3
    ys, xs = np.where(mask)
    if diagnostic:
        i, j = np.unravel_index(distances.argmin(), distances.shape)
        print(f"ISOLATED_BAND_DIAG shape={width}x{height} matching={len(xs)} closest={frame[i,j].tolist()} distance={int(distances[i,j])} unique_sample={len(np.unique(frame[::16,::16].reshape(-1,3),axis=0))}", flush=True)
    point = marker_band_point(mask)
    return (left + point[0], top + point[1]) if point is not None else None


def painted_marker_point(diagnostic_path, hwnd):
    """Map the actual clipped GPUI paint cell to physical screen coordinates."""
    import math
    import win32gui

    pattern = re.compile(r"GPUI_GHOSTTY_INPUT_HIT x=([\d.]+) y=([\d.]+) scale=([\d.]+)")
    matches = [pattern.fullmatch(line.strip()) for line in
               diagnostic_path.read_text(encoding="utf-8", errors="replace").splitlines()
               if line.startswith("GPUI_GHOSTTY_INPUT_HIT ")]
    matches = [m for m in matches if m is not None]
    if not matches:
        return None
    x, y, scale = map(float, matches[-1].groups())
    if not all(map(math.isfinite, (x, y, scale))) or not 0.5 <= scale <= 8:
        raise RuntimeError("Invalid fixture paint geometry")
    dpi = ctypes.windll.user32.GetDpiForWindow(ctypes.c_void_p(hwnd))
    if dpi == 0 or abs(dpi / 96 - scale) > 0.05:
        raise RuntimeError("Fixture paint scale does not match Win32 window DPI")
    px, py = round(x * scale), round(y * scale)
    _, _, width, height = win32gui.GetClientRect(hwnd)
    if not 0 <= px < width or not 0 <= py < height:
        raise RuntimeError("Fixture paint point is outside the current client area")
    return win32gui.ClientToScreen(hwnd, (px, py))


def focus_by_window_message(process, workspace, hwnd, point):
    """Deliver only to the owned HWND, never the global mouse or another app."""
    import win32gui
    import win32con
    foreground_guard(process, workspace, hwnd)
    x, y = win32gui.ScreenToClient(hwnd, point)
    _, _, width, height = win32gui.GetClientRect(hwnd)
    if not (0 <= x < min(width, 32768) and 0 <= y < min(height, 32768)):
        raise RuntimeError("Refusing window message: marker outside client")
    coordinates = x | (y << 16)
    for message, button in (
        (win32con.WM_LBUTTONDOWN, win32con.MK_LBUTTON),
        (win32con.WM_LBUTTONUP, 0),
    ):
        foreground_guard(process, workspace, hwnd)
        win32gui.PostMessage(hwnd, message, button, coordinates)
    print("ISOLATED_NATIVE_GHOSTTY_WINDOW_MESSAGE_FOCUS targeted_hwnd=1", flush=True)


def click_band(process, workspace, hwnd, point):
    from ctypes import wintypes as W
    import win32gui
    import win32process

    foreground_guard(process, workspace, hwnd)
    # A paint/MSS point is in physical screen pixels. Use the matching
    # physical APIs for hit testing, cursor motion and restoration.
    # Requiring the exact foreground workbench HWND is stricter than PID only.
    user = ctypes.windll.user32
    user.WindowFromPhysicalPoint.argtypes = [W.POINT]
    user.WindowFromPhysicalPoint.restype = W.HWND
    user.GetPhysicalCursorPos.argtypes = [ctypes.POINTER(W.POINT)]
    user.GetPhysicalCursorPos.restype = W.BOOL
    user.SetPhysicalCursorPos.argtypes = [ctypes.c_int, ctypes.c_int]
    user.SetPhysicalCursorPos.restype = W.BOOL
    user.GetThreadDpiAwarenessContext.argtypes = []
    user.GetThreadDpiAwarenessContext.restype = W.HANDLE
    user.GetAwarenessFromDpiAwarenessContext.argtypes = [W.HANDLE]
    user.GetAwarenessFromDpiAwarenessContext.restype = ctypes.c_int
    awareness = user.GetAwarenessFromDpiAwarenessContext(
        user.GetThreadDpiAwarenessContext())
    left, top, width, height = physical_rect(hwnd)
    if not (left <= point[0] < left + width and top <= point[1] < top + height):
        raise RuntimeError("Refusing physical mouse input: point outside owned DWM bounds")

    def owns_hit(hit):
        return bool(hit and hit == hwnd and
                    win32process.GetWindowThreadProcessId(hit)[1] == process.pid)

    def physical_hit():
        return owns_hit(user.WindowFromPhysicalPoint(W.POINT(*point)))

    logical_owned = owns_hit(win32gui.WindowFromPoint(point))
    physical_owned = physical_hit()
    print(f"ISOLATED_NATIVE_GHOSTTY_HIT dpi_awareness={awareness} "
          f"logical_owned={int(logical_owned)} physical_owned={int(physical_owned)}", flush=True)
    if awareness != 2 or not physical_owned:
        raise RuntimeError("Refusing physical mouse input: unconfirmed physical target")

    def cursor():
        value = W.POINT()
        if not user.GetPhysicalCursorPos(ctypes.byref(value)):
            raise RuntimeError("Physical cursor position unavailable")
        return value.x, value.y

    original = cursor()
    if not user.SetPhysicalCursorPos(*point):
        raise RuntimeError("Refusing click: physical cursor move was rejected")
    try:
        foreground_guard(process, workspace, hwnd)
        if cursor() != point or not physical_hit():
            raise RuntimeError("Refusing click: pointer target changed")
        # Batch both mouse events to avoid leaving a held button.
        packet = input_packet()
        packets = (type(packet) * 2)()
        packets[0].type = packets[1].type = 0
        packets[0].value.mouse.flags = 0x0002
        packets[1].value.mouse.flags = 0x0004
        user.SendInput.argtypes = [W.UINT, ctypes.c_void_p, ctypes.c_int]
        user.SendInput.restype = W.UINT
        if user.SendInput(2, ctypes.byref(packets), ctypes.sizeof(packet)) != 2:
            raise RuntimeError("Physical mouse batch was not accepted")
    finally:
        if win32gui.GetForegroundWindow() == hwnd and cursor() == point and physical_hit():
            user.SetPhysicalCursorPos(*original)


def exact_fixture_ack(output, expected):
    # Reject a longer value with the correct prefix (particularly duplicate
    # Unicode commits, whose expected Base64 may have no padding).
    for prefix in ("GHOSTTY_ASCII_", "GHOSTTY_UNICODE_", "GHOSTTY_ZHUYIN_"):
        if expected.startswith(prefix):
            payloads = re.findall(re.escape(prefix) + r"([A-Za-z0-9+/=]+)", output)
            return payloads == [expected[len(prefix):]]
    return expected in output


def wait_host_text(checked_cli, executable, profile, handle, after, expected,
                   process, timeout=20):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError("GPUI exited during Windows input probe")
        state = checked_cli(executable, profile, "terminal", "--no-start",
                            "read", "--handle", handle, "--cursor", str(after))
        if exact_fixture_ack(str(state.get("text", "")), expected):
            return int(state["nextCursor"])
        time.sleep(0.15)
    raise RuntimeError("Exact input fixture acknowledgement not observed in original PTY")


def ime_callback_counts(lines):
    """Return only numeric event metadata, never the actual input/log text."""
    result = {"focused_preedit": 0, "focused_commit": 0,
              "unfocused_terminal": 0, "other_input": 0, "empty": 0}
    pattern = re.compile(
        r"Alera GPUI TSF: input event=(preedit|commit) terminal=(true|false) "
        r"focused=(true|false) chars=([0-9]+)"
    )
    for line in lines:
        match = pattern.fullmatch(line.strip())
        if match is None:
            continue
        event, terminal, focused, count = match.groups()
        if terminal != "true":
            result["other_input"] += 1
        elif focused != "true":
            result["unfocused_terminal"] += 1
        elif int(count) == 0:
            result["empty"] += 1
        else:
            result["focused_" + event] += 1
    return result


def latest_tsf_profile(lines):
    """Return only bounded metadata from the last owning UI-thread query."""
    valid = re.compile(
        r"Alera GPUI TSF: profile phase=(commit|preedit) "
        r"provider=(microsoft-bopomofo|asus-bopomofo|weasel|other-taiwan-tip|"
        r"non-taiwan-tip|keyboard-layout|unknown) langid=([0-9a-f]{4}) "
        r"active=(true|false) native=(true|false)"
    )
    unavailable = re.compile(
        r"Alera GPUI TSF: profile phase=(commit|preedit) "
        r"unavailable=(inactive-window|focus-changed|com hresult=[0-9a-f]{8}|"
        r"query hresult=[0-9a-f]{8})"
    )
    for line in reversed(lines):
        if valid.fullmatch(line) or unavailable.fullmatch(line):
            return line
    return "TSF profile unavailable (no fresh diagnostic)"


def ime_shape_counts(lines):
    """Bounded callback classes only, never copy arbitrary log text."""
    pattern = re.compile(
        r"Alera GPUI TSF: terminal shape event=(preedit|commit) "
        r"class=(empty|ascii|bopomofo|han|other)"
    )
    result = {}
    for line in lines:
        match = pattern.fullmatch(line.strip())
        if match:
            key = "_".join(match.groups())
            result[key] = result.get(key, 0) + 1
    return result


def native_message_counts(lines):
    """Count only fixed HWND-boundary event classes, never arbitrary data."""
    pattern = re.compile(
        r"Alera GPUI TSF: native-message class=("
        r"keydown-(?:process|packet|other)|char-(?:ascii|han|bopomofo|other)|"
        r"ime-(?:start|end|char|context-active|context-inactive|"
        r"composition-(?:preedit|result|both|other)))"
    )
    result = {}
    for line in lines:
        match = pattern.fullmatch(line.strip())
        if match:
            key = match.group(1)
            result[key] = result.get(key, 0) + 1
    return result


def query_fixture_ime_mode(process, workspace, hwnd):
    """Best-effort, read-only IMM compatibility query of the owned window.

    Modern TSF input services may not expose an IMM status. Unknown or
    negative readback does not prove an IME bug; the actual event gate
    remains authoritative. Never activate or change a keyboard profile.
    """
    from ctypes import wintypes
    import win32process

    foreground_guard(process, workspace, hwnd)
    get_ime = ctypes.windll.imm32.ImmGetDefaultIMEWnd
    get_ime.argtypes = [wintypes.HWND]
    get_ime.restype = wintypes.HWND
    ime = get_ime(hwnd)
    if not ime or win32process.GetWindowThreadProcessId(ime)[1] != process.pid:
        return "unknown"
    send = ctypes.windll.user32.SendMessageTimeoutW
    send.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM,
                     wintypes.LPARAM, wintypes.UINT, wintypes.UINT,
                     ctypes.POINTER(ctypes.c_size_t)]
    send.restype = wintypes.LPARAM

    def query(command):
        foreground_guard(process, workspace, hwnd)
        output = ctypes.c_size_t()
        # WM_IME_CONTROL, IMC_GETOPENSTATUS / IMC_GETCONVERSIONMODE,
        # SMTO_ABORTIFHUNG | SMTO_BLOCK. These are query commands only.
        if not send(ime, 0x0283, command, 0, 0x0003, 500, ctypes.byref(output)):
            return None
        return output.value

    opened, conversion = query(0x0005), query(0x0001)
    if opened is None or conversion is None:
        return "unknown"
    if opened == 0:
        return "imm_closed"
    if conversion & 0x0001 and not conversion & 0x0100:
        return "imm_native"
    return "imm_alphanumeric"


def wait_native_ime_event(process, workspace, hwnd, diagnostic_path, start_line,
                          event, timeout=5):
    """Observe actual focused terminal IMM/TSF callbacks, not VK_PACKET."""
    if event not in ("preedit", "commit"):
        raise ValueError("Unknown IME event")
    pattern = re.compile(
        r"Alera GPUI TSF: input event=" + event
        + r" terminal=true focused=true chars=([1-9][0-9]*)"
    )
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        foreground_guard(process, workspace, hwnd)
        lines = diagnostic_path.read_text(encoding="utf-8", errors="replace").splitlines()
        if any(pattern.fullmatch(line.strip()) for line in lines[start_line:]):
            print("ISOLATED_NATIVE_IME_PROFILE " + latest_tsf_profile(lines[start_line:]), flush=True)
            return len(lines)
        time.sleep(0.1)
    fresh = diagnostic_path.read_text(
        encoding="utf-8", errors="replace").splitlines()[start_line:]
    counts = ime_callback_counts(fresh)
    detail = " ".join(f"{key}={value}" for key, value in counts.items())
    shapes = " ".join(f"{key}={value}" for key, value in sorted(ime_shape_counts(fresh).items())) or "unavailable"
    messages = " ".join(f"{key}={value}" for key, value in sorted(native_message_counts(fresh).items())) or "unavailable"
    raise RuntimeError(f"No actual focused Terminal IME {event} callback; input test stopped; {detail}; shapes: {shapes}; native_messages: {messages}; {latest_tsf_profile(fresh)}")


# Set-1 hardware positions for the standard Bopomofo layout. Unlike
# virtual-key packets with scan=0, these enter the real keyboard path.
ZHUYIN_SCAN_CODES = {"s": 0x1F, "u": 0x16, "3": 0x04,
                     "escape": 0x01, "enter": 0x1C}


def send_zhuyin_scan(process, workspace, hwnd, key):
    send_key_pair(process, workspace, hwnd, scan=ZHUYIN_SCAN_CODES[key], flags=8)


def exercise_zhuyin_candidate(checked_cli, executable, profile, process,
                              diagnostic_path, handle, workspace, hwnd, ready):
    """Use the already active Taiwan IME; never select/change a layout."""
    import win32process

    foreground_guard(process, workspace, hwnd)
    thread_id, _ = win32process.GetWindowThreadProcessId(hwnd)
    layout_api = ctypes.windll.user32.GetKeyboardLayout
    layout_api.argtypes = [ctypes.c_uint]
    layout_api.restype = ctypes.c_void_p
    layout = layout_api(thread_id)
    if layout is None or layout & 0xffff != 0x0404:
        raise RuntimeError("ZHuyin test requires an already-active Taiwan keyboard layout; no layout change attempted")
    # A/B the external diagnostic separately from real IME acceptance.
    # The same-thread TSF callback still reports its native mode.
    mode = ("external-query-omitted" if
            os.environ.get("ALERA_GPUI_SMOKE_SKIP_EXTERNAL_IME_QUERY") == "1"
            else query_fixture_ime_mode(process, workspace, hwnd))
    print("ISOLATED_NATIVE_IME_CONTEXT taiwan_layout=1 mode=" + mode, flush=True)
    # The observer must be installed in this private run to distinguish an
    # absent OS event from missing instrumentation in an older executable.
    lines = diagnostic_path.read_text(encoding="utf-8", errors="replace").splitlines()
    observed = any(line.strip() == "Alera GPUI TSF: native-message observer=installed"
                   for line in lines)
    print(f"ISOLATED_NATIVE_IME_MESSAGE_OBSERVER installed={int(observed)}", flush=True)
    # A candidate produced by the OS (preedit plus non-empty result) is
    # required. An ordinary Unicode SendInput packet cannot pass this gate.
    def line_count():
        return len(diagnostic_path.read_text(encoding="utf-8", errors="replace").splitlines())

    def phonetics():
        for key in ("s", "u"):
            send_zhuyin_scan(process, workspace, hwnd, key)
            time.sleep(0.15)

    cancelled_start = line_count()
    phonetics()  # standard Zhuyin layout: ㄋㄧ
    wait_native_ime_event(process, workspace, hwnd, diagnostic_path, cancelled_start, "preedit")
    send_zhuyin_scan(process, workspace, hwnd, "escape")  # cancel first composition
    time.sleep(0.25)
    candidate_start = line_count()
    phonetics()
    wait_native_ime_event(process, workspace, hwnd, diagnostic_path, candidate_start, "preedit")
    send_zhuyin_scan(process, workspace, hwnd, "3")  # third tone
    time.sleep(0.3)
    send_zhuyin_scan(process, workspace, hwnd, "enter")  # confirm current candidate
    wait_native_ime_event(process, workspace, hwnd, diagnostic_path, candidate_start, "commit")
    expected_text = "\u4f60"
    marker = "GHOSTTY_ZHUYIN_" + base64.b64encode(expected_text.encode("utf-8")).decode()
    # Some IMEs consume Enter to confirm; others also submit the line.
    # Read the original PTY first and submit once only if not acknowledged.
    state = checked_cli(executable, profile, "terminal", "--no-start",
                        "read", "--handle", handle, "--cursor", str(ready))
    if exact_fixture_ack(str(state.get("text", "")), marker):
        end = int(state["nextCursor"])
    else:
        send_zhuyin_scan(process, workspace, hwnd, "enter")
        end = wait_host_text(checked_cli, executable, profile, handle, ready, marker, process)
    print("ISOLATED_NATIVE_GHOSTTY_ZHUYIN actual_preedit=1 actual_commit=1 exact_utf8_bytes=3 cancelled_prefix_absent=1", flush=True)
    return end


def exercise_input(checked_cli, wait_ghostty_primary, executable, profile,
                   process, diagnostic_path, handle, other_handle, workspace, run_marker, keyboard_only=False, window_message_focus=False, zhuyin=False):
    if os.name != "nt" or not workspace.parent.name.startswith("alera_gpui_stream_isolated_"):
        raise RuntimeError("Input acceptance requires the owned Windows smoke fixture")
    import mss
    import win32api
    import win32gui

    script = workspace / "ghostty-input-fixture.ps1"
    script.write_text(
        "$u=New-Object System.Text.UTF8Encoding $false\n"
        "[Console]::InputEncoding=$u; [Console]::OutputEncoding=$u; $OutputEncoding=$u\n"
        "$e=[char]27; [Console]::WriteLine($e+'[48;2;17;231;137m'+('M'*24)+$e+'[0m')\n"
        "[Console]::WriteLine('GHOSTTY_INPUT_READY_" + run_marker + "')\n"
        + (
            "$a=Read-Host 'Zhuyin fixture'\n"
            "[Console]::WriteLine('GHOSTTY_ZHUYIN_'+[Convert]::ToBase64String($u.GetBytes($a)))\n"
            if zhuyin else
            "$a=Read-Host 'ASCII fixture'\n"
            "[Console]::WriteLine('GHOSTTY_ASCII_'+[Convert]::ToBase64String($u.GetBytes($a)))\n"
            "$b=Read-Host 'Unicode fixture'\n"
            "[Console]::WriteLine('GHOSTTY_UNICODE_'+[Convert]::ToBase64String($u.GetBytes($b)))\n"
        ),
        encoding="utf-8-sig",
    )
    def state(session):
        return checked_cli(executable, profile, "terminal", "--no-start",
                           "read", "--handle", session)
    other_before = int(state(other_handle)["nextCursor"])
    before = int(state(handle)["nextCursor"])
    checked_cli(executable, profile, "terminal", "--no-start", "write", "--handle", handle,
                "--text", 'powershell.exe -NoLogo -NoProfile -File "' + str(script) + '"',
                "--enter", timeout=12)
    ready = wait_host_text(checked_cli, executable, profile, handle, before,
                           "GHOSTTY_INPUT_READY_" + run_marker, process)
    wait_ghostty_primary(process, diagnostic_path, cursor=ready)
    with mss.MSS() as camera:
        hwnd = foreground_guard(process, workspace)
        deadline = time.monotonic() + 5
        point = None
        while time.monotonic() < deadline:
            foreground_guard(process, workspace, hwnd)
            point = painted_marker_point(diagnostic_path, hwnd)
            if point:
                print("ISOLATED_NATIVE_GHOSTTY_PAINT measured_cell=1", flush=True)
            if point:
                break
            time.sleep(0.1)
        if point is None:
            pixel_point = color_band(camera, hwnd, diagnostic=True)
            # Older packaged binaries omit the opt-in painted-cell trace.
            # Their unique real painted fixture band is an independent
            # physical hit measurement; never use an estimate.
            if (Path(process.args[0]).name.lower() == "aleranative.exe"
                    and pixel_point is not None):
                foreground_guard(process, workspace, hwnd)
                if win32gui.WindowFromPoint(pixel_point) != hwnd:
                    raise RuntimeError("Refusing Release pixel marker: owned workbench is occluded")
                x, y = win32gui.ScreenToClient(hwnd, pixel_point)
                _, _, width, height = win32gui.GetClientRect(hwnd)
                if not (0 <= x < width and 0 <= y < height):
                    raise RuntimeError("Refusing Release pixel marker: outside client area")
                point = pixel_point
                print("ISOLATED_NATIVE_GHOSTTY_PAINT measured_pixel_band=1", flush=True)
        if point is None:
            if not keyboard_only:
                raise RuntimeError("Actual clipped terminal marker paint position not found; no mouse/key injection")
            print("ISOLATED_NATIVE_GHOSTTY_MOUSE skipped=1; keyboard-only fixture", flush=True)
        elif window_message_focus:
            focus_by_window_message(process, workspace, hwnd, point)
            time.sleep(0.25)
        else:
            click_band(process, workspace, hwnd, point)
            print("ISOLATED_NATIVE_GHOSTTY_MOUSE painted_cell_hit=1", flush=True)
            time.sleep(0.15)
        if zhuyin:
            if point is None:
                raise RuntimeError("Zhuyin acceptance requires exact painted focus target")
            end = exercise_zhuyin_candidate(
                checked_cli, executable, profile, process, diagnostic_path,
                handle, workspace, hwnd, ready,
            )
            wait_ghostty_primary(process, diagnostic_path, cursor=end)
            if int(state(other_handle)["nextCursor"]) != other_before:
                raise RuntimeError("Zhuyin input unexpectedly reached second PTY")
            return [
                "actual Win32 IME phonetic preedit and candidate result, cancellation and exact original PTY UTF-8 acknowledgement",
                "second PTY cursor unchanged during actual candidate composition",
            ]
        ascii_text = "ghostty" + "".join(str(int(c, 16) % 10) for c in run_marker[:6])
        expected_ascii = ascii_text.upper() if win32api.GetKeyState(0x14) & 1 else ascii_text
        type_ascii(process, workspace, hwnd, ascii_text)
        ascii_marker = "GHOSTTY_ASCII_" + base64.b64encode(expected_ascii.encode()).decode()
        ascii_end = wait_host_text(checked_cli, executable, profile, handle, ready,
                                   ascii_marker, process)
        wait_ghostty_primary(process, diagnostic_path, cursor=ascii_end)
        print(f"ISOLATED_NATIVE_GHOSTTY_ASCII exact_chars={len(expected_ascii)}", flush=True)
        unicode_text = "\u7e41\u9ad4\u4e2d\u6587\u6e2c\u8a66"
        type_unicode(process, workspace, hwnd, unicode_text)
        unicode_marker = "GHOSTTY_UNICODE_" + base64.b64encode(unicode_text.encode()).decode()
        end = wait_host_text(checked_cli, executable, profile, handle, ascii_end,
                             unicode_marker, process)
        wait_ghostty_primary(process, diagnostic_path, cursor=end)
        if int(state(other_handle)["nextCursor"]) != other_before:
            raise RuntimeError("Windows input unexpectedly reached second PTY")
        print(f"ISOLATED_NATIVE_GHOSTTY_UNICODE exact_utf8_bytes={len(unicode_text.encode())} other_pty_unchanged=1",
              flush=True)
    results = ["exact Win32 ASCII key roundtrip through visible Ghostty and real PTY",
               "Win32 Unicode packets roundtrip through GPUI and original PTY; other PTY unchanged"]
    if point and window_message_focus:
        results.insert(0, "targeted Win32 window-message focus at measured painted Ghostty cell")
    elif point:
        results.insert(0, "real Win32 mouse hit in measured painted Ghostty grid")
    return results
