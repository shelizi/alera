//! Classic's toast stack: bottom right, above every panel, never in the way of
//! the pointer. The queue rules live in `workbench_toast`.

use super::*;
use alera_gpui_desktop::workbench_toast::{
    is_inline_confirmation, status_tone, Toast, ToastPlacement, ToastQueue, ToastTone,
    TOAST_DURATION, TOAST_EXIT_DURATION,
};
use gpui::{Animation, AnimationExt as _};
use gpui_kit::component::Icon;

// Lucide (ISC) glyphs Classic uses, which GPUI Kit 0.9 does not bundle.
const SUCCESS_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="m9 12 2 2 4-4"/></svg>"#;
const ERROR_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><line x1="12" x2="12" y1="8" y2="12"/><line x1="12" x2="12.01" y1="16" y2="16"/></svg>"#;
const INFO_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/></svg>"#;

/// Above the page and dialogs, below menus and popovers, which Kit paints at
/// 100: a lingering toast must not hide a menu opened after it.
const TOAST_PRIORITY: usize = 90;

#[derive(Default)]
pub(super) struct ToastHost {
    queue: ToastQueue,
}

impl ToastHost {
    pub(super) fn has_visible_toast(&self) -> bool {
        !self.queue.visible().is_empty()
    }

    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    pub(super) fn smoke_messages(&self) -> Vec<String> {
        self.queue.visible().iter().map(|toast| toast.message.to_string()).collect()
    }

    pub(super) fn push(&mut self, tone: ToastTone, message: &str, cx: &mut Context<Self>) {
        self.push_at(tone, message, ToastPlacement::BottomRight, cx);
    }

    pub(super) fn push_scratch_conflict(&mut self, message: &str, cx: &mut Context<Self>) {
        self.push_at(ToastTone::Error, message, ToastPlacement::BottomLeft, cx);
    }

    fn push_at(
        &mut self,
        tone: ToastTone,
        message: &str,
        placement: ToastPlacement,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.queue.push_at(tone, message, placement) {
            self.expire_later(id, cx);
            cx.notify();
        }
    }

    fn expire_later(&self, id: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |host, cx| {
            cx.background_executor().timer(TOAST_DURATION).await;
            if !host.update(cx, |host, cx| {
                cx.notify();
                host.queue.begin_exit(id)
            }).unwrap_or(false) {
                return;
            }
            cx.background_executor().timer(TOAST_EXIT_DURATION).await;
            let _ = host.update(cx, |host, cx| {
                if let Some(next) = host.queue.remove(id) {
                    host.expire_later(next, cx);
                }
                cx.notify();
            });
        }).detach();
    }
}

fn toast_card(toast: &Toast) -> gpui::AnyElement {
    let (svg, color) = match toast.tone {
        ToastTone::Success => (SUCCESS_SVG, AGENT_DONE),
        ToastTone::Error => (ERROR_SVG, AGENT_BLOCKED),
        ToastTone::Info => (INFO_SVG, alera_gpui_desktop::visual_tokens::ACCENT),
    };
    let card = div()
        .max_w(px(380.0))
        .px(px(12.0))
        .py(px(8.0))
        .flex()
        .items_start()
        .gap(px(8.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(rgb(BORDER_ACTIVE))
        .bg(rgb(ELEVATED))
        .shadow_md()
        .child(
            div().pt(px(2.0)).flex_shrink_0()
                .child(Icon::default().data(svg).with_size(px(16.0)).text_color(rgb(color))),
        )
        .child(div().min_w_0().text_sm().text_color(rgb(TEXT)).child(toast.message.clone()));
    if toast.exiting {
        card.with_animation(
            ("toast-exit", toast.id),
            Animation::new(TOAST_EXIT_DURATION).with_easing(gpui::ease_out_quint()),
            |card, progress| card.opacity(1.0 - progress).relative().left(px(30.0 * progress)),
        ).into_any_element()
    } else {
        card.into_any_element()
    }
}

impl Render for ToastHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let toasts = self.queue.visible();
        let bottom_right = toasts
            .iter()
            .filter(|toast| toast.placement == ToastPlacement::BottomRight)
            .collect::<Vec<_>>();
        let bottom_left = toasts
            .iter()
            .filter(|toast| toast.placement == ToastPlacement::BottomLeft)
            .collect::<Vec<_>>();
        div()
            .absolute()
            .inset_0()
            .when(!bottom_right.is_empty(), |layer| {
                layer.child(gpui::deferred(
                    div()
                        .absolute()
                        .right(px(16.0))
                        .bottom(px(16.0))
                        .w(px(380.0))
                        .flex()
                        .flex_col()
                        .items_end()
                        .gap(px(8.0))
                        .children(bottom_right.into_iter().map(toast_card)),
                ).with_priority(TOAST_PRIORITY))
            })
            .when(!bottom_left.is_empty(), |layer| {
                layer.child(gpui::deferred(
                    div()
                        .absolute()
                        .left(px(16.0))
                        .bottom(px(16.0))
                        .w(px(380.0))
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(8.0))
                        .children(bottom_left.into_iter().map(toast_card)),
                ).with_priority(TOAST_PRIORITY))
            })
    }
}

