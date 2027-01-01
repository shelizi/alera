//! The rules as they were before they were shared, kept to prove that no name
//! they refused is accepted now.

use super::*;

/// `is_secret_filename` of the peer files together with `is_secret` of the
/// room files, for a name without folders.
fn secret_before(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    let own = lower == ".env"
        || lower.starts_with(".env.")
        || lower.ends_with(".env")
        || lower.contains(".env.")
        || matches!(
            lower.as_str(),
            "netrc" | "_netrc" | "git-credentials" | ".git-credentials" | ".npmrc" | ".pypirc"
        );
    let room = name.to_ascii_lowercase();
    let kind = room.rsplit_once('.').map_or("", |(_, kind)| kind);
    own || [
        "id_rsa",
        "id_dsa",
        "id_ecdsa",
        "id_ed25519",
        "credential",
        "secret",
        "password",
        "token",
        "apikey",
        "api_key",
        "api-key",
    ]
    .iter()
    .any(|word| room.contains(word))
        || [
            "env",
            "pem",
            "key",
            "pfx",
            "p12",
            "p8",
            "jks",
            "keystore",
            "kdbx",
            "ppk",
            "asc",
            "gpg",
            "sqlite",
            "db",
            "mobileprovision",
        ]
        .contains(&kind)
}

fn reserved_before(name: &str) -> bool {
    let peer = {
        let stem = name.split('.').next().unwrap_or(name).trim_end();
        let upper: String = stem
            .chars()
            .map(|ch| match ch {
                '\u{b9}' => '1',
                '\u{b2}' => '2',
                '\u{b3}' => '3',
                ch => ch.to_ascii_uppercase(),
            })
            .collect();
        [
            "CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "COM1", "COM2", "COM3", "COM4",
            "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6",
            "LPT7", "LPT8", "LPT9",
        ]
        .contains(&upper.as_str())
    };
    // The mobile file names and branch names used a shorter list, with the
    // clock device only for files.
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let numbered = stem.len() == 4
        && (stem.starts_with("COM") || stem.starts_with("LPT"))
        && (b'1'..=b'9').contains(&stem.as_bytes()[3]);
    peer || numbered || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CLOCK$")
}

const NAMES: &[&str] = &[
    "a.txt",
    "main.rs",
    ".env",
    ".ENV.local",
    "prod.env",
    "x.env.bak",
    "env",
    "netrc",
    "_netrc",
    ".npmrc",
    ".pypirc",
    "git-credentials",
    ".git-credentials",
    "id_rsa",
    "ID_RSA.pub",
    "id_dsa",
    "id_ecdsa",
    "id_ed25519",
    "Credentials.json",
    "my-secret-notes.txt",
    "password.md",
    "tokenizer.rs",
    "apikey",
    "api_key.json",
    "api-key.txt",
    "server.PEM",
    "a.key",
    "a.pfx",
    "a.p12",
    "a.p8",
    "a.jks",
    "a.keystore",
    "a.kdbx",
    "a.ppk",
    "a.asc",
    "a.gpg",
    "a.sqlite",
    "a.db",
    "a.mobileprovision",
    "CON",
    "con.txt",
    "CON .txt",
    "prn",
    "aux.c",
    "NUL",
    "conin$",
    "CONOUT$.log",
    "clock$",
    "COM1",
    "com9.x",
    "COM0",
    "COM10",
    "lpt1",
    "LPT\u{b9}",
    "com\u{b2}.txt",
    "console",
    "nullable.rs",
    "compare.rs",
];

#[test]
fn no_name_that_was_refused_is_accepted_now() {
    for name in NAMES {
        if secret_before(name) {
            assert!(is_secret_file_name(name), "{name:?}");
        }
        if reserved_before(name) {
            assert!(is_windows_reserved_name(name), "{name:?}");
        }
    }
}

#[test]
fn the_shared_rules_add_nothing_unexpected() {
    for name in NAMES {
        assert_eq!(is_secret_file_name(name), secret_before(name), "{name:?}");
        assert_eq!(
            is_windows_reserved_name(name),
            reserved_before(name),
            "{name:?}"
        );
    }
}

/// The one name shape that is newly refused: a space after the extension.
#[test]
fn a_trailing_space_no_longer_hides_an_extension() {
    assert!(!secret_before("server.pem "));
    assert!(is_secret_file_name("server.pem "));
}

#[test]
fn settings_and_state_files_with_access_data_are_secret() {
    for name in [
        "appsettings.Development.json",
        "local.settings.json",
        "prod.tfstate",
        "terraform.tfstate.backup",
        "KubeConfig",
        "dev.kubeconfig",
    ] {
        assert!(is_secret_file_name(name), "{name}");
    }
    assert!(!is_secret_file_name("appsettings.json"));
}
