//! Bounded Agent Context overview in the Native GPUI right sidebar.
//! Host inventory is authoritative. No PTY transcript, tool input, or
//! untrusted status-only sidecar text is parsed inside this UI component.
use super::*;
use crate::native_right_sidebar::RightSidebar;
use alera_gpui_desktop::terminal::AgentContextOverview;
use alera_gpui_desktop::visual_tokens::ACCENT;
use gpui_kit::base::{Scrollbar, ScrollbarMode};

/// Match Classic's BoxConstraints(maxWidth: 480) in logical pixels.
/// GPUI's tooltip adds 12px margins and the positioner reserves 4px.
const AGENT_TOOLTIP_MAX_WIDTH: f32 = 480.0;
const AGENT_TOOLTIP_VIEWPORT_INSET: f32 = 32.0;
const AGENT_TOOLTIP_CHROME: f32 = 18.0;
/// Match Classic's tooltip height limit.
const AGENT_TOOLTIP_MAX_HEIGHT: f32 = 480.0;
/// A tooltip estimated to be taller than this takes the pointer so it can
/// scroll. Shorter ones stay out of the way of the rows below them.
const AGENT_TOOLTIP_SCROLL_FROM: f32 = 200.0;
const AGENT_TOOLTIP_LINE_HEIGHT: f32 = 20.0;

fn agent_tooltip_width(viewport_width: f32) -> f32 {
    (viewport_width - AGENT_TOOLTIP_VIEWPORT_INSET).clamp(1.0, AGENT_TOOLTIP_MAX_WIDTH)
}

/// Half the window always leaves room above or below the pointer.
fn agent_tooltip_height(viewport_height: f32) -> f32 {
    (viewport_height / 2.0 - AGENT_TOOLTIP_VIEWPORT_INSET)
        .clamp(AGENT_TOOLTIP_LINE_HEIGHT, AGENT_TOOLTIP_MAX_HEIGHT)
}

/// Estimated without a window: Latin text is about half as wide as CJK text.
fn agent_tooltip_scrolls(text: &str) -> bool {
    let columns = ((AGENT_TOOLTIP_MAX_WIDTH - AGENT_TOOLTIP_CHROME) / 7.0) as usize;
    let lines: usize = text
        .lines()
        .map(|line| {
            let width: usize = line.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum();
            width.div_ceil(columns).max(1)
        })
        .sum();
    lines as f32 * AGENT_TOOLTIP_LINE_HEIGHT > AGENT_TOOLTIP_SCROLL_FROM
}

/// Attaches the Agent tooltip. A long one is capped, lets the pointer move
/// into it and scrolls with the wheel.
pub(super) fn with_agent_tooltip<E: StatefulInteractiveElement>(element: E, text: String) -> E {
    if agent_tooltip_scrolls(&text) {
        element.hoverable_tooltip(move |window, cx| {
            build_scrolling_agent_tooltip(text.clone(), window, cx)
        })
    } else {
        element.tooltip(move |window, cx| build_agent_tooltip(text.clone(), window, cx))
    }
}

fn build_scrolling_agent_tooltip(
    text: String,
    window: &mut Window,
    cx: &mut App,
) -> gpui::AnyView {
    let viewport = window.viewport_size();
    let width = agent_tooltip_width(f32::from(viewport.width));
    let content_width = (width - AGENT_TOOLTIP_CHROME).max(1.0);
    let height = agent_tooltip_height(f32::from(viewport.height));
    // One per tooltip, so another message never starts where this one was left.
    let scroll = gpui::ScrollHandle::new();
    gpui_kit::component::tooltip::Tooltip::element(move |_, _| {
        div()
            .relative()
            .flex()
            .flex_col()
            // A definite width: with only a maximum, the hoverable popup
            // shrinks this scroll area to one character.
            .w(px(content_width))
            .flex_shrink_0()
            // The wheel must not also scroll what is behind the tooltip.
            .occlude()
            .child(
                div()
                    .id("agent-tooltip-scroll")
                    .track_scroll(&scroll)
                    .min_w_0()
                    .min_h_0()
                    .max_h(px(height))
                    .overflow_y_scroll()
                    .pr(Scrollbar::width())
                    .whitespace_normal()
                    .child(text.clone()),
            )
            // Drawn only while the text is taller than the area above.
            .child(
                div().absolute().inset_0().child(
                    Scrollbar::vertical(&scroll)
                        .mode(ScrollbarMode::Always)
                        .viewport_from_layout(),
                ),
            )
    })
    .max_w(px(width))
    .whitespace_normal()
    .build(window, cx)
}

