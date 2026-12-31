//! View Options controls for the GPUI project sidebar.
use super::*;
use alera_gpui_desktop::runtime_catalog::SidebarCatalogIndex;
use alera_gpui_desktop::sidebar_manual_order::SIDEBAR_SORT_CHOICES;
use native_components::action_button;

#[derive(Default)]
pub(super) struct SidebarViewOptions {
    pub project_roots: HashSet<PathBuf>,
    tag_ids: HashSet<String>,
    primary_only: Option<bool>,
    active_only: bool,
    /// List one detailed row per agent instead of the icon lines.
    pub agents_as_list: bool,
    /// Workspaces whose detailed agent rows are open below the icon lines.
    pub expanded_agents: HashSet<PathBuf>,
}

impl SidebarViewOptions {
    pub(super) fn new(agents_as_list: bool) -> Self {
        Self { agents_as_list, ..Default::default() }
    }

    /// Agent presentation is not a filter, so clearing filters keeps it.
    fn clear_filters(&mut self) {
        *self = Self {
            agents_as_list: self.agents_as_list,
            expanded_agents: std::mem::take(&mut self.expanded_agents),
            ..Default::default()
        };
    }

    pub(super) fn is_filtered(&self) -> bool {
        !self.project_roots.is_empty()
            || !self.tag_ids.is_empty()
            || self.primary_only.is_some()
            || self.active_only
    }

    pub(super) fn includes_worktree(
        &self,
        entry: &WorktreeEntry,
        catalog: &SidebarCatalogIndex<'_>,
        has_active_agent: bool,
    ) -> bool {
        if self
            .primary_only
            .is_some_and(|primary| primary != entry.is_primary)
            || (self.active_only && !has_active_agent)
        {
            return false;
        }
        self.tag_ids.is_empty()
            || catalog.workspaces_at(&entry.path).iter().any(|workspace| {
                workspace.tag_ids.iter().any(|id| self.tag_ids.contains(id))
            })
    }
}


#[cfg(test)]
mod projects_filter_characterization {
    use super::*;
    use alera_gpui_desktop::runtime_catalog::RuntimeWorkspace;

    fn entry(path: &str, is_primary: bool) -> WorktreeEntry {
        WorktreeEntry {
            path: PathBuf::from(path),
            branch: Some(if is_primary { "main" } else { "feature" }.into()),
            detached: false,
            locked: false,
            prunable: false,
            is_primary,
        }
    }

    fn registration(id: &str, entry: &WorktreeEntry, tag_ids: &[&str]) -> RuntimeWorkspace {
        RuntimeWorkspace {
            id: id.into(),
            project_id: "project".into(),
            name: "Same display name".into(),
            path: entry.path.clone(),
            branch: entry.branch.clone(),
            is_pinned: false,
            tag_names: vec!["Review".into()],
            tag_ids: tag_ids.iter().map(|id| (*id).to_owned()).collect(),
            section_id: None,
            parent_workspace_id: None,
            is_archived: false,
        }
    }

    #[test]
    fn no_filter_accepts_unregistered_rows_and_reset_drops_all_filter_choices() {
        let catalog = SidebarCatalogIndex::new(None);
        let primary = entry("fixtures/primary", true);
        let linked = entry("fixtures/linked", false);
        let mut options = SidebarViewOptions {
            project_roots: HashSet::from([primary.path.clone()]),
            tag_ids: HashSet::from(["review".into()]),
            primary_only: Some(true),
            active_only: true,
            ..Default::default()
        };
        assert!(options.is_filtered());
        options.clear_filters();
        assert!(!options.is_filtered());
        assert!(options.includes_worktree(&primary, &catalog, false));
        assert!(options.includes_worktree(&linked, &catalog, false));

        // The parent projection, not the per-worktree predicate, filters roots.
        options.project_roots.insert(primary.path.clone());
        assert!(options.is_filtered());
        assert!(options.includes_worktree(&linked, &catalog, false));
    }

