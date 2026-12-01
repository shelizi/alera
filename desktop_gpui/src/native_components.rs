//! GPUI Kit owns all generic button, dropdown and modal presentation.
//! Small adapters preserve the Classic UX vocabulary while Kit owns generic rows.

pub(super) use crate::native_ui_icons::{icon, icon_button, UiIcon};

use alera_gpui_desktop::visual_tokens::{BORDER, BORDER_ACTIVE, ELEVATED, TAB_CHIP_HORIZONTAL_PADDING, TEXT, TOOLBAR};
use gpui::{div, prelude::*, px, rgb, Div, ElementId, SharedString, Stateful};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{list::ListItem, tag::Tag, Icon};
use gpui_kit::component::{Disableable as _, IconName, Selectable as _, Sizable as _};

/// A menu item is a full-width hit target. Active/selected items get a
/// tokenized check mark; callers attach the strongly typed action callback.
pub(super) fn menu_item(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    destructive: bool,
) -> ListItem {
    let label = label.into();
    ListItem::new(id)
        .w_full()
        .h(px(32.0))
        .px_2()
        .rounded_sm()
        .text_sm()
        .text_color(rgb(if destructive { 0xe38383 } else { TEXT }))
        .accessibility_label(label.clone())
        .selected(selected)
        .confirmed(selected)
        .check_icon(Icon::new(IconName::Check))
        .child(label)
}

/// Text status with existing Classic palette colors, but Kit-owned tag chrome.
pub(super) fn status_tag(label: impl Into<SharedString>, fill: u32, foreground: u32) -> Tag {
    Tag::custom(rgb(fill).into(), rgb(foreground).into(), rgb(fill).into())
        .rounded_full()
        .small()
        .flex_shrink_0()
        .whitespace_nowrap()
        .child(label.into())
}

/// Compact dropdown/select trigger: a visible value and chevron, not a
/// standalone text label that merely happens to reveal another panel.
pub(super) fn select_trigger(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    expanded: bool,
) -> Button {
    let button = Button::new(id).label(label).icon(IconName::ChevronDown);
    if expanded {
        button.secondary()
    } else {
        button.outline()
    }
}

/// Controlled choice chip: Kit owns pointer, keyboard and disabled semantics.
pub(super) fn choice_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    enabled: bool,
) -> Button {
    Button::new(id)
        .small()
        .label(label)
        .toggled(selected)
        .selected(selected)
        .disabled(!enabled)
        .when(selected, |button| button.secondary())
        .when(!selected, |button| button.outline())
}

/// Compact text action with native keyboard focus and a true disabled state.
pub(super) fn compact_action(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    enabled: bool,
) -> Button {
    Button::new(id).small().ghost().label(label).disabled(!enabled)
}

/// Shared shell for the mixed, immutable original and legacy preview tabs.
/// The nested title remains an independent event target so that cross-pane
/// drag/drop, middle-click, context menus and the close button keep their
/// own identities. Kit TabBar cannot represent this compound gesture model.
pub(super) fn tab_chip_shell(id: impl Into<ElementId>, selected: bool) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(32.0))
        .mr_2()
        .px(px(TAB_CHIP_HORIZONTAL_PADDING))
        .flex()
        .items_center()
        .rounded_md()
        .border_1()
        .border_color(rgb(if selected { BORDER_ACTIVE } else { BORDER }))
        .bg(rgb(if selected { ELEVATED } else { TOOLBAR }))
}

pub(super) fn action_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
    destructive: bool,
) -> Button {
    let button = Button::new(id).label(label);
    if destructive {
        button.danger()
    } else if primary {
        button.primary()
    } else {
        button.outline()
    }
}