/// A shared, wrapped tooltip for the Agent sidebar and every Agent Tab.
/// Constrain the popup and its text independently: a long unbroken title
/// or report must not force the popup to its intrinsic unwrapped width.
pub(super) fn build_agent_tooltip(
    text: String,
    window: &mut Window,
    cx: &mut App,
) -> gpui::AnyView {
    let width = agent_tooltip_width(f32::from(window.viewport_size().width));
    let content_width = (width - AGENT_TOOLTIP_CHROME).max(1.0);
    gpui_kit::component::tooltip::Tooltip::element(move |_, _| {
        div()
            .min_w_0()
            .max_w(px(content_width))
            .whitespace_normal()
            .child(text.clone())
    })
    .max_w(px(width))
    .whitespace_normal()
    .build(window, cx)
}

/// Bounded display projection shared by sidebar Session rows and Tab chips.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct AgentTaskPresentation {
    pub(super) goal: String,
    pub(super) progress: String,
    pub(super) overall: String,
    pub(super) is_summary: bool,
}

impl AgentTaskPresentation {
    pub(super) fn from_context(context: Option<&AgentContextOverview>) -> Self {
        context.map(|value| Self {
            goal: value.goal.trim().to_owned(),
            progress: value.progress.trim().to_owned(),
            overall: value.overall_summary.trim().to_owned(),
            is_summary: value.is_summary,
        }).unwrap_or_default()
    }

    pub(super) fn title(&self, show: bool, fallback: &str) -> String {
        if show && !self.goal.is_empty() { self.goal.clone() } else { fallback.to_owned() }
    }

    pub(super) fn has_inline_progress(&self, show: bool) -> bool {
        show && !self.progress.is_empty()
    }

    pub(super) fn inline_progress(&self, show: bool) -> Option<String> {
        self.has_inline_progress(show).then(|| self.progress.clone())
    }

    pub(super) fn tooltip(&self, status: &str, locale: UiLocale) -> String {
        let mut text = status.to_owned();
        if !self.goal.is_empty() {
            text.push_str(&format!("\n\n{}: {}", tr(locale, "Overall Objective"), self.goal));
        }
        if !self.overall.is_empty() {
            text.push_str(&format!("\n\n{}: {}", tr(locale, "Overall Progress Summary"), self.overall));
        }
        if !self.progress.is_empty() {
            let label = if self.is_summary { "Latest Report · AI Summary" } else { "Latest Report · Original Reply" };
            text.push_str(&format!("\n\n{}: {}", tr(locale, label), self.progress));
        }
        text
    }
}

/// Host handle, workspace, tab and conversation of an Agent.
pub(super) type ContextIdentity = (String, String, String, String);

/// The task context of the Agent tab in the focused pane.
#[derive(Clone, PartialEq)]
pub(super) struct SelectedContext {
    pub(super) identity: ContextIdentity,
    overview: AgentContextOverview,
}

/// What the panel remembers for as long as it shows the same conversation.
#[derive(Default)]
pub(super) struct PanelState {
    expanded: HashSet<String>,
    pending: HashSet<String>,
    feedback: Option<String>,
}

