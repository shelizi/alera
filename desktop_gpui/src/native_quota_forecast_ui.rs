//! The forecast below each quota: a line for each limit, and once opened its
//! details with a chart of what was left of it.
use super::*;
use crate::native_status_bar::StatusBar;
use alera_gpui_desktop::agent_quota::QuotaSnapshot;
use alera_gpui_desktop::agent_quota_forecast::{forecast_date, QuotaForecast, QuotaHistory};
use alera_gpui_desktop::native_i18n::{tr, UiLocale};
use alera_gpui_desktop::visual_tokens::{ACCENT, AGENT_DONE, AGENT_WAITING, FAINT};
use gpui::{canvas, point, PathBuilder};

const CHART_HEIGHT: f32 = 64.0;

/// The history of the forecast that is open.
#[derive(Default)]
pub(super) struct QuotaForecastState {
    open: Option<String>,
    /// What the open history is read with, to read it again.
    asked: Option<(String, String, String)>,
    /// `None` while it is read.
    history: Option<QuotaHistory>,
    request: u64,
}

fn line(color: u32, text: String) -> gpui::Div {
    div()
        .w_full()
        .min_w_0()
        .text_size(px(11.0))
        .text_color(rgb(color))
        .child(text)
}

fn chart(locale: UiLocale, history: &QuotaHistory) -> gpui::AnyElement {
    let shares = history.shares();
    let even_use = history.even_use;
    let end = match history.resets_at {
        Some(at) => tr(locale, "Resets {date}").replace("{date}", &forecast_date(at)),
        None => tr(locale, "Now"),
    };
    let legend = if even_use {
        format!("{} · {}", tr(locale, "Remaining"), tr(locale, "Even Use"))
    } else {
        tr(locale, "Remaining")
    };
    let marks_reset = history.resets_at.is_some();
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(line(FAINT, legend))
        .child(
            div().w_full().h(px(CHART_HEIGHT)).child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let width = f32::from(bounds.size.width);
                        let height = f32::from(bounds.size.height);
                        let origin_x = f32::from(bounds.origin.x);
                        let origin_y = f32::from(bounds.origin.y);
                        let at = |x: f32, left: f32| {
                            point(
                                px(origin_x + x * (width - 1.0)),
                                px(origin_y + 1.0 + (1.0 - left) * (height - 2.0)),
                            )
                        };
                        let mut stroke = |points: &[(f32, f32)], color: u32| {
                            let mut builder = PathBuilder::stroke(px(1.0));
                            for (index, (x, left)) in points.iter().enumerate() {
                                if index == 0 {
                                    builder.move_to(at(*x, *left));
                                } else {
                                    builder.line_to(at(*x, *left));
                                }
                            }
                            if let Ok(path) = builder.build() {
                                window.paint_path(path, rgb(color));
                            }
                        };
                        stroke(&[(0.0, 0.0), (1.0, 0.0)], BORDER);
                        if marks_reset {
                            stroke(&[(1.0, 0.0), (1.0, 1.0)], BORDER);
                        }
                        if even_use {
                            stroke(&[(0.0, 1.0), (1.0, 0.0)], FAINT);
                        }
                        if shares.len() >= 2 {
                            stroke(&shares, AGENT_DONE);
                        }
                    },
                )
                .w_full()
                .h_full(),
            ),
        )
        .child(
            div()
                .w_full()
                .flex()
                .justify_between()
                .gap_2()
                .child(line(FAINT, forecast_date(history.from)).w_auto())
                .child(line(FAINT, end).w_auto()),
        )
        .into_any_element()
}

impl StatusBar {
    fn toggle_quota_forecast(
        &mut self,
        key: String,
        provider: String,
        account: String,
        period: String,
        cx: &mut Context<Self>,
    ) {
        let state = &mut self.quota_forecast;
        state.request = state.request.wrapping_add(1);
        state.history = None;
        if state.open.as_ref() == Some(&key) {
            state.open = None;
            cx.notify();
            return;
        }
        state.open = Some(key);
        state.asked = Some((provider, account, period));
        self.read_quota_forecast_history(cx);
    }

