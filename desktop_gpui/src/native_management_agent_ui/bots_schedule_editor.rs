//! Form for one schedule of a Bot.
use super::schedules::NOT_SAVED;
use super::*;
use alera_gpui_desktop::management_bot_schedules::{Frequency, ScheduleForm, DAYS};
use chrono::{Local, Utc};
use gpui_kit::component::switch::Switch;

pub(super) struct ScheduleEditor {
    item: BotSchedule,
    pub(super) creating: bool,
    form: ScheduleForm,
    deliver_to_group_chat: bool,
    deliver_touched: bool,
    pub(super) name: Entity<QuickOpenInput>,
    task: Entity<QuickOpenInput>,
    time: Entity<QuickOpenInput>,
    date: Entity<QuickOpenInput>,
    countdown: Entity<QuickOpenInput>,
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
            countdown: field("15", &form.countdown, false),
            cron: field("0 9 * * *", &form.cron, false),
            deliver_to_group_chat: item.deliver_to_group_chat,
            deliver_touched: false,
            item,
            creating,
            form,
        };
        self.bots.error = None;
        self.bots.schedule_editor = Some(editor);
        cx.notify();
    }

    pub(super) fn save_bot_schedule(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &self.bots.schedule_editor else {
            return;
        };
        let text = |input: &Entity<QuickOpenInput>| input.read(cx).query().to_owned();
        let form = ScheduleForm {
            time: text(&editor.time),
            date: text(&editor.date),
            countdown: text(&editor.countdown),
            cron: text(&editor.cron),
            ..editor.form.clone()
        };
        let countdown_seconds = if form.frequency == Frequency::Countdown {
            match form.countdown_seconds() {
                Ok(seconds) => Some(seconds),
                Err(error) => {
                    self.bots.error = Some(error);
                    return cx.notify();
                }
            }
        } else {
            None
        };
        let mut item = BotSchedule {
            name: text(&editor.name),
            prompt: text(&editor.task),
            deliver_to_group_chat: editor.deliver_to_group_chat,
            countdown_seconds,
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
        cx: &mut Context<Self>,
    ) -> gpui::Div {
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
                            if editor.creating
                                && !editor.deliver_touched
                                && frequency == Frequency::Countdown
                            {
                                editor.deliver_to_group_chat = true;
                            }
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
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(caption("Schedule Name"))
            .child(editor.name.clone())
            .child(caption("Task"))
            .child(editor.task.clone())
            .child(caption("How Often"))
            .child(frequencies)
            .when(chosen == Frequency::Weekly, |form| {
                form.child(caption("Day")).child(days)
            })
            .when(chosen == Frequency::Countdown, |form| {
                let unit = editor.form.countdown_unit;
                let mut units = div().flex().gap_1();
                for (seconds, label) in [(1_u64, "Seconds"), (60, "Minutes"), (3600, "Hours")] {
                    units = units.child(
                        bot_button(format!("bots-countdown-unit-{seconds}"), t(label), false)
                            .selected(unit == seconds)
                            .on_click(cx.listener(move |view, _, _, cx| {
                                if let Some(editor) = view.bots.schedule_editor.as_mut() {
                                    editor.form.countdown_unit = seconds;
                                }
                                cx.notify();
                            })),
                    );
                }
                form.child(caption("Duration"))
                    .child(editor.countdown.clone())
                    .child(units)
            })
            .when(chosen == Frequency::Once, |form| {
                form.child(caption("Date")).child(editor.date.clone())
            })
            .when(chosen == Frequency::Custom, |form| {
                form.child(editor.cron.clone())
            })
            .when(
                !matches!(chosen, Frequency::Custom | Frequency::Countdown),
                |form| form.child(caption("Time")).child(editor.time.clone()),
            )
            .when(chosen == Frequency::Hourly, |form| {
                form.child(caption("Only the minutes are used."))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(div().text_xs().child(t("Send to Group Chat")))
                    .child(
                        Switch::new("bots-schedule-group-chat")
                            .checked(editor.deliver_to_group_chat)
                            .on_change(cx.listener(|view, on: &bool, _, cx| {
                                if let Some(editor) = view.bots.schedule_editor.as_mut() {
                                    editor.deliver_touched = true;
                                    editor.deliver_to_group_chat = *on;
                                }
                                cx.notify();
                            })),
                    ),
            )
            .child(caption(if editor.deliver_to_group_chat {
                "Timer reminders arrive in the group chat when the lead is free. Simultaneous ones are combined."
            } else {
                "Runs while the Alera Host is running and continues in one chat."
            }))
    }
}
