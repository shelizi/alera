//! Everything a Bot can do, shared by its row menu and its details.
use super::*;
use gpui_kit::component::menu::PopupMenu;

#[derive(Clone)]
pub(super) enum BotCommand {
    /// A template, or an empty form.
    Create(Option<usize>),
    Browse,
    Open(String),
    OpenChat(String, String),
    NewChat(String),
    Details(String),
    Edit(String),
    Pin(String, bool),
    Move(String, bool),
    Archive(String),
    Restore(String),
    Delete(String),
    SetHome(String, String),
    RemoveChat(String, String),
    ChooseWorktree(String, String),
    GoToWorktree(String, String),
    ClearWorktree(String, String),
    Schedules(String),
    ChangeAgent(String),
    PauseWorkers(String, bool),
    Sort(BotSort),
    ToggleArchived,
    Refresh,
}

pub(super) type BotMenuItem = Option<(&'static str, BotCommand)>;

/// `None` separates groups. The lead of the group chat is neither archived nor
/// deleted. Without `work` the Host does not record workers.
pub(super) fn bot_menu_items(
    bot: &BotProfile,
    work: Option<&BotWork>,
    leads: bool,
) -> Vec<BotMenuItem> {
    let id = || bot.id.clone();
    if bot.archived {
        let mut items = vec![Some(("Restore Bot", BotCommand::Restore(id())))];
        if !leads {
            items.extend([None, Some(("Delete Bot", BotCommand::Delete(id())))]);
        }
        return items;
    }
    let mut items = vec![
        Some(("New Chat", BotCommand::NewChat(id()))),
        Some(("Bot Details", BotCommand::Details(id()))),
        Some(("Edit Bot", BotCommand::Edit(id()))),
        Some(("Schedules", BotCommand::Schedules(id()))),
    ];
    if let Some(work) = work {
        let paused = work.paused.is_some();
        items.push(Some((
            if paused {
                "Resume Workers"
            } else {
                "Pause Workers"
            },
            BotCommand::PauseWorkers(id(), !paused),
        )));
    }
    items.extend([
        None,
        Some((
            if bot.pinned { "Unpin Bot" } else { "Pin Bot" },
            BotCommand::Pin(id(), !bot.pinned),
        )),
        Some(("Move Up", BotCommand::Move(id(), true))),
        Some(("Move Down", BotCommand::Move(id(), false))),
    ]);
    if !leads {
        items.extend([
            None,
            Some(("Archive Bot", BotCommand::Archive(id()))),
            Some(("Delete Bot", BotCommand::Delete(id()))),
        ]);
    }
    items
}

pub(super) fn chat_menu_items(bot: &BotProfile, chat: &str) -> Vec<BotMenuItem> {
    let ids = || (bot.id.clone(), chat.to_owned());
    let command = |build: fn(String, String) -> BotCommand| {
        let (bot, chat) = ids();
        build(bot, chat)
    };
    let mut items = Vec::new();
    if bot.home() != Some(chat) {
        items.push(Some(("Set Home Chat", command(BotCommand::SetHome))));
    }
    items.push(Some((
        "Change Agent",
        BotCommand::ChangeAgent(chat.to_owned()),
    )));
    items.push(Some((
        "Choose Worktree",
        command(BotCommand::ChooseWorktree),
    )));
    if bot.worktrees_by_session.contains_key(chat) {
        items.push(Some(("Go to Worktree", command(BotCommand::GoToWorktree))));
        items.push(Some(("Clear Worktree", command(BotCommand::ClearWorktree))));
    }
    items.push(None);
    items.push(Some(("Remove Chat", command(BotCommand::RemoveChat))));
    items
}

pub(super) fn fill_bot_menu(
    mut menu: PopupMenu,
    locale: UiLocale,
    items: &[BotMenuItem],
    run: impl Fn(BotCommand, &mut gpui::App) + Clone + 'static,
) -> PopupMenu {
    for item in items {
        let Some((label, command)) = item.clone() else {
            menu = menu.separator();
            continue;
        };
        let run = run.clone();
        menu = menu.item(
            PopupMenuItem::new(bot_text(locale, label))
                .on_click(move |_, _, cx| run(command.clone(), cx)),
        );
    }
    menu
}

#[cfg(test)]
#[test]
fn management_bot_menu_keeps_the_lead() {
    let mut bot = BotProfile::default();
    let offers = |bot: &BotProfile, leads| {
        let items = bot_menu_items(bot, None, leads).into_iter().flatten();
        let mut labels = items.map(|(label, _)| label);
        labels.any(|label| matches!(label, "Archive Bot" | "Delete Bot"))
    };
    assert!(offers(&bot, false) && !offers(&bot, true));
    bot.archived = true;
    assert!(offers(&bot, false) && !offers(&bot, true));
}
