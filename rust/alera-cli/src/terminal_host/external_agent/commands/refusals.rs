//! Commands that are almost always a mistake here: publishing, deploying,
//! reaching other computers, driving Alera and deleting outside the worktree.
//!
//! This is no sandbox. It reads the words of the command, and a script, a
//! variable or another program does any of it without being noticed.

const NEVER_RUN: &[&str] = &[
    "alera",
    "alera-dev",
    "az",
    "aws",
    "diskpart",
    "firebase",
    "fly",
    "format",
    "gcloud",
    "gh",
    "helm",
    "kubectl",
    "netlify",
    "reg",
    "runas",
    "sc",
    "schtasks",
    "scp",
    "sftp",
    "shutdown",
    "ssh",
    "sudo",
    "terraform",
    "vercel",
    "wmic",
    "wrangler",
];
const DELETING: &[&str] = &["del", "erase", "rd", "rmdir", "rm", "remove-item", "ri"];
/// Words before the program that is run.
const WRAPPERS: &[&str] = &[
    "bash",
    "call",
    "cmd",
    "command",
    "env",
    "nohup",
    "powershell",
    "pwsh",
    "sh",
    "start",
    "time",
];

fn plain(word: &str) -> String {
    let word = word.trim_matches(['"', '\'', '(', ')', '{', '}', '@']);
    let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
    let name = name.to_ascii_lowercase();
    [".exe", ".cmd", ".bat", ".ps1"]
        .iter()
        .find_map(|kind| name.strip_suffix(kind).map(str::to_owned))
        .unwrap_or(name)
}

fn segments(command: &str) -> impl Iterator<Item = Vec<&str>> {
    command
        .split(['&', '|', ';', '<', '>', '`'])
        .map(|part| part.split_whitespace().collect::<Vec<_>>())
        .filter(|words| !words.is_empty())
}

/// The place of the program in `words`.
fn program(words: &[&str]) -> usize {
    words
        .iter()
        .position(|word| {
            let option = word.starts_with('-') || word.len() == 2 && word.starts_with('/');
            let assignment = word.contains('=') && !word.contains(['/', '\\']);
            !option && !assignment && !WRAPPERS.contains(&plain(word).as_str())
        })
        .unwrap_or(0)
}

fn leaves_worktree(argument: &str) -> bool {
    let argument = argument.trim_matches(['"', '\'']);
    let switch = argument.starts_with('/') && argument.len() <= 3;
    !switch
        && (argument.starts_with(['/', '\\', '~'])
            || argument.get(1..2) == Some(":")
            || argument.split(['/', '\\']).any(|part| part == "..")
            || argument.contains(['%', '$']))
}

pub(super) fn refused(command: &str) -> bool {
    segments(command).any(|words| {
        let at = program(&words);
        let names: Vec<String> = words.iter().map(|word| plain(word)).collect();
        let has = |name: &str| names.iter().any(|word| word == name);
        // The first word after `docker`, options aside.
        let docker = names
            .iter()
            .position(|word| word == "docker")
            .and_then(|from| names[from + 1..].iter().find(|word| !word.starts_with('-')));
        let publishes = ["cargo", "npm", "pnpm", "yarn", "dart", "flutter"]
            .iter()
            .any(|tool| has(tool))
            && (has("publish") || has("login"));
        let pushes = has("git") && (has("push") || has("send-pack"))
            || docker.is_some_and(|verb| matches!(verb.as_str(), "push" | "login"));
        let removes_worktree =
            has("git") && has("worktree") && (has("remove") || has("prune") || has("move"));
        let deploys = ["make", "npm", "pnpm", "yarn", "just"]
            .iter()
            .any(|tool| has(tool))
            && names.iter().any(|word| word.starts_with("deploy"));
        let deletes_outside = DELETING.contains(&names[at].as_str())
            && words[at + 1..].iter().any(|word| leaves_worktree(word));
        NEVER_RUN.contains(&names[at].as_str())
            || publishes
            || pushes
            || removes_worktree
            || deploys
            || deletes_outside
    })
}

/// Only one of these builds at a time. A build that calls cargo by itself is
/// not recognized.
pub(super) fn runs_cargo(command: &str) -> bool {
    segments(command).any(|words| words.iter().any(|word| plain(word) == "cargo"))
}
