use super::*;
use alera_gpui_desktop::native_i18n::tr;
use alera_gpui_desktop::resource_monitor::{
    memory, PersistedTerminalCheck, PersistedTerminalCounts, Snapshot, Usage,
};
use alera_gpui_desktop::resource_navigation::{ProjectDisclosure, ResourceTabFocus, ResourceWorkspaceTarget};
use std::time::Instant;

#[derive(Default)]
pub(super) struct Monitor {
    pub(super) open: bool,
    busy: bool,
    by_cpu: bool,
    failed: bool,
    sample: Option<Snapshot>,
    ticket: u64,
    assessment_epoch: u64,
    assessment_scope: Option<(u64, String)>,
    persisted: PersistedTerminalCheck,
    projects: ProjectDisclosure,
    navigation_id: u64,
    navigation_busy: bool,
}

/// Uses the running Host's existing App-authenticated local bridge. No
/// fallback to a weaker lookup when the exact proof is unavailable.
fn verify_saved_resource_target(
    bridge: &RuntimeCliBridge,
    target: &ResourceWorkspaceTarget,
    root: &Path,
) -> bool {
    bridge.list_registered_workspaces().is_ok_and(|rows| target.matches_registered_root(root, &rows))
        && bridge.management_relay().request(
            "terminalClaims",
            serde_json::json!({"workspace":target.workspace,"tabId":target.tab,"sessionId":target.session}),
        ).is_ok_and(|value| target.matches_claim(&value))
}

fn cpu(usage: &Usage, s: &Snapshot) -> String {
    usage
        .cpu(s)
        .map(|x| format!("{x:.1}%"))
        .unwrap_or_else(|| "—".into())
}

impl Workbench {
    fn resource_assessment_scope(&self) -> Option<(u64, String)> {
        let mut workspaces = self
            .runtime_catalog
            .as_ref()?
            .workspaces
            .iter()
            .filter(|w| w.path == self.model.root() && !w.is_archived);
        let workspace = workspaces.next()?;
        if workspaces.next().is_some() {
            return None;
        }
        Some((self.workspace_generation, workspace.id.clone()))
    }

