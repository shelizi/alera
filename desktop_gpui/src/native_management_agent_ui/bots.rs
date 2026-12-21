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
    pub(super) fn render_bots_mode(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let locale = self.locale;
        let t = |source| bot_text(locale, source);
        let locked = self.bots.busy
            || !self.bots.ready
            || !self.current_bots_owner()
            || self.bots.creation.is_some();
        let status = self.bots.error.map(t);
        let mut pane = div()
            .id("native-bots-pane")
            .flex_1()
            .min_h_0()
            .py_1()
            .flex()
            .flex_col()
            .gap_2()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_1()
                    .child(
                        Button::new("bots-new")
                            .small()
                            .outline()
                            .label(t("New Bot"))
                            .disabled(locked)
                            .on_click(cx.listener(|view, _, _, cx| view.begin_bot_edit(None, cx))),
                    )
                    .child(
                        icon_button(
                            "bots-reload",
                            UiIcon::Refresh,
                            &t("Refresh Bots"),
                            self.bots.busy,
                        )
                        .disabled(self.bots.busy || self.bots.creation.is_some())
                        .on_click(cx.listener(|view, _, _, cx| view.refresh_bots(cx))),
                    ),
            )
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
            pane = pane.child(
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
            pane = pane.child(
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
            pane = pane.child(
                bot_button("bots-import", t("Import Classic Bots"), locked).on_click(
                    cx.listener(|view, _, _, cx| view.edit_bot(BotEdit::ImportClassic, cx)),
                ),
            );
        }
        if let Some(picker) = &self.bots.picker {
            pane = pane.child(self.render_bot_picker(picker, cx));
        }
        for bot in self.bots.profiles.iter().filter(|bot| !bot.archived) {
            pane = pane.child(self.render_bot_profile(bot, cx));
        }
        if self.bots.ready && self.bots.profiles.iter().all(|bot| bot.archived) {
            pane = pane.child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(t("No active Bots.")),
            );
        }
        pane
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
                            provider.clone(),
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

    fn render_bot_profile(&self, bot: &BotProfile, cx: &mut Context<Self>) -> impl IntoElement {
        let t = |source| bot_text(self.locale, source);
        let locked = self.bots.busy || !self.current_bots_owner() || self.bots.creation.is_some();
        let id = bot.id.clone();
        let archive = BotEdit::Archive(id.clone());
        let link_bot = id.clone();
        let new_bot = id.clone();
        let mut card = div()
            .id(format!("bot-profile-{id}"))
            .p_2()
            .flex()
            .flex_col()
            .gap_1()
            .border_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .text_sm()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .truncate()
                    .child(bot.name.clone()),
            )
            .when(!bot.purpose.is_empty(), |card| {
                card.child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(bot.purpose.clone()),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(
                        bot_button(format!("bots-edit-{id}"), t("Edit"), locked).on_click(
                            cx.listener(move |view, _, _, cx| {
                                view.begin_bot_edit(Some(id.clone()), cx)
                            }),
                        ),
                    )
                    .child(
                        bot_button(format!("bots-archive-{}", bot.id), t("Archive Bot"), locked)
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.edit_bot(archive.clone(), cx)
                            })),
                    )
                    .child(
                        bot_button(
                            format!("bots-choose-session-{}", bot.id),
                            t("Link Existing Session"),
                            locked,
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.begin_bot_picker(BotPicker::Link(link_bot.clone()), cx)
                        })),
                    )
                    .child(
                        bot_button(
                            format!("bots-new-session-{}", bot.id),
                            t("New Session"),
                            locked,
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.begin_bot_picker(
                                BotPicker::Provider(new_bot.clone(), Vec::new()),
                                cx,
                            )
                        })),
                    ),
            );
        for id in &bot.session_ids {
            let verified = self.bots.sessions.iter().find(|session| &session.id == id);
            let label = verified
                .map(session_label)
                .unwrap_or_else(|| t("Session Not Verified"));
            let (bot_id, open_id, choose_id) = (bot.id.clone(), id.clone(), id.clone());
            let unlink = BotEdit::Unlink {
                bot: bot.id.clone(),
                session: id.clone(),
            };
            let mut row = div()
                .flex()
                .flex_col()
                .gap_1()
                .py_1()
                .border_t_1()
                .border_color(rgb(BORDER))
                .child(
                    bot_button(
                        format!("bots-open-{id}"),
                        label,
                        locked || verified.is_none(),
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if view.current_bots_owner()
                            && valid_session_id(&open_id)
                            && view.bots.sessions.iter().any(|row| row.id == open_id)
                        {
                            view.list_due = true;
                            view.history_due = true;
                            view.select_with_policy(Some(open_id.clone()), true, cx);
                        }
                    })),
                );
            let mut actions = div()
                .flex()
                .gap_1()
                .flex_wrap()
                .child(
                    bot_button(
                        format!("bots-save-target-{id}"),
                        t("Choose Worktree"),
                        locked || verified.is_none(),
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.begin_bot_picker(
                            BotPicker::Worktree(bot_id.clone(), choose_id.clone()),
                            cx,
                        )
                    })),
                )
                .child(
                    bot_button(format!("bots-unlink-{id}"), t("Unlink"), locked).on_click(
                        cx.listener(move |view, _, _, cx| view.edit_bot(unlink.clone(), cx)),
                    ),
                );
            if let Some(target) = bot.worktrees_by_session.get(id).cloned() {
                let clear = BotEdit::SetWorktree {
                    bot: bot.id.clone(),
                    session: id.clone(),
                    target: None,
                };
                actions = actions
                    .child(
                        bot_button(
                            format!("bots-follow-target-{id}"),
                            t("Go to Worktree"),
                            locked || verified.is_none(),
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.go_to_bot_worktree(target.clone(), cx)
                        })),
                    )
                    .child(
                        bot_button(
                            format!("bots-clear-target-{id}"),
                            t("Clear Worktree"),
                            locked,
                        )
                        .on_click(
                            cx.listener(move |view, _, _, cx| view.edit_bot(clear.clone(), cx)),
                        ),
                    );
            }
            row = row.child(actions);
            card = card.child(row);
        }
        card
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