    /// Reads the history of the open line, also after new quota readings.
    pub(super) fn read_quota_forecast_history(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.quota_forecast;
        if state.open.is_none() {
            return;
        }
        let Some((provider, account, period)) = state.asked.clone() else {
            return;
        };
        state.request = state.request.wrapping_add(1);
        let request = state.request;
        let bridge = self.runtime_bridge(cx);
        cx.notify();
        cx.spawn(async move |view, cx| {
            let history = cx
                .background_spawn(async move {
                    bridge?
                        .agent_quota_history(&provider, &account, &period)
                        .ok()
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                if view.quota_forecast.request == request {
                    view.quota_forecast.history = Some(history.unwrap_or_default());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn restore_quota_forecast(&mut self, provider: String, period: String, cx: &mut Context<Self>) {
        let bridge = self.runtime_bridge(cx);
        cx.spawn(async move |view, cx| {
            let restored = cx
                .background_spawn(async move {
                    bridge?
                        .agent_quota_restore_forecast(&provider, &period)
                        .ok()
                })
                .await;
            if restored.is_some() {
                let _ = view.update(cx, |view, cx| {
                    view.refresh_agent_quotas(false, None, cx);
                });
            }
        })
        .detach();
    }

    /// Nothing for a row without a forecast, which is also what an earlier
    /// Host sends.
    pub(super) fn quota_forecast_section(
        &self,
        index: usize,
        snapshot: &QuotaSnapshot,
        updated_at: Option<String>,
        owner: gpui::WeakEntity<Self>,
    ) -> Option<gpui::AnyElement> {
        if snapshot.status != "ok" {
            return None;
        }
        let forecasts: Vec<&QuotaForecast> = snapshot
            .short_forecasts
            .iter()
            .chain(snapshot.forecast.as_ref())
            .collect();
        if forecasts.is_empty() {
            return None;
        }
        let named = forecasts.len() > 1;
        let lines = forecasts
            .into_iter()
            .enumerate()
            .map(|(position, forecast)| {
                self.quota_forecast_line(
                    format!("native-quota-forecast:{index}:{position}"),
                    snapshot,
                    forecast,
                    named,
                    updated_at.clone(),
                    owner.clone(),
                )
            });
        Some(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .children(lines)
                .into_any_element(),
        )
    }

    fn quota_forecast_line(
        &self,
        id: String,
        snapshot: &QuotaSnapshot,
        forecast: &QuotaForecast,
        named: bool,
        updated_at: Option<String>,
        owner: gpui::WeakEntity<Self>,
    ) -> gpui::AnyElement {
        let locale = self.inputs.locale;
        let key = format!("{}:{}", snapshot.key(), forecast.period_label);
        let open = self.quota_forecast.open.as_ref() == Some(&key);
        let color = if forecast.is_warning() {
            AGENT_WAITING
        } else {
            MUTED
        };
        let (provider, account, period) = (
            snapshot.provider.clone(),
            snapshot.account_id.clone(),
            forecast.period_label.clone(),
        );
        let restore = forecast
            .accuracy
            .as_ref()
            .is_some_and(|accuracy| accuracy.adjusted)
            .then(|| {
                let (owner, provider, period) = (owner.clone(), provider.clone(), period.clone());
                div()
                    .id(gpui::SharedString::from(format!("{id}:restore")))
                    .cursor_pointer()
                    .child(line(ACCENT, tr(locale, "Restore Defaults")))
                    .on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |view, cx| {
                            view.restore_quota_forecast(provider.clone(), period.clone(), cx);
                        });
                    })
            });
        let conclusion = div()
            .id(gpui::SharedString::from(id))
            .w_full()
            .cursor_pointer()
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(line(color, forecast.line_text(locale, named)).flex_1())
            .child(icon(
                if open {
                    UiIcon::ChevronUp
                } else {
                    UiIcon::ChevronDown
                },
                12.0,
                FAINT,
            ))
            .on_click(move |_, _, cx| {
                let _ = owner.update(cx, |view, cx| {
                    view.toggle_quota_forecast(
                        key.clone(),
                        provider.clone(),
                        account.clone(),
                        period.clone(),
                        cx,
                    );
                });
            });
        let history = self.quota_forecast.history.as_ref();
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(conclusion)
            .when(open, |section| {
                section
                    .child(line(
                        FAINT,
                        format!(
                            "{} · {}",
                            tr(locale, "Estimate"),
                            tr(locale, &forecast.period_label)
                        ),
                    ))
                    .children(
                        forecast
                            .detail_lines(locale)
                            .into_iter()
                            .map(|text| line(TEXT, text)),
                    )
                    .children(updated_at.map(|text| line(FAINT, text)))
                    .children(restore)
                    .child(match history {
                        None => line(FAINT, tr(locale, "Reading history…")).into_any_element(),
                        Some(history) if history.points.is_empty() => {
                            line(FAINT, tr(locale, "No history yet")).into_any_element()
                        }
                        Some(history) => chart(locale, history),
                    })
            })
            .into_any_element()
    }
}