impl Workbench {
    /// Full identity checks prevent one pane or recycled Host handle from
    /// showing another Agent's private task context.
    pub(super) fn selected_agent_context(&self) -> Option<SelectedContext> {
        let WorkbenchTabIdentity::Host(target) =
            self.mixed_panes.active_in(self.mixed_panes.focused_pane())?
        else {
            return None;
        };
        let session = self.terminals.sessions.iter().find(|session| {
            session.running
                && session.agent_type.is_some()
                && session.handle == target.handle
                && session.workspace_id == target.workspace_id()
                && session.tab_id == target.tab_id()
        })?;
        let overview = session.agent_context.clone()?;
        Some(SelectedContext {
            identity: (
                session.handle.clone(),
                session.workspace_id.clone(),
                session.tab_id.clone(),
                overview.conversation_id.clone(),
            ),
            overview,
        })
    }
}

pub(super) fn panel(
    selected: Option<&SelectedContext>,
    state: &PanelState,
    cx: &mut Context<RightSidebar>,
) -> gpui::AnyElement {
    let context = selected.map(|selected| &selected.overview);
    let selection = selected.map(|selected| &selected.identity);
    let PanelState { expanded, pending, feedback } = state;
    let feedback = feedback.as_deref();
    let locale = crate::native_ui_language::ui_locale(cx);
    // Feedback belongs to the panel rather than a scrolled-away report card.
    let panel = div()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .px_3()
                .pt_3()
                .pb_2()
                .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(tr(locale, "Agent Context")))
                .when_some(feedback.filter(|_| context.is_some()).map(str::to_owned), |header, message| {
                    header.child(
                        div().id("agent-context-feedback")
                            .min_w_0().max_h(px(72.)).overflow_y_scroll()
                            .rounded_sm().bg(rgb(ELEVATED)).px_2().py_1()
                            .text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &message)),
                    )
                }),
        );
    let body = div()
        .id("agent-context-overview-scroll")
        .flex_1()
        .min_h_0()
        .min_w_0()
        .overflow_y_scroll()
        .px_3()
        .pb_3()
        .flex()
        .flex_col()
        .gap_2()
        .child(div().text_xs().text_color(rgb(MUTED)).child(
            tr(locale, "AI summaries are preferred when available. Reports are not independently verified."),
        ));

    let Some(context) = context else {
        return panel.child(body.child(
            div().text_sm().text_color(rgb(MUTED))
                .child(tr(locale, "Select a running Agent tab to see its overall task and timeline.")),
        )).into_any_element();
    };

    let goal = if context.goal.is_empty() {
        tr(locale, "No overall task goal received yet")
    } else {
        context.goal.clone()
    };
    let progress = if context.progress.is_empty() {
        tr(locale, "Waiting for an Agent work report")
    } else {
        context.progress.clone()
    };
    let latest = context.timeline.iter().find(|event| event.kind == "report");
    let overall = if context.overall_summary.is_empty() {
        div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Generate a cumulative summary from retained reports.")).into_any_element()
    } else {
        summary_text("overall".to_owned(), context.overall_summary.clone(), "summary", expanded, cx)
    };
    let overall_action = latest.and_then(|_| summary_action(
        "overall", selection, None, !context.overall_summary.is_empty(), pending, cx,
    ));
    let latest_body = if context.progress.is_empty() {
        div().text_sm().child(progress).into_any_element()
    } else {
        summary_text("latest".to_owned(), progress, if context.is_summary { "summary" } else { "reply" }, expanded, cx)
    };
    let latest_action = latest.and_then(|event| summary_action(
        "latest", selection, Some(&event.at), context.is_summary, pending, cx,
    ));
    let mut body = body
        .child(section(&tr(locale, "Overall objective"), summary_text("goal".to_owned(), goal, "objective", expanded, cx), None))
        .when(latest.is_some() || !context.overall_summary.is_empty(), |body| body.child(
            section(&tr(locale, "Cumulative progress summary"), overall, overall_action),
        ))
        .child(section(
            &if context.is_summary { tr(locale, "Latest report · AI summary") } else if context.has_report { tr(locale, "Latest report · Original reply") } else { tr(locale, "Latest report") },
            latest_body, latest_action,
        ))
        .when(!context.is_summary || context.timeline.iter().any(|event| event.kind == "report" && !event.is_summary), |body| body.child(
            div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Auto-summarize: Settings → AI Assist → Agent Work Report.")),
        ))
        .child(div().pt_1().text_xs().font_weight(gpui::FontWeight::SEMIBOLD).child(tr(locale, "Timeline · Newest first")));
    if context.timeline.is_empty() {
        body = body.child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "No meaningful updates yet.")));
    } else {
        for (index, event) in context.timeline.iter().enumerate() {
            let label = match event.kind.as_str() {
                "goal" => "Goal",
                "instruction" => "Follow-up instruction",
                "report" if event.is_summary => "Agent report · AI summary",
                "report" => "Agent report · Original reply",
                _ => "Update",
            };
            let action = if event.kind == "report" {
                summary_action(&format!("event-{index}"), selection, Some(&event.at), event.is_summary, pending, cx)
            } else {
                None
            };
            body = body.child(
                div()
                    .id(("agent-context-event", index))
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .rounded_md()
                    .bg(rgb(ELEVATED))
                    .px_2()
                    .py_2()
                    .child(summary_header(&tr(locale, label), Some(event.at.clone()), action))
                    .child(if event.kind == "report" {
                        if event.text.is_empty() {
                            div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Report received · no summary")).into_any_element()
                        } else {
                            summary_text(format!("event-{index}-{}", event.at), event.text.clone(), if event.is_summary { "summary" } else { "reply" }, expanded, cx)
                        }
                    } else {
                        div().min_w_0().text_sm().child(event.text.clone()).into_any_element()
                    }),
            );
        }
    }
    panel.child(body).into_any_element()
}

