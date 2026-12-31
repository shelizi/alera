//! Earlier messages by their words, author, project and time, in place of the
//! messages.
use super::{
    rooms_board::RoomPanel,
    rooms_close_question::{host_words, own_answer_search},
    rooms_projects::ProjectList,
    *,
};
use alera_gpui_desktop::{
    management_bot_schedules::local_time,
    management_room_search::{RoomQuery, SearchAuthor, SearchTime},
    management_rooms::{RoomAuthor, RoomMessage, RoomPage, RoomState},
};
use gpui_kit::component::{button::Button, input::Escape, menu::DropdownMenu as _};

const TYPING: Duration = Duration::from_millis(250);

pub(super) fn room_search_fuzzy_from_host(state: Option<&RoomState>) -> bool {
    state.is_some_and(|state| state.fuzzy_search)
}

pub(super) fn apply_room_search_fuzzy_result(
    state: &mut Option<RoomState>,
    query: &mut RoomQuery,
    enabled: bool,
    host_saved: bool,
) {
    if !host_saved {
        return;
    }
    query.fuzzy = enabled;
    if let Some(state) = state {
        state.fuzzy_search = enabled;
    }
}

fn room_search_runs(
    locale: UiLocale,
    text: &str,
    matches: &[(usize, usize)],
) -> (String, Vec<std::ops::Range<usize>>) {
    // Before the text is cut at the matches, which may split the stored words.
    let (text, matches) = own_answer_search(locale, text, matches);
    let visible = text.trim();
    let leading_bytes = text.len() - text.trim_start().len();
    let leading_chars = text[..leading_bytes].chars().count();
    let char_byte = |index: usize| {
        visible
            .char_indices()
            .nth(index)
            .map_or(visible.len(), |(byte, _)| byte)
    };
    let mut ranges = matches
        .iter()
        .filter_map(|(start, end)| {
            let start = start.saturating_sub(leading_chars);
            let end = end.saturating_sub(leading_chars);
            (end > start && start < visible.chars().count())
                .then(|| char_byte(start)..char_byte(end.min(visible.chars().count())))
        })
        .collect::<Vec<_>>();
    ranges.sort_unstable_by_key(|range| (range.start, range.end));

    let mut rendered = String::new();
    let mut highlights = Vec::new();
    let mut cursor = 0;
    for range in ranges {
        let start = range.start.max(cursor);
        let end = range.end;
        if end <= start {
            continue;
        }
        rendered.push_str(&host_words(locale, &visible[cursor..start]));
        let matched = host_words(locale, &visible[start..end]);
        let highlighted_start = rendered.len();
        rendered.push_str(&matched);
        highlights.push(highlighted_start..rendered.len());
        cursor = end;
    }
    rendered.push_str(&host_words(locale, &visible[cursor..]));
    (rendered, highlights)
}

/// What was looked for, kept while the group chat is open.
#[derive(Default)]
pub(super) struct RoomSearch {
    pub query: RoomQuery,
    text: Option<Entity<QuickOpenInput>>,
    from: Option<Entity<QuickOpenInput>>,
    until: Option<Entity<QuickOpenInput>>,
    /// Oldest first, or none while nothing was asked for.
    pub found: Option<Vec<RoomMessage>>,
    pub more: bool,
    /// Where one was among them.
    scroll: gpui::ScrollHandle,
    failed: bool,
    loading: bool,
    fuzzy_initialized: bool,
    /// Not every message was compared. With `more` the next page goes on with
    /// the older ones.
    pub search_limited: bool,
    /// Only the answer to the last question counts.
    asked: u64,
}

