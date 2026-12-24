//! App-global native ACP management panel. Host owns all processes and grants.
use super::*;
use alera_gpui_desktop::management_center::{
    self, ManagementAttention, ManagementCache, ManagementCaches, ManagementHistoryRow,
    ManagementMessage, ManagementScope,
};
use alera_gpui_desktop::management_markdown::{
    self, Block as MarkdownBlock, Inline as MarkdownInline,
};
use alera_gpui_desktop::management_runtime_bridge::ManagementRelay;
use alera_gpui_desktop::native_i18n::{management_template, management_tr};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    hash::{Hash, Hasher},
};
mod agent_picker;
mod bots;
use bots::{bot_text, BotWorktreeNavigation, NativeBots};
mod center_tabs;
pub(crate) use center_tabs::CenterBotTabs;
use center_tabs::BotChatEvent;
#[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
mod center_smoke;
#[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
mod chat_smoke;
#[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
mod chat_features_smoke;
#[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
mod chat_host_smoke;
mod chat_activity;
mod chat_branch;
mod chat_completion;
mod chat_content;
mod chat_files;
mod chat_find;
pub(super) use chat_find::{bind_chat_keys, ShowChatFind};
mod chat_queue;
mod chat_sending;
mod chat_strings;
mod composer_tray;
mod composer_view;
mod markdown_view;
mod message_actions;
mod message_rail;
mod panel_view;
mod prompt_queue;
mod session_views;
mod text_reveal;
mod tool_details;
mod tool_lines;
mod transcript_rows;
mod transcript_view;
use chat_strings::{chat_template, chat_text};


