use super::*;

#[test]
fn terminal_bridge_rejects_unapproved_verbs_or_wrong_input_channel() {
    let dir = tempfile::tempdir().unwrap();
    let bridge = RuntimeCliBridge::new(dir.path().join("missing-cli"), dir.path());
    // A bare 'workspaces' is a valid read-only Host query. Its rejection
    // for missing Host control files is verified in the separate test.
    for verb in ["attach", "create", "prune", "write"] {
        let err = bridge.terminal_json(&[OsString::from(verb)]).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    }
    for verb in ["list", "read"] {
        let err = bridge
            .terminal_json_with_input(&[OsString::from(verb)], b"private input")
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    }
}

#[test]
fn external_attach_preflight_is_bounded_and_never_starts_host() {
    let dir = tempfile::tempdir().unwrap();
    let bridge = RuntimeCliBridge::new(dir.path().join("missing-cli"), dir.path());
    let valid = [
        "external-attach-target",
        "--handle=pty-1",
        "--expected-workspace-id=ws-1",
        "--expected-tab-id=tab-1",
    ];
    let args: Vec<OsString> = valid.iter().map(OsString::from).collect();
    assert_eq!(
        bridge.terminal_json(&args).unwrap_err().kind(),
        ErrorKind::NotConnected
    );
    for bad in [
        vec!["external-attach-target", "--handle=pty-1"],
        vec![
            "external-attach-target",
            "--handle=pty-1",
            "--expected-workspace-id=ws-1",
            "--expected-tab-id=--evil",
        ],
        vec![
            "attach-verified",
            "--handle=pty-1",
            "--expected-workspace-id=ws-1",
            "--expected-tab-id=tab-1",
        ],
    ] {
        let args: Vec<OsString> = bad.iter().map(OsString::from).collect();
        assert_eq!(
            bridge.terminal_json(&args).unwrap_err().kind(),
            ErrorKind::PermissionDenied
        );
    }
    assert!(!dir.path().join("runtime-host.json").exists());
    assert!(!dir.path().join("host.json").exists());
}

#[test]
fn history_bridge_requires_consent_stdin_and_a_fixed_no_start_shape() {
    let dir = tempfile::tempdir().unwrap();
    let bridge = RuntimeCliBridge::new(dir.path().join("missing-cli"), dir.path());
    for args in [
        vec!["history-search"],
        vec!["history-search", "--stdin"],
        vec!["history-search", "--stdin", "--provider", "codex"],
        vec![
            "history-search",
            "--stdin",
            "--consent-index-user-text",
            "--unknown",
            "x",
        ],
    ] {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        let err = bridge
            .terminal_json_with_input(&args, b"local query")
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    }
    let valid = [
        OsString::from("history-search"),
        OsString::from("--stdin"),
        OsString::from("--consent-index-user-text"),
        OsString::from("--provider"),
        OsString::from("claude"),
    ];
    assert_eq!(
        bridge
            .terminal_json_with_input(&valid, b"IME")
            .unwrap_err()
            .kind(),
        io::ErrorKind::NotConnected
    );
    assert_eq!(
        bridge
            .terminal_json(&[OsString::from("history-clear")])
            .unwrap_err()
            .kind(),
        io::ErrorKind::NotConnected
    );
    assert_eq!(
        bridge
            .terminal_json_with_input(&[OsString::from("history-clear")], b"x")
            .unwrap_err()
            .kind(),
        io::ErrorKind::PermissionDenied
    );
    assert!(!dir.path().join("host.json").exists());
}

