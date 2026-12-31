//! What the group chat does with work that runs on another computer: further
//! messages, answers, accepting it and taking it back. The other computer
//! checks each one again. This one only refuses what it knows cannot go.
use super::peer_access_requests::SOURCE_CHANGED;
use super::remote_files::{prepare_outgoing_manifest, PreparedFiles};
use super::remote_lead_courier::UPDATE_THERE;
use super::remote_room_work::OTHER_KEY;
use super::remote_work::key;
use super::room_attachments::check_worker_text;
use super::room_questions::Answer;
use super::room_requests::stored;
use super::ServerActor;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::peer_access::{PEER_FILES_FEATURE, PEER_LEAD_WORK_FEATURE};
use alera_core::runtime::{
    NewRemoteMessage, NewRoomMessage, PeerActor, PeerOwner, PeerTarget, RemoteLead, RemoteRoomWork,
    RoomAttachment, RoomMessage, RoomTarget, RoomTargetKind,
};
use chrono::Utc;
use serde_json::{json, Value};

const NOT_ABLE: &str =
    "This cannot be done from here for this work. Update Alera on the other computer.";
const ENDED: &str = "This work has ended. Give new work instead.";

/// A message of the group chat for work on another computer.
pub(super) struct RemotePost {
    pub(super) message_id: String,
    pub(super) work: String,
    pub(super) text: String,
    pub(super) reply_to: Option<String>,
    pub(super) files: Vec<RoomAttachment>,
    /// The user was told that someone else is in charge and goes on anyway.
    pub(super) confirmed: bool,
}

/// Work this computer may give an order about, and where it runs.
pub(super) struct Ordered {
    pub(super) work: RemoteRoomWork,
    pub(super) account: String,
    pub(super) target: PeerTarget,
}

/// The Bot that leads work, as the store wants to know it.
pub(super) struct By(pub(super) Option<RemoteLead>);

impl By {
    pub(super) fn actor(&self) -> PeerActor {
        match self.0 {
            Some(_) => PeerActor::Lead,
            None => PeerActor::User,
        }
    }
}

/// Over there only the user may go on with work someone else is in charge of,
/// and only knowingly.
pub(super) fn check_in_charge(
    work: &RemoteRoomWork,
    by: PeerActor,
    confirmed: bool,
) -> HostResult<()> {
    let Some(owner) = work.owner else {
        return Err(HostError::state(NOT_ABLE));
    };
    match by {
        PeerActor::Lead if owner != PeerOwner::RemoteLead => Err(HostError::state(
            "Someone else is in charge of this work now.",
        )),
        PeerActor::User if owner.is_here() && !confirmed => Err(HostError::conflict(
            "taken_over",
            format!(
                "This work was taken over on {}. Confirm to go on anyway.",
                work.host_name
            ),
            Value::Null,
        )),
        _ => Ok(()),
    }
}

impl ServerActor {
    pub(super) async fn remote_work_to_order(
        &self,
        id: &str,
        by: PeerActor,
        confirmed: bool,
    ) -> HostResult<Ordered> {
        let found = self.runtime_store.remote_room_work(id).await;
        let work = found
            .map_err(stored)?
            .ok_or_else(|| HostError::state("Assignment not found"))?;
        check_in_charge(&work, by, confirmed)?;
        if work.out_of_reach {
            return Err(HostError::state(SOURCE_CHANGED));
        }
        let (account, target, _) = self.remote_target(&work.runtime_id).await?;
        if key(&account, &target) != work.target {
            return Err(HostError::state(OTHER_KEY));
        }
        if !target
            .features
            .iter()
            .any(|it| it == PEER_LEAD_WORK_FEATURE)
        {
            return Err(HostError::state(UPDATE_THERE));
        }
        Ok(Ordered {
            work,
            account,
            target,
        })
    }

    /// The user sends a failed message to another computer once more. It asks
    /// what writing it did.
    pub(super) async fn check_retry_in_charge(
        &self,
        message: &str,
        confirmed: bool,
    ) -> HostResult<()> {
        let store = &self.runtime_store;
        let mut work = store.remote_room_work(message).await.map_err(stored)?;
        if work.is_none() && store.is_remote_message(message).await.map_err(stored)? {
            let written = store.room_message(message).await.map_err(stored)?;
            if let Some(target) = written.and_then(|message| message.target) {
                work = store.remote_room_work(&target.id).await.map_err(stored)?;
            }
        }
        // An older computer says nothing of who is in charge.
        match work.filter(|work| work.owner.is_some()) {
            Some(work) => check_in_charge(&work, PeerActor::User, confirmed),
            None => Ok(()),
        }
    }

