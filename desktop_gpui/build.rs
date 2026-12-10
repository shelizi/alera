// The Native workbench composes a large GPUI element tree on the Windows UI
// thread. Windows' default 1 MiB main-thread stack can overflow while GPUI
// constructs the first frame even though the application compiles correctly.
// Reserve stack address space; this does not commit physical RAM until used.
fn main() {
    println!("cargo:rerun-if-env-changed=GHOSTTY_VT_LIB_DIR");
    if std::env::var_os("CARGO_FEATURE_GHOSTTY_VT_EXPERIMENT").is_some() {
        let dir = std::env::var("GHOSTTY_VT_LIB_DIR")
            .expect("ghostty-vt-experiment requires GHOSTTY_VT_LIB_DIR pointing to the 1.0.2 SDK lib directory");
        println!("cargo:rustc-link-search=native={dir}");
    }
    // Native i18n uses hand-maintained menus as well as generated UI labels.
    println!("cargo:rerun-if-changed=locales");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // Classic keeps the canonical desktop icon in windows/runner/resources.
        // Embedding the exact same .ico avoids the generic Rust/GPUI icon in
        // Explorer, taskbar, window switcher and a renamed AleraNative.exe.
        // GPUI's Windows backend explicitly loads icon resource ID 1; the
        // .rc must use that ID rather than Classic's own IDI_APP_ICON=101.
        // Keep Native's distinct AppUserModelID; icon parity does not merge
        // the two editions' shortcut or instance identities.
        println!("cargo:rerun-if-changed=native_app_icon.rc");
        println!("cargo:rerun-if-changed=../windows/runner/resources/app_icon.ico");
        embed_resource::compile("native_app_icon.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("Failed to embed Alera Classic icon in Native Windows executable");

        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            println!("cargo:rustc-link-arg-bin=alera-gpui-desktop=/STACK:8388608");
            // Native UI smoke examples run the same GPUI element tree and
            // regex machinery on their main thread. Match the app's stack
            // reserve so Debug fixtures exercise the production UI contract.
            println!("cargo:rustc-link-arg-examples=/STACK:8388608");
        }
    }
}