#[test]
fn original_history_pages_require_exact_read_consent_and_never_start_host() {
    let dir = tempfile::tempdir().unwrap();
    let bridge = RuntimeCliBridge::new(dir.path().join("missing-cli"), dir.path());
    let base: Vec<OsString> = [
        "history-messages",
        "--workspace-id",
        "worktree",
        "--tab-id",
        "tab",
        "--max-messages",
        "30",
        "--confirm-read",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    for before in [None, Some(4096)] {
        assert_eq!(
            bridge
                .read_resumed_agent_messages("worktree", "tab", before)
                .unwrap_err()
                .kind(),
            ErrorKind::NotConnected
        );
    }
    assert_eq!(
        bridge
            .terminal_json_with_input(&base, b"unexpected")
            .unwrap_err()
            .kind(),
        ErrorKind::PermissionDenied
    );
    let mut no_consent = base.clone();
    no_consent.pop();
    let mut oversized = base.clone();
    oversized[6] = "60".into();
    let mut wrong_id = base.clone();
    wrong_id[4] = "--confirm-read".into();
    for args in [no_consent, oversized, wrong_id] {
        assert_eq!(
            bridge.terminal_json(&args).unwrap_err().kind(),
            ErrorKind::PermissionDenied
        );
    }
    for cursor in ["0", "-1", "not-a-number", "18446744073709551616"] {
        let mut args = base.clone();
        args.extend(["--before", cursor].iter().map(OsString::from));
        assert_eq!(
            bridge.terminal_json(&args).unwrap_err().kind(),
            ErrorKind::PermissionDenied
        );
    }
    assert!(!dir.path().join("host.json").exists());
    assert!(!dir.path().join("runtime-host.json").exists());
}

#[test]
fn history_exact_resume_requires_full_confirmed_identity_and_never_starts_host() {
    let dir = tempfile::tempdir().unwrap();
    let bridge = RuntimeCliBridge::new(dir.path().join("missing-cli"), dir.path());
    let native = "550e8400-e29b-41d4-a716-446655440001";
    let mutation = "550e8400-e29b-41d4-a716-446655440002";
    let mut args: Vec<OsString> = [
        "history-resume",
        "--provider",
        "codex",
        "--account-id",
        "default",
        "--project-id",
        "project",
        "--workspace-id",
        "worktree",
        "--session-id",
        native,
        "--profile-id",
        "profile",
        "--client-mutation-id",
        mutation,
        "--confirm-account",
        "--confirm-resume",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    assert_eq!(
        bridge.terminal_json(&args).unwrap_err().kind(),
        io::ErrorKind::NotConnected
    );
    args.pop();
    assert_eq!(
        bridge.terminal_json(&args).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    args.push(OsString::from("--confirm-resume"));
    args[4] = OsString::from("secondary");
    assert_eq!(
        bridge.terminal_json(&args).unwrap_err().kind(),
        io::ErrorKind::NotConnected
    );
    args[4] = OsString::from("");
    assert_eq!(
        bridge.terminal_json(&args).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    args[4] = OsString::from("secondary");
    args[10] = OsString::from("--last");
    assert_eq!(
        bridge.terminal_json(&args).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    assert!(!dir.path().join("host.json").exists());
}

#[test]
fn history_locate_requires_exact_read_only_source_and_never_starts_host() {
    let dir = tempfile::tempdir().unwrap();
    let bridge = RuntimeCliBridge::new(dir.path().join("missing-cli"), dir.path());
    let native = "550e8400-e29b-41d4-a716-446655440001";
    let mut args: Vec<OsString> = [
        "history-locate",
        "--provider",
        "codex",
        "--account-id",
        "secondary",
        "--project-id",
        "project",
        "--workspace-id",
        "worktree",
        "--session-id",
        native,
    ]
    .iter()
    .map(OsString::from)
    .collect();
    assert_eq!(
        bridge.terminal_json(&args).unwrap_err().kind(),
        io::ErrorKind::NotConnected
    );
    // An exact lookup may not add a launch flag or arbitrary commands.
    args.push(OsString::from("--confirm-resume"));
    assert_eq!(
        bridge.terminal_json(&args).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    args.pop();
    args[10] = OsString::from("--last");
    assert_eq!(
        bridge.terminal_json(&args).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    args[10] = OsString::from(native);
    args[4] = OsString::from("");
    assert_eq!(
        bridge.terminal_json(&args).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    assert!(!dir.path().join("host.json").exists());
}

#[test]
fn terminal_bridge_allows_only_exact_workspace_and_create_shapes() {
    let dir = tempfile::tempdir().unwrap();
    let bridge = RuntimeCliBridge::new(dir.path().join("missing-cli"), dir.path());
    // Malformed create/workspaces shapes never reach the missing-CLI
    // spawn path: they are denied by the allowlist itself.
    let malformed: &[&[&str]] = &[
        &["create"],
        &["create", "--workspace-id="],
        &["create", "--workspace-id", "ws-1"],
        &["create", "--workspace-id=ws-1", "extra"],
        &["workspaces", "extra"],
    ];
    for args in malformed {
        let args: Vec<OsString> = args.iter().map(|arg| OsString::from(*arg)).collect();
        let err = bridge.terminal_json(&args).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    }
    // Neither new verb accepts a stdin payload.
    for args in [
        vec![OsString::from("workspaces")],
        vec![
            OsString::from("create"),
            OsString::from("--workspace-id=ws-1"),
        ],
    ] {
        let err = bridge
            .terminal_json_with_input(&args, b"private input")
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    }
    // Well-formed verbs pass the allowlist and stop at the missing Host
    // control file, proving no process was spawned.
    for args in [
        vec![OsString::from("workspaces")],
        vec![
            OsString::from("create"),
            OsString::from("--workspace-id=ws-1"),
        ],
    ] {
        let err = bridge.terminal_json(&args).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotConnected);
    }
    assert!(!dir.path().join("host.json").exists());
    assert!(!dir.path().join("runtime-host.json").exists());
}
