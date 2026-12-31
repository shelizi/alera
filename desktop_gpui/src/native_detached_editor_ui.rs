//! Independent editable window. Workbench keeps a strong owner until the
//! original EditorSession has been safely reinserted into a main pane.
use super::*;
use alera_gpui_desktop::detached_editor_tab::DetachedEditorPlacement;
use alera_gpui_desktop::editor::same_editor_path;

pub(super) struct DetachedEditorWindow {
    pub placement: DetachedEditorPlacement,
    pub editor: Entity<NativeEditor>,
    main: gpui::AnyWindowHandle,
    child: Option<gpui::AnyWindowHandle>,
}

struct DetachedEditorView {
    owner: gpui::WeakEntity<Workbench>,
    ticket: u64,
    editor: Entity<NativeEditor>,
    locale: UiLocale,
    caption: String,
}

impl Workbench {
    pub(super) fn detached_editor_entity(&self) -> Option<Entity<NativeEditor>> {
        self.detached_editor_window
            .as_ref()
            .map(|entry| entry.editor.clone())
    }

    /// Every live writable document has exactly one owner. Do not render the
    /// detached entity from the main pane or include it in pane shortcuts.
    pub(super) fn all_editor_owners(&self) -> impl Iterator<Item = Entity<NativeEditor>> + use<> {
        [
            self.editor.clone(),
            self.secondary_editor.clone(),
            self.detached_editor_entity(),
        ]
        .into_iter()
        .flatten()
    }

    pub(super) fn configure_editor_owner(
        &self,
        editor: &Entity<NativeEditor>,
        cx: &mut Context<Self>,
    ) {
        cx.observe(editor, |view, _, cx| view.push_editor_chat_context(cx))
            .detach();
        let parent = cx.entity().downgrade();
        let own_id = editor.entity_id();
        let guard = std::rc::Rc::new(move |path: &Path, cx: &App| {
            let Some(parent) = parent.upgrade() else {
                return false;
            };
            !parent
                .read(cx)
                .all_editor_owners()
                .filter(|owner| owner.entity_id() != own_id)
                .any(|owner| {
                    owner
                        .read(cx)
                        .file_backed_tab_instances()
                        .iter()
                        .any(|(_, existing)| same_editor_path(existing, path))
                })
        });
        let navigation = self.language_navigation_check(cx);
        let project = self.model.root().to_path_buf();
        editor.update(cx, |editor, _| {
            editor.set_workspace_root(&project);
            editor.set_workspace_save_as_guard(guard);
            editor.set_language_navigation(navigation);
            if self.detached_editor_window.is_some() {
                editor.set_tab_capacity(MAX_EDITOR_TABS - 1);
            }
        });
    }

    fn reserve_main_editor_slot(&mut self, reserved: bool, cx: &mut Context<Self>) {
        let capacity = if reserved {
            MAX_EDITOR_TABS - 1
        } else {
            MAX_EDITOR_TABS
        };
        for editor in [self.editor.clone(), self.secondary_editor.clone()]
            .into_iter()
            .flatten()
        {
            editor.update(cx, |editor, _| editor.set_tab_capacity(capacity));
        }
    }

    pub(super) fn detached_editor_for_path(
        &self,
        path: &Path,
        cx: &App,
    ) -> Option<Entity<NativeEditor>> {
        let canonical = dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.detached_editor_entity().filter(|editor| {
            editor
                .read(cx)
                .file_backed_tab_instances()
                .iter()
                .any(|(_, existing)| same_editor_path(existing, &canonical))
        })
    }

