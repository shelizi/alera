//! Fails when a text of the interface has no translation. The sources are read
//! from disk, so a new file is covered without being listed anywhere.
//!
//! A new text needs an entry with all languages in `locales/*.yml` and a `tr`
//! or `tr_message` where it is drawn. Text that must stay as it is goes, with
//! its reason, into `untranslated_texts.txt`.

use super::source_literals::{literals, Literal};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

const EXCEPTIONS: &str = include_str!("untranslated_texts.txt");
const LANGUAGES: [&str; 3] = ["zh-TW", "zh-CN", "ja"];
const TRANSLATE: [&str; 3] = ["tr", "tr_message", "with_placeholder"];
/// The group chat and Bots also have tables of their own, and the catalog that
/// they share with the phone.
const SHARED: [&str; 5] = [
    "management_tr",
    "management_template",
    ".t",
    ".tf",
    ".status_text",
];
const FILLED_IN: [&str; 3] = ["management_template", ".tf", "chat_template"];
const CHAT: [&str; 2] = ["chat_text", "chat_template"];
const BOT: [&str; 1] = ["bot_text"];
/// Calls that draw their text as it is.
const DRAWN: [&str; 20] = [
    ".child",
    ".label",
    ".title",
    ".tooltip",
    ".description",
    ".placeholder",
    ".ok_text",
    ".cancel_text",
    ".accessibility_label",
    ".aria_label",
    ".caption",
    "action_button",
    "compact_action",
    "icon_button",
    "choice_button",
    "menu_item",
    "sidebar_menu_item",
    "setting_note",
    "status_tag",
    ".set_window_title",
];
/// Calls that take data, compare text, or report a cause that stays English.
const NOT_DRAWN: [&str; 52] = [
    "Err",
    "map_err",
    "ok_or",
    "ok_or_else",
    "invalid",
    "forbidden",
    "expect",
    "eprintln!",
    "println!",
    "write!",
    "writeln!",
    "panic!",
    "unreachable!",
    "compile_error!",
    "starts_with",
    "contains",
    "ends_with",
    "font_family",
    "matches!",
    "key_context",
    "find",
    "strip_prefix",
    "strip_suffix",
    "assert!",
    "record_error",
    "parse",
    "join",
    "theme_for_name",
    "eq_ignore_ascii_case",
    "arg",
    "args",
    "var",
    "var_os",
    "json!",
    "split_once",
    "id",
    "other",
    "bail!",
    "ensure!",
    "query_row",
    "execute_batch",
    "git_in_dir",
    "find_syntax_by_name",
    "reference",
    "set_target",
    "stash_save",
    "fail",
    "now",
    "trim_start_matches",
    "match_indices",
    "is_some_and",
    "[]",
];

#[derive(Clone, Default)]
struct Catalog {
    keys: HashSet<String>,
    shapes: HashSet<String>,
}

impl Catalog {
    fn read(folder: &Path) -> Self {
        let mut languages: HashMap<String, Vec<String>> = HashMap::new();
        for entry in std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().path())
        {
            if entry.extension().is_none_or(|kind| kind != "yml") {
                continue;
            }
            let mut key = String::new();
            for line in std::fs::read_to_string(entry).unwrap().lines() {
                // A key too long for a plain one is written with `? `.
                let line = line.strip_prefix("? ").unwrap_or(line);
                if line.starts_with('"') {
                    key = serde_json::from_str(line.trim_end().trim_end_matches(':')).unwrap();
                } else if let Some((language, text)) = line.trim().split_once(": ") {
                    if text.len() > 2 {
                        languages
                            .entry(key.clone())
                            .or_default()
                            .push(language.to_owned());
                    }
                }
            }
        }
        languages.retain(|_, found| {
            LANGUAGES
                .iter()
                .all(|language| found.iter().any(|one| one == language))
        });
        let shapes = languages.keys().map(|key| shape(key)).collect();
        Self {
            keys: languages.into_keys().collect(),
            shapes,
        }
    }

    fn with(mut self, texts: impl IntoIterator<Item = String>) -> Self {
        for text in texts {
            self.shapes.insert(shape(&text));
            self.keys.insert(text);
        }
        self
    }

    fn knows(&self, text: &str) -> bool {
        self.keys.contains(text)
            || self.keys.contains(text.trim())
            || self.shapes.contains(&shape(text))
    }
}

