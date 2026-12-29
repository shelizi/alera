use std::path::PathBuf;

#[path = "build_git_watch.rs"]
mod build_git_watch;

fn main() {
    println!("cargo:rerun-if-env-changed=ALERA_BUILD_COMMIT");
    println!("cargo:rerun-if-env-changed=ALERA_BUILD_VERSION");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        // The terminal-host actor owns deeply nested async futures; match the
        // stack reservation it receives by default on Unix hosts.
        println!("cargo:rustc-link-arg-bin=alera=/STACK:8388608");
    }

    let commit = std::env::var("ALERA_BUILD_COMMIT")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(checked_out_commit)
        .unwrap_or_else(|| "unknown".to_string());
    println!("cargo:rustc-env=ALERA_BUILD_COMMIT={commit}");

    if let Ok(version) = std::env::var("ALERA_BUILD_VERSION") {
        if !version.trim().is_empty() {
            println!("cargo:rustc-env=ALERA_BUILD_VERSION={version}");
        }
    }
}

fn checked_out_commit() -> Option<String> {
    let directory = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR")?);
    for path in build_git_watch::git_paths_to_watch(&directory) {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    build_git_watch::git_commit(&directory)
}
