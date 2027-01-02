//! How one message of the group chat looks. Everything about it lies in its
//! card: the heading, the words, the files, and then what became of it.
use super::{
    center_tabs::BotChatEvent,
    markdown_view::markdown_blocks,
    rooms_accept::evidence,
    rooms_close_question::{
        asks_to_close, card_choice_words, host_words, is_no_answer, own_answer_words,
    },
    rooms_kinds::EntryKind,
    rooms_peer,
    rooms_question_view::with_copy,
    rooms_relations::card_answer_question,
    rooms_undo::taken_back_label,
    rooms_view::{event_tint, said_start, LINK},
    transcript_view::column,
    *,
};
use alera_gpui_desktop::editor_chat_context::{split_editor_context, words_only};
use alera_gpui_desktop::{
    management_bot_schedules::local_time,
    management_bot_work::AssignmentState,
    management_rooms::{RoomAuthor, RoomMessage, RoomSent},
};

impl NativeManagementPanel {
    pub(super) fn room_entry(&self, index: usize, cx: &mut Context<Self>) -> gpui::AnyElement {
        let Some(message) = self.rooms.page.messages.get(index) else {
            return self.room_live_entry(index, cx);
        };
        // It keeps its row, so nothing else moves and reading goes on from it.
        if self.rooms.accepted.contains_key(&message.id) {
            return div().w_full().into_any_element();
        }
        if card_answer_question(&self.rooms.page.messages, &message.id).is_some() {
            return div().w_full().into_any_element();
        }
        if self.is_folded(message) {
            return self.folded_entry(message, cx);
        }
        self.message_entry(message, false, cx)
    }

