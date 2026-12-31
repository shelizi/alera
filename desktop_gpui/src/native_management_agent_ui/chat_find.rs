//! Find in one chat. Matches are messages, so they stay put while text grows.
use super::{
    transcript_rows::{transcript_rows, RowKind, TranscriptRow},
    *,
};
use gpui::{actions, KeyBinding};

actions!(
    alera_bot_chat,
    [
        ShowChatFind,
        ShowRoomSearch,
        NextChatMatch,
        PreviousChatMatch,
        HideChatFind
    ]
);

pub(crate) fn bind_chat_keys(cx: &mut gpui::App) {
    for context in [
        "AleraManagementAgent",
        "AleraManagementAgent > Input",
        "AleraBotChatFind > Input",
    ] {
        cx.bind_keys([
            KeyBinding::new("ctrl-f", ShowChatFind, Some(context)),
            KeyBinding::new("cmd-f", ShowChatFind, Some(context)),
        ]);
    }
    for context in [
        "AleraManagementAgent > AleraManagementRoom",
        "AleraManagementAgent > AleraManagementRoom > Input",
    ] {
        cx.bind_keys([
            KeyBinding::new("ctrl-f", ShowRoomSearch, Some(context)),
            KeyBinding::new("cmd-f", ShowRoomSearch, Some(context)),
        ]);
    }
    let find = Some("AleraBotChatFind > Input");
    cx.bind_keys([
        KeyBinding::new("enter", NextChatMatch, find),
        KeyBinding::new("shift-enter", PreviousChatMatch, find),
        KeyBinding::new("escape", HideChatFind, find),
        KeyBinding::new("escape", HideChatFind, Some("AleraBotChatFind")),
    ]);
}

pub(super) struct ChatFind {
    pub(super) input: Entity<QuickOpenInput>,
    pub(super) results: FindResults,
    revision: Option<u64>,
    /// The current match has to be opened and scrolled to.
    reveal: bool,
}

#[derive(Default)]
pub(super) struct FindResults {
    query: String,
    /// Keys of the matching messages, oldest first.
    pub(super) keys: Vec<String>,
    pub(super) current: usize,
}

impl FindResults {
    /// Returns whether another message became the current match.
    fn update(&mut self, messages: &[ManagementMessage], query: &str) -> bool {
        let before = self.keys.get(self.current).cloned();
        let needle = query.trim().to_lowercase();
        let same = self.query == needle;
        self.keys = if needle.is_empty() {
            Vec::new()
        } else {
            messages
                .iter()
                .filter(|message| message.kind != "Status")
                .filter(|message| message.text.to_lowercase().contains(&needle))
                .map(|message| message.key.clone())
                .collect()
        };
        self.query = needle;
        let kept = before
            .as_ref()
            .filter(|_| same)
            .and_then(|key| self.keys.iter().position(|known| known == key));
        // A new search starts at the newest message.
        self.current = kept.unwrap_or_else(|| self.keys.len().saturating_sub(1));
        !self.keys.is_empty() && kept.is_none()
    }

    fn step(&mut self, forward: bool) {
        let count = self.keys.len();
        if count > 0 {
            self.current = (self.current + if forward { 1 } else { count - 1 }) % count;
        }
    }
}

