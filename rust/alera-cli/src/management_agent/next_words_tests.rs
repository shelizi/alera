use super::super::{Phase, State};
use super::*;
use alera_core::management_acp::ManagementProvider;

/// What is told of an answer that arrives in these pieces, and the guess.
fn heard(pieces: &[&str], cut: bool) -> (String, Option<String>) {
    let mut reply = ReplyEnd::default();
    let mut told = String::new();
    for piece in pieces {
        told.push_str(&reply.hear(piece));
        // Nobody may see the mark for a moment.
        assert!(!told.contains("ALERA_N"), "{told}");
    }
    told.push_str(&reply.end(cut));
    (told, reply.guess)
}

fn whole(text: &str) -> (String, Option<String>) {
    let mut reply = ReplyEnd::default();
    let told = reply.hear(text) + &reply.end(false);
    // The size of the pieces never matters.
    let mut letters = ReplyEnd::default();
    let mut slowly = String::new();
    for c in text.chars() {
        slowly += &letters.hear(c.encode_utf8(&mut [0; 4]));
    }
    slowly += &letters.end(false);
    assert_eq!((&slowly, &letters.guess), (&told, &reply.guess));
    (told, reply.guess)
}

#[test]
fn the_line_is_taken_out_however_it_is_cut() {
    let text = "好了，測試都過。\n\nALERA_NEXT: 先推送吧\n";
    let letters: Vec<_> = text.char_indices().map(|(at, _)| at).collect();
    for &first in &letters {
        for &second in letters.iter().filter(|at| **at >= first) {
            let (told, guess) = heard(
                &[&text[..first], &text[first..second], &text[second..]],
                false,
            );
            assert_eq!(told, "好了，測試都過。");
            assert_eq!(guess.as_deref(), Some("先推送吧"));
        }
    }
}

#[test]
fn small_variations_of_the_line_count() {
    for line in [
        "ALERA_NEXT: Run it",
        "ALERA_NEXT:Run it",
        "ALERA_NEXT：Run it",
        "  ALERA_NEXT: \"Run it\"",
        "**ALERA_NEXT:** Run it",
        "`ALERA_NEXT: Run it`",
        "**ALERA_NEXT**: 「Run it」\r",
    ] {
        let (told, guess) = whole(&format!("Done.\n{line}\n\n"));
        assert_eq!(
            (&*told, guess.as_deref()),
            ("Done.", Some("Run it")),
            "{line}"
        );
    }
    assert_eq!(whole("Done.\nALERA_NEXT:"), ("Done.".into(), None));
    assert_eq!(whole("ALERA_OK\nALERA_NEXT: Hi").0, "ALERA_OK");
}

#[test]
fn whatever_is_not_the_last_line_stays_text() {
    let long = format!("Done.\nALERA_NEXT: {}", "長".repeat(MAX_GUESS + 1));
    for text in [
        // Written wrong.
        "Done.\nALERA_NEXT",
        "Done.\nALERA_NEXT run it",
        "Done.\nALERA-NEXT: run it",
        "Done.\nalera_next: run it",
        "Done. ALERA_NEXT: run it",
        "Done.\n- ALERA_NEXT: run it",
        // In the middle.
        "ALERA_NEXT: run it\nDone.",
        "One.\nALERA_NEXT: run it\n\nTwo.\n",
        // In a code block.
        "So:\n```\nALERA_NEXT: run it\n```\n",
        "So:\n```text\nALERA_NEXT: run it",
        "- So:\n  ~~~\n  ```\nALERA_NEXT: run it\n  ~~~",
        "So:\n\n    ALERA_NEXT: run it",
        &long,
        // Nothing to do with it.
        "A\n\nB\n**bold**\n* item\n```rust\nlet a = 1;\n```\nALERA",
        "\n\n",
        "",
    ] {
        assert_eq!(whole(text), (text.to_owned(), None), "{text}");
    }
    let two = "Done.\nALERA_NEXT: a\nALERA_NEXT: b";
    let (told, guess) = whole(two);
    assert_eq!(
        (&*told, guess.as_deref()),
        ("Done.\nALERA_NEXT: a", Some("b"))
    );
    let after = "```\ncode\n```\nALERA_NEXT: b";
    assert_eq!(whole(after), ("```\ncode\n```".into(), Some("b".into())));
}

#[test]
fn an_answer_that_was_cut_off_shows_no_half_mark() {
    assert_eq!(heard(&["Do", "ne.\nALERA_NE"], true).0, "Done.");
    assert_eq!(heard(&["Done.\nALER"], true).0, "Done.\nALER");
    assert_eq!(heard(&["Done.\nA"], true).0, "Done.\nA");
}

fn bot() -> State {
    let mut s = State::new(ManagementProvider::Codex);
    s.reported.reply.on = true;
    s.phase = Phase::Running;
    s.turn = Some("turn".into());
    s
}

fn say(s: &mut State, text: &str) {
    let update =
        json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}});
    if let Some(event) = s.digest(update, false) {
        s.push(event);
    }
}

/// What everything that reads the conversation gets.
fn told(s: &State) -> Vec<String> {
    let events = s.events.iter().map(|event| &event.value["update"]);
    events
        .map(|update| match update["sessionUpdate"].as_str() {
            Some("agent_message_chunk") => update["content"]["text"].as_str().unwrap().into(),
            other => format!("<{}>", other.unwrap_or("event")),
        })
        .collect()
}

#[test]
fn the_guess_of_a_step_is_used_only_when_nothing_was_said_after_it() {
    let tool =
        || json!({"sessionUpdate":"tool_call","toolCallId":"a","title":"Run","status":"pending"});
    let mut s = bot();
    s.prompted();
    say(&mut s, "One.\nALERA_NEXT: a");
    let event = s.digest(tool(), false).unwrap();
    s.push(event);
    assert_eq!(s.reported.reply.guess.as_deref(), Some("a"));
    say(&mut s, "Two.\nA");
    assert!(s.reported.reply.guess.is_none());
    // Held back text comes before the tool, in its place.
    let event = s.digest(tool(), false).unwrap();
    s.push(event);
    assert_eq!(
        told(&s),
        ["One.", "<tool_call>", "Two.", "\nA", "<tool_call>"]
    );
}

#[test]
fn only_a_bot_is_read_that_way() {
    let mut s = bot();
    s.reported.reply.on = false;
    say(&mut s, "Done.\nALERA_NEXT: a");
    assert_eq!(told(&s), ["Done.\nALERA_NEXT: a"]);
}

#[test]
fn a_turn_nobody_asked_for_ends_with_its_usage() {
    let mut s = bot();
    s.turn = None;
    s.phase = Phase::Ready;
    say(&mut s, "The build ended.\nALERA_NEXT: Show it");
    s.digest(
        json!({"sessionUpdate":"usage_update","used":5,"size":10}),
        false,
    );
    assert_eq!(told(&s), ["The build ended."]);
    assert_eq!(s.status()["suggestion"], "Show it");
}

#[test]
fn the_program_of_an_earlier_host_still_suggests_when_the_bot_does_not() {
    let own = json!({"sessionUpdate":"prompt_suggestion","suggestion":"From the program"});
    let mut s = bot();
    s.phase = Phase::Ready;
    s.digest(own.clone(), false);
    assert_eq!(s.status()["suggestion"], "From the program");
    s.prompted();
    s.suggest(Some("From the answer".into()));
    s.digest(own, false);
    assert_eq!(s.status()["suggestion"], "From the answer");
}
