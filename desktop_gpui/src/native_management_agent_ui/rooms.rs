//! What the dock knows about the group chat, and what it asks the Host.
use super::{
    center_tabs::BotChatEvent,
    chat_completion::CompletionChoice,
    chat_list::{adjacent, at_end, keep_place},
    chat_reader::ChatReader,
    prompt_queue::PromptRecall,
    rooms_board::{RoomBoard, RoomPanel},
    rooms_kept::{ask_page, ask_rooms},
    rooms_lead::LeadForm,
    rooms_lead_model::LeadOptions,
    rooms_outgoing::RoomOutgoing,
    rooms_peer,
    rooms_relations::{show_row, RoomRelations, RoomSeek},
    rooms_view::NOT_INTERRUPTED,
    rooms_work::RoomClosing,
    *,
};
use alera_gpui_desktop::management_room_accepted::AcceptedOnCards;
use alera_gpui_desktop::management_room_notices::{RoomNotice, RoomNotices};
use alera_gpui_desktop::management_room_question_chain::QuestionChain;
use alera_gpui_desktop::native_i18n::tr;
use alera_gpui_desktop::{
    management_bot_tabs::ROOM_TAB,
    management_bot_work::{read_board, Assignment, AssignmentState},
    management_rooms::{
        read_rooms, Room, RoomAuthor, RoomDraft, RoomLive, RoomMessage, RoomPage, RoomState,
        RoomTarget,
    },
};
use alera_gpui_desktop::{management_citations::cite, message_file_links::link_files};
use std::{
    collections::{BTreeSet, VecDeque},
    rc::Rc,
};

const SHOWN_INTERVAL: Duration = Duration::from_millis(1200);
const LIST_INTERVAL: Duration = Duration::from_secs(4);
/// An older Host has no group chat. It may be replaced while the dock is open.
const UNSUPPORTED_RETRY: Duration = Duration::from_secs(60);
const NOT_LOADED: &str = "The group chat could not be loaded. Try again.";
const NEEDS_PROJECT: &str = "Choose a project first. The Host is older than this app.";
pub(super) const NOT_SENT: &str = "The message could not be sent. The recipient may be gone.";

