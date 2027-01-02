//! Dashboard layout, measured lanes and agent card presentation.

use super::{activity_feed, history_view::history_panel, *};

pub(crate) fn panel(view: &Workbench, cx: &mut Context<Workbench>) -> gpui::AnyElement {
    let locale = crate::native_ui_language::ui_locale(cx);
    if view.global_agent_history_open {
        return history_panel(view, cx);
    }
    let fresh = !view.terminals.session_list_is_stale();
    let search = view
        .global_agent_search_input
        .read(cx)
        .query()
        .trim()
        .to_lowercase();
    let selected_types = view.agent_activity.type_filter.snapshot();
    let needs_review_count = view
        .terminals
        .sessions
        .iter()
        .filter(|session| {
            view.agent_activity
                .type_filter
                .matches(session.agent_type.as_deref().unwrap_or(""))
                && alera_gpui_desktop::agent_status_visual::AgentVisualState::needs_host_review(
                    session, fresh,
                )
        })
        .count();
    let scoped = view
        .terminals
        .sessions
        .iter()
        .filter(|session| {
            session.running
                && session.agent_type.is_some()
                && (!view.global_agent_needs_review_only
                    || alera_gpui_desktop::agent_status_visual::AgentVisualState::needs_host_review(
                        session, fresh,
                    ))
                && (view.global_agent_needs_review_only
                    || view.global_agent_show_hidden
                    || !view.global_agent_hidden.contains(&(
                        session.handle.clone(),
                        session.workspace_id.clone(),
                        session.tab_id.clone(),
                    )))
        })
        .filter(|session| {
            if search.is_empty() {
                return true;
            }
            let catalog = view.runtime_catalog.as_ref();
            let workspace = catalog.and_then(|catalog| {
                catalog
                    .workspaces
                    .iter()
                    .find(|workspace| workspace.id == session.workspace_id)
            });
            let project = workspace.and_then(|workspace| {
                catalog.and_then(|catalog| {
                    catalog
                        .projects
                        .iter()
                        .find(|project| project.id == workspace.project_id)
                })
            });
            let context = session.agent_context.as_ref();
            let text = format!(
                "{} {} {} {} {}",
                project.map(|p| p.name.as_str()).unwrap_or(""),
                workspace.map(|w| w.name.as_str()).unwrap_or(""),
                session.agent_type.as_deref().unwrap_or(""),
                context.map(|c| c.goal.as_str()).unwrap_or(""),
                context.map(|c| c.progress.as_str()).unwrap_or("")
            )
            .to_lowercase();
            search.split_whitespace().all(|term| text.contains(term))
        })
        .collect::<Vec<_>>();
    let type_options = alera_gpui_desktop::agent_type_filter::build_agent_type_filter_options(
        scoped
            .iter()
            .map(|session| session.agent_type.as_deref().unwrap_or("")),
        &selected_types,
        |key| activity_feed::filter_agent_label(locale, key),
    );
    let selected_labels: Vec<String> = type_options
        .iter()
        .filter(|option| option.selected)
        .map(|option| option.label.clone())
        .collect();
    let mut sessions = scoped
        .into_iter()
        .filter(|session| {
            view.agent_activity
                .type_filter
                .matches(session.agent_type.as_deref().unwrap_or(""))
        })
        .take(128)
        .collect::<Vec<_>>();
    // Match Flutter Kanban ordering: status columns, then persisted Host Tab
    // pins at the top of their own column, then most recently updated Agents.
    sort_dashboard_sessions(&mut sessions, &view.host_pin_snapshots);
    sort_dashboard_done_peers(&mut sessions, &view.agent_completion_acknowledgements);

    let list_shown = view.agent_activity.list_shown();

    let mut create_form = div().h(px(0.0)).into_any_element();
    if view.global_agent_create_open {
        let mut form = div()
            .id("global-agent-create-form")
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .rounded_md()
            .border_1()
            .border_color(rgb(BORDER))
            .child(
                native_components::compact_action(
                    "global-agent-refresh-launch-choices",
                    tr(locale, "Refresh choices"),
                    !view.global_agent_create_busy
                        && !view.mcp_host_workspaces_loading
                        && !view.installed_agent_clis_loading
                        && !view.agent_profiles_loading,
                )
                .child(icon(UiIcon::Refresh, 12.0, MUTED))
                .on_click(cx.listener(|view, _, _, cx| {
                    view.global_agent_create_picker = None;
                    view.refresh_mcp_host_workspaces(cx);
                    view.refresh_installed_agent_clis(cx);
                    view.refresh_agent_profiles(cx);
                })),
            );
        // The RuntimeStore owns Project membership. Only catalog workspaces
        // also registered in the live Host are offered for launch.
        let catalog = view.runtime_catalog.as_ref();
        let registered = |id: &str| view.mcp_host_workspaces.iter().any(|w| w.id == id);
        let projects: Vec<(String, String)> = catalog
            .map(|catalog| {
                catalog
                    .projects
                    .iter()
                    .filter(|project| {
                        catalog.workspaces.iter().any(|workspace| {
                            !workspace.is_archived
                                && workspace.project_id == project.id
                                && registered(&workspace.id)
                        })
                    })
                    .map(|project| (project.id.clone(), project.name.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let workspaces: Vec<(String, String)> = catalog
            .into_iter()
            .flat_map(|catalog| catalog.workspaces.iter())
            .filter(|workspace| {
                !workspace.is_archived
                    && registered(&workspace.id)
                    && view.global_agent_create_project.as_deref()
                        == Some(workspace.project_id.as_str())
            })
            .map(|workspace| (workspace.id.clone(), workspace.name.clone()))
            .collect();
        let agents = dashboard_installed_choices(&view.installed_agent_clis);
        let mut profiles = vec![(
            String::new(),
            tr(view.settings_menu_locale, "Default (same as New Tab)"),
        )];
        profiles.extend(
            view.agent_profiles
                .iter()
                .filter(|profile| {
                    view.global_agent_create_agent
                        .as_deref()
                        .is_some_and(|agent| {
                            alera_core::agent_descriptor::canonical_agent_id(&profile.agent_type)
                                == Some(agent)
                        })
                })
                .map(|profile| (profile.id.clone(), profile.name.clone())),
        );
        let locked = view.global_agent_create_busy || view.global_agent_create_journal.is_some();
        let stage_count = if profiles.len() > 1 || view.global_agent_create_profile.is_some() {
            4
        } else {
            3
        };
        let selected = [
            view.global_agent_create_project.as_deref(),
            view.global_agent_create_workspace.as_deref(),
            view.global_agent_create_agent.as_deref(),
            Some(view.global_agent_create_profile.as_deref().unwrap_or("")),
        ];
        let choices = [&projects, &workspaces, &agents, &profiles];
        let labels = ["Project", "Workspace", "Agent", "Profile (optional)"];
        let mut selectors = div().w_full().flex().flex_wrap().gap_2();
        for stage in 0..stage_count {
            let current = choices[stage]
                .iter()
                .find(|(id, _)| Some(id.as_str()) == selected[stage]);
            let enabled = !locked
                && (stage != 2 || !view.installed_agent_clis_loading)
                && (stage != 3 || !view.agent_profiles_loading)
                && (stage == 0
                    || choices[stage - 1]
                        .iter()
                        .any(|(id, _)| Some(id.as_str()) == selected[stage - 1]));
            let open = enabled && view.global_agent_create_picker == Some(stage as u8);
            let trigger = native_components::select_trigger(
                ("global-create-select", stage),
                format!(
                    "{}: {}",
                    tr(locale, labels[stage]),
                    current
                        .map(|(_, name)| name.as_str())
                        .unwrap_or(&tr(locale, "Select"))
                ),
                open,
            )
            .disabled(!enabled);
            if !enabled {
                selectors = selectors.child(trigger);
                continue;
            }
            let stage = stage as u8;
            let mut picker = gpui_kit::component::popover::Popover::new((
                "global-create-picker",
                stage as usize,
            ))
            .trigger(trigger)
            .open(open)
            .w(px(320.0))
            .on_open_change(cx.listener(move |view, next: &bool, window, cx| {
                if *next {
                    if view.global_agent_create_busy
                        || view.global_agent_create_journal.is_some()
                        || !view.global_agent_create_open
                        || !view.global_agent_maximized
                        || view.global_agent_history_open
                    {
                        return;
                    }
                    view.global_agent_create_picker = Some(stage);
                    view.global_agent_create_filter_input
                        .update(cx, |input, cx| input.clear(cx));
                    cx.defer_in(window, move |view, window, cx| {
                        if view.global_agent_create_picker == Some(stage)
                            && view.global_agent_create_open
                            && view.global_agent_maximized
                            && !view.global_agent_history_open
                            && !view.global_agent_create_busy
                            && view.global_agent_create_journal.is_none()
                        {
                            window.focus(
                                &view
                                    .global_agent_create_filter_input
                                    .read(cx)
                                    .focus_handle(cx),
                                cx,
                            );
                        }
                    });
                } else if view.global_agent_create_picker == Some(stage) {
                    view.global_agent_create_picker = None;
                }
                cx.notify();
            }));
            if open {
                let query = view
                    .global_agent_create_filter_input
                    .read(cx)
                    .query()
                    .trim()
                    .to_lowercase();
                let mut options = div()
                    .id(("global-create-options", stage as usize))
                    .max_h(px(220.0))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_1();
                let mut count = 0;
                for (index, (id, name)) in choices[stage as usize].iter().enumerate() {
                    if !query
                        .split_whitespace()
                        .all(|term| name.to_lowercase().contains(term))
                    {
                        continue;
                    }
                    count += 1;
                    let id = id.clone();
                    let current = selected[stage as usize] == Some(id.as_str());
                    options = options.child(
                        gpui_kit::component::list::ListItem::new(("global-create-option", index))
                            .w_full()
                            .min_w_0()
                            .text_sm()
                            .selected(current)
                            .accessibility_label(name.clone())
                            .child(div().min_w_0().truncate().child(name.clone()))
                            .on_click(cx.listener(move |view, _, _, cx| {
                                // Guard against a queued click from a dismissed or
                                // replaced picker as well as a concurrent launch.
                                if view.global_agent_create_picker != Some(stage)
                                    || view.global_agent_create_busy
                                    || view.global_agent_create_journal.is_some()
                                    || !view.global_agent_create_open
                                    || !view.global_agent_maximized
                                    || view.global_agent_history_open
                                {
                                    return;
                                }
                                match stage {
                                    0 => {
                                        view.global_agent_create_project = Some(id.clone());
                                        view.global_agent_create_workspace = None;
                                        view.global_agent_create_agent = None;
                                        view.global_agent_create_profile = None;
                                    }
                                    1 => {
                                        view.global_agent_create_workspace = None;
                                        view.global_agent_create_agent = None;
                                        view.global_agent_create_profile = None;
                                        view.select_global_agent_create_workspace(&id, cx);
                                    }
                                    2 => {
                                        view.global_agent_create_agent = Some(id.clone());
                                        view.global_agent_create_profile = None;
                                    }
                                    _ => {
                                        view.global_agent_create_profile =
                                            (!id.is_empty()).then(|| id.clone())
                                    }
                                }
                                view.global_agent_create_prompt_input
                                    .update(cx, |input, cx| input.clear(cx));
                                view.global_agent_create_picker = None;
                                cx.notify();
                            })),
                    );
                }
                if count == 0 {
                    options = options.child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(tr(locale, "No matching choices")),
                    );
                }
                picker = picker.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(view.global_agent_create_filter_input.clone())
                        .child(options),
                );
            }
            selectors = selectors.child(picker);
        }
        form = form.child(selectors);
        if view.installed_agent_clis_loading || agents.is_empty() {
            form = form.child(div().text_xs().text_color(rgb(MUTED)).child(
                if view.installed_agent_clis_loading {
                    tr(locale, "Detecting installed Agents…")
                } else {
                    tr(
                        locale,
                        "No installed Agents detected. Check Settings or refresh choices.",
                    )
                },
            ));
        }
        if view.global_agent_create_profile.is_some() {
            form = form
                .child(div().text_xs().text_color(rgb(MUTED)).child(tr(
                    locale,
                    "Initial task (Profile's Host credentials and settings apply)",
                )))
                .child(view.global_agent_create_prompt_input.clone());
        }
        form = form
            .child(
                native_components::action_button(
                    "global-agent-create-submit",
                    tr(locale, "Launch in selected Worktree"),
                    true,
                    false,
                )
                .loading(view.global_agent_create_busy)
                .disabled(
                    locked
                        || view.agent_launch_busy
                        || view.terminal_create_flow.is_active()
                        || view.mcp_host_workspaces_loading
                        || view.installed_agent_clis_loading
                        || (view.global_agent_create_profile.is_some()
                            && view.agent_profiles_loading)
                        || !dashboard_create_choices_ready(&choices, &selected),
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    view.launch_global_agent(cx);
                })),
            )
            .child(
                div()
                    .id("global-agent-create-status")
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(tr_message(locale, &view.global_agent_create_status)),
            );
        if view.global_agent_create_journal.is_some() {
            form = form
                .child(
                    native_components::compact_action(
                        "global-agent-create-recheck",
                        tr(
                            locale,
                            "Recheck existing Host sessions (no duplicate launch)",
                        ),
                        !view.terminal_list_loading && !view.global_agent_create_busy,
                    )
                    .loading(view.terminal_list_loading)
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.global_agent_create_ack_armed = false;
                        view.refresh_terminals(cx);
                    })),
                )
                .child(
                    native_components::action_button(
                        "global-agent-create-acknowledge",
                        if view.global_agent_create_ack_armed {
                            tr(locale, "Confirm acknowledge (does NOT stop PTY)")
                        } else {
                            tr(locale, "Acknowledge uncertain launch after inspection")
                        },
                        false,
                        view.global_agent_create_ack_armed,
                    )
                    .disabled(view.global_agent_create_busy)
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.acknowledge_global_agent_create(cx);
                    })),
                );
        }
        form = form.child(
            native_components::compact_action(
                "global-agent-create-close",
                tr(locale, "Hide creator (keeps pending Host operation)"),
                true,
            )
            .on_click(cx.listener(|view, _, _, cx| {
                view.global_agent_create_picker = None;
                view.global_agent_create_ack_armed = false;
                view.global_agent_create_open = false;
                cx.notify();
            })),
        );
        create_form = form.into_any_element();
    }

    let list = div()
        .id("global-live-agent-sessions")
        .when(view.global_agent_maximized, |list| list.flex_1().min_h_0())
        .when(!view.global_agent_maximized, |list| {
            list.h(px(if view.global_agent_create_open {
                580.0
            } else {
                340.0
            }))
            .flex_shrink_0()
        })
        .when(!view.global_agent_maximized, |panel| {
            panel.overflow_y_scroll()
        })
        .px_3()
        .py_2()
        .flex()
        .flex_col()
        .gap_2()
        .border_b_1()
        .border_color(rgb(BORDER))
        // One compact tool row; column headers own the status/counts.
        .child(
            div()
                .id("global-agent-toolbar")
                .w_full()
                .min_h(px(36.0))
                .flex()
                .items_center()
                .gap_3()
                .border_b_1()
                .border_color(rgb(BORDER))
                .child(
                    div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(if list_shown {
                            tr(view.settings_menu_locale, "Agents")
                        } else {
                            tr_message(locale, &format!("Agents · {}", sessions.len()))
                        }),
                )
                .child(
                    div()
                        .w(px(180.0))
                        .min_w_0()
                        .child(view.global_agent_search_input.clone()),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .id("global-agent-toolbar-actions")
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap_2()
                        .overflow_x_scroll()
                        .child(
                            icon_button(
                                "global-agent-refresh",
                                UiIcon::Refresh,
                                tr(locale, "Refresh Agents"),
                                false,
                            )
                            .disabled(view.terminal_list_loading)
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.refresh_terminals(cx);
                                view.refresh_host_tab_pins(cx);
                            })),
                        )
                        .children(activity_feed::view_toggle(view, cx))
                        .when(!list_shown, |actions| {
                            actions.child(
                                native_components::choice_button(
                                    "global-agent-needs-review-toggle",
                                    if view.global_agent_needs_review_only {
                                        tr(locale, "All")
                                    } else {
                                        tr_message(
                                            locale,
                                            &format!("Needs you · {needs_review_count}"),
                                        )
                                    },
                                    view.global_agent_needs_review_only,
                                    true,
                                )
                                .on_click(cx.listener(
                                    |view, _, _, cx| {
                                        view.global_agent_needs_review_only =
                                            !view.global_agent_needs_review_only;
                                        view.global_agent_collapsed_groups.clear();
                                        view.close_original_conversation();
                                        view.global_agent_control_armed = None;
                                        view.global_agent_target = None;
                                        cx.notify();
                                    },
                                )),
                            )
                        })
                        .when(
                            !list_shown && !view.global_agent_hidden.is_empty(),
                            |actions| {
                                actions.child(
                                    native_components::choice_button(
                                        "global-agent-show-hidden",
                                        if view.global_agent_show_hidden {
                                            tr(locale, "Visible")
                                        } else {
                                            tr_message(
                                                locale,
                                                &format!(
                                                    "Hidden · {}",
                                                    view.global_agent_hidden.len()
                                                ),
                                            )
                                        },
                                        view.global_agent_show_hidden,
                                        true,
                                    )
                                    .on_click(cx.listener(
                                        |view, _, _, cx| {
                                            view.global_agent_show_hidden =
                                                !view.global_agent_show_hidden;
                                            cx.notify();
                                        },
                                    )),
                                )
                            },
                        )
                        .child(
                            native_components::compact_action(
                                "global-agent-open-history",
                                tr(locale, "History"),
                                true,
                            )
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.clear_dashboard_popup_state();
                                view.global_agent_history_open = true;
                                view.global_agent_history_filters_expanded = false;
                                cx.notify();
                            })),
                        )
                        .child(
                            native_components::action_button(
                                "global-agent-launch-current-workspace",
                                tr(locale, "+ Agent"),
                                true,
                                false,
                            )
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.open_global_agent_create(cx);
                            })),
                        ),
                ),
        )
        .when(view.global_agent_pin_feedback.is_some(), |panel| {
            panel.child(
                div()
                    .id("global-agent-pin-feedback")
                    .max_w(px(560.0))
                    .truncate()
                    .text_xs()
                    .text_color(rgb(if view.global_agent_pin_pending.is_some() {
                        MUTED
                    } else {
                        TEXT
                    }))
                    .child(tr_message(
                        locale,
                        view.global_agent_pin_feedback
                            .as_deref()
                            .unwrap_or_default(),
                    )),
            )
        })
        .child(create_form)
        .when(!view.global_agent_control_status.is_empty(), |panel| {
            panel.child(
                div()
                    .max_w(px(560.0))
                    .truncate()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(tr_message(locale, &view.global_agent_control_status)),
            )
        });

    if !fresh {
        return list
            .child(div().text_sm().text_color(rgb(MUTED)).child(tr(
                locale,
                "Host inventory is stale. Refresh before focusing an Agent.",
            )))
            .into_any_element();
    }

    if list_shown {
        return list
            .child(activity_feed::feed(view, &search, cx))
            .into_any_element();
    }

    let toggle_owner = cx.entity().downgrade();
    let clear_owner = cx.entity().downgrade();
    let type_bar = activity_feed::agent_type_filter_bar(
        "global-agent-type-filter",
        &type_options,
        locale,
        move |key, cx| {
            let _ = toggle_owner.update(cx, |view, cx| {
                view.agent_activity.type_filter.toggle(&key);
                cx.notify();
            });
        },
        move |cx| {
            let _ = clear_owner.update(cx, |view, cx| {
                view.agent_activity.type_filter.clear();
                cx.notify();
            });
        },
    );
    let type_filter_active = !selected_types.is_empty();
    let type_filter_keys = view.agent_activity.type_filter.sorted_keys();
    if sessions.is_empty() && type_filter_active {
        let clear_empty_owner = cx.entity().downgrade();
        return list
            .children(type_bar)
            .child(activity_feed::filtered_agent_types_empty(
                "global-agent-type-filter-empty-clear",
                &selected_labels,
                locale,
                move |cx| {
                    let _ = clear_empty_owner.update(cx, |view, cx| {
                        view.agent_activity.type_filter.clear();
                        cx.notify();
                    });
                },
            ))
            .into_any_element();
    }

    // Keep each status lane stable, even when it has no cards. Logical rows
    // are lightweight identities/layout data; build only the measured viewport.
    let mut lanes = view.global_agent_dashboard_lanes.borrow_mut();
    lanes.reconcile(
        view.settings_menu_locale,
        &sessions,
        (
            search,
            view.global_agent_show_hidden,
            view.global_agent_needs_review_only,
            type_filter_keys,
        ),
        view.global_agent_expanded_timeline.as_ref(),
    );
    let sections = alera_gpui_desktop::agent_status_visual::DASHBOARD_STATUS_GROUPS
        .iter()
        .map(|&(rank, label)| {
            let lane = &lanes.lanes[usize::from(rank)];
            (
                rank,
                tr(locale, label),
                lane.rows.clone(),
                lane.list.clone(),
            )
        })
        .collect::<Vec<_>>();
    drop(lanes);
    // Every status has its own fixed-width scroll lane. Collapse hides cards
    // only; it does not move other statuses.
    let mut board = div()
        .id("global-agent-kanban-board")
        .w_full()
        .flex_1()
        .min_h_0()
        .overflow_x_scroll()
        .flex()
        .gap_3();
    for (rank, label, rows, state) in sections {
        let count = rows.len();
        let collapsed = view.global_agent_collapsed_groups.contains(&rank);
        let header = native_components::compact_action(
            ("global-agent-state-section", rank as usize),
            format!("{label} · {count}"),
            true,
        )
        .w_full()
        .child(icon(
            if collapsed {
                UiIcon::ChevronRight
            } else {
                UiIcon::ChevronDown
            },
            13.0,
            MUTED,
        ))
        .on_click(cx.listener(move |view, _, _, cx| {
            if !view.global_agent_collapsed_groups.insert(rank) {
                view.global_agent_collapsed_groups.remove(&rank);
            }
            view.global_agent_target = None;
            view.global_agent_control_armed = None;
            view.close_original_conversation();
            cx.notify();
        }));
        let mut column = div()
            .id(("global-agent-kanban-column", rank as usize))
            .w(px(342.0))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .min_h_0()
            .rounded_lg()
            .border_1()
            .border_color(rgb(BORDER))
            .bg(rgb(PANEL))
            .child(header);
        if !collapsed && count == 0 && type_filter_active {
            column = column.child(
                div()
                    .p_3()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(tr(locale, "No matching items")),
            );
        } else if !collapsed && count != 0 {
            column = column.child(
                div()
                    .id(("global-agent-status-cards", rank as usize))
                    .flex_1().min_h_0().w_full().p_2().flex().flex_col()
                    .child(gpui::list(state,
                        cx.processor(move |view, index: usize, _, cx| {
                            let current = {
                                let lanes = view.global_agent_dashboard_lanes.borrow();
                                std::rc::Rc::ptr_eq(&lanes.lanes[usize::from(rank)].rows, &rows)
                            };
                            if !current || view.global_agent_history_open
                                || view.global_agent_collapsed_groups.contains(&rank)
                                || view.terminals.session_list_is_stale()
                            {
                                return div().into_any_element();
                            }
                            let Some(row) = rows.get(index) else {
                                return div().into_any_element();
                            };
                            let Some(session) = view.terminals.sessions.iter().find(|session| {
                                row.key.matches_session(session)
                                    && alera_gpui_desktop::agent_status_visual::dashboard_status_group(
                                        session.shown_state(), session.shown_interrupted(),
                                    ).0 == rank
                            }) else {
                                return div().into_any_element();
                            };
                            render_dashboard_agent_card(view, session, &row.key, &row.layout, cx)
                        })
                    ).flex_1().min_h_0().w_full()),
            );
        }
        board = board.child(column);
    }
    list.children(type_bar).child(board).into_any_element()
}

