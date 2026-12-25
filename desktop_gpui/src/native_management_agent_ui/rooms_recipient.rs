//! Who gets a message: Bots, workers, or an Agent that starts with it.
use super::{chat_completion::*, *};
use alera_gpui_desktop::management_rooms::RoomTarget;
use gpui_kit::component::menu::DropdownMenu as _;

/// Someone who can be written to in a room, with what tells them apart.
#[derive(Clone)]
pub(super) struct RoomOffer {
    pub target: RoomTarget,
    pub detail: String,
    /// The target is an Agent profile that has to start first.
    pub starts: bool,
}

impl NativeManagementPanel {
    pub(super) fn clear_recipient(&mut self) {
        self.rooms.target = None;
        self.rooms.reply = None;
        self.rooms.starts = false;
        self.rooms.start_in = None;
    }

    /// Another worker may have taken the chosen worktree in the meantime.
    fn start_worktree(&self) -> Option<&str> {
        let id = self.rooms.start_in.as_deref()?;
        let chosen = self.rooms.page.start.free(id)?;
        Some(&chosen.name)
    }

    pub(super) fn needs_worktree(&self) -> bool {
        self.rooms.starts && self.start_worktree().is_none()
    }

    fn room_offers(&self) -> Vec<RoomOffer> {
        let page = &self.rooms.page;
        let bots = self.room_bots().map(|(id, name)| RoomOffer {
            target: RoomTarget {
                bot: true,
                id: id.to_owned(),
                name: name.to_owned(),
            },
            detail: "Bot".to_owned(),
            starts: false,
        });
        let workers = page.reachable.iter().filter_map(|id| {
            let worker = page.workers.get(id)?;
            Some(RoomOffer {
                target: RoomTarget {
                    bot: false,
                    id: id.clone(),
                    name: worker.profile_name.clone(),
                },
                detail: format!("{} · {}", worker.title, worker.workspace_name),
                starts: false,
            })
        });
        let place = !page.start.worktrees.is_empty();
        let agents = page.start.agents.iter().filter(|_| place);
        let agents = agents.map(|(id, name)| RoomOffer {
            target: RoomTarget {
                bot: false,
                id: id.clone(),
                name: name.clone(),
            },
            detail: self.t("Start a New Agent"),
            starts: true,
        });
        bots.chain(workers).chain(agents).collect()
    }

    /// What fits after the `@` before the caret.
    pub(super) fn room_completion(
        &self,
        cx: &gpui::App,
    ) -> Option<(String, Vec<RoomOffer>, usize)> {
        let input = self.room_draft()?.read(cx);
        let Trigger::File(name) = trigger(input.query(), input.caret(cx)?)? else {
            return None;
        };
        let wanted = name.to_lowercase();
        let items = self
            .room_offers()
            .into_iter()
            .filter(|offer| {
                offer.target.name.to_lowercase().contains(&wanted)
                    || offer.detail.to_lowercase().contains(&wanted)
            })
            .collect::<Vec<_>>();
        let query = format!("@{name}");
        let choice = &self.rooms.choice;
        let same = choice.query == query;
        if items.is_empty() || same && choice.dismissed {
            return None;
        }
        let selected = if same { choice.index } else { 0 };
        let last = items.len() - 1;
        Some((query, items, selected.min(last)))
    }

    /// Whether the key belonged to the list.
    pub(super) fn step_room_completion(
        &mut self,
        step: Option<bool>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((query, items, selected)) = self.room_completion(cx) else {
            return false;
        };
        let count = items.len();
        self.rooms.choice = CompletionChoice {
            query,
            index: match step {
                Some(true) => (selected + 1) % count,
                Some(false) => (selected + count - 1) % count,
                None => 0,
            },
            dismissed: step.is_none(),
        };
        cx.notify();
        true
    }

    pub(super) fn accept_room_completion(
        &mut self,
        index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((query, items, selected)) = self.room_completion(cx) else {
            return false;
        };
        if let (Some(offer), Some(draft)) = (
            items.into_iter().nth(index.unwrap_or(selected)),
            self.room_draft().cloned(),
        ) {
            // The recipient is shown beside the text, not inside it.
            draft.update(cx, |input, cx| {
                input.replace_before_caret(query.len(), "", window, cx)
            });
            self.clear_recipient();
            self.rooms.target = Some(offer.target);
            self.rooms.starts = offer.starts;
            if offer.starts {
                let filter = self.rooms.worktree.as_deref();
                self.rooms.start_in = self.rooms.page.start.only_choice(filter);
            }
        }
        cx.notify();
        true
    }

    /// Where the new Agent starts.
    pub(super) fn start_worktree_choice(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl gpui::IntoElement> {
        if !self.rooms.starts {
            return None;
        }
        let label = match self.start_worktree() {
            Some(name) => name.to_owned(),
            None => self.t("Choose a Worktree"),
        };
        let worktrees = self.rooms.page.start.worktrees.clone();
        let chosen = self.rooms.start_in.clone();
        let owner = cx.entity().downgrade();
        let button = action("management-room-start-in", label, !self.rooms.busy)
            .xsmall()
            .tooltip(self.t("Where the Agent starts"))
            .dropdown_menu(move |menu, _, _| {
                worktrees.iter().fold(menu, |menu, item| {
                    let (owner, id) = (owner.clone(), item.id.clone());
                    menu.item(
                        PopupMenuItem::new(item.name.clone())
                            .checked(chosen.as_ref() == Some(&item.id))
                            .disabled(item.busy)
                            .on_click(move |_, _, cx| {
                                let id = id.clone();
                                let _ = owner.update(cx, |panel, cx| {
                                    panel.rooms.start_in = Some(id);
                                    cx.notify();
                                });
                            }),
                    )
                })
            });
        Some(button)
    }
}
