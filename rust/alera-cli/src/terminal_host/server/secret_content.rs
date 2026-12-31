//! Secrets told by what a file holds: keys of well known shapes, and the lines
//! of files that are secrets by their name, which stay secrets after they were
//! renamed or copied. Another form of the same value is not found.
use super::peer_files::is_reparse_or_symlink;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashSet};
use std::path::Path;
use std::sync::OnceLock;

/// Shapes that are hardly anything else.
const KEY_SHAPES: [&str; 12] = [
    r"-----BEGIN [A-Z ]{0,20}PRIVATE KEY( BLOCK)?-----",
    r"\b(AKIA|ASIA)[0-9A-Z]{16}\b",
    r"\bgh[pousr]_[A-Za-z0-9]{36}",
    r"\bgithub_pat_[A-Za-z0-9_]{60}",
    r"\bsk-ant-[A-Za-z0-9_-]{32}",
    r"\bsk-(proj|svcacct)-[A-Za-z0-9_-]{32}",
    r"\bsk-[A-Za-z0-9]{48}\b",
    r"\bxox[abprs]-[0-9]{6,}-[A-Za-z0-9-]{10}",
    r"\bAIza[0-9A-Za-z_-]{35}",
    r"\b[sr]k_live_[A-Za-z0-9]{24}",
    r"\bglpat-[A-Za-z0-9_-]{20}",
    r"\bnpm_[A-Za-z0-9]{36}\b",
];

pub(super) fn holds_key(content: &[u8]) -> bool {
    static SHAPES: OnceLock<regex::bytes::RegexSet> = OnceLock::new();
    let shapes = SHAPES
        .get_or_init(|| regex::bytes::RegexSet::new(KEY_SHAPES).expect("the shapes are valid"));
    shapes.is_match(content)
}

/// Shorter lines say too little.
const MIN_LINE: usize = 8;
/// One line this long is enough to tell where it came from.
const LONG_LINE: usize = 32;
const MAX_SOURCES: usize = 200;
const MAX_SOURCE_BYTES: u64 = 256 * 1024;
const MAX_LOOKED: usize = 50_000;
/// Made by tools, and too large to look through.
const SKIPPED: [&str; 11] = [
    ".git",
    "node_modules",
    "target",
    "build",
    ".dart_tool",
    ".gradle",
    ".venv",
    "venv",
    "vendor",
    "Pods",
    ".next",
];

/// Whether what this file holds is a secret. Narrower than the rule for what is
/// sent: source code with `token` in its name shares lines with other code.
fn holds_secrets(relative: &Path) -> bool {
    let name = relative.file_name().unwrap_or_default();
    let name = name.to_string_lossy().to_ascii_lowercase();
    let kind = name.rsplit_once('.').map_or("", |(_, kind)| kind);
    if ["example", "sample", "template"]
        .iter()
        .any(|word| name.contains(word))
        || kind == "pub"
    {
        return false;
    }
    let env = name == ".env" || name.starts_with(".env.") || name.ends_with(".env");
    let login = matches!(
        name.as_str(),
        "netrc"
            | ".netrc"
            | "_netrc"
            | "git-credentials"
            | ".git-credentials"
            | ".npmrc"
            | ".pypirc"
            | "id_rsa"
            | "id_dsa"
            | "id_ecdsa"
            | "id_ed25519"
    );
    let key = [
        "pem", "key", "pfx", "p12", "p8", "jks", "keystore", "kdbx", "ppk", "asc", "gpg",
    ]
    .contains(&kind);
    let data = [
        "",
        "json",
        "yaml",
        "yml",
        "toml",
        "txt",
        "ini",
        "conf",
        "properties",
    ]
    .contains(&kind);
    let words = [
        "secret",
        "credential",
        "password",
        "token",
        "apikey",
        "api_key",
        "api-key",
    ];
    let worded = data && words.iter().any(|word| name.contains(word));
    let kept = relative.components().any(|part| {
        let part = part.as_os_str().to_string_lossy();
        matches!(
            part.as_ref(),
            ".ssh" | ".aws" | ".gnupg" | ".docker" | ".kube" | ".azure"
        )
    });
    env || login || key || worded || kept
}

fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Of each line that says enough, and whether it is a long one.
fn lines(content: &[u8]) -> BTreeSet<(String, bool)> {
    if content.contains(&0) {
        return BTreeSet::new();
    }
    content
        .split(|byte| *byte == b'\n')
        .map(<[u8]>::trim_ascii)
        .filter(|line| line.len() >= MIN_LINE && !line.starts_with(b"#"))
        .map(|line| (digest(line)[..16].to_owned(), line.len() >= LONG_LINE))
        .collect()
}

/// What secret files held, without holding it: only digests.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Prints {
    whole: BTreeSet<String>,
    files: BTreeSet<Vec<(String, bool)>>,
}

impl Prints {
    pub(super) fn add(&mut self, content: &[u8]) {
        // Something as short as `true` is in too many files.
        if content.trim_ascii().len() < MIN_LINE {
            return;
        }
        self.whole.insert(digest(content));
        let lines: Vec<_> = lines(content).into_iter().collect();
        if !lines.is_empty() {
            self.files.insert(lines);
        }
    }

    pub(super) fn merge(&mut self, other: Prints) {
        self.whole.extend(other.whole);
        self.files.extend(other.files);
    }

    /// Changes whenever something was added.
    pub(super) fn stamp(&self) -> String {
        let all = serde_json::to_vec(self).unwrap_or_default();
        digest(&all)[..16].to_owned()
    }

    /// The same content, or enough lines of one of the files.
    pub(super) fn matches(&self, content: &[u8]) -> bool {
        if self.whole.contains(&digest(content)) {
            return true;
        }
        if self.files.is_empty() {
            return false;
        }
        let found: HashSet<String> = lines(content).into_iter().map(|line| line.0).collect();
        self.files.iter().any(|file| {
            let common = file.iter().filter(|line| found.contains(&line.0));
            let (mut count, mut long) = (0, false);
            for line in common {
                count += 1;
                long |= line.1;
            }
            long || count == file.len() || count >= 2 && count * 2 >= file.len()
        })
    }

    /// The secret files of a worktree, also those Git ignores. Links are not
    /// followed. Reads the disk, so it is not called on the server actor.
    pub(super) fn of_worktree(root: &Path) -> Self {
        let mut prints = Self::default();
        let (mut looked, mut sources) = (0, 0);
        let mut folders = vec![root.to_path_buf()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                looked += 1;
                if looked > MAX_LOOKED || sources == MAX_SOURCES {
                    return prints;
                }
                let path = entry.path();
                let Ok(meta) = std::fs::symlink_metadata(&path) else {
                    continue;
                };
                if is_reparse_or_symlink(&meta) {
                    continue;
                }
                if meta.is_dir() {
                    let name = entry.file_name();
                    if !SKIPPED.iter().any(|skipped| name == *skipped) {
                        folders.push(path);
                    }
                    continue;
                }
                let relative = path.strip_prefix(root).unwrap_or(&path);
                if meta.len() <= MAX_SOURCE_BYTES && holds_secrets(relative) {
                    if let Ok(content) = std::fs::read(&path) {
                        prints.add(&content);
                        sources += 1;
                    }
                }
            }
        }
        prints
    }
}

#[cfg(test)]
#[path = "secret_content_tests.rs"]
mod tests;
