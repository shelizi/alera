//! What a terminal shows once its shell ended or the Host stopped answering,
//! after Classic's `terminal_surface_states.dart`.
use super::*;
use gpui_kit::component::Sizable as _;
use crate::native_spinner::Spinner;
use std::cell::Cell;

/// One failed listing is normal; the last output just stays visible.
const GRACE: Duration = Duration::from_secs(3);
/// Without an answer by then the buttons come back.
const RECONNECT_LIMIT: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SessionView {
    Live,
    Reconnecting(Duration),
    Disconnected,
    Exited,
}

fn session_view(running: bool, silent_for: Option<Duration>, reconnecting_for: Option<Duration>) -> SessionView {
    match (silent_for, reconnecting_for) {
        (Some(_), Some(elapsed)) if elapsed < RECONNECT_LIMIT => SessionView::Reconnecting(elapsed),
        (Some(silent), _) if silent >= GRACE => SessionView::Disconnected,
        (Some(_), _) => SessionView::Live,
        (None, _) if running => SessionView::Live,
        (None, _) => SessionView::Exited,
    }
}

#[derive(Default)]
pub(super) struct TerminalSessionState {
    silent_since: Cell<Option<Instant>>,
    reconnecting_since: Cell<Option<Instant>>,
    ticking: Cell<bool>,
}

impl Workbench {
    fn reconnect_terminal_session(&mut self, pane: PaneSlot, cx: &mut Context<Self>) {
        self.terminal_session_state.reconnecting_since.set(Some(Instant::now()));
        self.follow_terminal_input(pane);
        self.refresh_terminals(cx);
        self.refresh_terminal_output(cx);
        cx.notify();
    }

    /// A card over the lower part of the terminal, so its last output can
    /// still be read, scrolled and copied.
    pub(super) fn render_terminal_session_state(
        &self, pane: PaneSlot, cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let state = &self.terminal_session_state;
        let silent = self.terminals.session_list_is_stale();
        if silent {
            if state.silent_since.get().is_none() { state.silent_since.set(Some(Instant::now())); }
        } else {
            state.silent_since.set(None);
            state.reconnecting_since.set(None);
        }
        self.runtime_bridge.as_ref()?;
        let identity = self.mixed_panes.active_in(pane)?.clone();
        let WorkbenchTabIdentity::Host(target) = &identity else { return None };
        if self.host_tab_is_detached(target) { return None; }
        let running = self.terminals.tabs.get(self.terminals.index_for_context(target)?)?.running;
        let elapsed = |since: &Cell<Option<Instant>>| since.get().map(|since| since.elapsed());
        let view = session_view(running, elapsed(&state.silent_since), elapsed(&state.reconnecting_since));
        // Nothing else repaints a terminal whose Host is silent.
        if silent && !matches!(view, SessionView::Disconnected) && !state.ticking.replace(true) {
            cx.spawn(async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let _ = view.update(cx, |view, cx| {
                    view.terminal_session_state.ticking.set(false);
                    cx.notify();
                });
            }).detach();
        }
        let locale = self.settings_menu_locale;
        let card = div().occlude().w_full().max_w(px(420.0)).p_4().flex().flex_col().gap_2()
            .bg(rgb(PANEL)).border_1().border_color(rgb(BORDER)).rounded_md().shadow_md();
        let card = match view {
            SessionView::Live => return None,
            SessionView::Reconnecting(elapsed) => card
                .child(div().flex().items_center().gap_2()
                    .child(Spinner::new().with_size(px(16.0)))
                    .child(div().text_sm().text_color(rgb(TEXT)).child(tr(locale, "Reconnecting terminal"))))
                .when(elapsed >= GRACE, |card| card.child(div().text_xs().text_color(rgb(MUTED))
                    .child(tr(locale, "Elapsed: {seconds}s").replace("{seconds}", &elapsed.as_secs().to_string())))),
            SessionView::Disconnected | SessionView::Exited => {
                let exited = view == SessionView::Exited;
                let message = if exited {
                    "The shell in this terminal has exited."
                } else {
                    "The terminal Host is not responding. The last output stays visible."
                };
                card.child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(TEXT))
                        .child(tr(locale, "Terminal unavailable")))
                    .child(div().text_sm().text_color(rgb(MUTED)).child(tr(locale, message)))
                    .child(div().pt_1().flex().gap_2()
                        .child(native_components::action_button(
                            gpui::SharedString::from(format!("terminal-reconnect-{pane:?}")), tr(locale, "Reconnect"), true, false,
                        ).on_click(cx.listener(move |view, _, _, cx| view.reconnect_terminal_session(pane, cx))))
                        .when(exited, |row| row.child(native_components::action_button(
                            gpui::SharedString::from(format!("terminal-exited-close-{pane:?}")), tr(locale, "Close Tab"), false, false,
                        ).on_click(cx.listener(move |view, _, window, cx| {
                            view.request_close_mixed_tab(&identity, window, cx);
                        })))))
            }
        };
        Some(div().absolute().left_0().right_0().bottom(px(16.0)).px_4().flex().justify_center()
            .font_family("Inter").child(card).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_silence_changes_nothing_and_a_long_one_offers_to_reconnect() {
        let seconds = |seconds| Some(Duration::from_secs(seconds));
        assert_eq!(session_view(true, None, None), SessionView::Live);
        assert_eq!(session_view(true, seconds(1), None), SessionView::Live);
        assert_eq!(session_view(true, seconds(3), None), SessionView::Disconnected);
        assert_eq!(session_view(true, seconds(9), seconds(2)), SessionView::Reconnecting(Duration::from_secs(2)));
        assert_eq!(session_view(true, seconds(30), seconds(15)), SessionView::Disconnected);
    }

    #[test]
    fn only_an_answering_host_can_say_that_a_shell_exited() {
        assert_eq!(session_view(false, None, None), SessionView::Exited);
        assert_eq!(session_view(false, Some(Duration::from_secs(1)), None), SessionView::Live);
    }
}