pub(super) struct NativeRooms {
    /// What there is about each project.
    pub list: Vec<Room>,
    /// None from an older Host.
    pub state: Option<RoomState>,
    /// The only project shown, empty for all of them, or none while another
    /// chat is shown.
    pub open: Option<String>,
    pub worktree: Option<String>,
    pub page: RoomPage,
    pub loaded: bool,
    pub draft: Option<Entity<QuickOpenInput>>,
    pub target: Option<RoomTarget>,
    /// More Bots that get the message, each on its own.
    pub also_to: Vec<RoomTarget>,
    /// The recipient is an Agent profile that starts with this message.
    pub starts: bool,
    pub start_in: Option<String>,
    pub(super) worker: rooms_worker_model::WorkerModel,
    /// The recipient is added to the chat with the message.
    pub(super) join: Option<alera_gpui_desktop::management_room_agents::RoomAgent>,
    /// The project chosen after a `#`.
    pub about: Option<String>,
    /// The answered message, how it begins, and its project.
    pub reply: Option<(String, String, String)>,
    pub(super) recall: PromptRecall,
    pub(super) outgoing: RoomOutgoing,
    /// What the message being written carries.
    pub(super) files: chat_files::DraftFiles,
    pub(super) upload_chat: Option<String>,
    /// Shown in place of the messages.
    pub lead_form: Option<LeadForm>,
    /// The standing rules, above the lead's settings.
    pub(super) standing_rules: Option<rooms_standing_rules::StandingRules>,
    /// The page of one dispatch order above the lead's settings: true for the
    /// order of lead Agents.
    pub(super) order_page: Option<bool>,
    /// The settings of the automatic checks, above those of the lead.
    pub(super) checks: Option<rooms_checks::ChecksForm>,
    pub(super) check_changes: rooms_checks::CheckChanges,
    /// Whether the menu of its Agent and model is open.
    pub lead_menu: bool,
    /// A missing lead is set up once by itself.
    pub lead_ensured: bool,
    pub lead_missing: bool,
    /// When a Host that sets up the lead by itself is asked again, and how
    /// often it was.
    pub(super) lead_asked: (Option<Instant>, u32),
    pub(super) lead_help: rooms_lead_help::LeadHelp,
    /// What is chosen in the open questions, by message.
    pub choices: HashMap<String, Vec<BTreeSet<usize>>>,
    /// What is written instead of a choice, by message and question.
    pub(super) own_answers: HashMap<(String, usize), rooms_own_answer::OwnAnswer>,
    /// Which of several questions is on screen, by message. The page after the
    /// last one shows all answers.
    pub(super) question_pages: HashMap<String, usize>,
    /// Long texts that are shown in full.
    pub(super) full_texts: std::collections::HashSet<String>,
    pub lead_options: LeadOptions,
    /// None until the Host has answered.
    pub lead_agents: Option<Vec<String>>,
    pub error: Option<&'static str>,
    /// Why a choice of a recipient was not taken.
    pub(super) recipient_notice: Option<&'static str>,
    /// Why the Host refused what led to the first text, when it said so.
    pub reason: Option<(&'static str, String)>,
    /// The message that could not be sent at once, which `error` tells.
    not_sent_now: Option<String>,
    pub busy: bool,
    /// Workers whose result is being accepted, and why it was not.
    pub(super) accepting: std::collections::HashSet<String>,
    pub(super) not_accepted: HashMap<String, String>,
    pub rows: gpui::ListState,
    pub(super) reader: ChatReader,
    pub(super) markdown: HashMap<String, Vec<MarkdownBlock>>,
    /// What the Bots are saying, below the messages.
    pub live: Vec<(RoomLive, Vec<MarkdownBlock>)>,
    /// What belongs to a message, in place of the messages.
    pub relations: Option<RoomRelations>,
    /// A message shown above everything else.
    pub(super) peek: Option<rooms_peek::RoomPeek>,
    /// The files to choose from after a click on a name.
    pub(super) file_menu: Option<rooms_file_links::FileMenu>,
    /// A message that is being looked for.
    pub seek: Option<RoomSeek>,
    /// The message someone was led to, until they scroll themselves.
    pub(super) stays: Stays,
    /// Whether the list of everyone who works is open.
    pub working_open: bool,
    /// The one kind the open list shows, or none for all.
    pub(super) working_part: Option<super::rooms_working::WorkPart>,
    /// The question whose card is open in that list.
    pub(super) waiting_open: Option<String>,
    pub(super) waiting_scroll: gpui::ScrollHandle,
    /// The questions that card goes through one after another.
    pub(super) waiting_chain: QuestionChain,
    /// The card that came by itself and takes no press yet.
    pub(super) waiting_held: Option<String>,
    /// How high that list can be in this window.
    pub(super) list_room: Rc<std::cell::Cell<gpui::Pixels>>,
    pub(super) panel: RoomPanel,
    pub(super) board: RoomBoard,
    pub(super) agents: rooms_agents::RoomAgents,
    pub(super) search: rooms_search::RoomSearch,
    pub(super) projects: rooms_projects::ProjectMenu,
    pub(super) pins_open: bool,
    pub(super) expanded_todo: Option<String>,
    /// Deletes of the lead's todos. A task still waits out the time in which
    /// it can be undone; None is on its way to the Host.
    pub(super) deleting_todos: HashMap<String, Option<gpui::Task<()>>>,
    pub(super) diffs: rooms_changes::RoomDiffs,
    /// Waits for the user before it closes an Agent.
    pub(super) closing: Option<RoomClosing>,
    /// Who was closed last, and how many files it left uncommitted. None when
    /// Git could not tell.
    pub(super) left_behind: Option<(String, Option<u64>)>,
    /// None until the user folded or unfolded the card of the lead's new
    /// conversation.
    pub(super) fresh_card_open: Option<bool>,
    /// Refusals the user is still to be asked about, in the order they came.
    pub(super) peer_questions: VecDeque<rooms_peer::PeerQuestion>,
    /// Orders the user confirmed while another request was on its way.
    waiting_orders: VecDeque<(&'static str, Value, &'static str)>,
    pub(super) taking_back: std::collections::HashSet<String>,
    /// The request on screen, and since when.
    pub(super) asked: Option<(String, Instant)>,
    notices: RoomNotices,
    /// The message that was just looked for.
    pub marked: Option<String>,
    /// What a Bot told Agents and somebody opened, by message.
    pub(super) unfolded: std::collections::HashSet<String>,
    /// Whether the messages have little room, as in the smallest dock.
    pub(super) narrow: Rc<std::cell::Cell<bool>>,
    /// Of the message area. A row is drawn while the list cannot be asked.
    pub(super) size: Rc<std::cell::Cell<gpui::Size<gpui::Pixels>>>,
    /// The rows that the list shows.
    pub(super) shown: Vec<ManagementHistoryRow>,
    /// Acceptances that show only in the card right above them.
    pub(super) accepted: AcceptedOnCards,
    pub(super) source: rooms_kept::RoomSource,
    /// The newest message that was on screen.
    pub(super) seen: std::cell::Cell<i64>,
    pub choice: CompletionChoice,
    pub(super) remote: rooms_remote::RemoteChoices,
    /// The Bot that is being given a command, and those it knows.
    pub commands: (Option<String>, Value),
    /// Writing starts as soon as the room is drawn.
    pub focus: bool,
    /// Suggested before the last message was sent, so it is out of date.
    pub old_suggestion: Option<String>,
    /// Where reading goes on.
    pub(super) reading: rooms_reading::RoomReading,
    /// What was written here, so a Terminal it asks for opens here.
    pub sent_here: Vec<String>,
    pub(super) terminals_seen: BTreeSet<String>,
    /// Grows with every change, so an answer that started before is dropped.
    pub(super) epoch: u64,
    polling: bool,
    pub(super) looked: Option<Instant>,
    notice_seen: u64,
    notice_looked: Option<Instant>,
    unsupported: Option<Instant>,
}

impl Default for NativeRooms {
    fn default() -> Self {
        let (reader, stays) = (ChatReader::default(), Stays::default());
        Self {
            list: Vec::new(),
            state: None,
            accepting: Default::default(),
            not_accepted: HashMap::new(),
            open: None,
            worktree: None,
            page: RoomPage::default(),
            loaded: false,
            draft: None,
            target: None,
            also_to: Vec::new(),
            starts: false,
            start_in: None,
            worker: Default::default(),
            join: None,
            about: None,
            reply: None,
            recall: PromptRecall::default(),
            outgoing: RoomOutgoing::default(),
            files: Default::default(),
            upload_chat: None,
            lead_form: None,
            standing_rules: None,
            order_page: None,
            checks: None,
            check_changes: Default::default(),
            lead_menu: false,
            lead_ensured: false,
            lead_missing: false,
            lead_asked: (None, 0),
            lead_help: Default::default(),
            choices: HashMap::new(),
            own_answers: HashMap::new(),
            question_pages: HashMap::new(),
            full_texts: std::collections::HashSet::new(),
            lead_options: LeadOptions::default(),
            lead_agents: None,
            error: None,
            recipient_notice: None,
            reason: None,
            not_sent_now: None,
            busy: false,
            rows: new_rows(&reader, &stays),
            reader,
            markdown: HashMap::new(),
            live: Vec::new(),
            relations: None,
            peek: None,
            file_menu: None,
            seek: None,
            stays,
            working_open: false,
            working_part: None,
            waiting_open: None,
            waiting_scroll: Default::default(),
            waiting_chain: Default::default(),
            waiting_held: None,
            list_room: Rc::new(std::cell::Cell::new(px(rooms_waiting::MOST_LIST))),
            panel: RoomPanel::default(),
            board: RoomBoard::default(),
            agents: Default::default(),
            search: Default::default(),
            projects: Default::default(),
            pins_open: false,
            expanded_todo: None,
            deleting_todos: Default::default(),
            diffs: Default::default(),
            closing: None,
            left_behind: None,
            fresh_card_open: None,
            peer_questions: VecDeque::new(),
            waiting_orders: VecDeque::new(),
            taking_back: Default::default(),
            asked: None,
            notices: RoomNotices::default(),
            marked: None,
            unfolded: Default::default(),
            narrow: Default::default(),
            size: Default::default(),
            shown: Vec::new(),
            accepted: Default::default(),
            source: Default::default(),
            seen: Default::default(),
            choice: CompletionChoice::default(),
            remote: Default::default(),
            commands: (None, Value::Null),
            focus: false,
            old_suggestion: None,
            reading: Default::default(),
            sent_here: Vec::new(),
            terminals_seen: BTreeSet::new(),
            epoch: 0,
            polling: false,
            looked: None,
            notice_seen: 0,
            notice_looked: None,
            unsupported: None,
        }
    }
}

impl NativeRooms {
    pub(super) fn toggle_todo_details(&mut self, id: String) {
        self.expanded_todo = next_expanded_todo(self.expanded_todo.as_deref(), &id);
    }

