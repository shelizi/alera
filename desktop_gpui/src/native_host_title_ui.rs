//! Native title editing is backed by Classic's existing RuntimeStore owner.
use super::*;
use alera_gpui_desktop::host_tab_pins::valid_host_title;
use alera_gpui_desktop::terminal_tab_title::shown_terminal_title;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};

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

    /// A title the user typed stays as it is. Any other one that is the path
    /// of a program is shown by its file name.
    pub(super) fn shown_tab_title(
        &self,
        target: &TerminalTabContextTarget,
        stored: &str,
    ) -> String {
        let snapshot = self.host_title_snapshot(target);
        let title = snapshot
            .and_then(|snapshot| snapshot.title.as_deref())
            .unwrap_or(stored);
        if snapshot.is_some_and(|snapshot| snapshot.manual_title) {
            title.to_owned()
        } else {
            shown_terminal_title(title).to_owned()
        }
    }

    /// Update the strip's title projection without reconciling or moving tabs,
    /// changing focus, reopening the Editor, or touching the PTY.
    pub(super) fn refresh_mixed_host_titles(&mut self) {
        for (index, tab) in self.terminals.tabs.iter().enumerate() {
            let Some(target) = self.terminals.context_target_at(index) else {
                continue;
            };
            let title = self.shown_tab_title(&target, &tab.title);
            self.mixed_tabs
                .set_title(&WorkbenchTabIdentity::Host(target), title);
        }
    }

    /// Sidebar Agents may belong to another workspace and need not be
    /// attached to a native pane. Verify the same exact live Host triple.
    pub(super) fn agent_title_snapshot(
        &self,
        handle: &str,
        workspace: &str,
        tab: &str,
    ) -> Option<&HostTabPinSnapshot> {
        if self.terminals.session_list_is_stale() {
            return None;
        }
        let session = self.terminals.sessions.iter().find(|session| {
            session.running
                && session.handle == handle
                && session.workspace_id == workspace
                && session.tab_id == tab
                && session.agent_type.is_some()
        })?;
        self.host_pin_snapshots
            .get(&(workspace.to_owned(), tab.to_owned()))
            .filter(|snapshot| {
                snapshot.matches_session(session) && snapshot.title_generation.is_some()
            })
    }

    pub(super) fn agent_title_for_tab(
        &self,
        id: &WorkbenchTabIdentity,
    ) -> Option<&HostTabPinSnapshot> {
        let WorkbenchTabIdentity::Host(target) = id else {
            return None;
        };
        if !self.terminals.context_target_is_live(target) {
            return None;
        }
        self.agent_title_snapshot(&target.handle, target.workspace_id(), target.tab_id())
    }

    pub(super) fn can_generate_agent_title(&self, snapshot: &HostTabPinSnapshot) -> bool {
        !self.host_pins_busy
            && self.runtime_bridge.is_some()
            && snapshot
                .title_generation
                .as_ref()
                .is_some_and(|state| !state.pending())
    }

    pub(super) fn request_agent_title_generation(
        &mut self,
        observed: HostTabPinSnapshot,
        cx: &mut Context<Self>,
    ) {
        let Some(handle) = observed.terminal_session_id.as_deref() else {
            return;
        };
        let current = self.agent_title_snapshot(handle, &observed.workspace_id, &observed.id);
        if !current.is_some_and(|current| {
            current.title_generation == observed.title_generation
                && self.can_generate_agent_title(current)
        }) {
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Tab changed; action cancelled",
            ));
            self.refresh_host_tab_pins(cx);
            cx.notify();
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            return;
        };
        let generation = self.workspace_generation;
        let key = (observed.workspace_id.clone(), observed.id.clone());
        // Invalidate a possibly in-flight read. Only the short queue ACK
        // serializes with pin/title edits; the model runs on the Host.
        self.host_pins_loading = false;
        self.host_pins_busy = true;
        self.host_pins_request = self.host_pins_request.wrapping_add(1);
        let ticket = self.host_pins_request;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move { bridge.host_tab_generate_title(&observed) })
                .await;
            let _ = view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.host_pins_request != ticket {
                    return;
                }
                view.host_pins_busy = false;
                match result {
                    Ok(snapshot)
                        if snapshot
                            .terminal_session_id
                            .as_deref()
                            .is_some_and(|handle| {
                                view.terminals.sessions.iter().any(|session| {
                                    session.running
                                        && session.handle == handle
                                        && snapshot.matches_session(session)
                                })
                            }) =>
                    {
                        view.host_pin_snapshots.insert(key, snapshot);
                        view.model
                            .set_success_status(tr(view.settings_menu_locale, "Title generation queued"));
                    }
                    Ok(_) => view.model.set_info_status(tr(
                        view.settings_menu_locale,
                        "Tab changed; action cancelled",
                    )),
                    Err(_) => view.model.set_error_status(tr(
                        view.settings_menu_locale,
                        "Could not queue title; check AI Assist settings and refresh",
                    )),
                }
                view.refresh_host_tab_pins(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn can_use_automatic_title(&self, snapshot: &HostTabPinSnapshot) -> bool {
        !self.host_pins_busy && self.runtime_bridge.is_some() && snapshot.named_by_user()
    }

    pub(super) fn use_automatic_title(&mut self, observed: HostTabPinSnapshot, cx: &mut Context<Self>) {
        let bridge = self.runtime_bridge.clone();
        let Some(bridge) = bridge.filter(|_| self.can_use_automatic_title(&observed)) else {
            return;
        };
        let generation = self.workspace_generation;
        self.host_pins_loading = false;
        self.host_pins_busy = true;
        self.host_pins_request = self.host_pins_request.wrapping_add(1);
        let ticket = self.host_pins_request;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move { bridge.host_tab_use_automatic_title(&observed) })
                .await;
            let _ = view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.host_pins_request != ticket {
                    return;
                }
                view.host_pins_busy = false;
                let locale = view.settings_menu_locale;
                match result {
                    Ok(()) => view.model.set_success_status(tr(locale, "Terminal title changed")),
                    Err(_) => view
                        .model
                        .set_error_status(tr(locale, "Host title unavailable; refresh and retry")),
                }
                view.refresh_host_tab_pins(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn kit_sidebar_agent_title_menu(
        owner: gpui::WeakEntity<Self>,
        handle: String,
        workspace: String,
        tab: String,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        move |menu, _, cx| {
            Self::mark_native_context_menu_open(&owner, cx);
            let Some(entity) = owner.upgrade() else {
                return menu;
            };
            let view = entity.read(cx);
            let Some(observed) = view
                .agent_title_snapshot(&handle, &workspace, &tab)
                .cloned()
            else {
                return menu;
            };
            let Some(generation) = observed.title_generation.as_ref() else {
                return menu;
            };
            let enabled = view.can_generate_agent_title(&observed);
            let locale = view.settings_menu_locale;
            let owner = owner.clone();
            let named = observed.named_by_user().then(|| {
                let (owner, observed) = (owner.clone(), observed.clone());
                PopupMenuItem::new(tr(locale, "Use Automatic Title"))
                    .disabled(!view.can_use_automatic_title(&observed))
                    .on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |view, cx| {
                            view.use_automatic_title(observed.clone(), cx)
                        });
                    })
            });
            let menu = menu.item(
                PopupMenuItem::new(tr(locale, generation.menu_label()))
                    .disabled(!enabled)
                    .on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |view, cx| {
                            view.request_agent_title_generation(observed.clone(), cx)
                        });
                    }),
            );
            menu.when_some(named, |menu, named| menu.item(named))
        }
    }

    pub(super) fn request_host_title_change(
        &mut self,
        id: &WorkbenchTabIdentity,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let WorkbenchTabIdentity::Editor {
            editor_epoch,
            instance,
        } = id
        {
            self.request_scratch_title_change(*editor_epoch, *instance, window, cx);
            return;
        }
        let WorkbenchTabIdentity::Host(target) = id else {
            return;
        };
        if !self.can_change_host_title(id) {
            self.model.set_error_status(tr(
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
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Tab changed; action cancelled",
            ));
            cx.notify();
            return true;
        }
        if self.host_pins_busy || self.host_pins_loading {
            self.model.set_error_status(tr(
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
                        || (observed.title_generation.is_some()
                            && current.title_generation != observed.title_generation)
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
                            .set_success_status(tr(view.settings_menu_locale, "Terminal title changed"));
                    }
                    _ => view.model.set_error_status(tr(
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
