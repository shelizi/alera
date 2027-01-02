//! Which Agent a card is about, the words a press types there, shown in full,
//! what became of them, and the way to its Terminal.
use super::{selectable_text::selectable, *};
use alera_gpui_desktop::{
    management_room_question_agent::{RoomQuestionAgent, RoomSentState},
    management_rooms::RoomMessage,
    native_i18n::{management_tr, tr},
};
use gpui_kit::component::button::Button;

const NOT_SENT: &str = "The words could not be sent. Open the Terminal to look.";

impl NativeManagementPanel {
    pub(super) fn question_agent(
        &self,
        message: &RoomMessage,
        agent: &RoomQuestionAgent,
        place: &str,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let words = |part: &str, text: String| {
            selectable(
                format!("room-{place}-agent-{part}-{}", message.id),
                text,
                [],
            )
        };
        let named = |part: &str, label, value: &str| {
            let text = tr(self.locale, label).replace("{value}", value);
            div()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(words(part, text))
        };
        let mut block = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(named("title", "Card Agent: {value}", &agent.title))
            .child(named(
                "project",
                "Card Project: {value}",
                &agent.project_name,
            ))
            .child(named(
                "worktree",
                "Card Worktree: {value}",
                &agent.workspace_name,
            ));
        // Never folded: what is sent has to be seen completely.
        if let Some(send) = &agent.send {
            let heading = tr(self.locale, "Words to Send");
            block = block
                .child(div().text_xs().text_color(rgb(MUTED)).child(heading))
                .child(words("words", send.clone()));
        }
        if let Some(sent) = &agent.sent {
            let color = match sent.state {
                RoomSentState::Pasted | RoomSentState::Failed | RoomSentState::Unknown => {
                    AGENT_WAITING
                }
                RoomSentState::Sending | RoomSentState::Sent => MUTED,
            };
            let state = tr(self.locale, sent.state.sentence());
            let line = |part, text| div().text_color(rgb(color)).child(words(part, text));
            block = block.child(line("state", state)).children(
                sent.problem
                    .as_ref()
                    .map(|problem| line("problem", management_tr(self.locale, problem))),
            );
        }
        let (workspace, tab) = (agent.workspace_id.clone(), agent.tab_id.clone());
        let key = gpui::SharedString::from(format!("room-{place}-agent-open-{}", message.id));
        let open = Button::new(key)
            .outline()
            .xsmall()
            .label(self.t("Open Terminal"));
        let open = open.on_click(cx.listener(move |panel, _, _, cx| {
            panel.rooms.peek = None;
            cx.emit(BotChatEvent::OpenWorker {
                workspace: workspace.clone(),
                tab: tab.clone(),
            });
        }));
        block.child(div().flex().child(open))
    }

    /// The press of the user that types the words of a card into a Terminal.
    /// It never goes as an ordinary answer.
    pub(super) fn send_to_agent(&mut self, id: &str, cx: &mut Context<Self>) {
        let asked = self.asked_message(id);
        let asked = asked.and_then(|message| message.question.as_ref());
        let Some(request) = asked.and_then(|asked| {
            let message_id = uuid::Uuid::new_v4().to_string();
            asked.send_request(id, &message_id)
        }) else {
            return;
        };
        let listed = self.listed_card() == Some(id);
        let id = id.to_owned();
        self.change_room(
            "sendQuestionToAgent",
            request,
            NOT_SENT,
            move |panel, sent, cx| {
                if sent.is_some() {
                    panel.question_is_done(&id, cx);
                    if panel.rooms.peek.is_none() && !listed {
                        panel.rooms.reader.follow(&panel.rooms.rows);
                    }
                }
            },
            cx,
        );
    }
}
