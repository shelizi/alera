//! Ordered fallback list editor rows inside Lead Settings.
use super::super::*;
use alera_core::agent_descriptor::{agent_descriptor, AGENT_DESCRIPTORS};
use alera_core::agent_order::{validate_agent_order, AgentOrderEntry, MAX_AGENT_ORDER_ENTRIES};
use alera_gpui_desktop::management_rooms::AgentModels;
use std::sync::atomic::{AtomicU64, Ordering};

#[path = "rooms_dispatch_order_models.rs"]
mod order_models;

static NEXT_ORDER_ROW_ID: AtomicU64 = AtomicU64::new(1);

pub(super) const INVALID_DISPATCH_ORDER: &str =
    "Duplicate entries or invalid model/effort values cannot be saved.";

pub(super) struct DispatchOrderRow {
    pub id: u64,
    pub agent: String,
    pub model: Entity<QuickOpenInput>,
    pub effort: Entity<QuickOpenInput>,
    excluded_work_types: Entity<QuickOpenInput>,
    pub picking_agent: bool,
    pub models: Option<AgentModels>,
    pub loading_models: bool,
    pub models_failed: bool,
    pub model_menu: bool,
    pub effort_menu: bool,
    pub model_custom: bool,
    pub effort_custom: bool,
    pub model_turn: u64,
}

impl DispatchOrderRow {
    pub(super) fn new(
        entry: AgentOrderEntry,
        model_hint: String,
        effort_hint: String,
        exclusions_hint: String,
        cx: &mut Context<NativeManagementPanel>,
    ) -> Self {
        let model = single_line_input(model_hint, entry.model.as_deref().unwrap_or(""), cx);
        let effort = single_line_input(effort_hint, entry.effort.as_deref().unwrap_or(""), cx);
        let excluded_work_types =
            single_line_input(exclusions_hint, &entry.excluded_work_types.join(", "), cx);
        Self {
            id: NEXT_ORDER_ROW_ID.fetch_add(1, Ordering::Relaxed),
            agent: entry.agent,
            model,
            effort,
            picking_agent: false,
            excluded_work_types,
            models: None,
            loading_models: true,
            models_failed: false,
            model_menu: false,
            effort_menu: false,
            model_custom: false,
            effort_custom: false,
            model_turn: 0,
        }
    }

    pub(super) fn to_entry(&self, cx: &gpui::App) -> AgentOrderEntry {
        let model = trimmed_option(&self.model, cx);
        let effort = trimmed_option(&self.effort, cx);
        AgentOrderEntry {
            agent: self.agent.clone(),
            model,
            effort,
            excluded_work_types: self
                .excluded_work_types
                .read(cx)
                .query()
                .split(',')
                .map(str::trim)
                .filter(|kind| !kind.is_empty())
                .map(str::to_owned)
                .collect(),
        }
    }

    pub(super) fn composing(&self, cx: &gpui::App) -> bool {
        self.model.read(cx).composing()
            || self.effort.read(cx).composing()
            || self.excluded_work_types.read(cx).composing()
    }
}

fn single_line_input(
    hint: String,
    initial: &str,
    cx: &mut Context<NativeManagementPanel>,
) -> Entity<QuickOpenInput> {
    let input = cx.new(|cx| {
        let mut field = QuickOpenInput::automation_input(hint, false, cx);
        if !initial.is_empty() {
            field.set_query(initial, cx);
        }
        field
    });
    cx.observe(&input, |_, _, cx| cx.notify()).detach();
    input
}

fn trimmed_option(input: &Entity<QuickOpenInput>, cx: &gpui::App) -> Option<String> {
    let text = input.read(cx).query().trim();
    (!text.is_empty()).then(|| text.to_owned())
}

pub(super) fn next_default_agent(lead: bool, rows: &[DispatchOrderRow]) -> String {
    AGENT_DESCRIPTORS
        .iter()
        .filter(|d| !lead || can_lead(d.id))
        .find(|descriptor| !rows.iter().any(|row| row.agent == descriptor.id))
        .unwrap_or(&AGENT_DESCRIPTORS[0])
        .id
        .to_owned()
}

pub(super) fn collect_and_validate(
    rows: &[DispatchOrderRow],
    cx: &gpui::App,
) -> Result<Vec<AgentOrderEntry>, &'static str> {
    let entries: Vec<_> = rows.iter().map(|row| row.to_entry(cx)).collect();
    validate_agent_order(&entries).map_err(|_| INVALID_DISPATCH_ORDER)?;
    Ok(entries)
}

