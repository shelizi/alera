//! How long a conversation stays in the prompt cache, and its size.
use super::{composer_tray::thousands, *};
use alera_gpui_desktop::management_cache::{next_change, Cache, CacheBasis};

const SOON: Duration = Duration::from_secs(600);

/// When a shown time is out of date.
#[derive(Default)]
pub(super) struct CacheDue(std::cell::Cell<Option<Instant>>);

impl CacheDue {
    fn note(&self, wait: Duration) {
        let at = Instant::now() + wait;
        let first = self.0.get().map_or(at, |known| known.min(at));
        self.0.set(Some(first));
    }

    /// True once when the time has come.
    pub fn passed(&self) -> bool {
        let due = self.0.get().is_some_and(|at| at <= Instant::now());
        if due {
            self.0.set(None);
        }
        due
    }
}

impl NativeManagementPanel {
    /// `opens` leads to the settings.
    pub(super) fn cache_time(
        &self,
        id: impl Into<gpui::SharedString>,
        cache: &Cache,
        sized: bool,
        opens: bool,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let left = cache.left(chrono::Utc::now());
        let tokens = cache.tokens.map(thousands);
        let over = left.is_some_and(|left| left.is_zero());
        if let Some(wait) = left.and_then(next_change) {
            self.cache_due.note(wait);
        }
        let time = left.map(|left| {
            let sure = match cache.basis {
                CacheBasis::Estimated => "~",
                _ => "",
            };
            match left.as_secs() / 60 {
                _ if over => self.t("Cache Expired"),
                0 => format!("{sure}{}", self.t("<1 min")),
                count => {
                    let count = count.to_string();
                    format!("{sure}{}", self.tf("{count} min", &[("count", &count)]))
                }
            }
        });
        let size = tokens.clone().filter(|_| sized);
        let text = time.into_iter().chain(size).collect::<Vec<_>>();
        if text.is_empty() {
            return None;
        }
        let soon = left.is_some_and(|left| !over && left < SOON);
        let color = if soon { AGENT_WAITING } else { MUTED };
        let sign = left.filter(|_| !over).map(|_| match cache.basis {
            CacheBasis::Configured => UiIcon::Sliders,
            _ if cache.keeping => UiIcon::Refresh,
            _ => UiIcon::History,
        });
        let mut about = cache.about(over).into_iter().map(|line| self.t(line)).collect::<Vec<_>>();
        about.extend(tokens.map(|count| {
            self.tf("Size of the conversation: {count} tokens", &[("count", &count)])
        }));
        let about = about.join("\n");
        let shown = div()
            .id(id.into())
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(3.))
            .px_1()
            .py(px(2.))
            .rounded_md()
            .text_xs()
            .text_color(rgb(color))
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(about.clone()).build(window, cx)
            })
            .children(sign.map(|sign| icon(sign, 12., color).flex_shrink_0()))
            .child(text.join(" · "))
            .when(opens, |shown| {
                shown
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(ACTIVE)))
                    .on_click(cx.listener(|panel, _, _, cx| panel.open_checks(cx)))
            });
        Some(shown.into_any_element())
    }

    /// Beside the ring of the lead, or instead of it where it is narrow.
    pub(super) fn lead_cache_time(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let lead = self.active_lead().filter(|_| self.goes_to_lead())?;
        let sized = !self.rooms.narrow.get();
        let opens = self.keep_warm().is_some();
        let cache = lead.cache.clone()?;
        self.cache_time("management-lead-cache", &cache, sized, opens, cx)
    }

    /// The same for a chat with one Agent.
    pub(super) fn chat_cache_time(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let cache = Cache::read(&self.view["live"]["cache"])?;
        self.cache_time("management-cache", &cache, self.wide, false, cx)
    }
}
