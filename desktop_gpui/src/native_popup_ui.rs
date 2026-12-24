//! GPUI Kit owns all Native context/dropdown menu presentation and focus.
//! Only target validation and binding to Alera actions live here.

use super::native_agent_quota_ui::{classic_agent_svg_bytes, quota_provider_icon};
use super::native_external_editor_ui::SelectedExternalEditorTarget;
use super::*;
use alera_gpui_desktop::native_i18n::tr;
use alera_gpui_desktop::visual_tokens::new_tab_menu_max_height;

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;

/// SVG identities use GPUI Kit's native Item.icon slot, maintaining Classic's
/// visual alignment and the standard accessible menu label/key navigation.
/// Raster identities use ElementItem (with the same activation/dismissal
/// semantics), because GPUI Kit's icon slot only accepts SVG-backed Icons.
fn branded_agent_popup_item(agent_id: String, label: String) -> PopupMenuItem {
    if let Some(svg) = classic_agent_svg_bytes(&agent_id) {
        return PopupMenuItem::new(label).icon(Icon::default().data(svg));
    }
    if matches!(
        agent_id.as_str(),
        "cursor" | "agy" | "opencode" | "opencode2" | "amp"
    ) {
        // The standard PopupMenuItem reserves an empty xsmall icon (12px)
        // plus a 4px gap for ElementItem. Offset one icon slot so PNG logos
        // align with SVG/logo items, not a second indented column.
        return PopupMenuItem::element(move |_, _| {
            div()
                .flex()
                .min_w_0()
                .items_center()
                .gap_1()
                .ml(px(-16.0))
                .child(quota_provider_icon(&agent_id, 16.0))
                .child(label.clone())
        });
    }
    PopupMenuItem::new(label).icon(IconName::Terminal)
}

impl Workbench {
    fn kit_menu_host_is_active(&self, target: &TerminalTabContextTarget) -> bool {
        self.terminals.context_target_is_live(target)
            && self
                .terminals
                .active_tab
                .and_then(|index| self.terminals.context_target_at(index))
                .as_ref()
                == Some(target)
    }