/// The text with every placeholder reduced to `{}`. A path such as
/// `{remote}/{branch}` is one value to a translated sentence.
fn shape(text: &str) -> String {
    let text = text.replace("{{", "\u{1}").replace("}}", "\u{2}");
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some((before, after)) = rest.split_once('{') {
        let Some((_, after)) = after.split_once('}') else {
            break;
        };
        out.push_str(before);
        out.push_str("{}");
        rest = after;
    }
    out.push_str(rest);
    out.replace("{}/{}", "{}")
        .replace('\u{1}', "{")
        .replace('\u{2}', "}")
}

/// Which words each translating function finds.
struct Catalogs {
    own: Catalog,
    shared: Catalog,
    chat: Catalog,
    bot: Catalog,
    any: Catalog,
}

impl Catalogs {
    fn read(root: &Path) -> Self {
        let own = Catalog::read(&root.join("locales"));
        let folder = root.join("../packages/alera_management_ui/l10n/management_strings");
        let mut words = HashMap::<String, [String; 3]>::new();
        for file in std::fs::read_dir(folder).unwrap() {
            let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
            let entries: HashMap<String, [String; 3]> = serde_json::from_str(&text).unwrap();
            words.extend(entries);
        }
        let shared = Catalog::default().with(words.into_keys());
        // The patterns of their `match`; the compiler checks the languages.
        let table = |file: &str| {
            let source =
                std::fs::read_to_string(root.join("src/native_management_agent_ui").join(file))
                    .unwrap();
            literals(&source)
                .into_iter()
                .filter(|literal| literal.compared)
                .map(|literal| literal.value)
                .collect::<Vec<_>>()
        };
        let chat = shared.clone().with(table("chat_strings.rs"));
        let bot = own.clone().with(table("bots_strings.rs"));
        let any = Catalog {
            keys: chat.keys.union(&bot.keys).cloned().collect(),
            shapes: chat.shapes.union(&bot.shapes).cloned().collect(),
        };
        Self {
            own,
            shared,
            chat,
            bot,
            any,
        }
    }

    fn of(&self, call: &str) -> Option<&Catalog> {
        [
            (&TRANSLATE[..], &self.own),
            (&SHARED[..], &self.shared),
            (&CHAT[..], &self.chat),
            (&BOT[..], &self.bot),
        ]
        .into_iter()
        .find_map(|(calls, catalog)| calls.contains(&call).then_some(catalog))
    }
}

fn has_word(text: &str, letters: usize) -> bool {
    shape(text)
        .split(|ch: char| !ch.is_ascii_alphabetic())
        .any(|word| word.len() >= letters)
}

/// Whether a literal reads like a sentence or label, not like an id.
fn reads_like_text(text: &str) -> bool {
    let word = text.trim_end_matches("...").trim_end_matches('…');
    let label = word.starts_with(|ch: char| ch.is_ascii_uppercase())
        && word.chars().skip(1).all(|ch| ch.is_ascii_lowercase());
    has_word(text, 3)
        && (label || text.trim().contains(' '))
        && !text.starts_with(['<', '#'])
        && !text.starts_with("http")
}

#[derive(Default)]
struct Exceptions {
    files: Vec<String>,
    texts: HashSet<String>,
}

impl Exceptions {
    /// `# reason` lines, `@start of a file path` lines, and JSON strings.
    fn read(source: &str) -> Self {
        let mut all = Self::default();
        let mut explained = false;
        for line in source.lines().filter(|line| !line.is_empty()) {
            if line.starts_with('#') {
                explained = true;
                continue;
            }
            assert!(explained, "an exception needs a reason: {line}");
            match line.strip_prefix('@') {
                Some(file) => all.files.push(file.to_owned()),
                None => drop(
                    all.texts
                        .insert(shape(&serde_json::from_str::<String>(line).unwrap())),
                ),
            }
        }
        all
    }
}

