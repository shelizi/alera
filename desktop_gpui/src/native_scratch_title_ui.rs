//! Native scratch title editing uses the Host-owned workspace Tab.
use super::*;
use alera_gpui_desktop::host_tab_pins::valid_host_title;

impl Workbench {
    pub(super) fn can_change_scratch_title(
        &self,
        id: &WorkbenchTabIdentity,
        cx: &App,
    ) -> bool {
        let WorkbenchTabIdentity::Editor {
            editor_epoch,
            instance,
        } = id
        else {
            return false;
        };
        *editor_epoch == self.editor_epoch
            && self
                .editor_for_instance(*instance, cx)
                .is_some_and(|(_, editor)| {
                    editor.read(cx).scratch_title_for_instance(*instance).is_some()
                })
    }

    pub(super) fn request_scratch_title_change(
        &mut self,
        editor_epoch: u64,
        instance: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let identity = WorkbenchTabIdentity::Editor {
            editor_epoch,
            instance,
        };
        if !self.can_change_scratch_title(&identity, cx) {
            return;
        }
        let Some((_, editor)) = self.editor_for_instance(instance, cx) else {
            return;
        };
        let Some(observed) = editor.read(cx).scratch_title_for_instance(instance) else {
            return;
        };
        let generation = self.workspace_generation;
        let owner = cx.entity().downgrade();
        let locale = self.settings_menu_locale;
        let input = cx.new(|cx| {
            let mut input = QuickOpenInput::with_placeholder(tr(locale, "Scratch Title"), cx);
            input.set_query(&observed, cx);
            input
        });
        let first_focus = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first_focus.replace(false) {
                window.focus(&input.read(cx).focus_handle(cx), cx);
            }
            let owner = owner.clone();
            let confirm_input = input.clone();
            let observed = observed.clone();
            let submit = std::rc::Rc::new(move |cx: &mut App| {
                if confirm_input.read(cx).composing() {
                    return false;
                }
                let title = confirm_input.read(cx).query().trim().to_owned();
                if !valid_host_title(&title) {
                    return false;
                }
                owner
                    .update(cx, |view, cx| {
                        view.change_scratch_title(
                            generation,
                            editor_epoch,
                            instance,
                            observed.clone(),
                            title,
                            cx,
                        )
                    })
                    .unwrap_or(false)
            });
            let keyboard_submit = submit.clone();
            dialog
                .title(tr(locale, "Change Scratch Title"))
                .w(px(440.0))
                .centered()
                .on_ok(move |_, _, cx| keyboard_submit(cx))
                .footer(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            native_components::action_button(
                                "cancel-scratch-title",
                                tr(locale, "Cancel"),
                                false,
                                false,
                            )
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            native_components::action_button(
                                "confirm-scratch-title",
                                tr(locale, "Change Title"),
                                true,
                                false,
                            )
                            .on_click(move |_, window, cx| {
                                if submit(cx) {
                                    window.close_dialog(cx);
                                }
                            }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().text_sm().child(tr(locale, "Scratch Title")))
                        .child(input.clone()),
                )
        });
    }

    fn change_scratch_title(
        &mut self,
        generation: u64,
        editor_epoch: u64,
        instance: u64,
        observed: String,
        title: String,
        cx: &mut Context<Self>,
    ) -> bool {
        let identity = WorkbenchTabIdentity::Editor {
            editor_epoch,
            instance,
        };
        if self.workspace_generation != generation
            || editor_epoch != self.editor_epoch
            || !self.mixed_tab_is_current(&identity, cx)
        {
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Tab changed; action cancelled",
            ));
            cx.notify();
            return true;
        }
        let Some((_, editor)) = self.editor_for_instance(instance, cx) else {
            return true;
        };
        if editor
            .read(cx)
            .scratch_title_for_instance(instance)
            .as_deref()
            != Some(observed.as_str())
        {
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Tab title changed; reopen the dialog",
            ));
            cx.notify();
            return true;
        }
        match editor.update(cx, |editor, cx| editor.rename_scratch(instance, &title, cx)) {
            Ok(Ok(())) => {
                self.sync_mixed_tabs(cx);
                self.model.set_success_status(tr(
                    self.settings_menu_locale,
                    "Scratch tab title changed",
                ));
                cx.notify();
                true
            }
            Ok(Err(_)) | Err(_) => {
                self.model.set_error_status(tr(
                    self.settings_menu_locale,
                    "Scratch title unavailable; refresh and retry",
                ));
                cx.notify();
                false
            }
        }
    }
}
