"""Disposable Windows EDIT / custom HWND comparison for GPUI Zhuyin.

Only the currently active ASUS Bopomofo/native mode is accepted. Never switch
a TIP or keyboard layout, read unrelated windows, force foreground, or log text.
A negative synthetic-key result does not establish that human typing is broken.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
import os
from pathlib import Path
import time
import uuid

from native_ghostty_input_probe import input_packet, ZHUYIN_SCAN_CODES


class GUID(C.Structure):
    _fields_ = [("data1", W.DWORD), ("data2", W.WORD),
                ("data3", W.WORD), ("data4", C.c_ubyte * 8)]

    @classmethod
    def parse(cls, value):
        return cls.from_buffer_copy(uuid.UUID(value).bytes_le)


class Profile(C.Structure):
    _fields_ = [
        ("type", W.DWORD), ("langid", W.WORD), ("clsid", GUID),
        ("profile", GUID), ("category", GUID), ("substitute", W.HANDLE),
        ("caps", W.DWORD), ("hkl", W.HANDLE), ("flags", W.DWORD),
    ]


def provider(profile):
    if profile.type == 2:
        return "keyboard-layout"
    if profile.type != 1 or profile.langid != 0x0404:
        return "other"
    if (bytes(profile.clsid) ==
            uuid.UUID("d9012138-88bf-46f4-b599-e69d8ba2fed6").bytes_le
            and bytes(profile.profile) ==
            uuid.UUID("2939307a-285f-47f9-b909-8089df8a7fdd").bytes_le):
        return "asus-bopomofo"
    return "other-taiwan-tip"


def validate_profile_abi():
    # The SDK layout uses GUID's DWORD alignment, not a packed byte array.
    if (C.sizeof(GUID) != 16 or Profile.clsid.offset != 8
            or Profile.profile.offset != 24
            or Profile.category.offset != 40
            or C.sizeof(Profile) != (88 if C.sizeof(C.c_void_p) == 8 else 72)):
        raise RuntimeError("Unexpected Windows TSF profile ABI")


def active_profile(ole):
    # Windows SDK msctf.h ITfInputProcessorProfileMgr vtable:
    # IUnknown slots 0..2; GetActiveProfile slot 10. No mutation methods used.
    validate_profile_abi()
    clsid = GUID.parse("33c53a50-f456-4884-b049-85fd643ecfed")
    iid = GUID.parse("71c6e74c-0f28-11d8-a82a-00065b84435c")
    category = GUID.parse("34745c63-b2f0-4784-8b67-5e12c8701a31")
    manager = C.c_void_p()
    create = ole.CoCreateInstance
    create.argtypes = [C.POINTER(GUID), C.c_void_p, W.DWORD,
                       C.POINTER(GUID), C.POINTER(C.c_void_p)]
    create.restype = C.c_long
    hr = create(C.byref(clsid), None, 1, C.byref(iid), C.byref(manager))
    if hr < 0 or not manager.value:
        raise RuntimeError("TSF profile manager unavailable")
    vtable = C.cast(manager, C.POINTER(C.POINTER(C.c_void_p))).contents
    release = C.WINFUNCTYPE(W.ULONG, C.c_void_p)(vtable[2])
    try:
        get_active = C.WINFUNCTYPE(C.c_long, C.c_void_p,
                                  C.POINTER(GUID), C.POINTER(Profile))(vtable[10])
        profile = Profile()
        hr = get_active(manager, C.byref(category), C.byref(profile))
        if hr < 0:
            raise RuntimeError("TSF active profile unavailable")
        return profile
    finally:
        release(manager)


def bind_imm(imm):
    imm.ImmGetContext.argtypes = [W.HWND]
    imm.ImmGetContext.restype = W.HANDLE
    imm.ImmReleaseContext.argtypes = [W.HWND, W.HANDLE]
    imm.ImmReleaseContext.restype = W.BOOL
    imm.ImmGetOpenStatus.argtypes = [W.HANDLE]
    imm.ImmGetOpenStatus.restype = W.BOOL
    imm.ImmGetConversionStatus.argtypes = [
        W.HANDLE, C.POINTER(W.DWORD), C.POINTER(W.DWORD)]
    imm.ImmGetConversionStatus.restype = W.BOOL
    imm.ImmGetCompositionStringW.argtypes = [
        W.HANDLE, W.DWORD, C.c_void_p, W.DWORD]
    imm.ImmGetCompositionStringW.restype = C.c_long


def native_mode(imm, hwnd):
    context = imm.ImmGetContext(hwnd)
    if not context:
        return False
    try:
        conv, sentence = W.DWORD(), W.DWORD()
        return bool(imm.ImmGetOpenStatus(context)
                    and imm.ImmGetConversionStatus(context, C.byref(conv),
                                                   C.byref(sentence))
                    and conv.value & 1 and not conv.value & 0x100)
    finally:
        imm.ImmReleaseContext(hwnd, context)


def text_shape(value):
    if not value:
        return "empty"
    if value.isascii():
        return "ascii"
    if all("\u3100" <= ch <= "\u312f" or "\u31a0" <= ch <= "\u31bf"
           or ch in "\u02c7\u02ca\u02cb\u02d9" for ch in value):
        return "bopomofo"
    if all("\u3400" <= ch <= "\u9fff" or "\U00020000" <= ch <= "\U000323af"
           for ch in value):
        return "han"
    return "other"


def owned_focus_state(hwnd, edit, gui, processes, api, pid):
    """Inspect only the identity and focus of the two disposable windows."""
    if not hwnd or not edit or not gui.IsWindow(hwnd) or not gui.IsWindow(edit):
        return "window-closed"
    thread, owner = processes.GetWindowThreadProcessId(hwnd)
    edit_thread, edit_owner = processes.GetWindowThreadProcessId(edit)
    if owner != pid or edit_owner != pid:
        return "process-owner-mismatch"
    if thread != api.GetCurrentThreadId() or edit_thread != thread:
        return "thread-owner-mismatch"
    if gui.GetForegroundWindow() != hwnd:
        return "foreground-lost"
    if gui.GetFocus() != edit:
        return "edit-not-focused"
    return "ready"


def gpui_pump_flags():
    """GPUI's paint/input queue masks, followed by a normal queue drain."""
    return (0x00200001, 0x1c070001, 0x00000001)


