//! Work of an external Agent on a card: its lines and "Dispatch Now".
use super::*;
use alera_gpui_desktop::management_bot_work::{Assignment, AssignmentState};
use alera_gpui_desktop::management_external_work::{ExternalCommand, Said};
use alera_gpui_desktop::visual_tokens::AGENT_WAITING;
use std::time::Duration;

const RECOUNT: Duration = Duration::from_secs(30);
const COPIED_FOR: Duration = Duration::from_secs(4);

impl NativeManagementPanel {
    fn external_said(&self, said: &Said) -> String {
        let values = said
            .values
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect::<Vec<_>>();
        self.tf(said.source, &values)
    }

    /// None for work of an Agent on this or another computer.
    pub(super) fn external_lines(&self, item: &Assignment) -> Option<gpui::Div> {
        let lines = item
            .external
            .as_ref()?
            .lines(item.state, chrono::Utc::now());
        let head = lines
            .number
            .map(|number| format!("#{number}"))
            .into_iter()
            .chain(Some(lines.agent_name.clone()).filter(|name| !name.is_empty()))
            .chain(lines.claim.map(|claim| self.t(claim)))
            .chain(lines.unread.as_ref().map(|said| self.external_said(said)))
            .collect::<Vec<_>>()
            .join(" · ");
        let line = || div().min_w_0().text_xs().text_color(rgb(MUTED));
        Some(
            div()
                .min_w_0()
                .flex()
                .flex_col()
                .child(line().child(head))
                .children(
                    lines
                        .left
                        .as_ref()
                        .map(|said| line().child(self.external_said(said))),
                )
                .children(lines.notes.iter().map(|(said, warning)| {
                    line()
                        .when(*warning, |line| line.text_color(rgb(AGENT_WAITING)))
                        .child(self.external_said(said))
                })),
        )
    }

    /// The commands it ran, closed until opened. None when there are none.
    pub(super) fn external_commands_view(
        &self,
        item: &Assignment,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let work = item.external.as_ref().filter(|work| work.commands > 0)?;
        let open = self
            .external_commands
            .as_ref()
            .filter(|(id, _)| *id == item.id);
        let mut label = self.tf(
            "Commands: {count}",
            &[("count", &work.commands.to_string())],
        );
        if work.running_commands > 0 {
            let running = work.running_commands.to_string();
            label = format!(
                "{label} · {}",
                self.tf("{count} running", &[("count", &running)])
            );
        }
        let id = gpui::SharedString::from(format!("external-commands-{}", item.id));
        let assignment = item.id.clone();
        let shut = open.is_some();
        let toggle = gpui_kit::component::button::Button::new(id)
            .xsmall()
            .label(label)
            .disabled(self.busy)
            .on_click(cx.listener(move |panel, _, _, cx| {
                if shut {
                    panel.external_commands = None;
                    cx.notify();
                } else {
                    panel.read_commands(assignment.clone(), cx);
                }
            }));
        let muted = || div().min_w_0().text_xs().text_color(rgb(MUTED));
        let mut view = div()
            .min_w_0()
            .flex()
            .flex_col()
            .items_start()
            .gap_1()
            .child(toggle);
        for command in open.into_iter().flat_map(|(_, commands)| commands) {
            let mut said = vec![self.t(command.state)];
            if let Some(code) = command.exit_code {
                said.push(self.tf("Exit code {code}", &[("code", &code.to_string())]));
            }
            said.push(self.tf("Folder: {folder}", &[("folder", &command.folder)]));
            view = view
                .child(div().min_w_0().text_xs().child(command.command.clone()))
                .child(muted().child(said.join(" · ")));
            if command.running {
                let id = gpui::SharedString::from(format!("external-stop-{}", command.id));
                let assignment = item.id.clone();
                let command = command.id.clone();
                view = view.child(
                    localized_action(self.locale, id, "Stop", !self.busy)
                        .xsmall()
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            panel.stop_command(assignment.clone(), command.clone(), cx)
                        })),
                );
            }
        }
        Some(view)
    }

    fn read_commands(&mut self, work: String, cx: &mut Context<Self>) {
        let payload = json!({"assignmentId":work});
        self.request(
            "externalCommands",
            payload,
            move |panel, result, _| match result {
                Ok(answer) => {
                    panel.external_commands = Some((work, ExternalCommand::list(&answer)));
                }
                Err(_) => panel.error = Some("Could not read the commands.".into()),
            },
            cx,
        );
    }

    fn stop_command(&mut self, work: String, command: String, cx: &mut Context<Self>) {
        self.request(
            "stopExternalCommand",
            json!({"commandId":command}),
            move |panel, _, cx| panel.read_commands(work, cx),
            cx,
        );
    }

    /// Copies the sentence that sends the Agent to this work, for the user to
    /// paste. Only open work of an external Agent has it.
    pub(super) fn dispatch_now_button(
        &self,
        item: &Assignment,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::component::button::Button> {
        item.external.as_ref()?;
        if !matches!(
            item.state,
            AssignmentState::Preparing
                | AssignmentState::Running
                | AssignmentState::NeedsInput
                | AssignmentState::Reported
        ) {
            return None;
        }
        let copied = self.external_copied.as_deref() == Some(item.id.as_str());
        let label = if copied {
            "Copied, Paste It To The Agent"
        } else {
            "Dispatch Now"
        };
        let id = gpui::SharedString::from(format!("external-dispatch-{}", item.id));
        let work = item.id.clone();
        Some(
            localized_action(self.locale, id, label, !self.busy)
                .xsmall()
                .on_click(cx.listener(move |panel, _, _, cx| panel.dispatch_now(work.clone(), cx))),
        )
    }

    fn dispatch_now(&mut self, work: String, cx: &mut Context<Self>) {
        let payload = json!({"assignmentId":work});
        self.request(
            "dispatchExternalNow",
            payload,
            move |panel, result, cx| {
                let command = result
                    .ok()
                    .and_then(|answer| answer["command"].as_str().map(str::to_owned));
                let Some(command) = command else {
                    panel.error = Some("Could Not Copy".into());
                    return;
                };
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(command));
                panel.external_copied = Some(work);
                cx.spawn(async move |owner, cx| {
                    cx.background_executor().timer(COPIED_FOR).await;
                    let _ = owner.update(cx, |panel, cx| {
                        panel.external_copied = None;
                        cx.notify();
                    });
                })
                .detach();
            },
            cx,
        );
    }

    /// Draws again while a claim counts down.
    pub(super) fn keep_external_counting(&mut self, cx: &mut Context<Self>) {
        if self.external_recount.is_some() {
            return;
        }
        let now = chrono::Utc::now();
        let counting = |item: &Assignment| {
            let work = item.external.as_ref();
            work.is_some_and(|work| work.is_counting(item.state, now))
        };
        let board = self.rooms.board.items.iter().flatten();
        let chat = self.work.iter().flat_map(|work| work.assignments.iter());
        if !self.rooms.page.workers.values().any(counting) && !board.chain(chat).any(counting) {
            return;
        }
        self.external_recount = Some(cx.spawn(async move |owner, cx| {
            cx.background_executor().timer(RECOUNT).await;
            let _ = owner.update(cx, |panel, cx| {
                panel.external_recount = None;
                cx.notify();
            });
        }));
    }
}
