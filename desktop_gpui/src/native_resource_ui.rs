use super::*;
use crate::native_status_bar::StatusBar;
use alera_gpui_desktop::native_i18n::tr;
use alera_gpui_desktop::resource_inventory::{orphan_detail, ResourceNames};
use alera_gpui_desktop::resource_monitor::{keep_previous, memory, Snapshot, Usage};
use alera_gpui_desktop::resource_navigation::{ProjectDisclosure, ResourceTabFocus, ResourceWorkspaceTarget};
use alera_gpui_desktop::visual_tokens::FAINT;
use gpui::{canvas, point, PathBuilder, SharedString};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{hover_card::HoverCard, popover::Popover, scroll::ScrollableElement as _};
use std::collections::HashSet;
use std::time::Instant;

#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
#[path = "native_resource_smoke.rs"]
pub(super) mod smoke;

const RESOURCE_PANEL_WIDTH: f32 = 500.0;
const RESOURCE_PANEL_MAX_HEIGHT: f32 = 480.0;
const SPARKLINE_WIDTH: f32 = 48.0;
const SPARKLINE_HEIGHT: f32 = 14.0;
const CPU_COL_WIDTH: f32 = 56.0;
const MEM_COL_WIDTH: f32 = 74.0;
const ACTION_BUTTON_WIDTH: f32 = 20.0;
const ACTION_COL_WIDTH: f32 = 42.0;
const ABSENT_READING: &str = "-";
const MAX_SPARKLINE_SAMPLES: usize = 24;

#[derive(Default)]
pub(super) struct Monitor {
    /// The panel is on screen, either hovered or pinned by a click.
    open: bool,
    pinned: bool,
    busy: bool,
    by_cpu: bool,
    failed: bool,
    sample: Option<Snapshot>,
    sampled_at: Option<Instant>,
    /// Owned here so the position survives a panel that had nothing to draw.
    scroll: gpui::ScrollHandle,
    ticket: u64,
    panel_epoch: u64,
    focus_scope: Option<(u64, String)>,
    saved_terminal_session_ids: Option<HashSet<String>>,
    /// Kept while a later answer is missing, because it is only for display.
    names: ResourceNames,
    terminating_sessions: HashSet<String>,
    projects: ProjectDisclosure,
    navigation_id: u64,
    navigation_busy: bool,
}

#[derive(Clone)]
struct ResourceSessionTarget {
    workspace_id: String,
    tab_id: String,
    session_id: String,
    label: String,
}

impl Monitor {
    pub(super) fn is_open(&self) -> bool {
        self.open
    }
}

/// Uses the running Host's existing App-authenticated local bridge. No
/// fallback to a weaker lookup when the exact proof is unavailable.
fn verify_saved_resource_target(
    bridge: &RuntimeCliBridge,
    target: &ResourceWorkspaceTarget,
    root: &Path,
) -> bool {
    bridge.current_registered_workspaces().is_ok_and(|rows| target.matches_registered_root(root, &rows))
        && bridge.management_relay().request(
            "terminalClaims",
            serde_json::json!({"workspace":target.workspace,"tabId":target.tab,"sessionId":target.session}),
        ).is_ok_and(|value| target.matches_claim(&value))
}

fn cpu(usage: &Usage, s: &Snapshot) -> String {
    usage
        .cpu(s)
        .map(|x| format!("{x:.1}%"))
        .unwrap_or_else(|| ABSENT_READING.into())
}

fn memory_share(bytes: u64, total_bytes: u64) -> String {
    if total_bytes == 0 {
        return ABSENT_READING.into();
    }
    format!("{:.0}%", bytes as f64 * 100.0 / total_bytes as f64)
}

fn sparkline(history: &[u64], color: u32) -> gpui::AnyElement {
    let start = history.len().saturating_sub(MAX_SPARKLINE_SAMPLES);
    let samples = history[start..].to_vec();
    div()
        .w(px(SPARKLINE_WIDTH))
        .h(px(SPARKLINE_HEIGHT))
        .flex_shrink_0()
        .when(samples.len() >= 2, |slot| {
            slot.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let width = f32::from(bounds.size.width);
                        let height = f32::from(bounds.size.height);
                        if width <= 0.0 || height <= 0.0 || samples.len() < 2 {
                            return;
                        }
                        let Some(&min) = samples.iter().min() else {
                            return;
                        };
                        let Some(&max) = samples.iter().max() else {
                            return;
                        };
                        let span = max.saturating_sub(min);
                        let step_x = width / (samples.len() - 1) as f32;
                        let origin_x = f32::from(bounds.origin.x);
                        let origin_y = f32::from(bounds.origin.y);
                        let inset_y = 1.0;
                        let plot_h = (height - inset_y * 2.0).max(1.0);
                        let mut builder = PathBuilder::stroke(px(1.0));
                        for (index, &sample) in samples.iter().enumerate() {
                            let normalized = if span == 0 {
                                0.5
                            } else {
                                (sample.saturating_sub(min) as f64 / span as f64) as f32
                            };
                            let pt = point(
                                px(origin_x + step_x * index as f32),
                                px(origin_y + inset_y + (1.0 - normalized) * plot_h),
                            );
                            if index == 0 {
                                builder.move_to(pt);
                            } else {
                                builder.line_to(pt);
                            }
                        }
                        if let Ok(path) = builder.build() {
                            window.paint_path(path, rgb(color));
                        }
                    },
                )
                .w_full()
                .h_full(),
            )
        })
        .into_any_element()
}

fn process_usage_sum(s: &Snapshot) -> Usage {
    let mut total = Usage::default();
    for process in [&s.processes.app, &s.processes.host].into_iter().flatten() {
        total.cpu_percent += process.usage.cpu_percent;
        total.memory_bytes = total.memory_bytes.saturating_add(process.usage.memory_bytes);
        total.process_count = total.process_count.saturating_add(process.usage.process_count);
    }
    total
}

