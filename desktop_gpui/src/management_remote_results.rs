//! What work on another computer changed or named, as the Host tells it, and
//! what can be done about each file. The same rules as the shared group chat
//! (`management_remote_result*.dart`).

use crate::management_remote_work::remote_file_problem;
use serde_json::Value;

const UNANSWERED: &str = "The other computer could not answer. Try again in a moment.";

/// How far the copy of a file on this computer is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CopyState {
    #[default]
    None,
    Fetching,
    Ready,
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResultCopy {
    pub state: CopyState,
    pub received: u64,
    pub size: u64,
    pub path: Option<String>,
    /// A code of the Host, or a sentence of an older one.
    pub problem: Option<String>,
    /// Opening it can run it.
    pub runnable: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResultFile {
    pub id: String,
    pub name: String,
    pub path: String,
    pub changed: bool,
    pub size: u64,
    pub added: u64,
    pub removed: u64,
    /// Whether its difference can be asked for.
    pub diff: bool,
    /// Why the file is not sent.
    pub problem: Option<String>,
    pub runnable: bool,
    pub copy: ResultCopy,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Results {
    pub files: Vec<ResultFile>,
    pub more: u64,
    pub shared: bool,
}

pub fn parse_copy(value: &Value) -> ResultCopy {
    ResultCopy {
        state: match value["state"].as_str() {
            Some("fetching") => CopyState::Fetching,
            Some("ready") => CopyState::Ready,
            Some("failed") => CopyState::Failed,
            _ => CopyState::None,
        },
        received: value["receivedBytes"].as_u64().unwrap_or(0),
        size: value["size"].as_u64().unwrap_or(0),
        path: value["path"].as_str().map(str::to_owned),
        problem: value["problem"].as_str().map(str::to_owned),
        runnable: value["runnable"] == true,
    }
}

pub fn parse_results(value: &Value) -> Results {
    let files = value["files"].as_array().into_iter().flatten();
    let files = files.filter_map(|file| {
        let text = |key: &str| file[key].as_str().map(str::to_owned);
        let number = |key: &str| file[key].as_u64().unwrap_or(0);
        let name = text("name")?;
        Some(ResultFile {
            id: text("id")?,
            path: text("path").unwrap_or_else(|| name.clone()),
            name,
            changed: file["from"] == "changed",
            size: number("size"),
            added: number("added"),
            removed: number("removed"),
            diff: file["diff"] == true,
            problem: text("problem"),
            runnable: file["runnable"] == true,
            copy: parse_copy(&file["local"]),
        })
    });
    Results {
        files: files.collect(),
        more: value["more"].as_u64().unwrap_or(0),
        shared: value["shared"] == true,
    }
}

/// What the user can do about a failed request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NextStep {
    Retry,
    /// The list is out of date.
    Refresh,
    None,
}

/// A sentence with `{name}` for the other computer, and what to do next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    pub text: String,
    pub step: NextStep,
}

/// A code of the Host or of the other computer in words. `said` is shown for a
/// code this app does not know.
pub fn code_words(code: &str, said: Option<&str>) -> Words {
    use NextStep::{None as Nothing, Refresh, Retry};
    let (text, step) = match code {
        "results_not_supported" => (
            "Alera on {name} cannot send files back yet. Update it there, then try again.",
            Retry,
        ),
        "offline" => ("{name} is not connected. Try again when it is.", Retry),
        "busy" => ("The other computer is busy. Try again in a moment.", Retry),
        "serverUnavailable" => ("The server cannot be reached.", Retry),
        "file_changed" => (
            "The file changed on the other computer. Refresh the list.",
            Refresh,
        ),
        "file_missing" => (
            "The file does not exist on the other computer any more.",
            Refresh,
        ),
        "file_too_large" => ("Files of more than 25 MB are not sent.", Nothing),
        "empty_file" => ("The file is empty.", Nothing),
        "secret_file" => (
            "This may hold a secret, so it is neither shown nor sent.",
            Nothing,
        ),
        "invalid_path" => ("The file is not inside the folder of this work.", Nothing),
        "storage_full" => (
            "Received files from that computer already use 1 GB here.",
            Nothing,
        ),
        "storage_unavailable" => ("The file could not be stored here.", Retry),
        "not_fetched" => ("Get the file from the other computer first.", Refresh),
        "not_approved" | "revoked" | "workspace_denied" | "project_denied" => (
            "The other computer does not accept work from this one any more.",
            Nothing,
        ),
        "read_failed" | "unavailable" => (UNANSWERED, Retry),
        _ => (said.unwrap_or(UNANSWERED), Retry),
    };
    Words {
        text: text.to_owned(),
        step,
    }
}

/// Whether a sentence of the Host says something to the user. Errors of the
/// connection, of files and of the database do not.
fn readable(sentence: &str) -> bool {
    if let Some((_, name)) = remote_file_problem(sentence) {
        return !name.contains(['/', '\\']);
    }
    let lower = sentence.to_lowercase();
    let inside = [
        "://",
        ":/",
        " /",
        "::",
        "database",
        "sqlite",
        "os error",
        "(code:",
        "panicked",
        "socket",
        "host error",
        "runtime error",
        "client is",
    ];
    sentence.starts_with(|first: char| first.is_ascii_uppercase())
        && sentence.chars().count() <= 301
        && !sentence.contains(['\n', '\\'])
        && !inside.iter().any(|mark| lower.contains(mark))
}

/// Why a request failed, from the code and the sentence that came with it.
pub fn error_words(code: Option<&str>, reason: Option<&str>) -> Words {
    let said = reason.map(str::trim).filter(|reason| readable(reason));
    match code {
        Some(code) => code_words(code, said),
        None => Words {
            text: said.unwrap_or(UNANSWERED).to_owned(),
            step: NextStep::Retry,
        },
    }
}

