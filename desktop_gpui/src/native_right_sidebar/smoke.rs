//! Which redraws reach the right sidebar of the real Workbench. The isolated
//! smoke build starts no poll, so nothing here asks a user's Runtime Host.
use super::*;

pub(crate) const STEPS: usize = 7;

/// How often the Workbench and the sidebar were built since the last call,
/// including one frame drawn now.
fn draw(window: &mut Window, cx: &mut App) -> (u32, u32) {
    window.draw(cx).clear(cx);
    let costs = native_render_metrics::take();
    (
        costs[native_render_metrics::Cost::WorkbenchRender as usize].0,
        costs[native_render_metrics::Cost::RightSidebarRender as usize].0,
    )
}

/// Changes the Workbench as terminal output does, and draws it.
fn draw_quietly(
    entity: &Entity<Workbench>,
    window: &mut Window,
    cx: &mut App,
    change: impl FnOnce(&mut Workbench),
) -> (u32, u32) {
    draw(window, cx);
    entity.update(cx, |view, cx| {
        change(view);
        view.redraw_outside_panels(cx);
    });
    draw(window, cx)
}

/// Starting up, loading and focus changes redraw everything for a while.
fn is_settled(entity: &Entity<Workbench>, window: &mut Window, cx: &mut App) -> bool {
    draw_quietly(entity, window, cx, |_| ()) == (1, 0)
}

fn show(entity: &Entity<Workbench>, view: RightSidebarView, visible: bool, cx: &mut App) {
    entity.update(cx, |workbench, cx| {
        workbench.right_sidebar_view = view;
        workbench.right_sidebar_visible = visible;
        cx.notify();
    });
}

pub(crate) fn advance(
    step: usize,
    entity: &Entity<Workbench>,
    window: &mut Window,
    cx: &mut App,
) -> Result<bool, String> {
    match step {
        0 => show(entity, RightSidebarView::Explorer, true, cx),
        1 => {
            if !is_settled(entity, window, cx) {
                return Ok(false);
            }
            let (_, built) = draw_quietly(entity, window, cx, |view| {
                view.right_sidebar_view = RightSidebarView::Search;
            });
            if built != 1 {
                return Err(format!("another panel built the sidebar {built} times"));
            }
            show(entity, RightSidebarView::Explorer, true, cx);
        }
        2 => {
            if !is_settled(entity, window, cx) {
                return Ok(false);
            }
            // The sidebar hears of this when the update of this step has ended.
            entity.update(cx, |_, cx| cx.notify());
        }
        3 => {
            if draw(window, cx).1 == 0 {
                return Err("the sidebar missed a notification of the Workbench".into());
            }
            show(entity, RightSidebarView::Git, true, cx);
        }
        4 | 5 => {
            if !is_settled(entity, window, cx) {
                return Ok(false);
            }
            if step == 4 {
                show(entity, RightSidebarView::Git, false, cx);
            } else {
                show(entity, RightSidebarView::Explorer, true, cx);
            }
        }
        6 => {
            if !is_settled(entity, window, cx) {
                return Ok(false);
            }
            let sidebar = entity.read(cx).right_sidebar.clone();
            let width = |cx: &App| sidebar.read(cx).inputs.as_ref().map(|inputs| inputs.width);
            let before = width(cx);
            draw_quietly(entity, window, cx, |view| view.right_sidebar_width -= 12.);
            let narrower = width(cx);
            entity.update(cx, |view, cx| {
                view.right_sidebar_width += 12.;
                cx.notify();
            });
            if narrower == before {
                return Err("the sidebar missed its new width".into());
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}
