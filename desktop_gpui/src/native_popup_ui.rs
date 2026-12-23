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

/// Graph topology supports twelve lanes. Also handle unusually wide merge
/// histories without creating an unbounded context menu.
const MAX_GRAPH_APPLY_MENU_PARENTS: usize = 64;

fn graph_commit_apply_choices(parents: usize) -> Vec<(String, alera_gpui_desktop::git_actions::GitCommitApplyKind, u32)> {
    use alera_gpui_desktop::git_actions::GitCommitApplyKind;
    if parents <= 1 {
        return vec![
            ("Cherry-pick commit (preview and confirm)…".into(), GitCommitApplyKind::CherryPick, 0),
            ("Revert commit (preview and confirm)…".into(), GitCommitApplyKind::Revert, 0),
        ];
    }
    let count = parents.min(MAX_GRAPH_APPLY_MENU_PARENTS) as u32;
    let mut choices = Vec::with_capacity(count as usize * 2);
    for (label, kind) in [("Cherry-pick", GitCommitApplyKind::CherryPick), ("Revert", GitCommitApplyKind::Revert)] {
        for mainline in 1..=count {
            choices.push((format!("{label} merge (mainline parent {mainline})…"), kind, mainline));
        }
    }
    choices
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
    fn append_selected_external_editor_items(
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

    /// GPUI Kit positions, focuses, and dismisses this menu. The callback
    /// revalidates the exact Explorer target at action time to avoid sending
    /// a stale or off-workspace path into file-system operations.
    pub(super) fn kit_explorer_context_menu(
        owner: gpui::WeakEntity<Self>,
        path: Option<PathBuf>,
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
            if let Some(entity) = owner.upgrade() {
                let view = entity.read(cx);
                let generation = view.workspace_generation;
                if let Some(folder) = path.as_ref().filter(|p| p.is_dir() && p.as_path() != view.model.root()) {
                    let clear = view.scoped_git.scope.as_ref().is_some_and(|scope| scope.repository_root() == folder.as_path());
                    let folder = folder.clone();
                    let scope_owner = owner.clone();
                    menu = menu.item(PopupMenuItem::new(tr(locale, if clear { "Clear Source Control Root" } else { "Use As Source Control Root" }))
                        .on_click(move |_, _, cx| {
                            let _ = scope_owner.update(cx, |view, cx| {
                                if view.workspace_generation != generation { return; }
                                if clear {
                                    if view.scoped_git.scope.as_ref().is_some_and(|scope| scope.repository_root() == folder.as_path()) {
                                        view.clear_scoped_git_root(cx);
                                    }
                                } else { view.choose_scoped_git_root(folder.clone(), generation, cx); }
                            });
                        })).separator();
                }
            }
            let external_context = owner.upgrade().and_then(|entity| {
                let view = entity.read(cx);
                let path = path.as_ref()?;
                let relative = path.strip_prefix(view.model.root()).ok()?.to_path_buf();
                let target = if path.is_dir() {
                    SelectedExternalEditorTarget::Directory(relative)
                } else if path.is_file() {
                    SelectedExternalEditorTarget::File(relative)
                } else {
                    return None;
                };
                Some((view.workspace_generation, target))
            });
            for action in Self::explorer_actions_for_path(path.as_deref()) {
                let action_owner = owner.clone();
                let action_path = path.clone();
                menu = menu.item(PopupMenuItem::new(tr(locale, action.label())).on_click(
                    move |_, window, cx| {
                        let _ = action_owner.update(cx, |view, cx| {
                            view.run_kit_explorer_menu_action(action_path.clone(), action, window, cx);
                        });
                    },
                ));
                if let Some((generation, target)) = &external_context {
                    let anchor = if target.is_directory() {
                        ExplorerMenuAction::RevealInFileManager
                    } else {
                        ExplorerMenuAction::OpenDefaultApplication
                    };
                    if action == anchor {
                        menu = Self::append_selected_external_editor_items(
                            menu, &owner, target.clone(), *generation, locale, window, cx,
                        );
                    }
                }
            }
            menu
        }
    }

    fn run_kit_explorer_menu_action(
        &mut self,
        path: Option<PathBuf>,
        action: ExplorerMenuAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings_section.is_some() {
            return;
        }
        if let Some(ref path) = path {
            if !path.starts_with(self.model.root()) || !path.exists() {
                self.model.set_info_status(tr(
                    self.settings_menu_locale,
                    "Explorer item changed; refresh the folder",
                ));
                cx.notify();
                return;
            }
            self.explorer_multi_selection.context_target(path);
        } else {
            self.explorer_multi_selection.clear();
        }
        self.explorer_selection = path.clone();
        self.explorer_delete_confirmed = false;
        self.explorer_delete_pending = None;
        self.explorer_context_menu = Some(ExplorerContextMenu { path });
        self.run_explorer_menu_action(action, window, cx);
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

    /// Shared searchable Kit branch chooser. The footer switches branches;
    /// Source Control fills its explicit comparison/action target only.
    pub(super) fn render_kit_branch_dropdown(
        &self,
        id: &'static str,
        label: String,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let mode = GitGraphBranchPickerMode::SourceControl;
        let generation = self.workspace_generation;
        let short = if label.chars().count() > 36 {
            format!("{}…", label.chars().take(35).collect::<String>())
        } else { label.clone() };
        native_components::select_trigger(id, short, false)
            .compact().tooltip(label)
            .on_click(cx.listener(move |view, _, window, cx| {
                view.open_git_center_branch_picker(mode, generation, window, cx);
            }))
            .into_any_element()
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

    fn explorer_actions_for_path(path: Option<&Path>) -> Vec<ExplorerMenuAction> {
        if let Some(path) = path {
            let mut actions = vec![
                ExplorerMenuAction::File(ExplorerAction::NewFile),
                ExplorerMenuAction::File(ExplorerAction::NewFolder),
                ExplorerMenuAction::Clipboard(ExplorerClipboardMode::Copy),
                ExplorerMenuAction::Clipboard(ExplorerClipboardMode::Cut),
                ExplorerMenuAction::Paste,
                ExplorerMenuAction::CopyAbsolutePath,
                ExplorerMenuAction::CopyRelativePath,
                ExplorerMenuAction::RevealInFileManager,
                ExplorerMenuAction::File(ExplorerAction::Duplicate),
                ExplorerMenuAction::File(ExplorerAction::Move),
                ExplorerMenuAction::File(ExplorerAction::Copy),
            ];
            if path.is_file() {
                actions.extend([
                    ExplorerMenuAction::OpenInAlera,
                    ExplorerMenuAction::OpenInOtherPane,
                    ExplorerMenuAction::OpenDefaultApplication,
                    ExplorerMenuAction::ViewCurrentGitDiff,
                    ExplorerMenuAction::GitHistory,
                    ExplorerMenuAction::CompareLatestRevision,
                    ExplorerMenuAction::CompareWithBranch,
                ]);
            }
            actions.push(ExplorerMenuAction::File(ExplorerAction::Rename));
            if path.is_dir() {
                actions.push(ExplorerMenuAction::CollapseFolder);
            }
            actions.extend([
                ExplorerMenuAction::Refresh,
                ExplorerMenuAction::File(ExplorerAction::Delete),
            ]);
            actions
        } else {
            vec![
                ExplorerMenuAction::File(ExplorerAction::NewFile),
                ExplorerMenuAction::File(ExplorerAction::NewFolder),
                ExplorerMenuAction::Paste,
            ]
        }
    }

    /// File-system operations on Git tree folders use the same guarded
    /// clipboard as regular Git files. Expand/collapse is a separate action.
    fn reveal_git_item_in_explorer(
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
                            view.explorer_scroll.scroll_to_item(index, gpui::ScrollStrategy::Nearest);
                        }
                        view.model.set_status("Revealed item in Explorer");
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

    pub(super) fn kit_git_folder_menu(
        owner: gpui::WeakEntity<Self>,
        folder: FolderKey,
        generation: u64,
    ) -> impl Fn(
        gpui_kit::component::menu::PopupMenu,
        &mut Window,
        &mut Context<gpui_kit::component::menu::PopupMenu>,
    ) -> gpui_kit::component::menu::PopupMenu + 'static {
        move |mut menu, _, cx| {
            let locale = owner
                .upgrade()
                .map(|entity| entity.read(cx).settings_menu_locale)
                .unwrap_or_else(|| UiLocale::from_preference("system"));
            for (label, action) in [
                ("Copy", GitFolderMenuAction::Copy),
                ("Cut", GitFolderMenuAction::Cut),
                ("Paste into this folder", GitFolderMenuAction::Paste),
                ("Reveal folder in file manager", GitFolderMenuAction::Reveal),
                ("Copy relative folder path", GitFolderMenuAction::CopyPath),
            ] {
                if action == GitFolderMenuAction::Reveal {
                    let reveal_owner = owner.clone();
                    let reveal_folder = folder.clone();
                    menu = menu.item(PopupMenuItem::new(tr(locale, "Reveal in Explorer"))
                        .on_click(move |_, window, cx| {
                            let _ = reveal_owner.update(cx, |view, cx| {
                                if view.workspace_generation != generation { return; }
                                let mut options = view.git_sidebar_options.clone();
                                options.filter = view.git_filter_input.read(cx).query().to_owned();
                                let item = GitSidebarSelectionItem::Folder(reveal_folder.clone());
                                let visible = view.git_snapshot.as_ref().is_some_and(|snapshot| {
                                    layout_git_sidebar(&snapshot.visible_rows(""), &options)
                                        .visible_items().contains(&item)
                                });
                                if !visible {
                                    view.model.set_status("Git folder changed; refresh before continuing");
                                    cx.notify();
                                    return;
                                }
                                view.reveal_git_item_in_explorer(reveal_folder.1.clone(), true, generation, window, cx);
                            });
                        }));
                }
                let owner = owner.clone();
                let folder = folder.clone();
                menu = menu.item(PopupMenuItem::new(tr(locale, label)).on_click(move |_, _, cx| {
                    let _ = owner.update(cx, |view, cx| {
                        if view.workspace_generation == generation {
                            view.run_git_folder_menu_action(folder.clone(), action, cx);
                        }
                    });
                }));
            }
            menu
        }
    }

    /// Classic-style Git Graph branch context menu. Keep presentation in
    /// GPUI Kit and route every action through Workbench's existing handlers.
    /// Git file actions live in GPUI Kit's contextual menu rather than a
    /// permanent row of icons. Stage/Unstage work on selected files in the
    /// target area; destructive discard always requires a second click.
    pub(super) fn kit_git_change_menu(
        owner: gpui::WeakEntity<Self>,
        row: alera_gpui_desktop::git_inspect::GitChangeRow,
        discard_armed: bool,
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
            let mut actions = vec![
                ("Preview changes", GitChangeMenuAction::Preview),
                (
                    "Open worktree file in Alera",
                    GitChangeMenuAction::OpenWorkingFile,
                ),
                (
                    "Open in Other Pane",
                    GitChangeMenuAction::OpenWorkingFileBeside,
                ),
                (
                    "Open worktree file externally",
                    GitChangeMenuAction::OpenExternal,
                ),
                ("Copy", GitChangeMenuAction::CopyFiles),
                ("Cut", GitChangeMenuAction::CutFiles),
                ("Paste into containing folder", GitChangeMenuAction::PasteFiles),
                ("Reveal worktree file in file manager", GitChangeMenuAction::RevealFile),
                ("Copy relative path", GitChangeMenuAction::CopyPath),
            ];
            if matches!(
                row.area,
                alera_gpui_desktop::git_inspect::GitChangeArea::Staged
                    | alera_gpui_desktop::git_inspect::GitChangeArea::Changes
            ) {
                actions.push((
                    "Open Git original in read-only tab (HEAD / Index)",
                    GitChangeMenuAction::Original,
                ));
            }
            // Git paths can be tracked even after deletion; unlike Explorer,
            // the History action must not require an existing worktree file.
            if row.area != alera_gpui_desktop::git_inspect::GitChangeArea::Untracked {
                actions.push(("View File History", GitChangeMenuAction::History));
                actions.push(("Compare With Latest Git Revision", GitChangeMenuAction::CompareLatestRevision));
                actions.push(("Compare With Branch...", GitChangeMenuAction::CompareWithBranch));
            } else {
                actions.push(("Add to .gitignore", GitChangeMenuAction::AddToGitIgnore));
            }
            if row.area.can_stage() {
                actions.push(("Stage selected", GitChangeMenuAction::Stage));
            }
            if row.area.can_unstage() {
                actions.push(("Unstage selected", GitChangeMenuAction::Unstage));
            }
            if row.area == alera_gpui_desktop::git_inspect::GitChangeArea::Untracked {
                actions.push((
                    "Move untracked file(s) to Recycle Bin (confirm)",
                    GitChangeMenuAction::TrashUntracked,
                ));
            }
            if row.area == alera_gpui_desktop::git_inspect::GitChangeArea::Changes {
                actions.push((
                    if discard_armed {
                        "Confirm Discard unstaged changes"
                    } else {
                        "Discard unstaged changes (confirm)"
                    },
                    GitChangeMenuAction::Discard,
                ));
            }
            for (label, action) in actions {
                if matches!(action, GitChangeMenuAction::OpenExternal | GitChangeMenuAction::RevealFile) {
                    // Classic distinguishes the system file association from
                    // the configured editor, and its internal Explorer from
                    // the system file manager. Keep both independent actions.
                    let default_owner = owner.clone();
                    let default_row = row.clone();
                    let reveal = action == GitChangeMenuAction::RevealFile;
                    let title = if reveal { "Reveal in Explorer" } else { "Open with Default Application" };
                    menu = menu.item(
                        PopupMenuItem::new(tr(locale, title))
                            .on_click(move |_, window, cx| {
                                let _ = default_owner.update(cx, |view, cx| {
                                    if view.workspace_generation != generation {
                                        return;
                                    }
                                    let mut options = view.git_sidebar_options.clone();
                                    options.filter = view.git_filter_input.read(cx).query().to_owned();
                                    let visible = view.git_snapshot.as_ref().is_some_and(|snapshot| {
                                        layout_git_sidebar(&snapshot.visible_rows(""), &options)
                                            .visible_files()
                                            .contains(&default_row)
                                    });
                                    if !visible {
                                        view.git_action_status = "Git change list changed; refresh before continuing".into();
                                        cx.notify();
                                        return;
                                    }
                                    let path = view.model.root().join(&default_row.relative);
                                    if reveal {
                                        view.reveal_git_item_in_explorer(default_row.relative.clone(), false, generation, window, cx);
                                    } else {
                                        view.open_default_workspace_file(&path, cx);
                                    }
                                });
                            }),
                    );
                }
                if action == GitChangeMenuAction::OpenExternal {
                    menu = Self::append_selected_external_editor_items(
                        menu, &owner, SelectedExternalEditorTarget::GitChange(row.clone()),
                        generation, locale, window, cx,
                    );
                    // Supported Hosts use the installed-only named action.
                    // Keep the generic compatibility entry for older Hosts.
                    if owner.upgrade().is_some_and(|entity| {
                        entity.read(cx).settings_extra_values.contains_key("editor.externalEditor")
                    }) {
                        continue;
                    }
                }
                let owner = owner.clone();
                let row = row.clone();
                menu = menu.item(PopupMenuItem::new(tr(locale, label)).on_click(move |_, window, cx| {
                    let _ = owner.update(cx, |view, cx| {
                        if view.workspace_generation == generation {
                            view.run_git_change_menu_action(row.clone(), action, window, cx);
                        }
                    });
                }));
            }
            menu
        }
    }

    /// A true History Tab perspective popup: presets and exact snapshot refs,
    /// with no mutable Git actions and no ad-hoc text revspec execution.
    pub(super) fn kit_git_center_perspective_menu(
        owner: gpui::WeakEntity<Self>,
        branches: Vec<GitBranchRow>,
        active: GitGraphCenterPerspective,
        generation: u64,
    ) -> impl Fn(
        gpui_kit::component::menu::PopupMenu,
        &mut Window,
        &mut Context<gpui_kit::component::menu::PopupMenu>,
    ) -> gpui_kit::component::menu::PopupMenu
           + 'static {
        move |mut menu, window, _| {
            menu = menu.label("Git History perspective");
            for (label, choice) in [
                ("Current branch", GitGraphCenterPerspective::Current),
                ("All branches", GitGraphCenterPerspective::AllBranches),
                ("Favorite branches", GitGraphCenterPerspective::Favorites),
            ] {
                let owner = owner.clone();
                let selected = choice == active;
                menu = menu.item(
                    PopupMenuItem::new(format!("{}{}", if selected { "✓ " } else { "" }, label))
                        .on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |view, cx| {
                                view.select_git_graph_center_perspective(
                                    choice.clone(),
                                    generation,
                                    cx,
                                );
                            });
                        }),
                );
            }
            menu = menu.separator();
            menu = menu.label("Choose a branch (read-only)");
            let owner_search = owner.clone();
            menu = menu.item(PopupMenuItem::new("Search all loaded branches…").on_click(
                move |_, window, cx| {
                    let owner = owner_search.clone();
                        window.defer(cx, move |window, cx| {
                            let _ = owner.update(cx, |view, cx| {
                                view.open_git_center_branch_picker(
                                    GitGraphBranchPickerMode::Perspective, generation, window, cx,
                                );
                            });
                        });
                },
            ));
            menu = menu.label(format!(
                "{} refs available · first 24 shown",
                branches.len()
            ));
            for branch in branches.iter().take(24) {
                let choice = GitGraphCenterPerspective::Branch {
                    name: branch.name.clone(),
                    remote: branch.remote,
                };
                let selected = choice == active;
                let title = format!(
                    "{}{}{}",
                    if selected {
                        "✓ "
                    } else if branch.favorite {
                        "★ "
                    } else {
                        ""
                    },
                    if branch.remote { "Remote: " } else { "Local: " },
                    branch.name
                );
                let owner = owner.clone();
                menu = menu.item(PopupMenuItem::new(title).on_click(move |_, _, cx| {
                    let _ = owner.update(cx, |view, cx| {
                        view.select_git_graph_center_perspective(choice.clone(), generation, cx);
                    });
                }));
            }
            // Keep all bounded refs accessible without extending beyond the
            // window height, even for repositories with 80 branches.
            let height = (f32::from(window.viewport_size().height) - 120.0)
                .max(160.0)
                .min(480.0);
            menu.scrollable(true).max_h(px(height))
        }
    }

    /// Three mutually exclusive Classic-compatible display-only projections.
    pub(super) fn kit_git_center_merged_visibility_menu(
        owner: gpui::WeakEntity<Self>,
        active: GitMergedBranchVisibility,
        generation: u64,
    ) -> impl Fn(
        gpui_kit::component::menu::PopupMenu,
        &mut Window,
        &mut Context<gpui_kit::component::menu::PopupMenu>,
    ) -> gpui_kit::component::menu::PopupMenu
           + 'static {
        move |mut menu, _, _| {
            menu = menu.label("Merged Branch Visibility");
            for choice in [
                GitMergedBranchVisibility::ShowAll,
                GitMergedBranchVisibility::HideMergedNames,
                GitMergedBranchVisibility::HideMergedGraph,
            ] {
                let owner = owner.clone();
                let label = format!(
                    "{}{}",
                    if choice == active { "✓ " } else { "" },
                    choice.label()
                );
                menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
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
            if source.is_some() && history.is_none() { return menu.label("References changed; reopen menu"); }
            let branches = history.as_ref().map_or(&[][..], |h| h.branches.as_slice());
            menu = menu.label("Merged Into (read-only)");
            let owner_current = owner.clone();
            menu = menu.item(
                PopupMenuItem::new(format!(
                    "{}Current: {}",
                    if active.is_none() { "✓ " } else { "" },
                    current
                ))
                .on_click(move |_, _, cx| {
                    let _ = owner_current.update(cx, |view, cx| {
                        view.set_git_graph_merged_target(None, generation, cx);
                    });
                }),
            );
            menu = menu.separator();
            let owner_search = owner.clone();
            menu = menu.item(
                PopupMenuItem::new("Search all merged-into targets…").on_click(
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
            menu = menu.label(format!(
                "{} refs available · first 24 shown",
                branches.len()
            ));
            for branch in branches.iter().filter(|branch| !branch.current).take(24) {
                let reference = if branch.remote {
                    format!("refs/remotes/{}", branch.name)
                } else {
                    branch.name.clone()
                };
                let title = format!(
                    "{}{}{}",
                    if active.as_deref() == Some(reference.as_str()) {
                        "✓ "
                    } else {
                        ""
                    },
                    if branch.remote { "Remote: " } else { "Local: " },
                    branch.name
                );
                let owner = owner.clone();
                menu = menu.item(PopupMenuItem::new(title).on_click(move |_, _, cx| {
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

    /// Compare both complete committed tips without checking out any branch.
    /// The center Graph supports both local and remote refs, in either direction.
    pub(super) fn kit_git_center_compare_menu(
        owner: gpui::WeakEntity<Self>,
        source: Option<std::sync::Weak<GitHistorySnapshot>>,
        selected_ref: Option<String>,
        generation: u64,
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
            if source.is_some() && history.is_none() { return menu.label("References changed; reopen menu"); }
            let branches = history.as_ref().map_or(&[][..], |h| h.branches.as_slice());
            let selected_branch = selected_ref.as_deref().and_then(|reference| {
                branches.iter()
                    .find(|branch| {
                        if branch.current { return false; }
                        let key = if branch.remote {
                            format!("refs/remotes/{}", branch.name)
                        } else {
                            branch.name.clone()
                        };
                        key == reference || (!branch.remote && format!("refs/heads/{}", key) == reference)
                    })
                    .map(|branch| if branch.remote {
                        format!("refs/remotes/{}", branch.name)
                    } else {
                        branch.name.clone()
                    })
            });
            menu = menu.label("Compare branches (read-only)");
            if let Some(selected) = selected_branch {
                for (label, direction) in [
                    (
                        "HEAD -> selected (committed tips)",
                        CompareDirection::CurrentToSelected,
                    ),
                    (
                        "Selected -> HEAD (committed tips)",
                        CompareDirection::SelectedToCurrent,
                    ),
                ] {
                    let owner = owner.clone();
                    let branch = selected.clone();
                    menu = menu.item(PopupMenuItem::new(format!("{label} · {branch}")).on_click(
                        move |_, _, cx| {
                            let _ = owner.update(cx, |view, cx| {
                                view.compare_git_graph_center_branch(
                                    branch.clone(),
                                    direction,
                                    generation,
                                    cx,
                                );
                            });
                        },
                    ));
                }
                menu = menu.separator();
            }
            menu = menu.label("Compare with HEAD");
            let owner_search = owner.clone();
            menu = menu.item(
                PopupMenuItem::new("Search local or remote branches to compare...").on_click(
                    move |_, window, cx| {
                        let owner = owner_search.clone();
                        window.defer(cx, move |window, cx| {
                            let _ = owner.update(cx, |view, cx| {
                                view.open_git_center_branch_picker(
                                    GitGraphBranchPickerMode::Compare, generation, window, cx,
                                );
                            });
                        });
                    },
                ),
            );
            let mut added = 0usize;
            for branch in branches
                .iter()
                .filter(|branch| !branch.current)
                .take(24)
            {
                added += 1;
                let owner = owner.clone();
                let branch_name = if branch.remote {
                    format!("refs/remotes/{}", branch.name)
                } else {
                    branch.name.clone()
                };
                let display_name = format!(
                    "{}{}{}",
                    if branch.favorite { "★ " } else { "" },
                    if branch.remote { "Remote: " } else { "Local: " },
                    branch.name
                );
                menu = menu.item(
                    PopupMenuItem::new(display_name)
                    .on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |view, cx| {
                            view.compare_git_graph_center_branch(
                                branch_name.clone(),
                                CompareDirection::CurrentToSelected,
                                generation,
                                cx,
                            );
                        });
                    }),
                );
            }
            if added == 0 {
                menu = menu.label("No other branches in this perspective");
            }
            let height = (f32::from(window.viewport_size().height) - 120.0)
                .max(160.0)
                .min(480.0);
            menu.scrollable(true).max_h(px(height))
        }
    }

    /// Commit context actions all use exact, explicitly reviewed targets.
    /// The menu is scrollable so all actions remain accessible in small windows.
    pub(super) fn kit_git_graph_commit_menu(
        owner: gpui::WeakEntity<Self>,
        target: GraphCommitTarget,
        parents: usize,
    ) -> impl Fn(
        gpui_kit::component::menu::PopupMenu,
        &mut Window,
        &mut Context<gpui_kit::component::menu::PopupMenu>,
    ) -> gpui_kit::component::menu::PopupMenu
           + 'static {
        move |mut menu, window, _| {
            let oid = target.source.commit_oid.clone();
            let subject = target.subject.clone();
            let preview = owner.clone();
            let preview_target = target.clone();
            menu = menu.item(PopupMenuItem::new("Preview commit changes").on_click(
                move |_, _, cx| {
                    let _ = preview.update(cx, |view, cx| {
                        if preview_target.current_in(view) {
                            view.preview_git_graph_commit(preview_target.source.commit_oid.clone(), cx);
                        } else {
                            view.model
                                .set_status("Commit list changed; refresh Git Graph");
                            cx.notify();
                        }
                    });
                },
            ));
            {
                for operation in [GitGraphNamedOperation::Branch,GitGraphNamedOperation::LightweightTag,GitGraphNamedOperation::AnnotatedTag {message:String::new()},GitGraphNamedOperation::Worktree] {
                    if target.scope.is_some() && !operation.allows_scoped_creation() { continue; }
                    let owner = owner.clone();
                    let target = target.clone();
                    menu = menu.item(PopupMenuItem::new(format!("{}…",operation.label())).on_click(move |_,window,cx|{
                        let owner = owner.clone();
                        let target = target.clone();
                        let operation = operation.clone();
                        window.defer(cx,move |window,cx|{ let _ = owner.update(cx,|view,cx|view.open_graph_named_dialog(target,operation,window,cx)); });
                    }));
                }
            }
            menu = menu.separator();
            if target.has_reviewed_repository() {
                if parents > MAX_GRAPH_APPLY_MENU_PARENTS {
                    menu = menu.item(PopupMenuItem::new(format!(
                        "Showing first {MAX_GRAPH_APPLY_MENU_PARENTS} of {parents} merge parents"
                    )).disabled(true));
                }
                for (title,kind,mainline) in graph_commit_apply_choices(parents) {
                    let owner = owner.clone();
                    let target = target.clone();
                    menu = menu.item(PopupMenuItem::new(title).on_click(move |_,window,cx|{
                        let owner=owner.clone();
                        let target=target.clone();
                        window.defer(cx,move |window,cx|{let _=owner.update(cx,|view,cx|view.open_graph_commit_review(target,GitGraphCommitOperation::Apply {kind,mainline},window,cx));});
                    }));
                }
            }
            if target.has_reviewed_repository() {
                for operation in [GitGraphCommitOperation::Checkout, GitGraphCommitOperation::Merge, GitGraphCommitOperation::Rebase, GitGraphCommitOperation::SoftReset, GitGraphCommitOperation::MixedReset, GitGraphCommitOperation::HardReset, GitGraphCommitOperation::Drop] {
                    if operation == GitGraphCommitOperation::Drop && parents != 1 { continue; }
                    let owner = owner.clone();
                    let target = target.clone();
                    menu = menu.item(PopupMenuItem::new(format!("{}…",operation.label())).on_click(move |_,window,cx|{
                        let owner = owner.clone();
                        let target = target.clone();
                        window.defer(cx,move |window,cx|{
                            let _ = owner.update(cx,|view,cx| view.open_graph_commit_review(target,operation,window,cx));
                        });
                    }));
                }
            }
            menu = menu.separator();
            let archive_owner = owner.clone();
            let archive_target = target.clone();
            menu = menu.item(PopupMenuItem::new("Create Archive (ZIP / TAR)…").on_click(move |_,window,cx|{
                let owner = archive_owner.clone();
                let target = archive_target.clone();
                window.defer(cx,move |_,cx|{ let _ = owner.update(cx,|view,cx|view.begin_graph_archive(target,cx)); });
            }));
            let hash = oid.clone();
            menu = menu.item(
                PopupMenuItem::new("Copy commit hash").on_click(move |_, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(hash.clone()));
                }),
            );
            let copy_subject = subject.clone();
            menu = menu.item(PopupMenuItem::new("Copy commit subject").on_click(
                move |_, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_subject.clone()));
                },
            ));
            let height = (f32::from(window.viewport_size().height)-120.).clamp(160.,480.);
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

