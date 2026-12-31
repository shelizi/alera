//! The working and loading glyph of the whole app. The Kit spinner asks for
//! an animation frame on every display refresh, and each one redraws the
//! complete Workbench, so this one turns in steps from a single shared timer.
use std::{collections::{HashMap, HashSet}, time::{Duration, Instant}};
use gpui::{percentage, prelude::*, App, EntityId, Global, Hsla, Transformation, Window};
use gpui_kit::component::{Icon, IconName, Sizable, Size};

const STEP: Duration = Duration::from_millis(100);
/// One turn matches the eight spokes of the loader glyph.
const STEPS: u128 = 8;

struct SpinnerClock {
    started: Instant,
    waiting: HashSet<EntityId>,
    armed: bool,
    /// Views that are redrawn through a notification of another view.
    through: HashMap<EntityId, EntityId>,
}

/// Turns the spinners that `view` itself draws by notifying `other`, which has
/// to be drawn inside `view`.
pub(super) fn redraw_through(view: EntityId, other: EntityId, cx: &mut App) {
    cx.default_global::<SpinnerClock>().through.insert(view, other);
}

impl Default for SpinnerClock {
    fn default() -> Self {
        Self { started: Instant::now(), waiting: HashSet::new(), armed: false, through: HashMap::new() }
    }
}

impl Global for SpinnerClock {}

impl SpinnerClock {
    /// Current step. The view is drawn once more at the next step, and the
    /// timer ends as soon as no drawn view contains a spinner.
    fn step(view: EntityId, cx: &mut App) -> u128 {
        let clock = cx.default_global::<Self>();
        let (step, delay) = phase(clock.started.elapsed());
        clock.waiting.insert(clock.through.get(&view).copied().unwrap_or(view));
        if !std::mem::replace(&mut clock.armed, true) {
            cx.spawn(async move |cx| {
                cx.background_executor().timer(delay).await;
                cx.update(|cx| {
                    let clock = cx.default_global::<Self>();
                    clock.armed = false;
                    for view in std::mem::take(&mut clock.waiting) { cx.notify(view); }
                });
            }).detach();
        }
        step
    }
}

/// Step of the turn and the time until the next one.
fn phase(elapsed: Duration) -> (u128, Duration) {
    let step = STEP.as_nanos();
    (elapsed.as_nanos() / step % STEPS, STEP - Duration::from_nanos((elapsed.as_nanos() % step) as u64))
}

#[derive(IntoElement)]
pub(super) struct Spinner {
    icon: Icon,
    size: Size,
    color: Option<Hsla>,
}

impl Spinner {
    pub(super) fn new() -> Self {
        Self { icon: Icon::new(IconName::Loader), size: Size::Medium, color: None }
    }

    pub(super) fn icon(mut self, icon: impl Into<Icon>) -> Self {
        self.icon = icon.into();
        self
    }

    pub(super) fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }
}

impl Sizable for Spinner {
    fn with_size(mut self, size: impl Into<Size>) -> Self {
        self.size = size.into();
        self
    }
}

impl RenderOnce for Spinner {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let step = if cx.reduce_motion() { 0 } else { SpinnerClock::step(window.current_view(), cx) };
        self.icon.with_size(self.size)
            .when_some(self.color, |icon, color| icon.text_color(color))
            .transform(Transformation::rotate(percentage(step as f32 / STEPS as f32)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_has_eight_steps_and_the_timer_waits_for_the_next_one() {
        let ms = Duration::from_millis;
        assert_eq!(phase(ms(0)), (0, STEP));
        assert_eq!(phase(ms(130)), (1, ms(70)));
        assert_eq!(phase(ms(799)), (7, ms(1)));
        assert_eq!(phase(ms(800)), (0, STEP));
    }

    #[test]
    fn no_view_brings_back_a_spinner_that_redraws_at_the_display_rate() {
        for file in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap() {
            let path = file.unwrap().path();
            if path.extension().is_none_or(|extension| extension != "rs") { continue; }
            let source = std::fs::read_to_string(&path).unwrap();
            assert!(!source.contains(concat!("component::spinner", "::")) && !source.contains(concat!("{spinner", "::")),
                "{} must use native_spinner", path.display());
        }
    }
}
