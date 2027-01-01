//! What the Host asks before it closes an Agent for the lead, in the language
//! of the app. It is written by `question` in `room_closing.rs` of the Host.
use super::rooms_relations::card_answer_question;
use alera_gpui_desktop::management_rooms::RoomMessage;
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

static PEER_STOP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"^(?:(Work from other computers was turned off)|(.+?) was revoked) ",
        r"while (1|(\d+)) dispatched tasks? (?:is|are) still running\. ",
        r"Stop (?:it|them) or keep (?:it|them) running\?$",
    ))
    .expect("valid pattern")
});

pub(super) fn asks_to_close(text: &str) -> bool {
    CLOSING.is_match(text) || PEER_STOP.is_match(text)
}

/// Posted by the Host for a lead whose turn ended without words.
const NO_ANSWER: &str = "This turn ended without an answer.";

pub(super) fn is_no_answer(text: &str) -> bool {
    text.trim() == NO_ANSWER
}

/// Posted by the Host after switching an assignment's model or effort.
static MODEL_CHANGE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"^Model change for (.+?): ",
        r"(model [^,()]+(?:, effort [^,()]+)?|effort [^,()]+) ",
        r"\((confirmed|sent, unconfirmed|saved for next start|failed: .+)\)\.$",
    ))
    .expect("valid pattern")
});

/// What the Host asks before it creates a Bot, and what it writes afterwards.
/// Only the first line, because the purpose follows the question.
static BOT_CREATION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r#"^(?:Create Bot "(.+)"\?|Bot "(.+)" was created\."#,
        r#"|Bot creation for "(.+)" was cancelled\.)$"#,
    ))
    .expect("valid pattern")
});

fn bot_creation_notice(locale: UiLocale, text: &str) -> Option<String> {
    let first = text.lines().next()?;
    let matched = BOT_CREATION.captures(first)?;
    let told = |at| matched.get(at).map(|name| name.as_str());
    let shown = if let Some(name) = told(1) {
        management_template(locale, "Create Bot \"{name}\"?", &[("name", name)])
    } else if let Some(name) = told(2) {
        management_template(locale, "Bot \"{name}\" was created.", &[("name", name)])
    } else {
        let name = told(3)?;
        management_template(
            locale,
            "Bot creation for \"{name}\" was cancelled.",
            &[("name", name)],
        )
    };
    Some(shown + &text[first.len()..])
}

/// The words of the user, with what the Host stored before an own answer to a
/// question card in the own language. The Agent reads the stored words.
pub(super) fn own_answer_words(locale: UiLocale, text: &str) -> String {
    own_answer_search(locale, text, &[]).0
}

/// [`own_answer_words`] with the places a search found, counted in characters,
/// moved along. A place inside what was replaced marks the whole word.
pub(super) fn own_answer_search(
    locale: UiLocale,
    text: &str,
    matches: &[(usize, usize)],
) -> (String, Vec<(usize, usize)>) {
    const STORED: &str = "Other (typed by the user): ";
    let word = management_tr(locale, "Other").to_string();
    let mut shown = String::with_capacity(text.len());
    let mut starts = Vec::new();
    let mut copied = 0;
    for (at, _) in text.match_indices(STORED) {
        if matches!(text[..at].chars().last(), None | Some(' ' | '\n')) {
            shown.push_str(&text[copied..at]);
            shown.push_str(&word);
            shown.push_str(": ");
            copied = at + STORED.len();
            starts.push(text[..at].chars().count());
        }
    }
    shown.push_str(&text[copied..]);
    let stored = STORED.chars().count();
    let word = word.chars().count();
    let moved = |place: usize, end: bool| {
        let mut shifted = place;
        for (index, start) in starts.iter().enumerate() {
            if place <= *start {
                break;
            }
            if place < start + stored {
                // Each replacement before this one is `word + 2` long.
                let before = start + index * (word + 2) - index * stored;
                return before + if end { word } else { 0 };
            }
            shifted = shifted + word + 2 - stored;
        }
        shifted
    };
    let matches = matches
        .iter()
        .map(|(start, end)| (moved(*start, false), moved(*end, true)))
        .collect();
    (shown, matches)
}

/// The choice a confirmation card sent for the user, in the own language.
/// None for anything else, so words anyone typed stay as they are.
pub(super) fn card_choice_words(
    locale: UiLocale,
    messages: &[RoomMessage],
    answer_id: Option<&str>,
    text: &str,
) -> Option<String> {
    let choice = text.trim();
    if !matches!(choice, "Agree" | "Don't") {
        return None;
    }
    let card = card_answer_question(messages, answer_id?)?;
    let asked = card.question.as_ref()?;
    asked
        .is_confirmation()
        .then(|| management_tr(locale, choice))
}

