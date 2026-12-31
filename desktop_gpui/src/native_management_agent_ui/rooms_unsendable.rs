//! What is not sent through a Host that cannot do all of it. Nothing of a
//! message is left out, and it goes to nobody who was not chosen.
use super::*;
use alera_gpui_desktop::management_rooms::{RoomDraft, RoomMessage};

/// How many Bots one message can have, as the Host counts them.
const MAX_BOTS: usize = 10;

pub(super) const TOO_MANY_BOTS: &str = "A message can go to at most 10 Bots.";

/// Whether one more Bot can be named beside the `chosen` ones.
pub(super) fn has_room<'a>(chosen: impl Iterator<Item = &'a str>, id: &str) -> bool {
    let chosen: Vec<&str> = chosen.collect();
    chosen.contains(&id) || chosen.len() < MAX_BOTS
}

/// Why what is written now cannot leave through a Host that can do what `can`
/// says.
fn unsendable(
    can: &dyn Fn(&str) -> bool,
    files: bool,
    several: bool,
    joins: bool,
) -> Option<&'static str> {
    if files && !can("attachments") {
        Some("This Host does not take files now. Remove them to send only the text.")
    } else if several && !can("severalBots") {
        Some("This Host sends to one Bot at a time. Keep only one.")
    } else if joins && !can("followAgents") {
        Some("This Host cannot add Agents now. Choose someone else.")
    } else {
        None
    }
}

/// The same for a message that was written before, which cannot be changed.
fn left_out(
    can: &dyn Fn(&str) -> bool,
    files: bool,
    several: bool,
    joins: bool,
) -> Option<&'static str> {
    if files && !can("attachments") {
        Some("This Host does not take files now. Write the message again without them.")
    } else if several && !can("severalBots") {
        Some("This Host sends to one Bot at a time. Write to each Bot on its own.")
    } else if joins && !can("followAgents") {
        Some("This Host cannot add Agents now. Write to someone else.")
    } else {
        None
    }
}

impl NativeManagementPanel {
    pub(super) fn unsendable_now(&self) -> Option<&'static str> {
        // Nothing is known before the Host has answered.
        self.rooms.state.as_ref()?;
        unsendable(
            &|feature| self.room_can(feature),
            !self.rooms.files.ready.is_empty(),
            !self.rooms.also_to.is_empty(),
            self.rooms.join.is_some(),
        )
    }

    pub(super) fn left_out_of_draft(&self, draft: &RoomDraft) -> Option<&'static str> {
        self.rooms.state.as_ref()?;
        left_out(
            &|feature| self.room_can(feature),
            !draft.attachments.is_empty(),
            !draft.also_to.is_empty(),
            draft.join.is_some(),
        )
    }

    pub(super) fn left_out_of_stored(&self, message: &RoomMessage) -> Option<&'static str> {
        self.rooms.state.as_ref()?;
        left_out(
            &|feature| self.room_can(feature),
            !message.attachments.is_empty(),
            message.targets.len() > 1,
            false,
        )
    }

    /// Why not to send, or why the last choice was not taken.
    pub(super) fn recipient_note(&self) -> Option<gpui::Div> {
        let note = self.unsendable_now().or(self.rooms.recipient_notice)?;
        Some(
            div()
                .px_2()
                .text_xs()
                .text_color(rgb(AGENT_BLOCKED))
                .child(self.t(note)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_gpui_desktop::native_i18n::{management_tr, UiLocale};

    #[test]
    fn nothing_is_left_out_without_saying_so() {
        let old = |_: &str| false;
        let new = |_: &str| true;
        for check in [unsendable, left_out] {
            assert_eq!(check(&old, false, false, false), None);
            assert_eq!(check(&new, true, true, true), None);
            for (files, several, joins) in [
                (true, false, false),
                (false, true, false),
                (false, false, true),
            ] {
                let reason = check(&old, files, several, joins).expect("a reason");
                for locale in [
                    UiLocale::TraditionalChinese,
                    UiLocale::SimplifiedChinese,
                    UiLocale::Japanese,
                ] {
                    assert_ne!(management_tr(locale, reason), reason);
                }
            }
        }
        assert_ne!(
            management_tr(UiLocale::Japanese, TOO_MANY_BOTS),
            TOO_MANY_BOTS
        );
    }

    #[test]
    fn an_eleventh_bot_does_not_take_the_place_of_ten() {
        let ten: Vec<String> = (0..MAX_BOTS).map(|index| index.to_string()).collect();
        let chosen = || ten.iter().map(String::as_str);
        assert!(!has_room(chosen(), "another"));
        assert!(has_room(chosen(), "3"));
        assert!(has_room(chosen().take(MAX_BOTS - 1), "another"));
    }
}
