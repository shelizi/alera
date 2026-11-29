//! Safe user-initiated external application launch for existing workspace files.
//! Never invoke cmd /c, PowerShell, a shell string or write a Git Blob to disk.
use std::path::{Component, Path, PathBuf};

pub fn checked_workspace_file(root: &Path, relative: &Path) -> Result<PathBuf, String> {
    if relative.components().next().is_none()
        || !relative
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return Err("Unsafe relative path for external application".into());
    }
    let root = dunce::canonicalize(root).map_err(|e| e.to_string())?;
    let target = dunce::canonicalize(root.join(relative))
        .map_err(|e| format!("File does not exist or cannot be accessed: {e}"))?;
    if !target.starts_with(&root) || !target.is_file() {
        return Err(
            "External application target is outside workspace or not a regular file".into(),
        );
    }
    Ok(target)
}

pub fn launch_external_file(root: &Path, relative: &Path) -> Result<(), String> {
    let target = checked_workspace_file(root, relative)?;
    if let Some(executable) =
        std::env::var_os("ALERA_EXTERNAL_EDITOR").filter(|value| !value.is_empty())
    {
        std::process::Command::new(executable)
            .arg(&target)
            .spawn()
            .map_err(|e| format!("Configured external editor failed to launch: {e}"))?;
        return Ok(());
    }

    launch_os_registered_application(&target)
}

/// Classic's "Open with Default Application" bypasses the separately
/// configured external editor and always uses the OS file association.
pub fn launch_default_application_file(root: &Path, relative: &Path) -> Result<(), String> {
    let target = checked_workspace_file(root, relative)?;
    launch_os_registered_application(&target)
}

fn launch_os_registered_application(target: &Path) -> Result<(), String> {
    // With no configured editor, use the OS-registered application for this
    // exact file path. FFI arguments are separate strings; no shell parsing.
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "shell32")]
        unsafe extern "system" {
            fn ShellExecuteW(
                hwnd: isize,
                operation: *const u16,
                file: *const u16,
                parameters: *const u16,
                directory: *const u16,
                show: i32,
            ) -> isize;
        }
        let wide = |text: &std::ffi::OsStr| text.encode_wide().chain(Some(0)).collect::<Vec<u16>>();
        let open = wide(std::ffi::OsStr::new("open"));
        let path = wide(target.as_os_str());
        let result = unsafe {
            ShellExecuteW(
                0,
                open.as_ptr(),
                path.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            )
        };
        if result <= 32 {
            return Err(format!("Windows has no registered application for this file (ShellExecute code {result}); configure ALERA_EXTERNAL_EDITOR"));
        }
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&target)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(&target)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// The MCP Host only permits explicit Zed or VS Code selection. Prepare a
/// separate argument vector; never accept an executable from MCP arguments,
/// use a shell string, or fall back to an unrelated installed editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpExternalEditorLaunch {
    pub editor: &'static str,
    pub target: PathBuf,
    pub leading_arguments: &'static [&'static str],
    pub file_argument: String,
}

pub fn prepare_mcp_external_editor_launch(
    root: &Path,
    relative: &Path,
    editor: &str,
    line: Option<u64>,
    column: Option<u64>,
) -> Result<McpExternalEditorLaunch, String> {
    let (editor, leading_arguments) = match editor {
        "zed" => ("zed", &[][..]),
        "vscode" => ("vscode", &["--goto"][..]),
        _ => return Err("Unsupported MCP external editor".into()),
    };
    if line.is_some_and(|value| !(1..=1_000_000_000).contains(&value))
        || column.is_some_and(|value| !(1..=1_000_000_000).contains(&value))
        || (column.is_some() && line.is_none())
    {
        return Err("External editor position must be a valid 1-based line/column".into());
    }
    let target = checked_workspace_file(root, relative)?;
    let mut file_argument = target
        .to_str()
        .ok_or("External editor cannot open a non-Unicode path")?
        .to_owned();
    if let Some(line) = line {
        file_argument.push_str(&format!(":{line}"));
        if let Some(column) = column {
            file_argument.push_str(&format!(":{column}"));
        }
    }
    Ok(McpExternalEditorLaunch {
        editor,
        target,
        leading_arguments,
        file_argument,
    })
}

