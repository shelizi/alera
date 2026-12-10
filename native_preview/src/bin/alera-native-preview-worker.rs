#[cfg(windows)]
fn main() {
    std::process::exit(alera_native_preview::dispatch_worker(std::env::args_os().skip(1)).unwrap_or(2));
}
#[cfg(not(windows))]
fn main() { std::process::exit(2); }
