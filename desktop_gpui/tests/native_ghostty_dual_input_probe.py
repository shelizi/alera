"""Actual two-pane Windows pixel/focus acceptance for an owned Native fixture.

Screenshots are in memory only. Never move the global pointer or change IME
configuration; focus is a targeted WM_LBUTTON message at an actual colored
pixel. Unicode packets and Return are real Win32 SendInput events, not proof
of physical keyboard hardware or human IME composition.
"""
import base64
import ctypes
import os
import re
import time

from native_ghostty_input_probe import (
    foreground_guard, focus_by_window_message, marker_band_point, type_unicode,
)
from native_terminal_visual_latency_probe import physical_rect

# Distinct fixture colors for primary, secondary, then primary again.
BANDS = ((17, 231, 137), (229, 79, 173), (47, 166, 239))


def band_points(frame, indices):
    import numpy as np

    if (frame.ndim != 3 or frame.shape[2] < 3 or not indices
            or len(set(indices)) != len(indices)
            or any(type(index) is not int or not 0 <= index < len(BANDS) for index in indices)):
        raise ValueError("Invalid dual-pane pixel fixture")
    points = {}
    rgb = frame[:, :, :3].astype(np.int16)
    for index in indices:
        target = np.array(BANDS[index][::-1], dtype=np.int16)
        mask = np.max(np.abs(rgb - target), axis=2) <= 3
        point = marker_band_point(mask)
        if point is None:
            return None
        points[index] = point
    # The disposable layout has primary on the left and secondary on the
    # right. Do not estimate positions from window-width percentages.
    if 0 in points and 1 in points and points[1][0] - points[0][0] < 80:
        return None
    if 2 in points and 1 in points and points[1][0] - points[2][0] < 80:
        return None
    return points


def band_diagnostics(frame, indices):
    """Report only fixture color counts and geometry; never persist pixels."""
    import numpy as np
    rgb = frame[:, :, :3].astype(np.int16)
    details = []
    for index in indices:
        target = np.array(BANDS[index][::-1], dtype=np.int16)
        distances = np.max(np.abs(rgb - target), axis=2)
        mask = distances <= 3
        ys, xs = np.where(mask)
        if len(xs):
            x0, x1, y0, y1 = int(xs.min()), int(xs.max()), int(ys.min()), int(ys.max())
            region = mask[y0:y1+1, x0:x1+1]
            geometry = f" bounds={x0},{y0},{x1-x0+1},{y1-y0+1} coverage={region.mean():.3f}"
        else:
            geometry = ""
        nearest = np.unravel_index(distances.argmin(), distances.shape)
        details.append(f"band{index} matches={len(xs)} nearest_distance={int(distances.min())} nearest_rgb={rgb[nearest][::-1].tolist()}{geometry}")
    return f"frame={frame.shape[1]}x{frame.shape[0]}; " + "; ".join(details)


def fixture_color_evidence(raw, index):
    """Inspect only the known fixture escape and marker, not Shell text."""
    color = ";".join(map(str, BANDS[index])).encode("ascii")
    # ConPTY may combine SGR properties into a single escape. Check each
    # control sequence, not a specific leading ESC[48 assumption.
    sgr = re.findall(rb"\x1b\[([0-9;:]*)m", raw)
    pattern = re.compile(rb"(?:^|;)48;2;" + re.escape(color) + rb"(?:;|$)")
    exact = sum(bool(pattern.search(sequence)) for sequence in sgr)
    return exact, raw.count(b"M"*16)


def fixture_ack(index, text):
    if type(index) is not int or index not in (0, 1, 2):
        raise ValueError("Invalid dual-pane input round")
    return "DACK" + str(index) + "_" + base64.b64encode(text.encode("utf-8")).decode("ascii")


def verify_ack(output, index, text):
    expected = fixture_ack(index, text)
    prefix = "DACK" + str(index) + "_"
    matches = re.findall(re.escape(prefix) + r"[A-Za-z0-9+/=]+", output)
    # ConPTY may redraw an identical completed line. Reject any mismatched
    # payload, including a longer value with the correct Base64 prefix.
    return bool(matches) and all(value == expected for value in matches)