fn summary_action(
    id: &str,
    selection: Option<&ContextIdentity>,
    report_at: Option<&str>,
    exists: bool,
    pending: &HashSet<String>,
    cx: &mut Context<RightSidebar>,
) -> Option<gpui::AnyElement> {
    let selection = selection.filter(|identity| !identity.3.is_empty()).cloned()?;
    let report_at = report_at.map(str::to_owned);
    let key = report_at.clone().unwrap_or_else(|| "overall".into());
    let busy = pending.contains(&key);
    let locale = crate::native_ui_language::ui_locale(cx);
    let label = if busy { "Submitting summary request…" } else if exists { "Regenerate summary" } else { "Generate summary" };
    let action_icon = if exists { UiIcon::Refresh } else { UiIcon::Sparkles };
    let label = tr(locale, label);
    Some(Button::new(format!("agent-context-generate-{id}"))
        .ghost().compact()
        .w(px(28.)).h(px(28.)).p_0().flex_shrink_0()
        .accessibility_label(label.clone()).tooltip(label)
        .disabled(busy).loading(busy)
        .child(icon(action_icon, 15., if busy || exists { MUTED } else { ACCENT }))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.generate_context_summary(selection.clone(), report_at.clone(), cx);
        }))
        .into_any_element())
}

impl RightSidebar {
    fn generate_context_summary(&mut self, identity: ContextIdentity, report_at: Option<String>, cx: &mut Context<Self>) {
        let Some(workbench) = self.workbench.upgrade() else { return };
        let workbench = workbench.read(cx);
        let stale = workbench.terminals.session_list_is_stale();
        let bridge = workbench.runtime_bridge.clone();
        if self.agent_context_identity() != Some(&identity) || stale {
            self.agent_context.feedback = Some("Agent identity changed; refresh the Host inventory".into());
            cx.notify();
            return;
        }
        let Some(bridge) = bridge else {
            self.agent_context.feedback = Some("Connect the existing Runtime Host to generate a summary".into());
            cx.notify();
            return;
        };
        let key = report_at.clone().unwrap_or_else(|| "overall".into());
        if !self.agent_context.pending.insert(key.clone()) { return; }
        self.agent_context.feedback = Some("Submitting summary request…".into());
        cx.notify();
        let request_identity = identity.clone();
        cx.spawn(async move |view, cx| {
            let result = cx.background_spawn(async move {
                bridge.summarize_agent_context(&request_identity.1, &request_identity.2,
                    &request_identity.0, &request_identity.3, report_at.as_deref())
            }).await;
            view.update(cx, |view, cx| {
                if view.agent_context_identity() != Some(&identity) { return; }
                view.agent_context.pending.remove(&key);
                view.agent_context.feedback = Some(match result {
                    Ok(()) => "Summary queued; the report updates when generation completes".into(),
                    Err(error) => format!("Could not queue summary: {error}"),
                });
                cx.notify();
                // The Workbench may tell this view something while it changes.
                let workbench = view.workbench.clone();
                cx.defer(move |cx| {
                    let _ = workbench.update(cx, |view, cx| view.refresh_terminals(cx));
                });
            }).ok();
        }).detach();
    }
}

