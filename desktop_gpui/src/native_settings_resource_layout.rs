//! Master list plus one editor, shared by the Resources settings pages.
//! All strings arrive translated.
use super::*;
use gpui::SharedString;
use gpui_kit::component::list::ListItem;

/// Two columns: a fixed-width list and the editor that fills the rest.
pub(super) fn master_detail(
    master: impl IntoElement,
    detail: impl IntoElement,
) -> gpui::AnyElement {
    div()
        .p_4()
        .flex()
        .items_start()
        .gap_4()
        .child(div().w(px(248.0)).flex_shrink_0().child(master))
        .child(div().flex_1().min_w_0().child(detail))
        .into_any_element()
}

/// List heading with its main action on the right.
pub(super) fn master_header(
    title: impl Into<SharedString>,
    actions: impl IntoElement,
) -> gpui::Div {
    div()
        .pb_2()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            div()
                .text_sm()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(title.into()),
        )
        .child(actions)
}

pub(super) fn master_item(
    id: impl Into<gpui::ElementId>,
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    selected: bool,
    enabled: bool,
) -> ListItem {
    let title = title.into();
    ListItem::new(id)
        .w_full()
        .min_w_0()
        .p_2()
        .rounded_md()
        .selected(selected)
        .disabled(!enabled)
        .accessibility_label(title.clone())
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(div().text_sm().truncate().child(title))
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .truncate()
                        .child(subtitle.into()),
                ),
        )
}

pub(super) fn empty_state(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
) -> gpui::Div {
    div()
        .py_4()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_sm().child(title.into()))
        .child(
            div()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(detail.into()),
        )
}

/// One bordered group inside an editor, with a divider between its rows.
pub(super) fn detail_group(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    rows: Vec<gpui::AnyElement>,
) -> gpui::AnyElement {
    let detail = detail.into();
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(title.into()),
                )
                .when(!detail.is_empty(), |heading| {
                    heading.child(div().text_xs().text_color(rgb(MUTED)).child(detail))
                }),
        )
        .child(
            div()
                .rounded_lg()
                .border_1()
                .border_color(rgb(BORDER))
                .child(crate::native_settings_row::divided_rows(rows)),
        )
        .into_any_element()
}

/// Full-width field for text that needs more room than the control column.
pub(super) fn stacked_field(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    field: impl IntoElement,
) -> gpui::Div {
    div()
        .p_4()
        .flex()
        .flex_col()
        .gap_2()
        .child(crate::native_settings_row::setting_text(title, detail))
        .child(div().w_full().child(field))
}

/// A form entity sized to the shared control column.
pub(super) fn field(input: &Entity<QuickOpenInput>) -> gpui::Div {
    div().w_full().min_w_0().child(input.clone())
}

pub(super) fn new_field(
    cx: &mut Context<Workbench>,
    input: Entity<QuickOpenInput>,
) -> Entity<QuickOpenInput> {
    cx.observe(&input, |_, _, cx| cx.notify()).detach();
    input
}

pub(super) fn text_field(
    cx: &mut Context<Workbench>,
    hint: &str,
) -> Entity<QuickOpenInput> {
    let input = cx.new(|cx| QuickOpenInput::with_placeholder(hint, cx));
    new_field(cx, input)
}

/// Classic's shared confirmation: nothing happens unless the user agrees.
pub(super) fn confirm_settings_action(
    title: String,
    message: String,
    confirm: String,
    cancel: String,
    destructive: bool,
    on_confirm: impl Fn(&mut Workbench, &mut Window, &mut Context<Workbench>) + 'static,
    window: &mut Window,
    cx: &mut Context<Workbench>,
) {
    let owner = cx.entity().downgrade();
    let on_confirm = std::rc::Rc::new(on_confirm);
    window.open_alert_dialog(cx, move |dialog, _, _| {
        let (owner, on_confirm) = (owner.clone(), on_confirm.clone());
        let dialog = dialog
            .title(title.clone())
            .width(px(420.))
            .description(div().text_sm().child(message.clone()));
        let on_confirm: std::rc::Rc<dyn Fn(&mut Window, &mut gpui::App)> =
            std::rc::Rc::new(move |window: &mut Window, cx: &mut gpui::App| {
                let _ = owner.update(cx, |view, cx| on_confirm(view, window, cx));
            });
        dialog
            .footer(crate::native_delete_question::guarded_footer(
                cancel.clone(),
                confirm.clone(),
                destructive,
                on_confirm,
                None,
            ))
            .on_ok(|_, _, _| false)
    });
}
