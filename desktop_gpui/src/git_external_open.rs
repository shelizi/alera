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
    owner_workspace: PathBuf,
    relative_directory: PathBuf,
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
            owner_workspace: workspace.clone(),
            relative_directory: PathBuf::new(),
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
        if dunce::canonicalize(&self.owner_workspace).ok().as_ref() != Some(&self.owner_workspace)
            || checked_workspace_directory(&self.owner_workspace, &self.relative_directory)
                .ok().as_ref() != Some(&self.workspace)
            || dunce::canonicalize(&self.executable).ok().as_ref() != Some(&self.executable)
            || !self.executable.is_file()
            || self.executable.starts_with(&self.owner_workspace)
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

/// Default target for ordinary code activation; live tabs and dedicated
/// previews retain their existing internal owner.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CodeOpenTarget {
    #[default]
    Alera,
    External,
}

pub fn default_external_code_path(path: &Path) -> bool {
    let extension = path.extension().and_then(|value| value.to_str())
        .unwrap_or_default().to_ascii_lowercase();
    !crate::model::external_document_format(path)
        && !matches!(extension.as_str(), "md" | "markdown" | "mmd" | "mermain")
}

/// Device-local preferences. Never exposed as executable paths through the
/// shared Host settings contract. Defaults match Classic's workspace mode.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LocalExternalEditorSettings {
    pub executable_paths: std::collections::BTreeMap<String, String>,
    pub new_window: bool,
    pub code_open_target: CodeOpenTarget,
    pub auto_open_new_workspaces: bool,
}

impl Default for LocalExternalEditorSettings {
    fn default() -> Self {
        Self {
            executable_paths: Default::default(),
            new_window: true,
            code_open_target: CodeOpenTarget::Alera,
            auto_open_new_workspaces: false,
        }
    }
}

impl LocalExternalEditorSettings {
    pub fn valid_shape(&self) -> bool {
        self.executable_paths.len() <= 2
            && self.executable_paths.iter().all(|(id, path)| {
                matches!(id.as_str(), "zed" | "vscode") && valid_override_shape(path)
            })
    }
}

fn valid_override_shape(value: &str) -> bool {
    let path = Path::new(value);
    !value.is_empty()
        && value.len() <= 2048
        && !value.chars().any(char::is_control)
        && crate::native_language_npm::local_absolute(path)
        && (!cfg!(windows)
            || path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe")))
}

pub fn checked_local_editor_override(value: &str, workspace: &Path) -> Result<String, String> {
    if !valid_override_shape(value) {
        return Err("Choose an absolute local executable (.exe on Windows); batch files and command strings are not supported".into());
    }
    let root = dunce::canonicalize(workspace).map_err(|_| "Workspace is unavailable")?;
    let executable =
        dunce::canonicalize(value).map_err(|_| "External editor executable does not exist")?;
    let exact = executable.to_str().ok_or("Non-Unicode executable path")?;
    if !valid_override_shape(exact)
        || executable.starts_with(&root)
        || !crate::local_agent_detection::executable_is_runnable(&executable)
    {
        return Err("Choose an installed executable outside the current workspace".into());
    }
    Ok(exact.into())
}

fn resolve_local_editor(
    editor: &str,
    workspace: &Path,
    prefs: &LocalExternalEditorSettings,
) -> Result<PathBuf, String> {
    if !matches!(editor, "zed" | "vscode") || !prefs.valid_shape() {
        return Err("Invalid local external editor settings".into());
    }
    if let Some(path) = prefs.executable_paths.get(editor) {
        return checked_local_editor_override(path, workspace).and_then(|exact| {
            if &exact != path {
                Err("Reviewed executable path changed; approve it again".into())
            } else {
                Ok(PathBuf::from(exact))
            }
        });
    }
    resolve_workspace_editor(editor, workspace)
        .ok_or_else(|| format!("{} is not installed or on PATH", editor))
}

/// Resolve installations without spawning an editor or invoking a shell.
/// An invalid reviewed override is unavailable, even if PATH contains another
/// executable for that same editor. The result is only advisory: each actual
/// launch still resolves and validates the exact selected editor.
pub fn installed_local_external_editors(
    root: &Path,
    prefs: &LocalExternalEditorSettings,
) -> Vec<&'static str> {
    let Ok(workspace) = dunce::canonicalize(root) else { return Vec::new(); };
    if !workspace.is_dir() || !prefs.valid_shape() {
        return Vec::new();
    }
    ["zed", "vscode"].into_iter()
        .filter(|kind| resolve_local_editor(kind, &workspace, prefs).is_ok())
        .collect()
}

/// Classic's resolved editor is listed first; the other installed editor is
/// an explicit alternative. Unknown or duplicate kinds never enter a menu.
pub fn local_external_editor_menu_order(
    preferred: &str,
    installed: &[&str],
) -> Vec<&'static str> {
    let order = match preferred {
        "zed" => ["zed", "vscode"],
        "vscode" => ["vscode", "zed"],
        _ => return Vec::new(),
    };
    order.into_iter().filter(|kind| installed.contains(kind)).collect()
}