/// What the Host wrote into a message, in the language of the app. The words
/// of anyone else stay as they are.
pub(super) fn host_words(locale: UiLocale, said: &str) -> String {
    let text = own_answer_words(locale, said);
    let text = text.as_str();
    let reason = text.lines().next().unwrap_or_default();
    if matches!(
        reason,
        "The lead switched because its quota ran out."
            | "The lead returned to its first choice after quota recovery."
            | "No lead Agent is available. Messages are queued until quota recovers."
            | "The lead started a new conversation."
            | "The other computer could not start the Agent."
            | "The task text cannot be given to this Agent."
            | "This Bot could not get the new tools of Alera. It goes on in the same conversation with its earlier ones."
            | "This Bot lost its Alera tools during an update. Its program is started again when it is idle and continues the same conversation."
    ) {
        return management_tr(locale, reason) + &text[reason.len()..];
    }
    if is_no_answer(text) {
        return management_tr(locale, NO_ANSWER);
    }
    if let Some(changed) = model_change_notice(locale, text) {
        return changed;
    }
    for (pattern, template, name) in OTHER_COMPUTER.iter() {
        if let Some(found) = pattern.captures(text) {
            return management_template(locale, template, &[(name, &found[1])]);
        }
    }
    close_question(locale, text)
}

/// What the Host posts about work between two computers, with the computer or
/// the title in it.
static OTHER_COMPUTER: std::sync::LazyLock<Vec<(regex::Regex, &str, &str)>> =
    std::sync::LazyLock::new(|| {
        [
            ("The user took this work over on {host}.", "host"),
            ("The lead of {host} takes care of this work now.", "host"),
            ("{host} handed this work back.", "host"),
            (
                "This work was taken over on {host}, and its Agent has been waiting there for 30 minutes. It was not handed back yet.",
                "host",
            ),
            (
                "\"{title}\" came from another computer and was taken over here. Its Agent has been waiting for 30 minutes. Accept the work or hand it back.",
                "title",
            ),
        ]
        .into_iter()
        .filter_map(|(template, name)| {
            let (before, after) = template.split_once(&format!("{{{name}}}"))?;
            let pattern = format!("^{}(.+?){}$", regex::escape(before), regex::escape(after));
            Some((regex::Regex::new(&pattern).ok()?, template, name))
        })
        .collect()
    });

