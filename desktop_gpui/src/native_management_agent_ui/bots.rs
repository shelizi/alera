//! Bots in the existing management dock. Each owns its chats; the Host owns execution.
use super::*;
use alera_gpui_desktop::management_bot_schedules::BotSchedule;
use alera_gpui_desktop::management_bots::{
    exact_bot_workspace, list_bots, BotEdit, BotPresence, BotProfile, BotSession, BotSort,
};
use alera_gpui_desktop::management_runtime_bridge::ManagementRelay;

pub(super) struct BotWorktreeNavigation(pub(super) PathBuf);
impl gpui::EventEmitter<BotWorktreeNavigation> for NativeManagementPanel {}
use alera_gpui_desktop::visual_tokens::{
    ACCENT, AGENT_BLOCKED, AGENT_DONE, AGENT_WAITING, AGENT_WORKING,
};
#[path = "bots_actions.rs"]
mod actions;
#[path = "bots_agent_change.rs"]
mod agent_change;
#[path = "bots_index.rs"]
mod index;
#[path = "bots_menu.rs"]
mod menu;
#[path = "bots_profile.rs"]
mod profile;
#[path = "bots_schedule_editor.rs"]
mod schedule_editor;
#[path = "bots_schedules.rs"]
mod schedules;
#[path = "bots_sidebar.rs"]
mod sidebar;
#[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
#[path = "bots_smoke.rs"]
mod smoke;
#[path = "bots_strings.rs"]
mod strings;
use menu::BotCommand;
pub(super) use strings::bot_text;

#[derive(Default)]
pub(super) struct NativeBots {
    pub(super) bridge: Option<RuntimeCliBridge>,
    busy: bool,
    ready: bool,
    owner: Option<ManagementRelay>,
    pub(super) profiles: Vec<BotProfile>,
    selected_bot: Option<String>,
    show_archived: bool,
    sort: BotSort,
    search: Option<Entity<QuickOpenInput>>,
    sessions: Vec<BotSession>,
    presence_polling: bool,
    last_presence: Option<Instant>,
    /// Workers by Bot, as far as the Host records them.
    work: HashMap<String, std::sync::Arc<BotWork>>,
    /// An older Host does not answer, and every failure restarts the relay.
    last_work_failure: Option<Instant>,
    catalog: Option<RuntimeCatalog>,
    schedules: Vec<BotSchedule>,
    /// Counts jobs, so an answer from before one is not used after it.
    jobs: u64,
    error: Option<&'static str>,
    editor: Option<BotEditor>,
    /// Bot and chat that get a worktree bookmark.
    picker: Option<(String, String)>,
    confirm: Option<BotQuestion>,
    agent_change: Option<agent_change::AgentChange>,
    /// The Bot whose schedules are listed.
    schedules_of: Option<String>,
    schedule_editor: Option<schedule_editor::ScheduleEditor>,
}

struct BotEditor {
    id: Option<String>,
    name: Entity<QuickOpenInput>,
    purpose: Entity<QuickOpenInput>,
    avatar: String,
    provider: Option<String>,
    agents: Option<Vec<String>>,
}

#[derive(Clone)]
enum BotQuestion {
    Delete(String),
    RemoveChat(String, String),
    DeleteSchedule(String),
    /// Asked once for a Bot of an earlier version, before this command runs.
    SharePurpose(String, Box<BotCommand>),
}

const BOT_PICTURES: [(&str, UiIcon, u32); 12] = [
    ("bot", UiIcon::Bot, AGENT_WORKING),
    ("rocket", UiIcon::GitPush, AGENT_WAITING),
    ("review", UiIcon::GitCompare, AGENT_DONE),
    ("bug", UiIcon::Code, AGENT_BLOCKED),
    ("test", UiIcon::Check, AGENT_DONE),
    ("docs", UiIcon::Text, AGENT_WORKING),
    ("search", UiIcon::Search, AGENT_WAITING),
    ("shield", UiIcon::Server, ACCENT),
    ("chart", UiIcon::Gauge, AGENT_BLOCKED),
    ("idea", UiIcon::Sparkles, AGENT_WAITING),
    ("owl", UiIcon::Visible, AGENT_WORKING),
    ("pet", UiIcon::User, AGENT_DONE),
];

