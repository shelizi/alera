//! Answers the one question a new worker may ask before it begins: whether to
//! trust the worktree it was just started in. Giving work to an Agent there
//! already means that, so nobody has to find the Terminal and press Enter.
//!
//! This is for a launch of a recorded worker by this Host only, and for its own
//! registered folder only. Every other question, and every doubt, stays with
//! the user, who is told about a waiting worker as before. A launch gets at
//! most one Enter.
use super::agent_key_screen::{encode_keys, is_same_folder};
use super::folder_trust_prompt::{asks_in_a_known_way, folder_trust_prompt, FolderTrustPrompt};
use super::server_command::ServerCommand;
use super::terminal_model_menu_plan::agent_display_name;
use super::ServerActor;
use crate::management_actions::WorkspaceTarget;
use crate::terminal_host::session::PtyWriteCompletion;
use alera_core::agent_descriptor::canonical_agent_id;
use alera_core::runtime::{BotAssignment, BotAssignmentState, USER_ASSIGNMENTS};
use chrono::Utc;
use std::path::Path;
use std::time::Duration;

const LOOK_EVERY: Duration = Duration::from_millis(500);
/// A cold start of an Agent program can take most of this minute and a half.
const LOOKS_FOR_QUESTION: u32 = 180;
const LOOKS_AFTER_KEY: u32 = 12;

#[derive(Debug)]
pub(crate) struct FolderTrustWatch {
    assignment: String,
    session: String,
    instance: u64,
    agent: &'static str,
    step: Step,
    looks_left: u32,
    /// Nothing new was drawn while the output still ends here.
    read_to: Option<u64>,
}

#[derive(Debug)]
enum Step {
    Looking,
    /// The question was there at the last look too, with this selection.
    Seen {
        screen: String,
        trust_selected: bool,
    },
    /// The arrow key was sent, and this was seen since then.
    Moved {
        screen: Option<String>,
    },
    /// Enter was sent. Nothing is sent after it.
    Confirmed {
        folder: String,
    },
}

impl ServerActor {
    /// Call once the start of the worker is recorded.
    pub(super) fn watch_worker_folder_trust(
        &mut self,
        assignment: &str,
        session_id: &str,
        agent: &str,
    ) {
        let Some(agent) = canonical_agent_id(agent).filter(|agent| asks_in_a_known_way(agent))
        else {
            return;
        };
        let Some(session) = self.sessions.get_mut(session_id) else {
            return;
        };
        // The receipt of a repeated request names the same process.
        if session.recovered || session.agent_identity.folder_trust_watched {
            return;
        }
        session.agent_identity.folder_trust_watched = true;
        let watch = FolderTrustWatch {
            assignment: assignment.to_owned(),
            session: session_id.to_owned(),
            instance: session.instance_id(),
            agent,
            step: Step::Looking,
            looks_left: LOOKS_FOR_QUESTION,
            read_to: None,
        };
        self.look_at_folder_trust_later(watch);
    }

    fn look_at_folder_trust_later(&self, watch: FolderTrustWatch) {
        let inbox = self.inbox.clone();
        tokio::spawn(async move {
            tokio::time::sleep(LOOK_EVERY).await;
            let _ = inbox.send(ServerCommand::WorkerFolderTrust(watch));
        });
    }

    pub(super) async fn handle_worker_folder_trust(&mut self, mut watch: FolderTrustWatch) {
        if self.disposed {
            return;
        }
        if watch.looks_left == 0 {
            if !matches!(watch.step, Step::Looking) {
                tracing::warn!("the folder trust question of a worker was left to the user");
            }
            return;
        }
        watch.looks_left -= 1;
        if self.look_at_folder_trust(&mut watch).await {
            self.look_at_folder_trust_later(watch);
        }
    }

    /// Whether to look again.
    async fn look_at_folder_trust(&mut self, watch: &mut FolderTrustWatch) -> bool {
        let Some(session) = self
            .sessions
            .get(&watch.session)
            .filter(|live| live.running() && live.instance_id() == watch.instance)
        else {
            return false;
        };
        let end = session.output_stream_range().1;
        let detected = session.agent_identity.detected;
        if matches!(watch.step, Step::Looking) && watch.read_to == Some(end) {
            return true;
        }
        watch.read_to = Some(end);
        let Ok(screen) = self.snapshot_rendered_screen(&watch.session) else {
            return true;
        };
        let prompt = folder_trust_prompt(&screen.raw_lines);
        if let Step::Confirmed { folder } = &watch.step {
            if prompt.is_some() {
                return true;
            }
            self.note_trusted_folder(watch, folder).await;
            return false;
        }
        // Its Agent reports, so it is past this question.
        if self.agent_presence.get(&watch.session).is_some() || screen.reports_blocked() {
            return false;
        }
        let Some(prompt) = prompt else {
            if matches!(watch.step, Step::Moved { .. }) {
                return false;
            }
            watch.step = Step::Looking;
            return true;
        };
        if prompt.agent != watch.agent {
            return false;
        }
        match &mut watch.step {
            Step::Looking => {
                watch.step = Step::Seen {
                    screen: screen.screen_id,
                    trust_selected: prompt.trust_selected,
                };
                return true;
            }
            Step::Seen {
                screen: seen,
                trust_selected,
            } => {
                // Somebody is choosing in the Terminal.
                if *trust_selected != prompt.trust_selected {
                    return false;
                }
                if *seen != screen.screen_id {
                    *seen = screen.screen_id;
                    return true;
                }
            }
            Step::Moved { screen: seen } => {
                if !prompt.trust_selected {
                    return true;
                }
                if seen.as_deref() != Some(screen.screen_id.as_str()) {
                    *seen = Some(screen.screen_id);
                    return true;
                }
            }
            Step::Confirmed { .. } => return false,
        }
        // The shell still shows its launch line before the program runs.
        if detected != Some(watch.agent) {
            self.look_for_resumed_agent();
            return true;
        }
        if self
            .orchestration_delivery_in_flight
            .contains(&watch.session)
            || self
                .orchestration_delivery_backpressured
                .contains(&watch.session)
        {
            return true;
        }
        if !self.asks_about_worker_folder(watch, &prompt).await {
            tracing::info!("a worker asks to trust a folder that is not certainly its own");
            return false;
        }
        // The output of a Terminal reaches this actor between its commands, so
        // the screen read above is still the one that gets the key.
        let key = if prompt.trust_selected {
            "Enter"
        } else {
            prompt.key_to_trust
        };
        if !self.send_folder_trust_key(watch, key, screen.application_cursor) {
            return false;
        }
        watch.looks_left = LOOKS_AFTER_KEY;
        watch.step = if prompt.trust_selected {
            Step::Confirmed {
                folder: prompt.folder,
            }
        } else {
            Step::Moved { screen: None }
        };
        true
    }

