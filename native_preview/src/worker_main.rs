//! STA message pump for the isolated document preview process.
use crate::{PreviewSession, PreviewSize, Unavailable, WORKER_FLAG};
use std::{ffi::OsString, io::{BufRead, Write}, path::PathBuf, sync::mpsc, thread, time::Duration};
use windows::{core::w, Win32::{
    Foundation::{HWND, RECT},
    UI::{
        HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
        WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, DispatchMessageW, GetWindowThreadProcessId,
            IsWindow, PeekMessageW, SetWindowPos, TranslateMessage, MSG, PM_REMOVE,
            SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, WINDOW_EX_STYLE,
            WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
        },
    },
}};

/// Dispatch before starting the normal desktop UI. The argument is internal.
/// When this is not a worker, the desktop UI starts next, so this is also where
/// it is prepared to show native children.
pub fn dispatch_worker(args: impl IntoIterator<Item = OsString>) -> Option<i32> {
    let mut args = args.into_iter();
    let Some(flag) = args.next() else {
        crate::host_window::request_windowed_composition();
        return None;
    };
    if flag == crate::document_search::SEARCH_FLAG {
        return Some(crate::document_search::run_worker(&args.collect::<Vec<_>>()));
    }
    if flag == crate::document_navigation::NAVIGATION_FLAG {
        return Some(crate::document_navigation::run_worker(&args.collect::<Vec<_>>()));
    }
    if flag != WORKER_FLAG {
        crate::host_window::request_windowed_composition();
        return None;
    }
    let args: Vec<_> = args.collect();
    match run(&args) {
        Ok(()) => Some(0),
        Err(reason) => { reply(&format!("ERROR {reason:?}")); Some(1) }
    }
}

fn reply(text: &str) {
    let mut out = std::io::stdout().lock();
    if writeln!(out, "{text}").and_then(|_| out.flush()).is_err() {
        std::process::exit(1);
    }
}

fn run(args: &[OsString]) -> Result<(), Unavailable> {
    if args.len() != 6 { return Err(Unavailable::InvalidSource); }
    let number = |i: usize| args[i].to_str().ok_or(Unavailable::InvalidViewport);
    let anchor = number(0)?.parse::<usize>().map_err(|_| Unavailable::InvalidViewport)?;
    let pid = number(1)?.parse::<u32>().map_err(|_| Unavailable::InvalidViewport)?;
    let size = PreviewSize {
        width: number(2)?.parse().map_err(|_| Unavailable::InvalidViewport)?,
        height: number(3)?.parse().map_err(|_| Unavailable::InvalidViewport)?,
    };
    let root = PathBuf::from(&args[4]);
    let path = PathBuf::from(&args[5]);
    let parent = HWND(anchor as *mut _);
    if !size.valid() || !root.is_absolute() || pid == 0 { return Err(Unavailable::InvalidViewport); }
    unsafe {
        let mut actual_pid = 0;
        if !IsWindow(Some(parent)).as_bool() ||
            GetWindowThreadProcessId(parent, Some(&mut actual_pid)) == 0 || actual_pid != pid {
            return Err(Unavailable::InvalidViewport);
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // Start before any COM activation. EOF means the owner has gone away;
    // even if the STA is blocked, exit only this dedicated preview helper.
    let (tx, rx) = mpsc::sync_channel::<String>(4);
    thread::Builder::new().name("preview-commands".into()).spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break; };
            if line.len() > 256 || tx.send(line).is_err() { break; }
        }
        std::process::exit(0);
    }).map_err(|_| Unavailable::ActivationFailed)?;

    let host = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0), w!("STATIC"), w!("Alera isolated preview"),
            WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS, 0, 0, size.width, size.height,
            Some(parent), None, None, None,
        )
    }.map_err(|_| Unavailable::InvalidViewport)?;
    struct Host(HWND);
    impl Drop for Host {
        fn drop(&mut self) { unsafe { let _ = DestroyWindow(self.0); } }
    }
    let owned_host = Host(host);
    let rect = |s: PreviewSize| RECT { left: 0, top: 0, right: s.width, bottom: s.height };
    let session = unsafe {
        PreviewSession::open_reporting_size(&root, &path, host, rect(size),
            |bytes| reply(&format!("SOURCE_SIZE {bytes}")))
    }?;
    unsafe {
        SetWindowPos(host, None, 0, 0, size.width, size.height,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW)
            .map_err(|_| Unavailable::InvalidViewport)?;
    }
    // The editor's own anchor is hidden until its supervisor receives READY.
    reply("READY");
    loop {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if !IsWindow(Some(parent)).as_bool() { break; }
        }
        match rx.recv_timeout(Duration::from_millis(12)) {
            Ok(line) if line == "CLOSE" => break,
            Ok(line) => {
                let mut fields = line.split_ascii_whitespace();
                let (Some("SIZE"), Some(id), Some(w), Some(h), None) =
                    (fields.next(), fields.next(), fields.next(), fields.next(), fields.next())
                else { return Err(Unavailable::InvalidViewport); };
                let id: u64 = id.parse().map_err(|_| Unavailable::InvalidViewport)?;
                let next = PreviewSize {
                    width: w.parse().map_err(|_| Unavailable::InvalidViewport)?,
                    height: h.parse().map_err(|_| Unavailable::InvalidViewport)?,
                };
                if !next.valid() { return Err(Unavailable::InvalidViewport); }
                unsafe {
                    SetWindowPos(host, None, 0, 0, next.width, next.height,
                        SWP_NOACTIVATE | SWP_NOZORDER).map_err(|_| Unavailable::InvalidViewport)?;
                }
                session.resize(rect(next))?;
                reply(&format!("OK {id}"));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => (),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    drop(session);
    drop(owned_host);
    reply("CLOSED");
    Ok(())
}
