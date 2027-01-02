//! Sentences of the Host that get their own words with a next step, the same
//! ones as `management_host_error.dart`. What the Host said stays under Details.

/// Null where the Host's own sentence is shown, which the catalog may know.
pub fn host_error_words(error: &str) -> Option<(&'static str, Vec<(&'static str, &str)>)> {
    if let Some(program) = error
        .strip_prefix("The program ")
        .and_then(|rest| rest.strip_suffix(" was not found on this computer."))
    {
        let words = "{program} was not found on this computer. Install it, then try again.";
        return Some((words, vec![("program", program)]));
    }
    if let Some((program, needed)) = error
        .strip_suffix(" or newer is needed.")
        .and_then(|rest| rest.split_once(" is too old. Version "))
    {
        let (program, found) = program.split_once(' ')?;
        let words = "{program} {found} is too old. Update it to {needed} or newer, then try again.";
        let values = vec![("program", program), ("found", found), ("needed", needed)];
        return Some((words, values));
    }
    for (ending, words) in [
        (
            " did not say its version in time.",
            "{program} did not say its version in time. Try again in a moment.",
        ),
        (
            " does not start.",
            "{program} does not start. Install it again, then try again.",
        ),
    ] {
        if let Some(program) = error.strip_suffix(ending) {
            return Some((words, vec![("program", program)]));
        }
    }
    let words = match error {
        "Management agent stopped unexpectedly" | "Management Agent did not become ready" => {
            "The Agent stopped before it was ready. Try again."
        }
        "ACP setup timed out" => "The Agent did not answer in time. Try again.",
        _ if ["ACP adapter ", "ACP connection ", "ACP protocol "]
            .iter()
            .any(|start| error.starts_with(start)) =>
        {
            "The connection to the Agent failed. Try again."
        }
        _ => return None,
    };
    Some((words, Vec::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_sentences_keep_their_names_and_others_stay() {
        let (words, values) =
            host_error_words("The program claude was not found on this computer.").unwrap();
        assert!(words.starts_with("{program} was not found"));
        assert_eq!(values, [("program", "claude")]);
        let old = "codex 0.170.2 is too old. Version 0.178.0 or newer is needed.";
        let (_, values) = host_error_words(old).unwrap();
        assert_eq!(values[1], ("found", "0.170.2"));
        assert_eq!(host_error_words("Something else."), None);
    }
}