def fixture_script(indices):
    if tuple(indices) not in ((0, 2), (1,)):
        raise ValueError("Unexpected fixture rounds")
    lines = [
        "$u=New-Object System.Text.UTF8Encoding $false",
        "[Console]::InputEncoding=$u; [Console]::OutputEncoding=$u; $OutputEncoding=$u",
        "$e=[char]27",
    ]
    for index in indices:
        color = ";".join(map(str, BANDS[index]))
        lines.extend([
            f"[Console]::WriteLine($e+'[48;2;{color}m'+('M'*16)+$e+'[0m')",
            f"[Console]::WriteLine('DREADY{index}')",
            f"$a=Read-Host 'Input {index}'",
            f"[Console]::WriteLine('DACK{index}_'+[Convert]::ToBase64String($u.GetBytes($a)))",
        ])
    return "\n".join(lines) + "\n"


def painted_fixture_geometry(log, indices, dpi, client_size):
    """Only a visible matching background draw can locate a fixture cell."""
    trace = re.compile(r"GPUI_GHOSTTY_DUAL_INPUT_PAINT bg=([0-9a-f]{6}) selected=([01]) visible=([01]) background_draw=([01]) x=([-0-9.]+) y=([-0-9.]+) scale=([0-9.]+)")
    points = {}
    for line in log.splitlines():
        match = trace.fullmatch(line)
        if not match:
            continue
        for index in indices:
            if match[1] != "".join(f"{channel:02x}" for channel in BANDS[index]):
                continue
            # Never reuse an older valid point after a newer clipped,
            # selected, malformed or out-of-client paint of that color.
            points.pop(index, None)
            if match.groups()[1:4] != ("0", "1", "1"):
                continue
            try:
                x, y, scale = map(float, match.groups()[4:])
            except ValueError:
                continue
            if not 0.5 <= scale <= 8 or abs(dpi/96 - scale) > .05:
                continue
            px, py = round(x*scale), round(y*scale)
            if 0 <= px < min(client_size[0], 32768) and 0 <= py < min(client_size[1], 32768):
                points[index] = (px, py)
    if set(points) != set(indices):
        return None
    primary = points.get(0, points.get(2))
    if primary and 1 in points and points[1][0] - primary[0] < 80:
        return None
    return points


def owned_painted_points(process, workspace, hwnd, indices, diagnostic_path, timeout=12):
    """Independent window-message test; deliberately NOT pixel acceptance."""
    import win32gui
    from ctypes import wintypes
    user = ctypes.windll.user32
    user.GetDpiForWindow.argtypes = [wintypes.HWND]
    user.GetDpiForWindow.restype = ctypes.c_uint
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        foreground_guard(process, workspace, hwnd)
        rect = physical_rect(hwnd)
        _, _, cw, ch = win32gui.GetClientRect(hwnd)
        log = diagnostic_path.read_text(encoding="utf-8", errors="replace")
        points = painted_fixture_geometry(log, indices, user.GetDpiForWindow(hwnd), (cw, ch))
        if points is not None:
            points = {index: win32gui.ClientToScreen(hwnd, point) for index, point in points.items()}
            foreground_guard(process, workspace, hwnd)
            if physical_rect(hwnd) != rect:
                raise RuntimeError("Refusing painted focus: owned geometry changed")
            return points
        time.sleep(.15)
    raise RuntimeError("No valid independent fixture-painted cell geometry")


