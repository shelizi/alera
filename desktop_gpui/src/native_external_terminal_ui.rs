//! User-triggered attachment to the clicked original Host terminal.
use super::*;

impl Workbench {
    pub(super) fn can_open_external_terminal(&self, id: &WorkbenchTabIdentity) -> bool {
        matches!(id, WorkbenchTabIdentity::Host(target)
            if self.runtime_bridge.is_some() && self.terminals.context_target_is_live(target))
    }

    pub(super) fn request_open_external_terminal(
        &mut self,
        id: &WorkbenchTabIdentity,
        cx: &mut Context<Self>,
    ) {
        let WorkbenchTabIdentity::Host(target) = id else {
            return;
        };
        if !self.can_open_external_terminal(id) {
            self.model.set_error_status(tr(
                self.settings_menu_locale,
                "External terminal target unavailable",
            ));
            cx.notify();
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            return;
        };
        let generation = self.workspace_generation;
        let title = self
            .mixed_tabs
            .entries()
            .iter()
            .find(|tab| &tab.identity == id)
            .map(|tab| tab.title.clone())
            .unwrap_or_else(|| "Alera Terminal".into());
        let target = target.clone();
        let git_bash = self
            .native_settings
            .git_bash_executable_path
            .clone()
            .map(std::path::PathBuf::from);
        self.model.set_quiet_status(tr(
            self.settings_menu_locale,
            "Opening external terminal...",
        ));
        cx.spawn(async move |view, cx| {
            let result = cx.background_spawn(async move {
                bridge.open_external_terminal(&target.handle, target.workspace_id(), target.tab_id(), &title, git_bash.as_deref())
            }).await;
            let _ = view.update(cx, |view, cx| {
                if view.workspace_generation != generation { return; }
                match result {
                    Ok(emulator) => view.model.set_success_status(format!("{}: {emulator}", tr(view.settings_menu_locale, "External terminal launch requested"))),
                    Err(_) => view.model.set_error_status(tr(view.settings_menu_locale, "Could not open external terminal; check Host session and installed emulator")),
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
}
