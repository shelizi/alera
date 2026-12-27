//! The few things of Windows that the floating window needs. Calls that send
//! messages to our own windows must not run while GPUI updates something.
use alera_gpui_desktop::management_floating::{Place, Screen, SystemKey, SystemKeys};
#[cfg(windows)]
use alera_gpui_desktop::management_floating::{KeyStep, WatchedKey};
use std::{
    sync::{Arc, Mutex},
    task::{Poll, Waker},
};

pub(super) const AVAILABLE: bool = cfg!(windows);

/// How often the shortcut was pressed since somebody looked.
#[derive(Default)]
pub(super) struct Presses(Mutex<(usize, Option<Waker>)>);

impl Presses {
    fn add(&self) {
        let mut state = self.0.lock().unwrap();
        state.0 += 1;
        if let Some(waker) = state.1.take() {
            waker.wake();
        }
    }

    pub(super) async fn next(&self) {
        std::future::poll_fn(|task| {
            let mut state = self.0.lock().unwrap();
            if state.0 > 0 {
                state.0 -= 1;
                return Poll::Ready(());
            }
            state.1 = Some(task.waker().clone());
            Poll::Pending
        })
        .await
    }
}

/// One thread for as long as the shortcut is held: Windows reports it only to
/// the thread that asked for it.
#[derive(Default)]
pub(super) struct HotkeyThread {
    pub(super) presses: Arc<Presses>,
    running: Option<(u32, std::thread::JoinHandle<()>)>,
    watching: Option<(u32, std::thread::JoinHandle<()>)>,
}

impl Drop for HotkeyThread {
    fn drop(&mut self) {
        self.watch(None);
        self.release();
    }
}

#[cfg(windows)]
pub(super) use system::*;

