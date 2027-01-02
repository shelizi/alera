//! The settings of the Bots and of the lead, in one dialog above the window
//! like in Classic.
use super::*;
use gpui::FocusHandle;

const WIDTH: f32 = 560.;
const QUESTION_WIDTH: f32 = 420.;
const PEEK_WIDTH: f32 = 680.;
/// Title, buttons and the space around the dialog.
const FRAME_HEIGHT: f32 = 220.;

/// Repaints the window, which owns the dialog, when a form opens or closes.
pub(in crate::native_management_agent_ui) fn follow_bot_forms(
    panel: &Entity<NativeManagementPanel>,
    cx: &mut Context<crate::Workbench>,
) {
    let mut open = false;
    cx.observe(panel, move |view, panel, cx| {
        let next = panel.read(cx).bot_form_open();
        if next != open {
            open = next;
            if open {
                // Its form belongs to the main window.
                view.bring_main_window_forward(cx);
            }
            cx.notify();
        }
    })
    .detach();
}

impl crate::Workbench {
    pub(crate) fn sync_bot_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let has_form = |panel: &Entity<NativeManagementPanel>| panel.read(cx).bot_form_open();
        let shown = self.bot_tabs.dialog.clone();
        let page = self
            .bot_chat_shown()
            .then(|| self.bot_chat_page())
            .flatten();
        let mut panels = self.management_panel.clone().into_iter().chain(page);
        let next = panels.find(has_form);
        if next == shown {
            return;
        }
        self.bot_tabs.dialog = next.clone();
        let owner = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            if shown.is_some() {
                window.close_dialog(cx);
            }
            let Some(panel) = next else {
                return;
            };
            let body = cx.new(|cx| BotDialogBody::new(panel.clone(), cx));
            window.open_dialog(cx, move |dialog, _, cx| {
                let (panel, owner) = (panel.clone(), owner.clone());
                dialog
                    .font_family("Inter")
                    .w(px(panel.read(cx).bot_form_width()))
                    .p(px(20.))
                    .centered()
                    .close_button(false)
                    .overlay_closable(true)
                    .on_ok(|_, _, _| false)
                    .on_cancel(move |_, _, cx| {
                        let closed = panel.update(cx, |panel, cx| {
                            panel.dismiss_bot_form(cx);
                            !panel.bot_form_open()
                        });
                        if closed {
                            let _ = owner.update(cx, |view, _| view.bot_tabs.dialog = None);
                        }
                        closed
                    })
                    .child(body.clone())
            });
        });
    }
}

pub(in crate::native_management_agent_ui) struct BotDialogBody {
    panel: Entity<NativeManagementPanel>,
    focus: FocusHandle,
    /// The form that got the focus, by its first field.
    focused: Option<Option<gpui::EntityId>>,
}

impl BotDialogBody {
    pub(in crate::native_management_agent_ui) fn new(
        panel: Entity<NativeManagementPanel>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&panel, |_, _, cx| cx.notify()).detach();
        Self {
            panel,
            focus: cx.focus_handle(),
            focused: None,
        }
    }
}

impl Render for BotDialogBody {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let field = self.panel.read(cx).bot_form_field();
        let form = field.as_ref().map(Entity::entity_id);
        if self.focused != Some(form) {
            self.focused = Some(form);
            // Without a field, Escape still has to reach the dialog.
            let focus = field.map_or(self.focus.clone(), |field| field.read(cx).focus_handle(cx));
            window.focus(&focus, cx);
        }
        if let Some(next) = self.panel.read(cx).check_with_focus(window, cx) {
            let panel = self.panel.clone();
            // Saving changes what is being drawn.
            window.defer(cx, move |_, cx| {
                panel.update(cx, |panel, cx| panel.write_check(next, cx));
            });
        }
        let height = (f32::from(window.viewport_size().height) - FRAME_HEIGHT).max(120.);
        let form = self
            .panel
            .update(cx, |panel, cx| panel.render_bot_form(height, cx));
        div().track_focus(&self.focus).child(form)
    }
}

