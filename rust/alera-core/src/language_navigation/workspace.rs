//! Bounded, read-only navigation contract for an authorized remote workspace.
//! Host code must select the workspace and locally approved provider before
//! calling this adapter. Requests contain no executable, environment or URI.
use super::{
    providers::lsp_language_id,
    server::{
        line_spans, navigation_text_hash, utf16_position, LspSession, NavigationKind,
        NavigationLocation, NavigationResult, MAX_DOCUMENT,
    },
};
use crate::workspace_files::{read_workspace_text_snapshot_from_root, WorkspaceFileRoot};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io,
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const MAX_RELATIVE_PATH: usize = 4096;
const MAX_TARGET_BYTES: usize = 16 * 1024 * 1024;

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn changed() -> io::Error {
    io::Error::new(
        io::ErrorKind::WouldBlock,
        "Workspace text changed; reload before navigating",
    )
}

fn sha256(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))
}

fn relative_path_valid(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= MAX_RELATIVE_PATH
        && !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && path.split('/').all(|part| {
            part != "."
                && part != ".."
                && crate::workspace_files::mobile_workspace_leaf_name_is_safe(std::ffi::OsStr::new(
                    part,
                ))
        })
        && Path::new(path)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        && !crate::workspace_files::is_protected_workspace_path(Path::new(path))
}

