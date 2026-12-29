//! Scrolling of the Settings window: visible scrollbars and the keyboard.
use super::*;
use alera_gpui_desktop::settings_menu_catalog::{
    matching_sections_localized, SettingsNavGroup, SettingsSection,
};
use gpui::Pixels;
use gpui_kit::base::{Scrollbar, ScrollbarAxis, ScrollbarMode};

/// One line, as far as an arrow key moves the page.
const LINE: Pixels = px(48.0);

/// Lays a scrollbar over a scrolling region. It never fades: a list that is
/// cut off at a row's edge otherwise looks as if it ended there.
pub(crate) fn with_scrollbar(
    region: gpui::Stateful<gpui::Div>,
    id: &'static str,
    handle: &ScrollHandle,
    axis: ScrollbarAxis,
) -> gpui::Div {
    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    let region = region.child(super::scroll_smoke::probe(id));
    div()
        .relative()
        .flex()
        .flex_col()
        .min_w_0()
        .min_h_0()
        .child(region)
        .child(
            div().absolute().inset_0().child(
                Scrollbar::new(handle)
                    .id(id)
                    .axis(axis)
                    .mode(ScrollbarMode::Always)
                    .viewport_from_layout(),
            ),
        )
}

/// Lets a list inside a page scroll to its end before the page moves. GPUI
/// scrolls both at once, which carries the list out of sight half way.
pub(crate) fn scrolls_before_page(list: gpui::Div, handle: &ScrollHandle) -> gpui::Div {
    let handle = handle.clone();
    list.on_scroll(move |event, window, cx| {
        // The list itself has already applied this step, without a limit.
        let step = event.delta.pixel_delta(window.line_height()).y;
        if wheel_moved_list(handle.offset().y, step, handle.max_offset().y) {
            cx.stop_propagation();
        }
    })
}

fn wheel_moved_list(after: Pixels, step: Pixels, most: Pixels) -> bool {
    let before = (after - step).clamp(-most, px(0.0));
    (after.clamp(-most, px(0.0)) - before).abs() > px(0.5)
}

/// Where a key moves a page that shows `height` of it and hides `most` more.
fn scrolled_by_key(key: &str, offset: Pixels, height: Pixels, most: Pixels) -> Option<Pixels> {
    let page = (height * 0.9).max(LINE);
    let moved = match key {
        "up" => offset + LINE,
        "down" => offset - LINE,
        "pageup" => offset + page,
        "pagedown" => offset - page,
        "home" => px(0.0),
        "end" => -most,
        _ => return None,
    };
    Some(moved.clamp(-most, px(0.0)))
}

/// The place of a page among the entries of the page list, where every group
/// starts with its title.
fn nav_entry_index(visible: &[&'static SettingsSection], id: &str) -> Option<usize> {
    let mut index = 0;
    for group in [SettingsNavGroup::Preferences, SettingsNavGroup::Resources] {
        let mut items = visible.iter().filter(|item| item.nav_group == group).peekable();
        if items.peek().is_none() {
            continue;
        }
        index += 1;
        for item in items {
            if item.id == id {
                return Some(index);
            }
            index += 1;
        }
    }
    None
}

impl Workbench {
    fn visible_settings_pages(&self, cx: &App) -> Vec<&'static SettingsSection> {
        let query = self.settings_menu_search.read(cx).query().to_owned();
        matching_sections_localized(&query, self.settings_menu_locale)
    }

    pub(super) fn reveal_settings_page(&self, id: &str, cx: &App) {
        if let Some(index) = nav_entry_index(&self.visible_settings_pages(cx), id) {
            self.settings_nav_scroll.scroll_to_item(index);
        }
    }

    /// Keys that no text field, menu or button of the page used.
    pub(super) fn settings_key_down(&mut self, event: &gpui::KeyDownEvent, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let mut held = event.keystroke.modifiers;
        let control = std::mem::take(&mut held.control);
        if held.modified() {
            return;
        }
        if control {
            let step = match key {
                "pageup" => -1,
                "pagedown" => 1,
                _ => return,
            };
            let pages = self.visible_settings_pages(cx);
            let shown = pages
                .iter()
                .position(|page| Some(page.id) == self.settings_section.as_deref())
                .unwrap_or(0);
            if let Some(next) = shown.checked_add_signed(step).and_then(|next| pages.get(next)) {
                let _ = self.show_native_settings_section(next.id, cx);
            }
            cx.stop_propagation();
            return;
        }
        let scroll = &self.settings_catalog_scroll;
        let offset = scroll.offset();
        let (height, most) = (scroll.bounds().size.height, scroll.max_offset().y);
        if let Some(y) = scrolled_by_key(key, offset.y, height, most) {
            scroll.set_offset(gpui::point(offset.x, y));
            cx.stop_propagation();
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_gpui_desktop::settings_menu_catalog::SECTIONS;

    #[test]
    fn keys_move_the_page_and_stop_at_its_ends() {
        let go = |key, offset| scrolled_by_key(key, px(offset), px(400.0), px(1000.0));
        assert_eq!(go("pagedown", 0.0), Some(px(-360.0)));
        assert_eq!(go("pagedown", -900.0), Some(px(-1000.0)));
        assert_eq!(go("pageup", -100.0), Some(px(0.0)));
        assert_eq!(go("end", 0.0), Some(px(-1000.0)));
        assert_eq!(go("home", -1000.0), Some(px(0.0)));
        assert_eq!(go("down", 0.0), Some(px(-48.0)));
        assert_eq!(go("a", 0.0), None);
        assert_eq!(scrolled_by_key("down", px(0.0), px(400.0), px(0.0)), Some(px(0.0)));
    }

    #[test]
    fn a_list_keeps_the_wheel_until_it_reaches_its_end() {
        let moved = |after, step| wheel_moved_list(px(after), px(step), px(100.0));
        assert!(moved(-60.0, -60.0));
        assert!(moved(-120.0, -60.0));
        assert!(!moved(-160.0, -60.0));
        assert!(!moved(60.0, 60.0));
        assert!(moved(-40.0, 60.0));
        assert!(!wheel_moved_list(px(-60.0), px(-60.0), px(0.0)));
    }

    #[test]
    fn every_page_has_its_own_entry_in_the_page_list() {
        let all = SECTIONS.iter().collect::<Vec<_>>();
        let mut found = all
            .iter()
            .map(|page| nav_entry_index(&all, page.id).expect("every page is listed"))
            .collect::<Vec<_>>();
        found.sort_unstable();
        found.dedup();
        assert_eq!(found.len(), all.len());
        // Both group titles come before their pages.
        assert_eq!((found[0], *found.last().unwrap()), (1, all.len() + 1));
        assert_eq!(nav_entry_index(&all, "missing"), None);
    }
}
