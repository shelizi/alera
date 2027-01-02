//! The one lead of the group chat: it exists by default, and its settings are
//! its instructions. The Agent and the model are chosen below the chat.
use super::{rooms_lead_model::NOT_CHANGED, *};
#[path = "rooms_dispatch_order.rs"]
mod dispatch_order;
use alera_core::agent_order::AgentOrderEntry;
use alera_gpui_desktop::management_rooms::RoomLead;
use gpui_kit::component::switch::Switch;

pub(super) const DEFAULT_INSTRUCTIONS: &str = "Answer short questions yourself. Do only quick work yourself and give long work, including tests, to an Agent. For a project, plan briefly, hand each part to a suitable Agent and check the result. Use an open Agent when it fits, otherwise start one, Claude if none is named. Check alera.list_agent_quotas before large tasks: skip Agents nearly out and use up weekly quotas before they reset.";
/// Tried from beginning to end with the group chat.
pub(super) const RECOMMENDED: [&str; 2] = ["claude", "codex"];
const MAX_INSTRUCTIONS: usize = 500;
/// What the Host accepts. 0 is no limit.
const WORKER_LIMITS: [u64; 5] = [2, 4, 6, 8, 0];
const QUOTA_HANDOVER_THRESHOLDS: [u64; 5] = [15, 30, 60, 120, 240];

fn quota_handover_threshold_options(current: u64) -> Vec<u64> {
    let mut options = QUOTA_HANDOVER_THRESHOLDS.to_vec();
    if !options.contains(&current) {
        options.push(current);
        options.sort_unstable();
    }
    options
}

pub(super) struct DiskThresholdRow {
    pub drive: Entity<QuickOpenInput>,
    pub limit_gb: Entity<QuickOpenInput>,
}

fn parse_disk_threshold_entries(
    rows: &[(String, String)],
) -> Result<std::collections::BTreeMap<String, u32>, &'static str> {
    const ERR: &str = "Enter a drive letter (like C:) and a non-negative GB limit.";
    let mut normalized = std::collections::BTreeMap::new();
    for (drive, limit) in rows {
        let d = drive.trim();
        let l = limit.trim();
        if d.is_empty() && l.is_empty() {
            continue;
        }
        let letter = match d.as_bytes() {
            [letter] if letter.is_ascii_alphabetic() => *letter,
            [letter, b':'] if letter.is_ascii_alphabetic() => *letter,
            [letter, b':', b'\\' | b'/'] if letter.is_ascii_alphabetic() => *letter,
            _ => return Err(ERR),
        };
        let parsed = l.parse::<u32>().map_err(|_| ERR)?;
        if parsed > 100_000 {
            return Err(ERR);
        }
        let key = format!("{}:", char::from(letter.to_ascii_uppercase()));
        if parsed == 0 {
            continue;
        }
        if normalized.insert(key, parsed).is_some() {
            return Err(ERR);
        }
    }
    Ok(normalized)
}

pub(super) struct LeadForm {
    pub instructions: Entity<QuickOpenInput>,
    pub asks_first: bool,
    /// None from an older Host, and 0 for no limit.
    pub worker_limit: Option<u64>,
    /// None from an older Host.
    pub report_format: Option<String>,
    /// None from an older Host.
    pub quota_auto_resume: Option<bool>,
    /// None from an older Host.
    pub quota_pacing: Option<bool>,
    /// None from an older Host.
    pub quota_handover: Option<String>,
    /// None from an older Host.
    pub quota_handover_after_minutes: Option<u64>,
    /// None from an older Host.
    pub disk_thresholds: Option<Vec<DiskThresholdRow>>,
    /// None from an older Host.
    pub lead_order: Option<Vec<dispatch_order::DispatchOrderRow>>,
    pub dispatch_order: Option<Vec<dispatch_order::DispatchOrderRow>>,
    pub restrict_dispatch: Option<bool>,
}

/// The Agent of a lead that has none yet.
fn first_choice(agents: &[String]) -> Option<String> {
    let recommended = RECOMMENDED
        .into_iter()
        .find(|id| agents.iter().any(|agent| agent == id));
    recommended
        .map(str::to_owned)
        .or_else(|| agents.first().cloned())
}

fn lead_wait(looks: u32) -> Duration {
    Duration::from_secs(if looks < 4 { 15 } else { 60 })
}

