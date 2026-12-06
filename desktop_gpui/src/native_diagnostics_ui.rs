//! Classic Diagnostics actions on the Native settings page.
use super::*;
use crate::native_diagnostics::{self as diagnostics, Level};

#[derive(Default)]
pub(super) struct DiagnosticsUi {
    busy: bool,
    status: String,
}

impl Workbench {
    fn diagnostics_app_log_dir(&self) -> Option<PathBuf> {
        diagnostics::log_directory().map(Path::to_path_buf)
            .or_else(|| self.session_store.as_ref().map(|store| store.state_dir().join("logs")))
    }

    fn change_diagnostics_log_level(&mut self, next: Level, cx: &mut Context<Self>) {
        if self.diagnostics_ui.busy { return; }
        let Some(store) = self.native_settings_store.clone() else { return; };
        let previous = self.native_settings.diagnostics_log_level;
        if previous == next { return; }
        self.diagnostics_ui.busy = true;
        self.diagnostics_ui.status = "Saving log level…".into();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move {
                store.compare_and_set_diagnostics_log_level(previous, next)
            }).await;
            let _ = owner.update(cx, |view, cx| {
                view.diagnostics_ui.busy = false;
                match result {
                    Ok(()) => {
                        view.native_settings.diagnostics_log_level = next;
                        diagnostics::set_level(next);
                        diagnostics::record(Level::Info, "diagnostics.level_changed");
                        view.diagnostics_ui.status = "Log level saved.".into();
                    }
                    Err(_) => {
                        diagnostics::record(Level::Error, "diagnostics.level_save_failed");
                        view.diagnostics_ui.status = "Log level not saved.".into();
                    }
                }
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn render_diagnostics_log_level(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let selected = self.native_settings.diagnostics_log_level;
        let ready = !self.diagnostics_ui.busy && self.native_settings_store.is_some();
        let choices = [
            (Level::Error, "Errors only"),
            (Level::Warning, "Warnings"),
            (Level::Info, "Normal"),
            (Level::Debug, "Verbose"),
        ];
        div().p_3().bg(rgb(PANEL)).flex().flex_col().gap_2()
            .child(div().text_sm().child(tr(self.settings_menu_locale, "Log Level")))
            .child(div().text_xs().text_color(rgb(MUTED)).child("How much detail is written to the app log files."))
            .child(div().flex().flex_wrap().gap_2().children(choices.into_iter().map(|(level,label)| {
                let caption = if level == selected { format!("{label} (selected)") } else { label.to_owned() };
                native_components::compact_action(
                    format!("diagnostics-level-{}", level as u8),
                    caption,
                    ready && level != selected,
                ).on_click(cx.listener(move |view, _, _, cx| {
                    view.change_diagnostics_log_level(level, cx);
                }))
            })))
            .into_any_element()
    }

    fn open_diagnostics_logs(&mut self, cx: &mut Context<Self>) {
        if self.diagnostics_ui.busy { return; }
        let Some(directory) = self.diagnostics_app_log_dir() else { return; };
        self.diagnostics_ui.busy = true;
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move { diagnostics::open_log_folder(&directory) }).await;
            let _ = owner.update(cx, |view, cx| {
                view.diagnostics_ui.busy = false;
                view.diagnostics_ui.status = if result.is_ok() {
                    "Requested the system file manager.".into()
                } else {
                    diagnostics::record(Level::Warning, "diagnostics.open_folder_failed");
                    "Could not open the logs folder.".into()
                };
                cx.notify();
            });
        }).detach();
    }

    fn export_diagnostics(&mut self, cx: &mut Context<Self>) {
        if self.diagnostics_ui.busy { return; }
        let app = self.diagnostics_app_log_dir();
        let bridge = self.runtime_bridge.clone().or_else(|| RuntimeCliBridge::discover().ok());
        let runtime = bridge.as_ref().map(RuntimeCliBridge::diagnostics_log_directory)
            .unwrap_or_else(|| alera_gpui_desktop::runtime_bridge::default_runtime_dir().join("logs"));
        self.diagnostics_ui.busy = true;
        self.diagnostics_ui.status = "Choose a folder for the diagnostics ZIP.".into();
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: false, directories: true, multiple: false,
            prompt: Some("Save Alera diagnostics here".into()),
        });
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let destination = match selection.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let Some(destination) = destination else {
                let _ = owner.update(cx, |view,cx| {
                    view.diagnostics_ui.busy = false;
                    view.diagnostics_ui.status = "Export cancelled.".into();
                    cx.notify();
                });
                return;
            };
            let result = cx.background_spawn(async move {
                let metadata = bridge.as_ref().map(RuntimeCliBridge::diagnostics_metadata).unwrap_or_default();
                diagnostics::record(Level::Info, "diagnostics.export_requested");
                diagnostics::export(&destination, app.as_deref(), Some(&runtime), metadata)
            }).await;
            let _ = owner.update(cx, |view,cx| {
                view.diagnostics_ui.busy = false;
                view.diagnostics_ui.status = match result {
                    Ok(path) => format!("Diagnostics exported: {}", path.display()),
                    Err(_) => {
                        diagnostics::record(Level::Error, "diagnostics.export_failed");
                        "Could not export diagnostics.".into()
                    }
                };
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn render_diagnostics_action(&self, export: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let ready = !self.diagnostics_ui.busy && (export || self.diagnostics_app_log_dir().is_some());
        let title = if export { "Export Diagnostics" } else { "Open Logs Folder" };
        let desc = if export {
            "Save a local ZIP with app and Runtime logs plus build details. Review it before sharing."
        } else { "Show the local Native app log directory." };
        div().p_3().bg(rgb(PANEL)).flex().flex_col().gap_2()
            .child(div().flex().items_center().gap_2()
                .child(div().flex_1().text_sm().child(tr(self.settings_menu_locale,title)))
                .child(native_components::compact_action(
                    if export {"diagnostics-export"} else {"diagnostics-folder"},
                    if export {"Export"} else {"Open"}, ready,
                ).on_click(cx.listener(move |view, _, _, cx| {
                    if export { view.export_diagnostics(cx); } else { view.open_diagnostics_logs(cx); }
                }))))
            .child(div().text_xs().text_color(rgb(MUTED)).child(desc))
            .when(export && !self.diagnostics_ui.status.is_empty(), |row| row.child(div().text_xs().text_color(rgb(MUTED)).child(self.diagnostics_ui.status.clone())))
            .into_any_element()
    }
}
