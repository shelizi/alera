//! Native app logs and the exact Classic ZIP writer. Keep log events structured
//! and intentionally free of workspace paths, prompts, terminal text and tokens.
use std::{io::{self, Write}, path::{Path, PathBuf}, sync::{Mutex, OnceLock, atomic::{AtomicU8, Ordering}}};

#[path = "../../rust/src/api/diagnostics.rs"]
mod archive;
#[path = "../../rust/alera-cli/src/terminal_host/diagnostics/rotating_writer.rs"]
mod rotating_writer;

pub(super) use alera_gpui_desktop::native_settings::DiagnosticsLogLevel as Level;
use rotating_writer::{RotatingFileWriter, DEFAULT_MAX_BYTES, DEFAULT_MAX_FILES};

static LOG_DIRECTORY: OnceLock<PathBuf> = OnceLock::new();
static WRITER: OnceLock<Mutex<RotatingFileWriter>> = OnceLock::new();
static LEVEL: AtomicU8 = AtomicU8::new(Level::Info as u8);

pub(super) fn set_level(level: Level) {
    LEVEL.store(level as u8, Ordering::Release);
}

pub(super) fn init(directory: PathBuf, level: Level) {
    set_level(level);
    if std::fs::create_dir_all(&directory).is_err() { return; }
    let _ = LOG_DIRECTORY.set(directory.clone());
    let _ = WRITER.set(Mutex::new(RotatingFileWriter::new(
        directory, "app", DEFAULT_MAX_BYTES, DEFAULT_MAX_FILES,
    )));
}

pub(super) fn log_directory() -> Option<&'static Path> {
    LOG_DIRECTORY.get().map(PathBuf::as_path)
}

// The shared rotating writer's failure hook. Do not include private paths.
fn startup_event(_: &Path, _: &str, _: &str, _: &str) {
    eprintln!("Alera Native: diagnostic log write failed");
}

fn enabled(level: Level, threshold: u8) -> bool {
    level as u8 <= threshold
}

pub(super) fn record(level: Level, event: &'static str) {
    if !enabled(level, LEVEL.load(Ordering::Acquire)) { return; }
    let Some(Ok(mut writer)) = WRITER.get().map(Mutex::lock) else { return; };
    let line = serde_json::json!({
        "ts": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        "level": match level { Level::Error => "ERROR", Level::Warning => "WARN", Level::Info => "INFO", Level::Debug => "DEBUG" },
        "source": "app", "logger": "alera.gpui", "msg": event,
    });
    if let Err(error) = writer.write_all(format!("{line}\n").as_bytes()).and_then(|_| writer.flush()) {
        writer.report_write_failure(&error);
    } else { writer.clear_write_failure(); }
}

/// Emit a structured failure line with bounded error kind and elapsed time.
/// Never include workspace paths, prompts, tokens or raw OS diagnostics.
pub(super) fn record_error(level: Level, event: &'static str, error_kind: &str, elapsed_ms: u64) {
    if !enabled(level, LEVEL.load(Ordering::Acquire)) { return; }
    let Some(Ok(mut writer)) = WRITER.get().map(Mutex::lock) else { return; };
    let line = serde_json::json!({
        "ts": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        "level": match level { Level::Error => "ERROR", Level::Warning => "WARN", Level::Info => "INFO", Level::Debug => "DEBUG" },
        "source": "app", "logger": "alera.gpui", "msg": event,
        "errorKind": error_kind,
        "elapsedMs": elapsed_ms,
    });
    if let Err(error) = writer.write_all(format!("{line}\n").as_bytes()).and_then(|_| writer.flush()) {
        writer.report_write_failure(&error);
    } else { writer.clear_write_failure(); }
}

/// Emit a line of counts. The names are fixed words, never data.
pub(super) fn record_counts(level: Level, event: &'static str, counts: &[(&'static str, u64)]) {
    if !enabled(level, LEVEL.load(Ordering::Acquire)) { return; }
    let Some(Ok(mut writer)) = WRITER.get().map(Mutex::lock) else { return; };
    let mut line = serde_json::json!({
        "ts": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        "level": match level { Level::Error => "ERROR", Level::Warning => "WARN", Level::Info => "INFO", Level::Debug => "DEBUG" },
        "source": "app", "logger": "alera.gpui", "msg": event,
    });
    for (name, count) in counts {
        line[*name] = (*count).into();
    }
    if let Err(error) = writer.write_all(format!("{line}\n").as_bytes()).and_then(|_| writer.flush()) {
        writer.report_write_failure(&error);
    } else { writer.clear_write_failure(); }
}

