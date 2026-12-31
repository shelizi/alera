//! Who gets a message: Bots, workers, or an Agent that starts with it. And
//! which project it is about.
use super::{chat_completion::*, rooms_view::LINK, *};
use alera_gpui_desktop::{
    management_bot_work::Assignment,
    management_room_agents::RoomAgent,
    management_rooms::{RoomTarget, StartWorktree},
};
use gpui_kit::component::menu::DropdownMenu as _;

/// The name of a project that is being written after a `#`, with the sign. A
/// heading has a space there. Chinese and Japanese keyboards also write the
/// wide sign.
pub(super) fn project_trigger(text: &str, caret: usize) -> Option<(&str, &str)> {
    let before = text.get(..caret)?;
    let word = before.rsplit(char::is_whitespace).next()?;
    let name = word.strip_prefix(['#', '＃'])?;
    (!name.contains(['#', '＃', '`'])).then_some((word, name))
}

/// A group-chat project reference may contain spaces after a known Host word.
/// Other chat surfaces keep the single-word `project_trigger` rule.
pub(super) fn room_project_trigger<'a>(
    text: &'a str,
    caret: usize,
    hosts: impl IntoIterator<Item = &'a str>,
) -> Option<(&'a str, &'a str)> {
    if let Some(trigger) = project_trigger(text, caret) {
        return Some(trigger);
    }
    let before = text.get(..caret)?;
    let start = before
        .char_indices()
        .rev()
        .find_map(|(index, ch)| matches!(ch, '#' | '＃').then_some(index))?;
    if start > 0 && !before[..start].chars().next_back()?.is_whitespace() {
        return None;
    }
    let word = &before[start..];
    let name = word.strip_prefix(['#', '＃'])?;
    if name.is_empty() || name.contains(['\n', '\r', '#', '＃', '`']) {
        return None;
    }
    let first = name
        .split(|ch: char| ch.is_whitespace() || ch == '/')
        .next()?;
    if first.is_empty()
        || !hosts.into_iter().any(|host| {
            host.split_whitespace()
                .any(|part| part.eq_ignore_ascii_case(first))
        })
    {
        return None;
    }
    Some((word, name))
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
    /// It is a command, and this is written.
    pub insert: Option<String>,
    /// The Agent is not in the chat yet, and the target is its tab.
    pub join: Option<RoomAgent>,
}

impl RoomOffer {
    pub fn matches(&self, wanted: &str) -> bool {
        self.target.name.to_lowercase().contains(wanted)
            || self.detail.to_lowercase().contains(wanted)
    }
}

impl NativeManagementPanel {
    pub(super) fn clear_recipient(&mut self) {
        self.rooms.target = None;
        self.rooms.also_to.clear();
        self.rooms.reply = None;
        self.rooms.starts = false;
        self.rooms.start_in = None;
        self.rooms.worker.choice = Default::default();
        self.rooms.worker.menu = false;
        self.rooms.join = None;
        self.rooms.remote.selected = None;
        self.rooms.recipient_notice = None;
    }

    /// Everyone the message is for, when somebody was chosen.
    pub(super) fn recipients(&self) -> impl Iterator<Item = &RoomTarget> {
        self.rooms.target.iter().chain(&self.rooms.also_to)
    }

    /// Whether the choice joins the Bots named before instead of taking their
    /// place.
    fn joins_recipients(&self, offer: &RoomOffer) -> bool {
        self.room_can("severalBots")
            && offer.target.bot
            && !offer.starts
            && offer.join.is_none()
            && self.rooms.target.as_ref().is_some_and(|target| target.bot)
    }

    pub(super) fn drop_recipient(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut left = self.recipients().filter(|target| target.id != id).cloned();
        let first = left.next();
        let rest = left.collect();
        self.rooms.target = first;
        self.rooms.also_to = rest;
        self.rooms.recipient_notice = None;
        self.load_room_commands(cx);
        cx.notify();
    }

