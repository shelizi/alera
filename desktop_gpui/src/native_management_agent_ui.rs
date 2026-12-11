//! App-global native ACP management panel. Host owns all processes and grants.
use super::*;
use alera_gpui_desktop::management_center::{
    self, ManagementAttention, ManagementCache, ManagementCaches, ManagementMessage,
    ManagementScope,
};
use alera_gpui_desktop::management_runtime_bridge::ManagementRelay;
use serde_json::{json, Value};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Chat,
    Sessions,
    Create,
    Rename,
    Settings,
    Receipts,
}
struct LocalSession {
    draft: Entity<QuickOpenInput>,
    scroll: gpui::ScrollHandle,
    unknown_prompt: bool,
}
#[derive(Clone)]
struct Creation {
    id: String,
    title: String,
    provider: String,
    mcp: bool,
}
pub(super) struct NativeManagementPanel {
    relay: ManagementRelay,
    attention: ManagementAttention,
    attention_polling: bool,
    last_attention: Option<Instant>,
    open: bool,
    expanded: bool,
    mode: Mode,
    busy: bool,
    polling: bool,
    fresh: bool,
    epoch: u64,
    list_due: bool,
    history_due: bool,
    last_list: Option<Instant>,
    last_history: Option<Instant>,
    include_archived: bool,
    sessions: Vec<Value>,
    selected: Option<String>,
    view: Value,
    caches: ManagementCaches,
    messages: Vec<ManagementMessage>,
    local: HashMap<String, LocalSession>,
    title: Entity<QuickOpenInput>,
    search: Entity<QuickOpenInput>,
    adapter: Entity<QuickOpenInput>,
    receipt_query: Entity<QuickOpenInput>,
    receipt_page: Value,
    receipt_before: Option<String>,
    receipt_back: Vec<Option<String>>,
    receipt_searching: bool,
    preferences: Option<Value>,
    providers: Vec<Value>,
    probe_polls: u8,
    last_probe_poll: Option<Instant>,
    provider: Option<String>,
    mcp: bool,
    mobile_access: String,
    history_search_enabled: bool,
    creation: Option<Creation>,
    rename: Option<Value>,
    error: Option<String>,
    follow: bool,
    prepend: Option<(String, gpui::Pixels, gpui::Pixels)>,
}
struct ManagementAttentionChanged;
impl gpui::EventEmitter<ManagementAttentionChanged> for NativeManagementPanel {}
fn field(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_owned()
}
fn adapter_exit_label(outcome: &Value) -> &'static str {
    match outcome.as_str() {
        Some("graceful") => "normal exit",
        Some("exitedWithError") => "nonzero exit",
        Some("forced") => "forced termination",
        Some("forcedHostDeadline") => "Host shutdown deadline",
        _ => "cleanup unconfirmed",
    }
}
fn phase_active(phase: &str) -> bool {
    matches!(
        phase,
        "starting" | "ready" | "queued" | "running" | "cancelling" | "stopping"
    )
}
fn provider_label(provider: &str) -> &str {
    match provider {
        "claude" => "Claude Code",
        "codex" => "Codex",
        "agy" => "Antigravity",
        "devin" => "Devin",
        "grok" => "Grok",
        _ => provider,
    }
}
fn action(
    id: impl Into<gpui::ElementId>,
    label: impl Into<gpui::SharedString>,
    enabled: bool,
) -> gpui_kit::component::button::Button {
    native_components::compact_action(id, label, enabled)
}
fn review_text(value: &Value) -> Option<String> {
    let text = serde_json::to_string_pretty(value).ok()?;
    (text.len() <= 64 * 1024 && !value.is_null()).then_some(text)
}

