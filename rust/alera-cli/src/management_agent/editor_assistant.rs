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

/// The model Devin uses here unless another one is chosen. It is free.
pub(crate) use alera_core::native_ai_assist_contract::DEVIN_EDITOR_MODEL;

/// Which model the Devin of a conversation is started with.
pub(crate) fn editor_model_key(session: &str) -> String {
    format!("editorAssistant.model.{session}")
}

#[derive(Default)]
pub(crate) struct EditorDraft {
    file: Option<String>,
    proposal: Option<Value>,
    /// Why the last answer of Devin gave no change.
    problem: Option<&'static str>,
}

/// Also held by the running program, which reads Devin's answers.
pub(crate) type SharedDraft = Arc<Mutex<EditorDraft>>;

fn held(draft: &SharedDraft) -> std::sync::MutexGuard<'_, EditorDraft> {
    draft
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The only shape in which Devin may answer.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    #[serde(default)]
    message: String,
    #[serde(default)]
    edits: Vec<Edit>,
    text: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    old: String,
    new: String,
}

/// The JSON of [reply], which may stand in one code block.
fn json_of(reply: &str) -> &str {
    let reply = reply.trim();
    reply
        .strip_prefix("```")
        .and_then(|rest| rest.split_once('\n'))
        .and_then(|(_, rest)| rest.strip_suffix("```"))
        .map_or(reply, str::trim)
}

impl EditorDraft {
    fn propose(&mut self, edits: &[(String, String)], text: Option<&str>) -> Result<(), String> {
        let Some(file) = self.file.as_deref() else {
            return Err("No file is open for a change. Ask from the editor again.".into());
        };
        self.proposal = Some(proposal(file, edits, text)?);
        Ok(())
    }

    /// Keeps the change of a whole answer through the same check as
    /// `alera.propose_edit`, and gives the words to show.
    pub(super) fn read_answer(&mut self, reply: &str) -> String {
        self.problem = None;
        let Ok(answer) = serde_json::from_str::<Answer>(json_of(reply)) else {
            self.problem = Some(devin_editor::UNREADABLE);
            return reply.to_owned();
        };
        if answer.edits.is_empty() && answer.text.is_none() {
            return answer.message;
        }
        let edits: Vec<_> = answer.edits.into_iter().map(|e| (e.old, e.new)).collect();
        if self.propose(&edits, answer.text.as_deref()).is_err() {
            self.problem = Some(devin_editor::DOES_NOT_FIT);
        }
        answer.message
    }
}

impl ManagementAgent {
    pub(super) fn editor_draft(&mut self, id: &str) -> SharedDraft {
        self.editor.entry(id.to_owned()).or_default().clone()
    }

    /// A new request: its file, and nothing proposed yet.
    pub(crate) fn set_editor_file(
        &mut self,
        id: &str,
        file: Option<&str>,
    ) -> Result<(), &'static str> {
        if file.is_some_and(|file| file.len() > MAX_FILE) {
            return Err("This file is too large for the editor assistant.");
        }
        *held(&self.editor_draft(id)) = EditorDraft {
            file: file.map(str::to_owned),
            ..Default::default()
        };
        Ok(())
    }

    pub(crate) fn forget_editor(&mut self, id: &str) {
        self.editor.remove(id);
    }

    pub(crate) fn editor_proposal(&self, id: &str) -> Option<Value> {
        held(self.editor.get(id)?).proposal.clone()
    }

    pub(crate) fn editor_problem(&self, id: &str) -> Option<&'static str> {
        held(self.editor.get(id)?).problem
    }

    /// Keeps a proposal that fits the file. The editor writes it only when the
    /// user accepts.
    pub(crate) fn propose_edit(
        &mut self,
        id: &str,
        edits: &[(String, String)],
        text: Option<&str>,
    ) -> Result<(), String> {
        held(&self.editor_draft(id)).propose(edits, text)
    }
}

pub(super) async fn editor_mark_of(
    persistence: Option<&SessionPersistence>,
) -> Result<Option<String>, AcpError> {
    let Some(p) = persistence else {
        return Ok(None);
    };
    let mark = editor_assistant::editor_mark(&p.id);
    let root = p.store.get_metadata(&mark).await;
    let root = root.map_err(|_| AcpError::Storage)?;
    Ok(root.filter(|root| !root.is_empty()))
}

/// The program of an editor assistant starts only when it can be limited.
pub(super) fn limit_to_editor(
    servers: &mut Vec<acp::StdioMcpServer>,
    provider: ManagementProvider,
    connection: ManagementConnection,
    root: String,
) -> Result<(), AcpError> {
    // Devin was started without tools and gets no server: it answers in JSON.
    if provider == ManagementProvider::Devin && connection == ManagementConnection::Acp {
        servers.clear();
        return Ok(());
    }
    // The limit is an argument that only Claude Code itself takes, and its one
    // tool comes from the server of Alera.
    let server = servers
        .first_mut()
        .filter(|_| provider == ManagementProvider::Claude)
        .filter(|_| connection == ManagementConnection::Native)
        .ok_or(AcpError::Unlimited)?;
    let caller = crate::management_mcp_guide::CALLER_ENV;
    server.env.retain(|one| one.name != caller);
    for (name, value) in [
        (caller, Caller::Editor.wire().to_owned()),
        (editor_assistant::EDITOR_ROOT_ENV, root),
    ] {
        server.env.push(acp::McpEnvironment {
            name: name.into(),
            value,
        });
    }
    Ok(())
}

/// The model to start Devin with, when it is the editor assistant.
pub(super) async fn devin_model(
    provider: ManagementProvider,
    connection: ManagementConnection,
    persistence: Option<&SessionPersistence>,
) -> Result<Option<String>, AcpError> {
    if provider != ManagementProvider::Devin || connection != ManagementConnection::Acp {
        return Ok(None);
    }
    let p = persistence.ok_or(AcpError::Storage)?;
    let model = p.store.get_metadata(&editor_model_key(&p.id)).await;
    let model = model.map_err(|_| AcpError::Storage)?;
    let model = model.filter(|model| !model.is_empty());
    Ok(Some(model.unwrap_or_else(|| DEVIN_EDITOR_MODEL.into())))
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

    #[test]
    fn takes_only_the_fixed_json_of_devin() {
        let mut draft = EditorDraft {
            file: Some("a\n".into()),
            ..Default::default()
        };
        for reply in [
            "Sure!",
            "{\"edits\":[{\"old\":\"a\"}]}",
            "{\"run\":\"rm\"}",
            "[]",
        ] {
            assert_eq!(draft.read_answer(reply), reply);
            assert_eq!(draft.problem, Some(devin_editor::UNREADABLE));
            assert!(draft.proposal.is_none());
        }
        let missing = "{\"message\":\"m\",\"edits\":[{\"old\":\"z\",\"new\":\"y\"}]}";
        assert_eq!(draft.read_answer(missing), "m");
        assert_eq!(draft.problem, Some(devin_editor::DOES_NOT_FIT));
        assert!(draft.proposal.is_none());
        let fenced = "```json\n{\"message\":\"ok\",\"edits\":[{\"old\":\"a\",\"new\":\"b\"}]}\n```";
        assert_eq!(draft.read_answer(fenced), "ok");
        assert_eq!(draft.problem, None);
        assert!(draft.proposal.is_some());
    }
}