def owned_capture_diagnostic(process, workspace, hwnd, indices, frame, rect, diagnostic_path):
    """Cross-check the owned window surface and exact painted cells.

    Evidence only; never a substitute for unoccluded desktop pixels.
    No capture is saved and no unrelated window is read.
    """
    import numpy as np
    import win32gui
    import win32api
    from ctypes import wintypes
    from PIL import ImageGrab

    foreground_guard(process, workspace, hwnd)
    if physical_rect(hwnd) != rect:
        return "geometry_changed"
    user = ctypes.windll.user32
    user.WindowFromPhysicalPoint.argtypes = [wintypes.POINT]
    user.WindowFromPhysicalPoint.restype = wintypes.HWND
    user.GetDpiForWindow.argtypes = [wintypes.HWND]
    user.GetDpiForWindow.restype = ctypes.c_uint
    user.GetThreadDpiAwarenessContext.argtypes = []
    user.GetThreadDpiAwarenessContext.restype = wintypes.HANDLE
    user.GetAwarenessFromDpiAwarenessContext.argtypes = [wintypes.HANDLE]
    user.GetAwarenessFromDpiAwarenessContext.restype = ctypes.c_int
    left, top, width, height = rect
    _, _, cw, ch = win32gui.GetClientRect(hwnd)
    dpi = user.GetDpiForWindow(hwnd)
    awareness = user.GetAwarenessFromDpiAwarenessContext(user.GetThreadDpiAwarenessContext())
    monitor = win32api.GetMonitorInfo(win32api.MonitorFromWindow(hwnd, 2))
    monitor_rect = monitor["Monitor"]
    window_rect = win32gui.GetWindowRect(hwnd)
    origin = win32gui.ClientToScreen(hwnd, (0, 0))
    cloak = ctypes.c_uint()
    cloak_result = ctypes.windll.dwmapi.DwmGetWindowAttribute(
        ctypes.c_void_p(hwnd), 14, ctypes.byref(cloak), ctypes.sizeof(cloak))
    trace = re.compile(r"GPUI_GHOSTTY_DUAL_INPUT_PAINT bg=([0-9a-f]{6}) selected=0 visible=1 background_draw=1 x=([-0-9.]+) y=([-0-9.]+) scale=([0-9.]+)")
    matches = [trace.fullmatch(line) for line in diagnostic_path.read_text(encoding="utf-8", errors="replace").splitlines()]
    details = []
    for index in indices:
        color = "".join(f"{channel:02x}" for channel in BANDS[index])
        match = next((m for m in reversed(matches) if m and m[1] == color), None)
        if match is None:
            continue
        x, y, scale = map(float, match.groups()[1:])
        px, py = round(x*scale), round(y*scale)
        if not 0 <= px < cw or not 0 <= py < ch or abs(dpi/96 - scale) > .05:
            details.append(f"band{index} paint_dpi_or_client_mismatch=1")
            continue
        sx, sy = win32gui.ClientToScreen(hwnd, (px, py))
        in_frame = left <= sx < left+width and top <= sy < top+height
        in_monitor = monitor_rect[0] <= sx < monitor_rect[2] and monitor_rect[1] <= sy < monitor_rect[3]
        physical_hit = user.WindowFromPhysicalPoint(wintypes.POINT(sx, sy))
        logical_hit = win32gui.WindowFromPoint((sx, sy))
        if not (in_frame and in_monitor and physical_hit == hwnd and logical_hit == hwnd):
            details.append(f"band{index} paint_point_not_owned=1 screen={sx},{sy} "
                           f"frame={int(in_frame)} monitor={int(in_monitor)} "
                           f"physical_owned={int(physical_hit == hwnd)} logical_owned={int(logical_hit == hwnd)}")
            continue
        foreground_guard(process, workspace, hwnd)
        dc = win32gui.GetDC(0)
        try:
            value = ctypes.windll.gdi32.GetPixel(ctypes.c_void_p(dc), sx, sy)
        finally:
            win32gui.ReleaseDC(0, dc)
        desktop = frame[sy-top, sx-left, :3][::-1].tolist()
        gdi = [value & 255, (value >> 8) & 255, (value >> 16) & 255] if value != -1 else None
        details.append(f"band{index} paint_client={px},{py} mss_rgb={desktop} gdi_rgb={gdi}")
    try:
        foreground_guard(process, workspace, hwnd)
        owned = np.asarray(ImageGrab.grab(window=hwnd).convert("RGB"))[:, :, ::-1]
        foreground_guard(process, workspace, hwnd)
        details.append("hwnd_capture " + band_diagnostics(owned, indices))
    except (OSError, RuntimeError, ValueError) as error:
        details.append(f"hwnd_capture_unavailable={type(error).__name__}")
    return (f"dpi={dpi} awareness={awareness} client={cw}x{ch} origin={origin} "
            f"dwm={rect} window={window_rect} monitor={monitor_rect} "
            f"cloaked={cloak.value if cloak_result == 0 else 'unknown'}; "
            + "; ".join(details))


