//! Which acceptances only repeat the report card right above them. Another
//! message between the two, as the filter shows them, makes them far apart.
use crate::{
    management_bot_work::AssignmentState,
    management_rooms::{RoomMessage, RoomPage},
};
use std::collections::HashMap;

/// The hidden acceptances, each with the card that says the same.
pub type AcceptedOnCards = HashMap<String, String>;

impl RoomPage {
    /// The report an acceptance is about, when nothing is between the two.
    fn report_above(&self, at: usize) -> Option<&RoomMessage> {
        let message = self.messages.get(at)?;
        let card = self.messages.get(at.checked_sub(1)?)?;
        let same = message.assignment_id.is_some() && card.assignment_id == message.assignment_id;
        let events = message.event == Some(AssignmentState::Accepted)
            && card.event == Some(AssignmentState::Reported);
        (same && events && self.is_last_report(card)).then_some(card)
    }

    pub fn accepted_on_cards(&self) -> AcceptedOnCards {
        let all = self.messages.iter().enumerate();
        let hidden = all.filter_map(|(at, message)| {
            let card = self.report_above(at)?;
            let worker = self.workers.get(message.assignment_id.as_ref()?)?;
            let checked = worker.checked()?.trim();
            // The Host may cut what it tells about the work.
            let says_all = !checked.is_empty()
                && message.text.trim().starts_with(checked)
                && message.citations.is_empty()
                && message.files().is_empty();
            says_all.then(|| (message.id.clone(), card.id.clone()))
        });
        hidden.collect()
    }

    /// The report to go to from an acceptance that is not right below it.
    pub fn report_to_show(&self, message: &RoomMessage) -> Option<String> {
        if message.event != Some(AssignmentState::Accepted) {
            return None;
        }
        let at = self
            .messages
            .iter()
            .position(|other| other.id == message.id)?;
        if self.report_above(at).is_some() {
            return None;
        }
        let worker = self.workers.get(message.assignment_id.as_ref()?)?;
        let accepted = worker.state == AssignmentState::Accepted;
        self.report_of(worker).filter(|_| accepted)
    }
}

#[cfg(test)]
#[path = "management_room_newest_tests.rs"]
mod newest_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn page(order: &[&str], work: Value) -> RoomPage {
        let messages = order.iter().enumerate().map(|(n, id)| {
            let mut message = json!({"sequence":n + 1,"id":id,"projectId":"p","author":"bot",
                "authorName":"Scout","text":"Ran all tests. They pass."});
            if *id != "note" {
                message["assignmentId"] = json!("a");
                message["event"] = json!(id);
            }
            message
        });
        let messages = messages.collect::<Vec<_>>();
        let mut item = json!({"id":"a","title":"Fix","state":"accepted","projectId":"p",
            "workspaceId":"w","botId":"b","acceptedBy":"bot","acceptedEvidence":"Ran all tests.",
            "reportMessageId":"reported"});
        for (key, value) in work.as_object().unwrap() {
            item[key] = value.clone();
        }
        RoomPage::read(&json!({"assignments":[item],"messages":messages})).unwrap()
    }

    #[test]
    fn management_room_acceptance_hides_only_right_below_its_card() {
        let same = page(&["reported", "accepted", "note"], json!({}));
        let hidden = same.accepted_on_cards();
        assert_eq!(hidden.get("accepted").map(String::as_str), Some("reported"));
        assert_eq!(same.report_to_show(same.message("accepted").unwrap()), None);

        let far = page(&["reported", "note", "accepted"], json!({}));
        assert!(far.accepted_on_cards().is_empty());
        let leads = |page: &RoomPage| page.report_to_show(page.message("accepted").unwrap());
        assert_eq!(leads(&far).as_deref(), Some("reported"));
        // The card may not be loaded.
        assert_eq!(
            leads(&page(&["accepted"], json!({}))).as_deref(),
            Some("reported")
        );
    }

    #[test]
    fn management_room_acceptance_stays_when_the_card_does_not_say_it() {
        for work in [
            json!({"acceptedBy":"user"}),
            json!({"acceptedEvidence":""}),
            json!({"acceptedEvidence":"Something else."}),
            json!({"reportMessageId":"later"}),
        ] {
            let page = page(&["reported", "accepted"], work.clone());
            assert!(page.accepted_on_cards().is_empty(), "{work}");
        }
    }
}
