//! Classic-compatible Windows system tray for the main Native workbench.
//! Runs on the owning GPUI UI thread. The Shell callbacks are delivered by
//! the existing window message loop; no worker, polling, or duplicate window.
use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{cell::Cell, mem::size_of};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{
                DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass, Shell_NotifyIconW,
                NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_SETVERSION,
                NIN_SELECT, NOTIFYICONDATAW, NOTIFYICON_VERSION_4,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, IsIconic, IsWindowVisible,
                LoadIconW, PostMessageW, RegisterWindowMessageW, SetForegroundWindow, ShowWindow,
                TrackPopupMenu, HICON, MF_SEPARATOR, MF_STRING, SW_HIDE, SW_RESTORE, SW_SHOW,
                TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_CLOSE, WM_CONTEXTMENU, WM_LBUTTONUP,
                WM_NCDESTROY, WM_NULL, WM_RBUTTONUP,
            },
        },
    },
};

const ICON_ID: u32 = 1;
const SUBCLASS_ID: usize = 0x414c4552;
const SHOW: i32 = 1;
const QUIT: i32 = 2;
const CONTROL_HIDE: usize = 2;
// NIN_KEYSELECT is NIN_SELECT | NINF_KEY, absent from some SDK bindings.
const KEY_SELECT: u32 = NIN_SELECT + 1;

#[derive(Clone, Copy)]
struct Tray {
    hwnd: HWND,
    icon: HICON,
    callback: u32,
    control: u32,
    taskbar_created: u32,
    desired: bool,
    installed: bool,
    quitting: bool,
}

thread_local! {
    // One main Native window per UI thread. No raw pointer to a GPUI entity
    // crosses the Win32 callback boundary. Detached windows never register.
    static TRAY: Cell<Option<Tray>> = const { Cell::new(None) };
}

fn can_hide(installed: bool, quitting: bool) -> bool {
    installed && !quitting
}

fn current() -> Option<Tray> {
    TRAY.with(Cell::get)
}

pub(super) fn main_window_visible() -> bool {
    current().is_none_or(|state| unsafe { IsWindowVisible(state.hwnd).as_bool() && !IsIconic(state.hwnd).as_bool() })
}

fn set(state: Tray) {
    TRAY.with(|tray| tray.set(Some(state)));
}

fn notification(state: Tray) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: state.hwnd,
        uID: ICON_ID,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
        uCallbackMessage: state.callback,
        hIcon: state.icon,
        ..Default::default()
    };
    for (slot, ch) in data.szTip.iter_mut().take(127).zip("Alera".encode_utf16()) {
        *slot = ch;
    }
    data
}

fn restore(hwnd: HWND) -> bool {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        } else if !IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
        let _ = SetForegroundWindow(hwnd);
        IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool()
    }
}

fn recover_if_hidden(hwnd: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            restore(hwnd)
        } else {
            true
        }
    }
}

fn apply_visibility(visible: bool) {
    let Some(mut state) = current() else { return };
    if state.quitting {
        return;
    }
    state.desired = visible;
    set(state);
    if !visible {
        if !state.installed {
            return;
        }
        // Keep the recovery icon until the main window is accessible again.
        if !recover_if_hidden(state.hwnd) {
            return;
        }
        if state.installed {
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &notification(state));
            }
            state.installed = false;
            set(state);
        }
        return;
    }
    if state.installed {
        return;
    }
    let mut data = notification(state);
    state.installed = unsafe { Shell_NotifyIconW(NIM_ADD, &data).as_bool() };
    set(state);
    if state.installed {
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        unsafe {
            let _ = Shell_NotifyIconW(NIM_SETVERSION, &data);
        }
    } else {
        // A failed install must never strand a hidden main window.
        recover_if_hidden(state.hwnd);
    }
}

/// Install only against the actual main workbench HWND, not whichever native
/// window currently has focus. Start with Classic's default setting; the
/// authenticated shared settings snapshot subsequently applies its value.
pub(super) fn install(window: &Window) -> Result<(), String> {
    let handle = HasWindowHandle::window_handle(window).map_err(|e| e.to_string())?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return Err("Native main window has no Win32 HWND".into());
    };
    let hwnd = HWND(handle.hwnd.get() as *mut _);
    if current().is_some() {
        return Err("Native tray already installed on this UI thread".into());
    }
    unsafe {
        let module = GetModuleHandleW(None).map_err(|e| e.to_string())?;
        // Native's build.rs embeds Classic's app icon as resource ID 1.
        let icon = LoadIconW(Some(HINSTANCE(module.0)), PCWSTR(1usize as *const u16))
            .map_err(|e| e.to_string())?;
        let callback = RegisterWindowMessageW(w!("Alera.Native.Tray.Callback"));
        let control = RegisterWindowMessageW(w!("Alera.Native.Tray.Control"));
        let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
        if callback == 0 || control == 0 || taskbar_created == 0 {
            return Err("Cannot register Native tray messages".into());
        }
        if !SetWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID, 0).as_bool() {
            return Err("Cannot attach Native tray to the main window".into());
        }
        set(Tray {
            hwnd,
            icon,
            callback,
            control,
            taskbar_created,
            desired: true,
            installed: false,
            quitting: false,
        });
        apply_visibility(true);
    }
    Ok(())
}

