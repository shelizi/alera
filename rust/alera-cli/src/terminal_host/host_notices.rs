//! The Host's sentences that a person reads in the group chat, on work cards
//! and about other computers, each with a code. Apps that know the code say it
//! in their own languages; older apps keep showing the sentence itself.
use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde_json::{json, Map, Value};

const CATALOG: &str = include_str!("host_notices.json");

fn catalog() -> &'static BTreeMap<String, String> {
    static READ: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    READ.get_or_init(|| serde_json::from_str(CATALOG).unwrap_or_default())
}

/// `{code, params}` of a sentence in the catalog. A template has at most the
/// one value `{name}`.
pub(crate) fn notice_of(sentence: &str) -> Option<Value> {
    // A whole sentence goes first: a file template could match it too.
    if let Some((code, _)) = catalog().iter().find(|(_, template)| *template == sentence) {
        return Some(json!({"code": code, "params": Map::new()}));
    }
    catalog().iter().find_map(|(code, template)| {
        let (before, after) = template.split_once("{name}")?;
        let name = sentence.strip_prefix(before)?.strip_suffix(after)?;
        (!name.is_empty()).then(|| json!({"code": code, "params": {"name": name}}))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sentence_has_its_code_and_values() {
        assert_eq!(
            notice_of("Question not found"),
            Some(json!({"code": "question_not_found", "params": {}}))
        );
        assert_eq!(
            notice_of("notes.txt is empty and cannot be sent."),
            Some(json!({"code": "file_empty", "params": {"name": "notes.txt"}}))
        );
        assert_eq!(notice_of("Something the apps do not know."), None);
    }

    #[test]
    fn every_sentence_has_words_in_the_shared_catalog() {
        let files = [
            include_str!(
                "../../../../packages/alera_management_ui/l10n/management_strings/rooms.json"
            ),
            include_str!(
                "../../../../packages/alera_management_ui/l10n/management_strings/chat.json"
            ),
            include_str!(
                "../../../../packages/alera_management_ui/l10n/management_strings/bots.json"
            ),
            include_str!(
                "../../../../packages/alera_management_ui/l10n/management_strings/computers.json"
            ),
            include_str!(
                "../../../../packages/alera_management_ui/l10n/management_strings/general.json"
            ),
            include_str!(
                "../../../../packages/alera_management_ui/l10n/management_strings/terminals.json"
            ),
            include_str!(
                "../../../../packages/alera_management_ui/l10n/management_strings/fresh_chat.json"
            ),
            include_str!(
                "../../../../packages/alera_management_ui/l10n/management_strings/work.json"
            ),
        ];
        let mut words = BTreeMap::<String, [String; 3]>::new();
        for file in files {
            words.extend(serde_json::from_str::<BTreeMap<String, [String; 3]>>(file).unwrap());
        }
        let missing: Vec<&String> = catalog()
            .values()
            .filter(|sentence| !words.contains_key(*sentence))
            .collect();
        assert!(!catalog().is_empty() && missing.is_empty(), "{missing:?}");
    }
}
