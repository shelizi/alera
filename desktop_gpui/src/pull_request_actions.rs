//! Explicit user-initiated GitHub Pull Request write actions via `gh`.
//! Comment bodies are streamed over stdin (`--body-file -`), never process argv.
use super::details::valid_compare_branch_name;
use super::*;
use std::io::{Read, Write};

pub const MAX_PR_COMMENT_SUBMIT_BYTES: usize = 8192;
const MAX_PR_EDIT_STDOUT_BYTES: u64 = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeMethod {
    MergeCommit,
    Squash,
    Rebase,
}

impl MergeMethod {
    pub const ALL: [Self; 3] = [Self::MergeCommit, Self::Squash, Self::Rebase];

    pub const fn flag(self) -> &'static str {
        match self {
            Self::MergeCommit => "--merge",
            Self::Squash => "--squash",
            Self::Rebase => "--rebase",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::MergeCommit => "Create Merge Commit",
            Self::Squash => "Squash and Merge",
            Self::Rebase => "Rebase and Merge",
        }
    }
}

pub fn validate_comment_body(raw: &str) -> Result<String, &'static str> {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let cleaned: String = normalized
        .chars()
        .filter(|ch| *ch == '\n' || *ch == '\t' || !ch.is_control())
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return Err("Comment cannot be empty.");
    }
    if trimmed.len() > MAX_PR_COMMENT_SUBMIT_BYTES {
        return Err("Comment is too long (maximum 8 KiB).");
    }
    Ok(trimmed.to_owned())
}

pub fn validate_pr_body_optional(raw: &str) -> Result<String, &'static str> {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let cleaned: String = normalized
        .chars()
        .filter(|ch| *ch == '\n' || *ch == '\t' || !ch.is_control())
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.len() > MAX_PR_COMMENT_SUBMIT_BYTES {
        return Err("Description is too long (maximum 8 KiB).");
    }
    Ok(trimmed.to_owned())
}

pub fn validate_pr_title(raw: &str) -> Result<String, &'static str> {
    let cleaned = sanitize_single_line(raw, MAX_PR_TITLE_CHARS);
    if cleaned.is_empty() {
        return Err("Title cannot be empty.");
    }
    Ok(cleaned)
}

pub fn validate_pr_branch_name(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if !valid_compare_branch_name(trimmed) {
        return Err("Enter a valid branch name.");
    }
    Ok(trimmed.to_owned())
}

pub fn parse_created_pr_number(stdout: &str, repo: &str) -> Option<u64> {
    let prefix = format!("https://github.com/{}/pull/", repo.to_ascii_lowercase());
    for token in stdout.split_whitespace() {
        let lower = token.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix(&prefix) {
            let digits: String = rest.chars().take_while(|ch| ch.is_ascii_digit()).collect();
            if let Ok(number) = digits.parse::<u64>() {
                if number > 0 {
                    return Some(number);
                }
            }
        }
    }
    None
}

fn validate_action_target(repo: &str, number: u64) -> Result<(), &'static str> {
    if number == 0 {
        return Err("Invalid pull request number.");
    }
    let normalized = github_repository(&format!("https://github.com/{repo}"))
        .ok_or("Invalid GitHub repository.")?;
    if !normalized.eq_ignore_ascii_case(repo) {
        return Err("Invalid GitHub repository.");
    }
    Ok(())
}

pub fn build_comment_args(repo: &str, number: u64) -> Result<Vec<String>, &'static str> {
    validate_action_target(repo, number)?;
    Ok(vec![
        "pr".to_owned(),
        "comment".to_owned(),
        number.to_string(),
        "--repo".to_owned(),
        repo.to_owned(),
        "--body-file".to_owned(),
        "-".to_owned(),
    ])
}

pub fn build_draft_toggle_args(
    repo: &str,
    number: u64,
    make_draft: bool,
) -> Result<Vec<String>, &'static str> {
    validate_action_target(repo, number)?;
    let mut args = vec![
        "pr".to_owned(),
        "ready".to_owned(),
        number.to_string(),
        "--repo".to_owned(),
        repo.to_owned(),
    ];
    if make_draft {
        args.push("--undo".to_owned());
    }
    Ok(args)
}

