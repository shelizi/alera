//! Local peer access settings owner for accepting work from other Hosts.
//! Calls only the existing Host `peerAccess.*` RPCs through `native-rpc-bridge`.
use super::*;
use alera_gpui_desktop::peer_access_model::missing_setup;
use alera_gpui_desktop::peer_access_model::{
    allows_profile, error_message_key, is_settings_closing, parse_bounded_limit,
    profile_consent_complete, profile_risks, settings_with_changes, takes_host_name,
    MAX_PEER_CONCURRENT, MAX_PEER_DAILY_LIMIT, MIN_PEER_CONCURRENT, MIN_PEER_DAILY_LIMIT,
};
use alera_gpui_desktop::workbench_toast::ToastTone;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[path = "native_settings_peer_hosts_ui.rs"]
mod hosts_ui;
#[path = "native_settings_peer_save_footer_ui.rs"]
mod save_footer_ui;
#[path = "native_settings_peer_access_ui.rs"]
mod settings_ui;

const POLL_SECONDS: u64 = 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PendingActiveWork {
    Disable,
    SaveDraft,
    Revoke { runtime_id: String, name: String },
    Forget { runtime_id: String, name: String },
}

#[derive(Clone, Debug, Default)]
pub(super) struct PeerAccessDraft {
    pub(super) enabled: bool,
    pub(super) project_ids: BTreeSet<String>,
    pub(super) profiles: BTreeMap<String, BTreeSet<String>>,
    pub(super) max_concurrent: u64,
    pub(super) daily_limit: u64,
    pub(super) all_projects: bool,
    pub(super) all_agents: bool,
}

impl PeerAccessDraft {
    pub(super) fn from_value(value: &Value) -> Self {
        let project_ids = value["projectIds"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        let mut profiles = BTreeMap::new();
        if let Some(obj) = value["profiles"].as_object() {
            for (id, risks) in obj {
                let set = risks
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
                profiles.insert(id.clone(), set);
            }
        }
        Self {
            enabled: value["enabled"] == true,
            project_ids,
            profiles,
            max_concurrent: value["maxConcurrent"].as_u64().unwrap_or(2),
            daily_limit: value["dailyLimit"].as_u64().unwrap_or(100),
            all_projects: value["allProjects"] == true,
            all_agents: value["allAgents"] == true,
        }
    }

    pub(super) fn to_value(&self, base: &Value) -> Value {
        settings_with_changes(
            base,
            self.enabled,
            &self.project_ids,
            &self.profiles,
            self.max_concurrent,
            self.daily_limit,
            (self.all_projects, self.all_agents),
        )
    }
}

#[derive(Clone, Debug)]
pub(super) struct SourceLimitDraft {
    pub(super) runtime_id: String,
    pub(super) all_projects: bool,
    pub(super) project_ids: BTreeSet<String>,
    pub(super) all_profiles: bool,
    pub(super) profile_ids: BTreeSet<String>,
}

pub(super) struct PeerAccessUi {
    pub(super) snapshot: Option<Value>,
    pub(super) baseline: Option<Value>,
    pub(super) draft: Option<PeerAccessDraft>,
    pub(super) busy: bool,
    pub(super) status_message: String,
    pub(super) notice_message: String,
    pub(super) notice_warning: bool,
    pub(super) error_message: String,
    pub(super) pending_active_work: Option<PendingActiveWork>,
    pub(super) source_limit_draft: Option<SourceLimitDraft>,
    pub(super) projects_open: bool,
    pub(super) agents_open: bool,
    pub(super) audit_all: bool,
    pub(super) audit_expanded: bool,
    pub(super) audit_loading: bool,
    /// A quiet read of the log is on its way.
    audit_polling: bool,
    /// Counts reads asked for by the user, so that an older answer is dropped.
    audit_generation: u64,
    /// Show what is still missing once the approval is answered.
    show_missing: bool,
    pub(super) audit_items: Vec<Value>,
    pub(super) audit_error: String,
    pub(super) max_concurrent_input: Entity<QuickOpenInput>,
    pub(super) daily_limit_input: Entity<QuickOpenInput>,
    pub(super) hosts: hosts_ui::PeerHostsUi,
    pub(super) name_input: Entity<QuickOpenInput>,
    /// The chosen name that was last put into the field.
    installed_name: Option<String>,
    /// Which opening of the page the running poll belongs to.
    watch: u64,
    /// Counts reads and changes, so that a poll never overwrites a newer one.
    generation: u64,
    polling: bool,
}

impl PeerAccessUi {
    pub(super) fn new(cx: &mut Context<Workbench>) -> Self {
        let max_concurrent_input = cx.new(|cx| QuickOpenInput::with_placeholder("1-8", cx));
        let daily_limit_input = cx.new(|cx| QuickOpenInput::with_placeholder("1-1000", cx));
        cx.observe(&max_concurrent_input, |_, _, cx| cx.notify())
            .detach();
        cx.observe(&daily_limit_input, |_, _, cx| cx.notify())
            .detach();
        Self {
            snapshot: None,
            baseline: None,
            draft: None,
            busy: false,
            status_message: String::new(),
            notice_message: String::new(),
            notice_warning: false,
            error_message: String::new(),
            pending_active_work: None,
            source_limit_draft: None,
            projects_open: false,
            agents_open: false,
            audit_all: false,
            audit_expanded: false,
            audit_loading: false,
            audit_polling: false,
            audit_generation: 0,
            show_missing: false,
            audit_items: Vec::new(),
            audit_error: String::new(),
            max_concurrent_input,
            daily_limit_input,
            hosts: Default::default(),
            name_input: cx.new(|cx| QuickOpenInput::with_placeholder("", cx)),
            installed_name: None,
            watch: 0,
            generation: 0,
            polling: false,
        }
    }

