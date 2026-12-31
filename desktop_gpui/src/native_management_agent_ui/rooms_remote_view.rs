//! Host labels, location details and choices for remote group-chat work.
use super::{rooms_recipient, *};
use alera_gpui_desktop::management_bot_work::Assignment;
use alera_gpui_desktop::management_remote_work::{
    remote_file_problem, remote_model_problem, split_remote_room_id, RemoteFile,
};
use gpui_kit::component::menu::DropdownMenu as _;

/// How the Host begins to say that it does not know what became of an order.
const NOT_CERTAIN: &str = "Alera closed before it was finished";

impl NativeManagementPanel {
    /// Why something was not sent, in the language of the user. What the Host
    /// says about a file holds its name, which is not translated.
    pub(super) fn problem_text(&self, problem: &str) -> String {
        let known = self.t(problem);
        if known != problem {
            return known;
        }
        if let Some((template, name)) = remote_file_problem(problem) {
            return self.tf(template, &[("name", &name)]);
        }
        match remote_model_problem(problem) {
            Some((template, said)) => {
                let said: Vec<_> = said.iter().map(|(name, value)| (*name, &**value)).collect();
                self.tf(template, &said)
            }
            None => known,
        }
    }

    pub(super) fn remote_target_name(&self) -> Option<String> {
        let selected = self.rooms.remote.selected.as_ref()?;
        let host = self.rooms.remote.host(&selected.runtime_id)?;
        let profile = selected
            .profile_id
            .as_ref()
            .and_then(|id| host.profiles.iter().find(|profile| profile.id == *id));
        Some(profile.map_or_else(|| self.t("Choose an Agent"), |profile| profile.name.clone()))
    }

    pub(super) fn remote_room_name(&self, room_id: &str) -> Option<String> {
        let state = self.rooms.state.as_ref()?;
        state
            .remote_rooms
            .iter()
            .find(|room| room.project_id == room_id)
            .map(|room| format!("{} / {}", room.host_name, room.name))
            .or_else(|| {
                let (runtime_id, project_id) = split_remote_room_id(room_id)?;
                let host = self.rooms.remote.host(runtime_id)?;
                Some(format!(
                    "{} / {}",
                    host.name,
                    host.project(project_id)?.name
                ))
            })
    }

    pub(super) fn room_host_name(&self, room_id: &str) -> Option<String> {
        let state = self.rooms.state.as_ref()?;
        state
            .remote_rooms
            .iter()
            .find(|room| room.project_id == room_id)
            .map(|room| room.host_name.clone())
            .or_else(|| {
                let (runtime_id, _) = split_remote_room_id(room_id)?;
                self.rooms
                    .remote
                    .host(runtime_id)
                    .map(|host| host.name.clone())
            })
    }