fn resource_tooltip(
    text: String,
) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    move |window, cx| gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
}

fn metric_cell(width: f32, value: String, muted: bool) -> gpui::AnyElement {
    div()
        .w(px(width))
        .flex_shrink_0()
        .font_family("JetBrains Mono")
        .text_size(px(10.5))
        .text_color(rgb(if muted { FAINT } else { TEXT }))
        .flex()
        .justify_end()
        .whitespace_nowrap()
        .child(value)
        .into_any_element()
}

struct ResourceRowOptions<'a> {
    id: SharedString,
    indent_px: f32,
    label: String,
    suffix: Option<String>,
    subtitle: Option<String>,
    leading: Option<gpui::AnyElement>,
    bold: bool,
    usage: &'a Usage,
    measured: bool,
    show_sparkline: bool,
    trailing: Option<gpui::AnyElement>,
    tooltip: Option<String>,
    clickable: bool,
}

fn render_resource_row(
    options: ResourceRowOptions<'_>,
    snapshot: &Snapshot,
) -> gpui::Stateful<gpui::Div> {
    let cpu_text = if options.measured {
        cpu(options.usage, snapshot)
    } else {
        ABSENT_READING.into()
    };
    let mem_text = if options.measured {
        memory(options.usage.memory_bytes)
    } else {
        ABSENT_READING.into()
    };
    let cpu_muted = !options.measured || snapshot.warming || snapshot.host.cpu_core_count == 0;
    let row = div()
        .id(options.id)
        .w_full()
        .pl(px(12.0 + options.indent_px))
        .pr(px(12.0))
        .py(px(5.0))
        .flex()
        .items_center()
        .gap_2()
        .when(options.clickable, |el| {
            el.cursor_pointer().hover(|style| style.bg(rgb(ACTIVE)))
        })
        .when_some(options.tooltip, |el, tip| el.tooltip(resource_tooltip(tip)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(1.0))
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .when_some(options.leading, |line, lead| line.child(lead))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(rgb(TEXT))
                                .when(options.bold, |t| t.font_weight(gpui::FontWeight::SEMIBOLD))
                                .child(options.label),
                        )
                        .when_some(options.suffix, |line, suffix| {
                            line.child(
                                div()
                                    .flex_shrink_0()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(10.5))
                                    .text_color(rgb(FAINT))
                                    .child(suffix),
                            )
                        }),
                )
                .when_some(options.subtitle, |col, subtitle| {
                    col.child(
                        div()
                            .text_size(px(10.0))
                            .text_color(rgb(FAINT))
                            .truncate()
                            .child(subtitle),
                    )
                }),
        )
        .child(if options.show_sparkline && options.measured {
            sparkline(&options.usage.history, MUTED)
        } else {
            div()
                .w(px(SPARKLINE_WIDTH))
                .h(px(SPARKLINE_HEIGHT))
                .flex_shrink_0()
                .into_any_element()
        })
        .child(metric_cell(CPU_COL_WIDTH, cpu_text, cpu_muted))
        .child(metric_cell(MEM_COL_WIDTH, mem_text, !options.measured))
        .child(
            div()
                .w(px(ACTION_COL_WIDTH))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_end()
                .children(options.trailing),
        );
    row
}

impl Workbench {
    fn resource_focus_scope(&self) -> Option<(u64, String)> {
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
}

impl StatusBar {
    /// Not for code that runs while the Workbench is being updated.
    fn resource_focus_scope(&self, cx: &App) -> Option<(u64, String)> {
        self.workbench.upgrade()?.read(cx).resource_focus_scope()
    }