    /// Whether an answer of the Host is on its way.
    pub(super) fn polling(&self) -> bool {
        self.polling
    }
}

const TODO_UNDO_TIME: std::time::Duration = std::time::Duration::from_secs(6);
const TODO_BUSY_WAIT: std::time::Duration = std::time::Duration::from_millis(200);

fn next_expanded_todo(current: Option<&str>, id: &str) -> Option<String> {
    (current != Some(id)).then(|| id.to_owned())
}

#[cfg(test)]
mod todo_details_tests {
    use super::next_expanded_todo;

    #[test]
    fn toggles_one_expanded_todo_at_a_time() {
        assert_eq!(next_expanded_todo(None, "todo-1"), Some("todo-1".into()));
        assert_eq!(next_expanded_todo(Some("todo-1"), "todo-1"), None);
        assert_eq!(
            next_expanded_todo(Some("todo-1"), "todo-2"),
            Some("todo-2".into())
        );
    }
}

type Stays = Rc<std::cell::RefCell<Option<String>>>;

pub(super) fn new_rows(reader: &ChatReader, stays: &Stays) -> gpui::ListState {
    let rows = gpui::ListState::new(0, gpui::ListAlignment::Bottom, px(96.));
    let stays = stays.clone();
    reader.watch(&rows, move || {
        stays.take();
    });
    reader.follow(&rows);
    rows
}

fn room_row(key: String, layout: u64) -> ManagementHistoryRow {
    ManagementHistoryRow {
        key,
        layout,
        members: Vec::new(),
        range: 0..0,
    }
}

/// The words of a message as `text` puts them, with what is known about those it refers to.
pub(super) fn cited_words(message: &RoomMessage, text: &str) -> Vec<MarkdownBlock> {
    let mut words =
        management_markdown::parse(alera_gpui_desktop::editor_chat_context::words_only(text));
    cite(&mut words, &message.citations);
    link_files(&mut words, &message.file_links);
    if message.external_agent {
        management_markdown::drop_web_links(&mut words);
    }
    words
}

fn live_key(bot: &str) -> String {
    format!("live:{bot}")
}

/// The new message of a Bot that is no longer speaking.
fn became(
    row: &str,
    before: &RoomPage,
    page: &RoomPage,
    next: &[ManagementHistoryRow],
) -> Option<String> {
    let bot = row.strip_prefix("live:")?;
    if next.iter().any(|shown| shown.key == row) {
        return None;
    }
    let last = before.messages.last().map_or(0, |message| message.sequence);
    let newer = page
        .messages
        .iter()
        .filter(|message| message.sequence > last);
    let mut said = newer.filter(|message| message.author_id.as_deref() == Some(bot));
    said.next().map(|message| message.id.clone())
}

impl gpui::EventEmitter<RoomNotice> for NativeManagementPanel {}

pub(super) struct RoomLook {
    pub rooms: Vec<Room>,
    pub state: Option<RoomState>,
    /// The newest page and its version. The page itself is missing when it is
    /// the one on screen.
    pub page: Option<std::io::Result<(Option<RoomPage>, Option<String>)>>,
    pub board: Option<std::io::Result<Vec<Assignment>>>,
    /// The newest messages, read when a worker is gone.
    pub ended: Vec<(String, AssignmentState)>,
}

fn page_of(room: &str, worktree: Option<&str>) -> Value {
    let mut payload = json!({});
    if !room.is_empty() {
        payload["projectId"] = json!(room);
    }
    if let Some(worktree) = worktree {
        payload["workspaceId"] = json!(worktree);
    }
    payload
}

fn read_page(
    relay: &ManagementRelay,
    room: &str,
    worktree: Option<&str>,
    before: Option<i64>,
) -> std::io::Result<RoomPage> {
    let mut payload = page_of(room, worktree);
    if let Some(before) = before {
        payload["beforeSequence"] = json!(before);
    }
    RoomPage::read(&relay.request("roomMessages", payload)?)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "not a room page"))
}

impl NativeManagementPanel {
    pub(super) fn in_room(&self) -> bool {
        self.rooms.open.is_some()
    }

    pub(super) fn shows_all_projects(&self) -> bool {
        self.rooms.open.as_deref() == Some("")
    }

    pub(super) fn room(&self) -> Option<&Room> {
        let open = self.rooms.open.as_deref()?;
        self.rooms.list.iter().find(|room| room.project_id == open)
    }

    pub(super) fn room_draft(&self) -> Option<&Entity<QuickOpenInput>> {
        self.rooms.draft.as_ref().filter(|_| self.in_room())
    }

    /// The name of who gets the messages that name nobody.
    pub(super) fn room_lead(&self) -> Option<&str> {
        let state = self.rooms.state.as_ref()?;
        if state.can_set_lead {
            let lead = state.lead.as_ref().filter(|lead| !lead.archived);
            return lead.map(|lead| lead.name.as_str());
        }
        let id = state.lead_bot.as_deref()?;
        let mut bots = self.room_bots();
        bots.find(|(bot, _)| *bot == id).map(|(_, name)| name)
    }

    pub(super) fn can_set_lead(&self) -> bool {
        let state = self.rooms.state.as_ref();
        state.is_some_and(|state| state.can_set_lead)
    }

    /// Whether the message being written goes to the lead.
    pub(super) fn lead_answers(&self) -> bool {
        self.can_set_lead() && self.room_lead().is_some() && self.goes_to_lead()
    }

    /// Nobody else is chosen for the message being written.
    pub(super) fn goes_to_lead(&self) -> bool {
        let lead = self.known_lead().map(|lead| lead.id.as_str());
        let target = self.rooms.target.as_ref();
        self.rooms.also_to.is_empty()
            && target.is_none_or(|target| target.bot && Some(target.id.as_str()) == lead)
    }