impl NativeManagementPanel {
    fn detailed_bot(&self) -> Option<&BotProfile> {
        let Some(BotDetails::Of(id)) = &self.bots.details else {
            return None;
        };
        self.bots.profiles.iter().find(|bot| &bot.id == id)
    }

    pub(in crate::native_management_agent_ui) fn bot_form_open(&self) -> bool {
        let bots = &self.bots;
        self.rooms.peek.is_some()
            || self.rooms.checks.is_some()
            || self.rooms.lead_form.is_some()
            || bots.confirm.is_some()
            || bots.editor.is_some()
            || bots.picker.is_some()
            || bots.agent_change.is_some()
            || bots.schedule_editor.is_some()
            || bots.schedules_of.is_some()
            || matches!(bots.details, Some(BotDetails::Templates))
            || self.detailed_bot().is_some()
    }

    /// The standing rules cover the lead's settings, which stay as typed.
    fn rules_on_top(&self) -> bool {
        self.rooms.checks.is_none()
            && self.rooms.lead_form.is_some()
            && self.rooms.standing_rules.is_some()
    }

    /// The page of a dispatch order, likewise above the lead's settings.
    fn order_on_top(&self) -> Option<bool> {
        let open = self.rooms.checks.is_none() && self.rooms.lead_form.is_some();
        self.rooms.order_page.filter(|_| open)
    }

    fn bot_form_width(&self) -> f32 {
        if self.peek_on_top() {
            return PEEK_WIDTH;
        }
        if self.rules_on_top() || self.order_on_top().is_some() {
            return PEEK_WIDTH;
        }
        let room = self.rooms.checks.is_some() || self.rooms.lead_form.is_some();
        if !room && self.bots.confirm.is_some() {
            QUESTION_WIDTH
        } else {
            WIDTH
        }
    }

    fn bot_form_field(&self) -> Option<Entity<QuickOpenInput>> {
        let bots = &self.bots;
        if self.rooms.checks.is_some() || self.peek_on_top() {
            return None;
        }
        if let (true, Some(view)) = (self.rules_on_top(), &self.rooms.standing_rules) {
            return Some(view.search.clone());
        }
        if self.order_on_top().is_some() {
            return None;
        }
        if let Some(form) = &self.rooms.lead_form {
            return Some(form.instructions.clone());
        }
        if bots.confirm.is_some() {
            return None;
        }
        let editor = bots.editor.as_ref().map(|editor| &editor.name);
        let schedule = bots.schedule_editor.as_ref().map(|editor| &editor.name);
        editor.or(schedule).cloned()
    }

    /// Looking up what can be chosen may be abandoned, a change may not.
    fn bot_form_locked(&self) -> bool {
        if self.rooms.checks.is_some() || self.peek_on_top() || self.rules_on_top() {
            return false;
        }
        if self.rooms.lead_form.is_some() {
            return self.rooms.busy;
        }
        let bots = &self.bots;
        let loading = bots.confirm.is_none()
            && (bots.editor.as_ref().is_some_and(|e| e.agents.is_none())
                || bots
                    .agent_change
                    .as_ref()
                    .is_some_and(|c| c.agents.is_none())
                || bots.picker.is_some() && bots.catalog.is_none());
        bots.busy && !loading
    }

    /// Closes the topmost form. Nothing is decided for a question.
    pub(in crate::native_management_agent_ui) fn dismiss_bot_form(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if self.bot_form_locked() {
            return;
        }
        if self.peek_on_top() {
            return self.close_peek(cx);
        }
        if self.rooms.checks.is_some() {
            return self.close_checks(cx);
        }
        if self.rules_on_top() {
            return self.close_standing_rules(cx);
        }
        if self.order_on_top().is_some() {
            self.rooms.order_page = None;
            return cx.notify();
        }
        if self.rooms.lead_form.is_some() {
            return self.toggle_lead_form(cx);
        }
        self.bots.error = None;
        if self.bots.confirm.take().is_none() && self.bots.schedule_editor.take().is_none() {
            self.close_bot_forms();
        }
        cx.notify();
    }

