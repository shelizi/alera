//! Takes over the Bots that went on while the Host was replaced.
use super::{ServerActor, ServerCommand};
use crate::bot_worker::{self, WorkerRecord};
use crate::management_agent::keeping::survivor;
use crate::management_bot_instructions::conversation_folder;

impl ServerActor {
    pub(super) async fn take_over_bots(&mut self) {
        let runtime = self.runtime_dir.clone();
        let found = tokio::task::spawn_blocking(move || bot_worker::surviving(&runtime)).await;
        for worker in found.unwrap_or_default() {
            let session = worker.session_id.clone();
            match self.take_over_bot(&worker).await {
                Ok(true) => tracing::info!(session, "a Bot went on while the Host was replaced"),
                Ok(false) => tracing::warn!(session, "a Bot could not go on and was closed"),
                Err(error) => {
                    tracing::warn!(session, "a Bot could not be reached and is ended: {error}");
                    // Left alone it would share its conversation with the next.
                    let runtime = self.runtime_dir.clone();
                    let ended = tokio::task::spawn_blocking(move || {
                        bot_worker::end_worker(&runtime, &session)
                    });
                    let _ = ended.await;
                }
            }
        }
    }

    async fn take_over_bot(&mut self, worker: &WorkerRecord) -> anyhow::Result<bool> {
        let id = &worker.session_id;
        let Some(attached) = bot_worker::attach(&self.runtime_dir, id).await? else {
            return Ok(false);
        };
        let Some(record) = self.runtime_store.management_session(id).await? else {
            bot_worker::close(attached.link).await;
            return Ok(false);
        };
        let Some(survivor) = survivor(&record, &self.runtime_store, attached).await else {
            return Ok(false);
        };
        let inbox = self.inbox.clone();
        let folder = conversation_folder(&self.runtime_dir, id);
        let store = self.runtime_store.clone();
        self.management_agent
            .take_over(&record, store, folder, survivor, move || {
                let _ = inbox.send(ServerCommand::ManagementAgentFinished);
            });
        Ok(true)
    }
}
