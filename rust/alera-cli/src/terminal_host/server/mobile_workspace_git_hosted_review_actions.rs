//! Explicit GitHub discussion writes. No arbitrary endpoints or shell input.
use super::*;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const MAX_ATTEMPTS: usize = 256;
const ATTEMPT_TTL: Duration = Duration::from_secs(600);
pub(super) static ATTEMPTS: tokio::sync::Mutex<VecDeque<(String, Instant)>> =
    tokio::sync::Mutex::const_new(VecDeque::new());

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CommentRequest {
    workspace_id: String,
    number: u64,
    expected_repository: String,
    base_sha: String,
    head_sha: String,
    attempt_id: String,
    body: String,
    reply_to: Option<String>,
}

fn uncertain() -> HostError {
    HostError::state(
        "Comment delivery was not confirmed. Refresh the discussion before deciding whether to send again.",
    )
}

pub(super) fn valid_id(id: &str) -> Option<u64> {
    let number = id.parse::<u64>().ok().filter(|n| *n > 0)?;
    (number.to_string() == id).then_some(number)
}

impl CommentRequest {
    fn selection(&self) -> ContentRequest {
        ContentRequest {
            workspace_id: self.workspace_id.clone(),
            number: self.number,
            expected_repository: self.expected_repository.clone(),
            base_sha: self.base_sha.clone(),
            head_sha: self.head_sha.clone(),
            kind: "comments".into(),
        }
    }

    fn validate(&self) -> HostResult<()> {
        validate_request(&self.selection())?;
        if self.body.trim().is_empty()
            || self.body.len() > 8192
            || self.body.contains('\0')
            || self.body.contains('\r')
            || self.attempt_id.len() != 32
            || !self
                .attempt_id
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
            || self
                .reply_to
                .as_ref()
                .is_some_and(|id| valid_id(id).is_none())
        {
            return Err(HostError::format(
                "Invalid review comment or reply selection.",
            ));
        }
        Ok(())
    }

    fn api_url(&self) -> String {
        format!(
            "https://api.github.com/repos/{}/pulls/{}",
            self.expected_repository, self.number
        )
    }

    fn endpoint(&self) -> String {
        match &self.reply_to {
            Some(id) => format!("pulls/{}/comments/{id}/replies", self.number),
            None => format!("issues/{}/comments", self.number),
        }
    }

    fn write_args(&self) -> Vec<String> {
        vec![
            "api".into(),
            "--hostname".into(),
            "github.com".into(),
            "--method".into(),
            "POST".into(),
            format!("repos/{}/{}", self.expected_repository, self.endpoint()),
            "--input".into(),
            "-".into(),
        ]
    }

    fn verify_parent(&self, raw: &Value) -> HostResult<()> {
        if raw["id"].as_u64() != self.reply_to.as_deref().and_then(valid_id)
            || !raw["pull_request_url"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case(&self.api_url()))
            || !raw["in_reply_to_id"].is_null()
        {
            return Err(HostError::state(
                "The selected review thread changed. Refresh the discussion.",
            ));
        }
        Ok(())
    }

    fn receipt(&self, raw: Value) -> HostResult<Value> {
        let kind = if self.reply_to.is_some() {
            "inline"
        } else {
            "conversation"
        };
        let expected = if kind == "inline" {
            self.api_url()
        } else {
            format!(
                "https://api.github.com/repos/{}/issues/{}",
                self.expected_repository, self.number
            )
        };
        let url_key = if kind == "inline" {
            "pull_request_url"
        } else {
            "issue_url"
        };
        if !raw[url_key]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(&expected))
            || raw["body"].as_str() != Some(self.body.as_str())
            || (kind == "inline"
                && raw["in_reply_to_id"].as_u64() != self.reply_to.as_deref().and_then(valid_id))
        {
            return Err(uncertain());
        }
        let projected = project_comments(&json!([raw]), kind).map_err(|_| uncertain())?;
        let comment = projected["items"][0].clone();
        if comment.is_null() {
            return Err(uncertain());
        }
        Ok(
            json!({"workspaceId":self.workspace_id,"repository":self.expected_repository,
            "number":self.number,"baseSha":self.base_sha,"headSha":self.head_sha,
            "attemptId":self.attempt_id,"comment":comment}),
        )
    }
}

pub(super) fn check_attempt(
    attempts: &mut VecDeque<(String, Instant)>,
    id: &str,
    now: Instant,
) -> HostResult<()> {
    attempts.retain(|(_, started)| now.saturating_duration_since(*started) < ATTEMPT_TTL);
    if attempts.iter().any(|(seen, _)| seen == id) {
        return Err(HostError::state(
            "This comment submission was already attempted. Refresh the discussion.",
        ));
    }
    if attempts.len() >= MAX_ATTEMPTS {
        return Err(HostError::state(
            "Comment submissions are temporarily at capacity.",
        ));
    }
    Ok(())
}