    fn bot_form_title(&self) -> String {
        let t = |source| bot_text(self.locale, source);
        let bots = &self.bots;
        if self.peek_on_top() {
            return self.peek_title();
        }
        if self.rooms.checks.is_some() {
            return self.t("Automatic Checks");
        }
        if self.rules_on_top() {
            return self.t("Standing Rules");
        }
        if let Some(lead) = self.order_on_top() {
            return self.t(if lead {
                "Lead Agent Order"
            } else {
                "Dispatch Order"
            });
        }
        if self.rooms.lead_form.is_some() {
            return self.t("Lead Settings");
        }
        t(if let Some(question) = &bots.confirm {
            match question {
                BotQuestion::Delete(_) => "Delete Bot",
                BotQuestion::RemoveChat(..) => "Remove Chat",
                BotQuestion::DeleteSchedule(_) => "Delete Schedule",
                BotQuestion::SharePurpose(..) => "Share the Purpose With Its Agent?",
            }
        } else if let Some(editor) = &bots.editor {
            if editor.id.is_none() {
                "New Bot"
            } else {
                "Edit Bot"
            }
        } else if bots.picker.is_some() {
            "Choose Worktree"
        } else if bots.agent_change.is_some() {
            "Change Agent"
        } else if let Some(editor) = &bots.schedule_editor {
            if editor.creating {
                "New Schedule"
            } else {
                "Edit Schedule"
            }
        } else if let Some(id) = &bots.schedules_of {
            let bot = bots.profiles.iter().find(|bot| &bot.id == id);
            let name = bot.map(|bot| bot.name.as_str()).unwrap_or_default();
            return format!("{} · {name}", t("Schedules"));
        } else if self.detailed_bot().is_some() {
            "Bot Details"
        } else {
            "Browse Templates"
        })
    }

    fn bot_form_buttons(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let t = |source| bot_text(self.locale, source);
        let bots = &self.bots;
        let locked = bots.busy || !bots.ready || !self.current_bots_owner();
        let row = div().flex().justify_end().gap_2();
        let cancel = bot_button("bots-form-cancel", t("Cancel"), self.bot_form_locked())
            .on_click(cx.listener(|view, _, _, cx| view.dismiss_bot_form(cx)));
        if self.peek_on_top() {
            return self.peek_buttons(row, cx);
        }
        if self.rooms.checks.is_some() {
            let close = bot_button("management-checks-close", self.t("Close"), false).primary();
            return Some(row.child(close.on_click(cx.listener(|view, _, _, cx| {
                view.dismiss_bot_form(cx);
            }))));
        }
        if self.rules_on_top() || self.order_on_top().is_some() {
            let back = bot_button("management-rules-back", self.t("Back"), false);
            return Some(row.child(back.on_click(cx.listener(|view, _, _, cx| {
                view.dismiss_bot_form(cx);
            }))));
        }
        if self.rooms.lead_form.is_some() {
            let can_save = !self.rooms.busy && self.lead_request(cx).is_some();
            return Some(
                row.child(cancel).child(
                    bot_button("management-lead-save", self.t("Save"), !can_save)
                        .primary()
                        .on_click(cx.listener(|view, _, _, cx| view.save_lead(cx))),
                ),
            );
        }
        if let Some(question) = &bots.confirm {
            let yes = match question {
                BotQuestion::Delete(_) => "Delete Bot",
                BotQuestion::RemoveChat(..) => "Remove Chat",
                BotQuestion::DeleteSchedule(_) => "Delete Schedule",
                BotQuestion::SharePurpose(..) => "Share",
            };
            let accept = question.clone();
            let accept = bot_button("bots-answer-yes", t(yes), locked).on_click(cx.listener(
                move |view, _, _, cx| view.answer_bot_question(accept.clone(), true, cx),
            ));
            return Some(if matches!(question, BotQuestion::SharePurpose(..)) {
                let decline = question.clone();
                row.child(
                    bot_button("bots-answer-no", t("Keep Private"), locked).on_click(cx.listener(
                        move |view, _, _, cx| view.answer_bot_question(decline.clone(), false, cx),
                    )),
                )
                .child(accept.primary())
            } else {
                row.child(cancel).child(accept.danger())
            });
        }
        if let Some(editor) = &bots.editor {
            let label = if editor.id.is_none() {
                "Create Bot"
            } else {
                "Save"
            };
            let invalid = !self.bot_editor_valid(editor, cx);
            return Some(
                row.child(cancel).child(
                    bot_button("bots-save", t(label), locked || invalid)
                        .primary()
                        .on_click(cx.listener(|view, _, _, cx| view.save_bot(cx))),
                ),
            );
        }
        if bots.picker.is_some() || bots.agent_change.is_some() {
            return Some(row.child(cancel));
        }
        bots.schedule_editor.is_some().then(|| {
            row.child(cancel).child(
                bot_button("bots-save-schedule", t("Save"), locked)
                    .primary()
                    .on_click(cx.listener(|view, _, _, cx| view.save_bot_schedule(cx))),
            )
        })
    }

