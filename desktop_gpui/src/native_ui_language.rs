//! The one interface language of the app, for views that are created or drawn
//! without the workbench at hand.
use alera_gpui_desktop::native_i18n::UiLocale;
use gpui::{App, Global};

struct UiLanguage(UiLocale);

impl Global for UiLanguage {}

pub(super) fn ui_locale(cx: &App) -> UiLocale {
    cx.try_global::<UiLanguage>().map_or_else(UiLocale::default, |language| language.0)
}

pub(super) fn set_ui_locale(locale: UiLocale, cx: &mut App) {
    if ui_locale(cx) != locale {
        cx.set_global(UiLanguage(locale));
        cx.refresh_windows();
    }
}