pub(super) fn open_log_folder(directory: &Path) -> io::Result<()> {
    if !directory.is_absolute() { return Err(io::Error::other("Invalid logs directory")); }
    std::fs::create_dir_all(directory)?;
    #[cfg(windows)]
    let program = std::env::var_os("SystemRoot").map(PathBuf::from)
        .ok_or_else(|| io::Error::other("Windows directory unavailable"))?.join("explorer.exe");
    #[cfg(target_os = "macos")]
    let program = PathBuf::from("/usr/bin/open");
    #[cfg(all(unix, not(target_os = "macos")))]
    let program = PathBuf::from("xdg-open");
    let mut command = alera_core::child_process::windowless_command(program);
    alera_core::executable_search::for_user_command(&mut command);
    command.arg(directory)
        .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null()).spawn().map(|_| ())
}

pub(super) fn export(
    destination: &Path,
    app_logs: Option<&Path>,
    runtime_logs: Option<&Path>,
    runtime: serde_json::Value,
) -> Result<PathBuf, String> {
    if !destination.is_absolute() || !destination.is_dir() {
        return Err("Choose an existing destination folder.".into());
    }
    let name = format!("alera-diagnostics-{}-{}.zip",
        chrono::Utc::now().format("%Y%m%dT%H%M%SZ"), uuid::Uuid::new_v4().simple());
    let output = destination.join(name);
    let mut runtime = runtime.as_object().cloned().unwrap_or_default();
    runtime.insert("reachable".into(), serde_json::json!(runtime.get("version").is_some_and(|v| v.is_string())));
    let metadata = serde_json::json!({
        "collectedAt": chrono::Utc::now().to_rfc3339(),
        "app": {"version": env!("CARGO_PKG_VERSION"), "flavor":"gpui"},
        "platform": {"operatingSystem": std::env::consts::OS, "architecture":std::env::consts::ARCH},
        "runtime": runtime
    });
    let path_text = |path: &Path| path.to_str().map(str::to_owned)
        .ok_or_else(|| "Log or destination path is not UTF-8.".to_owned());
    archive::write_diagnostics_bundle(
        path_text(&output)?,
        serde_json::to_string_pretty(&metadata).map_err(|_| "Invalid diagnostic metadata")?,
        app_logs.map(path_text).transpose()?,
        runtime_logs.map(path_text).transpose()?,
    )?;
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn diagnostics_level_filter_matches_classic() {
        assert!(enabled(Level::Error, Level::Error as u8));
        assert!(!enabled(Level::Warning, Level::Error as u8));
        assert!(!enabled(Level::Debug, Level::Info as u8));
        assert!(enabled(Level::Warning, Level::Info as u8));
        assert!(enabled(Level::Debug, Level::Debug as u8));
    }

    #[test]
    fn diagnostics_export_uses_classic_zip_layout() {
        let root = tempfile::tempdir().unwrap();
        let app = root.path().join("app");
        let runtime = root.path().join("runtime");
        std::fs::create_dir(&app).unwrap();
        std::fs::create_dir(&runtime).unwrap();
        std::fs::write(app.join("app.log"), "app event\n").unwrap();
        std::fs::write(runtime.join("runtime.log"), "runtime event\n").unwrap();
        std::fs::write(runtime.join("host.json"), "NOT A LOG").unwrap();
        let output = export(root.path(), Some(&app), Some(&runtime), serde_json::json!({"version":"test"})).unwrap();
        let mut zip = zip::ZipArchive::new(std::fs::File::open(output).unwrap()).unwrap();
        assert_eq!(zip.len(), 3);
        assert!(zip.by_name("app/app.log").is_ok());
        assert!(zip.by_name("runtime/runtime.log").is_ok());
        assert!(zip.by_name("meta.json").is_ok());
        assert!(zip.by_name("runtime/host.json").is_err());
    }
}
