//! Bot profiles in the existing management dock; the Host owns execution.
use super::*;
use alera_gpui_desktop::management_bots::{
    exact_bot_workspace, valid_session_id, BotEdit, BotProfile, BotSession,
};
use alera_gpui_desktop::management_runtime_bridge::ManagementRelay;

pub(super) struct BotWorktreeNavigation(pub(super) PathBuf);
impl gpui::EventEmitter<BotWorktreeNavigation> for NativeManagementPanel {}
#[path = "bots_actions.rs"]
mod actions;
#[path = "bots_index.rs"]
mod index;
#[path = "bots_profile.rs"]
mod profile;
#[path = "bots_sidebar.rs"]
mod sidebar;
#[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
#[path = "bots_smoke.rs"]
mod smoke;
#[path = "bots_strings.rs"]
mod strings;
pub(super) use strings::bot_text;

#[derive(Default)]
pub(super) struct NativeBots {
    pub(super) bridge: Option<RuntimeCliBridge>,
    busy: bool,
    ready: bool,
    owner: Option<ManagementRelay>,
    profiles: Vec<BotProfile>,
    selected_bot: Option<String>,
    show_archived: bool,
    sessions: Vec<BotSession>,
    catalog: Option<RuntimeCatalog>,
    can_import: bool,
    error: Option<&'static str>,
    editor: Option<BotEditor>,
    picker: Option<BotPicker>,
    creation: Option<BotCreation>,
}

struct BotEditor {
    id: Option<String>,
    name: Entity<QuickOpenInput>,
    purpose: Entity<QuickOpenInput>,
}
enum BotPicker {
    Link(String),
    Worktree(String, String),
    Provider(String, Vec<String>),
}
#[derive(Clone)]
struct BotCreation {
    bot: String,
    session: String,
    provider: String,
}

impl NativeManagementPanel {
    pub(super) fn render_bots_mode(&self, wide: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let locale = self.locale;
        let t = |source| bot_text(locale, source);
        let locked = self.bots.busy
            || !self.bots.ready
            || !self.current_bots_owner()
            || self.bots.creation.is_some();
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
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(t("A worktree bookmark only changes the view.")),
            )
            .when_some(status, |pane, status| {
                pane.child(div().text_xs().child(status))
            });
        if let Some(pending) = &self.bots.creation {
            let (bot, provider) = (pending.bot.clone(), pending.provider.clone());
            content = content.child(
                div()
                    .flex()
                    .gap_1()
                    .flex_wrap()
                    .child(
                        bot_button("bots-retry-create", t("Retry"), self.bots.busy).on_click(
                            cx.listener(move |view, _, _, cx| {
                                view.create_bot_session(bot.clone(), provider.clone(), cx)
                            }),
                        ),
                    )
                    .child(
                        bot_button("bots-abandon-create", t("Cancel"), self.bots.busy).on_click(
                            cx.listener(|view, _, _, cx| {
                                view.bots.creation = None;
                                view.bots.picker = None;
                                view.refresh_bots(cx);
                            }),
                        ),
                    ),
            );
        }
        if let Some(editor) = &self.bots.editor {
            let (name, purpose, id) = (
                editor.name.clone(),
                editor.purpose.clone(),
                editor.id.clone(),
            );
            let invalid = name.read(cx).query().trim().is_empty()
                || name.read(cx).query().trim().encode_utf16().count() > 80
                || purpose.read(cx).query().encode_utf16().count() > 500;
            content = content.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(name.clone())
                    .child(purpose.clone())
                    .child(
                        div()
                            .flex()
                            .gap_1()
                            .child(
                                bot_button("bots-save", t("Save"), locked || invalid).on_click(
                                    cx.listener(move |view, _, _, cx| {
                                        let name = name.read(cx).query().to_owned();
                                        let purpose = purpose.read(cx).query().to_owned();
                                        view.edit_bot(
                                            BotEdit::Upsert {
                                                id: id.clone(),
                                                name,
                                                purpose,
                                            },
                                            cx,
                                        );
                                    }),
                                ),
                            )
                            .child(
                                bot_button("bots-cancel-edit", t("Cancel"), self.bots.busy)
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.bots.editor = None;
                                        cx.notify();
                                    })),
                            ),
                    ),
            );
        }
        if self.bots.can_import && self.bots.profiles.is_empty() {
            content = content.child(
                bot_button("bots-import", t("Import Classic Bots"), locked).on_click(
                    cx.listener(|view, _, _, cx| view.edit_bot(BotEdit::ImportClassic, cx)),
                ),
            );
        }
        if let Some(picker) = &self.bots.picker {
            content = content.child(self.render_bot_picker(picker, cx));
        }
        if let Some(bot) = self.bots.selected_bot.as_ref().and_then(|id| {
            self.bots
                .profiles
                .iter()
                .find(|bot| &bot.id == id && (self.bots.show_archived || !bot.archived))
        }) {
            content = content.child(self.render_bot_profile(bot, cx));
        } else if self.bots.ready && self.bots.editor.is_none() && self.bots.picker.is_none() {
            content = content.child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(t("Choose a Bot to see its sessions.")),
            );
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

    fn render_bot_picker(&self, picker: &BotPicker, cx: &mut Context<Self>) -> impl IntoElement {
        let t = |source| bot_text(self.locale, source);
        let mut choices = div()
            .flex()
            .flex_col()
            .gap_1()
            .p_1()
            .border_1()
            .border_color(rgb(BORDER))
            .child(
                bot_button(
                    "bots-close-picker",
                    t("Close Picker"),
                    self.bots.busy || self.bots.creation.is_some(),
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    view.bots.picker = None;
                    cx.notify();
                })),
            );
        if self.bots.busy {
            return choices;
        }
        match picker {
            BotPicker::Link(bot) => {
                choices = choices.child(div().text_xs().child(t("Link Existing Session")));
                for session in self.bots.sessions.iter().filter(|row| {
                    !self
                        .bots
                        .profiles
                        .iter()
                        .any(|profile| profile.session_ids.contains(&row.id))
                }) {
                    let edit = BotEdit::Link {
                        bot: bot.clone(),
                        session: session.id.clone(),
                    };
                    choices = choices.child(
                        bot_button(
                            format!("bots-link-{}", session.id),
                            session_label(session),
                            false,
                        )
                        .on_click(
                            cx.listener(move |view, _, _, cx| view.edit_bot(edit.clone(), cx)),
                        ),
                    );
                }
            }
            BotPicker::Worktree(bot, session) => {
                choices = choices.child(div().text_xs().child(t("Choose Worktree")));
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
                                    .on_click(cx.listener(
                                        move |view, _, _, cx| view.edit_bot(edit.clone(), cx),
                                    )),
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
            }
            BotPicker::Provider(bot, providers) => {
                choices = choices.child(div().text_xs().child(t("Create Stopped Session")));
                for provider in providers {
                    let (bot, provider) = (bot.clone(), provider.clone());
                    choices = choices.child(
                        bot_button(
                            format!("bots-provider-{provider}"),
                            provider_label(&provider).to_owned(),
                            self.bots.creation.is_some(),
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.create_bot_session(bot.clone(), provider.clone(), cx)
                        })),
                    );
                }
            }
        }
        choices
    }
}

fn bot_button(id: impl Into<gpui::ElementId>, label: String, disabled: bool) -> Button {
    Button::new(id)
        .small()
        .outline()
        .label(label)
        .disabled(disabled)
}

fn session_label(session: &BotSession) -> String {
    // A short identity also separates identically named management sessions.
    format!("{} ({})", session.title, &session.id[..8])
}