    #[test]
    fn agent_presentation_is_not_a_filter_and_survives_clearing_filters() {
        let mut options = SidebarViewOptions::new(true);
        options.expanded_agents.insert("fixtures/linked".into());
        assert!(!options.is_filtered());
        options.active_only = true;
        options.clear_filters();
        assert!(!options.is_filtered());
        assert!(options.agents_as_list);
        assert!(options.expanded_agents.contains(&PathBuf::from("fixtures/linked")));
    }

    #[test]
    fn primary_and_active_filters_are_independent_and_compose() {
        let catalog = SidebarCatalogIndex::new(None);
        let primary = entry("fixtures/primary", true);
        let linked = entry("fixtures/linked", false);
        for primary_only in [None, Some(true), Some(false)] {
            for active_only in [false, true] {
                let options = SidebarViewOptions {
                    primary_only,
                    active_only,
                    ..Default::default()
                };
                assert_eq!(options.is_filtered(), primary_only.is_some() || active_only);
                for row in [&primary, &linked] {
                    for active in [false, true] {
                        let expected = (!active_only || active)
                            && primary_only.is_none_or(|kind| kind == row.is_primary);
                        assert_eq!(options.includes_worktree(row, &catalog, active), expected);
                    }
                }
            }
        }
    }

    #[test]
    fn tags_match_any_registration_on_the_same_path_by_id_not_display_name() {
        let primary = entry("fixtures/primary", true);
        let linked = entry("fixtures/linked", false);
        let unregistered = entry("fixtures/unregistered", false);
        let catalog = RuntimeCatalog {
            workspaces: vec![
                registration("primary", &primary, &["different"]),
                registration("linked-first", &linked, &["different"]),
                registration("linked-second", &linked, &["review"]),
            ],
            ..Default::default()
        };
        let catalog = SidebarCatalogIndex::new(Some(&catalog));
        let mut options = SidebarViewOptions {
            tag_ids: HashSet::from(["missing".into(), "review".into()]),
            ..Default::default()
        };
        assert!(options.is_filtered());
        assert!(options.includes_worktree(&linked, &catalog, false));
        assert!(!options.includes_worktree(&primary, &catalog, true));
        assert!(!options.includes_worktree(&unregistered, &catalog, true));
        options.active_only = true;
        assert!(!options.includes_worktree(&linked, &catalog, false));
        assert!(options.includes_worktree(&linked, &catalog, true));
    }
}

impl Workbench {
    /// Both Native and Classic consume the same versioned Host record.
    /// A slow tree refresh must not overwrite a just-confirmed sort change.
    pub(super) fn accept_sidebar_order_prefs(&mut self, prefs: SidebarOrderPrefs) {
        if self
            .sidebar_order_prefs
            .as_ref()
            .is_none_or(|current| prefs.revision >= current.revision)
        {
            self.sidebar_order_prefs = Some(prefs);
        }
    }