    pub(super) fn is_dirty(&self) -> bool {
        let (Some(base), Some(draft)) = (&self.baseline, &self.draft) else {
            return false;
        };
        draft.to_value(base) != *base
    }

    fn install_snapshot(&mut self, value: Value, force_draft: bool, cx: &mut Context<Workbench>) {
        let settings = value["settings"].clone();
        let dirty = self.is_dirty();
        self.baseline = Some(settings.clone());
        if force_draft || !dirty {
            let next = PeerAccessDraft::from_value(&settings);
            let concurrent = next.max_concurrent.to_string();
            let daily = next.daily_limit.to_string();
            self.max_concurrent_input
                .update(cx, |input, cx| input.set_query(&concurrent, cx));
            self.daily_limit_input
                .update(cx, |input, cx| input.set_query(&daily, cx));
            self.draft = Some(next);
        }
        // Only when it changed, so that a poll does not undo what is typed.
        let name = value["customName"].as_str().unwrap_or_default().to_owned();
        let typed = self.name_input.read(cx).query().trim().to_owned();
        if takes_host_name(&typed, self.installed_name.as_deref(), &name) {
            self.name_input
                .update(cx, |input, cx| input.set_query(&name, cx));
        }
        self.installed_name = Some(name);
        self.snapshot = Some(value);
    }

    fn format_error(&self, locale: UiLocale, raw: &str) -> String {
        if let Some(key) = error_message_key(raw) {
            return tr(locale, key);
        }
        tr_message(locale, raw)
    }

