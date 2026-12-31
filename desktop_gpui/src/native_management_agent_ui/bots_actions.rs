use super::*;
use alera_gpui_desktop::management_bot_chats::{
    agent_choices, archive_chats, prepare_chat, read_chats, CHAT_NOT_READY,
};
use alera_gpui_desktop::management_bot_work::read_bots_work;
use alera_gpui_desktop::management_bots::{BotDocument, BotStore, BotWorktree};

const SAVE_FAILED: &str = "Bot changes could not be saved.";
const NOT_LOADED: &str = "Could not load Bots. Refresh to try again.";
const OLDER_HOST: &str =
    "The running Alera Host is older than this app and does not know Bots. Restart Alera.";
const PRESENCE_INTERVAL: Duration = Duration::from_secs(4);
/// Without an active Bot, or while the Host has not answered yet.
const QUIET_INTERVAL: Duration = Duration::from_secs(20);
/// After the Host did not answer about workers.
const WORK_RETRY: Duration = Duration::from_secs(60);

pub(super) fn load_bots(relay: &ManagementRelay) -> std::io::Result<BotDocument> {
    BotStore(&|method, payload| relay.request(method, payload)).load()
}

fn save_bots(relay: &ManagementRelay, edit: BotEdit) -> Result<BotDocument, &'static str> {
    BotStore(&|method, payload| relay.request(method, payload))
        .apply(edit)
        .map_err(|_| SAVE_FAILED)
}

enum ChatTarget {
    Home,
    New,
    Exact(String),
}

impl NativeManagementPanel {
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

