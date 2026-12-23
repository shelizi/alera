use super::*;
use alera_gpui_desktop::management_bot_chats::{
    archive_chats, available_agents, prepare_chat, read_chats, share_purpose, CHAT_NOT_READY,
};
use alera_gpui_desktop::management_bots::{BotStore, BotWorktree};

const SAVE_FAILED: &str = "Bot changes could not be saved.";
const PRESENCE_INTERVAL: Duration = Duration::from_secs(4);

enum ChatTarget {
    Home,
    New,
    Exact(String),
}

impl NativeManagementPanel {
    fn bots_context(&self) -> Option<(BotStore, ManagementRelay)> {
        let bridge = self.bots.bridge.as_ref()?;
        Some((
            BotStore::new(bridge.management_metadata_directory().to_owned()),
            bridge.management_relay(),
        ))
    }

    pub(super) fn current_bots_owner(&self) -> bool {
        self.bots
            .owner
            .as_ref()
            .is_some_and(|relay| self.same_bots_host(relay))
    }

    fn same_bots_host(&self, relay: &ManagementRelay) -> bool {
        self.bots
            .bridge
            .as_ref()
            .is_some_and(|bridge| bridge.owns_management_relay(relay))
    }

    pub(in crate::native_management_agent_ui) fn enter_bots_mode(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.pending_send.is_some() {
            return;
        }
        self.show_bots();
        self.refresh_bots(cx);
        cx.notify();
    }

    fn show_bots(&mut self) {
        if !self.open || self.mode != Mode::Bots {
            self.open = true;
            self.epoch = self.epoch.wrapping_add(1);
            self.mode = Mode::Bots;
        }
    }

    pub(in crate::native_management_agent_ui) fn leave_bots_mode(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        self.mode = Mode::Sessions;
        self.list_due = true;
        self.history_due = true;
        self.refresh(cx);
        cx.notify();
    }

    pub(super) fn run_bot_command(&mut self, command: BotCommand, cx: &mut Context<Self>) {
        match command {
            BotCommand::Refresh => return self.refresh_bots(cx),
            BotCommand::Sort(sort) => {
                self.bots.sort = sort;
                return cx.notify();
            }
            BotCommand::ToggleArchived => {
                self.bots.show_archived = !self.bots.show_archived;
                return cx.notify();
            }
            _ => {}
        }
        if self.bots.busy
            || !self.bots.ready
            || !self.current_bots_owner()
            || self.busy
            || self.pending_send.is_some()
        {
            return;
        }
        self.bots.error = None;
        if let BotCommand::Open(id) | BotCommand::OpenChat(id, _) | BotCommand::NewChat(id) =
            &command
        {
            let asks = |bot: &BotProfile| {
                &bot.id == id && !bot.archived && bot.needs_purpose_choice()
            };
            if self.bots.profiles.iter().any(asks) {
                let id = id.clone();
                self.bots.selected_bot = Some(id.clone());
                self.ask_about_bot(BotQuestion::SharePurpose(id, Box::new(command)), cx);
                return;
            }
        }
        match command {
            BotCommand::Refresh | BotCommand::Sort(_) | BotCommand::ToggleArchived => {}
            BotCommand::Open(bot) => {
                let archived = self
                    .bots
                    .profiles
                    .iter()
                    .any(|profile| profile.id == bot && profile.archived);
                if archived {
                    self.show_bot_details(Some(bot), cx);
                } else {
                    self.open_bot_chat(bot, ChatTarget::Home, cx);
                }
            }
            BotCommand::OpenChat(bot, chat) => {
                self.open_bot_chat(bot, ChatTarget::Exact(chat), cx)
            }
            BotCommand::NewChat(bot) => self.open_bot_chat(bot, ChatTarget::New, cx),
            BotCommand::Browse => {
                self.bots.editor = None;
                self.show_bot_details(None, cx);
            }
            BotCommand::Details(bot) => {
                self.bots.editor = None;
                self.show_bot_details(Some(bot), cx);
            }
            BotCommand::Create(template) => self.begin_bot_edit(None, template, cx),
            BotCommand::Edit(bot) => self.begin_bot_edit(Some(bot), None, cx),
            BotCommand::Pin(bot, pinned) => self.edit_bot(BotEdit::Pin(bot, pinned), cx),
            BotCommand::Move(id, up) => {
                // Moving only makes sense in the order that is saved.
                self.bots.sort = BotSort::Manual;
                self.edit_bot(BotEdit::Move { id, up }, cx);
            }
            BotCommand::Archive(bot) => self.edit_bot(BotEdit::Archive(bot), cx),
            BotCommand::Restore(bot) => self.edit_bot(BotEdit::Unarchive(bot), cx),
            BotCommand::SetHome(bot, chat) => self.edit_bot(
                BotEdit::SetHome {
                    bot,
                    session: Some(chat),
                },
                cx,
            ),
            BotCommand::ClearWorktree(bot, session) => self.edit_bot(
                BotEdit::SetWorktree {
                    bot,
                    session,
                    target: None,
                },
                cx,
            ),
            BotCommand::Delete(bot) => self.ask_about_bot(BotQuestion::Delete(bot), cx),
            BotCommand::RemoveChat(bot, chat) => {
                self.ask_about_bot(BotQuestion::RemoveChat(bot, chat), cx)
            }
            BotCommand::ChooseWorktree(bot, chat) => self.begin_worktree_picker(bot, chat, cx),
            BotCommand::GoToWorktree(bot, chat) => {
                let target = self
                    .bots
                    .profiles
                    .iter()
                    .find(|profile| profile.id == bot)
                    .and_then(|profile| profile.worktrees_by_session.get(&chat))
                    .cloned();
                if let Some(target) = target {
                    self.go_to_bot_worktree(target, cx);
                }
            }
        }
    }