/// Settings updates can occur during a GPUI entity update. Defer Win32 show
/// and hide operations into the normal message loop to avoid reentrancy.
pub(super) fn set_visible(visible: bool) {
    if let Some(state) = current() {
        if !state.quitting {
            unsafe {
                let _ = PostMessageW(
                    Some(state.hwnd),
                    state.control,
                    WPARAM(visible as usize),
                    LPARAM(0),
                );
            }
        }
    }
}

/// Only intercept close when the icon actually exists. The queued hide checks
/// again so a concurrent settings removal cannot hide an inaccessible window.
pub(super) fn request_hide_on_close() -> bool {
    current().is_some_and(|state| {
        can_hide(state.installed, state.quitting)
            && unsafe {
                PostMessageW(
                    Some(state.hwnd),
                    state.control,
                    WPARAM(CONTROL_HIDE),
                    LPARAM(0),
                )
                .is_ok()
            }
    })
}

pub(super) fn cancel_explicit_quit() {
    if let Some(mut state) = current() {
        state.quitting = false;
        set(state);
        restore(state.hwnd);
    }
}

pub(super) fn shutdown() {
    let Some(state) = TRAY.with(|slot| slot.replace(None)) else {
        return;
    };
    unsafe {
        if state.installed {
            let _ = Shell_NotifyIconW(NIM_DELETE, &notification(state));
        }
        let _ = RemoveWindowSubclass(state.hwnd, Some(subclass), SUBCLASS_ID);
    }
}

fn menu(state: Tray) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(menu, MF_STRING, SHOW as usize, w!("Show Alera"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, QUIT as usize, w!("Quit"));
        let mut point = POINT::default();
        let _ = GetCursorPos(&mut point);
        let _ = SetForegroundWindow(state.hwnd);
        let command = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            None,
            state.hwnd,
            None,
        )
        .0;
        let _ = DestroyMenu(menu);
        let _ = PostMessageW(Some(state.hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        // TrackPopupMenu pumps messages; re-read state after it returns.
        let Some(mut latest) = current().filter(|latest| latest.hwnd == state.hwnd) else {
            return;
        };
        if latest.quitting {
            return;
        }
        match command {
            SHOW => {
                restore(latest.hwnd);
            }
            QUIT => {
                latest.quitting = true;
                set(latest);
                restore(latest.hwnd);
                if PostMessageW(Some(latest.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)).is_err() {
                    latest.quitting = false;
                    set(latest);
                    restore(latest.hwnd);
                }
            }
            _ => {}
        }
    }
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if let Some(mut state) = current().filter(|state| state.hwnd == hwnd) {
        if message == WM_NCDESTROY {
            shutdown();
        } else if message == state.callback {
            let event = (lparam.0 as u32) & 0xffff;
            let icon_id = ((lparam.0 as u32) >> 16) & 0xffff;
            if (icon_id == ICON_ID || icon_id == 0) && state.installed && !state.quitting {
                match event {
                    WM_LBUTTONUP | NIN_SELECT | KEY_SELECT => {
                        restore(hwnd);
                    }
                    WM_RBUTTONUP | WM_CONTEXTMENU => menu(state),
                    _ => {}
                }
            }
            return LRESULT(0);
        } else if message == state.control {
            match wparam.0 {
                0 => apply_visibility(false),
                1 => apply_visibility(true),
                CONTROL_HIDE if can_hide(state.installed, state.quitting) => {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                _ => {}
            }
            return LRESULT(0);
        } else if message == state.taskbar_created {
            // Explorer discarded the old icon. Restore a hidden main window
            // if reinstall fails, exactly as Classic does.
            state.installed = false;
            set(state);
            if state.desired && !state.quitting {
                apply_visibility(true);
            } else if !state.quitting {
                recover_if_hidden(hwnd);
            }
            return LRESULT(0);
        }
    }
    DefSubclassProc(hwnd, message, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::can_hide;

    #[test]
    fn close_hides_only_with_an_installed_tray_and_no_quit() {
        assert!(can_hide(true, false));
        assert!(!can_hide(false, false));
        assert!(!can_hide(true, true));
        assert!(!can_hide(false, true));
    }
}
