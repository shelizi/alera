//! Native title editing is backed by Classic's existing RuntimeStore owner.
use super::*;
use alera_gpui_desktop::host_tab_pins::valid_host_title;

impl Workbench {
    pub(super) fn host_title_snapshot(
        &self,
        target: &TerminalTabContextTarget,
    ) -> Option<&HostTabPinSnapshot> {
        self.host_pin_snapshots
            .get(&(target.workspace_id().to_owned(), target.tab_id().to_owned()))
            .filter(|snapshot| snapshot.matches_target(target) && snapshot.title.is_some())
    }

    pub(super) fn can_change_host_title(&self, id: &WorkbenchTabIdentity) -> bool {
        matches!(id, WorkbenchTabIdentity::Host(target)
            if self.terminals.context_target_is_live(target)
                && self.host_title_snapshot(target).is_some()
                && self.runtime_bridge.is_some() && !self.host_pins_busy)
    }

    /// Update the strip's title projection without reconciling or moving tabs,
    /// changing focus, reopening the Editor, or touching the PTY.
    pub(super) fn refresh_mixed_host_titles(&mut self) {
        for (index, tab) in self.terminals.tabs.iter().enumerate() {
            let Some(target) = self.terminals.context_target_at(index) else {
                continue;
            };
            let title = self
                .host_title_snapshot(&target)
                .and_then(|snapshot| snapshot.title.as_deref())
                .unwrap_or(&tab.title)
                .to_owned();
            self.mixed_tabs
                .set_title(&WorkbenchTabIdentity::Host(target), title);
        }
    }

    pub(super) fn request_host_title_change(
        &mut self,
        id: &WorkbenchTabIdentity,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let WorkbenchTabIdentity::Host(target) = id else {
            return;
        };
        if !self.can_change_host_title(id) {
            self.model.set_status(tr(
                self.settings_menu_locale,
                "Host title unavailable; refresh and retry",
            ));
            self.refresh_host_tab_pins(cx);
            cx.notify();
            return;
        }
        let Some(observed) = self.host_title_snapshot(target).cloned() else {
            return;
        };
        let target = target.clone();
        let generation = self.workspace_generation;
        let owner = cx.entity().downgrade();
        let locale = self.settings_menu_locale;
        let input = cx.new(|cx| {
            let mut input = QuickOpenInput::with_placeholder(tr(locale, "Terminal Title"), cx);
            input.set_query(observed.title.as_deref().unwrap_or_default(), cx);
            input
        });
        let first_focus = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first_focus.replace(false) {
                window.focus(&input.read(cx).focus_handle(cx), cx);
            }
            let owner = owner.clone();
            let target = target.clone();
            let observed = observed.clone();
            let confirm_input = input.clone();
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
                        view.change_host_title(
                            generation,
                            target.clone(),
                            observed.clone(),
                            title,
                            cx,
                        )
                    })
                    .unwrap_or(false)
            });
            let keyboard_submit = submit.clone();
            dialog
                .title(tr(locale, "Change Terminal Title"))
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
                                "cancel-host-title",
                                tr(locale, "Cancel"),
                                false,
                                false,
                            )
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            native_components::action_button(
                                "confirm-host-title",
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
                        .child(div().text_sm().child(tr(locale, "Terminal Title")))
                        .child(input.clone()),
                )
        });
    }

    fn change_host_title(
        &mut self,
        generation: u64,
        target: TerminalTabContextTarget,
        observed: HostTabPinSnapshot,
        title: String,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.workspace_generation != generation
            || !self.terminals.context_target_is_live(&target)
            || !self
                .mixed_tabs
                .contains(&WorkbenchTabIdentity::Host(target.clone()))
            || !observed.matches_target(&target)
        {
            self.model.set_status(tr(
                self.settings_menu_locale,
                "Tab changed; action cancelled",
            ));
            cx.notify();
            return true;
        }
        if self.host_pins_busy || self.host_pins_loading {
            self.model.set_status(tr(
                self.settings_menu_locale,
                "Host title unavailable; refresh and retry",
            ));
            cx.notify();
            return false;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            return false;
        };
        self.host_pins_busy = true;
        self.host_pins_request = self.host_pins_request.wrapping_add(1);
        let ticket = self.host_pins_request;
        let target_for_rpc = target.clone();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    // Other metadata may advance updatedAt. Read the latest revision,
                    // but never overwrite a title changed since the dialog opened.
                    let current = bridge
                        .host_tab_pin_list(&observed.workspace_id)?
                        .into_iter()
                        .find(|snapshot| snapshot.matches_target(&target_for_rpc))
                        .ok_or_else(|| std::io::Error::other("Original Host Tab was replaced"))?;
                    if current.title != observed.title
                        || current.manual_title != observed.manual_title
                    {
                        return Err(std::io::Error::other(
                            "Host title changed; reopen the dialog",
                        ));
                    }
                    bridge.host_tab_title_compare_and_set(&current, &title)
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.host_pins_request != ticket {
                    return;
                }
                view.host_pins_busy = false;
                match result {
                    Ok(snapshot)
                        if view.terminals.context_target_is_live(&target)
                            && snapshot.matches_target(&target) =>
                    {
                        view.host_pin_snapshots.insert(
                            (snapshot.workspace_id.clone(), snapshot.id.clone()),
                            snapshot,
                        );
                        view.refresh_mixed_host_titles();
                        view.model
                            .set_status(tr(view.settings_menu_locale, "Terminal title changed"));
                    }
                    _ => view.model.set_status(tr(
                        view.settings_menu_locale,
                        "Host title unavailable; refresh and retry",
                    )),
                }
                // Re-read other Classic/Host changes; no optimistic local title.
                view.refresh_host_tab_pins(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
        true
    }
}