impl NativeManagementPanel {
    pub(super) fn show_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode != Mode::Chat && !self.spreads() || self.selected.is_none() {
            return;
        }
        if self.find.is_none() {
            let hint = chat_text(self.locale, "Find in Chat");
            let input = cx.new(|cx| QuickOpenInput::with_placeholder(hint, cx));
            cx.observe(&input, |_, _, cx| cx.notify()).detach();
            self.find = Some(ChatFind {
                input,
                results: FindResults::default(),
                revision: None,
                reveal: false,
            });
        }
        if let Some(find) = &self.find {
            find.input
                .clone()
                .update(cx, |input, cx| input.focus_native_form(window, cx));
        }
        self.load_for_find(cx);
        cx.notify();
    }

    pub(super) fn hide_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find = None;
        self.focus_new_draft = None;
        let target = self.selected.clone();
        let owner = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            if let (Some(panel), Some(target)) = (owner.upgrade(), target.as_deref()) {
                panel.update(cx, |panel, cx| {
                    if panel.open
                        && panel.mode == Mode::Chat
                        && panel.find.is_none()
                        && panel.selected.as_deref() == Some(target)
                    {
                        if let Some(local) = panel.local.get(target) {
                            local.draft.clone().update(cx, |input, cx| {
                                input.focus_native_form(window, cx);
                            });
                        }
                    }
                });
            }
        });
        cx.notify();
    }

    pub(super) fn step_find(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(find) = &mut self.find {
            find.results.step(forward);
            find.reveal = true;
        }
        cx.notify();
    }

    fn found_message(&self) -> Option<usize> {
        let results = &self.find.as_ref()?.results;
        let key = results.keys.get(results.current)?;
        self.messages.iter().position(|message| message.key == *key)
    }

    /// Runs before the rows are laid out, so a hidden match can open them.
    pub(super) fn prepare_find(&mut self, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else {
            return;
        };
        let input = find.input.read(cx);
        if !input.composing()
            && (find.revision != Some(self.history_revision)
                || input.query().trim().to_lowercase() != find.results.query)
        {
            find.reveal |= find.results.update(&self.messages, input.query());
            find.revision = Some(self.history_revision);
        }
        if !find.reveal {
            return;
        }
        let Some(at) = self.found_message() else {
            return;
        };
        let messages = self.messages.clone();
        let live = self.turn_live();
        let work = self.chat_work().cloned();
        let chat = self.selected.clone().unwrap_or_default();
        let is_worker = |action: &str| {
            work.as_ref()
                .is_some_and(|work| work.of_action(&chat, action).is_some())
        };
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get_mut(id)) else {
            return;
        };
        let rows = transcript_rows(
            &messages,
            live,
            &|key| local.chat.open_turns.contains(key),
            &is_worker,
        );
        let shown = |rows: &[TranscriptRow]| rows.iter().find(|row| row.covers(at)).cloned();
        let mut rows = rows;
        // A line of quiet turns opens to single lines, and one of them again.
        for _ in 0..2 {
            if shown(&rows).is_some() {
                break;
            }
            let hides = |row: &&TranscriptRow| {
                let folds = matches!(
                    row.kind,
                    RowKind::Turn { .. } | RowKind::Routine { .. } | RowKind::Routines { .. }
                );
                folds && row.range.contains(&at) && !local.chat.open_turns.contains(&row.key)
            };
            let Some(key) = rows.iter().find(hides).map(|row| row.key.clone()) else {
                break;
            };
            local.chat.open_turns.insert(key);
            local.history_revision = None;
            let open = &local.chat.open_turns;
            rows = transcript_rows(&messages, live, &|key| open.contains(key), &is_worker);
        }
        let row = shown(&rows);
        // A thought opens with the first of its neighbors, wherever it is.
        let thought = (messages[at].kind == "Thought").then(|| {
            let start = messages[..at]
                .iter()
                .rposition(|message| message.kind != "Thought");
            messages[start.map_or(0, |before| before + 1)].key.clone()
        });
        if thought.is_some_and(|key| local.chat.open_thoughts.insert(key)) {
            self.sync_markdown(cx);
            if let Some(find) = &mut self.find {
                find.revision = Some(self.history_revision);
            }
        }
        let Some(row) = row else {
            return;
        };
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get_mut(id)) else {
            return;
        };
        let first = messages[row.range.start].key.clone();
        match row.kind {
            RowKind::Tools if row.range.len() > 1 => {
                local.expand_group(&first);
                local.history_revision = None;
            }
            RowKind::Message if messages[at].starts_turn() => {
                if local.chat.full_prompts.insert(first) {
                    local.history_revision = None;
                }
            }
            _ => {}
        }
    }

    /// Runs after the rows are laid out.
    pub(super) fn reveal_find(&mut self) {
        if !self.find.as_ref().is_some_and(|find| find.reveal) {
            return;
        }
        let at = self.found_message();
        if let Some(find) = &mut self.find {
            find.reveal = false;
        }
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get(id)) else {
            return;
        };
        let row = at.and_then(|at| {
            local
                .chat
                .rows
                .iter()
                .position(|row| row.covers(at))
                // The activity line shows the thoughts at the end.
                .or(Some(local.chat.rows.len()))
        });
        if let Some(row) = row {
            self.follow = false;
            local.history_list.pause_following_tail();
            local.history_list.scroll_to(gpui::ListOffset {
                item_ix: row + 1,
                offset_in_item: px(0.),
            });
        }
    }

    pub(super) fn is_found(&self, messages: &[ManagementMessage]) -> bool {
        self.find.as_ref().is_some_and(|find| {
            let key = find.results.keys.get(find.results.current);
            key.is_some_and(|key| messages.iter().any(|message| message.key == *key))
        })
    }

    fn earlier_page(&self) -> Option<(String, ManagementCache, u64)> {
        let id = self.selected.clone()?;
        let cache = self.caches.get(&id)?;
        (cache.has_older && !cache.local_limit).then_some(())?;
        Some((id, cache.clone(), cache.before()?))
    }

    /// Reads what is not loaded yet, page by page, while the bar is open. The
    /// chat stays usable, because this is not a request of the person.
    pub(super) fn load_for_find(&mut self, cx: &mut Context<Self>) {
        if self.find.is_none() || self.busy || self.polling || !self.fresh || !self.open {
            return;
        }
        let Some((id, cache, before)) = self.earlier_page() else {
            return;
        };
        // Polling waits, so the page fits the history it was asked for.
        self.polling = true;
        let epoch = self.epoch;
        let relay = self.relay.clone();
        let target = id.clone();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    let page = relay.request(
                        "sessionHistory",
                        json!({"managementSessionId":target,"beforeSequence":before,"limit":64}),
                    )?;
                    cache.prepare_older_page(&target, &page, before)
                })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                panel.polling = false;
                if panel.epoch != epoch || panel.busy {
                    return;
                }
                let Ok(cache) = result else {
                    return;
                };
                let messages = cache.message_snapshot();
                if !std::sync::Arc::ptr_eq(&messages, &panel.messages) {
                    panel.messages = messages;
                    panel.sync_markdown(cx);
                }
                panel.caches.put(id, cache);
                cx.notify();
                if panel.turn_live() {
                    panel.refresh(cx);
                } else {
                    panel.load_for_find(cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn find_bar(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let find = self.find.as_ref()?;
        let results = &find.results;
        let mut note = if results.query.is_empty() {
            String::new()
        } else if results.keys.is_empty() {
            chat_text(self.locale, "No matches")
        } else {
            chat_template(
                self.locale,
                "{current} of {count}",
                "current",
                &(results.current + 1).to_string(),
            )
            .replace("{count}", &results.keys.len().to_string())
        };
        if self.earlier_page().is_some() {
            let loading = chat_text(self.locale, "Loading earlier messages…");
            note = if note.is_empty() {
                loading
            } else {
                format!("{note} · {loading}")
            };
        }
        let button = |id: &'static str, kind, label: &str, enabled: bool| {
            icon_button(id, kind, chat_text(self.locale, label), false).disabled(!enabled)
        };
        let any = !results.keys.is_empty();
        Some(
            div().flex().justify_end().px_2().child(
                div()
                    .key_context("AleraBotChatFind")
                    .flex()
                    .items_center()
                    .gap_1()
                    .p_1()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(BORDER_ACTIVE))
                    .bg(rgb(ELEVATED))
                    .child(div().w(px(180.)).child(find.input.clone()))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(note))
                    .child(
                        button(
                            "management-find-previous",
                            UiIcon::ChevronUp,
                            "Previous Match",
                            any,
                        )
                        .on_click(cx.listener(|panel, _, _, cx| panel.step_find(false, cx))),
                    )
                    .child(
                        button(
                            "management-find-next",
                            UiIcon::ChevronDown,
                            "Next Match",
                            any,
                        )
                        .on_click(cx.listener(|panel, _, _, cx| panel.step_find(true, cx))),
                    )
                    .child(
                        button("management-find-close", UiIcon::Close, "Close", true)
                            .on_click(cx.listener(|panel, _, window, cx| panel.hide_find(window, cx))),
                    ),
            ),
        )
    }
}

