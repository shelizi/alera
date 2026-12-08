//! Short-lived, click-through search marks inside the verified preview host.
//! A separate window thread expires the marks if UIA stalls or the target
//! changes. This is an Alera overlay, not Office selection or document markup.
use super::{OwnedTarget, process_id};
use std::{sync::mpsc, thread, time::{Duration, Instant}};
use windows::{core::w, Win32::{
    Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::{ClientToScreen, CreateSolidBrush, DeleteObject, HBRUSH, HGDIOBJ, UpdateWindow},
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
        GetClientRect, GetWindowRect, HTTRANSPARENT, HWND_TOP, IsWindowVisible,
        LWA_ALPHA, MA_NOACTIVATE, MSG, PM_REMOVE, PeekMessageW, RegisterClassW,
        SetLayeredWindowAttributes, SetWindowPos, TranslateMessage, UnregisterClassW,
        WM_MOUSEACTIVATE, WM_NCHITTEST, WNDCLASSW, WS_CHILD, WS_CLIPSIBLINGS,
        WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TRANSPARENT, SWP_NOACTIVATE,
        SWP_SHOWWINDOW,
    },
}};

const CLASS: windows::core::PCWSTR = w!("AleraWordSearchHighlight");
const COLOR: COLORREF = COLORREF(0x0049CDFF);
const ALPHA: u8 = 85;
const LEASE: Duration = Duration::from_millis(200);
pub(super) const DURATION: Duration = Duration::from_millis(1100);
const MAX_RECTS: usize = 32;

fn diagnostic(stage: &str, error: impl std::fmt::Debug) {
    if cfg!(debug_assertions) && std::env::var_os("ALERA_NATIVE_PREVIEW_NAV_DIAGNOSTICS").is_some() {
        eprintln!("word-highlight {stage}: {error:?}");
    }
}