impl RoomSearch {
    /// The line above the results, when they are not all there are.
    pub(super) fn note(&self) -> Option<&'static str> {
        match (self.search_limited, self.more) {
            (true, true) => Some("Older messages have not been searched yet."),
            (true, false) => Some(
                "Search results are limited for speed. Refine your query to see older messages.",
            ),
            (false, _) => None,
        }
    }

    /// In place of results.
    pub(super) fn nothing(&self) -> &'static str {
        if self.loading {
            "Loading…"
        } else if self.failed {
            "The search did not work. Try again."
        } else if self.found.is_none() {
            "Write something or choose a filter."
        } else if self.search_limited && self.more {
            "Nothing was found so far."
        } else {
            "Nothing was found."
        }
    }

    /// The button that goes on, when there is one.
    pub(super) fn older(&self) -> Option<&'static str> {
        let found = self.found.as_ref()?;
        if !self.more && (!self.failed || found.is_empty()) {
            None
        } else if self.loading {
            Some("Loading…")
        } else if self.search_limited && self.more {
            Some("Search Older Messages")
        } else {
            Some("Show Older")
        }
    }

    pub(super) fn take(&mut self, page: Option<RoomPage>, older: bool) {
        self.loading = false;
        self.failed = page.is_none();
        match page {
            Some(page) => {
                self.more = page.has_more;
                self.query.search_snapshot = page.search_snapshot;
                self.query.search_offset = page.next_search_offset;
                self.search_limited = page.search_limited;
                let known = self.found.take().filter(|_| older).unwrap_or_default();
                self.found = Some(page.messages.into_iter().chain(known).collect());
            }
            None if !older => {
                self.found = None;
                (self.more, self.search_limited) = (false, false);
            }
            None => {}
        }
    }
}

fn filter_button(id: &'static str, kind: UiIcon, label: String) -> Button {
    Button::new(id).ghost().xsmall().child(
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(icon(kind, 12., MUTED).flex_shrink_0())
            .child(div().max_w(px(140.)).truncate().child(label)),
    )
}

impl NativeManagementPanel {
    #[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
    pub(super) fn room_search_input(&self) -> Option<&Entity<QuickOpenInput>> {
        self.rooms.search.text.as_ref()
    }

