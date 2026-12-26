//! How long the Agent thinks, on the same slider the Classic app has.
use super::{model_menu_parts::*, *};
use alera_gpui_desktop::visual_tokens::ACCENT;
use gpui::{MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent};

/// Half of the knob. The stops keep this distance from the ends.
const KNOB: f32 = 9.;

/// The option being dragged and the stop under the pointer.
pub(super) type EffortDrag = Option<(String, usize)>;

impl NativeManagementPanel {
    pub(super) fn drop_effort(
        &mut self,
        choose: &Choose,
        option: &str,
        values: &[String],
        current: usize,
        cx: &mut Context<Self>,
    ) {
        let Some((_, at)) = self.effort_drag.take_if(|(id, _)| id == option) else {
            return;
        };
        if let Some(value) = values.get(at).filter(|_| at != current) {
            choose(self, option.to_owned(), value.clone(), cx);
        }
        cx.notify();
    }

    pub(super) fn effort_slider(
        &self,
        source: &ConfigChoices,
        option: &Value,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let stops = choices(option);
        let id = field(option, "id");
        let values: Rc<[String]> = stops.iter().map(|stop| field(stop, "value")).collect();
        let current = stops
            .iter()
            .position(|stop| stop["value"] == option["currentValue"])
            .unwrap_or(0);
        let shown = self
            .effort_drag
            .as_ref()
            .filter(|(dragged, _)| *dragged == id)
            .map_or(current, |(_, at)| (*at).min(stops.len() - 1));
        let gaps = (stops.len() - 1) as f32;
        let part = |at: f32| gpui::relative(at / gaps);
        let mut rail = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(KNOB))
            .right(px(KNOB))
            .child(
                div()
                    .absolute()
                    .top(px(7.))
                    .h(px(14.))
                    .left(px(-KNOB))
                    .right(part(gaps - shown as f32))
                    .rounded_full()
                    .bg(rgb(ACCENT)),
            );
        for at in 0..stops.len() {
            let color = if at <= shown { ELEVATED } else { MUTED };
            rail = rail.child(
                div()
                    .absolute()
                    .top(px(12.))
                    .left(part(at as f32))
                    .ml(px(-2.))
                    .size(px(4.))
                    .rounded_full()
                    .bg(rgb(color)),
            );
        }
        rail = rail.child(
            div()
                .absolute()
                .top(px(14. - KNOB))
                .left(part(shown as f32))
                .ml(px(-KNOB))
                .size(px(KNOB * 2.))
                .rounded_full()
                .border_1()
                .border_color(rgb(ACCENT))
                .bg(rgb(ELEVATED)),
        );
        if source.enabled {
            for at in 0..stops.len() {
                let (down, over) = (id.clone(), id.clone());
                rail = rail.child(
                    div()
                        .id(gpui::SharedString::from(format!(
                            "{}-effort-{at}",
                            source.prefix
                        )))
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(part(at as f32 - 0.5))
                        .w(part(1.))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |panel, _: &MouseDownEvent, _, cx| {
                                panel.effort_drag = Some((down.clone(), at));
                                cx.notify();
                            }),
                        )
                        .on_mouse_move(cx.listener(move |panel, event: &MouseMoveEvent, _, cx| {
                            let drag = panel.effort_drag.as_mut();
                            let Some((_, to)) = drag.filter(|(id, to)| *id == over && *to != at)
                            else {
                                return;
                            };
                            if event.pressed_button == Some(MouseButton::Left) {
                                *to = at;
                                cx.notify();
                            }
                        })),
                );
            }
        }
        let (choose, option_id) = (source.choose.clone(), id);
        let release = Rc::new(
            move |panel: &mut Self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>| {
                panel.drop_effort(&choose, &option_id, &values, current, cx)
            },
        );
        let outside = release.clone();
        div()
            .flex()
            .items_center()
            .px_1()
            .when(!source.enabled, |row| row.opacity(0.5))
            .child(
                div()
                    .w(px(88.))
                    .flex_shrink_0()
                    .truncate()
                    .text_xs()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(field(&stops[shown], "name")),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .h(px(28.))
                    .when(source.enabled, |track| track.cursor_pointer())
                    .child(
                        div()
                            .absolute()
                            .top(px(7.))
                            .h(px(14.))
                            .w_full()
                            .rounded_full()
                            .bg(rgb(ACCENT))
                            .opacity(0.2),
                    )
                    .child(rail)
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(move |panel, event, window, cx| {
                            release(panel, event, window, cx)
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(move |panel, event, window, cx| {
                            outside(panel, event, window, cx)
                        }),
                    ),
            )
    }
}