    fn render_bot_form(&self, height: f32, cx: &mut Context<Self>) -> gpui::Div {
        let bots = &self.bots;
        let locked = bots.busy || !bots.ready || !self.current_bots_owner();
        let content = if self.peek_on_top() {
            self.peek_view(cx)
        } else if let Some(form) = &self.rooms.checks {
            self.checks_view(form, cx).into_any_element()
        } else if let (true, Some(view)) = (self.rules_on_top(), &self.rooms.standing_rules) {
            self.standing_rules_view(view, cx).into_any_element()
        } else if let (Some(lead), Some(form)) = (self.order_on_top(), &self.rooms.lead_form) {
            self.order_page_view(form, lead, cx).into_any_element()
        } else if let Some(form) = &self.rooms.lead_form {
            self.lead_form_view(form, cx).into_any_element()
        } else if let Some(question) = &bots.confirm {
            self.render_bot_question(question).into_any_element()
        } else if let Some(editor) = &bots.editor {
            self.render_bot_editor(editor, cx).into_any_element()
        } else if bots.picker.is_some() {
            self.render_worktree_picker(cx).into_any_element()
        } else if let Some(change) = &bots.agent_change {
            self.render_agent_change(change, locked, cx)
                .into_any_element()
        } else if let Some(editor) = &bots.schedule_editor {
            self.render_schedule_editor(editor, cx).into_any_element()
        } else if let Some(bot) = &bots.schedules_of {
            self.render_bot_schedules(bot, locked, cx)
                .into_any_element()
        } else if let Some(bot) = self.detailed_bot() {
            self.render_bot_profile(bot, cx).into_any_element()
        } else {
            self.render_bot_templates(cx).into_any_element()
        };
        let error = if self.peek_on_top() {
            self.rooms.error.map(|error| match &self.rooms.reason {
                Some((of, reason)) if *of == error => self.t(reason),
                _ => self.t(error),
            })
        } else if self.rooms.checks.is_some() || self.rooms.lead_form.is_some() {
            self.rooms.error.map(|error| self.t(error))
        } else {
            bots.error.map(|error| bot_text(self.locale, error))
        };
        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(self.bot_form_title()),
            )
            .child(
                icon_button("bots-form-close", UiIcon::Close, &self.t("Close"), false)
                    .disabled(self.bot_form_locked())
                    .on_click(cx.listener(|view, _, _, cx| view.dismiss_bot_form(cx))),
            );
        div()
            .flex()
            .flex_col()
            .gap_3()
            .text_sm()
            .text_color(rgb(TEXT))
            .child(header)
            .child(
                div()
                    .id("bots-form-content")
                    .max_h(px(height))
                    .overflow_y_scroll()
                    .child(content),
            )
            .when_some(error, |form, error| {
                form.child(div().text_xs().text_color(rgb(AGENT_WAITING)).child(error))
            })
            .children(self.bot_form_buttons(cx))
            .children(self.file_menu(true))
    }
}