    pub(super) fn show_bots(&mut self) {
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
            let asks =
                |bot: &BotProfile| &bot.id == id && !bot.archived && bot.needs_purpose_choice();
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
                    self.show_bot_details(bot, cx);
                } else {
                    self.open_bot_chat(bot, ChatTarget::Home, cx);
                }
            }
            BotCommand::OpenChat(bot, chat) => self.open_bot_chat(bot, ChatTarget::Exact(chat), cx),
            BotCommand::NewChat(bot) => self.open_bot_chat(bot, ChatTarget::New, cx),
            BotCommand::Browse => {
                self.close_bot_forms();
                self.bots.details = Some(BotDetails::Templates);
                cx.notify();
            }
            BotCommand::Details(bot) => self.show_bot_details(bot, cx),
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
            BotCommand::Schedules(bot) => self.show_bot_schedules(bot, cx),
            BotCommand::PauseWorkers(bot, paused) => self.pause_workers(bot, paused, cx),
            BotCommand::ChangeAgent(chat) => self.begin_agent_change(chat, cx),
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

    /// The dock shows them beside its list. Elsewhere they get a dialog.
    fn show_bot_details(&mut self, bot: String, cx: &mut Context<Self>) {
        self.close_bot_forms();
        if !(self.open && self.mode == Mode::Bots) {
            self.bots.details = Some(BotDetails::Of(bot.clone()));
        }
        self.bots.selected_bot = Some(bot);
        cx.notify();
    }

    /// Everything that covers the details of a Bot.
    pub(super) fn close_bot_forms(&mut self) {
        self.bots.confirm = None;
        self.bots.details = None;
        self.bots.editor = None;
        self.bots.picker = None;
        self.bots.agent_change = None;
        self.bots.schedule_editor = None;
        self.bots.schedules_of = None;
    }

    pub(super) fn ask_about_bot(&mut self, question: BotQuestion, cx: &mut Context<Self>) {
        self.bots.confirm = Some(question);
        cx.notify();
    }

    /// Runs one Bot job off the UI thread. Its result is dropped when the
    /// Runtime Host was replaced in the meantime.
    pub(super) fn bots_task<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&ManagementRelay) -> T + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(relay) = self
            .bots
            .bridge
            .as_ref()
            .map(RuntimeCliBridge::management_relay)
        else {
            self.bots.error = Some("A running Runtime Host is required.");
            cx.notify();
            return;
        };
        self.bots.busy = true;
        self.bots.jobs = self.bots.jobs.wrapping_add(1);
        let owner_relay = relay.clone();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move { work(&relay) }).await;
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
            |relay| {
                let chats = read_chats(&|method, payload| relay.request(method, payload));
                (load_bots(relay), chats)
            },
            |view, (document, chats), cx| {
                view.bots.ready = document.is_ok();
                match document {
                    Ok(document) => view.use_bots(document, cx),
                    Err(error) => {
                        view.bots.profiles.clear();
                        view.bots.schedules.clear();
                        view.bots.changes_announced = false;
                        // Only a Host that answers everything else is older.
                        let older =
                            chats.is_ok() && error.kind() != std::io::ErrorKind::InvalidData;
                        view.bots.error = Some(if older { OLDER_HOST } else { NOT_LOADED });
                    }
                }
                view.bots.last_presence = Some(Instant::now());
                // A Host that is briefly away keeps the last known chats. Opening
                // a Bot checks again and explains what is wrong.
                if let Ok(chats) = chats {
                    view.set_bot_chats(chats);
                }
            },
            cx,
        );
    }

    pub(super) fn set_bot_chats(&mut self, mut chats: Vec<BotSession>) -> bool {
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

    /// Keeps the status dots, schedules and Bots edited elsewhere current.
    pub(in crate::native_management_agent_ui) fn refresh_bot_presence(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        let active = self.bots.ready && self.bots.profiles.iter().any(|bot| !bot.archived);
        if self.bots.busy
            || self.bots.presence_polling
            || !self.current_bots_owner()
        {
            return;
        }
        let Some(relay) = self
            .bots
            .bridge
            .as_ref()
            .map(RuntimeCliBridge::management_relay)
        else {
            return;
        };
        let notice = relay.changes().bots();
        let notice_changed = notice != self.bots.notice_seen;
        let notice_due = alera_gpui_desktop::management_session_changes::notice_refresh_due(
            notice_changed,
            self.bots.last_presence.map(|at| at.elapsed()),
        );
        let interval = if self.bots.changes_announced && relay.changes().bot_room_hearing() {
            alera_gpui_desktop::management_session_changes::BACKUP_INTERVAL
        } else if active {
            PRESENCE_INTERVAL
        } else {
            QUIET_INTERVAL
        };
        let regular_due = self
            .bots
            .last_presence
            .is_none_or(|at| at.elapsed() >= interval);
        // A refresh asked for here never waits for the gap between notices.
        let due = notice_due || regular_due;
        if !due {
            return;
        }
        self.bots.presence_polling = true;
        let jobs = self.bots.jobs;
        let query = relay.clone();
        let ask_work = self
            .bots
            .last_work_failure
            .is_none_or(|at| at.elapsed() >= WORK_RETRY);
        cx.spawn(async move |owner, cx| {
            let (document, chats, work) = cx
                .background_spawn(async move {
                    let document = load_bots(&query);
                    let chats = document
                        .is_ok()
                        .then(|| read_chats(&|method, payload| query.request(method, payload)));
                    let work = document.as_ref().ok().filter(|_| ask_work).map(|document| {
                        let active = document.bots.iter().filter(|bot| !bot.archived);
                        read_bots_work(
                            &|method, payload| query.request(method, payload),
                            active.map(|bot| bot.id.as_str()),
                        )
                    });
                    (document, chats, work)
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                view.bots.presence_polling = false;
                view.bots.last_presence = Some(Instant::now());
                // An edit that started meanwhile knows better than this answer.
                if view.bots.jobs != jobs || !view.same_bots_host(&relay) {
                    return;
                }
                let Ok(document) = document else {
                    view.bots.changes_announced = false;
                    return;
                };
                view.bots.notice_seen = notice;
                let mut changed = !view.bots.ready
                    || view.bots.profiles != document.bots
                    || view.bots.schedules != document.schedules;
                if !view.bots.ready {
                    view.bots.ready = true;
                    view.bots.error = None;
                }
                view.use_bots(document, cx);
                if let Some(Ok(chats)) = chats {
                    changed |= view.set_bot_chats(chats);
                }
                match work {
                    Some(Ok(work)) => changed |= view.set_bots_work(work),
                    Some(Err(_)) => view.bots.last_work_failure = Some(Instant::now()),
                    None => {}
                }
                if changed {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn set_bots_work(&mut self, work: Vec<BotWork>) -> bool {
        self.bots.last_work_failure = None;
        // What did not change keeps its place, so no chat is laid out again.
        let same = work.len() == self.bots.work.len()
            && work.iter().all(|new| {
                self.bots
                    .work
                    .get(&new.bot_id)
                    .is_some_and(|old| **old == *new)
            });
        if same {
            return false;
        }
        let mut before = std::mem::take(&mut self.bots.work);
        for new in work {
            let kept = before.remove(&new.bot_id).filter(|old| **old == new);
            let id = new.bot_id.clone();
            let next = kept.unwrap_or_else(|| std::sync::Arc::new(new));
            self.bots.work.insert(id, next);
        }
        true
    }

    /// Takes the answer to a change. A look that started before it is dropped.
    pub(in crate::native_management_agent_ui) fn take_bot_work(&mut self, work: BotWork) {
        self.bots.jobs = self.bots.jobs.wrapping_add(1);
        let id = work.bot_id.clone();
        self.bots.work.insert(id, std::sync::Arc::new(work));
    }

    pub(in crate::native_management_agent_ui) fn work_of_chat(
        &self,
        chat: &str,
    ) -> Option<&std::sync::Arc<BotWork>> {
        let bot = self
            .bots
            .profiles
            .iter()
            .find(|bot| bot.session_ids.iter().any(|id| id == chat))?;
        self.bots.work.get(&bot.id)
    }

    fn pause_workers(&mut self, bot: String, paused: bool, cx: &mut Context<Self>) {
        self.bots.error = None;
        self.bots_task(
            move |relay| {
                let payload = json!({"botId":bot,"paused":paused});
                let work = relay.request("setBotWorkPaused", payload).ok()?;
                BotWork::read(&work)
            },
            |view, work, _| match work {
                Some(work) => view.take_bot_work(work),
                None => view.bots.error = Some("The Bot could not be changed. Try again."),
            },
            cx,
        );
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
            move |relay| save_bots(relay, edit),
            move |view, result, cx| match result {
                Ok(document) => {
                    view.use_bots(document, cx);
                    view.bots.picker = None;
                    if archived.is_some() && view.bots.selected_bot == archived {
                        view.bots.selected_bot = None;
                    }
                }
                Err(error) => view.bots.error = Some(error),
            },
            cx,
        );
    }

    /// Opens a chat that belongs to the Bot, creating it when needed. The ID
    /// is saved first, so an interrupted creation continues with the same chat.
    fn open_bot_chat(&mut self, bot: String, target: ChatTarget, cx: &mut Context<Self>) {
        self.close_bot_forms();
        self.bots.selected_bot = Some(bot.clone());
        self.bots_task(
            move |relay| {
                let request = |method: &str, payload| relay.request(method, payload);
                let mut document = load_bots(relay).map_err(|_| NOT_LOADED)?;
                let known = document
                    .bots
                    .iter()
                    .find(|profile| profile.id == bot && !profile.archived)
                    .ok_or("This Bot was removed.")?;
                let is_new = matches!(target, ChatTarget::New);
                let chat = match target {
                    ChatTarget::Home => known.home().map(str::to_owned),
                    ChatTarget::New => None,
                    ChatTarget::Exact(chat) => {
                        if !known.session_ids.contains(&chat) {
                            return Err("This chat was removed.");
                        }
                        Some(chat)
                    }
                };
                let chat = match chat {
                    Some(chat) => chat,
                    None => {
                        let chat = uuid::Uuid::new_v4().to_string();
                        let edit = BotEdit::Link {
                            bot: bot.clone(),
                            session: chat.clone(),
                        };
                        document = save_bots(relay, edit)?;
                        chat
                    }
                };
                let profile = document
                    .bots
                    .iter()
                    .find(|profile| profile.id == bot)
                    .ok_or(CHAT_NOT_READY)?;
                let title = if is_new { "New session" } else { &profile.name };
                let opened = prepare_chat(&request, profile, &chat, title);
                Ok((document, chat, opened))
            },
            |view, result, cx| {
                let (document, chat, opened) = match result {
                    Ok(result) => result,
                    Err(error) => {
                        view.bots.error = Some(error);
                        return;
                    }
                };
                view.use_bots(document, cx);
                view.bots.last_presence = None;
                match opened {
                    Ok(()) => view.show_bot_chat(chat, cx),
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

    /// Takes over what the Host has now and closes the pages of chats that
    /// no active Bot has any more.
    pub(super) fn use_bots(&mut self, document: BotDocument, cx: &mut Context<Self>) {
        fn chats(profiles: &[BotProfile]) -> impl Iterator<Item = &String> {
            profiles
                .iter()
                .filter(|bot| !bot.archived)
                .flat_map(|bot| &bot.session_ids)
        }
        let gone: Vec<String> = chats(&self.bots.profiles)
            .filter(|chat| !chats(&document.bots).any(|kept| kept == *chat))
            .cloned()
            .collect();
        self.bots.changes_announced = document.changes_announced;
        self.bots.profiles = document.bots;
        self.bots.lead = document.lead_bot_id;
        self.bots.schedules = document.schedules;
        if !gone.is_empty() {
            cx.emit(BotChatEvent::Closed(gone));
        }
    }

    /// The next look at the Bots does not wait for its turn.
    pub(in crate::native_management_agent_ui) fn expect_bot_change(&mut self) {
        self.bots.last_presence = None;
    }

    pub(in crate::native_management_agent_ui) fn is_bot_chat(&self, chat: &str) -> bool {
        self.bots
            .profiles
            .iter()
            .any(|bot| bot.session_ids.iter().any(|id| id == chat))
    }

    /// The worktree that was chosen for a chat.
    pub(in crate::native_management_agent_ui) fn bot_worktree(
        &self,
        chat: &str,
    ) -> Option<(RuntimeCliBridge, BotWorktree)> {
        let target = self
            .bots
            .profiles
            .iter()
            .filter(|bot| bot.session_ids.iter().any(|id| id == chat))
            .find_map(|bot| bot.worktrees_by_session.get(chat))?;
        Some((self.bots.bridge.clone()?, target.clone()))
    }

    /// Who a chat belongs to, for the page that shows it.
    pub(in crate::native_management_agent_ui) fn page_bot_of(
        &self,
        chat: &str,
    ) -> Option<chat_header::PageBot> {
        let bot = self
            .bots
            .profiles
            .iter()
            .find(|bot| bot.session_ids.iter().any(|id| id == chat))?;
        Some(chat_header::PageBot {
            name: bot.name.clone(),
            avatar: bot.avatar.clone(),
            purpose: bot.purpose.clone(),
            home: bot.home() == Some(chat),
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
        let mut field = |hint: &str, value: String, multiline: bool| {
            let input = cx.new(|cx| {
                let mut field =
                    QuickOpenInput::automation_input(bot_text(locale, hint), multiline, cx);
                field.set_query(&value, cx);
                field
            });
            cx.observe(&input, |_, _, cx| cx.notify()).detach();
            input
        };
        let name = field("Bot Name", initial_name, false);
        let purpose = field(
            "Optional. You can also tell it in its first chat.",
            initial_purpose,
            true,
        );
        self.close_bot_forms();
        self.bots.editor = Some(BotEditor {
            id,
            name,
            purpose,
            avatar,
            provider,
            agents: None,
        });
        self.bots_task(
            |relay| agent_choices(&|method, payload| relay.request(method, payload)),
            |view, agents, cx| {
                let (agents, missing) = agents.unwrap_or_default();
                view.remember_missing(missing, cx);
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
        self.bots_task(
            move |relay| save_bots(relay, edit),
            move |view, result, cx| match result {
                Ok(document) => {
                    // A new Bot is added at the end.
                    let created = document.bots.last().map(|bot| bot.id.clone());
                    view.use_bots(document, cx);
                    view.bots.editor = None;
                    match (id, created) {
                        (Some(id), _) => view.bots.selected_bot = Some(id),
                        (None, Some(created)) => view.open_bot_chat(created, ChatTarget::Home, cx),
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
                move |relay| save_bots(relay, BotEdit::SharePurpose(id, yes)),
                move |view, result, cx| match result {
                    Ok(document) => {
                        view.bots.confirm = None;
                        view.use_bots(document, cx);
                        view.run_bot_command(*then, cx);
                    }
                    Err(error) => view.bots.error = Some(error),
                },
                cx,
            ),
            _ if !yes => {
                self.bots.confirm = None;
                cx.notify();
            }
            BotQuestion::Delete(bot) => self.remove_bot(bot, None, cx),
            BotQuestion::RemoveChat(bot, chat) => self.remove_bot(bot, Some(chat), cx),
            BotQuestion::DeleteSchedule(id) => self.delete_bot_schedule(id, cx),
        }
    }

    /// Removes one chat of the Bot, or the whole Bot.
    fn remove_bot(&mut self, id: String, chat: Option<String>, cx: &mut Context<Self>) {
        self.bots_task(
            move |relay| {
                let request = |method: &str, payload| relay.request(method, payload);
                let bot = load_bots(relay)
                    .map_err(|_| NOT_LOADED)?
                    .bots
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
                save_bots(relay, edit)
            },
            |view, result: Result<_, &'static str>, cx| {
                view.bots.confirm = None;
                match result {
                    Ok(document) => {
                        view.bots.last_presence = None;
                        view.use_bots(document, cx);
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
        self.close_bot_forms();
        self.bots.picker = Some((bot, chat));
        self.bots.catalog = None;
        self.bots_task(
            move |_| bridge.list_runtime_catalog().ok(),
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
            move |_| {
                let catalog = bridge.list_runtime_catalog().ok()?;
                exact_bot_workspace(&catalog, &target).map(|row| row.path.clone())
            },
            |view, path, cx| {
                if let Some(path) = path {
                    view.close_bot_forms();
                    cx.emit(BotWorktreeNavigation(path));
                } else {
                    view.bots.error = Some("This worktree is no longer available.");
                }
            },
            cx,
        );
    }
}
