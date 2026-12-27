#ifndef RUNNER_WIN32_FLOATING_WINDOW_H_
#define RUNNER_WIN32_FLOATING_WINDOW_H_

#include <windows.h>

#include <cstdint>
#include <functional>
#include <string>
#include <vector>

// What the floating window of the management agent needs from Windows and no
// plugin offers. |view| is always the HWND of a Flutter view.

// Holds the window above those of other programs. Never activates it.
bool KeepWindowOnTop(HWND view, bool value);

// Activates the window that was used before the one of |view|.
void ReturnKeyboardFrom(HWND view);

// Reports files dropped on |view|, with the point in its device pixels.
using FilesDropped =
    std::function<void(const std::vector<std::wstring>& paths, POINT point)>;
bool AcceptFilesOnView(HWND view, FilesDropped dropped);

// Whether a window of this program has the keyboard.
bool IsOwnWindowInFront();

// Tells one press of a shortcut from the keys around it.
class ShortcutPress {
 public:
  enum class Key { kOther, kPressed, kSwallowed };

  void Expect(UINT modifiers, UINT key);
  // |modifiers| are the ones that are down now, as MOD_ values.
  Key Read(UINT key, bool down, UINT modifiers);

 private:
  UINT modifiers_ = 0;
  UINT key_ = 0;
  bool down_ = false;
};

// The shortcut that works in any program. At most one is held.
//
// While another program has it, Windows gives the keys to that program even
// when Alera is in front. A keyboard hook then takes them back, but only for as
// long as a window of Alera has the keyboard.
class Win32SystemShortcut {
 public:
  using Register = BOOL(WINAPI*)(HWND, int, UINT, UINT);
  using Unregister = BOOL(WINAPI*)(HWND, int);
  using Hook = HHOOK(WINAPI*)(int, HOOKPROC, HINSTANCE, DWORD);
  using Unhook = BOOL(WINAPI*)(HHOOK);

  explicit Win32SystemShortcut(Register register_hot_key = ::RegisterHotKey,
                               Unregister unregister_hot_key =
                                   ::UnregisterHotKey,
                               Hook hook = ::SetWindowsHookExW,
                               Unhook unhook = ::UnhookWindowsHookEx);
  ~Win32SystemShortcut();
  Win32SystemShortcut(const Win32SystemShortcut&) = delete;
  Win32SystemShortcut& operator=(const Win32SystemShortcut&) = delete;

  // |window| receives WM_HOTKEY. False when another program has the shortcut.
  bool Hold(HWND window, UINT modifiers, UINT key);
  void Release();
  // Told whenever Alera comes to the front or leaves it.
  void SetInFront(bool in_front);
  bool IsPress(UINT message, WPARAM wparam) const;

 private:
  Register register_;
  static LRESULT CALLBACK HookProc(int code, WPARAM wparam, LPARAM lparam);
  void StopHook();

  Unregister unregister_;
  Hook set_hook_;
  Unhook unhook_;
  HWND window_ = nullptr;
  // Set while another program has the shortcut.
  HWND refused_window_ = nullptr;
  HHOOK hook_ = nullptr;
  ShortcutPress press_;
};

#endif  // RUNNER_WIN32_FLOATING_WINDOW_H_
