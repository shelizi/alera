// Small x64 Final-Link fixture. This is NOT the Alera application.
// It exercises the same SDK import library and side-by-side Windows loader.
#[link(name = "ghostty-vt")]
extern "C" {
    fn ghostty_version() -> *const std::ffi::c_char;
}

fn main() {
    let raw = unsafe { ghostty_version() };
    assert!(!raw.is_null(), "Ghostty version pointer was null");
    let version = unsafe { std::ffi::CStr::from_ptr(raw) }.to_str().unwrap();
    assert_eq!(version, "1.0.2");
    println!("GHOSTTY_FINAL_LINK_FIXTURE_OK {version}");
}
