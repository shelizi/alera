#include "win32_floating_window.h"

#include <shlobj.h>

#include <cstring>
#include <iostream>

namespace {

bool g_refuses = false;
UINT g_modifiers = 0;
UINT g_key = 0;
int g_held = 0;

BOOL WINAPI FakeRegister(HWND, int, UINT modifiers, UINT key) {
  if (g_refuses) return FALSE;
  g_modifiers = modifiers;
  g_key = key;
  ++g_held;
  return TRUE;
}

BOOL WINAPI FakeUnregister(HWND, int) {
  --g_held;
  return TRUE;
}

int g_hooks = 0;

HHOOK WINAPI FakeHook(int, HOOKPROC, HINSTANCE, DWORD) {
  ++g_hooks;
  return reinterpret_cast<HHOOK>(static_cast<INT_PTR>(1));
}

BOOL WINAPI FakeUnhook(HHOOK) {
  --g_hooks;
  return TRUE;
}

bool g_passed = true;
void Expect(bool condition, const char* description) {
  std::cout << (condition ? "PASS: " : "FAIL: ") << description << '\n';
  g_passed = g_passed && condition;
}

HDROP DropOf(const std::wstring& names, POINT point) {
  const size_t bytes = sizeof(DROPFILES) + names.size() * sizeof(wchar_t);
  const HGLOBAL memory = ::GlobalAlloc(GHND, bytes);
  auto* files = static_cast<DROPFILES*>(::GlobalLock(memory));
  files->pFiles = sizeof(DROPFILES);
  files->pt = point;
  files->fWide = TRUE;
  std::memcpy(files + 1, names.data(), names.size() * sizeof(wchar_t));
  ::GlobalUnlock(memory);
  return static_cast<HDROP>(memory);
}

void TestShortcut(HWND window) {
  {
    Win32SystemShortcut shortcut(FakeRegister, FakeUnregister, FakeHook,
                                 FakeUnhook);
    Expect(!shortcut.IsPress(WM_HOTKEY, 0x4D41), "nothing held, no press");
    Expect(shortcut.Hold(window, MOD_CONTROL | MOD_ALT, 'M'), "is held");
    Expect(g_key == 'M' &&
               g_modifiers == (MOD_CONTROL | MOD_ALT | MOD_NOREPEAT),
           "holding the keys down does not repeat it");
    Expect(shortcut.IsPress(WM_HOTKEY, 0x4D41), "reports the press");
    Expect(!shortcut.IsPress(WM_HOTKEY, 1), "ignores other shortcuts");
    Expect(shortcut.Hold(window, MOD_CONTROL, 'K') && g_held == 1,
           "a new one replaces the old one");
    g_refuses = true;
    Expect(!shortcut.Hold(window, MOD_ALT, 'M') && g_held == 0,
           "a refused one is not held");
    Expect(g_hooks == 0, "leaves the keyboard alone in other programs");
    shortcut.SetInFront(true);
    shortcut.SetInFront(true);
    Expect(g_hooks == 1, "takes a refused one back while Alera is in front");
    Expect(shortcut.IsPress(WM_HOTKEY, 0x4D41), "reports that press too");
    shortcut.SetInFront(false);
    Expect(g_hooks == 0, "until another program is in front");
    shortcut.SetInFront(true);
    g_refuses = false;
    shortcut.Hold(window, MOD_ALT, 'M');
    shortcut.SetInFront(true);
    Expect(g_hooks == 0, "a held one needs no hook");
    g_refuses = true;
    shortcut.Hold(window, MOD_ALT, 'M');
    shortcut.SetInFront(true);
    shortcut.Release();
    shortcut.SetInFront(true);
    Expect(g_hooks == 0, "a cleared one needs no hook");
    g_refuses = false;
    shortcut.Hold(window, MOD_ALT, 'M');
  }
  Expect(g_held == 0, "is given back at the end");
}

void TestPress() {
  using Key = ShortcutPress::Key;
  constexpr UINT kKeys = MOD_CONTROL | MOD_ALT;
  ShortcutPress press;
  press.Expect(kKeys | MOD_NOREPEAT, 'M');
  Expect(press.Read('M', true, 0) == Key::kOther, "M is only a letter");
  Expect(press.Read('M', true, kKeys | MOD_SHIFT) == Key::kOther,
         "more modifiers are another shortcut");
  Expect(press.Read('N', true, kKeys) == Key::kOther, "so is another key");
  Expect(press.Read('M', false, kKeys) == Key::kOther,
         "a release alone is passed on");
  Expect(press.Read('M', true, kKeys) == Key::kPressed, "is a press");
  Expect(press.Read('M', true, kKeys) == Key::kSwallowed &&
             press.Read('M', true, 0) == Key::kSwallowed,
         "once, however long it is held down");
  Expect(press.Read('M', false, 0) == Key::kSwallowed, "with its release");
  Expect(press.Read('M', true, kKeys) == Key::kPressed, "and again");
}

void TestOnTop(HWND window, HWND view) {
  const HWND active = ::GetForegroundWindow();
  const auto on_top = [window] {
    return (::GetWindowLongPtr(window, GWL_EXSTYLE) & WS_EX_TOPMOST) != 0;
  };
  Expect(KeepWindowOnTop(view, true) && on_top(), "stays on top");
  Expect(KeepWindowOnTop(view, false) && !on_top(), "no longer on top");
  Expect(::GetForegroundWindow() != window || active == window,
         "does not take the keyboard");
  Expect(!KeepWindowOnTop(nullptr, true), "a missing window is refused");
}

void TestFiles(HWND view) {
  std::vector<std::wstring> dropped;
  POINT at{};
  Expect(AcceptFilesOnView(view,
                           [&](const std::vector<std::wstring>& paths,
                               POINT point) {
                             dropped = paths;
                             at = point;
                           }),
         "accepts files");
  const std::wstring names(L"C:\\a b\\\u5716.png\0C:\\c.txt\0\0", 23);
  ::SendMessageW(view, WM_DROPFILES,
                 reinterpret_cast<WPARAM>(DropOf(names, POINT{30, 40})), 0);
  Expect(dropped.size() == 2 && dropped[0] == L"C:\\a b\\\u5716.png" &&
             dropped[1] == L"C:\\c.txt",
         "reports every path");
  Expect(at.x == 30 && at.y == 40, "reports the place");
}

}  // namespace

int main() {
  const HWND window =
      ::CreateWindowExW(0, L"STATIC", L"", WS_OVERLAPPEDWINDOW, 0, 0, 200, 200,
                        nullptr, nullptr, nullptr, nullptr);
  const HWND view = ::CreateWindowExW(0, L"STATIC", L"", WS_CHILD, 0, 0, 200,
                                      200, window, nullptr, nullptr, nullptr);
  TestShortcut(window);
  TestPress();
  TestOnTop(window, view);
  TestFiles(view);
  ::DestroyWindow(window);
  return g_passed ? 0 : 1;
}