    fn send_folder_trust_key(
        &mut self,
        watch: &FolderTrustWatch,
        key: &str,
        application_cursor: bool,
    ) -> bool {
        let Ok(bytes) = encode_keys(&[key.to_owned()], application_cursor) else {
            return false;
        };
        let Some(session) = self.sessions.get_mut(&watch.session) else {
            return false;
        };
        let sent = session.queue_write(
            PtyWriteCompletion::LeadKeyInput {
                session_instance_id: watch.instance,
            },
            &bytes,
        );
        if let Err(error) = &sent {
            tracing::warn!("a folder trust key was not sent: {error}");
        }
        sent.is_ok()
    }

    /// The question names exactly the registered worktree of this work.
    async fn asks_about_worker_folder(
        &self,
        watch: &FolderTrustWatch,
        prompt: &FolderTrustPrompt,
    ) -> bool {
        let store = &self.runtime_store;
        let Ok(Some(work)) = store.bot_assignment(&watch.assignment).await else {
            return false;
        };
        let runs_here = work.session_id.as_deref() == Some(watch.session.as_str())
            && work.session_instance == Some(watch.instance)
            && matches!(
                work.state,
                BotAssignmentState::Running | BotAssignmentState::NeedsInput
            );
        let Ok(Some(workspace)) = store.find_workspace(&work.workspace_id).await else {
            return false;
        };
        let Ok(target) = WorkspaceTarget::capture(&workspace) else {
            return false;
        };
        let registered = target.instance_id == work.workspace_instance_id
            && target.project_id == work.project_id
            && store
                .list_projects()
                .await
                .is_ok_and(|all| all.iter().any(|project| project.id == target.project_id));
        let Some(session) = self.sessions.get(&watch.session) else {
            return false;
        };
        let folder = Path::new(&target.path);
        runs_here
            && registered
            && session.workspace_id == target.workspace_id
            && is_same_folder(Path::new(&session.working_directory), folder)
            && is_same_folder(Path::new(&prompt.folder), folder)
    }

    async fn note_trusted_folder(&self, watch: &FolderTrustWatch, folder: &str) {
        let Ok(Some(work)) = self.runtime_store.bot_assignment(&watch.assignment).await else {
            return;
        };
        let (author, name) = self.author_of_trust_note(&work).await;
        let language = self.current_report_language().await;
        let text = trusted_folder_note(&language, agent_display_name(watch.agent), folder);
        let project = (!work.project_id.is_empty()).then_some(work.project_id.as_str());
        if let Err(error) = self
            .runtime_store
            .post_room_assignment_note(
                &author,
                &name,
                project,
                Some(&work.workspace_id),
                &work.id,
                &text,
                Utc::now(),
            )
            .await
        {
            tracing::warn!("a trusted folder was not noted: {error}");
            return;
        }
        self.notice_room(project);
    }

    /// Work the user started without a Bot is noted by the lead, if any.
    async fn author_of_trust_note(&self, work: &BotAssignment) -> (String, String) {
        let bot = if work.bot_id == USER_ASSIGNMENTS {
            let state = self.runtime_store.room_state().await.ok();
            state.and_then(|state| state.lead_bot_id)
        } else {
            Some(work.bot_id.clone())
        };
        match bot {
            Some(bot) => {
                let name = self.bot_display_name(&bot).await;
                (bot, name)
            }
            None => (work.bot_id.clone(), "Alera".to_owned()),
        }
    }
}

fn trusted_folder_note(language: &str, agent: &str, folder: &str) -> String {
    match language {
        "traditionalChinese" => {
            format!("Alera 已自動為 {agent} 信任這次工作的資料夾：{folder}")
        }
        "simplifiedChinese" => {
            format!("Alera 已自动为 {agent} 信任这次工作的文件夹：{folder}")
        }
        "japanese" => {
            format!("Alera はこの作業のフォルダーを {agent} で自動的に信頼しました：{folder}")
        }
        _ => format!("Alera trusted the folder of this work for {agent}: {folder}"),
    }
}

#[cfg(test)]
#[path = "worker_folder_trust_tests.rs"]
mod tests;
