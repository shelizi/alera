//! The list above the composer: commands of the Agent after "/", and files of
//! the chosen worktree after "@", and projects after "#".
use super::{
    chat_project::{matching_projects, ChatProject},
    rooms_recipient::project_trigger,
    *,
};
use alera_gpui_desktop::{
    file_search::WorkspaceFileIndex,
    management_bots::{exact_bot_workspace, BotWorktree},
};
use std::sync::Arc;

const MAX_ITEMS: usize = 50;
const INDEX_AGE: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Trigger<'a> {
    Command(&'a str),
    File(&'a str),
}

/// What is being completed right before the caret.
pub(super) fn trigger(text: &str, caret: usize) -> Option<Trigger<'_>> {
    let before = text.get(..caret)?;
    if let Some(name) = before.strip_prefix('/') {
        if !name.contains(char::is_whitespace) {
            return Some(Trigger::Command(name));
        }
    }
    let word = before
        .rsplit(char::is_whitespace)
        .next()
        .unwrap_or_default();
    word.strip_prefix('@').map(Trigger::File)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct CompletionItem {
    pub title: String,
    pub detail: String,
    pub insert: String,
    /// The message is about it then, and the word goes away.
    pub project: Option<ChatProject>,
}

pub(super) struct Completion {
    query: String,
    items: Vec<CompletionItem>,
    selected: usize,
}

/// Names that begin with the query come first, then names that contain it,
/// then descriptions.
pub(super) fn matching_commands(commands: &Value, query: &str) -> Vec<CompletionItem> {
    let query = query.to_lowercase();
    let mut found = commands
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|command| {
            let name = field(command, "name");
            let name = name.trim_start_matches('/').to_owned();
            let description = field(command, "description");
            let lower = name.to_lowercase();
            let rank = if lower.starts_with(&query) {
                0
            } else if lower.contains(&query) {
                1
            } else if description.to_lowercase().contains(&query) {
                2
            } else {
                return None;
            };
            let hint = field(command, "hint");
            (!name.is_empty()).then(|| {
                let title = if hint.is_empty() {
                    format!("/{name}")
                } else {
                    format!("/{name} {hint}")
                };
                let insert = format!("/{name} ");
                let item = CompletionItem {
                    title,
                    detail: description,
                    insert,
                    project: None,
                };
                (rank, item)
            })
        })
        .collect::<Vec<_>>();
    found.sort_by_key(|(rank, _)| *rank);
    found
        .into_iter()
        .take(MAX_ITEMS)
        .map(|(_, item)| item)
        .collect()
}

fn file_item(path: &Path) -> CompletionItem {
    let shown = path.to_string_lossy().replace('\\', "/");
    let (folder, name) = shown.rsplit_once('/').unwrap_or(("", &shown));
    CompletionItem {
        title: name.to_owned(),
        detail: folder.to_owned(),
        insert: format!("`{shown}` "),
        project: None,
    }
}

/// Files of the worktree that was chosen for this chat.
#[derive(Default)]
pub(super) struct WorktreeFiles {
    /// Set for a page, whose Bot only the dock knows.
    pub source: Option<(RuntimeCliBridge, BotWorktree)>,
    index: Option<(BotWorktree, Instant, Arc<WorkspaceFileIndex>)>,
    loading: bool,
    found: Option<(String, Vec<CompletionItem>)>,
}

/// Where the person is in the list, for one exact query.
#[derive(Default)]
pub(super) struct CompletionChoice {
    pub(super) query: String,
    pub(super) index: usize,
    pub(super) dismissed: bool,
}

impl NativeManagementPanel {
    fn files_source(&self) -> Option<(RuntimeCliBridge, BotWorktree)> {
        self.files
            .source
            .clone()
            .or_else(|| self.bot_worktree(self.selected.as_ref()?))
    }

