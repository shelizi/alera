//! Finds what the user may not want to send to a server: keys, passwords and
//! folders of this computer. It only points at them and changes nothing.
use regex::Regex;
use serde::Serialize;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum FindingKind {
    Secret,
    UrlPassword,
    Path,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Finding {
    pub kind: FindingKind,
    /// From 1, as an editor counts.
    pub line: usize,
    /// In UTF-16 units of the whole text.
    pub start: usize,
    pub length: usize,
    pub excerpt: String,
}

const MAX_EXCERPT: usize = 60;
/// Ends a path or a key also in Chinese and Japanese text.
const REST: &str = r#"[^\s"'`<>，。；、：！？）」』】)]"#;

static RULES: LazyLock<Vec<(FindingKind, Regex)>> = LazyLock::new(|| {
    use FindingKind::{Path, Secret, UrlPassword};
    let rules = [
        (UrlPassword, r"(?i)([a-z][a-z0-9+.-]*://[^\s/:@]+:[^\s/@]+@REST*)".to_owned()),
        (UrlPassword, r"(?i)(https?://REST*[?&](?:access_?token|api_?key|key|token|secret|password|sig|signature)=REST+)".to_owned()),
        (Secret, r"(-----BEGIN [A-Z ]*PRIVATE KEY-----)".to_owned()),
        (Secret, r"\b((?:sk|pk|rk)[-_][A-Za-z0-9_-]{12,}|gh[pousr]_[A-Za-z0-9]{16,}|github_pat_[A-Za-z0-9_]{16,}|glpat-[A-Za-z0-9_-]{12,}|xox[abeprs]-[A-Za-z0-9-]{10,}|(?:AKIA|ASIA)[0-9A-Z]{16}|AIza[0-9A-Za-z_-]{20,}|ya29\.[0-9A-Za-z_-]{16,}|npm_[A-Za-z0-9]{20,}|hf_[A-Za-z0-9]{16,}|eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{4,}REST*)".to_owned()),
        (Secret, r"(?i)\b(bearer\s+[A-Za-z0-9._~+/=-]{12,})".to_owned()),
        (Secret, r"(?i)((?:password|passwd|passphrase|pwd|token|secret|api[ _-]?key|access[ _-]?key|credential|密碼|密码|金鑰|密鑰|密钥|權杖|令牌|パスワード|トークン)\s*(?:[:=：＝]|是|为|為|は|\bis\b)\s*REST{4,})".to_owned()),
        (Path, r"(?:^|[^A-Za-z0-9])([A-Za-z]:[\\/]REST*)".to_owned()),
        (Path, r"(\\\\[^\s\\]+\\REST+)".to_owned()),
        (Path, r"(?:^|[^A-Za-z0-9_./~-])((?:~|/(?:home|Users|root|mnt|media|opt|srv|var|etc|tmp|Volumes|private|data))/REST*)".to_owned()),
        (Path, r"(?i)((?:%(?:USERPROFILE|APPDATA|LOCALAPPDATA|HOMEPATH)%|\$\{?HOME\}?|\$env:USERPROFILE)REST*)".to_owned()),
    ];
    rules
        .into_iter()
        .filter_map(|(kind, rule)| Some((kind, Regex::new(&rule.replace("REST", REST)).ok()?)))
        .collect()
});

/// A long run of letters and digits that no word looks like.
static LONG: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"[A-Za-z0-9_+=-]{32,}").ok());

fn random(text: &str) -> bool {
    let digits = text.bytes().filter(u8::is_ascii_digit).count();
    let letters = text.bytes().filter(u8::is_ascii_alphabetic).count();
    digits >= 4 && letters >= 4 && uuid::Uuid::parse_str(text).is_err()
}

pub(crate) fn check(text: &str) -> Vec<Finding> {
    let mut found: Vec<(FindingKind, std::ops::Range<usize>)> = Vec::new();
    let mut add = |kind: FindingKind, range: std::ops::Range<usize>| {
        let apart =
            |known: &std::ops::Range<usize>| range.end <= known.start || known.end <= range.start;
        if found.iter().all(|(_, known)| apart(known)) {
            found.push((kind, range));
        }
    };
    for (kind, rule) in RULES.iter() {
        for captures in rule.captures_iter(text) {
            if let Some(part) = captures.get(1) {
                add(*kind, part.range());
            }
        }
    }
    for part in LONG.iter().flat_map(|rule| rule.find_iter(text)) {
        if random(part.as_str()) {
            add(FindingKind::Secret, part.range());
        }
    }
    found.sort_by_key(|(_, range)| range.start);
    let units = |text: &str| text.encode_utf16().count();
    found
        .into_iter()
        .map(|(kind, range)| {
            let (before, part) = (&text[..range.start], &text[range]);
            let excerpt: String = part.chars().take(MAX_EXCERPT).collect();
            Finding {
                kind,
                line: before.matches('\n').count() + 1,
                start: units(before),
                length: units(part),
                excerpt,
            }
        })
        .collect()
}
