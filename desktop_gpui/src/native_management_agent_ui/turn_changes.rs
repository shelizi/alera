//! The files a finished turn changed, as one card below its answer.
use super::{tool_details::change_notes, *};
use crate::native_ui_icons::explorer_file_icon_element;

const SHOWN: usize = 5;

/// Everything a turn did to one file.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct ChangedFile {
    pub path: String,
    pub added: u64,
    pub removed: u64,
    /// Keys of the calls that touched it, oldest first.
    pub calls: Vec<String>,
}

/// In the order the turn first touched them.
pub(super) fn changed_files(messages: &[ManagementMessage]) -> Vec<ChangedFile> {
    let mut files: Vec<ChangedFile> = Vec::new();
    let mut known = HashMap::new();
    for tool in messages.iter().filter_map(|message| message.tool.as_ref()) {
        for change in &tool.files {
            let index = *known.entry(change.path.as_str()).or_insert_with(|| {
                files.push(ChangedFile {
                    path: change.path.clone(),
                    added: 0,
                    removed: 0,
                    calls: Vec::new(),
                });
                files.len() - 1
            });
            let file = &mut files[index];
            file.added += change.added;
            file.removed += change.removed;
            if file.calls.last() != Some(&tool.key) {
                file.calls.push(tool.key.clone());
            }
        }
    }
    files
}

/// Name and directory of a path of either platform.
fn split_path(path: &str) -> (&str, &str) {
    match path.rsplit_once(['/', '\\']) {
        Some((directory, name)) => (name, directory),
        None => (path, ""),
    }
}

/// Names one opened file of one card.
pub(super) fn change_id(row: &str, path: &str) -> String {
    format!("{row}\n{path}")
}

impl LocalSession {
    /// Whether the details of a call are on screen somewhere.
    pub(super) fn shows_details(&self, key: &str) -> bool {
        self.expanded_tools.contains(key)
            || self
                .chat
                .open_changes
                .values()
                .any(|calls| calls.iter().any(|call| call == key))
    }

    /// Rows whose opened files show this call.
    pub(super) fn change_rows(&self, key: &str) -> Vec<usize> {
        let shown = self
            .chat
            .open_changes
            .iter()
            .filter(|(_, calls)| calls.iter().any(|call| call == key))
            .filter_map(|(id, _)| id.split_once('\n'))
            .map(|(row, _)| row)
            .collect::<Vec<_>>();
        self.history_rows
            .iter()
            .enumerate()
            .filter(|(_, row)| shown.contains(&row.key.as_str()))
            .map(|(index, _)| index)
            .collect()
    }

    /// Changes with what the card of a turn shows.
    pub(super) fn changes_layout(&self, row: &str, messages: &[ManagementMessage]) -> u64 {
        let opened = changed_files(messages)
            .iter()
            .map(|file| {
                let open = self
                    .chat
                    .open_changes
                    .contains_key(&change_id(row, &file.path));
                let revisions = file
                    .calls
                    .iter()
                    .filter(|_| open)
                    .map(|key| self.chat.details.revision(key))
                    .collect::<Vec<_>>();
                (open, revisions)
            })
            .collect::<Vec<_>>();
        history_hash(&(opened, self.chat.all_changes.contains(row)))
    }

    pub(super) fn dirty_row(&mut self, key: &str) {
        self.history_dirty
            .extend(self.history_rows.iter().position(|row| row.key == key));
    }
}

/// A card of changed files. The chat that shows it keeps what is open.
pub(super) struct ChangesCard<'a> {
    pub row: &'a str,
    pub files: Vec<ChangedFile>,
    pub all: bool,
    pub open: &'a dyn Fn(&str) -> bool,
    /// What an opened file shows.
    pub body: &'a dyn Fn(&ChangedFile) -> gpui::Div,
    pub show_all: fn(&mut NativeManagementPanel, &str, &mut Context<NativeManagementPanel>),
    /// Gets the row, the path and the calls of a file.
    pub toggle:
        fn(&mut NativeManagementPanel, &str, &str, &[String], &mut Context<NativeManagementPanel>),
}

