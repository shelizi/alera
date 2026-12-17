//! Versioned C ABI used by Classic's Windows runner. All methods run on
//! the owning Win32 platform thread. The library is retained until exit;
//! asynchronous supervisor threads must not execute unloaded DLL code.
use crate::{PreviewAnchor, PreviewRequest, PreviewWorker, WorkerStatus};
use crate::document_navigation::{supports_navigation, NavigationController, NavigationHit, NavigationStatus};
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
    executable: PathBuf,
    word_navigation: bool,
    navigation: NavigationController,
}
impl Surface {
    fn close(&mut self) {
        self.navigation.cancel();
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
                surface.navigation.cancel();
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
    static SEARCHES: RefCell<SearchRegistry> = RefCell::new(SearchRegistry::default());
}

#[derive(Default)]
struct SearchRegistry {
    next: u64,
    entries: HashMap<u64, SearchEntry>,
}
struct SearchEntry {
    job: crate::SearchJob,
    last_seen: Instant,
    bytes: Option<Vec<u8>>,
}
impl SearchRegistry {
    fn sweep(&mut self) {
        self.entries.retain(|_, entry| entry.last_seen.elapsed() < LEASE);
    }
}

/// Optional search extension to ABI v1. All calls are nonblocking; only
/// the supervisor opens the file and runs the bounded helper process.
#[no_mangle]
pub unsafe extern "C" fn alera_preview_search_start(
    exe: *const u16, exe_len: usize,
    root: *const u16, root_len: usize,
    path: *const u16, path_len: usize,
    request: *const u8, request_len: usize,
) -> u64 {
    let Some(executable) = path_from_raw(exe, exe_len) else { return 0; };
    let Some(root) = path_from_raw(root, root_len) else { return 0; };
    let Some(path) = path_from_raw(path, path_len) else { return 0; };
    if request.is_null() || request_len == 0 || request_len > 4096 { return 0; }
    let Ok(query) = serde_json::from_slice::<crate::document_search::SearchQuery>(
        std::slice::from_raw_parts(request, request_len)) else { return 0; };
    SEARCHES.with(|registry| {
        let mut registry = registry.borrow_mut();
        registry.sweep();
        if registry.entries.len() >= 4 { return 0; }
        let Ok(job) = crate::SearchJob::start(executable, root, path, query) else { return 0; };
        let Some(id) = registry.next.checked_add(1) else { return 0; };
        registry.next = id;
        registry.entries.insert(id, SearchEntry { job, last_seen: Instant::now(), bytes: None });
        id
    })
}

/// 0 = still running; positive = required UTF-8 response length; -1 = invalid.
/// A null output is a size query. A successful copy consumes the result.
#[no_mangle]
pub unsafe extern "C" fn alera_preview_search_poll(id: u64, out: *mut u8, capacity: usize) -> i32 {
    SEARCHES.with(|registry| {
        let mut registry = registry.borrow_mut();
        let Some(entry) = registry.entries.get_mut(&id) else { return FAILED; };
        entry.last_seen = Instant::now();
        if entry.bytes.is_none() {
            let Some(reply) = entry.job.poll() else { return LOADING; };
            let Ok(bytes) = serde_json::to_vec(&reply) else { return FAILED; };
            if bytes.is_empty() || bytes.len() > crate::MAX_SEARCH_REPLY { return FAILED; }
            entry.bytes = Some(bytes);
        }
        let bytes = entry.bytes.as_ref().unwrap();
        let len = bytes.len();
        if out.is_null() { return len as i32; }
        if capacity < len { return FAILED; }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, len);
        registry.entries.remove(&id);
        len as i32
    })
}
#[no_mangle]
pub extern "C" fn alera_preview_search_cancel(id: u64) {
    SEARCHES.with(|registry| { registry.borrow_mut().entries.remove(&id); });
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
        let word_navigation = supports_navigation(&path);
        let Ok(worker) = PreviewWorker::start(PreviewRequest {
            executable: executable.clone(), root, path, anchor: anchor.handle(), size,
        }) else { return 0; };
        registry.next = registry.next.checked_add(1).expect("preview identifier exhausted");
        let id = registry.next;
        registry.entries.insert(id, Surface {
            worker, anchor, last_seen: Instant::now(), closing: false,
            executable, word_navigation, navigation: NavigationController::default(),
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
            surface.navigation.cancel();
            surface.anchor.hide();
            return PAUSED;
        }
        let Ok(size) = surface.anchor.position(RECT { left, top, right, bottom }) else {
            surface.navigation.cancel();
            surface.anchor.hide();
            return PAUSED;
        };
        if surface.worker.resize(size).is_err() {
            surface.close();
            return FAILED;
        }
        if surface.worker.status() == WorkerStatus::Ready {
            // Keep an already visible preview clipped to its new anchor while
            // the worker acknowledges the resize. Hiding it here blanks the
            // document whenever the search panel changes height. A hidden
            // anchor still stays hidden until its new size is acknowledged.
            if surface.worker.applied_size() == Some(size) {
                surface.anchor.show();
                surface.navigation.tick(&surface.executable, Some(surface.anchor.handle()));
                READY
            } else {
                surface.navigation.tick(&surface.executable, None);
                LOADING
            }
        } else {
            surface.anchor.hide();
            surface.navigation.tick(&surface.executable, None);
            LOADING
        }
    })
}