    pub(super) fn open_room_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.rooms.search.fuzzy_initialized {
            self.rooms.search.query.fuzzy = room_search_fuzzy_from_host(self.rooms.state.as_ref());
            self.rooms.search.fuzzy_initialized = true;
        }
        if self.rooms.search.text.is_none() {
            let mut field = |label: &str| {
                let label = chat_text(self.locale, label);
                let input = cx.new(|cx| QuickOpenInput::automation_input(label, false, cx));
                cx.observe(&input, |panel, _, cx| panel.search_typed(cx))
                    .detach();
                Some(input)
            };
            let fields = (
                field("Words in a message"),
                field("From (YYYY-MM-DD)"),
                field("Until (YYYY-MM-DD)"),
            );
            let search = &mut self.rooms.search;
            (search.text, search.from, search.until) = fields;
        }
        let before = self.rooms.search.query.clone();
        if self.rooms.search.query.text.is_empty() {
            // What is shown is where one looks first.
            let shown = self
                .rooms
                .open
                .clone()
                .filter(|project| !project.is_empty());
            self.rooms.search.query.project = shown;
        }
        self.show_room_panel(RoomPanel::Search, cx);
        // Whoever comes back from a result goes on with the others.
        let search = &self.rooms.search;
        if search.found.is_none() || search.failed || before != search.query {
            self.search_room(false, cx);
        }
        self.focus_room_search(window, cx);
    }

    pub(super) fn focus_room_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = &self.rooms.search.text {
            let text = text.clone();
            window.defer(cx, move |window, cx| {
                text.update(cx, |input, cx| {
                    input.focus_native_form(window, cx);
                    input.select_all(cx);
                });
            });
        }
    }

    pub(super) fn open_room_search_result(
        &mut self,
        message: &RoomMessage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_message(message, cx);
        self.rooms.focus = true;
        self.focus_room(window, cx);
    }

    /// The fields also tell about a moved caret.
    fn search_typed(&mut self, cx: &mut Context<Self>) {
        let search = &mut self.rooms.search;
        let read = |field: &Option<Entity<QuickOpenInput>>| {
            let field = field
                .as_ref()
                .map(|field| field.read(cx).query().to_owned());
            field.unwrap_or_default()
        };
        let next = RoomQuery {
            text: read(&search.text),
            from: read(&search.from),
            until: read(&search.until),
            ..search.query.clone()
        };
        if next == search.query {
            return;
        }
        search.query = next;
        search.asked += 1;
        let asked = search.asked;
        cx.spawn(async move |owner, cx| {
            cx.background_executor().timer(TYPING).await;
            let _ = owner.update(cx, |panel, cx| {
                if panel.rooms.search.asked == asked {
                    panel.search_room(false, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn search_room(&mut self, more: bool, cx: &mut Context<Self>) {
        let search = &mut self.rooms.search;
        search.asked += 1;
        let asked = search.asked;
        if !more {
            search.query.search_snapshot = None;
            search.query.search_offset = None;
        }
        let first = search.found.as_ref().and_then(|found| found.first());
        let fuzzy = search.query.fuzzy && !search.query.text.trim().is_empty();
        let before = first
            .map(|message| message.sequence)
            .filter(|_| more && !fuzzy);
        cx.notify();
        let Some(request) = search.query.request(chrono::Local::now(), before) else {
            search.found = None;
            (search.failed, search.loading) = (false, false);
            (search.more, search.search_limited) = (false, false);
            return;
        };
        search.loading = true;
        let relay = self.relay.clone();
        cx.spawn(async move |owner, cx| {
            let page = cx
                .background_spawn(async move {
                    let answer = relay.request("searchRoomMessages", request).ok()?;
                    RoomPage::read(&answer)
                })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                if panel.rooms.search.asked == asked {
                    panel.take_found(page, more);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn take_found(&mut self, page: Option<RoomPage>, older: bool) {
        let search = &mut self.rooms.search;
        if !older {
            search.scroll.set_offset(Default::default());
        }
        search.take(page, older);
    }

    fn toggle_room_search_fuzzy(&mut self, cx: &mut Context<Self>) {
        let enabled = !self.rooms.search.query.fuzzy;
        let relay = self.relay.clone();
        let owner = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let saved = cx
                .background_spawn(async move {
                    relay
                        .request(
                            "setRoomSearchFuzzy",
                            serde_json::json!({"enabled": enabled}),
                        )
                        .is_ok()
                })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                apply_room_search_fuzzy_result(
                    &mut panel.rooms.state,
                    &mut panel.rooms.search.query,
                    enabled,
                    saved,
                );
                if saved {
                    panel.rooms.search.found = None;
                    panel.search_room(false, cx);
                } else {
                    panel.rooms.search.failed = true;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn search_filter(
        &self,
        id: &'static str,
        kind: UiIcon,
        choices: Vec<String>,
        chosen: usize,
        choose: impl Fn(&mut Self, usize) + Clone + 'static,
        cx: &mut Context<Self>,
    ) -> impl gpui::IntoElement {
        let owner = cx.entity().downgrade();
        let label = choices.get(chosen).cloned().unwrap_or_default();
        filter_button(id, kind, label).dropdown_menu(move |menu, _, _| {
            choices
                .iter()
                .enumerate()
                .fold(menu, |menu, (index, label)| {
                    let (owner, choose) = (owner.clone(), choose.clone());
                    menu.item(
                        PopupMenuItem::new(label.clone())
                            .checked(index == chosen)
                            .on_click(move |_, _, cx| {
                                let _ = owner.update(cx, |panel, cx| {
                                    choose(panel, index);
                                    panel.search_room(false, cx);
                                });
                            }),
                    )
                })
        })
    }

    /// Everyone who can have written something, with the names they show.
    pub(super) fn search_authors(&self) -> Vec<(String, Option<SearchAuthor>)> {
        let state = self.rooms.state.iter().flat_map(|state| &state.workers);
        let workers = state.chain(self.rooms.page.workers.values());
        let agents = workers.map(|worker| worker.agent_type.clone());
        let agents = agents.filter(|agent| !agent.is_empty());
        let agents = agents.collect::<std::collections::BTreeSet<_>>();
        let all =
            (!agents.is_empty()).then(|| (self.t("All Workers"), Some(SearchAuthor::Worker(None))));
        let bots = self.room_bots();
        let bots = bots.map(|(id, name)| (name.to_owned(), Some(SearchAuthor::Bot(id.to_owned()))));
        let agents = agents.into_iter().map(|agent| {
            let name = crate::native_agent_quota_ui::sidebar_agent_display_name(&agent).to_owned();
            (name, Some(SearchAuthor::Worker(Some(agent))))
        });
        [
            (self.t("Anyone"), None),
            (self.t("You"), Some(SearchAuthor::User)),
        ]
        .into_iter()
        .chain(bots)
        .chain(all)
        .chain(agents)
        .collect()
    }

    pub(super) fn room_search(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let search = &self.rooms.search;
        let query = &search.query;
        let authors = self.search_authors();
        let at = authors
            .iter()
            .position(|(_, author)| *author == query.author);
        let (names, values): (Vec<_>, Vec<_>) = authors.into_iter().unzip();
        let author = self.search_filter(
            "management-room-search-author",
            UiIcon::User,
            names,
            at.unwrap_or(0),
            move |panel, index| panel.rooms.search.query.author = values[index].clone(),
            cx,
        );
        let name = query.project.as_deref().and_then(|id| self.room_name(id));
        let name = name.unwrap_or_else(|| self.t("All Projects"));
        let trigger = filter_button("management-room-search-project", UiIcon::Folder, name);
        let project = self.project_filter(ProjectList::Search, trigger, cx);
        let at = SearchTime::ALL.iter().position(|time| *time == query.time);
        let time = self.search_filter(
            "management-room-search-time",
            UiIcon::CalendarClock,
            SearchTime::ALL
                .iter()
                .map(|time| self.t(time.label()))
                .collect(),
            at.unwrap_or(0),
            |panel, index| panel.rooms.search.query.time = SearchTime::ALL[index],
            cx,
        );
        let fuzzy = self.room_can("fuzzySearch").then(|| {
            Button::new("management-room-search-fuzzy")
                .ghost()
                .xsmall()
                .label(self.t("Fuzzy Search"))
                .selected(query.fuzzy)
                .on_click(cx.listener(|panel, _, _, cx| panel.toggle_room_search_fuzzy(cx)))
        });
        let field = |input: &Option<Entity<QuickOpenInput>>| {
            let input = input.clone();
            input.map(|input| div().flex_1().min_w_0().child(input))
        };
        let dates = (query.time == SearchTime::Dates).then(|| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .children(field(&search.from))
                .children(field(&search.until))
        });
        let note = |text: &str| {
            let text = self.t(text);
            div()
                .p_4()
                .text_xs()
                .text_color(rgb(MUTED))
                .text_center()
                .child(text)
        };
        let found = search.found.as_deref().unwrap_or_default();
        let older = search.older().map(|label| {
            action(
                "management-room-search-more",
                self.t(label),
                !search.loading,
            )
            .xsmall()
            .on_click(cx.listener(|panel, _, _, cx| panel.search_room(true, cx)))
        });
        let body = if found.is_empty() {
            // The words above say already that it loads.
            let older = older.filter(|_| !search.loading);
            div()
                .flex()
                .flex_col()
                .items_center()
                .child(note(search.nothing()))
                .children(older)
        } else {
            // The newest comes first.
            let lines = found.iter().rev().enumerate().map(|(index, message)| {
                let line = self.message_line(("room-found", index), message, 3);
                let message = message.clone();
                line.on_click(cx.listener(move |panel, _, window, cx| {
                    panel.open_room_search_result(&message, window, cx);
                }))
            });
            let lines = lines.collect::<Vec<_>>();
            div()
                .px_3()
                .py_1()
                .flex()
                .flex_col()
                .gap_1()
                .children(lines)
                .children(older)
        };
        div()
            .id("management-room-search-panel")
            .capture_action(cx.listener(|panel, _: &Escape, window, cx| {
                // The list of projects closes first, by itself.
                if panel.rooms.projects.open.is_some() {
                    return;
                }
                panel.show_room_panel(RoomPanel::Messages, cx);
                panel.rooms.focus = true;
                panel.focus_room(window, cx);
                cx.stop_propagation();
            }))
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.panel_header("Search Messages", cx))
            .child(div().flex().px_3().children(field(&search.text)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .child(author)
                    .child(project)
                    .child(time),
            )
            .children(fuzzy)
            .children(dates)
            .children(search.note().map(note))
            .child(
                div()
                    .id("management-room-search-results")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&search.scroll)
                    .child(body),
            )
            .into_any_element()
    }

    /// A message outside the chat: who wrote it, when, and how it begins.
    pub(super) fn message_line(
        &self,
        id: impl Into<gpui::ElementId>,
        message: &RoomMessage,
        lines: usize,
    ) -> gpui::Stateful<gpui::Div> {
        let author = if message.author == RoomAuthor::User {
            self.t("You")
        } else {
            message.author_name.clone()
        };
        let to = message.target.as_ref();
        let to = to.map(|to| self.tf("To: {name}", &[("name", &to.name)]));
        let event = message.event_label().map(|label| self.t(label));
        let project = self
            .room_name(&message.project_id)
            .map(|name| format!("# {name}"));
        let when = local_time(message.created_at.as_deref());
        let about = std::iter::once(author)
            .chain(to)
            .chain(event)
            .chain(project)
            .chain(when);
        let files = message.attachments.iter().map(|file| file.name.as_str());
        let text: gpui::AnyElement = match message.text.trim() {
            "" => div()
                .child(files.collect::<Vec<_>>().join(", "))
                .into_any_element(),
            _ if !message.search_matches.is_empty() => {
                let (text, ranges) =
                    room_search_runs(self.locale, &message.text, &message.search_matches);
                let highlighted =
                    gpui::StyledText::new(text).with_highlights(ranges.into_iter().map(|range| {
                        (
                            range,
                            gpui::HighlightStyle {
                                background_color: Some(
                                    rgb(alera_gpui_desktop::visual_tokens::ACCENT).into(),
                                ),
                                color: Some(rgb(BG).into()),
                                font_weight: Some(gpui::FontWeight::SEMIBOLD),
                                ..Default::default()
                            },
                        )
                    }));
                highlighted.into_any_element()
            }
            text => div()
                .child(super::rooms_close_question::host_words(self.locale, text))
                .into_any_element(),
        };
        div()
            .id(id)
            .flex_1()
            .min_w_0()
            .pl_2()
            .py_1()
            .border_l_2()
            .border_color(rgb(BORDER_ACTIVE))
            .rounded_md()
            .cursor_pointer()
            .hover(|style| style.bg(rgb(ELEVATED)))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .truncate()
                    .child(about.collect::<Vec<_>>().join(" · ")),
            )
            .child(div().min_w_0().text_sm().line_clamp(lines).child(text))
    }
}

#[cfg(test)]
#[test]
fn management_room_search_highlights_unicode_after_trimming() {
    let (text, highlights) =
        room_search_runs(UiLocale::English, "  🦀 中文 login  ", &[(4, 6), (7, 12)]);
    assert_eq!(text, "🦀 中文 login");
    assert_eq!(
        highlights
            .iter()
            .map(|range| &text[range.clone()])
            .collect::<Vec<_>>(),
        ["中文", "login"]
    );
}
