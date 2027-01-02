//! What another computer may do with work that already runs here: tell its
//! Agent something, answer its question, accept it and take it back. This Host
//! looks at who is in charge for every request, and again before anything is
//! typed, because the other computer may not know yet that it changed.
use super::peer_files::{
    delete_peer_message_dir, is_canonical_uuid, PEER_FILES_PENDING_TTL_HOURS,
    PEER_FILES_SOURCE_QUOTA_BYTES,
};
use super::peer_pending_dispatch::{build_incoming_entries, files_told};
use super::peer_task::{authorize, check_manifests, task, AttachmentManifest};
use super::room_questions::Answer;
use super::room_requests::{can_be_told, check_text, stored, MAX_WORKER_TEXT_BYTES};
use super::ServerActor;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::peer_access::{scope::Catalog, PeerIdentity};
use alera_core::runtime::{
    BotAssignment, BotAssignmentAccepter, BotAssignmentState, NewPeerMessage, NewRoomMessage,
    PeerActor, PeerControl, PeerMessage, PeerOwner, RoomDelivery, RoomMessage, RoomTarget,
    RoomTargetKind, MAX_WAITING_PEER_MESSAGES,
};
use anyhow::Result;
use chrono::{Duration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};

const MAX_EVIDENCE_BYTES: usize = 2000;
const REMIND_AFTER_MINUTES: i64 = 30;
const FILES_ON_THEIR_WAY: &str = "Its files are still on their way from the other computer.";
const ENDED: &str = "The work ended before this was read.";
const CANCELLED: &str = "The other computer gave this up before all of it arrived.";
const TAKEN_OVER: &str = "Someone else took this work over before it was read.";
const NOT_ALLOWED: &str = "The other computer may not give this work out any more.";
const NOT_FROM_THERE: &str = "This work did not come from another computer that can hand it over.";
const NO_LEAD: &str = "There is no lead who could take care of this. Set up a lead first.";