pub fn build_merge_args(
    repo: &str,
    number: u64,
    method: MergeMethod,
) -> Result<Vec<String>, &'static str> {
    validate_action_target(repo, number)?;
    Ok(vec![
        "pr".to_owned(),
        "merge".to_owned(),
        number.to_string(),
        "--repo".to_owned(),
        repo.to_owned(),
        method.flag().to_owned(),
    ])
}

pub fn build_close_args(repo: &str, number: u64) -> Result<Vec<String>, &'static str> {
    validate_action_target(repo, number)?;
    Ok(vec![
        "pr".to_owned(),
        "close".to_owned(),
        number.to_string(),
        "--repo".to_owned(),
        repo.to_owned(),
    ])
}

pub fn build_edit_args(
    repo: &str,
    number: u64,
    title: Option<&str>,
    base_branch: Option<&str>,
) -> Result<Vec<String>, &'static str> {
    validate_action_target(repo, number)?;
    if title.is_none() && base_branch.is_none() {
        return Err("No changes to save.");
    }
    let mut args = vec![
        "pr".to_owned(),
        "edit".to_owned(),
        number.to_string(),
        "--repo".to_owned(),
        repo.to_owned(),
    ];
    if let Some(raw_title) = title {
        args.push("--title".to_owned());
        args.push(validate_pr_title(raw_title)?);
    }
    if let Some(raw_base) = base_branch {
        args.push("--base".to_owned());
        args.push(validate_pr_branch_name(raw_base)?);
    }
    Ok(args)
}

pub fn build_create_args(
    repo: &str,
    base: &str,
    head: &str,
    title: &str,
    draft: bool,
) -> Result<Vec<String>, &'static str> {
    validate_action_target(repo, 1)?;
    let base_clean = validate_pr_branch_name(base)?;
    let head_clean = validate_pr_branch_name(head)?;
    if base_clean == head_clean {
        return Err("Base and head branches must be different.");
    }
    let title_clean = validate_pr_title(title)?;
    let mut args = vec![
        "pr".to_owned(),
        "create".to_owned(),
        "--repo".to_owned(),
        repo.to_owned(),
        "--base".to_owned(),
        base_clean,
        "--head".to_owned(),
        head_clean,
        "--title".to_owned(),
        title_clean,
        "--body-file".to_owned(),
        "-".to_owned(),
    ];
    if draft {
        args.push("--draft".to_owned());
    }
    Ok(args)
}