#[cfg(windows)]
mod system {
    use super::*;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::{
        core::BOOL,
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
            Graphics::Gdi::{
                EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
            },
            System::Threading::{GetCurrentProcessId, GetCurrentThreadId},
            UI::{
                HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
                Input::KeyboardAndMouse::{
                    GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS,
                    MOD_NOREPEAT, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
                },
                WindowsAndMessaging::{
                    CallNextHookEx, GetWindowThreadProcessId, SetWindowsHookExW,
                    UnhookWindowsHookEx, HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_UP, WH_KEYBOARD_LL,
                    SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
                    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
                    GetForegroundWindow, GetMessageW, GetWindowRect, IsIconic, IsWindowVisible,
                    IsZoomed, PeekMessageW, PostThreadMessageW, SetForegroundWindow, SetWindowPos,
                    ShowWindow, HWND_NOTOPMOST, HWND_TOPMOST, MSG, PM_NOREMOVE, SWP_NOACTIVATE,
                    SWP_NOMOVE, SWP_NOSIZE, SW_RESTORE, SW_SHOW, WM_HOTKEY, WM_QUIT,
                },
            },
        },
    };

    fn hwnd(window: isize) -> HWND {
        HWND(window as *mut _)
    }

    pub fn id_of(window: &gpui::Window) -> Option<isize> {
        match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
            _ => None,
        }
    }

    /// The setting `Animation effects`. Reading it takes about as long as
    /// reading the clock.
    pub fn less_motion() -> bool {
        let mut moves = BOOL(1);
        unsafe {
            let _ = SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                Some(&raw mut moves as *mut _),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            );
        }
        !moves.as_bool()
    }

    pub fn foreground() -> isize {
        unsafe { GetForegroundWindow().0 as isize }
    }

    /// Whether the user is in any window of this program.
    pub fn in_front() -> bool {
        let mut process = 0;
        unsafe {
            GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut process));
            process == GetCurrentProcessId()
        }
    }

    /// To the front, with the keyboard.
    pub fn raise(window: isize) {
        let window = hwnd(window);
        unsafe {
            if IsIconic(window).as_bool() {
                let _ = ShowWindow(window, SW_RESTORE);
            } else if !IsWindowVisible(window).as_bool() {
                let _ = ShowWindow(window, SW_SHOW);
            }
            let _ = SetForegroundWindow(window);
        }
    }

    /// Back to the program used before, unless it was put away meanwhile.
    pub fn give_back(window: isize) {
        let window = hwnd(window);
        unsafe {
            if IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool() {
                let _ = SetForegroundWindow(window);
            }
        }
    }

    /// None while it is minimized or fills the screen.
    pub fn place_of(window: isize) -> Option<Place> {
        let window = hwnd(window);
        let mut rect = RECT::default();
        unsafe {
            if IsIconic(window).as_bool() || IsZoomed(window).as_bool() {
                return None;
            }
            GetWindowRect(window, &mut rect).ok()?;
        }
        Some(place(rect))
    }

    fn place(rect: RECT) -> Place {
        let size = [rect.right - rect.left, rect.bottom - rect.top];
        [rect.left, rect.top, size[0], size[1]]
    }

    pub fn screens() -> Vec<Screen> {
        unsafe extern "system" fn add(
            monitor: HMONITOR,
            _: HDC,
            _: *mut RECT,
            list: LPARAM,
        ) -> BOOL {
            let list = unsafe { &mut *(list.0 as *mut Vec<Screen>) };
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let (mut dpi, mut other) = (96, 96);
            unsafe {
                if GetMonitorInfoW(monitor, &mut info).as_bool() {
                    let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut other);
                    list.push(Screen {
                        area: place(info.rcWork),
                        scale: dpi as f32 / 96.,
                    });
                }
            }
            true.into()
        }
        let mut list = Vec::<Screen>::new();
        unsafe {
            let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&raw mut list as isize));
        }
        list
    }

    pub fn put(window: isize, place: Place) {
        // Reaching a screen with another scale changes the size, so the second
        // call sets the one that was asked for.
        for _ in 0..2 {
            let [left, top, width, height] = place;
            unsafe {
                let _ = SetWindowPos(
                    hwnd(window),
                    None,
                    left,
                    top,
                    width,
                    height,
                    SWP_NOACTIVATE
                        | windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER,
                );
            }
        }
    }

    pub fn keep_on_top(window: isize, value: bool) {
        let order = if value { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        unsafe {
            let _ = SetWindowPos(hwnd(window), Some(order), 0, 0, 0, 0, flags);
        }
    }

    thread_local! {
        static WATCHED: std::cell::RefCell<Option<(WatchedKey, Arc<Presses>)>> =
            const { std::cell::RefCell::new(None) };
    }

    fn held_modifiers() -> u32 {
        let held = |key: VIRTUAL_KEY| unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0;
        u32::from(held(VK_MENU))
            | u32::from(held(VK_CONTROL)) << 1
            | u32::from(held(VK_SHIFT)) << 2
            | u32::from(held(VK_LWIN) || held(VK_RWIN)) << 3
    }

    /// Windows waits for this with every key, so it only looks at its own one.
    unsafe extern "system" fn watch_key(code: i32, message: WPARAM, event: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            let event = unsafe { &*(event.0 as *const KBDLLHOOKSTRUCT) };
            let ours = WATCHED.with_borrow_mut(|watched| {
                let Some((watched, presses)) = watched else {
                    return false;
                };
                if event.vkCode != watched.key.key {
                    return false;
                }
                let down = !event.flags.contains(LLKHF_UP);
                let step = watched.step(event.vkCode, down, held_modifiers(), in_front());
                if step == KeyStep::Press {
                    presses.add();
                }
                step != KeyStep::Pass
            });
            if ours {
                return LRESULT(1);
            }
        }
        unsafe { CallNextHookEx(None, code, message, event) }
    }

    impl SystemKeys for HotkeyThread {
        fn watch(&mut self, key: Option<SystemKey>) {
            stop(&mut self.watching);
            // A test must never look at the keys of the whole computer.
            if cfg!(any(test, feature = "kit-interaction-smoke")) {
                return;
            }
            let Some(key) = key else {
                return;
            };
            let presses = self.presses.clone();
            let (answer, answered) = std::sync::mpsc::channel();
            let thread = std::thread::Builder::new().name("alera-key-watch".into());
            let thread = thread.spawn(move || unsafe {
                let mut message = MSG::default();
                let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
                WATCHED.set(Some((WatchedKey::new(key), presses)));
                let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(watch_key), None, 0);
                let _ = answer.send(GetCurrentThreadId());
                let Ok(hook) = hook else {
                    return;
                };
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {}
                let _ = UnhookWindowsHookEx(hook);
            });
            if let Ok(thread) = thread {
                if let Ok(id) = answered.recv() {
                    self.watching = Some((id, thread));
                }
            }
        }

        fn register(&mut self, key: SystemKey) -> bool {
            // A test must never take a shortcut from the whole computer.
            if cfg!(any(test, feature = "kit-interaction-smoke")) {
                return false;
            }
            self.release();
            let presses = self.presses.clone();
            let (answer, answered) = std::sync::mpsc::channel();
            let thread = std::thread::Builder::new().name("alera-hotkey".into());
            let thread = thread.spawn(move || unsafe {
                let mut message = MSG::default();
                // Gives this thread the queue that `release` posts to.
                let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
                let modifiers = HOT_KEY_MODIFIERS(key.modifiers) | MOD_NOREPEAT;
                let held = RegisterHotKey(None, 1, modifiers, key.key).is_ok();
                let _ = answer.send(held.then(|| GetCurrentThreadId()));
                if !held {
                    return;
                }
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                    if message.message == WM_HOTKEY {
                        presses.add();
                    }
                }
                let _ = UnregisterHotKey(None, 1);
            });
            let Ok(thread) = thread else {
                return false;
            };
            match answered.recv() {
                Ok(Some(id)) => {
                    self.running = Some((id, thread));
                    true
                }
                _ => {
                    let _ = thread.join();
                    false
                }
            }
        }

        fn release(&mut self) {
            stop(&mut self.running);
        }
    }

    fn stop(thread: &mut Option<(u32, std::thread::JoinHandle<()>)>) {
        if let Some((id, thread)) = thread.take() {
            if unsafe { PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0)) }.is_ok() {
                let _ = thread.join();
            }
        }
    }
}

#[cfg(not(windows))]
mod system {
    use super::*;

    pub fn id_of(_: &gpui::Window) -> Option<isize> {
        None
    }
    pub fn less_motion() -> bool {
        false
    }
    pub fn foreground() -> isize {
        0
    }
    pub fn in_front() -> bool {
        false
    }
    pub fn raise(_: isize) {}
    pub fn give_back(_: isize) {}
    pub fn place_of(_: isize) -> Option<Place> {
        None
    }
    pub fn screens() -> Vec<Screen> {
        Vec::new()
    }
    pub fn put(_: isize, _: Place) {}
    pub fn keep_on_top(_: isize, _: bool) {}

    impl SystemKeys for HotkeyThread {
        fn register(&mut self, _: SystemKey) -> bool {
            false
        }
        fn release(&mut self) {
            self.running = None;
        }
        fn watch(&mut self, _: Option<SystemKey>) {
            self.watching = None;
        }
    }
}
#[cfg(not(windows))]
pub(super) use system::*;