pub(super) fn agent_label(id: &str) -> String {
    agent_descriptor(id)
        .map(|descriptor| descriptor.display_name.to_owned())
        .unwrap_or_else(|| id.to_owned())
}

fn can_lead(id: &str) -> bool {
    matches!(
        id,
        "claude" | "codex" | "grok" | "agy" | "vibe" | "devin" | "pi"
    )
}

pub(super) fn render_dispatch_order(
    panel: &NativeManagementPanel,
    rows: &[DispatchOrderRow],
    lead: bool,
    busy: bool,
    cx: &mut Context<NativeManagementPanel>,
) -> gpui::Div {
    let scope = if lead { "lead" } else { "dispatch" };
    let caption = |text: String| div().text_xs().text_color(rgb(MUTED)).child(text);
    let add_enabled = !busy && rows.len() < MAX_AGENT_ORDER_ENTRIES;
    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            div()
                .font_weight(gpui::FontWeight::MEDIUM)
                .child(panel.t(if lead {
                    "Lead Agent Order"
                } else {
                    "Dispatch Order"
                })),
        )
        .child(
            action(
                if lead {
                    "management-lead-order-add"
                } else {
                    "management-dispatch-order-add"
                },
                panel.t("Add Agent"),
                add_enabled,
            )
            .xsmall()
            .on_click(cx.listener(move |panel, _, _, cx| panel.add_dispatch_order_row(lead, cx))),
        );
    let count = rows.len();
    let row_views = rows.iter().enumerate().map(|(index, row)| {
        let pick_id = gpui::SharedString::from(format!("management-{scope}-order-agent-{index}"));
        let up_id = gpui::SharedString::from(format!("management-{scope}-order-up-{index}"));
        let down_id = gpui::SharedString::from(format!("management-{scope}-order-down-{index}"));
        let remove_id =
            gpui::SharedString::from(format!("management-{scope}-order-remove-{index}"));
        let picker = row.picking_agent.then(|| {
            let options = AGENT_DESCRIPTORS
                .iter()
                .filter(|d| !lead || can_lead(d.id))
                .map(|descriptor| {
                    let agent_id = descriptor.id;
                    let id = gpui::SharedString::from(format!(
                        "management-{scope}-order-pick-{index}-{agent_id}"
                    ));
                    action(id, descriptor.display_name.to_owned(), !busy)
                        .xsmall()
                        .selected(row.agent == agent_id)
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            panel.set_dispatch_order_agent(lead, index, agent_id, cx);
                        }))
                });
            div().flex().flex_wrap().gap_1().children(options)
        });
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(format!("{}.", index + 1)),
                    )
                    .child(
                        action(pick_id, agent_label(&row.agent), !busy)
                            .xsmall()
                            .selected(row.picking_agent)
                            .on_click(cx.listener(move |panel, _, _, cx| {
                                panel.toggle_dispatch_order_picker(lead, index, cx);
                            })),
                    )
                    .child(
                        action(up_id, panel.t("Move Up"), !busy && index > 0)
                            .xsmall()
                            .on_click(cx.listener(move |panel, _, _, cx| {
                                panel.move_dispatch_order_row(lead, index, index - 1, cx);
                            })),
                    )
                    .child(
                        action(down_id, panel.t("Move Down"), !busy && index + 1 < count)
                            .xsmall()
                            .on_click(cx.listener(move |panel, _, _, cx| {
                                panel.move_dispatch_order_row(lead, index, index + 1, cx);
                            })),
                    )
                    .child(
                        action(remove_id, panel.t("Remove"), !busy)
                            .xsmall()
                            .on_click(cx.listener(move |panel, _, _, cx| {
                                panel.remove_dispatch_order_row(lead, index, cx);
                            })),
                    ),
            )
            .children(picker)
            .children((!lead).then(|| row.excluded_work_types.clone()))
            .child(order_models::render_dispatch_order_choices(
                panel, row, lead, busy, scope, cx,
            ))
    });
    let empty = rows.is_empty().then(|| {
        caption(panel.t(if lead {
            "Automatic switching is off."
        } else {
            "No dispatch order configured. The lead picks an Agent as before."
        }))
    });
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(header)
        .child(caption(panel.t(
            if lead {"When quota runs out, switch to the next available lead Agent. Leave empty to disable automatic switching."} else {"When no Agent is named, Alera picks the first available Agent in this order, skipping Agents that are not installed, waiting for confirmation, or known to be out of quota. Leave empty to keep the current behavior."},
        )))
        .children(empty)
        .children(row_views)
}

