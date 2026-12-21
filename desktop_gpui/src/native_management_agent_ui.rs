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
mod bots;
use bots::{bot_text, BotWorktreeNavigation, NativeBots};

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
}
impl LocalSession {
    fn dirty_tool(&mut self, key: &str) {
        if let Some(&row) = self.history_tool_rows.get(key) {
            self.history_dirty.insert(row);
        }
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
    text: String,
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
    focus_new_draft: Option<String>,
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
    session_options_open: bool,
    rename: Option<Value>,
    error: Option<String>,
    sync_warning: Option<&'static str>,
    last_sync_failure: Option<Instant>,
    follow: bool,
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
        "stopped" => "Stopped",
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

fn markdown_inline(value: &MarkdownInline) -> gpui::StyledText {
    gpui::StyledText::new(value.text.clone()).with_highlights(value.spans.iter().map(
        |(range, style)| {
            (
                range.clone(),
                gpui::HighlightStyle {
                    font_weight: style.bold.then_some(gpui::FontWeight::SEMIBOLD),
                    font_style: style.italic.then_some(gpui::FontStyle::Italic),
                    background_color: style.code.then_some(rgb(ELEVATED).into()),
                    color: style.link.then_some(rgb(0x8bb5ed).into()),
                    underline: style.link.then_some(gpui::UnderlineStyle {
                        thickness: px(1.0),
                        color: Some(rgb(0x8bb5ed).into()),
                        wavy: false,
                    }),
                    strikethrough: style.strike.then_some(gpui::StrikethroughStyle {
                        thickness: px(1.0),
                        color: None,
                    }),
                    ..Default::default()
                },
            )
        },
    ))
}

fn markdown_blocks(
    locale: UiLocale,
    blocks: &[MarkdownBlock],
    prefix: &str,
    cx: &mut Context<NativeManagementPanel>,
) -> gpui::AnyElement {
    let mut body = div().flex().flex_col().min_w_0().gap_2();
    for (i, block) in blocks.iter().enumerate() {
        let key = format!("{prefix}-{i}");
        let element = match block {
            MarkdownBlock::Text { inline, heading } => div()
                .min_w_0()
                .text_sm()
                .when(*heading, |d| d.font_weight(gpui::FontWeight::SEMIBOLD))
                .child(markdown_inline(inline))
                .into_any_element(),
            MarkdownBlock::Code {
                language,
                text,
                spans,
            } => {
                let copy = text.clone();
                let palette = alera_gpui_desktop::editor_syntax_theme::palette_for_name(
                    management_markdown::CODE_THEME,
                );
                let code =
                    gpui::StyledText::new(text.clone()).with_highlights(spans.iter().map(|span| {
                        (
                            span.range.clone(),
                            gpui::HighlightStyle {
                                color: Some(rgb(span.rgb).into()),
                                background_color: span.bg.map(|bg| rgb(bg).into()),
                                font_weight: span.bold.then_some(gpui::FontWeight::SEMIBOLD),
                                font_style: span.italic.then_some(gpui::FontStyle::Italic),
                                ..Default::default()
                            },
                        )
                    }));
                div()
                    .min_w_0()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(BORDER))
                    .bg(rgb(ELEVATED))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .p_1()
                            .gap_1()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .child(if language.is_empty() {
                                        management_tr(locale, "Code")
                                    } else {
                                        language.clone()
                                    }),
                            )
                            .child(
                                localized_action(
                                    locale,
                                    gpui::SharedString::from(format!("{key}-copy-code")),
                                    "Copy code",
                                    true,
                                )
                                .on_click(cx.listener(
                                    move |_, _, _, cx| {
                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                            copy.clone(),
                                        ));
                                    },
                                )),
                            ),
                    )
                    .child(
                        div()
                            .id(gpui::SharedString::from(format!("{key}-code-scroll")))
                            .min_w_0()
                            .overflow_x_scroll()
                            .p_2()
                            .bg(rgb(palette.background))
                            .text_color(rgb(palette.foreground))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .font_family("JetBrains Mono")
                                    .text_xs()
                                    .child(code),
                            ),
                    )
                    .into_any_element()
            }
            MarkdownBlock::Quote(children) => div()
                .border_l_2()
                .border_color(rgb(BORDER_ACTIVE))
                .pl_2()
                .child(markdown_blocks(locale, children, &key, cx))
                .into_any_element(),
            MarkdownBlock::List { start, items } => {
                let mut list = div().flex().flex_col().gap_1();
                for (j, (checked, children)) in items.iter().enumerate() {
                    let marker = match checked {
                        Some(true) => "☑".to_owned(),
                        Some(false) => "☐".to_owned(),
                        None => start
                            .map(|n| format!("{}.", n.saturating_add(j as u32)))
                            .unwrap_or_else(|| "•".to_owned()),
                    };
                    list = list.child(
                        div()
                            .flex()
                            .gap_1()
                            .items_start()
                            .child(div().flex_shrink_0().child(marker))
                            .child(div().flex_1().min_w_0().child(markdown_blocks(
                                locale,
                                children,
                                &format!("{key}-{j}"),
                                cx,
                            ))),
                    );
                }
                list.into_any_element()
            }
            MarkdownBlock::Table(rows) => {
                let mut table = div().flex().flex_col().flex_shrink_0();
                for (j, row) in rows.iter().enumerate() {
                    let mut line = div().flex().flex_shrink_0();
                    for cell in row {
                        line = line.child(
                            div()
                                .w(px(160.))
                                .flex_shrink_0()
                                .p_1()
                                .border_1()
                                .border_color(rgb(BORDER))
                                .text_xs()
                                .when(j == 0, |d| d.font_weight(gpui::FontWeight::SEMIBOLD))
                                .child(markdown_inline(cell)),
                        );
                    }
                    table = table.child(line);
                }
                div()
                    .id(gpui::SharedString::from(format!("{key}-table-scroll")))
                    .min_w_0()
                    .overflow_x_scroll()
                    .child(table)
                    .into_any_element()
            }
            MarkdownBlock::Rule => div().h(px(1.)).bg(rgb(BORDER)).into_any_element(),
        };
        body = body.child(element);
    }
    body.into_any_element()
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
            focus_new_draft: None,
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
            session_options_open: false,
            rename: None,
            error: None,
            sync_warning: None,
            last_sync_failure: None,
            follow: false,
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
            self.pending_send = None;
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
        cx.observe(&draft, |_, _, cx| cx.notify()).detach();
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
            },
        );
    }
    fn select(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.select_with_policy(id, false, cx);
    }

    fn select_with_policy(&mut self, id: Option<String>, exact: bool, cx: &mut Context<Self>) {
        self.quick_agent_choices = None;
        self.session_options_open = false;
        let policy_changed = self.exact_bot_selection != exact;
        self.exact_bot_selection = exact;
        if self.selected != id || policy_changed {
            self.pending_send = None;
            self.config_menu = false;
            self.focus_new_draft = None;
            self.sync_warning = None;
            self.last_sync_failure = None;
            self.search.update(cx, |input, cx| input.set_query("", cx));
            if let Some(id) = &id {
                self.ensure_local(id, cx);
            }
            self.selected = id;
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
        let texts: std::collections::HashSet<&str> = self
            .messages
            .iter()
            .filter(|m| m.kind == "Agent")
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
        for message in self.messages.iter().rev().filter(|m| m.kind == "Agent") {
            let Some((blocks, false)) = self.markdown.get(&message.text) else {
                continue;
            };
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
            self.markdown_pending = false;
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
        self.schedule_markdown_highlighting(cx);
        if !self.open || self.mode == Mode::Bots || self.busy || self.polling || self.attention_polling {
            return;
        }
        if self
            .pending_send
            .as_ref()
            .is_some_and(|p| p.started.elapsed() >= Duration::from_secs(60))
        {
            self.pending_send = None;
            self.error = Some("Automatic send timed out; draft retained.".into());
            cx.notify();
        }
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
                        if panel.selected != poll.session_id {
                            // The polling owner can choose a replacement when
                            // the selected session disappears from the list.
                            // Do not leave another session's archive visible.
                            if panel.mode == Mode::Receipts {
                                panel.mode = Mode::Chat;
                                panel.receipt_page = Value::Null;
                                panel.receipt_back.clear();
                            }
                            panel.pending_send = None;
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
                            panel.maybe_send_pending(cx);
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
    fn can_submit(&self, cx: &Context<Self>) -> bool {
        let Some(id) = self.selected.as_ref() else {
            return false;
        };
        let Some(local) = self.local.get(id) else {
            return false;
        };
        let record = &self.view["record"];
        let phase = self.view["live"]["phase"].as_str().unwrap_or("loading");
        self.open
            && (self.mode == Mode::Chat || self.expanded)
            && self.fresh
            && !self.busy
            && self.view["live"]["configChangePending"] != true
            && self.pending_send.is_none()
            && record["id"].as_str() == Some(id.as_str())
            && record["archived"] != true
            && !local.unknown_prompt
            && !local.draft.read(cx).composing()
            && !local.draft.read(cx).query().trim().is_empty()
            && local.draft.read(cx).query().len() <= 65536
            && (phase == "ready"
                || (phase == "starting" && self.scope().is_some())
                || (matches!(phase, "stopped" | "failed")
                    && self.view["recoveryRequired"] != true
                    && (record["launchAttempted"] != true || self.view["canResume"] == true)))
    }
    fn submit_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_submit(cx) {
            return;
        }
        let id = self.selected.clone().unwrap();
        let draft = self.local[&id].draft.clone();
        if !draft.update(cx, |input, cx| input.form_action_ready(window, cx)) {
            return;
        }
        let prompt = draft.read(cx).query().to_owned();
        if self.view["live"]["phase"] == "ready" {
            if let Some(scope) = self.scope() {
                self.send_prompt(scope, cx);
            }
            return;
        }
        if self.view["live"]["phase"] == "starting" {
            if let Some(scope) = self.scope() {
                self.pending_send = Some(PendingSend {
                    session: id,
                    generation: scope.generation,
                    text: prompt,
                    started: Instant::now(),
                });
                cx.notify();
            }
            return;
        }
        let epoch = self.epoch.wrapping_add(1);
        self.request(
            "startSession",
            json!({"managementSessionId":id}),
            move |panel, result, cx| {
                if !panel.open
                    || panel.epoch != epoch
                    || panel.selected.as_deref() != Some(id.as_str())
                {
                    return;
                }
                if let Ok(status) = result {
                    if status["managementSessionId"].as_str() == Some(id.as_str()) {
                        if let Some(generation) = status["generation"].as_str() {
                            if uuid::Uuid::parse_str(generation)
                                .is_ok_and(|u| u.to_string() == generation)
                            {
                                panel.pending_send = Some(PendingSend {
                                    session: id.clone(),
                                    generation: generation.to_owned(),
                                    text: prompt,
                                    started: Instant::now(),
                                });
                                panel.history_due = true;
                                cx.notify();
                                return;
                            }
                        }
                    }
                    panel.error = Some("Agent startup identity changed; draft retained.".into());
                }
            },
            cx,
        );
    }
    fn maybe_send_pending(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = self.pending_send.take() else {
            return;
        };
        let valid = self.open
            && self.selected.as_deref() == Some(pending.session.as_str())
            && self
                .scope()
                .is_some_and(|s| s.generation == pending.generation)
            && self.view["record"]["archived"] != true
            && self.local.get(&pending.session).is_some_and(|l| {
                !l.unknown_prompt
                    && l.draft.read(cx).query() == pending.text
                    && !l.draft.read(cx).composing()
            });
        if !valid || pending.started.elapsed() >= Duration::from_secs(60) {
            self.error = Some("Automatic send cancelled; draft retained.".into());
            return;
        }
        match self.view["live"]["phase"].as_str() {
            Some("ready") => {
                self.send_prompt(
                    ManagementScope {
                        session_id: pending.session,
                        generation: pending.generation,
                    },
                    cx,
                );
            }
            Some("starting") => self.pending_send = Some(pending),
            _ => self.error = Some("Agent did not become ready; draft retained.".into()),
        }
    }
    fn send_prompt(&mut self, scope: ManagementScope, cx: &mut Context<Self>) {
        if self.busy
            || self.scope().as_ref() != Some(&scope)
            || self.view["live"]["phase"] != "ready"
            || self.view["live"]["configChangePending"] == true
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

    fn session_list(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let query = self.search.read(cx).query().trim().to_lowercase();
        let mut matches = 0;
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
            let title = self.display_title(r);
            let provider = field(r, "provider");
            if !format!(
                "{title} {} {provider} {id} {}",
                field(r, "title"),
                provider_label(&provider)
            )
            .to_lowercase()
            .contains(&query)
            {
                continue;
            }
            matches += 1;
            let pending = l["pendingApprovals"].as_u64().unwrap_or(0);
            let menu_id = id.clone();
            let owner = cx.entity().downgrade();
            let revision = r["revision"].clone();
            let archived = r["archived"] == true;
            let enabled = self.fresh && !self.busy
                && (archived || matches!(l["phase"].as_str(), Some("stopped" | "failed")));
            let archive_label = self.t(if archived { "Restore archived session" } else { "Archive" });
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
                            format!(
                                " ({})",
                                self.tf("{count} pending", &[("count", &pending.to_string())])
                            )
                        } else {
                            String::new()
                        }
                    )))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(format!(
                        "{} - {}{}",
                        provider_label(&provider),
                        self.t(phase_label(l["phase"].as_str().unwrap_or_default())),
                        if r["archived"] == true {
                            format!(" - {}", self.t("archived"))
                        } else {
                            String::new()
                        }
                    )))
                    .on_click(
                        cx.listener(move |panel, _, _, cx| panel.select(Some(id.clone()), cx)),
                    )
                    .context_menu(move |menu, _, _| {
                        let owner = owner.clone();
                        let menu_id = menu_id.clone();
                        let revision = revision.clone();
                        menu.item(PopupMenuItem::new(archive_label.clone())
                            .disabled(!enabled)
                            .on_click(move |_, _, cx| {
                                let _ = owner.update(cx, |panel, cx| {
                                    if !panel.fresh || panel.busy { return; }
                                    let Some(row) = panel.sessions.iter().find(|row| row["record"]["id"] == menu_id) else { return; };
                                    let record = &row["record"];
                                    if record["revision"] != revision || (record["archived"] == true) != archived { return; }
                                    if !archived && !matches!(row["live"]["phase"].as_str(), Some("stopped" | "failed")) { return; }
                                    let record = record.clone();
                                    panel.update_record(record.clone(), field(&record, "title"), record["pinned"] == true, !archived, cx);
                                });
                            }))
                    }),
            );
        }
        if matches == 0 {
            rows = rows.child(div().p_2().text_color(rgb(MUTED)).child(self.t(
                if query.is_empty() {
                    "No sessions yet"
                } else {
                    "No matching sessions"
                },
            )));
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
                    .child(self.tf(
                        "Sessions ({count}/{total})",
                        &[
                            ("count", &matches.to_string()),
                            ("total", &self.sessions.len().to_string()),
                        ],
                    ))
                    .child(
                        localized_action(
                            self.locale,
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
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(div().flex_1().min_w_0().child(self.search.clone()))
                    .when(!query.is_empty(), |row| {
                        row.child(
                            localized_action(self.locale, "management-clear-search", "Clear", true)
                                .on_click(cx.listener(|panel, _, _, cx| {
                                    panel.search.update(cx, |input, cx| input.set_query("", cx));
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .child(
                localized_action(
                    self.locale,
                    "management-new-options",
                    "New with options",
                    !self.busy,
                )
                .on_click(cx.listener(|panel, _, _, cx| panel.open_form(Mode::Create, cx))),
            )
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
            rows = rows.child(self.t("Older records were pruned. Select Newest to reload."));
        } else if let Some(items) = self.receipt_page["items"].as_array() {
            if items.is_empty() {
                rows = rows.child(self.t("No saved receipt found in this session."));
            }
            for receipt in items {
                let task = if receipt["taskStatus"].is_string() {
                    self.tf(
                        "Native turn: {status} (success not verified)",
                        &[("status", &self.t(&field(receipt, "taskStatus")))],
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
                            self.t(&field(receipt, "actionKind")),
                            self.t(&field(receipt, "status"))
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
            .child(self.t("Saved receipt history (read-only)"))
            .child(self.receipt_query.clone())
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(
                        localized_action(self.locale, "receipt-find", "Find", !self.busy).on_click(
                            cx.listener(|p, _, _, cx| {
                                let query = p.receipt_query.read(cx).query().trim().to_owned();
                                p.load_receipts(None, Some(query), true, false, cx);
                            }),
                        ),
                    )
                    .child(
                        localized_action(self.locale, "receipt-newest", "Newest", !self.busy)
                            .on_click(cx.listener(|p, _, _, cx| {
                                p.load_receipts(None, None, true, false, cx)
                            })),
                    )
                    .child(
                        localized_action(
                            self.locale,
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
                        localized_action(
                            self.locale,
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
                .child(self.t("Rename session"))
                .child(self.title.clone())
                .child(
                    localized_action(
                        self.locale,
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
            form = form.child(self.t("New session"));
            if let Some(entry) = &self.creation {
                return form
                    .child(self.tf(
                        "Creation pending: {id} / {provider}. Retry uses the same ID.",
                        &[("id", &entry.id), ("provider", &entry.provider)],
                    ))
                    .child(
                        localized_action(
                            self.locale,
                            "management-retry-create",
                            "Retry",
                            !self.busy,
                        )
                        .on_click(cx.listener(|panel, _, _, cx| panel.create(cx))),
                    )
                    .child(
                        localized_action(
                            self.locale,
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
            form = form
                .child(self.t("Session title"))
                .child(self.title.clone())
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(self.t("Leave blank for Agent-generated title.")),
                );
        } else {
            form = form.child(self.t("Default Agent and ACP adapter"));
        }
        for provider in &self.providers {
            let id = field(provider, "provider");
            let selected = self.provider.as_deref() == Some(id.as_str());
            let label = format!(
                "{}{}",
                provider_label(&id),
                if provider["available"] == true {
                    String::new()
                } else {
                    format!(" ({})", self.t("adapter not found"))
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
                    form = form.child(div().text_xs().child(self.t(match discovery["status"].as_str() {
                        Some("cliOnly") => "CLI found, but its separate ACP adapter is missing.",
                        Some("configuredPathUnavailable") => "The saved ACP adapter path is unavailable. Correct it or clear it to use PATH.",
                        _ => "ACP adapter not found. Install it separately or enter an existing adapter path.",
                    })));
                    if let Some(package) = discovery["adapterPackage"].as_str() {
                        form = form.child(div().text_xs().child(self.tf("ACP package: {package}. Install separately, then refresh or save its absolute adapter path.", &[("package", package)])));
                    }
                }
                if provider["provider"] == "pi" {
                    form = form.child(div().text_xs().child(self.t("Pi needs an explicit Pi SDK installation and the ACP adapter. Install @earendil-works/pi-coding-agent (>=1.3.0 <2) alongside @openma/pi-acp, sign in with Pi, then test the saved adapter.")));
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
                    form = form.child(
                        self.tf("ACP initialize: {status}", &[("status", &self.t(&status))]),
                    );
                    if probe["shutdownOutcome"].is_string() {
                        form = form.child(self.tf(
                            "Adapter exit: {outcome}",
                            &[(
                                "outcome",
                                &self.t(adapter_exit_label(&probe["shutdownOutcome"])),
                            )],
                        ));
                    }
                    if probe["handshakeVerified"] == true {
                        form = form.child(self.tf(
                            "Protocol {version} · Resume: {resume}",
                            &[
                                ("version", &probe["protocolVersion"].to_string()),
                                (
                                    "resume",
                                    &self.t(if probe["loadSession"] == true {
                                        "supported"
                                    } else {
                                        "not advertised"
                                    }),
                                ),
                            ],
                        ));
                    }
                    if probe["handshakeVerified"] == true {
                        form = form.child(self.tf(
                            "MCP HTTP: {http} · SSE: {sse}",
                            &[
                                (
                                    "http",
                                    &self.t(if probe["mcpHttp"] == true {
                                        "supported"
                                    } else {
                                        "not advertised"
                                    }),
                                ),
                                (
                                    "sse",
                                    &self.t(if probe["mcpSse"] == true {
                                        "supported"
                                    } else {
                                        "not advertised"
                                    }),
                                ),
                            ],
                        ));
                    }
                    if let Some(at) = probe["checkedAt"].as_str() {
                        form = form.child(self.tf("Last checked: {time}", &[("time", at)]));
                    }
                    if let Some(code) = probe["remoteCode"].as_i64() {
                        form = form.child(
                            self.tf("Adapter error code: {code}", &[("code", &code.to_string())]),
                        );
                    }
                    form=form.child(div().text_xs().child(self.t("Tests saved adapter only; login, conversation creation and prompt are not verified.")));
                    if !same {
                        form = form.child(self.t("Save adapter path before testing."));
                    }
                    form = form.child(
                        div()
                            .flex()
                            .gap_1()
                            .child(
                                localized_action(
                                    self.locale,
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
                                localized_action(
                                    self.locale,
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
            form = form
                .child(self.t("Local ACP adapter path (optional)"))
                .child(self.adapter.clone())
                .child(self.t("Paired mobile management access"))
                .child(div().text_xs().text_color(rgb(MUTED)).child(
                    self.t("Applies to authenticated paired or relay devices on this Host."),
                ));
            form = form.child(localized_action(self.locale, "management-mcp-direct", if self.mcp_auto_approve {"Alera MCP direct use: On"} else {"Alera MCP direct use: Off"}, !self.busy)
                .on_click(cx.listener(|panel,_,_,cx|{panel.mcp_auto_approve=!panel.mcp_auto_approve;cx.notify();})))
                .child(div().text_xs().text_color(rgb(MUTED)).child(self.t("Automatically allow known Alera MCP tools and apply validated actions. Other tools keep their own permissions.")));
            form = form.child(localized_action(self.locale, "management-history-search", if self.history_search_enabled {"Agent history search: On"} else {"Agent history search: Off"}, !self.busy)
                .on_click(cx.listener(|panel,_,_,cx|{panel.history_search_enabled=!panel.history_search_enabled;cx.notify();})))
                .child(div().text_xs().text_color(rgb(MUTED)).child(self.t("When enabled, matching historical user-message titles and session IDs may be sent to the management Agent.")));
            for (mode, label) in [
                ("disabled", "Disabled"),
                ("readOnly", "Read only"),
                ("control", "Conversation control"),
                ("review", "Control and approve actions"),
            ] {
                form = form.child(
                    native_components::choice_button(
                        gpui::SharedString::from(format!("management-mobile-{mode}")),
                        self.t(label),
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
            localized_action(
                self.locale,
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
            localized_action(
                self.locale,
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
                    Some("settings" | "openTerminal" | "resumeSession" | "agentMessage" | "terminalInput")
                );
                let details = review_text(&item["action"]);
                let can_approve = known && details.is_some()
                    && (item["action"]["kind"] != "terminalInput" || terminal_input_review_complete(&item["action"]));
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
            if let Some(tool) = &message.tool {
                local.expanded_tools.contains(&tool.key).hash(&mut state);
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
        let footer = history_hash(&(self.fresh, self.busy, self.history_footer_content));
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
            for range in management_center::management_history_rows(&self.messages) {
                let items = &self.messages[range.clone()];
                let layout = Self::history_message_layout(items, local, &self.markdown);
                let index = next.len();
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
                    key: format!("message:{}", items[0].key),
                    members: items.iter().map(|m| m.key.clone()).collect(),
                    range,
                    layout,
                });
            }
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

    fn history_row(&self, target: &str, index: usize, cx: &mut Context<Self>) -> gpui::AnyElement {
        let Some(id) = self.selected.as_ref().filter(|id| id.as_str() == target) else {
            return div().into_any_element();
        };
        let Some(local) = self.local.get(id) else {
            return div().into_any_element();
        };
        let Some(item) = local.history_rows.get(index) else {
            return div().into_any_element();
        };
        #[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
        if let Some(rendered) = &self.smoke_rendered {
            rendered.borrow_mut().push(index);
        }
        let enabled = self.fresh && !self.busy;
        let mut messages = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .px_2()
            .py_1();
        if item.key == "header" {
            let cache = self.caches.get(id);
            if cache.is_some_and(|c| c.has_older && !c.local_limit) {
                messages = messages.child(
                    localized_action(
                        self.locale,
                        "management-older",
                        "Load earlier messages",
                        enabled,
                    )
                    .on_click(cx.listener(|panel, _, _, cx| panel.older(cx))),
                );
            }
            if cache.is_some_and(|c| c.gap || c.pruned || c.local_limit) {
                messages = messages.child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(self.t("Earlier history is unavailable or limited by retention.")),
                );
            }
            return messages.into_any_element();
        }
        if item.key == "footer" {
            let scope = self.scope();
            let live = &self.view["live"];
            if let Some(scope) = scope.as_ref() {
                messages = messages.children(self.reviews(scope, cx));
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
                            .child(self.t("Saved action receipts")),
                    );
                    for receipt in recent {
                        let task_note = match receipt["taskStatus"].as_str() {
                            Some("startObserved") => {
                                "Matching native turn started; end not confirmed."
                            }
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
                                    self.t(&field(receipt, "actionKind")),
                                    self.t(&field(receipt, "status"))
                                ))
                                .child(div().text_xs().child(format!(
                                    "{}\n{}\n{}\n{}",
                                    field(receipt, "updatedAt"),
                                    field(receipt, "actionId"),
                                    field(receipt, "note"),
                                    self.t(task_note)
                                ))),
                        );
                    }
                }
            }
            return messages.into_any_element();
        }
        let range = item.range.clone();
        if range.is_empty() || range.end > self.messages.len() {
            return messages.into_any_element();
        }
        let group_anchor =
            if range.len() > 1 {
                let keys = self.messages[range.clone()]
                    .iter()
                    .filter_map(|message| message.tool.as_ref().map(|tool| tool.key.clone()))
                    .collect::<Vec<_>>();
                let anchor = keys[0].clone();
                let expanded = keys.iter().any(|key| {
                    local.expanded_tool_groups.contains(key) || local.expanded_tools.contains(key)
                });
                let target = id.clone();
                let group_key = anchor.clone();
                let count = keys.len().to_string();
                messages =
                    messages.child(
                        div()
                            .id(gpui::SharedString::from(format!(
                                "management-tool-group-{anchor}"
                            )))
                            .cursor_pointer()
                            .rounded_md()
                            .border_1()
                            .border_color(rgb(BORDER))
                            .bg(rgb(ELEVATED))
                            .p_2()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().text_color(rgb(MUTED)).child(if expanded {
                                "▾"
                            } else {
                                "▸"
                            }))
                            .child(div().flex_1().min_w_0().text_sm().child(
                                self.tf("{count} completed tool calls", &[("count", &count)]),
                            ))
                            .on_click(cx.listener(move |panel, _, _, cx| {
                                if panel.selected.as_deref() != Some(target.as_str()) {
                                    return;
                                }
                                if let Some(local) = panel.local.get_mut(&target) {
                                    let opened = keys.iter().any(|key| {
                                        local.expanded_tool_groups.contains(key)
                                            || local.expanded_tools.contains(key)
                                    });
                                    if opened {
                                        for key in &keys {
                                            local.expanded_tool_groups.remove(key);
                                            local.expanded_tools.remove(key);
                                        }
                                    } else {
                                        if local.expanded_tool_groups.len() >= 256 {
                                            local.dirty_all_tools();
                                            local.expanded_tool_groups.clear();
                                        }
                                        local.expanded_tool_groups.insert(group_key.clone());
                                    }
                                    local.dirty_tool(&group_key);
                                }
                                cx.notify();
                            })),
                    );
                if !expanded {
                    return messages.into_any_element();
                }
                Some(anchor)
            } else {
                None
            };
        for message_index in range {
            let message = &self.messages[message_index];
            if let Some(tool) = &message.tool {
                let expanded = local.expanded_tools.contains(&tool.key);
                let key = tool.key.clone();
                let group = group_anchor.clone();
                let target = id.clone();
                let status = tool.status();
                let color = match status {
                    Some("completed") => 0x73bb89,
                    Some("failed") => 0xe38383,
                    Some("in_progress") => 0x8bb5ed,
                    _ => MUTED,
                };
                let mut row = div()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(BORDER))
                    .bg(rgb(ELEVATED))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id(gpui::SharedString::from(format!(
                                "management-tool-{}",
                                tool.key
                            )))
                            .cursor_pointer()
                            .p_2()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().text_xs().text_color(rgb(color)).child(if expanded {
                                "▾"
                            } else {
                                "▸"
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(div().truncate().child(message.text.clone()))
                                    .child(div().text_xs().text_color(rgb(color)).child(self.tf(
                                        if tool.updates == 1 {
                                            "{status} · {count} event"
                                        } else {
                                            "{status} · {count} events"
                                        },
                                        &[
                                            ("status", &self.t(tool_status(status))),
                                            ("count", &tool.updates.to_string()),
                                        ],
                                    ))),
                            )
                            .on_click(cx.listener(move |panel, _, _, cx| {
                                if panel.selected.as_deref() != Some(target.as_str()) {
                                    return;
                                }
                                if let Some(local) = panel.local.get_mut(&target) {
                                    if let Some(group) = &group {
                                        if !local.expanded_tool_groups.contains(group) {
                                            if local.expanded_tool_groups.len() >= 256 {
                                                local.dirty_all_tools();
                                                local.expanded_tool_groups.clear();
                                            }
                                            local.expanded_tool_groups.insert(group.clone());
                                        }
                                    }
                                    if !local.expanded_tools.remove(&key) {
                                        if local.expanded_tools.len() >= 256 {
                                            local.dirty_all_tools();
                                            local.expanded_tools.clear();
                                        }
                                        local.expanded_tools.insert(key.clone());
                                    }
                                    local.dirty_tool(&key);
                                }
                                cx.notify();
                            })),
                    );
                if expanded {
                    let mut details = div()
                        .p_2()
                        .border_t_1()
                        .border_color(rgb(BORDER))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .text_xs()
                        .child(message.text.clone())
                        .child(
                            div()
                                .text_color(rgb(MUTED))
                                .child(self.t("Reported status history")),
                        );
                    for state in &tool.statuses {
                        details = details.child(format!("• {}", self.t(tool_status(Some(state)))));
                    }
                    if tool.statuses.is_empty() {
                        details = details.child(self.t("No status reported by the Agent."));
                    }
                    if let Some(kind) = &tool.tool_kind {
                        details =
                            details.child(self.tf("Tool type: {kind}", &[("kind", &self.t(kind))]));
                    }
                    if let Some(summary) = &tool.result_summary {
                        let counts = ["text", "diff", "terminal", "other"]
                            .into_iter()
                            .zip(summary)
                            .filter(|(_, count)| **count > 0)
                            .map(|(label, count)| format!("{}: {count}", self.t(label)))
                            .collect::<Vec<_>>();
                        details = details
                            .child(
                                div()
                                    .text_color(rgb(MUTED))
                                    .child(self.t("Latest reported result")),
                            )
                            .child(if counts.is_empty() {
                                self.t("No result items reported in this update.")
                            } else {
                                counts.join(" · ")
                            });
                    }
                    if tool.raw_output_reported {
                        details =
                            details.child(self.t("Raw result reported; content not retained."));
                    }
                    if let Some(call_id) = &tool.id {
                        let copy = call_id.clone();
                        details = details.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(div().flex_1().min_w_0().truncate().child(call_id.clone()))
                                .child(
                                    localized_action(
                                        self.locale,
                                        gpui::SharedString::from(format!(
                                            "management-copy-tool-{}",
                                            tool.key
                                        )),
                                        "Copy ID",
                                        true,
                                    )
                                    .on_click(cx.listener(
                                        move |_, _, _, cx| {
                                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                                copy.clone(),
                                            ));
                                        },
                                    )),
                                ),
                        );
                    }
                    row =
                        row.child(details.child(div().text_color(rgb(MUTED)).child(
                            self.t("Raw input and output are not retained in chat history."),
                        )));
                }
                messages = messages.child(row);
                continue;
            }
            let copy = message.text.clone();
            let message_key = format!("management-message-{id}-{}", message.key);
            let body = self
                .markdown
                .get(&message.text)
                .filter(|_| message.kind == "Agent")
                .map(|(blocks, _)| markdown_blocks(self.locale, blocks, &message_key, cx))
                .unwrap_or_else(|| {
                    div()
                        .text_sm()
                        .child(if message.kind == "Status" {
                            self.status_text(&message.text)
                        } else {
                            message.text.clone()
                        })
                        .into_any_element()
                });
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
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .flex_1()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .child(self.t(message.kind)),
                            )
                            .child(
                                localized_action(
                                    self.locale,
                                    gpui::SharedString::from(format!("{message_key}-copy")),
                                    "Copy",
                                    true,
                                )
                                .on_click(cx.listener(
                                    move |_, _, _, cx| {
                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                            copy.clone(),
                                        ));
                                    },
                                )),
                            ),
                    )
                    .child(body),
            );
        }
        messages.into_any_element()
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
                Ok(choices)
            },
            move |panel, result, _| {
                if !panel.open
                    || panel.mode != Mode::Chat
                    || panel.selected != source
                    || panel.epoch != epoch
                {
                    return;
                }
                if let Ok(choices) = result {
                    if choices.is_empty() {
                        panel.error = Some("No available management Agent.".into());
                    } else {
                        panel.quick_agent_choices = Some(choices);
                    }
                }
            },
            cx,
        );
    }

    fn config_selector(
        &self,
        scope: Option<ManagementScope>,
        archived: bool,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let live = &self.view["live"];
        let pending = live["configChangePending"] == true;
        let enabled = self.fresh
            && !self.busy
            && !pending
            && !archived
            && live["phase"] == "ready"
            && scope.is_some();
        let mut rows = div().flex().flex_col().gap_1();
        let agent_enabled = self.fresh && !self.busy && self.creation.is_none();
        let label = self.tf(
            "Agent: {agent}",
            &[(
                "agent",
                provider_label(&field(&self.view["record"], "provider")),
            )],
        );
        let mut controls = div().flex().flex_wrap().items_center().gap_1().child(
            action(
                "management-agent-selector",
                format!("{label}  ▴"),
                agent_enabled,
            )
            .on_click(cx.listener(|panel, _, _, cx| panel.open_quick_agent_menu(cx))),
        );
        if let Some(choices) = &self.quick_agent_choices {
            let mut menu = div()
                .id("management-quick-agent-options")
                .flex()
                .flex_col()
                .gap_1()
                .max_h(px(140.))
                .overflow_y_scroll();
            for (index, provider) in choices.iter().enumerate() {
                let provider = provider.clone();
                let source = self.selected.clone();
                menu = menu.child(
                    action(
                        gpui::SharedString::from(format!("management-quick-agent-{index}")),
                        self.tf(
                            "New session · {agent}",
                            &[("agent", provider_label(&provider))],
                        ),
                        agent_enabled,
                    )
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        if panel.selected == source
                            && panel
                                .quick_agent_choices
                                .as_ref()
                                .is_some_and(|c| c.contains(&provider))
                        {
                            panel.create_quick_for(Some(provider.clone()), cx);
                        }
                    })),
                );
            }
            rows = rows.child(menu);
        }
        let options = live["configOptions"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        if !options
            .iter()
            .any(|o| o["category"] == "model" || o["id"] == "model")
        {
            let label =
                if self.fresh && matches!(live["phase"].as_str(), Some("stopped" | "failed")) {
                    "Model: resume to check"
                } else if self.fresh && live["phase"] == "ready" {
                    "Model: no options reported"
                } else {
                    "Model: waiting for Agent"
                };
            controls = controls.child(localized_action(
                self.locale,
                "management-model-unavailable",
                label,
                false,
            ));
        }
        if let Some(primary) = options
            .iter()
            .find(|o| o["category"] == "model" || o["id"] == "model")
            .or_else(|| options.first())
        {
            let current = primary["options"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|choice| choice["value"] == primary["currentValue"])
                .map(|choice| field(choice, "name"))
                .unwrap_or_else(|| field(primary, "currentValue"));
            let label = format!("{}: {}  ▾", field(primary, "name"), current);
            controls = controls.child(
                action("management-model-selector", label, enabled).on_click(cx.listener(
                    |panel, _, _, cx| {
                        panel.quick_agent_choices = None;
                        panel.session_options_open = false;
                        panel.config_menu = !panel.config_menu;
                        cx.notify();
                    },
                )),
            );
            if self.config_menu && enabled {
                let mut menu = div()
                    .id("management-model-options")
                    .flex()
                    .flex_col()
                    .gap_1()
                    .max_h(px(180.))
                    .overflow_y_scroll();
                for (option_index, option) in options.iter().enumerate() {
                    let config_id = field(option, "id");
                    if config_id.is_empty() {
                        continue;
                    }
                    menu = menu.child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(field(option, "name")),
                    );
                    for (choice_index, choice) in option["options"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .enumerate()
                    {
                        let value = field(choice, "value");
                        let selected = choice["value"] == option["currentValue"];
                        let label = format!(
                            "{}{}",
                            if selected { "✓ " } else { "" },
                            field(choice, "name")
                        );
                        let target = scope.clone().unwrap();
                        let config_id = config_id.clone();
                        menu = menu.child(
                            action(
                                gpui::SharedString::from(format!(
                                    "management-config-{option_index}-{choice_index}"
                                )),
                                label,
                                !selected && !value.is_empty(),
                            )
                            .on_click(cx.listener(
                                move |panel, _, _, cx| {
                                    panel.change_config_option(
                                        target.clone(),
                                        config_id.clone(),
                                        value.clone(),
                                        cx,
                                    )
                                },
                            )),
                        );
                    }
                }
                rows = rows.child(menu);
            }
        }
        if pending {
            rows = rows.child(div().text_xs().child(self.t("Changing model settings…")));
        }
        if let Some(error) = live["configChangeError"].as_str() {
            rows = rows.child(div().text_xs().child(self.t(error)));
        }
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(rows)
            .child(controls)
            .into_any_element()
    }

    fn chat(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let Some(id) = self.selected.as_ref() else {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(self.t("Create a management session to get started."))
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
        // Keep live status visible even when the localized session title is long.
        let mut header = div().flex().items_center().gap_1().child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(self.display_title(&record)),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(format!(
                            "{} · {}",
                            provider_label(&field(&record, "provider")),
                            self.t(if self.fresh {
                                phase_label(phase)
                            } else {
                                "Reconnecting"
                            })
                        )),
                ),
        );
        if !self.messages.is_empty() {
            let target = id.clone();
            header = header.child(
                localized_action(self.locale, "management-latest", "Latest", true).on_click(
                    cx.listener(move |panel, _, _, cx| {
                        if panel.selected.as_deref() == Some(target.as_str()) {
                            panel.follow = true;
                            cx.notify();
                        }
                    }),
                ),
            );
        }
        if phase_active(phase) {
            if let Some(scope) = scope.clone() {
                header = header.child(
                    localized_action(
                        self.locale,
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
                localized_action(
                    self.locale,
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
        header = header.child(
            icon_button(
                "management-session-options",
                UiIcon::More,
                self.t("Session options"),
                self.session_options_open,
            )
            .disabled(!enabled)
            .on_click(cx.listener(|panel, _, _, cx| {
                panel.session_options_open = !panel.session_options_open;
                panel.quick_agent_choices = None;
                panel.config_menu = false;
                cx.notify();
            })),
        );
        let rename = record.clone();
        let pin = record.clone();
        let archive = record.clone();
        let mut toolbar = div().flex().flex_wrap().gap_1();
        if self.session_options_open {
            toolbar = toolbar
                .child(
                    localized_action(
                        self.locale,
                        "management-rename",
                        "Rename",
                        enabled && !record.is_null(),
                    )
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        panel.session_options_open = false;
                        panel.rename = Some(rename.clone());
                        let placeholder = panel.t("Session title");
                        panel.title.update(cx, |input, cx| {
                            input.set_placeholder(placeholder, cx);
                            input.set_query(rename["title"].as_str().unwrap_or_default(), cx);
                        });
                        panel.mode = Mode::Rename;
                        cx.notify();
                    })),
                )
                .child(
                    localized_action(
                        self.locale,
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
                    localized_action(
                        self.locale,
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
            if self.view["receiptArchiveVersion"] == 1 {
                toolbar = toolbar.child(
                    localized_action(
                        self.locale,
                        "management-receipt-history",
                        "Operation history",
                        enabled,
                    )
                    .on_click(cx.listener(|panel, _, _, cx| panel.open_receipts(cx))),
                );
            }
        }
        let Some(local) = self.local.get(id) else {
            return div().child(header).child(toolbar).into_any_element();
        };
        let target = id.clone();
        let messages = gpui::list(
            local.history_list.clone(),
            cx.processor(move |panel, index: usize, _, cx| panel.history_row(&target, index, cx)),
        )
        .flex_1()
        .min_h_0()
        .w_full();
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
                .child(self.t("Previous prompt outcome unknown. Inspect before retrying."))
                .child(
                    localized_action(
                        self.locale,
                        "management-dismiss-unknown",
                        "Dismiss warning",
                        enabled,
                    )
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        if let Some(local) = panel.local.get_mut(&target) {
                            local.unknown_prompt = false;
                        }
                        cx.notify();
                    })),
                );
        }
        if !archived {
            let input_id = id.clone();
            composer = composer
                .child(
                    div()
                        .on_key_down(cx.listener(
                            move |panel, event: &gpui::KeyDownEvent, window, cx| {
                                let Some(local) = panel.local.get(&input_id) else {
                                    return;
                                };
                                let input = local.draft.read(cx);
                                let key = &event.keystroke;
                                if panel.selected.as_deref() != Some(input_id.as_str())
                                    || !input.focus_handle(cx).is_focused(window)
                                    || input.composing()
                                    || key.modifiers.shift
                                    || key.modifiers.control
                                    || key.modifiers.alt
                                    || key.modifiers.platform
                                    || key.modifiers.function
                                    || (key.key != "enter" && key.key != "return")
                                {
                                    return;
                                }
                                panel.submit_draft(window, cx);
                                cx.stop_propagation();
                            },
                        ))
                        .child(local.draft.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(self.t("Enter to send · Shift+Enter for newline")),
                );
            if self.pending_send.is_some() {
                composer = composer.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(div().flex_1().child(self.t("Starting Agent…")))
                        .child(
                            localized_action(
                                self.locale,
                                "management-cancel-pending-send",
                                "Cancel send",
                                true,
                            )
                            .on_click(cx.listener(
                                |panel, _, _, cx| {
                                    panel.pending_send = None;
                                    cx.notify();
                                },
                            )),
                        ),
                );
            } else if matches!(phase, "running" | "queued") {
                if let Some(scope) = scope {
                    let turn = field(live, "turnId");
                    composer = composer.child(
                        localized_action(
                            self.locale,
                            "management-cancel",
                            "Cancel turn",
                            enabled && !turn.is_empty(),
                        )
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            panel.scoped(scope.clone(), "cancel", json!({"turnId":turn}), cx)
                        })),
                    );
                }
            } else {
                composer = composer.child(
                    localized_action(self.locale, "management-send", "Send", self.can_submit(cx))
                        .on_click(
                            cx.listener(|panel, _, window, cx| panel.submit_draft(window, cx)),
                        ),
                );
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
            chat =
                chat.child(div().text_xs().child(
                    self.t("Original creation outcome is unknown. Create a separate session."),
                ));
        }
        if record["nativeSessionId"].is_string()
            && !phase_active(phase)
            && !archived
            && self.view["canResume"] == false
        {
            chat = chat.child(
                div()
                    .text_xs()
                    .child(self.t("Adapter cannot resume the original conversation.")),
            );
        }
        if phase == "stopping" {
            chat = chat.child(
                div()
                    .text_xs()
                    .child(self.t("Closing adapter and preserving the original conversation…")),
            );
        }
        if !phase_active(phase)
            && live["shutdownOutcome"].is_string()
            && live["shutdownOutcome"] != "graceful"
        {
            chat = chat.child(div().text_xs().child(self.tf(
                "Adapter exit was not confirmed graceful: {outcome}. Native history may be incomplete; Resume uses the original session only.",
                &[("outcome", &self.t(adapter_exit_label(&live["shutdownOutcome"])))]
            )));
        }
        if phase == "failed"
            && record["nativeSessionId"].is_string()
            && self.view["canResume"] == true
        {
            chat = chat.child(div().text_xs().child(self.t(
                if live["failureStage"] == "sessionLoad" {
                    "Original session could not be loaded. Saved history is retained; Resume retries only that conversation."
                } else {
                    "The original session is retained. Resume retries only that conversation."
                }
            )));
        }
        if let Some(error) = live["error"].as_str() {
            chat = chat.child(div().text_xs().child(error.to_owned()));
        }
        if live["historyError"] == true {
            let target = id.clone();
            chat = chat.child(
                localized_action(
                    self.locale,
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
        chat.child(messages)
            .child(composer)
            .child(self.config_selector(self.scope(), archived, cx))
            .into_any_element()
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
        let bots_mode = self.mode == Mode::Bots;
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
                            .child(if bots_mode { bot_text(self.locale, "Bots") } else { self.t("Management Agent") }),
                    )
                    .when(self.bots.bridge.is_some(), |header| header.child(
                        native_components::compact_action(
                            "management-bots-mode",
                            bot_text(self.locale, if bots_mode { "Sessions" } else { "Bots" }),
                            !self.busy && self.pending_send.is_none(),
                        ).on_click(cx.listener(|panel, _, _, cx| {
                            if panel.mode == Mode::Bots { panel.leave_bots_mode(cx); }
                            else { panel.enter_bots_mode(cx); }
                        }))
                    ))
                    .when(!bots_mode, |header| header.child(
                        icon_button(
                            "management-refresh",
                            UiIcon::Refresh,
                            self.t("Refresh"),
                            false,
                        )
                        .disabled(self.busy)
                        .on_click(cx.listener(|panel, _, _, cx| {
                            panel.list_due = true;
                            panel.history_due = true;
                            panel.last_sync_failure = None;
                            panel.refresh(cx);
                        })),
                    ))
                    .when(!bots_mode, |header| header.child(
                        icon_button(
                            "management-new",
                            UiIcon::Add,
                            self.t("New session (default Agent)"),
                            false,
                        )
                        .disabled(self.busy)
                        .on_click(cx.listener(|panel, _, _, cx| panel.create_quick(cx))),
                    ))
                    .when(!bots_mode, |header| header.child(
                        icon_button(
                            "management-settings",
                            UiIcon::Settings,
                            self.t("Settings"),
                            self.mode == Mode::Settings,
                        )
                        .disabled(self.busy)
                        .on_click(
                            cx.listener(|panel, _, _, cx| panel.open_form(Mode::Settings, cx)),
                        ),
                    ))
                    .child(
                        icon_button(
                            "management-expand",
                            if self.expanded {
                                UiIcon::PanelRight
                            } else {
                                UiIcon::Maximize
                            },
                            self.t(if self.expanded {
                                "Compact panel"
                            } else {
                                "Expand panel"
                            }),
                            self.expanded,
                        )
                        .on_click(cx.listener(|panel, _, _, cx| {
                            panel.expanded = !panel.expanded;
                            cx.notify();
                        })),
                    )
                    .child(
                        icon_button("management-close", UiIcon::Close, self.t("Close"), false)
                            .on_click(cx.listener(|panel, _, _, cx| panel.toggle(cx))),
                    ),
            );
        if bots_mode {
            return panel.child(self.render_bots_mode(w >= 680.0, cx)).into_any_element();
        }
        if self.busy {
            panel = panel.child(
                div()
                    .text_xs()
                    .px_2()
                    .child(self.t("Request in progress...")),
            );
        }
        if let Some(warning) = self.sync_warning {
            panel = panel.child(div().text_xs().px_2().child(self.t(warning)));
        }
        if let Some(error) = &self.error {
            panel = panel.child(
                div()
                    .text_xs()
                    .px_2()
                    .text_color(rgb(0xe38383))
                    .child(self.t(error)),
            );
        }
        if self.mode == Mode::Receipts {
            return panel
                .child(
                    localized_action(
                        self.locale,
                        "management-receipt-back",
                        "Back to conversation",
                        true,
                    )
                    .on_click(cx.listener(|p, _, _, cx| {
                        p.mode = Mode::Chat;
                        p.receipt_page = Value::Null;
                        p.receipt_back.clear();
                        cx.notify();
                    })),
                )
                .child(self.receipt_archive(cx))
                .into_any_element();
        }
        if matches!(self.mode, Mode::Create | Mode::Rename | Mode::Settings) {
            return panel
                .child(
                    localized_action(
                        self.locale,
                        "management-form-back",
                        "Back to conversation",
                        true,
                    )
                    .on_click(cx.listener(|panel, _, _, cx| {
                        panel.mode = Mode::Chat;
                        cx.notify();
                    })),
                )
                .child(self.form(cx))
                .into_any_element();
        }
        if self.mode == Mode::Chat || self.expanded && w >= 680. {
            if let Some(target) = self.focus_new_draft.take() {
                let owner = cx.entity().downgrade();
                window.defer(cx, move |window, cx| {
                    if let Some(panel) = owner.upgrade() {
                        panel.update(cx, |panel, cx| {
                            if panel.open
                                && panel.mode == Mode::Chat
                                && panel.selected.as_deref() == Some(target.as_str())
                            {
                                if let Some(local) = panel.local.get(&target) {
                                    window.focus(&local.draft.read(cx).focus_handle(cx), cx);
                                }
                            }
                        });
                    }
                });
            }
            self.sync_history_rows();
            if self.follow {
                self.follow = false;
                if let Some(local) = self.selected.as_deref().and_then(|id| self.local.get(id)) {
                    local.history_list.set_follow_mode(gpui::FollowMode::Tail);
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
                self.t("Back to conversation")
            } else {
                self.sessions
                    .iter()
                    .find(|row| row["record"]["id"].as_str() == self.selected.as_deref())
                    .map(|row| format!("{} v", self.display_title(&row["record"])))
                    .unwrap_or_else(|| self.t("Choose session"))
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
            let mut sidebar = panel.read(cx).projects_bots_snapshot();
            cx.observe(&panel, move |_, panel, cx| {
                let next = panel.read(cx).projects_bots_snapshot();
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
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                icon_button(
                    "native-management-agent-dock",
                    UiIcon::Bot,
                    &management_tr(self.settings_menu_locale, "Management Agent"),
                    false,
                )
                .on_click(cx.listener(|view, _, _, cx| view.toggle_management_panel(cx))),
            )
            .child(
                native_components::compact_action(
                    "native-management-bots-dock",
                    bot_text(self.settings_menu_locale, "Bots"),
                    self.runtime_bridge.is_some(),
                ).on_click(cx.listener(|view, _, _, cx| view.open_management_bots(cx)))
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
