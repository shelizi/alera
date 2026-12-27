//! Bots above Projects in the Workbench sidebar.
use super::menu::{bot_menu_items, chat_menu_items, fill_bot_menu, BotMenuItem};
use super::*;

#[derive(Default, PartialEq, Eq)]
pub(in crate::native_management_agent_ui) struct ProjectsBotsSnapshot {
    ready: bool,
    locked: bool,
    error: Option<&'static str>,
    sort: BotSort,
    show_archived: bool,
    has_bots: bool,
    waiting: usize,
    rows: Vec<ProjectsBotRow>,
}

#[derive(PartialEq, Eq)]
struct ProjectsBotRow {
    bot: BotProfile,
    leads: bool,
    selected: bool,
    presence: BotPresence,
    work: Option<std::sync::Arc<BotWork>>,
    /// Chat ID, title and whether it is the one on screen. Listed for the
    /// selected Bot once it has more than its Home.
    chats: Vec<(String, String, bool)>,
}

/// How many workers a Bot has, or that it may not start any.
fn worker_count(work: &BotWork, locale: UiLocale) -> Option<impl IntoElement> {
    let (active, paused) = (work.active(), work.paused.is_some());
    let label = if paused {
        "Workers Paused"
    } else {
        "Active Workers"
    };
    let (glyph, color) = if paused {
        (UiIcon::Stop, AGENT_WAITING)
    } else {
        (UiIcon::Tool, MUTED)
    };
    (paused || active > 0).then(|| {
        div()
            .id(gpui::SharedString::from(format!(
                "projects-bot-workers-{}",
                work.bot_id
            )))
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(2.))
            .text_xs()
            .text_color(rgb(color))
            .child(icon(glyph, 12., color))
            .when(active > 0, |count| count.child(active.to_string()))
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(bot_text(locale, label))
                    .build(window, cx)
            })
    })
}

impl NativeManagementPanel {
    pub(in crate::native_management_agent_ui) fn prime_projects_bots(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        self.refresh_bots(cx);
    }

    pub(in crate::native_management_agent_ui) fn projects_bots_snapshot(
        &self,
        cx: &gpui::App,
    ) -> ProjectsBotsSnapshot {
        let owned = self.current_bots_owner();
        let ready = owned && self.bots.ready;
        let locked = !ready || self.busy || self.pending_send.is_some() || self.bots.busy;
        let query = self
            .bots
            .search
            .as_ref()
            .map(|search| search.read(cx).query().to_owned())
            .unwrap_or_default();
        let on_screen = (self.open && self.mode == Mode::Chat)
            .then_some(self.selected.as_ref())
            .flatten()
            .or(self.center_chat.as_ref());
        let profiles: &[BotProfile] = if owned { &self.bots.profiles } else { &[] };
        let rows = list_bots(
            profiles,
            &self.bots.sessions,
            self.bots.sort,
            &query,
            self.bots.show_archived,
        )
        .into_iter()
        .map(|bot| {
            let selected = self.bots.selected_bot.as_ref() == Some(&bot.id);
            let listed = selected && !bot.archived && bot.session_ids.len() > 1;
            ProjectsBotRow {
                bot: bot.clone(),
                leads: self.bots.lead.as_ref() == Some(&bot.id),
                selected,
                presence: bot.presence(&self.bots.sessions),
                work: self.bots.work.get(&bot.id).cloned(),
                chats: bot
                    .session_ids
                    .iter()
                    .filter(|_| listed)
                    .map(|chat| {
                        let title = if bot.home() == Some(chat.as_str()) {
                            bot_text(self.locale, "Home Chat")
                        } else {
                            self.bot_chat_title(chat)
                                .unwrap_or_else(|| bot_text(self.locale, "New Chat"))
                        };
                        (chat.clone(), title, on_screen == Some(chat))
                    })
                    .collect(),
            }
        })
        .collect();
        ProjectsBotsSnapshot {
            ready,
            locked,
            error: self.bots.error,
            sort: self.bots.sort,
            show_archived: self.bots.show_archived,
            has_bots: !profiles.is_empty(),
            waiting: profiles
                .iter()
                .filter(|bot| {
                    !bot.archived && bot.presence(&self.bots.sessions) == BotPresence::NeedsYou
                })
                .count(),
            rows,
        }
    }

