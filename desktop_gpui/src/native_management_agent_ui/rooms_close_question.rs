//! What the Host asks before it closes an Agent for the lead, in the language
//! of the app. It is written by `question` in `room_closing.rs` of the Host.
use alera_gpui_desktop::native_i18n::{management_template, management_tr, UiLocale};
use regex::Regex;
use std::sync::LazyLock;

static CLOSING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r#"^Close (.+?)(?: "(.*)")?\?"#,
        r"(?: (It is still working\.|It waits for an answer in its Terminal\.))?",
        r"(?: (?:Its worktree has (\d+) changes? that (?:is|are) not committed\.",
        r"|(Git could not tell whether its worktree has open changes\.)))?$",
    ))
    .expect("valid pattern")
});

pub(super) fn asks_to_close(text: &str) -> bool {
    CLOSING.is_match(text)
}

/// Posted by the Host for a lead whose turn ended without words.
const NO_ANSWER: &str = "This turn ended without an answer.";

pub(super) fn is_no_answer(text: &str) -> bool {
    text.trim() == NO_ANSWER
}

/// What the Host wrote into a message, in the language of the app. The words
/// of anyone else stay as they are.
pub(super) fn host_words(locale: UiLocale, text: &str) -> String {
    let reason=text.lines().next().unwrap_or_default();
    if matches!(reason, "The lead switched because its quota ran out."
        | "The lead returned to its first choice after quota recovery."
        | "No lead Agent is available. Messages are queued until quota recovers.") {
        return management_tr(locale,reason)+&text[reason.len()..];
    }
    match is_no_answer(text) {
        true => management_tr(locale, NO_ANSWER),
        false => close_question(locale, text),
    }
}

/// Anything else stays as it is.
pub(super) fn close_question(locale: UiLocale, text: &str) -> String {
    let Some(asked) = CLOSING.captures(text) else {
        return text.to_owned();
    };
    let part = |at| asked.get(at).map(|part| part.as_str());
    let name = part(1).unwrap_or_default();
    let mut shown = vec![match part(2) {
        Some(title) => management_template(
            locale,
            "Close {name} \"{title}\"?",
            &[("name", name), ("title", title)],
        ),
        None => management_template(locale, "Close {name}?", &[("name", name)]),
    }];
    shown.extend(part(3).map(|state| management_tr(locale, state)));
    shown.extend(part(4).map(|count| {
        management_template(
            locale,
            "Its worktree has {count} changes that are not committed.",
            &[("count", count)],
        )
    }));
    shown.extend(part(5).map(|unknown| management_tr(locale, unknown)));
    shown.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_of_the_host_is_translated_and_others_are_not() {
        let told = |text| close_question(UiLocale::TraditionalChinese, text);
        assert_eq!(
            told("Close Claude \"Fix \"CI\"? now\"? It is still working. Its worktree has 2 changes that are not committed."),
            "要關閉 Claude「Fix \"CI\"? now」嗎？ 它還在工作。 它的工作樹有 2 項修改還沒提交。"
        );
        let said = |text| host_words(UiLocale::TraditionalChinese, text);
        assert_eq!(said("This turn ended without an answer."), "這一輪結束了，但沒有回答。");
        assert_eq!(said("The turn ended."), "The turn ended.");
        assert_eq!(told("Close Codex?"), "要關閉 Codex 嗎？");
        assert_eq!(told("Close the door? Or not."), "Close the door? Or not.");
        assert!(!asks_to_close("Which database?"));
    }
}
