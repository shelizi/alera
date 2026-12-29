//! High-risk change detection for `alera.check_assignment`.
//! Reports only rule labels and locations; suspected secret values are never
//! copied into the output.
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_CHECK_RISKS: usize = 30;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptanceRisk {
    pub category: &'static str,
    pub path: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RiskScanResult {
    pub risks: Vec<AcceptanceRisk>,
    pub summary: BTreeMap<&'static str, usize>,
    pub omitted: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct ScannedFile<'a> {
    pub path: &'a str,
    pub change: &'static str,
    pub patch_text: &'a str,
}

const SECRET_FILE_NAMES: &[&str] = &[
    ".env",
    ".npmrc",
    ".pypirc",
    "credentials.json",
    "id_rsa",
    "id_ed25519",
    "id_ecdsa",
    "id_dsa",
    "secrets.json",
    "secrets.yaml",
    "secrets.yml",
    "secrets.toml",
];

const SECRET_EXTENSIONS: &[&str] = &[
    ".pem", ".key", ".p12", ".pfx", ".jks", ".keystore", ".secret",
];

const SECRET_TEMPLATE_SUFFIXES: &[&str] = &[".example", ".sample", ".template", ".dist"];

const SECRET_ASSIGNMENT_KEYS: &[&str] = &[
    "password",
    "passwd",
    "secret",
    "api_key",
    "apikey",
    "access_token",
    "auth_token",
    "private_key",
    "client_secret",
];

const PLACEHOLDER_TOKENS: &[&str] = &[
    "example",
    "sample",
    "dummy",
    "placeholder",
    "changeme",
    "your_",
    "your-",
    "replace_me",
    "fake",
    "redacted",
    "todo",
    "xxx",
    "test",
    "localhost",
];

const DB_PATH_TOKENS: &[&str] = &[
    "migration",
    "migrations/",
    "schema",
    "_store.rs",
    "drift",
    "/db/",
    "database",
];

const DB_EXTENSIONS: &[&str] = &[".sql", ".sqlite", ".sqlite3", ".db"];

const DB_SQL_PATTERNS: &[&str] = &[
    "drop table",
    "drop column",
    "delete from",
    "truncate table",
    "alter table",
    "create table",
    "pragma ",
];

const AUTH_PATH_TOKENS: &[&str] = &[
    "auth",
    "oauth",
    "permission",
    "permissions",
    "acl",
    "rbac",
    "policy",
    "token",
    "credential",
    "keystore",
    "keyring",
    "security",
    "login",
    "crypto",
    "cert",
    "tls",
    "ssl",
    "sudo",
    "sandbox",
    "capabilities",
    "entitlements",
    "androidmanifest.xml",
    "info.plist",
];

const AUTH_LINE_PATTERNS: &[&str] = &[
    "chmod",
    "chown",
    "allow_all",
    "dangerously",
    "disable_verify",
    "insecure",
    "skip_verify",
    "bypass",
];

const TEST_DECL_PATTERNS: &[&str] = &[
    "#[test]",
    "#[tokio::test]",
    "test(",
    "testwidgets(",
    "it(",
    "def test_",
    "func test",
];

const TEST_SKIP_PATTERNS: &[&str] = &[
    "#[ignore",
    ".skip(",
    "test.skip",
    "it.skip",
    "pytest.mark.skip",
];

fn normalize(path: &str) -> String {
    path.replace('\\', "/").to_ascii_lowercase()
}

fn file_name(path_lower: &str) -> &str {
    path_lower.rsplit('/').next().unwrap_or(path_lower)
}

fn is_test_path(path_lower: &str) -> bool {
    let name = file_name(path_lower);
    name.ends_with("_test.rs")
        || name.ends_with("_tests.rs")
        || name.ends_with("_test.dart")
        || name.ends_with(".test.ts")
        || name.ends_with(".test.tsx")
        || name.ends_with(".test.js")
        || name.ends_with(".spec.ts")
        || name.ends_with(".spec.tsx")
        || name.ends_with(".spec.js")
        || (name.starts_with("test_") && name.ends_with(".py"))
        || name.ends_with("_test.py")
        || path_lower.starts_with("tests/")
        || path_lower.starts_with("test/")
        || path_lower.contains("/tests/")
        || path_lower.contains("/test/")
        || path_lower.contains("/__tests__/")
}

fn is_secret_path(path_lower: &str) -> bool {
    let name = file_name(path_lower);
    if SECRET_TEMPLATE_SUFFIXES
        .iter()
        .any(|suffix| name.ends_with(suffix))
    {
        return false;
    }
    if SECRET_FILE_NAMES.contains(&name) || name.starts_with(".env.") {
        return true;
    }
    SECRET_EXTENSIONS.iter().any(|ext| name.ends_with(ext))
}

fn has_token_prefix(line: &str, prefix: &str, min_tail: usize) -> bool {
    let mut from = 0;
    while let Some(pos) = line[from..].find(prefix) {
        let start = from + pos + prefix.len();
        let tail_len = line[start..]
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
            .count();
        if tail_len >= min_tail {
            return true;
        }
        from = start;
    }
    false
}

fn has_aws_access_key(line: &str) -> bool {
    let bytes = line.as_bytes();
    if bytes.len() < 20 {
        return false;
    }
    for i in 0..=bytes.len() - 20 {
        if &bytes[i..i + 4] == b"AKIA"
            && bytes[i + 4..i + 20]
                .iter()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        {
            return true;
        }
    }
    false
}

fn has_generic_secret_assignment(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    if lower.contains("process.env")
        || lower.contains("std::env")
        || lower.contains("env::var")
        || lower.contains("os.environ")
        || lower.contains("platform.environment")
    {
        return false;
    }
    for key in SECRET_ASSIGNMENT_KEYS {
        let mut from = 0;
        while let Some(idx) = lower[from..].find(key) {
            let after_key = from + idx + key.len();
            let rest = line[after_key..].trim_start();
            let sep = rest.strip_prefix('=').or_else(|| rest.strip_prefix(':'));
            if let Some(val_part) = sep.map(str::trim_start) {
                let first = val_part.as_bytes().first().copied();
                if matches!(first, Some(b'"' | b'\'')) {
                    let quote = first.unwrap() as char;
                    let inner = &val_part[1..];
                    if let Some(end) = inner.find(quote) {
                        let candidate = inner[..end].trim();
                        let cand_lower = candidate.to_ascii_lowercase();
                        let placeholder = candidate.len() < 6
                            || candidate.starts_with('$')
                            || candidate.starts_with('<')
                            || candidate.starts_with('{')
                            || PLACEHOLDER_TOKENS
                                .iter()
                                .any(|tok| cand_lower.contains(tok));
                        if !placeholder {
                            return true;
                        }
                    }
                }
            }
            from = after_key;
        }
    }
    false
}

fn secret_rule(line: &str) -> Option<&'static str> {
    if line.contains("-----BEGIN ") && line.contains("PRIVATE KEY-----") {
        return Some("suspected private key header (value redacted)");
    }
    if has_aws_access_key(line) {
        return Some("suspected AWS access key (value redacted)");
    }
    for prefix in ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"] {
        if has_token_prefix(line, prefix, 20) {
            return Some("suspected GitHub token (value redacted)");
        }
    }
    for prefix in ["xoxb-", "xoxp-", "xoxa-", "xoxr-", "xoxs-"] {
        if has_token_prefix(line, prefix, 12) {
            return Some("suspected Slack token (value redacted)");
        }
    }
    if has_token_prefix(line, "AIza", 35) {
        return Some("suspected Google API key (value redacted)");
    }
    if has_token_prefix(line, "sk-", 20) {
        return Some("suspected API secret key (value redacted)");
    }
    if has_generic_secret_assignment(line) {
        return Some("suspected hardcoded secret assignment (value redacted)");
    }
    None
}

