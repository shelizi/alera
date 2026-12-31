//! Scroll buttons of an overflowing tab strip, matching Classic's
//! `workspace_workbench_tab_strip.dart`.
use super::*;

/// Classic's page: most of the strip, but never a tiny or a huge jump.
fn scroll_page(viewport: f32) -> f32 {
    (viewport * 0.65).clamp(120.0, 260.0)
}

/// Overflow, and whether tabs are hidden on the left and on the right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct StripEnds {
    overflows: bool,
    left: bool,
    right: bool,
}

impl StripEnds {
    /// `scrolled` counts from the left edge. Half a pixel is rounding.
    fn new(scrolled: f32, longest: f32) -> Self {
        Self {
            overflows: longest > 0.5,
            left: longest > 0.5 && scrolled > 0.5,
            right: longest > 0.5 && scrolled < longest - 0.5,
        }
    }

    fn of(strip: &gpui::ScrollHandle) -> Self {
        Self::new(-f32::from(strip.offset().x), f32::from(strip.max_offset().x))
    }
}

impl Workbench {
    fn tab_strip_scroll(&self, pane: PaneSlot) -> &gpui::ScrollHandle {
        &self.tab_strips[usize::from(pane == PaneSlot::Secondary)].0
    }

    pub(super) fn tab_strip_overflows(&self, pane: PaneSlot) -> bool {
        StripEnds::of(self.tab_strip_scroll(pane)).overflows
    }

    fn scroll_tab_strip(&mut self, pane: PaneSlot, direction: f32, cx: &mut Context<Self>) {
        let strip = self.tab_strip_scroll(pane);
        let longest = f32::from(strip.max_offset().x);
        let mut offset = strip.offset();
        let page = scroll_page(f32::from(strip.bounds().size.width));
        offset.x = px((f32::from(offset.x) - direction * page).clamp(-longest.max(0.0), 0.0));
        strip.set_offset(offset);
        cx.notify();
    }

    pub(super) fn render_tab_strip_chevrons(&self, pane: PaneSlot, cx: &mut Context<Self>) -> gpui::AnyElement {
        let strip = self.tab_strip_scroll(pane).clone();
        let shown = StripEnds::of(&strip);
        let owner = cx.entity().downgrade();
        let locale = self.settings_menu_locale;
        // The strip knows its new width only after layout, one frame too late
        // for the buttons painted beside it.
        let probe = gpui::canvas(|_, _, _| (), move |_, _, _, cx| {
            if StripEnds::of(&strip) != shown {
                cx.defer(move |cx| {
                    let _ = owner.update(cx, |_, cx| cx.notify());
                });
            }
        }).w(px(0.0)).h(px(0.0));
        let mut row = div().flex().flex_shrink_0().items_center().child(probe);
        if shown.overflows {
            for (name, icon_kind, label, direction, enabled) in [
                ("left", UiIcon::ChevronLeft, "Scroll tabs left", -1.0, shown.left),
                ("right", UiIcon::ChevronRight, "Scroll tabs right", 1.0, shown.right),
            ] {
                row = row.child(
                    icon_button(gpui::SharedString::from(format!("tab-strip-{pane:?}-{name}")), icon_kind, tr(locale, label), false)
                        .w(px(24.0)).h(px(24.0)).disabled(!enabled)
                        .on_click(cx.listener(move |view, _, _, cx| view.scroll_tab_strip(pane, direction, cx))),
                );
            }
        }
        row.into_any_element()
    }

    /// One New Tab button: behind the last tab, or behind the scroll buttons
    /// once the tabs no longer fit.
    pub(super) fn render_primary_new_tab(&self, creating: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let owner = cx.entity().downgrade();
        let refresh_owner = owner.clone();
        let target = PaneAttachGuard::capture(self.workspace_generation, PaneSlot::Primary, &self.mixed_panes);
        let installed = self.installed_agent_clis.clone();
        icon_button("mixed-new-tab", UiIcon::Add, tr(self.settings_menu_locale, "New Tab"), creating
            && self.terminal_create_pane.as_ref().is_some_and(|pending| pending.target.pane() == PaneSlot::Primary))
            .w(px(28.0))
            .h(px(28.0))
            .dropdown_menu(Self::kit_new_tab_menu(owner, target, installed))
            .on_open_change(move |open, _, cx| {
                let _ = refresh_owner.update(cx, |view, cx| {
                    view.native_popup_menu_open = *open;
                    if *open {
                        view.refresh_installed_agent_clis(cx);
                    }
                    cx.notify();
                });
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{scroll_page, StripEnds};

    #[test]
    fn scroll_buttons_stop_at_both_ends_and_hide_without_overflow() {
        let ends = |overflows, left, right| StripEnds { overflows, left, right };
        assert_eq!(StripEnds::new(0.0, 0.0), ends(false, false, false));
        assert_eq!(StripEnds::new(0.0, 300.0), ends(true, false, true));
        assert_eq!(StripEnds::new(120.0, 300.0), ends(true, true, true));
        assert_eq!(StripEnds::new(300.0, 300.0), ends(true, true, false));
    }

    #[test]
    fn one_step_shows_most_of_a_page_like_classic() {
        assert_eq!(scroll_page(100.0), 120.0);
        assert_eq!(scroll_page(300.0), 195.0);
        assert_eq!(scroll_page(2000.0), 260.0);
    }
}