    pub(super) fn focus_detached_editor_path(
        &mut self,
        path: &Path,
        location: Option<(usize, usize)>,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        let editor = self.detached_editor_for_path(path, cx)?;
        let Some(entry) = self.detached_editor_window.as_ref() else {
            return None;
        };
        let ticket = entry.placement.ticket;
        let Some(child) = entry.child else {
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Detached editor retained; return it to the main window",
            ));
            cx.notify();
            return Some(false);
        };
        if let Some((line, column)) = location {
            let canonical = editor.read(cx).document().path().map(PathBuf::from)?;
            if let Err(error) = editor.update(cx, |editor, cx| {
                editor.navigate_to_content_hit(&canonical, line, column, cx)
            }) {
                self.model
                    .set_status(format!("Cannot navigate to detached editor: {error}"));
                cx.notify();
                return Some(false);
            }
        }
        self.model.release_path(path);
        self.model.set_quiet_status(tr(
            self.settings_menu_locale,
            "Focused existing detached editor",
        ));
        let parent = cx.entity().downgrade();
        cx.defer(move |cx| {
            if parent.upgrade().is_some_and(|parent| {
                parent
                    .read(cx)
                    .detached_editor_window
                    .as_ref()
                    .is_some_and(|entry| {
                        entry.placement.ticket == ticket && entry.child == Some(child)
                    })
            }) {
                let _ = child.update(cx, |_, window, cx| {
                    window.activate_window();
                    window.focus(&editor.read(cx).focus_handle(cx), cx);
                });
            }
        });
        cx.notify();
        Some(true)
    }

    /// Focus the exact detached buffer, including Untitled documents. Unlike
    /// path-based navigation, this cannot accidentally select a reopened file.
    pub(super) fn focus_detached_editor_instance_for_mcp(&mut self, instance: u64, cx: &mut Context<Self>) -> bool {
        let Some(entry) = self.detached_editor_window.as_ref() else { return false; };
        let Some(child) = entry.child else { return false; };
        let editor = entry.editor.clone();
        if editor.read(cx).active_tab_instance() != Some(instance) {
            return false;
        }
        child.update(cx, |_, window, cx| {
            window.activate_window();
            window.focus(&editor.read(cx).focus_handle(cx),cx);
        }).is_ok()
    }

    pub(super) fn can_detach_editor_tab(&self, id: &WorkbenchTabIdentity, cx: &App) -> bool {
        let WorkbenchTabIdentity::Editor {
            editor_epoch,
            instance,
        } = id
        else {
            return false;
        };
        self.detached_host_window.is_none()
            && self.detached_editor_window.is_none()
            && !self.editor_transfer_in_progress
            && self.mixed_layout_restore.is_none()
            && !self.worktree_busy
            && !self.git_action_busy
            && !self.explorer_drop_busy
            && *editor_epoch == self.editor_epoch
            && self.mixed_tabs.contains(id)
            && self
                .editor_for_instance(*instance, cx)
                .is_some_and(|(_, editor)| editor.read(cx).can_transfer_tab(*instance, cx))
    }

    pub(super) fn request_detach_editor_tab(
        &mut self,
        id: &WorkbenchTabIdentity,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_detach_editor_tab(id, cx) {
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Editor cannot move while composing or choosing a save path",
            ));
            cx.notify();
            return;
        }
        self.detached_editor_ticket = self.detached_editor_ticket.wrapping_add(1);
        let ticket = self.detached_editor_ticket;
        let Some(placement) = DetachedEditorPlacement::capture(
            ticket,
            self.workspace_generation,
            id,
            &self.mixed_tabs,
            &self.mixed_panes,
        ) else {
            return;
        };
        let Some((source, source_editor)) = self.editor_for_instance(placement.instance, cx) else {
            return;
        };
        if let Err(error) = source_editor.read(cx).persist_transfer_drafts() {
            self.model.set_status(format!(
                "Could not protect editor draft before moving: {error}"
            ));
            cx.notify();
            return;
        }

        self.editor_transfer_in_progress = true;
        let Some(detached) = source_editor.update(cx, |editor, cx| {
            editor.take_tab_for_pane(placement.instance, cx)
        }) else {
            self.editor_transfer_in_progress = false;
            return;
        };
        let tabs = EditorTabs::from_detached(detached, self.draft_store());
        let editor = cx.new(|cx| NativeEditor::new(tabs, cx));
        let syntax_theme = self
            .settings_extra_values
            .get("editor.themeName")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("Alera")
            .to_owned();
        self.configure_editor_owner(&editor, cx);
        editor.update(cx, |editor, cx| {
            editor.set_single_window_tab();
            editor.set_local_tab_strip_visible(false, cx);
            editor.set_tab_size(self.native_settings.editor_tab_size, cx);
            editor.set_syntax_theme(&syntax_theme, cx);
            editor.set_locale(self.settings_menu_locale, cx);
        });
        let main = window.window_handle();
        self.detached_editor_window = Some(DetachedEditorWindow {
            placement: placement.clone(),
            editor: editor.clone(),
            main,
            child: None,
        });
        if source_editor.read(cx).tabs_empty() {
            match source {
                PaneSlot::Primary => self.editor = None,
                PaneSlot::Secondary => self.secondary_editor = None,
            }
        }
        self.reserve_main_editor_slot(true, cx);
        self.observe_native_editor(&editor, cx);
        self.editor_transfer_in_progress = false;
        let was_active = self.mixed_panes.active_in(self.mixed_panes.focused_pane()) == Some(id);
        self.sync_mixed_tabs(cx);
        if was_active {
            if let Some(next) = self
                .mixed_panes
                .active_in(self.mixed_panes.focused_pane())
                .cloned()
            {
                self.focus_mixed_tab(&next, window, cx);
            } else if self.editor.is_none() && self.secondary_editor.is_none() {
                self.center_view = CenterView::Terminal;
            }
        }
        self.save_mixed_pane_layout(cx);

        let owner = cx.entity().downgrade();
        let close_owner = owner.clone();
        window.on_window_should_close(cx, move |_, cx| {
            close_owner
                .update(cx, |view, cx| {
                    if view.detached_editor_window.is_some() || view.detached_host_window.is_some()
                    {
                        view.model.set_info_status(tr(
                            view.settings_menu_locale,
                            "Return the detached editor before closing the main window",
                        ));
                        cx.notify();
                        false
                    } else {
                        true
                    }
                })
                .unwrap_or(true)
        });
        let locale = self.settings_menu_locale;
        // Release the mutable parent entity lease before opening a GPUI Root.
        cx.defer(move |cx| {
            let Some(parent) = owner.upgrade() else {
                return;
            };
            if !parent
                .read(cx)
                .detached_editor_window
                .as_ref()
                .is_some_and(|entry| entry.placement == placement && entry.child.is_none())
            {
                return;
            }
            let bounds = Bounds::centered(None, size(px(900.0), px(650.0)), cx);
            let child_owner = owner.clone();
            let result = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    window.set_window_title(&tr(locale, "Detached Editor"));
                    let close_owner = child_owner.clone();
                    window.on_window_should_close(cx, move |_, cx| {
                        Self::redock_editor_from_child(&close_owner, ticket, cx)
                    });
                    cx.new(|cx| {
                        DetachedEditorView::new(child_owner, ticket, editor, locale, window, cx)
                    })
                },
            );
            let _ = owner.update(cx, |view, cx| {
                match result {
                    Ok((child, _)) => {
                        if let Some(entry) = view
                            .detached_editor_window
                            .as_mut()
                            .filter(|entry| entry.placement.ticket == ticket)
                        {
                            entry.child = Some(child);
                            view.model
                                .set_info_status(tr(locale, "Editor moved to a new window"));
                        } else {
                            cx.defer(move |cx| {
                                let _ = child.update(cx, |_, window, _| window.remove_window());
                            });
                        }
                    }
                    Err(_) => {
                        if view.restore_detached_editor(ticket, cx).is_some() {
                            view.model.set_error_status(tr(
                                locale,
                                "Could not open detached window; original tab kept",
                            ));
                        } else {
                            view.model.set_info_status(tr(
                                locale,
                                "Detached editor retained; return it to the main window",
                            ));
                        }
                    }
                }
                cx.notify();
            });
        });
        cx.notify();
    }

    pub(super) fn detached_editor_return_destination(&self, cx: &App) -> Option<PaneSlot> {
        let entry = self.detached_editor_window.as_ref()?;
        let count = |pane| {
            self.editor_for_pane(pane).map_or(0, |editor| {
                let editor = editor.read(cx);
                if editor.can_receive_tab(cx) {
                    editor.tab_count()
                } else {
                    MAX_EDITOR_TABS
                }
            })
        };
        entry.placement.return_destination(
            self.mixed_panes.has_secondary(),
            count(PaneSlot::Primary),
            count(PaneSlot::Secondary),
        )
    }

    fn restore_detached_editor(
        &mut self,
        ticket: u64,
        cx: &mut Context<Self>,
    ) -> Option<(
        gpui::AnyWindowHandle,
        Option<gpui::AnyWindowHandle>,
        WorkbenchTabIdentity,
    )> {
        let entry = self
            .detached_editor_window
            .as_ref()
            .filter(|entry| entry.placement.ticket == ticket)?;
        let placement = entry.placement.clone();
        let editor = entry.editor.clone();
        let main = entry.main;
        let child = entry.child;
        if !placement.matches(
            self.workspace_generation,
            self.editor_epoch,
            placement.instance,
        ) || !editor.read(cx).can_transfer_tab(placement.instance, cx)
        {
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Editor cannot move while composing or choosing a save path",
            ));
            cx.notify();
            return None;
        }
        if let Err(error) = editor.read(cx).persist_transfer_drafts() {
            self.model.set_status(format!(
                "Could not protect editor draft before returning: {error}"
            ));
            cx.notify();
            return None;
        }
        let Some(destination) = self.detached_editor_return_destination(cx) else {
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Close a main editor tab before returning this window",
            ));
            cx.notify();
            return None;
        };
        self.editor_transfer_in_progress = true;
        let Some(detached) = editor.update(cx, |editor, cx| {
            editor.take_tab_for_pane(placement.instance, cx)
        }) else {
            self.editor_transfer_in_progress = false;
            return None;
        };
        if let Some(target) = self.editor_for_pane(destination) {
            let result = target.update(cx, |editor, cx| {
                editor.set_tab_capacity(MAX_EDITOR_TABS);
                editor.install_tab_from_pane(detached, cx)
            });
            if let Err(rejected) = result {
                // The child is still the sole owner and has exactly one
                // vacant slot. No concurrent GPUI action can insert here.
                editor.update(cx, |editor, cx| {
                    let result = editor.install_tab_from_pane(rejected, cx);
                    assert!(
                        result.is_ok(),
                        "original editor reservation must remain available"
                    );
                });
                self.reserve_main_editor_slot(true, cx);
                self.editor_transfer_in_progress = false;
                self.model.set_info_status(tr(
                    self.settings_menu_locale,
                    "Detached editor retained; return it to the main window",
                ));
                cx.notify();
                return None;
            }
        } else {
            let tabs = EditorTabs::from_detached(detached, self.draft_store());
            match destination {
                PaneSlot::Primary => self.install_editor(tabs, cx),
                PaneSlot::Secondary => self.install_secondary_editor(tabs, cx),
            }
        }
        self.detached_editor_window = None;
        self.reserve_main_editor_slot(false, cx);
        self.editor_transfer_in_progress = false;
        self.center_view = CenterView::Editor;
        self.sync_mixed_tabs(cx);
        placement.restore_order(
            self.workspace_generation,
            self.editor_epoch,
            destination,
            &mut self.mixed_tabs,
            &mut self.mixed_panes,
        );
        self.save_mixed_pane_layout(cx);
        self.model.set_info_status(tr(
            self.settings_menu_locale,
            "Editor returned to main window",
        ));
        cx.notify();
        Some((main, child, placement.identity()))
    }

    pub(super) fn request_return_detached_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ticket) = self
            .detached_editor_window
            .as_ref()
            .map(|entry| entry.placement.ticket)
        else {
            return;
        };
        if let Some((_, child, id)) = self.restore_detached_editor(ticket, cx) {
            self.focus_mixed_tab(&id, window, cx);
            if let Some(child) = child {
                cx.defer(move |cx| {
                    let _ = child.update(cx, |_, window, _| window.remove_window());
                });
            }
        }
    }

    fn redock_editor_from_child(owner: &gpui::WeakEntity<Self>, ticket: u64, cx: &mut App) -> bool {
        // Obsolete close callbacks may close their own window, but cannot
        // affect a later reservation or re-focus a different document.
        let Some(parent) = owner.upgrade() else {
            return true;
        };
        if !parent
            .read(cx)
            .detached_editor_window
            .as_ref()
            .is_some_and(|entry| entry.placement.ticket == ticket)
        {
            return true;
        }
        let Ok(Some((main, _, id))) =
            owner.update(cx, |view, cx| view.restore_detached_editor(ticket, cx))
        else {
            return false;
        };
        let owner = owner.clone();
        cx.defer(move |cx| {
            let Some(parent) = owner.upgrade() else {
                return;
            };
            if parent.read(cx).detached_editor_ticket != ticket
                || parent.read(cx).detached_editor_window.is_some()
            {
                return;
            }
            let _ = main.update(cx, |_, window, cx| {
                window.activate_window();
                let _ = owner.update(cx, |view, cx| view.focus_mixed_tab(&id, window, cx));
            });
        });
        true
    }
}

