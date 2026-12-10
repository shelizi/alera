//! Windows platform dictation, using the installed system recognizer.
use std::{io, sync::atomic::AtomicBool};

pub(super) fn supported() -> bool { cfg!(windows) }

pub(super) fn probe(locale: Option<&str>, cancelled: &AtomicBool) -> io::Result<()> {
    run(locale, None, 15, cancelled).and_then(|reply| {
        if reply == "OK" { Ok(()) } else { Err(io::Error::other("System recognition unavailable")) }
    })
}

pub(super) fn transcribe(
    locale: Option<&str>, mut pcm: Vec<i16>, timeout: u64, cancelled: &AtomicBool,
) -> io::Result<String> {
    if pcm.is_empty() || pcm.len() > 16_000 * 120 {
        pcm.fill(0);
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Invalid recording"));
    }
    let mut bytes = Vec::with_capacity(pcm.len() * 2);
    for sample in &pcm { bytes.extend_from_slice(&sample.to_le_bytes()); }
    pcm.fill(0);
    run(locale, Some(bytes), timeout.clamp(5, 300), cancelled)
}

#[cfg(not(windows))]
fn run(_: Option<&str>, mut bytes: Option<Vec<u8>>, _: u64, _: &AtomicBool) -> io::Result<String> {
    if let Some(bytes) = &mut bytes { bytes.fill(0); }
    Err(io::Error::new(io::ErrorKind::Unsupported, "System recognition is unavailable on this platform"))
}

#[cfg(windows)]
fn run(locale: Option<&str>, mut bytes: Option<Vec<u8>>, timeout: u64, cancelled: &AtomicBool) -> io::Result<String> {
    use std::{
        io::{Read, Write},
        os::windows::process::CommandExt,
        process::{Command, Stdio},
        sync::atomic::Ordering,
        thread,
        time::{Duration, Instant},
    };
    const MAX_REPLY: u64 = 65536;
    const SCRIPT: &str = include_str!("native_system_dictation.ps1");
    let clear = |bytes: &mut Option<Vec<u8>>| { if let Some(bytes) = bytes { bytes.fill(0); } };
    if cancelled.load(Ordering::Acquire) {
        clear(&mut bytes);
        return Err(io::Error::new(io::ErrorKind::Interrupted, "Dictation cancelled"));
    }
    let Some(root) = std::env::var_os("SystemRoot") else {
        clear(&mut bytes);
        return Err(io::Error::other("Windows system speech service unavailable"));
    };
    let exe = std::path::PathBuf::from(root).join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let mut child = match Command::new(exe)
        .creation_flags(0x08000000)
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("ALERA_SYSTEM_SPEECH_LOCALE", locale.unwrap_or(""))
        .env("ALERA_SYSTEM_SPEECH_MODE", if bytes.is_some() { "transcribe" } else { "probe" })
        .stdin(if bytes.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
    {
        Ok(child) => child,
        Err(_) => {
            clear(&mut bytes);
            return Err(io::Error::other("Windows system speech service unavailable"));
        }
    };
    let stdout = child.stdout.take().expect("piped stdout");
    let reader = thread::spawn(move || {
        let mut reply = Vec::new();
        stdout.take(MAX_REPLY + 1).read_to_end(&mut reply).map(|_| reply)
    });
    let writer = bytes.map(|mut bytes| {
        let mut stdin = child.stdin.take().expect("piped stdin");
        thread::spawn(move || {
            let result = stdin.write_all(&bytes);
            bytes.fill(0);
            result
        })
    });
    let started = Instant::now();
    let status = loop {
        if cancelled.load(Ordering::Acquire) || started.elapsed() >= Duration::from_secs(timeout) {
            let _ = child.kill();
            let _ = child.wait();
            break Err(io::Error::new(if cancelled.load(Ordering::Acquire) { io::ErrorKind::Interrupted } else { io::ErrorKind::TimedOut }, "System recognition cancelled or timed out"));
        }
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => thread::sleep(Duration::from_millis(40)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(error);
            }
        }
    };
    let wrote = writer.map(|worker| worker.join().is_ok_and(|r| r.is_ok())).unwrap_or(true);
    let reply = reader.join().map_err(|_| io::Error::other("System recognition output unavailable"))??;
    let status = status?;
    if cancelled.load(Ordering::Acquire) { return Err(io::Error::new(io::ErrorKind::Interrupted, "Dictation cancelled")); }
    if !status.success() {
        return Err(io::Error::other(match status.code() {
            Some(2) => "No Windows speech recognizer is installed for this language.",
            Some(3) => "No speech detected.",
            _ => "Windows system recognition failed.",
        }));
    }
    if !wrote || reply.len() as u64 > MAX_REPLY { return Err(io::Error::other("Invalid system recognition reply")); }
    let text = String::from_utf8(reply).map_err(|_| io::Error::other("Invalid system recognition text"))?;
    let text = text.trim();
    if text.is_empty() || text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) {
        return Err(io::Error::other("Invalid system recognition text"));
    }
    Ok(text.to_owned())
}