pub(super) fn bots_label(locale: UiLocale) -> String {
    bot_text(locale, "Bots")
}
#[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
#[path = "native_management_agent_smoke.rs"]
mod smoke;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Chat,
    Sessions,
    Bots,
    Create,
    Rename,
    Settings,
    Receipts,
}
struct LocalSession {
    draft: Entity<QuickOpenInput>,
    history_list: gpui::ListState,
    history_rows: Vec<ManagementHistoryRow>,
    history_revision: Option<u64>,
    history_locale: Option<UiLocale>,
    history_tool_rows: HashMap<String, usize>,
    history_code_rows: HashMap<u64, Vec<usize>>,
    history_dirty: BTreeSet<usize>,
    #[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
    history_rebuilds: usize,
    #[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
    history_remeasure_calls: usize,
    unknown_prompt: bool,
    expanded_tools: std::collections::HashSet<String>,
    expanded_tool_groups: std::collections::HashSet<String>,
    chat: chat_sending::ChatState,
}
impl LocalSession {
    fn dirty_tool(&mut self, key: &str) {
        if let Some(&row) = self.history_tool_rows.get(key) {
            self.history_dirty.insert(row);
        }
    }
    fn expand_group(&mut self, group: &str) {
        if self.expanded_tool_groups.len() >= 256 && !self.expanded_tool_groups.contains(group) {
            self.dirty_all_tools();
            self.expanded_tool_groups.clear();
        }
        self.expanded_tool_groups.insert(group.to_owned());
    }
    fn dirty_all_tools(&mut self) {
        self.history_dirty
            .extend(self.history_tool_rows.values().copied());
    }
    fn dirty_code(&mut self, text: &str) {
        if let Some(rows) = self.history_code_rows.get(&history_hash(text)) {
            self.history_dirty.extend(rows.iter().copied());
        }
    }
    fn remeasure_history(&mut self, range: std::ops::Range<usize>) {
        if range.is_empty() {
            return;
        }
        self.history_list.remeasure_items(range);
        #[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
        {
            self.history_remeasure_calls += 1;
        }
    }
}
fn history_hash<T: Hash + ?Sized>(value: &T) -> u64 {
    let mut state = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut state);
    state.finish()
}
#[derive(Clone)]
struct Creation {
    id: String,
    title: String,
    provider: String,
    mcp: bool,
}
struct PendingSend {
    session: String,
    generation: String,
    started: Instant,
}
pub(super) struct NativeManagementPanel {
    bots: NativeBots,
    locale: UiLocale,
    relay: ManagementRelay,
    attention: ManagementAttention,
    attention_polling: bool,
    last_attention: Option<Instant>,
    open: bool,
    /// A page of the main work area, which shows one chat and nothing else.
    center: bool,
    /// Chats open in the main work area. They never get a second composer here.
    elsewhere: std::collections::HashSet<String>,
    center_chat: Option<String>,
    drag_generation: u64,
    expanded: bool,
    mode: Mode,
    busy: bool,
    polling: bool,
    exact_bot_selection: bool,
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
    history_footer_content: u64,
    caches: ManagementCaches,
    messages: std::sync::Arc<Vec<ManagementMessage>>,
    history_revision: u64,
    // Value flag records whether optional grammar work is complete.
    markdown: HashMap<String, (Vec<MarkdownBlock>, bool)>,
    markdown_highlighting: bool,
    markdown_pending: bool,
    /// Layout of the part of the growing answer that is shown so far.
    partial_answer: Option<(String, Vec<MarkdownBlock>)>,
    revealing: bool,
    /// When the Host reported the running turn's duration, and for which turn.
    turn_clock: Option<(Instant, u64, String)>,
    /// Paces the busy dots while no turn duration is known.
    pulse: Instant,
    focus_new_draft: Option<String>,
    /// The selected chat whose Agent should get ready before a message is sent.
    warm_start_due: Option<String>,
    warm_started: Option<String>,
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
    mcp_auto_approve: bool,
    mobile_access: String,
    history_search_enabled: bool,
    creation: Option<Creation>,
    pending_send: Option<PendingSend>,
    config_menu: bool,
    quick_agent_choices: Option<Vec<String>>,
    missing_adapters: Vec<alera_gpui_desktop::management_bot_chats::MissingAdapter>,
    copied_adapter: Option<String>,
    session_options_open: bool,
    rename: Option<Value>,
    error: Option<String>,
    sync_warning: Option<&'static str>,
    last_sync_failure: Option<Instant>,
    follow: bool,
    find: Option<chat_find::ChatFind>,
    /// Keyboard focus of the transcript itself.
    chat_focus: gpui::FocusHandle,
    detail_loading: bool,
    /// The message that is about to be taken back.
    confirm_edit: Option<String>,
    files: chat_completion::WorktreeFiles,
    completion_choice: chat_completion::CompletionChoice,
    completion_scroll: gpui::ScrollHandle,
    #[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
    smoke_rendered: Option<std::cell::RefCell<Vec<usize>>>,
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
fn tool_status(status: Option<&str>) -> &str {
    match status {
        Some("pending") => "Queued",
        Some("in_progress") => "Running",
        Some("completed") => "Completed",
        Some("failed") => "Failed",
        Some("cancelled") => "Cancelled",
        Some(other) => other,
        None => "Status not reported",
    }
}
fn phase_label(phase: &str) -> &str {
    match phase {
        "starting" => "Starting",
        "ready" => "Ready",
        "queued" => "Queued",
        "running" => "Working",
        "cancelling" => "Cancelling",
        "stopping" => "Stopping",
        "stopped" => "Idle",
        "failed" => "Failed",
        _ => "Loading",
    }
}
fn provider_label(provider: &str) -> &str {
    match provider {
        "claude" => "Claude Code",
        "codex" => "Codex",
        "agy" => "Antigravity",
        "devin" => "Devin",
        "grok" => "Grok",
        "pi" => "Pi Agent",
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
fn localized_action(
    locale: UiLocale,
    id: impl Into<gpui::ElementId>,
    label: impl Into<gpui::SharedString>,
    enabled: bool,
) -> gpui_kit::component::button::Button {
    let label: gpui::SharedString = label.into();
    action(id, management_tr(locale, label.as_ref()), enabled)
}
fn review_text(value: &Value) -> Option<String> {
    let text = serde_json::to_string_pretty(value).ok()?;
    (text.len() <= 64 * 1024 && !value.is_null()).then_some(text)
}

fn terminal_input_review_complete(action: &Value) -> bool {
    let target = &action["target"];
    let Some(text) = action["text"].as_str() else { return false; };
    let mode = action["mode"].as_str();
    text.len() <= 4096 && !text.chars().any(char::is_control)
        && matches!(mode, Some("type" | "submit" | "interrupt"))
        && (mode != Some("type") || !text.is_empty())
        && (mode != Some("interrupt") || text.is_empty())
        && target["sessionId"].is_string() && target["tabId"].is_string()
        && target["sessionInstanceId"].is_u64()
        && target["workspace"]["name"].is_string() && target["workspace"]["path"].is_string()
}

/// What starts, where and for which task must all be on the card.
fn start_worker_review_complete(action: &Value) -> bool {
    let target = &action["target"];
    let shown = |value: &Value| value.as_str().is_some_and(|text| !text.trim().is_empty());
    shown(&action["text"])
        && ["provider", "profileId", "profileName"].iter().all(|key| shown(&target[*key]))
        && ["name", "path"].iter().all(|key| shown(&target["workspace"][*key]))
}

#[cfg(test)]
#[test]
fn management_bot_worker_cards_need_every_detail() {
    let action = json!({"kind":"startWorker","text":"Fix CI","target":{
        "workspace":{"name":"App","path":"C:/app"},
        "provider":"codex","profileId":"p","profileName":"Default"}});
    assert!(start_worker_review_complete(&action));
    for path in ["/text", "/target/provider", "/target/profileName", "/target/workspace/path"] {
        let mut missing = action.clone();
        *missing.pointer_mut(path).unwrap() = Value::Null;
        assert!(!start_worker_review_complete(&missing), "{path}");
    }
}

impl NativeManagementPanel {
    fn new(relay: ManagementRelay, locale: UiLocale, cx: &mut Context<Self>) -> Self {
        Self::new_inner(relay, locale, true, cx)
    }

    fn new_inner(
        relay: ManagementRelay,
        locale: UiLocale,
        poll_enabled: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let title = cx.new(|cx| {
            QuickOpenInput::automation_input(management_tr(locale, "Session title"), false, cx)
        });
        let search = cx.new(|cx| {
            QuickOpenInput::automation_input(management_tr(locale, "Search sessions"), false, cx)
        });
        let adapter = cx.new(|cx| {
            QuickOpenInput::automation_input(management_tr(locale, "ACP adapter path"), false, cx)
        });
        let receipt_query = cx.new(|cx| {
            QuickOpenInput::automation_input(management_tr(locale, "Exact Action ID"), false, cx)
        });
        for input in [&title, &search, &adapter, &receipt_query] {
            cx.observe(input, |_, _, cx| cx.notify()).detach();
        }
        if poll_enabled {
            cx.spawn(async move |owner, cx| {
                let mut last = Instant::now();
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(175))
                        .await;
                    let due = last.elapsed() >= Duration::from_millis(650);
                    if due {
                        last = Instant::now();
                    }
                    if owner
                        .update(cx, |panel, cx| {
                            if due {
                                panel.refresh_attention(cx);
                                panel.refresh(cx);
                                panel.refresh_bot_presence(cx);
                            } else if panel.turn_live() {
                                panel.refresh(cx);
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
        }
        Self {
            locale,
            relay,
            bots: NativeBots::default(),
            exact_bot_selection: false,
            attention: ManagementAttention::default(),
            attention_polling: false,
            last_attention: None,
            open: false,
            center: false,
            elsewhere: Default::default(),
            center_chat: None,
            drag_generation: 0,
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
            history_footer_content: 0,
            caches: ManagementCaches::default(),
            messages: std::sync::Arc::default(),
            history_revision: 0,
            markdown: HashMap::new(),
            markdown_highlighting: false,
            markdown_pending: false,
            partial_answer: None,
            revealing: false,
            turn_clock: None,
            pulse: Instant::now(),
            focus_new_draft: None,
            warm_start_due: None,
            warm_started: None,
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
            mcp_auto_approve: true,
            mobile_access: "disabled".into(),
            history_search_enabled: true,
            creation: None,
            pending_send: None,
            config_menu: false,
            quick_agent_choices: None,
            missing_adapters: Vec::new(),
            copied_adapter: None,
            session_options_open: false,
            rename: None,
            error: None,
            sync_warning: None,
            last_sync_failure: None,
            follow: false,
            find: None,
            chat_focus: cx.focus_handle(),
            detail_loading: false,
            confirm_edit: None,
            files: Default::default(),
            completion_choice: Default::default(),
            completion_scroll: Default::default(),
            #[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
            smoke_rendered: None,
        }
    }
    pub(super) fn is_open(&self) -> bool {
        self.open
    }
    fn toggle(&mut self, cx: &mut Context<Self>) {
        self.open = !self.open;
        if !self.open {
            self.cancel_selected_outgoing(cx);
            self.focus_new_draft = None;
        }
        self.last_sync_failure = None;
        self.epoch = self.epoch.wrapping_add(1);
        self.fresh = false;
        self.quick_agent_choices = None;
        self.config_menu = false;
        self.session_options_open = false;
        if !self.open && matches!(self.mode, Mode::Receipts | Mode::Bots) {
            self.mode = Mode::Chat;
            self.receipt_page = Value::Null;
            self.receipt_back.clear();
        }
        if self.open {
            self.exact_bot_selection = false;
            self.list_due = true;
            self.history_due = true;
            if let Some(target) = self.attention.target() {
                self.attention.acknowledge(&target);
                self.select(Some(target), cx);
                cx.emit(ManagementAttentionChanged);
                if !self.open {
                    return;
                }
            }
            self.refresh(cx);
        }
        cx.notify();
    }
    fn set_locale(&mut self, locale: UiLocale, cx: &mut Context<Self>) {
        if self.locale == locale {
            return;
        }
        self.locale = locale;
        for (input, hint) in [
            (
                &self.title,
                if self.mode == Mode::Create {
                    "New session"
                } else {
                    "Session title"
                },
            ),
            (&self.search, "Search sessions"),
            (&self.adapter, "ACP adapter path"),
            (&self.receipt_query, "Exact Action ID"),
        ] {
            input.update(cx, |input, cx| {
                input.set_placeholder(management_tr(locale, hint), cx)
            });
        }
        for local in self.local.values() {
            local.draft.update(cx, |input, cx| {
                input.set_placeholder(management_tr(locale, "Ask Management Agent..."), cx)
            });
        }
        cx.notify();
    }
    fn t(&self, source: &str) -> String {
        management_tr(self.locale, source)
    }
    fn tf(&self, source: &str, values: &[(&str, &str)]) -> String {
        management_template(self.locale, source, values)
    }
    fn status_text(&self, source: &str) -> String {
        if let Some(reason) = source.strip_prefix("Turn: ") {
            return self.tf("Turn: {reason}", &[("reason", &self.t(reason))]);
        }
        if let Some(status) = source.strip_prefix("Management action: ") {
            return self.tf(
                "Management action: {status}",
                &[("status", &self.t(status))],
            );
        }
        self.t(source)
    }
    fn display_title(&self, record: &Value) -> String {
        let title = field(record, "title");
        if title == "New session" && record["revision"] == 0 {
            self.t("New session")
        } else {
            title
        }
    }
    fn ensure_local(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.local.contains_key(id) {
            return;
        }
        let draft = cx.new(QuickOpenInput::management_composer);
        draft.update(cx, |input, cx| {
            input.set_placeholder(management_tr(self.locale, "Ask Management Agent..."), cx)
        });
        let writing = id.to_owned();
        cx.observe(&draft, move |panel, draft, cx| {
            if panel.selected.as_ref() == Some(&writing)
                && panel.warm_started.as_ref() != Some(&writing)
                && !draft.read(cx).query().is_empty()
            {
                panel.warm_start_due = Some(writing.clone());
            }
            panel.look_up_files(cx);
            cx.notify()
        })
        .detach();
        let history_list = gpui::ListState::new(0, gpui::ListAlignment::Bottom, px(96.));
        history_list.set_follow_mode(gpui::FollowMode::Tail);
        self.local.insert(
            id.into(),
            LocalSession {
                draft,
                history_list,
                history_rows: Vec::new(),
                history_revision: None,
                history_locale: None,
                history_tool_rows: HashMap::new(),
                history_code_rows: HashMap::new(),
                history_dirty: BTreeSet::new(),
                #[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
                history_rebuilds: 0,
                #[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
                history_remeasure_calls: 0,
                unknown_prompt: false,
                expanded_tools: Default::default(),
                expanded_tool_groups: Default::default(),
                chat: Default::default(),
            },
        );
    }
    fn draft_prompt(&self, id: &str, cx: &gpui::App) -> Option<prompt_queue::Prompt> {
        let local = self.local.get(id)?;
        Some(prompt_queue::Prompt {
            text: local.draft.read(cx).query().to_owned(),
            files: local.chat.files.ready.clone(),
        })
    }
    fn select(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.select_with_policy(id, false, cx);
    }

    fn select_with_policy(&mut self, id: Option<String>, exact: bool, cx: &mut Context<Self>) {
        if id.as_ref().is_some_and(|id| self.show_elsewhere(id, cx)) {
            return;
        }
        self.quick_agent_choices = None;
        self.session_options_open = false;
        let policy_changed = self.exact_bot_selection != exact;
        self.exact_bot_selection = exact;
        if self.selected != id || policy_changed {
            self.cancel_selected_outgoing(cx);
            self.config_menu = false;
            self.find = None;
            self.confirm_edit = None;
            self.focus_new_draft = None;
            self.sync_warning = None;
            self.last_sync_failure = None;
            self.search.update(cx, |input, cx| input.set_query("", cx));
            if let Some(id) = &id {
                self.ensure_local(id, cx);
                if let Some(local) = self.local.get_mut(id) {
                    local.chat.reveal.reset();
                }
            }
            self.selected = id;
            self.warm_start_due = None;
            self.warm_started = None;
            self.epoch = self.epoch.wrapping_add(1);
            self.fresh = false;
            self.set_view(Value::Null);
            self.receipt_page = Value::Null;
            self.receipt_back.clear();
            self.history_due = true;
            self.last_history = None;
            self.messages = self
                .selected
                .as_deref()
                .and_then(|id| self.caches.get(id))
                .map(ManagementCache::message_snapshot)
                .unwrap_or_default();
            self.sync_markdown(cx);
            self.follow = self
                .selected
                .as_deref()
                .is_some_and(|id| self.caches.get(id).is_none());
        }
        self.mode = Mode::Chat;
        cx.notify();
        self.refresh(cx);
    }
    fn sync_markdown(&mut self, cx: &mut Context<Self>) {
        self.history_revision = self.history_revision.wrapping_add(1);
        let open_thoughts = self
            .selected_chat()
            .map(|chat| &chat.open_thoughts)
            .filter(|open| !open.is_empty());
        // Consecutive thoughts open and close with the first of them.
        let mut thinking = None;
        let texts: std::collections::HashSet<&str> = self
            .messages
            .iter()
            .filter(|m| {
                if m.kind != "Thought" {
                    thinking = None;
                    return m.kind == "Agent";
                }
                *thinking.get_or_insert_with(|| {
                    open_thoughts.is_some_and(|open| open.contains(&m.key))
                })
            })
            .map(|m| m.text.as_str())
            .collect();
        self.markdown
            .retain(|text, _| texts.contains(text.as_str()));
        for text in texts {
            if !self.markdown.contains_key(text) {
                let blocks = management_markdown::parse_unhighlighted(text);
                let complete = !management_markdown::has_code(&blocks);
                self.markdown.insert(text.to_owned(), (blocks, complete));
            }
        }
        self.markdown_pending = self.markdown.values().any(|(_, complete)| !complete);
        self.observe_reveal(cx);
        self.schedule_markdown_highlighting(cx);
    }

    /// Only one small grammar batch per panel. Prioritize recent messages;
    /// keep the original Markdown readable while the worker is running.
    fn schedule_markdown_highlighting(&mut self, cx: &mut Context<Self>) {
        if !self.markdown_pending
            || self.markdown_highlighting
            || !self.open
            || self.mode != Mode::Chat
        {
            return;
        }
        let mut batch = Vec::new();
        let mut bytes = 0usize;
        let mut unique = std::collections::HashSet::new();
        // Colors of code that is still being written would flash on every
        // chunk, so they wait for the end of the turn.
        let live = self.turn_live();
        let growing = self
            .selected
            .as_ref()
            .and_then(|id| self.local.get(id))
            .filter(|_| live)
            .map(|local| &local.chat.reveal);
        let mut waits = false;
        for message in self.messages.iter().rev().filter(|m| m.kind == "Agent") {
            let Some((blocks, false)) = self.markdown.get(&message.text) else {
                continue;
            };
            if growing.is_some_and(|reveal| reveal.is_growing(&message.key)) {
                waits = true;
                continue;
            }
            if !unique.insert(message.text.as_str()) {
                continue;
            }
            if batch.len() >= 8 || bytes + message.text.len() > 128 * 1024 {
                break;
            }
            bytes += message.text.len();
            batch.push((message.text.clone(), blocks.clone()));
        }
        if batch.is_empty() {
            self.markdown_pending = waits;
            return;
        }
        self.markdown_highlighting = true;
        let epoch = self.epoch;
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    for (_, blocks) in &mut batch {
                        management_markdown::apply_code_highlighting(blocks);
                    }
                    batch
                })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                panel.markdown_highlighting = false;
                if panel.epoch == epoch {
                    for (text, blocks) in result {
                        // The exact source may have been replaced by a newer
                        // streamed version while the grammar worker ran.
                        if let Some(entry) = panel.markdown.get_mut(&text) {
                            *entry = (blocks, true);
                            if let Some(local) = panel
                                .selected
                                .as_ref()
                                .and_then(|id| panel.local.get_mut(id))
                            {
                                local.dirty_code(&text);
                            }
                        }
                    }
                    cx.notify();
                }
                panel.schedule_markdown_highlighting(cx);
            });
        })
        .detach();
    }
    fn refresh_attention(&mut self, cx: &mut Context<Self>) {
        if self.center
            || self.busy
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
        self.schedule_markdown_highlighting(cx);
        if !self.open || self.mode == Mode::Bots || self.busy || self.polling || self.attention_polling {
            return;
        }
        self.expire_outgoing(cx);
        if self
            .last_sync_failure
            .is_some_and(|t| t.elapsed() < Duration::from_millis(1800))
        {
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
        let exact = self.exact_bot_selection;
        let epoch = self.epoch;
        self.polling = true;
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    if exact {
                        management_center::poll_exact(&relay, selected, include, list, cache, history)
                    } else {
                        management_center::poll(&relay, selected, include, list, cache, history)
                    }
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
                        if poll
                            .session_id
                            .as_ref()
                            .is_some_and(|id| !panel.center && panel.elsewhere.contains(id))
                        {
                            // The replacement is already open in a tab.
                            let next = panel.first_free_session();
                            if panel.selected != next {
                                panel.select(next, cx);
                            }
                            cx.notify();
                            return;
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
                            panel.cancel_selected_outgoing(cx);
                            panel.focus_new_draft = None;
                            panel.selected = poll.session_id.clone();
                            if let Some(id) = panel.selected.clone() {
                                panel.ensure_local(&id, cx);
                            }
                            panel.messages = std::sync::Arc::default();
                            panel.sync_markdown(cx);
                            panel.follow = true;
                        }
                        if let (Some(id), Some(cache)) = (poll.session_id, poll.cache) {
                            let messages = cache.message_snapshot();
                            if !std::sync::Arc::ptr_eq(&messages, &panel.messages) {
                                panel.messages = messages;
                                panel.sync_markdown(cx);
                            }
                            panel.caches.put(id, cache);
                        } else {
                            if !panel.messages.is_empty() {
                                panel.messages = std::sync::Arc::default();
                                panel.sync_markdown(cx);
                            }
                        }
                        panel.set_view(poll.view.unwrap_or(Value::Null));
                        management_center::merge_verified_session_record(
                            &mut panel.sessions,
                            &panel.view,
                        );
                        panel.history_due = poll.more;
                        panel.list_due |= poll.list_failed;
                        if history && !poll.history_failed {
                            panel.last_history = Some(Instant::now());
                        }
                        panel.fresh = true;
                        panel.sync_warning = if poll.history_failed {
                            Some("History sync interrupted. Cached messages retained; retrying automatically.")
                        } else if poll.list_failed {
                            Some("Session list sync interrupted. Retrying automatically.")
                        } else {
                            None
                        };
                        panel.last_sync_failure = panel.sync_warning.map(|_| Instant::now());
                        if panel.error.as_deref()
                            == Some("Host unavailable; cached history is read-only.")
                        {
                            panel.error = None;
                        }
                        if !poll.history_failed {
                            panel.advance_sending(!poll.more, cx);
                            panel.maybe_warm_start(cx);
                            panel.load_tool_details(cx);
                            panel.load_for_find(cx);
                        }
                    }
                    Err(_) => {
                        panel.fresh = false;
                        panel.sync_warning = None;
                        panel.last_sync_failure = Some(Instant::now());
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
    fn set_view(&mut self, view: Value) {
        // Cache review layout content at the RPC boundary, not on redraw.
        let live = &view["live"];
        self.history_footer_content = history_hash(&format!(
            "{:?}",
            (
                &view["record"]["id"],
                &live["managementSessionId"],
                &live["generation"],
                &live["turnId"],
                &live["actions"],
                &live["permissions"],
                &view["receiptArchiveVersion"],
                &view["recentActionReceipts"],
            )
        ));
        self.view = view;
        self.set_turn_clock();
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
        self.request_work(move |relay| relay.request(method, payload), complete, cx);
    }
    fn request_work<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(ManagementRelay) -> std::io::Result<T> + Send + 'static,
        complete: impl FnOnce(&mut Self, std::io::Result<T>, &mut Context<Self>) + 'static,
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
            let result = cx.background_spawn(async move { work(relay) }).await;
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
        self.session_options_open = false;
        self.quick_agent_choices = None;
        self.config_menu = false;
        self.probe_polls = 0;
        self.last_probe_poll = None;
        if mode == Mode::Create && self.creation.is_some() {
            cx.notify();
            return;
        }
        if mode == Mode::Create {
            let placeholder = self.t("New session");
            self.title.update(cx, |input, cx| {
                input.set_query("", cx);
                input.set_placeholder(placeholder, cx);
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
                        panel.mcp_auto_approve = prefs["preferences"]["mcpAutoApprove"] != false;
                        panel.mobile_access = prefs["preferences"]["mobileAccess"]
                            .as_str()
                            .unwrap_or("disabled")
                            .to_owned();
                        panel.history_search_enabled =
                            prefs["preferences"]["historySearchEnabled"] != false;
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
    fn create_quick(&mut self, cx: &mut Context<Self>) {
        self.create_quick_for(None, cx);
    }
    fn create_quick_for(&mut self, requested: Option<String>, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let explicit = requested.is_some();
        if explicit && (!self.fresh || self.mode != Mode::Chat || self.creation.is_some()) {
            return;
        }
        if self.creation.is_some() {
            self.create(cx);
            return;
        }
        self.quick_agent_choices = None;
        self.config_menu = false;
        let source = self.selected.clone();
        let expected_epoch = self.epoch.wrapping_add(1);
        let current = self.view["record"]["provider"].as_str().map(str::to_owned);
        self.request_work(
            move |relay| {
                let prefs = relay.request("preferences", json!({}))?;
                let mcp = prefs["preferences"]["mcpEnabled"] == true;
                let mut provider = requested.or_else(|| {
                    prefs["preferences"]["defaultProvider"]
                        .as_str()
                        .map(str::to_owned)
                });
                if explicit || provider.is_none() {
                    let snapshot = relay.request("providers", json!({}))?;
                    if !snapshot["preferencesRevision"].is_null()
                        && snapshot["preferencesRevision"] != prefs["revision"]
                    {
                        return Err(std::io::Error::other("Management preferences changed"));
                    }
                    let available = snapshot["items"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|row| row["available"] == true)
                        .filter_map(|row| row["provider"].as_str())
                        .collect::<Vec<_>>();
                    provider = if explicit {
                        provider.filter(|p| available.contains(&p.as_str()))
                    } else {
                        current
                            .filter(|p| available.contains(&p.as_str()))
                            .or_else(|| available.first().map(|p| (*p).to_owned()))
                    };
                }
                Ok((provider, mcp))
            },
            move |panel, result, cx| {
                if explicit
                    && (!panel.open
                        || panel.mode != Mode::Chat
                        || panel.selected != source
                        || panel.epoch != expected_epoch)
                {
                    return;
                }
                let Ok((provider, mcp)) = result else {
                    return;
                };
                let Some(provider) = provider else {
                    panel.error = Some("No available management Agent.".into());
                    return;
                };
                panel.creation = Some(Creation {
                    id: uuid::Uuid::new_v4().to_string(),
                    title: "New session".into(),
                    provider,
                    mcp,
                });
                panel.create(cx);
            },
            cx,
        );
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
            let title = if title.is_empty() {
                "New session".to_owned()
            } else {
                title
            };
            if title.len() > 256 || title.chars().any(char::is_control) {
                self.error = Some(
                    "Title must be at most 256 UTF-8 bytes and contain no control characters."
                        .into(),
                );
                cx.notify();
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
            if let Ok(view) = result {
                if view["record"]["id"] == id {
                    panel.creation = None;
                    panel.select(Some(id.clone()), cx);
                    panel.sessions.retain(|r| r["record"]["id"] != id);
                    panel.sessions.insert(0, view.clone());
                    panel.set_view(view);
                    if panel.open { panel.focus_new_draft = Some(id.clone()); }
                }
            }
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
        prefs["mcpAutoApprove"] = json!(self.mcp_auto_approve);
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
    /// The Host closes idle Agents on its own; the original conversation can
    /// continue unless its adapter is unable to load it.
    fn can_start(&self) -> bool {
        self.fresh && !self.busy && self.startable()
    }
    /// The same, even while a request of our own is still out.
    fn startable(&self) -> bool {
        let record = &self.view["record"];
        record["archived"] != true
            && matches!(self.view["live"]["phase"].as_str(), Some("stopped" | "failed"))
            && self.view["recoveryRequired"] != true
            && (record["launchAttempted"] != true || self.view["canResume"] == true)
    }
    fn maybe_warm_start(&mut self, cx: &mut Context<Self>) {
        if self.warm_start_due.is_none() || self.has_unsent_messages() || !self.fresh || self.busy
        {
            return;
        }
        let due = self.warm_start_due.take();
        // A failed start is only repeated when the user asks for it.
        if due != self.selected || self.view["live"]["phase"] != "stopped" || !self.can_start() {
            return;
        }
        self.warm_started = due.clone();
        self.request(
            "startSession",
            json!({"managementSessionId":due}),
            |_, _, _| {},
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
        let cache = cache.clone();
        let target = id.clone();
        // The list reconciler anchors the current visible row at response
        // time; don't restore a stale pixel extent captured before the RPC.
        if let Some(local) = self.local.get(&id) {
            local.history_list.pause_following_tail();
        }
        self.follow = false;
        self.request_work(
            move |relay| {
                let page = relay.request(
                    "sessionHistory",
                    json!({"managementSessionId":target,"beforeSequence":before,"limit":64}),
                )?;
                // Keep transport failures separate from invalid page scope.
                // Projection and copy-on-write mutations happen on this worker.
                Ok(cache.prepare_older_page(&target, &page, before))
            },
            move |panel, result, cx| {
                if let Ok(prepared) = result {
                    if let Ok(cache) = prepared {
                        if panel.selected.as_deref() == Some(id.as_str()) {
                            let messages = cache.message_snapshot();
                            if !std::sync::Arc::ptr_eq(&messages, &panel.messages) {
                                panel.messages = messages;
                                panel.sync_markdown(cx);
                            }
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
        self.session_options_open = false;
        self.quick_agent_choices = None;
        self.config_menu = false;
        self.receipt_page = Value::Null;
        self.receipt_before = None;
        self.receipt_back.clear();
        self.receipt_searching = false;
        self.receipt_query
            .update(cx, |input, cx| input.set_query("", cx));
        self.load_receipts(None, None, true, false, cx);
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
                    Some("settings" | "openTerminal" | "resumeSession" | "agentMessage" | "terminalInput" | "startWorker")
                );
                let details = review_text(&item["action"]);
                let can_approve = known && details.is_some()
                    && match item["action"]["kind"].as_str() {
                        Some("terminalInput") => terminal_input_review_complete(&item["action"]),
                        Some("startWorker") => start_worker_review_complete(&item["action"]),
                        _ => true,
                    };
                let mut card = div()
                    .rounded_md()
                    .bg(rgb(ELEVATED))
                    .p_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(self.tf(
                        "Management action: {status}",
                        &[("status", &self.t(&status))],
                    ))
                    .child(div().text_xs().child(
                        details.unwrap_or_else(|| self.t("Incomplete review; do not approve.")),
                    ));
                if !item["result"].is_null() {
                    card = card.child(
                        div().text_xs().child(
                            review_text(&item["result"])
                                .unwrap_or_else(|| self.t("Receipt exceeds display limit.")),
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
                            localized_action(
                                self.locale,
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
                        .child(self.t("Agent permission"))
                        .child(div().text_xs().child(details.unwrap_or_else(|| {
                            self.t("Incomplete request; cancel this permission.")
                        })));
                if review["source"] == "sameTurnToolUpdate" {
                    card = card.child(self.t("Details matched to this turn's tool call."));
                }
                if !complete {
                    card =
                        card.child(self.t("Incomplete or changed review. Cancel this permission."));
                }
                if let Some(options) = params["options"].as_array() {
                    for option in options {
                        let option_id = field(option, "optionId");
                        let label = format!(
                            "{} ({})",
                            field(option, "name"),
                            self.t(&field(option, "kind"))
                        );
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
                                        Some("allow_once" | "reject_once" | "allow_always" | "reject_always")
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
                    localized_action(
                        self.locale,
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
    /// Keep virtual rows lightweight. Their layout fingerprints are only
    /// measurement hints; actual rendering always reads the current message.
    fn history_message_layout(
        items: &[ManagementMessage],
        local: &LocalSession,
        markdown: &HashMap<String, (Vec<MarkdownBlock>, bool)>,
    ) -> u64 {
        let mut state = std::collections::hash_map::DefaultHasher::new();
        items.hash(&mut state);
        for message in items {
            local.chat.reveal.partial(&message.key).hash(&mut state);
            local
                .chat
                .full_prompts
                .contains(&message.key)
                .hash(&mut state);
            local
                .chat
                .open_thoughts
                .contains(&message.key)
                .hash(&mut state);
            if let Some(tool) = &message.tool {
                local.expanded_tools.contains(&tool.key).hash(&mut state);
                local.chat.details.revision(&tool.key).hash(&mut state);
                local
                    .expanded_tool_groups
                    .contains(&tool.key)
                    .hash(&mut state);
            } else if message.kind == "Agent" {
                markdown
                    .get(&message.text)
                    .map(|(_, done)| *done)
                    .hash(&mut state);
            }
        }
        state.finish()
    }

    /// The common redraw path only compares a source revision, two small
    /// chrome fingerprints and the current locale. Body projection and content
    /// hashing happen once per changed message source, not once per frame.
    fn sync_history_rows(&mut self) {
        let busy_line = self.activity().is_some();
        let Some(id) = self.selected.as_ref() else {
            return;
        };
        let Some(local) = self.local.get_mut(id) else {
            return;
        };
        let cache = self.caches.get(id);
        let header = history_hash(&(
            self.fresh,
            self.busy,
            cache.map(|c| (c.has_older, c.local_limit, c.gap, c.pruned)),
        ));
        let footer = history_hash(&(
            self.fresh,
            self.busy,
            self.history_footer_content,
            busy_line,
            local.chat.outgoing.as_ref().map(|outgoing| (&outgoing.prompt.text, outgoing.prompt.files.len())),
        ));
        let locale_changed = local
            .history_locale
            .is_some_and(|locale| locale != self.locale);
        let mut changed = BTreeSet::new();
        if local.history_revision != Some(self.history_revision) {
            #[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
            {
                local.history_rebuilds += 1;
            }
            let mut next = Vec::with_capacity(self.messages.len().saturating_add(2));
            next.push(ManagementHistoryRow {
                key: "header".into(),
                members: Vec::new(),
                range: 0..0,
                layout: header,
            });
            local.history_tool_rows.clear();
            local.history_code_rows.clear();
            let rows = transcript_rows::transcript_rows(&self.messages, &|key| {
                local.chat.open_turns.contains(key)
            });
            for row in &rows {
                let items = &self.messages[row.range.clone()];
                let index = next.len();
                if let transcript_rows::RowKind::Turn { elapsed_ms, open } = row.kind {
                    next.push(ManagementHistoryRow {
                        key: row.key.clone(),
                        // An open turn shows its members in rows of their own.
                        members: if open {
                            Vec::new()
                        } else {
                            items.iter().map(|m| m.key.clone()).collect()
                        },
                        range: row.range.start..row.range.start,
                        layout: history_hash(&elapsed_ms),
                    });
                    continue;
                }
                let layout = Self::history_message_layout(items, local, &self.markdown);
                for message in items {
                    if let Some(tool) = &message.tool {
                        local.history_tool_rows.insert(tool.key.clone(), index);
                    } else if message.kind == "Agent" {
                        // Only an index hint: a hash collision can cause extra
                        // measurement, never associate the wrong code/content.
                        local
                            .history_code_rows
                            .entry(history_hash(message.text.as_str()))
                            .or_default()
                            .push(index);
                    }
                }
                next.push(ManagementHistoryRow {
                    key: row.key.clone(),
                    members: items.iter().map(|m| m.key.clone()).collect(),
                    range: row.range.clone(),
                    layout,
                });
            }
            local.chat.prompt_rows = rows
                .iter()
                .enumerate()
                .filter(|(_, row)| {
                    row.kind == transcript_rows::RowKind::Message
                        && self.messages[row.range.start].kind == "You"
                })
                .map(|(index, row)| (index + 1, self.messages[row.range.start].key.clone()))
                .collect();
            local.chat.rows = rows;
            next.push(ManagementHistoryRow {
                key: "footer".into(),
                members: Vec::new(),
                range: 0..0,
                layout: footer,
            });
            let anchor = local.history_list.logical_scroll_top();
            let following = local.history_list.is_following_tail();
            let change = management_center::reconcile_management_history(
                &local.history_rows,
                &next,
                anchor.item_ix,
            );
            let order_changed = !change.old_range.is_empty() || change.new_count != 0;
            if order_changed {
                local
                    .history_list
                    .splice(change.old_range, change.new_count);
            }
            if order_changed && !following {
                if let Some((item_ix, exact)) = change.anchor {
                    local.history_list.scroll_to(gpui::ListOffset {
                        item_ix,
                        offset_in_item: if exact { anchor.offset_in_item } else { px(0.) },
                    });
                }
            }
            changed.extend(change.remeasure);
            local.history_rows = next;
            local.history_revision = Some(self.history_revision);
            // Old dirty indices may have shifted; the new projection already
            // incorporates their current expansion and Markdown state.
            local.history_dirty.clear();
        } else {
            let last = local.history_rows.len() - 1;
            for (index, layout) in [(0, header), (last, footer)] {
                if local.history_rows[index].layout != layout {
                    local.history_rows[index].layout = layout;
                    changed.insert(index);
                }
            }
            for index in std::mem::take(&mut local.history_dirty) {
                let Some(row) = local.history_rows.get(index) else {
                    continue;
                };
                let layout = Self::history_message_layout(
                    &self.messages[row.range.clone()],
                    local,
                    &self.markdown,
                );
                if layout != row.layout {
                    local.history_rows[index].layout = layout;
                    changed.insert(index);
                }
            }
        }
        local.history_locale = Some(self.locale);
        if locale_changed {
            // Bulk invalidation preserves the logical top anchor and avoids
            // thousands of separate sum-tree edits on a locale change.
            local.remeasure_history(0..local.history_rows.len());
        } else {
            // Adjacent changed rows need only one native list update.
            let mut iter = changed.into_iter().peekable();
            while let Some(start) = iter.next() {
                let mut end = start + 1;
                while iter.peek() == Some(&end) {
                    iter.next();
                    end += 1;
                }
                local.remeasure_history(start..end);
            }
        }
    }


    fn change_config_option(
        &mut self,
        scope: ManagementScope,
        config_id: String,
        value: String,
        cx: &mut Context<Self>,
    ) {
        let live = &self.view["live"];
        if self.busy
            || !self.fresh
            || self.scope().as_ref() != Some(&scope)
            || live["phase"] != "ready"
            || live["configChangePending"] == true
            || self.view["record"]["archived"] == true
        {
            return;
        }
        let allowed = live["configOptions"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|option| {
                option["id"].as_str() == Some(config_id.as_str())
                    && option["currentValue"].as_str() != Some(value.as_str())
                    && option["options"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .any(|choice| choice["value"].as_str() == Some(value.as_str()))
            });
        if !allowed {
            return;
        }
        self.config_menu = false;
        self.request(
            "setConfigOption",
            scope.payload(json!({"configId":config_id,"value":value})),
            |panel, result, _| {
                if result.as_ref().is_ok_and(|r| r["accepted"] != true) {
                    panel.error = Some("Agent did not confirm the configuration change.".into());
                }
            },
            cx,
        );
    }

    fn open_quick_agent_menu(&mut self, cx: &mut Context<Self>) {
        if self.busy || !self.fresh || self.creation.is_some() || self.mode != Mode::Chat {
            return;
        }
        if self.quick_agent_choices.take().is_some() {
            cx.notify();
            return;
        }
        self.config_menu = false;
        self.session_options_open = false;
        let source = self.selected.clone();
        let epoch = self.epoch.wrapping_add(1);
        self.request_work(
            |relay| {
                let prefs = relay.request("preferences", json!({}))?;
                let snapshot = relay.request("providers", json!({}))?;
                if !snapshot["preferencesRevision"].is_null()
                    && snapshot["preferencesRevision"] != prefs["revision"]
                {
                    return Err(std::io::Error::other("Management preferences changed"));
                }
                let mut choices = snapshot["items"]
                    .as_array()
                    .ok_or_else(|| std::io::Error::other("Invalid provider list"))?
                    .iter()
                    .filter(|row| row["available"] == true)
                    .filter_map(|row| row["provider"].as_str().map(str::to_owned))
                    .collect::<Vec<_>>();
                choices.sort();
                choices.dedup();
                let missing =
                    alera_gpui_desktop::management_bot_chats::missing_adapters(&snapshot);
                Ok((choices, missing))
            },
            move |panel, result, _| {
                if !panel.open
                    || panel.mode != Mode::Chat
                    || panel.selected != source
                    || panel.epoch != epoch
                {
                    return;
                }
                if let Ok((choices, missing)) = result {
                    let nothing = choices.is_empty() && missing.is_empty();
                    panel.remember_missing(missing);
                    if nothing {
                        panel.error = Some("No available management Agent.".into());
                    } else {
                        panel.quick_agent_choices = Some(choices);
                    }
                }
            },
            cx,
        );
    }

}
impl Workbench {
    pub(super) fn open_management_bots(&mut self, cx: &mut Context<Self>) {
        self.ensure_management_panel(cx);
        if let Some(panel) = &self.management_panel {
            panel.update(cx, |panel, cx| panel.enter_bots_mode(cx));
        } else {
            self.model.set_status(bot_text(self.settings_menu_locale, "A running Runtime Host is required."));
        }
        cx.notify();
    }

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
            let panel = cx.new(|cx| {
                let mut panel = NativeManagementPanel::new(bridge.management_relay(), self.settings_menu_locale, cx);
                panel.bots.bridge = Some(bridge.clone());
                panel.prime_projects_bots(cx);
                panel
            });
            // Management polling often repaints its own dock. Propagate only
            // real changes to the compact shared Bot index.
            let mut sidebar = panel.read(cx).projects_bots_snapshot(cx);
            cx.observe(&panel, move |_, panel, cx| {
                let next = panel.read(cx).projects_bots_snapshot(cx);
                if next != sidebar {
                    sidebar = next;
                    cx.notify();
                }
            }).detach();
            cx.subscribe(&panel, |view, panel, event: &BotWorktreeNavigation, cx| {
                if view.runtime_bridge.as_ref().is_some_and(|bridge| bridge.owns_management_relay(&panel.read(cx).relay)) {
                    view.switch_workspace_without_terminal(event.0.clone(), cx);
                }
            }).detach();
            cx.subscribe(&panel, |view, _, event: &BotChatEvent, cx| {
                view.on_bot_chat_event(event, cx);
            })
            .detach();
            cx.subscribe(&panel, |_, _, _: &ManagementAttentionChanged, cx| {
                cx.notify()
            })
            .detach();
            self.management_panel = Some(panel);
        } else if let Some(panel) = &self.management_panel {
            let locale = self.settings_menu_locale;
            if panel.read(cx).locale != locale {
                panel.update(cx, |panel, cx| panel.set_locale(locale, cx));
            }
        }
    }
    pub(super) fn render_management_entry(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (pending, unread) = self
            .management_panel
            .as_ref()
            .map(|panel| panel.read(cx).attention.counts())
            .unwrap_or_default();
        let open = self
            .management_panel
            .as_ref()
            .is_some_and(|panel| panel.read(cx).open);
        let total = pending.saturating_add(unread as u64);
        let label = management_tr(self.settings_menu_locale, "Management Agent");
        let tooltip = if total > 0 {
            format!("{label} · {pending} pending · {unread} unread")
        } else {
            label.clone()
        };
        let badge = if total > 99 {
            "99+".to_owned()
        } else {
            total.to_string()
        };
        let tint = if open { TEXT } else { MUTED };
        Button::new("native-management-agent-dock")
            .ghost()
            .compact()
            .rounded(px(0.0))
            .h(px(STATUS_BAR_HEIGHT))
            .flex_shrink_0()
            .px(px(8.0))
            .py_0()
            .border_l_1()
            .border_color(rgb(BORDER))
            .when(open, |button| button.bg(rgb(ACTIVE)))
            .tooltip(tooltip)
            .accessibility_label(label)
            .on_click(cx.listener(|view, _, _, cx| view.toggle_management_panel(cx)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(icon(UiIcon::Bot, 16.0, tint))
                    .when(total > 0, |row| {
                        row.child(
                            div()
                                .min_w(px(14.0))
                                .h(px(14.0))
                                .px(px(4.0))
                                .rounded_full()
                                .bg(rgb(AGENT_BLOCKED))
                                .text_color(rgb(0x2c0d0d))
                                .text_size(px(9.5))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(badge),
                        )
                    }),
            )
            .into_any_element()
    }
    pub(super) fn toggle_management_panel(&mut self, cx: &mut Context<Self>) {
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.model.set_status(management_tr(
                self.settings_menu_locale,
                "Management Agent requires a running Runtime Host",
            ));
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
