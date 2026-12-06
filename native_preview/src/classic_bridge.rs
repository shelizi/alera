//! Versioned C ABI used by Classic's Windows runner. All methods run on
//! the owning Win32 platform thread. The library is retained until exit;
//! asynchronous supervisor threads must not execute unloaded DLL code.
use crate::{PreviewAnchor, PreviewRequest, PreviewWorker, WorkerStatus};
use std::{
    cell::RefCell,
    collections::HashMap,
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    time::{Duration, Instant},
};
use windows::Win32::Foundation::{HWND, RECT};

const MAX_SURFACES: usize = 8;
const LEASE: Duration = Duration::from_secs(2);
const LOADING: i32 = 0;
const READY: i32 = 1;
const PAUSED: i32 = 2;
const FAILED: i32 = -1;

struct Surface {
    worker: PreviewWorker,
    anchor: PreviewAnchor,
    last_seen: Instant,
    closing: bool,
}
impl Surface {
    fn close(&mut self) {
        self.anchor.hide();
        self.worker.close();
        self.closing = true;
    }
    fn terminal(&self) -> bool {
        matches!(self.worker.status(), WorkerStatus::Closed | WorkerStatus::Unavailable(_))
    }
}
#[derive(Default)]
struct Registry {
    next: u64,
    entries: HashMap<u64, Surface>,
}
impl Registry {
    fn sweep(&mut self, now: Instant) {
        for surface in self.entries.values_mut() {
            if surface.last_seen.elapsed() >= LEASE {
                surface.close();
            }
            // Hide a crashed or expired worker even if Dart cannot respond.
            if surface.terminal() {
                surface.anchor.hide();
            }
        }
        self.entries.retain(|_, surface| {
            !(surface.terminal() && (surface.closing || now.duration_since(surface.last_seen) >= LEASE))
        });
    }
}
thread_local! {
    static REGISTRY: RefCell<Registry> = RefCell::new(Registry::default());
}

/// All path arguments are UTF-16 buffers with explicit lengths, without NUL.
/// The runner supplies buffers valid for the duration of the call.
unsafe fn path_from_raw(ptr: *const u16, len: usize) -> Option<PathBuf> {
    if ptr.is_null() || len == 0 || len > 32767 { return None; }
    let units = std::slice::from_raw_parts(ptr, len);
    if units.contains(&0) { return None; }
    Some(PathBuf::from(OsString::from_wide(units)))
}

#[no_mangle]
pub extern "C" fn alera_preview_abi_version() -> u32 { 1 }

/// # Safety
/// Parent is an application-owned Flutter child HWND on the calling thread.
/// The three UTF-16 buffers are readable for the indicated lengths.
#[no_mangle]
pub unsafe extern "C" fn alera_preview_open(
    parent: usize,
    exe: *const u16, exe_len: usize,
    root: *const u16, root_len: usize,
    path: *const u16, path_len: usize,
    left: i32, top: i32, right: i32, bottom: i32,
) -> u64 {
    let Some(executable) = path_from_raw(exe, exe_len) else { return 0; };
    let Some(root) = path_from_raw(root, root_len) else { return 0; };
    let Some(path) = path_from_raw(path, path_len) else { return 0; };
    if !executable.is_absolute() || !root.is_absolute() { return 0; }
    REGISTRY.with(|registry| {
        let mut registry = registry.borrow_mut();
        registry.sweep(Instant::now());
        if registry.entries.len() >= MAX_SURFACES { return 0; }
        let Ok(mut anchor) = PreviewAnchor::new(HWND(parent as *mut _)) else { return 0; };
        let Ok(size) = anchor.position(RECT { left, top, right, bottom }) else { return 0; };
        let Ok(worker) = PreviewWorker::start(PreviewRequest {
            executable, root, path, anchor: anchor.handle(), size,
        }) else { return 0; };
        registry.next = registry.next.checked_add(1).expect("preview identifier exhausted");
        let id = registry.next;
        registry.entries.insert(id, Surface {
            worker, anchor, last_seen: Instant::now(), closing: false,
        });
        id
    })
}

/// Returns 0 loading, 1 ready, 2 paused/clipped, -1 unavailable. Positions
/// are physical pixels relative to the exact Flutter view client area.
#[no_mangle]
pub extern "C" fn alera_preview_update(
    id: u64, left: i32, top: i32, right: i32, bottom: i32, visible: i32,
) -> i32 {
    REGISTRY.with(|registry| {
        let mut registry = registry.borrow_mut();
        let Some(surface) = registry.entries.get_mut(&id) else { return FAILED; };
        if surface.closing { return FAILED; }
        surface.last_seen = Instant::now();
        match surface.worker.status() {
            WorkerStatus::Unavailable(_) | WorkerStatus::Closed | WorkerStatus::Closing => {
                surface.close();
                return FAILED;
            }
            _ => {}
        }
        if visible == 0 {
            surface.anchor.hide();
            return PAUSED;
        }
        let Ok(size) = surface.anchor.position(RECT { left, top, right, bottom }) else {
            surface.anchor.hide();
            return PAUSED;
        };
        if surface.worker.resize(size).is_err() {
            surface.close();
            return FAILED;
        }
        if surface.worker.status() == WorkerStatus::Ready {
            // During splitter/DPI changes hide until the worker has applied the
            // new dimensions, avoiding stale cross-process pixels.
            if surface.worker.applied_size() == Some(size) {
                surface.anchor.show();
                READY
            } else {
                surface.anchor.hide();
                LOADING
            }
        } else {
            surface.anchor.hide();
            LOADING
        }
    })
}

/// Hide immediately and cancel without waiting for Office. A later sweep
/// destroys the anchor only after the worker is gone.
#[no_mangle]
pub extern "C" fn alera_preview_close(id: u64) {
    REGISTRY.with(|registry| {
        if let Some(surface) = registry.borrow_mut().entries.get_mut(&id) {
            surface.close();
        }
    });
}

#[no_mangle]
pub extern "C" fn alera_preview_sweep() {
    REGISTRY.with(|registry| registry.borrow_mut().sweep(Instant::now()));
}

/// Runner is shutting down. Cancel all helpers without waiting on COM.
/// Keep the DLL mapped until process exit; the pipe EOF kills orphan helpers.
#[no_mangle]
pub extern "C" fn alera_preview_close_all() {
    REGISTRY.with(|registry| {
        for surface in registry.borrow_mut().entries.values_mut() { surface.close(); }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unknown_tokens_are_fail_closed() {
        assert_eq!(alera_preview_abi_version(), 1);
        assert_eq!(alera_preview_update(123456, 0, 0, 10, 10, 1), FAILED);
        alera_preview_close(123456);
        alera_preview_sweep();
    }
    #[test]
    fn invalid_ffi_paths_are_rejected() {
        assert!(unsafe { path_from_raw(std::ptr::null(), 3) }.is_none());
        assert!(unsafe { path_from_raw([65u16, 0].as_ptr(), 2) }.is_none());
    }
}