fn render_dashboard_agent_card(
    view: &Workbench,
    session: &TerminalSession,
    layout_key: &GlobalAgentPromptTarget,
    layout: &DashboardCardLayout,
    cx: &mut Context<Workbench>,
) -> gpui::AnyElement {
    let locale = crate::native_ui_language::ui_locale(cx);
    let agent = session.agent_type.clone().unwrap_or_default();

    let session_id = session.handle.clone();
    let workspace_id = session.workspace_id.clone();
    let tab_id = session.tab_id.clone();
    // Use the shared RuntimeStore catalog, never raw Host UUIDs as the
    // primary card title. This matches Flutter's Project / Worktree labels.
    let (project_label, workspace_label) = view
        .runtime_catalog
        .as_ref()
        .and_then(|catalog| {
            catalog
                .workspaces
                .iter()
                .find(|workspace| workspace.id == workspace_id)
                .map(|workspace| {
                    let project = catalog
                        .projects
                        .iter()
                        .find(|project| project.id == workspace.project_id)
                        .map(|project| project.name.clone())
                        .unwrap_or_else(|| workspace.name.clone());
                    (project, workspace.name.clone())
                })
        })
        .unwrap_or_else(|| {
            let short_id: String = workspace_id.chars().take(8).collect();
            (agent.clone(), format!("Worktree {short_id}"))
        });
    let done_generation = dashboard_completion(session).map(str::to_owned);
    let done_unread = dashboard_done_unread(session, &view.agent_completion_acknowledgements);
    let agent_type = agent.clone();
    let inspect_target = GlobalAgentPromptTarget {
        handle: session_id.clone(),
        workspace_id: workspace_id.clone(),
        tab_id: tab_id.clone(),
        agent_type: agent_type.clone(),
    };
    let is_pinned = dashboard_session_is_pinned(session, &view.host_pin_snapshots);
    let pin_pending = view
        .global_agent_pin_pending
        .as_ref()
        .is_some_and(|(handle, owner, tab)| {
            handle == &session_id && owner == &workspace_id && tab == &tab_id
        });
    let pin_target = GlobalAgentPromptTarget {
        handle: session_id.clone(),
        workspace_id: workspace_id.clone(),
        tab_id: tab_id.clone(),
        agent_type: agent.clone(),
    };
    let more_target = inspect_target.clone();
    let timeline_identity = GlobalAgentPromptTarget::from_session(session);
    let timeline_expanded =
        view.global_agent_expanded_timeline.as_ref() == Some(&timeline_identity);
    let timeline_events = session
        .agent_context
        .as_ref()
        .map(|context| context.timeline.as_slice())
        .unwrap_or_default();
    let mut timeline_panel = gpui_kit::component::collapsible::Collapsible::new()
        .open(timeline_expanded)
        .gap_1();
    if !timeline_events.is_empty() {
        timeline_panel = timeline_panel.child(
            native_components::compact_action(
                "global-agent-timeline-toggle",
                tr_message(locale, &format!("Timeline ({})", timeline_events.len())),
                true,
            )
            .child(icon(
                if timeline_expanded {
                    UiIcon::ChevronUp
                } else {
                    UiIcon::ChevronDown
                },
                12.0,
                MUTED,
            ))
            .on_click(cx.listener(move |view, _, _, cx| {
                if view.terminals.session_list_is_stale()
                    || !timeline_identity.is_live(&view.terminals.sessions)
                {
                    return;
                }
                if view.global_agent_expanded_timeline.as_ref() == Some(&timeline_identity) {
                    view.global_agent_expanded_timeline = None;
                } else {
                    view.global_agent_expanded_timeline = Some(timeline_identity.clone());
                }
                cx.notify();
            })),
        );
        if timeline_expanded {
            timeline_panel = timeline_panel.content(
                div().flex().flex_col().gap_1().children(
                    timeline_events
                        .iter()
                        .take(16)
                        .enumerate()
                        .map(|(event_index, event)| {
                            let label = match event.kind.as_str() {
                                "goal" => "Goal",
                                "instruction" => "Follow-up",
                                "report" => "Agent report",
                                _ => "Update",
                            };
                            div()
                                .id(("global-agent-timeline-item", event_index))
                                .rounded_md()
                                .bg(rgb(PANEL))
                                .px_2()
                                .py_2()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(div().text_xs().text_color(rgb(MUTED)).child(format!(
                                    "{} · {}",
                                    tr(locale, label),
                                    event.at
                                )))
                                .child(div().min_w_0().text_xs().child(gpui_kit::base::SelectableText::new(("global-agent-timeline-text", event_index), event.text.clone())))
                        }),
                ),
            );
        }
    }

    div()
        .id(layout_key.dashboard_card_id())
        .w_full()
        .min_w_0()
        .pb_2()
        .child(
            div()
                .id("global-agent-session-row")
                .w_full()
                .min_w_0()
                .rounded_md()
                .border_1()
                .border_color(rgb(if done_unread { 0x36936A } else { BORDER }))
                .bg(rgb(if done_unread { 0x20382D } else { ELEVATED }))
                .px_3()
                .py_3()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_sm()
                                .truncate()
                                .child(project_label),
                        )
                        .child(
                            icon_button(
                                "global-agent-pin-card",
                                if is_pinned {
                                    UiIcon::PinOff
                                } else {
                                    UiIcon::Pin
                                },
                                if is_pinned {
                                    tr(locale, "Unpin Agent")
                                } else {
                                    tr(locale, "Pin Agent")
                                },
                                is_pinned,
                            )
                            .disabled(pin_pending)
                            .loading(pin_pending)
                            .on_click(cx.listener(
                                move |view, _, _, cx| {
                                    view.toggle_dashboard_agent_pin(pin_target.clone(), cx);
                                },
                            )),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .truncate()
                        .child(format!(
                            "{} · {}{}",
                            workspace_label,
                            agent,
                            if done_unread {
                                tr(locale, " · ● Unread")
                            } else if done_generation.is_some() {
                                tr(locale, " · Read")
                            } else {
                                String::new()
                            }
                        )),
                )
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_sm()
                        .child(layout.goal.clone()),
                )
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_sm()
                        .text_color(rgb(MUTED))
                        .child(layout.progress.clone()),
                )
                .when(!timeline_events.is_empty(), |card| {
                    card.child(timeline_panel)
                })
                // Mount secondary actions only on demand; the default
                // footer stays a single row and reserves no hidden space.
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            native_components::compact_action(
                                "global-agent-inspect",
                                tr(locale, "Inspect"),
                                true,
                            )
                            .on_click(cx.listener(
                                move |view, _, window, cx| {
                                    view.open_global_agent_inspector(
                                        inspect_target.clone(),
                                        window,
                                        cx,
                                    );
                                },
                            )),
                        )
                        .child(
                            native_components::compact_action(
                                "global-agent-open",
                                tr(locale, "Open Agent"),
                                true,
                            )
                            .on_click(cx.listener(
                                move |view, _, _, cx| {
                                    // Read fresh Host state again; never navigate from a stale
                                    // copied row or a recycled handle.
                                    if view.terminals.session_list_is_stale() {
                                        view.terminals.status =
                                            "Host Agent inventory is stale; refresh before opening"
                                                .into();
                                        cx.notify();
                                        return;
                                    }
                                    let current =
                                        view.terminals.sessions.iter().find(|candidate| {
                                            candidate.running
                                                && candidate.handle == session_id
                                                && candidate.workspace_id == workspace_id
                                                && candidate.tab_id == tab_id
                                                && candidate.agent_type.as_deref()
                                                    == Some(agent_type.as_str())
                                        });
                                    if current.is_some() {
                                        view.agent_navigation.begin(
                                            AgentNavigationTarget {
                                                session_id: session_id.clone(),
                                                workspace_id: workspace_id.clone(),
                                                tab_id: tab_id.clone(),
                                                agent_type: agent_type.clone(),
                                            },
                                            AgentNavigationSource::Dashboard,
                                        );
                                        // Keep the Dashboard visible until the Host's
                                        // exact Tab selection is confirmed by navigation.
                                        cx.notify();
                                    } else {
                                        view.terminals.status =
                                            "Global Agent selection no longer matches the Host"
                                                .into();
                                        cx.notify();
                                    }
                                },
                            )),
                        )
                        .child(div().flex_1())
                        .child(
                            native_components::compact_action(
                                "global-agent-more",
                                tr(locale, "⋯ More"),
                                true,
                            )
                            .dropdown_menu(Workbench::dashboard_more_menu(
                                cx.entity().downgrade(),
                                more_target,
                            ))
                            .on_open_change(cx.listener(
                                |view, open: &bool, _, cx| {
                                    view.native_popup_menu_open = *open;
                                    cx.notify();
                                },
                            )),
                        ),
                ),
        )
        .into_any_element()
}