/// Why this literal is a gap, if it is one.
fn gap(literal: &Literal, catalogs: &Catalogs, exceptions: &Exceptions) -> Option<&'static str> {
    let text = literal.value.as_str();
    if literal.compared
        || literal.around.iter().any(|call| call == "Regex::new")
        || exceptions.texts.contains(&shape(text))
    {
        return None;
    }
    let (mut call, at) = literal.call();
    if call == "format!" {
        call = literal.around[at + 1..]
            .iter()
            .map(String::as_str)
            .find(|name| !matches!(*name, "{" | ""))
            .unwrap_or("");
    }
    if let Some(catalog) = catalogs.of(call) {
        // The name of a value that is filled in, not a text.
        if FILLED_IN.contains(&call) && text.chars().all(|ch| ch.is_ascii_lowercase()) {
            return None;
        }
        return (has_word(text, 3) && !catalog.knows(text)).then_some("has no translation");
    }
    if !reads_like_text(text)
        || literal
            .around
            .iter()
            .take(3)
            .any(|name| NOT_DRAWN.contains(&name.trim_start_matches('.')))
    {
        return None;
    }
    if !catalogs.any.knows(text) {
        return Some("has no translation");
    }
    DRAWN.contains(&call).then_some("is drawn without tr")
}

fn sources(folder: &Path, root: &Path, found: &mut Vec<(String, String)>) {
    for path in std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
    {
        if path.is_dir() {
            sources(&path, root, found);
        } else if path.extension().is_some_and(|kind| kind == "rs") {
            let name = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if !name.ends_with("tests.rs") && !name.ends_with("_test.rs") && !name.contains("smoke")
            {
                found.push((name, std::fs::read_to_string(&path).unwrap()));
            }
        }
    }
}

#[test]
fn every_text_of_the_interface_is_translated() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let catalogs = Catalogs::read(root);
    let exceptions = Exceptions::read(EXCEPTIONS);
    let mut files = Vec::new();
    sources(&root.join("src"), &root.join("src"), &mut files);
    files.sort();
    assert!(files.len() > 200 && catalogs.own.keys.len() > 3000);
    for listed in &exceptions.files {
        assert!(
            files
                .iter()
                .any(|(name, _)| name.starts_with(listed.as_str())),
            "{listed} is gone"
        );
    }
    let mut gaps = Vec::new();
    for (name, source) in &files {
        if exceptions
            .files
            .iter()
            .any(|listed| name.starts_with(listed.as_str()))
        {
            continue;
        }
        for literal in literals(source) {
            if let Some(why) = gap(&literal, &catalogs, &exceptions) {
                gaps.push(format!(
                    "{name}:{} {why}: {:?}",
                    literal.line, literal.value
                ));
            }
        }
    }
    assert!(
        gaps.is_empty(),
        "{} texts, see source_text_check.rs:\n{}",
        gaps.len(),
        gaps.join("\n")
    );
}

/// Removing a Worktree deletes files, so its reasons are translated too, those
/// of the Host included.
#[test]
fn every_reason_against_removing_a_worktree_is_translated() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let catalog = Catalog::read(&root.join("locales"));
    let mut seen = 0;
    for (file, calls) in [
        ("src/worktree_manager.rs", ["invalid", "forbidden"]),
        (
            "../rust/alera-cli/src/managed_workspace_removal.rs",
            ["bail!", "bail!"],
        ),
        (
            "../rust/alera-cli/src/managed_workspace_branch_removal.rs",
            ["bail!", "bail!"],
        ),
        (
            "../rust/alera-cli/src/managed_workspace_storage.rs",
            ["bail!", "bail!"],
        ),
    ] {
        for literal in literals(&std::fs::read_to_string(root.join(file)).unwrap()) {
            if calls.contains(&literal.call().0) {
                seen += 1;
                assert!(
                    catalog.knows(&literal.value),
                    "{file}:{} has no translation: {:?}",
                    literal.line,
                    literal.value
                );
            }
        }
    }
    assert!(seen > 30, "{seen}");
}