#[cfg(test)]
mod graph_commit_apply_menu_tests {
    use super::*;
    use alera_gpui_desktop::git_actions::GitCommitApplyKind;

    #[test]
    fn root_and_single_parent_have_ordinary_reviewed_actions() {
        for parents in [0, 1] {
            let choices = graph_commit_apply_choices(parents);
            assert_eq!(choices.len(), 2);
            assert_eq!((choices[0].1, choices[0].2), (GitCommitApplyKind::CherryPick, 0));
            assert_eq!((choices[1].1, choices[1].2), (GitCommitApplyKind::Revert, 0));
        }
    }

    #[test]
    fn every_supported_merge_parent_is_selectable_and_menu_is_bounded() {
        for parents in [2, 3, 12, 64] {
            let choices = graph_commit_apply_choices(parents);
            assert_eq!(choices.len(), parents * 2);
            for index in 0..parents {
                let mainline = (index + 1) as u32;
                assert_eq!((choices[index].1, choices[index].2), (GitCommitApplyKind::CherryPick, mainline));
                assert_eq!((choices[parents + index].1, choices[parents + index].2), (GitCommitApplyKind::Revert, mainline));
                assert!(choices[index].0.contains(&format!("parent {mainline}")));
                assert!(choices[parents + index].0.contains(&format!("parent {mainline}")));
            }
        }
        assert_eq!(graph_commit_apply_choices(usize::MAX).len(), MAX_GRAPH_APPLY_MENU_PARENTS * 2);
    }
}
