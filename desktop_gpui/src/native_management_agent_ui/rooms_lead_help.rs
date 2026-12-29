//! What helps when no Agent can lead the group chat: what is wrong with each
//! program, the commands against it, and a look right away.
use super::{
    agent_picker::command_text,
    rooms_lead::{DEFAULT_INSTRUCTIONS, RECOMMENDED},
    *,
};
use alera_gpui_desktop::management_bot_chats::NO_AGENT;

const SIGN_IN: &str = "Then sign in. Run this and follow its steps: {command}";
const LOOK_AGAIN: Duration = Duration::from_secs(2);
/// The shell of the user may still be asked where programs are.
const LOOKS: u32 = 10;

#[derive(Default)]
pub(super) struct LeadHelp {
    checking: bool,
    /// The last look by hand found nothing.
    checked: bool,
    /// Shown while the Host looks, so that nothing jumps.
    kept: Vec<Value>,
    copied: Option<String>,
}

/// What to run, in this order. Whoever only updates is signed in already.
fn steps(problem: &Value) -> Vec<(&'static str, String)> {
    let command = problem["command"].as_str();
    let mut steps: Vec<_> = command
        .map(|command| (command_text(problem), command.to_owned()))
        .into_iter()
        .collect();
    if let ("missing" | "broken", Some(program)) = (
        problem["problem"].as_str().unwrap_or_default(),
        problem["program"].as_str(),
    ) {
        steps.push((SIGN_IN, program.to_owned()));
    }
    steps
}

impl NativeManagementPanel {
    pub(super) fn checks_lead(&self) -> bool {
        self.rooms.lead_help.checking
    }

    /// Why nobody answers yet. None while an Agent may still be found.
    fn lead_problems(&self) -> Option<Vec<Value>> {
        let state = self.rooms.state.as_ref()?;
        if self.known_lead().is_some() {
            return None;
        }
        let found = match &state.lead_missing {
            Some(found) => found,
            None if self.checks_lead() => &self.rooms.lead_help.kept,
            None => return None,
        };
        // Claude Code is the usual lead. Another one matters when it is there.
        let matters = |problem: &&Value| {
            problem["provider"] == RECOMMENDED[0] || problem["problem"] != "missing"
        };
        Some(found.iter().filter(matters).cloned().collect())
    }

    /// Every line of the note, without its buttons.
    #[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
    pub(super) fn lead_missing_lines(&self) -> Vec<String> {
        let Some(problems) = self.lead_problems() else {
            return Vec::new();
        };
        let mut lines = vec![bot_text(self.locale, NO_AGENT)];
        for problem in &problems {
            let provider = problem["provider"].as_str().unwrap_or_default();
            lines.extend(self.native_problem(provider, problem));
            let steps = steps(problem).into_iter();
            lines.extend(steps.map(|(text, command)| self.tf(text, &[("command", &command)])));
        }
        lines
    }

