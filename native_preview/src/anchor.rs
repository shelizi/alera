//! UI-owned clipping/visibility anchor. No Office COM calls.
use crate::{PreviewSize, Unavailable};
use std::{marker::PhantomData, rc::Rc};
use windows::{core::w, Win32::{
    Foundation::{HWND, RECT},
    UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GetClientRect, GetWindowThreadProcessId,
        SetWindowPos, ShowWindow, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE,
        SW_SHOWNOACTIVATE, WINDOW_EX_STYLE, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
    },
}};

pub struct PreviewAnchor {
    hwnd: HWND,
    parent: HWND,
    bounds: Option<RECT>,
    visible: bool,
    _thread: PhantomData<Rc<()>>,
}
impl PreviewAnchor {
    /// # Safety
    /// Parent must be a live frontend HWND owned by the calling UI thread.
    /// Hide before modal/other tab rendering. Close worker before destruction.
    pub unsafe fn new(parent: HWND) -> Result<Self, Unavailable> {
        let mut pid = 0;
        if GetWindowThreadProcessId(parent, Some(&mut pid)) == 0 || pid != std::process::id() {
            return Err(Unavailable::InvalidViewport);
        }
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0), w!("STATIC"), w!("Alera preview anchor"),
            WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS, 0, 0, 1, 1,
            Some(parent), None, None, None,
        ).map_err(|_| Unavailable::InvalidViewport)?;
        Ok(Self { hwnd, parent, bounds: None, visible: false, _thread: PhantomData })
    }
    pub fn handle(&self) -> usize { self.hwnd.0 as usize }
    pub fn is_visible(&self) -> bool { self.visible }
    /// True only after the worker has acknowledged the current clip size.
    /// Visibility alone is insufficient during a live resize.
    pub fn has_applied_size(&self, applied: Option<PreviewSize>) -> bool {
        self.bounds.is_some_and(|rect| applied == Some(PreviewSize {
            width: rect.right - rect.left,
            height: rect.bottom - rect.top,
        }))
    }

    /// Bounds must be contained in the parent's physical client coordinates.
    pub fn position(&mut self, rect: RECT) -> Result<PreviewSize, Unavailable> {
        let mut client = RECT::default();
        unsafe { GetClientRect(self.parent, &mut client) }
            .map_err(|_| Unavailable::InvalidViewport)?;
        let size = PreviewSize {
            width: rect.right.checked_sub(rect.left).ok_or(Unavailable::InvalidViewport)?,
            height: rect.bottom.checked_sub(rect.top).ok_or(Unavailable::InvalidViewport)?,
        };
        if rect.left < 0 || rect.top < 0 || rect.right > client.right ||
            rect.bottom > client.bottom || !size.valid() {
            self.hide();
            return Err(Unavailable::InvalidViewport);
        }
        if self.bounds != Some(rect) {
            unsafe { SetWindowPos(self.hwnd, None, rect.left, rect.top, size.width, size.height,
                SWP_NOACTIVATE | SWP_NOZORDER) }
                .map_err(|_| Unavailable::InvalidViewport)?;
            self.bounds = Some(rect);
        }
        Ok(size)
    }
    pub fn show(&mut self) {
        if !self.visible && self.bounds.is_some() {
            unsafe { let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE); }
            self.visible = true;
        }
    }
    pub fn hide(&mut self) {
        if self.visible {
            unsafe { let _ = ShowWindow(self.hwnd, SW_HIDE); }
            self.visible = false;
        }
    }
}
impl Drop for PreviewAnchor {
    fn drop(&mut self) {
        self.hide();
        unsafe { let _ = DestroyWindow(self.hwnd); }
    }
}
