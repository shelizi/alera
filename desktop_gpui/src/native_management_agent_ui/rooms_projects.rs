//! One list of projects with a search field, for the filter of the group chat
//! and for the one of its search.
use super::*;
use gpui_kit::component::{
    button::Button,
    input::{Enter, Escape, MoveDown, MoveUp},
    popover::Popover,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ProjectList {
    /// Which messages are shown.
    Room,
    /// Where one looks for messages.
    Search,
}

#[derive(Default)]
pub(super) struct ProjectMenu {
    pub open: Option<ProjectList>,
    pub input: Option<Entity<QuickOpenInput>>,
    query: String,
    /// The row that Enter takes.
    at: Option<usize>,
    scroll: gpui::ScrollHandle,
}

/// The ID and name of each project whose name has these words. All projects
/// come first, with an empty ID, whatever is looked for.
fn matching(
    all: String,
    projects: impl Iterator<Item = (String, String)>,
    query: &str,
) -> Vec<(String, String)> {
    let query = query.trim().to_lowercase();
    std::iter::once((String::new(), all))
        .chain(projects.filter(|(_, name)| name.to_lowercase().contains(&query)))
        .collect()
}

/// The first project that was found, or what is chosen while nothing is
/// looked for.
fn start_at(rows: &[(String, String)], chosen: &str, query: &str) -> Option<usize> {
    if query.trim().is_empty() {
        return rows.iter().position(|(id, _)| id == chosen).or(Some(0));
    }
    (rows.len() > 1).then_some(1)
}

impl NativeManagementPanel {
    fn project_rows(&self) -> Vec<(String, String)> {
        let rooms = self.rooms.list.iter();
        let mut projects = rooms
            .map(|room| (room.project_id.clone(), room.name.clone()))
            .collect::<Vec<_>>();
        if let Some(state) = &self.rooms.state {
            projects.extend(state.remote_rooms.iter().map(|room| (
                room.project_id.clone(),
                format!("{} / {}", room.host_name, room.name),
            )));
        }
        matching(
            self.t("All Projects"),
            projects.into_iter(),
            &self.rooms.projects.query,
        )
    }

    fn chosen_project(&self, list: ProjectList) -> &str {
        let chosen = match list {
            ProjectList::Room => self.rooms.open.as_deref(),
            ProjectList::Search => self.rooms.search.query.project.as_deref(),
        };
        chosen.unwrap_or_default()
    }

    pub(super) fn open_projects(
        &mut self,
        list: ProjectList,
        open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        if !open {
            if self.rooms.projects.open == Some(list) {
                self.rooms.projects.open = None;
                self.after_projects(list, window, cx);
            }
            return;
        }
        // An empty field each time.
        let label = self.t("Search projects…");
        let input = cx.new(|cx| QuickOpenInput::with_placeholder(label, cx));
        cx.observe(&input, |panel, input, cx| {
            let query = input.read(cx).query().to_owned();
            if panel.rooms.projects.query != query {
                panel.rooms.projects.query = query;
                panel.start_projects(cx);
            }
        })
        .detach();
        let menu = &mut self.rooms.projects;
        menu.open = Some(list);
        menu.query.clear();
        menu.input = Some(input.clone());
        self.start_projects(cx);
        // The menu takes the focus when it opens.
        window.defer(cx, move |window, cx| {
            input.update(cx, |input, cx| input.focus_native_form(window, cx));
        });
    }

    fn start_projects(&mut self, cx: &mut Context<Self>) {
        let Some(list) = self.rooms.projects.open else {
            return;
        };
        let rows = self.project_rows();
        let at = start_at(&rows, self.chosen_project(list), &self.rooms.projects.query);
        self.rooms.projects.at = at;
        self.rooms.projects.scroll.scroll_to_item(at.unwrap_or(0));
        cx.notify();
    }

    fn move_project(&mut self, by: isize, cx: &mut Context<Self>) {
        let last = self.project_rows().len() - 1;
        let menu = &mut self.rooms.projects;
        let at = match menu.at {
            Some(at) => at.saturating_add_signed(by).min(last),
            None => 0,
        };
        menu.at = Some(at);
        menu.scroll.scroll_to_item(at);
        cx.notify();
    }

    pub(super) fn choose_project(
        &mut self,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(list) = self.rooms.projects.open.take() else {
            return;
        };
        match list {
            ProjectList::Room => self.open_room(Some(id), cx),
            ProjectList::Search => {
                self.rooms.search.query.project = Some(id).filter(|id| !id.is_empty());
                self.search_room(false, cx);
            }
        }
        self.after_projects(list, window, cx);
        cx.notify();
    }

    /// Writing goes on where it was.
    fn after_projects(&mut self, list: ProjectList, window: &mut Window, cx: &mut Context<Self>) {
        match list {
            ProjectList::Room => self.rooms.focus = true,
            ProjectList::Search => self.focus_room_search(window, cx),
        }
    }

    /// Whether a key belongs to the list and not to the input method.
    fn projects_take_key(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let input = self.rooms.projects.input.clone();
        input.is_some_and(|input| input.update(cx, |input, cx| input.form_action_ready(window, cx)))
    }

    pub(super) fn project_filter(
        &self,
        list: ProjectList,
        trigger: Button,
        cx: &mut Context<Self>,
    ) -> Popover {
        let open = self.rooms.projects.open == Some(list);
        let id = match list {
            ProjectList::Room => "management-room-projects",
            ProjectList::Search => "management-room-search-projects",
        };
        Popover::new(id)
            .anchor(gpui::Anchor::TopLeft)
            .open(open)
            .trigger(trigger)
            .w(px(280.))
            .p_1()
            .on_open_change(cx.listener(move |panel, open: &bool, window, cx| {
                panel.open_projects(list, *open, window, cx)
            }))
            .children(open.then(|| self.project_menu(list, cx)))
    }

    fn project_menu(&self, list: ProjectList, cx: &mut Context<Self>) -> gpui::Div {
        let menu = &self.rooms.projects;
        let chosen = self.chosen_project(list);
        let found = self.project_rows();
        let nothing = found.len() == 1 && !menu.query.trim().is_empty();
        let unread = |id: &str| {
            let mut rooms = self.rooms.list.iter();
            rooms.find(|room| room.project_id == id).map_or(0, |room| room.unread)
        };
        let rows = found.into_iter().enumerate().map(|(at, (id, name))| {
            let label = match unread(&id) {
                0 => name,
                unread => format!("{name} ({unread})"),
            };
            native_components::menu_item(("management-project", at), label, menu.at == Some(at), false)
                .confirmed(id == chosen)
                .h(px(28.))
                .flex_shrink_0()
                .text_xs()
                .on_click(cx.listener(move |panel, _, window, cx| {
                    panel.choose_project(id.clone(), window, cx);
                }))
        });
        let rows = rows.collect::<Vec<_>>();
        let nothing = nothing.then(|| {
            div()
                .p_1()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(self.t("No projects match your search."))
        });
        div()
            .flex()
            .flex_col()
            .gap_1()
            .min_w_0()
            .capture_action(cx.listener(|panel, _: &MoveUp, window, cx| {
                if panel.projects_take_key(window, cx) {
                    panel.move_project(-1, cx);
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|panel, _: &MoveDown, window, cx| {
                if panel.projects_take_key(window, cx) {
                    panel.move_project(1, cx);
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|panel, _: &Enter, window, cx| {
                if panel.projects_take_key(window, cx) {
                    let at = panel.rooms.projects.at;
                    if let Some((id, _)) = at.and_then(|at| panel.project_rows().into_iter().nth(at)) {
                        panel.choose_project(id, window, cx);
                    }
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(move |panel, _: &Escape, window, cx| {
                if panel.projects_take_key(window, cx) {
                    panel.open_projects(list, false, window, cx);
                    cx.stop_propagation();
                }
            }))
            .children(menu.input.clone())
            .child(
                div()
                    .id("management-project-list")
                    .max_h(px(280.))
                    .overflow_y_scroll()
                    .track_scroll(&menu.scroll)
                    .flex()
                    .flex_col()
                    .children(rows),
            )
            .children(nothing)
            .children(
                (list == ProjectList::Room && self.lacks_other_computers())
                    .then(|| self.pair_computers_button("management-project-pair", cx)),
            )
    }
}

#[cfg(test)]
#[test]
fn management_room_projects_are_found_by_name() {
    let rows = |query: &str| {
        let projects = ["Alera", "Site", "alera-docs"];
        let projects = projects.map(|name| (name.to_owned(), name.to_owned()));
        matching("All".into(), projects.into_iter(), query)
    };
    let names = |query: &str| {
        let rows = rows(query).into_iter();
        rows.map(|(_, name)| name).collect::<Vec<_>>()
    };
    assert_eq!(names(""), ["All", "Alera", "Site", "alera-docs"]);
    assert_eq!(names(" ALERA "), ["All", "Alera", "alera-docs"]);
    assert_eq!(names("nothing"), ["All"]);
    // Enter takes the first one found, never all of them by accident.
    assert_eq!(start_at(&rows("alera"), "", "alera"), Some(1));
    assert_eq!(start_at(&rows("nothing"), "", "nothing"), None);
    assert_eq!(start_at(&rows(""), "Site", ""), Some(2));
}