fn count_test_decls(line_lower: &str) -> usize {
    let trimmed = line_lower.trim_start();
    TEST_DECL_PATTERNS
        .iter()
        .filter(|pattern| trimmed.starts_with(**pattern))
        .count()
}

pub fn scan_acceptance_risks(files: &[ScannedFile<'_>]) -> RiskScanResult {
    let mut seen: BTreeSet<(&'static str, String, &'static str)> = BTreeSet::new();
    let mut out = RiskScanResult::default();
    let mut push = |category: &'static str, path: &str, reason: &'static str| {
        if !seen.insert((category, path.to_owned(), reason)) {
            return;
        }
        *out.summary.entry(category).or_insert(0) += 1;
        if out.risks.len() < MAX_CHECK_RISKS {
            out.risks.push(AcceptanceRisk {
                category,
                path: path.to_owned(),
                reason: reason.to_owned(),
            });
        } else {
            out.omitted += 1;
        }
    };

    for file in files {
        let lower_path = normalize(file.path);
        if is_secret_path(&lower_path) {
            push("secret", file.path, "sensitive credential or key file touched");
        }
        if file.change == "deleted" && is_test_path(&lower_path) {
            push("deletedTest", file.path, "test file deleted");
        }
        if DB_PATH_TOKENS.iter().any(|tok| lower_path.contains(tok))
            || DB_EXTENSIONS.iter().any(|ext| lower_path.ends_with(ext))
        {
            push("database", file.path, "database or migration file changed");
        }
        if AUTH_PATH_TOKENS.iter().any(|tok| lower_path.contains(tok)) {
            push(
                "authOrPermissions",
                file.path,
                "auth, permission, or security file changed",
            );
        }

        let mut added_tests = 0usize;
        let mut removed_tests = 0usize;
        for line in file.patch_text.lines() {
            if line.starts_with("+++") || line.starts_with("---") || line.starts_with("@@") {
                continue;
            }
            if let Some(added) = line.strip_prefix('+') {
                let lower = added.to_ascii_lowercase();
                if let Some(reason) = secret_rule(added) {
                    push("secret", file.path, reason);
                }
                if DB_SQL_PATTERNS.iter().any(|pat| lower.contains(pat)) {
                    push("database", file.path, "SQL schema or destructive statement added");
                }
                if AUTH_LINE_PATTERNS.iter().any(|pat| lower.contains(pat)) {
                    push(
                        "authOrPermissions",
                        file.path,
                        "permission or verification pattern added",
                    );
                }
                if TEST_SKIP_PATTERNS.iter().any(|pat| lower.contains(pat)) {
                    push("deletedTest", file.path, "test skip or ignore marker added");
                }
                added_tests += count_test_decls(&lower);
            } else if let Some(removed) = line.strip_prefix('-') {
                let lower = removed.to_ascii_lowercase();
                if DB_SQL_PATTERNS.iter().any(|pat| lower.contains(pat)) {
                    push("database", file.path, "SQL schema or destructive statement removed");
                }
                removed_tests += count_test_decls(&lower);
            }
        }
        if file.change != "deleted" && removed_tests > added_tests {
            push("deletedTest", file.path, "net test declarations removed");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_secrets_without_echoing_values_and_skips_placeholders() {
        let fake_tok = format!("{}AbCdEfGhIjKlMnOpQrStUvWx", "ghp_");
        let patch = format!(
            "+let tok = \"{fake_tok}\";\n+let dummy = \"placeholder_value\";\n+let env = std::env::var(\"API_KEY\");\n"
        );
        let result = scan_acceptance_risks(&[
            ScannedFile {
                path: "src/config.rs",
                change: "modified",
                patch_text: &patch,
            },
            ScannedFile {
                path: ".env.example",
                change: "modified",
                patch_text: "+API_KEY=\"example\"\n",
            },
            ScannedFile {
                path: ".env.local",
                change: "added",
                patch_text: "",
            },
        ]);
        assert_eq!(result.summary["secret"], 2);
        let serialized = serde_json::to_string(&result.risks).unwrap();
        assert!(!serialized.contains(&fake_tok));
        assert!(result.risks.iter().any(|r| r.path == ".env.local"));
        assert!(!result.risks.iter().any(|r| r.path == ".env.example"));
    }

    #[test]
    fn flags_deleted_tests_database_and_auth_changes() {
        let result = scan_acceptance_risks(&[
            ScannedFile {
                path: "rust/alera-core/src/foo_test.rs",
                change: "deleted",
                patch_text: "",
            },
            ScannedFile {
                path: "src/service.rs",
                change: "modified",
                patch_text: "-#[test]\n-fn old_case() {}\n+#[ignore]\n+fn skipped() {}\n",
            },
            ScannedFile {
                path: "src/runtime/room_store.rs",
                change: "modified",
                patch_text: "+sqlx::query(\"DROP TABLE oldData\")\n",
            },
            ScannedFile {
                path: "src/auth/policy.rs",
                change: "modified",
                patch_text: "+let skip_verify = true;\n",
            },
        ]);
        assert!(result.summary.get("deletedTest").copied().unwrap_or(0) >= 2);
        assert!(result.summary.get("database").copied().unwrap_or(0) >= 2);
        assert!(result.summary.get("authOrPermissions").copied().unwrap_or(0) >= 2);
    }
}