    pub(super) fn refresh_resources(&mut self, cx: &mut Context<Self>) {
        if self.monitor.busy {
            return;
        }
        self.monitor.busy = true;
        self.monitor.ticket = self.monitor.ticket.wrapping_add(1);
        let ticket = self.monitor.ticket;
        let expanded = self.monitor.open;
        let assessment_epoch = self.monitor.assessment_epoch;
        let assessment_scope = expanded.then(|| self.resource_assessment_scope()).flatten();
        let bridge = self.runtime_bridge.clone();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    bridge
                        .map(Ok)
                        .unwrap_or_else(RuntimeCliBridge::discover)?
                        .resource_snapshot(expanded)
                })
                .await;
            let Some(delay) = owner
                .update(cx, |view, cx| {
                    let current_scope = view.resource_assessment_scope();
                    let m = &mut view.monitor;
                    m.busy = false;
                    m.assessment_scope = if m.open
                        && m.assessment_epoch == assessment_epoch
                        && assessment_scope == current_scope
                    {
                        assessment_scope
                    } else {
                        None
                    };
                    m.failed = result
                        .as_ref()
                        .is_err_and(|e| e.kind() != std::io::ErrorKind::WouldBlock);
                    m.sample = result.ok();
                    cx.notify();
                    if m.open != expanded {
                        0
                    } else if expanded || (!m.failed && m.sample.as_ref().is_none_or(|s| s.warming))
                    {
                        2
                    } else {
                        15
                    }
                })
                .ok()
            else {
                return;
            };
            cx.background_executor()
                .timer(Duration::from_secs(delay))
                .await;
            let _ = owner.update(cx, |view, cx| {
                if view.monitor.ticket == ticket {
                    view.refresh_resources(cx)
                }
            });
        })
        .detach();
    }

    fn check_saved_terminal_links(&mut self, cx: &mut Context<Self>) {
        let Some(scope) = self.resource_assessment_scope() else {
            return;
        };
        if !self.monitor.open
            || self
                .monitor
                .sample
                .as_ref()
                .is_none_or(|sample| sample.warming)
            || !self.monitor.persisted.start()
        {
            return;
        }
        let epoch = self.monitor.assessment_epoch;
        let bridge = self.runtime_bridge.clone();
        let workspace = scope.1.clone();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let counts = cx
                .background_spawn(async move {
                    let bridge = bridge.or_else(|| RuntimeCliBridge::discover().ok())?;
                    let value = bridge
                        .management_relay()
                        .request(
                            "terminalClaims",
                            serde_json::json!({"workspace": workspace}),
                        )
                        .ok()?;
                    PersistedTerminalCounts::parse(value, &workspace)
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let current = view.resource_assessment_scope();
                let monitor = &mut view.monitor;
                monitor.persisted.finish(
                    scope,
                    current.as_ref(),
                    monitor.open && monitor.assessment_epoch == epoch,
                    counts,
                    Instant::now(),
                );
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_resources(&mut self, cx: &mut Context<Self>) {
        self.monitor.open = !self.monitor.open;
        self.monitor.assessment_epoch = self.monitor.assessment_epoch.wrapping_add(1);
        self.monitor.assessment_scope = None;
        self.monitor.persisted.reset();
        self.monitor.navigation_id = self.monitor.navigation_id.wrapping_add(1);
        self.monitor.navigation_busy = false;
        if self.monitor.open {
            self.execution_plans.close();
        }
        self.refresh_resources(cx);
        cx.notify();
    }

    fn focus_resource_terminal(
        &mut self,
        target: &ResourceTabFocus,
        panel_epoch: u64,
        project: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let m = &self.monitor;
        if !m.open || m.assessment_epoch != panel_epoch || m.projects.is_collapsed(project) {
            return;
        }
        let Some((generation, workspace)) = self.resource_assessment_scope() else {
            return;
        };
        let Some(snapshot) = m.sample.as_ref().filter(|_| {
            m.assessment_scope
                .as_ref()
                .is_some_and(|scope| scope.0 == generation && scope.1 == workspace)
        }) else {
            return;
        };
        let Some(id @ WorkbenchTabIdentity::Host(host)) = target.resolve(
            snapshot,
            &workspace,
            generation,
            &self.terminals,
            &self.mixed_panes,
        ) else {
            return;
        };
        // The general focus path also handles detached windows. Never reach that branch here.
        if !self.host_tab_is_detached(host) && self.mixed_tabs.contains(id) {
            self.monitor.navigation_id = self.monitor.navigation_id.wrapping_add(1);
            self.monitor.navigation_busy = false;
            self.focus_mixed_tab(id, window, cx);
        }
    }

    fn resource_target_root(&self, target: &ResourceWorkspaceTarget, project: &str) -> Option<PathBuf> {
        if project.is_empty() {
            return None;
        }
        let mut matching = self.runtime_catalog.as_ref()?.workspaces.iter()
            .filter(|row| row.id == target.workspace);
        let workspace = matching.next()?;
        let path = &workspace.path;
        (matching.next().is_none() && workspace.project_id == project
            && !workspace.is_archived && path.is_absolute() && path != self.model.root())
            .then(|| path.clone())
    }

    fn open_resource_workspace(
        &mut self,
        target: ResourceWorkspaceTarget,
        panel_epoch: u64,
        project: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self.resource_target_root(&target, &project) else { return; };
        if !self.monitor.open || self.monitor.assessment_epoch != panel_epoch
            || self.monitor.projects.is_collapsed(&project)
            || !self.monitor.sample.as_ref().is_some_and(|s| target.matches_sample(s))
        {
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.model.set_status(tr(self.settings_menu_locale, "Saved terminal is no longer available"));
            cx.notify();
            return;
        };
        self.agent_navigation.cancel();
        let from_generation = self.workspace_generation;
        let navigation_epoch = self.agent_navigation.epoch();
        let original_focus = window.focused(cx);
        let original_center = self.center_view;
        let window_handle = window.window_handle();
        self.monitor.navigation_id = self.monitor.navigation_id.wrapping_add(1);
        let request = self.monitor.navigation_id;
        self.monitor.navigation_busy = true;
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let started = Instant::now();
            let verify = bridge.clone();
            let req = target.clone();
            let target_path = path.clone();
            let root = cx.background_spawn(async move {
                let root = dunce::canonicalize(&target_path).ok()?;
                (root.is_dir() && verify_saved_resource_target(&verify, &req, &root)).then_some(root)
            }).await;
            let transition = window_handle.update(cx, |_, window, cx| {
                owner.update(cx, |view, cx| {
                    if view.monitor.navigation_id != request {
                        return None;
                    }
                    let current = view.monitor.open && view.monitor.assessment_epoch == panel_epoch
                        && !view.monitor.projects.is_collapsed(&project)
                        && view.workspace_generation == from_generation
                        && view.agent_navigation.epoch() == navigation_epoch
                        && view.center_view == original_center
                        && window.is_window_active() && window.focused(cx) == original_focus
                        && view.resource_target_root(&target, &project).as_ref() == Some(&path)
                        && view.monitor.sample.as_ref().is_some_and(|s| target.matches_sample(s));
                    if !current {
                        view.monitor.navigation_busy = false;
                        cx.notify();
                        return None;
                    }
                    let Some(root) = root.filter(|r| r != view.model.root() && started.elapsed() < Duration::from_secs(8)) else {
                        view.monitor.navigation_busy = false;
                        view.model.set_status(tr(view.settings_menu_locale, "Saved terminal is no longer available"));
                        cx.notify();
                        return None;
                    };
                    view.switch_workspace_without_terminal(root.clone(), cx);
                    if view.workspace_generation != from_generation.wrapping_add(1)
                        || view.model.root() != root
                    {
                        // The normal switch reports a guarded/draft failure.
                        view.monitor.navigation_busy = false;
                        cx.notify();
                        return None;
                    }
                    Some((root, view.workspace_generation, view.agent_navigation.epoch(), window.focused(cx)))
                }).ok().flatten()
            }).ok().flatten();
            let Some((root, generation, epoch, focus)) = transition else { return; };
            // Re-check the actual Host link after the workspace switched.
            // Normal workspace restore independently populates authorized previews.
            let req = target.clone();
            let path = root.clone();
            let verified_at = Instant::now();
            let proof = cx.background_spawn(async move {
                verify_saved_resource_target(&bridge, &req, &path)
            }).await;
            for attempt in 0..=12 {
                if attempt != 0 {
                    cx.background_executor().timer(Duration::from_millis(125)).await;
                }
                let done = window_handle.update(cx, |_, window, cx| {
                    owner.update(cx, |view, cx| {
                        if view.monitor.navigation_id != request {
                            return true;
                        }
                        if !view.monitor.open || view.monitor.assessment_epoch != panel_epoch
                            || view.monitor.projects.is_collapsed(&project)
                            || view.workspace_generation != generation || view.model.root() != root
                            || view.agent_navigation.epoch() != epoch
                            || view.center_view != CenterView::Terminal
                            || !window.is_window_active() || window.focused(cx) != focus
                        {
                            view.monitor.navigation_busy = false;
                            cx.notify();
                            return true;
                        }
                        if proof && verified_at.elapsed() < Duration::from_secs(8)
                            && !view.mcp_host_workspaces_loading && !view.terminal_list_loading
                            && target.matches_registered_root(&root, &view.mcp_host_workspaces)
                        {
                            view.sync_mixed_tabs(cx);
                            let id = target.resolve_existing_tab(generation, &view.terminals, &view.mixed_panes);
                            if let Some(id) = id {
                                if matches!(&id, WorkbenchTabIdentity::Host(host) if !view.host_tab_is_detached(host))
                                    && view.mixed_tabs.contains(&id)
                                {
                                    view.monitor.navigation_busy = false;
                                    view.focus_mixed_tab(&id, window, cx);
                                    cx.notify();
                                    return true;
                                }
                            }
                        }
                        if !proof || attempt == 12 || verified_at.elapsed() >= Duration::from_secs(8) {
                            view.monitor.navigation_busy = false;
                            view.model.set_status(tr(view.settings_menu_locale, "Workspace opened, but the saved terminal is unavailable"));
                            cx.notify();
                            return true;
                        }
                        false
                    }).unwrap_or(true)
                }).unwrap_or(true);
                if done { break; }
            }
        }).detach();
    }

    pub(super) fn resource_chip(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let label = self
            .monitor
            .sample
            .as_ref()
            .filter(|s| s.processes.app.is_some())
            .map(|s| {
                format!(
                    "CPU {} · {}",
                    cpu(&s.totals, s),
                    memory(s.totals.memory_bytes)
                )
            })
            .unwrap_or_else(|| tr(self.settings_menu_locale, "Resource Manager"));
        div()
            .id("resource-chip")
            .text_xs()
            .px_1()
            .cursor_pointer()
            .whitespace_nowrap()
            .when(self.monitor.open, |e| e.text_color(rgb(TEXT)))
            .on_click(cx.listener(|view, _, _, cx| view.toggle_resources(cx)))
            .child(label)
            .into_any_element()
    }

    pub(super) fn resource_panel(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let viewport = window.viewport_size();
        let locale = self.settings_menu_locale;
        let t = |key: &str| tr(locale, key);
        let m = &self.monitor;
        let mut panel = div()
            .id("resource-panel")
            .absolute()
            .right(px(8.))
            .bottom(px(STATUS_BAR_HEIGHT + 8.))
            .w(px((f32::from(viewport.width) - 16.).clamp(1., 680.)))
            .max_h(px(
                (f32::from(viewport.height) - STATUS_BAR_HEIGHT - 20.).clamp(1., 520.)
            ))
            .bg(rgb(PANEL))
            .border_1()
            .border_color(rgb(BORDER_ACTIVE))
            .rounded_md()
            .overflow_hidden()
            .flex()
            .flex_col()
            .text_sm()
            .text_color(rgb(TEXT))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .p_2()
                    .flex_shrink_0()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(t("Resource Manager")),
                    )
                    .child(
                        native_components::action_button("resource-cpu", "CPU", m.by_cpu, false)
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.monitor.by_cpu = true;
                                cx.notify()
                            })),
                    )
                    .child(
                        native_components::action_button("resource-ram", "RAM", !m.by_cpu, false)
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.monitor.by_cpu = false;
                                cx.notify()
                            })),
                    )
                    .child(
                        icon_button("resource-close", UiIcon::Close, t("Close"), false)
                            .on_click(cx.listener(|v, _, _, cx| v.toggle_resources(cx))),
                    ),
            );
        if m.navigation_busy {
            panel = panel.child(div().px_2().pb_1().text_xs().child(t("Checking the saved terminal")));
        }
        let Some(s) = m.sample.as_ref().filter(|s| s.processes.app.is_some()) else {
            return panel
                .child(div().p_3().child(t(if m.failed {
                    "Resource monitor unavailable"
                } else {
                    "Measuring resources…"
                })))
                .into_any_element();
        };
        let sys = &s.host;
        panel = panel.child(
            div()
                .px_2()
                .py_1()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(format!(
                    "{} · {} CPU · RAM {} / {}",
                    t("System"),
                    sys.cpu_core_count,
                    memory(sys.used_memory_bytes),
                    memory(sys.total_memory_bytes)
                )),
        );
        let row = |name: String, pid: Option<u32>, u: &Usage, measured: bool| {
            let value = if measured {
                format!("{}   {}", cpu(u, s), memory(u.memory_bytes))
            } else {
                "—".into()
            };
            let detail = pid
                .map(|p| format!("PID {p} · {} {}", u.process_count, t("processes")))
                .unwrap_or_default();
            div()
                .px_2()
                .py_1()
                .border_t_1()
                .border_color(rgb(BORDER))
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().child(name))
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .truncate()
                                .child(detail),
                        ),
                )
                .child(
                    div()
                        .w(px(136.))
                        .min_w_0()
                        .overflow_hidden()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(if measured {
                            u.trend()
                                .chars()
                                .rev()
                                .take(16)
                                .collect::<Vec<_>>()
                                .into_iter()
                                .rev()
                                .collect::<String>()
                        } else {
                            String::new()
                        }),
                )
                .child(div().flex_shrink_0().text_xs().child(value))
        };
        let assessment = m.assessment_scope.as_ref().and_then(|scope| {
            if self.resource_assessment_scope().as_ref() != Some(scope)
                || self.terminals.session_list_is_stale()
            {
                return None;
            }
            s.window_tabs(
                &scope.1,
                self.terminals.tabs.iter().map(|tab| {
                    (
                        tab.workspace_id.as_str(),
                        tab.tab_id.as_str(),
                        tab.handle.as_str(),
                    )
                }),
            )
        });
        let assessment_summary = assessment.map_or_else(
            || t("Terminal tab assessment unavailable"),
            |counts| {
                format!(
                    "{}: {} · {}: {}",
                    t("Open in this window"),
                    counts.open,
                    t("Not open in this window"),
                    counts.not_open,
                )
            },
        );
        let scope = self.resource_assessment_scope();
        let persisted = m.persisted.latest(scope.as_ref(), Instant::now());
        let saved_summary = if m.persisted.pending() {
            t("Checking saved terminal links…")
        } else {
            match persisted {
                Some(Some(counts)) => format!(
                    "{}: {} · {}: {}",
                    t("With a saved tab link"),
                    counts.claimed,
                    t("Without a saved tab link"),
                    counts.unclaimed,
                ),
                Some(None) => t("Saved terminal links unavailable"),
                None => t("Check the Host for saved terminal tab links."),
            }
        };
        let mut body =
            div()
                .id("resource-rows")
                .min_h_0()
                .overflow_y_scroll()
                .child(
                    div()
                        .px_2()
                        .py_1()
                        .border_t_1()
                        .border_color(rgb(BORDER))
                        .child(t("Terminal tabs in this workspace"))
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child(assessment_summary),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child(t("Sessions may still be open in another window or app.")),
                        ),
                )
                .child(
                    div()
                        .px_2()
                        .py_1()
                        .border_t_1()
                        .border_color(rgb(BORDER))
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(t("Saved terminal links (Host)"))
                                .child(div().text_xs().text_color(rgb(MUTED)).child(saved_summary))
                                .child(div().text_xs().text_color(rgb(MUTED)).child(t(
                                    "No saved link does not mean the session is orphaned.",
                                ))),
                        )
                        .child(
                            native_components::action_button(
                                "resource-persisted-claims",
                                t("Check saved links"),
                                false,
                                false,
                            )
                            .disabled(m.persisted.pending() || scope.is_none() || s.warming)
                            .on_click(
                                cx.listener(|view, _, _, cx| view.check_saved_terminal_links(cx)),
                            ),
                        ),
                )
                .child(row("Alera · CPU / RAM".into(), None, &s.totals, true));
        for (name, process) in [
            ("GPUI", &s.processes.app),
            ("Runtime Host", &s.processes.host),
        ] {
            if let Some(p) = process {
                body = body.child(row(name.into(), Some(p.pid), &p.usage, true));
            }
        }
        let labels: std::collections::HashMap<_, _> = self
            .terminals
            .sessions
            .iter()
            .map(|r| {
                (
                    (&r.handle, &r.workspace_id, &r.tab_id),
                    r.agent_type.as_deref().unwrap_or("Terminal"),
                )
            })
            .collect();
        let catalog = self.runtime_catalog.as_deref();
        let workspaces: std::collections::HashMap<_, _> = catalog
            .into_iter()
            .flat_map(|c| &c.workspaces)
            .map(|w| (w.id.as_str(), w))
            .collect();
        let projects: std::collections::HashMap<_, _> = catalog
            .into_iter()
            .flat_map(|c| &c.projects)
            .map(|p| (p.id.as_str(), p.name.as_str()))
            .collect();
        let cpu = m.by_cpu && !s.warming;
        let tree = s.groups(|id| workspaces.get(id).map(|w| w.project_id.as_str()), cpu);
        let panel_epoch = m.assessment_epoch;
        let collected_at = s.collected_at;
        let focus_scope = scope
            .as_ref()
            .filter(|scope| m.assessment_scope.as_ref() == Some(*scope));
        for (id, project) in tree.sorted(cpu) {
            let name =
                projects
                    .get(id)
                    .copied()
                    .unwrap_or(if id.is_empty() { "Other" } else { id });
            let collapsed = m.projects.is_collapsed(id);
            let project_id = id.to_owned();
            let label = t(if collapsed {
                "Expand Project"
            } else {
                "Collapse Project"
            });
            body = body.child(
                row(name.to_string(), None, &project.usage, project.measured).child(
                    native_components::action_button(
                        format!("resource-project:{id}"),
                        label.clone(),
                        false,
                        false,
                    )
                    .small()
                    .tooltip(format!("{label}: {name}"))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        let monitor = &mut view.monitor;
                        if monitor.open
                            && monitor.assessment_epoch == panel_epoch
                            && monitor
                                .sample
                                .as_ref()
                                .is_some_and(|s| s.collected_at == collected_at)
                        {
                            monitor
                                .projects
                                .set_collapsed(project_id.clone(), !collapsed);
                            monitor.navigation_id = monitor.navigation_id.wrapping_add(1);
                            monitor.navigation_busy = false;
                            cx.notify();
                        }
                    })),
                ),
            );
            if collapsed {
                continue;
            }
            for (workspace, group) in project.sorted(cpu) {
                let name = workspaces
                    .get(workspace)
                    .map(|w| w.name.as_str())
                    .unwrap_or(workspace);
                body = body.child(row(
                    format!("  ↳ {name}"),
                    None,
                    &group.usage,
                    group.measured,
                ));
                for r in &group.sessions {
                    let agent = labels
                        .get(&(&r.session_id, &r.workspace_id, &r.tab_id))
                        .copied()
                        .unwrap_or("Terminal");
                    let session_row = row(
                        format!("      ↳ {agent} · {}", r.tab_id),
                        r.shell_pid,
                        &r.usage,
                        r.measured,
                    );
                    let focus = focus_scope.and_then(|(generation, workspace)| {
                        ResourceTabFocus::capture(
                            s,
                            r,
                            workspace,
                            *generation,
                            &self.terminals,
                            &self.mixed_panes,
                        )
                    });
                    let navigation = (focus.is_none() && !m.navigation_busy)
                        .then(|| ResourceWorkspaceTarget::capture(s, r))
                        .flatten()
                        .filter(|target| self.resource_target_root(target, id).is_some());
                    let session_row = session_row.when_some(navigation, |line, target| {
                        let project = id.to_owned();
                        let label = t("Open Saved Terminal");
                        line.child(
                            native_components::action_button(
                                format!("resource-open:{:?}", (&target.workspace, &target.tab, &target.session)),
                                label.clone(), false, false,
                            ).small()
                                .tooltip(format!("{label}: {}", target.tab))
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.open_resource_workspace(target.clone(), panel_epoch, project.clone(), window, cx);
                                })),
                        )
                    });
                    body = body.child(session_row.when_some(focus, |line, target| {
                        let project = id.to_owned();
                        let label = t("Focus Terminal");
                        line.child(
                            native_components::action_button(
                                format!(
                                    "resource-focus:{:?}",
                                    (&r.workspace_id, &r.tab_id, &r.session_id)
                                ),
                                label.clone(),
                                false,
                                false,
                            )
                            .small()
                            .tooltip(format!("{label}: {}", r.tab_id))
                            .on_click(cx.listener(
                                move |view, _, window, cx| {
                                    view.focus_resource_terminal(
                                        &target,
                                        panel_epoch,
                                        &project,
                                        window,
                                        cx,
                                    );
                                },
                            )),
                        )
                    }));
                }
            }
        }
        panel.child(body).into_any_element()
    }
}