def pump_gpui_messages(user, expected_hwnd, before_dispatch):
    """Model the pinned GPUI foreground pump without touching any other process."""
    user.PeekMessageW.argtypes = [C.POINTER(W.MSG), W.HWND, W.UINT, W.UINT, W.UINT]
    user.PeekMessageW.restype = W.BOOL
    user.TranslateMessage.argtypes = [C.POINTER(W.MSG)]
    user.TranslateMessage.restype = W.BOOL
    user.DispatchMessageW.argtypes = [C.POINTER(W.MSG)]
    user.DispatchMessageW.restype = C.c_ssize_t
    user.GetKeyboardState.argtypes = [C.POINTER(C.c_ubyte)]
    user.GetKeyboardState.restype = W.BOOL
    user.ToUnicode.argtypes = [W.UINT, W.UINT, C.POINTER(C.c_ubyte),
                               C.POINTER(W.WCHAR), C.c_int, W.UINT]
    user.ToUnicode.restype = C.c_int
    msg = W.MSG()
    # Do not starve quit or posted messages. The fixture has no background work.
    for flags in gpui_pump_flags():
        for _ in range(64):
            if not user.PeekMessageW(C.byref(msg), None, 0, 0, flags):
                break
            if msg.message == 0x0012:
                raise RuntimeError("Native comparison received WM_QUIT")
            before_dispatch()
            if msg.hWnd == expected_hwnd and msg.message in (0x0100, 0x0104):
                # Same no-state-change ToUnicode flag used by the GPUI parser.
                state = (C.c_ubyte * 256)()
                scratch = (W.WCHAR * 8)()
                if user.GetKeyboardState(state):
                    user.ToUnicode(msg.wParam, (msg.lParam >> 16) & 0xffff,
                                   state, scratch, len(scratch), 4)
            user.TranslateMessage(C.byref(msg))
            user.DispatchMessageW(C.byref(msg))
            if flags == gpui_pump_flags()[0]:
                break


