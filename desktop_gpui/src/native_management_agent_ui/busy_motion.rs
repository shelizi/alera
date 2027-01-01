//! What moves while somebody works in the group chat. Everything takes the same
//! steps, so all of it together costs one small redraw about 16 times a second,
//! and none once no such sign is drawn, as in a hidden window.
use super::{floating_system::less_motion, *};
use gpui::{linear_color_stop, linear_gradient, relative, EntityId, Hsla};
use gpui_kit::component::Icon;
use std::collections::HashSet;

const STEP: Duration = Duration::from_millis(60);
const TURN: Duration = Duration::from_millis(1080);
const RISE: Duration = Duration::from_millis(1200);
const RUN: Duration = Duration::from_millis(1800);
const ARC: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 14 14" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round"><path d="M7 1A6 6 0 0 1 12.706 8.854"/></svg>"##;

struct BusyClock {
    started: Instant,
    waiting: HashSet<EntityId>,
    armed: bool,
}

impl Default for BusyClock {
    fn default() -> Self {
        Self {
            started: Instant::now(),
            waiting: HashSet::new(),
            armed: false,
        }
    }
}

impl gpui::Global for BusyClock {}

impl BusyClock {
    /// The time of this step. The view that is being drawn is drawn again at
    /// the next one. None when Windows asks for less motion.
    fn now(view: EntityId, cx: &mut gpui::App) -> Option<Duration> {
        if cx.reduce_motion() || less_motion() {
            return None;
        }
        let clock = cx.default_global::<Self>();
        let (now, wait) = step(clock.started.elapsed());
        clock.waiting.insert(view);
        if !std::mem::replace(&mut clock.armed, true) {
            cx.spawn(async move |cx| {
                cx.background_executor().timer(wait).await;
                cx.update(|cx| {
                    let clock = cx.default_global::<Self>();
                    clock.armed = false;
                    for view in std::mem::take(&mut clock.waiting) {
                        cx.notify(view);
                    }
                });
            })
            .detach();
        }
        Some(now)
    }
}

/// The time of the current step, and how long it still lasts.
fn step(elapsed: Duration) -> (Duration, Duration) {
    let over = Duration::from_nanos((elapsed.as_nanos() % STEP.as_nanos()) as u64);
    (elapsed - over, STEP - over)
}

/// How far a movement that takes `whole` is, from 0 to 1.
fn part(now: Duration, whole: Duration) -> f32 {
    (now.as_nanos() % whole.as_nanos()) as f32 / whole.as_nanos() as f32
}

/// How high one of the three dots is, from 0 to 1.
fn rise(now: Duration, dot: usize) -> f32 {
    let own = (part(now, RISE) - dot as f32 * 0.14).rem_euclid(1.);
    // Up and down in the first half, still in the second.
    if own < 0.5 {
        (own * std::f32::consts::TAU).sin().max(0.)
    } else {
        0.
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Motion {
    Spinner,
    Dots,
    /// Runs along the lower edge of its parent.
    Light,
}

/// Moves together with the view it is drawn in.
#[derive(IntoElement)]
pub(super) struct BusySign(pub Motion);

impl gpui::RenderOnce for BusySign {
    fn render(self, window: &mut Window, cx: &mut gpui::App) -> impl IntoElement {
        let color = Hsla::from(rgb(AGENT_WORKING));
        let now = BusyClock::now(window.current_view(), cx);
        match self.0 {
            Motion::Spinner => {
                let turn = now.map_or(0., |now| part(now, TURN));
                div()
                    .relative()
                    .flex_shrink_0()
                    .size(px(14.))
                    .rounded_full()
                    .border_2()
                    .border_color(color.opacity(0.25))
                    .child(
                        Icon::default()
                            .data(ARC)
                            .absolute()
                            .top(px(-2.))
                            .left(px(-2.))
                            .size(px(14.))
                            .text_color(color)
                            .rotate(gpui::radians(turn * std::f32::consts::TAU)),
                    )
            }
            Motion::Dots => {
                let dots = (0..3).map(|dot| {
                    let rise = now.map(|now| rise(now, dot));
                    let fill = rise.map_or(1., |rise| 0.45 + rise * 0.55);
                    div()
                        .absolute()
                        .left(px(0.3 + dot as f32 * 7.))
                        .top(px(5.3 - rise.unwrap_or(0.) * 3.5))
                        .size(px(4.4))
                        .rounded_full()
                        .bg(color.opacity(fill))
                });
                div()
                    .relative()
                    .flex_shrink_0()
                    .w(px(19.))
                    .h(px(12.))
                    .children(dots)
            }
            Motion::Light => {
                let half = |from: f32, to: f32| {
                    let from = linear_color_stop(color.opacity(from), 0.);
                    let to = linear_color_stop(color.opacity(to), 1.);
                    div().flex_1().h_full().bg(linear_gradient(90., from, to))
                };
                let light = now.map(|now| {
                    div()
                        .absolute()
                        .top_0()
                        .h_full()
                        .left(relative(part(now, RUN) * 1.35 - 0.35))
                        .w(relative(0.35))
                        .min_w(px(40.))
                        .flex()
                        .child(half(0., 1.))
                        .child(half(1., 0.))
                });
                div()
                    .absolute()
                    .left(px(8.))
                    .right(px(8.))
                    .bottom_0()
                    .h(px(2.))
                    .overflow_hidden()
                    .children(light)
            }
        }
    }
}

/// A sign as a view of its own, so that its steps do not count as a change of
/// the panel.
pub(super) struct MovingSign(Motion);

impl Render for MovingSign {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        BusySign(self.0)
    }
}

/// The messages of the group chat. They are only drawn again when the panel
/// changed or a sign beside one of them moves.
pub(super) struct RoomMessages(gpui::WeakEntity<NativeManagementPanel>);

impl Render for RoomMessages {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.0.update(cx, |panel, cx| {
            panel.motion.lists.set(panel.motion.lists.get() + 1);
            gpui::list(
                panel.rooms.rows.clone(),
                cx.processor(|panel, index: usize, _, cx| panel.room_row(index, cx)),
            )
            .size_full()
        });
        div().size_full().children(rows.ok())
    }
}