fn resolve_preferred_local_editor(
    preferred: &str,
    workspace: &Path,
    prefs: &LocalExternalEditorSettings,
) -> Result<(&'static str, PathBuf), String> {
    let order = match preferred {
        "zed" => ["zed", "vscode"],
        "vscode" => ["vscode", "zed"],
        _ => return Err("Unsupported external editor preference".into()),
    };
    let mut last = String::new();
    for editor in order {
        match resolve_local_editor(editor, workspace, prefs) {
            Ok(executable) => return Ok((editor, executable)),
            Err(error) => {
                // A broken explicit override must never silently execute an
                // unrelated editor. Only automatic missing installs fallback.
                if prefs.executable_paths.contains_key(editor) {
                    return Err(error);
                }
                last = error;
            }
        }
    }
    Err(last)
}

pub fn prepare_local_workspace_external_editor_launch(
    root: &Path,
    preferred: &str,
    prefs: &LocalExternalEditorSettings,
) -> Result<WorkspaceExternalEditorLaunch, String> {
    if !root.is_absolute() {
        return Err("External editor requires an absolute workspace path".into());
    }
    let workspace = dunce::canonicalize(root).map_err(|_| "Workspace unavailable")?;
    if !workspace.is_dir() {
        return Err("Workspace is not a directory".into());
    }
    let (editor, executable) = resolve_preferred_local_editor(preferred, &workspace, prefs)?;
    prepare_workspace_launch_with(&workspace, editor, prefs.new_window, |kind, _| {
        (kind == editor).then(|| executable.clone())
    })
}

/// An empty relative path denotes the workspace root. Never treat a nested
/// directory as the executable trust boundary, and recheck junctions at launch.
fn checked_workspace_directory(root: &Path, relative: &Path) -> Result<PathBuf, String> {
    if !root.is_absolute() || !relative.components().all(|part| matches!(part, Component::Normal(_))) {
        return Err("Unsafe directory path for external editor".into());
    }
    let workspace = dunce::canonicalize(root).map_err(|_| "Workspace unavailable")?;
    let directory = dunce::canonicalize(workspace.join(relative)).map_err(|_| "Directory unavailable")?;
    if !directory.is_dir() || !directory.starts_with(&workspace) {
        return Err("External editor directory is outside workspace or no longer exists".into());
    }
    Ok(directory)
}

pub fn prepare_selected_local_external_directory(
    root: &Path,
    relative: &Path,
    editor: &str,
    prefs: &LocalExternalEditorSettings,
) -> Result<WorkspaceExternalEditorLaunch, String> {
    let directory = checked_workspace_directory(root, relative)?;
    let owner_workspace = dunce::canonicalize(root).map_err(|_| "Workspace unavailable")?;
    let executable = resolve_local_editor(editor, &owner_workspace, prefs)?;
    let mut plan = prepare_workspace_launch_with(&directory, editor, prefs.new_window, |kind, _| {
        (kind == editor).then(|| executable.clone())
    })?;
    plan.owner_workspace = owner_workspace;
    plan.relative_directory = relative.to_path_buf();
    Ok(plan)
}

/// Exact, shell-free user-initiated launch of one file or up to 80 files.
/// For a batch, use Classic's identity argv (one process, one arg per file).
#[derive(Debug, Clone)]
pub struct LocalExternalFileLaunch {
    pub editor: &'static str,
    pub executable: PathBuf,
    workspace: PathBuf,
    pub targets: Vec<PathBuf>,
    pub arguments: Vec<std::ffi::OsString>,
    scoped_origin: Option<(crate::git_inspect::GitSourceControlScope, PathBuf)>,
}

pub fn prepare_local_external_files(
    root: &Path,
    paths: &[PathBuf],
    preferred: &str,
    prefs: &LocalExternalEditorSettings,
    line: Option<u64>,
    column: Option<u64>,
) -> Result<LocalExternalFileLaunch, String> {
    prepare_local_external_files_inner(root, paths, preferred, prefs, line, column, false)
}

/// An explicitly named editor never falls back to a different installation.
pub fn prepare_selected_local_external_file(
    root: &Path,
    relative: &Path,
    editor: &str,
    prefs: &LocalExternalEditorSettings,
) -> Result<LocalExternalFileLaunch, String> {
    prepare_local_external_files_inner(
        root, &[relative.to_path_buf()], editor, prefs, None, None, true,
    )
}

