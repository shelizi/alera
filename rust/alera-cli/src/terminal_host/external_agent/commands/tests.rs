use std::collections::BTreeMap;

use super::masking::{mask_line, Masker};
use super::{environment, folder_of, refusals};
use crate::terminal_host::external_agent::ErrorCode;

#[test]
fn publishing_remote_access_and_deleting_outside_are_refused() {
    for command in [
        "git push",
        "cargo test && git -C . push origin main",
        "cmd /c gh pr create",
        "cargo publish",
        "npm run deploy",
        "terraform apply",
        "ssh host ls",
        "alera status",
        "git worktree remove ../other",
        "rm -rf ../other",
        "del /q C:\\Users\\someone\\file",
        "rmdir /s /q %USERPROFILE%",
    ] {
        assert!(refusals::refused(command), "{command}");
    }
    for command in [
        "cargo test -p alera-cli",
        "git status && git diff",
        "rg push src",
        "rm -rf target/tmp",
        "del /q build\\a.txt",
        "flutter analyze",
        "pnpm install",
    ] {
        assert!(!refusals::refused(command), "{command}");
    }
    assert!(refusals::runs_cargo("cd rust && cargo check"));
    assert!(!refusals::runs_cargo("rg cargo-deny"));
}

#[test]
fn a_command_gets_no_token_key_or_login() {
    let all: BTreeMap<String, String> = [
        ("Path", "tools"),
        ("ALERA_MANAGEMENT_MCP_TOKEN", "x"),
        ("ALERA_AGENT_HOOK_TOKEN", "x"),
        ("OPENAI_API_KEY", "x"),
        ("GITHUB_TOKEN", "x"),
        ("AWS_SECRET_ACCESS_KEY", "x"),
        ("SSH_AUTH_SOCK", "x"),
        ("CARGO_REGISTRY_TOKEN", "x"),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_owned(), value.to_owned()))
    .collect();
    let kept = environment::filtered(all);
    assert_eq!(kept.get("Path").map(String::as_str), Some("tools"));
    assert!(kept.values().all(|value| value != "x"));
    assert_eq!(kept["GIT_TERMINAL_PROMPT"], "0");
    assert_eq!(kept["GIT_CONFIG_VALUE_0"], "");
}

#[test]
fn obvious_keys_are_masked_and_ordinary_output_is_kept() {
    let fake = format!("ghp_{}", "a".repeat(36));
    assert!(!mask_line(&format!("use {fake} now")).contains(&fake));
    assert!(!mask_line("remote https://user:hunter22@host/x").contains("hunter22"));
    assert_eq!(
        mask_line("\x1b[31merror\x1b[0m: 3 tests failed"),
        "error: 3 tests failed"
    );
    let mut masker = Masker::default();
    masker.line("-----BEGIN PRIVATE KEY-----");
    assert!(!masker.line("MIIEvQIBADANBg").contains("MIIE"));
    masker.line("-----END PRIVATE KEY-----");
    assert_eq!(masker.line("done"), "done");
}

#[test]
fn a_command_starts_only_inside_its_worktree() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir(folder.path().join("rust")).unwrap();
    std::fs::write(folder.path().join("file"), "").unwrap();
    assert!(folder_of(folder.path(), "").is_ok());
    assert!(folder_of(folder.path(), "rust").is_ok());
    for cwd in ["..", "rust/../..", "/", "C:/Windows", "a\\..", "file"] {
        let refused = folder_of(folder.path(), cwd).unwrap_err().code;
        assert_eq!(refused, ErrorCode::PathDenied, "{cwd}");
    }
}
