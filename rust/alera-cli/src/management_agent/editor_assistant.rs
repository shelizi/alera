//! The editor assistant (Ctrl+I) can only propose a change to the file it was
//! asked about. What the editor showed is kept here, in memory, with the last
//! proposal, until the next request.
use super::*;

/// Names the project of an editor assistant for its program, which is then
/// started so that it can only read.
pub(crate) const EDITOR_ROOT_ENV: &str = "ALERA_EDITOR_ROOT";
const MAX_FILE: usize = 1 << 20;
const MAX_EDITS: usize = 64;

/// Metadata of a conversation that is an editor assistant: its project folder,
/// or empty once it is an ordinary conversation again.
pub(crate) fn editor_mark(session: &str) -> String {
    format!("editorAssistant.session.{session}")
}

#[derive(Default)]
pub(crate) struct EditorDraft {
    file: Option<String>,
    proposal: Option<Value>,
}

impl ManagementAgent {
    /// A new request: its file, and nothing proposed yet.
    pub(crate) fn set_editor_file(
        &mut self,
        id: &str,
        file: Option<&str>,
    ) -> Result<(), &'static str> {
        if file.is_some_and(|file| file.len() > MAX_FILE) {
            return Err("This file is too large for the editor assistant.");
        }
        let draft = EditorDraft {
            file: file.map(str::to_owned),
            proposal: None,
        };
        self.editor.insert(id.to_owned(), draft);
        Ok(())
    }

    pub(crate) fn forget_editor(&mut self, id: &str) {
        self.editor.remove(id);
    }

    pub(crate) fn editor_proposal(&self, id: &str) -> Option<&Value> {
        self.editor.get(id)?.proposal.as_ref()
    }

    /// Keeps a proposal that fits the file. The editor writes it only when the
    /// user accepts.
    pub(crate) fn propose_edit(
        &mut self,
        id: &str,
        edits: &[(String, String)],
        text: Option<&str>,
    ) -> Result<(), String> {
        let open = self.editor.get_mut(id).and_then(|draft| {
            let file = draft.file.as_deref()?;
            Some((file, &mut draft.proposal))
        });
        let Some((file, kept)) = open else {
            return Err("No file is open for a change. Ask from the editor again.".into());
        };
        *kept = Some(proposal(file, edits, text)?);
        Ok(())
    }
}

fn proposal(file: &str, edits: &[(String, String)], text: Option<&str>) -> Result<Value, String> {
    match text {
        Some(text) if edits.is_empty() => return Ok(json!({"text": text})),
        None if (1..=MAX_EDITS).contains(&edits.len()) => {}
        _ => return Err("Give either edits or text.".into()),
    }
    let file = file.replace("\r\n", "\n");
    let mut places = Vec::new();
    for (index, (old, _)) in edits.iter().enumerate() {
        let number = index + 1;
        let old = old.replace("\r\n", "\n");
        let Some(first) = old.chars().next() else {
            return Err(format!("Edit {number} has an empty old text."));
        };
        let Some(at) = file.find(&old) else {
            return Err(format!(
                "Edit {number} is not in the file. Copy the current lines exactly."
            ));
        };
        if file[at + first.len_utf8()..].contains(&old) {
            return Err(format!(
                "Edit {number} is in the file more than once. Include more of the lines around it."
            ));
        }
        places.push((at, at + old.len()));
    }
    places.sort_unstable();
    if places.windows(2).any(|two| two[1].0 < two[0].1) {
        return Err("Two edits overlap. Make them one.".into());
    }
    let edits: Vec<Value> = edits
        .iter()
        .map(|(old, new)| json!({"old": old, "new": new}))
        .collect();
    Ok(json!({"edits": edits}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(old: &str) -> [(String, String); 1] {
        [(old.to_owned(), "new".to_owned())]
    }

    #[test]
    fn keeps_only_a_proposal_that_fits_one_place() {
        let file = "a\r\nb\r\nc\r\nb\r\n";
        assert!(proposal(file, &one("a\nb"), None).is_ok());
        assert!(proposal(file, &one("missing"), None).is_err());
        assert!(proposal(file, &one("b\n"), None).is_err());
        assert!(proposal(file, &one(""), None).is_err());
        let overlapping = [one("a\nb"), one("b\nc")].concat();
        assert!(proposal(file, &overlapping, None).is_err());
        assert!(proposal("aaa", &one("aa"), None).is_err());
        assert_eq!(proposal(file, &[], Some("x")), Ok(json!({"text":"x"})));
        assert!(proposal(file, &one("a"), Some("x")).is_err());
        assert!(proposal(file, &[], None).is_err());
    }
}