/// Picture, name and purpose of a ready-made Bot.
const BOT_TEMPLATES: [(&str, &str, &str); 6] = [
    ("review", "Code Reviewer", "Review the changes I point you to. Look for bugs, missing tests and unclear code, and list what matters most first."),
    ("bug", "Bug Investigator", "Reproduce the bug I describe, find its cause and suggest the smallest safe fix before changing anything."),
    ("test", "Test Writer", "Find important behavior without tests and add focused ones that follow the style of the project."),
    ("rocket", "Release Helper", "Summarize what changed since the last release, draft release notes and check that nothing is missing."),
    ("docs", "Docs Keeper", "Compare the documentation with the current code and suggest updates where they no longer match."),
    ("search", "Research Assistant", "Look into the questions I ask, compare options and answer with a short recommendation and its sources."),
];

/// The picture alone, for places that do not show what the Bot does.
pub(super) fn bot_avatar(avatar: Option<&str>, size: f32) -> gpui::Div {
    let (_, glyph, color) = BOT_PICTURES
        .iter()
        .find(|(id, ..)| Some(*id) == avatar)
        .unwrap_or(&BOT_PICTURES[0]);
    div()
        .relative()
        .flex_shrink_0()
        .size(px(size))
        .rounded(px(size * 0.3))
        .bg(gpui::rgba((color << 8) | 0x29))
        .flex()
        .items_center()
        .justify_center()
        .child(icon(*glyph, size * 0.65, *color))
}

fn bot_picture(avatar: Option<&str>, presence: BotPresence) -> gpui::Div {
    let dot = match presence {
        BotPresence::NeedsYou => Some(AGENT_WAITING),
        BotPresence::Working => Some(AGENT_DONE),
        BotPresence::Idle => None,
    };
    bot_avatar(avatar, 20.).when_some(dot, |picture, dot| {
        picture.child(
            div()
                .absolute()
                .right(px(-2.))
                .bottom(px(-2.))
                .size(px(8.))
                .rounded_full()
                .border_1()
                .border_color(rgb(TOOLBAR))
                .bg(rgb(dot)),
        )
    })
}

fn presence_label(presence: BotPresence) -> Option<&'static str> {
    match presence {
        BotPresence::NeedsYou => Some("Needs You"),
        BotPresence::Working => Some("Working"),
        BotPresence::Idle => None,
    }
}

