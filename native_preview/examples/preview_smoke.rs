//! Opt-in Windows integration smoke; use generated, non-sensitive fixtures.
#[cfg(windows)]
fn main() {
    use alera_native_preview::{probe, PreviewSession, Unavailable};
    use std::{
        path::PathBuf,
        time::{Duration, Instant},
    };
    use windows::{
        core::w,
        Win32::{
            Foundation::RECT,
            UI::WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, DispatchMessageW, GetWindow, PeekMessageW,
                TranslateMessage, GW_CHILD, MSG, PM_REMOVE, WINDOW_EX_STYLE, WS_CLIPCHILDREN,
                WS_POPUP,
            },
        },
    };
    let args: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    assert_eq!(args.len(), 1, "usage: preview_smoke <fixture-directory>");
    let root = &args[0];
    let mut passed = 0;
    for name in ["sample.docx", "sample.xlsx"] {
        let detected = probe(root, &PathBuf::from(name));
        println!("{name}: probe={detected:?}");
        if detected.is_err() {
            continue;
        }
        unsafe {
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("Alera preview smoke"),
                WS_POPUP | WS_CLIPCHILDREN,
                0,
                0,
                640,
                480,
                None,
                None,
                None,
                None,
            )
            .expect("create hidden fixture parent");
            let initial = RECT {
                left: 0,
                top: 0,
                right: 640,
                bottom: 480,
            };
            let result = PreviewSession::open(root, &PathBuf::from(name), hwnd, initial);
            match result {
                Ok(session) => {
                    let deadline = Instant::now() + Duration::from_millis(1500);
                    let mut child = false;
                    while Instant::now() < deadline {
                        let mut msg = MSG::default();
                        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                        child |= GetWindow(hwnd, GW_CHILD).is_ok();
                        if child {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    let resized = session.resize(RECT {
                        left: 0,
                        top: 0,
                        right: 320,
                        bottom: 240,
                    });
                    println!("{name}: DoPreview=ok child={child} resize={resized:?}");
                    drop(session);
                    let unloaded = GetWindow(hwnd, GW_CHILD).is_err();
                    println!("{name}: unloaded={unloaded}");
                    if child && resized.is_ok() && unloaded {
                        passed += 1;
                    }
                }
                Err(reason) => println!("{name}: activation={reason:?}"),
            }
            DestroyWindow(hwnd).expect("destroy fixture parent");
        }
    }
    let unknown = probe(root, &PathBuf::from("sample.alera-no-preview-20261206"));
    println!("unknown association: {unknown:?}");
    assert_eq!(unknown, Err(Unavailable::MissingHandler));
    let marked = probe(root, &PathBuf::from("internet.docx"));
    println!("marked file: {marked:?}");
    assert_eq!(marked, Err(Unavailable::UntrustedSource));
    assert_eq!(
        passed, 2,
        "both document handlers must create a child, resize and unload"
    );
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Windows native preview smoke requires Windows");
    std::process::exit(1);
}