/// Translate a status. Messages carry details after a colon or as a trailing
/// part, so an unknown message falls back to translating its fixed prefix.
fn translate_status(locale: alera_gpui_desktop::native_i18n::UiLocale, message: &str) -> String {
    let translated = tr(locale, message);
    if translated != message {
        return translated;
    }
    for template in RESULT_TEMPLATES {
        if let Some(values) = template_values(template, message) {
            return values.iter().enumerate().fold(tr(locale, template), |text, (index, value)| {
                text.replace(&format!("{{{index}}}"), value)
            });
        }
    }
    // A result can be followed by a note about what came after it.
    for (at, _) in message.match_indices("; ") {
        let note = tr_message(locale, &message[at..]);
        if note != message[at..] {
            return translate_status(locale, &message[..at]) + &note;
        }
    }
    tr_message(locale, message)
}

/// Branch action results carry names in the middle of the sentence. Names
/// cannot contain spaces, so the fixed words around them match exactly.
const RESULT_TEMPLATES: &[&str] = &[
    "Renamed local branch {0} to {1}; upstream and remote branches unchanged",
    "Renamed checked-out branch {0} to {1} in its owning worktree; no checkout or worktree file changes",
    "Merged {0} into {1} (fast-forward) at {2}; recovery: {3}",
    "Merged {0} into {1} (two-parent merge) at {2}; recovery: {3}",
    "Pulled {0} into {1} (fast-forward only)",
    "Fast-forwarded {0} from {1} without switching",
    "{0} is already up to date with {1}",
    "Pushed {0} to {1} without switching",
    "Pushed {0} to {1} without force",
    "Published {0} to {1} without force; upstream configured",
    "Switched to branch {0}",
    "Pulled {0} into {1}",
    "Staged {0} selected files",
    "Unstaged {0} selected files",
    "Discarded {0} file(s)",
    "Committed {0}",
    "Committed {0} and pushed",
    "Committed {0} and synced",
    "Added tag {0}",
    "Created branch {0} at {1}",
    "Checked out {0}",
    "Cherry-picked {0}",
    "Reverted {0}",
    "Dropped {0}",
    "Reset to {0}",
    "Rebased onto {0}",
    "Merged {0}",
    "Renamed {0} to {1}",
    "Deleted branch {0}",
    "Deleted tag {0}",
    "Pulled {0}",
    "Pushed {0}",
    "Pushed tag {0}",
];

fn template_values<'a>(template: &str, message: &'a str) -> Option<Vec<&'a str>> {
    let mut words = message.split(' ');
    let mut values = Vec::new();
    for expected in template.split(' ') {
        let word = words.next()?;
        match expected.split_once('{') {
            Some((before, rest)) => {
                let after = rest.split_once('}')?.1;
                let value = word.strip_prefix(before)?.strip_suffix(after)?;
                values.push(value);
            }
            None if expected == word => {}
            None => return None,
        }
    }
    words.next().is_none().then_some(values)
}

impl Workbench {
    /// Statuses are recorded by owners without a window, so the workbench
    /// turns them into toasts on its next frame.
    pub(super) fn show_pending_toasts(&mut self, cx: &mut Context<Self>) {
        let locale = self.settings_menu_locale;
        let mut notices = self.model.take_notices();
        if self.toasted_git_status != self.git_action_status {
            self.toasted_git_status = self.git_action_status.clone();
            if let Some(tone) = status_tone(&self.git_action_status).filter(|_| !is_inline_confirmation(&self.git_action_status)) {
                let merged = self.git_action_status.starts_with(&tr(locale, "Merge completed"));
                notices.push((if merged { ToastTone::Success } else { tone }, self.git_action_status.clone()));
            }
        }
        if !notices.is_empty() {
            self.toasts.update(cx, |host, cx| {
                for (tone, message) in notices {
                    host.push(tone, &translate_status(locale, &message), cx);
                }
            });
        }
    }

    pub(super) fn show_toast(&mut self, tone: ToastTone, message: impl AsRef<str>, cx: &mut Context<Self>) {
        self.toasts.update(cx, |host, cx| host.push(tone, message.as_ref(), cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_gpui_desktop::native_i18n::UiLocale;

    #[test]
    fn a_status_with_details_translates_its_fixed_prefix() {
        let translated = translate_status(UiLocale::TraditionalChinese, "Cannot open folder: C:\\x: denied");
        assert!(translated.ends_with(": C:\\x: denied"));
        assert!(!translated.starts_with("Cannot"));
        assert_eq!(translate_status(UiLocale::English, "Cannot open folder: x"), "Cannot open folder: x");
    }

    #[test]
    fn branch_results_translate_around_the_names_they_carry() {
        for template in RESULT_TEMPLATES {
            for locale in [UiLocale::TraditionalChinese, UiLocale::SimplifiedChinese, UiLocale::Japanese] {
                let translated = tr(locale, template);
                assert_ne!(&translated, template);
                let slots = template.matches('{').count();
                assert!((0..slots).all(|slot| translated.contains(&format!("{{{slot}}}"))), "{translated}");
            }
        }
        let message = "Renamed local branch feat/a to feat/b; upstream and remote branches unchanged";
        let translated = translate_status(UiLocale::TraditionalChinese, message);
        assert!(translated.contains("feat/a") && translated.contains("feat/b") && !translated.contains("Renamed"));
        let followed = translate_status(UiLocale::TraditionalChinese, &format!("{message}; shared favorite renamed"));
        assert!(followed.starts_with(&translated) && !followed.contains("favorite"), "{followed}");
        assert_eq!(translate_status(UiLocale::English, message), message);
        assert_eq!(translate_status(UiLocale::TraditionalChinese, "Switched to branch a b"), "已切換到分支 a b");
    }
}
