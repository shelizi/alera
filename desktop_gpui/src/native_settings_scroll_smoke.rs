//! Hidden-window test: the last item of every Settings page and of the page
//! list can be reached with the wheel, the scrollbar and the keyboard, in
//! every window size and wherever the mouse is. No Host and no real settings.
use super::*;
use alera_gpui_desktop::settings_menu_catalog::SECTIONS;
use alera_gpui_desktop::runtime_catalog::{RuntimeCatalog, RuntimeProject};
use gpui::{
    point, Bounds, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, ScrollDelta, ScrollEvent,
};
use std::{cell::RefCell, collections::HashMap};

thread_local! {
    /// What the user can see of a region, after everything around it cut it.
    static VISIBLE: RefCell<HashMap<&'static str, Bounds<Pixels>>> = RefCell::default();
}

/// Reports what can be seen of the scrolling region it is a child of.
pub(crate) fn probe(name: &'static str) -> impl IntoElement {
    gpui::canvas(
        move |_, window, _| {
            let seen = window.content_mask().bounds;
            VISIBLE.with_borrow_mut(|all| all.insert(name, seen));
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_0()
}

/// Window sizes, and the text size as a share of the usual one.
/// `ALERA_SETTINGS_SCROLL_SIZE` picks one of them, so they can run side by side.
const SIZES: [(f32, f32, f32); 8] = [
    (1200., 800., 1.),
    (1600., 1000., 1.),
    (1200., 520., 1.),
    (900., 600., 1.),
    (700., 500., 1.),
    (640., 380., 1.),
    (1200., 800., 1.5),
    (800., 600., 1.5),
];

pub(crate) fn steps() -> usize {
    only().map_or(SIZES.len(), |_| 1) * 2
}

fn only() -> Option<usize> {
    std::env::var("ALERA_SETTINGS_SCROLL_SIZE").ok()?.parse().ok()
}

fn draw(window: &mut Window, cx: &mut App) {
    window.draw(cx).clear(cx);
}

fn wheel(at: Point<Pixels>, lines: f32, window: &mut Window, cx: &mut App) {
    let modifiers = Modifiers::default();
    window.dispatch_event(
        PlatformInput::MouseMove(MouseMoveEvent { position: at, modifiers, pressed_button: None }),
        cx,
    );
    window.dispatch_event(
        PlatformInput::Scroll(ScrollEvent {
            position: at,
            delta: ScrollDelta::Lines(point(0., lines)),
            ..Default::default()
        }),
        cx,
    );
    draw(window, cx);
}

fn drag(from: Point<Pixels>, to: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let (modifiers, button) = (Modifiers::default(), MouseButton::Left);
    let go = |position, pressed_button| {
        PlatformInput::MouseMove(MouseMoveEvent { position, modifiers, pressed_button })
    };
    let press = MouseDownEvent { button, position: from, modifiers, click_count: 1, first_mouse: false };
    for event in [
        go(from, None),
        PlatformInput::MouseDown(press),
        go(to, Some(button)),
        PlatformInput::MouseUp(MouseUpEvent { button, position: to, modifiers, click_count: 1 }),
    ] {
        window.dispatch_event(event, cx);
        draw(window, cx);
    }
}

#[cfg(feature = "terminal-visual-smoke")]
fn capture(window: &Window, name: &str) {
    if let Some(directory) = std::env::var_os("ALERA_SETTINGS_CAPTURE_DIR") {
        let image = window.render_to_image().expect("read the hidden window back");
        image
            .save(std::path::PathBuf::from(directory).join(format!("{name}.png")))
            .expect("save the hidden window");
    }
}
#[cfg(not(feature = "terminal-visual-smoke"))]
fn capture(_: &Window, _: &str) {}

/// Every way to scroll one region. `horizontal` is the page list of a narrow
/// window, which lies on its side.
fn check(
    place: &str,
    name: &'static str,
    scroll: &ScrollHandle,
    horizontal: bool,
    window: &mut Window,
    cx: &mut App,
) -> Vec<String> {
    let mut failures = Vec::new();
    let along = |at: Point<Pixels>| if horizontal { at.x } else { at.y };
    let top = |window: &mut Window, cx: &mut App| {
        scroll.set_offset(Point::default());
        window.refresh();
        draw(window, cx);
    };
    top(window, cx);
    let area = scroll.bounds();
    let seen = VISIBLE.with_borrow(|all| all.get(name).copied()).unwrap_or_default();
    let most = along(scroll.max_offset());
    let (end, cut) = match horizontal {
        true => (area.right(), seen.right()),
        false => (area.bottom(), seen.bottom()),
    };
    if cut + px(1.) < end || seen.is_empty() {
        failures.push(format!("{place}: {name} is cut off at {cut:?} but ends at {end:?}"));
    }
    if most <= px(1.) {
        return failures;
    }
    let at_end = || along(scroll.offset()) <= px(1.) - most;
    let middle = seen.center();
    // Everything on the page passes under a mouse that stays where it is:
    // dropdowns and number fields on the right, inner lists on the left.
    for column in [0.2, 0.88] {
        top(window, cx);
        let mouse = point(seen.left() + seen.size.width * column, middle.y);
        for _ in 0..600 {
            if at_end() {
                break;
            }
            wheel(mouse, -3., window, cx);
        }
        if !at_end() {
            failures.push(format!(
                "{place}: the wheel at {column} stops {name} at {:?} of {most:?}",
                scroll.offset()
            ));
        }
    }
    top(window, cx);
    let (from, to) = match horizontal {
        true => (
            point(seen.left() + px(12.), seen.bottom() - px(5.)),
            point(seen.right() + px(400.), seen.bottom() - px(5.)),
        ),
        false => (
            point(seen.right() - px(5.), seen.top() + px(12.)),
            point(seen.right() - px(5.), seen.bottom() + px(400.)),
        ),
    };
    drag(from, to, window, cx);
    if !at_end() {
        failures.push(format!("{place}: {name} has no scrollbar to drag"));
    }
    top(window, cx);
    failures
}

fn press(key: &'static str, window: &mut Window, cx: &mut App) {
    window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
    draw(window, cx);
}

/// Resizes in one step and looks at every page in the next.
pub(crate) fn advance(
    step: usize,
    waited: usize,
    entity: &Entity<Workbench>,
    window: &mut Window,
    cx: &mut App,
) -> Result<bool, String> {
    let (width, height, text) = SIZES[only().unwrap_or(step / 2)];
    if step % 2 == 0 {
        let view = entity.read(cx);
        if view.runtime_bridge.is_some() || view.native_settings_store.is_some() {
            return Err("the settings are not isolated".into());
        }
        entity.update(cx, |view, cx| {
            // Shows the saved values instead of "Loading" on every row.
            view.settings_native_profile_migrated = true;
            view.runtime_catalog = Some(std::sync::Arc::new(RuntimeCatalog {
                projects: (0..30)
                    .map(|index| RuntimeProject {
                        id: format!("project-{index}"),
                        name: format!("Project {index}"),
                        root: format!("C:/missing/project-{index}").into(),
                    })
                    .collect(),
                ..Default::default()
            }));
            view.show_native_settings_section("application", cx)
        })?;
        gpui_kit::component::Theme::update(cx, |theme| theme.font_size = px(16. * text));
        window.resize(gpui::size(px(width), px(height)));
        return Ok(true);
    }
    let size = window.viewport_size();
    if (size.width - px(width)).abs() > px(1.) || (size.height - px(height)).abs() > px(1.) || waited < 5 {
        return Ok(false);
    }
    let mut failures = Vec::new();
    for section in SECTIONS.iter() {
        entity.update(cx, |view, cx| {
            view.show_native_settings_section(section.id, cx)?;
            view.settings_shared_error = None;
            Ok::<_, &'static str>(())
        })?;
        for _ in 0..3 {
            draw(window, cx);
        }
        let place = format!("{width}x{height}@{text} {}", section.id);
        let scroll = entity.read(cx).settings_catalog_scroll.clone();
        failures.extend(check(&place, "native-settings-rows-scrollbar", &scroll, false, window, cx));
        let most = scroll.max_offset().y;
        println!("SETTINGS_SCROLL {place} hidden={most:?}");
        for (key, down) in [("end", true), ("home", false), ("pagedown", true)] {
            let there = || {
                let at = scroll.offset().y;
                if down { at <= px(1.) - most } else { at >= px(-1.) }
            };
            let mut before = None;
            while !there() && before != Some(scroll.offset().y) {
                before = Some(scroll.offset().y);
                press(key, window, cx);
            }
            if !there() {
                failures.push(format!("{place}: {key} leaves the page at {:?} of {most:?}", scroll.offset().y));
            }
        }
        capture(window, &format!("{width}x{height}-{text}-{}", section.id));
    }
    entity.update(cx, |view, cx| view.show_native_settings_section("projects", cx))?;
    for _ in 0..3 {
        draw(window, cx);
    }
    let page = entity.read(cx).settings_catalog_scroll.clone();
    let list = entity.read(cx).settings_projects_scroll.clone();
    page.set_offset(point(px(0.), px(-60.)));
    window.refresh();
    draw(window, cx);
    let shown = VISIBLE.with_borrow(|all| all.get("host-project-settings-project-scrollbar").copied());
    for _ in 0..80 {
        wheel(shown.unwrap_or_default().center(), -3., window, cx);
    }
    let most = list.max_offset().y;
    if most <= px(1.) || list.offset().y > px(1.) - most {
        let at = list.offset().y;
        failures.push(format!("{width}x{height}@{text}: the project list stops at {at:?} of {most:?}"));
    }
    let nav = entity.read(cx).settings_nav_scroll.clone();
    let place = format!("{width}x{height}@{text}");
    let horizontal = nav.max_offset().x > nav.max_offset().y;
    failures.extend(check(&place, "native-settings-nav-scrollbar", &nav, horizontal, window, cx));
    // Ctrl+PageDown goes through the pages and keeps the shown one in sight.
    entity.update(cx, |view, cx| view.show_native_settings_section(SECTIONS[0].id, cx))?;
    draw(window, cx);
    for _ in SECTIONS {
        press("ctrl-pagedown", window, cx);
    }
    draw(window, cx);
    let shown = entity.read(cx).settings_section.clone();
    let hidden = if horizontal { nav.max_offset().x + nav.offset().x } else { nav.max_offset().y + nav.offset().y };
    if shown.as_deref() == Some(SECTIONS[0].id) || hidden > px(12.) {
        failures.push(format!("{place}: ctrl-pagedown ends at {shown:?} with {hidden:?} hidden"));
    }
    for failure in &failures {
        println!("SETTINGS_SCROLL_FAIL {failure}");
    }
    FAILED.with(|all| all.set(all.get() + failures.len()));
    let failed = FAILED.get();
    if step + 1 == steps() && failed > 0 {
        return Err(format!("{failed} regions cannot be scrolled to their end"));
    }
    Ok(true)
}

thread_local! {
    static FAILED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