    pub(super) fn lead_missing_note(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let problems = self.lead_problems()?;
        let mut note = div()
            .px_3()
            .py_1()
            .flex()
            .flex_col()
            .gap_1()
            .text_xs()
            .text_color(rgb(MUTED))
            .child(bot_text(self.locale, NO_AGENT));
        for problem in &problems {
            let provider = problem["provider"].as_str().unwrap_or_default();
            note = note.children(self.native_problem(provider, problem));
            for (index, (text, command)) in steps(problem).into_iter().enumerate() {
                let id = format!("{provider}-{index}");
                note = note.child(self.lead_step_row(&id, text, command, cx));
            }
        }
        let help = &self.rooms.lead_help;
        let label = match help.checking {
            true => "Checking...",
            false => "Check Again",
        };
        let nothing = help.checked && !help.checking;
        Some(
            note.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        localized_action(
                            self.locale,
                            "management-lead-check",
                            label,
                            !help.checking,
                        )
                        .xsmall()
                        .on_click(cx.listener(|panel, _, _, cx| panel.check_lead_again(cx))),
                    )
                    .children(nothing.then(|| self.t("Checked again. No Agent is ready yet."))),
            ),
        )
    }

    fn lead_step_row(
        &self,
        id: &str,
        text: &str,
        command: String,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let copied = self.rooms.lead_help.copied.as_ref() == Some(&command);
        let label = if copied { "Copied" } else { "Copy Command" };
        let (copy, run) = (command.clone(), command.clone());
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                div()
                    .min_w_0()
                    .child(self.tf(text, &[("command", &command)])),
            )
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .gap_2()
                    .child(
                        localized_action(
                            self.locale,
                            format!("management-lead-copy-{id}"),
                            label,
                            true,
                        )
                        .xsmall()
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()));
                            panel.rooms.lead_help.copied = Some(copy.clone());
                            cx.notify();
                        })),
                    )
                    // Nothing is installed without this click, and the user sees it run.
                    .child(
                        localized_action(
                            self.locale,
                            format!("management-lead-run-{id}"),
                            "Run in Terminal",
                            true,
                        )
                        .xsmall()
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(BotChatEvent::RunCommand(run.clone()));
                        })),
                    ),
            )
    }

    /// The user installed or repaired an Agent and does not want to wait for
    /// the next look.
    pub(super) fn check_lead_again(&mut self, cx: &mut Context<Self>) {
        if self.checks_lead() || self.known_lead().is_some() || !self.room_can("ensureLead") {
            return;
        }
        let kept = self.lead_problems().unwrap_or_default();
        let help = &mut self.rooms.lead_help;
        (help.checking, help.checked, help.kept) = (true, false, kept);
        cx.notify();
        let mut payload =
            json!({"name":self.t("Lead"),"instructions":self.t(DEFAULT_INSTRUCTIONS)});
        let recheck = self.room_can("recheckLead");
        let relay = self.relay.clone();
        cx.spawn(async move |owner, cx| {
            for look in 0..LOOKS {
                if look > 0 {
                    cx.background_executor().timer(LOOK_AGAIN).await;
                }
                // An older Host refuses a field that it does not know.
                if let (true, Some(fields)) = (recheck, payload.as_object_mut()) {
                    fields.insert("recheck".into(), json!(look == 0));
                }
                let (relay, payload) = (relay.clone(), payload.clone());
                let answer = cx
                    .background_spawn(async move { relay.request("ensureRoomLead", payload) })
                    .await
                    .unwrap_or_default();
                let goes_on = owner.update(cx, |panel, cx| {
                    let last = look + 1 == LOOKS || answer["missing"]["looking"] != true;
                    panel.take_lead_check(&answer, last);
                    cx.notify();
                    panel.checks_lead()
                });
                if !goes_on.unwrap_or_default() {
                    return;
                }
            }
        })
        .detach();
    }

    pub(super) fn take_lead_check(&mut self, answer: &Value, last: bool) {
        self.take_lead(&answer["lead"]);
        if let (Some(problems), Some(state)) = (
            answer["missing"]["problems"].as_array(),
            self.rooms.state.as_mut(),
        ) {
            state.lead_missing = Some(problems.clone());
        }
        if last || self.known_lead().is_some() {
            self.rooms.lead_help.checking = false;
            self.rooms.lead_help.checked = true;
        }
    }
}

impl Workbench {
    /// Types the command into a new terminal and shows it, so that the user
    /// sees what it does and can answer it.
    pub(super) fn run_chat_command(&mut self, command: &str, cx: &mut Context<Self>) {
        self.show_workspace(cx);
        if let Err(why) = self.open_terminal_with_command(command.to_owned(), cx) {
            use alera_gpui_desktop::workbench_toast::ToastTone;
            let why = alera_gpui_desktop::native_i18n::tr(self.settings_menu_locale, why);
            self.show_toast(ToastTone::Error, why, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_problem_has_its_steps() {
        let of = |problem: &str| {
            steps(&json!({"problem":problem,"program":"claude","command":"get it"}))
        };
        let sign_in = (SIGN_IN, "claude".to_owned());
        let get = |text| (text, "get it".to_owned());
        assert_eq!(
            of("missing"),
            [get("Install it with: {command}"), sign_in.clone()]
        );
        assert_eq!(
            of("broken"),
            [get("Install it again with: {command}"), sign_in]
        );
        assert_eq!(of("outdated"), [get("Update it with: {command}")]);
        assert!(steps(&json!({"problem":"unanswered","program":"claude"})).is_empty());
    }
}
