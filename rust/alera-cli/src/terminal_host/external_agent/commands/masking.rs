//! Takes obvious keys out of what a command prints, and what would only confuse
//! a reader. It recognizes shapes, so it cannot find every secret.

use std::sync::LazyLock;

use regex::Regex;

use crate::terminal_host::diagnostics::redaction::{redact, REDACTED};

static SHAPES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|sk-[A-Za-z0-9_-]{20,}",
        r"|xox[abprs]-[A-Za-z0-9-]{10,}|AKIA[0-9A-Z]{16}|AIza[0-9A-Za-z_-]{30,}",
        r"|eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}",
        r"|https://hooks\.slack\.com/services/\S+|(?i)://[^/\s:@]+:[^/\s@]+@",
    ))
    .expect("the key shapes are valid")
});
static CONTROL_SEQUENCE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(\x07|\x1b\\)")
        .expect("the pattern is valid")
});

pub(super) fn mask_line(line: &str) -> String {
    let plain = CONTROL_SEQUENCE.replace_all(line, "");
    let plain: String = plain
        .chars()
        .filter(|c| !c.is_control() || *c == '\t')
        .collect();
    let redacted = redact(&plain);
    SHAPES.replace_all(&redacted, REDACTED).into_owned()
}

/// Keeps track of a private key that spans lines.
#[derive(Default)]
pub(super) struct Masker {
    in_key: bool,
}

impl Masker {
    pub(super) fn line(&mut self, line: &str) -> String {
        if line.contains("PRIVATE KEY-----") {
            self.in_key = line.contains("-----BEGIN") && !line.contains("-----END");
            return REDACTED.to_owned();
        }
        match self.in_key {
            true => REDACTED.to_owned(),
            false => mask_line(line),
        }
    }
}
