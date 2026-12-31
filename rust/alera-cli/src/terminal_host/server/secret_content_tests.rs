use super::*;

/// Put together here, so that no scanner takes this file for a leak.
fn shaped(start: &str, length: usize) -> String {
    format!("{start}{}", "A1".repeat(length / 2))
}

#[test]
fn keys_of_known_shapes_are_found() {
    let private = format!("-----BEGIN {} KEY-----", "OPENSSH PRIVATE");
    for text in [
        private,
        shaped("AKIA", 16),
        shaped("ghp_", 36),
        shaped("sk-ant-", 40),
        shaped("sk-proj-", 40),
        shaped("xoxb-1234567-", 12),
        shaped("glpat-", 20),
    ] {
        assert!(
            holds_key(format!("value = \"{text}\"").as_bytes()),
            "{text}"
        );
    }
    for text in [
        "-----BEGIN CERTIFICATE-----",
        "class sk-circle-fade-in-and-out-with-a-rather-long-name",
        "set ghp_token before running",
        "const apiKey = process.env.API_KEY;",
    ] {
        assert!(!holds_key(text.as_bytes()), "{text}");
    }
}

#[test]
fn a_renamed_copied_or_slightly_changed_secret_is_known() {
    let secret = "PORT=3000\nDB_PASSWORD=hunter2hunter2\nSESSION_SEED=abcdefgh\n";
    let mut prints = Prints::default();
    prints.add(secret.as_bytes());
    assert!(prints.matches(secret.as_bytes()));
    assert!(prints.matches(b"DB_PASSWORD=hunter2hunter2\nSESSION_SEED=abcdefgh\nX=1\n"));
    assert!(!prints.matches(b"SESSION_SEED=abcdefgh\nfn main() {}\n"));
    assert!(!prints.matches(b"nothing of it\n"));

    let mut long = Prints::default();
    long.add(b"A=1\nDATABASE_URL=postgres://user:pw@db.internal/app\nB=2\nC_VALUE=12345\n");
    assert!(long.matches(b"DATABASE_URL=postgres://user:pw@db.internal/app\n"));
}

#[test]
fn only_secret_files_of_a_worktree_are_remembered() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        let path = dir.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("app/.env", "TOKEN_OF_APP=0123456789\n");
    write(".env.example", "TOKEN_OF_APP=replace-me\n");
    write("token_parser.rs", "use std::collections::HashMap;\n");
    write("node_modules/x/.env", "TOKEN_OF_DEPENDENCY=1\n");
    let prints = Prints::of_worktree(dir.path());
    assert!(prints.matches(b"TOKEN_OF_APP=0123456789\n"));
    for kept in [
        "TOKEN_OF_APP=replace-me\n",
        "use std::collections::HashMap;\n",
        "TOKEN_OF_DEPENDENCY=1\n",
    ] {
        assert!(!prints.matches(kept.as_bytes()), "{kept}");
    }
}