pub(super) fn is_lead_request(kind: &str) -> bool {
    matches!(
        kind,
        "peer.message" | "peer.answer" | "peer.accept" | "peer.control"
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Message {
    #[serde(rename = "commandId")]
    _command_id: String,
    message_id: String,
    by: PeerActor,
    text: String,
    #[serde(default)]
    attachments: Vec<AttachmentManifest>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reply {
    #[serde(rename = "commandId")]
    _command_id: String,
    message_id: String,
    by: PeerActor,
    question_id: String,
    choices: Vec<Vec<usize>>,
    #[serde(default)]
    own: Vec<Option<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Accept {
    #[serde(rename = "commandId")]
    _command_id: String,
    version: i64,
    by: PeerActor,
    evidence: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Control {
    #[serde(rename = "commandId")]
    _command_id: String,
    /// Only for what depends on how the work stands.
    #[serde(default)]
    version: Option<i64>,
    #[serde(default)]
    message_id: Option<String>,
    by: PeerActor,
    action: Action,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Action {
    TakeBack,
    CancelMessage,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct OfWork {
    assignment_id: String,
}

fn read<T: serde::de::DeserializeOwned>(payload: Value) -> Result<T, &'static str> {
    serde_json::from_value(payload).map_err(|_| "invalid_request")
}

/// The lead of the other computer loses its say as soon as someone else is in
/// charge. Its user keeps it.
pub(super) fn may_order(control: &PeerControl, by: PeerActor) -> bool {
    by == PeerActor::User || control.owner == PeerOwner::RemoteLead
}

/// Without the attempt, which only says that it comes again on purpose.
fn body_and_attempt(mut payload: Value) -> Result<(Value, String, i64), &'static str> {
    let attempt = payload
        .as_object_mut()
        .and_then(|fields| fields.remove("attempt"))
        .map_or(Some(0), |attempt| attempt.as_i64())
        .filter(|attempt| *attempt >= 0)
        .ok_or("invalid_request")?;
    let body = payload.to_string();
    Ok((payload, body, attempt))
}

/// A message to work that is still being prepared waits until its Agent is
/// there, like one written here. It starts nothing that was stopped.
fn takes_messages(item: &BotAssignment) -> bool {
    use BotAssignmentState as State;
    item.state == State::Preparing || can_be_told(item) && item.state != State::Stopped
}

struct Work<'a> {
    owner: &'a str,
    item: BotAssignment,
    control: PeerControl,
}

impl ServerActor {
    pub(super) async fn peer_lead_request(
        &mut self,
        peer: &PeerIdentity,
        owner: &str,
        catalog: &Catalog,
        kind: &str,
        payload: Value,
    ) -> Result<Value, &'static str> {
        let store = self.runtime_store.clone();
        let unavailable = |_| "unavailable";
        let command = payload["commandId"].as_str().unwrap_or_default().to_owned();
        if !is_canonical_uuid(&command) {
            return Err("invalid_request");
        }
        let known = store
            .peer_command(owner, &command)
            .await
            .map_err(unavailable)?;
        let Some((id, body)) = known else {
            let waits = store.peer_pending_dispatch(owner, &command).await;
            if waits.map_err(unavailable)?.is_some() {
                return Err("not_started");
            }
            let (account, runtime, key) = (&peer.account_id, &peer.runtime_id, &peer.public_key);
            let rekeyed = store.peer_command_rekeyed(account, runtime, key, &command);
            return Err(match rekeyed.await.map_err(unavailable)? {
                true => "source_changed",
                false => "not_found",
            });
        };
        let saved: Value = serde_json::from_str(&body).map_err(|_| "unavailable")?;
        authorize(catalog, &task(saved)?)?;
        let control = store.peer_control(&id).await.map_err(unavailable)?;
        let work = Work {
            owner,
            item: store
                .bot_assignment(&id)
                .await
                .map_err(unavailable)?
                .ok_or("not_found")?,
            // An older Alera gave it out, and nobody said who is in charge.
            control: control.ok_or("not_supported")?,
        };
        match kind {
            "peer.message" => self.peer_message(work, payload).await,
            "peer.answer" => self.peer_answer(work, payload).await,
            "peer.accept" => self.peer_accept(work, read(payload)?).await,
            "peer.control" => {
                let request: Control = read(payload)?;
                match request.action {
                    Action::TakeBack => self.peer_take_back(work, request).await,
                    Action::CancelMessage => self.peer_cancel_message(work, request).await,
                }
            }
            _ => Err("unknown_request"),
        }
    }

    async fn peer_message(
        &mut self,
        work: Work<'_>,
        payload: Value,
    ) -> Result<Value, &'static str> {
        let store = self.runtime_store.clone();
        let unavailable = |_| "unavailable";
        let command = payload["commandId"].clone();
        let (payload, body, attempt) = body_and_attempt(payload)?;
        let request: Message = read(payload)?;
        let text = check_text(&request.message_id, &request.text).map_err(|_| "invalid_request")?;
        if text.len() > MAX_WORKER_TEXT_BYTES {
            return Err("task_too_large");
        }
        check_manifests(&request.attachments)?;
        let known = store
            .peer_message(work.owner, &request.message_id)
            .await
            .map_err(unavailable)?;
        if let Some(known) = &known {
            if known.body != body || known.assignment != work.item.id {
                return Err("command_conflict");
            }
        }
        let repeated = known.as_ref().is_some_and(|known| known.attempt >= attempt);
        if !repeated {
            if !may_order(&work.control, request.by) {
                return Err("not_in_charge");
            }
            if !takes_messages(&work.item) {
                return Err("work_ended");
            }
            let waiting = store.waiting_peer_messages(&work.item.id).await;
            if waiting.map_err(unavailable)? >= MAX_WAITING_PEER_MESSAGES {
                return Err("too_many_messages");
            }
        }
        let room = match &known {
            Some(known) => known.room.clone(),
            None => {
                // The files of a message are found by its ID, like those of
                // the task itself.
                let taken = command == json!(request.message_id)
                    || store
                        .peer_command(work.owner, &request.message_id)
                        .await
                        .map_err(unavailable)?
                        .is_some()
                    || store
                        .peer_pending_dispatch(work.owner, &request.message_id)
                        .await
                        .map_err(unavailable)?
                        .is_some();
                if taken {
                    return Err("command_conflict");
                }
                uuid::Uuid::new_v4().to_string()
            }
        };
        let files = match &known {
            Some(_) => Vec::new(),
            None => {
                self.check_peer_space(work.owner, &request.attachments)
                    .await?;
                build_incoming_entries(
                    &self.runtime_dir,
                    &work.item.id,
                    &room,
                    &text,
                    &request.attachments,
                )?
            }
        };
        let new = NewPeerMessage {
            message: PeerMessage {
                source: work.owner.to_owned(),
                message: request.message_id.clone(),
                room: room.clone(),
                assignment: work.item.id.clone(),
                by: request.by,
                body,
                attempt,
            },
            text: &text,
            files: &files,
            answers: false,
        };
        let named = |id: &str| Some(id.to_owned()).filter(|id| !id.is_empty());
        let shown = NewRoomMessage {
            id: room,
            project_id: named(&work.item.project_id),
            workspace_id: named(&work.item.workspace_id),
            text: text.clone(),
            target: Some(RoomTarget {
                kind: RoomTargetKind::Assignment,
                id: work.item.id.clone(),
                name: work.item.profile_name.clone(),
            }),
            ..Default::default()
        };
        let (_, waits) = store
            .add_peer_message(&new, shown, Utc::now())
            .await
            .map_err(unavailable)?;
        if waits {
            self.notice_room(named(&work.item.project_id).as_deref());
            self.look_at_rooms();
        }
        let files = store
            .peer_incoming_files(work.owner, &request.message_id)
            .await
            .map_err(unavailable)?;
        Ok(json!({"arrived":true,"files":files_told(&files)}))
    }

    pub(super) async fn check_peer_space(
        &self,
        owner: &str,
        manifests: &[AttachmentManifest],
    ) -> Result<(), &'static str> {
        if manifests.is_empty() {
            return Ok(());
        }
        let wanted = manifests
            .iter()
            .try_fold(0u64, |sum, file| sum.checked_add(file.size))
            .ok_or("storage_full")?;
        let reserved = self.runtime_store.peer_source_reserved_bytes(owner).await;
        reserved
            .map_err(|_| "unavailable")?
            .checked_add(wanted)
            .filter(|sum| *sum <= PEER_FILES_SOURCE_QUOTA_BYTES)
            .map(|_| ())
            .ok_or("storage_full")
    }

    /// Only a question of this work with fixed choices, and never one the user
    /// of this computer has to approve.
    async fn peer_answer(&mut self, work: Work<'_>, payload: Value) -> Result<Value, &'static str> {
        let store = self.runtime_store.clone();
        let unavailable = |_| "unavailable";
        let (payload, body, attempt) = body_and_attempt(payload)?;
        let request: Reply = read(payload)?;
        if !is_canonical_uuid(&request.message_id) {
            return Err("invalid_request");
        }
        let known = store
            .peer_message(work.owner, &request.message_id)
            .await
            .map_err(unavailable)?;
        if let Some(known) = &known {
            if known.body != body || known.assignment != work.item.id {
                return Err("command_conflict");
            }
            // A Host that ended in between left only the note about it.
            let there = store.peer_message_in_room(&known.room).await;
            if there.map_err(unavailable)?.is_some() {
                if attempt > known.attempt {
                    if !may_order(&work.control, request.by) {
                        return Err("not_in_charge");
                    }
                    self.store_answer(&work, &request, body, attempt, &known.room)
                        .await?;
                    self.look_at_rooms();
                }
                return Ok(json!({"arrived":true,"files":[]}));
            }
        }
        if !may_order(&work.control, request.by) {
            return Err("not_in_charge");
        }
        let question = &request.question_id;
        let asked = store.room_questions(question).await.map_err(unavailable)?;
        let place = store.room_message(question).await.map_err(unavailable)?;
        let of_work = place.is_some_and(|m| m.assignment_id.as_ref() == Some(&work.item.id));
        let asked = asked
            .filter(|asked| of_work && asked.confirm.is_none())
            .ok_or("question_closed")?;
        if !asked.open {
            return Err("question_closed");
        }
        let written = store
            .room_answer_text(question, &request.choices, &request.own)
            .await
            .map_err(|_| "invalid_request")?;
        check_text(&request.message_id, &written).map_err(|_| "invalid_request")?;
        let room = known.map_or_else(|| uuid::Uuid::new_v4().to_string(), |known| known.room);
        self.store_answer(&work, &request, body, attempt, &room)
            .await?;
        let answer = Answer {
            message_id: room.clone(),
            question_id: request.question_id,
            choices: request.choices,
            own: request.own,
        };
        if let Err(error) = self.answer_room_question(answer).await {
            tracing::warn!("an answer of another computer was refused: {error}");
            let there = store.peer_message_in_room(&room).await;
            if there.map_err(unavailable)?.is_none() {
                store
                    .forget_peer_message(&room)
                    .await
                    .map_err(unavailable)?;
                return Err("question_closed");
            }
        }
        Ok(json!({"arrived":true,"files":[]}))
    }

    async fn store_answer(
        &self,
        work: &Work<'_>,
        request: &Reply,
        body: String,
        attempt: i64,
        room: &str,
    ) -> Result<(), &'static str> {
        let new = NewPeerMessage {
            message: PeerMessage {
                source: work.owner.to_owned(),
                message: request.message_id.clone(),
                room: room.to_owned(),
                assignment: work.item.id.clone(),
                by: request.by,
                body,
                attempt,
            },
            text: "",
            files: &[],
            answers: true,
        };
        let shown = NewRoomMessage::default();
        let stored = self.runtime_store.add_peer_message(&new, shown, Utc::now());
        stored.await.map(|_| ()).map_err(|_| "unavailable")
    }

    /// The other computer decided about what it saw. When that is no longer
    /// all there is, it gets the rest and decides again.
    async fn is_newest(&self, work: &str, version: i64) -> Result<(bool, Value), &'static str> {
        if version < 0 {
            return Err("invalid_request");
        }
        let page = self.runtime_store.peer_events(work, version).await;
        let page = page.map_err(|_| "unavailable")?;
        Ok((page["version"].as_i64() == Some(version), page))
    }

    async fn peer_accept(
        &mut self,
        work: Work<'_>,
        request: Accept,
    ) -> Result<Value, &'static str> {
        let id = &work.item.id;
        let (newest, page) = self.is_newest(id, request.version).await?;
        if !newest {
            return Ok(page);
        }
        if !may_order(&work.control, request.by) {
            return Err("not_in_charge");
        }
        let plain = |c: char| !c.is_control() || matches!(c, '\n' | '\t');
        if request.evidence.len() > MAX_EVIDENCE_BYTES || !request.evidence.chars().all(plain) {
            return Err("invalid_request");
        }
        let store = self.runtime_store.clone();
        store
            .note_peer_accepter(id, Some(request.by.owner()))
            .await
            .map_err(|_| "unavailable")?;
        let accepted = self
            .accept(id, BotAssignmentAccepter::User, request.evidence)
            .await;
        if let Err(error) = accepted {
            tracing::warn!("work of another computer was not accepted: {error}");
            store
                .note_peer_accepter(id, None)
                .await
                .map_err(|_| "unavailable")?;
            return Err("accept_refused");
        }
        self.end_peer_messages(id).await;
        self.notice_room(None);
        Ok(self.is_newest(id, request.version).await?.1)
    }

    async fn peer_take_back(
        &mut self,
        work: Work<'_>,
        request: Control,
    ) -> Result<Value, &'static str> {
        let version = request.version.ok_or("invalid_request")?;
        let id = &work.item.id;
        let (newest, page) = self.is_newest(id, version).await?;
        if !newest {
            return Ok(page);
        }
        // Its lead may not step in again on its own.
        if request.by != PeerActor::User {
            return Err("not_in_charge");
        }
        self.runtime_store
            .set_peer_owner(id, work.control.home, None, Utc::now())
            .await
            .map_err(|_| "work_ended")?;
        self.notice_bot_work(&work.item.bot_id);
        self.notice_room(None);
        Ok(self.is_newest(id, version).await?.1)
    }

    /// The other computer gave up a message whose files did not all arrive, so
    /// it must not hold up the later ones. Only one that still waits, and a
    /// lead only its own.
    async fn peer_cancel_message(
        &mut self,
        work: Work<'_>,
        request: Control,
    ) -> Result<Value, &'static str> {
        let store = self.runtime_store.clone();
        let unavailable = |_| "unavailable";
        let message = request.message_id.ok_or("invalid_request")?;
        let kept = json!({"cancelled":false});
        let known = store
            .peer_message(work.owner, &message)
            .await
            .map_err(unavailable)?;
        let Some(known) = known.filter(|known| known.assignment == work.item.id) else {
            return Ok(kept);
        };
        if request.by != PeerActor::User && known.by != request.by {
            return Err("not_in_charge");
        }
        let there = store.peer_message_in_room(&known.room).await;
        let waits = there
            .map_err(unavailable)?
            .is_some_and(|m| m.delivery == Some(RoomDelivery::Queued));
        if !waits {
            return Ok(kept);
        }
        store
            .fail_peer_message(&known.room, "cancelled", CANCELLED)
            .await
            .map_err(unavailable)?;
        self.discard_peer_message_files(known.assignment, known.room);
        self.notice_room(None);
        self.look_at_rooms();
        Ok(json!({"cancelled":true}))
    }

    /// The files go at once, and the other computer learns that its messages
    /// did not arrive.
    pub(super) async fn end_peer_messages(&self, assignment: &str) {
        let store = &self.runtime_store;
        let ended = store
            .fail_waiting_peer_messages(assignment, "work_ended", ENDED)
            .await;
        if let Err(error) = ended {
            tracing::warn!("messages of another computer were not ended: {error}");
        }
    }

    pub(super) fn discard_peer_message_files(&self, assignment: String, room: String) {
        let runtime_dir = self.runtime_dir.clone();
        tokio::task::spawn_blocking(move || {
            delete_peer_message_dir(&runtime_dir, &assignment, &room);
        });
    }

    /// Asked right before a message is typed. True when it may be. Otherwise
    /// it says why not, and the message ended or waits.
    pub(super) async fn peer_message_may_go(&self, message: &RoomMessage) -> Result<bool> {
        let store = &self.runtime_store;
        let Some(theirs) = store.peer_message_here(&message.id).await? else {
            return Ok(true);
        };
        let control = store.peer_control(&theirs.assignment).await?;
        let item = store.bot_assignment(&theirs.assignment).await?;
        // A message that comes late starts nothing that was stopped.
        let open = item.is_some_and(|item| takes_messages(&item));
        let refused = if !open {
            Some(("work_ended", ENDED))
        } else if !control.is_some_and(|control| may_order(&control, theirs.by)) {
            Some(("taken_over", TAKEN_OVER))
        } else if self.check_peer_task(&theirs.assignment).await.is_err() {
            Some(("not_allowed", NOT_ALLOWED))
        } else {
            None
        };
        if let Some((reason, problem)) = refused {
            store
                .fail_peer_message(&message.id, reason, problem)
                .await?;
            self.discard_peer_message_files(theirs.assignment, message.id.clone());
            self.notice_room(message.project_id.as_deref());
            return Ok(false);
        }
        if !store.peer_message_is_complete(&message.id).await? {
            self.explain_room_message(message, FILES_ON_THEIR_WAY)
                .await?;
            return Ok(false);
        }
        Ok(true)
    }

    /// The user of this computer gave the Agent something new to do.
    pub(super) async fn note_peer_takeover(&self, assignment: &str) {
        let store = &self.runtime_store;
        let taken = async {
            let control = store.peer_control(assignment).await?;
            if control.is_none_or(|control| control.owner.is_here()) {
                return Ok(false);
            }
            store
                .set_peer_owner(assignment, PeerOwner::HostUser, None, Utc::now())
                .await
        };
        match taken.await {
            Ok(true) => self.notice_room(None),
            Ok(false) => {}
            Err(error) => tracing::warn!("work of another computer was not taken over: {error}"),
        }
    }

    async fn peer_work_here(&self, id: &str) -> HostResult<(BotAssignment, PeerControl)> {
        let store = &self.runtime_store;
        let control = store.peer_control(id).await.map_err(stored)?;
        let item = store.bot_assignment(id).await.map_err(stored)?;
        item.zip(control)
            .ok_or_else(|| HostError::state(NOT_FROM_THERE))
    }

    pub(super) async fn take_over_peer_work(&mut self, request: OfWork) -> HostResult<Value> {
        let (item, _) = self.peer_work_here(&request.assignment_id).await?;
        self.runtime_store
            .set_peer_owner(&item.id, PeerOwner::HostUser, None, Utc::now())
            .await
            .map_err(stored)?;
        self.notice_bot_work(&item.bot_id);
        self.notice_room(None);
        Ok(json!({"owner":PeerOwner::HostUser}))
    }

    pub(super) async fn hand_back_peer_work(&mut self, request: OfWork) -> HostResult<Value> {
        let (item, control) = self.peer_work_here(&request.assignment_id).await?;
        self.runtime_store
            .set_peer_owner(&item.id, control.home, None, Utc::now())
            .await
            .map_err(stored)?;
        self.notice_bot_work(&item.bot_id);
        self.notice_room(None);
        Ok(json!({"owner":control.home}))
    }

    /// Only when the user of this computer wants it. The lead here never joins
    /// on its own.
    pub(super) async fn ask_lead_for_peer_work(&mut self, request: OfWork) -> HostResult<Value> {
        let (item, _) = self.peer_work_here(&request.assignment_id).await?;
        let store = self.runtime_store.clone();
        let lead = store.room_state().await.map_err(stored)?.lead_bot_id;
        let bots = self.bots().await?;
        let bot = lead
            .and_then(|lead| bots.bot(&lead).filter(|bot| !bot.archived).cloned())
            .ok_or_else(|| HostError::state(NO_LEAD))?;
        let state = store.bot_dispatch_state(&bot.id).await.map_err(stored)?;
        if state.paused_reason.is_some() {
            let reason = super::bot_wake_queue::paused(state.paused_reason.as_deref());
            return Err(HostError::state(reason));
        }
        let chat = self.room_chat(&bot.id, &bot.name).await.map_err(stored)?;
        store
            .set_peer_owner(
                &item.id,
                PeerOwner::HostLead,
                Some((&bot.id, &chat)),
                Utc::now(),
            )
            .await
            .map_err(stored)?;
        self.notice_bot_work(&bot.id);
        self.notice_room(None);
        Ok(json!({"owner":PeerOwner::HostLead}))
    }

    /// Tells both computers once when taken over work was forgotten, and ends
    /// messages whose files never came.
    pub(super) async fn look_at_peer_work(&self) {
        let now = Utc::now();
        let store = &self.runtime_store;
        let forgotten = now - Duration::minutes(REMIND_AFTER_MINUTES);
        let late = now - Duration::hours(PEER_FILES_PENDING_TTL_HOURS);
        let looked = async {
            let told = store.remind_of_peer_work(forgotten, now).await?;
            let expired = store.expire_peer_messages(late).await?;
            anyhow::Ok(told + expired > 0)
        };
        match looked.await {
            Ok(true) => {
                self.notice_room(None);
                self.look_at_rooms();
            }
            Ok(false) => {}
            Err(error) => tracing::warn!("work of other computers was not looked at: {error}"),
        }
    }
}

#[cfg(all(test, feature = "isolated-host-conformance"))]
#[path = "peer_lead_work_tests.rs"]
mod tests;
