//! Which single file or folder names the Host treats with care. These are
//! security boundaries: a change may only refuse more, never less.

/// Keys, passwords and login files, judged by the name of one file. Rules
/// about hidden or system folders belong to the caller.
pub fn is_secret_file_name(name: &str) -> bool {
    let name = name.trim().to_ascii_lowercase();
    let kind = name.rsplit_once('.').map_or("", |(_, kind)| kind);
    // Settings of .NET and Azure Functions, and what Terraform and Kubernetes
    // keep their access in.
    (name.starts_with("appsettings.") && name.ends_with(".json") && name != "appsettings.json")
        || name.ends_with(".tfstate")
        || name.ends_with(".tfstate.backup")
        || name.ends_with(".kubeconfig")
        || matches!(name.as_str(), "local.settings.json" | "kubeconfig")
        || name.ends_with(".env")
        || name.contains(".env.")
        || matches!(
            name.as_str(),
            "netrc" | "_netrc" | "git-credentials" | ".git-credentials" | ".npmrc" | ".pypirc"
        )
        || [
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
        .any(|word| name.contains(word))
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

/// Windows opens a device for these, with or without an extension. It looks
/// past spaces before the dot and reads superscript digits like plain ones.
pub fn is_windows_reserved_name(name: &str) -> bool {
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
    if matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) {
        return true;
    }
    upper
        .strip_prefix("COM")
        .or_else(|| upper.strip_prefix("LPT"))
        .is_some_and(|number| matches!(number.as_bytes(), [b'1'..=b'9']))
}

#[cfg(test)]
#[path = "sensitive_names_tests.rs"]
mod tests;
