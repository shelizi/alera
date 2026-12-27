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

// The shortcut that works in any program. At most one is held.
class Win32SystemShortcut {
 public:
  using Register = BOOL(WINAPI*)(HWND, int, UINT, UINT);
  using Unregister = BOOL(WINAPI*)(HWND, int);

  explicit Win32SystemShortcut(Register register_hot_key = ::RegisterHotKey,
                               Unregister unregister_hot_key =
                                   ::UnregisterHotKey);
  ~Win32SystemShortcut();
  Win32SystemShortcut(const Win32SystemShortcut&) = delete;
  Win32SystemShortcut& operator=(const Win32SystemShortcut&) = delete;

  // |window| receives WM_HOTKEY. False when another program has the shortcut.
  bool Hold(HWND window, UINT modifiers, UINT key);
  void Release();
  bool IsPress(UINT message, WPARAM wparam) const;

 private:
  Register register_;
  Unregister unregister_;
  HWND window_ = nullptr;
};

#endif  // RUNNER_WIN32_FLOATING_WINDOW_H_
