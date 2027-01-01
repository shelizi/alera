//! What a branch or reference may be called, shared by the Host and the apps.

use git2::Branch;

const MAX_LOCAL_BRANCH_BYTES: usize = 240;
const MAX_MCP_REF_BYTES: usize = 128;

/// A name a person may give a local branch: what libgit2 accepts, in any
/// script, minus what would read as an option or as a full reference.
pub fn is_local_branch_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_LOCAL_BRANCH_BYTES
        && name.trim() == name
        && !name.starts_with('-')
        && !name.starts_with("refs/")
        && name != "HEAD"
        && !name.chars().any(char::is_control)
        && Branch::name_is_valid(name).unwrap_or(false)
}

/// A reference in the arguments of an MCP tool. Stricter on purpose: ASCII
/// only, so what an Agent names cannot look like another reference.
pub fn is_mcp_git_ref(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_MCP_REF_BYTES
        && !name.starts_with('-')
        && !name.contains("..")
        && !name.contains("@{")
        && !name.ends_with(['.', '/'])
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"/._-".contains(&c))
}

#[cfg(test)]
mod tests {
    use super::{is_local_branch_name, is_mcp_git_ref};

    #[test]
    fn a_local_branch_may_be_named_in_any_script() {
        for name in ["main", "feature/中文", "功能/登入畫面", "fix/a+b", "ä-ö"] {
            assert!(is_local_branch_name(name), "{name}");
        }
        let long = "a".repeat(241);
        for name in [
            "",
            "HEAD",
            "-option",
            "refs/heads/main",
            "bad name",
            " padded",
            "a..b",
            "a//b",
            "a@{b}",
            "a.lock",
            ".hidden/x",
            "../escape",
            "a\\b",
            "a:b",
            "ends.",
            "line\nbreak",
            long.as_str(),
        ] {
            assert!(!is_local_branch_name(name), "{name:?}");
        }
    }

    #[test]
    fn an_mcp_reference_stays_ascii() {
        assert!(is_mcp_git_ref("refs/heads/feature/a_b.c-1"));
        for name in ["", "-x", "a..b", "a@{1}", "a/", "a.", "中文", "a b", "a+b"] {
            assert!(!is_mcp_git_ref(name), "{name}");
        }
    }
}