    fn show_bot_details(&mut self, bot: Option<String>, cx: &mut Context<Self>) {
        self.bots.picker = None;
        self.bots.confirm = None;
        self.bots.selected_bot = bot;
        self.show_bots();
        cx.notify();
    }

    fn ask_about_bot(&mut self, question: BotQuestion, cx: &mut Context<Self>) {
        self.bots.confirm = Some(question);
        self.show_bots();
        cx.notify();
    }

    /// Runs one Bot job off the UI thread. Its result is dropped when the
    /// Runtime Host was replaced in the meantime.
    fn bots_task<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&BotStore, &ManagementRelay) -> T + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some((store, relay)) = self.bots_context() else {
            self.bots.error = Some("A running Runtime Host is required.");
            cx.notify();
            return;
        };
        self.bots.busy = true;
        let owner_relay = relay.clone();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move { work(&store, &relay) })
                .await;
            let _ = owner.update(cx, |view, cx| {
                view.bots.busy = false;
                if view.same_bots_host(&owner_relay) {
                    view.bots.owner = Some(owner_relay);
                    done(view, result, cx);
                } else {
                    view.refresh_bots(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn refresh_bots(&mut self, cx: &mut Context<Self>) {
        if self.bots.busy {
            return;
        }
        if self.bots.owner.is_some() && !self.current_bots_owner() {
            self.bots = NativeBots {
                bridge: self.bots.bridge.clone(),
                ..Default::default()
            };
        }
        self.bots.error = None;
        self.bots_task(
            |store, relay| {
                let chats = read_chats(&|method, payload| relay.request(method, payload));
                (store.load(), chats, store.classic_available())
            },
            |view, (profiles, chats, can_import), _| {
                view.bots.can_import = can_import;
                view.bots.ready = profiles.is_ok();
                match profiles {
                    Ok(profiles) => view.bots.profiles = profiles,
                    Err(_) => {
                        view.bots.profiles.clear();
                        view.bots.error = Some("Cannot read local Bot profiles.");
                    }
                }
                // A Host that is briefly away keeps the last known chats. Opening
                // a Bot checks again and explains what is wrong.
                if let Ok(chats) = chats {
                    view.set_bot_chats(chats);
                }
            },
            cx,
        );
    }

    fn set_bot_chats(&mut self, mut chats: Vec<BotSession>) -> bool {
        self.bots.last_presence = Some(Instant::now());
        chats.retain(|chat| {
            self.bots
                .profiles
                .iter()
                .any(|bot| bot.session_ids.contains(&chat.id))
        });
        let changed = self.bots.sessions != chats;
        self.bots.sessions = chats;
        changed
    }

    /// Keeps the status dots current without touching anything else.
    pub(in crate::native_management_agent_ui) fn refresh_bot_presence(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if self.bots.busy
            || self.bots.presence_polling
            || !self.current_bots_owner()
            || self
                .bots
                .profiles
                .iter()
                .all(|bot| bot.archived || bot.session_ids.is_empty())
            || self
                .bots
                .last_presence
                .is_some_and(|at| at.elapsed() < PRESENCE_INTERVAL)
        {
            return;
        }
        let Some((_, relay)) = self.bots_context() else {
            return;
        };
        self.bots.presence_polling = true;
        let query = relay.clone();
        cx.spawn(async move |owner, cx| {
            let chats = cx
                .background_spawn(async move {
                    read_chats(&|method, payload| query.request(method, payload))
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                view.bots.presence_polling = false;
                view.bots.last_presence = Some(Instant::now());
                if let (true, Ok(chats)) = (view.same_bots_host(&relay), chats) {
                    if view.set_bot_chats(chats) {
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub(super) fn edit_bot(&mut self, edit: BotEdit, cx: &mut Context<Self>) {
        if self.bots.busy || !self.bots.ready || !self.current_bots_owner() {
            return;
        }
        let archived = match &edit {
            BotEdit::Archive(id) => Some(id.clone()),
            _ => None,
        };
        self.bots_task(
            move |store, _| store.apply(edit),
            move |view, result, cx| match result {
                Ok(profiles) => {
                    view.use_edited_profiles(profiles, cx);
                    view.bots.picker = None;
                    if archived.is_some() && view.bots.selected_bot == archived {
                        view.bots.selected_bot = None;
                    }
                }
                Err(_) => view.bots.error = Some(SAVE_FAILED),
            },
            cx,
        );
    }

    /// Opens a chat that belongs to the Bot, creating it when needed. The ID
    /// is saved first, so an interrupted creation continues with the same chat.
    fn open_bot_chat(&mut self, bot: String, target: ChatTarget, cx: &mut Context<Self>) {
        self.bots.selected_bot = Some(bot.clone());
        self.bots.confirm = None;
        self.bots.picker = None;
        self.bots_task(
            move |store, relay| {
                let request = |method: &str, payload| relay.request(method, payload);
                let mut profiles = store.load().map_err(|_| SAVE_FAILED)?;
                let position = profiles
                    .iter()
                    .position(|profile| profile.id == bot && !profile.archived)
                    .ok_or("This Bot was removed.")?;
                let is_new = matches!(target, ChatTarget::New);
                let known = match target {
                    ChatTarget::Home => profiles[position].home().map(str::to_owned),
                    ChatTarget::New => None,
                    ChatTarget::Exact(chat) => {
                        if !profiles[position].session_ids.contains(&chat) {
                            return Err("This chat was removed.");
                        }
                        Some(chat)
                    }
                };
                let chat = match known {
                    Some(chat) => chat,
                    None => {
                        let chat = uuid::Uuid::new_v4().to_string();
                        profiles = store
                            .apply(BotEdit::Link {
                                bot: bot.clone(),
                                session: chat.clone(),
                            })
                            .map_err(|_| SAVE_FAILED)?;
                        chat
                    }
                };
                let profile = profiles
                    .iter()
                    .find(|profile| profile.id == bot)
                    .ok_or(CHAT_NOT_READY)?;
                let title = if is_new { "New session" } else { &profile.name };
                let opened = prepare_chat(&request, profile, &chat, title);
                Ok((profiles, chat, opened))
            },
            |view, result, cx| {
                let (profiles, chat, opened) = match result {
                    Ok(result) => result,
                    Err(error) => {
                        view.bots.error = Some(error);
                        return;
                    }
                };
                view.bots.profiles = profiles;
                view.bots.last_presence = None;
                match opened {
                    Ok(warning) => {
                        view.bots.error = warning;
                        view.show_bot_chat(chat, cx);
                    }
                    Err(error) => view.bots.error = Some(error),
                }
            },
            cx,
        );
    }

    /// Opening a Bot is a request to write to it, so its Agent warms up.
    fn show_bot_chat(&mut self, chat: String, cx: &mut Context<Self>) {
        // The sidebar and the page are enough. A dock that was only used to
        // reach this Bot would cover the page.
        if self.mode == Mode::Bots {
            self.open = false;
            self.mode = Mode::Chat;
        }
        cx.emit(BotChatEvent::Open { chat, focus: true });
    }

    /// Replaces the profiles after an edit and closes the pages of chats that
    /// no active Bot has any more.
    fn use_edited_profiles(&mut self, profiles: Vec<BotProfile>, cx: &mut Context<Self>) {
        fn chats(profiles: &[BotProfile]) -> impl Iterator<Item = &String> {
            profiles
                .iter()
                .filter(|bot| !bot.archived)
                .flat_map(|bot| &bot.session_ids)
        }
        let gone: Vec<String> = chats(&self.bots.profiles)
            .filter(|chat| !chats(&profiles).any(|kept| kept == *chat))
            .cloned()
            .collect();
        self.bots.profiles = profiles;
        if !gone.is_empty() {
            cx.emit(BotChatEvent::Closed(gone));
        }
    }

    pub(in crate::native_management_agent_ui) fn bot_tab_label(&self, chat: &str) -> Option<String> {
        let bot = self
            .bots
            .profiles
            .iter()
            .find(|bot| bot.session_ids.iter().any(|id| id == chat))?;
        let title = self
            .bot_chat_title(chat)
            .filter(|title| bot.home() != Some(chat) && *title != bot.name);
        Some(match title {
            Some(title) => format!("{} · {title}", bot.name),
            None => bot.name.clone(),
        })
    }

    fn begin_bot_edit(
        &mut self,
        id: Option<String>,
        template: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let locale = self.locale;
        let prior = id
            .as_ref()
            .and_then(|id| self.bots.profiles.iter().find(|row| &row.id == id));
        let template = template.and_then(|index| BOT_TEMPLATES.get(index));
        let initial_name = prior
            .map(|bot| bot.name.clone())
            .or(template.map(|(_, name, _)| bot_text(locale, name)))
            .unwrap_or_default();
        let initial_purpose = prior
            .map(|bot| bot.purpose.clone())
            .or(template.map(|(.., purpose)| bot_text(locale, purpose)))
            .unwrap_or_default();
        let avatar = prior
            .and_then(|bot| bot.avatar.clone())
            .or(template.map(|(avatar, ..)| (*avatar).to_owned()))
            .unwrap_or_else(|| "bot".into());
        let provider = prior.and_then(|bot| bot.provider.clone());
        let mut field = |hint: &str, value: String| {
            let input = cx.new(|cx| {
                let mut field = QuickOpenInput::with_placeholder(bot_text(locale, hint), cx);
                field.set_query(&value, cx);
                field
            });
            cx.observe(&input, |_, _, cx| cx.notify()).detach();
            input
        };
        let name = field("Bot Name", initial_name);
        let purpose = field(
            "Optional. You can also tell it in its first chat.",
            initial_purpose,
        );
        self.bots.picker = None;
        self.bots.confirm = None;
        self.bots.editor = Some(BotEditor {
            id,
            name,
            purpose,
            avatar,
            provider,
            agents: None,
        });
        self.show_bots();
        self.bots_task(
            |_, relay| available_agents(&|method, payload| relay.request(method, payload)),
            |view, agents, _| {
                let agents = agents.unwrap_or_default();
                if let Some(editor) = view.bots.editor.as_mut() {
                    if editor.id.is_none() && editor.provider.is_none() {
                        editor.provider = agents.first().cloned();
                    }
                    editor.agents = Some(agents);
                }
            },
            cx,
        );
    }

    pub(super) fn save_bot(&mut self, cx: &mut Context<Self>) {
        if self.bots.busy || !self.current_bots_owner() {
            return;
        }
        let Some(editor) = &self.bots.editor else {
            return;
        };
        let id = editor.id.clone();
        let edit = BotEdit::Upsert {
            id: id.clone(),
            name: editor.name.read(cx).query().to_owned(),
            purpose: editor.purpose.read(cx).query().to_owned(),
            avatar: Some(editor.avatar.clone()),
            provider: editor.provider.clone(),
        };
        self.bots.error = None;
        let edited = id.clone();
        self.bots_task(
            move |store, relay| {
                let request = |method: &str, payload| relay.request(method, payload);
                let profiles = store.apply(edit).map_err(|_| SAVE_FAILED)?;
                let mut warning = None;
                if let Some(bot) = profiles.iter().find(|bot| Some(&bot.id) == edited.as_ref()) {
                    // Chats that were reserved but never opened learn it then.
                    for chat in read_chats(&request).unwrap_or_default() {
                        if bot.session_ids.contains(&chat.id) {
                            warning = warning.or(share_purpose(&request, bot, &chat.id));
                        }
                    }
                }
                Ok::<_, &'static str>((profiles, warning))
            },
            move |view, result, cx| match result {
                Ok((profiles, warning)) => {
                    let created = profiles.last().map(|bot| bot.id.clone());
                    view.bots.profiles = profiles;
                    view.bots.editor = None;
                    view.bots.error = warning;
                    match (id, created) {
                        (Some(id), _) => view.bots.selected_bot = Some(id),
                        (None, Some(created)) => {
                            view.open_bot_chat(created, ChatTarget::Home, cx)
                        }
                        _ => {}
                    }
                }
                Err(error) => view.bots.error = Some(error),
            },
            cx,
        );
    }

    pub(super) fn answer_bot_question(
        &mut self,
        question: BotQuestion,
        yes: bool,
        cx: &mut Context<Self>,
    ) {
        if self.bots.busy || !self.current_bots_owner() {
            return;
        }
        self.bots.error = None;
        match question {
            BotQuestion::SharePurpose(id, then) => self.bots_task(
                move |store, _| store.apply(BotEdit::SharePurpose(id, yes)),
                move |view, result, cx| match result {
                    Ok(profiles) => {
                        view.bots.confirm = None;
                        view.bots.profiles = profiles;
                        view.run_bot_command(*then, cx);
                    }
                    Err(_) => view.bots.error = Some(SAVE_FAILED),
                },
                cx,
            ),
            _ if !yes => {
                self.bots.confirm = None;
                cx.notify();
            }
            BotQuestion::Delete(bot) => self.remove_bot(bot, None, cx),
            BotQuestion::RemoveChat(bot, chat) => self.remove_bot(bot, Some(chat), cx),
        }
    }

    /// Removes one chat of the Bot, or the whole Bot.
    fn remove_bot(&mut self, id: String, chat: Option<String>, cx: &mut Context<Self>) {
        self.bots_task(
            move |store, relay| {
                let request = |method: &str, payload| relay.request(method, payload);
                let bot = store
                    .load()
                    .map_err(|_| SAVE_FAILED)?
                    .into_iter()
                    .find(|bot| bot.id == id)
                    .ok_or("This Bot was removed.")?;
                let mut own = bot.own_session_ids;
                own.retain(|owned| chat.as_ref().is_none_or(|chat| owned == chat));
                archive_chats(&request, &own)?;
                let edit = match chat {
                    Some(session) => BotEdit::Unlink { bot: id, session },
                    None => BotEdit::Delete(id),
                };
                store.apply(edit).map_err(|_| SAVE_FAILED)
            },
            |view, result: Result<_, &'static str>, cx| {
                view.bots.confirm = None;
                match result {
                    Ok(profiles) => {
                        view.bots.last_presence = None;
                        view.use_edited_profiles(profiles, cx);
                        view.list_due = true;
                    }
                    Err(error) => view.bots.error = Some(error),
                }
            },
            cx,
        );
    }

    fn begin_worktree_picker(&mut self, bot: String, chat: String, cx: &mut Context<Self>) {
        let Some(bridge) = self.bots.bridge.clone() else {
            return;
        };
        self.bots.confirm = None;
        self.bots.editor = None;
        self.bots.picker = Some((bot, chat));
        self.bots.catalog = None;
        self.show_bots();
        self.bots_task(
            move |_, _| bridge.list_runtime_catalog().ok(),
            |view, catalog, _| {
                if catalog.is_none() {
                    view.bots.error = Some("Host worktrees could not be verified.");
                }
                view.bots.catalog = catalog;
            },
            cx,
        );
    }

    fn go_to_bot_worktree(&mut self, target: BotWorktree, cx: &mut Context<Self>) {
        let Some(bridge) = self.bots.bridge.clone() else {
            return;
        };
        self.bots_task(
            move |_, _| {
                let catalog = bridge.list_runtime_catalog().ok()?;
                exact_bot_workspace(&catalog, &target).map(|row| row.path.clone())
            },
            |view, path, cx| {
                if let Some(path) = path {
                    cx.emit(BotWorktreeNavigation(path));
                } else {
                    view.bots.error = Some("This worktree is no longer available.");
                }
            },
            cx,
        );
    }
}