def owned_pixel_points(camera, process, workspace, hwnd, indices, diagnostic_path, timeout=12):
    import numpy as np
    from ctypes import wintypes
    import win32gui

    user = ctypes.windll.user32
    user.WindowFromPhysicalPoint.argtypes = [wintypes.POINT]
    user.WindowFromPhysicalPoint.restype = wintypes.HWND
    deadline = time.monotonic() + timeout
    last = None
    while time.monotonic() < deadline:
        foreground_guard(process, workspace, hwnd)
        rect = physical_rect(hwnd)
        left, top, width, height = rect
        frame = np.asarray(camera.grab(dict(left=left, top=top, width=width, height=height)))
        foreground_guard(process, workspace, hwnd)
        if physical_rect(hwnd) != rect:
            raise RuntimeError("Refusing dual-pane input: window geometry changed during capture")
        last = frame
        points = band_points(frame, indices)
        if points is not None:
            points = {index: (left+x, top+y) for index, (x,y) in points.items()}
            # Exact physical HWND, client bounds and logical hit are all
            # required before allowing a targeted mouse message.
            _, _, cw, ch = win32gui.GetClientRect(hwnd)
            for point in points.values():
                x, y = win32gui.ScreenToClient(hwnd, point)
                if (user.WindowFromPhysicalPoint(wintypes.POINT(*point)) != hwnd
                        or win32gui.WindowFromPoint(point) != hwnd
                        or not (0 <= x < cw and 0 <= y < ch)):
                    raise RuntimeError("Refusing dual-pane input: colored pixel is outside unoccluded owned client")
            foreground_guard(process, workspace, hwnd)
            if physical_rect(hwnd) != rect:
                raise RuntimeError("Refusing dual-pane input: window geometry changed")
            return points
        time.sleep(0.15)
    details = band_diagnostics(last, indices) if last is not None else "no owned frame"
    if last is not None:
        details += "; " + owned_capture_diagnostic(process, workspace, hwnd, indices, last, rect, diagnostic_path)
    raise RuntimeError(f"Actual Native fixture color bands not found: {details}")