impl NativeManagementPanel {
    pub(super) fn render_bots_mode(&self, wide: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let locale = self.locale;
        let t = |source| bot_text(locale, source);
        let locked = self.bots.busy || !self.bots.ready || !self.current_bots_owner();
        let status = self.bots.error.map(t);
        let mut content = div()
            .id("native-bot-details")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .p_2()
            .flex()
            .flex_col()
            .gap_2()
            .overflow_y_scroll()
            .when_some(status, |pane, status| {
                pane.child(div().text_xs().text_color(rgb(AGENT_WAITING)).child(status))
            });
        let selected = self
            .bots
            .selected_bot
            .as_ref()
            .and_then(|id| self.bots.profiles.iter().find(|bot| &bot.id == id));
        if let Some(question) = &self.bots.confirm {
            content = content.child(self.render_bot_question(question, locked, cx));
        } else if let Some(editor) = &self.bots.editor {
            content = content.child(self.render_bot_editor(editor, locked, cx));
        } else if self.bots.picker.is_some() {
            content = content.child(self.render_worktree_picker(cx));
        } else if let Some(change) = &self.bots.agent_change {
            content = content.child(self.render_agent_change(change, locked, cx));
        } else if let Some(editor) = &self.bots.schedule_editor {
            content = content.child(self.render_schedule_editor(editor, locked, cx));
        } else if let Some(bot) = &self.bots.schedules_of {
            content = content.child(self.render_bot_schedules(bot, locked, cx));
        } else if let Some(bot) = selected {
            content = content.child(self.render_bot_profile(bot, cx));
        } else if self.bots.ready {
            content = content
                .child(
                    div()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(t("Your AI Teammate")),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(t("Give it a job. It remembers what matters.")),
                );
            for (index, (avatar, name, purpose)) in BOT_TEMPLATES.iter().enumerate() {
                content = content.child(
                    div()
                        .id(("bots-template", index))
                        .p_2()
                        .flex()
                        .gap_2()
                        .rounded_md()
                        .border_1()
                        .border_color(rgb(BORDER))
                        .cursor_pointer()
                        .hover(|row| row.bg(rgb(ELEVATED)))
                        .child(bot_picture(Some(avatar), BotPresence::Idle))
                        .child(
                            div()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(div().text_sm().child(t(name)))
                                .child(div().text_xs().text_color(rgb(MUTED)).child(t(purpose))),
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.run_bot_command(BotCommand::Create(Some(index)), cx)
                        })),
                );
            }
        }
        div()
            .id("native-bots-pane")
            .flex_1()
            .min_h_0()
            .flex()
            .when(wide, |pane| pane.flex_row())
            .when(!wide, |pane| pane.flex_col())
            .child(self.render_bot_index(wide, locked, cx))
            .child(content)
    }

    fn render_bot_question(
        &self,
        question: &BotQuestion,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = |source| bot_text(self.locale, source);
        let (title, text, yes, no) = match question {
            BotQuestion::Delete(_) => ("Delete Bot", "The Bot and its schedules are removed and the chats made for it are archived. Chats linked by an earlier version stay in Management Agent. No project files are deleted.", "Delete Bot", "Cancel"),
            BotQuestion::RemoveChat(..) => ("Remove Chat", "The chat is no longer shown under this Bot. It is archived if it was made for this Bot.", "Remove Chat", "Cancel"),
            BotQuestion::DeleteSchedule(_) => ("Delete Schedule", "The task no longer runs on its own. Its chat stays.", "Delete Schedule", "Cancel"),
            BotQuestion::SharePurpose(..) => (
                "Share the Purpose With Its Agent?",
                "This Bot was saved when its purpose was only a local note. Bots now use it as their instructions.",
                "Share",
                "Keep Private",
            ),
        };
        let bot_field = |id: &String, field: fn(&BotProfile) -> &String| {
            let bot = self.bots.profiles.iter().find(|bot| &bot.id == id);
            bot.map(|bot| field(bot).clone())
        };
        let name = match question {
            BotQuestion::Delete(id) => bot_field(id, |bot| &bot.name),
            BotQuestion::RemoveChat(_, chat) => self.bot_chat_title(chat),
            BotQuestion::DeleteSchedule(id) => self
                .bots
                .schedules
                .iter()
                .find(|item| &item.id == id)
                .map(|item| item.name.clone()),
            BotQuestion::SharePurpose(id, _) => bot_field(id, |bot| &bot.purpose),
        };
        let (accept, decline) = (question.clone(), question.clone());
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(t(title)),
            )
            .when_some(name, |card, name| card.child(div().child(name)))
            .child(div().text_xs().text_color(rgb(MUTED)).child(t(text)))
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(
                        bot_button("bots-answer-yes", t(yes), locked).on_click(cx.listener(
                            move |view, _, _, cx| {
                                view.answer_bot_question(accept.clone(), true, cx)
                            },
                        )),
                    )
                    .child(
                        bot_button("bots-answer-no", t(no), self.bots.busy).on_click(cx.listener(
                            move |view, _, _, cx| {
                                view.answer_bot_question(decline.clone(), false, cx)
                            },
                        )),
                    ),
            )
    }

    fn render_bot_editor(
        &self,
        editor: &BotEditor,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = |source| bot_text(self.locale, source);
        let caption = |text| div().text_xs().text_color(rgb(MUTED)).child(t(text));
        let name = editor.name.read(cx).query().trim().encode_utf16().count();
        let invalid =
            name == 0 || name > 80 || editor.purpose.read(cx).query().encode_utf16().count() > 500;
        let mut pictures = div().flex().flex_wrap().gap_1();
        for (id, ..) in BOT_PICTURES {
            pictures = pictures.child(
                div()
                    .id(gpui::SharedString::from(format!("bots-picture-{id}")))
                    .p(px(3.))
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(if editor.avatar == id { ACCENT } else { BORDER }))
                    .cursor_pointer()
                    .child(bot_picture(Some(id), BotPresence::Idle))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if let Some(editor) = view.bots.editor.as_mut() {
                            editor.avatar = id.to_owned();
                        }
                        cx.notify();
                    })),
            );
        }
        let mut agents = div().flex().flex_wrap().gap_1();
        let mut choices = editor.agents.clone().unwrap_or_default();
        if let Some(chosen) = editor.provider.as_ref().filter(|id| !choices.contains(id)) {
            choices.push(chosen.clone());
        }
        for id in choices {
            let label = provider_label(&id).to_owned();
            agents = agents.child(
                bot_button(format!("bots-agent-{id}"), label, false)
                    .selected(editor.provider.as_ref() == Some(&id))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if let Some(editor) = view.bots.editor.as_mut() {
                            editor.provider = Some(id.clone());
                        }
                        cx.notify();
                    })),
            );
        }
        let agent_hint = match &editor.agents {
            None => Some("Checking available Agents…"),
            Some(agents) if agents.is_empty() => {
                Some("No Agent is ready to use. Install and sign in to one first.")
            }
            Some(_) => None,
        };
        let creating = editor.id.is_none();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(t(if creating { "Create Bot" } else { "Edit Bot" })),
            )
            .child(caption("Picture"))
            .child(pictures)
            .child(caption("Bot Name"))
            .child(editor.name.clone())
            .child(caption("Who It Is and What It Does"))
            .child(editor.purpose.clone())
            .child(caption("Agent for New Chats"))
            .child(agents)
            .children(editor.agents.as_ref().and_then(|_| self.missing_agents(cx)))
            .when_some(agent_hint, |form, hint| form.child(caption(hint)))
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(
                        bot_button(
                            "bots-save",
                            t(if creating { "Create Bot" } else { "Save" }),
                            locked || invalid,
                        )
                        .on_click(cx.listener(|view, _, _, cx| view.save_bot(cx))),
                    )
                    .child(
                        bot_button("bots-cancel-edit", t("Cancel"), self.bots.busy).on_click(
                            cx.listener(|view, _, _, cx| {
                                view.bots.editor = None;
                                cx.notify();
                            }),
                        ),
                    ),
            )
    }

    fn render_worktree_picker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = |source| bot_text(self.locale, source);
        let mut choices = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(t("Choose Worktree"))
                    .child(
                        bot_button("bots-close-picker", t("Cancel"), self.bots.busy).on_click(
                            cx.listener(|view, _, _, cx| {
                                view.bots.picker = None;
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(t("A worktree bookmark only changes the view.")),
            );
        let Some((bot, session)) = &self.bots.picker else {
            return choices;
        };
        for catalog in self.bots.catalog.iter() {
            for row in &catalog.workspaces {
                let Some(target) = catalog
                    .workspace_navigation_identity
                    .get(&row.id)
                    .filter(|target| exact_bot_workspace(catalog, target).is_some())
                else {
                    continue;
                };
                let Some(project) = catalog
                    .projects
                    .iter()
                    .find(|project| project.id == row.project_id)
                else {
                    continue;
                };
                let edit = BotEdit::SetWorktree {
                    bot: bot.clone(),
                    session: session.clone(),
                    target: Some(target.clone()),
                };
                choices = choices.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .min_w_0()
                        .child(
                            bot_button(
                                format!("bots-worktree-{}", row.id),
                                format!("{} / {}", project.name, row.name),
                                false,
                            )
                            .on_click(
                                cx.listener(move |view, _, _, cx| view.edit_bot(edit.clone(), cx)),
                            ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .truncate()
                                .child(row.path.to_string_lossy().into_owned()),
                        ),
                );
            }
        }
        choices
    }

    /// Titles come from the Host, which names a chat after its first message.
    fn bot_chat_title(&self, chat: &str) -> Option<String> {
        self.bots
            .sessions
            .iter()
            .find(|row| row.id == chat)
            .map(|row| {
                if row.title == "New session" {
                    bot_text(self.locale, "New Chat")
                } else {
                    row.title.clone()
                }
            })
    }
}

fn bot_button(id: impl Into<gpui::ElementId>, label: String, disabled: bool) -> Button {
    Button::new(id)
        .small()
        .outline()
        .label(label)
        .disabled(disabled)
}
