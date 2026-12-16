"""Exercise the real Classic C ABI DLL and packaged helper on hidden test HWNDs."""
import ctypes as c
from ctypes import wintypes as w
from pathlib import Path
import os
import time

target = Path(__file__).resolve().parents[1] / "target"
root = (target / "native-preview-smoke").resolve()
binary = Path(os.environ.get("ALERA_NATIVE_PREVIEW_BINARY_DIR", str(target / "debug"))).resolve()
dll = c.CDLL(str(binary / "alera_native_preview.dll"))
exe = binary / "alera-native-preview-worker.exe"
u = c.WinDLL("user32", use_last_error=True)

def bind(lib, name, result, *args):
    fn = getattr(lib, name)
    fn.restype = result
    fn.argtypes = args
    return fn

HWND, DWORD, BOOL = w.HWND, w.DWORD, w.BOOL
create = bind(u, "CreateWindowExW", HWND, DWORD, w.LPCWSTR, w.LPCWSTR,
              DWORD, c.c_int, c.c_int, c.c_int, c.c_int, HWND,
              w.HMENU, w.HINSTANCE, w.LPVOID)
destroy = bind(u, "DestroyWindow", BOOL, HWND)
child = bind(u, "GetWindow", HWND, HWND, c.c_uint)
style = bind(u, "GetWindowLongW", c.c_long, HWND, c.c_int)
peek = bind(u, "PeekMessageW", BOOL, c.POINTER(w.MSG), HWND, c.c_uint, c.c_uint, c.c_uint)
translate = bind(u, "TranslateMessage", BOOL, c.POINTER(w.MSG))
dispatch = bind(u, "DispatchMessageW", c.c_ssize_t, c.POINTER(w.MSG))
pid = bind(u, "GetWindowThreadProcessId", DWORD, HWND, c.POINTER(DWORD))
client = bind(u, "GetClientRect", BOOL, HWND, c.POINTER(w.RECT))
version = bind(dll, "alera_preview_abi_version", c.c_uint32)
open_preview = bind(dll, "alera_preview_open", c.c_uint64, c.c_size_t,
                    w.LPCWSTR, c.c_size_t, w.LPCWSTR, c.c_size_t,
                    w.LPCWSTR, c.c_size_t, *([c.c_int32] * 4))
update = bind(dll, "alera_preview_update", c.c_int32, c.c_uint64, *([c.c_int32] * 5))
reason = bind(dll, "alera_preview_failure_reason", c.c_int32, c.c_uint64)
close = bind(dll, "alera_preview_close", None, c.c_uint64)
sweep = bind(dll, "alera_preview_sweep", None)
close_all = bind(dll, "alera_preview_close_all", None)
assert version() == 1

dpi = bind(u, "SetProcessDpiAwarenessContext", BOOL, c.c_void_p)
dpi(c.c_void_p(-4 & ((1 << (c.sizeof(c.c_void_p)*8))-1)))
parent = create(0, "STATIC", "Classic preview bridge fixture",
                0x80000000 | 0x02000000, 0, 0, 640, 480,
                None, None, None, None)
assert parent
bounds = (20, 20, 500, 340)
resized = (20, 20, 340, 260)
GW_CHILD, GWL_STYLE, WS_VISIBLE = 5, -16, 0x10000000

def pump():
    msg = w.MSG()
    while peek(c.byref(msg), None, 0, 0, 1):
        translate(c.byref(msg))
        dispatch(c.byref(msg))
    sweep()

def wait(predicate, timeout=25):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        pump()
        if predicate():
            return
        time.sleep(0.015)
    raise AssertionError("deadline exceeded")

def units(text):
    return len(text.encode("utf-16-le")) // 2

def start(name):
    args = [str(exe), str(root), name]
    return open_preview(parent, args[0], units(args[0]), args[1],
                        units(args[1]), args[2], units(args[2]), *bounds)

def finish(token):
    close(token)
    wait(lambda: not child(parent, GW_CHILD), 5)

try:
    documents = ["sample.docx", "sample.xlsx"]
    if (root / "large.docx").is_file():
        documents.append("large.docx")
    for name in documents:
        token = start(name)
        assert token
        def ready():
            state = update(token, *bounds, 1)
            assert state >= 0, name
            return state == 1
        began = time.monotonic()
        wait(ready, 125 if name == "large.docx" else 50)
        print(f"{name}: {(root / name).stat().st_size} bytes, ready in {time.monotonic() - began:.2f}s", flush=True)
        anchor = child(parent, GW_CHILD)
        host = child(anchor, GW_CHILD)
        assert anchor and host and child(host, GW_CHILD)
        owner, preview = DWORD(), DWORD()
        pid(parent, c.byref(owner))
        pid(host, c.byref(preview))
        assert owner.value != preview.value
        assert style(anchor, GWL_STYLE) & WS_VISIBLE
        # Search panel changes viewport height while receiving results.
        for top in (52, 88, 116, 20):
            search_bounds = (20, top, 500, 340)
            def search_resize_ready():
                state = update(token, *search_bounds, 1)
                assert state >= 0
                assert child(parent, GW_CHILD) == anchor
                assert child(anchor, GW_CHILD) == host
                assert style(anchor, GWL_STYLE) & WS_VISIBLE, "visible preview blinked during search resize"
                return state == 1
            wait(search_resize_ready, 6)
        print(f"{name}: SEARCH_RESIZE_VISIBLE_PASS same native windows throughout four height changes", flush=True)
        assert update(token, *bounds, 0) == 2
        assert not style(anchor, GWL_STYLE) & WS_VISIBLE
        def resume_after_resize():
            state = update(token, *resized, 1)
            assert state in (0, 1)
            assert bool(style(anchor, GWL_STYLE) & WS_VISIBLE) == (state == 1)
            return state == 1
        wait(resume_after_resize, 6)
        rect = w.RECT()
        assert client(host, c.byref(rect))
        assert (rect.right, rect.bottom) == (320, 240)
        finish(token)
        print(f"{name}: DLL ABI, separate PID, hide/resume, resize, cleanup PASS", flush=True)
    for name, expected in [("sample.alera-no-preview-20261206", -5),
                           ("internet.docx", -4), (".hg/protected.docx", -4),
                           ("missing.docx", -3)]:
        token = start(name)
        assert token
        wait(lambda: update(token, *bounds, 1) == -1)
        assert reason(token) == expected, (name, reason(token), expected)
        finish(token)
        print(f"{name}: original fallback, reason={expected} PASS", flush=True)
    token = start("sample.docx")
    assert token
    wait(lambda: update(token, *bounds, 1) == 1)
    # Stop sending heartbeats: the native lease must retire the preview
    # without Flutter/Dart requesting close.
    wait(lambda: not child(parent, GW_CHILD), 6)
    assert update(token, *bounds, 1) == -1
    print("expired Dart lease: hidden and reclaimed PASS", flush=True)
    print("PASS: actual Classic DLL and packaged worker smoke", flush=True)
finally:
    close_all()
    try:
        wait(lambda: not child(parent, GW_CHILD), 5)
    finally:
        destroy(parent)