/// A nested Source Control row must remain in its exact Git worktree.
/// Resolve the executable against the enclosing workspace, not the nested
/// repository, so a sibling workspace executable cannot become trusted.
fn scoped_external_file(
    root: &Path,
    scope: &crate::git_inspect::GitSourceControlScope,
    source: &Path,
) -> Result<(PathBuf, PathBuf), String> {
    scope.open_repository()?;
    let workspace = dunce::canonicalize(root).map_err(|_| "Workspace unavailable")?;
    let nested = scope.to_workspace_relative(Path::new(""))
        .ok_or("Invalid Source Control root")?;
    if workspace.join(&nested) != scope.repository_root() {
        return Err("Source Control root belongs to another workspace".into());
    }
    let relative = scope.to_workspace_relative(source).ok_or("Invalid Source Control file")?;
    let target = checked_workspace_file(scope.repository_root(), source)?;
    if checked_workspace_file(&workspace, &relative)? != target {
        return Err("Source Control file identity changed".into());
    }
    Ok((relative, target))
}

pub fn prepare_selected_scoped_external_file(
    root: &Path,
    scope: &crate::git_inspect::GitSourceControlScope,
    source: &Path,
    editor: &str,
    prefs: &LocalExternalEditorSettings,
) -> Result<LocalExternalFileLaunch, String> {
    let (relative, target) = scoped_external_file(root, scope, source)?;
    let mut plan = prepare_selected_local_external_file(root, &relative, editor, prefs)?;
    if plan.targets.as_slice() != [target] {
        return Err("Source Control file identity changed".into());
    }
    plan.scoped_origin = Some((scope.clone(), source.to_path_buf()));
    Ok(plan)
}

fn prepare_local_external_files_inner(
    root: &Path,
    paths: &[PathBuf],
    preferred: &str,
    prefs: &LocalExternalEditorSettings,
    line: Option<u64>,
    column: Option<u64>,
    exact: bool,
) -> Result<LocalExternalFileLaunch, String> {
    if paths.is_empty()
        || paths.len() > 80
        || (paths.len() != 1 && (line.is_some() || column.is_some()))
    {
        return Err("Choose 1-80 files; positions require a single file".into());
    }
    let workspace = dunce::canonicalize(root).map_err(|_| "Workspace unavailable")?;
    let mut targets = Vec::new();
    for relative in paths {
        let target = checked_workspace_file(&workspace, relative)?;
        if !targets.contains(&target) {
            targets.push(target);
        }
    }
    let (editor, executable) = if exact {
        let editor = match preferred {
            "zed" => "zed",
            "vscode" => "vscode",
            _ => return Err("Unsupported external editor selection".into()),
        };
        (editor, resolve_local_editor(editor, &workspace, prefs)?)
    } else {
        resolve_preferred_local_editor(preferred, &workspace, prefs)?
    };
    let arguments = if paths.len() == 1 {
        let spec = prepare_mcp_external_editor_launch(&workspace, &paths[0], editor, line, column)?;
        spec.leading_arguments
            .iter()
            .map(std::ffi::OsString::from)
            .chain(std::iter::once(spec.file_argument.into()))
            .collect()
    } else {
        targets
            .iter()
            .map(|target| target.as_os_str().to_owned())
            .collect()
    };
    Ok(LocalExternalFileLaunch {
        editor,
        executable,
        workspace,
        targets,
        arguments,
        scoped_origin: None,
    })
}

/// Prepare an implicit open only for ordinary, supported text files. The
/// caller retains the internal/system-application path for None.
pub fn prepare_default_external_code_file(
    root: &Path,
    relative: &Path,
    preferred: &str,
    prefs: &LocalExternalEditorSettings,
) -> Result<Option<LocalExternalFileLaunch>, String> {
    prepare_default_external_code_file_at(root, relative, preferred, prefs, None)
}

/// The same implicit open policy with an optional one-based search location.
pub fn prepare_default_external_code_file_at(
    root: &Path,
    relative: &Path,
    preferred: &str,
    prefs: &LocalExternalEditorSettings,
    position: Option<(u64, u64)>,
) -> Result<Option<LocalExternalFileLaunch>, String> {
    if prefs.code_open_target != CodeOpenTarget::External
        || !default_external_code_path(relative)
    {
        return Ok(None);
    }
    let target = checked_workspace_file(root, relative)?;
    if !default_external_code_path(&target) || crate::model::read_preview(&target).is_err() {
        return Ok(None);
    }
    let (line, column) = position.map_or((None, None), |(line, column)| (Some(line), Some(column)));
    prepare_local_external_files(root, &[relative.to_path_buf()], preferred, prefs, line, column)
        .map(Some)
}