    /// Who gets a reply to this message: whoever wrote it, or whoever an own
    /// message was for. A result is answered to the Bot that checks it, which
    /// tells the Agent. The lead takes over for those who are gone.
    pub(super) fn reply_target(&self, message: &RoomMessage) -> Option<RoomTarget> {
        let known = |target: &RoomTarget| {
            if target.bot {
                self.room_bots().any(|(id, _)| id == target.id)
            } else {
                let state = self.rooms.state.as_ref();
                self.rooms.page.reachable.contains(&target.id)
                    || state.is_some_and(|state| state.reachable.contains(&target.id))
            }
        };
        // Work on another computer is what a further message is written to,
        // and only while its Host says so.
        let remote = message.project_id.starts_with("peer:") && message.author != RoomAuthor::Bot;
        let work = message.assignment_id.as_ref();
        let work = work.or(message.target.as_ref().map(|target| &target.id));
        let work = work.filter(|_| remote).and_then(|id| {
            let item = self.rooms.page_with(&message.id).workers.get(id)?;
            Some(RoomTarget {
                bot: false,
                id: id.clone(),
                name: item.profile_name.clone(),
            })
        });
        if let Some(target) = work.filter(known) {
            return Some(target);
        }
        let asked = if message.author == RoomAuthor::User {
            message.target.clone()
        } else {
            let work = message.assignment_id.as_ref();
            let work = work.filter(|_| message.event == Some(AssignmentState::Reported));
            let work = work.and_then(|id| self.rooms.page_with(&message.id).workers.get(id));
            let checks = |(id, name): (&str, &str)| RoomTarget {
                bot: true,
                id: id.to_owned(),
                name: name.to_owned(),
            };
            work.and_then(|work| self.room_bots().find(|(id, _)| *id == work.bot_id))
                .map(checks)
                .or_else(|| message.answer_target())
        };
        asked.filter(known).or_else(|| {
            let lead = self.known_lead().filter(|lead| !lead.archived)?;
            Some(RoomTarget {
                bot: true,
                id: lead.id.clone(),
                name: lead.name.clone(),
            })
        })
    }

    pub(super) fn reply_to(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(message) = self.rooms.page.message(id) else {
            return;
        };
        let Some(target) = self.reply_target(message) else {
            return;
        };
        let words = super::rooms_close_question::card_choice_words(
            self.locale,
            &self.rooms.page.messages,
            Some(id),
            &message.text,
        )
        .unwrap_or_else(|| {
            super::rooms_close_question::own_answer_words(self.locale, &message.text)
        });
        let words = alera_core::chat_card::words(&words);
        let start = words.trim().lines().next().unwrap_or_default();
        let quote = (id.to_owned(), start.to_owned(), message.project_id.clone());
        self.clear_recipient();
        self.rooms.about = None;
        self.rooms.target = Some(target);
        self.rooms.reply = Some(quote);
        self.rooms.focus = true;
        cx.notify();
    }

    /// What is new for the user, or what waits for them when that is more.
    pub(super) fn room_count(&self) -> u64 {
        self.room_unread().max(self.waiting_count() as u64)
    }

    pub(super) fn room_unread(&self) -> u64 {
        match &self.rooms.state {
            Some(state) => state.unread,
            None => self.rooms.list.iter().map(|room| room.unread).sum(),
        }
    }

    /// Shows one project, or all for an empty one. What is being written stays.
    /// None goes back to the chat.
    pub(super) fn open_room(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        // A filter keeps the settings being edited, coming back does not.
        if id.is_none() || self.mode != Mode::Chat {
            self.rooms.lead_form = None;
            self.close_checks(cx);
            self.rooms.lead_menu = false;
            self.rooms.worker.menu = false;
        }
        self.mode = Mode::Chat;
        cx.notify();
        if self.rooms.open == id {
            return;
        }
        if id.is_some() && self.rooms.draft.is_none() {
            let draft = cx.new(QuickOpenInput::management_composer);
            cx.observe(&draft, |panel, draft, cx| {
                panel.load_room_commands(cx);
                let input = draft.read(cx);
                let query = input.query().to_owned();
                let caret = input.caret(cx);
                panel.watch_remote_project_completion(&query, caret, cx);
                cx.notify();
            })
            .detach();
            self.rooms.draft = Some(draft);
        }
        if id.is_some() {
            self.keep_dock_place(ROOM_TAB);
        }
        self.remember_room_place();
        self.keep_room();
        self.rooms.open = id;
        self.rooms.remote.query_active = false;
        self.rooms.worktree = None;
        self.rooms.error = None;
        self.restart_room(cx);
        let draft = self.rooms.draft.clone();
        if let Some(draft) = draft {
            let input = draft.read(cx);
            let query = input.query().to_owned();
            let caret = input.caret(cx);
            self.watch_remote_project_completion(&query, caret, cx);
        }
    }

    pub(super) fn room_name(&self, project: &str) -> Option<String> {
        self.rooms
            .list
            .iter()
            .find(|room| room.project_id == project)
            .map(|room| room.name.clone())
            .or_else(|| self.remote_room_name(project))
    }

    /// Opens the own chat of a Bot from here.
    pub(super) fn open_room_chat(&mut self, chat: String, cx: &mut Context<Self>) {
        if self.center {
            cx.emit(BotChatEvent::Open { chat, focus: true });
            return;
        }
        if self.show_elsewhere(&chat, cx) {
            return;
        }
        self.open_room(None, cx);
        self.select(Some(chat), cx);
    }

    /// Hands the group chat over to the main work area.
    pub(super) fn show_room_as_page(&mut self, cx: &mut Context<Self>) {
        self.open_room(None, cx);
        self.open = false;
        cx.emit(BotChatEvent::Open {
            chat: ROOM_TAB.into(),
            focus: true,
        });
    }