pub(super) async fn write(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    let request: CommentRequest = serde_json::from_value(payload.clone())
        .map_err(|_| HostError::format("Invalid review comment request."))?;
    request.validate()?;
    // Serializes comment writes and reserves a bounded, process-local replay guard.
    // Never retry a POST automatically, including if the response is lost.
    let mut attempts = ATTEMPTS
        .try_lock()
        .map_err(|_| HostError::state("Another review comment submission is in progress."))?;
    check_attempt(&mut attempts, &request.attempt_id, Instant::now())?;
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    let initial = scope(store, &workspace).await?;
    if initial.repository != request.expected_repository {
        return Err(HostError::state(
            "Repository changed. Refresh hosted reviews.",
        ));
    }
    let selection = request.selection();
    if let Some(id) = &request.reply_to {
        let raw = api(&initial, format!("pulls/comments/{id}")).await?;
        request.verify_parent(&raw)?;
    }
    let metadata = identity(&initial, request.number).await?;
    check_identity(&metadata, &selection, false)?;
    if metadata["state"] != "OPEN" {
        return Err(HostError::state(
            "Comments can currently be submitted to open pull requests only.",
        ));
    }
    let current = workspace_for_mobile_file_request(store, payload).await?;
    if current.instance_id != workspace.instance_id || scope(store, &current).await? != initial {
        return Err(HostError::state(
            "Workspace changed. Refresh hosted reviews.",
        ));
    }
    let body = serde_json::to_vec(&json!({"body":request.body})).map_err(|_| malformed())?;
    attempts.push_back((request.attempt_id.clone(), Instant::now()));
    // Body travels only via stdin, not command line, shell, or process output logs.
    let raw = run_gh_json_input(&initial, request.write_args(), Some(body))
        .await
        .map_err(|_| uncertain())?;
    request.receipt(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> CommentRequest {
        CommentRequest {
            workspace_id: "ws".into(),
            number: 7,
            expected_repository: "owner/repo".into(),
            base_sha: "b".repeat(40),
            head_sha: "a".repeat(40),
            attempt_id: "c".repeat(32),
            body: "A comment\nwith @mention and --method DELETE".into(),
            reply_to: None,
        }
    }

    #[test]
    fn hosted_review_comment_write_uses_fixed_endpoint_and_stdin() {
        let mut request = fixture();
        assert!(request.validate().is_ok());
        let args = request.write_args();
        assert_eq!(
            args,
            [
                "api",
                "--hostname",
                "github.com",
                "--method",
                "POST",
                "repos/owner/repo/issues/7/comments",
                "--input",
                "-"
            ]
        );
        assert!(!args.iter().any(|s| s.contains(&request.body)));
        request.reply_to = Some("11".into());
        assert_eq!(request.endpoint(), "pulls/7/comments/11/replies");
        request.reply_to = Some("11/../../12".into());
        assert!(request.validate().is_err());
        request.reply_to = None;
        request.body = "\0".into();
        assert!(request.validate().is_err());
        request.body = "字".repeat(3000);
        assert!(request.validate().is_err());
    }

    #[test]
    fn hosted_review_comment_write_binds_parent_and_receipt() {
        let mut request = fixture();
        let raw = json!({"id":99,"issue_url":"https://api.github.com/repos/owner/repo/issues/7",
            "body":request.body,"user":{"login":"author"},"created_at":"2026-12-14T00:00:00Z"});
        assert_eq!(request.receipt(raw.clone()).unwrap()["comment"]["id"], "99");
        let mut wrong = raw;
        wrong["issue_url"] = json!("https://api.github.com/repos/owner/repo/issues/8");
        assert!(request.receipt(wrong).is_err());
        request.reply_to = Some("11".into());
        let mut parent =
            json!({"id":11,"pull_request_url":"https://api.github.com/repos/owner/repo/pulls/7"});
        assert!(request.verify_parent(&parent).is_ok());
        parent["in_reply_to_id"] = json!(10);
        assert!(request.verify_parent(&parent).is_err());
        parent["in_reply_to_id"] = Value::Null;
        parent["pull_request_url"] = json!("https://api.github.com/repos/other/repo/pulls/7");
        assert!(request.verify_parent(&parent).is_err());
        let mut reply = json!({"id":99,"pull_request_url":request.api_url(),"in_reply_to_id":11,
            "path":"a.txt","line":9,"body":request.body,"created_at":"2026-12-14T00:00:00Z"});
        assert_eq!(
            request.receipt(reply.clone()).unwrap()["comment"]["replyTo"],
            "11"
        );
        reply["in_reply_to_id"] = json!(12);
        assert!(request.receipt(reply).is_err());
    }

    #[test]
    fn hosted_review_comment_write_replay_guard_is_bounded() {
        let now = Instant::now();
        let mut attempts = VecDeque::new();
        assert!(check_attempt(&mut attempts, "a", now).is_ok());
        attempts.push_back(("a".into(), now));
        assert!(check_attempt(&mut attempts, "a", now).is_err());
        assert!(check_attempt(&mut attempts, "a", now + ATTEMPT_TTL).is_ok());
        for index in 0..MAX_ATTEMPTS {
            attempts.push_back((index.to_string(), now));
        }
        assert!(check_attempt(&mut attempts, "b", now).is_err());
    }
}