impl DetachedEditorView {
    fn new(
        owner: gpui::WeakEntity<Workbench>,
        ticket: u64,
        editor: Entity<NativeEditor>,
        locale: UiLocale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&editor, |_, _, cx| cx.notify()).detach();
        if let Some(parent) = owner.upgrade() {
            cx.observe(&parent, |_, _, cx| cx.notify()).detach();
            let child = window.window_handle();
            cx.observe_release(&parent, move |_, _, cx| {
                cx.defer(move |cx| {
                    let _ = child.update(cx, |_, window, _| window.remove_window());
                });
            })
            .detach();
        }
        let release_owner = owner.clone();
        cx.on_release(move |_, cx| {
            cx.defer(move |cx| {
                // The native composition owner is gone. Only uncommitted
                // preedit is canceled; every committed edit remains live.
                let _ = release_owner.update(cx, |view, cx| {
                    if let Some(entry) = view
                        .detached_editor_window
                        .as_ref()
                        .filter(|entry| entry.placement.ticket == ticket)
                    {
                        entry
                            .editor
                            .update(cx, |editor, cx| editor.cancel_preedit_after_window_loss(cx));
                    }
                });
                // Forced platform teardown is not a discard. Keep a strong
                // editor in Workbench even if I/O blocks return.
                if !Workbench::redock_editor_from_child(&release_owner, ticket, cx) {
                    let _ = release_owner.update(cx, |view, cx| {
                        if let Some(entry) = view
                            .detached_editor_window
                            .as_mut()
                            .filter(|entry| entry.placement.ticket == ticket)
                        {
                            entry.child = None;
                            view.model.set_info_status(tr(
                                view.settings_menu_locale,
                                "Detached editor retained; return it to the main window",
                            ));
                            cx.notify();
                        }
                    });
                }
            });
        })
        .detach();
        let initial = editor.clone();
        window.defer(cx, move |window, cx| {
            window.focus(&initial.read(cx).focus_handle(cx), cx)
        });
        Self {
            owner,
            ticket,
            editor,
            locale,
            caption: String::new(),
        }
    }
}

