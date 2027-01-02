//! The providers that were never set up on the Host share one entry, so that
//! they take no room of their own. A quota that fails or is used up is not one
//! of them.
use super::*;

pub(super) fn unset_title(locale: UiLocale, unset: &[QuotaSnapshot]) -> String {
    let count = unset
        .iter()
        .map(|snapshot| snapshot.provider.as_str())
        .collect::<std::collections::HashSet<_>>()
        .len();
    tr(locale, "Other providers: {count}").replace("{count}", &count.to_string())
}

impl StatusBar {
    /// The providers folded away, in the order the settings give.
    pub(super) fn unset_quota_entries(&self) -> Vec<QuotaSnapshot> {
        self.sorted_quota_entries()
            .into_iter()
            .filter(|snapshot| {
                snapshot.is_unset()
                    && self
                        .quota_enabled_order
                        .as_deref()
                        .is_none_or(|order| order.contains(&snapshot.provider))
            })
            .collect()
    }

    /// Opens the overview with the folded providers shown.
    pub(super) fn unset_quota_chip(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let unset = self.unset_quota_entries();
        if unset.is_empty() {
            return None;
        }
        Some(
            Button::new("native-quota-status-unset")
                .ghost()
                .compact()
                .rounded(px(0.0))
                .h(px(STATUS_BAR_HEIGHT))
                .flex_shrink_0()
                .px(px(8.0))
                .py_0()
                .label(unset_title(self.inputs.locale, &unset))
                .on_click(cx.listener(|view, _, _, cx| {
                    view.quota_hover_target = None;
                    view.quota_popover_open = true;
                    view.quota_popover_account = None;
                    view.quota_usage_open = false;
                    view.quota_unset_open = true;
                    cx.notify();
                }))
                .into_any_element(),
        )
    }

    /// One line at the end of the overview that opens to name each provider
    /// and why it has no reading.
    pub(super) fn unset_quota_section(
        &self,
        unset: Vec<QuotaSnapshot>,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if unset.is_empty() {
            return None;
        }
        let locale = self.inputs.locale;
        let open = self.quota_unset_open;
        let header = Button::new("native-quota-overview-unset")
            .ghost()
            .compact()
            .w_full()
            .h(px(40.0))
            .label(unset_title(locale, &unset))
            .child(icon(
                if open {
                    UiIcon::ChevronDown
                } else {
                    UiIcon::ChevronRight
                },
                13.0,
                MUTED,
            ))
            .on_click(cx.listener(|view, _, _, cx| {
                view.quota_unset_open = !view.quota_unset_open;
                cx.notify();
            }));
        let rows = unset.into_iter().filter(|_| open).map(|snapshot| {
            let reason = snapshot
                .error
                .clone()
                .unwrap_or_else(|| tr(locale, "Not set up"));
            div()
                .px(px(8.0))
                .py(px(4.0))
                .flex()
                .gap(px(6.0))
                .child(quota_provider_icon(&snapshot.provider, 14.0))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .text_size(px(11.0))
                        .text_color(rgb(MUTED))
                        .child(format!("{} - {reason}", snapshot.title())),
                )
        });
        Some(
            div()
                .w_full()
                .flex()
                .flex_col()
                .child(header)
                .children(rows)
                .into_any_element(),
        )
    }
}