impl ChangesCard<'_> {
    pub(super) fn draw(
        self,
        locale: UiLocale,
        cx: &mut Context<NativeManagementPanel>,
    ) -> gpui::Div {
        let (row, files) = (self.row, &self.files);
        let all = self.all || files.len() <= SHOWN;
        let shown = if all { files.len() } else { SHOWN };
        let mut card = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .p_2()
            .rounded(px(10.))
            .border_1()
            .border_color(rgb(BORDER_ACTIVE))
            .text_xs()
            .text_color(rgb(MUTED));
        if files.len() > 1 {
            let totals = management_center::ManagementFileChange {
                path: String::new(),
                added: files.iter().map(|file| file.added).sum(),
                removed: files.iter().map(|file| file.removed).sum(),
            };
            card = card.child(
                div()
                    .h(px(24.))
                    .px_1()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(div().flex_1().min_w_0().truncate().child(chat_template(
                        locale,
                        "{count} changed files",
                        "count",
                        &files.len().to_string(),
                    )))
                    .children(counts(&totals)),
            );
        }
        for (index, file) in files.iter().take(shown).enumerate() {
            card = card.child(self.file(index, file, cx));
        }
        if !all {
            let (target, show_all) = (row.to_owned(), self.show_all);
            card = card.child(
                div()
                    .id(gpui::SharedString::from(format!("{row}-more")))
                    .h(px(24.))
                    .px_1()
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .hover(|style| style.text_color(rgb(TEXT)))
                    .child(chat_template(
                        locale,
                        "Show {count} More",
                        "count",
                        &(files.len() - SHOWN).to_string(),
                    ))
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        show_all(panel, &target, cx);
                        cx.notify();
                    })),
            );
        }
        card
    }

    fn file(
        &self,
        index: usize,
        file: &ChangedFile,
        cx: &mut Context<NativeManagementPanel>,
    ) -> gpui::Div {
        let (row, toggle) = (self.row.to_owned(), self.toggle);
        let open = (self.open)(&file.path);
        let (name, directory) = split_path(&file.path);
        let change = management_center::ManagementFileChange {
            path: file.path.clone(),
            added: file.added,
            removed: file.removed,
        };
        let path = file.path.clone();
        let (target, calls) = (path.clone(), file.calls.clone());
        div()
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .id(gpui::SharedString::from(format!("{row}-file-{index}")))
                    .h(px(24.))
                    .px_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .rounded_sm()
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(ELEVATED)))
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(path.clone()).build(window, cx)
                    })
                    .child(
                        explorer_file_icon_element(name, false, false, 14., MUTED).flex_shrink_0(),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(TEXT))
                            .child(name.to_owned()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(directory.to_owned()),
                    )
                    .children(counts(&change))
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        toggle(panel, &row, &target, &calls, cx);
                        cx.notify();
                    })),
            )
            .when(open, |row| row.child((self.body)(file)))
    }
}

impl NativeManagementPanel {
    pub(super) fn changes_card(
        &self,
        local: &LocalSession,
        row: &str,
        messages: &[ManagementMessage],
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        ChangesCard {
            row,
            files: changed_files(messages),
            all: local.chat.all_changes.contains(row),
            open: &|path| local.chat.open_changes.contains_key(&change_id(row, path)),
            body: &|file| self.file_diffs(local, file),
            show_all: |panel, row, _| {
                if let Some(local) = panel.selected_local() {
                    local.chat.all_changes.insert(row.to_owned());
                    local.history_list.pause_following_tail();
                    local.dirty_row(row);
                }
            },
            toggle: |panel, row, path, calls, cx| {
                let id = change_id(row, path);
                if let Some(local) = panel.selected_local() {
                    if local.chat.open_changes.remove(&id).is_none() {
                        local.chat.open_changes.insert(id, calls.to_vec());
                    }
                    local.history_list.pause_following_tail();
                    local.dirty_row(row);
                }
                panel.load_tool_details(cx);
            },
        }
        .draw(self.locale, cx)
        .into_any_element()
    }

    pub(super) fn selected_local(&mut self) -> Option<&mut LocalSession> {
        self.local.get_mut(self.selected.as_ref()?)
    }
}

fn counts(change: &management_center::ManagementFileChange) -> Vec<gpui::Div> {
    change_notes(std::slice::from_ref(change))
        .into_iter()
        .map(|(note, color)| div().flex_shrink_0().text_color(rgb(color)).child(note))
        .collect()
}

#[cfg(test)]
#[test]
fn management_bot_chat_adds_up_the_changes_of_a_turn() {
    let call = |key: &str, files: &[(&str, u64, u64)]| ManagementMessage {
        kind: "Tool",
        tool: Some(management_center::ManagementToolCall {
            key: key.into(),
            files: files
                .iter()
                .map(
                    |(path, added, removed)| management_center::ManagementFileChange {
                        path: (*path).into(),
                        added: *added,
                        removed: *removed,
                    },
                )
                .collect(),
            ..Default::default()
        }),
        ..Default::default()
    };
    let files = changed_files(&[
        call("1", &[("src/b.rs", 2, 1), ("a.rs", 1, 0), ("a.rs", 1, 0)]),
        ManagementMessage::default(),
        call("2", &[]),
        call("3", &[("src/b.rs", 5, 0)]),
    ]);
    let shown = files
        .iter()
        .map(|file| {
            (
                file.path.as_str(),
                file.added,
                file.removed,
                file.calls.join(","),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        shown,
        [
            ("src/b.rs", 7, 1, "1,3".to_owned()),
            ("a.rs", 2, 0, "1".to_owned())
        ]
    );
    assert_eq!(split_path("lib\\src/x.dart"), ("x.dart", "lib\\src"));
    assert_eq!(split_path("x"), ("x", ""));
}