#[test]
fn a_new_text_without_translation_is_reported() {
    let own = Catalog {
        keys: ["Known text".to_owned()].into(),
        shapes: ["Known text".to_owned(), "Saved {} of {}".to_owned()].into(),
    };
    let shared = Catalog::default().with(["Chat text".to_owned()]);
    let any = own.clone().with(["Chat text".to_owned()]);
    let catalogs = Catalogs {
        chat: shared.clone(),
        bot: own.clone(),
        own,
        shared,
        any,
    };
    let exceptions = Exceptions::read(
        r#"# a name
"Some Product"
# Key binding contexts are not displayed copy.
"AleraManagementAgent > AleraManagementRoom"
"AleraManagementAgent > AleraManagementRoom > Input"
"#,
    );
    let found = |source: &str| -> Vec<&'static str> {
        literals(source)
            .iter()
            .filter_map(|literal| gap(literal, &catalogs, &exceptions))
            .collect()
    };
    let missing = "has no translation";
    assert_eq!(
        found(r#"fn a() { row.child(tr(locale, "New text")); }"#),
        [missing]
    );
    assert_eq!(
        found(r#"fn a() { row.child(tr(locale, if busy { "Known text" } else { "Working…" })); }"#),
        [missing]
    );
    assert_eq!(
        found(r#"fn a() { self.status = "New text".into(); }"#),
        [missing]
    );
    assert_eq!(
        found(r#"fn a() { row.child(tr_message(locale, &format!("Lost {n} rows"))); }"#),
        [missing]
    );
    assert_eq!(
        found(r#"fn a() { row.child("Known text"); }"#),
        ["is drawn without tr"]
    );
    assert!(found(
        r#"fn a() { KeyBinding::new("ctrl-f", ShowRoomSearch, Some("AleraManagementAgent > AleraManagementRoom")); }"#
    )
    .is_empty());
    assert!(found(
        r#"fn a() { KeyBinding::new("ctrl-f", ShowRoomSearch, Some("AleraManagementAgent > AleraManagementRoom > Input")); }"#
    )
    .is_empty());
    assert_eq!(
        found(r#"fn a() { row.child("A visible label"); }"#),
        [missing]
    );
    assert_eq!(
        found(r#"fn a() { Button::new("x").label(format!("Saved {a} of {}", b)); }"#),
        ["is drawn without tr"]
    );
    // A word of the chat is not known to the rest of the interface.
    assert_eq!(
        found(r#"fn a() { row.child(tr(locale, "Chat text")); }"#),
        [missing]
    );
    assert_eq!(
        found(r#"fn a() { row.child(self.t("Known text")); }"#),
        [missing]
    );
    assert!(found(
        r#"fn a() { Regex::new(concat!(r"New text", r"Another untranslated phrase")).unwrap(); }"#
    )
    .is_empty());
    assert_eq!(found(r#"fn a() { row.child("New text"); }"#), [missing]);
    assert!(found(
        r#"fn a() { row.child(self.t("Chat text")).child(bot_text(locale, "Known text")); }"#
    )
    .is_empty());
    // Fine, or never shown.
    assert!(found(r##"
        // "Commented text"
        fn a<'a>() {
            row.child(tr(locale, "Known text")).child("Some Product").id("some-id");
            let c = ['"', '\'', '\\'];
            self.status = format!("Saved {a} of {b}/{c}");
            match kind { "Other text" => 1, _ if kind == "More text" => 2, _ => return Err("Bad input".into()) };
            let raw = r#"Known text"#;
            row.child(label("Known text"));
        }
        #[cfg(test)]
        mod tests { fn b() { row.child("Only in a test"); } }
    "##).is_empty());
    assert_eq!(
        literals("#[cfg(test)]\nuse a;\nfn b() { c(\"After it\") }").len(),
        1
    );
}
