//! Explicit user-initiated GitHub Pull Request write actions via `gh`.
//! Comment bodies are streamed over stdin (`--body-file -`), never process argv.
use super::*;
use std::io::Write;

pub const MAX_PR_COMMENT_SUBMIT_BYTES: usize = 8192;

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

fn run_gh_mutation(root: &Path, args: &[String], stdin_body: Option<&str>) -> Result<(), String> {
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
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = command.spawn().map_err(|_| {
        "GitHub CLI is unavailable. Check that gh is installed and authenticated.".to_owned()
    })?;
    if let Some(body) = stdin_body {
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(body.as_bytes())
                .map_err(|_| "Could not pass comment text to GitHub CLI.".to_owned())?;
        } else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("GitHub CLI input pipe was unavailable.".to_owned());
        }
    }
    let exit = crate::runtime_bridge::wait_with_timeout(&mut child, Duration::from_secs(20))
        .map_err(|_| "GitHub CLI action timed out or failed.".to_owned())?;
    if !exit.success() {
        return Err(
            "GitHub CLI action failed. Check that gh is authenticated with repo write access."
                .to_owned(),
        );
    }
    Ok(())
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
}