    /// `peeked` when it is shown above the chat, where only what waits for the
    /// user can be done.
    pub(super) fn message_entry(
        &self,
        message: &RoomMessage,
        peeked: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let page = self.rooms.page_with(&message.id);
        let mine = message.author == RoomAuthor::User;
        let worker = message
            .assignment_id
            .as_ref()
            .and_then(|id| page.workers.get(id));
        let open = self.worker_link(message);
        let to_worker = |part: &str, line: gpui::Div, cx: &mut Context<Self>| {
            let line = line.id(gpui::SharedString::from(format!(
                "room-worker-{part}-{}",
                message.id
            )));
            let Some((workspace, tab)) = open.clone() else {
                return line;
            };
            let label = self.t(super::rooms_view::link_label(message));
            line.cursor_pointer()
                .hover(|style| style.text_color(rgb(TEXT)))
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
                })
                .on_click(cx.listener(move |panel, _, _, cx| {
                    panel.rooms.peek = None;
                    cx.emit(BotChatEvent::OpenWorker {
                        workspace: workspace.clone(),
                        tab: tab.clone(),
                    });
                }))
        };
        let linked = if open.is_some() { LINK } else { MUTED };
        let kind = EntryKind::of(message);
        let tint = match message.event {
            None => kind.tint().unwrap_or(MUTED),
            _ => event_tint(page.happened(message).and_then(|(_, state)| state)),
        };
        let when = local_time(message.created_at.as_deref()).unwrap_or_default();
        let muted = || div().min_w_0().text_xs().text_color(rgb(MUTED));
        let mut entry = div().min_w_0().flex().flex_col().gap(px(2.));
        let project = self.room_name(&message.project_id);
        let project = project
            .filter(|_| {
                peeked
                    || self.shows_all_projects()
                    || self.room_host_name(&message.project_id).is_some()
            })
            .map(|name| {
                let id = message.project_id.clone();
                if peeked {
                    return muted()
                        .truncate()
                        .child(format!("# {name}"))
                        .into_any_element();
                }
                muted()
                    .id(gpui::SharedString::from(format!(
                        "room-project-{}",
                        message.id
                    )))
                    .truncate()
                    .cursor_pointer()
                    .hover(|style| style.text_color(rgb(TEXT)))
                    .child(format!("# {name}"))
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        panel.open_room(Some(id.clone()), cx);
                    }))
                    .into_any_element()
            });
        // Never cut: without it progress would look like a result.
        let progress = kind == EntryKind::Progress;
        let label = match progress {
            true => Some("Progress, Not the Result"),
            false => page.happened(message).map(|(label, _)| label),
        };
        let label = label.map(|label| {
            let label = muted().text_color(rgb(tint)).child(self.t(label));
            if progress {
                label.flex_shrink_0()
            } else {
                label.truncate()
            }
        });
        // Where there is little room, they get a line of their own.
        let narrow = self.rooms.narrow.get() && label.is_some();
        let from = message
            .from
            .as_deref()
            .filter(|name| !name.is_empty())
            .map(|name| {
                muted()
                    .child(self.tf("From {name}", &[("name", name)]))
                    .into_any_element()
            });
        let about = label.into_iter().map(IntoElement::into_any_element);
        let about = about.chain(project).chain(from);
        let about = about.collect::<Vec<_>>();
        let (beside, below) = if narrow {
            (Vec::new(), about)
        } else {
            (about, Vec::new())
        };
        let glyph = match message.author {
            RoomAuthor::User => None,
            RoomAuthor::Worker if kind == EntryKind::Progress => Some(UiIcon::More),
            RoomAuthor::Bot => Some(UiIcon::Bot),
            RoomAuthor::Worker => Some(UiIcon::Terminal),
        };
        // Who speaks stays readable where the rest has no room.
        let name = div()
            .flex_shrink_0()
            .max_w(gpui::relative(if progress && !narrow { 0.3 } else { 0.6 }))
            .truncate()
            .font_weight(gpui::FontWeight::MEDIUM);
        let name = match message.author {
            RoomAuthor::User => {
                let name = name.text_color(rgb(tint)).child(self.t("You"));
                name.into_any_element()
            }
            RoomAuthor::Bot => name.child(message.author_name.clone()).into_any_element(),
            RoomAuthor::Worker => {
                let name = name.child(message.author_name.clone());
                to_worker("name", name, cx).into_any_element()
            }
        };
        entry = entry.child(
            div()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(6.))
                .children(glyph.map(|glyph| icon(glyph, 14., tint).flex_shrink_0()))
                .child(name)
                .children(beside)
                .child(div().flex_1())
                .child(muted().flex_shrink_0().child(when))
                .child(self.entry_buttons(message, peeked, cx))
                .children(self.fold_button(message, cx).filter(|_| !peeked)),
        );
        if narrow {
            let line = div().min_w_0().flex().items_center().gap(px(6.));
            entry = entry.child(line.pl(px(20.)).children(below));
        }
        let quote = message.quote.clone().or_else(|| {
            let answered = page.message(message.reply_to.as_deref()?)?;
            Some((answered.author_name.clone(), answered.text.clone()))
        });
        let also = message.also_answers.iter().cloned();
        let quotes = also.map(|(id, author, text)| (Some(id), author, text));
        let quotes: Vec<_> = quotes
            .chain(quote.map(|(author, text)| (None, author, text)))
            .collect();
        // A card with the title of its work has said what its quote repeats, so
        // that one waits for a click on the title.
        let titled = message.event.is_some()
            && worker.is_some_and(|worker| {
                let title = message.work_title.as_ref().unwrap_or(&worker.title);
                !title.is_empty()
            });
        let hides = titled && !peeked && !quotes.is_empty();
        let shown = match hides && !self.rooms.unfolded.contains(&message.id) {
            true => Vec::new(),
            false => quotes,
        };
        for (other, mut author, text) in shown {
            if author == "You" {
                author = self.t("You");
            }
            let line = muted()
                .id(gpui::SharedString::from(match &other {
                    Some(other) => format!("room-quote-{}-{other}", message.id),
                    None => format!("room-quote-{}", message.id),
                }))
                .when(!mine, |line| line.ml(px(20.)))
                .max_w_full()
                .pl_2()
                .border_l_2()
                .border_color(rgb(BORDER_ACTIVE))
                .truncate()
                .child(format!(
                    "{author}: {}",
                    card_choice_words(
                        self.locale,
                        &page.messages,
                        other.as_deref().or(message.reply_to.as_deref()),
                        &text,
                    )
                    .unwrap_or_else(|| said_start(&host_words(self.locale, &text)))
                ));
            let source = other
                .or_else(|| message.reply_to.clone())
                .filter(|id| peeked || page.message(id).is_some() || self.shows_relations());
            entry = entry.child(match source {
                Some(source) => {
                    let label = self.t("Go to Original Message");
                    line.cursor_pointer()
                        .hover(|style| style.text_color(rgb(TEXT)))
                        .tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(label.clone())
                                .build(window, cx)
                        })
                        .on_click(cx.listener(move |panel, _, _, cx| match peeked {
                            true => panel.peek_message(&source, cx),
                            false => panel.go_to_message(source.clone(), cx),
                        }))
                }
                None => line,
            });
        }
        if let (Some(worker), Some(_)) = (worker, message.event) {
            let title = message.work_title.as_ref().unwrap_or(&worker.title);
            let title = [title, &worker.workspace_name]
                .into_iter()
                .filter(|part| !part.is_empty())
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(" · ");
            let title = muted().truncate().text_color(rgb(linked)).child(title);
            // The name of the worker still leads to its Terminal.
            let title = if hides {
                let id = message.id.clone();
                let label = match self.rooms.unfolded.contains(&message.id) {
                    true => self.t("Hide Message"),
                    false => self.t("Show Message"),
                };
                title
                    .id(gpui::SharedString::from(format!(
                        "room-work-title-{}",
                        message.id
                    )))
                    .cursor_pointer()
                    .text_color(rgb(LINK))
                    .hover(|style| style.text_color(rgb(TEXT)))
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
                    })
                    .on_click(cx.listener(move |panel, _, _, cx| panel.toggle_folded(&id, cx)))
            } else {
                to_worker("title", title, cx)
            };
            entry = entry.child(div().max_w_full().min_w_0().flex().pl(px(20.)).child(title));
            let chosen = self.remote_model_note(worker);
            entry = entry.children(chosen.map(|note| muted().pl(px(20.)).child(note)));
            entry = entry.children(self.remote_status_note(worker).map(|note| {
                muted()
                    .pl(px(20.))
                    .text_color(rgb(AGENT_BLOCKED))
                    .child(note)
            }));
        }
        let owner = worker.filter(|_| page.is_newest_of_worker(message, &self.rooms.accepted));
        entry = entry.children(
            owner
                .and_then(|worker| self.peer_owner_note(worker))
                .map(|note| muted().pl(px(20.)).child(note)),
        );
        entry = entry.children(
            owner
                .and_then(|worker| self.external_lines(worker))
                .map(|lines| lines.pl(px(20.))),
        );
        entry = entry.children(
            owner
                .and_then(|worker| self.external_commands_view(worker, cx))
                .map(|commands| commands.pl(px(20.))),
        );
        let away = message
            .while_away
            .then(|| local_time(message.remote_at.as_deref()));
        entry = entry.children(away.flatten().map(|time| {
            let words = self.tf(
                "Happened at {time}, while this computer was not connected.",
                &[("time", &time)],
            );
            muted().pl(px(20.)).child(words)
        }));
        // The start only repeats the title above.
        let started = worker.is_some_and(|worker| {
            message.event == Some(AssignmentState::Running)
                || message.event == Some(AssignmentState::Preparing) && worker.external.is_some()
        });
        let key = format!("room-{}", message.id);
        let files = self.sent_files(&self.rooms.files, &key, &message.files(), cx);
        // The words of the question are in its card.
        if let Some(asked) = &message.question {
            entry = entry.child(self.room_question(message, asked, false, peeked, cx));
        } else if let Some(handoff) = &message.handoff {
            entry = entry.child(self.handoff_card(message, handoff, cx));
        } else if !started && (!message.text.is_empty() || files.is_some() && mine) {
            entry = entry.child(self.room_words(message, cx));
        }
        if let (_, Some(context)) = split_editor_context(&message.text) {
            let id = format!("management-room-editor-{}", message.id);
            entry = entry.child(
                div()
                    .flex()
                    .child(self.editor_context_card(&id, &context, cx)),
            );
        }
        let changes = self.room_changes(message, cx);
        entry = entry.children(changes.map(|card| card.when(!mine, |card| card.pl(px(20.)))));
        entry = entry.children(files.map(|files| files.when(!mine, |files| files.pl(px(20.)))));
        let apart = mine && message.is_apart();
        if apart {
            entry = entry.children(message.targets.iter().map(|each| self.sent_line(each)));
        }
        if let Some(problem) = message.problem.as_ref().filter(|_| !apart) {
            entry = entry.child(
                muted()
                    .when(!mine, |line| line.pl(px(20.)))
                    .child(self.problem_text(problem)),
            );
        }
        let (busy, delivery) = self.room_progress(message);
        if rooms_peer::is_further_remote(message) {
            // Its files, below the message they were added to.
            let work = message.target.as_ref();
            let work = work.and_then(|target| page.workers.get(&target.id));
            let note = work.and_then(|work| self.remote_message_note(work, &message.id));
            entry = entry.children(note.map(|note| {
                muted()
                    .pl(px(20.))
                    .text_color(rgb(AGENT_BLOCKED))
                    .child(note)
            }));
        }
        // What a Bot tells a worker is on its way like a message of the user.
        if let (false, Some(target)) = (mine, &message.target) {
            let to = self.tf("To: {name}", &[("name", &target.name)]);
            let state = delivery.map(|label| self.t(label));
            let line = std::iter::once(to).chain(state).collect::<Vec<_>>();
            let line = muted().child(line.join(" · "));
            let line = if target.bot {
                line.into_any_element()
            } else {
                to_worker("told", line.text_color(rgb(linked)), cx).into_any_element()
            };
            let line = div()
                .max_w_full()
                .min_w_0()
                .flex()
                .gap_2()
                .pl(px(20.))
                .child(line);
            entry = entry.child(line.children(busy.as_ref().map(|busy| self.busy_mark(busy))));
        }
        let (busy, delivery) = match mine && !apart {
            true => (busy, delivery),
            false => (None, None),
        };
        let taken_back = message.taken_back.filter(|_| !apart).map(taken_back_label);
        let taken_back =
            taken_back.map(|(label, tint)| muted().text_color(rgb(tint)).child(self.t(label)));
        let last = message
            .assignment_id
            .as_ref()
            .filter(|_| page.is_last_report(message));
        let checked = last.and_then(|id| {
            let accepted = self.accepted_words(&message.id);
            let words = accepted.map(|accepted| accepted.text.trim());
            let line = self.evidence_line(page.workers.get(id)?, words)?;
            let links = &accepted.unwrap_or(message).file_links;
            if links.is_empty() {
                return Some(evidence(line));
            }
            let key = format!("room-{}-evidence", message.id);
            Some(evidence(
                self.words_with_files(key, line, None, links, true, cx),
            ))
        });
        entry = entry.children(checked.map(|line| line.pl(px(20.))));
        // One row, in one order: what the card waits for, the Agent, its
        // worktree and the rest.
        let waiting = last.and_then(|id| page.workers.get(id));
        let waiting = waiting.filter(|item| item.merge_until.is_some());
        let mut actions = Vec::new();
        actions.extend(waiting.map(|item| self.hand_now_button(item, cx)));
        let (first, rest) = self.room_action_parts(message, peeked, cx);
        actions.extend(first);
        actions.extend(self.review_buttons(message, cx));
        actions.extend(rest);
        let actions: Vec<_> = actions
            .into_iter()
            .map(|button| button.h(px(28.)))
            .collect();
        if busy.is_some() || delivery.is_some() || taken_back.is_some() || !actions.is_empty() {
            entry = entry.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .when(!mine, |foot| foot.pl(px(20.)))
                    .children(busy.as_ref().map(|busy| self.busy_mark(busy)))
                    .children(delivery.map(|label| muted().child(self.t(label))))
                    .children(taken_back)
                    .children(actions),
            );
        }
        let note = waiting.and_then(|item| self.merge_note(item));
        entry = entry.children(note.map(|note| muted().pl(px(20.)).child(note)));
        if let Some(reason) = self.not_accepted(message) {
            let reason = div()
                .text_xs()
                .text_color(rgb(AGENT_BLOCKED))
                .child(self.t(reason));
            entry = entry.child(reason.pl(px(20.)));
        }
        if peeked {
            let kind = EntryKind::of(message);
            let padded = entry.w_full().px(px(10.)).py(px(8.));
            return match kind.tint() {
                Some(_) => kind.decorate(padded, false).into_any_element(),
                None => padded.into_any_element(),
            };
        }
        column(self.with_menu(message, entry, false, cx)).into_any_element()
    }

    /// Copy and reply, at the end of the heading.
    pub(super) fn entry_buttons(
        &self,
        message: &RoomMessage,
        peeked: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let button = |part: &str, kind, label| {
            let id = gpui::SharedString::from(format!("room-{part}-{}", message.id));
            icon_button(id, kind, self.t(label), false).xsmall()
        };
        let text = alera_core::chat_card::words(&self.said(message))
            .trim()
            .to_owned();
        let copy = (!text.is_empty()).then(|| {
            button("copy", UiIcon::Copy, "Copy message").on_click(move |_, _, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
            })
        });
        let reply = (!peeked && self.can_reply(message)).then(|| {
            let id = message.id.clone();
            button("reply", UiIcon::Reply, "Reply")
                .on_click(cx.listener(move |panel, _, _, cx| panel.reply_to(&id, cx)))
        });
        div().flex().flex_shrink_0().children(copy).children(reply)
    }

    /// Nothing can refer to what the Host does not have.
    pub(super) fn can_reply(&self, message: &RoomMessage) -> bool {
        message.confirmed() && self.reply_target(message).is_some()
    }

    /// The card of an entry, and what the right button offers.
    pub(super) fn with_menu(
        &self,
        message: &RoomMessage,
        entry: gpui::Div,
        in_question_card: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let id = message.id.clone();
        let replies = self.can_reply(message);
        let text = alera_core::chat_card::words(&self.said(message))
            .trim()
            .to_owned();
        let (reply, copy) = (self.t("Reply"), self.t("Copy message"));
        let related = message.confirmed() && self.shows_relations();
        let relations = related.then(|| self.t("Show Related Messages"));
        let marked = self.rooms.marked.as_ref() == Some(&id);
        let pinned = self.pinned(message);
        let pin = pinned.map(|pinned| {
            self.t(if pinned {
                "Unpin Message"
            } else {
                "Pin Message"
            })
        });
        let owner = cx.entity().downgrade();
        let (pin_owner, pin_id) = (owner.clone(), id.clone());
        let take_back = self.takes_back(message).then(|| self.t("Take Back"));
        let copy_marked = self.t("Copy");
        let kind = EntryKind::of(message);
        let mine = kind == EntryKind::Mine;
        let entry = if in_question_card {
            entry
        } else {
            match kind.tint() {
                Some(_) => kind.decorate(entry.px(px(10.)).py(px(8.)), marked),
                None => entry.rounded_md().when(marked, |row| row.bg(rgb(ACTIVE))),
            }
        };
        // As wide as what the user wrote, at the right.
        let entry = match mine && !in_question_card {
            true => entry.max_w(gpui::relative(0.85)),
            false => entry.w_full(),
        };
        let row = div()
            .id(gpui::SharedString::from(format!("room-entry-{id}")))
            .w_full()
            .min_w_0()
            .flex()
            .when(mine && !in_question_card, |row| row.justify_end())
            .child(entry)
            .context_menu(move |menu, window, cx| {
                let menu = with_copy(menu, copy_marked.clone(), window, cx);
                let (owner, id, text) = (owner.clone(), id.clone(), text.clone());
                let menu = if replies {
                    let (owner, id) = (owner.clone(), id.clone());
                    menu.item(PopupMenuItem::new(reply.clone()).on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |panel, cx| panel.reply_to(&id, cx));
                    }))
                } else {
                    menu
                };
                let menu = match relations.clone() {
                    Some(label) => {
                        menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |panel, cx| {
                                panel.show_relations(id.clone(), cx);
                            });
                        }))
                    }
                    None => menu,
                };
                let menu = match (pin.clone(), pinned) {
                    (Some(label), Some(pinned)) => {
                        let (owner, id) = (pin_owner.clone(), pin_id.clone());
                        menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |panel, cx| {
                                panel.pin_message(&id, !pinned, cx);
                            });
                        }))
                    }
                    _ => menu,
                };
                let menu = match take_back.clone() {
                    Some(label) => {
                        let (owner, id) = (pin_owner.clone(), pin_id.clone());
                        menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |panel, cx| panel.take_back(&id, cx));
                        }))
                    }
                    None => menu,
                };
                if text.is_empty() {
                    return menu;
                }
                menu.item(PopupMenuItem::new(copy.clone()).on_click(move |_, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
                }))
            });
        let quiet = self.is_folded(message);
        div()
            .w_full()
            .min_w_0()
            .py(px(if in_question_card || quiet { 1. } else { 6. }))
            .child(row)
            .into_any_element()
    }

    /// What the Host writes itself is written here again in the own language.
    fn said(&self, message: &RoomMessage) -> String {
        let Some((used, limit)) = message.wakes else {
            let asked = message.quote.as_ref().filter(|_| message.mine());
            return match asked.is_some_and(|(_, text)| asks_to_close(text)) {
                true => self.t(words_only(&message.text)),
                false if message.mine() => own_answer_words(self.locale, words_only(&message.text)),
                false => host_words(self.locale, &message.text),
            };
        };
        let text = if used < limit {
            "{name} has used {used} of {limit} automatic turns for today. When they are used up, reports of its Agents wait until tomorrow or until you raise the limit in the settings of the group chat."
        } else {
            "{name} has used all {limit} automatic turns for today. New reports of its Agents wait until tomorrow or until you raise the limit in the settings of the group chat."
        };
        let (used, limit) = (used.to_string(), limit.to_string());
        let name = message.author_name.as_str();
        self.tf(text, &[("name", name), ("used", &used), ("limit", &limit)])
    }

    /// How far a message came at one of the Bots it was for.
    pub(super) fn sent_line(&self, sent: &RoomSent) -> gpui::Div {
        let words = |text: String, tint: u32| div().text_xs().text_color(rgb(tint)).child(text);
        let line = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(words(sent.target.name.clone(), MUTED));
        let line = match sent.taken_back.map(taken_back_label) {
            Some((label, tint)) => line.child(words(self.t(label), tint)),
            None if sent.answers() => line.child(self.busy_mark(&Default::default())),
            None => {
                let tint = match sent.delivery.as_deref() {
                    Some("failed") => AGENT_BLOCKED,
                    Some("uncertain" | "interrupted") => AGENT_WAITING,
                    _ => MUTED,
                };
                line.child(words(self.t(sent.delivery_label()), tint))
            }
        };
        let problem = sent.problem.as_ref();
        line.children(problem.map(|problem| words(self.problem_text(problem), MUTED)))
    }

    fn room_words(&self, message: &RoomMessage, cx: &mut Context<Self>) -> gpui::AnyElement {
        let words = self.rooms.markdown.get(&message.id);
        if let Some(blocks) = words
            .or_else(|| self.rooms.peek.as_ref()?.words(&message.id))
            .filter(|_| message.author != RoomAuthor::User && message.wakes.is_none())
            .filter(|_| !is_no_answer(&message.text))
        {
            let prefix = format!("room-{}", message.id);
            return div()
                .w_full()
                .min_w_0()
                .pl(px(20.))
                .child(markdown_blocks(self.locale, blocks, &prefix, cx))
                .into_any_element();
        }
        let names: String = message
            .sent()
            .iter()
            .map(|each| format!("@{} ", each.target.name))
            .collect();
        let mention = names.len();
        let text = format!("{names}{}", self.said(message));
        let color = gpui::HighlightStyle {
            color: Some(rgb(LINK).into()),
            ..Default::default()
        };
        div()
            .min_w_0()
            .when(message.author != RoomAuthor::User, |words| {
                words.pl(px(20.))
            })
            .child(self.words_with_files(
                format!("room-{}-text", message.id),
                text,
                (mention > 0).then_some((0..mention, color)),
                &message.file_links,
                !message.external_agent,
                cx,
            ))
            .into_any_element()
    }
}
