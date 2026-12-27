#include "win32_floating_window.h"

#include <commctrl.h>
#include <dwmapi.h>
#include <shellapi.h>

#include <memory>
#include <utility>

namespace {

constexpr UINT_PTR kDropSubclassId = 0xA1E7;
// Below 0xC000, the range of an application.
constexpr int kShortcutId = 0x4D41;

// The one whose keyboard hook is set. All of it is on the window's thread.
Win32SystemShortcut* g_hooked = nullptr;

HWND RootOf(HWND view) {
  return view != nullptr ? ::GetAncestor(view, GA_ROOT) : nullptr;
}

bool IsUsedByPerson(HWND window) {
  if (!::IsWindowVisible(window) || ::IsIconic(window)) return false;
  const LONG_PTR style = ::GetWindowLongPtr(window, GWL_EXSTYLE);
  if (style & (WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)) {
    return false;
  }
  // Windows of another virtual desktop count as visible.
  DWORD cloaked = 0;
  return FAILED(::DwmGetWindowAttribute(window, DWMWA_CLOAKED, &cloaked,
                                        sizeof(cloaked))) ||
         cloaked == 0;
}

LRESULT CALLBACK DropProc(HWND window, UINT message, WPARAM wparam,
                          LPARAM lparam, UINT_PTR id, DWORD_PTR data) {
  auto* dropped = reinterpret_cast<FilesDropped*>(data);
  if (message == WM_NCDESTROY) {
    ::RemoveWindowSubclass(window, DropProc, id);
    delete dropped;
  } else if (message == WM_DROPFILES) {
    const HDROP drop = reinterpret_cast<HDROP>(wparam);
    POINT point{};
    ::DragQueryPoint(drop, &point);
    std::vector<std::wstring> paths;
    const UINT count = ::DragQueryFileW(drop, 0xFFFFFFFF, nullptr, 0);
    for (UINT index = 0; index < count; ++index) {
      std::wstring path(::DragQueryFileW(drop, index, nullptr, 0), L'\0');
      ::DragQueryFileW(drop, index, path.data(),
                       static_cast<UINT>(path.size() + 1));
      if (!path.empty()) paths.push_back(std::move(path));
    }
    ::DragFinish(drop);
    if (!paths.empty()) (*dropped)(paths, point);
    return 0;
  }
  return ::DefSubclassProc(window, message, wparam, lparam);
}

}  // namespace

bool KeepWindowOnTop(HWND view, bool value) {
  const HWND window = RootOf(view);
  // Without SWP_NOOWNERZORDER, Windows 11 answers with success and leaves a
  // window that was never on top where it is.
  return window != nullptr &&
         ::SetWindowPos(window, value ? HWND_TOPMOST : HWND_NOTOPMOST, 0, 0, 0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE |
                            SWP_NOOWNERZORDER);
}

void ReturnKeyboardFrom(HWND view) {
  // Windows keeps the last used windows on top of the others.
  HWND window = RootOf(view);
  while (window != nullptr &&
         (window = ::GetWindow(window, GW_HWNDNEXT)) != nullptr) {
    if (IsUsedByPerson(window)) {
      ::SetForegroundWindow(window);
      return;
    }
  }
}

bool AcceptFilesOnView(HWND view, FilesDropped dropped) {
  if (view == nullptr) return false;
  auto owned = std::make_unique<FilesDropped>(std::move(dropped));
  if (!::SetWindowSubclass(view, DropProc, kDropSubclassId,
                           reinterpret_cast<DWORD_PTR>(owned.get()))) {
    return false;
  }
  owned.release();
  ::DragAcceptFiles(view, TRUE);
  return true;
}

bool IsOwnWindowInFront() {
  DWORD process = 0;
  ::GetWindowThreadProcessId(::GetForegroundWindow(), &process);
  return process == ::GetCurrentProcessId();
}

void ShortcutPress::Expect(UINT modifiers, UINT key) {
  modifiers_ = modifiers & (MOD_ALT | MOD_CONTROL | MOD_SHIFT | MOD_WIN);
  key_ = key;
  down_ = false;
}

ShortcutPress::Key ShortcutPress::Read(UINT key, bool down, UINT modifiers) {
  if (key != key_) return Key::kOther;
  if (!down) {
    return std::exchange(down_, false) ? Key::kSwallowed : Key::kOther;
  }
  // Holding the keys down does not repeat it.
  if (down_) return Key::kSwallowed;
  if (modifiers != modifiers_) return Key::kOther;
  down_ = true;
  return Key::kPressed;
}

Win32SystemShortcut::Win32SystemShortcut(Register register_hot_key,
                                         Unregister unregister_hot_key,
                                         Hook hook, Unhook unhook)
    : register_(register_hot_key),
      unregister_(unregister_hot_key),
      set_hook_(hook),
      unhook_(unhook) {}

Win32SystemShortcut::~Win32SystemShortcut() { Release(); }

bool Win32SystemShortcut::Hold(HWND window, UINT modifiers, UINT key) {
  Release();
  if (!register_(window, kShortcutId, modifiers | MOD_NOREPEAT, key)) {
    press_.Expect(modifiers, key);
    refused_window_ = window;
    return false;
  }
  window_ = window;
  return true;
}

void Win32SystemShortcut::Release() {
  StopHook();
  refused_window_ = nullptr;
  if (window_ == nullptr) return;
  unregister_(window_, kShortcutId);
  window_ = nullptr;
}

void Win32SystemShortcut::SetInFront(bool in_front) {
  if (!in_front) return StopHook();
  if (refused_window_ == nullptr || hook_ != nullptr) return;
  hook_ = set_hook_(WH_KEYBOARD_LL, HookProc, ::GetModuleHandleW(nullptr), 0);
  if (hook_ != nullptr) g_hooked = this;
}

void Win32SystemShortcut::StopHook() {
  if (hook_ == nullptr) return;
  unhook_(hook_);
  hook_ = nullptr;
  g_hooked = nullptr;
}

LRESULT CALLBACK Win32SystemShortcut::HookProc(int code, WPARAM wparam,
                                               LPARAM lparam) {
  if (code == HC_ACTION && g_hooked != nullptr) {
    const auto down = [](int key) {
      return (::GetAsyncKeyState(key) & 0x8000) != 0;
    };
    const UINT modifiers =
        (down(VK_MENU) ? MOD_ALT : 0) | (down(VK_CONTROL) ? MOD_CONTROL : 0) |
        (down(VK_SHIFT) ? MOD_SHIFT : 0) |
        (down(VK_LWIN) || down(VK_RWIN) ? MOD_WIN : 0);
    const auto* event = reinterpret_cast<const KBDLLHOOKSTRUCT*>(lparam);
    const auto key = g_hooked->press_.Read(
        event->vkCode, wparam == WM_KEYDOWN || wparam == WM_SYSKEYDOWN,
        modifiers);
    if (key == ShortcutPress::Key::kPressed) {
      // Handled like a press that Windows reports, after this hook returned.
      ::PostMessageW(g_hooked->refused_window_, WM_HOTKEY, kShortcutId, 0);
    }
    // Not passed on, so the program that has the shortcut does not act too.
    if (key != ShortcutPress::Key::kOther) return 1;
  }
  return ::CallNextHookEx(nullptr, code, wparam, lparam);
}

bool Win32SystemShortcut::IsPress(UINT message, WPARAM wparam) const {
  return message == WM_HOTKEY &&
         (window_ != nullptr || refused_window_ != nullptr) &&
         wparam == kShortcutId;
}