fn mcp_external_editor_candidates(editor: &str) -> Vec<PathBuf> {
    let mut candidates = match editor {
        "zed" => vec![PathBuf::from(if cfg!(target_os = "windows") {
            "zed.exe"
        } else {
            "zed"
        })],
        // A Windows PATH "code" command can resolve to a .cmd script. Prefer
        // a direct .exe and use guarded .cmd fallbacks only below.
        "vscode" => vec![PathBuf::from(if cfg!(target_os = "windows") {
            "Code.exe"
        } else {
            "code"
        })],
        _ => Vec::new(),
    };
    #[cfg(target_os = "windows")]
    if editor == "vscode" {
        if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
            candidates.push(PathBuf::from(&dir).join("Programs/Microsoft VS Code/Code.exe"));
            candidates.push(PathBuf::from(dir).join("Programs/Microsoft VS Code/bin/code.cmd"));
        }
        if let Some(dir) = std::env::var_os("ProgramFiles") {
            candidates.push(PathBuf::from(dir).join("Microsoft VS Code/Code.exe"));
        }
        if let Some(dir) = std::env::var_os("ProgramFiles(x86)") {
            candidates.push(PathBuf::from(dir).join("Microsoft VS Code/Code.exe"));
        }
        // Classic's command registry also supports code.cmd on Windows.
        candidates.push(PathBuf::from("code.cmd"));
    }
    #[cfg(target_os = "macos")]
    {
        if editor == "zed" {
            candidates.push(PathBuf::from("/Applications/Zed.app/Contents/MacOS/cli"));
        } else if editor == "vscode" {
            candidates.push(PathBuf::from(
                "/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code",
            ));
        }
    }
    candidates
}

/// Resolve a fixed executable name only from absolute PATH directories, never
/// from the caller's working tree or an empty/relative PATH segment. Windows
/// CreateProcess otherwise may select an attacker-controlled local Code.exe.
fn resolve_editor_candidate_from_paths(
    candidate: &Path,
    directories: &[PathBuf],
) -> Option<PathBuf> {
    if candidate.is_absolute() {
        return candidate.is_file().then(|| candidate.to_path_buf());
    }
    if candidate.components().count() != 1 {
        return None;
    }
    directories
        .iter()
        .filter(|directory| directory.is_absolute())
        .map(|directory| directory.join(candidate))
        .find(|file| file.is_file())
}

fn resolve_editor_candidate(candidate: &Path) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")
        .map(|raw| std::env::split_paths(&raw).collect::<Vec<_>>())
        .unwrap_or_default();
    resolve_editor_candidate_from_paths(candidate, &paths)
}

/// A successful spawn is the earliest true external-editor acknowledgment.
/// Native does not invent an Alera tab or silently switch to OS-default apps.
pub fn launch_mcp_external_editor(
    root: &Path,
    relative: &Path,
    editor: &str,
    line: Option<u64>,
    column: Option<u64>,
) -> Result<(), String> {
    let spec = prepare_mcp_external_editor_launch(root, relative, editor, line, column)?;
    for candidate in mcp_external_editor_candidates(spec.editor) {
        let Some(executable) = resolve_editor_candidate(&candidate) else {
            continue;
        };
        // Reject Windows shell-metacharacter filenames before attempting a
        // batch launcher. Native executables are preferred and unrestricted.
        #[cfg(target_os = "windows")]
        if executable.extension().and_then(|ext| ext.to_str()) == Some("cmd")
            && spec.file_argument.chars().any(|ch| {
                matches!(
                    ch,
                    '&' | '|' | '<' | '>' | '^' | '%' | '!' | '"' | '\r' | '\n'
                )
            })
        {
            continue;
        }
        let mut command = std::process::Command::new(&executable);
        command
            .args(spec.leading_arguments)
            .arg(&spec.file_argument)
            .current_dir(root)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        match command.spawn() {
            Ok(_) => return Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(format!(
                    "External editor {} could not be launched: {error}",
                    spec.editor
                ))
            }
        }
    }
    Err(format!(
        "Requested external editor {} is not installed or on PATH",
        spec.editor
    ))
}

/// A local, user-initiated directory launch is deliberately separate from
/// the exact-file MCP contract. Only the reviewed Classic editor registry
/// may supply an executable, and the complete workspace path is one argv.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceExternalEditorLaunch {
    pub editor: &'static str,
    pub executable: PathBuf,
    pub workspace: PathBuf,
    pub leading_arguments: &'static [&'static str],
}