pub(super) struct RoomMotion {
    spinner: Entity<MovingSign>,
    dots: Entity<MovingSign>,
    light: Entity<MovingSign>,
    pub(super) messages: Entity<RoomMessages>,
    pub(super) stamp: Entity<super::rooms_stamp::RoomStamp>,
    pub(super) chat_stamp: Entity<super::rooms_stamp::RoomStamp>,
    /// How often the messages were drawn.
    pub(super) lists: std::cell::Cell<usize>,
}

impl RoomMotion {
    pub(super) fn new(cx: &mut Context<NativeManagementPanel>) -> Self {
        let owner = cx.entity().downgrade();
        cx.observe_self(|panel, cx| panel.motion.messages.update(cx, |_, cx| cx.notify()))
            .detach();
        Self {
            spinner: cx.new(|_| MovingSign(Motion::Spinner)),
            dots: cx.new(|_| MovingSign(Motion::Dots)),
            light: cx.new(|_| MovingSign(Motion::Light)),
            stamp: cx.new(|_| super::rooms_stamp::RoomStamp::new(owner.clone(), false)),
            chat_stamp: cx.new(|_| super::rooms_stamp::RoomStamp::new(owner.clone(), true)),
            messages: cx.new(|_| RoomMessages(owner)),
            lists: Default::default(),
        }
    }

    pub(super) fn sign(&self, motion: Motion) -> Entity<MovingSign> {
        match motion {
            Motion::Spinner => &self.spinner,
            Motion::Dots => &self.dots,
            Motion::Light => &self.light,
        }
        .clone()
    }

    /// The ground of what is being worked on. While everyone only waits for
    /// the user, nothing moves.
    /// `done` while nobody works and something is left to accept.
    pub(super) fn ground(&self, waits: bool, done: bool) -> gpui::Div {
        let color = match (done, waits) {
            (true, _) => AGENT_DONE,
            (_, true) => AGENT_WAITING,
            _ => AGENT_WORKING,
        };
        let color = Hsla::from(rgb(color));
        div()
            .relative()
            .overflow_hidden()
            .rounded(px(8.))
            .border_1()
            .border_color(color.opacity(0.32))
            .bg(color.opacity(0.12))
            .children((!waits).then(|| self.sign(Motion::Light)))
    }
}

#[cfg(test)]
#[test]
fn management_busy_signs_move_in_shared_steps() {
    let ms = Duration::from_millis;
    assert_eq!(step(ms(0)), (ms(0), STEP));
    assert_eq!(step(ms(130)), (ms(120), ms(50)));
    assert_eq!(part(ms(270), TURN), 0.25);
    assert_eq!(part(ms(1080), TURN), 0.);
    assert!(rise(ms(300), 0) > 0.99 && rise(ms(700), 0) == 0.);
    // One dot after the other.
    assert!(rise(ms(60), 0) > 0. && rise(ms(60), 1) == 0.);
    assert!(rise(ms(480), 1) > rise(ms(480), 0));
}
