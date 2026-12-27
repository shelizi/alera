//! What became news about the workers between two looks at the group chat.
//! Whatever was there at the first look is not news.
use crate::management_bot_work::{Assignment, AssignmentState};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Known {
    waits: bool,
    name: String,
    title: String,
}

#[derive(Clone, Debug, Default)]
pub struct RoomNotices(Option<HashMap<String, Known>>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomNotice {
    pub name: String,
    pub title: String,
    /// `NeedsInput` while it waits.
    pub state: AssignmentState,
}

impl RoomNotices {
    /// Whether somebody is gone, so the messages have to say how it ended.
    pub fn misses(&self, workers: &[Assignment]) -> bool {
        self.0.as_ref().is_some_and(|known| {
            let here = |id: &String| workers.iter().any(|item| item.id == *id);
            known.keys().any(|id| !here(id))
        })
    }

    /// `ended` is what the newest messages say about workers.
    pub fn take(
        &mut self,
        workers: &[Assignment],
        ended: &[(String, AssignmentState)],
    ) -> Vec<RoomNotice> {
        let next = workers.iter().map(|item| {
            let known = Known {
                waits: item.waits(),
                name: item.profile_name.clone(),
                title: item.title.clone(),
            };
            (item.id.clone(), known)
        });
        let next = next.collect::<HashMap<_, _>>();
        let Some(before) = self.0.replace(next.clone()) else {
            return Vec::new();
        };
        let notice = |known: &Known, state| RoomNotice {
            name: known.name.clone(),
            title: known.title.clone(),
            state,
        };
        let waiting = workers.iter().filter_map(|item| {
            let now = next.get(&item.id).filter(|now| now.waits)?;
            let waited = before.get(&item.id).is_some_and(|known| known.waits);
            (!waited).then(|| notice(now, AssignmentState::NeedsInput))
        });
        let ended = ended.iter().filter_map(|(id, state)| {
            let known = before.get(id).filter(|_| !next.contains_key(id))?;
            // What the user stopped or accepted is no news to them.
            let news = matches!(
                state,
                AssignmentState::Reported
                    | AssignmentState::Failed
                    | AssignmentState::Lost
                    | AssignmentState::Uncertain
            );
            news.then(|| notice(known, *state))
        });
        waiting.chain(ended).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use AssignmentState::*;

    fn worker(id: &str, waits: bool) -> Assignment {
        Assignment {
            id: id.into(),
            profile_name: "Codex".into(),
            title: format!("Job {id}"),
            state: if waits { NeedsInput } else { Running },
            ..Default::default()
        }
    }

    fn ended(id: &str, state: AssignmentState) -> (String, AssignmentState) {
        (id.into(), state)
    }

    #[test]
    fn management_room_notices_tell_only_what_changed() {
        let states = |found: Vec<RoomNotice>| {
            let states = found.into_iter().map(|one| (one.title, one.state));
            states.collect::<Vec<_>>()
        };
        let mut notices = RoomNotices::default();
        let first = [worker("a", false), worker("b", true), worker("c", false)];
        assert!(!notices.misses(&first));
        assert!(notices.take(&first, &[ended("z", Lost)]).is_empty());
        // The old event of a worker that goes on says nothing.
        assert!(notices.take(&first, &[ended("a", Reported)]).is_empty());

        let next = [worker("a", true), worker("b", true)];
        assert!(notices.misses(&next));
        assert_eq!(
            states(notices.take(&next, &[ended("c", Running), ended("c", Lost)])),
            [("Job a".to_owned(), NeedsInput), ("Job c".to_owned(), Lost)]
        );
        assert!(notices.take(&next, &[ended("c", Lost)]).is_empty());
        assert_eq!(
            states(notices.take(&[], &[ended("a", Reported), ended("b", Stopped)])),
            [("Job a".to_owned(), Reported)]
        );
    }
}
