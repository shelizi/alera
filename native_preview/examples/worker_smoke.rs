//! Opt-in cross-process smoke with real Office handlers and fault-injection
//! modes in this example only. Production worker has no test-mode bypass.
#[cfg(windows)]
fn main() {
    use alera_native_preview::{
        dispatch_worker, PreviewAnchor, PreviewRequest, PreviewSize, PreviewWorker,
        Unavailable, WorkerStatus, WORKER_FLAG,
    };
    use std::{path::{Path, PathBuf}, time::{Duration, Instant}};
    use windows::{core::w, Win32::{
        Foundation::{HWND, RECT},
        UI::{
            HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, DispatchMessageW, GetClientRect, GetWindow,
                GetWindowThreadProcessId, PeekMessageW, TranslateMessage, GW_CHILD, MSG,
                PM_REMOVE, WINDOW_EX_STYLE, WS_CLIPCHILDREN, WS_POPUP,
            },
        },
    }};

    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|arg| arg == WORKER_FLAG) {
        match args.last().and_then(|arg| Path::new(arg).extension()).and_then(|ext| ext.to_str()) {
            Some("qa-hang") => {
                // A large-document hint cannot override a fixed caller
                // deadline or prevent prompt cancellation during activation.
                use std::io::Write;
                println!("SOURCE_SIZE 67108864");
                std::io::stdout().flush().unwrap();
                std::thread::sleep(Duration::from_secs(60));
                std::process::exit(1);
            }
            Some("qa-exit") => std::process::exit(7),
            Some("qa-resize-hang") => {
                // A handler that starts but never acknowledges resize.
                use std::io::Write;
                println!("READY");
                std::io::stdout().flush().unwrap();
                std::thread::sleep(Duration::from_secs(60));
                std::process::exit(1);
            }
            _ => std::process::exit(dispatch_worker(args).unwrap_or(2)),
        }
    }
    assert_eq!(args.len(), 1, "usage: worker_smoke <fixture-directory>");
    let root = std::fs::canonicalize(PathBuf::from(&args[0])).unwrap();
    let exe = std::env::current_exe().unwrap();
    let initial = PreviewSize { width: 480, height: 320 };
    let resized = PreviewSize { width: 320, height: 240 };

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let parent = unsafe {
        CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("Alera preview worker smoke"),
            WS_POPUP | WS_CLIPCHILDREN, 0, 0, 640, 480, None, None, None, None)
    }.unwrap();
    struct Parent(HWND);
    impl Drop for Parent {
        fn drop(&mut self) { unsafe { let _ = DestroyWindow(self.0); } }
    }
    let _parent = Parent(parent);
    let rect = |s: PreviewSize| RECT { left: 20, top: 20, right: 20+s.width, bottom: 20+s.height };
    let mut anchor = unsafe { PreviewAnchor::new(parent) }.unwrap();
    assert_eq!(anchor.position(rect(initial)), Ok(initial));
    let anchor_hwnd = HWND(anchor.handle() as *mut _);
    let request = |name: &str| PreviewRequest {
        executable: exe.clone(), root: root.clone(), path: PathBuf::from(name),
        anchor: anchor_hwnd.0 as usize, size: initial,
    };
    fn pump() {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    fn until(timeout: Duration, mut done: impl FnMut() -> bool) -> usize {
        let deadline = Instant::now() + timeout;
        let mut ticks = 0;
        while Instant::now() < deadline {
            pump();
            ticks += 1;
            if done() { return ticks; }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("deadline exceeded");
    }
    let mut documents = vec!["sample.docx", "sample.xlsx"];
    if root.join("large.docx").is_file() { documents.push("large.docx"); }
    for name in documents {
        anchor.hide();
        anchor.position(rect(initial)).unwrap();
        let start = Instant::now();
        let bytes = std::fs::metadata(root.join(name)).unwrap().len();
        let worker = PreviewWorker::start(request(name)).unwrap();
        let ticks = until(alera_native_preview::document_open_timeout(bytes) + Duration::from_secs(5), || worker.status() != WorkerStatus::Loading);
        assert_eq!(worker.status(), WorkerStatus::Ready, "{name}");
        println!("{name}: {} bytes; native activation in {} ms; budget={}s", bytes,
            start.elapsed().as_millis(), alera_native_preview::document_open_timeout(bytes).as_secs());
        let host = unsafe { GetWindow(anchor_hwnd, GW_CHILD) }.unwrap();
        let mut worker_pid = 0;
        unsafe { GetWindowThreadProcessId(host, Some(&mut worker_pid)); }
        assert_ne!(worker_pid, std::process::id(), "preview must be in another process");
        assert!(unsafe { GetWindow(host, GW_CHILD) }.is_ok(), "Office child missing");
        anchor.show();
        // Rapid resizing coalesces to the last desired size.
        for width in 321..421 {
            worker.resize(PreviewSize { width, height: 240 }).unwrap();
        }
        anchor.position(rect(resized)).unwrap();
        worker.resize(resized).unwrap();
        until(Duration::from_secs(6), || worker.applied_size() == Some(resized));
        let mut client = RECT::default();
        unsafe { GetClientRect(host, &mut client) }.unwrap();
        assert_eq!((client.right, client.bottom), (resized.width, resized.height));
        anchor.hide();
        worker.close();
        until(Duration::from_secs(4), || worker.status() == WorkerStatus::Closed);
        assert!(unsafe { GetWindow(anchor_hwnd, GW_CHILD) }.is_err(), "stale native window");
        println!("{name}: separate process, child HWND, coalesced resize, hide/close, no stale child; pump ticks={ticks}");
    }
    for (name, expected) in [
        ("sample.alera-no-preview-20261206", Unavailable::MissingHandler),
        ("internet.docx", Unavailable::UntrustedSource),
        (".hg/protected.docx", Unavailable::UntrustedSource),
        ("missing.docx", Unavailable::InvalidSource),
        ("stub.qa-exit", Unavailable::WorkerExited),
    ] {
        let worker = PreviewWorker::start(request(name)).unwrap();
        until(Duration::from_secs(25), || worker.status() != WorkerStatus::Loading);
        assert_eq!(worker.status(), WorkerStatus::Unavailable(expected), "{name}");
        assert!(unsafe { GetWindow(anchor_hwnd, GW_CHILD) }.is_err());
        println!("{name}: fallback={expected:?}");
    }
    let started = Instant::now();
    let worker = PreviewWorker::start_with_timeout(request("stub.qa-hang"), Duration::from_millis(250)).unwrap();
    let ticks = until(Duration::from_secs(4), || worker.status() != WorkerStatus::Loading);
    assert_eq!(worker.status(), WorkerStatus::Unavailable(Unavailable::WorkerTimeout));
    assert!(ticks > 5, "UI loop must continue pumping");
    println!("blocked activation: timeout and reaped in {} ms; pump ticks={ticks}", started.elapsed().as_millis());
    let worker = PreviewWorker::start(request("stub.qa-hang")).unwrap();
    until(Duration::from_secs(1), || {
        // Give the supervisor time to start the child before cancelling.
        std::thread::sleep(Duration::from_millis(50));
        true
    });
    let started = Instant::now();
    worker.close();
    until(Duration::from_secs(4), || worker.status() == WorkerStatus::Closed);
    println!("cancel while loading: closed/reaped in {} ms", started.elapsed().as_millis());
    assert!(unsafe { GetWindow(anchor_hwnd, GW_CHILD) }.is_err());
    let worker = PreviewWorker::start(request("stub.qa-resize-hang")).unwrap();
    until(Duration::from_secs(5), || worker.status() == WorkerStatus::Ready);
    worker.resize(resized).unwrap();
    let started = Instant::now();
    let ticks = until(Duration::from_secs(5), || worker.status() != WorkerStatus::Ready);
    assert_eq!(worker.status(), WorkerStatus::Unavailable(Unavailable::WorkerTimeout));
    assert!(ticks > 5);
    println!("blocked resize: timeout and reaped in {} ms; pump ticks={ticks}", started.elapsed().as_millis());
    println!("PASS: cross-process native preview and fallback smoke");
}
#[cfg(not(windows))]
fn main() { std::process::exit(2); }
