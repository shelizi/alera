//! How a choice of a question in the group chat is marked.
use super::*;

/// Behind what is chosen. Once it was sent it has the color of the user.
pub(super) fn choice_ground(open: bool) -> gpui::Hsla {
    match open {
        true => rgb(ELEVATED).into(),
        false => gpui::Hsla::from(rgb(AGENT_WORKING)).opacity(0.12),
    }
}

/// A dot for one choice and a tick for several, as in a form. What was sent
/// always has a tick.
pub(super) fn choice_mark(marked: bool, multiple: bool, open: bool) -> gpui::Div {
    div()
        .flex_shrink_0()
        .mt(px(3.))
        .size(px(14.))
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(rgb(if marked { AGENT_WORKING } else { BORDER_ACTIVE }))
        .map(|mark| {
            if multiple {
                mark.rounded(px(3.)).when(marked, |mark| {
                    mark.child(icon(UiIcon::Check, 10., AGENT_WORKING))
                })
            } else {
                mark.rounded_full()
                    .when(marked && !open, |mark| {
                        mark.child(icon(UiIcon::Check, 10., AGENT_WORKING))
                    })
                    .when(marked && open, |mark| {
                        mark.child(div().size(px(6.)).rounded_full().bg(rgb(AGENT_WORKING)))
                    })
            }
        })
}