/// Queue a verified Word result for the exact active preview token.
/// Status values are independent of the preview/search ABI.
#[no_mangle]
pub unsafe extern "C" fn alera_preview_navigate(id: u64, request: *const u8, len: usize) -> i32 {
    if request.is_null() || len == 0 || len > 4096 { return NavigationStatus::NotAvailable as i32; }
    let Ok(hit) = serde_json::from_slice::<NavigationHit>(std::slice::from_raw_parts(request, len))
        else { return NavigationStatus::NotAvailable as i32; };
    REGISTRY.with(|registry| {
        let mut registry = registry.borrow_mut();
        let Some(surface) = registry.entries.get_mut(&id) else { return NavigationStatus::NotAvailable as i32; };
        if surface.closing || !surface.word_navigation || surface.last_seen.elapsed() >= LEASE {
            return NavigationStatus::NotAvailable as i32;
        }
        surface.navigation.request(hit) as i32
    })
}
#[no_mangle]
pub extern "C" fn alera_preview_navigation_status(id: u64) -> i32 {
    REGISTRY.with(|registry| registry.borrow().entries.get(&id)
        .map_or(NavigationStatus::NotAvailable as i32, |surface| surface.navigation.status() as i32))
}
#[no_mangle]
pub extern "C" fn alera_preview_navigation_cancel(id: u64) {
    REGISTRY.with(|registry| {
        if let Some(surface) = registry.borrow_mut().entries.get_mut(&id) { surface.navigation.cancel(); }
    });
}

/// Optional extension of ABI v1, called synchronously after a failed update.
/// Legacy runners still receive -1 from update and retain their old fallback.
#[no_mangle]
pub extern "C" fn alera_preview_failure_reason(id: u64) -> i32 {
    REGISTRY.with(|registry| {
        let registry = registry.borrow();
        let Some(surface) = registry.entries.get(&id) else { return FAILED; };
        match surface.worker.status() {
            WorkerStatus::Unavailable(reason) => reason.failure_code(),
            _ => FAILED,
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
    SEARCHES.with(|registry| registry.borrow_mut().sweep());
}

/// Runner is shutting down. Cancel all helpers without waiting on COM.
/// Keep the DLL mapped until process exit; the pipe EOF kills orphan helpers.
#[no_mangle]
pub extern "C" fn alera_preview_close_all() {
    SEARCHES.with(|registry| registry.borrow_mut().entries.clear());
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
        assert_eq!(alera_preview_failure_reason(123456), FAILED);
        alera_preview_close(123456);
        alera_preview_sweep();
    }
    #[test]
    fn invalid_ffi_paths_are_rejected() {
        assert!(unsafe { path_from_raw(std::ptr::null(), 3) }.is_none());
        assert!(unsafe { path_from_raw([65u16, 0].as_ptr(), 2) }.is_none());
    }
}
