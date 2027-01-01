//! The environment of a command: only what tools need to be found and to work.
//! Everything else of the Host stays with the Host, its tokens and keys too.

use std::collections::BTreeMap;

/// Names that are passed on, whatever their case.
const KEPT: &[&str] = &[
    "ALLUSERSPROFILE",
    "ANDROID_HOME",
    "ANDROID_SDK_ROOT",
    "APPDATA",
    "CARGO_HOME",
    "CARGO_TARGET_DIR",
    "COMMONPROGRAMFILES",
    "COMMONPROGRAMFILES(X86)",
    "COMMONPROGRAMW6432",
    "COMPUTERNAME",
    "COMSPEC",
    "DRIVERDATA",
    "FLUTTER_PREBUILT_ENGINE_VERSION",
    "FLUTTER_ROOT",
    "HOME",
    "HOMEDRIVE",
    "HOMEPATH",
    "INCLUDE",
    "JAVA_HOME",
    "LANG",
    "LIB",
    "LIBPATH",
    "LOCALAPPDATA",
    "LOGNAME",
    "NUMBER_OF_PROCESSORS",
    "OS",
    "PATH",
    "PATHEXT",
    "PROCESSOR_ARCHITECTURE",
    "PROCESSOR_IDENTIFIER",
    "PROCESSOR_LEVEL",
    "PROCESSOR_REVISION",
    "PNPM_HOME",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "PROGRAMFILES(X86)",
    "PROGRAMW6432",
    "PUBLIC",
    "PUB_CACHE",
    "RUSTUP_HOME",
    "SCCACHE_DIR",
    "SCOOP",
    "SHELL",
    "SYSTEMDRIVE",
    "SYSTEMROOT",
    "TEMP",
    "TMP",
    "TMPDIR",
    "USER",
    "USERDOMAIN",
    "USERNAME",
    "USERPROFILE",
    "VCINSTALLDIR",
    "VCTOOLSINSTALLDIR",
    "VULKAN_SDK",
    "WINDIR",
    "WINDOWSSDKDIR",
];

/// Git asks nobody and uses no stored login. A command can set these again, so
/// this stops accidents and not intent.
const WITHOUT_LOGIN: &[(&str, &str)] = &[
    ("GIT_TERMINAL_PROMPT", "0"),
    ("GCM_INTERACTIVE", "never"),
    ("GIT_ASKPASS", ""),
    ("SSH_ASKPASS", ""),
    ("GIT_CONFIG_COUNT", "1"),
    ("GIT_CONFIG_KEY_0", "credential.helper"),
    ("GIT_CONFIG_VALUE_0", ""),
    (
        "GIT_SSH_COMMAND",
        "ssh -o BatchMode=yes -o IdentitiesOnly=yes -o IdentityFile=none -o IdentityAgent=none",
    ),
];

pub(super) async fn of_a_command() -> BTreeMap<String, String> {
    let all = match crate::login_shell_environment::login_shell_command_environment().await {
        Some(all) => all,
        None => std::env::vars().collect(),
    };
    filtered(all)
}

pub(super) fn filtered(all: BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut kept: BTreeMap<String, String> = all
        .into_iter()
        .filter(|(name, _)| {
            let upper = name.to_ascii_uppercase();
            KEPT.contains(&upper.as_str()) || upper.starts_with("LC_")
        })
        .collect();
    for (name, value) in WITHOUT_LOGIN {
        kept.insert((*name).to_owned(), (*value).to_owned());
    }
    kept
}
