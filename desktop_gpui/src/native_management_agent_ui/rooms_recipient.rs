//! Who gets a message: Bots, workers, or an Agent that starts with it.
use super::{chat_completion::*, *};
use alera_gpui_desktop::{
    management_bot_work::Assignment,
    management_rooms::{RoomTarget, StartWorktree},
};
use gpui_kit::component::menu::DropdownMenu as _;

/// Someone who can be written to, with what tells them apart.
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
    fn start_worktree(&self) -> Option<&StartWorktree> {
        let id = self.rooms.start_in.as_deref()?;
        self.rooms.state.as_ref()?.start.free(id)
    }

    fn worktree_label(&self, project: &str, name: &str) -> String {
        match self.room_name(project) {
            Some(project) => format!("{project} / {name}"),
            None => name.to_owned(),
        }
    }

    fn room_worker(&self, id: &str) -> Option<&Assignment> {
        let known = self.rooms.state.iter().flat_map(|state| &state.workers);
        known
            .chain(self.rooms.page.workers.values())
            .find(|worker| worker.id == id)
    }

    /// A worker and an answer bring their project along. Anything else is
    /// about the project shown.
    pub(super) fn project_of_message(&self, shown: &str) -> String {
        let rooms = &self.rooms;
        if let Some(place) = self.start_worktree().filter(|_| rooms.starts) {
            return place.project_id.clone();
        }
        let target = rooms.target.as_ref().filter(|target| !target.bot);
        if let Some(worker) = target.and_then(|target| self.room_worker(&target.id)) {
            return worker.project_id.clone();
        }
        let answered = rooms.reply.as_ref();
        let answered = answered.and_then(|(id, _)| rooms.page.message(id));
        answered.map_or_else(|| shown.to_owned(), |message| message.project_id.clone())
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
        // Everyone, whatever the filter shows.
        let state = self.rooms.state.as_ref();
        let reachable = state.map_or(&page.reachable, |state| &state.reachable);
        let workers = reachable.iter().filter_map(|id| {
            let worker = self.room_worker(id)?;
            Some(RoomOffer {
                target: RoomTarget {
                    bot: false,
                    id: id.clone(),
                    name: worker.profile_name.clone(),
                },
                detail: format!(
                    "{} · {}",
                    worker.title,
                    self.worktree_label(&worker.project_id, &worker.workspace_name)
                ),
                starts: false,
            })
        });
        let start = state.map(|state| &state.start);
        let start = start.filter(|start| !start.worktrees.is_empty());
        let agents = start.into_iter().flat_map(|start| &start.agents);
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
                let project = self.rooms.open.as_deref().unwrap_or_default();
                let state = self.rooms.state.as_ref();
                self.rooms.start_in =
                    state.and_then(|state| state.start.only_choice(project, filter));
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
            Some(place) => self.worktree_label(&place.project_id, &place.name),
            None => self.t("Choose a Worktree"),
        };
        let state = self.rooms.state.as_ref()?;
        let mut worktrees = state.start.worktrees.clone();
        // Those of the project shown come first.
        let shown = self.rooms.open.as_deref();
        worktrees.sort_by_key(|item| Some(item.project_id.as_str()) != shown);
        for item in &mut worktrees {
            item.name = self.worktree_label(&item.project_id, &item.name);
        }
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