def exercise_dual_input(checked_cli, wait_dual, executable, profile, process,
                        diagnostic_path, handles, workspace, run_marker, *, painted_focus_only=False):
    if (os.name != "nt" or not workspace.parent.name.startswith("alera_gpui_stream_isolated_")
            or len(handles) != 2 or handles[0] == handles[1]
            or re.fullmatch(r"[a-f0-9]{14}", run_marker) is None):
        raise RuntimeError("Dual input requires the owned two-PTY Windows fixture")
    import mss

    def state(handle, cursor=None):
        args = ["terminal", "--no-start", "read", "--handle", handle]
        if cursor is not None:
            args += ["--cursor", str(cursor), "--max-bytes", "65536"]
        result = checked_cli(executable, profile, *args, timeout=8)
        if result.get("running") is not True or type(result.get("nextCursor")) is not int:
            raise RuntimeError("Original isolated PTY stopped")
        return result

    def wait_delta(handle, after, predicate, color_index=None):
        deadline = time.monotonic() + 18
        while time.monotonic() < deadline:
            if process.poll() is not None:
                raise RuntimeError("Owned Native exited during dual-pane input")
            result = state(handle, after)
            end = result["nextCursor"]
            base = result.get("baseCursor")
            if (result.get("truncated") is not False or result.get("cursor") != after
                    or type(base) is not int or not 0 <= base <= after <= end < after+65536):
                raise RuntimeError("Dual input output lost cursor continuity")
            try:
                raw = base64.b64decode(result.get("dataBase64"), validate=True)
            except (ValueError, TypeError) as error:
                raise RuntimeError("Dual input output has invalid Base64") from error
            if len(raw) != end - after:
                raise RuntimeError("Dual input output has inconsistent byte count")
            if predicate(raw.decode("utf-8", errors="replace")):
                if color_index is not None:
                    exact, marker_count = fixture_color_evidence(raw, color_index)
                    print(f"ISOLATED_DUAL_HOST_COLOR band={color_index} exact_sgr={exact} marker_count={marker_count} bytes={len(raw)}", flush=True)
                    if not exact or not marker_count:
                        raise RuntimeError("Expected colored fixture output was not present in the authoritative PTY bytes")
                return end
            time.sleep(0.15)
        raise RuntimeError("Expected fresh dual-pane input acknowledgement did not arrive")

    def stable_cursor(handle):
        deadline = time.monotonic() + 5
        previous = state(handle)["nextCursor"]
        while time.monotonic() < deadline:
            time.sleep(0.2)
            current = state(handle)["nextCursor"]
            if current == previous:
                return current
            previous = current
        raise RuntimeError("PTY output did not settle before focused input")

    for pane, indices in enumerate(((0, 2), (1,))):
        script = workspace / f"ghostty-dual-input-{pane}.ps1"
        with script.open("x", encoding="utf-8-sig") as output:
            output.write(fixture_script(indices))
        before = state(handles[pane])["nextCursor"]
        checked_cli(executable, profile, "terminal", "--no-start", "write",
                    "--handle", handles[pane], "--text",
                    'powershell.exe -NoLogo -NoProfile -File "' + str(script) + '"',
                    "--enter", timeout=12)
        wait_delta(handles[pane], before, lambda output: f"DREADY{indices[0]}" in output,
                   color_index=indices[0])

    # Require both projections to cover the fixture's current Host cursor.
    ready_cursors = [stable_cursor(handle) for handle in handles]
    baseline = wait_dual(process, diagnostic_path, min_cursors=ready_cursors)
    print(f"ISOLATED_DUAL_INPUT_READY cursors={ready_cursors} frames={[row[3] for row in baseline]}", flush=True)
    hwnd = foreground_guard(process, workspace)
    with mss.MSS() as camera:
        foreground_guard(process, workspace, hwnd)
        def locate(indices):
            if painted_focus_only:
                return owned_painted_points(process, workspace, hwnd, indices, diagnostic_path)
            return owned_pixel_points(camera, process, workspace, hwnd, indices, diagnostic_path)
        points = locate((0, 1))
        if painted_focus_only:
            print("ISOLATED_DUAL_PAINTED_FOCUS measured_cells=2 pixel_verified=0", flush=True)
        else:
            print("ISOLATED_DUAL_PIXEL_BANDS measured=2 independent=1", flush=True)
        for index, pane in ((0, 0), (1, 1), (2, 0)):
            # Re-read actual pixels immediately before each focus event,
            # not the previous cursor location or a guessed pane center.
            handle, other = handles[pane], handles[1-pane]
            other_before = stable_cursor(other)
            before = stable_cursor(handle)
            points = locate((index,))
            focus_by_window_message(process, workspace, hwnd, points[index])
            time.sleep(0.25)
            payload = "k" + str(index) + run_marker[:7]
            type_unicode(process, workspace, hwnd, payload)
            end = wait_delta(handle, before, lambda output: verify_ack(output, index, payload))
            if stable_cursor(other) != other_before:
                raise RuntimeError("Focused keyboard input changed the other original PTY cursor")
            cursors = [state(handle)["nextCursor"] for handle in handles]
            if cursors[pane] < end:
                raise RuntimeError("Focused PTY output cursor rewound")
            baseline = wait_dual(process, diagnostic_path, min_cursors=cursors,
                                 after_frames=tuple(row[3] if i == pane else 0
                                                    for i, row in enumerate(baseline)))
            print(f"ISOLATED_DUAL_FOCUS_ROUND round={index} pane={pane} exact_utf8_bytes={len(payload.encode())} other_cursor_unchanged=1", flush=True)
    return [
        ("both distinct Native panes supplied verified paint-cell geometry (not desktop pixels)"
         if painted_focus_only else "both distinct Native panes showed actual independently colored pixels in one captured frame"),
        "targeted painted-cell focus primary/secondary/primary and Win32 Unicode/Return input roundtripped exactly, with other PTY cursor unchanged",
    ]