    pub(super) async fn post_remote_message(
        &mut self,
        by: By,
        post: RemotePost,
        prepared: Option<PreparedFiles>,
    ) -> HostResult<RoomMessage> {
        let Ordered { work, .. } = self
            .remote_work_to_order(&post.work, by.actor(), post.confirmed)
            .await?;
        // What is new after that would not be told to this computer any more.
        if matches!(
            work.state.as_str(),
            "accepted" | "stopped" | "failed" | "lost"
        ) {
            return Err(HostError::state(ENDED));
        }
        check_worker_text(&post.text)?;
        // Said now, not after the message stands in the chat.
        if !post.files.is_empty() {
            let (_, target, _) = self.remote_target(&work.runtime_id).await?;
            if !target.features.iter().any(|it| it == PEER_FILES_FEATURE) {
                return Err(HostError::state(
                    "The other computer cannot receive files yet. Update Alera there.",
                ));
            }
        }
        let (manifest, outgoing) = match prepared {
            Some(prepared) => prepared,
            None if post.files.is_empty() => Default::default(),
            None => {
                let runtime_dir = self.runtime_dir.clone();
                let id = post.message_id.clone();
                prepare_outgoing_manifest(runtime_dir, id, post.files.clone()).await?
            }
        };
        let mut body = json!({"by":by.actor(),"text":post.text});
        if !manifest.is_empty() {
            body["attachments"] = json!(manifest);
        }
        let new = NewRemoteMessage {
            command: work.command.clone(),
            lead: by.0,
            body,
            message: NewRoomMessage {
                // No row of `projects` stands for work on another computer:
                // the page finds these messages by the work they go to.
                id: post.message_id,
                text: post.text,
                reply_to: post.reply_to,
                target: Some(remote_target_of(&work)),
                attachments: post.files,
                ..Default::default()
            },
            files: outgoing,
        };
        let added = self
            .runtime_store
            .add_remote_message(new, None, Utc::now())
            .await;
        let (mut message, _) = added.map_err(stored)?;
        message.project_id = Some(work.project);
        self.notice_room(message.project_id.as_deref());
        self.carry_remote_messages();
        Ok(message)
    }

    /// The choices go to the computer whose Agent asked. It closes the question
    /// when it still is open there.
    pub(super) async fn answer_remote_question(
        &mut self,
        command: &str,
        asked: &str,
        answer: Answer,
    ) -> HostResult<RoomMessage> {
        let store = self.runtime_store.clone();
        // A question is one of the Agent, so taking over does not concern it.
        let Ordered { work, .. } = self
            .remote_work_to_order(command, PeerActor::User, true)
            .await?;
        let body = json!({"by":PeerActor::User,"questionId":asked,
            "choices":answer.choices,"own":answer.own});
        let shown = NewRoomMessage {
            id: answer.message_id,
            reply_to: Some(answer.question_id),
            target: Some(remote_target_of(&work)),
            ..Default::default()
        };
        let new = NewRemoteMessage {
            command: work.command.clone(),
            lead: None,
            body,
            message: shown,
            files: Vec::new(),
        };
        let choices = (answer.choices.as_slice(), answer.own.as_slice());
        let added = store
            .add_remote_message(new, Some(choices), Utc::now())
            .await;
        let (mut message, _) = added.map_err(stored)?;
        message.project_id = Some(work.project);
        self.notice_room(message.project_id.as_deref());
        self.carry_remote_messages();
        Ok(message)
    }

    pub(super) async fn accept_remote_work(
        &mut self,
        id: &str,
        by: PeerActor,
        evidence: String,
        confirmed: bool,
    ) -> HostResult<()> {
        let ordered = self.remote_work_to_order(id, by, confirmed).await?;
        if ordered.work.state != "reported" {
            return Err(HostError::state(
                "Only work that was reported can be accepted.",
            ));
        }
        let body = json!({"by":by,"evidence":evidence});
        self.send_order(ordered, by, "peer.accept", body).await
    }

    pub(super) async fn take_back_remote_work(&mut self, id: &str) -> HostResult<()> {
        // It asks for exactly what the warning about taking over would.
        let ordered = self.remote_work_to_order(id, PeerActor::User, true).await?;
        if !ordered.work.owner.is_some_and(PeerOwner::is_here) {
            return Err(HostError::state("Nobody over there took this work over."));
        }
        let body = json!({"by":PeerActor::User,"action":"takeBack"});
        self.send_order(ordered, PeerActor::User, "peer.control", body)
            .await
    }
}

pub(super) fn remote_target_of(work: &RemoteRoomWork) -> RoomTarget {
    RoomTarget {
        kind: RoomTargetKind::Assignment,
        id: work.command.clone(),
        name: work.profile_name.clone(),
    }
}