    fn apply_active_work_notice(&mut self, locale: UiLocale, result: &Value) {
        match result["activeWorkAction"].as_str() {
            Some("stop") => {
                let count = result["stoppedAssignmentIds"]
                    .as_array()
                    .map(Vec::len)
                    .unwrap_or(0)
                    .to_string();
                self.notice_message =
                    tr(locale, "Stopped {count} active task(s).").replace("{count}", &count);
                self.notice_warning = false;
            }
            Some("keep") => {
                let count = result["activeWork"]
                    .as_array()
                    .map(Vec::len)
                    .unwrap_or(0)
                    .to_string();
                self.notice_message =
                    tr(locale, "Kept {count} active task(s) running.").replace("{count}", &count);
                self.notice_warning = false;
            }
            Some("asked") => {
                self.notice_message = tr(
                    locale,
                    "Asked in the group chat whether to stop or keep active work.",
                );
                self.notice_warning = false;
            }
            Some("failed") => {
                self.notice_message = tr(
                    locale,
                    "Access was updated, but handling active work failed. Check recent activity and the group chat.",
                );
                self.notice_warning = true;
            }
            _ => {
                self.notice_message = tr(locale, "Changes saved.");
                self.notice_warning = false;
            }
        }
        let waiting = result["cancelledWaiting"].as_array().map_or(0, Vec::len);
        if waiting > 0 {
            let cancelled = tr(locale, "Cancelled {count} task(s) that waited for files.")
                .replace("{count}", &waiting.to_string());
            self.notice_message = format!("{} {cancelled}", self.notice_message);
        }
    }
}

impl Workbench {
    /// Reads the page and keeps reading while it is shown: a computer that asks
    /// to pair waits only a few minutes.
    pub(super) fn open_peer_access(&mut self, cx: &mut Context<Self>) {
        self.peer_access_ui.watch = self.peer_access_ui.watch.wrapping_add(1);
        let watch = self.peer_access_ui.watch;
        self.refresh_peer_access(cx);
        cx.spawn(async move |owner, cx| loop {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(POLL_SECONDS))
                .await;
            let active = owner.update(cx, |view, cx| {
                let active = view.settings_section.as_deref() == Some("peerAccess")
                    && view.peer_access_ui.watch == watch;
                // Nothing is read for a window nobody sees.
                if active && crate::native_account_devices_ui::window_shown() {
                    view.poll_peer_access(cx);
                    view.follow_peer_hosts(cx);
                    view.follow_peer_audit(cx);
                }
                active
            });
            if !active.unwrap_or(false) {
                break;
            }
        })
        .detach();
    }