    /// Runs after every change of the draft.
    pub(super) fn look_up_files(&mut self, cx: &mut Context<Self>) {
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get(id)) else {
            return;
        };
        let input = local.draft.read(cx);
        let query = match input.caret(cx).and_then(|at| trigger(input.query(), at)) {
            Some(Trigger::File(query)) => query.to_owned(),
            _ => return,
        };
        let Some((bridge, target)) = self.files_source() else {
            return;
        };
        let index = self
            .files
            .index
            .as_ref()
            .filter(|(known, _, _)| *known == target);
        let stale = index.is_none_or(|(_, at, _)| at.elapsed() > INDEX_AGE);
        let index = index.map(|(_, _, index)| index.clone());
        if stale && !self.files.loading {
            self.files.loading = true;
            cx.spawn(async move |owner, cx| {
                let wanted = target.clone();
                let index = cx
                    .background_spawn(async move {
                        let catalog = bridge.list_runtime_catalog().ok()?;
                        let root = exact_bot_workspace(&catalog, &wanted)?.path.clone();
                        WorkspaceFileIndex::scan(&root).ok()
                    })
                    .await;
                let _ = owner.update(cx, |panel, cx| {
                    panel.files.loading = false;
                    if let Some(index) = index {
                        panel.files.index = Some((target, Instant::now(), Arc::new(index)));
                        panel.look_up_files(cx);
                    }
                });
            })
            .detach();
        }
        let Some(index) = index else {
            return;
        };
        if self
            .files
            .found
            .as_ref()
            .is_some_and(|(known, _)| *known == query)
            && !stale
        {
            return;
        }
        cx.spawn(async move |owner, cx| {
            let wanted = query.clone();
            let items = cx
                .background_spawn(async move {
                    index
                        .search(&wanted, MAX_ITEMS)
                        .iter()
                        .map(|path| file_item(path.strip_prefix(index.root()).unwrap_or(path)))
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                panel.files.found = Some((query, items));
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn completion(&self, cx: &gpui::App) -> Option<Completion> {
        let local = self.local.get(self.selected.as_ref()?)?;
        let input = local.draft.read(cx);
        let (text, caret) = (input.query(), input.caret(cx)?);
        let about = project_trigger(text, caret).filter(|_| self.takes_project());
        let about = about.map(|(word, name)| (word, matching_projects(&self.projects, name)));
        let (query, items) = match (about, trigger(text, caret)) {
            (Some((word, items)), _) => (word.to_owned(), items),
            (None, None) => return None,
            (None, Some(Trigger::Command(name))) => (
                format!("/{name}"),
                matching_commands(&self.view["live"]["commands"], name),
            ),
            (None, Some(Trigger::File(name))) => {
                self.files_source()?;
                let (known, items) = self.files.found.as_ref()?;
                // The previous answer stays until the next one is there.
                if !name.starts_with(known.as_str()) && !known.starts_with(name) {
                    return None;
                }
                (format!("@{name}"), items.clone())
            }
        };
        let choice = &self.completion_choice;
        let same = choice.query == query;
        if items.is_empty() || same && choice.dismissed {
            return None;
        }
        let selected = if same { choice.index } else { 0 };
        Some(Completion {
            query,
            selected: selected.min(items.len() - 1),
            items,
        })
    }

    /// Whether the key belonged to the list.
    pub(super) fn move_completion(&mut self, down: bool, cx: &mut Context<Self>) -> bool {
        let Some(completion) = self.completion(cx) else {
            return false;
        };
        let count = completion.items.len();
        let step = if down { 1 } else { count - 1 };
        let index = (completion.selected + step) % count;
        self.completion_choice = CompletionChoice {
            query: completion.query,
            index,
            dismissed: false,
        };
        self.completion_scroll.scroll_to_item(index);
        cx.notify();
        true
    }

    pub(super) fn dismiss_completion(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(completion) = self.completion(cx) else {
            return false;
        };
        self.completion_choice = CompletionChoice {
            query: completion.query,
            index: 0,
            dismissed: true,
        };
        cx.notify();
        true
    }

    pub(super) fn accept_completion(
        &mut self,
        index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(completion) = self.completion(cx) else {
            return false;
        };
        let item = completion.items.get(index.unwrap_or(completion.selected));
        let local = self.selected.as_ref().and_then(|id| self.local.get_mut(id));
        if let (Some(item), Some(local)) = (item, local) {
            if item.project.is_some() {
                local.chat.project = item.project.clone();
            }
            local.draft.clone().update(cx, |input, cx| {
                input.replace_before_caret(completion.query.len(), &item.insert, window, cx)
            });
        }
        cx.notify();
        true
    }

    pub(super) fn completion_list(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let completion = self.completion(cx)?;
        let items = completion.items.iter();
        let items = items.map(|item| (item.title.clone(), item.detail.clone()));
        Some(completion_rows(
            "management-completions",
            items.collect(),
            completion.selected,
            &self.completion_scroll,
            |panel, index, window, cx| {
                panel.accept_completion(Some(index), window, cx);
            },
            cx,
        ))
    }
}

/// The list above a composer: names with what tells them apart.
pub(super) fn completion_rows(
    id: &'static str,
    items: Vec<(String, String)>,
    selected: usize,
    scroll: &gpui::ScrollHandle,
    accept: fn(&mut NativeManagementPanel, usize, &mut Window, &mut Context<NativeManagementPanel>),
    cx: &mut Context<NativeManagementPanel>,
) -> gpui::AnyElement {
    let rows = items
        .into_iter()
        .enumerate()
        .map(|(index, (title, detail))| {
            div()
                .id(gpui::SharedString::from(format!("{id}-{index}")))
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .min_h(px(28.))
                .rounded_md()
                .cursor_pointer()
                .when(index == selected, |row| row.bg(rgb(ACTIVE)))
                .hover(|style| style.bg(rgb(ACTIVE)))
                .child(div().flex_shrink_0().max_w(px(300.)).truncate().child(title))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(detail),
                )
                // The caret has to stay where it is.
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(move |panel, _, window, cx| {
                        cx.stop_propagation();
                        window.prevent_default();
                        accept(panel, index, window, cx);
                    }),
                )
        })
        .collect::<Vec<_>>();
    div()
        .id(id)
        .track_scroll(scroll)
        .max_h(px(220.))
        .overflow_y_scroll()
        .p_1()
        .rounded_xl()
        .border_1()
        .border_color(rgb(BORDER_ACTIVE))
        .bg(rgb(ELEVATED))
        .text_sm()
        .children(rows)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn management_bot_chat_completes_only_where_a_word_begins() {
        assert_eq!(trigger("/", 1), Some(Trigger::Command("")));
        assert_eq!(trigger("/rev now", 4), Some(Trigger::Command("rev")));
        assert_eq!(trigger("/rev now", 8), None);
        assert_eq!(trigger("see /rev", 8), None);
        assert_eq!(trigger("see @lib/ma", 11), Some(Trigger::File("lib/ma")));
        assert_eq!(trigger("/rev @a", 7), Some(Trigger::File("a")));
        assert_eq!(trigger("看\n@字", 8), Some(Trigger::File("字")));
        assert_eq!(trigger("me@home", 7), None);
        assert_eq!(trigger("@a b", 4), None);
        assert_eq!(trigger("字", 1), None, "never inside a character");
    }

    #[test]
    fn management_bot_chat_commands_rank_names_before_descriptions() {
        let commands = json!([
            {"name":"notes","description":"Review notes","hint":""},
            {"name":"pre-review","description":"","hint":""},
            {"name":"Review","description":"Look at a change","hint":"branch"},
            {"name":"","description":"review","hint":""},
            {"name":"clear","description":"Start over","hint":""}
        ]);
        let titles = |query: &str| {
            matching_commands(&commands, query)
                .into_iter()
                .map(|item| item.title)
                .collect::<Vec<_>>()
        };
        assert_eq!(titles("rev"), ["/Review branch", "/pre-review", "/notes"]);
        assert_eq!(titles("").len(), 4);
        assert!(titles("nothing").is_empty());
        assert_eq!(matching_commands(&commands, "rev")[0].insert, "/Review ");
        assert!(matching_commands(&Value::Null, "").is_empty());
        let file = file_item(Path::new("lib/src/main.dart"));
        assert_eq!(
            (
                file.title.as_str(),
                file.detail.as_str(),
                file.insert.as_str()
            ),
            ("main.dart", "lib/src", "`lib/src/main.dart` ")
        );
        assert_eq!(file_item(Path::new("a.md")).detail, "");
    }
}