impl NativeManagementPanel {
    fn add_dispatch_order_row(&mut self, lead: bool, cx: &mut Context<Self>) {
        let model_hint = self.t("Model (Optional)");
        let effort_hint = self.t("Effort (Optional)");
        let agent = self
            .rooms
            .lead_form
            .as_ref()
            .and_then(|form| {
                if lead {
                    form.lead_order.as_deref()
                } else {
                    form.dispatch_order.as_deref()
                }
            })
            .map(|rows| next_default_agent(lead, rows));
        let Some(agent) = agent else { return };
        let row = DispatchOrderRow::new(
            AgentOrderEntry {
                agent,
                model: None,
                effort: None,
                excluded_work_types: vec![],
            },
            model_hint,
            effort_hint,
            self.t("Excluded Work Types"),
            cx,
        );
        let (row_id, row_agent) = (row.id, row.agent.clone());
        let added = if let Some(rows) = self.rooms.lead_form.as_mut().and_then(|form| {
            if lead {
                form.lead_order.as_mut()
            } else {
                form.dispatch_order.as_mut()
            }
        }) {
            if rows.len() < MAX_AGENT_ORDER_ENTRIES {
                rows.push(row);
                true
            } else {
                false
            }
        } else {
            false
        };
        if added {
            self.rooms.error = None;
            self.load_dispatch_order_models(lead, row_id, row_agent, cx);
        }
        cx.notify();
    }

    fn move_dispatch_order_row(
        &mut self,
        lead: bool,
        from: usize,
        to: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(rows) = self.rooms.lead_form.as_mut().and_then(|form| {
            if lead {
                form.lead_order.as_mut()
            } else {
                form.dispatch_order.as_mut()
            }
        }) {
            if from < rows.len() && to < rows.len() {
                let item = rows.remove(from);
                rows.insert(to, item);
                self.rooms.error = None;
            }
        }
        cx.notify();
    }

    fn remove_dispatch_order_row(&mut self, lead: bool, index: usize, cx: &mut Context<Self>) {
        if let Some(rows) = self.rooms.lead_form.as_mut().and_then(|form| {
            if lead {
                form.lead_order.as_mut()
            } else {
                form.dispatch_order.as_mut()
            }
        }) {
            if index < rows.len() {
                rows.remove(index);
                self.rooms.error = None;
            }
        }
        cx.notify();
    }

    fn toggle_dispatch_order_picker(&mut self, lead: bool, index: usize, cx: &mut Context<Self>) {
        if let Some(rows) = self.rooms.lead_form.as_mut().and_then(|form| {
            if lead {
                form.lead_order.as_mut()
            } else {
                form.dispatch_order.as_mut()
            }
        }) {
            for (i, row) in rows.iter_mut().enumerate() {
                row.picking_agent = i == index && !row.picking_agent;
            }
        }
        cx.notify();
    }

    fn set_dispatch_order_agent(
        &mut self,
        lead: bool,
        index: usize,
        agent: &str,
        cx: &mut Context<Self>,
    ) {
        let changed = self
            .rooms
            .lead_form
            .as_mut()
            .and_then(|form| {
                if lead {
                    form.lead_order.as_mut()
                } else {
                    form.dispatch_order.as_mut()
                }
            })
            .and_then(|rows| rows.get_mut(index))
            .and_then(|row| {
                if row.agent == agent {
                    return None;
                }
                row.agent = agent.to_owned();
                row.picking_agent = false;
                row.models = None;
                row.models_failed = false;
                row.loading_models = true;
                row.model_menu = false;
                row.effort_menu = false;
                row.model_custom = false;
                row.effort_custom = false;
                Some((row.id, row.agent.clone()))
            });
        if let Some((row_id, row_agent)) = changed {
            self.rooms.error = None;
            self.load_dispatch_order_models(lead, row_id, row_agent, cx);
        }
        cx.notify();
    }

    pub(super) fn load_dispatch_order_models(
        &mut self,
        lead: bool,
        row_id: u64,
        agent: String,
        cx: &mut Context<Self>,
    ) {
        self.load_order_model_choices(lead, row_id, agent, cx);
    }
}
