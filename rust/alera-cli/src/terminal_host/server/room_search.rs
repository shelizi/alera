//! Earlier messages of the group chat: finding them, and keeping some of them
//! at the top. Both are for the user, so no tool of a Bot reaches them.
use super::room_page::{start_of, MAX_START};
use super::room_requests::{named, parse, stored, MAX_PAGE};
use super::ServerActor;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::runtime::{RoomAuthor, RoomSearch};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};

const MAX_WORDS_CHARS: usize = 200;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Search {
    text: Option<String>,
    author: Option<Author>,
    project_id: Option<String>,
    from: Option<DateTime<Utc>>,
    until: Option<DateTime<Utc>>,
    before_sequence: Option<i64>,
    limit: Option<i64>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Author {
    kind: Option<RoomAuthor>,
    id: Option<String>,
    agent_type: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Pin {
    message_id: String,
    pinned: bool,
}

impl ServerActor {
    pub(super) async fn search_room(&self, payload: &Value) -> HostResult<Value> {
        let request: Search = parse(payload)?;
        let limit = request.limit.unwrap_or(MAX_PAGE);
        let author = request.author.as_ref();
        let text = request.text.as_deref().map(str::trim);
        let mut search = RoomSearch {
            text: text.filter(|text| !text.is_empty()).map(str::to_owned),
            author: author.and_then(|author| author.kind),
            author_id: author.and_then(|author| author.id.clone()),
            agent_type: author.and_then(|author| author.agent_type.clone()),
            project: request
                .project_id
                .as_deref()
                .and_then(named)
                .map(str::to_owned),
            from: request.from,
            until: request.until,
            before: request.before_sequence,
            limit: limit + 1,
        };
        // An Agent is always the one of a worker.
        if search.agent_type.is_some() && search.author.is_none() {
            search.author = Some(RoomAuthor::Worker);
        }
        let asks = search.text.is_some()
            || search.author.is_some()
            || search.project.is_some()
            || search.from.is_some()
            || search.until.is_some();
        let long = |text: &String| text.chars().count() > MAX_WORDS_CHARS;
        if !asks
            || !(1..=MAX_PAGE).contains(&limit)
            || search.before.is_some_and(|before| before <= 0)
            || search.text.as_ref().is_some_and(long)
            || search.author.is_none() && search.author_id.is_some()
        {
            return Err(HostError::format("Invalid room search."));
        }
        let mut messages = self
            .runtime_store
            .search_room_messages(&search)
            .await
            .map_err(stored)?;
        let more = messages.len() as i64 > limit;
        if more {
            messages.remove(0);
        }
        self.room_page(&messages, more, search.project.as_deref())
            .await
    }

    pub(super) async fn pin_room_message(&self, payload: &Value) -> HostResult<Value> {
        let request: Pin = parse(payload)?;
        self.runtime_store
            .pin_room_message(&request.message_id, request.pinned, Utc::now())
            .await
            .map_err(stored)?;
        self.notice_room(None);
        Ok(json!({"saved":true}))
    }

    pub(super) async fn room_pins(&self) -> HostResult<Vec<Value>> {
        let pins = self.runtime_store.room_pins().await.map_err(stored)?;
        if pins.is_empty() {
            return Ok(Vec::new());
        }
        let mut shown = self.with_quotes(&pins).await?;
        for (value, pin) in shown.iter_mut().zip(&pins) {
            value["text"] = json!(start_of(&pin.text, MAX_START));
        }
        Ok(shown)
    }
}
