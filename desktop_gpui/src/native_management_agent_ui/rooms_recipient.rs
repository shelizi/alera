//! Who gets a message: Bots, workers, or an Agent that starts with it. And
//! which project it is about.
use super::{chat_completion::*, *};
use alera_gpui_desktop::{
    management_bot_work::Assignment,
    management_rooms::{RoomTarget, StartWorktree},
};
use gpui_kit::component::menu::DropdownMenu as _;

/// The name of a project that is being written after a `#`, with the sign. A
/// heading has a space there. Chinese and Japanese keyboards also write the
/// wide sign.
fn project_trigger(text: &str, caret: usize) -> Option<(&str, &str)> {
    let word = text.get(..caret)?.rsplit(char::is_whitespace).next()?;
    let name = word.strip_prefix(['#', '＃'])?;
    (!name.contains(['#', '＃', '`'])).then_some((word, name))
}

/// Someone who can be written to, with what tells them apart, or a project to
/// write about.
#[derive(Clone)]
pub(super) struct RoomOffer {
    pub target: RoomTarget,
    pub detail: String,
    /// The target is an Agent profile that has to start first.
    pub starts: bool,
    /// The target is a project.
    pub project: bool,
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

    /// A new Agent and a worker bring their project along. Then the chosen one
    /// counts, then that of the answered message, and last the one shown.
    pub(super) fn project_of_message(&self, shown: &str) -> String {
        let rooms = &self.rooms;
        if let Some(place) = self.start_worktree().filter(|_| rooms.starts) {
            return place.project_id.clone();
        }
        let target = rooms.target.as_ref().filter(|target| !target.bot);
        if let Some(worker) = target.and_then(|target| self.room_worker(&target.id)) {
            return worker.project_id.clone();
        }
        let answered = rooms.reply.as_ref().map(|(_, _, project)| project);
        let project = rooms.about.as_ref().or(answered);
        project.map_or_else(|| shown.to_owned(), String::clone)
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
            project: false,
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
                project: false,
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
            project: false,
        });
        bots.chain(workers).chain(agents).collect()
    }

    fn project_offers(&self, wanted: &str) -> Vec<RoomOffer> {
        let target = self.rooms.target.as_ref();
        // A worker stays in the project of its work.
        if !self.rooms.starts && target.is_some_and(|target| !target.bot) {
            return Vec::new();
        }
        let rooms = self.rooms.list.iter();
        rooms
            .filter(|room| room.name.to_lowercase().contains(wanted))
            .map(|room| RoomOffer {
                target: RoomTarget {
                    bot: false,
                    id: room.project_id.clone(),
                    name: room.name.clone(),
                },
                detail: String::new(),
                starts: false,
                project: true,
            })
            .collect()
    }

    /// What fits after the `@` or `#` before the caret.
    pub(super) fn room_completion(
        &self,
        cx: &gpui::App,
    ) -> Option<(String, Vec<RoomOffer>, usize)> {
        let input = self.room_draft()?.read(cx);
        let (text, caret) = (input.query(), input.caret(cx)?);
        let (query, items) = if let Some((word, name)) = project_trigger(text, caret) {
            (word.to_owned(), self.project_offers(&name.to_lowercase()))
        } else {
            let Trigger::File(name) = trigger(text, caret)? else {
                return None;
            };
            let wanted = name.to_lowercase();
            let mut items = self.room_offers();
            items.retain(|offer| {
                offer.target.name.to_lowercase().contains(&wanted)
                    || offer.detail.to_lowercase().contains(&wanted)
            });
            (format!("@{name}"), items)
        };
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
            // The choice is shown beside the text, not inside it.
            draft.update(cx, |input, cx| {
                input.replace_before_caret(query.len(), "", window, cx)
            });
            if offer.project {
                self.rooms.about = Some(offer.target.id);
            } else {
                self.clear_recipient();
                if !offer.starts && !offer.target.bot {
                    self.rooms.about = None;
                }
                self.rooms.target = Some(offer.target);
                self.rooms.starts = offer.starts;
            }
            self.settle_start_place();
        }
        cx.notify();
        true
    }

    /// Chooses where a new Agent starts when the project leaves only one place.
    pub(super) fn settle_start_place(&mut self) {
        let about = self.rooms.about.as_deref();
        let chosen = self.start_worktree().map(|place| place.project_id.as_str());
        if self.rooms.starts && (chosen.is_none() || chosen != about) {
            let filter = self.rooms.worktree.as_deref();
            let filter = filter.filter(|_| about.is_none() || about == self.rooms.open.as_deref());
            let project = about.or(self.rooms.open.as_deref()).unwrap_or_default();
            let state = self.rooms.state.as_ref();
            self.rooms.start_in = state.and_then(|state| state.start.only_choice(project, filter));
        }
    }

    /// What the message will be about. The worktree of a new Agent already
    /// names its project.
    pub(super) fn project_choice(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        if self.rooms.starts && self.start_worktree().is_some() {
            return None;
        }
        let shown = self.rooms.open.as_deref().unwrap_or_default();
        let name = self.room_name(&self.project_of_message(shown))?;
        let label = format!("# {name}");
        if self.rooms.about.is_none() {
            let label = div()
                .max_w(px(160.))
                .truncate()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(label);
            return Some(label.into_any_element());
        }
        let button = action("management-room-about", label, !self.rooms.busy)
            .xsmall()
            .tooltip(self.t("Remove Project from Message"))
            .on_click(cx.listener(|panel, _, _, cx| {
                panel.rooms.about = None;
                cx.notify();
            }));
        Some(button.into_any_element())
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
        // Those of the project chosen or shown come first.
        let shown = self.rooms.about.as_ref().or(self.rooms.open.as_ref());
        let shown = shown.map(String::as_str);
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
                                    panel.rooms.about = None;
                                    cx.notify();
                                });
                            }),
                    )
                })
            });
        Some(button)
    }
}

#[cfg(test)]
mod tests {
    use super::project_trigger;

    #[test]
    fn management_room_project_follows_a_sign_without_a_space() {
        let at_end =
            |text: &str| project_trigger(text, text.len()).map(|(_, name)| name.to_owned());
        assert_eq!(at_end("look #si").as_deref(), Some("si"));
        assert_eq!(at_end("看 ＃網").as_deref(), Some("網"));
        assert_eq!(at_end("#").as_deref(), Some(""));
        for other in ["# Plan", "## ", "##", "a#b", "plain", ""] {
            assert_eq!(at_end(other), None, "{other}");
        }
    }
}