    /// Dropdowns appear only after a remote project was chosen. Text and the
    /// message ID remain untouched until the user explicitly sends.
    pub(super) fn remote_choices(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let selected = self.rooms.remote.selected.as_ref()?;
        let host = self.rooms.remote.host(&selected.runtime_id);
        let project = host.and_then(|host| host.project(&selected.project_id));
        let worktrees = project.map_or_else(Vec::new, |project| project.worktrees.clone());
        let profiles = host.map_or_else(Vec::new, |host| host.profiles.clone());
        let worktree_label = selected
            .workspace_id
            .as_ref()
            .and_then(|id| worktrees.iter().find(|tree| tree.id == *id))
            .map_or_else(|| self.t("Choose a Worktree"), |tree| tree.name.clone());
        let profile_label = selected
            .profile_id
            .as_ref()
            .and_then(|id| profiles.iter().find(|profile| profile.id == *id))
            .map_or_else(|| self.t("Choose an Agent"), |profile| profile.name.clone());
        let place_owner = cx.entity().downgrade();
        let chosen_place = selected.workspace_id.clone();
        let place = action(
            "management-room-remote-worktree",
            worktree_label,
            !self.rooms.busy && host.is_some_and(|host| host.state == "ready"),
        )
        .xsmall()
        .tooltip(self.t("Where the Agent starts"))
        .dropdown_menu(move |menu, _, _| {
            worktrees.iter().fold(menu, |menu, tree| {
                let (owner, id) = (place_owner.clone(), tree.id.clone());
                menu.item(
                    PopupMenuItem::new(tree.name.clone())
                        .checked(chosen_place.as_ref() == Some(&tree.id))
                        .on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |panel, cx| {
                                if let Some(selected) = &mut panel.rooms.remote.selected {
                                    selected.workspace_id = Some(id.clone());
                                }
                                cx.notify();
                            });
                        }),
                )
            })
        });
        let agent_owner = cx.entity().downgrade();
        let chosen_profile = selected.profile_id.clone();
        let agent = action(
            "management-room-remote-agent",
            profile_label,
            !self.rooms.busy && host.is_some_and(|host| host.state == "ready"),
        )
        .xsmall()
        .tooltip(self.t("Choose an Agent"))
        .dropdown_menu(move |menu, _, _| {
            profiles.iter().fold(menu, |menu, profile| {
                let (owner, id) = (agent_owner.clone(), profile.id.clone());
                let label = match profile.agent_type.is_empty() {
                    true => profile.name.clone(),
                    false => format!("{} · {}", profile.name, profile.agent_type),
                };
                menu.item(
                    PopupMenuItem::new(label)
                        .checked(chosen_profile.as_ref() == Some(&profile.id))
                        .on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |panel, cx| {
                                if let Some(selected) = &mut panel.rooms.remote.selected {
                                    // A model of one Agent means nothing to another.
                                    if selected.profile_id.as_ref() != Some(&id) {
                                        panel.rooms.worker.choice = Default::default();
                                    }
                                    selected.profile_id = Some(id.clone());
                                }
                                cx.notify();
                            });
                        }),
                )
            })
        });
        let problem = self.remote_start_problem();
        Some(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(place)
                .child(agent)
                .children(problem.map(|problem| {
                    div()
                        .max_w(px(180.))
                        .truncate()
                        .text_xs()
                        .text_color(rgb(AGENT_BLOCKED))
                        .child(problem)
                })),
        )
    }

    pub(super) fn open_remote_place(
        &self,
        item: &Assignment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(remote) = item.remote.as_ref() else {
            return;
        };
        let title = self.tf("This Work Is on {name}", &[("name", &remote.host_name)]);
        let explanation = self.tf(
            "Open Alera on {name} to see its Terminal, to answer it or to accept its work.",
            &[("name", &remote.host_name)],
        );
        let place = [
            remote.host_name.as_str(),
            remote.project_name.as_str(),
            item.workspace_name.as_str(),
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" / ");
        window.open_dialog(cx, move |dialog, _, _| {
            let content = div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().text_sm().child(place.clone()))
                .child(div().text_sm().child(explanation.clone()));
            dialog
                .title(title.clone())
                .w(px(420.))
                .centered()
                .close_button(true)
                .overlay_closable(true)
                .child(content)
        });
    }

    pub(super) fn remote_place_label(&self, item: &Assignment) -> Option<String> {
        let remote = item.remote.as_ref()?;
        Some(self.tf("This Work Is on {name}", &[("name", &remote.host_name)]))
    }

    pub(super) fn room_completion_rows(
        &self,
        items: &[rooms_recipient::RoomOffer],
        selected: usize,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let rows = items.iter().enumerate().map(|(index, offer)| {
            let problem = self.remote_problem_for(&offer.target.id);
            let detail = problem
                .as_deref()
                .map(|problem| self.t(problem))
                .unwrap_or_else(|| offer.detail.clone());
            let title = offer.target.name.clone();
            let row = div()
                .id(gpui::SharedString::from(format!(
                    "management-room-remote-offer-{index}"
                )))
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .min_h(px(28.))
                .rounded_md()
                .when(index == selected && problem.is_none(), |row| {
                    row.bg(rgb(ACTIVE))
                })
                .when(problem.is_none(), |row| {
                    row.cursor_pointer().hover(|style| style.bg(rgb(ACTIVE)))
                })
                .child(
                    div()
                        .flex_shrink_0()
                        .max_w(px(300.))
                        .truncate()
                        .text_color(rgb(if problem.is_some() { MUTED } else { TEXT }))
                        .child(title),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(rgb(if problem.is_some() {
                            AGENT_BLOCKED
                        } else {
                            MUTED
                        }))
                        .child(detail),
                );
            if problem.is_some() {
                row
            } else {
                row.on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(move |panel, _, window, cx| {
                        cx.stop_propagation();
                        window.prevent_default();
                        panel.accept_room_completion(Some(index), window, cx);
                    }),
                )
            }
        });
        div()
            .id("management-room-mentions")
            .track_scroll(&self.completion_scroll)
            .max_h(px(220.))
            .overflow_y_scroll()
            .p_1()
            .rounded_xl()
            .border_1()
            .border_color(rgb(BORDER_ACTIVE))
            .bg(rgb(ELEVATED))
            .text_sm()
            .children(rows)
            .into_any_element()
    }

    /// What the work was started with, instead of what is set over there.
    pub(super) fn remote_model_note(&self, item: &Assignment) -> Option<String> {
        let remote = item.remote.as_ref()?;
        let mut lines = Vec::new();
        if let Some(model) = &remote.model {
            lines.push(self.tf("Model: {model}", &[("model", model)]));
        }
        if let Some(effort) = &remote.effort {
            let level = super::rooms_worker_model::effort_name(effort);
            lines.push(self.tf("Thinking Level: {level}", &[("level", &level)]));
        }
        if let Some(note) = &remote.model_note {
            lines.push(self.problem_text(note));
        }
        (!lines.is_empty()).then(|| lines.join(" · "))
    }

    pub(super) fn remote_status_note(&self, item: &Assignment) -> Option<String> {
        let remote = item.remote.as_ref()?;
        let mut lines = Vec::new();
        let maybe_lost = item.state == AssignmentState::Uncertain && !remote.arrived;
        if maybe_lost {
            lines.push(self.t("It is not known whether it arrived."));
        }
        if let Some(problem) = &remote.contact {
            if remote.arrived {
                if let Some(time) = alera_gpui_desktop::management_bot_schedules::local_time(
                    item.updated_at.as_deref(),
                ) {
                    lines.push(self.tf("This is how it stood at {time}.", &[("time", &time)]));
                }
            }
            lines.push(self.t(problem));
        }
        if maybe_lost && (remote.can_check || remote.checking || remote.contact.is_none()) {
            lines.push(self.tf(
                "Alera keeps asking. It can be sent again once {name} says that it never got it.",
                &[("name", &remote.host_name)],
            ));
        }
        if remote.checking && remote.arrived {
            lines.push(self.t("Asking the Other Computer…"));
        }
        let own = remote.files.iter().filter(|file| file.of_work(&item.id));
        lines.extend(self.remote_file_lines(&own.collect::<Vec<_>>(), remote.contact.is_none()));
        if item.state == AssignmentState::Unknown {
            lines.push(self.t("This Alera does not know this state. Update it to see more."));
        }
        if remote.stopping {
            lines.push(self.t("Stopping…"));
        }
        if let Some(problem) = remote.stop_problem.as_ref().filter(|_| !remote.stopping) {
            // Also an accept or take back that failed, and what nobody can say
            // after a restart, which is no failure.
            let reason = self.t(problem);
            lines.push(match problem.starts_with(NOT_CERTAIN) {
                true => reason,
                false => self.tf(
                    "The last request did not go through: {reason}",
                    &[("reason", &reason)],
                ),
            });
        }
        (!lines.is_empty()).then(|| lines.join(" "))
    }

    /// The files of a further message, which show below it.
    pub(super) fn remote_message_note(
        &self,
        item: &Assignment,
        message_id: &str,
    ) -> Option<String> {
        let remote = item.remote.as_ref()?;
        let own = remote
            .files
            .iter()
            .filter(|file| file.message_id == message_id);
        let lines = self.remote_file_lines(&own.collect::<Vec<_>>(), remote.contact.is_none());
        (!lines.is_empty()).then(|| lines.join(" "))
    }

    fn remote_file_lines(&self, files: &[&RemoteFile], reachable: bool) -> Vec<String> {
        let mut lines = Vec::new();
        let total_files = files.len();
        let done_files = files.iter().filter(|file| file.done()).count();
        if let Some(file) = files.iter().find(|file| file.active()) {
            if reachable {
                let index = done_files.saturating_add(1).min(total_files).to_string();
                let total = total_files.to_string();
                let percent = file.progress_percent().to_string();
                lines.push(self.tf(
                    "Sending attachment {index}/{total} ({percent}%)",
                    &[("index", &index), ("total", &total), ("percent", &percent)],
                ));
            }
        }
        for file in files.iter().filter(|file| file.state == "failed") {
            let line = match file.problem.as_deref() {
                Some(problem) => self.problem_text(problem),
                None => self.tf("{name} could not be sent.", &[("name", &file.name)]),
            };
            lines.push(line);
        }
        lines
    }
}