impl LocalExternalFileLaunch {
    pub fn launch(&self) -> Result<(), String> {
        if let Some((scope, source)) = &self.scoped_origin {
            let (_, target) = scoped_external_file(&self.workspace, scope, source)?;
            if self.targets.as_slice() != [target] {
                return Err("Source Control file identity changed; retry".into());
            }
        }
        if dunce::canonicalize(&self.workspace).ok().as_ref() != Some(&self.workspace)
            || !self.workspace.is_dir()
            || dunce::canonicalize(&self.executable).ok().as_ref() != Some(&self.executable)
            || !self.executable.is_file()
            || self.executable.starts_with(&self.workspace)
            || self.targets.iter().any(|path| {
                dunce::canonicalize(path).ok().as_ref() != Some(path)
                    || !path.is_file()
                    || !path.starts_with(&self.workspace)
            })
        {
            return Err("External editor launch target changed; try again".into());
        }
        let mut child = alera_core::child_process::windowless_command(&self.executable)
            .args(&self.arguments)
            .current_dir(&self.workspace)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|error| format!("External editor failed to start: {error}"))?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
}

#[cfg(windows)]
fn vscode_cli_entry(install: &Path) -> Result<PathBuf, String> {
    use std::io::Read;
    // Recent VS Code installs keep resources under a commit directory.
    // Recognize only the fixed vendor launcher metadata, not shell code.
    // Never execute or expand a command from the shim.
    let legacy = install.join("resources/app/out/cli.js");
    let shim = install.join("bin/code.cmd");
    let mut candidate = None;
    if let Ok(path) = dunce::canonicalize(&shim) {
        if path.starts_with(install) && path.is_file() {
            let mut bytes = Vec::new();
            if std::fs::File::open(path)
                .and_then(|file| file.take(8193).read_to_end(&mut bytes))
                .is_ok()
                && bytes.len() <= 8192
            {
                if let Ok(text) = std::str::from_utf8(&bytes) {
                    const PREFIX: &str = r#""%~dp0..\Code.exe" "%~dp0..\"#;
                    const SUFFIX: &str = r#"\resources\app\out\cli.js" %*"#;
                    for line in text.lines().map(str::trim) {
                        let Some(commit) = line
                            .strip_prefix(PREFIX)
                            .and_then(|tail| tail.strip_suffix(SUFFIX))
                        else {
                            continue;
                        };
                        if (10..=40).contains(&commit.len())
                            && commit.bytes().all(|byte| byte.is_ascii_hexdigit())
                        {
                            if candidate.is_some() {
                                return Err("Ambiguous VS Code CLI installation metadata".into());
                            }
                            candidate = Some(install.join(commit).join("resources/app/out/cli.js"));
                        }
                    }
                }
            }
        }
    }
    let path = dunce::canonicalize(candidate.unwrap_or(legacy)).map_err(|_| {
        "VS Code CLI entry not found beside Code.exe; choose its installed direct executable"
    })?;
    if !path.is_file() || !path.starts_with(install) {
        return Err("VS Code CLI entry is outside the installation".into());
    }
    Ok(path)
}

