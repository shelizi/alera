//! `alera.card_format`: how to write the cards of a chat. The text is read only
//! when an Agent wants a card, so it costs nothing in other conversations. The
//! server beside the Agent answers it without the Host.
use serde_json::{json, Value};

pub(crate) const NAME: &str = "alera.card_format";

const FORMAT: &str = r#"Write a fenced code block with the language alera-card that holds one JSON object. The chat draws it as a card marked as yours. Put "text" first: a plain summary of one to three sentences, shown where the card cannot be drawn. Then "v":1, "type" and optionally "title". All strings are plain text. "state" is optional: ok, warn, error or none. No buttons or forms; ask with alera.ask_user.

{"text":"Two branches checked","v":1,"type":"table","columns":["branch","result"],"rows":[["a","passed"],["b","failed"]]}
{"text":"3 of 5 merged","v":1,"type":"progress","items":[{"label":"Build","value":60,"state":"ok"}]}
{"text":"A is smaller","v":1,"type":"compare","options":["A","B"],"rows":[{"label":"Size","values":["2 MB","5 MB"],"best":0}]}
{"text":"718 tests passed","v":1,"type":"stats","items":[{"label":"Passed","value":"718","note":"+6","state":"ok"}]}
{"text":"Step 2 of 2 runs","v":1,"type":"steps","items":[{"label":"Write","state":"ok"},{"label":"Build","detail":"waiting"}]}

value of progress is a number from 0 to 100; other values are strings. best is the index of an option. Limits: 8 KiB a block, 8 cards a message, table 8 columns and 50 rows, compare 4 options and 20 rows, progress and stats 12 items, steps 30, strings 200 characters (text and detail 500). A card over a limit is not drawn."#;

pub(crate) fn tool() -> Value {
    json!({"name":NAME,
        "description":"How to write an alera-card block, which the chat draws as a table, progress, comparison, numbers or steps. Read it before your first card.",
        "inputSchema":{"type":"object","properties":{},"additionalProperties":false},
        "annotations":{"readOnlyHint":true,"destructiveHint":false}})
}

pub(crate) fn answer(args: &Value) -> Result<Value, &'static str> {
    if !args.as_object().is_some_and(serde_json::Map::is_empty) {
        return Err("Unknown management argument");
    }
    Ok(json!({"content":[{"type":"text","text":FORMAT}],"isError":false}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::chat_card::{read, Block};

    #[test]
    fn every_example_is_a_card_that_is_drawn() {
        let examples: Vec<_> = FORMAT
            .lines()
            .filter(|line| line.starts_with('{'))
            .collect();
        assert_eq!(examples.len(), 5);
        for example in examples {
            assert!(matches!(read(example), Block::Card { .. }), "{example}");
        }
    }

    #[test]
    fn it_takes_no_arguments() {
        assert!(answer(&json!({})).is_ok());
        assert!(answer(&json!({"type":"table"})).is_err());
    }
}
