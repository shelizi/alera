//! File names in the words of a message. A click opens the file beside the
//! chat, or a list when the name can mean several.
use super::{
    rooms_view::LINK,
    selectable_text::{selectable, SelectableStyledText, TextLink},
    *,
};
use crate::{native_chat_file_spot_ui::ChatFileSpot, native_chat_file_ui::ChatFileLink};
use alera_gpui_desktop::message_file_links::{links_in_text, FileLink, LinkedFile};
use gpui_kit::component::menu::PopupMenu;
use std::{ops::Range, sync::Arc};

enum PlainTextLink {
    File(Arc<FileLink>),
    Web(String),
}

pub(super) struct FileMenu {
    pub menu: Entity<PopupMenu>,
    position: gpui::Point<gpui::Pixels>,
    /// Shown in the dialog with a message, and not in the chat.
    peeked: bool,
    _dismiss: gpui::Subscription,
}

/// The project and worktree, or that it lies in none.
fn place_of(locale: UiLocale, file: &LinkedFile) -> String {
    match file.place.is_empty() {
        true => tr(locale, "Outside the project"),
        false => file.place.clone(),
    }
}

pub(super) fn file_link(
    locale: UiLocale,
    words: std::ops::Range<usize>,
    link: &FileLink,
) -> TextLink {
    let tooltip = match link.files.as_slice() {
        [file] if !link.more => format!("{}\n{}", file.shown, place_of(locale, file)),
        _ => tr(locale, "Several files have this name. Click to choose one."),
    };
    TextLink {
        words,
        tooltip: Some(tooltip.into()),
    }
}

impl NativeManagementPanel {
    /// A text without Markdown in which file names can be clicked. `first`
    /// marks words before all of them.
    pub(super) fn words_with_files(
        &self,
        key: String,
        text: String,
        first: Option<(std::ops::Range<usize>, gpui::HighlightStyle)>,
        links: &[Arc<FileLink>],
        addresses: bool,
        cx: &mut Context<Self>,
    ) -> SelectableStyledText {
        let start = first.as_ref().map_or(0, |(words, _)| words.end);
        let mut found = links_in_text(&text[start..], links);
        for (words, _) in &mut found {
            *words = words.start + start..words.end + start;
        }
        let web_links = alera_gpui_desktop::management_markdown::web_links_in_text(&text)
            .into_iter()
            .filter(|(words, _)| addresses && words.start >= start)
            .collect::<Vec<_>>();
        found.retain(|(words, _)| {
            !web_links
                .iter()
                .any(|(web, _)| words.start < web.end && web.start < words.end)
        });
        let mut targets = found
            .into_iter()
            .map(|(words, link)| (words, PlainTextLink::File(link)))
            .chain(
                web_links
                    .into_iter()
                    .map(|(words, url)| (words, PlainTextLink::Web(url))),
            )
            .collect::<Vec<(Range<usize>, PlainTextLink)>>();
        targets.sort_by_key(|(words, _)| words.start);
        let color = Some(gpui::Hsla::from(rgb(LINK)));
        let underline = gpui::UnderlineStyle {
            thickness: px(1.),
            color,
            wavy: false,
        };
        let looks = targets.iter().map(|(words, _)| {
            (
                words.clone(),
                gpui::HighlightStyle {
                    color,
                    underline: Some(underline),
                    ..Default::default()
                },
            )
        });
        let text = selectable(key, text, first.into_iter().chain(looks));
        if targets.is_empty() {
            return text;
        }
        let shown = targets
            .iter()
            .map(|(words, target)| match target {
                PlainTextLink::File(link) => file_link(self.locale, words.clone(), &link),
                PlainTextLink::Web(_) => TextLink {
                    words: words.clone(),
                    tooltip: Some(
                        tr(
                            self.locale,
                            "Click to open in the default browser; Ctrl or Command-click to open in Alera Preview",
                        )
                        .into(),
                    ),
                },
            })
            .collect();
        let owner = cx.entity().downgrade();
        text.with_links(shown, move |at, position, modifiers, window, cx| {
            let _ = owner.update(cx, |panel, cx| {
                let Some((_, target)) = targets.get(at) else {
                    return;
                };
                match target {
                    PlainTextLink::File(link) => {
                        panel.follow_file_link(&link, position, window, cx)
                    }
                    PlainTextLink::Web(url) => {
                        if modifiers.control || modifiers.platform {
                            cx.emit(BotChatEvent::OpenWebPreview(url.clone()));
                        } else {
                            cx.open_url(&url);
                        }
                    }
                }
            });
        })
    }

    pub(super) fn follow_file_link(
        &mut self,
        link: &Arc<FileLink>,
        position: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(file) = link.only() {
            return self.open_linked_file(file, link.line, cx);
        }
        let (locale, owner, link) = (self.locale, cx.entity().downgrade(), link.clone());
        let before = window.focused(cx);
        let menu = PopupMenu::build(window, cx, move |menu, _, _| {
            let menu = menu.max_w(px(480.)).scrollable(true);
            let menu = match before {
                Some(focus) => menu.action_context(focus),
                None => menu,
            };
            let menu = link.files.iter().fold(menu, |menu, file| {
                let (shown, place) = (file.shown.clone(), place_of(locale, file));
                let (owner, file, line) = (owner.clone(), file.clone(), link.line);
                let row = PopupMenuItem::element(move |_, _| {
                    let place = div().text_xs().text_color(rgb(MUTED)).child(place.clone());
                    div()
                        .min_w_0()
                        .py_1()
                        .flex()
                        .flex_col()
                        .child(shown.clone())
                        .child(place)
                });
                menu.item(row.on_click(move |_, _, cx| {
                    let _ = owner.update(cx, |panel, cx| panel.open_linked_file(&file, line, cx));
                }))
            });
            match link.more {
                true => menu.label(tr(locale, "There are more files with this name.")),
                false => menu,
            }
        });
        window.focus(&menu.focus_handle(cx), cx);
        let dismiss = cx.subscribe(&menu, |panel, menu, _: &gpui::DismissEvent, cx| {
            if panel
                .rooms
                .file_menu
                .as_ref()
                .is_some_and(|open| open.menu == menu)
            {
                panel.rooms.file_menu = None;
                cx.notify();
            }
        });
        let peeked = self.peek_on_top();
        self.rooms.file_menu = Some(FileMenu {
            menu,
            position,
            peeked,
            _dismiss: dismiss,
        });
        cx.notify();
    }

    fn open_linked_file(&mut self, file: &LinkedFile, line: Option<usize>, cx: &mut Context<Self>) {
        // The file opens behind the dialog.
        self.rooms.peek = None;
        cx.emit(BotChatEvent::OpenFile(ChatFileLink {
            name: file.name.clone(),
            path: Some(file.path.clone()),
            picture: None,
            spot: Some(ChatFileSpot {
                line,
                place: place_of(self.locale, file),
            }),
        }));
        cx.notify();
    }

    pub(super) fn file_menu(&self, peeked: bool) -> Option<gpui::AnyElement> {
        let open = self
            .rooms
            .file_menu
            .as_ref()
            .filter(|open| open.peeked == peeked)?;
        let menu = gpui::anchored()
            .position(open.position)
            .snap_to_window_with_margin(px(8.))
            .child(open.menu.clone());
        Some(gpui::deferred(menu).with_priority(110).into_any_element())
    }
}