/// Version probe uses the chosen kind only (no fallback), never opens a
/// workspace. VS Code's Windows GUI executable needs its installed CLI JS
/// with ELECTRON_RUN_AS_NODE, not a code.cmd shell wrapper.
pub fn check_local_external_editor(
    root: &Path,
    editor: &str,
    prefs: &LocalExternalEditorSettings,
) -> Result<String, String> {
    use std::{
        io::Read,
        process::Stdio,
        sync::mpsc,
        time::{Duration, Instant},
    };
    let workspace = dunce::canonicalize(root).map_err(|_| "Workspace unavailable")?;
    let executable = resolve_local_editor(editor, &workspace, prefs)?;
    let mut command = alera_core::child_process::windowless_command(&executable);
    command
        .current_dir(executable.parent().ok_or("Executable has no parent")?)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    if editor == "vscode" {
        let install = executable
            .parent()
            .ok_or("VS Code installation directory missing")?;
        let cli = vscode_cli_entry(install)?;
        if cli.starts_with(&workspace) {
            return Err("VS Code CLI entry is outside the installation".into());
        }
        command
            .env("ELECTRON_RUN_AS_NODE", "1")
            .env_remove("VSCODE_DEV")
            .env_remove("NODE_OPTIONS")
            .env_remove("NODE_PATH")
            .arg(cli);
    }
    let mut child = command
        .arg("--version")
        .spawn()
        .map_err(|error| format!("Version check could not start: {error}"))?;
    let stdout = child.stdout.take().ok_or("Version output unavailable")?;
    let (send, receive) = mpsc::sync_channel(1);
    let reader = std::thread::Builder::new()
        .name("alera-editor-version".into())
        .spawn(move || {
            let mut output = Vec::new();
            let result = stdout.take(16385).read_to_end(&mut output).map(|_| output);
            let _ = send.send(result);
        });
    if reader.is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return Err("Version output reader unavailable".into());
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut output = None;
    let mut status = None;
    while Instant::now() < deadline {
        if output.is_none() {
            match receive.try_recv() {
                Ok(Ok(bytes)) if bytes.len() <= 16384 => output = Some(bytes),
                Ok(_) | Err(mpsc::TryRecvError::Disconnected) => break,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if status.is_none() {
            match child.try_wait() {
                Ok(found) => status = found,
                Err(_) => break,
            }
        }
        if let (Some(bytes), Some(exit)) = (&output, status) {
            if !exit.success() {
                return Err("External editor version check returned an error".into());
            }
            let raw = String::from_utf8_lossy(bytes);
            let version = raw
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .take(if editor == "vscode" { 1 } else { 3 })
                .collect::<Vec<_>>()
                .join(" ");
            let version = version
                .chars()
                .filter(|ch| !ch.is_control())
                .take(256)
                .collect::<String>();
            return Ok(if version.is_empty() {
                "Available (no version output)".into()
            } else {
                version
            });
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let _ = child.kill();
    let _ = child.wait();
    Err("External editor version check timed out or exceeded output limit".into())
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

    fn local_editor_fixture() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let workspace = root.join("project & 中文");
        std::fs::create_dir(&workspace).unwrap();
        std::fs::write(workspace.join("a file.rs"), "fn main() {}").unwrap();
        std::fs::write(workspace.join("b.rs"), "fn b() {}").unwrap();
        let exe = root.join(if cfg!(windows) {
            "fixture.exe"
        } else {
            "fixture"
        });
        let source = root.join("fixture.rs");
        std::fs::write(
            &source,
            r#"
use std::{env,fs};
fn main(){
    let args=env::args().skip(1).collect::<Vec<_>>();
    if args==["--version"] {println!("Fixture Editor 1.2.3");return;}
    fs::write("external-argv.txt",args.join("\n")).unwrap();
}
"#,
        )
        .unwrap();
        let result = alera_core::child_process::windowless_command(
            std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()),
        )
        .arg("--edition=2021")
        .arg(&source)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        (dir, workspace, dunce::canonicalize(exe).unwrap())
    }

    #[test]
    fn local_external_editor_real_launch_and_cas() {
        let (dir, workspace, exe) = local_editor_fixture();
        let state = dir.path().join("settings");
        std::fs::create_dir(&state).unwrap();
        let store = crate::native_settings::NativeSettingsStore::new(&state);
        let old = store.read().unwrap();
        assert!(old.external_editor_local.new_window);
        let mut prefs = old.external_editor_local.clone();
        prefs.new_window = false;
        prefs
            .executable_paths
            .insert("zed".into(), exe.to_str().unwrap().into());
        let saved = store
            .compare_and_set_external_editor(&old.external_editor_local, &prefs, &workspace)
            .unwrap();
        assert_eq!(saved.external_editor_local, prefs);
        assert_eq!(saved.language_servers, old.language_servers);
        assert!(store
            .compare_and_set_external_editor(&old.external_editor_local, &prefs, &workspace)
            .is_err());
        assert_eq!(
            check_local_external_editor(&workspace, "zed", &prefs).unwrap(),
            "Fixture Editor 1.2.3"
        );
        assert!(
            !workspace.join("external-argv.txt").exists(),
            "version check unexpectedly opened workspace"
        );
        let launch =
            prepare_local_workspace_external_editor_launch(&workspace, "zed", &prefs).unwrap();
        assert_eq!(launch.executable, exe);
        assert!(launch.leading_arguments.is_empty());
        let record = workspace.join("external-argv.txt");
        let wait_record = || {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !record.is_file() && std::time::Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            std::fs::read_to_string(&record).unwrap()
        };
        launch.launch().unwrap();
        assert_eq!(wait_record(), workspace.to_str().unwrap());
        std::fs::remove_file(&record).unwrap();
        let launch = prepare_local_external_files(
            &workspace,
            &["a file.rs".into()],
            "zed",
            &prefs,
            Some(7),
            Some(3),
        )
        .unwrap();
        launch.launch().unwrap();
        assert_eq!(
            wait_record(),
            format!("{}:7:3", workspace.join("a file.rs").display())
        );
        std::fs::remove_file(&record).unwrap();
        let mut implicit = prefs.clone();
        implicit.code_open_target = CodeOpenTarget::External;
        let launch = prepare_default_external_code_file(
            &workspace, Path::new("a file.rs"), "zed", &implicit,
        ).unwrap().expect("ordinary source must honor external default");
        launch.launch().unwrap();
        assert_eq!(wait_record(), workspace.join("a file.rs").to_str().unwrap());
        std::fs::remove_file(&record).unwrap();
        let launch = prepare_default_external_code_file_at(
            &workspace, Path::new("a file.rs"), "zed", &implicit, Some((8, 4)),
        ).unwrap().expect("search hit must honor external default");
        launch.launch().unwrap();
        assert_eq!(wait_record(), format!("{}:8:4", workspace.join("a file.rs").display()));
        std::fs::remove_file(&record).unwrap();
        let batch = prepare_local_external_files(
            &workspace,
            &["a file.rs".into(), "b.rs".into(), "a file.rs".into()],
            "zed",
            &prefs,
            None,
            None,
        )
        .unwrap();
        assert_eq!(batch.targets.len(), 2);
        batch.launch().unwrap();
        assert_eq!(
            wait_record(),
            format!(
                "{}\n{}",
                workspace.join("a file.rs").display(),
                workspace.join("b.rs").display()
            )
        );
        let mut newer = prefs.clone();
        newer.new_window = true;
        newer.auto_open_new_workspaces = true;
        newer
            .executable_paths
            .insert("vscode".into(), exe.to_str().unwrap().into());
        let saved = store
            .compare_and_set_external_editor(&prefs, &newer, &workspace)
            .unwrap();
        assert_eq!(saved.external_editor_local, newer);
        assert_eq!(
            prepare_local_workspace_external_editor_launch(&workspace, "zed", &newer)
                .unwrap()
                .leading_arguments,
            ["--new"]
        );
        assert_eq!(
            prepare_local_workspace_external_editor_launch(&workspace, "vscode", &newer)
                .unwrap()
                .leading_arguments,
            ["--new-window"]
        );
        newer.new_window = false;
        assert_eq!(
            prepare_local_workspace_external_editor_launch(&workspace, "vscode", &newer)
                .unwrap()
                .leading_arguments,
            ["--reuse-window"]
        );
        let file = prepare_local_external_files(
            &workspace,
            &["b.rs".into()],
            "vscode",
            &newer,
            Some(5),
            Some(2),
        )
        .unwrap();
        assert_eq!(file.arguments[0], "--goto");
        assert!(file.arguments[1].to_string_lossy().ends_with("b.rs:5:2"));
        assert!(prepare_local_external_files(
            &workspace,
            &["../fixture.rs".into()],
            "zed",
            &prefs,
            None,
            None
        )
        .is_err());
        assert!(prepare_local_external_files(
            &workspace,
            &["a file.rs".into(), "missing".into()],
            "zed",
            &prefs,
            None,
            None
        )
        .is_err());
        std::fs::remove_file(&exe).unwrap();
        assert!(
            prepare_local_workspace_external_editor_launch(&workspace, "zed", &prefs).is_err(),
            "missing explicit override silently fell back"
        );
        assert!(
            batch.launch().is_err(),
            "stale prepared executable was launched"
        );
        let cleared = LocalExternalEditorSettings::default();
        assert_eq!(
            store
                .compare_and_set_external_editor(&saved.external_editor_local, &cleared, &workspace)
                .unwrap()
                .external_editor_local,
            cleared
        );
    }

    #[test]
    fn selected_external_editor_keeps_exact_kind_and_rejects_invalid_targets() {
        let (dir, workspace, exe) = local_editor_fixture();
        let mut prefs = LocalExternalEditorSettings::default();
        prefs.executable_paths.insert("zed".into(), exe.to_str().unwrap().into());
        prefs.executable_paths.insert("vscode".into(), exe.to_str().unwrap().into());
        let before = prefs.clone();
        let file = Path::new("a file.rs");
        for kind in ["zed", "vscode"] {
            let plan = prepare_selected_local_external_file(&workspace, file, kind, &prefs).unwrap();
            assert_eq!(plan.editor, kind);
            assert_eq!(plan.executable, exe);
            assert_eq!(plan.targets, vec![workspace.join(file)]);
        }
        assert_eq!(prefs, before);
        assert!(prepare_selected_local_external_file(&workspace, file, "unknown", &prefs).is_err());
        assert!(prepare_selected_local_external_file(&workspace, Path::new("../outside"), "zed", &prefs).is_err());
        assert!(prepare_selected_local_external_file(&workspace, Path::new("missing.rs"), "zed", &prefs).is_err());
        prefs.executable_paths.insert("vscode".into(), dir.path().join("missing.exe").to_str().unwrap().into());
        assert!(prepare_selected_local_external_file(&workspace, file, "vscode", &prefs).is_err());
        assert!(prepare_selected_local_external_file(&workspace, file, "zed", &prefs).is_ok());
    }

    #[test]
    fn editor_discovery_and_menu_order_are_exact_and_resolution_only() {
        let (dir, workspace, exe) = local_editor_fixture();
        let mut prefs = LocalExternalEditorSettings::default();
        prefs.executable_paths.insert("zed".into(), exe.to_str().unwrap().into());
        prefs.executable_paths.insert("vscode".into(), exe.to_str().unwrap().into());
        let before = prefs.clone();
        assert_eq!(installed_local_external_editors(&workspace, &prefs), vec!["zed", "vscode"]);
        assert_eq!(prefs, before);
        assert!(!workspace.join("external-argv.txt").exists(), "discovery must never launch a process");
        assert_eq!(local_external_editor_menu_order("vscode", &["zed", "vscode"]), vec!["vscode", "zed"]);
        assert_eq!(local_external_editor_menu_order("zed", &["vscode"]), vec!["vscode"]);
        assert!(local_external_editor_menu_order("zed", &[]).is_empty());
        assert_eq!(local_external_editor_menu_order("zed", &["unknown", "zed", "zed"]), vec!["zed"]);
        assert!(local_external_editor_menu_order("unknown", &["zed"]).is_empty());
        prefs.executable_paths.insert("zed".into(), dir.path().join("missing.exe").to_str().unwrap().into());
        assert_eq!(installed_local_external_editors(&workspace, &prefs), vec!["vscode"]);
        let unsafe_exe = workspace.join("editor.exe");
        std::fs::copy(&exe, &unsafe_exe).unwrap();
        prefs.executable_paths.insert("vscode".into(), unsafe_exe.to_str().unwrap().into());
        assert!(installed_local_external_editors(&workspace, &prefs).is_empty());
        assert!(installed_local_external_editors(&workspace.join("missing"), &before).is_empty());
    }

    #[test]
    fn selected_scoped_editor_checks_exact_repository_and_workspace() {
        use crate::git_inspect::GitSourceControlScope;
        let (dir, workspace, exe) = local_editor_fixture();
        let nested = workspace.join("nested");
        std::fs::create_dir(&nested).unwrap();
        git2::Repository::init(&workspace).unwrap();
        git2::Repository::init(&nested).unwrap();
        std::fs::write(nested.join("a file.rs"), "nested").unwrap();
        let scope = GitSourceControlScope::new(&workspace, Some(Path::new("nested"))).unwrap();
        let mut prefs = LocalExternalEditorSettings::default();
        prefs.executable_paths.insert("zed".into(), exe.to_str().unwrap().into());
        prefs.executable_paths.insert("vscode".into(), exe.to_str().unwrap().into());
        for kind in ["zed", "vscode"] {
            let plan = prepare_selected_scoped_external_file(&workspace, &scope, Path::new("a file.rs"), kind, &prefs).unwrap();
            assert_eq!(plan.editor, kind);
            assert_eq!(plan.targets, vec![nested.join("a file.rs")]);
        }
        assert!(prepare_selected_scoped_external_file(&workspace, &scope, Path::new("../a file.rs"), "zed", &prefs).is_err());
        assert!(prepare_selected_scoped_external_file(&workspace, &scope, Path::new("missing.rs"), "zed", &prefs).is_err());
        assert!(prepare_selected_scoped_external_file(dir.path(), &scope, Path::new("a file.rs"), "zed", &prefs).is_err());
        let plan = prepare_selected_scoped_external_file(&workspace, &scope, Path::new("a file.rs"), "zed", &prefs).unwrap();
        std::fs::rename(nested.join(".git"), nested.join(".retired-git")).unwrap();
        assert!(plan.launch().is_err(), "must not open after the nested repository disappears");
        let sibling = workspace.join("editor.exe");
        std::fs::copy(&exe, &sibling).unwrap();
        std::fs::rename(nested.join(".retired-git"), nested.join(".git")).unwrap();
        prefs.executable_paths.insert("zed".into(), sibling.to_str().unwrap().into());
        assert!(prepare_selected_scoped_external_file(&workspace, &scope, Path::new("a file.rs"), "zed", &prefs).is_err());
    }

    #[test]
    fn selected_directory_editor_keeps_owner_boundary_and_exact_kind() {
        let (dir, workspace, exe) = local_editor_fixture();
        let relative = Path::new("sub folder");
        let directory = workspace.join(relative);
        std::fs::create_dir(&directory).unwrap();
        let mut prefs = LocalExternalEditorSettings::default();
        for kind in ["zed", "vscode"] {
            prefs.executable_paths.insert(kind.into(), exe.to_str().unwrap().into());
        }
        let before = prefs.clone();
        let record = directory.join("external-argv.txt");
        for (kind, flag) in [("zed", "--new"), ("vscode", "--new-window")] {
            let plan = prepare_selected_local_external_directory(&workspace, relative, kind, &prefs).unwrap();
            assert_eq!(plan.editor, kind);
            assert_eq!(plan.workspace, directory);
            assert_eq!(plan.leading_arguments, &[flag]);
            plan.launch().unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !record.is_file() && std::time::Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            assert_eq!(std::fs::read_to_string(&record).unwrap(), format!("{flag}\n{}", directory.display()));
            std::fs::remove_file(&record).unwrap();
        }
        assert_eq!(prefs, before);
        assert_eq!(prepare_selected_local_external_directory(&workspace, Path::new(""), "zed", &prefs).unwrap().workspace, workspace);
        for invalid in ["../", "missing", "a file.rs"] {
            assert!(prepare_selected_local_external_directory(&workspace, Path::new(invalid), "zed", &prefs).is_err());
        }
        let stale = prepare_selected_local_external_directory(&workspace, relative, "zed", &prefs).unwrap();
        std::fs::remove_dir(&directory).unwrap();
        assert!(stale.launch().is_err());
        std::fs::create_dir(&directory).unwrap();
        let sibling_executable = workspace.join(exe.file_name().unwrap());
        std::fs::copy(&exe, &sibling_executable).unwrap();
        prefs.executable_paths.insert("zed".into(), sibling_executable.to_str().unwrap().into());
        assert!(prepare_selected_local_external_directory(&workspace, relative, "zed", &prefs).is_err());
        prefs.executable_paths.insert("vscode".into(), dir.path().join("missing.exe").to_str().unwrap().into());
        assert!(prepare_selected_local_external_directory(&workspace, relative, "vscode", &prefs).is_err());
        assert!(prepare_selected_local_external_directory(&workspace, relative, "unknown", &prefs).is_err());
    }

    #[test]
    fn default_code_open_policy_preserves_previews_and_local_settings() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let store = crate::native_settings::NativeSettingsStore::new(root);
        let old = store.read().unwrap();
        let previous: LocalExternalEditorSettings =
            serde_json::from_str(r#"{"executable_paths":{},"new_window":true}"#).unwrap();
        assert_eq!(previous.code_open_target, CodeOpenTarget::Alera);
        assert!(!previous.auto_open_new_workspaces);
        let mut prefs = old.external_editor_local.clone();
        prefs.code_open_target = CodeOpenTarget::External;
        let saved = store.compare_and_set_external_editor(&old.external_editor_local, &prefs, root).unwrap();
        assert_eq!(saved.external_editor_local, prefs);
        assert_eq!(store.read().unwrap().external_editor_local, prefs);
        assert!(store.compare_and_set_external_editor(&old.external_editor_local, &prefs, root).is_err());

        for name in ["README.md", "README.MARKDOWN", "graph.mmd", "graph.mermain", "image.PNG", "book.pdf", "report.docx"] {
            assert!(!default_external_code_path(Path::new(name)));
            assert!(prepare_default_external_code_file(root, Path::new(name), "zed", &prefs).unwrap().is_none());
        }
        assert!(default_external_code_path(Path::new("main.rs")));
        assert!(default_external_code_path(Path::new("Dockerfile")));
        std::fs::write(root.join("opaque.bin"), [0u8, 255]).unwrap();
        assert!(prepare_default_external_code_file(root, Path::new("opaque.bin"), "zed", &prefs).unwrap().is_none());
        assert!(prepare_default_external_code_file(root, Path::new("../outside.rs"), "zed", &prefs).is_err());
        assert!(prepare_default_external_code_file(root, Path::new("missing.rs"), "zed", &prefs).is_err());
        std::fs::write(root.join("main.rs"), "fn main() {}").unwrap();
        assert!(prepare_default_external_code_file(root, Path::new("main.rs"), "zed", &previous).unwrap().is_none());
        assert_eq!(store.compare_and_set_external_editor(&prefs, &previous, root).unwrap().external_editor_local, previous);
    }

    #[test]
    #[ignore = "requires explicitly installed local editors"]
    fn local_external_editor_installed_version_checks() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        for (kind, var) in [("zed", "ALERA_TEST_ZED"), ("vscode", "ALERA_TEST_VSCODE")] {
            let path = std::env::var(var).expect("provide installed editor path");
            let exact = checked_local_editor_override(&path, &root).unwrap();
            let mut prefs = LocalExternalEditorSettings::default();
            prefs.executable_paths.insert(kind.into(), exact);
            let version = check_local_external_editor(&root, kind, &prefs).unwrap();
            println!("EXTERNAL_EDITOR_VERSION_PASS {kind}: {version}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn local_external_editor_vscode_versioned_cli_metadata_is_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let install = dunce::canonicalize(dir.path()).unwrap();
        std::fs::create_dir_all(install.join("bin")).unwrap();
        let commit = "69047191fc";
        let cli = install.join(commit).join("resources/app/out/cli.js");
        std::fs::create_dir_all(cli.parent().unwrap()).unwrap();
        std::fs::write(&cli, "// fixture").unwrap();
        let shim = install.join("bin/code.cmd");
        let line = r#""%~dp0..\Code.exe" "%~dp0..\69047191fc\resources\app\out\cli.js" %*"#;
        std::fs::write(&shim, format!("@echo off\r\n{line}\r\n")).unwrap();
        assert_eq!(
            vscode_cli_entry(&install).unwrap(),
            dunce::canonicalize(&cli).unwrap()
        );
        std::fs::write(&shim, line.replace(commit, "..")).unwrap();
        assert!(vscode_cli_entry(&install).is_err());
        std::fs::write(&shim, format!("{line}\n{line}")).unwrap();
        assert!(vscode_cli_entry(&install).is_err());
        std::fs::write(&shim, " ".repeat(8193)).unwrap();
        assert!(vscode_cli_entry(&install).is_err());
    }
}