    pub(super) fn focus_room(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.rooms.focus) {
            return;
        }
        if let Some(draft) = self.room_draft() {
            let draft = draft.clone();
            window.defer(cx, move |window, cx| {
                draft.update(cx, |input, cx| input.focus_native_form(window, cx));
            });
        }
    }

    pub(super) fn filter_room(&mut self, worktree: Option<String>, cx: &mut Context<Self>) {
        if self.rooms.worktree != worktree {
            self.remember_room_place();
            self.keep_room();
            self.rooms.worktree = worktree;
            self.restart_room(cx);
        }
    }

    fn restart_room(&mut self, cx: &mut Context<Self>) {
        let rooms = &mut self.rooms;
        rooms.epoch = rooms.epoch.wrapping_add(1);
        rooms.page = RoomPage::default();
        rooms.loaded = false;
        rooms.rows = new_rows(&rooms.reader, &rooms.stays);
        rooms.shown.clear();
        rooms.seen.set(0);
        rooms.reading.restart();
        rooms.markdown.clear();
        rooms.live.clear();
        rooms.source.version = None;
        rooms.source.saying = Default::default();
        rooms.relations = None;
        rooms.board = RoomBoard::default();
        rooms.closing = None;
        rooms.seek = None;
        rooms.stays.take();
        rooms.looked = None;
        self.bring_back_room();
        cx.notify();
        self.refresh_rooms(cx);
    }

    /// Runs with the tick of the dock and asks only for what is on screen.
    pub(super) fn refresh_rooms(&mut self, cx: &mut Context<Self>) {
        if self.cache_due.passed() {
            cx.notify();
        }
        self.refresh_peek(cx);
        self.watch_room();
        self.poll_remote_project_completion(cx);
        self.refresh_room_agents(cx);
        let listed = self.spreads() || self.mode == Mode::Sessions;
        // The dock counts what is new for the tab, also while it is closed.
        let counts = !self.open && !self.center && !self.hub;
        let shown =
            self.open && self.in_room() && self.mode == Mode::Chat && self.room_window_visible();
        let notice = self.relay.changes().rooms();
        let notice_changed = notice != self.rooms.notice_seen;
        let notice_due = alera_gpui_desktop::management_session_changes::notice_refresh_due(
            notice_changed,
            self.rooms.notice_looked.map(|at| at.elapsed()),
        );
        let announced = self
            .rooms
            .state
            .as_ref()
            .is_some_and(|state| state.changes_announced)
            && self.relay.changes().bot_room_hearing();
        let interval = if announced {
            alera_gpui_desktop::management_session_changes::BACKUP_INTERVAL
        } else if shown {
            SHOWN_INTERVAL
        } else {
            LIST_INTERVAL
        };
        let recent = |at: Option<Instant>, time| at.is_some_and(|at| at.elapsed() < time);
        let regular_due = !recent(self.rooms.looked, interval);
        // A refresh asked for here never waits for the gap between notices.
        let due = notice_due || regular_due;
        if self.center && !shown
            || !counts && (!self.open || self.mode == Mode::Bots || !(listed || shown))
            || self.rooms.polling
            || !due
            || recent(self.rooms.unsupported, UNSUPPORTED_RETRY)
        {
            return;
        }
        self.rooms.polling = true;
        let looked = Instant::now();
        self.rooms.looked = Some(looked);
        self.rooms.notice_looked = Some(looked);
        let relay = self.relay.clone();
        let epoch = self.rooms.epoch;
        let open = shown.then(|| self.rooms.open.clone()).flatten();
        let worktree = self.rooms.worktree.clone();
        let notices = self.rooms.notices.clone();
        let copies = self.rooms.source.copies.clone();
        let on_screen = self.rooms.source.version.clone();
        let boards = shown && self.room_panel() == RoomPanel::Board;
        cx.spawn(async move |owner, cx| {
            let look = cx
                .background_spawn(async move {
                    let answer = ask_rooms(&relay, &copies)?;
                    let rooms = read_rooms(&answer).ok_or_else(|| {
                        std::io::Error::new(std::io::ErrorKind::InvalidData, "not rooms")
                    })?;
                    let state = RoomState::read(&answer);
                    let board = open.as_ref().filter(|_| boards).map(|room| {
                        let of = match room.as_str() {
                            "" => json!({}),
                            room => json!({"projectId":room}),
                        };
                        let answer = relay.request("roomBoard", of)?;
                        read_board(&answer).ok_or_else(|| std::io::ErrorKind::InvalidData.into())
                    });
                    let page = open.map(|room| {
                        let of = page_of(&room, worktree.as_deref());
                        ask_page(&relay, &copies, of, on_screen.as_deref())
                    });
                    let workers = state.as_ref().map_or(&[][..], |state| &state.workers);
                    let ended = notices.misses(workers);
                    let ended = ended
                        .then(|| read_page(&relay, "", None, None).ok())
                        .flatten();
                    let ended = ended.into_iter().flat_map(|page| page.messages);
                    let ended = ended
                        .filter_map(|message| message.assignment_id.zip(message.event))
                        .collect();
                    Ok::<_, std::io::Error>(RoomLook {
                        ended,
                        rooms,
                        state,
                        page,
                        board,
                    })
                })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                panel.rooms.polling = false;
                if look.is_ok() {
                    panel.rooms.notice_seen = notice;
                }
                if panel.rooms.epoch == epoch {
                    let page = look.as_ref().ok().and_then(|look| look.page.as_ref());
                    if let Some(Ok((_, version))) = page {
                        panel.rooms.source.version.clone_from(version);
                    }
                    panel.take_rooms(look, cx);
                } else {
                    panel.rooms.looked = None;
                }
            });
        })
        .detach();
    }

    pub(super) fn take_rooms(&mut self, look: std::io::Result<RoomLook>, cx: &mut Context<Self>) {
        let look = match look {
            Ok(look) => look,
            Err(error) => {
                if error.to_string().contains("Unknown management") {
                    self.rooms.unsupported = Some(Instant::now());
                    self.rooms.list.clear();
                    self.rooms.open = None;
                    self.rooms.lead_form = None;
                    self.rooms.checks = None;
                    self.rooms.lead_menu = false;
                    cx.notify();
                } else if !self.rooms.loaded && self.in_room() {
                    self.rooms.error.get_or_insert(NOT_LOADED);
                    cx.notify();
                }
                return;
            }
        };
        self.rooms.unsupported = None;
        let mut changed = self.rooms.list != look.rooms || self.rooms.state != look.state;
        let count = self.room_count();
        self.rooms.list = look.rooms;
        self.rooms.state = look.state;
        self.forget_answered(cx);
        if count != self.room_count() {
            cx.emit(ManagementAttentionChanged);
        }
        let workers = self.rooms.state.as_ref().map(|state| &state.workers);
        let news = workers.map(|workers| self.rooms.notices.take(workers, &look.ended));
        // Whoever reads the group chat sees it there.
        if !self.open || !self.in_room() || self.mode != Mode::Chat {
            for notice in news.into_iter().flatten() {
                cx.emit(notice);
            }
        }
        self.ask_for_lead(cx);
        // Nothing else is asked for before somebody looks.
        if !self.open {
            return;
        }
        self.follow_lead(cx);
        self.follow_checks(cx);
        self.ensure_lead(cx);
        self.load_room_commands(cx);
        self.note_ask(cx);
        // Which project the words will belong to is known when they are posted.
        let shown = self
            .rooms
            .state
            .iter()
            .filter(|_| self.shows_all_projects());
        let told = shown
            .flat_map(|state| state.live.clone())
            .collect::<Vec<_>>();
        let newest = look
            .page
            .as_ref()
            .and_then(|page| page.as_ref().ok()?.0.as_ref());
        let newest = newest.unwrap_or(&self.rooms.page);
        let live = self
            .rooms
            .source
            .saying
            .shown(&told, newest, Instant::now());
        // Reading the same words again would cost time with every look.
        let mut known = std::mem::take(&mut self.rooms.live);
        for said in live {
            let at = known.iter().position(|(known, _)| *known == said);
            changed |= at.is_none();
            let blocks = at.map(|at| known.swap_remove(at).1);
            let blocks = blocks.unwrap_or_else(|| management_markdown::parse(&said.text));
            self.rooms.live.push((said, blocks));
        }
        changed |= !known.is_empty();
        // The time that someone works goes on between two answers.
        changed |= self.in_room() && (!self.room_busy().is_empty() || self.waiting_count() > 0);
        if let Some(board) = look.board {
            changed |= self.take_board(board);
        }
        match look.page {
            Some(Ok((page, _))) => {
                let mut next = self.rooms.page.clone();
                match page {
                    Some(page) => next.renew(page),
                    None => next.messages.retain(RoomMessage::confirmed),
                }
                changed |= !self.rooms.loaded || next != self.rooms.page;
                self.rooms.loaded = true;
                if self.rooms.error == Some(NOT_LOADED) {
                    self.rooms.error = None;
                }
                let waits = |id: &String| {
                    let mut messages = next.messages.iter();
                    messages.any(|message| message.id == *id && message.is_any(&["queued"]))
                };
                if self
                    .rooms
                    .not_sent_now
                    .as_ref()
                    .is_some_and(|id| !waits(id))
                {
                    self.rooms.not_sent_now = None;
                    if self.rooms.error == Some(NOT_INTERRUPTED) {
                        self.rooms.error = None;
                        changed = true;
                    }
                }
                self.open_asked_terminal(&next, cx);
                self.show_page(next);
                self.rooms.reading.stale = !self.room_window_visible();
            }
            Some(Err(_)) if !self.rooms.loaded => {
                self.rooms.error.get_or_insert(NOT_LOADED);
                changed = true;
            }
            _ => {}
        }
        // The project may be gone.
        if self.in_room() && !self.shows_all_projects() && self.room().is_none() {
            return self.open_room(Some(String::new()), cx);
        }
        self.watch_room();
        changed |= self.find_room_place(cx);
        self.mark_room_read(cx);
        self.load_older(cx);
        self.seek_message(cx);
        if changed {
            cx.notify();
        }
    }

    /// What is read right now is older than what just changed.
    pub(super) fn look_again(&mut self, cx: &mut Context<Self>) {
        self.rooms.epoch = self.rooms.epoch.wrapping_add(1);
        self.rooms.source.version = None;
        self.rooms.looked = None;
        self.refresh_rooms(cx);
    }

    pub(super) fn show_page(&mut self, mut page: RoomPage) {
        let open = self.rooms.open.clone().unwrap_or_default();
        let worktree = self.rooms.worktree.clone();
        self.rooms
            .outgoing
            .show_in(&mut page, &open, worktree.as_deref());
        if self.is_drawing_place() {
            // The rows follow with the next frame.
            self.rooms.page = page;
            return;
        }
        let given = page.open_messages();
        let accepted = self.accepted_to_hide(&page);
        let mut next = page
            .messages
            .iter()
            .map(|message| {
                let told = message.target.as_ref().filter(|target| !target.bot);
                let worker = message.assignment_id.as_ref();
                let worker = worker.or(told.map(|target| &target.id));
                let layout = history_hash(&(
                    message,
                    worker.and_then(|id| page.workers.get(id)),
                    worker.is_some_and(|id| page.reachable.contains(id)),
                    page.is_newest_of_worker(message, &accepted),
                    accepted.contains_key(&message.id),
                    accepted.values().any(|card| *card == message.id),
                    page.happened(message),
                    self.not_accepted(message),
                    (given.contains(message.id.as_str()), self.room_can("review")),
                ));
                room_row(message.id.clone(), layout)
            })
            .collect::<Vec<_>>();
        let live = self.rooms.live.iter();
        next.extend(live.map(|(said, _)| room_row(live_key(&said.bot), history_hash(said))));
        for row in &mut self.rooms.shown {
            // What a Bot was saying goes on as the message it became.
            if let Some(id) = became(&row.key, &self.rooms.page, &page, &next) {
                row.key = id;
            }
        }
        let rows = &self.rooms.rows;
        let stays = self.rooms.stays.borrow().clone();
        if !rows.is_following_tail()
            && !self.rooms.reading.arriving
            && stays.is_none()
            && self.rooms.reader.is_at_end()
            && at_end(rows)
        {
            self.rooms.reader.follow(rows);
        }
        for changed in adjacent(keep_place(
            rows,
            &self.rooms.reader,
            &self.rooms.shown,
            &next,
        )) {
            rows.remeasure_items(changed);
        }
        // What is written meanwhile must not push it away.
        if let Some(at) = stays.and_then(|id| next.iter().position(|row| row.key == id)) {
            show_row(rows, at);
        }
        let known = &mut self.rooms.markdown;
        known.retain(|id, _| page.message(id).is_some());
        for message in &page.messages {
            // Stored text never changes, but what it refers to does.
            let shown = self.rooms.page.message(&message.id);
            let same = shown.is_none_or(|shown| {
                shown.citations == message.citations && shown.file_links == message.file_links
            });
            if message.target.is_none() && !(same && known.contains_key(&message.id)) {
                known.insert(message.id.clone(), cited_words(message, &message.text));
            }
        }
        self.rooms.shown = next;
        self.rooms.accepted = accepted;
        self.rooms.page = page;
    }

    pub(super) fn load_older(&mut self, cx: &mut Context<Self>) {
        let Some(first) = self.rooms.page.messages.first().filter(|m| m.confirmed()) else {
            return;
        };
        let first = first.sequence;
        let near_top = self.rooms.rows.logical_scroll_top().item_ix < 5
            && !self.rooms.rows.is_following_tail();
        let seeks = self
            .rooms
            .seek
            .as_ref()
            .is_some_and(RoomSeek::can_be_reached);
        // The list keeps the height it had when its scrollbar was taken, so
        // older rows wait until it is let go.
        let wanted = (near_top && !self.rooms.rows.is_scrollbar_dragging())
            || seeks
            || self.rooms.reading.reaches();
        if !self.rooms.page.has_more || !wanted || self.rooms.polling {
            return;
        }
        self.rooms.polling = true;
        let relay = self.relay.clone();
        let epoch = self.rooms.epoch;
        let room = self.rooms.open.clone().unwrap_or_default();
        let worktree = self.rooms.worktree.clone();
        cx.spawn(async move |owner, cx| {
            let page = cx
                .background_spawn(async move {
                    read_page(&relay, &room, worktree.as_deref(), Some(first))
                })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                panel.rooms.polling = false;
                if panel.rooms.epoch != epoch {
                    return;
                }
                match page {
                    Ok(page) => {
                        let mut next = panel.rooms.page.clone();
                        next.add_older(page);
                        panel.show_page(next);
                        panel.find_room_place(cx);
                        panel.seek_message(cx);
                        cx.notify();
                    }
                    Err(_) => panel.seek_failed(cx),
                }
            });
        })
        .detach();
    }

    pub(super) fn move_room_todo(&mut self, id: String, order: usize, cx: &mut Context<Self>) {
        self.change_room(
            "saveLeadTodo",
            json!({"id": id, "order": order}),
            "Could not update the todo list. Try again.",
            |_, _, _| {},
            cx,
        );
    }

    pub(super) fn toggle_room_todo(&mut self, id: String, done: bool, cx: &mut Context<Self>) {
        let status = if done { "completed" } else { "pending" };
        self.change_room(
            "saveLeadTodo",
            json!({"id": id, "status": status}),
            "Could not update the todo list. Try again.",
            |_, _, _| {},
            cx,
        );
    }

    pub(super) fn keep_room_todo_open(
        &mut self,
        id: String,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        self.change_room(
            "saveLeadTodo",
            json!({"id":id,"keepOpenOnAcceptance":enabled}),
            "Could not update the todo list. Try again.",
            |_, _, _| {},
            cx,
        );
    }

    /// Only sent once it can no longer be undone. Until then the Host keeps
    /// the item with its words, place and what it waits for.
    pub(super) fn delete_room_todo(&mut self, id: String, cx: &mut Context<Self>) {
        if self.rooms.deleting_todos.contains_key(&id) {
            return;
        }
        let waiting = id.clone();
        let task = cx.spawn(async move |owner, cx| {
            cx.background_executor().timer(TODO_UNDO_TIME).await;
            // Another change of the chat may be on its way just now.
            while owner
                .update(cx, |panel, cx| panel.send_todo_delete(&waiting, cx))
                .unwrap_or(false)
            {
                cx.background_executor().timer(TODO_BUSY_WAIT).await;
            }
        });
        self.rooms.deleting_todos.insert(id, Some(task));
        cx.notify();
    }

    pub(super) fn undo_delete_room_todo(&mut self, id: &str, cx: &mut Context<Self>) {
        if matches!(self.rooms.deleting_todos.get(id), Some(Some(_))) {
            self.rooms.deleting_todos.remove(id);
            cx.notify();
        }
    }

    /// Whether it has to be tried again.
    fn send_todo_delete(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if !self.rooms.deleting_todos.contains_key(id) {
            return false;
        }
        if self.rooms.busy {
            return true;
        }
        self.rooms.deleting_todos.insert(id.to_owned(), None);
        let sent = id.to_owned();
        self.change_room(
            "deleteLeadTodo",
            json!({"id": id}),
            "Could not update the todo list. Try again.",
            move |panel, done, _| {
                // It is still there, so its buttons come back.
                if done.is_none() {
                    panel.rooms.deleting_todos.remove(&sent);
                }
            },
            cx,
        );
        false
    }

    pub(super) fn change_room(
        &mut self,
        method: &'static str,
        payload: Value,
        failure: &'static str,
        complete: impl FnOnce(&mut Self, Option<Value>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.rooms.busy {
            return;
        }
        let stored = (method == "retryRoomMessage")
            .then(|| payload["messageId"].as_str())
            .flatten()
            .and_then(|id| self.rooms.page.message(id));
        if let Some(problem) = stored.and_then(|message| self.left_out_of_stored(message)) {
            self.rooms.error = Some(problem);
            cx.notify();
            return;
        }
        self.rooms.busy = true;
        self.rooms.error = None;
        let sent_now = (method == "sendRoomMessageNow")
            .then(|| payload["messageId"].as_str().map(str::to_owned))
            .flatten();
        // Why a message did not get to another computer is worth saying.
        let elsewhere = matches!(method, "retryRoomMessage" | "cancelRoomMessage")
            && payload["messageId"]
                .as_str()
                .and_then(|id| self.rooms.page.message(id))
                .is_some_and(|message| message.project_id.starts_with("peer:"));
        // What to send again if someone over there is in charge and the user
        // agrees. A lead's message is refused then too.
        let order = match method {
            "stopAssignment" => Some(rooms_peer::PeerOrder::Stop),
            "retryRoomMessage" => Some(rooms_peer::PeerOrder::Retry),
            _ => None,
        };
        let lead_wrote = method == "retryRoomMessage"
            && payload["messageId"]
                .as_str()
                .and_then(|id| self.rooms.page.message(id))
                .is_some_and(|message| message.author != RoomAuthor::User);
        let again = order.filter(|_| payload["confirmed"] != true).map(|order| {
            let mut payload = payload.clone();
            payload["confirmed"] = json!(true);
            (order, payload)
        });
        // The Host says why a new conversation or a rule was refused.
        let fresh_chat = method == "setRoomLeadOption"
            && payload["configId"]
                .as_str()
                .is_some_and(|id| id.starts_with("freshChat."));
        let took_back = (method == "takeBackRemoteWork")
            .then(|| payload["assignmentId"].as_str().map(str::to_owned))
            .flatten();
        let relay = self.relay.clone();
        #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
        let relay = chat_waiting_smoke::HostOfTest::of(relay, method, &payload);
        cx.spawn(async move |owner, cx| {
            let done = cx
                .background_spawn(async move { relay.request(method, payload) })
                .await;
            let taken = done.as_ref().err().and_then(rooms_peer::taken_over);
            let reason = done.as_ref().err().and_then(host_reason).map(str::to_owned);
            let done = done.ok();
            let _ = owner.update(cx, |panel, cx| {
                panel.rooms.busy = false;
                if let Some(id) = &took_back {
                    panel.rooms.taking_back.remove(id);
                }
                panel.rooms.error = done.is_none().then_some(failure);
                panel.rooms.reason = reason
                    .filter(|_| {
                        elsewhere
                            || fresh_chat
                            || matches!(
                                method,
                                "answerRoomQuestion"
                                    | "sendQuestionToAgent"
                                    | "dismissRoomQuestion"
                                    | "sendRoomMessageNow"
                                    | "stopAssignment"
                                    | "takeBackRemoteWork"
                                    | "takeOverPeerWork"
                                    | "handBackPeerWork"
                                    | "askLeadForPeerWork"
                            )
                    })
                    .map(|reason| (failure, reason));
                // Its sentences are in the table of this app.
                if method == "sendQuestionToAgent" {
                    let said = panel.rooms.reason.take().map(|(_, reason)| reason);
                    let said = said.unwrap_or_else(|| failure.to_owned());
                    let said = tr(panel.locale, &said);
                    panel.rooms.reason = done.is_none().then_some((failure, said));
                }
                panel.rooms.not_sent_now = sent_now.filter(|_| done.is_none());
                panel.rooms.epoch = panel.rooms.epoch.wrapping_add(1);
                panel.rooms.source.version = None;
                panel.rooms.looked = None;
                complete(panel, done, cx);
                match (taken, again) {
                    (Some(_), _) if lead_wrote => {
                        panel.rooms.reason = Some((failure, rooms_peer::LEAD_WROTE_IT.to_owned()));
                    }
                    (Some(computer), Some((order, payload))) => {
                        panel.rooms.error = None;
                        let then: rooms_peer::Then = std::rc::Rc::new(move |panel, cx| {
                            let payload = payload.clone();
                            panel.change_room_in_turn(method, payload, failure, cx);
                        });
                        panel.ask_again(computer, order, then, None, cx);
                    }
                    _ => {}
                }
                panel.run_waiting_order(cx);
                panel.load_peek(cx);
                cx.notify();
                panel.refresh_rooms(cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// An order the user confirmed. It waits for the request before it instead
    /// of being dropped.
    pub(super) fn change_room_in_turn(
        &mut self,
        method: &'static str,
        payload: Value,
        failure: &'static str,
        cx: &mut Context<Self>,
    ) {
        if method == "takeBackRemoteWork" {
            let id = payload["assignmentId"].as_str().unwrap_or_default();
            if !self.rooms.taking_back.insert(id.to_owned()) {
                return;
            }
        }
        if self.rooms.busy {
            self.rooms
                .waiting_orders
                .push_back((method, payload, failure));
            cx.notify();
        } else {
            self.change_room(method, payload, failure, |_, _, _| {}, cx);
        }
    }

    fn run_waiting_order(&mut self, cx: &mut Context<Self>) {
        if self.rooms.busy {
            return;
        }
        let Some((method, payload, failure)) = self.rooms.waiting_orders.pop_front() else {
            return;
        };
        // Why the one before failed stays until this one is answered.
        let shown = (self.rooms.error, self.rooms.reason.clone());
        self.change_room(method, payload, failure, |_, _, _| {}, cx);
        (self.rooms.error, self.rooms.reason) = shown;
    }

    pub(super) fn send_room_message(&mut self, cx: &mut Context<Self>) {
        let (Some(room), Some(draft)) = (self.rooms.open.clone(), self.room_draft().cloned())
        else {
            return;
        };
        let text = draft.read(cx).query().trim().to_owned();
        let files = &self.rooms.files;
        if text.is_empty() && files.ready.is_empty()
            || files.uploading()
            || draft.read(cx).composing()
            || self.needs_worktree()
            || self.remote_start_problem().is_some()
            || self.unsendable_now().is_some()
        {
            return;
        }
        let project = self.project_of_message(&room);
        if project.is_empty() && self.rooms.state.is_none() {
            self.rooms.error = Some(NEEDS_PROJECT);
            cx.notify();
            return;
        }
        let to_worker = self.rooms.target.as_ref().is_some_and(|target| !target.bot);
        let filter = self.rooms.worktree.clone();
        // What the editor shows stays on this computer for work done elsewhere.
        let text = match self.remote_start() {
            Some(_) => text,
            // The most that the Host takes for a worker and for a Bot. A
            // worker also gets the paths of the files, and both have to fit.
            None => {
                let files = self.rooms.files.ready.len();
                let max = match to_worker || self.rooms.starts {
                    true if files > 0 => 4096usize.saturating_sub(32 + files * 320),
                    true => 4096,
                    false => 16 * 1024,
                };
                // Only one known recipient that already runs keeps what it
                // gets. Anything else is sent the text every time.
                let recipients: Vec<&str> = self
                    .rooms
                    .target
                    .iter()
                    .map(|target| target.id.as_str())
                    .chain(self.rooms.also_to.iter().map(|_| ""))
                    .collect();
                let key = alera_gpui_desktop::editor_assist::room_sent_key(
                    &recipients,
                    self.rooms.starts,
                );
                self.with_shown_editor(&text, key.as_deref(), max, cx)
            }
        };
        let message = RoomDraft {
            id: uuid::Uuid::new_v4().to_string(),
            workspace_id: filter.filter(|_| !to_worker && project == room),
            project_id: project,
            text,
            reply_to: self.rooms.reply.as_ref().map(|(id, ..)| id.clone()),
            target: self.rooms.target.clone(),
            also_to: self.rooms.also_to.clone(),
            start_in: self.rooms.start_in.clone().filter(|_| self.rooms.starts),
            remote: self.remote_start(),
            // What was chosen for another computer counts only while it takes it.
            choice: match &self.rooms.remote.selected {
                Some(_) if self.remote_worker().is_none() => Default::default(),
                _ => self.rooms.worker.choice.clone(),
            },
            join: self.rooms.join.clone(),
            attachments: std::mem::take(&mut self.rooms.files.ready),
            undo: self.undo_setting() == Some(true),
        };
        self.rooms.sent_here.push(message.id.clone());
        self.rooms.panel = RoomPanel::Messages;
        let lead = self
            .rooms
            .state
            .as_ref()
            .and_then(|room| room.lead.as_ref());
        self.rooms.old_suggestion = lead.and_then(|lead| lead.suggestion.clone());
        draft.update(cx, |input, cx| input.set_query("", cx));
        self.clear_recipient();
        self.rooms.about = None;
        self.rooms.reading.arrive();
        self.rooms.reading.unread_from = None;
        self.rooms.reader.follow(&self.rooms.rows);
        self.send_outgoing(message, cx);
    }

    /// ID and name of the Bots, which the dock follows anyway.
    pub(super) fn room_bots(&self) -> impl Iterator<Item = (&str, &str)> {
        let active = self.bots.profiles.iter().filter(|bot| !bot.archived);
        active.map(|bot| (bot.id.as_str(), bot.name.as_str()))
    }
}