    /// Several Bots, above the words. Each can be taken out alone.
    pub(super) fn several_recipients(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if self.rooms.also_to.is_empty() {
            return None;
        }
        let chips = self.recipients().map(|target| {
            let id = target.id.clone();
            let remove = self.tf("Remove {name}", &[("name", &target.name)]);
            div()
                .flex()
                .items_center()
                .gap_1()
                .max_w(px(220.))
                .pl_2()
                .rounded_md()
                .border_1()
                .border_color(rgb(BORDER_ACTIVE))
                .bg(rgb(TOOLBAR))
                .text_xs()
                .text_color(rgb(LINK))
                .child(div().min_w_0().truncate().child(format!("@{}", target.name)))
                .child(
                    icon_button(
                        gpui::SharedString::from(format!("management-room-drop-{id}")),
                        UiIcon::Close,
                        remove,
                        false,
                    )
                    .xsmall()
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        panel.drop_recipient(&id, cx);
                    })),
                )
        });
        Some(div().flex().flex_wrap().gap_1().px_1().children(chips.collect::<Vec<_>>()))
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
        if let Some(remote) = &rooms.remote.selected {
            return remote.room_id.clone();
        }
        if let Some(place) = self.start_worktree().filter(|_| rooms.starts) {
            return place.project_id.clone();
        }
        if let Some(agent) = &rooms.join {
            return agent.project_id.clone();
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
        self.rooms.remote.selected.is_some() && self.remote_start_problem().is_some()
            || self.rooms.starts && self.start_worktree().is_none()
    }

    fn room_offers(&self) -> Vec<RoomOffer> {
        let page = &self.rooms.page;
        let bots = self.room_bots().map(|(id, name)| RoomOffer {
            target: RoomTarget {
                bot: true,
                id: id.to_owned(),
                name: name.to_owned(),
            },
            detail: chat_text(self.locale, "Bot"),
            starts: false,
            project: false,
            insert: None,
            join: None,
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
                detail: match worker.worker_bot_id {
                    Some(_) => format!("{} · {}", chat_text(self.locale, "Bot"), worker.title),
                    None => format!(
                        "{} · {}",
                        worker.title,
                        self.worktree_label(&worker.project_id, &worker.workspace_name)
                    ),
                },
                starts: false,
                project: false,
                insert: None,
                join: None,
            })
        });
        let start = state.map(|state| &state.start);
        let start = start.filter(|start| !start.worktrees.is_empty());
        let agents = start.into_iter().flat_map(|start| &start.agents);
        let agents = agents.map(|agent| RoomOffer {
            target: RoomTarget {
                bot: false,
                id: agent.id.clone(),
                name: agent.name.clone(),
            },
            detail: self.t(if agent.saved {
                "Start a New Agent from Your Profile"
            } else {
                "Start a New Agent"
            }),
            starts: true,
            project: false,
            insert: None,
            join: None,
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
        let mut found: Vec<_> = rooms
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
                insert: None,
                join: None,
            })
            .collect();
        found.extend(self.remote_project_offers(wanted));
        found
    }

    /// The Bot whose Agent gets the command being written.
    fn commanded_bot(&self, cx: &gpui::App) -> Option<String> {
        let text = self.room_draft()?.read(cx).query();
        // What a command means depends on the one that gets it.
        let one = self.rooms.also_to.is_empty();
        if self.rooms.starts || !one || !text.starts_with('/') || !self.room_can("commands") {
            return None;
        }
        match &self.rooms.target {
            Some(target) => target.bot.then(|| target.id.clone()),
            None => self.known_lead().map(|lead| lead.id.clone()),
        }
    }

    /// Asks for the commands of a Bot once when they are needed, and again for
    /// another recipient.
    pub(super) fn load_room_commands(&mut self, cx: &mut Context<Self>) {
        let wanted = self.commanded_bot(cx);
        if self.rooms.commands.0 == wanted {
            return;
        }
        self.rooms.commands = (wanted.clone(), Value::Null);
        let Some(bot) = wanted else {
            return;
        };
        let relay = self.relay.clone();
        cx.spawn(async move |owner, cx| {
            let payload = json!({"botId":bot});
            let answer = cx
                .background_spawn(async move { relay.request("roomCommands", payload).ok() })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                if let Some(answer) = answer {
                    panel.take_room_commands(&bot, &answer, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn take_room_commands(&mut self, bot: &str, answer: &Value, cx: &mut Context<Self>) {
        let known = &mut self.rooms.commands;
        if known.0.as_deref() == Some(bot) {
            known.1 = answer["commands"].clone();
            cx.notify();
        }
    }

    fn command_offers(&self, name: &str, cx: &gpui::App) -> Vec<RoomOffer> {
        let (bot, commands) = &self.rooms.commands;
        if bot.is_none() || *bot != self.commanded_bot(cx) {
            return Vec::new();
        }
        let found = matching_commands(commands, name).into_iter();
        let offer = |item: CompletionItem| RoomOffer {
            target: RoomTarget {
                bot: false,
                id: item.insert.clone(),
                name: item.title,
            },
            detail: item.detail,
            starts: false,
            project: false,
            insert: Some(item.insert),
            join: None,
        };
        found.map(offer).collect()
    }

    /// What fits after the `/`, `@` or `#` before the caret.
    pub(super) fn room_completion(
        &self,
        cx: &gpui::App,
    ) -> Option<(String, Vec<RoomOffer>, usize)> {
        let input = self.room_draft()?.read(cx);
        let (text, caret) = (input.query(), input.caret(cx)?);
        let hosts = self
            .rooms
            .state
            .as_ref()
            .map(|state| state.peers.iter().map(|peer| peer.name.as_str()).collect::<Vec<_>>())
            .unwrap_or_default();
        let (query, items) = if let Some((word, name)) =
            room_project_trigger(text, caret, hosts.iter().copied())
        {
            (word.to_owned(), self.project_offers(&name.to_lowercase()))
        } else {
            match trigger(text, caret)? {
                Trigger::Command(name) => (format!("/{name}"), self.command_offers(name, cx)),
                Trigger::File(name) => {
                    let wanted = name.to_lowercase();
                    let mut items = self.room_offers();
                    items.retain(|offer| offer.matches(&wanted));
                    items.extend(self.joining_offers(&wanted));
                    (format!("@{name}"), items)
                }
            }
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
        let index = match step {
            Some(true) => (selected + 1) % count,
            Some(false) => (selected + count - 1) % count,
            None => 0,
        };
        self.rooms.choice = CompletionChoice {
            query,
            index,
            dismissed: step.is_none(),
        };
        self.completion_scroll.scroll_to_item(index);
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
            if self.remote_problem_for(&offer.target.id).is_some() {
                cx.notify();
                return true;
            }
            // The choice is shown beside the text, not inside it.
            let written = offer.insert.as_deref().unwrap_or_default();
            draft.update(cx, |input, cx| {
                input.replace_before_caret(query.len(), written, window, cx)
            });
            if offer.insert.is_some() {
                cx.notify();
                return true;
            }
            if offer.project {
                if let Some(remote) = self.select_remote_project(&offer.target.id) {
                    self.clear_recipient();
                    self.rooms.about = Some(remote.room_id.clone());
                    self.rooms.remote.selected = Some(remote);
                    self.rooms.starts = false;
                } else {
                    self.rooms.forget_remote_choice();
                    self.rooms.remote.selected = None;
                    self.rooms.about = Some(offer.target.id);
                }
            } else if self.joins_recipients(&offer) {
                let chosen = self.recipients().map(|target| target.id.as_str());
                let room = rooms_unsendable::has_room(chosen, &offer.target.id);
                self.rooms.recipient_notice = (!room).then_some(rooms_unsendable::TOO_MANY_BOTS);
                if room && self.recipients().all(|target| target.id != offer.target.id) {
                    self.rooms.also_to.push(offer.target);
                }
            } else {
                self.clear_recipient();
                if !offer.starts && !offer.target.bot {
                    self.rooms.about = None;
                }
                self.rooms.target = Some(offer.target);
                self.rooms.starts = offer.starts;
                self.rooms.join = offer.join;
            }
            self.settle_start_place();
            self.load_room_commands(cx);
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
                panel.rooms.forget_remote_choice();
                panel.rooms.remote.selected = None;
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