/// The Host counts the same way.
fn fits(instructions: &str) -> bool {
    instructions.trim().encode_utf16().count() <= MAX_INSTRUCTIONS
}

fn save_request(lead: &RoomLead, provider: &str) -> Value {
    json!({"name":lead.name,"instructions":lead.instructions,
        "provider":provider,"asksFirst":lead.asks_first})
}

impl NativeManagementPanel {
    pub(super) fn lead_button(
        &self,
        cx: &mut Context<Self>,
    ) -> gpui_kit::component::button::Button {
        let nobody = self.t("Nobody");
        let name = self.room_lead().unwrap_or(&nobody);
        let label = self.tf("Lead: {name}", &[("name", name)]);
        let enabled = self.can_set_lead() && self.known_lead().is_some() && !self.rooms.busy;
        action("management-room-lead", label, enabled)
            .xsmall()
            .selected(self.rooms.lead_form.is_some())
            .tooltip(self.t("Gets messages that name nobody"))
            .on_click(cx.listener(|panel, _, _, cx| panel.toggle_lead_form(cx)))
    }

    /// What the lead is saved as with this Agent. A new one gets the defaults.
    pub(super) fn lead_with(&self, provider: &str) -> Value {
        match self.known_lead() {
            Some(lead) => save_request(lead, provider),
            None => {
                let lead = RoomLead {
                    name: self.t("Lead"),
                    instructions: self.t(DEFAULT_INSTRUCTIONS),
                    ..Default::default()
                };
                save_request(&lead, provider)
            }
        }
    }

    /// The group chat always has a lead, unless the user archived it.
    pub(super) fn ensure_lead(&mut self, cx: &mut Context<Self>) {
        if self.rooms.lead_ensured
            || self.room_can("ensureLead")
            || !self.in_room()
            || !self.can_set_lead()
            || self.known_lead().is_some()
        {
            return;
        }
        self.rooms.lead_ensured = true;
        self.rooms.lead_missing = true;
        self.load_lead_agents(cx);
    }