impl NativeManagementPanel {
    fn new(relay: ManagementRelay, cx: &mut Context<Self>) -> Self {
        let title = cx.new(|cx| QuickOpenInput::automation_input("Session title", false, cx));
        let search = cx.new(|cx| QuickOpenInput::automation_input("Search sessions", false, cx));
        let adapter = cx.new(|cx| QuickOpenInput::automation_input("ACP adapter path", false, cx));
        let receipt_query =
            cx.new(|cx| QuickOpenInput::automation_input("Exact Action ID", false, cx));
        for input in [&title, &search, &adapter, &receipt_query] {
            cx.observe(input, |_, _, cx| cx.notify()).detach();
        }
        cx.spawn(async move |owner, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(650))
                .await;
            if owner
                .update(cx, |panel, cx| {
                    panel.refresh_attention(cx);
                    panel.refresh(cx);
                })
                .is_err()
            {
                break;
            }
        })
        .detach();
        Self {
            relay,
            attention: ManagementAttention::default(),
            attention_polling: false,
            last_attention: None,
            open: false,
            expanded: false,
            mode: Mode::Chat,
            busy: false,
            polling: false,
            fresh: false,
            epoch: 0,
            list_due: true,
            history_due: true,
            last_list: None,
            last_history: None,
            include_archived: false,
            sessions: vec![],
            selected: None,
            view: Value::Null,
            caches: ManagementCaches::default(),
            messages: vec![],
            local: HashMap::new(),
            title,
            search,
            adapter,
            receipt_query,
            receipt_page: Value::Null,
            receipt_before: None,
            receipt_back: Vec::new(),
            receipt_searching: false,
            preferences: None,
            providers: vec![],
            probe_polls: 0,
            last_probe_poll: None,
            provider: None,
            mcp: true,
            mobile_access: "disabled".into(),
            history_search_enabled: false,
            creation: None,
            rename: None,
            error: None,
            follow: false,
            prepend: None,
        }
    }
    pub(super) fn is_open(&self) -> bool {
        self.open
    }
    fn toggle(&mut self, cx: &mut Context<Self>) {
        self.open = !self.open;
        self.epoch = self.epoch.wrapping_add(1);
        self.fresh = false;
        if !self.open && self.mode == Mode::Receipts {
            self.mode = Mode::Chat;
            self.receipt_page = Value::Null;
            self.receipt_back.clear();
        }
        if self.open {
            self.list_due = true;
            self.history_due = true;
            if let Some(target) = self.attention.target() {
                self.attention.acknowledge(&target);
                self.select(Some(target), cx);
                cx.emit(ManagementAttentionChanged);
            }
            self.refresh(cx);
        }
        cx.notify();
    }
    fn ensure_local(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.local.contains_key(id) {
            return;
        }
        let draft =
            cx.new(|cx| QuickOpenInput::automation_input("Ask Management Agent...", true, cx));
        cx.observe(&draft, |_, _, cx| cx.notify()).detach();
        self.local.insert(
            id.into(),
            LocalSession {
                draft,
                scroll: gpui::ScrollHandle::new(),
                unknown_prompt: false,
            },
        );
    }
    fn select(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if self.selected != id {
            if let Some(id) = &id {
                self.ensure_local(id, cx);
            }
            self.selected = id;
            self.epoch = self.epoch.wrapping_add(1);
            self.fresh = false;
            self.view = Value::Null;
            self.receipt_page = Value::Null;
            self.receipt_back.clear();
            self.history_due = true;
            self.last_history = None;
            self.prepend = None;
            self.messages = self
                .selected
                .as_deref()
                .and_then(|id| self.caches.get(id))
                .map(ManagementCache::messages)
                .unwrap_or_default();
            self.follow = self
                .selected
                .as_deref()
                .is_some_and(|id| self.caches.get(id).is_none());
        }
        self.mode = Mode::Chat;
        cx.notify();
        self.refresh(cx);
    }
    fn refresh_attention(&mut self, cx: &mut Context<Self>) {
        if self.busy
            || self.polling
            || self.attention_polling
            || self
                .last_attention
                .is_some_and(|at| at.elapsed() < Duration::from_secs(3))
        {
            return;
        }
        self.attention_polling = true;
        let relay = self.relay.clone();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move { relay.request("attention", json!({})) })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                panel.attention_polling = false;
                panel.last_attention = Some(Instant::now());
                let previous = (panel.attention.counts(), panel.attention.target());
                if result
                    .as_ref()
                    .ok()
                    .is_none_or(|v| panel.attention.update(v).is_err())
                {
                    panel.attention.invalidate();
                }
                if previous != (panel.attention.counts(), panel.attention.target()) {
                    cx.emit(ManagementAttentionChanged);
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn apply_provider_snapshot(&mut self, value: Value) {
        if let Some(revision) = value["preferencesRevision"].as_u64() {
            if self
                .preferences
                .as_ref()
                .and_then(|p| p["revision"].as_u64())
                != Some(revision)
            {
                for row in &mut self.providers {
                    row["probe"] = json!({"status":"notTested","handshakeVerified":false});
                    row["handshakeVerified"] = json!(false);
                }
                self.preferences = None;
                self.error =
                    Some("Saved adapter settings changed. Reopen Settings before testing.".into());
                return;
            }
        }
        if let Some(rows) = value["items"].as_array() {
            self.providers = rows.clone();
        }
    }
    fn refresh_probe(&mut self, cx: &mut Context<Self>) -> bool {
        if self.mode != Mode::Settings
            || self.probe_polls >= 30
            || !self
                .providers
                .iter()
                .any(|p| p["probe"]["status"] == "checking")
            || self
                .last_probe_poll
                .is_some_and(|at| at.elapsed() < Duration::from_secs(2))
        {
            return false;
        }
        self.probe_polls += 1;
        self.last_probe_poll = Some(Instant::now());
        self.polling = true;
        let epoch = self.epoch;
        let relay = self.relay.clone();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move { relay.request("providers", json!({})) })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                panel.polling = false;
                if !panel.open || panel.mode != Mode::Settings || panel.epoch != epoch || panel.busy
                {
                    return;
                }
                if let Ok(value) = result {
                    panel.apply_provider_snapshot(value);
                    cx.notify();
                }
            });
        })
        .detach();
        true
    }
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if !self.open || self.busy || self.polling || self.attention_polling {
            return;
        }
        if self.refresh_probe(cx) {
            return;
        }
        let list = self.list_due
            || self
                .last_list
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(3));
        let history = self.history_due
            || self
                .last_history
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(2));
        let selected = self.selected.clone();
        let cache = selected
            .as_deref()
            .and_then(|id| self.caches.get(id))
            .cloned()
            .unwrap_or_default();
        let relay = self.relay.clone();
        let include = self.include_archived;
        let epoch = self.epoch;
        self.polling = true;
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    management_center::poll(&relay, selected, include, list, cache, history)
                })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                panel.polling = false;
                if !panel.open || panel.epoch != epoch || panel.busy {
                    return;
                }
                match result {
                    Ok(poll) => {
                        if let Some(items) = poll.sessions {
                            panel.sessions = items;
                            panel.last_list = Some(Instant::now());
                            panel.list_due = false;
                        }
                        if panel.selected != poll.session_id {
                            // The polling owner can choose a replacement when
                            // the selected session disappears from the list.
                            // Do not leave another session's archive visible.
                            if panel.mode == Mode::Receipts {
                                panel.mode = Mode::Chat;
                                panel.receipt_page = Value::Null;
                                panel.receipt_back.clear();
                            }
                            panel.selected = poll.session_id.clone();
                            if let Some(id) = panel.selected.clone() {
                                panel.ensure_local(&id, cx);
                            }
                            panel.messages.clear();
                            panel.follow = true;
                            panel.prepend = None;
                        }
                        if let (Some(id), Some(cache)) = (poll.session_id, poll.cache) {
                            let bottom = panel.local.get(&id).is_none_or(|local| {
                                f32::from(local.scroll.max_offset().y + local.scroll.offset().y)
                                    < 80.
                            });
                            let messages = cache.messages();
                            if messages != panel.messages && bottom {
                                panel.follow = true;
                            }
                            panel.messages = messages;
                            panel.caches.put(id, cache);
                        } else {
                            panel.messages.clear();
                        }
                        panel.view = poll.view.unwrap_or(Value::Null);
                        panel.history_due = poll.more;
                        if history {
                            panel.last_history = Some(Instant::now());
                        }
                        panel.fresh = true;
                        if panel.error.as_deref()
                            == Some("Host unavailable; cached history is read-only.")
                        {
                            panel.error = None;
                        }
                    }
                    Err(_) => {
                        panel.fresh = false;
                        panel.list_due = true;
                        panel.history_due = true;
                        panel.error = Some("Host unavailable; cached history is read-only.".into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn scope(&self) -> Option<ManagementScope> {
        if !self.fresh {
            return None;
        }
        ManagementScope::from_view(self.selected.as_deref()?, &self.view)
            .ok()
            .flatten()
    }
    fn request(
        &mut self,
        method: &'static str,
        payload: Value,
        complete: impl FnOnce(&mut Self, std::io::Result<Value>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.fresh = false;
        self.error = None;
        self.epoch = self.epoch.wrapping_add(1);
        let relay = self.relay.clone();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move { relay.request(method, payload) })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                panel.busy = false;
                if result.is_err() {
                    panel.error = Some(
                        "Request failed or outcome unknown. Inspect current state before retrying."
                            .into(),
                    );
                }
                complete(panel, result, cx);
                panel.list_due = true;
                panel.history_due = true;
                cx.notify();
                panel.refresh(cx);
            });
        })
        .detach();
        cx.notify();
    }
    fn scoped(
        &mut self,
        scope: ManagementScope,
        method: &'static str,
        payload: Value,
        cx: &mut Context<Self>,
    ) {
        if self.scope().as_ref() != Some(&scope) {
            return;
        }
        self.request(method, scope.payload(payload), |_, _, _| {}, cx);
    }
    fn open_form(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.mode = mode;
        self.probe_polls = 0;
        self.last_probe_poll = None;
        if mode == Mode::Create && self.creation.is_some() {
            cx.notify();
            return;
        }
        if mode == Mode::Create {
            self.title.update(cx, |input, cx| {
                input.set_query("New session", cx);
            });
        }
        self.busy = true;
        self.epoch = self.epoch.wrapping_add(1);
        self.fresh = false;
        self.error = None;
        let relay = self.relay.clone();
        cx.spawn(async move |owner, cx| {
            let result: std::io::Result<(Value, Vec<Value>)> = cx
                .background_spawn(async move {
                    let prefs = relay.request("preferences", json!({}))?;
                    let result = relay.request("providers", json!({}))?;
                    if result["preferencesRevision"].as_u64().is_some()
                        && result["preferencesRevision"] != prefs["revision"]
                    {
                        return Err(std::io::Error::other(
                            "Adapter settings changed during discovery",
                        ));
                    }
                    let items = result["items"]
                        .as_array()
                        .cloned()
                        .ok_or_else(|| std::io::Error::other("Invalid provider list"))?;
                    Ok((prefs, items))
                })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                panel.busy = false;
                match result {
                    Ok((prefs, providers)) => {
                        panel.provider = prefs["preferences"]["defaultProvider"]
                            .as_str()
                            .map(str::to_owned);
                        panel.mcp = prefs["preferences"]["mcpEnabled"] == true;
                        panel.mobile_access = prefs["preferences"]["mobileAccess"]
                            .as_str()
                            .unwrap_or("disabled")
                            .to_owned();
                        panel.history_search_enabled =
                            prefs["preferences"]["historySearchEnabled"] == true;
                        panel.preferences = Some(prefs);
                        panel.providers = providers;
                        panel.load_adapter(cx);
                    }
                    Err(_) => {
                        panel.preferences = None;
                        panel.error = Some("Management preferences unavailable.".into());
                    }
                }
                cx.notify();
                panel.refresh(cx);
            });
        })
        .detach();
        cx.notify();
    }
    fn load_adapter(&mut self, cx: &mut Context<Self>) {
        let value = self
            .provider
            .as_deref()
            .and_then(|id| {
                self.preferences
                    .as_ref()
                    .and_then(|p| p["preferences"]["adapterPaths"][id].as_str())
            })
            .unwrap_or_default()
            .to_owned();
        self.adapter.update(cx, |input, cx| {
            input.set_query(&value, cx);
        });
    }
    fn create(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if self.creation.is_none() {
            let Some(provider) = self.provider.clone() else {
                return;
            };
            let title = self.title.read(cx).query().trim().to_owned();
            if title.is_empty() || title.len() > 256 {
                return;
            }
            self.creation = Some(Creation {
                id: uuid::Uuid::new_v4().to_string(),
                title,
                provider,
                mcp: self.mcp,
            });
        }
        let entry = self.creation.clone().unwrap();
        let id = entry.id.clone();
        self.request("createSession",json!({"managementSessionId":id,"provider":entry.provider,"title":entry.title,"mcpEnabled":entry.mcp}),move|panel,result,cx|{
            if result.as_ref().is_ok_and(|r|r["record"]["id"]==id){panel.creation=None;panel.select(Some(id),cx);}
        },cx);
    }
    fn update_record(
        &mut self,
        record: Value,
        title: String,
        pinned: bool,
        archived: bool,
        cx: &mut Context<Self>,
    ) {
        if title.trim().is_empty() || title.len() > 256 {
            return;
        }
        self.request(
            "updateSession",
            json!({"managementSessionId":record["id"],"expectedRevision":record["revision"],
            "title":title,"pinned":pinned,"archived":archived}),
            |panel, result, _| {
                if result.is_ok() {
                    panel.mode = Mode::Chat;
                    panel.rename = None;
                }
            },
            cx,
        );
    }
    fn save_preferences(&mut self, cx: &mut Context<Self>) {
        let Some(snapshot) = self.preferences.as_ref() else {
            return;
        };
        let mut prefs = snapshot["preferences"].clone();
        prefs["defaultProvider"] = json!(self.provider);
        prefs["mcpEnabled"] = json!(self.mcp);
        prefs["mobileAccess"] = json!(self.mobile_access);
        prefs["historySearchEnabled"] = json!(self.history_search_enabled);
        if let Some(id) = self.provider.as_deref() {
            let path = self.adapter.read(cx).query().trim().to_owned();
            let Some(paths) = prefs["adapterPaths"].as_object_mut() else {
                return;
            };
            if path.is_empty() {
                paths.remove(id);
            } else {
                paths.insert(id.to_owned(), json!(path));
            }
        }
        self.request(
            "setPreferences",
            json!({"expectedRevision":snapshot["revision"],"preferences":prefs}),
            |panel, result, _| {
                if let Ok(snapshot) = result {
                    panel.preferences = Some(snapshot);
                    panel.mode = Mode::Chat;
                }
            },
            cx,
        );
    }
    fn send_prompt(&mut self, scope: ManagementScope, cx: &mut Context<Self>) {
        if self.busy
            || self.scope().as_ref() != Some(&scope)
            || self.view["live"]["phase"] != "ready"
        {
            return;
        }
        let Some(local) = self.local.get(&scope.session_id) else {
            return;
        };
        let draft = local.draft.clone();
        let prompt = draft.read(cx).query().to_owned();
        if local.unknown_prompt
            || draft.read(cx).composing()
            || prompt.trim().is_empty()
            || prompt.len() > 65536
        {
            return;
        }
        let id = scope.session_id.clone();
        self.request(
            "prompt",
            scope.payload(json!({"text":prompt})),
            move |panel, result, cx| {
                if result.as_ref().is_ok_and(|r| r["accepted"] == true) {
                    if draft.read(cx).query() == prompt && !draft.read(cx).composing() {
                        draft.update(cx, |input, cx| {
                            input.set_query("", cx);
                        });
                    }
                    if panel.selected.as_deref() == Some(id.as_str()) {
                        panel.follow = true;
                    }
                } else if let Some(local) = panel.local.get_mut(&id) {
                    local.unknown_prompt = true;
                }
            },
            cx,
        );
    }
    fn older(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        let Some(cache) = self.caches.get(&id) else {
            return;
        };
        let Some(before) = cache.before() else {
            return;
        };
        if self.busy || !cache.has_older || cache.local_limit {
            return;
        }
        let mut cache = cache.clone();
        let anchor = self
            .local
            .get(&id)
            .map(|l| (id.clone(), l.scroll.offset().y, l.scroll.max_offset().y));
        self.request(
            "sessionHistory",
            json!({"managementSessionId":id,"beforeSequence":before,"limit":64}),
            move |panel, result, _| {
                if let Ok(page) = result {
                    if cache.append_tail(&id, &page, Some(before)).is_ok() {
                        if panel.selected.as_deref() == Some(id.as_str()) {
                            panel.messages = cache.messages();
                            panel.prepend = anchor;
                            panel.follow = false;
                        }
                        panel.caches.put(id, cache);
                    } else {
                        panel.error = Some("Earlier history scope changed.".into());
                    }
                }
            },
            cx,
        );
    }

    fn session_list(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let query = self.search.read(cx).query().to_lowercase();
        let mut rows = div()
            .id("management-sessions")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_1();
        for item in &self.sessions {
            let r = &item["record"];
            let l = &item["live"];
            let id = field(r, "id");
            let title = field(r, "title");
            let provider = field(r, "provider");
            if !format!("{title} {provider}")
                .to_lowercase()
                .contains(&query)
            {
                continue;
            }
            let pending = l["pendingApprovals"].as_u64().unwrap_or(0);
            rows = rows.child(
                div()
                    .id(gpui::SharedString::from(format!("management-row-{id}")))
                    .rounded_md()
                    .p_2()
                    .cursor_pointer()
                    .bg(rgb(if self.selected.as_deref() == Some(id.as_str()) {
                        ELEVATED
                    } else {
                        PANEL
                    }))
                    .hover(|s| s.bg(rgb(ELEVATED)))
                    .flex()
                    .flex_col()
                    .child(div().truncate().child(format!(
                        "{}{}{}",
                        if r["pinned"] == true { "* " } else { "" },
                        title,
                        if pending > 0 {
                            format!(" ({pending} pending)")
                        } else {
                            String::new()
                        }
                    )))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(format!(
                        "{} - {}{}",
                        provider_label(&provider),
                        field(l, "phase"),
                        if r["archived"] == true {
                            " - archived"
                        } else {
                            ""
                        }
                    )))
                    .on_click(
                        cx.listener(move |panel, _, _, cx| panel.select(Some(id.clone()), cx)),
                    ),
            );
        }
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .flex_1()
            .p_2()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child("Sessions")
                    .child(
                        action(
                            "management-archived",
                            if self.include_archived {
                                "Hide archived"
                            } else {
                                "Archived"
                            },
                            !self.busy,
                        )
                        .on_click(cx.listener(|panel, _, _, cx| {
                            panel.include_archived = !panel.include_archived;
                            panel.list_due = true;
                            panel.epoch = panel.epoch.wrapping_add(1);
                            cx.notify();
                            panel.refresh(cx);
                        })),
                    ),
            )
            .child(self.search.clone())
            .child(rows)
            .into_any_element()
    }
    fn load_receipts(
        &mut self,
        before: Option<String>,
        exact: Option<String>,
        reset: bool,
        back: bool,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.mode != Mode::Receipts {
            return;
        }
        let Some(id) = self.selected.clone() else {
            return;
        };
        if exact
            .as_deref()
            .is_some_and(|v| !uuid::Uuid::parse_str(v).is_ok_and(|u| u.to_string() == v))
        {
            self.error = Some("Enter a complete Action ID.".into());
            cx.notify();
            return;
        }
        let mut payload = json!({"managementSessionId":id,"limit":16});
        if let Some(cursor) = before.as_ref() {
            payload["beforeActionId"] = json!(cursor);
        }
        if let Some(action) = exact.as_ref() {
            payload["actionId"] = json!(action);
        }
        self.request(
            "actionReceipts",
            payload,
            move |panel, result, _| {
                if !panel.open
                    || panel.mode != Mode::Receipts
                    || panel.selected.as_deref() != Some(id.as_str())
                {
                    return;
                }
                let Ok(page) = result else {
                    return;
                };
                let valid = page["managementSessionId"] == id
                    && page["items"].as_array().is_some_and(|items| {
                        let ids = items
                            .iter()
                            .filter_map(|r| r["actionId"].as_str())
                            .collect::<std::collections::HashSet<_>>();
                        items.len() <= 16
                            && ids.len() == items.len()
                            && ids.iter().all(|s| {
                                uuid::Uuid::parse_str(s).is_ok_and(|u| u.to_string() == *s)
                            })
                            && exact.as_ref().is_none_or(|action| {
                                items.len() <= 1
                                    && items
                                        .iter()
                                        .all(|r| r["actionId"].as_str() == Some(action.as_str()))
                            })
                            && (page["hasOlder"] != true
                                || (items
                                    .last()
                                    .is_some_and(|r| r["actionId"] == page["nextBeforeActionId"])
                                    && page["nextBeforeActionId"].as_str() != before.as_deref()))
                    });
                if !valid {
                    panel.error = Some("Invalid receipt archive scope.".into());
                    return;
                }
                if reset || exact.is_some() || page["cursorExpired"] == true {
                    panel.receipt_back.clear();
                } else if back {
                    panel.receipt_back.pop();
                } else if before.is_some() {
                    panel.receipt_back.push(panel.receipt_before.clone());
                }
                panel.receipt_before = before;
                panel.receipt_searching = exact.is_some();
                panel.receipt_page = page;
            },
            cx,
        );
    }
    fn open_receipts(&mut self, cx: &mut Context<Self>) {
        if !self.fresh || self.view["receiptArchiveVersion"] != 1 || self.busy {
            return;
        }
        self.mode = Mode::Receipts;
        self.receipt_page = Value::Null;
        self.receipt_before = None;
        self.receipt_back.clear();
        self.receipt_searching = false;
        self.receipt_query
            .update(cx, |input, cx| input.set_query("", cx));
        self.load_receipts(None, None, true, false, cx);
    }
    fn receipt_archive(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let next = self.receipt_page["nextBeforeActionId"]
            .as_str()
            .map(str::to_owned);
        let previous = self.receipt_back.last().cloned();
        let mut rows = div()
            .id("management-receipt-archive-rows")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2();
        if self.receipt_page["cursorExpired"] == true {
            rows = rows.child("Older records were pruned. Select Newest to reload.");
        } else if let Some(items) = self.receipt_page["items"].as_array() {
            if items.is_empty() {
                rows = rows.child("No saved receipt found in this session.");
            }
            for receipt in items {
                let task = if receipt["taskStatus"].is_string() {
                    format!(
                        "Native turn: {} (success not verified)",
                        field(receipt, "taskStatus")
                    )
                } else {
                    String::new()
                };
                rows = rows.child(
                    div()
                        .bg(rgb(ELEVATED))
                        .rounded_md()
                        .p_2()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(format!(
                            "{} - {}",
                            field(receipt, "actionKind"),
                            field(receipt, "status")
                        ))
                        .child(div().text_xs().child(format!(
                            "{}\n{}\n{}\n{}",
                            field(receipt, "actionId"),
                            field(receipt, "createdAt"),
                            field(receipt, "note"),
                            task
                        ))),
                );
            }
        }
        div()
            .p_2()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .child("Saved receipt history (read-only)")
            .child(self.receipt_query.clone())
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(
                        action("receipt-find", "Find", !self.busy).on_click(cx.listener(
                            |p, _, _, cx| {
                                let query = p.receipt_query.read(cx).query().trim().to_owned();
                                p.load_receipts(None, Some(query), true, false, cx);
                            },
                        )),
                    )
                    .child(action("receipt-newest", "Newest", !self.busy).on_click(
                        cx.listener(|p, _, _, cx| p.load_receipts(None, None, true, false, cx)),
                    ))
                    .child(
                        action(
                            "receipt-newer",
                            "Newer",
                            !self.busy && !self.receipt_searching && previous.is_some(),
                        )
                        .on_click(cx.listener(move |p, _, _, cx| {
                            if let Some(before) = previous.clone() {
                                p.load_receipts(before, None, false, true, cx);
                            }
                        })),
                    )
                    .child(
                        action(
                            "receipt-older",
                            "Older",
                            !self.busy
                                && !self.receipt_searching
                                && self.receipt_page["hasOlder"] == true
                                && next.is_some(),
                        )
                        .on_click(cx.listener(move |p, _, _, cx| {
                            if let Some(before) = next.clone() {
                                p.load_receipts(Some(before), None, false, false, cx);
                            }
                        })),
                    ),
            )
            .child(rows)
            .into_any_element()
    }
    fn form(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let mut form = div()
            .id("management-form")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2()
            .p_2();
        if self.mode == Mode::Rename {
            let record = self.rename.clone();
            return form
                .child("Rename session")
                .child(self.title.clone())
                .child(
                    action(
                        "management-save-name",
                        "Save",
                        !self.busy && record.is_some(),
                    )
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        if let Some(r) = record.clone() {
                            let title = panel.title.read(cx).query().to_owned();
                            panel.update_record(
                                r.clone(),
                                title,
                                r["pinned"] == true,
                                r["archived"] == true,
                                cx,
                            );
                        }
                    })),
                )
                .into_any_element();
        }
        let create = self.mode == Mode::Create;
        if create {
            form = form.child("New session");
            if let Some(entry) = &self.creation {
                return form
                    .child(format!(
                        "Creation pending: {} / {}. Retry uses the same ID.",
                        entry.title, entry.provider
                    ))
                    .child(
                        action("management-retry-create", "Retry", !self.busy)
                            .on_click(cx.listener(|panel, _, _, cx| panel.create(cx))),
                    )
                    .child(
                        action(
                            "management-discard-create",
                            "Discard pending creation",
                            !self.busy,
                        )
                        .on_click(cx.listener(|panel, _, _, cx| {
                            panel.creation = None;
                            panel.list_due = true;
                            panel.open_form(Mode::Create, cx);
                        })),
                    )
                    .into_any_element();
            }
            form = form.child(self.title.clone());
        } else {
            form = form.child("Default Agent and ACP adapter");
        }
        for provider in &self.providers {
            let id = field(provider, "provider");
            let selected = self.provider.as_deref() == Some(id.as_str());
            let label = format!(
                "{}{}",
                provider_label(&id),
                if provider["available"] == true {
                    ""
                } else {
                    " (adapter not found)"
                }
            );
            form = form.child(
                native_components::choice_button(
                    gpui::SharedString::from(format!("management-provider-{id}")),
                    label,
                    selected,
                    !self.busy,
                )
                .on_click(cx.listener(move |panel, _, _, cx| {
                    panel.provider = Some(id.clone());
                    panel.load_adapter(cx);
                    cx.notify();
                })),
            );
        }
        if !create {
            if let Some(provider) = self
                .providers
                .iter()
                .find(|p| p["provider"].as_str() == self.provider.as_deref())
            {
                if provider["available"] == false {
                    let discovery = &provider["discovery"];
                    form = form.child(div().text_xs().child(match discovery["status"].as_str() {
                        Some("cliOnly") => "CLI found, but its separate ACP adapter is missing.",
                        Some("configuredPathUnavailable") => "The saved ACP adapter path is unavailable. Correct it or clear it to use PATH.",
                        _ => "ACP adapter not found. Install it separately or enter an existing adapter path.",
                    }));
                    if let Some(package) = discovery["adapterPackage"].as_str() {
                        form = form.child(div().text_xs().child(format!(
                            "ACP package: {package}. Install separately, then refresh or save its absolute adapter path."
                        )));
                    }
                }
                let probe = &provider["probe"];
                if probe.is_object() {
                    let status = field(probe, "status");
                    let stored_path = self
                        .provider
                        .as_deref()
                        .and_then(|id| {
                            self.preferences
                                .as_ref()
                                .and_then(|p| p["preferences"]["adapterPaths"][id].as_str())
                        })
                        .unwrap_or("");
                    let same = self.adapter.read(cx).query().trim() == stored_path;
                    form = form.child(format!("ACP initialize: {status}"));
                    if probe["shutdownOutcome"].is_string() {
                        form = form.child(format!(
                            "Adapter exit: {}",
                            adapter_exit_label(&probe["shutdownOutcome"])
                        ));
                    }
                    if probe["handshakeVerified"] == true {
                        form = form.child(format!(
                            "Protocol {} - Resume: {}",
                            probe["protocolVersion"],
                            if probe["loadSession"] == true {
                                "supported"
                            } else {
                                "not advertised"
                            }
                        ));
                    }
                    if probe["handshakeVerified"] == true {
                        form = form.child(format!(
                            "MCP HTTP: {} - SSE: {}",
                            if probe["mcpHttp"] == true {
                                "supported"
                            } else {
                                "not advertised"
                            },
                            if probe["mcpSse"] == true {
                                "supported"
                            } else {
                                "not advertised"
                            }
                        ));
                    }
                    if let Some(at) = probe["checkedAt"].as_str() {
                        form = form.child(format!("Last checked: {at}"));
                    }
                    if let Some(code) = probe["remoteCode"].as_i64() {
                        form = form.child(format!("Adapter error code: {code}"));
                    }
                    form=form.child(div().text_xs().child("Tests saved adapter only; login, conversation creation and prompt are not verified."));
                    if !same {
                        form = form.child("Save adapter path before testing.");
                    }
                    form = form.child(
                        div()
                            .flex()
                            .gap_1()
                            .child(
                                action(
                                    "management-probe-provider",
                                    "Test ACP connection",
                                    !self.busy
                                        && same
                                        && status != "checking"
                                        && provider["available"] == true
                                        && self.preferences.is_some(),
                                )
                                .on_click(cx.listener(
                                    |panel, _, _, cx| {
                                        let Some(provider) = panel.provider.clone() else {
                                            return;
                                        };
                                        let Some(revision) = panel
                                            .preferences
                                            .as_ref()
                                            .and_then(|p| p["revision"].as_u64())
                                        else {
                                            return;
                                        };
                                        panel.request(
                                        "probeProvider",
                                        json!({"provider":provider,"expectedRevision":revision}),
                                        move |panel, result, _| {
                                            if let Ok(probe) = result {
                                                if let Some(row) =
                                                    panel.providers.iter_mut().find(|p| {
                                                        p["provider"].as_str()
                                                            == Some(provider.as_str())
                                                    })
                                                {
                                                    row["probe"] = probe;
                                                }
                                                panel.probe_polls=0;
                                                panel.last_probe_poll=None;
                                            }
                                        },
                                        cx,
                                    );
                                    },
                                )),
                            )
                            .child(
                                action(
                                    "management-probe-refresh",
                                    "Refresh test result",
                                    !self.busy,
                                )
                                .on_click(cx.listener(
                                    |panel, _, _, cx| {
                                        panel.request(
                                            "providers",
                                            json!({}),
                                            |panel, result, _| {
                                                if let Ok(value) = result {
                                                    panel.apply_provider_snapshot(value);
                                                    panel.probe_polls = 0;
                                                    panel.last_probe_poll = None;
                                                }
                                            },
                                            cx,
                                        );
                                    },
                                )),
                            ),
                    );
                }
            }
            form =
                form.child("Local ACP adapter path (optional)")
                    .child(self.adapter.clone())
                    .child("Paired mobile management access")
                    .child(
                        div().text_xs().text_color(rgb(MUTED)).child(
                            "Applies to authenticated paired or relay devices on this Host.",
                        ),
                    );
            form = form.child(action("management-history-search", if self.history_search_enabled {"Agent history search: On"} else {"Agent history search: Off"}, !self.busy)
                .on_click(cx.listener(|panel,_,_,cx|{panel.history_search_enabled=!panel.history_search_enabled;cx.notify();})))
                .child(div().text_xs().text_color(rgb(MUTED)).child("When enabled, matching historical user-message titles and session IDs may be sent to the management Agent."));
            for (mode, label) in [
                ("disabled", "Disabled"),
                ("readOnly", "Read only"),
                ("control", "Conversation control"),
                ("review", "Control and approve actions"),
            ] {
                form = form.child(
                    native_components::choice_button(
                        gpui::SharedString::from(format!("management-mobile-{mode}")),
                        label,
                        self.mobile_access == mode,
                        !self.busy,
                    )
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        panel.mobile_access = mode.to_owned();
                        cx.notify();
                    })),
                );
            }
        }
        form.child(
            action(
                "management-toggle-mcp",
                if self.mcp {
                    "Management MCP: On"
                } else {
                    "Management MCP: Off"
                },
                !self.busy,
            )
            .on_click(cx.listener(|panel, _, _, cx| {
                panel.mcp = !panel.mcp;
                cx.notify();
            })),
        )
        .child(
            action(
                "management-submit-form",
                if create { "Create" } else { "Save" },
                !self.busy && self.preferences.is_some() && (!create || self.provider.is_some()),
            )
            .on_click(cx.listener(move |panel, _, _, cx| {
                if create {
                    panel.create(cx)
                } else {
                    panel.save_preferences(cx)
                }
            })),
        )
        .into_any_element()
    }
    fn reviews(&self, scope: &ManagementScope, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let mut cards = vec![];
        let live = &self.view["live"];
        if let Some(actions) = live["actions"].as_array() {
            for item in actions.iter().rev() {
                let id = field(item, "actionId");
                let turn = field(item, "turnId");
                let status = field(item, "status");
                let known = matches!(
                    item["action"]["kind"].as_str(),
                    Some("settings" | "openTerminal" | "resumeSession" | "agentMessage")
                );
                let details = review_text(&item["action"]);
                let can_approve = known && details.is_some();
                let mut card = div()
                    .rounded_md()
                    .bg(rgb(ELEVATED))
                    .p_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(format!("Management action: {status}"))
                    .child(div().text_xs().child(
                        details.unwrap_or_else(|| "Incomplete review; do not approve.".into()),
                    ));
                if !item["result"].is_null() {
                    card = card.child(
                        div().text_xs().child(
                            review_text(&item["result"])
                                .unwrap_or_else(|| "Receipt exceeds display limit.".into()),
                        ),
                    );
                }
                if status == "pendingApproval" {
                    let mut buttons = div().flex().gap_1();
                    for approve in [false, true] {
                        let scope = scope.clone();
                        let id = id.clone();
                        let turn = turn.clone();
                        buttons = buttons.child(
                            action(
                                gpui::SharedString::from(format!(
                                    "management-decision-{id}-{approve}"
                                )),
                                if approve { "Approve" } else { "Decline" },
                                !self.busy && (!approve || can_approve),
                            )
                            .on_click(cx.listener(
                                move |panel, _, _, cx| {
                                    panel.scoped(
                                        scope.clone(),
                                        "actionDecision",
                                        json!({"turnId":turn,"actionId":id,"approved":approve}),
                                        cx,
                                    )
                                },
                            )),
                        );
                    }
                    card = card.child(buttons);
                }
                cards.push(card.into_any_element());
            }
        }
        if let (Some(turn), Some(permissions)) =
            (live["turnId"].as_str(), live["permissions"].as_array())
        {
            for item in permissions {
                let params = &item["params"];
                let key = field(item, "key");
                let review = &item["review"];
                let details = review_text(&review["toolCall"]);
                let complete = details.is_some() && review["reason"] == "ready";
                let enabled = !self.busy && item["submitted"] != true;
                let mut card =
                    div()
                        .rounded_md()
                        .bg(rgb(ELEVATED))
                        .p_2()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child("Agent permission")
                        .child(div().text_xs().child(details.unwrap_or_else(|| {
                            "Incomplete request; cancel this permission.".into()
                        })));
                if review["source"] == "sameTurnToolUpdate" {
                    card = card.child("Details matched to this turn's tool call.");
                }
                if !complete {
                    card = card.child("Incomplete or changed review. Cancel this permission.");
                }
                card = card.child("Only one-time decisions are available.");
                if let Some(options) = params["options"].as_array() {
                    for option in options {
                        let option_id = field(option, "optionId");
                        let label =
                            format!("{} ({})", field(option, "name"), field(option, "kind"));
                        let scope = scope.clone();
                        let turn = turn.to_owned();
                        let key = key.clone();
                        card = card.child(
                            action(
                                gpui::SharedString::from(format!(
                                    "management-permission-{key}-{option_id}"
                                )),
                                label,
                                enabled
                                    && complete
                                    && matches!(
                                        option["kind"].as_str(),
                                        Some("allow_once" | "reject_once")
                                    )
                                    && review["selectableOptionIds"].as_array().is_some_and(
                                        |ids| {
                                            ids.iter()
                                                .any(|id| id.as_str() == Some(option_id.as_str()))
                                        },
                                    ),
                            )
                            .on_click(cx.listener(
                                move |panel, _, _, cx| {
                                    panel.scoped(
                                    scope.clone(),
                                    "permission",
                                    json!({"turnId":turn,"permissionKey":key,"optionId":option_id}),
                                    cx,
                                )
                                },
                            )),
                        );
                    }
                }
                let scope = scope.clone();
                let turn = turn.to_owned();
                card = card.child(
                    action(
                        gpui::SharedString::from(format!("management-permission-cancel-{key}")),
                        "Cancel permission",
                        enabled,
                    )
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        panel.scoped(
                            scope.clone(),
                            "permission",
                            json!({"turnId":turn,"permissionKey":key,"optionId":null}),
                            cx,
                        )
                    })),
                );
                cards.push(card.into_any_element());
            }
        }
        cards
    }
    fn chat(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let Some(id) = self.selected.as_ref() else {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child("Create a management session to get started.")
                .into_any_element();
        };
        let record = self
            .view
            .get("record")
            .cloned()
            .or_else(|| {
                self.sessions
                    .iter()
                    .find(|r| r["record"]["id"].as_str() == Some(id.as_str()))
                    .map(|r| r["record"].clone())
            })
            .unwrap_or(Value::Null);
        let live = &self.view["live"];
        let phase = live["phase"].as_str().unwrap_or("loading");
        let enabled = self.fresh && !self.busy;
        let archived = record["archived"] == true;
        let scope = self.scope();
        let mut header =
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(div().flex_1().min_w_0().truncate().child(format!(
                    "{} - {} - {phase}",
                    field(&record, "title"),
                    provider_label(&field(&record, "provider"))
                )));
        if phase_active(phase) {
            if let Some(scope) = scope.clone() {
                header = header.child(
                    action(
                        "management-stop",
                        if phase == "stopping" {
                            "Stopping…"
                        } else {
                            "Stop"
                        },
                        enabled && phase != "stopping",
                    )
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        panel.scoped(scope.clone(), "stop", json!({}), cx)
                    })),
                );
            }
        } else {
            let target = id.clone();
            let can_start = enabled
                && !archived
                && self.view["recoveryRequired"] != true
                && (record["launchAttempted"] != true || self.view["canResume"] == true);
            header = header.child(
                action(
                    "management-start",
                    if record["nativeSessionId"].is_string() {
                        "Resume"
                    } else {
                        "Start"
                    },
                    can_start,
                )
                .on_click(cx.listener(move |panel, _, _, cx| {
                    if panel.selected.as_deref() == Some(target.as_str()) && panel.fresh {
                        panel.request(
                            "startSession",
                            json!({"managementSessionId":target}),
                            |_, _, _| {},
                            cx,
                        );
                    }
                })),
            );
        }
        let rename = record.clone();
        let pin = record.clone();
        let archive = record.clone();
        let toolbar = div()
            .flex()
            .gap_1()
            .child(
                action("management-rename", "Rename", enabled && !record.is_null()).on_click(
                    cx.listener(move |panel, _, _, cx| {
                        panel.rename = Some(rename.clone());
                        panel.title.update(cx, |input, cx| {
                            input.set_query(rename["title"].as_str().unwrap_or_default(), cx);
                        });
                        panel.mode = Mode::Rename;
                        cx.notify();
                    }),
                ),
            )
            .child(
                action(
                    "management-pin",
                    if record["pinned"] == true {
                        "Unpin"
                    } else {
                        "Pin"
                    },
                    enabled && !record.is_null(),
                )
                .on_click(cx.listener(move |panel, _, _, cx| {
                    panel.update_record(
                        pin.clone(),
                        field(&pin, "title"),
                        pin["pinned"] != true,
                        pin["archived"] == true,
                        cx,
                    )
                })),
            )
            .child(
                action(
                    "management-archive",
                    if archived { "Restore" } else { "Archive" },
                    enabled && !phase_active(phase) && !record.is_null(),
                )
                .on_click(cx.listener(move |panel, _, _, cx| {
                    panel.update_record(
                        archive.clone(),
                        field(&archive, "title"),
                        archive["pinned"] == true,
                        archive["archived"] != true,
                        cx,
                    )
                })),
            );
        let Some(local) = self.local.get(id) else {
            return div().child(header).child(toolbar).into_any_element();
        };
        let cache = self.caches.get(id);
        let mut messages = div()
            .id(gpui::SharedString::from(format!("management-chat-{id}")))
            .track_scroll(&local.scroll)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2()
            .p_2();
        if cache.is_some_and(|c| c.has_older && !c.local_limit) {
            messages = messages.child(
                action("management-older", "Load earlier messages", enabled)
                    .on_click(cx.listener(|panel, _, _, cx| panel.older(cx))),
            );
        }
        if cache.is_some_and(|c| c.gap || c.pruned || c.local_limit) {
            messages = messages.child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child("Earlier history is unavailable or limited by retention."),
            );
        }
        for message in &self.messages {
            messages = messages.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_2()
                    .rounded_md()
                    .bg(rgb(if message.kind == "You" {
                        ELEVATED
                    } else {
                        PANEL
                    }))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(message.kind))
                    .child(div().text_sm().child(message.text.clone())),
            );
        }
        if let Some(scope) = scope.as_ref() {
            messages = messages.children(self.reviews(scope, cx));
        }
        if self.view["receiptArchiveVersion"] == 1 {
            messages = messages.child(
                action(
                    "management-receipt-history",
                    "Browse receipt history",
                    enabled,
                )
                .on_click(cx.listener(|p, _, _, cx| p.open_receipts(cx))),
            );
        }
        if let Some(saved) = self.view["recentActionReceipts"].as_array() {
            let recent = saved
                .iter()
                .filter(|receipt| {
                    receipt["taskStatus"].is_string()
                        || !live["actions"].as_array().is_some_and(|rows| {
                            rows.iter().any(|row| {
                                row["actionId"] == receipt["actionId"]
                                    && row["status"] == receipt["status"]
                            })
                        })
                })
                .take(16)
                .collect::<Vec<_>>();
            if !recent.is_empty() {
                messages = messages.child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child("Saved action receipts"),
                );
                for receipt in recent {
                    let task_note = match receipt["taskStatus"].as_str() {
                        Some("startObserved") => "Matching native turn started; end not confirmed.",
                        Some("turnEnded") => {
                            "Matching native turn ended; work success is not verified."
                        }
                        Some("interrupted") => "Matching native turn was interrupted.",
                        Some("notObserved") => "Agent turn not verified.",
                        _ => "",
                    };
                    messages = messages.child(
                        div()
                            .rounded_md()
                            .bg(rgb(ELEVATED))
                            .p_2()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(format!(
                                "{} - {}",
                                field(receipt, "actionKind"),
                                field(receipt, "status")
                            ))
                            .child(div().text_xs().child(format!(
                                "{}\n{}\n{}\n{}",
                                field(receipt, "updatedAt"),
                                field(receipt, "actionId"),
                                field(receipt, "note"),
                                task_note
                            ))),
                    );
                }
            }
        }
        let mut composer = div()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .border_t_1()
            .border_color(rgb(BORDER));
        if local.unknown_prompt {
            let target = id.clone();
            composer = composer
                .child("Previous prompt outcome unknown. Inspect before retrying.")
                .child(
                    action("management-dismiss-unknown", "Dismiss warning", enabled).on_click(
                        cx.listener(move |panel, _, _, cx| {
                            if let Some(local) = panel.local.get_mut(&target) {
                                local.unknown_prompt = false;
                            }
                            cx.notify();
                        }),
                    ),
                );
        }
        if !archived {
            composer = composer.child(local.draft.clone());
            if let Some(scope) = scope {
                if matches!(phase, "running" | "queued") {
                    let turn = field(live, "turnId");
                    composer = composer.child(
                        action(
                            "management-cancel",
                            "Cancel turn",
                            enabled && !turn.is_empty(),
                        )
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            panel.scoped(scope.clone(), "cancel", json!({"turnId":turn}), cx)
                        })),
                    );
                } else {
                    composer =
                        composer.child(
                            action(
                                "management-send",
                                "Send",
                                enabled
                                    && phase == "ready"
                                    && !local.unknown_prompt
                                    && !local.draft.read(cx).query().trim().is_empty(),
                            )
                            .on_click(cx.listener(
                                move |panel, _, _, cx| panel.send_prompt(scope.clone(), cx),
                            )),
                        );
                }
            }
        }
        let mut chat = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .child(header)
            .child(toolbar);
        if self.view["recoveryRequired"] == true {
            chat = chat.child(
                div()
                    .text_xs()
                    .child("Original creation outcome is unknown. Create a separate session."),
            );
        }
        if record["nativeSessionId"].is_string()
            && !phase_active(phase)
            && !archived
            && self.view["canResume"] == false
        {
            chat = chat.child(
                div()
                    .text_xs()
                    .child("Adapter cannot resume the original conversation."),
            );
        }
        if phase == "stopping" {
            chat = chat.child(
                div()
                    .text_xs()
                    .child("Closing adapter and preserving the original conversation…"),
            );
        }
        if !phase_active(phase)
            && live["shutdownOutcome"].is_string()
            && live["shutdownOutcome"] != "graceful"
        {
            chat = chat.child(div().text_xs().child(format!(
                "Adapter exit was not confirmed graceful: {}. Native history may be incomplete; Resume uses the original session only.",
                adapter_exit_label(&live["shutdownOutcome"])
            )));
        }
        if phase == "failed"
            && record["nativeSessionId"].is_string()
            && self.view["canResume"] == true
        {
            chat = chat.child(div().text_xs().child(
                if live["failureStage"] == "sessionLoad" {
                    "Original session could not be loaded. Saved history is retained; Resume retries only that conversation."
                } else {
                    "The original session is retained. Resume retries only that conversation."
                }
            ));
        }
        if let Some(error) = live["error"].as_str() {
            chat = chat.child(div().text_xs().child(error.to_owned()));
        }
        if live["historyError"] == true {
            let target = id.clone();
            chat = chat.child(
                action(
                    "management-flush",
                    "Unsaved history - retry save",
                    enabled && !phase_active(phase),
                )
                .on_click(cx.listener(move |panel, _, _, cx| {
                    panel.request(
                        "flushHistory",
                        json!({"managementSessionId":target}),
                        |_, _, _| {},
                        cx,
                    )
                })),
            );
        }
        chat.child(messages).child(composer).into_any_element()
    }
}
impl Render for NativeManagementPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open {
            return div().hidden().into_any_element();
        }
        let viewport = window.viewport_size();
        let w = (if self.expanded { 900.0_f32 } else { 400.0 })
            .min((f32::from(viewport.width) - 16.).max(1.));
        let h = (if self.expanded { 760.0_f32 } else { 520.0 })
            .min((f32::from(viewport.height) - STATUS_BAR_HEIGHT - 20.).max(1.));
        let mut panel = div()
            .id("native-management-panel")
            .absolute()
            .right(px(8.))
            .bottom(px(STATUS_BAR_HEIGHT + 8.))
            .key_context("AleraManagementAgent")
            .w(px(w))
            .h(px(h))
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
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Management Agent"),
                    )
                    .child(
                        action("management-refresh", "Refresh", !self.busy).on_click(cx.listener(
                            |panel, _, _, cx| {
                                panel.list_due = true;
                                panel.history_due = true;
                                panel.refresh(cx);
                            },
                        )),
                    )
                    .child(
                        action("management-new", "+", !self.busy).on_click(
                            cx.listener(|panel, _, _, cx| panel.open_form(Mode::Create, cx)),
                        ),
                    )
                    .child(
                        action("management-settings", "Settings", !self.busy).on_click(
                            cx.listener(|panel, _, _, cx| panel.open_form(Mode::Settings, cx)),
                        ),
                    )
                    .child(
                        action(
                            "management-expand",
                            if self.expanded { "Compact" } else { "Expand" },
                            true,
                        )
                        .on_click(cx.listener(|panel, _, _, cx| {
                            panel.expanded = !panel.expanded;
                            cx.notify();
                        })),
                    )
                    .child(
                        action("management-close", "Close", true)
                            .on_click(cx.listener(|panel, _, _, cx| panel.toggle(cx))),
                    ),
            );
        if self.busy {
            panel = panel.child(div().text_xs().px_2().child("Request in progress..."));
        }
        if let Some(error) = &self.error {
            panel = panel.child(
                div()
                    .text_xs()
                    .px_2()
                    .text_color(rgb(0xe38383))
                    .child(error.clone()),
            );
        }
        if self.mode == Mode::Receipts {
            return panel
                .child(
                    action("management-receipt-back", "Back to conversation", true).on_click(
                        cx.listener(|p, _, _, cx| {
                            p.mode = Mode::Chat;
                            p.receipt_page = Value::Null;
                            p.receipt_back.clear();
                            cx.notify();
                        }),
                    ),
                )
                .child(self.receipt_archive(cx))
                .into_any_element();
        }
        if matches!(self.mode, Mode::Create | Mode::Rename | Mode::Settings) {
            return panel
                .child(
                    action("management-form-back", "Back to conversation", true).on_click(
                        cx.listener(|panel, _, _, cx| {
                            panel.mode = Mode::Chat;
                            cx.notify();
                        }),
                    ),
                )
                .child(self.form(cx))
                .into_any_element();
        }
        if self.mode == Mode::Chat || self.expanded && w >= 680. {
            if self.follow {
                self.follow = false;
                if let Some(scroll) = self
                    .selected
                    .as_deref()
                    .and_then(|id| self.local.get(id))
                    .map(|l| l.scroll.clone())
                {
                    window.defer(cx, move |_, _| {
                        scroll.set_offset(gpui::point(px(0.), -scroll.max_offset().y))
                    });
                }
            }
            if let Some((id, offset, max)) = self.prepend.take() {
                if let Some(scroll) = self
                    .local
                    .get(&id)
                    .map(|l| l.scroll.clone())
                    .filter(|_| self.selected.as_deref() == Some(id.as_str()))
                {
                    window.defer(cx, move |_, _| {
                        scroll.set_offset(gpui::point(px(0.), offset + max - scroll.max_offset().y))
                    });
                }
            }
        }
        if self.expanded && w >= 680. {
            panel = panel.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .w(px(225.))
                            .min_h_0()
                            .flex_shrink_0()
                            .border_r_1()
                            .border_color(rgb(BORDER))
                            .flex()
                            .flex_col()
                            .child(self.session_list(cx)),
                    )
                    .child(self.chat(cx)),
            );
        } else {
            let label = if self.mode == Mode::Sessions {
                "Back to conversation".into()
            } else {
                self.sessions
                    .iter()
                    .find(|row| row["record"]["id"].as_str() == self.selected.as_deref())
                    .map(|row| format!("{} v", field(&row["record"], "title")))
                    .unwrap_or_else(|| "Choose session".into())
            };
            panel = panel
                .child(
                    action("management-picker", label, true).on_click(cx.listener(
                        |panel, _, _, cx| {
                            panel.mode = if panel.mode == Mode::Sessions {
                                Mode::Chat
                            } else {
                                Mode::Sessions
                            };
                            cx.notify();
                        },
                    )),
                )
                .child(if self.mode == Mode::Sessions {
                    self.session_list(cx)
                } else {
                    self.chat(cx)
                });
        }
        panel.into_any_element()
    }
}
impl Workbench {
    pub(super) fn ensure_management_panel(&mut self, cx: &mut Context<Self>) {
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.management_panel = None;
            return;
        };
        if self
            .management_panel
            .as_ref()
            .is_none_or(|panel| !bridge.owns_management_relay(&panel.read(cx).relay))
        {
            let panel = cx.new(|cx| NativeManagementPanel::new(bridge.management_relay(), cx));
            cx.subscribe(&panel, |_, _, _: &ManagementAttentionChanged, cx| {
                cx.notify()
            })
            .detach();
            self.management_panel = Some(panel);
        }
    }
    pub(super) fn render_management_entry(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (pending, unread) = self
            .management_panel
            .as_ref()
            .map(|panel| panel.read(cx).attention.counts())
            .unwrap_or_default();
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                icon_button(
                    "native-management-agent-dock",
                    UiIcon::Bot,
                    "Management Agent",
                    false,
                )
                .on_click(cx.listener(|view, _, _, cx| view.toggle_management_panel(cx))),
            )
            .when(pending > 0, |d| {
                d.child(div().text_xs().child(format!("P{pending}")))
            })
            .when(unread > 0, |d| {
                d.child(div().text_xs().child(format!("R{unread}")))
            })
            .into_any_element()
    }
    pub(super) fn toggle_management_panel(&mut self, cx: &mut Context<Self>) {
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.model
                .set_status("Management Agent requires a running Runtime Host".to_owned());
            cx.notify();
            return;
        };
        let _ = bridge;
        self.ensure_management_panel(cx);
        if let Some(panel) = &self.management_panel {
            panel.update(cx, |panel, cx| panel.toggle(cx));
        }
        cx.notify();
    }
}