/// A compact header gives text the remaining width and reserves a fixed
/// action target. The timestamp wraps independently of the report title.
fn summary_header(
    title: &str,
    detail: Option<String>,
    action: Option<gpui::AnyElement>,
) -> gpui::AnyElement {
    div().min_w_0().w_full().flex().items_center().gap_1()
        .child(div().flex_1().min_w_0().flex().flex_col().gap_1()
            .child(div().min_w_0().text_xs().font_weight(gpui::FontWeight::SEMIBOLD).child(title.to_owned()))
            .when_some(detail, |heading, value| heading.child(
                div().min_w_0().text_xs().text_color(rgb(MUTED)).child(value),
            )))
        .when_some(action, |row, action| row.child(action))
        .into_any_element()
}

fn section(title: &str, value: gpui::AnyElement, action: Option<gpui::AnyElement>) -> gpui::AnyElement {
    div()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_1()
        .rounded_md()
        .bg(rgb(ELEVATED))
        .px_2()
        .py_2()
        .child(summary_header(title, None, action))
        .child(value)
        .into_any_element()
}

/// Collapse long generated summaries and original report excerpts; never label raw text as a summary.
fn summary_text(
    id: String,
    value: String,
    label: &'static str,
    expanded: &HashSet<String>,
    cx: &mut Context<RightSidebar>,
) -> gpui::AnyElement {
    let locale = crate::native_ui_language::ui_locale(cx);
    let long = value.chars().count() > 120;
    let key = format!("{id}:{label}:{value}");
    let open = expanded.contains(&key);
    let text = if long && !open {
        format!("{}…", value.chars().take(117).collect::<String>())
    } else {
        value
    };
    // Match Classic: the preview or expanded text comes before its control.
    let mut body = div().min_w_0().flex().flex_col().gap_1()
        .child(div().min_w_0().text_sm().child(text));
    if long {
        body = body.child(
            div().flex().items_center().child(native_components::compact_action(
                format!("agent-context-toggle-{id}"),
                format!("{} {label}", if open { tr(locale, "Collapse") } else { tr(locale, "Expand") }),
                true,
            )
                .child(icon(if open { UiIcon::ChevronUp } else { UiIcon::ChevronDown }, 12.0, ACCENT))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let expanded = &mut this.agent_context.expanded;
                    if !expanded.remove(&key) {
                        if expanded.len() >= 32 {
                            expanded.clear();
                        }
                        expanded.insert(key.clone());
                    }
                    cx.notify();
                }))),
        );
    }
    body.into_any_element()
}