fn prepare_workspace_launch_with(
    root: &Path,
    preferred: &str,
    new_window: bool,
    resolve: impl Fn(&str, &Path) -> Option<PathBuf>,
) -> Result<WorkspaceExternalEditorLaunch, String> {
    let order = match preferred {
        "zed" => ["zed", "vscode"],
        "vscode" => ["vscode", "zed"],
        _ => return Err("Unsupported external editor preference".into()),
    };
    if !root.is_absolute() {
        return Err("External editor requires an absolute workspace path".into());
    }
    let workspace = dunce::canonicalize(root)
        .map_err(|error| format!("Workspace cannot be accessed: {error}"))?;
    if !workspace.is_dir() {
        return Err("External editor requires an existing workspace directory".into());
    }
    for editor in order {
        let Some(executable) = resolve(editor, &workspace) else {
            continue;
        };
        let executable = match dunce::canonicalize(&executable) {
            Ok(path) if path.is_file() && !path.starts_with(&workspace) => path,
            _ => continue,
        };
        let leading_arguments = match (editor, new_window) {
            ("zed", true) => &["--new"][..],
            ("zed", false) => &[][..],
            ("vscode", true) => &["--new-window"][..],
            ("vscode", false) => &["--reuse-window"][..],
            _ => unreachable!("reviewed editor registry"),
        };
        return Ok(WorkspaceExternalEditorLaunch {
            editor,
            executable,
            workspace,
            leading_arguments,
        });
    }
    Err("No supported external editor is installed or on PATH".into())
}

/// Resolve using the same fixed candidate registry as external file opening.
/// Never invoke Windows shell wrappers for a workspace directory. A VS Code
/// bin/code.cmd PATH entry can instead resolve its installed sibling Code.exe.
fn resolve_workspace_editor(editor: &str, workspace: &Path) -> Option<PathBuf> {
    for candidate in mcp_external_editor_candidates(editor) {
        let Some(path) = resolve_editor_candidate(&candidate) else {
            continue;
        };
        #[cfg(target_os = "windows")]
        let path = {
            if path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd"))
                && editor == "vscode"
            {
                let Some(bin) = path.parent() else { continue };
                let Some(parent) = bin.parent() else { continue };
                parent.join("Code.exe")
            } else {
                path
            }
        };
        #[cfg(target_os = "windows")]
        if !path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        {
            continue;
        }
        if let Ok(canonical) = dunce::canonicalize(&path) {
            if canonical.is_file() && !canonical.starts_with(workspace) {
                return Some(canonical);
            }
        }
    }
    None
}

pub fn prepare_workspace_external_editor_launch(
    root: &Path,
    preferred: &str,
    new_window: bool,
) -> Result<WorkspaceExternalEditorLaunch, String> {
    prepare_workspace_launch_with(root, preferred, new_window, resolve_workspace_editor)
}

