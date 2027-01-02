//! What the box shows and which keys it takes.
use super::geometry::{AddedBlock, Layout, Marker, Measured, TOOLBAR_HEIGHT};
use super::*;
use crate::native_components::action_button;
use alera_gpui_desktop::editor_assist_hunks::Hunk;
use alera_gpui_desktop::editor_chat_context::is_secret_path;
use alera_gpui_desktop::host_errors::host_error_words;
use gpui::{anchored, deferred, Anchor, ClipboardItem};
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Escape, MoveUp, RangeDecoration, RangeDecorationStyle};

const WIDTH: f32 = 460.;
const HEIGHT: f32 = 480.;
const LEAST_HEIGHT: f32 = 120.;
/// Room below the range that is enough to stay there.
const ENOUGH_BELOW: f32 = 240.;
// The difference colors of the change, on the dark editor.
const REMOVED_FILL: u32 = 0xe5484d40;
const ADDED_BACKGROUND: u32 = 0x17301f;

impl AssistBox {
    fn context_line(
        &self,
        editor: &NativeEditor,
        layout: &Layout,
        cx: &Context<Self>,
    ) -> Option<gpui::Div> {
        if self.left_out {
            return None;
        }
        let (_, path) = editor.assist_tab()?;
        let name = path.file_name()?.to_string_lossy().into_owned();
        let label = if let Some((first, last)) = layout.selected {
            let (first, last) = (first.to_string(), last.to_string());
            let source = if first == last {
                "{name}, line {start}"
            } else {
                "{name}, lines {start}-{end}"
            };
            management_template(
                self.locale,
                source,
                &[("name", &name), ("start", &first), ("end", &last)],
            )
        } else {
            name
        };
        let secret = is_secret_path(&path.to_string_lossy()) && !self.secret;
        Some(
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(div().min_w_0().truncate().child(label))
                .when(secret, |line| {
                    line.child(self.link(
                        "editor-assist-secret",
                        "Attach Anyway",
                        cx,
                        |this, _, cx| {
                            this.secret = true;
                            cx.notify();
                        },
                    ))
                })
                .child(self.link(
                    "editor-assist-leave-out",
                    "Leave Out This Time",
                    cx,
                    |this, _, cx| {
                        this.left_out = true;
                        cx.notify();
                    },
                )),
        )
    }

    fn link(
        &self,
        id: &'static str,
        label: &str,
        cx: &Context<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .flex_shrink_0()
            .cursor_pointer()
            .hover(|style| style.text_color(rgb(TEXT)))
            .child(management_tr(self.locale, label))
            .on_click(cx.listener(move |this, _, window, cx| run(this, window, cx)))
    }

    fn note(&self, text: String) -> gpui::Div {
        div().text_xs().text_color(rgb(MUTED)).child(text)
    }

    /// The change as a list, where there is no text widget to draw it in: a
    /// file with mixed line breaks is shown without one.
    fn listed(&self, hunk: &Hunk) -> gpui::Stateful<gpui::Div> {
        let fill: gpui::Hsla = gpui::rgba(REMOVED_FILL).into();
        div()
            .id("editor-assist-lines")
            .max_h(px(200.))
            .overflow_y_scroll()
            .text_xs()
            .font_family("JetBrains Mono")
            .children(
                hunk.removed
                    .iter()
                    .map(|line| div().bg(fill).child(format!("- {line}"))),
            )
            .children(
                hunk.added
                    .iter()
                    .map(|line| div().bg(rgb(ADDED_BACKGROUND)).child(format!("+ {line}"))),
            )
    }

