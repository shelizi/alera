//! Form for one schedule of a Bot.
use super::schedules::NOT_SAVED;
use super::*;
use alera_gpui_desktop::management_bot_schedules::{Frequency, ScheduleForm, DAYS};
use chrono::{Local, Utc};

pub(super) struct ScheduleEditor {
    item: BotSchedule,
    creating: bool,
    form: ScheduleForm,
    name: Entity<QuickOpenInput>,
    task: Entity<QuickOpenInput>,
    time: Entity<QuickOpenInput>,
    date: Entity<QuickOpenInput>,
    cron: Entity<QuickOpenInput>,
}

impl NativeManagementPanel {
    pub(super) fn begin_schedule_edit(
        &mut self,
        bot: String,
        item: Option<BotSchedule>,
        cx: &mut Context<Self>,
    ) {
        let locale = self.locale;
        let creating = item.is_none();
        // One ID per form, so saving again after a lost reply adds nothing.
        let item = item.unwrap_or_else(|| BotSchedule {
            id: uuid::Uuid::new_v4().to_string(),
            bot_id: bot,
            enabled: true,
            ..Default::default()
        });
        let form = if creating {
            ScheduleForm::new(Local::now())
        } else {
            ScheduleForm::read(&item.schedule, Local::now())
        };
        let mut field = |hint: &str, value: &str, multiline: bool| {
            let input = cx.new(|cx| {
                let mut field =
                    QuickOpenInput::automation_input(bot_text(locale, hint), multiline, cx);
                field.set_query(value, cx);
                field
            });
            cx.observe(&input, |_, _, cx| cx.notify()).detach();
            input
        };
        let editor = ScheduleEditor {
            name: field("Schedule Name", &item.name, false),
            task: field("What should the Bot do each time?", &item.prompt, true),
            time: field("09:00", &form.time, false),
            date: field("2026-12-31", &form.date, false),
            cron: field("0 9 * * *", &form.cron, false),
            item,
            creating,
            form,
        };
        self.bots.error = None;
        self.bots.schedule_editor = Some(editor);
        cx.notify();
    }

    fn save_bot_schedule(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &self.bots.schedule_editor else {
            return;
        };
        let text = |input: &Entity<QuickOpenInput>| input.read(cx).query().to_owned();
        let form = ScheduleForm {
            time: text(&editor.time),
            date: text(&editor.date),
            cron: text(&editor.cron),
            ..editor.form.clone()
        };
        let mut item = BotSchedule {
            name: text(&editor.name),
            prompt: text(&editor.task),
            ..editor.item.clone()
        };
        let request = form.build(item.zone(), Utc::now()).and_then(|schedule| {
            item.schedule = schedule;
            item.save_request()
        });
        match request {
            Ok(request) => self.schedule_request("saveBotSchedule", request, NOT_SAVED, cx),
            Err(error) => {
                self.bots.error = Some(error);
                cx.notify();
            }
        }
    }

    pub(super) fn render_schedule_editor(
        &self,
        editor: &ScheduleEditor,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = |source| bot_text(self.locale, source);
        let caption = |text| div().text_xs().text_color(rgb(MUTED)).child(t(text));
        let chosen = editor.form.frequency;
        let mut frequencies = div().flex().flex_wrap().gap_1();
        for frequency in Frequency::ALL {
            let label = frequency.label();
            frequencies = frequencies.child(
                bot_button(format!("bots-frequency-{label}"), t(label), false)
                    .selected(chosen == frequency)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if let Some(editor) = view.bots.schedule_editor.as_mut() {
                            editor.form.frequency = frequency;
                        }
                        cx.notify();
                    })),
            );
        }
        let mut days = div().flex().flex_wrap().gap_1();
        for (index, day) in DAYS.iter().enumerate() {
            days = days.child(
                bot_button(format!("bots-day-{index}"), t(day), false)
                    .selected(editor.form.day == index)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if let Some(editor) = view.bots.schedule_editor.as_mut() {
                            editor.form.day = index;
                        }
                        cx.notify();
                    })),
            );
        }
        let title = if editor.creating {
            "New Schedule"
        } else {
            "Edit Schedule"
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(t(title)),
            )
            .child(caption("Schedule Name"))
            .child(editor.name.clone())
            .child(caption("Task"))
            .child(editor.task.clone())
            .child(caption("How Often"))
            .child(frequencies)
            .when(chosen == Frequency::Weekly, |form| {
                form.child(caption("Day")).child(days)
            })
            .when(chosen == Frequency::Once, |form| {
                form.child(caption("Date")).child(editor.date.clone())
            })
            .when(chosen == Frequency::Custom, |form| {
                form.child(editor.cron.clone())
            })
            .when(chosen != Frequency::Custom, |form| {
                form.child(caption("Time")).child(editor.time.clone())
            })
            .when(chosen == Frequency::Hourly, |form| {
                form.child(caption("Only the minutes are used."))
            })
            .child(caption(
                "Runs while the Alera Host is running and continues in one chat.",
            ))
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(
                        bot_button("bots-save-schedule", t("Save"), locked)
                            .on_click(cx.listener(|view, _, _, cx| view.save_bot_schedule(cx))),
                    )
                    .child(
                        bot_button("bots-cancel-schedule", t("Cancel"), self.bots.busy).on_click(
                            cx.listener(|view, _, _, cx| {
                                view.bots.schedule_editor = None;
                                view.bots.error = None;
                                cx.notify();
                            }),
                        ),
                    ),
            )
    }
}