pub(super) struct Pulse {
    renew: mpsc::Sender<()>,
}
impl Pulse {
    pub(super) fn start(target: OwnedTarget, rects: Vec<RECT>) -> Option<Self> {
        let (renew, receiver) = mpsc::channel();
        let (ready, created) = mpsc::sync_channel(1);
        thread::Builder::new().name("word-search-highlight".into()).spawn(move || {
            let Some(windows) = MarkWindows::new(target, &rects) else { return; };
            if ready.send(()).is_err() { return; }
            let start = Instant::now();
            let mut last = start;
            loop {
                // This thread never makes UIA calls. A stalled provider
                // cannot keep an unverified highlight alive.
                if !target.valid() || !windows.still_valid() ||
                    start.elapsed() >= DURATION || last.elapsed() >= LEASE {
                    break;
                }
                loop {
                    match receiver.try_recv() {
                        Ok(()) => last = Instant::now(),
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => return,
                    }
                }
                unsafe {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                thread::sleep(Duration::from_millis(15));
            }
        }).ok()?;
        if let Err(error) = created.recv_timeout(LEASE) { diagnostic("ready",error); return None; }
        Some(Self { renew })
    }
    pub(super) fn refresh(&self) -> bool { self.renew.send(()).is_ok() }
}

unsafe extern "system" fn mark_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn client_bounds(hwnd: HWND) -> Option<RECT> {
    unsafe {
        let mut bounds = RECT::default();
        GetClientRect(hwnd, &mut bounds).ok()?;
        let mut first = POINT { x: bounds.left, y: bounds.top };
        let mut last = POINT { x: bounds.right, y: bounds.bottom };
        if !ClientToScreen(hwnd, &mut first).as_bool() || !ClientToScreen(hwnd, &mut last).as_bool() {
            return None;
        }
        Some(RECT { left: first.x, top: first.y, right: last.x, bottom: last.y })
    }
}

fn valid_marks(bounds: RECT, rects: &[RECT]) -> bool {
    let width = i64::from(bounds.right) - i64::from(bounds.left);
    let height = i64::from(bounds.bottom) - i64::from(bounds.top);
    if width <= 0 || height <= 0 || rects.is_empty() || rects.len() > MAX_RECTS {
        return false;
    }
    let mut area = 0i64;
    for rect in rects {
        let w = i64::from(rect.right) - i64::from(rect.left);
        let h = i64::from(rect.bottom) - i64::from(rect.top);
        if w <= 0 || h <= 0 || h > 160 || rect.left < bounds.left ||
            rect.top < bounds.top || rect.right > bounds.right || rect.bottom > bounds.bottom {
            return false;
        }
        area = area.saturating_add(w.saturating_mul(h));
    }
    area <= width.saturating_mul(height) / 3
}

struct MarkWindows {
    target: OwnedTarget,
    bounds: RECT,
    instance: HINSTANCE,
    brush: HBRUSH,
    registered: bool,
    windows: Vec<(HWND, RECT)>,
}
impl MarkWindows {
    fn new(target: OwnedTarget, rects: &[RECT]) -> Option<Self> {
        if !target.valid() { return None; }
        let host = HWND(target.host as *mut _);
        let bounds = client_bounds(host)?;
        if !valid_marks(bounds, rects) { diagnostic("bounds",(bounds,rects.len())); return None; }
        unsafe {
            let instance = HINSTANCE(GetModuleHandleW(None).ok()?.0);
            let brush = CreateSolidBrush(COLOR);
            if brush.0.is_null() { return None; }
            let mut result = Self { target, bounds, instance, brush, registered: false, windows: Vec::new() };
            let class = WNDCLASSW {
                lpfnWndProc: Some(mark_proc), hInstance: instance,
                hbrBackground: brush, lpszClassName: CLASS, ..Default::default()
            };
            if RegisterClassW(&class) == 0 { diagnostic("register",windows::core::Error::from_thread()); return None; }
            result.registered = true;
            // Layered child windows are clipped by the existing preview host.
            // Never create a top-level or always-on-top desktop overlay.
            for rect in rects {
                if !target.valid() || client_bounds(host) != Some(bounds) { return None; }
                let (x,y) = (rect.left - bounds.left, rect.top - bounds.top);
                let (w,h) = (rect.right - rect.left, rect.bottom - rect.top);
                let hwnd = CreateWindowExW(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                    CLASS, w!("Alera search match"), WS_CHILD | WS_CLIPSIBLINGS,
                    x,y,w,h,Some(host),None,Some(instance),None)
                    .map_err(|error| diagnostic("create",error)).ok()?;
                result.windows.push((hwnd,*rect));
                SetLayeredWindowAttributes(hwnd, COLORREF(0), ALPHA, LWA_ALPHA)
                    .map_err(|error| diagnostic("alpha",error)).ok()?;
                SetWindowPos(hwnd,Some(HWND_TOP),x,y,w,h,SWP_NOACTIVATE | SWP_SHOWWINDOW)
                    .map_err(|error| diagnostic("show",error)).ok()?;
                let _ = UpdateWindow(hwnd);
            }
            if result.still_valid() { Some(result) } else { diagnostic("geometry",result.windows.len()); None }
        }
    }
    fn still_valid(&self) -> bool {
        let host = HWND(self.target.host as *mut _);
        client_bounds(host) == Some(self.bounds) && self.windows.iter().all(|(hwnd, expected)| {
            let mut current = RECT::default();
            process_id(*hwnd) == Some(std::process::id()) && unsafe {
                IsWindowVisible(*hwnd).as_bool() && GetWindowRect(*hwnd,&mut current).is_ok()
            } && current == *expected
        })
    }
}
impl Drop for MarkWindows {
    fn drop(&mut self) {
        unsafe {
            for (hwnd,_) in self.windows.drain(..) { let _ = DestroyWindow(hwnd); }
            if self.registered { let _ = UnregisterClassW(CLASS,Some(self.instance)); }
            let _ = DeleteObject(HGDIOBJ(self.brush.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn marks_are_small_and_inside_preview() {
        let bounds = RECT { left: -900, top: 20, right: -100, bottom: 620 };
        let valid = RECT { left: -890, top: 80, right: -740, bottom: 100 };
        assert!(valid_marks(bounds,&[valid]));
        assert!(!valid_marks(bounds,&[RECT { left: -901, ..valid }]));
        assert!(!valid_marks(bounds,&[bounds]));
        assert!(!valid_marks(bounds,&[valid;33]));
        assert!(!valid_marks(bounds,&[]));
    }
}