    /// The buttons under the words of the box. The primary one is what is
    /// expected next.
    fn actions(&self, session: &AssistSession, refused: bool, cx: &Context<Self>) -> gpui::Div {
        let t = |source: &str| management_tr(self.locale, source);
        let mut buttons = div().flex().flex_wrap().items_center().gap_1();
        let changes = self.waiting_changes() > 0;
        if let Some(shown) = &self.shown {
            if refused {
                let proposal = shown.proposal.to_string();
                buttons = buttons.child(
                    action_button("editor-assist-copy", t("Copy"), true, false).on_click(
                        move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(proposal.clone()));
                        },
                    ),
                );
            } else if changes {
                buttons = buttons.child(
                    action_button(
                        "editor-assist-accept",
                        tr(self.locale, "Accept All"),
                        true,
                        false,
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.accept_all(window, cx))),
                );
            }
            buttons = buttons.child(
                action_button(
                    "editor-assist-discard",
                    tr(self.locale, "Discard All"),
                    false,
                    false,
                )
                .on_click(cx.listener(|this, _, _, cx| this.discard(cx))),
            );
            buttons = buttons.children(self.position("editor-assist", cx));
        } else if !session.busy() {
            buttons = buttons.child(
                action_button("editor-assist-send", tr(self.locale, "Send"), true, false)
                    .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
            );
        }
        if session.busy() {
            buttons = buttons.child(
                action_button("editor-assist-cancel", t("Cancel"), false, false).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.session
                            .update(cx, |session, cx| session.cancel_current(cx))
                    }),
                ),
            );
        }
        let conversation = session.conversation.clone().filter(|_| !session.busy());
        if let Some(conversation) = conversation {
            buttons = buttons.child(
                action_button(
                    "editor-assist-continue-chat",
                    tr(self.locale, "Continue in Chat"),
                    false,
                    false,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let edit_id = this.shown.as_ref().map(|shown| shown.edit_id.clone());
                    let conversation = conversation.clone();
                    let view = this.view.clone();
                    let open: Box<dyn FnOnce(&mut gpui::App)> = Box::new(move |cx| {
                        let _ = view.update(cx, |view, cx| {
                            view.show_editor_assist_chat(&conversation, edit_id, cx)
                        });
                    });
                    this.session
                        .update(cx, |session, cx| session.release(open, cx));
                })),
            );
        }
        buttons.child(
            action_button(
                "editor-assist-start-over",
                t("Clear and Start Over"),
                false,
                false,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.discard(cx);
                this.session
                    .update(cx, |session, cx| session.clear_and_start_over(cx));
            })),
        )
    }

    fn panel(&self, editor: &NativeEditor, layout: &Layout, cx: &Context<Self>) -> gpui::Div {
        let session_entity = self.session.clone();
        let session = session_entity.read(cx);
        let locale = self.locale;
        let refused = layout.refused;
        let t = |source: &str| management_tr(locale, source);
        let raw = session
            .error
            .as_deref()
            .or_else(|| session.queue.error(&self.tab_id));
        let words = raw.and_then(host_error_words);
        let error = match &words {
            Some((words, values)) => Some(management_template(locale, words, values)),
            None => raw.map(t),
        };
        // What the Host said, only where the words above are not its own.
        let raw = raw.filter(|_| words.is_some()).map(str::to_owned);
        let details = session.error_details;
        let missing = session.missing_model.as_ref().map(|missing| {
            management_template(
                locale,
                "The model {model} is not offered here, so {actual} is used.",
                &[
                    ("model", missing),
                    ("actual", session.model.as_deref().unwrap_or_default()),
                ],
            )
        });
        let waiting = session.waiting_words();
        let answer = session
            .queue
            .reply(&self.tab_id)
            .map(|reply| reply.0.to_owned())
            .filter(|answer| !answer.is_empty());
        let step = session.since.elapsed().as_millis() as u64 / 175;
        let (header, model_choices) = self.header(session, cx);
        let buttons = self.actions(session, refused.is_some() && self.shown.is_some(), cx);
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(header)
            .children(model_choices)
            .children(self.context_line(editor, layout, cx))
            .child(
                div()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgb(BORDER_ACTIVE))
                    .p_1()
                    .child(self.input.clone()),
            )
            .when(!waiting.is_empty(), |panel| {
                panel.child(self.note(t("Waiting for the Current Request")))
            })
            .children(waiting.into_iter().enumerate().map(|(index, words)| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_xs()
                    .child(div().flex_1().min_w_0().truncate().child(words))
                    .child(
                        div()
                            .id(("editor-assist-waiting", index))
                            .cursor_pointer()
                            .text_color(rgb(MUTED))
                            .child(t("Cancel"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.session
                                    .update(cx, |session, cx| session.cancel_waiting(index, cx));
                            })),
                    )
            }))
            .when(session.busy(), |panel| {
                panel.child(crate::native_ui_icons::stepped_spinner(14., step, MUTED))
            })
            .children(error.map(|error| self.note(error)))
            .children(raw.map(|raw| {
                let session = self.session.clone();
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("editor-assist-error-details")
                            .cursor_pointer()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(t("Details"))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                session.update(cx, |session, cx| {
                                    session.error_details = !session.error_details;
                                    cx.notify();
                                });
                            })),
                    )
                    .when(details, |column| column.child(self.note(raw)))
            }))
            .children(missing.map(|missing| self.note(missing)))
            .children(answer.map(|answer| {
                div()
                    .id("editor-assist-answer")
                    .max_h(px(200.))
                    .overflow_y_scroll()
                    .text_xs()
                    .child(answer)
            }))
            .children(refused.filter(|_| self.shown.is_some()).map(|reason| {
                // The reasons that only this app has are in its own words.
                self.note(if reason == REOPENED || reason == NO_FIT {
                    tr(locale, reason)
                } else {
                    t(reason)
                })
            }))
            .children(
                layout
                    .lines
                    .as_ref()
                    .filter(|_| editor.assist_kit().is_none())
                    .map(|hunk| self.listed(hunk)),
            )
            .child(buttons)
    }

    /// The new lines of the current change with its own buttons.
    fn added(&self, block: AddedBlock, cx: &Context<Self>) -> impl IntoElement {
        let height = block.line_height;
        let lines = div()
            .id("editor-assist-added")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .font_family("JetBrains Mono")
            .text_sm()
            .children(
                block
                    .lines
                    .into_iter()
                    .map(move |line| div().h(height).whitespace_nowrap().child(line)),
            );
        let toolbar = div()
            .flex()
            .items_center()
            .justify_end()
            .gap_1()
            .h(px(TOOLBAR_HEIGHT))
            .child(
                Button::new("editor-assist-accept-one")
                    .small()
                    .primary()
                    .label(management_tr(self.locale, "Accept"))
                    .on_click(cx.listener(|this, _, window, cx| this.accept_current(window, cx))),
            )
            .child(
                Button::new("editor-assist-discard-one")
                    .small()
                    .outline()
                    .label(management_tr(self.locale, "Discard"))
                    .on_click(cx.listener(|this, _, _, cx| this.discard_current(cx))),
            )
            .children(self.position("editor-assist-inline", cx));
        let block_view = div()
            .flex()
            .flex_col()
            .occlude()
            .w(block.bounds.size.width)
            .h(block.bounds.size.height)
            .bg(rgb(ADDED_BACKGROUND))
            .text_color(rgb(TEXT))
            .child(lines)
            .child(toolbar);
        deferred(anchored().position(block.bounds.origin).child(block_view)).with_priority(1)
    }

    /// Another change, said at the right edge of its line. A click goes there.
    fn marker(&self, marker: Marker, right: gpui::Pixels, cx: &Context<Self>) -> impl IntoElement {
        let index = marker.index;
        let chip = div()
            .id(("editor-assist-marker", index))
            .occlude()
            .cursor_pointer()
            .px_1()
            .rounded(px(4.))
            .bg(rgb(ADDED_BACKGROUND))
            .text_xs()
            .text_color(rgb(TEXT))
            .child(format!("-{} +{}", marker.removed, marker.added))
            .on_click(cx.listener(move |this, _, _, cx| this.show_change(index, cx)));
        deferred(
            anchored()
                .position(point(right - px(8.), marker.top))
                .anchor(Anchor::TopRight)
                .child(chip),
        )
        .with_priority(1)
    }
}