fn model_change_notice(locale: UiLocale, text: &str) -> Option<String> {
    let matched = MODEL_CHANGE.captures(text)?;
    let title = matched.get(1)?.as_str();
    let raw_changes = matched.get(2)?.as_str();
    let raw_outcome = matched.get(3)?.as_str();
    let changes = raw_changes
        .split(", ")
        .map(|part| {
            if let Some(model) = part.strip_prefix("model ") {
                management_template(locale, "model {model}", &[("model", model)])
            } else if let Some(effort) = part.strip_prefix("effort ") {
                management_template(locale, "effort {effort}", &[("effort", effort)])
            } else {
                part.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    let outcome = match raw_outcome.strip_prefix("failed: ") {
        Some(reason) => management_template(locale, "failed: {reason}", &[("reason", reason)]),
        None => management_tr(locale, raw_outcome),
    };
    Some(management_template(
        locale,
        "Model change for {title}: {changes} ({outcome}).",
        &[
            ("title", title),
            ("changes", &changes),
            ("outcome", &outcome),
        ],
    ))
}

/// Anything else stays as it is.
pub(super) fn close_question(locale: UiLocale, text: &str) -> String {
    if let Some(creation) = bot_creation_notice(locale, text) {
        return creation;
    }
    if let Some(peer) = PEER_STOP.captures(text) {
        let single = peer.get(3).is_some_and(|count| count.as_str() == "1");
        let count = peer.get(4).map_or("1", |count| count.as_str());
        if peer.get(1).is_some() {
            return if single {
                management_tr(
                    locale,
                    "Work from other computers was turned off while 1 dispatched task is still running. Stop it or keep it running?",
                )
            } else {
                management_template(
                    locale,
                    "Work from other computers was turned off while {count} dispatched tasks are still running. Stop them or keep them running?",
                    &[("count", count)],
                )
            };
        }
        let name = peer.get(2).map_or("", |name| name.as_str());
        return if single {
            management_template(
                locale,
                "{name} was revoked while 1 dispatched task is still running. Stop it or keep it running?",
                &[("name", name)],
            )
        } else {
            management_template(
                locale,
                "{name} was revoked while {count} dispatched tasks are still running. Stop them or keep them running?",
                &[("name", name), ("count", count)],
            )
        };
    }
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
    fn an_own_answer_is_named_in_the_own_language() {
        let shown = |text| own_answer_words(UiLocale::TraditionalChinese, text);
        assert_eq!(shown("Other (typed by the user): DuckDB"), "其他: DuckDB");
        assert_eq!(
            shown("Which? A, Other (typed by the user): B"),
            "Which? A, 其他: B"
        );
        let cited = "it says 'Other (typed by the user): '";
        assert_eq!(shown(cited), cited);

        // Before, inside and after what is replaced.
        let (text, places) = own_answer_search(
            UiLocale::TraditionalChinese,
            "Which? Other (typed by the user): DuckDB",
            &[(0, 5), (23, 27), (34, 40)],
        );
        let marked: Vec<String> = places
            .iter()
            .map(|(start, end)| text.chars().take(*end).skip(*start).collect())
            .collect();
        assert_eq!(marked, ["Which", "其他", "DuckDB"]);
    }

    #[test]
    fn only_what_a_confirmation_card_sent_is_translated() {
        let asked = serde_json::json!({"sequence":1,"id":"asked","author":"bot",
            "authorName":"Scout","text":"Go?","question":{"open":false,
            "items":[{"question":"Go?","multiple":false,
            "options":[{"label":"Agree"},{"label":"Don't"}]}],
            "confirm":{"affects":"the branch"},
            "answers":[[1]],"answeredBy":{"id":"sent"}}});
        let page = alera_gpui_desktop::management_rooms::RoomPage::read(
            &serde_json::json!({"assignments":[],"messages":[asked]}),
        )
        .unwrap();
        let shown =
            |id, text| card_choice_words(UiLocale::TraditionalChinese, &page.messages, id, text);
        assert_eq!(shown(Some("sent"), "Don't").as_deref(), Some("不要"));
        assert_eq!(shown(Some("typed"), "Don't"), None);
        assert_eq!(shown(Some("sent"), "Don't, wait."), None);
        assert_eq!(shown(None, "Agree"), None);
    }

    #[test]
    fn a_question_of_the_host_is_translated_and_others_are_not() {
        let told = |text| close_question(UiLocale::TraditionalChinese, text);
        assert_eq!(
            told("Close Claude \"Fix \"CI\"? now\"? It is still working. Its worktree has 2 changes that are not committed."),
            "要關閉 Claude「Fix \"CI\"? now」嗎？ 它還在工作。 它的 Worktree 有 2 項修改還沒提交。"
        );
        let said = |text| host_words(UiLocale::TraditionalChinese, text);
        assert_eq!(
            said("This turn ended without an answer."),
            "這一輪結束了，但沒有回答。"
        );
        assert_eq!(said("The turn ended."), "The turn ended.");
        assert_eq!(
            said("Create Bot \"A \"B\"\"?\nAgent: codex"),
            "要建立 Bot「A \"B\"」嗎？\nAgent: codex"
        );
        assert_eq!(
            said("Bot \"Helper\" was created."),
            "已建立 Bot「Helper」。"
        );
        assert_eq!(
            said("Bot creation for \"Helper\" was cancelled."),
            "已取消建立 Bot「Helper」。"
        );
        assert_eq!(
            said("My Bot \"Helper\" was created."),
            "My Bot \"Helper\" was created."
        );
        assert!(!asks_to_close("Create Bot \"Helper\"?"));
        assert_eq!(
            said("Studio handed this work back."),
            "Studio 已交還這項工作。"
        );
        assert_eq!(told("Close Codex?"), "要關閉 Codex 嗎？");
        assert_eq!(told("Close the door? Or not."), "Close the door? Or not.");
        assert_eq!(told("Create Bot \"Helper\"?"), "要建立 Bot「Helper」嗎？");
        assert!(!asks_to_close("Which database?"));
        assert_eq!(
            said("Model change for Helper task: model claude-opus, effort high (confirmed)."),
            "已調整「Helper task」：模型 claude-opus, 思考程度 high（已確認）。"
        );
        assert_eq!(
            said("Model change for Pi worker: effort max (sent, unconfirmed)."),
            "已調整「Pi worker」：思考程度 max（已送出，未確認）。"
        );
        assert_eq!(
            said("Model change for ACP bot: model gpt-5 (saved for next start)."),
            "已調整「ACP bot」：模型 gpt-5（已存供下次啟動使用）。"
        );
        assert_eq!(
            said("Model change for Codex task: model gpt-5 (failed: unsupported)."),
            "已調整「Codex task」：模型 gpt-5（失敗：unsupported）。"
        );
        assert_eq!(
            said("The lead switched because its quota ran out.\nCodex → Claude Code"),
            "組長額度已用完，已切換 Agent。\nCodex → Claude Code"
        );
        assert_eq!(
            said("Laptop A was revoked while 1 dispatched task is still running. Stop it or keep it running?"),
            "已撤銷「Laptop A」，但仍有 1 項派出的工作在執行。要停止還是保留？"
        );
        assert_eq!(
            said("Work from other computers was turned off while 3 dispatched tasks are still running. Stop them or keep them running?"),
            "已關閉「允許其他電腦派工」，但仍有 3 項派出的工作在執行。要停止還是保留？"
        );
        assert!(asks_to_close("Laptop A was revoked while 2 dispatched tasks are still running. Stop them or keep them running?"));
    }
}