/// Of a copy that did not arrive.
pub fn copy_problem_words(problem: Option<&str>) -> Words {
    let problem = problem.unwrap_or("unavailable");
    let said = (problem.contains(' ') && readable(problem)).then_some(problem);
    code_words(problem, said)
}

/// What a received file offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offered {
    pub open: bool,
    pub show_in_folder: bool,
}

/// What can run is only ever shown in its folder. `runs_here` is what this
/// computer says about the name of the copy.
pub fn offered(file: &ResultFile, copy: &ResultCopy, runs_here: bool) -> Offered {
    let there = copy.state == CopyState::Ready && copy.path.is_some();
    Offered {
        open: there && !file.runnable && !copy.runnable && !runs_here,
        show_in_folder: there,
    }
}

/// Whether the newest card of a work on another computer has the button.
pub fn offers_files(arrived: bool, newest: bool, host_has_them: bool) -> bool {
    arrived && newest && host_has_them
}

pub fn percent(copy: &ResultCopy) -> u64 {
    match copy.size {
        0 => 0,
        size => (copy.received.min(size) * 100 + size / 2) / size,
    }
}

pub fn file_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{} KB", (bytes + 512) / 1024)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// The folder of a file, without its middle where it is long. Empty for a file
/// at the top.
pub fn folder_of(path: &str, longest: usize) -> String {
    let Some((folder, _)) = path.rsplit_once('/') else {
        return String::new();
    };
    let letters: Vec<char> = folder.chars().collect();
    if letters.len() <= longest.max(3) {
        return folder.to_owned();
    }
    let kept = longest.max(3) - 1;
    let start: String = letters[..kept / 2].iter().collect();
    let end: String = letters[letters.len() - (kept - kept / 2)..]
        .iter()
        .collect();
    format!("{start}…{end}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_i18n::{management_tr, UiLocale};
    use serde_json::json;

    fn ready(runnable: bool) -> ResultCopy {
        ResultCopy {
            state: CopyState::Ready,
            path: Some("C:/received/a.txt".into()),
            runnable,
            ..Default::default()
        }
    }

    #[test]
    fn a_list_of_the_host_is_read() {
        let results = parse_results(&json!({"shared":true,"more":3,"files":[
            {"id":"one","name":"a.rs","path":"src/a.rs","from":"changed","size":9,"added":2,
             "removed":1,"diff":true,"local":{"state":"fetching","receivedBytes":4,"size":9}},
            {"id":"two","name":"b","problem":"secret_file","runnable":true},
            {"name":"no id"},
        ]}));
        assert!(results.shared && results.more == 3 && results.files.len() == 2);
        let (first, second) = (&results.files[0], &results.files[1]);
        assert!(first.changed && first.diff && first.copy.state == CopyState::Fetching);
        assert_eq!(percent(&first.copy), 44);
        assert_eq!(second.path, "b");
        assert!(second.runnable && second.copy.state == CopyState::None);
    }

    #[test]
    fn what_can_run_is_only_shown_in_its_folder() {
        let file = ResultFile::default();
        let both = Offered {
            open: true,
            show_in_folder: true,
        };
        let folder = Offered {
            open: false,
            show_in_folder: true,
        };
        assert_eq!(offered(&file, &ready(false), false), both);
        assert_eq!(offered(&file, &ready(true), false), folder);
        assert_eq!(offered(&file, &ready(false), true), folder);
        let listed = ResultFile {
            runnable: true,
            ..Default::default()
        };
        assert_eq!(offered(&listed, &ready(false), false), folder);
        let none = Offered {
            open: false,
            show_in_folder: false,
        };
        assert_eq!(offered(&file, &ResultCopy::default(), false), none);
    }

    #[test]
    fn a_failure_says_what_can_be_done() {
        assert_eq!(code_words("offline", None).step, NextStep::Retry);
        assert_eq!(code_words("file_changed", None).step, NextStep::Refresh);
        assert_eq!(code_words("secret_file", None).step, NextStep::None);
        assert_eq!(
            error_words(Some("new_code"), Some("Try it later.")).text,
            "Try it later."
        );
        let inside = error_words(None, Some("Host error: database is locked"));
        assert_eq!(inside.text, UNANSWERED);
        assert_eq!(copy_problem_words(None).text, UNANSWERED);
        assert_eq!(
            copy_problem_words(Some("storage_full")).step,
            NextStep::None
        );
    }

    #[test]
    fn every_sentence_is_translated() {
        for code in [
            "results_not_supported",
            "offline",
            "busy",
            "serverUnavailable",
            "file_changed",
            "file_missing",
            "file_too_large",
            "empty_file",
            "secret_file",
            "invalid_path",
            "storage_full",
            "storage_unavailable",
            "not_fetched",
            "revoked",
            "unavailable",
        ] {
            let text = code_words(code, None).text;
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                assert_ne!(management_tr(locale, &text), text, "{code}");
            }
        }
    }

    #[test]
    fn the_button_needs_work_that_arrived_and_a_host_that_has_the_files() {
        assert!(offers_files(true, true, true));
        assert!(!offers_files(false, true, true));
        assert!(!offers_files(true, false, true));
        assert!(!offers_files(true, true, false));
    }

    #[test]
    fn sizes_and_long_folders_are_short() {
        assert_eq!(file_size(10), "10 B");
        assert_eq!(file_size(2048), "2 KB");
        assert_eq!(file_size(3 * 1024 * 1024 / 2), "1.5 MB");
        assert_eq!(folder_of("a.rs", 10), "");
        assert_eq!(folder_of("src/a.rs", 10), "src");
        assert_eq!(folder_of("abcdefghij/klmnop/a.rs", 7), "abc…nop");
    }
}
