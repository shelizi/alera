//! How often the Host may turn to a Bot by itself, and which Agents it asks so
//! that their cache stays alive. Every change is saved at once.
use super::*;
use alera_gpui_desktop::management_cache::{CheckNumber, KeepWarm};
use alera_gpui_desktop::management_rooms::ReportDelay;
use gpui_kit::component::switch::Switch;
use std::collections::VecDeque;

const NOT_SET: &str = "The setting could not be changed. Try again.";

#[derive(Default)]
pub(super) struct ChecksForm {
    pub(super) fields: Vec<(CheckNumber, Entity<QuickOpenInput>)>,
    /// The number that is being written.
    writing: Option<CheckNumber>,
}

/// Changes go one after the other, also after the form is closed.
#[derive(Default)]
pub(super) struct CheckChanges {
    waiting: VecDeque<(&'static str, Value)>,
    sending: bool,
}

impl CheckChanges {
    fn none(&self) -> bool {
        self.waiting.is_empty() && !self.sending
    }
}

impl NativeManagementPanel {
    fn wakes_a_day(&self) -> Option<u64> {
        let state = self.rooms.state.as_ref()?;
        state.wakes_a_day.filter(|_| state.can("wakesADay"))
    }

    fn remind_minutes(&self) -> Option<u64> {
        let state = self.rooms.state.as_ref()?;
        state.remind_minutes.filter(|_| state.can("reminder"))
    }

    fn report_delay(&self) -> Option<ReportDelay> {
        let state = self.rooms.state.as_ref()?;
        state.report_delay.filter(|_| state.can("reportDelay"))
    }

    pub(super) fn keep_warm(&self) -> Option<&KeepWarm> {
        let state = self.rooms.state.as_ref()?;
        state.keep_warm.as_ref().filter(|_| state.can("keepWarm"))
    }

    pub(super) fn has_checks(&self) -> bool {
        self.wakes_a_day().is_some()
            || self.report_delay().is_some()
            || self.keep_warm().is_some()
    }

    fn check_value(&self, number: &CheckNumber) -> Option<u64> {
        let keep = self.keep_warm();
        match number {
            CheckNumber::WakesADay => self.wakes_a_day(),
            CheckNumber::RemindMinutes => self.remind_minutes(),
            CheckNumber::MergeMinutes => self.report_delay().map(|delay| delay.merge_minutes),
            CheckNumber::ReportCount => self.report_delay().map(|delay| delay.report_count),
            CheckNumber::IdleHours => keep.map(|keep| keep.idle_hours),
            CheckNumber::SilentMinutes => keep.map(|keep| keep.silent_minutes),
            CheckNumber::Agent(kind) => {
                let mut agents = keep?.agents.iter();
                agents.find(|agent| agent.kind == *kind)?.minutes
            }
        }
    }

    pub(super) fn open_checks(&mut self, cx: &mut Context<Self>) {
        if !self.has_checks() {
            return;
        }
        self.rooms.error = None;
        self.rooms.lead_menu = false;
        self.rooms.checks = Some(ChecksForm::default());
        self.follow_checks(cx);
        cx.notify();
    }

    pub(super) fn close_checks(&mut self, cx: &mut Context<Self>) {
        self.write_check(None, cx);
        self.rooms.checks = None;
        self.rooms.error = None;
        cx.notify();
    }

    /// Shows what the Host has, except where somebody writes.
    pub(super) fn follow_checks(&mut self, cx: &mut Context<Self>) {
        if self.rooms.checks.is_none() {
            return;
        }
        if !self.has_checks() {
            self.rooms.checks = None;
            return;
        }
        let mut numbers = Vec::new();
        numbers.extend(self.wakes_a_day().map(|_| CheckNumber::WakesADay));
        numbers.extend(self.remind_minutes().map(|_| CheckNumber::RemindMinutes));
        if self.report_delay().is_some() {
            numbers.extend([CheckNumber::MergeMinutes, CheckNumber::ReportCount]);
        }
        if let Some(keep) = self.keep_warm() {
            let agents = keep.agents.iter();
            numbers.extend(agents.map(|agent| CheckNumber::Agent(agent.kind.clone())));
            numbers.extend([CheckNumber::IdleHours, CheckNumber::SilentMinutes]);
        }
        let settled = self.rooms.check_changes.none();
        for number in numbers {
            let value = self.check_value(&number);
            let Some(form) = &mut self.rooms.checks else {
                return;
            };
            let known = form.fields.iter().find(|(known, _)| *known == number);
            let (field, new) = match known {
                Some((_, field)) => (field.clone(), false),
                None => {
                    let empty = matches!(number, CheckNumber::Agent(_));
                    let hint = if empty { "-" } else { "" };
                    let field = cx.new(|cx| QuickOpenInput::automation_input(hint, false, cx));
                    cx.observe(&field, |_, _, cx| cx.notify()).detach();
                    form.fields.push((number.clone(), field.clone()));
                    (field, true)
                }
            };
            if new || settled && form.writing.as_ref() != Some(&number) {
                show_number(&field, value, cx);
            }
        }
    }

