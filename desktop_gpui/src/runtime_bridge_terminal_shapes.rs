//! The argument shapes a terminal verb may have to create or resize one.
use super::*;

/// Only exact terminal create forms; never accept arbitrary CLI arguments.
pub(super) fn is_create_terminal_args(args: &[OsString]) -> bool {
    let valid = args
        .get(1)
        .and_then(|arg| arg.to_str())
        .and_then(|arg| arg.strip_prefix("--workspace-id="))
        .is_some_and(crate::external_terminal::valid_id);
    if !valid {
        return false;
    }
    let mut tail = args[2..].iter();
    let first = tail.next();
    let shell = if first.is_some_and(|arg| arg == "--if-empty") {
        tail.next()
    } else {
        first
    };
    if tail.next().is_some() {
        return false;
    }
    match shell {
        None => true,
        Some(value) => value
            .to_str()
            .and_then(|arg| arg.strip_prefix("--desktop-shell="))
            .is_some_and(|shell| {
                shell == "auto" || alera_core::windows_terminal_shell::valid_pwsh_shape(shell)
            }),
    }
}

#[cfg(test)]
#[test]
fn powershell7_terminal_create_allowlist_only_accepts_fixed_desktop_shell_shapes() {
    use crate::terminal::{create_desktop_shell_terminal_verb, create_terminal_verb};
    assert!(is_create_terminal_args(
        &create_terminal_verb("ws-123").unwrap()
    ));
    for initial in [true, false] {
        let args = create_desktop_shell_terminal_verb("ws-123", "auto", initial).unwrap();
        assert!(is_create_terminal_args(&args));
        let mut injected = args.clone();
        injected.push("--command=echo nope".into());
        assert!(!is_create_terminal_args(&injected));
    }
    for invalid in [
        "pwsh",
        "pwsh.exe",
        "cmd.exe",
        "auto --command=bad",
        "../pwsh.exe",
    ] {
        assert!(create_desktop_shell_terminal_verb("ws-123", invalid, false).is_err());
    }
    let legacy = vec![
        "create".into(),
        "--workspace-id=ws-123".into(),
        "--if-empty".into(),
    ];
    assert!(is_create_terminal_args(&legacy));
}

pub(super) fn is_create_agent_terminal_args(args: &[OsString]) -> bool {
    if args.len() != 4 {
        return false;
    }
    let workspace = args[1]
        .to_str()
        .and_then(|s| s.strip_prefix("--workspace-id="));
    let agent = args[2].to_str().and_then(|s| s.strip_prefix("--agent-id="));
    let executable = args[3]
        .to_str()
        .and_then(|s| s.strip_prefix("--executable-path="));
    let valid_id = workspace.is_some_and(|id| {
        !id.is_empty()
            && id.len() <= 256
            && id.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
            })
    });
    valid_id
        && agent.is_some_and(|id| {
            alera_core::agent_descriptor::agent_descriptor(id).is_some_and(|desc| desc.id == id)
        })
        && executable.is_some_and(|value| {
            !value.is_empty()
                && value.len() <= 1024
                && !value.chars().any(|c| c.is_control())
                && Path::new(value).is_absolute()
                && Path::new(value).is_file()
        })
}

pub(super) fn is_resize_terminal_args(args: &[OsString]) -> bool {
    if args.len() != 4 {
        return false;
    }
    let Some(handle) = args[1].to_str().and_then(|s| s.strip_prefix("--handle=")) else {
        return false;
    };
    let Some(cols) = args[2].to_str().and_then(|s| s.strip_prefix("--cols=")) else {
        return false;
    };
    let Some(rows) = args[3].to_str().and_then(|s| s.strip_prefix("--rows=")) else {
        return false;
    };
    !handle.is_empty()
        && handle.len() <= 128
        && handle
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
        && cols.parse::<u16>().is_ok_and(|n| (20..=512).contains(&n))
        && rows.parse::<u16>().is_ok_and(|n| (5..=200).contains(&n))
}