    fn toggle_bot_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.bots.search.take().is_none() {
            let locale = self.locale;
            let input = cx.new(|cx| {
                QuickOpenInput::with_placeholder(bot_text(locale, "Search bots and chats"), cx)
            });
            cx.observe(&input, |_, _, cx| cx.notify()).detach();
            window.focus(&input.read(cx).focus_handle(cx), cx);
            self.bots.search = Some(input);
        }
        cx.notify();
    }
}

impl Workbench {
    pub(crate) fn render_projects_bots(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let panel = self.management_panel.as_ref();
        let expected = panel.map(|panel| panel.entity_id());
        let locale = self.settings_menu_locale;
        let t = |source| bot_text(locale, source);
        let snapshot = panel
            .map(|panel| panel.read(cx).projects_bots_snapshot(cx))
            .unwrap_or(ProjectsBotsSnapshot {
                locked: true,
                ..Default::default()
            });
        let search = panel.and_then(|panel| panel.read(cx).bots.search.clone());
        let owner = cx.entity().downgrade();
        let run = move |command: BotCommand, cx: &mut gpui::App| {
            let _ = owner.update(cx, |view, cx| {
                view.activate_projects_bots(expected, command, cx)
            });
        };
        let locked = snapshot.locked;
        let mut rows = div()
            .id("projects-bots-rows")
            .flex()
            .flex_col()
            .min_h_0()
            .max_h(px(264.))
            .overflow_y_scroll();
        let empty = snapshot.rows.is_empty();
        for row in snapshot.rows {
            let id = row.bot.id.clone();
            let menu = bot_menu_items(&row.bot, row.work.as_deref(), row.leads);
            let (open, menu_run) = (run.clone(), run.clone());
            let note = if row.bot.archived {
                Some("Archived")
            } else {
                presence_label(row.presence)
            };
            rows = rows.child(
                div()
                    .id(gpui::SharedString::from(format!("projects-bot-row-{id}")))
                    .h(px(30.))
                    .px_1()
                    .min_w_0()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|row| row.bg(rgb(ELEVATED)))
                    .when(row.selected, |item| item.bg(rgb(ACTIVE)))
                    .when(row.bot.archived, |item| item.opacity(0.6))
                    .child(bot_picture(row.bot.avatar.as_deref(), row.presence))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(row.bot.name.clone()),
                    )
                    .when_some(note, |item, note| {
                        item.child(
                            div()
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(rgb(if row.presence == BotPresence::NeedsYou {
                                    AGENT_WAITING
                                } else {
                                    MUTED
                                }))
                                .child(t(note)),
                        )
                    })
                    .children(
                        row.work
                            .as_deref()
                            .and_then(|work| worker_count(work, locale)),
                    )
                    .when(row.bot.pinned, |item| {
                        item.child(icon(UiIcon::Pin, 12., MUTED))
                    })
                    .on_click(move |_, _, cx| open(BotCommand::Open(id.clone()), cx))
                    .context_menu(move |popup, _, _| {
                        fill_bot_menu(popup, locale, &menu, menu_run.clone())
                    }),
            );
            for (chat, title, on_screen) in row.chats {
                let menu = chat_menu_items(&row.bot, &chat);
                let open = BotCommand::OpenChat(row.bot.id.clone(), chat.clone());
                let (open_run, menu_run) = (run.clone(), run.clone());
                rows = rows.child(
                    div()
                        .id(gpui::SharedString::from(format!(
                            "projects-bot-chat-{chat}"
                        )))
                        .h(px(24.))
                        .ml(px(28.))
                        .px_1()
                        .min_w_0()
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .rounded_md()
                        .cursor_pointer()
                        .text_xs()
                        .text_color(rgb(if on_screen { TEXT } else { MUTED }))
                        .hover(|row| row.bg(rgb(ELEVATED)))
                        .child(div().min_w_0().truncate().child(title))
                        .on_click(move |_, _, cx| open_run(open.clone(), cx))
                        .context_menu(move |popup, _, _| {
                            fill_bot_menu(popup, locale, &menu, menu_run.clone())
                        }),
                );
            }
        }
        if let Some(error) = snapshot.error {
            rows = rows.child(
                div()
                    .px_1()
                    .text_xs()
                    .text_color(rgb(AGENT_WAITING))
                    .child(t(error)),
            );
        } else if snapshot.ready && empty {
            let hint = if snapshot.has_bots {
                "No Bots match."
            } else {
                "Give it a job. It remembers what matters."
            };
            rows = rows.child(div().px_1().text_xs().text_color(rgb(MUTED)).child(t(hint)));
        }
        let add_label = t(if expected.is_some() {
            "New Bot"
        } else {
            "A running Runtime Host is required."
        });
        let mut add_items: Vec<BotMenuItem> =
            vec![Some(("Start From Scratch", BotCommand::Create(None))), None];
        add_items.extend(
            BOT_TEMPLATES
                .iter()
                .enumerate()
                .map(|(index, (_, name, _))| Some((*name, BotCommand::Create(Some(index))))),
        );
        add_items.push(None);
        add_items.push(Some(("Browse Templates", BotCommand::Browse)));
        let more_run = run.clone();
        let (sort, show_archived) = (snapshot.sort, snapshot.show_archived);
        div()
            .id("projects-bots-section")
            .flex()
            .flex_col()
            .flex_shrink_0()
            .pb_1()
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .h(px(28.))
                    .px_1()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(t("Bots")),
                    )
                    .when(snapshot.waiting > 0, |header| {
                        header.child(
                            div()
                                .px_1()
                                .rounded_full()
                                .text_xs()
                                .text_color(rgb(AGENT_WAITING))
                                .child(snapshot.waiting.to_string()),
                        )
                    })
                    .when(snapshot.has_bots, |header| {
                        header
                            .child(
                                icon_button(
                                    "projects-bots-search",
                                    UiIcon::Search,
                                    &t("Search Bots"),
                                    search.is_some(),
                                )
                                .on_click(cx.listener(
                                    |view, _, window, cx| {
                                        if let Some(panel) = &view.management_panel {
                                            panel.update(cx, |panel, cx| {
                                                panel.toggle_bot_search(window, cx)
                                            });
                                        }
                                    },
                                )),
                            )
                            .child(
                                icon_button(
                                    "projects-bots-more",
                                    UiIcon::More,
                                    &t("More Actions"),
                                    false,
                                )
                                .dropdown_menu(
                                    move |mut menu, _, _| {
                                        for (label, choice) in [
                                            ("Sort Manually", BotSort::Manual),
                                            ("Sort by Attention", BotSort::Attention),
                                            ("Sort by Name", BotSort::Name),
                                        ] {
                                            let run = more_run.clone();
                                            menu = menu.item(
                                                PopupMenuItem::new(bot_text(locale, label))
                                                    .checked(choice == sort)
                                                    .on_click(move |_, _, cx| {
                                                        run(BotCommand::Sort(choice), cx)
                                                    }),
                                            );
                                        }
                                        let archived = if show_archived {
                                            "Hide Archived"
                                        } else {
                                            "Show Archived"
                                        };
                                        fill_bot_menu(
                                            menu,
                                            locale,
                                            &[
                                                None,
                                                Some((archived, BotCommand::ToggleArchived)),
                                                Some(("Refresh Bots", BotCommand::Refresh)),
                                            ],
                                            more_run.clone(),
                                        )
                                    },
                                ),
                            )
                    })
                    .child(
                        icon_button("projects-bots-add", UiIcon::Add, &add_label, false)
                            .disabled(locked)
                            .dropdown_menu(move |menu, _, _| {
                                fill_bot_menu(menu, locale, &add_items, run.clone())
                            }),
                    ),
            )
            .when_some(search, |section, search| {
                section.child(div().px_1().pb_1().child(search))
            })
            .child(rows)
            .into_any_element()
    }

    fn activate_projects_bots(
        &mut self,
        expected: Option<gpui::EntityId>,
        command: BotCommand,
        cx: &mut Context<Self>,
    ) {
        // A delayed event from the old sidebar may not target the new Host.
        let Some(panel) = self.management_panel.clone() else {
            return;
        };
        if Some(panel.entity_id()) != expected
            || !self
                .runtime_bridge
                .as_ref()
                .is_some_and(|bridge| bridge.owns_management_relay(&panel.read(cx).relay))
        {
            return;
        }
        panel.update(cx, |panel, cx| panel.run_bot_command(command, cx));
        cx.notify();
    }
}