impl WorkspaceExternalEditorLaunch {
    /// Recheck the prepared absolute paths immediately before spawning.
    /// A missing/replaced directory does not silently launch another target.
    pub fn launch(&self) -> Result<(), String> {
        if dunce::canonicalize(&self.workspace).ok().as_ref() != Some(&self.workspace)
            || !self.workspace.is_dir()
            || dunce::canonicalize(&self.executable).ok().as_ref() != Some(&self.executable)
            || !self.executable.is_file()
            || self.executable.starts_with(&self.workspace)
        {
            return Err("External editor launch target changed; try again".into());
        }
        let mut child = std::process::Command::new(&self.executable)
            .args(self.leading_arguments)
            .arg(&self.workspace)
            .current_dir(&self.workspace)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|error| {
                format!(
                    "External editor {} could not be launched: {error}",
                    self.editor
                )
            })?;
        // Reap the child without blocking the GPUI thread or inventing a tab.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_launch_prefers_configured_kind_and_uses_classic_argv() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("project & spaced");
        std::fs::create_dir(&workspace).unwrap();
        let zed = dir.path().join("zed.exe");
        let code = dir.path().join("Code.exe");
        std::fs::write(&zed, b"not an executable; never launched").unwrap();
        std::fs::write(&code, b"not an executable; never launched").unwrap();
        let resolve = |kind: &str, _: &Path| {
            Some(if kind == "zed" {
                zed.clone()
            } else {
                code.clone()
            })
        };
        let chosen = prepare_workspace_launch_with(&workspace, "vscode", true, resolve).unwrap();
        assert_eq!(chosen.editor, "vscode");
        assert_eq!(chosen.leading_arguments, ["--new-window"]);
        assert_eq!(chosen.workspace, dunce::canonicalize(&workspace).unwrap());
        assert_eq!(chosen.executable, dunce::canonicalize(&code).unwrap());
        let reused = prepare_workspace_launch_with(&workspace, "vscode", false, resolve).unwrap();
        assert_eq!(reused.leading_arguments, ["--reuse-window"]);
        let zed_new = prepare_workspace_launch_with(&workspace, "zed", true, resolve).unwrap();
        assert_eq!(zed_new.leading_arguments, ["--new"]);
        assert!(
            prepare_workspace_launch_with(&workspace, "zed", false, resolve)
                .unwrap()
                .leading_arguments
                .is_empty()
        );
        let fallback = prepare_workspace_launch_with(&workspace, "zed", true, |kind, _| {
            (kind == "vscode").then(|| code.clone())
        })
        .unwrap();
        assert_eq!(fallback.editor, "vscode");
    }

    #[test]
    fn workspace_launch_rejects_unsafe_target_and_workspace_local_executables() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("project");
        std::fs::create_dir(&workspace).unwrap();
        let fake = workspace.join("zed.exe");
        std::fs::write(&fake, b"not an executable; never launched").unwrap();
        assert!(
            prepare_workspace_launch_with(&workspace, "zed", true, |_, _| Some(fake.clone()))
                .is_err()
        );
        assert!(prepare_workspace_launch_with(&workspace, "zed", true, |_, _| None).is_err());
        for root in [Path::new("."), &dir.path().join("missing"), &fake] {
            assert!(
                prepare_workspace_launch_with(root, "zed", true, |_, _| panic!(
                    "must validate target first"
                ))
                .is_err()
            );
        }
        assert!(
            prepare_workspace_launch_with(&workspace, "cmd.exe", true, |_, _| panic!(
                "invalid preference"
            ))
            .is_err()
        );
    }

    #[test]
    fn default_application_open_rejects_missing_and_escaping_paths_without_launching() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("exists.txt"), "file").unwrap();
        assert!(launch_default_application_file(dir.path(), Path::new("missing.txt")).is_err());
        assert!(launch_default_application_file(dir.path(), Path::new("../outside.txt")).is_err());
        assert!(launch_default_application_file(dir.path(), Path::new(".")).is_err());
    }

    #[test]
    fn mcp_external_editor_executable_ignores_relative_search_paths() {
        let folder = tempfile::tempdir().unwrap();
        let exe = folder.path().join("zed.exe");
        std::fs::write(&exe, b"fake executable bytes; never launched").unwrap();
        let untrusted = PathBuf::from(".");
        assert_eq!(
            resolve_editor_candidate_from_paths(Path::new("zed.exe"), &[untrusted]),
            None,
        );
        assert_eq!(
            resolve_editor_candidate_from_paths(Path::new("zed.exe"), &[folder.path().to_owned()]),
            Some(exe),
        );
        assert_eq!(
            resolve_editor_candidate_from_paths(
                Path::new("../zed.exe"),
                &[folder.path().to_owned()]
            ),
            None,
        );
    }

    #[test]
    fn mcp_external_editor_file_position_uses_classic_arguments_without_shell() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("src")).unwrap();
        std::fs::write(dir.path().join("src/file name.rs"), "fn main() {}").unwrap();
        let relative = Path::new("src/file name.rs");
        let zed =
            prepare_mcp_external_editor_launch(dir.path(), relative, "zed", Some(17), Some(5))
                .unwrap();
        assert_eq!(zed.editor, "zed");
        assert!(zed.leading_arguments.is_empty());
        assert!(zed.file_argument.ends_with("file name.rs:17:5"));
        let vscode =
            prepare_mcp_external_editor_launch(dir.path(), relative, "vscode", Some(23), None)
                .unwrap();
        assert_eq!(vscode.leading_arguments, ["--goto"]);
        assert!(vscode.file_argument.ends_with("file name.rs:23"));
        assert!(
            prepare_mcp_external_editor_launch(dir.path(), relative, "zed", None, None,)
                .unwrap()
                .file_argument
                .ends_with("file name.rs")
        );
        for editor in ["alera", "unknown", "code.cmd"] {
            assert!(
                prepare_mcp_external_editor_launch(dir.path(), relative, editor, None, None,)
                    .is_err()
            );
        }
        for (line, column) in [
            (None, Some(1)),
            (Some(0), None),
            (Some(1_000_000_001), None),
            (Some(9), Some(0)),
        ] {
            assert!(
                prepare_mcp_external_editor_launch(dir.path(), relative, "zed", line, column,)
                    .is_err()
            );
        }
        assert!(prepare_mcp_external_editor_launch(
            dir.path(),
            Path::new("../outside.rs"),
            "vscode",
            None,
            None,
        )
        .is_err());
    }

    #[test]
    fn only_existing_files_inside_workspace_are_launchable() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("sub")).unwrap();
        std::fs::write(dir.path().join("sub/file a.txt"), "safe").unwrap();
        assert!(checked_workspace_file(dir.path(), Path::new("sub/file a.txt")).is_ok());
        for invalid in ["../escape.txt", "/absolute", ".", "sub", "missing.txt"] {
            assert!(
                checked_workspace_file(dir.path(), Path::new(invalid)).is_err(),
                "{invalid}"
            );
        }
    }
}