/// Sidebar summaries are opt-in. Missing, stale, or non-boolean Host values
/// must not display task text in the left project/session list.
pub(super) fn task_summary_sidebar_enabled(
    host_settings_ready: bool,
    value: Option<&serde_json::Value>,
) -> bool {
    host_settings_ready && value.and_then(serde_json::Value::as_bool) == Some(true)
}

#[cfg(test)]
mod task_summary_toggle_tests {
    use super::*;

    #[test]
    fn agent_tooltip_matches_classic_width_and_fits_narrow_windows() {
        assert_eq!(agent_tooltip_width(1920.0), 480.0);
        assert_eq!(agent_tooltip_width(800.0), 480.0);
        assert_eq!(agent_tooltip_width(512.0), 480.0);
        assert_eq!(agent_tooltip_width(400.0), 368.0);
        assert_eq!(agent_tooltip_width(240.0), 208.0);
        assert_eq!(agent_tooltip_width(0.0), 1.0);
    }

    #[test]
    fn only_a_long_agent_tooltip_scrolls_and_fits_short_windows() {
        assert!(!agent_tooltip_scrolls("Codex · Working\n\nFix login"));
        assert!(agent_tooltip_scrolls(&"line\n".repeat(11)));
        assert!(agent_tooltip_scrolls(&"字".repeat(400)));
        assert_eq!(agent_tooltip_height(1440.0), 480.0);
        assert_eq!(agent_tooltip_height(600.0), 268.0);
        assert_eq!(agent_tooltip_height(0.0), 20.0);
    }

    #[test]
    fn agent_sidebar_and_tab_title_and_icon_share_wrapped_tooltip() {
        let source = crate::workbench_sources::WORKBENCH_SOURCE;
        let tab = source.split_once("fn render_mixed_tab_chip(").expect("tab renderer").1
            .split_once("fn sync_mixed_tabs(").expect("next tab function").0;
        let tab = tab
            .split_whitespace()
            .collect::<String>()
            .replace(",)", ")");
        assert!(tab.contains("native_agent_context_ui::with_agent_tooltip(chip,text)"));
        assert!(tab.contains("native_agent_context_ui::with_agent_tooltip(label,tab_tooltip_title)"));
        let sidebar_source = include_str!("native_projects_sidebar_render.rs");
        let sidebar = sidebar_source.split_once("SidebarVirtualKind::Agent { group: group_pos, workspace, agent } => {")
            .expect("virtual Agent renderer").1
            .split_once("SidebarVirtualKind::Error { group } => {").expect("next virtual row").0;
        assert!(sidebar.contains("native_agent_context_ui::with_agent_tooltip(row, agent_tooltip)"));
        // Other rows may reuse the width-bounded tooltip (e.g. Git errors).
        // Do not reject those legitimate callers by counting the entire file.
        let builder = include_str!("native_agent_context_ui.rs");
        let scrolling = builder
            .split_once("fn build_scrolling_agent_tooltip(")
            .expect("scrolling builder")
            .1
            .split_once("pub(super) fn build_agent_tooltip(")
            .expect("short builder")
            .0;
        assert!(scrolling.contains(".w(px(content_width))"));
        assert!(builder.contains(".max_w(px(content_width))"));
        assert!(builder.contains(".max_w(px(width))"));
        assert!(builder.contains(".whitespace_normal()"));
        assert!(builder.contains("Scrollbar::vertical(&scroll)"));
    }

    #[test]
    fn default_off_and_only_explicit_host_true_enables_summary() {
        assert!(!task_summary_sidebar_enabled(true, None));
        assert!(!task_summary_sidebar_enabled(
            true,
            Some(&serde_json::json!(false))
        ));
        assert!(!task_summary_sidebar_enabled(
            true,
            Some(&serde_json::json!("true"))
        ));
        assert!(!task_summary_sidebar_enabled(
            false,
            Some(&serde_json::json!(true))
        ));
        assert!(task_summary_sidebar_enabled(
            true,
            Some(&serde_json::json!(true))
        ));
    }
}