fn run_gh_mutation_stdout(
    root: &Path,
    args: &[String],
    stdin_body: Option<&str>,
    capture_stdout: bool,
) -> Result<String, String> {
    let mut command = alera_core::child_process::windowless_command("gh");
    command
        .current_dir(root)
        .args(args)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .stdin(if stdin_body.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(if capture_stdout {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stderr(Stdio::null());
    let mut child = command.spawn().map_err(|_| {
        "GitHub CLI is unavailable. Check that gh is installed and authenticated.".to_owned()
    })?;
    if let Some(body) = stdin_body {
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(body.as_bytes())
                .map_err(|_| "Could not pass text to GitHub CLI.".to_owned())?;
        } else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("GitHub CLI input pipe was unavailable.".to_owned());
        }
    }
    let reader = capture_stdout.then(|| {
        child.stdout.take().map(|stdout| {
            std::thread::spawn(move || {
                let mut bytes = Vec::new();
                stdout
                    .take(MAX_PR_EDIT_STDOUT_BYTES)
                    .read_to_end(&mut bytes)?;
                Ok::<_, io::Error>(bytes)
            })
        })
    });
    let exit = crate::runtime_bridge::wait_with_timeout(&mut child, Duration::from_secs(20))
        .map_err(|_| "GitHub CLI action timed out or failed.".to_owned())?;
    let stdout = if let Some(Some(handle)) = reader {
        let bytes = handle
            .join()
            .map_err(|_| "GitHub CLI output reader failed.".to_owned())?
            .map_err(|_| "Could not read GitHub CLI output.".to_owned())?;
        String::from_utf8_lossy(&bytes).into_owned()
    } else {
        String::new()
    };
    if !exit.success() {
        return Err(
            "GitHub CLI action failed. Check that gh is authenticated with repo write access."
                .to_owned(),
        );
    }
    Ok(stdout)
}

fn run_gh_mutation(root: &Path, args: &[String], stdin_body: Option<&str>) -> Result<(), String> {
    run_gh_mutation_stdout(root, args, stdin_body, false).map(|_| ())
}

pub fn post_pull_request_comment(root: &Path, number: u64, raw_body: &str) -> Result<(), String> {
    let body = validate_comment_body(raw_body).map_err(str::to_owned)?;
    let repo = repository(root)
        .ok_or_else(|| "No supported GitHub origin remote found.".to_owned())?;
    let args = build_comment_args(&repo, number).map_err(str::to_owned)?;
    run_gh_mutation(root, &args, Some(&body))
}

pub fn set_pull_request_draft(root: &Path, number: u64, make_draft: bool) -> Result<(), String> {
    let repo = repository(root)
        .ok_or_else(|| "No supported GitHub origin remote found.".to_owned())?;
    let args = build_draft_toggle_args(&repo, number, make_draft).map_err(str::to_owned)?;
    run_gh_mutation(root, &args, None)
}

pub fn merge_pull_request(root: &Path, number: u64, method: MergeMethod) -> Result<(), String> {
    let repo = repository(root)
        .ok_or_else(|| "No supported GitHub origin remote found.".to_owned())?;
    let args = build_merge_args(&repo, number, method).map_err(str::to_owned)?;
    run_gh_mutation(root, &args, None)
}

pub fn close_pull_request(root: &Path, number: u64) -> Result<(), String> {
    let repo = repository(root)
        .ok_or_else(|| "No supported GitHub origin remote found.".to_owned())?;
    let args = build_close_args(&repo, number).map_err(str::to_owned)?;
    run_gh_mutation(root, &args, None)
}

pub fn edit_pull_request(
    root: &Path,
    number: u64,
    title: Option<&str>,
    base_branch: Option<&str>,
) -> Result<(), String> {
    let repo = repository(root)
        .ok_or_else(|| "No supported GitHub origin remote found.".to_owned())?;
    let args = build_edit_args(&repo, number, title, base_branch).map_err(str::to_owned)?;
    run_gh_mutation(root, &args, None)
}

pub fn create_pull_request(
    root: &Path,
    base: &str,
    head: &str,
    title: &str,
    raw_body: &str,
    draft: bool,
) -> Result<Option<u64>, String> {
    let body = validate_pr_body_optional(raw_body).map_err(str::to_owned)?;
    let repo = repository(root)
        .ok_or_else(|| "No supported GitHub origin remote found.".to_owned())?;
    let args = build_create_args(&repo, base, head, title, draft).map_err(str::to_owned)?;
    let stdout = run_gh_mutation_stdout(root, &args, Some(&body), true)?;
    Ok(parse_created_pr_number(&stdout, &repo))
}

#[cfg(test)]
mod action_tests {
    use super::*;

    #[test]
    fn validate_comment_body_trims_normalizes_and_enforces_limits() {
        assert_eq!(validate_comment_body("   \r\n\t "), Err("Comment cannot be empty."));
        assert_eq!(
            validate_comment_body("Hello\r\nWorld\u{0007}\n\tLine 3  "),
            Ok("Hello\nWorld\n\tLine 3".to_owned())
        );
        let oversized = "a".repeat(MAX_PR_COMMENT_SUBMIT_BYTES + 1);
        assert_eq!(
            validate_comment_body(&oversized),
            Err("Comment is too long (maximum 8 KiB).")
        );
    }

    #[test]
    fn build_comment_args_uses_stdin_and_validates_repo_and_number() {
        let args = build_comment_args("owner/repo", 42).unwrap();
        assert_eq!(
            args,
            vec!["pr", "comment", "42", "--repo", "owner/repo", "--body-file", "-"]
        );
        assert!(build_comment_args("owner/repo", 0).is_err());
        assert!(build_comment_args("owner/repo?bad=1", 42).is_err());
        assert!(build_comment_args("../repo", 42).is_err());
    }

    #[test]
    fn build_draft_toggle_args_matches_gh_cli_contract() {
        assert_eq!(
            build_draft_toggle_args("owner/repo", 7, false).unwrap(),
            vec!["pr", "ready", "7", "--repo", "owner/repo"]
        );
        assert_eq!(
            build_draft_toggle_args("owner/repo", 7, true).unwrap(),
            vec!["pr", "ready", "7", "--repo", "owner/repo", "--undo"]
        );
        assert!(build_draft_toggle_args("owner/repo", 0, true).is_err());
    }

    #[test]
    fn build_merge_args_matches_gh_cli_contract() {
        assert_eq!(
            build_merge_args("owner/repo", 9, MergeMethod::MergeCommit).unwrap(),
            vec!["pr", "merge", "9", "--repo", "owner/repo", "--merge"]
        );
        assert_eq!(
            build_merge_args("owner/repo", 9, MergeMethod::Squash).unwrap(),
            vec!["pr", "merge", "9", "--repo", "owner/repo", "--squash"]
        );
        assert_eq!(
            build_merge_args("owner/repo", 9, MergeMethod::Rebase).unwrap(),
            vec!["pr", "merge", "9", "--repo", "owner/repo", "--rebase"]
        );
        assert!(build_merge_args("owner/repo", 0, MergeMethod::Squash).is_err());
    }

    #[test]
    fn build_close_args_matches_gh_cli_contract() {
        assert_eq!(
            build_close_args("owner/repo", 12).unwrap(),
            vec!["pr", "close", "12", "--repo", "owner/repo"]
        );
        assert!(build_close_args("owner/repo?x=1", 12).is_err());
    }

    #[test]
    fn build_edit_args_validates_fields_and_requires_changes() {
        assert_eq!(
            build_edit_args("owner/repo", 12, None, None),
            Err("No changes to save.")
        );
        assert_eq!(
            build_edit_args("owner/repo", 12, Some("New\ntitle"), Some("dev")).unwrap(),
            vec![
                "pr", "edit", "12", "--repo", "owner/repo", "--title", "New title", "--base", "dev"
            ]
        );
        assert!(build_edit_args("owner/repo", 12, Some("   "), None).is_err());
        assert!(build_edit_args("owner/repo", 12, None, Some("../bad")).is_err());
    }

    #[test]
    fn build_create_args_uses_stdin_and_rejects_same_branch() {
        let args = build_create_args("owner/repo", "main", "feat/x", "Add feature", true).unwrap();
        assert_eq!(
            args,
            vec![
                "pr", "create", "--repo", "owner/repo", "--base", "main", "--head", "feat/x",
                "--title", "Add feature", "--body-file", "-", "--draft"
            ]
        );
        assert_eq!(
            build_create_args("owner/repo", "main", "main", "Same", false),
            Err("Base and head branches must be different.")
        );
        assert!(validate_pr_body_optional("").is_ok());
    }

    #[test]
    fn parse_created_pr_number_matches_exact_repo_url() {
        assert_eq!(
            parse_created_pr_number("https://github.com/Owner/Repo/pull/128\n", "owner/repo"),
            Some(128)
        );
        assert_eq!(
            parse_created_pr_number("https://github.com/other/repo/pull/128\n", "owner/repo"),
            None
        );
        assert_eq!(
            parse_created_pr_number("https://github.com/owner/repo/pull/0\n", "owner/repo"),
            None
        );
    }
}