    /// The number whose field has the keyboard.
    pub(super) fn check_with_focus(
        &self,
        window: &Window,
        cx: &gpui::App,
    ) -> Option<Option<CheckNumber>> {
        let form = self.rooms.checks.as_ref()?;
        let mut fields = form.fields.iter();
        let focused =
            fields.find(|(_, field)| field.read(cx).focus_handle(cx).is_focused(window));
        let focused = focused.map(|(number, _)| number.clone());
        (focused != form.writing).then_some(focused)
    }

    /// Saves the number that was being written. `next` is the one from now on.
    pub(super) fn write_check(&mut self, next: Option<CheckNumber>, cx: &mut Context<Self>) {
        let Some(form) = &mut self.rooms.checks else {
            return;
        };
        let Some(number) = std::mem::replace(&mut form.writing, next) else {
            return;
        };
        let field = form.fields.iter().find(|(known, _)| *known == number);
        let Some(field) = field.map(|(_, field)| field.clone()) else {
            return;
        };
        let before = self.check_value(&number);
        let entered = number.entered(field.read(cx).query(), before);
        show_number(&field, entered, cx);
        if entered != before {
            let (method, request) = number.request(entered);
            self.change_checks(method, request, cx);
        }
    }

    pub(super) fn change_checks(&mut self, method: &'static str, request: Value, cx: &mut Context<Self>) {
        self.rooms.error = None;
        self.rooms.check_changes.waiting.push_back((method, request));
        self.send_check_change(cx);
    }

