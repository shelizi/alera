//! One quiet line of the transcript that may open to details.
use super::*;

const LINE_HEIGHT: f32 = 24.;
const LINE_ICON: f32 = 14.;

/// Says little and gets out of the way: brighter under the pointer, with a
/// chevron that keeps its place while it is hidden.
#[derive(Default)]
pub(super) struct TranscriptLine {
    pub id: String,
    pub icon: Option<(UiIcon, u32)>,
    pub label: String,
    /// Reports something, so it stands out from the lines around it.
    pub strong: bool,
    /// A quiet remark that belongs to the label.
    pub note: Option<String>,
    /// What happens right now, smaller and after the label.
    pub detail: Option<String>,
    /// Short colored counts.
    pub counts: Vec<(String, u32)>,
    /// None when there is nothing to open.
    pub open: Option<bool>,
}

impl TranscriptLine {
    pub fn render(self) -> gpui::Stateful<gpui::Div> {
        let group = gpui::SharedString::from(self.id.clone());
        div()
            .id(group.clone())
            .group(group.clone())
            .max_w_full()
            .min_w_0()
            .min_h(px(LINE_HEIGHT))
            .flex()
            .items_center()
            .gap(px(6.))
            .text_color(rgb(MUTED))
            .children(
                self.icon
                    .map(|(kind, color)| icon(kind, LINE_ICON, color).flex_shrink_0()),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .when(self.strong, |label| {
                        label
                            .text_color(rgb(TEXT))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                    })
                    .child(self.label),
            )
            .children(self.note.map(|note| {
                div()
                    .flex_shrink_0()
                    .text_color(rgb(MUTED))
                    .opacity(0.8)
                    .child(note)
            }))
            .children(self.counts.into_iter().map(|(count, color)| {
                div()
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(rgb(color))
                    .child(count)
            }))
            .children(self.detail.map(|detail| {
                div()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .opacity(0.8)
                    .child(detail)
            }))
            .when_some(self.open, |line, open| {
                let chevron = if open {
                    UiIcon::ChevronDown
                } else {
                    UiIcon::ChevronRight
                };
                line.cursor_pointer()
                    .hover(|style| style.text_color(rgb(TEXT)))
                    .child(
                        icon(chevron, 14., MUTED)
                            .flex_shrink_0()
                            .when(!open, |chevron| {
                                chevron
                                    .opacity(0.)
                                    .group_hover(group, |style| style.opacity(1.))
                            }),
                    )
            })
    }
}

/// What an opened line shows, behind a thin rule below its icon.
pub(super) fn opened(content: impl IntoIterator<Item = gpui::AnyElement>) -> gpui::Div {
    div()
        .ml(px(LINE_ICON / 2.))
        .pl(px(13.))
        .border_l_1()
        .border_color(rgb(BORDER_ACTIVE))
        .min_w_0()
        .flex()
        .flex_col()
        .children(content)
}