#[cfg(test)]
#[test]
fn management_bot_chat_find_keeps_its_place_while_history_arrives() {
    let row = |key: &str, kind, text: &str| ManagementMessage {
        key: key.into(),
        kind,
        text: text.into(),
        ..Default::default()
    };
    let mut messages = vec![
        row("3", "You", "Fix the Scroll"),
        row("4", "Thought", "scroll offset"),
        row("5", "Status", "Turn: scroll"),
        row("6", "Tool", "Read scroll.dart"),
        row("7", "Agent", "Done"),
    ];
    let mut find = FindResults::default();
    assert!(!find.update(&messages, "  "));
    assert!(find.update(&messages, "SCROLL"));
    assert_eq!((find.keys.join(","), find.current), ("3,4,6".into(), 2));
    find.step(true);
    assert_eq!(find.current, 0);
    find.step(false);
    find.step(false);
    assert_eq!(find.current, 1);
    messages.insert(0, row("1", "Agent", "Scrolling"));
    assert!(
        !find.update(&messages, "scroll"),
        "stays at the same message"
    );
    assert_eq!((find.keys.len(), find.current), (4, 2));
    assert!(find.update(&messages, "done"));
    assert!(!find.update(&messages, "absent") && find.keys.is_empty());
    find.step(true);
}
