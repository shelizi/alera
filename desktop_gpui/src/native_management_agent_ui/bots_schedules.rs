//! The tasks a Bot does on its own.
use super::*;
use alera_gpui_desktop::management_bot_schedules::{
    local_time, result_label, Frequency, ScheduleForm, SCHEDULE_FUTURE,
};
use alera_gpui_desktop::management_bots::BotDocument;
use chrono::{Local, Utc};
use gpui_kit::component::switch::Switch;

pub(super) const NOT_SAVED: &str = "The schedule could not be saved. Check the time and try again.";
const NOT_DELETED: &str = "The schedule could not be deleted. Try again.";
const NOT_STARTED: &str = "The schedule could not be started. It may already be running.";

impl NativeManagementPanel {
    pub(super) fn show_bot_schedules(&mut self, bot: String, cx: &mut Context<Self>) {
        self.close_bot_forms();
        self.bots.selected_bot = Some(bot.clone());
        self.bots.schedules_of = Some(bot);
        self.bots.last_presence = None;
        self.show_bots();
        cx.notify();
    }

    /// Every schedule request answers with all Bots and schedules.
    pub(super) fn schedule_request(
        &mut self,
        method: &'static str,
        payload: Value,
        failed: &'static str,
        cx: &mut Context<Self>,
    ) {
        if self.bots.busy || !self.bots.ready || !self.current_bots_owner() {
            return;
        }
        self.bots.error = None;
        self.bots_task(
            move |relay| relay.request(method, payload).and_then(BotDocument::read),
            move |view, result, cx| match result {
                Ok(document) => {
                    view.use_bots(document, cx);
                    view.bots.schedule_editor = None;
                    view.bots.confirm = None;
                }
                Err(_) => {
                    view.bots.error = Some(failed);
                    // The reply may have been lost, so look again soon.
                    view.bots.last_presence = None;
                }
            },
            cx,
        );
    }

    pub(super) fn delete_bot_schedule(&mut self, id: String, cx: &mut Context<Self>) {
        self.schedule_request("deleteBotSchedule", json!({"id":id}), NOT_DELETED, cx);
    }

    fn enable_bot_schedule(&mut self, mut item: BotSchedule, on: bool, cx: &mut Context<Self>) {
        let form = ScheduleForm::read(&item.schedule, Local::now());
        if on && form.frequency == Frequency::Once && form.build("", Utc::now()).is_err() {
            self.bots.error = Some(SCHEDULE_FUTURE);
            return cx.notify();
        }
        item.enabled = on;
        match item.save_request() {
            Ok(request) => self.schedule_request("saveBotSchedule", request, NOT_SAVED, cx),
            Err(error) => {
                self.bots.error = Some(error);
                cx.notify();
            }
        }
    }

    pub(super) fn render_bot_schedules(
        &self,
        bot: &str,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = |source: &str| bot_text(self.locale, source);
        let caption = |text: String| div().text_xs().text_color(rgb(MUTED)).child(text);
        let profile = self.bots.profiles.iter().find(|row| row.id == bot);
        let name = profile.map(|row| row.name.clone()).unwrap_or_default();
        let owner = bot.to_owned();
        let items: Vec<_> = self
            .bots
            .schedules
            .iter()
            .filter(|item| item.bot_id == bot)
            .collect();
        let mut list = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(format!("{name} · {}", t("Schedules"))),
            )
            .child(caption(t(
                "Runs while the Alera Host is running and continues in one chat.",
            )))
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(
                        bot_button("bots-new-schedule", t("New Schedule"), locked).on_click(
                            cx.listener(move |view, _, _, cx| {
                                view.begin_schedule_edit(owner.clone(), None, cx)
                            }),
                        ),
                    )
                    .child(
                        bot_button("bots-close-schedules", t("Back"), self.bots.busy).on_click(
                            cx.listener(|view, _, _, cx| {
                                view.bots.schedules_of = None;
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .when(items.is_empty(), |list| {
                list.child(caption(t("No schedules yet.")))
            });
        for item in items {
            let form = ScheduleForm::read(&item.schedule, Local::now());
            let next = local_time(item.next_run_at.as_deref())
                .filter(|_| item.enabled)
                .map(|at| format!("{}: {at}", t("Next Run")));
            let last = item.last_result.as_deref().map(|result| {
                let at = local_time(item.last_run_at.as_deref()).unwrap_or_default();
                format!("{}: {} {at}", t("Last Run"), t(result_label(result)))
            });
            let troubled = matches!(
                item.last_result.as_deref(),
                Some("failed" | "missed" | "needsYou")
            );
            let chat = item
                .session_id
                .clone()
                .filter(|chat| profile.is_some_and(|row| row.session_ids.contains(chat)));
            let id = &item.id;
            let (toggled, edited) = (item.clone(), item.clone());
            let (run, removed, owner) = (id.clone(), id.clone(), item.bot_id.clone());
            let mut buttons = div()
                .flex()
                .flex_wrap()
                .gap_1()
                .child(
                    bot_button(
                        format!("bots-run-{id}"),
                        t("Run Now"),
                        locked || item.running(),
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.schedule_request("runBotSchedule", json!({"id":run}), NOT_STARTED, cx)
                    })),
                )
                .child(
                    bot_button(format!("bots-edit-schedule-{id}"), t("Edit"), locked).on_click(
                        cx.listener(move |view, _, _, cx| {
                            view.begin_schedule_edit(
                                edited.bot_id.clone(),
                                Some(edited.clone()),
                                cx,
                            )
                        }),
                    ),
                )
                .child(
                    bot_button(format!("bots-delete-schedule-{id}"), t("Delete"), locked).on_click(
                        cx.listener(move |view, _, _, cx| {
                            view.ask_about_bot(BotQuestion::DeleteSchedule(removed.clone()), cx)
                        }),
                    ),
                );
            if let Some(chat) = chat {
                buttons = buttons.child(
                    bot_button(format!("bots-schedule-chat-{id}"), t("Open Chat"), locked)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.run_bot_command(
                                BotCommand::OpenChat(owner.clone(), chat.clone()),
                                cx,
                            )
                        })),
                );
            }
            list =
                list.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .min_w_0()
                        .py_1()
                        .border_t_1()
                        .border_color(rgb(BORDER))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(div().min_w_0().truncate().child(item.name.clone()))
                                .child(
                                    Switch::new(gpui::SharedString::from(format!(
                                        "bots-schedule-on-{id}"
                                    )))
                                    .checked(item.enabled)
                                    .disabled(locked)
                                    .on_change(cx.listener(move |view, on: &bool, _, cx| {
                                        view.enable_bot_schedule(toggled.clone(), *on, cx)
                                    })),
                                ),
                        )
                        .child(caption(form.describe(t)))
                        .when_some(next, |row, next| row.child(caption(next)))
                        .when_some(last, |row, last| {
                            row.child(
                                caption(last)
                                    .when(troubled, |last| last.text_color(rgb(AGENT_WAITING))),
                            )
                        })
                        .when_some(item.last_error.clone(), |row, error| {
                            row.child(caption(t(&error)).text_color(rgb(AGENT_WAITING)))
                        })
                        .child(buttons),
                );
        }
        list
    }
}