impl gpui::Render for AssistBox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(editor) = self.editor.upgrade() else {
            return div().into_any_element();
        };
        // Each tab has its own box, and only the one in front shows it.
        if editor
            .read(cx)
            .assist_tab()
            .is_none_or(|(front, _)| front != self.instance)
        {
            return div().into_any_element();
        }
        let state = editor.read(cx).assist_kit();
        self.watch_widget(state, window, cx);
        let layout = self.layout(editor.read(cx), cx);
        let Some(measured) = self.measure(editor.read(cx), &layout, cx) else {
            return div().into_any_element();
        };
        if let Some((_, marks)) = &self.marks {
            let fill: gpui::Hsla = gpui::rgba(REMOVED_FILL).into();
            let removed = layout.removed.iter().map(|range| {
                RangeDecoration::new(range.clone())
                    .with_style(RangeDecorationStyle::Fill)
                    .with_color(fill)
            });
            // Only repaints the editor when the marks change.
            marks.set(removed.collect(), cx);
        }
        let panel = self.panel(editor.read(cx), &layout, cx);
        let Measured {
            view: view_bounds,
            top,
            bottom,
            left,
            added: block,
            markers,
        } = measured;

        let width = (view_bounds.size.width - px(16.))
            .min(px(WIDTH))
            .max(px(0.));
        let below = view_bounds.bottom() - bottom;
        let above = top - view_bounds.top();
        let under = below >= px(ENOUGH_BELOW) || below >= above;
        let room = if under { below } else { above };
        let height = (room - px(12.)).max(px(LEAST_HEIGHT)).min(px(HEIGHT));
        let x = left
            .min(view_bounds.right() - width - px(8.))
            .max(view_bounds.left() + px(8.));
        let (position, corner) = if under {
            (point(x, bottom + px(4.)), Anchor::TopLeft)
        } else {
            (point(x, top - px(4.)), Anchor::BottomLeft)
        };
        let added = block.map(|block| self.added(block, cx));
        let right = view_bounds.right();
        let markers: Vec<_> = markers
            .into_iter()
            .map(|marker| self.marker(marker, right, cx))
            .collect();
        let surface = div()
            .id("editor-assist")
            .key_context("AleraEditorAssist")
            .occlude()
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                let held = &key.modifiers;
                let input = this.input.read(cx);
                if !input.focus_handle(cx).is_focused(window)
                    || input.composing()
                    || held.shift
                    || held.control
                    || held.alt
                    || held.platform
                    || (key.key != "enter" && key.key != "return")
                {
                    return;
                }
                if input.query().is_empty() && this.waiting_changes() > 0 {
                    this.accept_all(window, cx);
                } else {
                    this.submit(window, cx);
                }
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                if this.recall_request(cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                // The shown changes go first, then the box.
                if this.shown.is_some() {
                    this.discard(cx);
                } else {
                    this.close(window, cx);
                }
                cx.stop_propagation();
            }))
            .w(width)
            .max_h(height)
            .overflow_y_scroll()
            .p_2()
            .rounded(px(10.))
            .border_1()
            .border_color(rgb(BORDER_ACTIVE))
            .bg(rgb(ELEVATED))
            .text_color(rgb(TEXT))
            .shadow_lg()
            .child(panel);
        div()
            .children(added)
            .children(markers)
            .child(
                deferred(anchored().position(position).anchor(corner).child(surface))
                    .with_priority(2),
            )
            .into_any_element()
    }
}