    pub(super) fn refresh_resources(&mut self, cx: &mut Context<Self>) {
        if self.monitor.busy {
            return;
        }
        self.monitor.busy = true;
        self.monitor.ticket = self.monitor.ticket.wrapping_add(1);
        let ticket = self.monitor.ticket;
        let expanded = self.monitor.open;
        let panel_epoch = self.monitor.panel_epoch;
        let focus_scope = expanded.then(|| self.resource_focus_scope(cx)).flatten();
        let bridge = self.runtime_bridge(cx);
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    let bridge = bridge.map(Ok).unwrap_or_else(RuntimeCliBridge::discover)?;
                    let snapshot = bridge.resource_snapshot(expanded)?;
                    let inventory = expanded
                        .then(|| bridge.host_terminal_inventory().ok())
                        .flatten();
                    Ok((snapshot, inventory))
                })
                .await;
            let (result, inventory) = match result {
                Ok((snapshot, inventory)) => (Ok(snapshot), inventory),
                Err(error) => (Err(error), None),
            };
            let (terminal_session_ids, names) = inventory
                .map(|inventory| (inventory.terminal_session_ids, inventory.names))
                .unzip();
            let Some(delay) = owner
                .update(cx, |view, cx| {
                    let current_scope = view.resource_focus_scope(cx);
                    let m = &mut view.monitor;
                    m.busy = false;
                    m.focus_scope = if m.open
                        && m.panel_epoch == panel_epoch
                        && focus_scope == current_scope
                    {
                        focus_scope
                    } else {
                        None
                    };
                    if let Some(names) = names {
                        m.names = names;
                    }
                    m.saved_terminal_session_ids = if m.open
                        && m.panel_epoch == panel_epoch
                        && expanded
                    {
                        terminal_session_ids
                    } else {
                        None
                    };
                    let failed = result
                        .as_ref()
                        .is_err_and(|e: &std::io::Error| e.kind() != std::io::ErrorKind::WouldBlock);
                    let incomplete = !failed && result.as_ref().map_or(true, |s| s.warming);
                    let previous = m.sample.as_ref()
                        .zip(m.sampled_at.map(|at| at.elapsed()));
                    if keep_previous(previous, &result) {
                        m.failed = false;
                    } else {
                        m.failed = failed;
                        m.sample = result.ok();
                        m.sampled_at = m.sample.is_some().then(Instant::now);
                    }
                    cx.notify();
                    if m.open != expanded {
                        0
                    } else if expanded || incomplete {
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

    fn confirm_resource_session_termination(
        &mut self,
        target: ResourceSessionTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let saved_session_is_current = self
            .monitor
            .saved_terminal_session_ids
            .as_ref()
            .and_then(|ids| {
                self.monitor.sample.as_ref().and_then(|snapshot| {
                    snapshot.session_is_orphan(
                        Some(ids),
                        &target.workspace_id,
                        &target.tab_id,
                        &target.session_id,
                    )
                })
            })
            == Some(false);
        if !self.monitor.open
            || window.has_active_dialog(cx)
            || !saved_session_is_current
        {
            return;
        }
        let locale = self.inputs.locale;
        let owner = cx.entity().downgrade();
        let description = tr(
            locale,
            "Force-quits {name}. Anything running in that terminal is lost.",
        )
        .replace("{name}", &target.label);
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            let target = target.clone();
            dialog
                .title(tr(locale, "Close Terminal Session"))
                .width(px(420.0))
                .description(div().min_w_0().text_sm().child(description.clone()))
                .footer(crate::native_delete_question::question_footer(
                    locale,
                    tr(locale, "Close"),
                    true,
                    std::rc::Rc::new(move |_: &mut Window, cx: &mut gpui::App| {
                    let _ = owner.update(cx, |view, cx| {
                        view.start_resource_session_termination(
                            vec![target.clone()],
                            false,
                            false,
                            cx,
                        );
                    });
                    }),
                ))
                .on_ok(|_, _, _| false)
        });
    }

    /// Verify against a fresh Host resource sweep and every persisted Host tab
    /// immediately before closing. Bulk orphan cleanup skips sessions that
    /// gained a saved tab after the list was rendered.
    fn start_resource_session_termination(
        &mut self,
        targets: Vec<ResourceSessionTarget>,
        expected_orphan: bool,
        skip_stale: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.monitor.open {
            return;
        }
        let (Some(snapshot), Some(saved_terminal_session_ids)) = (
            self.monitor.sample.as_ref(),
            self.monitor.saved_terminal_session_ids.as_ref(),
        ) else {
            return;
        };
        let mut seen = HashSet::new();
        let mut eligible = Vec::new();
        for target in targets {
            if target.session_id.is_empty()
                || !seen.insert(target.session_id.clone())
                || self.monitor.terminating_sessions.contains(&target.session_id)
            {
                continue;
            }
            let matches_expected_kind = snapshot.session_is_orphan(
                Some(saved_terminal_session_ids),
                &target.workspace_id,
                &target.tab_id,
                &target.session_id,
            ) == Some(expected_orphan);
            if !matches_expected_kind {
                if skip_stale {
                    continue;
                }
                return;
            }
            eligible.push(target);
        }
        let targets = eligible;
        if targets.is_empty() {
            return;
        }
        self.monitor
            .terminating_sessions
            .extend(targets.iter().map(|target| target.session_id.clone()));
        let target_ids: Vec<_> = targets
            .iter()
            .map(|target| target.session_id.clone())
            .collect();
        let panel_epoch = self.monitor.panel_epoch;
        let bridge = self.runtime_bridge(cx);
        let owner = cx.entity().downgrade();
        cx.notify();
        cx.spawn(async move |_, cx| {
            let result = cx
                .background_spawn(async move {
                    let bridge = bridge.map(Ok).unwrap_or_else(RuntimeCliBridge::discover)?;
                    let snapshot = bridge.resource_snapshot(true)?;
                    let saved_terminal_session_ids =
                        bridge.host_terminal_inventory()?.terminal_session_ids;
                    let mut first_error = None;
                    for target in &targets {
                        let is_orphan = snapshot.session_is_orphan(
                            Some(&saved_terminal_session_ids),
                            &target.workspace_id,
                            &target.tab_id,
                            &target.session_id,
                        );
                        if is_orphan != Some(expected_orphan) {
                            if skip_stale {
                                continue;
                            }
                            return Err(std::io::Error::new(
                                std::io::ErrorKind::WouldBlock,
                                "Terminal ownership changed; refresh before closing",
                            ));
                        }
                        if let Err(error) = bridge.close_resource_terminal(
                            &target.session_id,
                            &target.workspace_id,
                            &target.tab_id,
                        ) {
                            if !skip_stale {
                                return Err(error);
                            }
                            if first_error.is_none() {
                                first_error = Some(error);
                            }
                        }
                    }
                    first_error.map_or(Ok(()), Err)
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                for session_id in target_ids {
                    view.monitor.terminating_sessions.remove(&session_id);
                }
                view.monitor.saved_terminal_session_ids = None;
                if let Err(error) = result {
                    let message = tr_message(
                        view.inputs.locale,
                        &format!("Resource session close refused: {error}"),
                    );
                    view.update_workbench(cx, move |view, cx| {
                        view.model.set_status(message);
                        cx.notify();
                    });
                }
                if view.monitor.panel_epoch == panel_epoch {
                    view.refresh_resources(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn close_resources(&mut self, cx: &mut Context<Self>) {
        self.show_resources(false, false, cx);
    }

    fn show_resources(&mut self, open: bool, pinned: bool, cx: &mut Context<Self>) {
        self.monitor.pinned = open && pinned;
        if self.monitor.open == open {
            // Pinning a hovered panel keeps its sample and link checks.
            cx.notify();
            return;
        }
        self.monitor.open = open;
        if open {
            self.monitor.scroll.set_offset(point(px(0.0), px(0.0)));
        }
        self.monitor.panel_epoch = self.monitor.panel_epoch.wrapping_add(1);
        self.monitor.focus_scope = None;
        self.monitor.saved_terminal_session_ids = None;
        self.monitor.navigation_id = self.monitor.navigation_id.wrapping_add(1);
        self.monitor.navigation_busy = false;
        if self.monitor.open {
            self.update_workbench(cx, |view, cx| {
                view.execution_plans.close();
                cx.notify();
            });
        }
        self.refresh_resources(cx);
        cx.notify();
    }

    /// The panel still shows what a row was clicked in.
    fn shows_resource_project(&self, panel_epoch: u64, project: &str) -> bool {
        let m = &self.monitor;
        m.open && m.panel_epoch == panel_epoch && !m.projects.is_collapsed(project)
    }

    fn end_resource_navigation(&mut self, cx: &mut Context<Self>) {
        self.monitor.navigation_busy = false;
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
        if !self.shows_resource_project(panel_epoch, project) {
            return;
        }
        let Some(owner) = self.workbench.upgrade() else {
            return;
        };
        let workbench = owner.read(cx);
        let Some((generation, workspace)) = workbench.resource_focus_scope() else {
            return;
        };
        let m = &self.monitor;
        let Some(snapshot) = m.sample.as_ref().filter(|_| {
            m.focus_scope
                .as_ref()
                .is_some_and(|scope| scope.0 == generation && scope.1 == workspace)
        }) else {
            return;
        };
        let Some(id @ WorkbenchTabIdentity::Host(host)) = target.resolve(
            snapshot,
            &workspace,
            generation,
            &workbench.terminals,
            &workbench.mixed_panes,
        ) else {
            return;
        };
        // The general focus path also handles detached windows. Never reach that branch here.
        if !workbench.host_tab_is_detached(host) && workbench.mixed_tabs.contains(id) {
            let id = id.clone();
            self.monitor.navigation_id = self.monitor.navigation_id.wrapping_add(1);
            self.end_resource_navigation(cx);
            window.defer(cx, move |window, cx| {
                owner.update(cx, |view, cx| {
                    view.focus_mixed_tab(&id, window, cx);
                });
            });
        }
    }

    fn open_resource_workspace(
        &mut self,
        target: ResourceWorkspaceTarget,
        panel_epoch: u64,
        project: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(workbench) = self.workbench.upgrade() else { return; };
        let Some(path) = workbench.read(cx).resource_target_root(&target, &project) else { return; };
        if !self.shows_resource_project(panel_epoch, &project)
            || !self.monitor.sample.as_ref().is_some_and(|s| target.matches_sample(s))
        {
            return;
        }
        let Some(bridge) = self.runtime_bridge(cx) else {
            let message = tr(self.inputs.locale, "Saved terminal is no longer available");
            self.update_workbench(cx, move |view, cx| {
                view.model.set_error_status(message);
                cx.notify();
            });
            return;
        };
        // Reaches nothing that could come back to this bar.
        let (from_generation, navigation_epoch, original_center) = workbench.update(cx, |view, _| {
            view.agent_navigation.cancel();
            (view.workspace_generation, view.agent_navigation.epoch(), view.center_view)
        });
        let owner = self.workbench.clone();
        let original_focus = window.focused(cx);
        let window_handle = window.window_handle();
        self.monitor.navigation_id = self.monitor.navigation_id.wrapping_add(1);
        let request = self.monitor.navigation_id;
        self.monitor.navigation_busy = true;
        cx.notify();
        cx.spawn(async move |bar, cx| {
            let started = Instant::now();
            let verify = bridge.clone();
            let req = target.clone();
            let target_path = path.clone();
            let root = cx.background_spawn(async move {
                let root = dunce::canonicalize(&target_path).ok()?;
                (root.is_dir() && verify_saved_resource_target(&verify, &req, &root)).then_some(root)
            }).await;
            let transition = window_handle.update(cx, |_, window, cx| {
                let bar = bar.upgrade()?;
                owner.update(cx, |view, cx| {
                    let shown = bar.read(cx);
                    if shown.monitor.navigation_id != request {
                        return None;
                    }
                    let current = shown.shows_resource_project(panel_epoch, &project)
                        && view.workspace_generation == from_generation
                        && view.agent_navigation.epoch() == navigation_epoch
                        && view.center_view == original_center
                        && window.is_window_active() && window.focused(cx) == original_focus
                        && view.resource_target_root(&target, &project).as_ref() == Some(&path)
                        && shown.monitor.sample.as_ref().is_some_and(|s| target.matches_sample(s));
                    if !current {
                        bar.update(cx, |bar, cx| bar.end_resource_navigation(cx));
                        return None;
                    }
                    let Some(root) = root.filter(|r| r != view.model.root() && started.elapsed() < Duration::from_secs(8)) else {
                        bar.update(cx, |bar, cx| bar.end_resource_navigation(cx));
                        view.model.set_error_status(tr(view.settings_menu_locale, "Saved terminal is no longer available"));
                        cx.notify();
                        return None;
                    };
                    view.switch_workspace_without_terminal(root.clone(), cx);
                    if view.workspace_generation != from_generation.wrapping_add(1)
                        || view.model.root() != root
                    {
                        // The normal switch reports a guarded/draft failure.
                        bar.update(cx, |bar, cx| bar.end_resource_navigation(cx));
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
                    let Some(bar) = bar.upgrade() else { return true; };
                    owner.update(cx, |view, cx| {
                        let shown = bar.read(cx);
                        if shown.monitor.navigation_id != request {
                            return true;
                        }
                        if !shown.shows_resource_project(panel_epoch, &project)
                            || view.workspace_generation != generation || view.model.root() != root
                            || view.agent_navigation.epoch() != epoch
                            || view.center_view != CenterView::Terminal
                            || !window.is_window_active() || window.focused(cx) != focus
                        {
                            bar.update(cx, |bar, cx| bar.end_resource_navigation(cx));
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
                                    bar.update(cx, |bar, cx| bar.end_resource_navigation(cx));
                                    view.focus_mixed_tab(&id, window, cx);
                                    cx.notify();
                                    return true;
                                }
                            }
                        }
                        if !proof || attempt == 12 || verified_at.elapsed() >= Duration::from_secs(8) {
                            bar.update(cx, |bar, cx| bar.end_resource_navigation(cx));
                            view.model.set_error_status(tr(view.settings_menu_locale, "Workspace opened, but the saved terminal is unavailable"));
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

    pub(super) fn resource_chip(&self, window: &Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.inputs.locale;
        let sample = self
            .monitor
            .sample
            .as_ref()
            .filter(|s| s.processes.app.is_some());
        let memory_text = sample
            .map(|s| memory(s.totals.memory_bytes))
            .unwrap_or_else(|| ABSENT_READING.into());
        let session_text = sample
            .map(|s| {
                s.sessions
                    .iter()
                    .filter(|row| row.running)
                    .count()
                    .to_string()
            })
            .unwrap_or_else(|| ABSENT_READING.into());
        let tint = MUTED;
        let title = tr(locale, "Resource Manager");
        let trigger = Button::new("resource-chip")
            .ghost()
            .compact()
            .rounded(px(0.0))
            .h(px(STATUS_BAR_HEIGHT))
            .flex_shrink_0()
            .px(px(8.0))
            .py_0()
            .border_l_1()
            .border_color(rgb(BORDER))
            .accessibility_label(title)
            .child(
                div()
                    .flex()
                    .items_center()
                    .whitespace_nowrap()
                    .child(icon(UiIcon::Activity, 13.0, tint))
                    .child(div().w(px(6.0)))
                    .child(
                        div()
                            .font_family("JetBrains Mono")
                            .text_size(px(10.0))
                            .text_color(rgb(tint))
                            .child(memory_text),
                    )
                    .child(div().w(px(6.0)))
                    .child(icon(UiIcon::Terminal, 11.0, tint))
                    .child(div().w(px(4.0)))
                    .child(
                        div()
                            .font_family("JetBrains Mono")
                            .text_size(px(10.0))
                            .text_color(rgb(tint))
                            .child(session_text),
                    ),
            );
        let pinned = self.monitor.open && self.monitor.pinned;
        let hovered = self.monitor.open && !self.monitor.pinned;
        let popup = Popover::new("resource-popover")
            .anchor(gpui::Anchor::BottomRight)
            .offset(px(0.0))
            .open(pinned)
            .trigger(trigger)
            .p_0()
            .on_open_change(cx.listener(|view, open: &bool, _, cx| {
                view.show_resources(*open, true, cx);
            }))
            .when(pinned, |popup| popup.child(self.resource_panel(window, cx)));
        HoverCard::new("resource-hover")
            .anchor(gpui::Anchor::BottomRight)
            .open_delay(Duration::from_millis(300))
            .close_delay(Duration::from_millis(180))
            .trigger(popup)
            .appearance(hovered)
            .on_open_change(cx.listener(|view, open: &bool, _, cx| {
                // A pinned panel stays until the next click.
                if !view.monitor.pinned {
                    view.show_resources(*open, false, cx);
                }
            }))
            .when(hovered, |card| card.p_0().child(self.resource_panel(window, cx)))
            .into_any_element()
    }

    fn resource_panel(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let Some(workbench) = self.workbench.upgrade() else {
            return div().into_any_element();
        };
        let workbench = workbench.read(cx);
        let viewport = window.viewport_size();
        let locale = self.inputs.locale;
        let t = |key: &str| tr(locale, key);
        let m = &self.monitor;
        let mut panel = div()
            .id("resource-panel")
            .w(px(
                (f32::from(viewport.width) - 16.).clamp(1., RESOURCE_PANEL_WIDTH),
            ))
            .max_h(px(
                (f32::from(viewport.height) - STATUS_BAR_HEIGHT - 20.)
                    .clamp(1., RESOURCE_PANEL_MAX_HEIGHT),
            ))
            .bg(rgb(ELEVATED))
            .border_1()
            .border_color(rgb(BORDER_ACTIVE))
            .rounded(px(10.0))
            .overflow_hidden()
            .flex()
            .flex_col()
            .text_sm()
            .text_color(rgb(TEXT))
            .child(
                div()
                    .flex_shrink_0()
                    .pl(px(12.0))
                    .pr(px(8.0))
                    .py(px(6.0))
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icon(UiIcon::Activity, 13.0, MUTED))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child(t("Resource Manager")),
                    )
                    .child(
                        icon_button("resource-close", UiIcon::Close, t("Close"), false)
                            .w(px(24.0))
                            .h(px(24.0))
                            .on_click(cx.listener(|v, _, _, cx| v.close_resources(cx))),
                    ),
            );
        if m.navigation_busy {
            panel = panel.child(
                div()
                    .flex_shrink_0()
                    .px(px(12.0))
                    .py(px(5.0))
                    .bg(rgb(TOOLBAR))
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(t("Checking the saved terminal")),
            );
        }
        let Some(s) = m.sample.as_ref().filter(|s| s.processes.app.is_some()) else {
            return panel
                .child(
                    div()
                        .py(px(28.0))
                        .px_4()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_2()
                        .child(icon(
                            UiIcon::Activity,
                            20.0,
                            if m.failed { AGENT_WAITING } else { FAINT },
                        ))
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(if m.failed { AGENT_WAITING } else { MUTED }))
                                .child(t(if m.failed {
                                    "Resource monitor unavailable"
                                } else {
                                    "Measuring resource usage"
                                })),
                        ),
                )
                .into_any_element();
        };
        let sys = &s.host;
        let share = memory_share(s.totals.memory_bytes, sys.total_memory_bytes);
        panel = panel
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(12.0))
                    .py(px(8.0))
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .flex()
                    .items_center()
                    .gap(px(14.0))
                    .child(
                        div()
                            .id("resource-total-cpu")
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .tooltip(resource_tooltip(t("Total CPU across Alera and every terminal it spawned, as a share of everything this machine can run at once.")))
                            .child(div().text_xs().text_color(rgb(FAINT)).child("CPU"))
                            .child(
                                div()
                                    .font_family("JetBrains Mono")
                                    .text_size(px(11.0))
                                    .text_color(rgb(TEXT))
                                    .child(cpu(&s.totals, s)),
                            ),
                    )
                    .child(
                        div()
                            .id("resource-total-memory")
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .tooltip(resource_tooltip(t("Resident memory of Alera, the runtime host, and every terminal process.")))
                            .child(div().text_xs().text_color(rgb(FAINT)).child(t("Memory")))
                            .child(
                                div()
                                    .font_family("JetBrains Mono")
                                    .text_size(px(11.0))
                                    .text_color(rgb(TEXT))
                                    .child(memory(s.totals.memory_bytes)),
                            ),
                    )
                    .child(
                        div()
                            .id("resource-system-summary")
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .justify_end()
                            .tooltip(resource_tooltip(t("Share of the machine memory these processes hold.")))
                            .child(
                                div()
                                    .truncate()
                                    .font_family("JetBrains Mono")
                                    .text_size(px(10.0))
                                    .text_color(rgb(MUTED))
                                    .child(tr_message(locale, &format!(
                                        "{share} {} · {} CPU · {} / {}",
                                        t("of RAM"),
                                        sys.cpu_core_count,
                                        memory(sys.used_memory_bytes),
                                        memory(sys.total_memory_bytes),
                                    ))),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(12.0))
                    .py(px(4.0))
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(rgb(FAINT))
                            .child(t("Name")),
                    )
                    .child(div().w(px(SPARKLINE_WIDTH)).flex_shrink_0())
                    .child(
                        div()
                            .id("resource-cpu")
                            .w(px(CPU_COL_WIDTH))
                            .flex_shrink_0()
                            .py(px(2.0))
                            .cursor_pointer()
                            .flex()
                            .justify_end()
                            .text_xs()
                            .text_color(rgb(if m.by_cpu { TEXT } else { FAINT }))
                            .hover(|style| style.text_color(rgb(TEXT)))
                            .tooltip(resource_tooltip(t("Sort by CPU")))
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.monitor.by_cpu = true;
                                cx.notify()
                            }))
                            .child("CPU"),
                    )
                    .child(
                        div()
                            .id("resource-ram")
                            .w(px(MEM_COL_WIDTH))
                            .flex_shrink_0()
                            .py(px(2.0))
                            .cursor_pointer()
                            .flex()
                            .justify_end()
                            .text_xs()
                            .text_color(rgb(if !m.by_cpu { TEXT } else { FAINT }))
                            .hover(|style| style.text_color(rgb(TEXT)))
                            .tooltip(resource_tooltip(t("Sort by Memory")))
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.monitor.by_cpu = false;
                                cx.notify()
                            }))
                            .child(t("Memory")),
                    )
                    .child(div().w(px(ACTION_COL_WIDTH)).flex_shrink_0()),
            );
        let agents: std::collections::HashMap<_, _> = workbench
            .terminals
            .sessions
            .iter()
            .filter_map(|r| {
                let agent = native_agent_quota_ui::sidebar_agent_display_name(r.display_agent()?);
                Some(((&r.handle, &r.workspace_id, &r.tab_id), agent))
            })
            .collect();
        let agent_of = |r: &alera_gpui_desktop::resource_monitor::Session| {
            agents.get(&(&r.session_id, &r.workspace_id, &r.tab_id)).copied()
        };
        let terminal_name = t("Terminal");
        let catalog = workbench.runtime_catalog.as_deref();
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
        let workspace_name = |id: &str| {
            m.names
                .workspace(id)
                .or_else(|| workspaces.get(id).map(|w| w.name.as_str()))
        };
        let by_cpu = m.by_cpu && !s.warming;
        let orphan_session_ids = s.orphan_session_ids(m.saved_terminal_session_ids.as_ref());
        let inventory_known = orphan_session_ids.is_some();
        let orphan_ids: HashSet<_> = orphan_session_ids
            .as_ref()
            .into_iter()
            .flatten()
            .cloned()
            .collect();
        let orphan_sessions: Vec<_> = s
            .sessions
            .iter()
            .filter(|session| session.running && orphan_ids.contains(&session.session_id))
            .collect();
        let tree = s.groups_excluding(
            |id| {
                m.names
                    .project_of(id)
                    .or_else(|| workspaces.get(id).map(|w| w.project_id.as_str()))
            },
            by_cpu,
            &orphan_ids,
        );
        let panel_epoch = m.panel_epoch;
        let collected_at = s.collected_at;
        let current_scope = workbench.resource_focus_scope();
        let focus_scope = current_scope
            .as_ref()
            .filter(|scope| m.focus_scope.as_ref() == Some(*scope));
        let mut body = div()
            .id("resource-rows")
            .w_full()
            .flex_1()
            .min_h_0()
            .track_scroll(&m.scroll)
            .overflow_y_scroll();
        let sorted_projects = tree.sorted(by_cpu);
        if sorted_projects.is_empty() && orphan_sessions.is_empty() {
            body = body.child(
                div()
                    .py(px(20.0))
                    .px_4()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.0))
                    .child(icon(UiIcon::Activity, 16.0, FAINT))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(t("No terminal sessions are running")),
                    ),
            );
        } else {
            for (id, project) in sorted_projects {
                // These terminals have a saved tab. Only the ones below, which
                // no tab claims, are unattributed.
                let fallback_name = t("Unknown Project");
                let name = m
                    .names
                    .project(id)
                    .or_else(|| projects.get(id).copied())
                    .unwrap_or(fallback_name.as_str());
                let collapsed = m.projects.is_collapsed(id);
                let project_id = id.to_owned();
                let toggle_label = t(if collapsed {
                    "Expand Project"
                } else {
                    "Collapse Project"
                });
                body = body.child(
                    render_resource_row(
                        ResourceRowOptions {
                            id: format!("resource-project:{id}").into(),
                            indent_px: 0.0,
                            label: name.to_string(),
                            suffix: None,
                            subtitle: None,
                            leading: Some(
                                icon(
                                    if collapsed {
                                        UiIcon::ChevronRight
                                    } else {
                                        UiIcon::ChevronDown
                                    },
                                    12.0,
                                    FAINT,
                                )
                                .into_any_element(),
                            ),
                            bold: true,
                            usage: &project.usage,
                            measured: project.measured,
                            show_sparkline: false,
                            trailing: None,
                            tooltip: Some(format!("{toggle_label}: {name}")),
                            clickable: true,
                        },
                        s,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        let monitor = &mut view.monitor;
                        if monitor.open
                            && monitor.panel_epoch == panel_epoch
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
                );
                if collapsed {
                    continue;
                }
                for (workspace, group) in project.sorted(by_cpu) {
                    let ws_name = workspace_name(workspace)
                        .map(str::to_owned)
                        .unwrap_or_else(|| t("Unknown Workspace"));
                    body = body.child(render_resource_row(
                        ResourceRowOptions {
                            id: format!("resource-workspace:{id}:{workspace}").into(),
                            indent_px: 12.0,
                            label: ws_name,
                            suffix: None,
                            subtitle: None,
                            leading: None,
                            bold: false,
                            usage: &group.usage,
                            measured: group.measured,
                            show_sparkline: false,
                            trailing: None,
                            tooltip: None,
                            clickable: false,
                        },
                        s,
                    ));
                    for r in &group.sessions {
                        let (title, agent) =
                            m.names.terminal(&r.session_id, agent_of(*r), &terminal_name);
                        let focus = focus_scope.and_then(|(generation, workspace)| {
                            ResourceTabFocus::capture(
                                s,
                                r,
                                workspace,
                                *generation,
                                &workbench.terminals,
                                &workbench.mixed_panes,
                            )
                        });
                        let navigation = (focus.is_none() && !m.navigation_busy)
                            .then(|| ResourceWorkspaceTarget::capture(s, r))
                            .flatten()
                            .filter(|target| workbench.resource_target_root(target, id).is_some());
                        let pid_info = r
                            .shell_pid
                            .map(|p| format!("PID {p} · {} {}", r.usage.process_count, t("processes")));
                        let (row_id, mut trailing, tooltip, clickable) = if focus.is_some() {
                            let label = t("Focus Terminal");
                            let tip = match pid_info.as_deref() {
                                Some(info) => format!("{label}: {title} ({info})"),
                                None => format!("{label}: {title}"),
                            };
                            (
                                format!(
                                    "resource-focus:{:?}",
                                    (&r.workspace_id, &r.tab_id, &r.session_id)
                                ),
                                Some(icon(UiIcon::ChevronRight, 12.0, MUTED).into_any_element()),
                                Some(tip),
                                true,
                            )
                        } else if let Some(target) = navigation.as_ref() {
                            let label = t("Open Saved Terminal");
                            let tip = match pid_info.as_deref() {
                                Some(info) => format!("{label}: {title} ({info})"),
                                None => format!("{label}: {title}"),
                            };
                            (
                                format!(
                                    "resource-open:{:?}",
                                    (&target.workspace, &target.tab, &target.session)
                                ),
                                Some(icon(UiIcon::Open, 12.0, MUTED).into_any_element()),
                                Some(tip),
                                true,
                            )
                        } else {
                            (
                                format!(
                                    "resource-session:{:?}",
                                    (&r.workspace_id, &r.tab_id, &r.session_id)
                                ),
                                None,
                                pid_info,
                                false,
                            )
                        };
                        let close_target = ResourceSessionTarget {
                            workspace_id: r.workspace_id.clone(),
                            tab_id: r.tab_id.clone(),
                            session_id: r.session_id.clone(),
                            label: title.clone(),
                        };
                        let close_button = inventory_known.then(|| {
                            icon_button(
                                gpui::SharedString::from(format!("resource-session-close-{}", r.session_id)),
                                UiIcon::Close,
                                t("Close Terminal Session"),
                                false,
                            )
                            .w(px(ACTION_BUTTON_WIDTH))
                            .h(px(ACTION_BUTTON_WIDTH))
                            .disabled(m.terminating_sessions.contains(&r.session_id))
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.confirm_resource_session_termination(
                                    close_target.clone(),
                                    window,
                                    cx,
                                );
                            }))
                            .into_any_element()
                        });
                        if trailing.is_some() || close_button.is_some() {
                            trailing = Some(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(1.0))
                                    .children(trailing)
                                    .children(close_button)
                                    .into_any_element(),
                            );
                        }
                        let mut session_row = render_resource_row(
                            ResourceRowOptions {
                                id: row_id.into(),
                                indent_px: 24.0,
                                label: title,
                                suffix: agent,
                                subtitle: None,
                                leading: Some(
                                    div()
                                        .w(px(6.0))
                                        .h(px(6.0))
                                        .flex_shrink_0()
                                        .rounded_full()
                                        .bg(rgb(if r.running { AGENT_DONE } else { FAINT }))
                                        .into_any_element(),
                                ),
                                bold: false,
                                usage: &r.usage,
                                measured: r.measured,
                                show_sparkline: true,
                                trailing,
                                tooltip,
                                clickable,
                            },
                            s,
                        );
                        if let Some(target) = focus {
                            let project = id.to_owned();
                            session_row = session_row.on_click(cx.listener(
                                move |view, _, window, cx| {
                                    view.focus_resource_terminal(
                                        &target,
                                        panel_epoch,
                                        &project,
                                        window,
                                        cx,
                                    );
                                },
                            ));
                        } else if let Some(target) = navigation {
                            let project = id.to_owned();
                            session_row = session_row.on_click(cx.listener(
                                move |view, _, window, cx| {
                                    view.open_resource_workspace(
                                        target.clone(),
                                        panel_epoch,
                                        project.clone(),
                                        window,
                                        cx,
                                    );
                                },
                            ));
                        }
                        body = body.child(session_row);
                    }
                }
            }
        }
        if !orphan_sessions.is_empty() {
            body = body.child(
                div()
                    .border_t_1()
                    .border_color(rgb(BORDER))
                    .mt(px(4.0))
                    .pt(px(4.0))
                    .child(render_resource_row(
                        ResourceRowOptions {
                            id: "resource-orphan-terminals".into(),
                            indent_px: 0.0,
                            label: t("Unattributed Terminals"),
                            suffix: None,
                            subtitle: None,
                            leading: None,
                            bold: true,
                            usage: &s.totals,
                            measured: false,
                            show_sparkline: false,
                            trailing: None,
                            tooltip: None,
                            clickable: false,
                        },
                        s,
                    )),
            );
            for session in &orphan_sessions {
                let title = agent_of(*session).unwrap_or(&terminal_name);
                let target = ResourceSessionTarget {
                    workspace_id: session.workspace_id.clone(),
                    tab_id: session.tab_id.clone(),
                    session_id: session.session_id.clone(),
                    label: title.to_owned(),
                };
                let pending = m.terminating_sessions.contains(&session.session_id);
                let kill = icon_button(
                    gpui::SharedString::from(format!("resource-orphan-kill-{}", session.session_id)),
                    UiIcon::Close,
                    t("Kill Orphan Terminal"),
                    false,
                )
                .w(px(ACTION_BUTTON_WIDTH))
                .h(px(ACTION_BUTTON_WIDTH))
                .disabled(pending)
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.start_resource_session_termination(
                        vec![target.clone()],
                        true,
                        false,
                        cx,
                    );
                }))
                .into_any_element();
                body = body.child(render_resource_row(
                    ResourceRowOptions {
                        id: format!("resource-orphan-session:{}", session.session_id).into(),
                        indent_px: 12.0,
                        label: title.to_owned(),
                        suffix: Some(orphan_detail(
                            workspace_name(&session.workspace_id),
                            &session.session_id,
                        )),
                        subtitle: None,
                        leading: Some(
                            div()
                                .w(px(6.0))
                                .h(px(6.0))
                                .flex_shrink_0()
                                .rounded_full()
                                .bg(rgb(if session.running { AGENT_DONE } else { FAINT }))
                                .into_any_element(),
                        ),
                        bold: false,
                        usage: &session.usage,
                        measured: session.measured,
                        show_sparkline: true,
                        trailing: Some(kill),
                        tooltip: None,
                        clickable: false,
                    },
                    s,
                ));
            }
        }
        let alera_usage = process_usage_sum(s);
        let mut alera_section = div()
            .border_t_1()
            .border_color(rgb(BORDER))
            .py(px(2.0))
            .child(render_resource_row(
                ResourceRowOptions {
                    id: "resource-alera-total".into(),
                    indent_px: 0.0,
                    label: "Alera".into(),
                    suffix: None,
                    subtitle: None,
                    leading: None,
                    bold: true,
                    usage: &alera_usage,
                    measured: s.processes.app.is_some() || s.processes.host.is_some(),
                    show_sparkline: false,
                    trailing: None,
                    tooltip: None,
                    clickable: false,
                },
                s,
            ));
        for (id_key, name, process) in [
            ("resource-process-app", "GPUI", &s.processes.app),
            ("resource-process-host", "Runtime Host", &s.processes.host),
        ] {
            if let Some(p) = process {
                alera_section = alera_section.child(render_resource_row(
                    ResourceRowOptions {
                        id: id_key.into(),
                        indent_px: 12.0,
                        label: name.into(),
                        suffix: None,
                        subtitle: Some(tr_message(locale, &format!(
                            "PID {} · {} {}",
                            p.pid,
                            p.usage.process_count,
                            t("processes"),
                        ))),
                        leading: None,
                        bold: false,
                        usage: &p.usage,
                        measured: true,
                        show_sparkline: true,
                        trailing: None,
                        tooltip: None,
                        clickable: false,
                    },
                    s,
                ));
            }
        }
        let mut content = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(body.child(alera_section))
            .vertical_scrollbar(&m.scroll);
        if !orphan_sessions.is_empty() {
            let targets: Vec<_> = orphan_sessions
                .iter()
                .map(|session| ResourceSessionTarget {
                    workspace_id: session.workspace_id.clone(),
                    tab_id: session.tab_id.clone(),
                    session_id: session.session_id.clone(),
                    label: agent_of(*session).unwrap_or(&terminal_name).to_owned(),
                })
                .collect();
            let pending = targets
                .iter()
                .any(|target| m.terminating_sessions.contains(&target.session_id));
            let count = targets.len();
            content = content.child(
                div()
                    .flex_shrink_0()
                    .border_t_1()
                    .border_color(rgb(BORDER))
                    .bg(rgb(TOOLBAR))
                    .px(px(12.0))
                    .py(px(6.0))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(format!("{} · {count}", t("Unattributed Terminals"))),
                    )
                    .child(
                        native_components::action_button(
                            "resource-kill-orphans",
                            t("Kill All"),
                            false,
                            true,
                        )
                        .small()
                        .disabled(pending)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.start_resource_session_termination(
                                targets.clone(),
                                true,
                                true,
                                cx,
                            );
                        })),
                    ),
            );
        }
        panel.child(content).into_any_element()
    }
}