def run(custom_window=False, cycle_context=False, gpui_pump=False):
    import psutil
    import win32api
    import win32con as K
    import win32gui as G
    import win32process as P

    # Avoid launching a competing foreground fixture.
    for proc in psutil.process_iter(["pid", "name"]):
        try:
            if proc.pid == os.getpid() or (proc.info["name"] or "").lower() not in (
                    "python.exe", "pythonw.exe", "alera-gpui-desktop.exe",
                    "aleranative.exe"):
                continue
            for arg in proc.cmdline():
                if len(arg) < 512 and "\n" not in arg and (
                        Path(arg).name.lower() == "terminal_stream_isolated_smoke.py"
                        or any(part.startswith("alera_gpui_stream_isolated_")
                               for part in Path(arg).parts)):
                    raise RuntimeError("Another isolated Terminal fixture is active")
        except (psutil.NoSuchProcess, psutil.AccessDenied, OSError, ValueError):
            continue

    ole, imm, user, controls = (
        C.windll.ole32, C.windll.imm32, C.windll.user32, C.windll.comctl32)
    bind_imm(imm)
    ole.OleInitialize.argtypes = [C.c_void_p]
    ole.OleInitialize.restype = C.c_long
    if ole.OleInitialize(None) < 0:
        raise RuntimeError("Private OLE initialization failed")
    hwnd = edit = 0
    registered = False
    subclassed = False
    name = "AleraImeBaseline-" + uuid.uuid4().hex
    instance = win32api.GetModuleHandle(None)
    label = "NATIVE_CUSTOM" if custom_window else "NATIVE_EDIT"
    counters = dict(start=0, preedit=0, result=0, end=0, observer_errors=0,
                    exact_han_result=0, key_process=0, key_other=0,
                    char_ascii=0, char_bopomofo=0, char_han=0, char_other=0)
    callback_type = C.WINFUNCTYPE(
        C.c_ssize_t, W.HWND, W.UINT, W.WPARAM, W.LPARAM,
        C.c_size_t, C.c_size_t)
    controls.DefSubclassProc.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]
    controls.DefSubclassProc.restype = C.c_ssize_t
    controls.SetWindowSubclass.argtypes = [
        W.HWND, callback_type, C.c_size_t, C.c_size_t]
    controls.SetWindowSubclass.restype = W.BOOL
    controls.RemoveWindowSubclass.argtypes = [W.HWND, callback_type, C.c_size_t]
    controls.RemoveWindowSubclass.restype = W.BOOL
    user.GetKeyboardLayout.argtypes = [W.DWORD]
    user.GetKeyboardLayout.restype = W.HANDLE

    @callback_type
    def observe(window, msg, wp, lp, subid, ref):
        try:
            if window == edit:
                if msg == 0x010D:  # WM_IME_STARTCOMPOSITION
                    counters["start"] += 1
                elif msg == 0x010E:  # WM_IME_ENDCOMPOSITION
                    counters["end"] += 1
                elif msg == 0x010F:  # WM_IME_COMPOSITION
                    context = imm.ImmGetContext(window)
                    if context:
                        try:
                            for flag, key in ((0x0008, "preedit"), (0x0800, "result")):
                                size = (imm.ImmGetCompositionStringW(context, flag, None, 0)
                                        if lp & flag else 0)
                                if size > 0:
                                    counters[key] += 1
                                    # Only compare the one expected fixture code unit.
                                    # Never retain or log arbitrary composition text.
                                    if key == "result" and size == 2:
                                        value = C.c_uint16()
                                        if (imm.ImmGetCompositionStringW(
                                                context, flag, C.byref(value), 2) == 2
                                                and value.value == 0x4f60):
                                            counters["exact_han_result"] += 1
                        finally:
                            imm.ImmReleaseContext(window, context)
                elif msg == 0x0102 and 0x20 <= wp <= 0x10ffff:  # WM_CHAR
                    counters["char_" + text_shape(chr(wp))] += 1
                elif msg == 0x0100:  # WM_KEYDOWN
                    counters["key_process" if wp == 0xe5 else "key_other"] += 1
        except Exception:
            counters["observer_errors"] += 1
        return controls.DefSubclassProc(window, msg, wp, lp)

    def guard():
        if counters["observer_errors"]:
            raise RuntimeError("Native EDIT message observation failed")
        state = owned_focus_state(hwnd, edit, G, P, win32api, os.getpid())
        if state != "ready":
            raise RuntimeError("Owned EDIT focus check: " + state)
        if any(win32api.GetAsyncKeyState(k) & 0x8000
               for k in (0x10, 0x11, 0x12, 0x5b, 0x5c)):
            raise RuntimeError("A physical modifier is held")
        return P.GetWindowThreadProcessId(hwnd)[0]

    def pump(seconds):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            if gpui_pump and custom_window and edit == hwnd:
                pump_gpui_messages(user, edit, guard)
            else:
                G.PumpWaitingMessages()
            guard()
            time.sleep(0.015)

    def send(key):
        guard()
        scan = ZHUYIN_SCAN_CODES[key]
        down, up = input_packet(scan=scan, flags=8), input_packet(scan=scan, flags=10)
        packets = (type(down) * 2)(down, type(down)())
        packets[1].type = up.type
        packets[1].value.key.scan = scan
        packets[1].value.key.flags = 10
        user.SendInput.argtypes = [W.UINT, C.c_void_p, C.c_int]
        user.SendInput.restype = W.UINT
        if user.SendInput(2, C.byref(packets), C.sizeof(down)) != 2:
            raise RuntimeError("Owned EDIT SendInput failed")
        pump(0.2)

    try:
        wc = G.WNDCLASS()
        wc.hInstance = instance
        wc.lpszClassName = name
        wc.lpfnWndProc = G.DefWindowProc
        G.RegisterClass(wc)
        registered = True
        hwnd = G.CreateWindowEx(0, name, "Alera isolated native IME comparison",
                                K.WS_OVERLAPPEDWINDOW, K.CW_USEDEFAULT,
                                K.CW_USEDEFAULT, 420, 150, 0, 0, instance, None)
        # Start with the same normal EDIT child in both variants. Once the
        # top-level window owns foreground, the custom comparison can transfer
        # focus locally to its own parent without another activation request.
        edit = G.CreateWindowEx(
            0, "EDIT", "", K.WS_CHILD | K.WS_VISIBLE
            | K.WS_BORDER | K.ES_AUTOHSCROLL,
            12, 12, 360, 30, hwnd, 0, instance, None)
        subclassed = bool(controls.SetWindowSubclass(edit, observe, 1, 0))
        if not subclassed:
            raise RuntimeError("Could not observe owned EDIT")
        G.ShowWindow(hwnd, K.SW_SHOWNORMAL)
        G.UpdateWindow(hwnd)
        G.PumpWaitingMessages()
        # One ordinary activation request to the exact owned window; never
        # attach another input thread, synthesize Alt, or bypass OS policy.
        if G.GetForegroundWindow() != hwnd:
            try:
                G.SetForegroundWindow(hwnd)
            except Exception:
                pass  # OS refusal is handled by the exact check below.
            deadline = time.monotonic() + 1.0
            while G.GetForegroundWindow() != hwnd and time.monotonic() < deadline:
                G.PumpWaitingMessages()
                time.sleep(0.025)
        if G.GetForegroundWindow() != hwnd:
            raise RuntimeError("Windows did not activate native baseline window")
        # Give normal activation/focus messages a bounded opportunity to
        # settle BEFORE sending any input. Never reacquire a lost foreground.
        G.SetFocus(edit)
        deadline = time.monotonic() + 1.0
        stable_since = None
        while time.monotonic() < deadline:
            G.PumpWaitingMessages()
            state = owned_focus_state(hwnd, edit, G, P, win32api, os.getpid())
            if state not in ("ready", "edit-not-focused"):
                raise RuntimeError("Native EDIT startup focus: " + state)
            if state == "ready":
                if stable_since is None:
                    stable_since = time.monotonic()
                if time.monotonic() - stable_since >= 0.3:
                    break
            else:
                stable_since = None
            time.sleep(0.025)
        else:
            raise RuntimeError("Native EDIT did not acquire stable child focus")
        thread = guard()
        if custom_window:
            controls.RemoveWindowSubclass(edit, observe, 1)
            subclassed = False
            edit = hwnd
            subclassed = bool(controls.SetWindowSubclass(edit, observe, 1, 0))
            if not subclassed:
                raise RuntimeError("Could not observe owned custom HWND")
            # Focus only our own parent within the already foreground window.
            G.SetFocus(edit)
            pump(0.4)
            thread = guard()
            print(label + "_LOCAL_FOCUS ready=1", flush=True)
            if gpui_pump:
                print(label + "_GPUI_PUMP enabled=1", flush=True)
        if cycle_context:
            if not custom_window:
                raise RuntimeError("Context cycle is restricted to the custom HWND")
            # Mirror GPUI's local association calls, not system IME settings.
            # This window and the default HIMC belong to the disposable thread.
            associate = imm.ImmAssociateContextEx
            associate.argtypes = [W.HWND, W.HANDLE, W.DWORD]
            associate.restype = W.BOOL
            if not associate(edit, None, 0):
                raise RuntimeError("Owned HIMC disassociation failed")
            pump(0.1)
            guard()
            if not associate(edit, None, 0x0010):  # IACE_DEFAULT
                raise RuntimeError("Owned HIMC association failed")
            pump(0.3)
            print(label + "_CONTEXT_CYCLE complete=1", flush=True)
        layout = user.GetKeyboardLayout(thread)
        profile = active_profile(ole)
        native = native_mode(imm, edit)
        guard()
        selected = provider(profile)
        print(f"{label}_PROFILE provider={selected} langid={profile.langid:04x} "
              f"active={int(bool(profile.flags & 1))} native={int(native)}", flush=True)
        if (not layout or layout & 0xffff != 0x0404
                or selected != "asus-bopomofo" or not profile.flags & 1 or not native):
            raise RuntimeError("Native EDIT does not share active ASUS Zhuyin/native mode; no keys sent")
        send("s")
        send("u")
        pump(1.0)
        profile_after = active_profile(ole)
        guard()
        if (provider(profile_after) != selected or not profile_after.flags & 1
                or not native_mode(imm, edit)):
            raise RuntimeError("Native EDIT profile or mode changed during probe")
        value = None if custom_window else G.GetWindowText(edit)
        print(label + "_FIRST " + " ".join(f"{k}={v}" for k, v in counters.items())
              + (f" text_class={text_shape(value)} text_length={len(value)} "
                 + f"exact_ascii={int(value == 'su')}" if value is not None else ""),
              flush=True)
        if not counters["preedit"]:
            return 2  # negative baseline, not successful candidate acceptance
        send("escape")
        if (counters["result"] or counters["char_ascii"] or counters["char_han"]
                or (not custom_window and G.GetWindowText(edit))):
            raise RuntimeError("Cancelled native EDIT composition inserted text")
        previous_preedit = counters["preedit"]
        previous_result = counters["result"]
        send("s")
        send("u")
        if counters["preedit"] <= previous_preedit:
            raise RuntimeError("No fresh native EDIT preedit")
        send("3")
        send("enter")
        pump(0.5)
        value = None if custom_window else G.GetWindowText(edit)
        exact = (counters["exact_han_result"] == 1 if custom_window
                 else value == "\u4f60")
        print(f"{label}_CANDIDATE exact={int(exact)} "
              f"new_result={counters['result'] - previous_result} "
              + (f"text_class={text_shape(value)} text_length={len(value)}"
                 if value is not None else "result_from_imm=1"), flush=True)
        return 0 if exact and counters["result"] == previous_result + 1 else 1
    finally:
        if subclassed and edit and G.IsWindow(edit):
            controls.RemoveWindowSubclass(edit, observe, 1)
        if hwnd and G.IsWindow(hwnd):
            G.DestroyWindow(hwnd)
        if registered:
            G.UnregisterClass(name, instance)
        ole.OleUninitialize()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--custom-window", action="store_true")
    parser.add_argument("--cycle-context", action="store_true")
    parser.add_argument("--gpui-pump", action="store_true")
    args = parser.parse_args()
    if (args.cycle_context or args.gpui_pump) and not args.custom_window:
        parser.error("--cycle-context and --gpui-pump require --custom-window")
    try:
        raise SystemExit(run(custom_window=args.custom_window,
                             cycle_context=args.cycle_context,
                             gpui_pump=args.gpui_pump))
    except (RuntimeError, OSError) as exc:
        print("NATIVE_EDIT_BLOCKED: " + str(exc), flush=True)
        raise SystemExit(3)