    pub(super) fn kit_terminal_context_menu(
        owner: gpui::WeakEntity<Self>,
        pane: PaneSlot,
    ) -> impl Fn(
        gpui_kit::component::menu::PopupMenu,
        &mut Window,
        &mut Context<gpui_kit::component::menu::PopupMenu>,
    ) -> gpui_kit::component::menu::PopupMenu
           + 'static {
        move |mut menu, _window, cx| {
            let (locale, has_selection, can_paste) = owner
                .upgrade()
                .map(|entity| {
                    let view = entity.read(cx);
                    let has_selection = view.has_copyable_terminal_selection_for_pane(pane);
                    let can_paste = view
                        .terminal_index_in_pane(pane)
                        .and_then(|i| view.terminals.context_target_at(i))
                        .is_some_and(|target| view.terminals.context_target_is_live(&target));
                    (view.settings_menu_locale, has_selection, can_paste)
                })
                .unwrap_or_default();
            if has_selection {
                let copy_owner = owner.clone();
                menu = menu.item(
                    PopupMenuItem::new(tr(locale, "Copy")).on_click(move |_, _, cx| {
                        let _ = copy_owner.update(cx, |view, cx| {
                            view.copy_terminal_text_for_pane(pane, true, cx);
                            view.terminal_line_selection = None;
                            cx.notify();
                        });
                    }),
                );
            }
            let copy_visible_owner = owner.clone();
            menu = menu.item(
                PopupMenuItem::new(tr(locale, "Copy visible terminal")).on_click(
                    move |_, _, cx| {
                        let _ = copy_visible_owner.update(cx, |view, cx| {
                            view.copy_terminal_text_for_pane(pane, false, cx);
                        });
                    },
                ),
            );
            if can_paste {
                let paste_owner = owner.clone();
                menu = menu.item(
                    PopupMenuItem::new(tr(locale, "Paste")).on_click(move |_, _, cx| {
                        let _ = paste_owner.update(cx, |view, cx| {
                            view.paste_clipboard_into_terminal_pane(pane, cx);
                        });
                    }),
                );
            }
            if has_selection {
                let clear_owner = owner.clone();
                menu = menu.separator().item(
                    PopupMenuItem::new(tr(locale, "Clear selection")).on_click(move |_, _, cx| {
                        let _ = clear_owner.update(cx, |view, cx| {
                            view.terminal_line_selection = None;
                            cx.notify();
                        });
                    }),
                );
            }
            menu
        }
    }

    /// Match Classic's New Tab popup: New File, New Terminal, then installed
    /// Agent CLIs, with recovery actions shown only when needed.
    pub(super) fn kit_new_tab_menu(
        owner: gpui::WeakEntity<Self>,
        target: Option<PaneAttachGuard>,
        installed: Vec<InstalledAgentCli>,
    ) -> impl Fn(
        gpui_kit::component::menu::PopupMenu,
        &mut Window,
        &mut Context<gpui_kit::component::menu::PopupMenu>,
    ) -> gpui_kit::component::menu::PopupMenu
           + 'static {
        move |mut menu, window, cx| {
            let locale = owner
                .upgrade()
                .map(|entity| entity.read(cx).settings_menu_locale)
                .unwrap_or_else(|| UiLocale::from_preference("system"));
            let viewport_height = f32::from(window.viewport_size().height);
            let Some(target) = target.clone() else {
                return menu.label(tr(locale, "Pane no longer available; reopen New Tab"));
            };
            let new_file_owner = owner.clone();
            let new_file_target = target.clone();
            menu = menu.item(
                PopupMenuItem::new(tr(locale, "New File"))
                    .icon(IconName::File)
                    .on_click(move |_, _, cx| {
                        let _ = new_file_owner.update(cx, |view, cx| {
                            if new_file_target
                                .still_valid(view.workspace_generation, &view.mixed_panes)
                            {
                                view.new_editor_in_pane(new_file_target.pane(), cx);
                            } else {
                                view.model.set_info_status(tr(
                                    view.settings_menu_locale,
                                    "Pane changed; reopen New Tab",
                                ));
                                cx.notify();
                            }
                        });
                    }),
            );
            let new_terminal_owner = owner.clone();
            let new_terminal_target = target.clone();
            menu = menu.item(
                PopupMenuItem::new(tr(locale, "New Terminal"))
                    .icon(IconName::Terminal)
                    .on_click(move |_, _, cx| {
                        let _ = new_terminal_owner.update(cx, |view, cx| {
                            view.create_host_terminal_in_pane(new_terminal_target.clone(), cx);
                        });
                    }),
            );
            // Classic shows one separator before installed agents, without
            // an extra Host-attachment or Profile-selection step.
            if !installed.is_empty() {
                menu = menu.separator();
            }
            for agent in installed.iter().cloned() {
                let agent_owner = owner.clone();
                let agent_target = target.clone();
                let agent_id = agent.id.clone();
                let label = agent.new_tab_menu_label().to_owned();
                menu = menu.item(branded_agent_popup_item(agent_id.clone(), label).on_click(
                    move |_, window, cx| {
                        let _ = agent_owner.update(cx, |view, cx| {
                            view.prepare_detected_agent_in_pane(
                                &agent_id,
                                &agent_target,
                                window,
                                cx,
                            );
                        });
                    },
                ));
            }
            // Keep recovery in the relevant New Tab menu, not a separate sidebar panel.
            let pending = owner.upgrade().map(|entity| {
                let view = entity.read(cx);
                view.terminal_create_flow.is_active()
            }).unwrap_or(false);
            if pending {
                let refresh_owner = owner.clone();
                let dismiss_owner = owner.clone();
                menu = menu.separator()
                    .label(tr(locale, "Pending Host requests"))
                    .item(PopupMenuItem::new(tr(locale, "Recheck pending Host session (no new PTY)"))
                        .on_click(move |_, _, cx| {
                            let _ = refresh_owner.update(cx, |view, cx| {
                                view.retry_host_terminal_confirmation(cx);
                                view.refresh_terminals(cx);
                            });
                        }))
                    .item(PopupMenuItem::new(tr(locale, "Cancel pending request (keep Host PTY)"))
                        .on_click(move |_, _, cx| {
                            let _ = dismiss_owner.update(cx, |view, cx| {
                                view.cancel_host_terminal_confirmation(cx);
                                view.model.set_status(view.terminals.status.clone());
                            });
                        }));
            }
            let saved = owner.upgrade().map(|entity| {
                let view = entity.read(cx);
                view.terminal_layout_restore.as_ref().is_some_and(|layout| !layout.tabs.is_empty())
                    && (view.terminals.session_list_is_stale() || view.terminals.sessions.is_empty())
            }).unwrap_or(false);
            if saved {
                let restore_owner = owner.clone();
                menu = menu.separator()
                    .item(PopupMenuItem::new(tr(locale, "Restore saved Agent / Terminal tabs"))
                        .on_click(move |_, _, cx| {
                            let _ = restore_owner.update(cx, |view, cx| view.restore_saved_host_tabs(cx));
                        }));
            }
            menu.scrollable(true)
                .max_h(px(new_tab_menu_max_height(viewport_height)))
        }
    }
    pub(super) fn kit_pane_actions_menu(
        owner: gpui::WeakEntity<Self>,
        active: Option<WorkbenchTabIdentity>,
        active_in_secondary: bool,
        has_secondary: bool,
    ) -> impl Fn(
        gpui_kit::component::menu::PopupMenu,
        &mut Window,
        &mut Context<gpui_kit::component::menu::PopupMenu>,
    ) -> gpui_kit::component::menu::PopupMenu
           + 'static {
        move |mut menu, _, cx| {
            // Use the authoritative shared Desktop locale when this popup
            // opens, not the locale when the Tab was first created.
            let locale = owner
                .upgrade()
                .map(|entity| entity.read(cx).settings_menu_locale)
                .unwrap_or_else(|| UiLocale::from_preference("system"));
            // The Classic pane menu creates a new plain Terminal in the
            // selected direction, exactly like the tab context menu.
            if let (Some(origin), Some(entity)) = (active.clone(), owner.upgrade()) {
                let view = entity.read(cx);
                let enabled = view.can_request_directional_split(&origin, cx);
                let generation = view.workspace_generation;
                for (direction, label) in [
                    (PaneDirection::Right, "Split Right"), (PaneDirection::Down, "Split Down"),
                    (PaneDirection::Left, "Split Left"), (PaneDirection::Up, "Split Up"),
                ] {
                    let owner = owner.clone();
                    let origin = origin.clone();
                    menu = menu.item(PopupMenuItem::new(tr(locale, label)).disabled(!enabled)
                        .on_click(move |_, window, cx| {
                            let _ = owner.update(cx, |view, cx| {
                                if view.workspace_generation == generation {
                                    view.request_directional_split(&origin, direction, window, cx);
                                }
                            });
                        }));
                }
                menu = menu.separator();
            }
            let file_owner = owner.clone();
            let pane = if active_in_secondary {
                PaneSlot::Secondary
            } else {
                PaneSlot::Primary
            };
            menu = menu.item(
                PopupMenuItem::new(tr(locale, "New File in this pane")).on_click(
                    move |_, _, cx| {
                        let _ = file_owner.update(cx, |view, cx| view.new_editor_in_pane(pane, cx));
                    },
                ),
            );
            menu = menu.separator();
            if let Some(WorkbenchTabIdentity::Host(target)) = active.clone() {
                menu = menu.label(tr(locale, "Terminal"));
                let refresh_owner = owner.clone();
                let refresh_target = target.clone();
                menu = menu.item(PopupMenuItem::new(tr(locale, "Refresh output")).on_click(
                    move |_, _, cx| {
                        let _ = refresh_owner.update(cx, |view, cx| {
                            if view.kit_menu_host_is_active(&refresh_target) {
                                view.refresh_terminal_output(cx);
                            }
                        });
                    },
                ));
                let copy_owner = owner.clone();
                let copy_target = target.clone();
                menu = menu.item(
                    PopupMenuItem::new(tr(locale, "Copy visible terminal")).on_click(
                        move |_, _, cx| {
                            let _ = copy_owner.update(cx, |view, cx| {
                                if view.terminals.index_for_context(&copy_target).is_some() {
                                    view.copy_terminal_text_for_pane(pane, false, cx);
                                }
                            });
                        },
                    ),
                );
                let selected_owner = owner.clone();
                let selected_target = target.clone();
                menu = menu.item(
                    PopupMenuItem::new(tr(locale, "Copy selected rows")).on_click(
                        move |_, _, cx| {
                            let _ = selected_owner.update(cx, |view, cx| {
                                if view.terminals.index_for_context(&selected_target).is_some() {
                                    view.copy_terminal_text_for_pane(pane, true, cx);
                                }
                            });
                        },
                    ),
                );
                let mode_owner = owner.clone();
                let mode_target = target.clone();
                menu = menu.item(
                    PopupMenuItem::new(tr(locale, "Toggle VT screen / text log")).on_click(
                        move |_, _, cx| {
                            let _ = mode_owner.update(cx, |view, cx| {
                                if view.kit_menu_host_is_active(&mode_target) {
                                    view.terminals.toggle_view_mode();
                                    view.save_terminal_layout();
                                    cx.notify();
                                }
                            });
                        },
                    ),
                );
                for (label, cols, rows) in
                    [("Resize: 80 × 24", 80, 24), ("Resize: 120 × 36", 120, 36)]
                {
                    let size_owner = owner.clone();
                    let size_target = target.clone();
                    menu = menu.item(PopupMenuItem::new(tr(locale, label)).on_click(
                        move |_, _, cx| {
                            let _ = size_owner.update(cx, |view, cx| {
                                if view.kit_menu_host_is_active(&size_target) {
                                    view.resize_terminal(cols, rows, cx);
                                }
                            });
                        },
                    ));
                }
                let split_owner = owner.clone();
                let split_target = target.clone();
                menu = menu.item(
                    PopupMenuItem::new(tr(locale, "Toggle Terminal split")).on_click(
                        move |_, _, cx| {
                            let _ = split_owner.update(cx, |view, cx| {
                                if view.kit_menu_host_is_active(&split_target) {
                                    view.toggle_terminal_split(cx);
                                }
                            });
                        },
                    ),
                );
                let direction_owner = owner.clone();
                let direction_target = target.clone();
                menu = menu.item(
                    PopupMenuItem::new(tr(locale, "Switch Terminal split direction")).on_click(
                        move |_, _, cx| {
                            let _ = direction_owner.update(cx, |view, cx| {
                                if view.kit_menu_host_is_active(&direction_target)
                                    && view.terminal_panes.secondary.is_some()
                                {
                                    view.terminal_panes.toggle_direction();
                                    cx.notify();
                                }
                            });
                        },
                    ),
                );
                menu = menu.separator();
            }
            if let Some(active) = active.clone() {
                let split_owner = owner.clone();
                let reverse = owner.upgrade().is_some_and(|entity| entity.read(cx).mixed_panes.secondary_first());
                let label = if active_in_secondary != reverse {
                    "Move tab to first pane"
                } else {
                    "Move tab to second pane"
                };
                let action = if active_in_secondary {
                    MixedContextAction::FirstPane
                } else {
                    MixedContextAction::SecondPane
                };
                menu = menu.item(PopupMenuItem::new(tr(locale, label)).on_click(
                    move |_, window, cx| {
                        let _ = split_owner.update(cx, |view, cx| {
                            if view.mixed_tab_is_current(&active, cx) {
                                view.mixed_tab_context = Some(active.clone());
                                view.apply_mixed_tab_context(action, window, cx);
                            }
                        });
                    },
                ));
            }
            if has_secondary {
                let axis_owner = owner.clone();
                menu = menu.item(
                    PopupMenuItem::new(tr(locale, "Switch split direction")).on_click(
                        move |_, _, cx| {
                            let _ = axis_owner.update(cx, |view, cx| {
                                view.mixed_panes.toggle_axis();
                                view.save_mixed_pane_layout(cx);
                                cx.notify();
                            });
                        },
                    ),
                );
                let owner = owner.clone();
                menu = menu.item(PopupMenuItem::new(tr(locale, "Close split pane")).on_click(
                    move |_, window, cx| {
                        let _ = owner.update(cx, |view, cx| view.close_mixed_split_and_focus(window, cx));
                    },
                ));
            }
            if active.is_none() && !has_secondary {
                menu = menu.label(tr(locale, "Open a tab to split"));
            }
            menu
        }
    }

    /// Share explicit choices between Explorer and Source Control. Retain
    /// the exact target and settings snapshot until the user activates one.
    pub(super) fn append_selected_external_editor_items(
        menu: gpui_kit::component::menu::PopupMenu,
        owner: &gpui::WeakEntity<Self>,
        target: SelectedExternalEditorTarget,
        generation: u64,
        locale: UiLocale,
        window: &mut Window,
        cx: &mut Context<gpui_kit::component::menu::PopupMenu>,
    ) -> gpui_kit::component::menu::PopupMenu {
        let Some(entity) = owner.upgrade() else { return menu; };
        let view = entity.read(cx);
        if view.workspace_generation != generation
            || view.settings_section.is_some()
            || view.settings_shared_busy
            || view.settings_shared_error.is_some()
            || !target.current(view, cx)
        {
            return menu;
        }
        let Some(preferred) = view.settings_extra_values.get("editor.externalEditor")
            .and_then(serde_json::Value::as_str) else { return menu; };
        if !matches!(preferred, "zed" | "vscode") {
            return menu;
        }
        let relative = target.relative();
        if !relative.components().all(|part| matches!(part, std::path::Component::Normal(_))) {
            return menu;
        }
        let path = view.model.root().join(relative);
        if if target.is_directory() { !path.is_dir() } else { !path.is_file() } {
            return menu;
        }
        let prefs = view.native_settings.external_editor_local.clone();
        let preferred = preferred.to_owned();
        let installed = view.installed_external_editor_menu_order(&preferred);
        let refresh_owner = owner.clone();
        window.defer(cx, move |_, cx| {
            let _ = refresh_owner.update(cx, |view, cx| view.refresh_external_editor_discovery(cx));
        });
        let Some(order) = installed else {
            return menu.item(PopupMenuItem::new(tr(locale, "Checking installed editors…")).disabled(true));
        };
        let Some(&resolved) = order.first() else { return menu; };
        let label = tr(locale, if resolved == "zed" { "Open in Zed" } else { "Open in VS Code" });
        let owner = owner.clone();
        let make_item = move |editor: &'static str, label: String, checked: bool| {
            let selected_owner = owner.clone();
            let target = target.clone();
            let preference = preferred.clone();
            let prefs = prefs.clone();
            PopupMenuItem::new(label).checked(checked)
                .on_click(move |_, _, cx| {
                    let _ = selected_owner.update(cx, |view, cx| {
                        if view.workspace_generation != generation
                            || view.settings_section.is_some()
                            || view.settings_shared_busy
                            || view.settings_shared_error.is_some()
                            || view.settings_extra_values.get("editor.externalEditor")
                                .and_then(serde_json::Value::as_str) != Some(preference.as_str())
                            || view.native_settings.external_editor_local != prefs
                        {
                            view.model.set_status("External editor context changed; retry");
                            cx.notify();
                            return;
                        }
                        view.open_selected_local_external_target(target.clone(), editor, cx);
                    });
                })
        };
        if order.len() == 1 {
            menu.item(make_item(resolved, label.to_string(), false))
        } else {
            // Kit's submenu parent navigates; it does not run a command.
            // The first, checked child launches the resolved editor.
            menu.submenu(label, window, cx, move |mut menu, _, _| {
                for &editor in &order {
                    let name = if editor == "zed" { "Zed" } else { "VS Code" };
                    menu = menu.item(make_item(editor, name.into(), editor == resolved));
                }
                menu
            })
        }
    }

    pub(super) fn kit_quick_open_context_menu(
        owner: gpui::WeakEntity<Self>,
        input_id: gpui::EntityId,
        query: String,
        path: PathBuf,
        external_target: Option<SelectedExternalEditorTarget>,
        generation: u64,
    ) -> impl Fn(
        gpui_kit::component::menu::PopupMenu,
        &mut Window,
        &mut Context<gpui_kit::component::menu::PopupMenu>,
    ) -> gpui_kit::component::menu::PopupMenu
           + 'static {
        move |mut menu, window, cx| {
            let locale = owner
                .upgrade()
                .map(|entity| entity.read(cx).settings_menu_locale)
                .unwrap_or_else(|| UiLocale::from_preference("system"));
            let beside_owner = owner.clone();
            let beside_query = query.clone();
            let beside_path = path.clone();
            menu = menu.item(
                PopupMenuItem::new(tr(locale, "Open in Other Pane")).on_click(
                    move |_, window, cx| {
                        let _ = beside_owner.update(cx, |view, cx| {
                            view.choose_quick_open_result_with_mode(
                                input_id,
                                generation,
                                &beside_query,
                                &beside_path,
                                true,
                                window,
                                cx,
                            );
                        });
                    },
                ),
            );
            if let Some(target) = external_target.clone() {
                menu = Self::append_selected_external_editor_items(
                    menu.separator(),
                    &owner,
                    target,
                    generation,
                    locale,
                    window,
                    cx,
                );
            }
            menu
        }
    }

    pub(super) fn kit_selected_external_editor_menu(
        owner: gpui::WeakEntity<Self>,
        target: SelectedExternalEditorTarget,
        generation: u64,
    ) -> impl Fn(
        gpui_kit::component::menu::PopupMenu,
        &mut Window,
        &mut Context<gpui_kit::component::menu::PopupMenu>,
    ) -> gpui_kit::component::menu::PopupMenu + 'static {
        move |menu, window, cx| {
            let locale = owner.upgrade().map(|entity| entity.read(cx).settings_menu_locale)
                .unwrap_or_else(|| UiLocale::from_preference("system"));
            Self::append_selected_external_editor_items(menu, &owner, target.clone(), generation, locale, window, cx)
        }
    }

    /// Legacy previews belong to the primary surface, even when another pane
    /// has focus. Use the tab ticket instead of its mutable strip index.
    pub(super) fn kit_legacy_preview_menu(
        owner: gpui::WeakEntity<Self>,
        generation: u64,
        ticket: u64,
    ) -> impl Fn(
        gpui_kit::component::menu::PopupMenu,
        &mut Window,
        &mut Context<gpui_kit::component::menu::PopupMenu>,
    ) -> gpui_kit::component::menu::PopupMenu
           + 'static {
        move |mut menu, _, cx| {
            let Some(entity) = owner.upgrade() else {
                return menu;
            };
            let view = entity.read(cx);
            let locale = view.settings_menu_locale;
            let Some(tab) = view
                .model
                .preview_tab_for_ticket(ticket)
                .filter(|_| view.workspace_generation == generation)
            else {
                return menu.label(tr(locale, "Tab changed; action cancelled"));
            };
            if view.can_split_legacy_preview(generation, ticket, cx) {
                for (direction, label) in [
                    (PaneDirection::Right, "Split Right"),
                    (PaneDirection::Down, "Split Down"),
                    (PaneDirection::Left, "Split Left"),
                    (PaneDirection::Up, "Split Up"),
                ] {
                    let split_owner = owner.clone();
                    menu = menu.item(PopupMenuItem::new(tr(locale, label)).on_click(
                        move |_, window, cx| {
                            let _ = split_owner.update(cx, |view, cx| {
                                view.request_legacy_preview_split(generation, ticket, direction, window, cx);
                            });
                        },
                    ));
                }
                menu = menu.separator();
            }
            if tab.transient {
                let keep_owner = owner.clone();
                menu = menu.item(PopupMenuItem::new(tr(locale, "Keep Open")).on_click(
                    move |_, _, cx| {
                        let _ = keep_owner.update(cx, |view, cx| {
                            if view.workspace_generation == generation
                                && view.model.keep_preview_open(ticket)
                            {
                                view.model
                                    .set_quiet_status(tr(view.settings_menu_locale, "Preview kept open"));
                                view.persist_session();
                                cx.notify();
                            } else {
                                view.legacy_preview_action_cancelled(cx);
                            }
                        });
                    },
                ));
                menu = menu.separator();
            }
            for (label, open) in [
                ("Open with Default Application", true),
                ("Show in file manager", false),
            ] {
                let action_owner = owner.clone();
                menu = menu.item(
                    PopupMenuItem::new(tr(locale, label)).on_click(move |_, _, cx| {
                        let _ = action_owner.update(cx, |view, cx| {
                            view.run_legacy_preview_file_action(generation, ticket, open, cx);
                        });
                    }),
                );
            }
            menu = menu.separator();
            for (label, action) in [
                ("View File History", MixedContextAction::ViewFileHistory),
                ("Compare With Latest Git Revision", MixedContextAction::CompareLatestRevision),
                ("Compare With Branch...", MixedContextAction::CompareWithBranch),
            ] {
                let action_owner = owner.clone();
                menu = menu.item(PopupMenuItem::new(tr(locale, label)).on_click(
                    move |_, window, cx| {
                        let _ = action_owner.update(cx, |view, cx| {
                            view.run_legacy_preview_git_action(generation, ticket, action, window, cx);
                        });
                    },
                ));
            }
            menu
        }
    }

    pub(super) fn kit_mixed_tab_context_menu(
        owner: gpui::WeakEntity<Self>,
        identity: WorkbenchTabIdentity,
        secondary: bool,
        generation: u64,
    ) -> impl Fn(
        gpui_kit::component::menu::PopupMenu,
        &mut Window,
        &mut Context<gpui_kit::component::menu::PopupMenu>,
    ) -> gpui_kit::component::menu::PopupMenu
           + 'static {
        move |mut menu, window, cx| {
            let Some(entity) = owner.upgrade() else {
                return menu;
            };
            let view = entity.read(cx);
            let locale = view.settings_menu_locale;
            let expected = if secondary {
                PaneSlot::Secondary
            } else {
                PaneSlot::Primary
            };
            if !view.mixed_tab_menu_target_is_current(&identity, expected, generation, cx) {
                return menu.label(tr(locale, "Tab changed; action cancelled"));
            }
            let pinned = view.mixed_tabs.is_pinned(&identity);
            let file = view.mixed_editor_file(&identity, cx);
            let external_tab_target = file.as_ref().and_then(|path| {
                Some(SelectedExternalEditorTarget::EditorTab {
                    identity: identity.clone(), pane: expected,
                    relative: path.strip_prefix(view.model.root()).ok()?.to_path_buf(), generation,
                })
            });
            let title_generation = view.agent_title_for_tab(&identity).cloned();
            let can_split = view.can_request_directional_split(&identity, cx);
            let close_others = !view
                .mixed_panes
                .close_unpinned_candidates(&identity, false, view.mixed_tabs.pinned())
                .is_empty();
            let close_right = !view
                .mixed_panes
                .close_unpinned_candidates(&identity, true, view.mixed_tabs.pinned())
                .is_empty();
            let move_left = view.mixed_panes.adjacent_tab(&identity, false).is_some();
            let move_right = view.mixed_panes.adjacent_tab(&identity, true).is_some();

            // Classic order: split, pin, file actions, close. Keep Native-only
            // focus/reordering/move-to-existing-pane commands in a separate group.
            let mut groups = vec![
                vec![
                    (MixedContextAction::SplitRight, "Split Right", can_split),
                    (MixedContextAction::SplitDown, "Split Down", can_split),
                    (MixedContextAction::SplitLeft, "Split Left", can_split),
                    (MixedContextAction::SplitUp, "Split Up", can_split),
                ],
                vec![(
                    MixedContextAction::TogglePin,
                    if pinned { "Unpin Tab" } else { "Pin Tab" },
                    true,
                )],
            ];
            if view.is_preview_tab(&identity) {
                groups[1].insert(0, (MixedContextAction::KeepOpen, "Keep Open", true));
            }
            if matches!(&identity, WorkbenchTabIdentity::Host(_)) {
                groups[0].push((MixedContextAction::OpenExternalTerminal, "Open in External Terminal", view.can_open_external_terminal(&identity)));
                groups[0].push((MixedContextAction::DetachWindow, "Move to New Window", view.can_detach_host_tab(&identity, cx)));
            } else if matches!(&identity, WorkbenchTabIdentity::Editor { .. }) {
                groups[0].push((MixedContextAction::DetachWindow, "Move to New Window", view.can_detach_editor_tab(&identity, cx)));
            }
            if file.is_some() {
                groups[1].extend([
                    (MixedContextAction::ReloadDocument, "Reload Document", true),
                    (
                        MixedContextAction::OpenDefaultApplication,
                        "Open with Default Application",
                        true,
                    ),
                    (MixedContextAction::RevealFile, "Show in file manager", true),
                ]);
                groups.push(vec![
                    (
                        MixedContextAction::ViewFileHistory,
                        "View File History",
                        true,
                    ),
                    (
                        MixedContextAction::CompareLatestRevision,
                        "Compare With Latest Git Revision",
                        true,
                    ),
                    (
                        MixedContextAction::CompareWithBranch,
                        "Compare With Branch...",
                        true,
                    ),
                ]);
            }
            groups.push(vec![
                (MixedContextAction::Close, "Close", true),
                (
                    MixedContextAction::CloseOthers,
                    "Close Others",
                    close_others,
                ),
                (
                    MixedContextAction::CloseToRight,
                    "Close Tabs to the Right",
                    close_right,
                ),
            ]);
            if matches!(&identity, WorkbenchTabIdentity::Host(_)) {
                let mut title_actions = vec![(MixedContextAction::ChangeTitle, "Change Title", view.can_change_host_title(&identity))];
                if let Some(snapshot) = &title_generation {
                    if let Some(state) = &snapshot.title_generation {
                        title_actions.push((MixedContextAction::GenerateTitle, state.menu_label(), view.can_generate_agent_title(snapshot)));
                    }
                }
                groups.push(title_actions);
            }
            groups.push(vec![
                (MixedContextAction::Focus, "Focus", true),
                (MixedContextAction::MoveLeft, "Move left", move_left),
                (MixedContextAction::MoveRight, "Move right", move_right),
                if secondary {
                    (MixedContextAction::FirstPane, if view.mixed_panes.secondary_first() { "Move to second pane" } else { "Move to first pane" }, true)
                } else {
                    (MixedContextAction::SecondPane, if view.mixed_panes.secondary_first() { "Move to first pane" } else { "Move to second pane" }, true)
                },
            ]);
            for (index, group) in groups.into_iter().enumerate() {
                if index > 0 {
                    menu = menu.separator();
                }
                for (action, label, enabled) in group {
                    if action == MixedContextAction::OpenDefaultApplication {
                        if let Some(target) = external_tab_target.clone() {
                            menu = Self::append_selected_external_editor_items(
                                menu, &owner, target, generation, locale, window, cx,
                            );
                        }
                    }
                    let owner = owner.clone();
                    let identity = identity.clone();
                    let file = file.clone();
                    let title_generation = title_generation.clone();
                    menu = menu.item(
                        PopupMenuItem::new(tr(locale, label))
                            .disabled(!enabled)
                            .on_click(move |_, window, cx| {
                                let _ = owner.update(cx, |view, cx| {
                                    if view.mixed_tab_menu_target_is_current(
                                        &identity, expected, generation, cx,
                                    ) && (!action.is_file_action()
                                        || view.mixed_editor_file(&identity, cx) == file)
                                        && (action != MixedContextAction::TogglePin
                                            || view.mixed_tabs.is_pinned(&identity) == pinned)
                                        && (action != MixedContextAction::GenerateTitle
                                            || view.agent_title_for_tab(&identity).and_then(|snapshot| snapshot.title_generation.as_ref())
                                                == title_generation.as_ref().and_then(|snapshot| snapshot.title_generation.as_ref()))
                                    {
                                        view.mixed_tab_context = Some(identity.clone());
                                        view.apply_mixed_tab_context(action, window, cx);
                                    } else {
                                        view.model.set_info_status(tr(
                                            view.settings_menu_locale,
                                            "Tab changed; action cancelled",
                                        ));
                                        cx.notify();
                                    }
                                });
                            }),
                    );
                }
            }
            menu
        }
    }

    pub(super) fn select_kit_branch(&mut self, branch: String, cx: &mut Context<Self>) {
        if !self
            .native_branch_choices()
            .iter()
            .any(|name| name == &branch)
        {
            self.model
                .set_status("Branch list changed; refresh before selecting");
            cx.notify();
            return;
        }
        self.git_branch_input
            .update(cx, |input, cx| input.set_query(&branch, cx));
        self.right_sidebar_view = RightSidebarView::Git;
        self.model.set_status(format!(
            "Selected {branch}. Use Compare or Switch to proceed."
        ));
        cx.notify();
    }

    /// File-system operations on Git tree folders use the same guarded
    /// clipboard as regular Git files. Expand/collapse is a separate action.
    pub(super) fn reveal_git_item_in_explorer(
        &mut self,
        relative: PathBuf,
        is_directory: bool,
        generation: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.workspace_generation != generation {
            return;
        }
        let path = self.model.root().join(&relative);
        // Both tree APIs check every component and refuse symlinks.
        let result = self.tree.as_mut().ok_or_else(|| "Explorer is not ready".to_owned())
            .and_then(|tree| {
                if is_directory {
                    tree.reveal_directory(&relative).map_err(|e| e.to_string())?;
                    Ok(tree.rows().iter().any(|row| row.relative_path == relative))
                } else {
                    tree.reveal(&relative).map_err(|e| e.to_string())
                }
            });
        match result {
            Ok(true) => {
                self.tree_mode = true;
                self.right_sidebar_visible = true;
                self.right_sidebar_view = RightSidebarView::Explorer;
                self.explorer_filter_input.update(cx, |input, cx| input.clear(cx));
                // The filter observer clears old selections. Reveal after
                // that observer, without opening an editor or changing tabs.
                cx.defer_in(window, move |view, _, cx| {
                    if view.workspace_generation != generation
                        || view.right_sidebar_view != RightSidebarView::Explorer
                        || !view.right_sidebar_visible
                        || !view.tree_mode
                        || !view.explorer_filter_input.read(cx).query().trim().is_empty()
                    {
                        return;
                    }
                    let visible = view.visible_explorer_paths(cx);
                    if view.explorer_multi_selection.click(&path, &visible, false, false) {
                        view.prepare_explorer_file_open(&path);
                        if let Some(index) = view.explorer_multi_selection.visible_row_index(&path, &visible) {
                            view.active_explorer_scroll(cx).scroll_to_item(index, gpui::ScrollStrategy::Nearest);
                        }
                        view.model.set_quiet_status("Revealed item in Explorer");
                    } else {
                        view.model.set_status("Item is no longer visible in Explorer");
                    }
                    cx.notify();
                });
                self.save_sidebar_layout(cx);
            }
            Ok(false) => self.model.set_status("Item is excluded or outside the visible Explorer tree"),
            Err(error) => self.model.set_status(format!("Cannot reveal item in Explorer: {error}")),
        }
        cx.notify();
    }

    /// Three mutually exclusive Classic-compatible display-only projections.
    pub(super) fn kit_git_center_merged_visibility_menu(
        owner: gpui::WeakEntity<Self>,
        active: GitMergedBranchVisibility,
        generation: u64,
        locale: alera_gpui_desktop::native_i18n::UiLocale,
    ) -> impl Fn(
        gpui_kit::component::menu::PopupMenu,
        &mut Window,
        &mut Context<gpui_kit::component::menu::PopupMenu>,
    ) -> gpui_kit::component::menu::PopupMenu
           + 'static {
        move |mut menu, _, _| {
            for choice in [
                GitMergedBranchVisibility::ShowAll,
                GitMergedBranchVisibility::HideMergedNames,
                GitMergedBranchVisibility::HideMergedGraph,
            ] {
                let owner = owner.clone();
                menu = menu.item(PopupMenuItem::new(tr(locale, choice.label())).checked(choice == active).on_click(move |_, _, cx| {
                    let _ = owner.update(cx, |view, cx| {
                        view.set_git_graph_merged_visibility(choice, generation, cx);
                    });
                }));
            }
            menu
        }
    }

    /// List exact local and remote merge targets from the same bounded Git
    /// snapshot. The popup is viewport-scrolled, not a large off-screen menu.
    pub(super) fn kit_git_center_merged_target_menu(
        owner: gpui::WeakEntity<Self>,
        source: Option<std::sync::Weak<GitHistorySnapshot>>,
        current: String,
        active: Option<String>,
        generation: u64,
        locale: alera_gpui_desktop::native_i18n::UiLocale,
    ) -> impl Fn(
        gpui_kit::component::menu::PopupMenu,
        &mut Window,
        &mut Context<gpui_kit::component::menu::PopupMenu>,
    ) -> gpui_kit::component::menu::PopupMenu
           + 'static {
        move |mut menu, window, cx| {
            let history = source.as_ref().and_then(std::sync::Weak::upgrade).filter(|history| {
                owner.upgrade().is_some_and(|entity| {
                    let view = entity.read(cx);
                    view.workspace_generation == generation && view.git_history.as_ref()
                        .is_some_and(|current| Arc::ptr_eq(current, history))
                })
            });
            if source.is_some() && history.is_none() { return menu.label(tr(locale, "References changed; reopen this menu")); }
            let branches = history.as_ref().map_or(&[][..], |h| h.branches.as_slice());
            let owner_current = owner.clone();
            menu = menu.item(
                PopupMenuItem::new(format!("{} · {current}", tr(locale, "Current Branch"))).checked(active.is_none())
                .on_click(move |_, _, cx| {
                    let _ = owner_current.update(cx, |view, cx| {
                        view.set_git_graph_merged_target(None, generation, cx);
                    });
                }),
            );
            menu = menu.separator();
            let owner_search = owner.clone();
            menu = menu.item(
                PopupMenuItem::new(tr(locale, "Search Branches...")).on_click(
                    move |_, window, cx| {
                        let owner = owner_search.clone();
                        window.defer(cx, move |window, cx| {
                            let _ = owner.update(cx, |view, cx| {
                                view.open_git_center_branch_picker(
                                    GitGraphBranchPickerMode::MergeTarget, generation, window, cx,
                                );
                            });
                        });
                    },
                ),
            );
            for branch in branches.iter().filter(|branch| !branch.current).take(24) {
                let reference = if branch.remote {
                    format!("refs/remotes/{}", branch.name)
                } else {
                    branch.name.clone()
                };
                let chosen = active.as_deref() == Some(reference.as_str());
                let owner = owner.clone();
                menu = menu.item(PopupMenuItem::new(branch.name.clone()).checked(chosen).on_click(move |_, _, cx| {
                    let _ = owner.update(cx, |view, cx| {
                        view.set_git_graph_merged_target(Some(reference.clone()), generation, cx);
                    });
                }));
            }
            let height = (f32::from(window.viewport_size().height) - 120.0)
                .max(160.0)
                .min(480.0);
            menu.scrollable(true).max_h(px(height))
        }
    }

    pub(super) fn native_branch_choices(&self) -> Vec<String> {
        if self.git_snapshot.is_none() || self.git_loading || !self.git_metadata_queue.ready() { return Vec::new(); }
        let current = self.git_snapshot.as_ref().map(|snapshot| snapshot.branch.as_str());
        let favorites = &self.git_history_options.favorites;
        let mut branches = self.git_local_branches.clone();
        branches.sort_by(|left, right| {
            (current == Some(right.as_str())).cmp(&(current == Some(left.as_str())))
                .then(favorites.contains(right).cmp(&favorites.contains(left)))
                .then_with(|| left.cmp(right))
        });
        branches
    }
}