fn target_relative(root: &Path, path: &Path) -> Option<String> {
    let parts = path
        .strip_prefix(root)
        .ok()?
        .components()
        .map(|part| match part {
            Component::Normal(value) => value.to_str(),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    let relative = parts.join("/");
    relative_path_valid(&relative).then_some(relative)
}

fn read_text(root: &WorkspaceFileRoot, relative: &str) -> io::Result<String> {
    if !relative_path_valid(relative) {
        return Err(invalid("Invalid workspace navigation path"));
    }
    read_workspace_text_snapshot_from_root(root, relative, MAX_DOCUMENT as u64)
        .map_err(|_| invalid("Navigation requires a bounded regular UTF-8 workspace file"))?
        .ok_or_else(|| invalid("Navigation requires a UTF-8 text file"))
}

fn byte_offset_for_utf16(text: &str, offset: usize) -> Option<usize> {
    let mut units = 0usize;
    for (byte, ch) in text.char_indices() {
        if units == offset {
            return Some(byte);
        }
        units += ch.len_utf16();
        if units > offset {
            return None;
        }
    }
    (units == offset).then_some(text.len())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkspaceNavigationRequest {
    pub relative_path: String,
    /// SHA-256 of the last acknowledged on-disk source snapshot.
    pub expected_sha256: String,
    /// Exact current draft (may contain unsaved edits).
    pub text: String,
    /// Zero-based UTF-16 document offset, as used by Flutter.
    pub caret_utf16: usize,
    pub kind: NavigationKind,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceNavigationLocation {
    pub relative_path: String,
    /// Zero-based LSP line and UTF-16 character.
    pub line: usize,
    pub character: usize,
    /// Target snapshot used for the coordinates. Clients must verify before
    /// navigating to a file which may have changed since the query.
    pub sha256: String,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceNavigationResult {
    pub source_sha256: String,
    pub locations: Vec<WorkspaceNavigationLocation>,
    pub rejected: usize,
    pub truncated: bool,
}

pub struct PreparedWorkspaceNavigation {
    root: WorkspaceFileRoot,
    path: PathBuf,
    request: WorkspaceNavigationRequest,
    language_id: &'static str,
    caret_byte: usize,
}

impl PreparedWorkspaceNavigation {
    pub fn prepare(
        root: WorkspaceFileRoot,
        request: WorkspaceNavigationRequest,
    ) -> io::Result<Self> {
        if !relative_path_valid(&request.relative_path)
            || request.text.len() > MAX_DOCUMENT
            || request.text.contains('\0')
            || request.expected_sha256.len() != 64
            || !request
                .expected_sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(invalid("Invalid navigation source snapshot"));
        }
        // Check the pinned no-follow root before resolving any filesystem
        // aliases for the local LSP URI.
        let on_disk = read_text(&root, &request.relative_path)?;
        if sha256(&on_disk) != request.expected_sha256 {
            return Err(changed());
        }
        let path = dunce::canonicalize(root.canonical_path().join(&request.relative_path))?;
        if target_relative(root.canonical_path(), &path).is_none() {
            return Err(invalid("Navigation source is outside the workspace"));
        }
        let language_id = lsp_language_id(&path)
            .ok_or_else(|| invalid("Unsupported navigation source language"))?;
        let caret_byte = byte_offset_for_utf16(&request.text, request.caret_utf16)
            .filter(|byte| utf16_position(&request.text, *byte).is_some())
            .ok_or_else(|| invalid("Invalid UTF-16 editor caret"))?;
        Ok(Self {
            root,
            path,
            request,
            language_id,
            caret_byte,
        })
    }

    pub fn root(&self) -> &Path {
        self.root.canonical_path()
    }
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn verify_source(&self) -> io::Result<()> {
        let on_disk = read_text(&self.root, &self.request.relative_path)?;
        if sha256(&on_disk) != self.request.expected_sha256
            || dunce::canonicalize(self.root().join(&self.request.relative_path))? != self.path
        {
            return Err(changed());
        }
        Ok(())
    }

    pub fn navigate(
        &self,
        session: &mut LspSession,
        timeout: Duration,
        canceled: &AtomicBool,
    ) -> io::Result<WorkspaceNavigationResult> {
        if session.workspace_root() != self.root() {
            return Err(invalid("Language server belongs to another workspace"));
        }
        self.verify_source()?;
        let deadline = Instant::now() + timeout;
        let result = session.navigate(
            self.request.kind,
            &self.path,
            self.language_id,
            &self.request.text,
            self.caret_byte,
            timeout,
            canceled,
        )?;
        self.verify_source()?;
        self.convert(result, deadline, canceled)
    }

    fn convert(
        &self,
        found: NavigationResult,
        deadline: Instant,
        canceled: &AtomicBool,
    ) -> io::Result<WorkspaceNavigationResult> {
        let mut result = WorkspaceNavigationResult {
            source_sha256: sha256(&self.request.text),
            locations: Vec::new(),
            rejected: found.rejected,
            truncated: found.truncated,
        };
        // Cache at most one target and its digest; do not retain a project of
        // file contents. All reads use the held no-follow workspace root.
        let mut cached: Option<(PathBuf, String, String)> = None;
        let mut total = 0usize;
        let draft_digest = result.source_sha256.clone();
        for location in found.locations {
            if canceled.load(Ordering::Acquire) {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "Language navigation canceled",
                ));
            }
            if Instant::now() >= deadline || total >= MAX_TARGET_BYTES {
                result.truncated = true;
                break;
            }
            let Some(relative) = target_relative(self.root(), &location.path) else {
                result.rejected += 1;
                continue;
            };
            let (text, digest) = if location.path == self.path {
                (self.request.text.as_str(), draft_digest.as_str())
            } else {
                if cached
                    .as_ref()
                    .is_none_or(|(path, _, _)| *path != location.path)
                {
                    let Ok(text) = read_text(&self.root, &relative) else {
                        result.rejected += 1;
                        continue;
                    };
                    total = total.saturating_add(text.len());
                    if total > MAX_TARGET_BYTES {
                        result.truncated = true;
                        break;
                    }
                    let digest = sha256(&text);
                    cached = Some((location.path.clone(), text, digest));
                }
                let (_, text, digest) = cached.as_ref().expect("cached target");
                (text.as_str(), digest.as_str())
            };
            if let Some((line, character)) = verified_position(&location, text) {
                result.locations.push(WorkspaceNavigationLocation {
                    relative_path: relative,
                    line,
                    character,
                    sha256: digest.to_owned(),
                });
            } else {
                result.rejected += 1;
            }
        }
        self.verify_source()?;
        Ok(result)
    }
}

fn verified_position(location: &NavigationLocation, text: &str) -> Option<(usize, usize)> {
    if navigation_text_hash(text) != location.text_hash {
        return None;
    }
    let line = location.line.checked_sub(1)?;
    let column = location.column.checked_sub(1)?;
    let (start, end) = line_spans(text).nth(line)?;
    let mut chars = text[start..end].chars();
    let mut units = 0usize;
    for _ in 0..column {
        units += chars.next()?.len_utf16();
    }
    Some((line, units))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace_files::open_workspace_file_root;
    use std::fs;

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        fs::write(root.join("main.rs"), "disk\r\n").unwrap();
        (dir, root)
    }

    fn request(path: &str, text: &str, caret: usize) -> WorkspaceNavigationRequest {
        WorkspaceNavigationRequest {
            relative_path: path.into(),
            expected_sha256: sha256("disk\r\n"),
            text: text.into(),
            caret_utf16: caret,
            kind: NavigationKind::Definition,
        }
    }

    fn prepare(
        root: &Path,
        req: WorkspaceNavigationRequest,
    ) -> io::Result<PreparedWorkspaceNavigation> {
        PreparedWorkspaceNavigation::prepare(
            open_workspace_file_root(root.to_str().unwrap()).unwrap(),
            req,
        )
    }

    #[test]
    fn remote_navigation_rejects_stale_baseline_invalid_utf16_and_protected_paths() {
        let (_dir, root) = fixture();
        for path in [
            "../main.rs",
            "C:/main.rs",
            "/main.rs",
            "./main.rs",
            "a\\main.rs",
            ".git/secret.rs",
            ".git./secret.rs",
            "NUL.rs",
            "main.rs ",
            "main.rs:stream",
        ] {
            assert!(prepare(&root, request(path, "x", 1)).is_err(), "{path}");
        }
        assert!(prepare(&root, request("main.rs", "🦀", 1)).is_err());
        assert!(prepare(&root, request("main.rs", "x\r\ny", 2)).is_err());
        let mut stale = request("main.rs", "hello", 1);
        stale.expected_sha256 = sha256("old");
        assert_eq!(
            prepare(&root, stale).err().unwrap().kind(),
            io::ErrorKind::WouldBlock
        );
        let prepared = prepare(&root, request("main.rs", "🦀foo", 2)).unwrap();
        assert_eq!(prepared.caret_byte, 4);
        fs::write(root.join("main.rs"), "changed").unwrap();
        assert!(prepared.verify_source().is_err());
    }

    #[test]
    fn remote_results_verify_digests_and_convert_scalar_columns_to_utf16() {
        let (_dir, root) = fixture();
        let draft = "🦀foo\r\n";
        let target = "中文🦀bar\r\n";
        fs::write(root.join("other.rs"), target).unwrap();
        let prepared = prepare(&root, request("main.rs", draft, 2)).unwrap();
        let locations = vec![
            NavigationLocation {
                path: root.join("main.rs"),
                line: 1,
                column: 2,
                text_hash: navigation_text_hash(draft),
            },
            NavigationLocation {
                path: root.join("other.rs"),
                line: 1,
                column: 4,
                text_hash: navigation_text_hash(target),
            },
            NavigationLocation {
                path: root.join("other.rs"),
                line: 1,
                column: 4,
                text_hash: navigation_text_hash("stale"),
            },
            NavigationLocation {
                path: root.join(".git/secret.rs"),
                line: 1,
                column: 1,
                text_hash: 0,
            },
        ];
        let result = prepared
            .convert(
                NavigationResult {
                    locations,
                    rejected: 1,
                    truncated: false,
                },
                Instant::now() + Duration::from_secs(1),
                &AtomicBool::new(false),
            )
            .unwrap();
        assert_eq!(result.source_sha256, sha256(draft));
        assert_eq!(result.rejected, 3);
        assert_eq!(
            result.locations,
            vec![
                WorkspaceNavigationLocation {
                    relative_path: "main.rs".into(),
                    line: 0,
                    character: 2,
                    sha256: sha256(draft)
                },
                WorkspaceNavigationLocation {
                    relative_path: "other.rs".into(),
                    line: 0,
                    character: 4,
                    sha256: sha256(target)
                },
            ]
        );
        assert_eq!(
            fs::read_to_string(root.join("main.rs")).unwrap(),
            "disk\r\n"
        );
    }

    #[test]
    fn remote_contract_has_no_launch_parameters() {
        let value = serde_json::json!({
            "relativePath":"main.rs", "expectedSha256":sha256("disk\r\n"),
            "text":"foo", "caretUtf16":1, "kind":"implementation",
        });
        assert!(serde_json::from_value::<WorkspaceNavigationRequest>(value.clone()).is_ok());
        let mut unknown = value;
        unknown["executable"] = serde_json::json!("unreviewed");
        assert!(serde_json::from_value::<WorkspaceNavigationRequest>(unknown).is_err());
    }
}