    fn send_check_change(&mut self, cx: &mut Context<Self>) {
        let changes = &mut self.rooms.check_changes;
        if changes.sending {
            return;
        }
        let Some((method, request)) = changes.waiting.pop_front() else {
            return self.look_again(cx);
        };
        changes.sending = true;
        let relay = self.relay.clone();
        cx.spawn(async move |owner, cx| {
            let done = cx
                .background_spawn(async move { relay.request(method, request).is_ok() })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                panel.rooms.check_changes.sending = false;
                if !done {
                    panel.rooms.error = Some(NOT_SET);
                }
                panel.send_check_change(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn checks_view(&self, form: &ChecksForm, cx: &mut Context<Self>) -> gpui::Div {
        let caption = |text: &str| div().text_xs().text_color(rgb(MUTED)).child(self.t(text));
        let field = |number: CheckNumber| {
            let known = form.fields.iter().find(|(known, _)| *known == number);
            let owner = cx.entity().downgrade();
            div()
                .w(px(72.))
                .flex_shrink_0()
                .on_key_down(move |event: &gpui::KeyDownEvent, _, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "return") {
                        let same = Some(number.clone());
                        let _ = owner.update(cx, |panel, cx| panel.write_check(same, cx));
                        cx.stop_propagation();
                    }
                })
                .children(known.map(|(_, field)| field.clone()))
        };
        let row = |title: String, detail: Option<&str>, end: gpui::Div| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .min_h(px(36.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(title)
                        .children(detail.map(caption)),
                )
                .child(end)
        };
        let mut view = div().w_full().min_w_0().flex().flex_col().gap_2();
        if self.wakes_a_day().is_some() {
            view = view.child(row(
                self.t("Automatic Turns a Day"),
                Some("How often each Bot is told about its Agents without you. It then waits until tomorrow."),
                field(CheckNumber::WakesADay),
            ));
        }
        if self.remind_minutes().is_some() {
            view = view.child(row(
                self.t("Remind the Lead of Reports After Minutes"),
                Some("When a report still waits for the lead to check, it is reminded, and again after the same time. A lead at work is left alone for 10 more minutes."),
                field(CheckNumber::RemindMinutes),
            ));
        }
        if let Some(delay) = self.report_delay() {
            let on = delay.combine_reports;
            let delays = Switch::new("management-combine-reports")
                .checked(on)
                .on_change(cx.listener(|panel, on: &bool, _, cx| {
                    panel.change_checks("setLeadReportDelay", json!({"combineReports":*on}), cx);
                }));
            view = view.child(row(
                self.t("Combine Agent Reports"),
                Some("Finished reports wait for each other, and the lead is woken once for them."),
                div().flex_shrink_0().child(delays),
            ));
            // While it is off, the numbers are shown and cannot be written.
            let number = |number: CheckNumber, value: u64| {
                if on {
                    field(number)
                } else {
                    let value = value.to_string();
                    div().w(px(72.)).flex_shrink_0().text_color(rgb(MUTED)).child(value)
                }
            };
            view = view.child(row(
                self.t("Longest Wait in Minutes"),
                Some("Counted from the first waiting report. Also applies to reminders that can wait."),
                number(CheckNumber::MergeMinutes, delay.merge_minutes),
            ));
            view = view.child(row(
                self.t("Send When This Many Reports Wait"),
                None,
                number(CheckNumber::ReportCount, delay.report_count),
            ));
            let todo = Switch::new("management-todo-reports-now")
                .checked(delay.todo_now)
                .disabled(!on)
                .on_change(cx.listener(|panel, on: &bool, _, cx| {
                    panel.change_checks("setLeadReportDelay", json!({"todoNow":*on}), cx);
                }));
            view = view.child(row(
                self.t("Send at Once When a Todo Is Waiting"),
                None,
                div().flex_shrink_0().child(todo),
            ));
            let woken = self.rooms.state.as_ref().and_then(|state| state.wakes_today.as_ref());
            if let Some((count, reasons)) = woken {
                let reasons: Vec<String> = reasons
                    .iter()
                    .map(|(reason, count)| format!("{} {count}", self.t(wake_reason(reason))))
                    .collect();
                let (count, reasons) = (count.to_string(), reasons.join(", "));
                let told = self.tf(
                    "Lead woken today: {count}. {reasons}",
                    &[("count", &count), ("reasons", &reasons)],
                );
                view = view.child(div().text_xs().text_color(rgb(MUTED)).child(told));
            }
        }
        let Some(keep) = self.keep_warm() else {
            return view;
        };
        let every = Switch::new("management-keep-warm")
            .checked(keep.enabled)
            .on_change(cx.listener(|panel, on: &bool, _, cx| {
                panel.change_checks("setRoomKeepWarm", json!({"enabled":*on}), cx);
            }));
        view = view.child(row(
            self.t("Keep the Cache Alive"),
            Some("While work is open, Alera asks an Agent how things stand shortly before the provider drops its conversation. That finds stuck work and saves tokens."),
            div().flex_shrink_0().child(every),
        ));
        for agent in &keep.agents {
            let unknown = match agent.minutes {
                _ if agent.known => None,
                None => Some("Its cache time is unknown. Enter the minutes first."),
                Some(_) => Some("Its cache time is unknown. This follows your setting."),
            };
            let kind = agent.kind.clone();
            let id = gpui::SharedString::from(format!("management-keep-{kind}"));
            let switch = Switch::new(id)
                .checked(agent.enabled)
                .disabled(!keep.enabled || agent.minutes.is_none() && !agent.enabled)
                .on_change(cx.listener(move |panel, on: &bool, _, cx| {
                    let request = json!({"agents":{&kind:{"enabled":*on}}});
                    panel.change_checks("setRoomKeepWarm", request, cx);
                }));
            let end = field(CheckNumber::Agent(agent.kind.clone()));
            let end = div().flex().flex_shrink_0().items_center().gap_2().child(end).child(switch);
            view = view.child(row(agent.name.clone(), unknown, end));
        }
        let today = keep.checks_today.to_string();
        let today = self.tf(
            "Asked today: {count}. This does not use up the automatic turns.",
            &[("count", &today)],
        );
        view.child(caption("Without a request for so many minutes, the Agent is asked. Where the time of its cache is unknown, only you can switch it on."))
            .child(div().h(px(1.)).bg(rgb(BORDER)))
            .child(row(
                self.t("Stop After Hours Without You"),
                None,
                field(CheckNumber::IdleHours),
            ))
            .child(row(
                self.t("Check Silent Agents After Minutes"),
                Some("Tells the lead when an Agent works without a sign of life. Keeping caches alive does not change this."),
                field(CheckNumber::SilentMinutes),
            ))
            .child(div().text_xs().text_color(rgb(MUTED)).child(today))
    }
}

fn wake_reason(reason: &str) -> &'static str {
    match reason {
        "merged" => "Collected Notices",
        "held" => "Waiting Notices",
        "reported" => "Report",
        "needsInput" | "quotaMenuOpen" => "Question or Approval",
        "failed" | "lost" | "uncertain" | "stalled" | "interrupted" => "Problem",
        "checkRequested" => "Check Requested",
        "schedule" => "Schedule",
        _ => "Other",
    }
}

fn show_number(
    field: &Entity<QuickOpenInput>,
    value: Option<u64>,
    cx: &mut Context<NativeManagementPanel>,
) {
    let text = value.map(|value| value.to_string()).unwrap_or_default();
    if field.read(cx).query() != text {
        field.update(cx, |field, cx| field.set_query(&text, cx));
    }
}
