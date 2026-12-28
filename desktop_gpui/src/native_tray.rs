//! Classic-compatible Windows system tray for the main Native workbench.
//! Runs on the owning GPUI UI thread. The Shell callbacks are delivered by
//! the existing window message loop; no worker, polling, or duplicate window.
use alera_gpui_desktop::native_i18n::{tr, UiLocale};
use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{cell::Cell, mem::size_of};
use windows::{
    core::{w, HSTRING, IUnknown, PCWSTR},
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::{
            LibraryLoader::GetModuleHandleW,
            Com::{CoCreateInstance,CoInitializeEx,CoUninitialize,CLSCTX_INPROC_SERVER,COINIT_APARTMENTTHREADED},
        },
        UI::{
            Shell::{
                DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass, Shell_NotifyIconW,
                NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_SETVERSION,
                NIM_MODIFY, NIN_SELECT, NOTIFYICONDATAW, NOTIFYICON_VERSION_4, ITaskbarList3, TaskbarList,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreateIcon, DestroyIcon, CreatePopupMenu, DestroyMenu, GetCursorPos, IsIconic, IsWindowVisible,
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
const CONTROL_PRESENCE: usize = 3;
const CONTROL_SHOW: usize = 4;
// NIN_KEYSELECT is NIN_SELECT | NINF_KEY, absent from some SDK bindings.
const KEY_SELECT: u32 = NIN_SELECT + 1;

#[derive(Clone, Copy)]
struct Tray {
    hwnd: HWND,
    icon: HICON,
    callback: u32,
    control: u32,
    taskbar_created: u32,
    taskbar_button_created: u32,
    attention_count: usize,
    taskbar_count: usize,
    presence_pending: bool,
    desired: bool,
    installed: bool,
    quitting: bool,
    locale: UiLocale,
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
    let tooltip=attention_tooltip(state.locale, state.attention_count);
    for (slot, ch) in data.szTip.iter_mut().take(127).zip(tooltip.encode_utf16()) {
        *slot = ch;
    }
    data
}

fn attention_tooltip(locale: UiLocale, count: usize) -> String {
    match count {
        0 => "Alera".into(),
        1 => tr(locale, "1 agent needs attention"),
        n => tr(locale, "{count} agents need attention").replace("{count}", &n.to_string()),
    }
}
fn badge_label(count:usize)->String{
    match count{0=>String::new(),1..=9=>count.to_string(),_=>"9+".into()}
}
// Match Classic's opaque red number tile and 9+ cap. Fixed 16x16 BGRA
// avoids a GDI font/DC allocation and a taskbar-sized icon is scaled by Shell.
fn badge_pixels(count:usize)->Option<[u8;16*16*4]>{
    const DIGITS:[[u8;5];10]=[
        [7,5,5,5,7],[2,6,2,2,7],[7,1,7,4,7],[7,1,7,1,7],[5,5,7,1,1],
        [7,4,7,1,7],[7,4,7,5,7],[7,1,1,1,1],[7,5,7,5,7],[7,5,7,1,7]
    ];
    if count==0{return None;}
    let mut pixels=[0u8;16*16*4];
    for pixel in pixels.chunks_exact_mut(4){pixel.copy_from_slice(&[0x2c,0x28,0xc0,0xff]);}
    let label=badge_label(count);
    let width=label.len()*8-2;
    let left=(16-width)/2;
    for (index,character) in label.bytes().enumerate(){
        let glyph=if character==b'+'{[0,2,7,2,0]}else{DIGITS[(character-b'0') as usize]};
        for (y,bits) in glyph.into_iter().enumerate(){
            for x in 0..3{
                if bits&(1<<(2-x))==0{continue;}
                for dy in 0..2{for dx in 0..2{
                    let pos=((3+y*2+dy)*16+left+index*8+x*2+dx)*4;
                    pixels[pos..pos+4].copy_from_slice(&[255,255,255,255]);
                }}
            }
        }
    }
    Some(pixels)
}
fn update_taskbar_overlay(hwnd:HWND,count:usize){
    unsafe{
        // GPUI may already own the apartment; balance only a successful
        // COM initialization on this thread.
        let initialized=CoInitializeEx(None,COINIT_APARTMENTTHREADED).is_ok();
        let result:windows::core::Result<ITaskbarList3>=CoCreateInstance(&TaskbarList,None::<&IUnknown>,CLSCTX_INPROC_SERVER);
        if let Ok(taskbar)=result{
            if taskbar.HrInit().is_ok(){
                let description=attention_tooltip(current().map_or(UiLocale::default(), |state| state.locale), count).encode_utf16().chain([0]).collect::<Vec<_>>();
                if let Some(pixels)=badge_pixels(count){
                    let mask=[0u8;32];
                    if let Ok(icon)=CreateIcon(None,16,16,1,32,mask.as_ptr(),pixels.as_ptr()){
                        let _=taskbar.SetOverlayIcon(hwnd,icon,PCWSTR(description.as_ptr()));
                        // Shell copies the icon; the caller owns this handle.
                        let _=DestroyIcon(icon);
                    }
                }else{
                    let _=taskbar.SetOverlayIcon(hwnd,HICON::default(),w!(""));
                }
            }
            drop(taskbar);
        }
        if initialized{CoUninitialize();}
    }
}
fn apply_presence(){
    let Some(mut state)=current()else{return;};
    state.presence_pending=false;
    set(state);
    if state.quitting{return;}
    if state.installed{unsafe{let _=Shell_NotifyIconW(NIM_MODIFY,&notification(state));}}
    update_taskbar_overlay(state.hwnd,state.taskbar_count);
}
/// The menu and tooltip follow the language of the window.
pub(super) fn set_locale(locale: UiLocale) {
    let Some(mut state) = current().filter(|state| state.locale != locale) else { return };
    state.locale = locale;
    set(state);
    unsafe {
        let _ = PostMessageW(Some(state.hwnd), state.control, WPARAM(CONTROL_PRESENCE), LPARAM(0));
    }
}

/// Update the real Windows tooltip and taskbar overlay, not the persisted
/// preference. Use the owning message loop to keep callbacks out of GPUI.
pub(super) fn set_presence(attention_count:usize,show_badge:bool){
    let Some(mut state)=current()else{return;};
    if state.quitting{return;}
    let taskbar_count=if show_badge{attention_count}else{0};
    if state.attention_count==attention_count&&state.taskbar_count==taskbar_count{return;}
    state.attention_count=attention_count;state.taskbar_count=taskbar_count;
    if !state.presence_pending{
        state.presence_pending=unsafe{PostMessageW(Some(state.hwnd),state.control,WPARAM(CONTROL_PRESENCE),LPARAM(0)).is_ok()};
    }
    set(state);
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
        let taskbar_button_created = RegisterWindowMessageW(w!("TaskbarButtonCreated"));
        if callback == 0 || control == 0 || taskbar_created == 0 || taskbar_button_created == 0 {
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
            taskbar_button_created,
            attention_count:0,
            taskbar_count:0,
            presence_pending:false,
            desired: true,
            installed: false,
            quitting: false,
            locale: UiLocale::default(),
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

/// A question about quitting is drawn inside the window, so a hidden or
/// minimized window has to come back first. Queued for the same reason as
/// `set_visible`.
pub(super) fn show_for_question() {
    if let Some(state) = current() {
        unsafe {
            let _ = PostMessageW(Some(state.hwnd), state.control, WPARAM(CONTROL_SHOW), LPARAM(0));
        }
    }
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
        let _ = AppendMenuW(menu, MF_STRING, SHOW as usize, &HSTRING::from(tr(state.locale, "Show Alera")));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, QUIT as usize, &HSTRING::from(tr(state.locale, "Quit")));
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
                // Like Classic, the window only comes back if there is
                // something to ask.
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
                CONTROL_PRESENCE => apply_presence(),
                CONTROL_SHOW => {
                    restore(hwnd);
                }
                CONTROL_HIDE if can_hide(state.installed, state.quitting) => {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                _ => {}
            }
            return LRESULT(0);
        } else if message == state.taskbar_button_created {
            if !state.quitting{apply_presence();}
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
            if !state.quitting{apply_presence();}
            return LRESULT(0);
        }
    }
    DefSubclassProc(hwnd, message, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::{UiLocale,can_hide,attention_tooltip,badge_label,badge_pixels};

    #[test]
    fn classic_desktop_badge_caps_display_and_preserves_actual_tooltip(){
        assert_eq!(attention_tooltip(UiLocale::English,0),"Alera");
        assert_eq!(attention_tooltip(UiLocale::English,1),"1 agent needs attention");
        assert_eq!(attention_tooltip(UiLocale::English,27),"27 agents need attention");
        assert!(attention_tooltip(UiLocale::TraditionalChinese,27).starts_with("27 個"));
        assert_eq!(badge_label(9),"9");assert_eq!(badge_label(10),"9+");
        assert!(badge_pixels(0).is_none());
        assert_eq!(badge_pixels(10),badge_pixels(99));
        for count in 1..=10{
            let pixels=badge_pixels(count).unwrap();
            assert!(pixels.chunks_exact(4).all(|p|p[3]==255));
            assert!(pixels.chunks_exact(4).any(|p|p==[255,255,255,255]));
        }
    }

    #[test]
    fn close_hides_only_with_an_installed_tray_and_no_quit() {
        assert!(can_hide(true, false));
        assert!(!can_hide(false, false));
        assert!(!can_hide(true, true));
        assert!(!can_hide(false, true));
    }
}