impl Render for DetachedEditorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(parent) = self.owner.upgrade() {
            self.locale = parent.read(cx).settings_menu_locale;
        }
        let title = self
            .editor
            .read(cx)
            .tab_instances()
            .first()
            .map(|(_, label)| {
                if label.dirty {
                    format!("{} *", label.title)
                } else {
                    label.title.clone()
                }
            })
            .unwrap_or_else(|| tr(self.locale, "Detached Editor"));
        let safe_title: String = title
            .chars()
            .filter(|ch| !ch.is_control())
            .take(120)
            .collect();
        let caption = format!("{} - {}", safe_title, tr(self.locale, "Detached Editor"));
        if caption != self.caption {
            window.set_window_title(&caption);
            self.caption = caption;
        }
        let owner = self.owner.clone();
        let ticket = self.ticket;
        let locale = self.locale;
        let can_return = self
            .editor
            .read(cx)
            .active_tab_instance()
            .is_some_and(|id| self.editor.read(cx).can_transfer_tab(id, cx));
        div()
            .size_full()
            .key_context("AleraGpuiDetachedEditor")
            .flex()
            .flex_col()
            .bg(rgb(TOOLBAR))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(38.0))
                    .px_3()
                    .gap_2()
                    .flex_shrink_0()
                    .child(div().flex_1().min_w_0().truncate().text_sm().child(title))
                    .child(
                        native_components::action_button(
                            "dock-editor-window",
                            tr(locale, "Move to Main Window"),
                            true,
                            false,
                        )
                        .disabled(!can_return)
                        .on_click(move |_, window, cx| {
                            if Workbench::redock_editor_from_child(&owner, ticket, cx) {
                                window.remove_window();
                            }
                        }),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .child(self.editor.clone()),
            )
    }
}