    /// The Host chooses the Agent and makes only one lead, even when two apps
    /// ask at once. Nobody has to open the chat for it.
    pub(super) fn ask_for_lead(&mut self, cx: &mut Context<Self>) {
        let (again, looks) = self.rooms.lead_asked;
        if !self.room_can("ensureLead")
            || self.known_lead().is_some()
            || again.is_some_and(|again| Instant::now() < again)
            || self.checks_lead()
        {
            return;
        }
        // No Agent may be installed yet, which is no error.
        self.rooms.lead_asked = (Some(Instant::now() + lead_wait(looks)), looks + 1);
        let payload = json!({"name":self.t("Lead"),"instructions":self.t(DEFAULT_INSTRUCTIONS)});
        let relay = self.relay.clone();
        cx.spawn(async move |owner, cx| {
            let answer = cx
                .background_spawn(async move { relay.request("ensureRoomLead", payload) })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                if let Some(answer) = answer.ok().filter(|answer| answer["lead"].is_object()) {
                    panel.take_lead(&answer["lead"]);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn take_lead_agents(&mut self, agents: Vec<String>, cx: &mut Context<Self>) {
        let first = first_choice(&agents);
        self.rooms.lead_agents = Some(agents);
        if !std::mem::take(&mut self.rooms.lead_missing) || self.known_lead().is_some() {
            return;
        }
        match first {
            // Tried again with the next look.
            _ if self.rooms.busy => self.rooms.lead_ensured = false,
            Some(agent) => self.switch_lead_agent(agent, cx),
            None => {}
        }
    }

    pub(super) fn toggle_lead_form(&mut self, cx: &mut Context<Self>) {
        if self.rooms.busy {
            return;
        }
        self.rooms.error = None;
        self.rooms.lead_menu = false;
        self.rooms.standing_rules = None;
        self.rooms.order_page = None;
        cx.notify();
        if self.rooms.lead_form.take().is_some() || !self.can_set_lead() {
            return;
        }
        let Some(lead) = self.known_lead() else {
            return;
        };
        let (instructions, asks_first) = (lead.instructions.clone(), lead.asks_first);
        let hint = self.t("Instructions");
        let input = cx.new(|cx| {
            let mut field = QuickOpenInput::automation_input(hint, true, cx);
            field.set_query(&instructions, cx);
            field
        });
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        let model_hint = self.t("Model (Optional)");
        let effort_hint = self.t("Effort (Optional)");
        let exclusions_hint = self.t("Excluded Work Types");
        let mut drafts = |entries: Vec<AgentOrderEntry>| {
            entries
                .into_iter()
                .map(|entry| {
                    dispatch_order::DispatchOrderRow::new(
                        entry,
                        model_hint.clone(),
                        effort_hint.clone(),
                        exclusions_hint.clone(),
                        cx,
                    )
                })
                .collect()
        };
        let dispatch_order = self.dispatch_order().map(&mut drafts);
        let lead_order = self.lead_order().map(drafts);
        let drive_hint = self.t("Drive");
        let gb_hint = self.t("GB");
        let disk_thresholds = self.disk_space_thresholds().map(|map| {
            map.into_iter()
                .map(|(drive, gb)| {
                    let drive_input = cx.new(|cx| {
                        let mut field =
                            QuickOpenInput::automation_input(drive_hint.clone(), false, cx);
                        field.set_query(&drive, cx);
                        field
                    });
                    let limit_input = cx.new(|cx| {
                        let mut field =
                            QuickOpenInput::automation_input(gb_hint.clone(), false, cx);
                        field.set_query(&gb.to_string(), cx);
                        field
                    });
                    DiskThresholdRow {
                        drive: drive_input,
                        limit_gb: limit_input,
                    }
                })
                .collect()
        });
        self.rooms.lead_form = Some(LeadForm {
            restrict_dispatch: self
                .rooms
                .state
                .as_ref()
                .and_then(|state| state.restrict_dispatch),
            lead_order,
            instructions: input,
            asks_first,
            worker_limit: self.worker_limit(),
            report_format: self.report_format(),
            quota_auto_resume: self.quota_auto_resume(),
            quota_pacing: self.quota_pacing(),
            quota_handover: self.quota_handover(),
            quota_handover_after_minutes: self.quota_handover_after_minutes(),
            disk_thresholds,
            dispatch_order,
        });
        let model_rows: Vec<_> = self
            .rooms
            .lead_form
            .as_ref()
            .into_iter()
            .flat_map(|form| {
                form.lead_order
                    .iter()
                    .flatten()
                    .map(|row| (true, row.id, row.agent.clone()))
                    .chain(
                        form.dispatch_order
                            .iter()
                            .flatten()
                            .map(|row| (false, row.id, row.agent.clone())),
                    )
            })
            .collect();
        for (lead, row_id, agent) in model_rows {
            self.load_dispatch_order_models(lead, row_id, agent, cx);
        }
    }

    fn worker_limit(&self) -> Option<u64> {
        let state = self.rooms.state.as_ref()?;
        state.worker_limit.filter(|_| state.can("workerLimit"))
    }

    fn report_format(&self) -> Option<String> {
        let state = self.rooms.state.as_ref()?;
        state
            .report_format
            .clone()
            .filter(|_| state.can("reportFormat"))
    }

    fn report_format_request(&self) -> Option<Value> {
        let chosen = self.rooms.lead_form.as_ref()?.report_format.as_deref()?;
        (self.report_format().as_deref() != Some(chosen)).then(|| json!({"format": chosen}))
    }

    fn quota_auto_resume(&self) -> Option<bool> {
        let state = self.rooms.state.as_ref()?;
        state
            .quota_auto_resume
            .filter(|_| state.can("quotaAutoResume"))
    }

    fn quota_auto_resume_request(&self) -> Option<Value> {
        let chosen = self.rooms.lead_form.as_ref()?.quota_auto_resume?;
        (self.quota_auto_resume() != Some(chosen)).then(|| json!({"enabled": chosen}))
    }

    fn quota_pacing(&self) -> Option<bool> {
        let state = self.rooms.state.as_ref()?;
        state.quota_pacing.filter(|_| state.can("quotaPacing"))
    }

    fn quota_pacing_request(&self) -> Option<Value> {
        let chosen = self.rooms.lead_form.as_ref()?.quota_pacing?;
        (self.quota_pacing() != Some(chosen)).then(|| json!({"enabled": chosen}))
    }

    fn quota_handover(&self) -> Option<String> {
        let state = self.rooms.state.as_ref()?;
        state
            .quota_handover
            .clone()
            .filter(|_| state.can("quotaHandover"))
    }

    fn quota_handover_after_minutes(&self) -> Option<u64> {
        let state = self.rooms.state.as_ref()?;
        state
            .quota_handover_after_minutes
            .filter(|_| state.can("quotaHandover"))
    }

    fn quota_handover_request(&self) -> Option<Value> {
        let form = self.rooms.lead_form.as_ref()?;
        let mut request = json!({});
        if let Some(mode) = form.quota_handover.as_deref() {
            if self.quota_handover().as_deref() != Some(mode) {
                request["mode"] = json!(mode);
            }
        }
        if let Some(minutes) = form.quota_handover_after_minutes {
            if self.quota_handover_after_minutes() != Some(minutes) {
                request["afterMinutes"] = json!(minutes);
            }
        }
        (request != json!({})).then_some(request)
    }

    fn disk_space_thresholds(&self) -> Option<std::collections::BTreeMap<String, u32>> {
        let state = self.rooms.state.as_ref()?;
        state
            .disk_space_thresholds
            .clone()
            .filter(|_| state.can("diskSpaceThresholds"))
    }

    fn disk_thresholds_request(&self, cx: &gpui::App) -> Result<Option<Value>, &'static str> {
        let Some(rows) = self
            .rooms
            .lead_form
            .as_ref()
            .and_then(|form| form.disk_thresholds.as_deref())
        else {
            return Ok(None);
        };
        let pairs: Vec<(String, String)> = rows
            .iter()
            .map(|row| {
                (
                    row.drive.read(cx).query().to_owned(),
                    row.limit_gb.read(cx).query().to_owned(),
                )
            })
            .collect();
        let next = parse_disk_threshold_entries(&pairs)?;
        Ok((self.disk_space_thresholds().as_ref() != Some(&next))
            .then(|| json!({"thresholds": next})))
    }

    fn lead_order(&self) -> Option<Vec<AgentOrderEntry>> {
        let state = self.rooms.state.as_ref()?;
        state.lead_order.clone().filter(|_| state.can("leadOrder"))
    }

    fn dispatch_order(&self) -> Option<Vec<AgentOrderEntry>> {
        let state = self.rooms.state.as_ref()?;
        state
            .dispatch_order
            .clone()
            .filter(|_| state.can("dispatchOrder"))
    }

    fn dispatch_order_request(&self, cx: &gpui::App) -> Result<Option<Value>, &'static str> {
        let Some(form) = &self.rooms.lead_form else {
            return Ok(None);
        };
        let mut request = json!({});
        if form.restrict_dispatch
            != self
                .rooms
                .state
                .as_ref()
                .and_then(|state| state.restrict_dispatch)
        {
            request["restrictDispatch"] = json!(form.restrict_dispatch);
        }
        for (key, rows, original) in [
            ("order", &form.dispatch_order, self.dispatch_order()),
            ("leadOrder", &form.lead_order, self.lead_order()),
        ] {
            if let Some(rows) = rows {
                let next = dispatch_order::collect_and_validate(rows, cx)?;
                if original.as_deref() != Some(next.as_slice()) {
                    request[key] = json!(next);
                }
            }
        }
        Ok((request != json!({})).then_some(request))
    }

    /// One line for one of the orders. What needs attention shows here while
    /// its page is closed.
    fn order_summary(
        &self,
        rows: &[dispatch_order::DispatchOrderRow],
        lead: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let entries: Vec<_> = rows.iter().map(|row| row.to_entry(cx)).collect();
        let saved = if lead {
            self.lead_order()
        } else {
            self.dispatch_order()
        };
        let title = self.t(if lead {
            "Lead Agent Order"
        } else {
            "Dispatch Order"
        });
        let names = if entries.is_empty() {
            self.t("Not Set")
        } else {
            let names = entries
                .iter()
                .map(|entry| dispatch_order::agent_label(&entry.agent));
            names.collect::<Vec<_>>().join(" › ")
        };
        let problem = dispatch_order::collect_and_validate(rows, cx).err();
        let changed = saved.as_deref() != Some(entries.as_slice());
        let note = match problem {
            Some(problem) => Some((self.t(problem), AGENT_BLOCKED)),
            None => changed.then(|| (self.t("Not saved yet."), TEXT)),
        };
        let id = if lead {
            "management-lead-order-open"
        } else {
            "management-dispatch-order-open"
        };
        let open =
            action(id, format!("{title} ›"), true).on_click(cx.listener(move |panel, _, _, cx| {
                panel.rooms.order_page = Some(lead);
                cx.notify();
            }));
        div()
            .flex()
            .flex_col()
            .items_start()
            .child(open)
            .child(
                div()
                    .w_full()
                    .truncate()
                    .px_2()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(names),
            )
            .children(
                note.map(|(text, color)| div().px_2().text_xs().text_color(rgb(color)).child(text)),
            )
    }

    pub(super) fn order_page_view(
        &self,
        form: &LeadForm,
        lead: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let rows = if lead {
            form.lead_order.as_deref()
        } else {
            form.dispatch_order.as_deref()
        };
        let rows = rows.unwrap_or_default();
        dispatch_order::render_dispatch_order(self, rows, lead, self.rooms.busy, cx)
    }

    /// None while it stays as it is.
    pub(super) fn limit_request(&self) -> Option<Value> {
        let chosen = self.rooms.lead_form.as_ref()?.worker_limit?;
        let limit = (chosen != 0).then_some(chosen);
        (self.worker_limit() != Some(chosen)).then(|| json!({"limit":limit}))
    }

    /// None while something is missing or still being composed.
    pub(super) fn lead_request(&self, cx: &gpui::App) -> Option<Value> {
        let form = self.rooms.lead_form.as_ref()?;
        let instructions = form.instructions.read(cx);
        let order_composing = form
            .dispatch_order
            .iter()
            .chain(&form.lead_order)
            .flatten()
            .any(|row| row.composing(cx));
        if instructions.composing() || order_composing || !fits(instructions.query()) {
            return None;
        }
        let lead = RoomLead {
            instructions: instructions.query().trim().to_owned(),
            asks_first: form.asks_first,
            ..self.known_lead()?.clone()
        };
        Some(save_request(&lead, lead.provider.as_deref()?))
    }

    pub(super) fn save_lead(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.lead_request(cx) else {
            return;
        };
        let order = match self.dispatch_order_request(cx) {
            Ok(order) => order,
            Err(error) => {
                self.rooms.error = Some(error);
                return cx.notify();
            }
        };
        let limit = self.limit_request();
        let report_format = self.report_format_request();
        let quota_auto_resume = self.quota_auto_resume_request();
        let quota_pacing = self.quota_pacing_request();
        let quota_handover = self.quota_handover_request();
        let disk_thresholds = match self.disk_thresholds_request(cx) {
            Ok(req) => req,
            Err(error) => {
                self.rooms.error = Some(error);
                return cx.notify();
            }
        };
        // The lead cannot change while it answers, but the limit, format, and order can.
        let same = self.known_lead().is_some_and(|lead| {
            request["instructions"] == lead.instructions.as_str()
                && request["asksFirst"] == lead.asks_first
        });
        if same
            && !self.rooms.busy
            && (limit.is_some()
                || report_format.is_some()
                || quota_auto_resume.is_some()
                || quota_pacing.is_some()
                || quota_handover.is_some()
                || disk_thresholds.is_some()
                || order.is_some())
        {
            self.rooms.lead_form = None;
            if let Some(limit) = limit {
                self.change_checks("setBotWorkerLimit", limit, cx);
            }
            if let Some(report_format) = report_format {
                self.change_checks("setBotReportFormat", report_format, cx);
            }
            if let Some(quota_auto_resume) = quota_auto_resume {
                self.change_checks("setBotQuotaAutoResume", quota_auto_resume, cx);
            }
            if let Some(quota_pacing) = quota_pacing {
                self.change_checks("setBotQuotaPacing", quota_pacing, cx);
            }
            if let Some(quota_handover) = quota_handover {
                self.change_checks("setBotQuotaHandover", quota_handover, cx);
            }
            if let Some(disk_thresholds) = disk_thresholds {
                self.change_checks("setBotDiskSpaceThresholds", disk_thresholds, cx);
            }
            if let Some(order) = order {
                self.change_checks("setBotDispatchOrder", order, cx);
            }
            return cx.notify();
        }
        let saved = self.lead_form_id();
        self.change_room(
            "saveRoomLead",
            request,
            NOT_CHANGED,
            move |panel, answer, cx| {
                let Some(answer) = answer else {
                    return;
                };
                panel.take_lead(&answer);
                if let Some(limit) = limit {
                    panel.change_checks("setBotWorkerLimit", limit, cx);
                }
                if let Some(report_format) = report_format {
                    panel.change_checks("setBotReportFormat", report_format, cx);
                }
                if let Some(quota_auto_resume) = quota_auto_resume {
                    panel.change_checks("setBotQuotaAutoResume", quota_auto_resume, cx);
                }
                if let Some(quota_pacing) = quota_pacing {
                    panel.change_checks("setBotQuotaPacing", quota_pacing, cx);
                }
                if let Some(quota_handover) = quota_handover {
                    panel.change_checks("setBotQuotaHandover", quota_handover, cx);
                }
                if let Some(disk_thresholds) = disk_thresholds {
                    panel.change_checks("setBotDiskSpaceThresholds", disk_thresholds, cx);
                }
                if let Some(order) = order {
                    panel.change_checks("setBotDispatchOrder", order, cx);
                }
                // The room may have been left and the form opened again.
                if panel.lead_form_id() == saved {
                    panel.rooms.lead_form = None;
                }
            },
            cx,
        );
    }

    fn lead_form_id(&self) -> Option<gpui::EntityId> {
        let form = self.rooms.lead_form.as_ref()?;
        Some(form.instructions.entity_id())
    }

    pub(super) fn lead_form_view(&self, form: &LeadForm, cx: &mut Context<Self>) -> gpui::Div {
        let caption = |text: String| div().text_xs().text_color(rgb(MUTED)).child(text);
        let label = |text: &str| {
            div()
                .font_weight(gpui::FontWeight::MEDIUM)
                .child(self.t(text))
        };
        let busy = self.rooms.busy;
        let instructions = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(label("Instructions"))
            .child(
                action("management-lead-default", self.t("Restore Default"), !busy)
                    .xsmall()
                    .on_click(cx.listener(|panel, _, _, cx| {
                        let text = panel.t(DEFAULT_INSTRUCTIONS);
                        if let Some(form) = &panel.rooms.lead_form {
                            form.instructions
                                .update(cx, |input, cx| input.set_query(&text, cx));
                        }
                    })),
            );
        let asks = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(label("Ask Before Starting Workers"))
            .child(
                Switch::new("management-lead-asks")
                    .checked(form.asks_first)
                    .disabled(busy)
                    .on_change(cx.listener(|panel, on: &bool, _, cx| {
                        if let Some(form) = panel.rooms.lead_form.as_mut() {
                            form.asks_first = *on;
                        }
                        cx.notify();
                    })),
            );
        let limits = form.worker_limit.map(|chosen| {
            let choices = WORKER_LIMITS.into_iter().map(|limit| {
                let text = match limit {
                    0 => self.t("No Limit"),
                    limit => limit.to_string(),
                };
                let id = gpui::SharedString::from(format!("management-worker-limit-{limit}"));
                action(id, text, !busy)
                    .xsmall()
                    .selected(chosen == limit)
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        if let Some(form) = panel.rooms.lead_form.as_mut() {
                            form.worker_limit = Some(limit);
                        }
                        cx.notify();
                    }))
            });
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(label("Workers at the Same Time"))
                        .child(div().flex().gap_1().children(choices)),
                )
                .child(caption(self.t(
                    "How many Agents the lead may have at work at once, counting only those it started. The same limit counts for each other Bot. When memory is low, it asks you before it starts another one.",
                )))
        });
        let report_format = form.report_format.as_deref().map(|chosen| {
            let choices = [("outline", "Outline"), ("full", "Full")]
                .into_iter()
                .map(|(value, title)| {
                    let id = gpui::SharedString::from(format!("management-report-format-{value}"));
                    action(id, self.t(title), !busy)
                        .xsmall()
                        .selected(chosen == value)
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            if let Some(form) = panel.rooms.lead_form.as_mut() {
                                form.report_format = Some(value.to_owned());
                            }
                            cx.notify();
                        }))
                });
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(label("Agent Report Format"))
                        .child(div().flex().gap_1().children(choices)),
                )
                .child(caption(self.t(
                    "Outline (default) asks Agents for commit hash, key files, test results, and risks, adding details only when needed. Full keeps the existing format with no extra instructions.",
                )))
        });
        let quota_auto_resume = form.quota_auto_resume.map(|enabled| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(label("Auto-Resume After Quota Reset"))
                        .child(
                            Switch::new("management-quota-auto-resume")
                                .checked(enabled)
                                .disabled(busy)
                                .on_change(cx.listener(|panel, on: &bool, _, cx| {
                                    if let Some(form) = panel.rooms.lead_form.as_mut() {
                                        form.quota_auto_resume = Some(*on);
                                    }
                                    cx.notify();
                                })),
                        ),
                )
                .child(caption(self.t(
                    "When enabled, paused Agents resume automatically once quota recovers or reset time passes. When disabled, Alera only notifies you.",
                )))
        });
        let quota_pacing = form.quota_pacing.map(|enabled| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(label("Quota Pacing"))
                        .child(
                            Switch::new("management-quota-pacing")
                                .checked(enabled)
                                .disabled(busy)
                                .on_change(cx.listener(|panel, on: &bool, _, cx| {
                                    if let Some(form) = panel.rooms.lead_form.as_mut() {
                                        form.quota_pacing = Some(*on);
                                    }
                                    cx.notify();
                                })),
                        ),
                )
                .child(caption(self.t(
                    "When enabled, auto-dispatch pushes Agents over their daily target behind and pulls behind-pace Agents resetting soon forward. Dispatch Order, allowlists, and named Agents always take precedence.",
                )))
        });
        let quota_handover = form.quota_handover.as_deref().map(|chosen| {
            let mode_choices = [("off", "Off"), ("askLead", "Ask Lead"), ("auto", "Auto")]
                .into_iter()
                .map(|(value, title)| {
                    let id = gpui::SharedString::from(format!("management-quota-handover-{value}"));
                    action(id, self.t(title), !busy)
                        .xsmall()
                        .selected(chosen == value)
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            if let Some(form) = panel.rooms.lead_form.as_mut() {
                                form.quota_handover = Some(value.to_owned());
                            }
                            cx.notify();
                        }))
                });
            let threshold = (chosen != "off")
                .then_some(form.quota_handover_after_minutes)
                .flatten()
                .map(|minutes| {
                    let choices = quota_handover_threshold_options(minutes)
                        .into_iter()
                        .map(|value| {
                        let id = gpui::SharedString::from(format!(
                            "management-quota-handover-threshold-{value}"
                        ));
                        let text = self.tf("{minutes} min", &[("minutes", &value.to_string())]);
                        action(id, text, !busy)
                            .xsmall()
                            .selected(minutes == value)
                            .on_click(cx.listener(move |panel, _, _, cx| {
                                if let Some(form) = panel.rooms.lead_form.as_mut() {
                                    form.quota_handover_after_minutes = Some(value);
                                }
                                cx.notify();
                            }))
                    });
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(label("Hand Over Threshold"))
                        .child(div().flex().gap_1().children(choices))
                });
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(label("Quota Handover"))
                        .child(div().flex().gap_1().children(mode_choices)),
                )
                .children(threshold)
                .child(caption(self.t(
                    "When quota reset takes longer than the threshold (or 30 minutes with unknown reset time), hand the work over to another available Agent from Dispatch Order.",
                )))
        });
        let disk_section = form.disk_thresholds.as_deref().map(|rows| {
            let entries = rows.iter().enumerate().map(|(index, row)| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().w(px(80.)).child(row.drive.clone()))
                    .child(div().flex_1().min_w_0().child(row.limit_gb.clone()))
                    .child(
                        icon_button(
                            ("management-disk-remove", index),
                            UiIcon::Delete,
                            self.t("Remove Drive"),
                            false,
                        )
                        .disabled(busy)
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            if let Some(rows) = panel
                                .rooms
                                .lead_form
                                .as_mut()
                                .and_then(|form| form.disk_thresholds.as_mut())
                            {
                                if index < rows.len() {
                                    rows.remove(index);
                                }
                            }
                            cx.notify();
                        })),
                    )
            });
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(label("Disk Space Reminders"))
                .child(caption(self.t(
                    "Remind the lead when a drive drops below its GB limit while starting work.",
                )))
                .children(entries)
                .child(
                    div().flex().child(
                        action("management-disk-add", self.t("Add Drive"), !busy)
                            .xsmall()
                            .on_click(cx.listener(|panel, _, _, cx| {
                                let drive_hint = panel.t("Drive");
                                let gb_hint = panel.t("GB");
                                let drive = cx.new(|cx| {
                                    QuickOpenInput::automation_input(drive_hint, false, cx)
                                });
                                let limit_gb = cx
                                    .new(|cx| QuickOpenInput::automation_input(gb_hint, false, cx));
                                if let Some(rows) = panel
                                    .rooms
                                    .lead_form
                                    .as_mut()
                                    .and_then(|form| form.disk_thresholds.as_mut())
                                {
                                    rows.push(DiskThresholdRow { drive, limit_gb });
                                }
                                cx.notify();
                            })),
                    ),
                )
        });
        let lead_order = form
            .lead_order
            .as_deref()
            .map(|rows| self.order_summary(rows, true, cx));
        let order = form
            .dispatch_order
            .as_deref()
            .map(|rows| self.order_summary(rows, false, cx));
        let checks = self.has_checks().then(|| {
            let open = action("management-lead-checks", self.t("Automatic Checks"), true)
                .on_click(cx.listener(|panel, _, _, cx| panel.open_checks(cx)));
            div().flex().child(open)
        });
        let news = self.rooms.state.as_ref().and_then(|room| {
            let device = room.settings_news.as_ref()?;
            Some(div().text_xs().child(self.tf(
                "{device} uploaded newer lead settings. Review them in Settings > Configuration Sync.",
                &[("device", device)],
            )))
        });
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(caption(self.t(
                "The lead gets every message that names nobody. You can still write to others with @.",
            )))
            .children(news)
            .child(instructions)
            .child(form.instructions.clone())
            .child(asks)
            .child(caption(self.t(
                "The lead asks in the group chat and waits for your answer. This is an instruction to it, not a lock.",
            )))
            .children(limits)
            .children(report_format)
            .children(quota_auto_resume)
            .children(quota_pacing)
            .children(quota_handover)
            .children(lead_order)
            .children(order)
            .children(disk_section)
            .children(form.restrict_dispatch.map(|enabled| {
                action("restrict-dispatch", self.t("Only Dispatch Listed Agents"), !busy)
                    .selected(enabled)
                    .on_click(cx.listener(|panel, _, _, cx| {
                        if let Some(form) = panel.rooms.lead_form.as_mut() {
                            form.restrict_dispatch = form.restrict_dispatch.map(|enabled| !enabled);
                        }
                        cx.notify();
                    }))
            }))
            .children(checks)
            .children(self.fresh_chat_settings(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn management_room_lead_prefers_an_agent_that_was_tried() {
        let choose = |agents: &[&str]| {
            let agents = agents.iter().map(|id| (*id).to_owned());
            first_choice(&agents.collect::<Vec<_>>())
        };
        assert_eq!(
            choose(&["pi", "codex", "claude"]).as_deref(),
            Some("claude")
        );
        assert_eq!(choose(&["pi", "codex"]).as_deref(), Some("codex"));
        assert_eq!(choose(&["pi", "devin"]).as_deref(), Some("pi"));
        assert_eq!(choose(&[]), None);
    }

    #[test]
    fn management_room_lead_is_looked_for_less_often_later() {
        assert!([0, 3]
            .map(lead_wait)
            .iter()
            .all(|wait| wait.as_secs() == 15));
        assert!([4, 90]
            .map(lead_wait)
            .iter()
            .all(|wait| wait.as_secs() == 60));
    }

    #[test]
    fn management_room_lead_keeps_to_what_the_host_accepts() {
        assert!(fits("") && fits(&"i".repeat(500)));
        // Counted in UTF-16, like the Host does.
        assert!(!fits(&"🙂".repeat(251)));
        for locale in UiLocale::ALL {
            assert!(fits(&management_tr(locale, DEFAULT_INSTRUCTIONS)));
        }
    }

    #[test]
    fn custom_quota_handover_threshold_is_included_in_sorted_options() {
        assert_eq!(
            quota_handover_threshold_options(60),
            vec![15, 30, 60, 120, 240]
        );
        assert_eq!(
            quota_handover_threshold_options(45),
            vec![15, 30, 45, 60, 120, 240]
        );
    }

    #[test]
    fn disk_threshold_entries_normalize_and_reject_invalid() {
        let ok = parse_disk_threshold_entries(&[
            ("c".into(), "10".into()),
            ("D:\\".into(), "25".into()),
            ("".into(), "".into()),
            ("e:".into(), "0".into()),
        ])
        .unwrap();
        assert_eq!(ok.get("C:"), Some(&10));
        assert_eq!(ok.get("D:"), Some(&25));
        assert!(!ok.contains_key("E:"));
        assert!(parse_disk_threshold_entries(&[("C:".into(), "-1".into())]).is_err());
        assert!(parse_disk_threshold_entries(&[("1:".into(), "10".into())]).is_err());
        assert!(parse_disk_threshold_entries(&[
            ("c".into(), "5".into()),
            ("C:".into(), "10".into()),
        ])
        .is_err());
    }
}