    fn refresh_sidebar_sort_options(&mut self, cx: &mut Context<Self>) {
        if self.sidebar_order_busy {
            return;
        }
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.sidebar_sort_error = Some("Shared sidebar sort unavailable".into());
            cx.notify();
            return;
        };
        self.sidebar_order_busy = true;
        self.sidebar_sort_error = None;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move { bridge.sidebar_order_snapshot() })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.sidebar_order_busy = false;
                match result {
                    Ok(prefs) => view.accept_sidebar_order_prefs(prefs),
                    Err(_) => {
                        view.sidebar_sort_error = Some("Shared sidebar sort unavailable".into())
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn set_sidebar_sort_mode(
        &mut self,
        kind: &'static str,
        mode: &'static str,
        cx: &mut Context<Self>,
    ) {
        if self.sidebar_order_busy || self.sidebar_order_prefs.is_none() {
            return;
        }
        if self
            .sidebar_order_prefs
            .as_ref()
            .is_some_and(|prefs| match kind {
                "project" => prefs.project_sort == mode,
                "workspace" => prefs.workspace_sort == mode,
                _ => true,
            })
        {
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.sidebar_sort_error = Some("Shared sidebar sort unavailable".into());
            cx.notify();
            return;
        };
        self.sidebar_order_busy = true;
        self.sidebar_sort_error = None;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move { bridge.set_sidebar_sort(kind, mode) })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.sidebar_order_busy = false;
                match result {
                    Ok(prefs) => {
                        view.accept_sidebar_order_prefs(prefs);
                        view.model.set_status("Shared sidebar sort saved");
                    }
                    Err(error) => {
                        view.sidebar_sort_error = Some("Sidebar sort could not be saved".into());
                        view.model
                            .set_status(format!("Sidebar sort not saved: {error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn render_sidebar_sort_row(
        &self,
        kind: &'static str,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let selected = self.sidebar_order_prefs.as_ref().and_then(|prefs| {
            let mode = if kind == "project" {
                &prefs.project_sort
            } else {
                &prefs.workspace_sort
            };
            SIDEBAR_SORT_CHOICES
                .iter()
                .find(|(id, _)| *id == mode)
                .map(|(id, _)| *id)
        });
        let value = SIDEBAR_SORT_CHOICES
            .iter()
            .find(|(id, _)| Some(*id) == selected)
            .map(|(_, label)| tr(locale, label))
            .unwrap_or_else(|| tr(locale, "Unavailable"));
        let owner = cx.entity().downgrade();
        div()
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .child(
                div()
                    .flex_1()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(tr(locale, label)),
            )
            .child(
                Button::new(if kind == "project" {
                    "sidebar-project-sort"
                } else {
                    "sidebar-workspace-sort"
                })
                .compact()
                .ghost()
                .h(px(26.0))
                .px_2()
                .disabled(self.sidebar_order_busy || selected.is_none())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_xs()
                        .child(value)
                        .child(icon(UiIcon::ChevronDown, 14.0, MUTED)),
                )
                .dropdown_menu(move |mut menu, _, _| {
                    for (id, label) in SIDEBAR_SORT_CHOICES {
                        let owner = owner.clone();
                        let label = tr(locale, label);
                        let item = PopupMenuItem::new(label).checked(Some(id) == selected);
                        menu = menu.item(item.on_click(move |_, _, cx| {
                            let _ = owner
                                .update(cx, |view, cx| view.set_sidebar_sort_mode(kind, id, cx));
                        }));
                    }
                    menu.min_w(px(160.0))
                })
                .on_open_change(cx.listener(|view, open: &bool, _, cx| {
                    view.native_popup_menu_open = *open;
                    cx.notify();
                })),
            )
            .into_any_element()
    }

    pub(super) fn open_sidebar_view_options(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.refresh_sidebar_sort_options(cx);
        let owner = cx.entity().downgrade();
        let locale = self.settings_menu_locale;
        window.open_dialog(cx, move |dialog, _, cx| {
            let content = owner
                .upgrade()
                .map(|view| view.update(cx, |view, cx| view.render_sidebar_view_options(cx)));
            dialog
                .title(tr(locale, "View Options"))
                .w(px(460.0))
                .centered()
                .overlay_closable(true)
                .child(
                    div()
                        .id("sidebar-view-options-scroll")
                        .max_h(px(460.0))
                        .overflow_y_scroll()
                        .children(content),
                )
        });
    }

    fn render_sidebar_view_options(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let prefs = &self.sidebar_view_options;
        let mut body = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                action_button("projects-open-bots", crate::native_management_agent_ui::bots_label(self.settings_menu_locale), false, false)
                    .on_click(cx.listener(|view, _, window, cx| {
                        window.close_dialog(cx);
                        view.open_management_bots(cx);
                    })),
            )
            .child(
                action_button("projects-open-execution-plans", tr(self.settings_menu_locale, "Execution Plans"), false, false)
                    .on_click(cx.listener(|view, _, window, cx| {
                        window.close_dialog(cx);
                        view.open_execution_plans(cx);
                    })),
            )
            // Match Classic's grouped project layout: compact, independent
            // dropdown rows with the selected value at the trailing edge.
            .child(self.render_sidebar_sort_row("project", "Sort Projects By", cx))
            .child(self.render_sidebar_sort_row("workspace", "Then Workspaces By", cx))
            .when(self.sidebar_order_busy, |body| {
                body.child(div().text_xs().text_color(rgb(MUTED)).child(tr(
                    self.settings_menu_locale,
                    "Loading sidebar sort settings",
                )))
            })
            .when_some(self.sidebar_sort_error.as_ref(), |body, error| {
                body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child(tr(self.settings_menu_locale, error)),
                        )
                        .child(
                            action_button(
                                "sidebar-sort-retry",
                                tr(self.settings_menu_locale, "Retry"),
                                false,
                                false,
                            )
                            .on_click(
                                cx.listener(|view, _, _, cx| view.refresh_sidebar_sort_options(cx)),
                            ),
                        ),
                )
            })
            .child(div().h(px(1.0)).bg(rgb(BORDER)))
            .child(tr(self.settings_menu_locale, "Show Workspaces"))
            .child(
                div().flex().gap_1().children(
                    [
                        (None, "All"),
                        (Some(true), "Default"),
                        (Some(false), "Non-Default"),
                    ]
                    .into_iter()
                    .map(|(kind, label)| {
                        action_button(label, tr(locale, label), prefs.primary_only == kind, false).on_click(
                            cx.listener(move |view, _, _, cx| {
                                view.sidebar_view_options.primary_only = kind;
                                cx.notify();
                            }),
                        )
                    }),
                ),
            );
        body = body.child(
            action_button(
                "sidebar-active-only",
                tr(locale, "Active Workspaces Only"),
                prefs.active_only,
                false,
            )
            .on_click(cx.listener(|view, _, _, cx| {
                view.sidebar_view_options.active_only = !view.sidebar_view_options.active_only;
                cx.notify();
            })),
        );
        body = body.child(
            action_button(
                "sidebar-agents-as-list",
                tr(self.settings_menu_locale, "Show Agents As List"),
                prefs.agents_as_list,
                false,
            )
            .on_click(cx.listener(|view, _, _, cx| {
                view.sidebar_view_options.agents_as_list = !view.sidebar_view_options.agents_as_list;
                view.save_sidebar_layout(cx);
                cx.notify();
            })),
        );
        if let Some(catalog) = &self.runtime_catalog {
            body = body
                .child(tr(locale, "Projects"))
                .children(catalog.projects.iter().enumerate().map(|(index, project)| {
                    let root = project.root.clone();
                    action_button(
                        ("sidebar-filter-project", index),
                        project.name.clone(),
                        prefs.project_roots.contains(&root),
                        false,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        let roots = &mut view.sidebar_view_options.project_roots;
                        if !roots.remove(&root) {
                            roots.insert(root.clone());
                        }
                        cx.notify();
                    }))
                }));
            body = body
                .child(tr(locale, "Tags"))
                .children(catalog.tags.iter().enumerate().map(|(index, tag)| {
                    let id = tag.id.clone();
                    action_button(
                        ("sidebar-filter-tag", index),
                        tag.name.clone(),
                        prefs.tag_ids.contains(&id),
                        false,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        let tags = &mut view.sidebar_view_options.tag_ids;
                        if !tags.remove(&id) {
                            tags.insert(id.clone());
                        }
                        cx.notify();
                    }))
                }));
        }
        body.child(
            action_button("sidebar-clear-filters", tr(locale, "Clear Filters"), false, false).on_click(
                cx.listener(|view, _, _, cx| {
                    view.sidebar_view_options.clear_filters();
                    cx.notify();
                }),
            ),
        )
        .into_any_element()
    }
}