    /// Reads only what this computer holds, without asking other computers and
    /// without disabling the controls.
    fn poll_peer_access(&mut self, cx: &mut Context<Self>) {
        if self.peer_access_ui.busy || self.peer_access_ui.polling {
            return;
        }
        let Some(bridge) = self
            .runtime_bridge
            .clone()
            .or_else(|| RuntimeCliBridge::discover().ok())
        else {
            return;
        };
        self.peer_access_ui.polling = true;
        let generation = self.peer_access_ui.generation;
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move { bridge.peer_access_status() })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let state = &mut view.peer_access_ui;
                state.polling = false;
                // A failed poll keeps the page; a manual refresh tells why.
                let Ok(value) = result else {
                    return;
                };
                if state.generation == generation && !state.busy {
                    state.install_snapshot(value, false, cx);
                    state.status_message.clear();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn refresh_peer_access(&mut self, cx: &mut Context<Self>) {
        if self.peer_access_ui.busy {
            return;
        }
        let Some(bridge) = self
            .runtime_bridge
            .clone()
            .or_else(|| RuntimeCliBridge::discover().ok())
        else {
            self.peer_access_ui.snapshot = None;
            self.peer_access_ui.status_message = "Local Runtime Host unavailable.".into();
            cx.notify();
            return;
        };
        self.peer_access_ui.busy = true;
        self.peer_access_ui.generation = self.peer_access_ui.generation.wrapping_add(1);
        self.peer_access_ui.error_message.clear();
        self.peer_access_ui.status_message = "Reading local Host settings…".into();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move { bridge.peer_access_status() })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let state = &mut view.peer_access_ui;
                state.busy = false;
                match result {
                    Ok(value) => {
                        let can_pair = value["cloudEnabled"] == true && value["signedIn"] == true;
                        state.install_snapshot(value, false, cx);
                        state.status_message.clear();
                        if can_pair {
                            view.refresh_peer_hosts(cx);
                        }
                    }
                    Err(error) => {
                        state.snapshot = None;
                        state.status_message = error.to_string();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Keeps an open log up to date without showing that it is read.
    fn follow_peer_audit(&mut self, cx: &mut Context<Self>) {
        let state = &self.peer_access_ui;
        if !state.audit_expanded || state.audit_loading || state.audit_polling {
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            return;
        };
        self.peer_access_ui.audit_polling = true;
        let generation = self.peer_access_ui.audit_generation;
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move { bridge.peer_access_audit() })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let state = &mut view.peer_access_ui;
                state.audit_polling = false;
                if !state.audit_expanded || state.audit_generation != generation {
                    return;
                }
                // A failed read keeps what is shown.
                let Ok(value) = result else {
                    return;
                };
                state.audit_items = value["items"].as_array().cloned().unwrap_or_default();
                state.audit_error.clear();
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn refresh_peer_audit(&mut self, cx: &mut Context<Self>) {
        if self.peer_access_ui.audit_loading {
            return;
        }
        let Some(bridge) = self
            .runtime_bridge
            .clone()
            .or_else(|| RuntimeCliBridge::discover().ok())
        else {
            self.peer_access_ui.audit_error = "Local Runtime Host unavailable.".into();
            cx.notify();
            return;
        };
        self.peer_access_ui.audit_loading = true;
        self.peer_access_ui.audit_generation = self.peer_access_ui.audit_generation.wrapping_add(1);
        self.peer_access_ui.audit_error.clear();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move { bridge.peer_access_audit() })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let state = &mut view.peer_access_ui;
                state.audit_loading = false;
                match result {
                    Ok(value) => {
                        state.audit_items = value["items"].as_array().cloned().unwrap_or_default();
                    }
                    Err(error) => {
                        state.audit_error = error.to_string();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn sync_peer_limit_inputs(&mut self, cx: &mut Context<Self>) -> bool {
        let locale = self.settings_menu_locale;
        let concurrent_raw = self
            .peer_access_ui
            .max_concurrent_input
            .read(cx)
            .query()
            .to_owned();
        let daily_raw = self
            .peer_access_ui
            .daily_limit_input
            .read(cx)
            .query()
            .to_owned();
        let Some(concurrent) =
            parse_bounded_limit(&concurrent_raw, MIN_PEER_CONCURRENT, MAX_PEER_CONCURRENT)
        else {
            self.peer_access_ui.error_message = tr(
                locale,
                "Maximum remote tasks running at the same time (1 to 8).",
            );
            cx.notify();
            return false;
        };
        let Some(daily) =
            parse_bounded_limit(&daily_raw, MIN_PEER_DAILY_LIMIT, MAX_PEER_DAILY_LIMIT)
        else {
            self.peer_access_ui.error_message =
                tr(locale, "Maximum remote tasks accepted per day (1 to 1000).");
            cx.notify();
            return false;
        };
        if let Some(draft) = self.peer_access_ui.draft.as_mut() {
            draft.max_concurrent = concurrent;
            draft.daily_limit = daily;
        }
        true
    }

    pub(super) fn run_peer_update(
        &mut self,
        expected: Value,
        settings: Value,
        active_work: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        let Some(bridge) = self
            .runtime_bridge
            .clone()
            .or_else(|| RuntimeCliBridge::discover().ok())
        else {
            return;
        };
        let mut payload = json!({
            "expected": expected,
            "settings": settings,
        });
        if let Some(action) = active_work {
            payload["activeWork"] = Value::String(action.to_owned());
        }
        self.peer_access_ui.pending_active_work = None;
        self.run_peer_mutation(bridge, "peerAccess.update", payload, true, cx);
    }

    pub(super) fn request_peer_save(&mut self, cx: &mut Context<Self>) {
        if self.peer_access_ui.busy || !self.sync_peer_limit_inputs(cx) {
            return;
        }
        let (Some(expected), Some(draft)) = (
            self.peer_access_ui.baseline.clone(),
            self.peer_access_ui.draft.clone(),
        ) else {
            return;
        };
        let next = draft.to_value(&expected);
        if is_settings_closing(&expected, &next) {
            self.peer_access_ui.pending_active_work = Some(PendingActiveWork::SaveDraft);
            cx.notify();
            return;
        }
        self.run_peer_update(expected, next, None, cx);
    }

    pub(super) fn resolve_peer_active_work(
        &mut self,
        action: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        let Some(pending) = self.peer_access_ui.pending_active_work.take() else {
            return;
        };
        let Some(bridge) = self
            .runtime_bridge
            .clone()
            .or_else(|| RuntimeCliBridge::discover().ok())
        else {
            cx.notify();
            return;
        };
        match pending {
            PendingActiveWork::Disable => {
                let Some(expected) = self.peer_access_ui.baseline.clone() else {
                    return;
                };
                let mut next = expected.clone();
                next["enabled"] = Value::Bool(false);
                self.run_peer_update(expected, next, action, cx);
            }
            PendingActiveWork::SaveDraft => {
                let (Some(expected), Some(draft)) = (
                    self.peer_access_ui.baseline.clone(),
                    self.peer_access_ui.draft.clone(),
                ) else {
                    return;
                };
                let next = draft.to_value(&expected);
                self.run_peer_update(expected, next, action, cx);
            }
            PendingActiveWork::Revoke { runtime_id, .. } => {
                let mut payload = json!({ "runtimeId": runtime_id });
                if let Some(decision) = action {
                    payload["activeWork"] = Value::String(decision.to_owned());
                }
                self.run_peer_mutation(bridge, "peerAccess.revoke", payload, false, cx);
            }
            PendingActiveWork::Forget { runtime_id, .. } => {
                let mut payload = json!({ "runtimeId": runtime_id });
                if let Some(decision) = action {
                    payload["activeWork"] = Value::String(decision.to_owned());
                }
                self.run_peer_mutation(bridge, "peerAccess.forgetSource", payload, false, cx);
            }
        }
    }

    pub(super) fn answer_peer_question(
        &mut self,
        request_id: String,
        code: String,
        agreed: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(bridge) = self
            .runtime_bridge
            .clone()
            .or_else(|| RuntimeCliBridge::discover().ok())
        else {
            return;
        };
        let payload = json!({
            "requestId": request_id,
            "code": code,
            "agreed": agreed,
        });
        self.run_peer_mutation(bridge, "peerAccess.answer", payload, false, cx);
        self.peer_access_ui.show_missing = agreed && self.peer_access_ui.busy;
    }

    pub(super) fn save_computer_name(&mut self, cx: &mut Context<Self>) {
        let Some(bridge) = self
            .runtime_bridge
            .clone()
            .or_else(|| RuntimeCliBridge::discover().ok())
        else {
            return;
        };
        let input = self.peer_access_ui.name_input.read(cx);
        let payload = json!({ "name": input.query().trim() });
        self.run_peer_mutation(bridge, "peerAccess.setName", payload, false, cx);
    }

    /// Opens and scrolls to what a computer that was just approved still
    /// needs before it can be given work.
    fn show_missing_peer_setup(&mut self, cx: &mut Context<Self>) {
        let Some(snapshot) = self.peer_access_ui.snapshot.as_ref() else {
            return;
        };
        let missing = missing_setup(snapshot);
        let agents = missing.contains(&"No Agent is allowed for other computers.");
        let access = missing.len() > usize::from(agents);
        if missing.is_empty() {
            return;
        }
        self.peer_access_ui.projects_open |= access;
        self.peer_access_ui.agents_open |= agents;
        // The switch and the projects are in the second group, the Agents in
        // the third.
        let group = if access { 1 } else { 2 };
        let position = self.catalog_group_position("peerAccess", group);
        self.settings_catalog_scroll.scroll_to_item(position);
        cx.notify();
    }

    /// Switching to all Agents while access is on asks about those that act
    /// without asking. Without agreeing only these stay stopped.
    pub(super) fn choose_peer_all(
        &mut self,
        projects: bool,
        all: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_peer_all(projects, all, cx);
        if projects || !all {
            return;
        }
        let locale = self.settings_menu_locale;
        let state = &self.peer_access_ui;
        let (Some(snapshot), Some(draft)) = (state.snapshot.as_ref(), state.draft.as_ref()) else {
            return;
        };
        if !draft.enabled {
            return;
        }
        let asked =
            alera_gpui_desktop::peer_access_model::unconsented_profiles(snapshot, &draft.profiles);
        if asked.is_empty() {
            return;
        }
        let mut words = vec![tr(
            locale,
            "These Agents act without asking for permission. Approved computers can run them on this computer without these safeguards:",
        )];
        let mut consents = BTreeMap::new();
        for (id, name, risks) in asked {
            words.push(settings_ui::risk_lines(locale, &name, &risks));
            consents.insert(id, risks.into_iter().collect::<BTreeSet<_>>());
        }
        crate::native_settings_resource_layout::confirm_settings_action(
            tr(locale, "Confirm Agent Profile Risks"),
            words.join("\n\n"),
            tr(locale, "I Understand And Allow"),
            tr(locale, "Cancel"),
            true,
            move |view, _, cx| {
                if let Some(draft) = view.peer_access_ui.draft.as_mut() {
                    draft.profiles.extend(consents.clone());
                    cx.notify();
                }
            },
            window,
            cx,
        );
    }

    /// Limiting starts from what is open now, so nothing changes before a box
    /// is unticked.
    pub(super) fn set_peer_all(&mut self, projects: bool, all: bool, cx: &mut Context<Self>) {
        let state = &mut self.peer_access_ui;
        let (Some(snapshot), Some(draft)) = (state.snapshot.as_ref(), state.draft.as_mut()) else {
            return;
        };
        let items = |key: &str| snapshot[key].as_array().into_iter().flatten();
        if projects {
            if !all && draft.all_projects {
                draft.project_ids = items("projects")
                    .filter_map(|project| project["id"].as_str())
                    .map(str::to_owned)
                    .collect();
                state.projects_open = true;
            }
            draft.all_projects = all;
        } else {
            if !all && draft.all_agents {
                for profile in items("profiles") {
                    let Some(id) = profile["id"].as_str() else {
                        continue;
                    };
                    let risks = profile_risks(profile);
                    if allows_profile(true, &risks, draft.profiles.get(id)) {
                        draft
                            .profiles
                            .insert(id.to_owned(), risks.into_iter().collect());
                    }
                }
                state.agents_open = true;
            }
            draft.all_agents = all;
        }
        state.error_message.clear();
        cx.notify();
    }

    pub(super) fn save_peer_source_limits(&mut self, cx: &mut Context<Self>) {
        let Some(limit) = self.peer_access_ui.source_limit_draft.take() else {
            return;
        };
        let Some(bridge) = self
            .runtime_bridge
            .clone()
            .or_else(|| RuntimeCliBridge::discover().ok())
        else {
            return;
        };
        let project_ids = if limit.all_projects {
            Value::Null
        } else {
            Value::Array(limit.project_ids.into_iter().map(Value::String).collect())
        };
        let profile_ids = if limit.all_profiles {
            Value::Null
        } else {
            Value::Array(limit.profile_ids.into_iter().map(Value::String).collect())
        };
        let payload = json!({
            "runtimeId": limit.runtime_id,
            "projectIds": project_ids,
            "profileIds": profile_ids,
        });
        self.run_peer_mutation(bridge, "peerAccess.limitSource", payload, false, cx);
    }

    pub(super) fn run_peer_mutation(
        &mut self,
        bridge: RuntimeCliBridge,
        method: &'static str,
        payload: Value,
        reset_draft: bool,
        cx: &mut Context<Self>,
    ) {
        if self.peer_access_ui.busy {
            return;
        }
        self.peer_access_ui.busy = true;
        self.peer_access_ui.generation = self.peer_access_ui.generation.wrapping_add(1);
        self.peer_access_ui.error_message.clear();
        self.peer_access_ui.notice_message.clear();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move { bridge.peer_access_call(method, payload) })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let locale = view.settings_menu_locale;
                let state = &mut view.peer_access_ui;
                state.busy = false;
                match result {
                    Ok(value) => {
                        state.apply_active_work_notice(locale, &value);
                        state.install_snapshot(value, reset_draft, cx);
                        if std::mem::take(&mut state.show_missing) {
                            view.show_missing_peer_setup(cx);
                        }
                        let state = &mut view.peer_access_ui;
                        let warning = state.notice_warning;
                        let notice = state.notice_message.clone();
                        view.show_toast(
                            if warning {
                                ToastTone::Error
                            } else {
                                ToastTone::Success
                            },
                            notice,
                            cx,
                        );
                        if view.peer_access_ui.audit_expanded {
                            view.refresh_peer_audit(cx);
                        }
                    }
                    Err(error) => {
                        state.show_missing = false;
                        let msg = state.format_error(locale, &error.to_string());
                        state.error_message = msg.clone();
                        view.show_toast(ToastTone::Error, msg, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn toggle_peer_profile_consent(
        &mut self,
        profile_id: String,
        profile_name: String,
        risks: Vec<String>,
        force_review: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.peer_access_ui.busy {
            return;
        }
        let Some(draft) = self.peer_access_ui.draft.as_mut() else {
            return;
        };
        if !force_review && draft.profiles.contains_key(&profile_id) {
            draft.profiles.remove(&profile_id);
            self.peer_access_ui.error_message.clear();
            cx.notify();
            return;
        }
        if risks.is_empty() {
            draft.profiles.insert(profile_id, BTreeSet::new());
            self.peer_access_ui.error_message.clear();
            cx.notify();
            return;
        }
        let locale = self.settings_menu_locale;
        let intro = tr(
            locale,
            "\"{name}\" reports the following permissions or risks. Only allow it if you trust approved computers to run it without these safeguards:",
        )
        .replace("{name}", &profile_name);
        let lines: Vec<String> = risks
            .iter()
            .map(|marker| {
                let text = alera_gpui_desktop::peer_access_model::risk_description_key(marker)
                    .map(|key| format!("{} ({marker})", tr(locale, key)))
                    .unwrap_or_else(|| marker.clone());
                format!("- {text}")
            })
            .collect();
        let message = format!("{intro}\n\n{}", lines.join("\n"));
        let consent_risks = risks;
        crate::native_settings_resource_layout::confirm_settings_action(
            tr(locale, "Confirm Agent Profile Risks"),
            message,
            tr(locale, "I Understand And Allow"),
            tr(locale, "Cancel"),
            true,
            move |view, _, cx| {
                if let Some(draft) = view.peer_access_ui.draft.as_mut() {
                    draft
                        .profiles
                        .insert(profile_id.clone(), consent_risks.iter().cloned().collect());
                    view.peer_access_ui.error_message.clear();
                    cx.notify();
                }
            },
            window,
            cx,
        );
    }

    pub(super) fn peer_profile_is_consented(&self, id: &str, risks: &[String]) -> bool {
        self.peer_access_ui
            .draft
            .as_ref()
            .is_some_and(|draft| match draft.profiles.get(id) {
                Some(agreed) => profile_consent_complete(risks, Some(agreed)),
                None => allows_profile(draft.all_agents, risks, None),
            })
    }
}
